use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;

use crate::adapters::antigravity::file_uri_to_path;
use crate::adapters::{
    file_mtime_and_size, finalize_project_cached, flush_events_and_watermarks, make_uid,
    make_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::{normalize_timestamp, truncate_chars};

/// Read-only sync for Cursor workspace & global `state.vscdb` SQLite databases.
/// Supports `ItemTable` (`composer.composerData`, `composerData`, `chatdata`, `aiService.prompts`)
/// and `cursorDiskKV` (`composerData:*` + inline/header/chunked `bubbleId:*` + `composerHeaders`).
/// Uses range scans on `cursorDiskKV` and per-composer watermarks to skip unchanged history.
pub fn sync_cursor(db: &MemoryDb, workspace_storage_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "cursor".to_string(),
        ..Default::default()
    };
    if !workspace_storage_dir.exists() {
        return Ok(stats);
    }

    let watermarks = db.list_watermarks_for_source("cursor").unwrap_or_default();
    let mut ws_dirs: Vec<(String, PathBuf, Option<(i64, i64, PathBuf)>)> = Vec::new();
    if let Ok(entries) = fs::read_dir(workspace_storage_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            if let Some(ws_name) = dir.file_name().and_then(|s| s.to_str()) {
                let state_db = dir.join("state.vscdb");
                let db_info = if state_db.is_file() {
                    db_combined_mtime_size(&state_db).map(|(m, s)| (m, s, state_db))
                } else {
                    None
                };
                ws_dirs.push((ws_name.to_string(), dir, db_info));
            }
        }
    }

    let global_target = workspace_storage_dir
        .parent()
        .map(|user_dir| user_dir.join("globalStorage/state.vscdb"))
        .filter(|p| p.is_file())
        .and_then(|p| db_combined_mtime_size(&p).map(|(m, s)| (m, s, p)));

    let global_changed = global_target.as_ref().is_some_and(|(m, s, p)| {
        let key = format!("cursor:{}", p.display());
        !matches!(watermarks.get(&key), Some(wm) if wm.mtime == *m && wm.size == *s)
    });

    // Lazily parse `workspace.json` only for changed workspaces (or all when globalStorage changed).
    let mut ws_projects: HashMap<String, String> = HashMap::new();
    let mut changed_ws_dbs: Vec<(PathBuf, Option<String>, i64, i64)> = Vec::new();

    for (ws_name, dir, db_info) in ws_dirs {
        let (ws_changed, db_meta) = match db_info {
            Some((m, s, p)) => {
                stats.files_scanned += 1;
                let key = format!("cursor:{}", p.display());
                if matches!(watermarks.get(&key), Some(wm) if wm.mtime == m && wm.size == s) {
                    stats.files_skipped += 1;
                    (false, None)
                } else {
                    (true, Some((p, m, s)))
                }
            }
            None => (false, None),
        };
        let cwd_opt = if ws_changed || global_changed {
            let cwd = read_cursor_workspace_cwd(&dir);
            if !cwd.is_empty() {
                ws_projects.insert(ws_name, cwd.clone());
                Some(cwd)
            } else {
                None
            }
        } else {
            None
        };
        if let Some((p, m, s)) = db_meta {
            changed_ws_dbs.push((p, cwd_opt, m, s));
        }
    }

    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for (db_path, default_cwd, combined_mtime, combined_size) in changed_ws_dbs {
        let source_key = format!("cursor:{}", db_path.display());
        match parse_cursor_db(
            &db_path,
            default_cwd.as_deref(),
            &ws_projects,
            &watermarks,
            &mut pending_wms,
        ) {
            Ok(events) => {
                let count = events.len() as i64;
                pending_events.extend(events);
                pending_wms.push(make_watermark(
                    source_key,
                    "cursor",
                    &db_path,
                    combined_mtime,
                    combined_size,
                    0,
                    count,
                ));
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", db_path.display()));
            }
        }
    }

    if let Some((combined_mtime, combined_size, db_path)) = global_target {
        stats.files_scanned += 1;
        let source_key = format!("cursor:{}", db_path.display());
        if !global_changed {
            stats.files_skipped += 1;
        } else {
            match parse_cursor_db(
                &db_path,
                None,
                &ws_projects,
                &watermarks,
                &mut pending_wms,
            ) {
                Ok(events) => {
                    let count = events.len() as i64;
                    pending_events.extend(events);
                    pending_wms.push(make_watermark(
                        source_key,
                        "cursor",
                        &db_path,
                        combined_mtime,
                        combined_size,
                        0,
                        count,
                    ));
                }
                Err(e) => {
                    stats.warnings.push(format!("{}: {e}", db_path.display()));
                }
            }
        }
    }

    flush_events_and_watermarks(db, &mut pending_events, &mut pending_wms, &mut stats)?;
    Ok(stats)
}

fn db_combined_mtime_size(db_path: &Path) -> Option<(i64, i64)> {
    let (mtime, size) = file_mtime_and_size(db_path)?;
    let mut wal_os = db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let (wal_mtime, wal_size) = file_mtime_and_size(Path::new(&wal_os)).unwrap_or((0, 0));
    Some((mtime.max(wal_mtime), size + wal_size))
}

fn composer_timestamp_ms(composer: &Value) -> i64 {
    for key in ["lastUpdatedAt", "updatedAt", "createdAt", "timestamp", "unixMs"] {
        if let Some(v) = composer.get(key) {
            if let Some(n) = v.as_i64() {
                return n;
            }
            if let Some(f) = v.as_f64() {
                return f as i64;
            }
        }
    }
    0
}

pub(crate) fn read_cursor_workspace_cwd(workspace_dir: &Path) -> String {
    let raw = match fs::read_to_string(workspace_dir.join("workspace.json")) {
        Ok(s) => s,
        Err(_) => return String::new(),
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return String::new();
    };
    let candidate = val
        .get("folder")
        .or_else(|| val.get("workspace"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if candidate.is_empty() {
        return String::new();
    }
    file_uri_to_path(candidate).unwrap_or_else(|| candidate.to_string())
}

fn cursor_bubble_text(b: &Value) -> String {
    for key in ["text", "rawText", "content"] {
        if let Some(s) = b.get(key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Some(rich) = b.get("richText").and_then(Value::as_str) {
        let trimmed = rich.trim();
        if !trimmed.is_empty() {
            if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                let mut out = String::new();
                collect_lexical_text(&parsed, &mut out);
                let out_trimmed = out.trim();
                if !out_trimmed.is_empty() {
                    return out_trimmed.to_string();
                }
            } else {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

fn collect_lexical_text(node: &Value, out: &mut String) {
    if let Some(text) = node.get("text").and_then(Value::as_str) {
        out.push_str(text);
        return;
    }
    if let Some(root) = node.get("root") {
        collect_lexical_text(root, out);
        return;
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_lexical_text(child, out);
        }
    }
}

fn bubble_role(b: &Value) -> &'static str {
    if let Some(n) = b.get("type").and_then(Value::as_i64) {
        if n == 1 {
            return "user";
        }
    }
    if let Some(s) = b
        .get("type")
        .or_else(|| b.get("role"))
        .and_then(Value::as_str)
    {
        if s.eq_ignore_ascii_case("user") || s.eq_ignore_ascii_case("human") {
            return "user";
        }
    }
    "assistant"
}

fn parse_cursor_ts(val: &Value) -> (String, i64) {
    for key in ["createdAt", "timestamp", "unixMs", "lastUpdatedAt", "updatedAt"] {
        if let Some(v) = val.get(key) {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    return normalize_timestamp(Some(s), None);
                }
            } else if let Some(n) = v.as_i64() {
                return normalize_timestamp(None, Some(n));
            } else if let Some(f) = v.as_f64() {
                return normalize_timestamp(None, Some(f as i64));
            }
        }
    }
    normalize_timestamp(None, None)
}

#[allow(clippy::too_many_arguments)]
fn extract_composer_events(
    conn: Option<&Connection>,
    db_path: &Path,
    composer: &Value,
    fallback_id: &str,
    cwd: &str,
    origin: &str,
    watermarks: &HashMap<String, WatermarkRecord>,
    pending_wms: &mut Vec<WatermarkRecord>,
    project_cache: &mut HashMap<String, (String, String)>,
    out: &mut Vec<NewEvent>,
) {
    let raw_id = composer
        .get("composerId")
        .or_else(|| composer.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_id);
    if raw_id.is_empty() {
        return;
    }

    let inline_count = composer
        .get("conversation")
        .or_else(|| composer.get("bubbles"))
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let header_count = composer
        .get("fullConversationHeadersOnly")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let log_count = composer
        .get("headerLog")
        .and_then(|l| l.get("count"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let approx_count = inline_count.max(header_count).max(log_count) as i64;
    let comp_ts = composer_timestamp_ms(composer);
    let comp_wm_key = format!("cursor-composer:{}:{raw_id}", db_path.display());
    if conn.is_some() && (comp_ts > 0 || approx_count > 0) {
        if let Some(wm) = watermarks.get(&comp_wm_key) {
            if wm.mtime == comp_ts && wm.size == approx_count {
                return;
            }
        }
    }

    let session_id = format!("composer-{raw_id}");
    let title = composer
        .get("name")
        .or_else(|| composer.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let (project, project_path) = finalize_project_cached(project_cache, cwd, "cursor");

    let mut bubbles: Vec<Value> = composer
        .get("conversation")
        .or_else(|| composer.get("bubbles"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if bubbles.is_empty() {
        if let Some(conn) = conn {
            let mut headers: Vec<Value> = composer
                .get("fullConversationHeadersOnly")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();

            if let Some(log) = composer.get("headerLog") {
                let count = log.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
                let chunks = log.get("chunkCount").and_then(Value::as_u64).unwrap_or(0) as usize;
                if count > headers.len() && chunks > 0 && chunks <= count {
                    let prefix = format!("composerConvHeaders:{raw_id}:");
                    let prefix_end = format!("composerConvHeaders:{raw_id};");
                    if let Ok(mut stmt) = conn.prepare_cached(
                        "SELECT CAST(value AS TEXT) FROM cursorDiskKV
                         WHERE key >= ?1 AND key < ?2
                         ORDER BY key ASC",
                    ) {
                        let mut loaded = Vec::new();
                        if let Ok(rows) =
                            stmt.query_map(params![prefix, prefix_end], |r| r.get::<_, String>(0))
                        {
                            for raw_chunk in rows.flatten() {
                                if let Ok(Value::Array(items)) =
                                    serde_json::from_str::<Value>(&raw_chunk)
                                {
                                    loaded.extend(items);
                                }
                            }
                        }
                        if !loaded.is_empty() {
                            headers = loaded;
                        }
                    }
                }
            }

            // Single range scan on cursorDiskKV replaces N+1 per-bubble lookups.
            if !headers.is_empty() {
                let b_prefix = format!("bubbleId:{raw_id}:");
                let b_end = format!("bubbleId:{raw_id};");
                let mut bubble_map: HashMap<String, String> = HashMap::with_capacity(headers.len());
                if let Ok(mut stmt) = conn.prepare_cached(
                    "SELECT key, CAST(value AS TEXT) FROM cursorDiskKV
                     WHERE key >= ?1 AND key < ?2",
                ) {
                    if let Ok(rows) = stmt.query_map(params![b_prefix, b_end], |r| {
                        Ok((
                            r.get::<_, String>(0).unwrap_or_default(),
                            r.get::<_, String>(1).unwrap_or_default(),
                        ))
                    }) {
                        for (k, v) in rows.flatten() {
                            if let Some(bid) = k.strip_prefix(&b_prefix) {
                                bubble_map.insert(bid.to_string(), v);
                            }
                        }
                    }
                }

                for h in headers {
                    let bid = h
                        .get("bubbleId")
                        .or_else(|| h.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if bid.is_empty() {
                        continue;
                    }
                    let Some(raw_bubble) = bubble_map.get(bid) else {
                        continue;
                    };
                    if let Ok(mut bval) = serde_json::from_str::<Value>(raw_bubble) {
                        if let Some(obj) = bval.as_object_mut() {
                            if !obj.contains_key("type") {
                                if let Some(ht) = h.get("type") {
                                    obj.insert("type".to_string(), ht.clone());
                                }
                            }
                            if !obj.contains_key("bubbleId") {
                                obj.insert("bubbleId".to_string(), Value::String(bid.to_string()));
                            }
                        }
                        bubbles.push(bval);
                    }
                }
            }
        }
    }

    let mut emitted = 0usize;
    for (idx, b) in bubbles.iter().enumerate() {
        let body = cursor_bubble_text(b);
        if body.is_empty() {
            continue;
        }
        let role = bubble_role(b);
        let bid = b
            .get("bubbleId")
            .or_else(|| b.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("b-{idx}"));
        let (ts, ts_epoch) = parse_cursor_ts(b);
        let content = truncate_chars(&body, 16_000);
        out.push(NewEvent {
            event_uid: make_uid("cursor", &session_id, &bid, &content),
            source: "cursor".to_string(),
            session_id: session_id.clone(),
            project: project.clone(),
            project_path: project_path.clone(),
            title: title.clone(),
            role: role.to_string(),
            content,
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin.to_string(),
            meta_json: "{}".to_string(),
        });
        emitted += 1;
    }

    if emitted == 0 {
        if let Some(body) = composer.get("text").and_then(Value::as_str) {
            let trimmed = body.trim();
            if !trimmed.is_empty() {
                let (ts, ts_epoch) = parse_cursor_ts(composer);
                let content = truncate_chars(trimmed, 16_000);
                out.push(NewEvent {
                    event_uid: make_uid("cursor", &session_id, "root-0", &content),
                    source: "cursor".to_string(),
                    session_id,
                    project,
                    project_path,
                    title,
                    role: "user".to_string(),
                    content,
                    raw_tool_summary: String::new(),
                    ts,
                    ts_epoch,
                    origin_path: origin.to_string(),
                    meta_json: "{}".to_string(),
                });
            }
        }
    }

    if conn.is_some() && (comp_ts > 0 || approx_count > 0) {
        pending_wms.push(make_watermark(
            comp_wm_key,
            "cursor",
            db_path,
            comp_ts,
            approx_count,
            0,
            emitted as i64,
        ));
    }
}

fn parse_cursor_db(
    db_path: &Path,
    default_cwd: Option<&str>,
    ws_projects: &HashMap<String, String>,
    watermarks: &HashMap<String, WatermarkRecord>,
    pending_wms: &mut Vec<WatermarkRecord>,
) -> Result<Vec<NewEvent>> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 3000;");

    let mut tables = HashSet::new();
    {
        let mut stmt = conn.prepare("SELECT lower(name) FROM sqlite_master WHERE type='table'")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for r in rows.flatten() {
            tables.insert(r);
        }
    }

    let ws_name = db_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("cursor");
    let origin = db_path.to_string_lossy().into_owned();
    let cwd_str = default_cwd.unwrap_or("");
    let mut events = Vec::new();
    let mut seen_sessions = HashSet::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    if tables.contains("itemtable") {
        for key in [
            "workbench.panel.aichat.view.aichat.chatdata",
            "composer.composerData",
            "composerData",
            "aiService.prompts",
        ] {
            let Ok(raw) = conn.query_row(
                "SELECT CAST(value AS TEXT) FROM ItemTable WHERE key=?1 LIMIT 1",
                params![key],
                |r| r.get::<_, String>(0),
            ) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if key == "composer.composerData" || key == "composerData" {
                let items: Vec<Value> = if let Some(arr) = val.as_array() {
                    arr.clone()
                } else if let Some(arr) = val.get("allComposers").and_then(Value::as_array) {
                    arr.clone()
                } else if val.get("composerId").is_some() {
                    vec![val.clone()]
                } else {
                    Vec::new()
                };
                for item in items {
                    let before = events.len();
                    extract_composer_events(
                        None,
                        db_path,
                        &item,
                        "",
                        cwd_str,
                        &origin,
                        watermarks,
                        pending_wms,
                        &mut project_cache,
                        &mut events,
                    );
                    if events.len() > before {
                        seen_sessions.insert(events[before].session_id.clone());
                    }
                }
            } else if key == "workbench.panel.aichat.view.aichat.chatdata" {
                if let Some(tabs) = val.get("tabs").and_then(Value::as_array) {
                    let (project, project_path) =
                        finalize_project_cached(&mut project_cache, cwd_str, "cursor");
                    for (ti, tab) in tabs.iter().enumerate() {
                        let sid = tab
                            .get("tabId")
                            .or_else(|| tab.get("id"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("{ws_name}-tab-{ti}"));
                        let title = tab
                            .get("chatTitle")
                            .or_else(|| tab.get("title"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if let Some(bubbles) = tab.get("bubbles").and_then(Value::as_array) {
                            for (bi, b) in bubbles.iter().enumerate() {
                                let body = cursor_bubble_text(b);
                                if body.is_empty() {
                                    continue;
                                }
                                let bid = b
                                    .get("id")
                                    .or_else(|| b.get("bubbleId"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                                    .unwrap_or_else(|| format!("t-{bi}"));
                                let (ts, ts_epoch) = parse_cursor_ts(b);
                                let content = truncate_chars(&body, 16_000);
                                events.push(NewEvent {
                                    event_uid: make_uid("cursor", &sid, &bid, &content),
                                    source: "cursor".to_string(),
                                    session_id: sid.clone(),
                                    project: project.clone(),
                                    project_path: project_path.clone(),
                                    title: title.clone(),
                                    role: bubble_role(b).to_string(),
                                    content,
                                    raw_tool_summary: String::new(),
                                    ts,
                                    ts_epoch,
                                    origin_path: origin.clone(),
                                    meta_json: "{}".to_string(),
                                });
                            }
                        }
                    }
                }
            } else if key == "aiService.prompts" && events.is_empty() {
                if let Some(arr) = val.as_array() {
                    let sid = format!("cursor-prompts-{ws_name}");
                    let (project, project_path) =
                        finalize_project_cached(&mut project_cache, cwd_str, "cursor");
                    for (i, item) in arr.iter().enumerate() {
                        let text = item
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if text.is_empty() {
                            continue;
                        }
                        let (ts, ts_epoch) = parse_cursor_ts(item);
                        let content = truncate_chars(text, 16_000);
                        events.push(NewEvent {
                            event_uid: make_uid("cursor", &sid, &format!("p-{i}"), &content),
                            source: "cursor".to_string(),
                            session_id: sid.clone(),
                            project: project.clone(),
                            project_path: project_path.clone(),
                            title: String::new(),
                            role: "user".to_string(),
                            content,
                            raw_tool_summary: String::new(),
                            ts,
                            ts_epoch,
                            origin_path: origin.clone(),
                            meta_json: "{}".to_string(),
                        });
                    }
                }
            }
        }
    }

    if tables.contains("cursordiskkv") {
        let mut header_ws: HashMap<String, String> = HashMap::new();
        if tables.contains("composerheaders") {
            if let Ok(mut stmt) = conn.prepare("SELECT composerId, workspaceId FROM composerHeaders")
            {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0).unwrap_or_default(),
                        r.get::<_, String>(1).unwrap_or_default(),
                    ))
                }) {
                    for (cid, wid) in rows.flatten() {
                        if !cid.is_empty() && !wid.is_empty() {
                            header_ws.insert(cid, wid);
                        }
                    }
                }
            }
        }

        let mut stmt = conn.prepare(
            "SELECT key, CAST(value AS TEXT) FROM cursorDiskKV
             WHERE key >= 'composerData:' AND key < 'composerData;'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0).unwrap_or_default(),
                r.get::<_, String>(1).unwrap_or_default(),
            ))
        })?;
        for (kv_key, raw_val) in rows.flatten() {
            let Ok(composer) = serde_json::from_str::<Value>(&raw_val) else {
                continue;
            };
            let suffix = kv_key.trim_start_matches("composerData:");
            let cid = composer
                .get("composerId")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(suffix);
            let sid = format!("composer-{cid}");
            if seen_sessions.contains(&sid) {
                continue;
            }
            let resolved_cwd = header_ws
                .get(cid)
                .and_then(|wid| ws_projects.get(wid))
                .map(String::as_str)
                .unwrap_or(cwd_str);
            extract_composer_events(
                Some(&conn),
                db_path,
                &composer,
                suffix,
                resolved_cwd,
                &origin,
                watermarks,
                pending_wms,
                &mut project_cache,
                &mut events,
            );
            seen_sessions.insert(sid);
        }
    }

    Ok(events)
}
