use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::{
    apply_batch_stats, extract_content_and_tools, file_mtime_and_size, finalize_project, make_uid,
    save_file_watermark, should_skip_file,
};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent};
use crate::text::{normalize_timestamp, truncate_chars};

const OMP_MAX_DECOMPRESSED_BYTES: u64 = 256 << 20;

fn expand_home_path(raw: &str, home: &Path) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        return Some(home.join(rest));
    }
    let p = PathBuf::from(trimmed);
    p.is_absolute().then_some(p)
}

/// Resolve the Pi CLI agent config directory honoring `PI_CODING_AGENT_DIR`
/// (default `~/.pi/agent`), where `mcp.json`, `skills/`, and `settings.json` live.
pub fn resolve_pi_agent_dir(home: &Path) -> PathBuf {
    std::env::var("PI_CODING_AGENT_DIR")
        .ok()
        .and_then(|v| expand_home_path(&v, home))
        .unwrap_or_else(|| home.join(".pi/agent"))
}

/// Resolve Pi CLI sessions directory honoring `PI_CODING_AGENT_DIR`,
/// `PI_CODING_AGENT_SESSION_DIR`, and `<agent>/settings.json` `sessionDir`.
pub fn resolve_pi_sessions_dir(home: &Path) -> PathBuf {
    let agent_dir = resolve_pi_agent_dir(home);

    if let Some(custom) = std::env::var("PI_CODING_AGENT_SESSION_DIR")
        .ok()
        .and_then(|v| expand_home_path(&v, home))
    {
        return custom;
    }

    if let Ok(raw) = fs::read_to_string(agent_dir.join("settings.json")) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(custom) = val
                .get("sessionDir")
                .and_then(Value::as_str)
                .and_then(|v| expand_home_path(v, home))
            {
                return custom;
            }
        }
    }
    agent_dir.join("sessions")
}

/// Encode cwd to Pi/oh-my-pi session subdirectory name.
pub fn encode_pi_project_dir(cwd: &str, home: Option<&Path>, is_omp: bool) -> String {
    let encode = |s: &str| s.replace(['/', '\\', ':'], "-");
    if is_omp {
        let cwd_path = Path::new(cwd);
        let tmp_dir = std::env::temp_dir();
        for (base, prefix) in [(Some(tmp_dir.as_path()), "-tmp"), (home, "")] {
            let Some(base_p) = base else { continue };
            let Ok(canon_base) = fs::canonicalize(base_p) else {
                continue;
            };
            let canon_cwd = fs::canonicalize(cwd_path).unwrap_or_else(|_| cwd_path.to_path_buf());
            if let Ok(rel) = canon_cwd.strip_prefix(&canon_base) {
                let rel_str = rel.to_string_lossy();
                if rel_str.is_empty() {
                    return if prefix.is_empty() {
                        "-".to_string()
                    } else {
                        prefix.to_string()
                    };
                }
                return if prefix.is_empty() {
                    format!("-{}", encode(&rel_str))
                } else {
                    format!("{prefix}-{}", encode(&rel_str))
                };
            }
        }
    }
    let trimmed = cwd.trim_start_matches(['/', '\\']);
    format!("--{}--", encode(trimmed))
}

/// Sync Pi CLI sessions (`~/.pi/agent/sessions/**/*.jsonl`, skipping `changes.jsonl`).
pub fn sync_pi(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    sync_tree_sessions(db, sessions_dir, "pi", false)
}

/// Sync oh-my-pi sessions (`~/.omp/agent/sessions/**/*.jsonl(.gz)`, skipping `changes.jsonl`).
pub fn sync_omp(db: &MemoryDb, sessions_dir: &Path) -> Result<AdapterSyncStats> {
    sync_tree_sessions(db, sessions_dir, "omp", true)
}

fn sync_tree_sessions(
    db: &MemoryDb,
    sessions_dir: &Path,
    source: &str,
    allow_gz: bool,
) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: source.to_string(),
        ..Default::default()
    };
    if !sessions_dir.exists() {
        return Ok(stats);
    }

    for entry in WalkDir::new(sessions_dir)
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
        let is_plain = fname.ends_with(".jsonl") && fname != "changes.jsonl";
        let is_gz = allow_gz && fname.ends_with(".jsonl.gz") && fname != "changes.jsonl.gz";
        if !is_plain && !is_gz {
            continue;
        }
        if is_gz {
            let plain_sibling = path.with_file_name(fname.trim_end_matches(".gz"));
            if plain_sibling.is_file() {
                continue;
            }
        }

        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("{source}:{}", path.display());
        if should_skip_file(db, &source_key, mtime, size).is_some() {
            stats.files_skipped += 1;
            continue;
        }

        match parse_pi_omp_file(path, source, is_gz) {
            Ok(events) => {
                if !events.is_empty() {
                    apply_batch_stats(db, &events, &mut stats)?;
                }
                save_file_watermark(db, &source_key, source, path, mtime, size, size, 0)?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }

    Ok(stats)
}

fn read_text_file(path: &Path, is_gz: bool) -> Result<String> {
    if !is_gz {
        return Ok(fs::read_to_string(path)?);
    }
    let file = File::open(path)?;
    let decoder = GzDecoder::new(file);
    let mut limited = decoder.take(OMP_MAX_DECOMPRESSED_BYTES + 1);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > OMP_MAX_DECOMPRESSED_BYTES {
        return Err(crate::error::MemoryError::Sync(
            "compressed omp session exceeds 256 MiB limit".into(),
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

struct TreeNode {
    parent_id: String,
    role: Option<String>,
    content: String,
    tools: String,
    ts_str: Option<String>,
    ts_num: Option<i64>,
}

fn parse_pi_omp_file(path: &Path, source: &str, is_gz: bool) -> Result<Vec<NewEvent>> {
    let raw = read_text_file(path, is_gz)?;
    let mut head_id = String::new();
    let mut cwd = String::new();
    let mut title = String::new();
    let mut slot_seen = false;
    let mut legacy = false;
    let mut leaf = String::new();
    let mut nodes: HashMap<String, TreeNode> = HashMap::new();
    let mut first_child: HashMap<String, String> = HashMap::new();

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let row_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        if head_id.is_empty() {
            if source == "omp" && !slot_seen && row_type == "title" {
                if let Some(t) = obj.get("title").and_then(Value::as_str) {
                    title = t.trim().to_string();
                }
                slot_seen = true;
                continue;
            }
            if row_type != "session" {
                return Ok(Vec::new());
            }
            let ver = obj.get("version").and_then(Value::as_i64).unwrap_or(1);
            if ver > 3 {
                return Ok(Vec::new());
            }
            head_id = obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if head_id.is_empty() {
                return Ok(Vec::new());
            }
            cwd = obj
                .get("cwd")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                if let Some(t) = obj.get("title").and_then(Value::as_str) {
                    title = t.trim().to_string();
                }
            }
            legacy = ver < 2;
            continue;
        }

        let (id, parent_id) = if legacy {
            (idx.to_string(), leaf.clone())
        } else {
            (
                obj.get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                obj.get("parentId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        };
        if id.is_empty() || nodes.contains_key(&id) {
            continue;
        }
        if !parent_id.is_empty() && !nodes.contains_key(&parent_id) {
            continue;
        }
        first_child
            .entry(parent_id.clone())
            .or_insert_with(|| id.clone());

        if row_type == "session_info" {
            if let Some(n) = obj.get("name").and_then(Value::as_str) {
                if !n.trim().is_empty() {
                    title = n.trim().to_string();
                }
            }
        } else if row_type == "title_change" {
            if let Some(t) = obj.get("title").and_then(Value::as_str) {
                if !t.trim().is_empty() {
                    title = t.trim().to_string();
                }
            }
        }

        let mut role = None;
        let mut content = String::new();
        let mut tools = String::new();
        let mut ts_str = None;
        let mut ts_num = None;

        if row_type == "message" {
            if let Some(msg) = obj.get("message") {
                let r = msg
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(r.as_str(), "user" | "assistant") {
                    if let Some(cv) = msg.get("content") {
                        let (c, t) = extract_content_and_tools(cv);
                        if !c.trim().is_empty() {
                            role = Some(r);
                            content = c;
                            tools = t;
                        }
                    }
                }
                ts_str = obj
                    .get("timestamp")
                    .or_else(|| msg.get("timestamp"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                ts_num = obj
                    .get("timestamp")
                    .or_else(|| msg.get("timestamp"))
                    .and_then(Value::as_i64);
            }
        }

        nodes.insert(
            id.clone(),
            TreeNode {
                parent_id,
                role,
                content,
                tools,
                ts_str,
                ts_num,
            },
        );
        leaf = id;
    }

    if head_id.is_empty() || leaf.is_empty() {
        return Ok(Vec::new());
    }

    let mut chain = Vec::new();
    let mut cur = leaf;
    while !cur.is_empty() {
        if let Some(node) = nodes.get(&cur) {
            chain.push(cur.clone());
            cur = node.parent_id.clone();
        } else {
            break;
        }
    }
    chain.reverse();

    let mut session_id = head_id.clone();
    for id in &chain {
        if let Some(node) = nodes.get(id) {
            if first_child.get(&node.parent_id).map(String::as_str) != Some(id.as_str()) {
                session_id = format!("{head_id}/branch/{id}");
            }
        }
    }

    let (project, project_path) = finalize_project(&cwd, source);
    let origin = path.to_string_lossy().into_owned();
    let mut events = Vec::new();
    for id in chain {
        let Some(node) = nodes.get(&id) else { continue };
        let Some(ref role) = node.role else { continue };
        let (ts, ts_epoch) = normalize_timestamp(node.ts_str.as_deref(), node.ts_num);
        events.push(NewEvent {
            event_uid: make_uid(source, &session_id, &id, &node.content),
            source: source.to_string(),
            session_id: session_id.clone(),
            project: project.clone(),
            project_path: project_path.clone(),
            title: title.clone(),
            role: role.clone(),
            content: truncate_chars(&node.content, 16_000),
            raw_tool_summary: node.tools.clone(),
            ts,
            ts_epoch,
            origin_path: origin.clone(),
            meta_json: "{}".to_string(),
        });
    }
    Ok(events)
}
