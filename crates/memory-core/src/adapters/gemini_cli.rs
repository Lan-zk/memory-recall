use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    file_mtime_and_size, finalize_project, finalize_project_cached, flush_events_and_watermarks,
    make_uid, make_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::{normalize_timestamp, truncate_chars};

/// Sync Gemini CLI sessions from `<gemini_tmp_dir>/**/session-*.json(l)`.
pub fn sync_gemini_cli(db: &MemoryDb, gemini_tmp_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "gemini_cli".to_string(),
        ..Default::default()
    };
    if !gemini_tmp_dir.exists() {
        return Ok(stats);
    }

    static REMINDER_RE: OnceLock<Regex> = OnceLock::new();
    let reminder_re =
        REMINDER_RE.get_or_init(|| Regex::new(r"(?is)<system-reminder>.*?</system-reminder>").unwrap());
    let watermarks = db.list_watermarks_for_source("gemini_cli").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for entry in WalkDir::new(gemini_tmp_dir)
        .max_depth(5)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let is_json = fname.starts_with("session-") && fname.ends_with(".json");
        let is_jsonl = fname.starts_with("session-") && fname.ends_with(".jsonl");
        if !is_json && !is_jsonl {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("gemini_cli:{}", path.display());
        if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == mtime && wm.size == size) {
            stats.files_skipped += 1;
            continue;
        }

        let parsed = if is_jsonl {
            parse_gemini_jsonl(path, reminder_re)
        } else {
            parse_gemini_json(path, reminder_re)
        };
        match parsed {
            Ok(events) => {
                pending_events.extend(events);
                pending_wms.push(make_watermark(
                    source_key,
                    "gemini_cli",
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

fn read_project_root_marker(path: &Path) -> String {
    // `<gemini_tmp_dir>/<slug>/chats/session-*.json` -> `<slug>/.project_root`
    if let Some(chats_dir) = path.parent() {
        let marker = if chats_dir.file_name().and_then(|s| s.to_str()) == Some("chats") {
            chats_dir.parent().map(|p| p.join(".project_root"))
        } else {
            Some(chats_dir.join(".project_root"))
        };
        if let Some(m) = marker {
            if let Ok(raw) = fs::read_to_string(m) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    String::new()
}

fn extract_gemini_text(val: &Value, reminder_re: &Regex) -> String {
    let raw = match val {
        Value::String(s) => s.clone(),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                if let Some(s) = item.as_str() {
                    parts.push(s.to_string());
                } else if let Some(t) = item.get("text").and_then(Value::as_str) {
                    parts.push(t.to_string());
                }
            }
            parts.join("\n")
        }
        Value::Object(map) => map
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    };
    reminder_re.replace_all(&raw, "").trim().to_string()
}

fn map_gemini_role(raw: &str) -> Option<&'static str> {
    match raw.to_ascii_lowercase().as_str() {
        "user" | "human" => Some("user"),
        "gemini" | "assistant" | "model" => Some("assistant"),
        _ => None,
    }
}

fn parse_gemini_json(path: &Path, reminder_re: &Regex) -> Result<Vec<NewEvent>> {
    let raw = fs::read_to_string(path)?;
    let Ok(obj) = serde_json::from_str::<Value>(&raw) else {
        return Ok(Vec::new());
    };
    let Some(msgs) = obj.get("messages").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    let session_id = obj
        .get("sessionId")
        .or_else(|| obj.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("gemini-session")
                .to_string()
        });
    let mut cwd = obj
        .get("cwd")
        .or_else(|| obj.get("projectRoot"))
        .or_else(|| obj.get("workspace"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if cwd.is_empty() {
        cwd = read_project_root_marker(path);
    }
    let title = obj
        .get("title")
        .or_else(|| obj.get("summary"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let (project, project_path) = finalize_project(&cwd, "gemini_cli");
    let origin = path.to_string_lossy().into_owned();
    let mut events = Vec::new();

    for (idx, m) in msgs.iter().enumerate() {
        let role_raw = m
            .get("type")
            .or_else(|| m.get("role"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(role) = map_gemini_role(role_raw) else {
            continue;
        };
        let Some(cv) = m.get("content") else {
            continue;
        };
        let text = extract_gemini_text(cv, reminder_re);
        if text.is_empty() {
            continue;
        }
        let key = m
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| idx.to_string());
        let (ts, ts_epoch) = normalize_timestamp(m.get("timestamp").and_then(Value::as_str), None);
        events.push(NewEvent {
            event_uid: make_uid("gemini_cli", &session_id, &key, &text),
            source: "gemini_cli".to_string(),
            session_id: session_id.clone(),
            project: project.clone(),
            project_path: project_path.clone(),
            title: title.clone(),
            role: role.to_string(),
            content: truncate_chars(&text, 16_000),
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }
    Ok(events)
}

fn parse_gemini_jsonl(path: &Path, reminder_re: &Regex) -> Result<Vec<NewEvent>> {
    let raw = fs::read_to_string(path)?;
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("gemini-session")
        .to_string();
    let mut session_id = fallback_sid;
    let mut cwd = read_project_root_marker(path);
    let mut title = String::new();
    let origin = path.to_string_lossy().into_owned();
    let mut events = Vec::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(sid) = obj.get("sessionId").and_then(Value::as_str) {
            if !sid.is_empty() {
                session_id = sid.to_string();
            }
        }
        if let Some(c) = obj
            .get("cwd")
            .or_else(|| obj.get("projectRoot"))
            .and_then(Value::as_str)
        {
            if !c.is_empty() {
                cwd = c.to_string();
            }
        }
        if let Some(t) = obj
            .get("summary")
            .or_else(|| obj.get("title"))
            .and_then(Value::as_str)
        {
            if !t.trim().is_empty() {
                title = t.trim().to_string();
            }
        }
        let role_raw = obj
            .get("type")
            .or_else(|| obj.get("role"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(role) = map_gemini_role(role_raw) else {
            continue;
        };
        let Some(cv) = obj.get("content") else {
            continue;
        };
        let text = extract_gemini_text(cv, reminder_re);
        if text.is_empty() {
            continue;
        }
        let key = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| idx.to_string());
        let (ts, ts_epoch) = normalize_timestamp(obj.get("timestamp").and_then(Value::as_str), None);
        let (project, project_path) =
            finalize_project_cached(&mut project_cache, &cwd, "gemini_cli");
        events.push(NewEvent {
            event_uid: make_uid("gemini_cli", &session_id, &key, &text),
            source: "gemini_cli".to_string(),
            session_id: session_id.clone(),
            project,
            project_path,
            title: title.clone(),
            role: role.to_string(),
            content: truncate_chars(&text, 16_000),
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }
    if !title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = title.clone();
            }
        }
    }
    Ok(events)
}
