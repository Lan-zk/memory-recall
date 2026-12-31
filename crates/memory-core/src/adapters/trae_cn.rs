use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::adapters::{
    file_mtime_and_size, finalize_project, finalize_project_cached, flush_events_and_watermarks,
    make_uid, make_watermark,
};
use crate::db::MemoryDb;
use crate::error::{MemoryError, Result};
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::redact::redact_secrets;
use crate::text::{fnv1a_64, normalize_timestamp, now_iso_and_epoch, truncate_chars};

const MAX_TRAE_EVENT_BYTES: usize = 8 << 20;

/// Sync Trae CN conversations strictly from opt-in hook-capture / manual Markdown folders.
/// Never touches Trae CN's protected native database.
pub fn sync_trae_cn(db: &MemoryDb, capture_dirs: &[PathBuf]) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "trae_cn".to_string(),
        ..Default::default()
    };

    let watermarks = db.list_watermarks_for_source("trae_cn").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

    for dir in capture_dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if fname.starts_with('.') {
                continue;
            }
            let lower = fname.to_ascii_lowercase();
            let is_md = lower.ends_with(".md");
            let is_jsonl = lower.ends_with(".jsonl");
            if !is_md && !is_jsonl {
                continue;
            }
            stats.files_scanned += 1;
            let Some((mtime, size)) = file_mtime_and_size(&path) else {
                continue;
            };
            let source_key = format!("trae_cn:{}", path.display());
            if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == mtime && wm.size == size)
            {
                stats.files_skipped += 1;
                continue;
            }

            let parsed = if is_md {
                parse_trae_markdown(&path)
            } else {
                parse_trae_jsonl(&path)
            };
            match parsed {
                Ok(events) => {
                    pending_events.extend(events);
                    pending_wms.push(make_watermark(
                        source_key,
                        "trae_cn",
                        &path,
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
    }

    flush_events_and_watermarks(db, &mut pending_events, &mut pending_wms, &mut stats)?;
    Ok(stats)
}

fn parse_trae_jsonl(path: &Path) -> Result<Vec<NewEvent>> {
    let raw = fs::read_to_string(path)?;
    let session_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("trae-session")
        .to_string();
    let origin = path.to_string_lossy().into_owned();
    let mut cwd = String::new();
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
        let role = obj.get("role").and_then(Value::as_str).unwrap_or("");
        if role != "user" && role != "assistant" {
            continue;
        }
        let text = obj.get("content").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if let Some(c) = obj.get("cwd").and_then(Value::as_str) {
            if !c.is_empty() {
                cwd = c.to_string();
            }
        }
        let (project, project_path) =
            finalize_project_cached(&mut project_cache, &cwd, "trae_cn");
        let (ts, ts_epoch) =
            normalize_timestamp(obj.get("timestamp").and_then(Value::as_str), None);
        let key = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| idx.to_string());
        events.push(NewEvent {
            event_uid: make_uid("trae_cn", &session_id, &key, text),
            source: "trae_cn".to_string(),
            session_id: session_id.clone(),
            project,
            project_path,
            title: String::new(),
            role: role.to_string(),
            content: truncate_chars(text, 16_000),
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }
    Ok(events)
}

fn parse_trae_markdown(path: &Path) -> Result<Vec<NewEvent>> {
    let raw = fs::read_to_string(path)?;
    let text = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .trim()
        .to_string();
    if text.is_empty() {
        return Ok(Vec::new());
    }

    static ROLE_RE: OnceLock<Regex> = OnceLock::new();
    let role_re = ROLE_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^\s*(?:#{1,6}\s+|\*\*|\[)?(user|you|human|用户|我|提问|assistant|ai|trae(?: cn| ai)?|builder|solo|智能助手|助手|回答)(?:\*\*|\])?\s*(?:[:：]\s*(?:\*\*\s*)?(.*))?$",
        )
        .unwrap()
    });

    let session_id = format!("trae-md-{:016x}", fnv1a_64(text.as_bytes()));
    let (project, project_path) = finalize_project("", "trae_cn");
    let origin = path.to_string_lossy().into_owned();
    let (ts, ts_epoch) = normalize_timestamp(None, None);

    let mut title = String::new();
    let mut current_role: Option<&'static str> = None;
    let mut body: Vec<String> = Vec::new();
    let mut fence = String::new();
    let mut events = Vec::new();

    let flush = |role_opt: Option<&'static str>,
                 buf: &mut Vec<String>,
                 events: &mut Vec<NewEvent>,
                 title: &str| {
        if let Some(role) = role_opt {
            let content = buf.join("\n").trim().to_string();
            if !content.is_empty() {
                let idx = events.len();
                events.push(NewEvent {
                    event_uid: make_uid("trae_cn", &session_id, &idx.to_string(), &content),
                    source: "trae_cn".to_string(),
                    session_id: session_id.clone(),
                    project: project.clone(),
                    project_path: project_path.clone(),
                    title: title.to_string(),
                    role: role.to_string(),
                    content: truncate_chars(&content, 16_000),
                    raw_tool_summary: String::new(),
                    ts: ts.clone(),
                    ts_epoch,
                    origin_path: origin.clone(),
                    meta_json: "{}".to_string(),
                });
            }
        }
        buf.clear();
    };

    for line in text.lines() {
        let marker = line.trim();
        if !fence.is_empty() {
            body.push(line.to_string());
            let ch = fence.chars().next().unwrap_or('`');
            if marker.starts_with(&fence) && marker.chars().all(|c| c == ch) {
                fence.clear();
            }
            continue;
        }
        if marker.starts_with("```") || marker.starts_with("~~~") {
            let ch = marker.chars().next().unwrap();
            let count = marker.chars().take_while(|&c| c == ch).count();
            fence = std::iter::repeat_n(ch, count).collect();
            body.push(line.to_string());
            continue;
        }
        if let Some(caps) = role_re.captures(line) {
            flush(current_role, &mut body, &mut events, &title);
            let kw = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_ascii_lowercase();
            current_role = if matches!(kw.as_str(), "user" | "you" | "human" | "用户" | "我" | "提问")
            {
                Some("user")
            } else {
                Some("assistant")
            };
            if let Some(rest) = caps.get(2) {
                let r = rest.as_str();
                if !r.is_empty() {
                    body.push(r.to_string());
                }
            }
        } else {
            if current_role.is_none() && title.is_empty() {
                if let Some(h) = marker.strip_prefix("# ") {
                    title = h.trim().to_string();
                }
            }
            body.push(line.to_string());
        }
    }
    flush(current_role, &mut body, &mut events, &title);

    if events.is_empty() {
        let fallback_title = if !title.is_empty() {
            title
        } else {
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Trae CN")
                .to_string()
        };
        events.push(NewEvent {
            event_uid: make_uid("trae_cn", &session_id, "document", &text),
            source: "trae_cn".to_string(),
            session_id,
            project,
            project_path,
            title: fallback_title,
            role: "assistant".to_string(),
            content: truncate_chars(&text, 16_000),
            raw_tool_summary: String::new(),
            ts,
            ts_epoch,
            origin_path: origin,
            meta_json: "{}".to_string(),
        });
    } else if !title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = title.clone();
            }
        }
    }

    Ok(events)
}

/// Append a redacted Trae CN hook event (`UserPromptSubmit` or `Stop`) to `<capture_dir>/<sha256>.jsonl`.
pub fn capture_trae_hook_event(capture_dir: &Path, input_bytes: &[u8]) -> Result<bool> {
    if input_bytes.len() > MAX_TRAE_EVENT_BYTES {
        return Err(MemoryError::InvalidInput("Trae CN hook payload too large".into()));
    }
    let clean = input_bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(input_bytes);
    let doc: Value = serde_json::from_slice(clean)
        .map_err(|e| MemoryError::InvalidInput(format!("invalid Trae CN hook JSON: {e}")))?;
    let session = doc
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if session.is_empty() {
        return Err(MemoryError::InvalidInput("missing session_id in Trae CN event".into()));
    }
    let event_name = doc
        .get("hook_event_name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let (role, raw_text) = match event_name {
        "UserPromptSubmit" => (
            "user",
            doc.get("prompt").and_then(Value::as_str).unwrap_or(""),
        ),
        "Stop" => (
            "assistant",
            doc.get("last_assistant_message")
                .and_then(Value::as_str)
                .unwrap_or(""),
        ),
        _ => return Ok(false),
    };
    if raw_text.trim().is_empty() {
        return Ok(false);
    }

    fs::create_dir_all(capture_dir)?;
    let mut hasher = Sha256::new();
    hasher.update(session.as_bytes());
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let path = capture_dir.join(format!("{digest}.jsonl"));

    let redacted = redact_secrets(raw_text);
    let cwd = doc.get("cwd").and_then(Value::as_str).unwrap_or("");
    let (now_iso, _) = now_iso_and_epoch();
    let line = json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "role": role,
        "content": redacted,
        "cwd": cwd,
        "timestamp": now_iso,
    });

    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(file, "{line}")?;
    Ok(true)
}
