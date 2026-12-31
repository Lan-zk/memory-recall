use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project,
    finalize_project_cached, flush_events_and_watermarks, make_uid, make_watermark,
    save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::{
    is_subagent_session_id, is_synthetic_user_text, normalize_timestamp, truncate_chars,
};

const ZCODE_SQLITE_BATCH: i64 = 4000;

/// Sync ZCode sessions from `<zcode_db_path>` (SQLite WAL `session`/`message`/`part`)
/// and any legacy JSONL files under `<zcode_sessions_dir>`.
/// Gracefully returns empty stats when neither exists.
pub fn sync_zcode(
    db: &MemoryDb,
    zcode_db_path: &Path,
    sessions_dir: &Path,
) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "zcode".to_string(),
        ..Default::default()
    };

    if zcode_db_path.is_file() {
        sync_zcode_sqlite(db, zcode_db_path, &mut stats)?;
    }

    if sessions_dir.exists() {
        sync_zcode_jsonl(db, sessions_dir, &mut stats)?;
    }

    Ok(stats)
}

fn sync_zcode_sqlite(db: &MemoryDb, db_path: &Path, stats: &mut AdapterSyncStats) -> Result<()> {
    stats.files_scanned += 1;
    let source_key = format!("zcode-db:{}", db_path.display());
    let prev_wm = db.get_watermark(&source_key)?;
    let (mtime, size) = file_mtime_and_size(db_path).unwrap_or((0, 0));
    let mut since_rowid = prev_wm.as_ref().map(|w| w.last_rowid).unwrap_or(0);

    // Check WAL mtime/size as well so active sessions are picked up incrementally.
    let wal_path = db_path.with_extension("sqlite-wal");
    let (wal_mtime, wal_size) = file_mtime_and_size(&wal_path).unwrap_or((0, 0));
    let combined_mtime = mtime.max(wal_mtime);
    let combined_size = size + wal_size;
    if let Some(ref wm) = prev_wm {
        if wm.mtime == combined_mtime && wm.size == combined_size {
            stats.files_skipped += 1;
            return Ok(());
        }
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = match Connection::open_with_flags(db_path, flags) {
        Ok(c) => c,
        Err(e) => {
            stats
                .warnings
                .push(format!("{}: open read-only failed: {e}", db_path.display()));
            return Ok(());
        }
    };
    let _ = conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 3000;");

    let has_table = |name: &str| -> bool {
        conn.query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
            params![name],
            |_| Ok(()),
        )
        .is_ok()
    };
    if has_table("session") && has_table("message") && has_table("part") {
        // Primary modern schema (session/message/part).
    } else if has_table("messages")
        || has_table("chat_messages")
        || has_table("turns")
        || has_table("session_messages")
    {
        sync_zcode_generic_tables(db, &conn, db_path, &source_key, combined_mtime, combined_size, stats)?;
        return Ok(());
    } else {
        stats.warnings.push(format!(
            "{}: missing session/message/part tables",
            db_path.display()
        ));
        return Ok(());
    }

    let origin = db_path.to_string_lossy().into_owned();
    let mut sess_cols: Vec<String> = Vec::new();
    if let Ok(mut cstmt) = conn.prepare("PRAGMA table_info(session)") {
        if let Ok(crows) = cstmt.query_map([], |row| row.get::<_, String>(1)) {
            for c in crows.flatten() {
                sess_cols.push(c);
            }
        }
    }
    let parent_expr = if sess_cols.iter().any(|c| c == "parent_id") {
        "COALESCE(s.parent_id, '')"
    } else {
        "''"
    };
    let task_expr = if sess_cols.iter().any(|c| c == "task_type") {
        "COALESCE(s.task_type, '')"
    } else {
        "''"
    };
    let sql = format!(
        "SELECT p.rowid, p.id, p.session_id, p.time_created, p.data,
                m.time_created, m.data,
                COALESCE(NULLIF(s.directory, ''), COALESCE(s.path, '')),
                COALESCE(s.title, ''),
                json_extract(m.data, '$.semantics.origin'),
                {parent_expr}, {task_expr}
         FROM part p
         JOIN message m ON m.id = p.message_id
         JOIN session s ON s.id = m.session_id
         WHERE p.rowid > ?1 AND s.time_deleted IS NULL
         ORDER BY p.rowid ASC
         LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql)?;

    loop {
        let mut batch = Vec::new();
        let mut fetched = 0i64;
        let mut max_rowid = since_rowid;

        let mut rows = stmt.query(params![since_rowid, ZCODE_SQLITE_BATCH])?;
        while let Some(row) = rows.next()? {
            fetched += 1;
            let rowid: i64 = row.get(0)?;
            if rowid > max_rowid {
                max_rowid = rowid;
            }
            let part_id: String = row.get(1)?;
            let session_id: String = row.get(2)?;
            let part_ts: Option<i64> = row.get(3).ok();
            let part_data_str: String = row.get(4)?;
            let msg_ts: Option<i64> = row.get(5).ok();
            let msg_data_str: String = row.get(6)?;
            let directory: String = row.get(7)?;
            let title: String = row.get(8)?;
            let semantics_origin: Option<String> = row.get(9).ok();
            let parent_session_id: String = row.get(10).unwrap_or_default();
            let task_type: String = row.get(11).unwrap_or_default();
            let is_subagent = task_type.trim().eq_ignore_ascii_case("subagent_child")
                || is_subagent_session_id(&session_id);
            let meta_json = if is_subagent {
                serde_json::json!({
                    "is_subagent": true,
                    "parent_session_id": parent_session_id.trim(),
                })
                .to_string()
            } else {
                "{}".to_string()
            };

            let msg_doc = serde_json::from_str::<Value>(&msg_data_str).ok();
            let msg_role = msg_doc
                .as_ref()
                .and_then(|v| v.get("role").and_then(Value::as_str).map(str::to_ascii_lowercase))
                .unwrap_or_default();
            if !matches!(msg_role.as_str(), "user" | "assistant") {
                continue;
            }
            let real_user_row = match semantics_origin
                .as_deref()
                .map(str::trim)
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("real_user") => true,
                Some("agent_runtime") | Some("system") => false,
                _ => true,
            };

            let Ok(pdata) = serde_json::from_str::<Value>(&part_data_str) else {
                continue;
            };
            if pdata.get("synthetic").and_then(Value::as_bool).unwrap_or(false)
                || pdata.get("ignored").and_then(Value::as_bool).unwrap_or(false)
            {
                continue;
            }
            let ptype = pdata.get("type").and_then(Value::as_str).unwrap_or("");
            let (role, content, tools) = match ptype {
                "text" => {
                    let text = pdata
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if text.is_empty() {
                        continue;
                    }
                    if msg_role == "user"
                        && (!real_user_row || is_synthetic_user_text(text))
                    {
                        continue;
                    }
                    (msg_role, truncate_chars(text, 16_000), String::new())
                }
                "tool" => {
                    let tool_name = pdata
                        .get("tool")
                        .or_else(|| pdata.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("tool");
                    let state_title = pdata
                        .get("state")
                        .and_then(|s| s.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let summary = if !state_title.is_empty()
                        && !state_title.eq_ignore_ascii_case(tool_name)
                    {
                        format!("{tool_name}: {}", truncate_chars(state_title, 120))
                    } else {
                        tool_name.to_string()
                    };
                    ("tool".to_string(), format!("[tool: {summary}]"), summary)
                }
                // Skip reasoning, step-start, step-finish, and metadata parts
                _ => continue,
            };

            let (project, project_path) = finalize_project(&directory, "zcode");
            let (ts, ts_epoch) = normalize_timestamp(None, part_ts.or(msg_ts));

            batch.push(NewEvent {
                event_uid: make_uid("zcode", &session_id, &part_id, &content),
                source: "zcode".to_string(),
                session_id,
                project,
                project_path,
                title,
                role,
                content,
                raw_tool_summary: tools,
                ts,
                ts_epoch,
                origin_path: origin.clone(),
                meta_json,
            });
        }
        drop(rows);

        if !batch.is_empty() {
            apply_batch_stats(db, &batch, stats)?;
        }
        if max_rowid > since_rowid {
            since_rowid = max_rowid;
        }
        if fetched < ZCODE_SQLITE_BATCH {
            break;
        }
    }

    save_file_watermark(
        db,
        &source_key,
        "zcode",
        db_path,
        combined_mtime,
        combined_size,
        0,
        since_rowid,
    )?;
    Ok(())
}

fn first_existing_table(conn: &Connection, candidates: &[&str]) -> Option<String> {
    for name in candidates {
        let found = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND lower(name)=?1",
                params![name.to_ascii_lowercase()],
                |_| Ok(()),
            )
            .is_ok();
        if found {
            return Some((*name).to_string());
        }
    }
    None
}

fn table_columns(conn: &Connection, table: &str) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    let sql = format!("SELECT name FROM pragma_table_info('{table}')");
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for r in rows.flatten() {
                set.insert(r);
            }
        }
    }
    set
}

fn first_col<'a>(cols: &std::collections::HashSet<String>, candidates: &[&'a str]) -> Option<&'a str> {
    candidates.iter().copied().find(|c| cols.contains(*c))
}

fn val_to_string(v: rusqlite::types::Value) -> String {
    match v {
        rusqlite::types::Value::Text(s) => s,
        rusqlite::types::Value::Integer(i) => i.to_string(),
        rusqlite::types::Value::Real(f) => f.to_string(),
        _ => String::new(),
    }
}

fn val_to_ts(v: rusqlite::types::Value) -> (String, i64) {
    match v {
        rusqlite::types::Value::Integer(i) => normalize_timestamp(None, Some(i)),
        rusqlite::types::Value::Real(f) => normalize_timestamp(None, Some(f as i64)),
        rusqlite::types::Value::Text(s) => {
            if let Ok(n) = s.trim().parse::<i64>() {
                normalize_timestamp(None, Some(n))
            } else {
                normalize_timestamp(Some(s.trim()), None)
            }
        }
        _ => normalize_timestamp(None, None),
    }
}

fn extract_zcode_generic_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if let Some(obj) = val.as_object() {
                for key in ["content", "text", "parts"] {
                    if let Some(cv) = obj.get(key) {
                        let (t, _) = extract_content_and_tools(cv);
                        if !t.is_empty() {
                            return t;
                        }
                    }
                }
            } else {
                let (t, _) = extract_content_and_tools(&val);
                if !t.is_empty() {
                    return t;
                }
            }
        }
    }
    trimmed.to_string()
}

/// Fallback reader for older/alternate ZCode SQLite schemas (`sessions`/`conversations`/`chats`
/// + `messages`/`chat_messages`/`turns`/`session_messages`).
fn sync_zcode_generic_tables(
    db: &MemoryDb,
    conn: &Connection,
    db_path: &Path,
    source_key: &str,
    combined_mtime: i64,
    combined_size: i64,
    stats: &mut AdapterSyncStats,
) -> Result<()> {
    let Some(msg_table) =
        first_existing_table(conn, &["messages", "chat_messages", "turns", "session_messages"])
    else {
        return Ok(());
    };
    let msg_cols = table_columns(conn, &msg_table);
    let Some(sess_col) =
        first_col(&msg_cols, &["session_id", "conversation_id", "chat_id", "thread_id"])
    else {
        return Ok(());
    };
    let Some(role_col) = first_col(&msg_cols, &["role", "sender", "author", "type"]) else {
        return Ok(());
    };
    let Some(text_col) = first_col(&msg_cols, &["content", "text", "body", "message", "parts"])
    else {
        return Ok(());
    };
    let id_col = first_col(&msg_cols, &["id", "message_id", "uuid"]);
    let ts_col = first_col(&msg_cols, &["created_at", "createdAt", "timestamp", "updated_at"]);
    let order_col = first_col(
        &msg_cols,
        &["seq", "sequence", "ordinal", "idx", "id", "created_at", "createdAt", "timestamp"],
    );

    let mut meta: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    if let Some(sess_table) = first_existing_table(conn, &["sessions", "conversations", "chats"]) {
        let scols = table_columns(conn, &sess_table);
        if let Some(sid_col) = first_col(&scols, &["id", "session_id", "conversation_id", "uuid"]) {
            let title_col = first_col(&scols, &["title", "name", "summary"]);
            let cwd_col = first_col(
                &scols,
                &["cwd", "workspace", "workspace_cwd", "project_path", "directory"],
            );
            let sql = format!(
                "SELECT \"{sid_col}\", {}, {} FROM \"{sess_table}\"",
                title_col.map(|c| format!("\"{c}\"")).unwrap_or_else(|| "''".into()),
                cwd_col.map(|c| format!("\"{c}\"")).unwrap_or_else(|| "''".into()),
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        val_to_string(r.get::<_, rusqlite::types::Value>(0)?),
                        val_to_string(r.get::<_, rusqlite::types::Value>(1)?),
                        val_to_string(r.get::<_, rusqlite::types::Value>(2)?),
                    ))
                }) {
                    for row in rows.flatten() {
                        meta.insert(row.0.trim().to_string(), (row.1.trim().to_string(), row.2.trim().to_string()));
                    }
                }
            }
        }
    }

    let select_id = id_col.map(|c| format!("\"{c}\"")).unwrap_or_else(|| "''".into());
    let select_ts = ts_col.map(|c| format!("\"{c}\"")).unwrap_or_else(|| "NULL".into());
    let order_sql = order_col
        .map(|c| format!(" ORDER BY \"{c}\""))
        .unwrap_or_default();
    let sql = format!(
        "SELECT \"{sess_col}\", \"{role_col}\", \"{text_col}\", {select_id}, {select_ts} FROM \"{msg_table}\"{order_sql}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let origin = db_path.to_string_lossy().into_owned();
    let mut events = Vec::new();
    let mut idx = 0usize;
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();
    while let Some(row) = rows.next()? {
        idx += 1;
        let sid = val_to_string(row.get(0)?).trim().to_string();
        if sid.is_empty() {
            continue;
        }
        let raw_role = val_to_string(row.get(1)?).to_ascii_lowercase();
        let role = match raw_role.as_str() {
            "human" | "user" => "user",
            "assistant" | "model" | "ai" => "assistant",
            _ => continue,
        };
        let raw_text = val_to_string(row.get(2)?);
        let content = extract_zcode_generic_text(&raw_text);
        if content.trim().is_empty() {
            continue;
        }
        let mid = val_to_string(row.get(3)?);
        let key = if mid.trim().is_empty() {
            format!("row-{idx}")
        } else {
            mid
        };
        let (ts, ts_epoch) = val_to_ts(row.get(4)?);
        let (title, cwd) = meta
            .get(&sid)
            .cloned()
            .unwrap_or_else(|| (String::new(), String::new()));
        let (project, project_path) = finalize_project_cached(&mut project_cache, &cwd, "zcode");
        events.push(NewEvent {
            event_uid: make_uid("zcode", &sid, &key, &content),
            source: "zcode".to_string(),
            session_id: sid,
            project,
            project_path,
            title,
            role: role.to_string(),
            content: truncate_chars(&content, 16_000),
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }
    if !events.is_empty() {
        apply_batch_stats(db, &events, stats)?;
    }
    save_file_watermark(
        db,
        source_key,
        "zcode",
        db_path,
        combined_mtime,
        combined_size,
        0,
        idx as i64,
    )?;
    Ok(())
}

fn sync_zcode_jsonl(db: &MemoryDb, sessions_dir: &Path, stats: &mut AdapterSyncStats) -> Result<()> {
    let watermarks = db.list_watermarks_for_source("zcode").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for entry in WalkDir::new(sessions_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("zcode:{}", path.display());
        if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == mtime && wm.size == size) {
            stats.files_skipped += 1;
            continue;
        }

        match parse_zcode_file(path) {
            Ok(events) => {
                pending_events.extend(events);
                pending_wms.push(make_watermark(
                    source_key,
                    "zcode",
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
    flush_events_and_watermarks(db, &mut pending_events, &mut pending_wms, stats)?;
    Ok(())
}

fn parse_zcode_file(path: &Path) -> Result<Vec<NewEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("zcode-session")
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();

    let mut events = Vec::new();
    let mut title = String::new();
    let mut cwd = String::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    for (line_idx, line) in reader.lines().enumerate() {
        let line = match line {
            Ok(l) => l,
            Err(_) => continue,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(c) = obj.get("cwd").and_then(Value::as_str) {
            if !c.is_empty() {
                cwd = c.to_string();
            }
        }
        if let Some(t) = obj.get("title").and_then(Value::as_str) {
            if !t.trim().is_empty() {
                title = t.trim().to_string();
            }
        }
        let raw_role = obj
            .get("role")
            .or_else(|| obj.get("message").and_then(|m| m.get("role")))
            .or_else(|| obj.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(raw_role.as_str(), "user" | "assistant") {
            continue;
        }
        let content_val = obj
            .get("content")
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("message").and_then(|m| m.get("content")));
        let Some(cv) = content_val else {
            continue;
        };
        let (content, tools) = extract_content_and_tools(cv);
        if content.trim().is_empty() && tools.trim().is_empty() {
            continue;
        }
        if raw_role == "user" && is_synthetic_user_text(&content) {
            continue;
        }
        let (role, final_content) = if content.trim().is_empty() {
            ("tool".to_string(), format!("[tool: {tools}]"))
        } else {
            (raw_role, content)
        };
        let session_id = obj
            .get("session_id")
            .or_else(|| obj.get("sessionId"))
            .and_then(Value::as_str)
            .unwrap_or(&fallback_sid)
            .to_string();
        let (project, project_path) = finalize_project_cached(&mut project_cache, &cwd, "zcode");
        let ts_raw = obj
            .get("timestamp")
            .or_else(|| obj.get("ts"))
            .and_then(Value::as_str);
        let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
        let key = obj
            .get("id")
            .or_else(|| obj.get("uuid"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("line-{line_idx}"));

        events.push(NewEvent {
            event_uid: make_uid("zcode", &session_id, &key, &final_content),
            source: "zcode".to_string(),
            session_id,
            project,
            project_path,
            title: title.clone(),
            role,
            content: final_content,
            raw_tool_summary: tools,
            ts,
            ts_epoch,
            origin_path: origin_path.clone(),
            meta_json: "{}".to_string(),
        });
    }
    Ok(events)
}
