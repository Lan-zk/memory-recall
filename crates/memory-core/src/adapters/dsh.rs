use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project, make_uid,
    save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, truncate_chars};

pub const ZSTD_FRAME_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// Split a byte buffer containing concatenated zstd frames on magic `28 b5 2f fd`.
/// Returns slice ranges `[start..end]` for each frame candidate.
pub fn split_zstd_frames(buf: &[u8]) -> Vec<(usize, usize)> {
    let mut starts = Vec::new();
    let mut i = 0usize;
    while i + 4 <= buf.len() {
        if buf[i..i + 4] == ZSTD_FRAME_MAGIC {
            starts.push(i);
            i += 4;
        } else {
            i += 1;
        }
    }
    let mut ranges = Vec::with_capacity(starts.len());
    for (idx, &start) in starts.iter().enumerate() {
        let end = starts.get(idx + 1).copied().unwrap_or(buf.len());
        ranges.push((start, end));
    }
    ranges
}

/// Sync DSH sessions from `<dsh_sessions_dir>/**/*.jsonl.zstd` and plain `*.jsonl`
/// using concatenated zstd frame splitting, truncated-trailing-frame tolerance,
/// and byte-offset incremental watermarks.
pub fn sync_dsh(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "dsh".to_string(),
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
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let is_zstd = name.ends_with(".jsonl.zstd");
        let is_plain = name.ends_with(".jsonl") && name != "changes.jsonl";
        if !is_zstd && !is_plain {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("dsh:{}", path.display());
        let prev_wm = db.get_watermark(&source_key)?;
        if let Some(ref wm) = prev_wm {
            if wm.mtime == mtime && wm.size == size && wm.byte_offset >= size {
                stats.files_skipped += 1;
                continue;
            }
        }
        let start_offset = prev_wm
            .as_ref()
            .filter(|wm| wm.size <= size && wm.byte_offset > 0)
            .map(|wm| wm.byte_offset as u64)
            .unwrap_or(0);

        let parsed = if is_zstd {
            parse_dsh_incremental(path, start_offset)
        } else {
            parse_dsh_plain_incremental(path, start_offset)
        };
        match parsed {
            Ok((events, new_offset, truncated_tail)) => {
                if truncated_tail {
                    stats.warnings.push(format!(
                        "{}: ignored truncated trailing zstd frame at offset {new_offset}",
                        path.display()
                    ));
                }
                apply_batch_stats(db, &events, &mut stats)?;
                save_file_watermark(
                    db,
                    &source_key,
                    "dsh",
                    path,
                    mtime,
                    size,
                    new_offset as i64,
                    0,
                )?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }
    Ok(stats)
}

fn parse_dsh_incremental(path: &Path, start_offset: u64) -> Result<(Vec<NewEvent>, u64, bool)> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start_offset))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    if buf.is_empty() {
        return Ok((Vec::new(), start_offset, false));
    }

    let fallback_sid = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("dsh-session")
        .to_string();
    let fallback_proj = path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("general")
        .trim_matches('-')
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();

    // If incremental read, attempt to carry session header metadata from frame 0
    let mut session_id = fallback_sid;
    let mut cwd = String::new();
    let mut session_title = String::new();
    if start_offset > 0 {
        if let Ok((hdr_sid, hdr_cwd)) = read_dsh_header(path) {
            if !hdr_sid.is_empty() {
                session_id = hdr_sid;
            }
            cwd = hdr_cwd;
        }
    }

    let ranges = split_zstd_frames(&buf);
    if ranges.is_empty() {
        // Incomplete magic / partial frame at EOF
        return Ok((Vec::new(), start_offset, true));
    }

    let mut events = Vec::new();
    let mut committed_rel_offset = 0usize;
    let mut truncated_tail = false;

    for (idx, (start, end)) in ranges.iter().copied().enumerate() {
        let slice = &buf[start..end];
        let decoded = match zstd::stream::decode_all(slice) {
            Ok(bytes) => bytes,
            Err(_) => {
                // Tolerate truncated trailing frame cleanly without advancing past it
                if idx + 1 == ranges.len() {
                    truncated_tail = true;
                    break;
                }
                // False-positive magic inside compressed payload: try extending to next boundary
                continue;
            }
        };
        committed_rel_offset = end;

        let text = String::from_utf8_lossy(&decoded);
        parse_dsh_lines(
            &text,
            &mut session_id,
            &mut cwd,
            &mut session_title,
            &fallback_proj,
            &origin_path,
            &mut events,
        );
    }

    if !session_title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = session_title.clone();
            }
        }
    }

    Ok((events, start_offset + committed_rel_offset as u64, truncated_tail))
}

fn parse_dsh_plain_incremental(
    path: &Path,
    start_offset: u64,
) -> Result<(Vec<NewEvent>, u64, bool)> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start_offset))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    if buf.is_empty() {
        return Ok((Vec::new(), start_offset, false));
    }

    let fallback_sid = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("dsh-session")
        .to_string();
    let fallback_proj = path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("general")
        .trim_matches('-')
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();

    let mut session_id = fallback_sid;
    let mut cwd = String::new();
    let mut session_title = String::new();
    if start_offset > 0 {
        if let Ok(mut hdr) = File::open(path) {
            let mut head = vec![0u8; 4096];
            if let Ok(n) = hdr.read(&mut head) {
                head.truncate(n);
                let txt = String::from_utf8_lossy(&head);
                if let Some(first) = txt.lines().next() {
                    if let Ok(obj) = serde_json::from_str::<Value>(first) {
                        if let Some(id) = obj.get("id").and_then(Value::as_str) {
                            if !id.is_empty() {
                                session_id = id.to_string();
                            }
                        }
                        if let Some(c) = obj.get("cwd").and_then(Value::as_str) {
                            cwd = c.to_string();
                        }
                    }
                }
            }
        }
    }

    let mut events = Vec::new();
    let text = String::from_utf8_lossy(&buf);
    parse_dsh_lines(
        &text,
        &mut session_id,
        &mut cwd,
        &mut session_title,
        &fallback_proj,
        &origin_path,
        &mut events,
    );
    if !session_title.is_empty() {
        for ev in &mut events {
            if ev.title.is_empty() {
                ev.title = session_title.clone();
            }
        }
    }
    Ok((events, start_offset + buf.len() as u64, false))
}

fn parse_dsh_lines(
    text: &str,
    session_id: &mut String,
    cwd: &mut String,
    session_title: &mut String,
    fallback_proj: &str,
    origin_path: &str,
    events: &mut Vec<NewEvent>,
) {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let ev_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        match ev_type {
            "session" => {
                if let Some(id) = obj.get("id").and_then(Value::as_str) {
                    if !id.is_empty() {
                        *session_id = id.to_string();
                    }
                }
                if let Some(c) = obj.get("cwd").and_then(Value::as_str) {
                    if !c.is_empty() {
                        *cwd = c.to_string();
                    }
                }
            }
            "session/title" => {
                if let Some(t) = obj
                    .get("data")
                    .and_then(|d| d.get("title"))
                    .and_then(Value::as_str)
                {
                    if !t.trim().is_empty() {
                        *session_title = t.trim().to_string();
                    }
                }
            }
            "user/message" => {
                let Some(data) = obj.get("data") else {
                    continue;
                };
                let content_val = data
                    .get("content")
                    .or_else(|| data.get("message").and_then(|m| m.get("content")));
                let Some(cv) = content_val else {
                    continue;
                };
                let (content, tools) = extract_content_and_tools(cv);
                if content.trim().is_empty() && tools.trim().is_empty() {
                    continue;
                }
                let (final_role, final_content) = if content.trim().is_empty() {
                    ("tool".to_string(), tools.clone())
                } else {
                    ("user".to_string(), content)
                };
                let (project, project_path) = finalize_project(cwd, fallback_proj);
                let (ts, ts_epoch) = parse_dsh_time(&obj);
                let key = data
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        format!("seq-{}", obj.get("seq").and_then(Value::as_i64).unwrap_or(0))
                    });
                events.push(NewEvent {
                    event_uid: make_uid("dsh", session_id, &key, &final_content),
                    source: "dsh".to_string(),
                    session_id: session_id.clone(),
                    project,
                    project_path,
                    title: session_title.clone(),
                    role: final_role,
                    content: final_content,
                    raw_tool_summary: tools,
                    ts,
                    ts_epoch,
                    origin_path: origin_path.to_string(),
                    meta_json: "{}".to_string(),
                });
            }
            "assistant/message" => {
                let Some(msg) = obj.get("data").and_then(|d| d.get("message")) else {
                    continue;
                };
                let Some(cv) = msg.get("content") else {
                    continue;
                };
                let (content, tools) = extract_content_and_tools(cv);
                if content.trim().is_empty() && tools.trim().is_empty() {
                    continue;
                }
                let (final_role, final_content) = if content.trim().is_empty() {
                    ("tool".to_string(), format!("[tools: {tools}]"))
                } else {
                    ("assistant".to_string(), content)
                };
                let (project, project_path) = finalize_project(cwd, fallback_proj);
                let (ts, ts_epoch) = parse_dsh_time(&obj);
                let key = msg
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        format!("seq-{}", obj.get("seq").and_then(Value::as_i64).unwrap_or(0))
                    });
                events.push(NewEvent {
                    event_uid: make_uid("dsh", session_id, &key, &final_content),
                    source: "dsh".to_string(),
                    session_id: session_id.clone(),
                    project,
                    project_path,
                    title: session_title.clone(),
                    role: final_role,
                    content: final_content,
                    raw_tool_summary: tools,
                    ts,
                    ts_epoch,
                    origin_path: origin_path.to_string(),
                    meta_json: "{}".to_string(),
                });
            }
            "tool/call" => {
                let Some(data) = obj.get("data") else {
                    continue;
                };
                let name = data.get("name").and_then(Value::as_str).unwrap_or("tool");
                let args = data
                    .get("arguments")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let summary = format!("{name}({})", truncate_chars(&args, 100));
                let (project, project_path) = finalize_project(cwd, fallback_proj);
                let (ts, ts_epoch) = parse_dsh_time(&obj);
                let key = data
                    .get("callId")
                    .and_then(Value::as_str)
                    .map(|s| format!("call-{s}"))
                    .unwrap_or_else(|| {
                        format!("seq-{}", obj.get("seq").and_then(Value::as_i64).unwrap_or(0))
                    });
                events.push(NewEvent {
                    event_uid: make_uid("dsh", session_id, &key, &summary),
                    source: "dsh".to_string(),
                    session_id: session_id.clone(),
                    project,
                    project_path,
                    title: session_title.clone(),
                    role: "tool".to_string(),
                    content: summary,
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
}

fn read_dsh_header(path: &Path) -> Result<(String, String)> {
    let mut file = File::open(path)?;
    let mut head = vec![0u8; 4096];
    let n = file.read(&mut head)?;
    head.truncate(n);
    let ranges = split_zstd_frames(&head);
    let Some((s, e)) = ranges.first().copied() else {
        return Ok((String::new(), String::new()));
    };
    let Ok(decoded) = zstd::stream::decode_all(&head[s..e]) else {
        return Ok((String::new(), String::new()));
    };
    let text = String::from_utf8_lossy(&decoded);
    if let Some(line) = text.lines().next() {
        if let Ok(obj) = serde_json::from_str::<Value>(line) {
            let id = obj.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let cwd = obj.get("cwd").and_then(Value::as_str).unwrap_or("").to_string();
            return Ok((id, cwd));
        }
    }
    Ok((String::new(), String::new()))
}

fn parse_dsh_time(obj: &Value) -> (String, i64) {
    if let Some(t) = obj.get("time") {
        if let Some(s) = t.as_str() {
            return normalize_timestamp(Some(s), None);
        }
        if let Some(n) = t.as_i64() {
            return normalize_timestamp(None, Some(n));
        }
    }
    normalize_timestamp(None, None)
}
