use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    file_mtime_and_size, finalize_project, flush_events_and_watermarks, make_uid, make_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::normalize_timestamp;

const FLUSH_EVENTS_THRESHOLD: usize = 2000;
const IGNORED_AGY_DIRS: &[&str] = &[
    "mcp",
    "scratch",
    "steps",
    "artifacts",
    "images",
    "browser",
    "node_modules",
    ".git",
    "cache",
    "tmp",
    "backups",
    "skills",
    "builtin",
    "tasks",
];

/// Metadata loaded read-only from `<agy-session-root>/conversation_summaries.db`.
#[derive(Debug, Clone, Default)]
pub(crate) struct ConversationSummaryMeta {
    pub title: String,
    pub workspace_uris: Vec<String>,
    pub parent_conversation_id: String,
    pub nesting_depth: i64,
    pub status: String,
    pub not_fully_idle: bool,
}

impl ConversationSummaryMeta {
    pub(crate) fn is_subagent(&self) -> bool {
        !self.parent_conversation_id.trim().is_empty() || self.nesting_depth > 0
    }

    pub(crate) fn is_running(&self) -> bool {
        self.not_fully_idle || self.status.to_ascii_uppercase().contains("RUNNING")
    }

    pub(crate) fn first_real_workspace_path(&self) -> Option<String> {
        for uri in &self.workspace_uris {
            let Some(path) = file_uri_to_path(uri) else {
                continue;
            };
            if is_scratch_workspace_path(&path) {
                continue;
            }
            return Some(path);
        }
        None
    }

    pub(crate) fn to_meta_json(&self) -> String {
        let mut meta = serde_json::Map::new();
        if self.is_subagent() {
            meta.insert("is_subagent".to_string(), Value::Bool(true));
        }
        let parent = self.parent_conversation_id.trim();
        if !parent.is_empty() {
            meta.insert(
                "parent_session_id".to_string(),
                Value::String(parent.to_string()),
            );
        }
        if self.nesting_depth > 0 {
            meta.insert(
                "nesting_depth".to_string(),
                Value::Number(self.nesting_depth.into()),
            );
        }
        meta.insert("agy_running".to_string(), Value::Bool(self.is_running()));
        let status = self.status.trim();
        if !status.is_empty() {
            meta.insert("agy_status".to_string(), Value::String(status.to_string()));
        }
        if self.not_fully_idle {
            meta.insert("not_fully_idle".to_string(), Value::Bool(true));
        }
        Value::Object(meta).to_string()
    }
}

/// Return true if `s` is a 32-char lowercase hex hash (Orca/Antigravity session-root directory ID).
pub(crate) fn is_hex_session_root_id(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 32
        && trimmed
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode a UTF-8 URI path component (e.g. `%20` -> space, `%E4%B8%AD` -> `中`).
pub(crate) fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Convert a `file:///...` URI (or raw filesystem path) into a decoded path string.
pub(crate) fn file_uri_to_path(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return None;
    }
    let body = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("file://") {
        let rest = &trimmed[7..];
        if rest.len() >= 10 && rest[..10].eq_ignore_ascii_case("localhost/") {
            &rest[9..]
        } else {
            rest
        }
    } else if trimmed.starts_with('/')
        || (trimmed.len() >= 2
            && trimmed.as_bytes()[0].is_ascii_alphabetic()
            && trimmed.as_bytes()[1] == b':')
    {
        trimmed
    } else {
        return None;
    };

    let decoded = percent_decode_utf8(body);
    let normalized = {
        let b = decoded.as_bytes();
        // Windows file URI: `/C:/Users/...` -> `C:/Users/...`
        if b.len() >= 3
            && b[0] == b'/'
            && b[1].is_ascii_alphabetic()
            && b[2] == b':'
            && (b.len() == 3 || b[3] == b'/' || b[3] == b'\\')
        {
            decoded[1..].to_string()
        } else {
            decoded
        }
    };
    let final_path = normalized.trim().to_string();
    if final_path.is_empty() {
        None
    } else {
        Some(final_path)
    }
}

fn is_scratch_workspace_path(path: &str) -> bool {
    let norm = path.replace('\\', "/").to_ascii_lowercase();
    norm.contains("chat-scratch") || norm.contains("/tmp/") || norm.ends_with("/tmp")
}

/// Locate the sibling `conversation_summaries.db` for a transcript path.
pub(crate) fn sibling_summary_db_path(transcript_path: &Path) -> Option<PathBuf> {
    if let Some(root) = transcript_path.ancestors().nth(5) {
        let candidate = root.join("conversation_summaries.db");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    for anc in transcript_path.ancestors().skip(1).take(6) {
        let candidate = anc.join("conversation_summaries.db");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn sqlite_value_is_truthy(val: rusqlite::types::ValueRef<'_>) -> bool {
    match val {
        rusqlite::types::ValueRef::Integer(n) => n != 0,
        rusqlite::types::ValueRef::Real(f) => f != 0.0,
        rusqlite::types::ValueRef::Text(bytes) => {
            let s = std::str::from_utf8(bytes).unwrap_or("").trim();
            s.eq_ignore_ascii_case("true") || s == "1"
        }
        _ => false,
    }
}

fn parse_workspace_uris(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Array(arr)) => arr
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Ok(Value::String(s)) => vec![s],
        _ => Vec::new(),
    }
}

/// Read all rows from `<agy-session-root>/conversation_summaries.db` strictly READ-ONLY.
pub(crate) fn load_conversation_summaries(
    db_path: &Path,
) -> std::result::Result<HashMap<String, ConversationSummaryMeta>, String> {
    let ro_conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("cannot open {} read-only: {e}", db_path.display()))?;
    let _ = ro_conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 3000;");

    let mut stmt = ro_conn
        .prepare(
            "SELECT
                conversation_id,
                COALESCE(title, ''),
                COALESCE(workspace_uris, '[]'),
                COALESCE(parent_conversation_id, ''),
                COALESCE(nesting_depth, 0),
                COALESCE(status, ''),
                not_fully_idle
             FROM conversation_summaries",
        )
        .map_err(|e| format!("cannot query conversation_summaries in {}: {e}", db_path.display()))?;

    let rows = stmt
        .query_map([], |row| {
            let conv_id: String = row.get(0)?;
            let title: String = row.get(1)?;
            let uris_raw: String = row.get(2)?;
            let parent_conversation_id: String = row.get(3)?;
            let nesting_depth: i64 = row.get(4)?;
            let status: String = row.get(5)?;
            let not_fully_idle = sqlite_value_is_truthy(row.get_ref(6)?);
            Ok((
                conv_id,
                ConversationSummaryMeta {
                    title: title.trim().to_string(),
                    workspace_uris: parse_workspace_uris(&uris_raw),
                    parent_conversation_id: parent_conversation_id.trim().to_string(),
                    nesting_depth,
                    status: status.trim().to_string(),
                    not_fully_idle,
                },
            ))
        })
        .map_err(|e| format!("failed reading conversation_summaries in {}: {e}", db_path.display()))?;

    let mut map = HashMap::new();
    for item in rows {
        if let Ok((conv_id, meta)) = item {
            if !conv_id.trim().is_empty() {
                map.insert(conv_id, meta);
            }
        }
    }
    Ok(map)
}

/// Sync Antigravity/Orca transcripts from
/// `<antigravity_sessions_dir>/**/brain/*/.system_generated/logs/transcript.jsonl`
/// (falling back to `transcript_full.jsonl` when `transcript.jsonl` is absent).
pub fn sync_antigravity(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    sync_antigravity_dirs(db, &[sessions_dir])
}

/// Sync Antigravity transcripts across multiple root directories (Orca + standalone IDE/CLI).
pub fn sync_antigravity_dirs(db: &MemoryDb, dirs: &[&Path]) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "antigravity".to_string(),
        ..Default::default()
    };
    let mut summary_cache: HashMap<PathBuf, HashMap<String, ConversationSummaryMeta>> =
        HashMap::new();
    let watermarks = db
        .list_watermarks_for_source("antigravity")
        .unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for sessions_dir in dirs {
        if !sessions_dir.exists() {
            continue;
        }
        for entry in WalkDir::new(sessions_dir)
            .max_depth(7)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if !e.file_type().is_dir() {
                    return true;
                }
                let name = e.file_name().to_string_lossy();
                !IGNORED_AGY_DIRS.iter().any(|ig| *ig == name.as_ref())
            })
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let path_str = path.to_string_lossy();
            let is_compact = path_str.ends_with(".system_generated/logs/transcript.jsonl")
                || path_str.ends_with(".system_generated\\logs\\transcript.jsonl");
            let is_full = path_str.ends_with(".system_generated/logs/transcript_full.jsonl")
                || path_str.ends_with(".system_generated\\logs\\transcript_full.jsonl");
            if !is_compact && !is_full {
                continue;
            }
            if is_full {
                if let Some(parent) = path.parent() {
                    if parent.join("transcript.jsonl").is_file() {
                        continue;
                    }
                }
            }
            stats.files_scanned += 1;
            let Some((mtime, size)) = file_mtime_and_size(path) else {
                continue;
            };
            let source_key = format!("antigravity:{}", path.display());
            let prev_wm = watermarks.get(&source_key);
            if let Some(wm) = prev_wm {
                if wm.mtime == mtime && wm.size == size {
                    stats.files_skipped += 1;
                    continue;
                }
            }
            let start_offset = prev_wm
                .filter(|wm| wm.byte_offset > 0 && wm.byte_offset <= size && wm.size <= size)
                .map(|wm| wm.byte_offset as u64)
                .unwrap_or(0);

            let conv_id = path
                .ancestors()
                .nth(3)
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("agy-session");

            let summary_meta = sibling_summary_db_path(path).and_then(|db_path| {
                if !summary_cache.contains_key(&db_path) {
                    match load_conversation_summaries(&db_path) {
                        Ok(rows) => {
                            summary_cache.insert(db_path.clone(), rows);
                        }
                        Err(msg) => {
                            stats.warnings.push(msg);
                            summary_cache.insert(db_path.clone(), HashMap::new());
                        }
                    }
                }
                summary_cache
                    .get(&db_path)
                    .and_then(|rows| rows.get(conv_id))
                    .cloned()
            });

            match parse_antigravity_file_incremental(path, summary_meta.as_ref(), start_offset) {
                Ok((events, new_offset)) => {
                    pending_events.extend(events);
                    pending_wms.push(make_watermark(
                        source_key,
                        "antigravity",
                        path,
                        mtime,
                        size,
                        new_offset as i64,
                        0,
                    ));
                    if pending_events.len() >= FLUSH_EVENTS_THRESHOLD {
                        flush_events_and_watermarks(
                            db,
                            &mut pending_events,
                            &mut pending_wms,
                            &mut stats,
                        )?;
                    }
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

/// Strip `<USER_REQUEST>...</USER_REQUEST>` wrapper if present.
pub fn strip_user_request_wrapper(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(start) = trimmed.find("<USER_REQUEST>") {
        let after = &trimmed[start + "<USER_REQUEST>".len()..];
        if let Some(end) = after.find("</USER_REQUEST>") {
            return after[..end].trim().to_string();
        }
        return after.trim().to_string();
    }
    trimmed.to_string()
}

fn parse_antigravity_file_incremental(
    path: &Path,
    summary: Option<&ConversationSummaryMeta>,
    start_offset: u64,
) -> Result<(Vec<NewEvent>, u64)> {
    let mut file = File::open(path)?;
    if start_offset > 0 {
        file.seek(SeekFrom::Start(start_offset))?;
    }
    let mut reader = BufReader::new(file);

    // Extract conversation id from .../brain/<conv-id>/.system_generated/logs/transcript.jsonl
    let conv_id = path
        .ancestors()
        .nth(3)
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("agy-session")
        .to_string();
    let session_hint = path
        .ancestors()
        .nth(5)
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("antigravity");

    let (project, project_path) = if let Some(ws_path) =
        summary.and_then(ConversationSummaryMeta::first_real_workspace_path)
    {
        finalize_project(&ws_path, "")
    } else if is_hex_session_root_id(session_hint) {
        ("antigravity".to_string(), String::new())
    } else {
        finalize_project("", session_hint)
    };

    let title = summary
        .map(|s| s.title.trim().to_string())
        .unwrap_or_default();
    let meta_json = summary
        .map(ConversationSummaryMeta::to_meta_json)
        .unwrap_or_else(|| "{}".to_string());
    let origin_path = path.to_string_lossy().into_owned();

    let mut events = Vec::new();
    let mut line_buf = String::new();
    let mut cursor = start_offset;
    let mut line_idx = 0usize;

    loop {
        line_buf.clear();
        let line_start = cursor;
        let bytes_read = match reader.read_line(&mut line_buf) {
            Ok(n) => n,
            Err(_) => break,
        };
        if bytes_read == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        let has_nl = line_buf.ends_with('\n');
        let obj = if !has_nl {
            if trimmed.is_empty() {
                cursor += bytes_read as u64;
                continue;
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(v) => v,
                Err(_) => break,
            }
        } else if trimmed.is_empty() {
            cursor += bytes_read as u64;
            line_idx += 1;
            continue;
        } else {
            cursor += bytes_read as u64;
            line_idx += 1;
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            v
        };
        let current_idx = if !has_nl {
            cursor += bytes_read as u64;
            let idx = line_idx;
            line_idx += 1;
            idx
        } else {
            line_idx - 1
        };
        let rec_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        let ts_raw = obj
            .get("created_at")
            .or_else(|| obj.get("timestamp"))
            .and_then(Value::as_str);
        let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
        let step_key = obj
            .get("step_index")
            .and_then(Value::as_i64)
            .map(|n| format!("step-{n}"))
            .unwrap_or_else(|| {
                if start_offset > 0 {
                    format!("off-{line_start}")
                } else {
                    format!("line-{current_idx}")
                }
            });

        match rec_type {
            "USER_INPUT" => {
                let raw = obj.get("content").and_then(Value::as_str).unwrap_or("");
                let content = strip_user_request_wrapper(raw);
                if content.is_empty() {
                    continue;
                }
                events.push(NewEvent {
                    event_uid: make_uid("antigravity", &conv_id, &step_key, &content),
                    source: "antigravity".to_string(),
                    session_id: conv_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: title.clone(),
                    role: "user".to_string(),
                    content,
                    raw_tool_summary: String::new(),
                    ts,
                    ts_epoch,
                    origin_path: origin_path.clone(),
                    meta_json: meta_json.clone(),
                });
            }
            "PLANNER_RESPONSE" => {
                let text = obj
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let mut tools = Vec::new();
                if let Some(arr) = obj.get("tool_calls").and_then(Value::as_array) {
                    for tc in arr {
                        let name = tc
                            .get("name")
                            .or_else(|| tc.get("function").and_then(|f| f.get("name")))
                            .and_then(Value::as_str)
                            .unwrap_or("tool");
                        tools.push(name.to_string());
                    }
                }
                let tool_summary = tools.join(", ");
                if text.is_empty() && tool_summary.is_empty() {
                    continue;
                }
                let (role, content) = if text.is_empty() {
                    ("tool".to_string(), format!("[tools: {tool_summary}]"))
                } else {
                    ("assistant".to_string(), text)
                };
                events.push(NewEvent {
                    event_uid: make_uid("antigravity", &conv_id, &step_key, &content),
                    source: "antigravity".to_string(),
                    session_id: conv_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: title.clone(),
                    role,
                    content,
                    raw_tool_summary: tool_summary,
                    ts,
                    ts_epoch,
                    origin_path: origin_path.clone(),
                    meta_json: meta_json.clone(),
                });
            }
            "CHECKPOINT" => {
                let content = obj
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if content.is_empty() {
                    continue;
                }
                events.push(NewEvent {
                    event_uid: make_uid("antigravity", &conv_id, &step_key, &content),
                    source: "antigravity".to_string(),
                    session_id: conv_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: title.clone(),
                    role: "summary".to_string(),
                    content,
                    raw_tool_summary: String::new(),
                    ts,
                    ts_epoch,
                    origin_path: origin_path.clone(),
                    meta_json: meta_json.clone(),
                });
            }
            // Skip noisy GENERIC and SYSTEM_MESSAGE records
            _ => continue,
        }
    }
    Ok((events, cursor))
}
