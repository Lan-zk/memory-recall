use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project, make_uid,
    save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, truncate_chars};

fn is_valid_hermes_profile(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    if !matches!(bytes[0], b'a'..=b'z' | b'0'..=b'9') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// Resolve Hermes active `state.db` honoring `HERMES_HOME`, `HERMES_DATA_DIR_SUFFIX`,
/// Windows `%LOCALAPPDATA%/hermes`, and `<root>/active_profile`.
pub fn resolve_hermes_db_path(home: &Path) -> PathBuf {
    let env_home = std::env::var("HERMES_HOME").unwrap_or_default();
    let suffix = std::env::var("HERMES_DATA_DIR_SUFFIX").unwrap_or_default();
    if suffix.contains('/') || suffix.contains('\\') {
        return home.join(".hermes/state.db");
    }

    let mut root = if !env_home.trim().is_empty() {
        let trimmed = env_home.trim();
        if let Some(rest) = trimmed.strip_prefix("~/") {
            home.join(rest)
        } else {
            PathBuf::from(trimmed)
        }
    } else {
        let dot_root = home.join(format!(".hermes{suffix}"));
        if cfg!(target_os = "windows") {
            if let Some(local) = dirs::data_local_dir() {
                let native = local.join(format!("hermes{suffix}"));
                if native.exists() || !dot_root.join("state.db").is_file() {
                    native
                } else {
                    dot_root
                }
            } else {
                dot_root
            }
        } else {
            dot_root
        }
    };

    let is_in_profiles = root
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        == Some("profiles");
    if !is_in_profiles {
        if let Ok(raw) = fs::read_to_string(root.join("active_profile")) {
            let name = raw
                .trim_start_matches('\u{feff}')
                .trim()
                .to_ascii_lowercase();
            if !name.is_empty() && name != "default" && is_valid_hermes_profile(&name) {
                root = root.join("profiles").join(name);
            }
        }
    }
    root.join("state.db")
}

pub(crate) fn hermes_profile_name(db_path: &Path) -> String {
    if let Some(dir) = db_path.parent() {
        if let Some(grandparent) = dir.parent() {
            if grandparent.file_name().and_then(|s| s.to_str()) == Some("profiles") {
                if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
                    return name.to_string();
                }
            }
        }
    }
    "default".to_string()
}

fn table_cols(conn: &Connection, table: &str) -> HashSet<String> {
    let mut set = HashSet::new();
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

fn build_hermes_messages_sql(cols: &HashSet<String>) -> String {
    let mut where_clause = " WHERE session_id=?1".to_string();
    let mut visible = "role IN ('user','assistant')".to_string();
    if cols.contains("active") {
        if cols.contains("compacted") {
            where_clause.push_str(" AND (active=1 OR compacted=1)");
        } else {
            where_clause.push_str(" AND active=1");
        }
    }
    if cols.contains("display_kind") {
        visible.push_str(" AND COALESCE(display_kind,'') NOT IN ('hidden','failed_turn')");
    }
    if cols.contains("_compressed_summary") {
        visible.push_str(" AND COALESCE(_compressed_summary,0)=0");
    }
    if cols.contains("display_metadata") {
        where_clause.push_str(
            " AND CASE WHEN json_valid(display_metadata) THEN COALESCE(json_extract(display_metadata,'$.model_only'),0)=0 ELSE 1 END",
        );
    }
    if cols.contains("display_order") {
        let priority = if cols.contains("active") {
            "active DESC, id DESC"
        } else {
            "id DESC"
        };
        format!(
            "SELECT id,role,content,timestamp FROM (SELECT id,role,content,timestamp,display_order,{visible} AS visible,row_number() OVER (PARTITION BY display_order,CASE WHEN display_order IS NULL THEN id END ORDER BY {priority}) AS choice FROM messages{where_clause}) WHERE choice=1 AND visible ORDER BY COALESCE(display_order,id),id"
        )
    } else {
        format!("SELECT id,role,content,timestamp FROM messages{where_clause} AND {visible} ORDER BY id")
    }
}

fn decode_hermes_content(raw: &str) -> String {
    if let Some(json_part) = raw.strip_prefix("\x00json:") {
        if let Ok(val) = serde_json::from_str::<Value>(json_part) {
            let (text, tools) = extract_content_and_tools(&val);
            if !text.trim().is_empty() {
                return text;
            }
            if !tools.trim().is_empty() {
                return format!("[media/tool: {tools}]");
            }
            return String::new();
        }
        return String::new();
    }
    raw.trim().to_string()
}

/// Read-only sync for Hermes SQLite `state.db`.
pub fn sync_hermes(db: &MemoryDb, db_path: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "hermes".to_string(),
        ..Default::default()
    };
    if !db_path.is_file() {
        return Ok(stats);
    }
    stats.files_scanned += 1;
    let Some((mtime, size)) = file_mtime_and_size(db_path) else {
        return Ok(stats);
    };
    let mut wal_os = db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let (wal_mtime, wal_size) = file_mtime_and_size(Path::new(&wal_os)).unwrap_or((0, 0));
    let combined_mtime = mtime.max(wal_mtime);
    let combined_size = size + wal_size;
    let source_key = format!("hermes:{}", db_path.display());
    if let Ok(Some(wm)) = db.get_watermark(&source_key) {
        if wm.mtime == combined_mtime && wm.size == combined_size {
            stats.files_skipped += 1;
            return Ok(stats);
        }
    }

    let conn = match Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => {
            stats.warnings.push(format!("{}: {e}", db_path.display()));
            return Ok(stats);
        }
    };
    let _ = conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 3000;");

    let s_cols = table_cols(&conn, "sessions");
    let m_cols = table_cols(&conn, "messages");
    if !s_cols.contains("id")
        || !m_cols.contains("session_id")
        || !m_cols.contains("role")
        || !m_cols.contains("content")
    {
        stats
            .warnings
            .push(format!("{}: unrecognized hermes schema", db_path.display()));
        return Ok(stats);
    }

    let title_sel = if s_cols.contains("title") {
        "COALESCE(title,'')"
    } else {
        "''"
    };
    let cwd_sel = if s_cols.contains("cwd") {
        "COALESCE(cwd,'')"
    } else {
        "''"
    };
    let hidden_where = if s_cols.contains("hidden") {
        " WHERE COALESCE(hidden,0)=0"
    } else {
        ""
    };
    let s_sql = format!("SELECT id, {title_sel}, {cwd_sel} FROM sessions{hidden_where}");
    let mut s_stmt = conn.prepare(&s_sql)?;
    let sessions: Vec<(String, String, String)> = s_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0).unwrap_or_default(),
                r.get::<_, String>(1).unwrap_or_default(),
                r.get::<_, String>(2).unwrap_or_default(),
            ))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let msg_sql = build_hermes_messages_sql(&m_cols);
    let mut m_stmt = conn.prepare(&msg_sql)?;
    let origin = db_path.to_string_lossy().into_owned();
    let mut events = Vec::new();

    for (sid, title, cwd) in sessions {
        let (project, project_path) = finalize_project(&cwd, "hermes");
        let mut rows = m_stmt.query(params![sid])?;
        while let Some(row) = rows.next()? {
            let mid: i64 = row.get(0).unwrap_or(0);
            let role: String = row.get(1).unwrap_or_default();
            let raw_content: String = row.get(2).unwrap_or_default();
            let ts_val: f64 = row.get(3).unwrap_or(0.0);
            let content = decode_hermes_content(&raw_content);
            if content.is_empty() {
                continue;
            }
            let ts_ms = if ts_val > 1e11 {
                ts_val as i64
            } else if ts_val > 0.0 {
                (ts_val * 1000.0) as i64
            } else {
                0
            };
            let (ts, ts_epoch) =
                normalize_timestamp(None, (ts_ms > 0).then_some(ts_ms));
            events.push(NewEvent {
                event_uid: make_uid("hermes", &sid, &mid.to_string(), &content),
                source: "hermes".to_string(),
                session_id: sid.clone(),
                project: project.clone(),
                project_path: project_path.clone(),
                title: title.trim().to_string(),
                role,
                content: truncate_chars(&content, 16_000),
                raw_tool_summary: String::new(),
                ts,
                ts_epoch,
                origin_path: origin.clone(),
                meta_json: "{}".to_string(),
            });
        }
    }

    if !events.is_empty() {
        apply_batch_stats(db, &events, &mut stats)?;
    }
    save_file_watermark(
        db,
        &source_key,
        "hermes",
        db_path,
        combined_mtime,
        combined_size,
        0,
        events.len() as i64,
    )?;
    Ok(stats)
}
