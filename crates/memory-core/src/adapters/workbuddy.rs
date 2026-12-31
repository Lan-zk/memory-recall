use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    extract_content_and_tools, file_mtime_and_size, finalize_project_cached,
    flush_events_and_watermarks, make_uid, make_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::{normalize_timestamp, truncate_chars};

/// Strip leading `<system-reminder>...</system-reminder>` blocks and unwrap
/// `<user_query>...</user_query>` or `<query>...</query>` wrappers when deriving a clean title.
pub fn clean_workbuddy_title(raw: &str) -> String {
    static REMINDER_RE: OnceLock<Regex> = OnceLock::new();
    static QUERY_OPEN_RE: OnceLock<Regex> = OnceLock::new();
    static QUERY_CLOSE_RE: OnceLock<Regex> = OnceLock::new();

    let reminder_re = REMINDER_RE.get_or_init(|| {
        Regex::new(r"(?is)^\s*<system-reminder(?:\s[^>]*)?>.*?</system-reminder\s*>").unwrap()
    });
    let query_open_re =
        QUERY_OPEN_RE.get_or_init(|| Regex::new(r"(?is)^<(?:user_query|query)(?:\s+[^>]*)?>").unwrap());
    let query_close_re =
        QUERY_CLOSE_RE.get_or_init(|| Regex::new(r"(?is)</(?:user_query|query)\s*>").unwrap());

    let mut text = raw.trim().to_string();
    loop {
        if let Some(m) = reminder_re.find(&text) {
            text = text[m.end()..].trim().to_string();
        } else {
            break;
        }
    }
    if text.to_ascii_lowercase().starts_with("<system-reminder") {
        return String::new();
    }
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let unwrapped = if let Some(m) = query_open_re.find(&normalized) {
        let after = &normalized[m.end()..];
        if let Some(cm) = query_close_re.find(after) {
            after[..cm.start()].trim().to_string()
        } else {
            after.trim().to_string()
        }
    } else {
        normalized
    };
    truncate_chars(&unwrapped, 90)
}

/// Sync WorkBuddy sessions from `<projects_dir>/**/*.jsonl`, skipping `agent-*.jsonl`.
pub fn sync_workbuddy(db: &MemoryDb, projects_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "workbuddy".to_string(),
        ..Default::default()
    };
    if !projects_dir.exists() {
        return Ok(stats);
    }

    let watermarks = db.list_watermarks_for_source("workbuddy").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for entry in WalkDir::new(projects_dir)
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
        if !fname.ends_with(".jsonl") || fname.starts_with("agent-") {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("workbuddy:{}", path.display());
        if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == mtime && wm.size == size) {
            stats.files_skipped += 1;
            continue;
        }

        match parse_workbuddy_file(path, "workbuddy") {
            Ok(events) => {
                pending_events.extend(events);
                pending_wms.push(make_watermark(
                    source_key,
                    "workbuddy",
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

    flush_events_and_watermarks(db, &mut pending_events, &mut pending_wms, &mut stats)?;
    Ok(stats)
}

pub(crate) fn parse_workbuddy_file(path: &Path, source: &str) -> Result<Vec<NewEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("workbuddy-session")
        .to_string();
    let origin = path.to_string_lossy().into_owned();

    let mut session_id = fallback_sid;
    let mut cwd = String::new();
    let mut custom_title = String::new();
    let mut first_user = String::new();
    let mut events = Vec::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    for (idx, line) in reader.lines().enumerate() {
        let Ok(line) = line else { continue };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(sid) = obj
            .get("sessionId")
            .or_else(|| obj.get("session_id"))
            .and_then(Value::as_str)
        {
            if !sid.is_empty() {
                session_id = sid.to_string();
            }
        }
        if let Some(c) = obj.get("cwd").and_then(Value::as_str) {
            if !c.is_empty() {
                cwd = c.to_string();
            }
        }
        let ev_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        if ev_type == "custom-title" || ev_type == "ai-title" {
            if let Some(t) = obj
                .get("customTitle")
                .or_else(|| obj.get("aiTitle"))
                .or_else(|| obj.get("title"))
                .and_then(Value::as_str)
            {
                let cleaned = clean_workbuddy_title(t);
                if !cleaned.is_empty() {
                    custom_title = cleaned;
                }
            }
            continue;
        }
        let role_raw = obj
            .get("role")
            .or_else(|| obj.get("message").and_then(|m| m.get("role")))
            .and_then(Value::as_str)
            .or_else(|| (ev_type == "user" || ev_type == "assistant").then_some(ev_type))
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(role_raw.as_str(), "user" | "assistant" | "human") {
            continue;
        }
        let role = if role_raw == "human" {
            "user"
        } else {
            role_raw.as_str()
        };
        let Some(cv) = obj
            .get("content")
            .or_else(|| obj.get("message").and_then(|m| m.get("content")))
            .or_else(|| obj.get("text"))
        else {
            continue;
        };
        let (content, tools) = extract_content_and_tools(cv);
        if content.trim().is_empty() && tools.trim().is_empty() {
            continue;
        }
        let final_content = if content.trim().is_empty() {
            format!("[tool: {tools}]")
        } else {
            content
        };
        let final_role = if content_is_tool_only(&final_content, &tools) {
            "tool"
        } else {
            role
        };
        if final_role == "user" && first_user.is_empty() {
            let cleaned = clean_workbuddy_title(&final_content);
            if !cleaned.is_empty() {
                first_user = cleaned;
            }
        }
        let (project, project_path) = finalize_project_cached(&mut project_cache, &cwd, source);
        let ts_raw = obj
            .get("timestamp")
            .or_else(|| obj.get("ts"))
            .and_then(Value::as_str);
        let ts_num = obj
            .get("timestamp")
            .or_else(|| obj.get("ts"))
            .and_then(Value::as_i64);
        let (ts, ts_epoch) = normalize_timestamp(ts_raw, ts_num);
        let key = obj
            .get("uuid")
            .or_else(|| obj.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("l-{idx}"));
        events.push(NewEvent {
            event_uid: make_uid(source, &session_id, &key, &final_content),
            source: source.to_string(),
            session_id: session_id.clone(),
            project,
            project_path,
            title: String::new(),
            role: final_role.to_string(),
            content: truncate_chars(&final_content, 16_000),
            raw_tool_summary: tools,
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }

    let final_title = if !custom_title.is_empty() {
        custom_title
    } else {
        first_user
    };
    if !final_title.is_empty() {
        for ev in &mut events {
            ev.title = final_title.clone();
        }
    }
    Ok(events)
}

fn content_is_tool_only(content: &str, tools: &str) -> bool {
    !tools.is_empty() && content == format!("[tool: {tools}]")
}
