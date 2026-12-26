use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::dsh::split_zstd_frames;
use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project, make_uid,
    save_file_watermark, should_skip_file,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, truncate_chars};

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
            if !fname.starts_with("rollout-")
                || (!fname.ends_with(".jsonl") && !fname.ends_with(".jsonl.zst"))
            {
                continue;
            }
            stats.files_scanned += 1;
            let Some((mtime, size)) = file_mtime_and_size(path) else {
                continue;
            };
            let source_key = format!("codex:{}", path.display());
            if should_skip_file(db, &source_key, mtime, size).is_some() {
                stats.files_skipped += 1;
                continue;
            }

            match parse_codex_file(path) {
                Ok(events) => {
                    apply_batch_stats(db, &events, &mut stats)?;
                    save_file_watermark(db, &source_key, "codex", path, mtime, size, size, 0)?;
                }
                Err(e) => {
                    stats.warnings.push(format!("{}: {e}", path.display()));
                }
            }
        }
    }
    Ok(stats)
}

fn read_codex_lines(path: &Path) -> Result<Vec<String>> {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !fname.ends_with(".jsonl.zst") {
        let file = File::open(path)?;
        let reader = BufReader::new(file);
        return Ok(reader.lines().map_while(|l| l.ok()).collect());
    }
    let mut raw = Vec::new();
    File::open(path)?.read_to_end(&mut raw)?;
    if let Ok(decoded) = zstd::stream::decode_all(raw.as_slice()) {
        return Ok(String::from_utf8_lossy(&decoded)
            .lines()
            .map(str::to_string)
            .collect());
    }
    let mut out = String::new();
    for (s, e) in split_zstd_frames(&raw) {
        if let Ok(chunk) = zstd::stream::decode_all(&raw[s..e]) {
            out.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    Ok(out.lines().map(str::to_string).collect())
}

fn parse_codex_file(path: &Path) -> Result<Vec<NewEvent>> {
    let lines = read_codex_lines(path)?;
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

    for (line_idx, line) in lines.into_iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let top_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(payload) = obj.get("payload") else {
            continue;
        };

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
            continue;
        }

        if top_type == "turn_context" {
            if cwd.is_empty() {
                if let Some(c) = payload.get("cwd").and_then(Value::as_str) {
                    if !c.is_empty() {
                        cwd = c.to_string();
                    }
                }
            }
            continue;
        }

        if top_type != "response_item" {
            continue;
        }

        let payload_type = payload.get("type").and_then(Value::as_str).unwrap_or("");
        let role = payload
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();

        // MUST skip developer prompt blocks and tool definitions
        if role == "developer" || role == "system" || payload_type == "additional_tools" {
            continue;
        }

        let ts_raw = obj.get("timestamp").and_then(Value::as_str);
        let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
        let (project, project_path) = finalize_project(&cwd, "codex");

        match payload_type {
            "message" => {
                if !matches!(role.as_str(), "user" | "assistant") {
                    continue;
                }
                let Some(content_val) = payload.get("content") else {
                    continue;
                };
                let (content, tool_summary) = extract_content_and_tools(content_val);
                if content.trim().is_empty() && tool_summary.trim().is_empty() {
                    continue;
                }
                let trimmed_content = content.trim_start();
                if role == "user"
                    && (trimmed_content.starts_with("<environment_context>")
                        || trimmed_content.starts_with("# AGENTS.md instructions")
                        || trimmed_content.starts_with("<permissions instructions>"))
                {
                    continue;
                }
                let (final_role, final_content) = if content.trim().is_empty() {
                    ("tool".to_string(), tool_summary.clone())
                } else {
                    (role, content)
                };
                let key = payload
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("line-{line_idx}"));
                events.push(NewEvent {
                    event_uid: make_uid("codex", &session_id, &key, &final_content),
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
                    origin_path: origin_path.clone(),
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
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("tool-{line_idx}"));
                events.push(NewEvent {
                    event_uid: make_uid("codex", &session_id, &key, &summary),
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
                    origin_path: origin_path.clone(),
                    meta_json: "{}".to_string(),
                });
            }
            _ => {}
        }
    }
    Ok(events)
}
