use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, file_mtime_and_size, finalize_project, finalize_project_cached, make_uid,
    save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, truncate_chars};

/// Sync OpenCode sessions from `<opencode_db_path>` opened strictly READ-ONLY.
/// Auto-detects v2 (`session_v2` + `session_message`) and legacy v1 (`session`/`message`/`part`).
pub fn sync_opencode(db: &MemoryDb, opencode_db_path: &Path) -> Result<AdapterSyncStats> {
    sync_opencode_all(db, opencode_db_path, Path::new(""))
}

/// Sync OpenCode sessions from SQLite DB and legacy `storage/session/**/*.json` directory.
pub fn sync_opencode_all(
    db: &MemoryDb,
    opencode_db_path: &Path,
    storage_dir: &Path,
) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "opencode".to_string(),
        ..Default::default()
    };
    if opencode_db_path.exists() {
        sync_opencode_sqlite(db, opencode_db_path, &mut stats)?;
    }
    if !storage_dir.as_os_str().is_empty() && storage_dir.is_dir() {
        sync_opencode_storage(db, storage_dir, &mut stats)?;
    }
    Ok(stats)
}

fn sync_opencode_sqlite(
    db: &MemoryDb,
    opencode_db_path: &Path,
    stats: &mut AdapterSyncStats,
) -> Result<()> {
    stats.files_scanned += 1;

    let Some((mtime, size)) = file_mtime_and_size(opencode_db_path) else {
        return Ok(());
    };
    let mut wal_os = opencode_db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let wal_path = std::path::PathBuf::from(wal_os);
    let (wal_mtime, wal_size) = file_mtime_and_size(&wal_path).unwrap_or((0, 0));
    let combined_mtime = mtime.max(wal_mtime);
    let combined_size = size + wal_size;
    let source_key = format!("opencode:{}", opencode_db_path.display());
    let prev_wm = db.get_watermark(&source_key)?;
    if let Some(ref wm) = prev_wm {
        if wm.mtime == combined_mtime && wm.size == combined_size {
            stats.files_skipped += 1;
            return Ok(());
        }
    }
    let last_rowid = prev_wm.as_ref().map(|w| w.last_rowid).unwrap_or(0);

    let ro_conn = match Connection::open_with_flags(
        opencode_db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => {
            stats.warnings.push(format!("cannot open opencode db read-only: {e}"));
            return Ok(());
        }
    };
    let _ = ro_conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 3000;");

    let tables = list_tables(&ro_conn)?;
    let origin = opencode_db_path.to_string_lossy().into_owned();

    let (events, new_last_rowid) = if tables.contains("session_v2") && tables.contains("session_message") {
        read_opencode_v2(&ro_conn, &origin, last_rowid)?
    } else if tables.contains("session") && tables.contains("message") {
        read_opencode_v1(&ro_conn, &origin, tables.contains("part"), last_rowid)?
    } else {
        stats.warnings.push("unrecognized opencode schema".to_string());
        return Ok(());
    };

    apply_batch_stats(db, &events, stats)?;
    save_file_watermark(
        db,
        &source_key,
        "opencode",
        opencode_db_path,
        combined_mtime,
        combined_size,
        0,
        new_last_rowid,
    )?;
    Ok(())
}

fn list_tables(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut set = HashSet::new();
    for r in rows {
        set.insert(r?);
    }
    Ok(set)
}

fn read_opencode_v2(conn: &Connection, origin: &str, since_rowid: i64) -> Result<(Vec<NewEvent>, i64)> {
    let mut stmt = conn.prepare(
        "SELECT m.rowid, m.id, m.session_id, m.type, m.time_created, m.data,
                COALESCE(s.directory, ''), COALESCE(s.title, '')
         FROM session_message m
         JOIN session_v2 s ON s.id = m.session_id
         WHERE m.type IN ('user', 'assistant', 'compaction')
           AND m.rowid > ?1
         ORDER BY m.rowid ASC",
    )?;

    let mut events = Vec::new();
    let mut max_rowid = since_rowid;
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    let mut rows = stmt.query(params![since_rowid])?;
    while let Some(row) = rows.next()? {
        let rowid: i64 = row.get(0)?;
        if rowid > max_rowid {
            max_rowid = rowid;
        }
        let msg_id: String = row.get(1)?;
        let session_id: String = row.get(2)?;
        let msg_type: String = row.get(3)?;
        let time_created: i64 = row.get(4)?;
        let data_str: String = row.get(5)?;
        let directory: String = row.get(6)?;
        let title: String = row.get(7)?;

        let Ok(data) = serde_json::from_str::<Value>(&data_str) else {
            continue;
        };

        let (role, content, tools) = match msg_type.as_str() {
            "user" => {
                let text = data
                    .get("text")
                    .or_else(|| data.get("metadata").and_then(|m| m.get("displayText")))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                ("user".to_string(), text, String::new())
            }
            "assistant" => {
                let mut texts = Vec::new();
                let mut tool_names = Vec::new();
                if let Some(items) = data.get("content").and_then(Value::as_array) {
                    for item in items {
                        let Some(obj) = item.as_object() else {
                            continue;
                        };
                        match obj.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text" => {
                                if let Some(t) = obj.get("text").and_then(Value::as_str) {
                                    let tr = t.trim();
                                    if !tr.is_empty() {
                                        texts.push(tr.to_string());
                                    }
                                }
                            }
                            "tool" => {
                                let name = obj
                                    .get("tool")
                                    .or_else(|| obj.get("name"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("tool");
                                tool_names.push(name.to_string());
                            }
                            _ => {}
                        }
                    }
                }
                (
                    "assistant".to_string(),
                    texts.join("\n"),
                    tool_names.join(", "),
                )
            }
            "compaction" => {
                let summary = data
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                ("summary".to_string(), summary, String::new())
            }
            _ => continue,
        };

        if content.is_empty() && tools.is_empty() {
            continue;
        }
        let final_content = if content.is_empty() {
            format!("[tools: {tools}]")
        } else {
            content
        };

        let (project, project_path) =
            finalize_project_cached(&mut project_cache, &directory, "opencode");
        let (ts, ts_epoch) = normalize_timestamp(None, Some(time_created));
        events.push(NewEvent {
            event_uid: make_uid("opencode", &session_id, &msg_id, &final_content),
            source: "opencode".to_string(),
            session_id,
            project,
            project_path,
            title,
            role,
            content: final_content,
            raw_tool_summary: tools,
            ts,
            ts_epoch,
            origin_path: origin.to_string(),
            meta_json: "{}".to_string(),
        });
    }

    Ok((events, max_rowid))
}

fn read_opencode_v1(
    conn: &Connection,
    origin: &str,
    has_part: bool,
    since_rowid: i64,
) -> Result<(Vec<NewEvent>, i64)> {
    let mut events = Vec::new();
    let mut max_rowid = since_rowid;
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    if has_part {
        let mut stmt = conn.prepare(
            "SELECT p.rowid, p.id, m.session_id, m.time_created, m.data, p.data,
                    COALESCE(s.directory, ''), COALESCE(s.title, '')
             FROM part p
             JOIN message m ON m.id = p.message_id
             JOIN session s ON s.id = m.session_id
             WHERE p.rowid > ?1
             ORDER BY p.rowid ASC",
        )?;
        let mut rows = stmt.query(params![since_rowid])?;
        while let Some(row) = rows.next()? {
            let rowid: i64 = row.get(0)?;
            if rowid > max_rowid {
                max_rowid = rowid;
            }
            let part_id: String = row.get(1)?;
            let session_id: String = row.get(2)?;
            let time_created: i64 = row.get(3)?;
            let msg_data_str: String = row.get(4)?;
            let part_data_str: String = row.get(5)?;
            let directory: String = row.get(6)?;
            let title: String = row.get(7)?;

            let role = serde_json::from_str::<Value>(&msg_data_str)
                .ok()
                .and_then(|v| v.get("role").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| "assistant".to_string());
            if !matches!(role.as_str(), "user" | "assistant") {
                continue;
            }

            let Ok(pdata) = serde_json::from_str::<Value>(&part_data_str) else {
                continue;
            };
            let ptype = pdata.get("type").and_then(Value::as_str).unwrap_or("");
            let (content, tools) = match ptype {
                "text" => {
                    let t = pdata
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    (t, String::new())
                }
                "tool" => {
                    let tool_name = pdata
                        .get("tool")
                        .and_then(Value::as_str)
                        .unwrap_or("tool");
                    (format!("[tool: {tool_name}]"), tool_name.to_string())
                }
                _ => continue,
            };
            if content.is_empty() {
                continue;
            }
            let (project, project_path) =
            finalize_project_cached(&mut project_cache, &directory, "opencode");
            let (ts, ts_epoch) = normalize_timestamp(None, Some(time_created));
            events.push(NewEvent {
                event_uid: make_uid("opencode", &session_id, &part_id, &content),
                source: "opencode".to_string(),
                session_id,
                project,
                project_path,
                title,
                role,
                content: truncate_chars(&content, 16_000),
                raw_tool_summary: tools,
                ts,
                ts_epoch,
                origin_path: origin.to_string(),
                meta_json: "{}".to_string(),
            });
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT m.rowid, m.id, m.session_id, m.time_created, m.data,
                    COALESCE(s.directory, ''), COALESCE(s.title, '')
             FROM message m
             JOIN session s ON s.id = m.session_id
             WHERE m.rowid > ?1
             ORDER BY m.rowid ASC",
        )?;
        let mut rows = stmt.query(params![since_rowid])?;
        while let Some(row) = rows.next()? {
            let rowid: i64 = row.get(0)?;
            if rowid > max_rowid {
                max_rowid = rowid;
            }
            let msg_id: String = row.get(1)?;
            let session_id: String = row.get(2)?;
            let time_created: i64 = row.get(3)?;
            let data_str: String = row.get(4)?;
            let directory: String = row.get(5)?;
            let title: String = row.get(6)?;
            let Ok(v) = serde_json::from_str::<Value>(&data_str) else {
                continue;
            };
            let role = v
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("assistant")
                .to_string();
            if !matches!(role.as_str(), "user" | "assistant") {
                continue;
            }
            let content = v
                .get("content")
                .or_else(|| v.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if content.is_empty() {
                continue;
            }
            let (project, project_path) =
            finalize_project_cached(&mut project_cache, &directory, "opencode");
            let (ts, ts_epoch) = normalize_timestamp(None, Some(time_created));
            events.push(NewEvent {
                event_uid: make_uid("opencode", &session_id, &msg_id, &content),
                source: "opencode".to_string(),
                session_id,
                project,
                project_path,
                title,
                role,
                content,
                raw_tool_summary: String::new(),
                ts,
                ts_epoch,
                origin_path: origin.to_string(),
                meta_json: "{}".to_string(),
            });
        }
    }

    Ok((events, max_rowid))
}

fn sync_opencode_storage(
    db: &MemoryDb,
    storage_dir: &Path,
    stats: &mut AdapterSyncStats,
) -> Result<()> {
    let session_root = storage_dir.join("session");
    if !session_root.is_dir() {
        return Ok(());
    }
    let message_root = storage_dir.join("message");
    let part_root = storage_dir.join("part");
    let watermarks = db.list_watermarks_for_source("opencode").unwrap_or_default();

    for entry in WalkDir::new(&session_root)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("opencode-json:{}", path.display());
        let stem_sid = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        // Fast pre-check using watermark + filename stem dir before reading/JSON-parsing session file.
        if let Some(wm) = watermarks.get(&source_key) {
            let stem_msg_dir = message_root.join(&stem_sid);
            if wm.mtime == mtime && wm.size == size && !stem_msg_dir.is_dir() {
                stats.files_skipped += 1;
                continue;
            }
            if !stem_sid.is_empty() && stem_msg_dir.is_dir() {
                let (dm, cnt) = read_dir_mtime_and_count(&stem_msg_dir);
                let cm = mtime.max(dm);
                let cs = size + cnt;
                if wm.mtime == cm && wm.size == cs {
                    stats.files_skipped += 1;
                    continue;
                }
            }
        }
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let session_id = meta
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if stem_sid.is_empty() {
                    "opencode-session".to_string()
                } else {
                    stem_sid.clone()
                }
            });

        // Incorporate split message dir mtime/count into watermark so new turns trigger resync.
        let msg_dir = message_root.join(&session_id);
        let (msg_mtime, msg_cnt) = if msg_dir.is_dir() {
            read_dir_mtime_and_count(&msg_dir)
        } else {
            (0, 0)
        };
        let combined_mtime = mtime.max(msg_mtime);
        let combined_size = size + msg_cnt;
        if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == combined_mtime && wm.size == combined_size)
        {
            stats.files_skipped += 1;
            continue;
        }

        let directory = meta
            .get("directory")
            .or_else(|| meta.get("cwd"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let title = meta
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let (project, project_path) = finalize_project(directory, "opencode");
        let origin = path.to_string_lossy().into_owned();
        let fallback_ts = meta
            .get("time")
            .and_then(|t| t.get("created").or_else(|| t.get("updated")))
            .and_then(Value::as_i64);

        let mut events = Vec::new();
        if let Some(inline) = meta.get("messages").and_then(Value::as_array) {
            for (idx, m) in inline.iter().enumerate() {
                let role = m
                    .get("role")
                    .or_else(|| m.get("info").and_then(|i| i.get("role")))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !matches!(role.as_str(), "user" | "assistant") {
                    continue;
                }
                let content = extract_opencode_json_text(m);
                if content.is_empty() {
                    continue;
                }
                let key = m
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("m-{idx}"));
                let ts_ms = m
                    .get("time")
                    .and_then(|t| t.get("created"))
                    .and_then(Value::as_i64)
                    .or(fallback_ts);
                let (ts, ts_epoch) = normalize_timestamp(None, ts_ms);
                events.push(NewEvent {
                    event_uid: make_uid("opencode", &session_id, &key, &content),
                    source: "opencode".to_string(),
                    session_id: session_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: title.clone(),
                    role,
                    content: truncate_chars(&content, 16_000),
                    raw_tool_summary: String::new(),
                    ts,
                    ts_epoch,
                    origin_path: origin.clone(),
                    meta_json: "{}".to_string(),
                });
            }
        } else if msg_dir.is_dir() {
            let mut msg_records: Vec<(i64, String, Value)> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&msg_dir) {
                for f in rd.filter_map(|e| e.ok()) {
                    let mp = f.path();
                    if !mp.is_file() || mp.extension().and_then(|s| s.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(mraw) = std::fs::read_to_string(&mp) else {
                        continue;
                    };
                    let Ok(mval) = serde_json::from_str::<Value>(&mraw) else {
                        continue;
                    };
                    let sort_ts = mval
                        .get("time")
                        .and_then(|t| t.get("created"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let fname = mp
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string();
                    msg_records.push((sort_ts, fname, mval));
                }
            }
            msg_records.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            for (sort_ts, fname, mval) in msg_records {
                let role = mval
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !matches!(role.as_str(), "user" | "assistant") {
                    continue;
                }
                let msg_id = mval
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| fname.trim_end_matches(".json"))
                    .to_string();
                let mut content = extract_opencode_json_text(&mval);
                let mut tools = Vec::new();
                let pdir = part_root.join(&msg_id);
                if pdir.is_dir() {
                    let mut parts: Vec<(String, Value)> = Vec::new();
                    if let Ok(prd) = std::fs::read_dir(&pdir) {
                        for pf in prd.filter_map(|e| e.ok()) {
                            let pp = pf.path();
                            if !pp.is_file() || pp.extension().and_then(|s| s.to_str()) != Some("json")
                            {
                                continue;
                            }
                            if let Ok(praw) = std::fs::read_to_string(&pp) {
                                if let Ok(pval) = serde_json::from_str::<Value>(&praw) {
                                    let pkey = pp
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("")
                                        .to_string();
                                    parts.push((pkey, pval));
                                }
                            }
                        }
                    }
                    parts.sort_by(|a, b| a.0.cmp(&b.0));
                    let mut ptexts = Vec::new();
                    for (_, pval) in parts {
                        match pval.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text" => {
                                if let Some(t) = pval.get("text").and_then(Value::as_str) {
                                    if !t.trim().is_empty() {
                                        ptexts.push(t.trim().to_string());
                                    }
                                }
                            }
                            "tool" => {
                                if let Some(tn) = pval.get("tool").and_then(Value::as_str) {
                                    tools.push(tn.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                    if !ptexts.is_empty() {
                        content = ptexts.join("\n");
                    }
                }
                if content.is_empty() {
                    continue;
                }
                let (ts, ts_epoch) =
                    normalize_timestamp(None, if sort_ts > 0 { Some(sort_ts) } else { fallback_ts });
                events.push(NewEvent {
                    event_uid: make_uid("opencode", &session_id, &msg_id, &content),
                    source: "opencode".to_string(),
                    session_id: session_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: title.clone(),
                    role,
                    content: truncate_chars(&content, 16_000),
                    raw_tool_summary: tools.join(", "),
                    ts,
                    ts_epoch,
                    origin_path: origin.clone(),
                    meta_json: "{}".to_string(),
                });
            }
        }

        if !events.is_empty() {
            apply_batch_stats(db, &events, stats)?;
        }
        save_file_watermark(
            db,
            &source_key,
            "opencode",
            path,
            combined_mtime,
            combined_size,
            0,
            0,
        )?;
    }
    Ok(())
}

fn read_dir_mtime_and_count(dir: &Path) -> (i64, i64) {
    let dm = file_mtime_and_size(dir).map(|(m, _)| m).unwrap_or(0);
    let mut max_m = dm;
    let mut count = 0i64;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for f in rd.filter_map(|e| e.ok()) {
            count += 1;
            if let Some((fm, _)) = file_mtime_and_size(&f.path()) {
                if fm > max_m {
                    max_m = fm;
                }
            }
        }
    }
    (max_m, count)
}

fn extract_opencode_json_text(val: &Value) -> String {
    if let Some(s) = val.get("content").and_then(Value::as_str) {
        return s.trim().to_string();
    }
    if let Some(s) = val.get("text").and_then(Value::as_str) {
        return s.trim().to_string();
    }
    if let Some(arr) = val
        .get("parts")
        .or_else(|| val.get("content"))
        .and_then(Value::as_array)
    {
        let mut texts = Vec::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                if !t.trim().is_empty() {
                    texts.push(t.trim().to_string());
                }
            }
        }
        return texts.join("\n");
    }
    String::new()
}
