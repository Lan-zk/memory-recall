use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path};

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

        match parse_claude_file(path, projects_dir) {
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

fn parse_claude_file(path: &Path, projects_dir: &Path) -> Result<Vec<NewEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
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

        // In Claude Code subagent transcripts (`<parent>/subagents/agent-<id>.jsonl`),
        // `sessionId` inside each JSON line holds the *parent* session UUID while the filename
        // stem (`agent-<id>`) identifies the subagent transcript. Keep them separated so
        // subagent turns do not mark the parent conversation as a subagent.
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

    if !session_title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = session_title.clone();
            }
        }
    }
    Ok(events)
}
