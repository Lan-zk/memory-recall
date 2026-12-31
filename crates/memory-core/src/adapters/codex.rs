use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::dsh::split_zstd_frames;
use crate::adapters::{
    extract_content_and_tools, file_mtime_and_size, finalize_project_cached,
    flush_events_and_watermarks, make_uid, make_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::{normalize_timestamp, truncate_chars};

const FLUSH_EVENTS_THRESHOLD: usize = 2000;

/// Sync Codex CLI sessions from `<codex_sessions_dir>/**/rollout-*.jsonl(.zst)`.
/// Explicitly skips `role == "developer"` massive prompt blocks and tool definitions.
pub fn sync_codex(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    sync_codex_dirs(db, &[sessions_dir])
}

/// Sync Codex CLI sessions across multiple directories (active + `archived_sessions`).
pub fn sync_codex_dirs(db: &MemoryDb, dirs: &[&Path]) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "codex".to_string(),
        ..Default::default()
    };

    let watermarks = db.list_watermarks_for_source("codex").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for sessions_dir in dirs {
        if !sessions_dir.exists() {
            continue;
        }
        for entry in WalkDir::new(sessions_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let is_zst = fname.ends_with(".jsonl.zst");
            let is_jsonl = fname.ends_with(".jsonl");
            if !fname.starts_with("rollout-") || (!is_jsonl && !is_zst) {
                continue;
            }
            stats.files_scanned += 1;
            let Some((mtime, size)) = file_mtime_and_size(path) else {
                continue;
            };
            let source_key = format!("codex:{}", path.display());
            let prev_wm = watermarks.get(&source_key);
            if let Some(wm) = prev_wm {
                if wm.mtime == mtime && wm.size == size {
                    stats.files_skipped += 1;
                    continue;
                }
            }
            let start_offset = if is_zst {
                0
            } else {
                prev_wm
                    .filter(|wm| wm.byte_offset > 0 && wm.byte_offset <= size && wm.size <= size)
                    .map(|wm| wm.byte_offset as u64)
                    .unwrap_or(0)
            };

            let parsed = if is_zst {
                parse_codex_zst_file(path).map(|evs| (evs, size as u64))
            } else {
                parse_codex_jsonl_incremental(path, start_offset)
            };
            match parsed {
                Ok((events, new_offset)) => {
                    pending_events.extend(events);
                    pending_wms.push(make_watermark(
                        source_key,
                        "codex",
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

fn parse_codex_zst_file(path: &Path) -> Result<Vec<NewEvent>> {
    let mut raw = Vec::new();
    File::open(path)?.read_to_end(&mut raw)?;
    let text = if let Ok(decoded) = zstd::stream::decode_all(raw.as_slice()) {
        String::from_utf8_lossy(&decoded).into_owned()
    } else {
        let mut out = String::new();
        for (s, e) in split_zstd_frames(&raw) {
            if let Ok(chunk) = zstd::stream::decode_all(&raw[s..e]) {
                out.push_str(&String::from_utf8_lossy(&chunk));
            }
        }
        out
    };
    let fallback_sid = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".zst").trim_end_matches(".jsonl"))
        .unwrap_or("codex-session")
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();
    let mut session_id = fallback_sid;
    let mut cwd = String::new();
    let mut events = Vec::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();
    for (line_idx, line) in text.lines().enumerate() {
        parse_codex_line(
            line,
            &format!("line-{line_idx}"),
            &format!("tool-{line_idx}"),
            &origin_path,
            &mut session_id,
            &mut cwd,
            &mut project_cache,
            &mut events,
        );
    }
    Ok(events)
}

fn parse_codex_jsonl_incremental(path: &Path, start_offset: u64) -> Result<(Vec<NewEvent>, u64)> {
    let mut file = File::open(path)?;
    let fallback_sid = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".zst").trim_end_matches(".jsonl"))
        .unwrap_or("codex-session")
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();

    let mut session_id = fallback_sid;
    let mut cwd = String::new();
    let mut events = Vec::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    if start_offset > 0 {
        let mut hdr_reader = BufReader::new(&file);
        let mut hdr_line = String::new();
        for _ in 0..16 {
            hdr_line.clear();
            let Ok(n) = hdr_reader.read_line(&mut hdr_line) else {
                break;
            };
            if n == 0 {
                break;
            }
            if let Ok(obj) = serde_json::from_str::<Value>(hdr_line.trim()) {
                let top_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
                if let Some(payload) = obj.get("payload") {
                    if top_type == "session_meta" {
                        if let Some(id) = payload
                            .get("id")
                            .or_else(|| payload.get("session_id"))
                            .and_then(Value::as_str)
                        {
                            if !id.is_empty() {
                                session_id = id.to_string();
                            }
                        }
                        if let Some(c) = payload.get("cwd").and_then(Value::as_str) {
                            if !c.is_empty() {
                                cwd = c.to_string();
                            }
                        }
                    } else if top_type == "turn_context" && cwd.is_empty() {
                        if let Some(c) = payload.get("cwd").and_then(Value::as_str) {
                            if !c.is_empty() {
                                cwd = c.to_string();
                            }
                        }
                    }
                }
            }
            if !cwd.is_empty() {
                break;
            }
        }
        file.seek(SeekFrom::Start(start_offset))?;
    }

    let mut reader = BufReader::new(file);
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
        let obj_opt = if !line_buf.ends_with('\n') {
            if trimmed.is_empty() {
                cursor += bytes_read as u64;
                continue;
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(v) => Some(v),
                Err(_) => break,
            }
        } else if trimmed.is_empty() {
            cursor += bytes_read as u64;
            line_idx += 1;
            continue;
        } else {
            None
        };
        cursor += bytes_read as u64;
        let (msg_key, tool_key) = if start_offset > 0 {
            (format!("off-{line_start}"), format!("tool-off-{line_start}"))
        } else {
            (format!("line-{line_idx}"), format!("tool-{line_idx}"))
        };
        line_idx += 1;
        let obj = match obj_opt {
            Some(v) => v,
            None => match serde_json::from_str::<Value>(trimmed) {
                Ok(v) => v,
                Err(_) => continue,
            },
        };
        parse_codex_value(
            &obj,
            &msg_key,
            &tool_key,
            &origin_path,
            &mut session_id,
            &mut cwd,
            &mut project_cache,
            &mut events,
        );
    }
    Ok((events, cursor))
}

#[allow(clippy::too_many_arguments)]
fn parse_codex_line(
    line: &str,
    fallback_msg_key: &str,
    fallback_tool_key: &str,
    origin_path: &str,
    session_id: &mut String,
    cwd: &mut String,
    project_cache: &mut HashMap<String, (String, String)>,
    events: &mut Vec<NewEvent>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
        return;
    };
    parse_codex_value(
        &obj,
        fallback_msg_key,
        fallback_tool_key,
        origin_path,
        session_id,
        cwd,
        project_cache,
        events,
    );
}

#[allow(clippy::too_many_arguments)]
fn parse_codex_value(
    obj: &Value,
    fallback_msg_key: &str,
    fallback_tool_key: &str,
    origin_path: &str,
    session_id: &mut String,
    cwd: &mut String,
    project_cache: &mut HashMap<String, (String, String)>,
    events: &mut Vec<NewEvent>,
) {
    let top_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    let Some(payload) = obj.get("payload") else {
        return;
    };

    if top_type == "session_meta" {
        if let Some(id) = payload
            .get("id")
            .or_else(|| payload.get("session_id"))
            .and_then(Value::as_str)
        {
            if !id.is_empty() {
                *session_id = id.to_string();
            }
        }
        if let Some(c) = payload.get("cwd").and_then(Value::as_str) {
            if !c.is_empty() {
                *cwd = c.to_string();
            }
        }
        return;
    }

    if top_type == "turn_context" {
        if cwd.is_empty() {
            if let Some(c) = payload.get("cwd").and_then(Value::as_str) {
                if !c.is_empty() {
                    *cwd = c.to_string();
                }
            }
        }
        return;
    }

    if top_type != "response_item" {
        return;
    }

    let payload_type = payload.get("type").and_then(Value::as_str).unwrap_or("");
    let role = payload
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();

    // MUST skip developer prompt blocks and tool definitions
    if role == "developer" || role == "system" || payload_type == "additional_tools" {
        return;
    }

    let ts_raw = obj.get("timestamp").and_then(Value::as_str);
    let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
    let (project, project_path) = finalize_project_cached(project_cache, cwd, "codex");

    match payload_type {
        "message" => {
            if !matches!(role.as_str(), "user" | "assistant") {
                return;
            }
            let Some(content_val) = payload.get("content") else {
                return;
            };
            let (content, tool_summary) = extract_content_and_tools(content_val);
            if content.trim().is_empty() && tool_summary.trim().is_empty() {
                return;
            }
            let trimmed_content = content.trim_start();
            if role == "user"
                && (trimmed_content.starts_with("<environment_context>")
                    || trimmed_content.starts_with("# AGENTS.md instructions")
                    || trimmed_content.starts_with("<permissions instructions>"))
            {
                return;
            }
            let (final_role, final_content) = if content.trim().is_empty() {
                ("tool".to_string(), tool_summary.clone())
            } else {
                (role, content)
            };
            let key = payload
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(fallback_msg_key);
            events.push(NewEvent {
                event_uid: make_uid("codex", session_id, key, &final_content),
                source: "codex".to_string(),
                session_id: session_id.clone(),
                project,
                project_path,
                title: String::new(),
                role: final_role,
                content: final_content,
                raw_tool_summary: tool_summary,
                ts,
                ts_epoch,
                origin_path: origin_path.to_string(),
                meta_json: "{}".to_string(),
            });
        }
        "custom_tool_call" | "function_call" => {
            let name = payload
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("tool");
            let input = payload
                .get("input")
                .or_else(|| payload.get("arguments"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let summary = format!("{name}({})", truncate_chars(input.trim(), 120));
            let key = payload
                .get("call_id")
                .or_else(|| payload.get("id"))
                .and_then(Value::as_str)
                .unwrap_or(fallback_tool_key);
            events.push(NewEvent {
                event_uid: make_uid("codex", session_id, key, &summary),
                source: "codex".to_string(),
                session_id: session_id.clone(),
                project,
                project_path,
                title: String::new(),
                role: "tool".to_string(),
                content: summary.clone(),
                raw_tool_summary: name.to_string(),
                ts,
                ts_epoch,
                origin_path: origin_path.to_string(),
                meta_json: "{}".to_string(),
            });
        }
        _ => {}
    }
}
