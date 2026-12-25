use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, file_mtime_and_size, finalize_project, make_uid, save_file_watermark,
    should_skip_file,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::normalize_timestamp;

/// Sync Antigravity/Orca transcripts from
/// `<antigravity_sessions_dir>/**/brain/*/.system_generated/logs/transcript.jsonl`.
/// Parses `USER_INPUT` (stripping `<USER_REQUEST>` wrapper), `PLANNER_RESPONSE` + tool summaries,
/// and `CHECKPOINT`. Skips noisy `GENERIC` and `SYSTEM_MESSAGE` entries.
pub fn sync_antigravity(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "antigravity".to_string(),
        ..Default::default()
    };
    if !sessions_dir.exists() {
        return Ok(stats);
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
        let path_str = path.to_string_lossy();
        if !path_str.ends_with(".system_generated/logs/transcript.jsonl")
            && !path_str.ends_with(".system_generated\\logs\\transcript.jsonl")
        {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("antigravity:{}", path.display());
        if should_skip_file(db, &source_key, mtime, size).is_some() {
            stats.files_skipped += 1;
            continue;
        }

        match parse_antigravity_file(path) {
            Ok(events) => {
                apply_batch_stats(db, &events, &mut stats)?;
                save_file_watermark(db, &source_key, "antigravity", path, mtime, size, size, 0)?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }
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

fn parse_antigravity_file(path: &Path) -> Result<Vec<NewEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);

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
    let (project, project_path) = finalize_project("", session_hint);
    let origin_path = path.to_string_lossy().into_owned();

    let mut events = Vec::new();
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
            .unwrap_or_else(|| format!("line-{line_idx}"));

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
                    title: String::new(),
                    role: "user".to_string(),
                    content,
                    raw_tool_summary: String::new(),
                    ts,
                    ts_epoch,
                    origin_path: origin_path.clone(),
                    meta_json: "{}".to_string(),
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
                let content = if text.is_empty() {
                    format!("[tools: {tool_summary}]")
                } else {
                    text
                };
                events.push(NewEvent {
                    event_uid: make_uid("antigravity", &conv_id, &step_key, &content),
                    source: "antigravity".to_string(),
                    session_id: conv_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: String::new(),
                    role: "assistant".to_string(),
                    content,
                    raw_tool_summary: tool_summary,
                    ts,
                    ts_epoch,
                    origin_path: origin_path.clone(),
                    meta_json: "{}".to_string(),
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
                    title: String::new(),
                    role: "summary".to_string(),
                    content,
                    raw_tool_summary: String::new(),
                    ts,
                    ts_epoch,
                    origin_path: origin_path.clone(),
                    meta_json: "{}".to_string(),
                });
            }
            // Skip noisy GENERIC and SYSTEM_MESSAGE records
            _ => continue,
        }
    }
    Ok(events)
}
