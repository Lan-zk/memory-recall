use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::workbuddy::parse_workbuddy_file;
use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project,
    finalize_project_cached, flush_events_and_watermarks, make_uid, make_watermark,
    save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::{normalize_timestamp, truncate_chars};

fn is_ignored_config_json(fname_lower: &str) -> bool {
    matches!(
        fname_lower,
        "settings.json"
            | "config.json"
            | "auth.json"
            | "credentials.json"
            | "package.json"
            | "mcp.json"
    ) || fname_lower.starts_with("mcp")
}

/// Sync Qwen Work (`~/.qwenworkcn`, `~/.qwen`) sessions from optional SQLite DB and JSON/JSONL files.
pub fn sync_qwen_work(db: &MemoryDb, dirs: &[PathBuf]) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "qwen_work".to_string(),
        ..Default::default()
    };

    let watermarks = db.list_watermarks_for_source("qwen_work").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        let flash_db = dir.join(".harness/flash-cli/qwenwork/qwenwork.db");
        if flash_db.is_file() {
            sync_qwen_sqlite(db, &flash_db, &mut stats)?;
        }

        for entry in WalkDir::new(dir)
            .max_depth(4)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let lower = fname.to_ascii_lowercase();
            if lower.starts_with("agent-") || is_ignored_config_json(&lower) {
                continue;
            }
            let is_jsonl = lower.ends_with(".jsonl");
            let is_json = lower.ends_with(".json");
            if !is_jsonl && !is_json {
                continue;
            }
            stats.files_scanned += 1;
            let Some((mtime, size)) = file_mtime_and_size(path) else {
                continue;
            };
            let source_key = format!("qwen_work:{}", path.display());
            if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == mtime && wm.size == size)
            {
                stats.files_skipped += 1;
                continue;
            }

            let parsed = if is_jsonl {
                parse_workbuddy_file(path, "qwen_work")
            } else {
                parse_local_chat_json(path, "qwen_work", "qwen")
            };
            match parsed {
                Ok(events) => {
                    pending_events.extend(events);
                    pending_wms.push(make_watermark(
                        source_key,
                        "qwen_work",
                        path,
                        mtime,
                        size,
                        size,
                        0,
                    ));
                }
                Err(e) => {
                    stats.warnings.push(format!("{}: {e}", path.display()));
                }
            }
        }
    }

    flush_events_and_watermarks(db, &mut pending_events, &mut pending_wms, &mut stats)?;
    Ok(stats)
}

fn sync_qwen_sqlite(db: &MemoryDb, db_path: &Path, stats: &mut AdapterSyncStats) -> Result<()> {
    stats.files_scanned += 1;
    let Some((mtime, size)) = file_mtime_and_size(db_path) else {
        return Ok(());
    };
    let mut wal_os = db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let (wal_mtime, wal_size) = file_mtime_and_size(Path::new(&wal_os)).unwrap_or((0, 0));
    let combined_mtime = mtime.max(wal_mtime);
    let combined_size = size + wal_size;
    let source_key = format!("qwen_work-db:{}", db_path.display());
    let prev_wm = db.get_watermark(&source_key)?;
    if let Some(ref wm) = prev_wm {
        if wm.mtime == combined_mtime && wm.size == combined_size {
            stats.files_skipped += 1;
            return Ok(());
        }
    }
    let since_rowid = prev_wm.as_ref().map(|w| w.last_rowid).unwrap_or(0);

    let conn = match Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => {
            stats.warnings.push(format!("{}: {e}", db_path.display()));
            return Ok(());
        }
    };
    let _ = conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 3000;");
    let mut tables = HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'") {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for r in rows.flatten() {
                tables.insert(r);
            }
        }
    }
    if !tables.contains("session") || !tables.contains("message") || !tables.contains("part") {
        return Ok(());
    }

    let origin = db_path.to_string_lossy().into_owned();
    let mut stmt = conn.prepare(
        "SELECT p.rowid, p.id, p.session_id, p.time_created, p.data, m.data,
                COALESCE(s.directory,''), COALESCE(s.title,'')
         FROM part p
         JOIN message m ON m.id = p.message_id
         JOIN session s ON s.id = m.session_id
         WHERE p.rowid > ?1
         ORDER BY p.rowid ASC",
    )?;
    let mut events = Vec::new();
    let mut max_rowid = since_rowid;
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();
    let mut rows = stmt.query(params![since_rowid])?;
    while let Some(row) = rows.next()? {
        let rowid: i64 = row.get(0).unwrap_or(0);
        if rowid > max_rowid {
            max_rowid = rowid;
        }
        let part_id: String = row.get(1).unwrap_or_default();
        let sid: String = row.get(2).unwrap_or_default();
        let ts_ms: i64 = row.get(3).unwrap_or(0);
        let pdata: String = row.get(4).unwrap_or_default();
        let mdata: String = row.get(5).unwrap_or_default();
        let dir: String = row.get(6).unwrap_or_default();
        let title: String = row.get(7).unwrap_or_default();

        let role = serde_json::from_str::<Value>(&mdata)
            .ok()
            .and_then(|v| v.get("role").and_then(Value::as_str).map(str::to_ascii_lowercase))
            .unwrap_or_default();
        if !matches!(role.as_str(), "user" | "assistant") {
            continue;
        }
        let Ok(pv) = serde_json::from_str::<Value>(&pdata) else {
            continue;
        };
        if pv.get("type").and_then(Value::as_str) != Some("text") {
            continue;
        }
        let text = pv.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        let (project, project_path) =
            finalize_project_cached(&mut project_cache, &dir, "qwen_work");
        let (ts, ts_epoch) = normalize_timestamp(None, (ts_ms > 0).then_some(ts_ms));
        events.push(NewEvent {
            event_uid: make_uid("qwen_work", &sid, &part_id, text),
            source: "qwen_work".to_string(),
            session_id: sid,
            project,
            project_path,
            title,
            role,
            content: truncate_chars(text, 16_000),
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }
    drop(rows);
    if !events.is_empty() {
        apply_batch_stats(db, &events, stats)?;
    }
    save_file_watermark(
        db,
        &source_key,
        "qwen_work",
        db_path,
        combined_mtime,
        combined_size,
        0,
        max_rowid,
    )?;
    Ok(())
}

pub(crate) fn parse_local_chat_json(
    path: &Path,
    source: &str,
    assistant_alias: &str,
) -> Result<Vec<NewEvent>> {
    let raw = fs::read_to_string(path)?;
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Ok(Vec::new());
    };
    let obj = parsed.as_object();
    let list_opt = if let Some(arr) = parsed.as_array() {
        Some(arr)
    } else if let Some(m) = obj {
        m.get("messages")
            .or_else(|| m.get("history"))
            .or_else(|| m.get("turns"))
            .or_else(|| (source == "grok_bot").then(|| m.get("responses")).flatten())
            .and_then(Value::as_array)
    } else {
        None
    };
    let Some(list) = list_opt else {
        return Ok(Vec::new());
    };

    let session_id = obj
        .and_then(|m| {
            m.get("sessionId")
                .or_else(|| m.get("id"))
                .or_else(|| (source == "grok_bot").then(|| m.get("conversationId")).flatten())
                .and_then(Value::as_str)
        })
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(source)
                .to_string()
        });
    let title = obj
        .and_then(|m| m.get("title").or_else(|| m.get("name")).and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();
    let cwd = obj
        .and_then(|m| m.get("cwd").or_else(|| m.get("workspace")).and_then(Value::as_str))
        .unwrap_or("");
    let (project, project_path) = finalize_project(cwd, source);
    let origin = path.to_string_lossy().into_owned();
    let mut events = Vec::new();

    for (idx, item) in list.iter().enumerate() {
        let entry = if source == "grok_bot" {
            item.get("response")
                .filter(|v| v.is_object())
                .unwrap_or(item)
        } else {
            item
        };
        let role_raw = entry
            .get("role")
            .or_else(|| entry.get("sender"))
            .or_else(|| entry.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let role = if role_raw == "user" || role_raw == "human" {
            "user"
        } else if role_raw == "assistant" || role_raw == "model" || role_raw == assistant_alias {
            "assistant"
        } else {
            continue;
        };
        let content_val = entry
            .get("content")
            .or_else(|| entry.get("parts"))
            .or_else(|| entry.get("text"))
            .or_else(|| (source == "grok_bot").then(|| entry.get("message")).flatten());
        let Some(cv) = content_val else {
            continue;
        };
        let (content, tools) = extract_content_and_tools(cv);
        if content.trim().is_empty() {
            continue;
        }
        let key = entry
            .get("id")
            .or_else(|| entry.get("responseId"))
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| idx.to_string());
        let ts_str = entry
            .get("timestamp")
            .or_else(|| entry.get("createdAt"))
            .or_else(|| entry.get("created_at"))
            .and_then(Value::as_str);
        let ts_num = entry
            .get("timestamp")
            .or_else(|| entry.get("createdAt"))
            .or_else(|| entry.get("createTime"))
            .and_then(Value::as_i64);
        let (ts, ts_epoch) = normalize_timestamp(ts_str, ts_num);

        events.push(NewEvent {
            event_uid: make_uid(source, &session_id, &key, &content),
            source: source.to_string(),
            session_id: session_id.clone(),
            project: project.clone(),
            project_path: project_path.clone(),
            title: title.clone(),
            role: role.to_string(),
            content: truncate_chars(&content, 16_000),
            raw_tool_summary: tools,
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }

    Ok(events)
}
