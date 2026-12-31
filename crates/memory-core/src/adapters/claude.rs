use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Component, Path};

use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    extract_content_and_tools, file_mtime_and_size, finalize_project_cached,
    flush_events_and_watermarks, make_uid, make_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, WatermarkRecord};
use crate::text::normalize_timestamp;

const FLUSH_EVENTS_THRESHOLD: usize = 2000;

/// Sync Claude Code sessions from `<claude_projects_dir>/**/*.jsonl` using batched
/// watermarks and incremental `byte_offset` seeking for appended transcripts.
pub fn sync_claude(db: &MemoryDb, projects_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "claude".to_string(),
        ..Default::default()
    };
    if !projects_dir.exists() {
        return Ok(stats);
    }

    let watermarks = db.list_watermarks_for_source("claude").unwrap_or_default();
    let mut pending_events: Vec<NewEvent> = Vec::new();
    let mut pending_wms: Vec<WatermarkRecord> = Vec::new();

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

        match parse_claude_file_incremental(path, projects_dir, start_offset) {
            Ok((events, new_offset)) => {
                pending_events.extend(events);
                pending_wms.push(make_watermark(
                    source_key,
                    "claude",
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
    flush_events_and_watermarks(db, &mut pending_events, &mut pending_wms, &mut stats)?;
    Ok(stats)
}

fn detect_claude_path_hints(path: &Path, projects_dir: &Path) -> (bool, bool, Option<String>, String) {
    let filename_is_agent = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase().starts_with("agent-"))
        .unwrap_or(false);

    let rel_comps: Vec<String> = path
        .strip_prefix(projects_dir)
        .unwrap_or(path)
        .components()
        .filter_map(|c| match c {
            Component::Normal(os) => Some(os.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();

    let subagents_idx = rel_comps
        .iter()
        .position(|c| c.eq_ignore_ascii_case("subagents"));
    let in_subagents_dir = subagents_idx.is_some();

    // Layout: <projects_dir>/<encoded-project>/<parent-session-id>/subagents/agent-*.jsonl
    // If `subagents` is directly under `<encoded-project>` (idx == 1), that parent is the project dir.
    let subagents_parent_dir = subagents_idx.and_then(|idx| {
        if path.strip_prefix(projects_dir).is_ok() {
            if idx >= 2 {
                Some(rel_comps[idx - 1].clone())
            } else {
                None
            }
        } else if idx >= 1 && !rel_comps[idx - 1].starts_with('-') {
            Some(rel_comps[idx - 1].clone())
        } else {
            None
        }
    });

    let fallback_proj = if path.strip_prefix(projects_dir).is_ok() && rel_comps.len() >= 2 {
        rel_comps[0].clone()
    } else {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("general")
            .to_string()
    };

    (
        in_subagents_dir,
        filename_is_agent,
        subagents_parent_dir,
        fallback_proj,
    )
}

fn parse_claude_file_incremental(
    path: &Path,
    projects_dir: &Path,
    start_offset: u64,
) -> Result<(Vec<NewEvent>, u64)> {
    let mut file = File::open(path)?;
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("claude-session")
        .to_string();
    let (in_subagents_dir, filename_is_agent, subagents_parent_dir, fallback_proj) =
        detect_claude_path_hints(path, projects_dir);
    let is_subagent_file = in_subagents_dir || filename_is_agent;
    let origin_path = path.to_string_lossy().into_owned();

    let mut events = Vec::new();
    let mut session_title = String::new();
    let mut session_cwd = String::new();
    let mut project_cache: HashMap<String, (String, String)> = HashMap::new();

    if start_offset > 0 {
        let mut hdr_reader = BufReader::new(&file);
        let mut hdr_line = String::new();
        for _ in 0..8 {
            hdr_line.clear();
            let Ok(n) = hdr_reader.read_line(&mut hdr_line) else {
                break;
            };
            if n == 0 {
                break;
            }
            let trimmed = hdr_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(obj) = serde_json::from_str::<Value>(trimmed) {
                if session_cwd.is_empty() {
                    if let Some(cwd) = obj.get("cwd").and_then(Value::as_str) {
                        if !cwd.trim().is_empty() {
                            session_cwd = cwd.trim().to_string();
                        }
                    }
                }
                if obj.get("type").and_then(Value::as_str) == Some("ai-title") {
                    if let Some(t) = obj.get("aiTitle").and_then(Value::as_str) {
                        if !t.trim().is_empty() {
                            session_title = t.trim().to_string();
                        }
                    }
                }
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
        let obj = if !line_buf.ends_with('\n') {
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
            let current_idx_tmp = line_idx;
            line_idx += 1;
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                let _ = current_idx_tmp;
                continue;
            };
            let _ = current_idx_tmp;
            v
        };
        let current_idx = if !line_buf.ends_with('\n') {
            cursor += bytes_read as u64;
            let idx = line_idx;
            line_idx += 1;
            idx
        } else {
            line_idx - 1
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

        let line_sidechain = obj
            .get("isSidechain")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let is_subagent = is_subagent_file || line_sidechain;

        let json_sid = obj
            .get("sessionId")
            .or_else(|| obj.get("session_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let explicit_parent = obj
            .get("parentSessionId")
            .or_else(|| obj.get("parent_session_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (session_id, parent_session_id) = if is_subagent_file {
            let json_sid_is_parent = json_sid
                .map(|sid| {
                    subagents_parent_dir.as_deref() == Some(sid)
                        || (filename_is_agent
                            && sid != fallback_sid
                            && !sid.to_ascii_lowercase().starts_with("agent-"))
                })
                .unwrap_or(false);
            if json_sid_is_parent {
                let parent = explicit_parent
                    .or(json_sid)
                    .map(str::to_string)
                    .or_else(|| subagents_parent_dir.clone());
                (fallback_sid.clone(), parent)
            } else {
                let sid = json_sid.unwrap_or(&fallback_sid).to_string();
                let parent = explicit_parent.map(str::to_string).or_else(|| {
                    subagents_parent_dir
                        .as_ref()
                        .filter(|p| p.as_str() != sid.as_str())
                        .cloned()
                });
                (sid, parent)
            }
        } else {
            let sid = json_sid.unwrap_or(&fallback_sid).to_string();
            let parent = if line_sidechain {
                explicit_parent
                    .filter(|p| *p != sid.as_str())
                    .map(str::to_string)
            } else {
                None
            };
            (sid, parent)
        };

        let cwd = obj
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or(&session_cwd);
        let (project, project_path) = finalize_project_cached(&mut project_cache, cwd, &fallback_proj);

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
            .unwrap_or_else(|| {
                if start_offset > 0 {
                    format!("off-{line_start}")
                } else {
                    format!("line-{current_idx}")
                }
            });

        let meta_json = if is_subagent {
            let mut meta = serde_json::Map::new();
            meta.insert("is_subagent".to_string(), Value::Bool(true));
            if let Some(ref psid) = parent_session_id {
                if !psid.is_empty() && psid != &session_id {
                    meta.insert(
                        "parent_session_id".to_string(),
                        Value::String(psid.clone()),
                    );
                }
            }
            if line_sidechain {
                meta.insert("is_sidechain".to_string(), Value::Bool(true));
            }
            Value::Object(meta).to_string()
        } else {
            "{}".to_string()
        };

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
            meta_json,
        });
    }

    // Skip memory-recall's own headless organize runs (`<task_config>` prompt): they are
    // synthetic CLI invocations, not user conversations, and must never feed back into L2.
    if events
        .iter()
        .find(|e| e.role == "user")
        .is_some_and(|e| e.content.trim_start().starts_with("<task_config>"))
    {
        return Ok((Vec::new(), cursor));
    }

    if !session_title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = session_title.clone();
            }
        }
    }
    Ok((events, cursor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn organize_task_config_sessions_are_skipped() {
        let dir = std::env::temp_dir().join(format!("mrecall-claude-adapter-{}", std::process::id()));
        let proj_dir = dir.join("D--demo-project");
        std::fs::create_dir_all(&proj_dir).unwrap();

        let organize_path = proj_dir.join("11111111-2222-3333-4444-555555555555.jsonl");
        let organize_line = serde_json::json!({
            "type": "user",
            "sessionId": "11111111-2222-3333-4444-555555555555",
            "cwd": "D:/demo/project",
            "timestamp": "2026-12-30T06:05:30.114Z",
            "uuid": "u1",
            "message": {
                "role": "user",
                "content": "<task_config>\n  <project_key>demo</project_key>\n</task_config>"
            }
        })
        .to_string();
        std::fs::write(&organize_path, organize_line).unwrap();
        let (organize_events, _) = parse_claude_file_incremental(&organize_path, &dir, 0).unwrap();
        assert!(organize_events.is_empty(), "organize sessions must be skipped");

        let real_path = proj_dir.join("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl");
        let real_line = serde_json::json!({
            "type": "user",
            "sessionId": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "cwd": "D:/demo/project",
            "timestamp": "2026-12-30T06:05:30.114Z",
            "uuid": "u2",
            "message": { "role": "user", "content": "normal user message" }
        })
        .to_string();
        std::fs::write(&real_path, real_line).unwrap();
        let (real_events, _) = parse_claude_file_incremental(&real_path, &dir, 0).unwrap();
        assert_eq!(real_events.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
