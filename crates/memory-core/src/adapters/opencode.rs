use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;

use crate::adapters::{
    apply_batch_stats, file_mtime_and_size, finalize_project, make_uid, save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, truncate_chars};

/// Sync OpenCode sessions from `<opencode_db_path>` opened strictly READ-ONLY.
/// Auto-detects v2 (`session_v2` + `session_message`) and legacy v1 (`session`/`message`/`part`).
pub fn sync_opencode(db: &MemoryDb, opencode_db_path: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "opencode".to_string(),
        ..Default::default()
    };
    if !opencode_db_path.exists() {
        return Ok(stats);
    }
    stats.files_scanned += 1;

    let Some((mtime, size)) = file_mtime_and_size(opencode_db_path) else {
        return Ok(stats);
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
            return Ok(stats);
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
            return Ok(stats);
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
        return Ok(stats);
    };

    apply_batch_stats(db, &events, &mut stats)?;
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
    Ok(stats)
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

        let (project, project_path) = finalize_project(&directory, "opencode");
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
            let (project, project_path) = finalize_project(&directory, "opencode");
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
            let (project, project_path) = finalize_project(&directory, "opencode");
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
