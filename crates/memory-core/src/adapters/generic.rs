use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project, make_uid,
    save_file_watermark,
};
use crate::db::MemoryDb;
use crate::error::{MemoryError, Result};
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, now_iso_and_epoch, snippet_around};

const NEEDLE_MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
const NEEDLE_SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".cargo",
    ".rustup",
    ".cache",
    "Cache",
    "GPUCache",
    ".memory-recall",
    ".Trash",
];

/// Candidate log file matched by [`discover_by_needle`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NeedleMatch {
    pub path: String,
    pub source_hint: String,
    pub size_bytes: u64,
    pub snippet: String,
}

/// Safely walk `search_root` looking for recent `.jsonl`/`.json`/`.log`/`.md` files (< 25 MB)
/// that contain `needle` (case-insensitive), skipping noisy cache/build/archive directories.
pub fn discover_by_needle(
    search_root: &Path,
    needle: &str,
    max_days: u64,
    max_hits: usize,
) -> Vec<NeedleMatch> {
    let trimmed = needle.trim();
    if trimmed.is_empty() || max_hits == 0 || !search_root.exists() {
        return Vec::new();
    }
    let needle_lower = trimmed.to_lowercase();
    let cutoff = if max_days > 0 {
        SystemTime::now().checked_sub(Duration::from_secs(max_days.saturating_mul(86_400)))
    } else {
        None
    };

    let mut matches = Vec::new();
    let walker = WalkDir::new(search_root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    return !NEEDLE_SKIP_DIRS.contains(&name);
                }
            }
            true
        });

    for entry in walker.filter_map(|e| e.ok()) {
        if matches.len() >= max_hits {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        if !matches!(
            ext.as_deref(),
            Some("jsonl") | Some("json") | Some("log") | Some("md")
        ) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let size_bytes = meta.len();
        if size_bytes == 0 || size_bytes > NEEDLE_MAX_FILE_BYTES {
            continue;
        }
        if let Some(cutoff_time) = cutoff {
            if let Ok(modified) = meta.modified() {
                if modified < cutoff_time {
                    continue;
                }
            }
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if !text.to_lowercase().contains(&needle_lower) {
            continue;
        }
        let source_hint = path
            .strip_prefix(search_root)
            .ok()
            .and_then(|rel| rel.components().next())
            .and_then(|c| c.as_os_str().to_str())
            .map(|s| s.trim_start_matches('.').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "generic".to_string());

        matches.push(NeedleMatch {
            path: path.to_string_lossy().into_owned(),
            source_hint,
            size_bytes,
            snippet: snippet_around(&text, trimmed, 180),
        });
    }
    matches
}

/// Sync a registered generic JSON/JSONL file or directory.
pub fn sync_generic_path(
    db: &MemoryDb,
    source_name: &str,
    target_path: &Path,
) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: source_name.to_string(),
        ..Default::default()
    };
    if !target_path.exists() {
        stats
            .warnings
            .push(format!("path does not exist: {}", target_path.display()));
        return Ok(stats);
    }

    let watermarks = db.list_watermarks_for_source(source_name).unwrap_or_default();
    let files: Vec<_> = if target_path.is_file() {
        vec![target_path.to_path_buf()]
    } else {
        WalkDir::new(target_path)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .filter(|e| {
                matches!(
                    e.path().extension().and_then(|s| s.to_str()),
                    Some("json") | Some("jsonl")
                )
            })
            .map(|e| e.path().to_path_buf())
            .collect()
    };

    for path in files {
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(&path) else {
            continue;
        };
        let source_key = format!("generic:{source_name}:{}", path.display());
        if matches!(watermarks.get(&source_key), Some(wm) if wm.mtime == mtime && wm.size == size) {
            stats.files_skipped += 1;
            continue;
        }
        match import_generic_file(db, &path, source_name) {
            Ok((ins, ign)) => {
                stats.events_inserted += ins;
                stats.events_ignored += ign;
                save_file_watermark(db, &source_key, source_name, &path, mtime, size, size, 0)?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }
    Ok(stats)
}

/// Import a generic `.json` (array of objects or `{messages:[...]}`) or `.jsonl` file.
pub fn import_generic_file(
    db: &MemoryDb,
    path: &Path,
    source_label: &str,
) -> Result<(usize, usize)> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let fallback_sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("generic-session")
        .to_string();
    let origin_path = path.to_string_lossy().into_owned();
    let mut events = Vec::new();

    if ext == "json" {
        let raw = fs::read_to_string(path)?;
        let val: Value = serde_json::from_str(&raw)?;
        let items: &[Value] = if let Some(arr) = val.as_array() {
            arr.as_slice()
        } else if let Some(arr) = val.get("messages").or_else(|| val.get("events")).and_then(Value::as_array) {
            arr.as_slice()
        } else {
            return Err(MemoryError::InvalidInput(
                "JSON file must be an array or contain a messages/events array".into(),
            ));
        };
        for (idx, item) in items.iter().enumerate() {
            if let Some(ev) = parse_generic_obj(item, source_label, &fallback_sid, &origin_path, idx) {
                events.push(ev);
            }
        }
    } else {
        let file = File::open(path)?;
        let reader = BufReader::new(file);
        for (idx, line) in reader.lines().enumerate() {
            let Ok(l) = line else {
                continue;
            };
            let trimmed = l.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(obj) = serde_json::from_str::<Value>(trimmed) {
                if let Some(ev) =
                    parse_generic_obj(&obj, source_label, &fallback_sid, &origin_path, idx)
                {
                    events.push(ev);
                }
            }
        }
    }

    let mut tmp_stats = AdapterSyncStats::default();
    apply_batch_stats(db, &events, &mut tmp_stats)?;
    Ok((tmp_stats.events_inserted, tmp_stats.events_ignored))
}

fn parse_generic_obj(
    obj: &Value,
    source_label: &str,
    fallback_sid: &str,
    origin_path: &str,
    idx: usize,
) -> Option<NewEvent> {
    let role = obj
        .get("role")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("user")
        .to_ascii_lowercase();
    let content_val = obj
        .get("content")
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("body"))?;
    let (content, tools) = extract_content_and_tools(content_val);
    if content.is_empty() && tools.is_empty() {
        return None;
    }
    let raw_sid = obj
        .get("session_id")
        .or_else(|| obj.get("sessionId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_sid);
    let prefix = format!("{source_label}:");
    let session_id = if (raw_sid.len() < 24 || !raw_sid.contains('-'))
        && !raw_sid.starts_with(&prefix)
    {
        format!("{source_label}:{raw_sid}")
    } else {
        raw_sid.to_string()
    };
    let project_path = obj
        .get("project_path")
        .or_else(|| obj.get("cwd"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let fallback_proj = obj
        .get("project")
        .and_then(Value::as_str)
        .unwrap_or(source_label);
    let (project, project_path) = finalize_project(project_path, fallback_proj);
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ts_raw = obj
        .get("ts")
        .or_else(|| obj.get("timestamp"))
        .or_else(|| obj.get("created_at"))
        .and_then(Value::as_str);
    let (ts, ts_epoch) = normalize_timestamp(ts_raw, None);
    let key = obj
        .get("id")
        .or_else(|| obj.get("uuid"))
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("idx-{idx}"));

    Some(NewEvent {
        event_uid: make_uid(source_label, &session_id, &key, &content),
        source: source_label.to_string(),
        session_id,
        project,
        project_path,
        title,
        role,
        content,
        raw_tool_summary: tools,
        ts,
        ts_epoch,
        origin_path: origin_path.to_string(),
        meta_json: "{}".to_string(),
    })
}

/// Manually capture a single turn into the archive (used by CLI/MCP `save_turn`).
pub fn save_turn(
    db: &MemoryDb,
    source: &str,
    session_id: &str,
    project: &str,
    project_path: &str,
    title: &str,
    role: &str,
    content: &str,
) -> Result<String> {
    let content = content.trim();
    if content.is_empty() {
        return Err(MemoryError::InvalidInput("turn content cannot be empty".into()));
    }
    let sid = if session_id.trim().is_empty() {
        format!("manual-{}", uuid::Uuid::new_v4().simple())
    } else {
        session_id.trim().to_string()
    };
    let src = if source.trim().is_empty() {
        "manual"
    } else {
        source.trim()
    };
    let (proj, ppath) = finalize_project(project_path, project);
    let (ts, ts_epoch) = now_iso_and_epoch();
    let uid = make_uid(src, &sid, &uuid::Uuid::new_v4().to_string(), content);

    let ev = NewEvent {
        event_uid: uid.clone(),
        source: src.to_string(),
        session_id: sid,
        project: proj,
        project_path: ppath,
        title: title.trim().to_string(),
        role: role.trim().to_ascii_lowercase(),
        content: content.to_string(),
        raw_tool_summary: String::new(),
        ts,
        ts_epoch,
        origin_path: "manual".to_string(),
        meta_json: "{}".to_string(),
    };
    db.insert_events_batch(&[ev])?;
    Ok(uid)
}
