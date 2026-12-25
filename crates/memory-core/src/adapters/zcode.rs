use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project, make_uid,
    save_file_watermark, should_skip_file,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::normalize_timestamp;

/// Sync ZCode sessions from `<zcode_sessions_dir>/**/*.jsonl`.
/// Gracefully returns empty stats if the directory does not exist.
pub fn sync_zcode(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "zcode".to_string(),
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
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("zcode:{}", path.display());
        if should_skip_file(db, &source_key, mtime, size).is_some() {
            stats.files_skipped += 1;
            continue;
        }

        match parse_zcode_file(path) {
            Ok(events) => {
                apply_batch_stats(db, &events, &mut stats)?;
                save_file_watermark(db, &source_key, "zcode", path, mtime, size, size, 0)?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }
    Ok(stats)
}

fn parse_zcode_file(path: &Path) -> Result<Vec<NewEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("zcode-session")
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();

    let mut events = Vec::new();
    let mut title = String::new();
    let mut cwd = String::new();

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
        if let Some(c) = obj.get("cwd").and_then(Value::as_str) {
            if !c.is_empty() {
                cwd = c.to_string();
            }
        }
        if let Some(t) = obj.get("title").and_then(Value::as_str) {
            if !t.trim().is_empty() {
                title = t.trim().to_string();
            }
        }
        let role = obj
            .get("role")
            .or_else(|| obj.get("message").and_then(|m| m.get("role")))
            .or_else(|| obj.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(role.as_str(), "user" | "assistant") {
            continue;
        }
        let content_val = obj
            .get("content")
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("message").and_then(|m| m.get("content")));
        let Some(cv) = content_val else {
            continue;
        };
        let (content, tools) = extract_content_and_tools(cv);
        if content.is_empty() && tools.is_empty() {
            continue;
        }
        let session_id = obj
            .get("session_id")
            .or_else(|| obj.get("sessionId"))
            .and_then(Value::as_str)
            .unwrap_or(&fallback_sid)
            .to_string();
        let (project, project_path) = finalize_project(&cwd, "zcode");
        let ts_raw = obj
            .get("timestamp")
            .or_else(|| obj.get("ts"))
            .and_then(Value::as_str);
        let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
        let key = obj
            .get("id")
            .or_else(|| obj.get("uuid"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("line-{line_idx}"));

        events.push(NewEvent {
            event_uid: make_uid("zcode", &session_id, &key, &content),
            source: "zcode".to_string(),
            session_id,
            project,
            project_path,
            title: title.clone(),
            role,
            content,
            raw_tool_summary: tools,
            ts,
            ts_epoch,
            origin_path: origin_path.clone(),
            meta_json: "{}".to_string(),
        });
    }
    Ok(events)
}
