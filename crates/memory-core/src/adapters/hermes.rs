use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project_cached,
    make_uid, save_file_watermark,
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

fn build_hermes_joined_sql(s_cols: &HashSet<String>, m_cols: &HashSet<String>) -> String {
    let title_sel = if s_cols.contains("title") {
        "COALESCE(s.title,'')"
    } else {
        "''"
    };
    let cwd_sel = if s_cols.contains("cwd") {
        "COALESCE(s.cwd,'')"
    } else {
        "''"
    };
    let mut sess_filter = String::new();
    if s_cols.contains("hidden") {
        sess_filter.push_str(" AND COALESCE(s.hidden,0)=0");
    }

    let mut msg_where = "1=1".to_string();
    let mut visible = "m.role IN ('user','assistant')".to_string();
    if m_cols.contains("active") {
        if m_cols.contains("compacted") {
            msg_where.push_str(" AND (m.active=1 OR m.compacted=1)");
        } else {
            msg_where.push_str(" AND m.active=1");
        }
    }
    if m_cols.contains("display_kind") {
        visible.push_str(" AND COALESCE(m.display_kind,'') NOT IN ('hidden','failed_turn')");
    }
    if m_cols.contains("_compressed_summary") {
        visible.push_str(" AND COALESCE(m._compressed_summary,0)=0");
    }
    if m_cols.contains("display_metadata") {
        msg_where.push_str(
            " AND CASE WHEN json_valid(m.display_metadata) THEN COALESCE(json_extract(m.display_metadata,'$.model_only'),0)=0 ELSE 1 END",
        );
    }

    if m_cols.contains("display_order") {
        let priority = if m_cols.contains("active") {
            "m.active DESC, m.id DESC"
        } else {
            "m.id DESC"
        };
        format!(
            "SELECT id, session_id, title, cwd, role, content, timestamp FROM (
                SELECT m.id AS id, m.session_id AS session_id, {title_sel} AS title, {cwd_sel} AS cwd,
                       m.role AS role, m.content AS content, m.timestamp AS timestamp,
                       m.display_order AS display_order,
                       {visible} AS visible,
                       row_number() OVER (
                           PARTITION BY m.session_id, m.display_order, CASE WHEN m.display_order IS NULL THEN m.id END
                           ORDER BY {priority}
                       ) AS choice
                FROM messages m
                JOIN sessions s ON s.id = m.session_id
                WHERE {msg_where}{sess_filter}
            ) WHERE choice=1 AND visible AND id > ?1
            ORDER BY id ASC"
        )
    } else {
        format!(
            "SELECT m.id, m.session_id, {title_sel}, {cwd_sel}, m.role, m.content, m.timestamp
             FROM messages m
             JOIN sessions s ON s.id = m.session_id
             WHERE {msg_where}{sess_filter} AND {visible} AND m.id > ?1
             ORDER BY m.id ASC"
        )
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
    let prev_wm = db.get_watermark(&source_key)?;
    if let Some(ref wm) = prev_wm {
        if wm.mtime == combined_mtime && wm.size == combined_size {
            stats.files_skipped += 1;
            return Ok(stats);
        }
    }
    let since_id = prev_wm.as_ref().map(|w| w.last_rowid).unwrap_or(0);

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

    let joined_sql = build_hermes_joined_sql(&s_cols, &m_cols);
    let mut stmt = conn.prepare(&joined_sql)?;
    let origin = db_path.to_string_lossy().into_owned();
    let mut events = Vec::new();
    let mut max_id = since_id;
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    let mut rows = stmt.query(params![since_id])?;
    while let Some(row) = rows.next()? {
        let mid: i64 = row.get(0).unwrap_or(0);
        if mid > max_id {
            max_id = mid;
        }
        let sid: String = row.get(1).unwrap_or_default();
        let title: String = row.get(2).unwrap_or_default();
        let cwd: String = row.get(3).unwrap_or_default();
        let role: String = row.get(4).unwrap_or_default();
        let raw_content: String = row.get(5).unwrap_or_default();
        let ts_val: f64 = row.get(6).unwrap_or(0.0);
        let content = decode_hermes_content(&raw_content);
        if content.is_empty() {
            continue;
        }
        let (project, project_path) = finalize_project_cached(&mut project_cache, &cwd, "hermes");
        let ts_ms = if ts_val > 1e11 {
            ts_val as i64
        } else if ts_val > 0.0 {
            (ts_val * 1000.0) as i64
        } else {
            0
        };
        let (ts, ts_epoch) = normalize_timestamp(None, (ts_ms > 0).then_some(ts_ms));
        events.push(NewEvent {
            event_uid: make_uid("hermes", &sid, &mid.to_string(), &content),
            source: "hermes".to_string(),
            session_id: sid,
            project,
            project_path,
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
    drop(rows);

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
        max_id,
    )?;
    Ok(stats)
}
