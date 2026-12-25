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

/// Sync Claude Code sessions from `<claude_projects_dir>/**/*.jsonl`.
pub fn sync_claude(db: &MemoryDb, projects_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "claude".to_string(),
        ..Default::default()
    };
    if !projects_dir.exists() {
        return Ok(stats);
    }

    for entry in WalkDir::new(projects_dir)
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
        let source_key = format!("claude:{}", path.display());
        if should_skip_file(db, &source_key, mtime, size).is_some() {
            stats.files_skipped += 1;
            continue;
        }

        match parse_claude_file(path) {
            Ok(events) => {
                apply_batch_stats(db, &events, &mut stats)?;
                save_file_watermark(db, &source_key, "claude", path, mtime, size, size, 0)?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }
    Ok(stats)
}

fn parse_claude_file(path: &Path) -> Result<Vec<NewEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("claude-session")
        .to_string();
    let fallback_proj = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("general")
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();

    let mut events = Vec::new();
    let mut session_title = String::new();
    let mut session_cwd = String::new();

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
        if let Some(cwd) = obj.get("cwd").and_then(Value::as_str) {
            if !cwd.trim().is_empty() {
                session_cwd = cwd.trim().to_string();
            }
        }

        if rec_type == "ai-title" {
            if let Some(t) = obj.get("aiTitle").and_then(Value::as_str) {
                if !t.trim().is_empty() {
                    session_title = t.trim().to_string();
                }
            }
            continue;
        }

        if !matches!(rec_type, "user" | "assistant") {
            continue;
        }

        let session_id = obj
            .get("sessionId")
            .or_else(|| obj.get("session_id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&fallback_sid)
            .to_string();
        let cwd = obj
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or(&session_cwd);
        let (project, project_path) = finalize_project(cwd, &fallback_proj);

        let message = obj.get("message");
        let role = message
            .and_then(|m| m.get("role"))
            .and_then(Value::as_str)
            .unwrap_or(rec_type)
            .to_ascii_lowercase();
        if !matches!(role.as_str(), "user" | "assistant") {
            continue;
        }
        let Some(content_val) = message.and_then(|m| m.get("content")) else {
            continue;
        };
        let (content, tool_summary) = extract_content_and_tools(content_val);
        if content.trim().is_empty() && tool_summary.trim().is_empty() {
            continue;
        }
        let (final_role, final_content) = if content.trim().is_empty() {
            ("tool".to_string(), tool_summary.clone())
        } else {
            (role, content)
        };

        let ts_raw = obj.get("timestamp").and_then(Value::as_str);
        let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
        let key = obj
            .get("uuid")
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("line-{line_idx}"));

        events.push(NewEvent {
            event_uid: make_uid("claude", &session_id, &key, &final_content),
            source: "claude".to_string(),
            session_id,
            project,
            project_path,
            title: session_title.clone(),
            role: final_role,
            content: final_content,
            raw_tool_summary: tool_summary,
            ts,
            ts_epoch,
            origin_path: origin_path.clone(),
            meta_json: "{}".to_string(),
        });
    }

    if !session_title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = session_title.clone();
            }
        }
    }
    Ok(events)
}
