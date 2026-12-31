//! Read-only indexer and adoption workflow for cross-agent native memory files
//! (Claude Code, ZCode, Codex CLI, Antigravity/Gemini, DSH, OpenCode).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use walkdir::WalkDir;

use crate::adapters::NativeMemoryRoots;
use crate::db::MemoryDb;
use crate::error::{MemoryError, Result};
use crate::memory_mgr::{get_memory, upsert_memory};
use crate::models::{MemoryInput, MemoryRecord};
use crate::redact::redact_secrets;
use crate::text::{
    canonical_project_from_path, compact_whitespace, encode_claude_project_dir, estimate_tokens,
    fnv1a_64, now_iso_and_epoch, slugify, truncate_chars,
};

/// Indexed native memory/instruction entry synced read-only from an agent's own files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeMemoryRecord {
    pub id: String,
    pub source_agent: String,
    pub scope: String,
    pub project: String,
    pub project_path: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub origin_path: String,
    pub section_key: String,
    pub origin_session_id: Option<String>,
    pub file_mtime: i64,
    pub token_estimate: i64,
    pub adopted_memory_id: Option<String>,
    pub dismissed: bool,
    pub updated_at: String,
}

/// Summary returned by [`sync_native_memories`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeMemorySyncStats {
    pub scanned_files: usize,
    pub upserted: usize,
    pub removed: usize,
    pub by_agent: Vec<(String, usize)>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct Frontmatter {
    name: Option<String>,
    description: Option<String>,
    mem_type: Option<String>,
    origin_session_id: Option<String>,
    globs: Vec<String>,
    always_apply: Option<bool>,
}

struct ParsedNativeEntry {
    source_agent: &'static str,
    scope: &'static str,
    project: String,
    project_path: String,
    kind: &'static str,
    title: String,
    body: String,
    origin_path: String,
    section_key: String,
    origin_session_id: Option<String>,
    file_mtime: i64,
}

/// Scan all configured agent native memory files read-only, upsert entries idempotently
/// (preserving `adopted_memory_id` and `dismissed`), and prune rows whose `origin_path`
/// no longer exists on disk without touching L1 adopted memories.
pub fn sync_native_memories(
    db: &MemoryDb,
    roots: &NativeMemoryRoots,
) -> Result<NativeMemorySyncStats> {
    let mut stats = NativeMemorySyncStats::default();
    let mut by_agent_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut collected: Vec<ParsedNativeEntry> = Vec::new();
    let mut file_fps: HashMap<String, (i64, u64)> = db
        .get_meta("native_mem_file_fp")?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut fp_dirty = false;
    let mut seen_origins: HashSet<String> = HashSet::new();
    let known_projects = load_known_projects(db);
    let claude_origin_projects = load_claude_origin_projects(db);

    let mut ctx = NativeScanCtx {
        file_fps: &mut file_fps,
        fp_dirty: &mut fp_dirty,
        seen_origins: &mut seen_origins,
        claude_origin_projects: &claude_origin_projects,
    };

    sync_claude_native(roots, db, &known_projects, &mut ctx, &mut collected, &mut stats);
    sync_zcode_native(roots, db, &known_projects, &mut ctx, &mut collected, &mut stats);
    sync_codex_native(roots, &mut ctx, &mut collected, &mut stats);
    sync_antigravity_native(roots, &known_projects, &mut ctx, &mut collected, &mut stats);
    sync_single_global_md(
        &roots.dsh_agents_md,
        "dsh",
        "DSH",
        "convention",
        &mut ctx,
        &mut collected,
        &mut stats,
    );
    sync_single_global_md(
        &roots.opencode_agents_md,
        "opencode",
        "OpenCode",
        "convention",
        &mut ctx,
        &mut collected,
        &mut stats,
    );
    sync_cursor_rules(&roots.cursor_rules_dir, &mut ctx, &mut collected, &mut stats);

    let (now, _) = now_iso_and_epoch();
    let tx = db.conn().unchecked_transaction()?;
    if !collected.is_empty() {
        let mut prev_native_stmt = tx.prepare_cached(
            "SELECT title, body, adopted_memory_id, file_mtime FROM native_memories WHERE id = ?1",
        )?;
        let mut stmt = tx.prepare_cached(
            "INSERT INTO native_memories (
                id, source_agent, scope, project, project_path, kind, title, summary, body,
                origin_path, section_key, origin_session_id, file_mtime, token_estimate,
                adopted_memory_id, dismissed, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, NULL, 0, ?15)
            ON CONFLICT(id) DO UPDATE SET
                source_agent = excluded.source_agent,
                scope = excluded.scope,
                project = excluded.project,
                project_path = excluded.project_path,
                kind = excluded.kind,
                title = excluded.title,
                summary = excluded.summary,
                body = excluded.body,
                origin_path = excluded.origin_path,
                section_key = excluded.section_key,
                origin_session_id = excluded.origin_session_id,
                file_mtime = excluded.file_mtime,
                token_estimate = excluded.token_estimate,
                updated_at = excluded.updated_at",
        )?;
        let mut mem_lookup_stmt =
            tx.prepare_cached("SELECT status, body FROM memories WHERE id = ?1")?;
        let mut mem_refresh_stmt = tx.prepare_cached(
            "UPDATE memories
             SET title = ?2, summary = ?3, body = ?4, token_estimate = ?5, updated_at = ?6
             WHERE id = ?1",
        )?;

        for entry in &collected {
            let norm_origin = normalize_origin_path(Path::new(&entry.origin_path));
            let id = make_native_id(entry.source_agent, &norm_origin, &entry.section_key);
            let body = redact_secrets(entry.body.trim());
            if body.is_empty() {
                continue;
            }
            let title = redact_secrets(entry.title.trim());
            let title = if title.is_empty() {
                truncate_chars(&compact_whitespace(&body), 48)
            } else {
                title
            };
            let summary = truncate_chars(&compact_whitespace(&body), 160);
            let tok = estimate_tokens(&format!("{title}\n{body}")) as i64;
            let project = if entry.scope == "global" {
                ""
            } else {
                entry.project.as_str()
            };
            let project_path = if entry.scope == "global" {
                ""
            } else {
                entry.project_path.as_str()
            };

            let prev_native: Option<(String, String, Option<String>, i64)> = prev_native_stmt
                .query_row(params![&id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .optional()?;

            let changed = match prev_native {
                Some((ref old_title, ref old_body, _, old_mtime)) => {
                    old_title != &title || old_body != &body || old_mtime != entry.file_mtime
                }
                None => true,
            };
            if changed {
                stmt.execute(params![
                    id,
                    entry.source_agent,
                    entry.scope,
                    project,
                    project_path,
                    entry.kind,
                    title,
                    summary,
                    body,
                    norm_origin,
                    entry.section_key,
                    entry.origin_session_id,
                    entry.file_mtime,
                    tok,
                    now,
                ])?;
                stats.upserted += 1;
            }

            // Propagate source edits to active, unedited L1 cards adopted from this native memory.
            if let Some((old_title, old_body, Some(mem_id), _)) = prev_native {
                if old_body != body || old_title != title {
                    let linked: Option<(String, String)> = mem_lookup_stmt
                        .query_row(params![&mem_id], |r| Ok((r.get(0)?, r.get(1)?)))
                        .optional()?;
                    if let Some((status, current_body)) = linked {
                        if status == "active" && current_body.trim() == old_body.trim() {
                            let mem_tok =
                                estimate_tokens(&format!("{title}\n{summary}\n{body}")) as i64;
                            mem_refresh_stmt.execute(params![
                                mem_id, title, summary, body, mem_tok, now,
                            ])?;
                        }
                    }
                }
            }

            *by_agent_map
                .entry(entry.source_agent.to_string())
                .or_insert(0) += 1;
        }
    }

    // Prune rows whose origin_path no longer exists on disk (never touches `memories`).
    let existing_origins: Vec<String> = {
        let mut q = tx.prepare_cached("SELECT DISTINCT origin_path FROM native_memories")?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    for origin_path in existing_origins {
        if seen_origins.contains(&origin_path) {
            continue;
        }
        if !Path::new(&origin_path).exists() {
            let n = tx.execute(
                "DELETE FROM native_memories WHERE origin_path = ?1",
                params![origin_path],
            )?;
            stats.removed += n;
            if file_fps.remove(&origin_path).is_some() {
                fp_dirty = true;
            }
        }
    }

    tx.commit()?;
    if fp_dirty {
        if let Ok(json) = serde_json::to_string(&file_fps) {
            let _ = db.set_meta("native_mem_file_fp", &json);
        }
    }
    stats.by_agent = by_agent_map.into_iter().collect();
    Ok(stats)
}

struct NativeScanCtx<'a> {
    file_fps: &'a mut HashMap<String, (i64, u64)>,
    fp_dirty: &'a mut bool,
    seen_origins: &'a mut HashSet<String>,
    claude_origin_projects: &'a [(String, String, String)],
}

/// Query indexed native memories with optional scope, project, source agent, and dismissed filters.
pub fn list_native_memories(
    db: &MemoryDb,
    scope: Option<&str>,
    project: Option<&str>,
    source_agent: Option<&str>,
    include_dismissed: bool,
) -> Result<Vec<NativeMemoryRecord>> {
    let mut sql = String::from(
        "SELECT id, source_agent, scope, project, project_path, kind, title, summary, body,
                origin_path, section_key, origin_session_id, file_mtime, token_estimate,
                adopted_memory_id, dismissed, updated_at
         FROM native_memories WHERE 1=1",
    );
    let mut values: Vec<rusqlite::types::Value> = Vec::new();

    if !include_dismissed {
        sql.push_str(" AND dismissed = 0");
    }
    if let Some(sc) = scope.map(str::trim).filter(|s| !s.is_empty()) {
        values.push(rusqlite::types::Value::Text(sc.to_ascii_lowercase()));
        sql.push_str(&format!(" AND scope = ?{}", values.len()));
    }
    if let Some(proj) = project.map(str::trim).filter(|s| !s.is_empty()) {
        values.push(rusqlite::types::Value::Text(proj.to_string()));
        sql.push_str(&format!(" AND project = ?{}", values.len()));
    }
    if let Some(agent) = source_agent.map(str::trim).filter(|s| !s.is_empty()) {
        values.push(rusqlite::types::Value::Text(agent.to_ascii_lowercase()));
        sql.push_str(&format!(" AND source_agent = ?{}", values.len()));
    }
    sql.push_str(" ORDER BY CASE WHEN scope = 'project' THEN 0 ELSE 1 END, file_mtime DESC, updated_at DESC, id ASC");

    let mut stmt = db.conn().prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(values), map_native_memory_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Fetch a single native memory record by its deterministic ID.
pub fn get_native_memory(db: &MemoryDb, id: &str) -> Result<Option<NativeMemoryRecord>> {
    db.conn()
        .query_row(
            "SELECT id, source_agent, scope, project, project_path, kind, title, summary, body,
                    origin_path, section_key, origin_session_id, file_mtime, token_estimate,
                    adopted_memory_id, dismissed, updated_at
             FROM native_memories WHERE id = ?1",
            params![id],
            map_native_memory_row,
        )
        .optional()
        .map_err(Into::into)
}

/// Idempotently adopt a native memory into the active L1 `memories` table.
/// If `adopted_memory_id` already points to an active memory, returns/updates it without duplicating.
pub fn adopt_native_memory(
    db: &MemoryDb,
    native_id: &str,
    auto_load: bool,
) -> Result<MemoryRecord> {
    let rec = get_native_memory(db, native_id)?
        .ok_or_else(|| MemoryError::NotFound(format!("native memory not found: {native_id}")))?;
    // Conditional Cursor rules (alwaysApply=false or non-empty globs) stay in cold index.
    let effective_auto_load = if is_conditional_cursor_rule(&rec) {
        false
    } else {
        auto_load
    };

    if let Some(ref existing_id) = rec.adopted_memory_id {
        if let Some(mut existing) = get_memory(db, existing_id)? {
            if existing.status == "active" {
                if existing.auto_load != effective_auto_load {
                    let (now, _) = now_iso_and_epoch();
                    db.conn().execute(
                        "UPDATE memories SET auto_load = ?2, updated_at = ?3 WHERE id = ?1",
                        params![existing.id, if effective_auto_load { 1 } else { 0 }, now],
                    )?;
                    existing.auto_load = effective_auto_load;
                    existing.updated_at = now;
                }
                return Ok(existing);
            }
        }
    }

    let created = upsert_memory(
        db,
        &MemoryInput {
            id: None,
            scope: rec.scope.clone(),
            project: rec.project.clone(),
            tier: "l1".to_string(),
            kind: rec.kind.clone(),
            title: rec.title.clone(),
            summary: rec.summary.clone(),
            body: rec.body.clone(),
            status: Some("active".to_string()),
            auto_load: effective_auto_load,
            source_session_id: rec.origin_session_id.clone(),
            source_event_id: None,
            source_agent: Some(rec.source_agent.clone()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    db.conn().execute(
        "UPDATE native_memories SET adopted_memory_id = ?2 WHERE id = ?1",
        params![rec.id, created.id],
    )?;
    Ok(created)
}

/// Mark or unmark a native memory as dismissed so it stays hidden from default views and organizer digests.
pub fn dismiss_native_memory(db: &MemoryDb, native_id: &str, dismissed: bool) -> Result<()> {
    let rows = db.conn().execute(
        "UPDATE native_memories SET dismissed = ?2 WHERE id = ?1",
        params![native_id, if dismissed { 1 } else { 0 }],
    )?;
    if rows == 0 {
        return Err(MemoryError::NotFound(format!(
            "native memory not found: {native_id}"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-agent read-only parsers
// ---------------------------------------------------------------------------

fn sync_claude_native(
    roots: &NativeMemoryRoots,
    db: &MemoryDb,
    known_projects: &[(String, String)],
    ctx: &mut NativeScanCtx<'_>,
    out: &mut Vec<ParsedNativeEntry>,
    stats: &mut NativeMemorySyncStats,
) {
    if roots.claude_projects_dir.is_dir() {
        let Ok(project_dirs) = fs::read_dir(&roots.claude_projects_dir) else {
            return;
        };
        for dir_entry in project_dirs.filter_map(|e| e.ok()) {
            let encoded_dir = dir_entry.path();
            if !encoded_dir.is_dir() {
                continue;
            }
            let encoded_name = match encoded_dir.file_name().and_then(|s| s.to_str()) {
                Some(n) if !n.starts_with('.') => n.to_string(),
                _ => continue,
            };
            let mem_dir = encoded_dir.join("memory");
            if !mem_dir.is_dir() {
                continue;
            }
            let Ok(files) = fs::read_dir(&mem_dir) else {
                continue;
            };
            for file_entry in files.filter_map(|e| e.ok()) {
                let path = file_entry.path();
                if !is_indexable_memory_md(&path) {
                    continue;
                }
                stats.scanned_files += 1;
                let Some((raw, mtime)) = read_md_if_changed(&path, ctx, stats) else {
                    continue;
                };
                let (fm, content) = parse_yaml_frontmatter(&raw);
                let body = content.trim();
                if body.is_empty() {
                    continue;
                }

                // Resolution order: (1) originSessionId, (2) origin_path prefix, (3) encoded dir decode
                let (project, project_path) = fm
                    .origin_session_id
                    .as_deref()
                    .and_then(|sid| session_project_by_id(db, sid))
                    .or_else(|| {
                        session_project_by_origin_prefix_cached(
                            ctx.claude_origin_projects,
                            &encoded_dir,
                        )
                    })
                    .unwrap_or_else(|| resolve_claude_encoded_dir(&encoded_name, known_projects));

                let kind = map_frontmatter_kind(fm.mem_type.as_deref().unwrap_or(""));
                let title = derive_md_title(&fm, body, &path);
                out.push(ParsedNativeEntry {
                    source_agent: "claude",
                    scope: "project",
                    project,
                    project_path,
                    kind,
                    title,
                    body: body.to_string(),
                    origin_path: normalize_origin_path(&path),
                    section_key: String::new(),
                    origin_session_id: fm.origin_session_id,
                    file_mtime: mtime,
                });
            }
        }
    }

    sync_single_global_md(
        &roots.claude_global_md,
        "claude",
        "Claude",
        "preference",
        ctx,
        out,
        stats,
    );
}

fn sync_zcode_native(
    roots: &NativeMemoryRoots,
    db: &MemoryDb,
    known_projects: &[(String, String)],
    ctx: &mut NativeScanCtx<'_>,
    out: &mut Vec<ParsedNativeEntry>,
    stats: &mut NativeMemorySyncStats,
) {
    let projects_root = roots.zcode_memories_dir.join("projects");
    if !projects_root.is_dir() {
        return;
    }
    let Ok(project_dirs) = fs::read_dir(&projects_root) else {
        return;
    };
    for dir_entry in project_dirs.filter_map(|e| e.ok()) {
        let proj_dir = dir_entry.path();
        if !proj_dir.is_dir() {
            continue;
        }
        let dir_name = match proj_dir.file_name().and_then(|s| s.to_str()) {
            Some(n) if !n.starts_with('.') => n.to_string(),
            _ => continue,
        };
        let slug = strip_zcode_slug_hash(&dir_name);
        let is_draft_or_default = slug == "default" || slug.starts_with("draft-");
        let mem_dir = proj_dir.join("memory");
        if !mem_dir.is_dir() {
            continue;
        }
        let Ok(files) = fs::read_dir(&mem_dir) else {
            continue;
        };
        for file_entry in files.filter_map(|e| e.ok()) {
            let path = file_entry.path();
            if !is_indexable_memory_md(&path) {
                continue;
            }
            stats.scanned_files += 1;
            let Some((raw, mtime)) = read_md_if_changed(&path, ctx, stats) else {
                continue;
            };
            let (fm, content) = parse_yaml_frontmatter(&raw);
            let body = content.trim();
            if body.is_empty() {
                continue;
            }

            let raw_type = fm
                .mem_type
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let kind = map_frontmatter_kind(&raw_type);
            let title = derive_md_title(&fm, body, &path);

            let by_session = fm
                .origin_session_id
                .as_deref()
                .and_then(|sid| session_project_by_id(db, sid));

            let (scope, project, project_path) = if let Some((p, pp)) = by_session {
                ("project", p, pp)
            } else if is_draft_or_default {
                if matches!(raw_type.as_str(), "user" | "feedback") {
                    ("global", String::new(), String::new())
                } else {
                    // Skip noisy draft/default project memory cards.
                    continue;
                }
            } else if let Some((p, pp)) = known_projects
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(slug))
            {
                ("project", p.clone(), pp.clone())
            } else {
                ("project", slug.to_string(), String::new())
            };

            out.push(ParsedNativeEntry {
                source_agent: "zcode",
                scope,
                project,
                project_path,
                kind,
                title,
                body: body.to_string(),
                origin_path: normalize_origin_path(&path),
                section_key: String::new(),
                origin_session_id: fm.origin_session_id,
                file_mtime: mtime,
            });
        }
    }
}

fn sync_codex_native(
    roots: &NativeMemoryRoots,
    ctx: &mut NativeScanCtx<'_>,
    out: &mut Vec<ParsedNativeEntry>,
    stats: &mut NativeMemorySyncStats,
) {
    let primary_summary = roots.codex_dir.join("memories/memory_summary.md");
    let fallback_summary = roots.codex_dir.join("memories_v2/memory_summary.md");
    let summary_path = if primary_summary.is_file() {
        Some(primary_summary)
    } else if fallback_summary.is_file() {
        Some(fallback_summary)
    } else {
        None
    };

    if let Some(path) = summary_path {
        stats.scanned_files += 1;
        if let Some((raw, mtime)) = read_md_if_changed(&path, ctx, stats) {
            let norm_path = normalize_origin_path(&path);
            for (h2_heading, h2_body) in split_md_headings(&raw, "## ") {
                if h2_body.trim().is_empty() {
                    continue;
                }
                let h2_lower = h2_heading.trim().to_ascii_lowercase();
                if h2_lower == "what's in memory" || h2_lower == "what’s in memory" {
                    for (h3_heading, h3_body) in split_md_headings(&h2_body, "### ") {
                        let body = h3_body.trim();
                        if body.is_empty() || h3_heading.is_empty() {
                            continue;
                        }
                        if let Some(heading_path) = extract_codex_heading_path(&h3_heading) {
                            let (proj, ppath, _) = canonical_project_from_path(heading_path);
                            out.push(ParsedNativeEntry {
                                source_agent: "codex",
                                scope: "project",
                                project: proj.clone(),
                                project_path: ppath,
                                kind: "fact",
                                title: format!("Codex 项目记忆 · {proj}"),
                                body: body.to_string(),
                                origin_path: norm_path.clone(),
                                section_key: format!("mem:{}", slugify(heading_path)),
                                origin_session_id: None,
                                file_mtime: mtime,
                            });
                        } else {
                            out.push(ParsedNativeEntry {
                                source_agent: "codex",
                                scope: "global",
                                project: String::new(),
                                project_path: String::new(),
                                kind: "fact",
                                title: format!("Codex 记忆 · {}", h3_heading.trim()),
                                body: body.to_string(),
                                origin_path: norm_path.clone(),
                                section_key: format!("mem:{}", slugify(&h3_heading)),
                                origin_session_id: None,
                                file_mtime: mtime,
                            });
                        }
                    }
                    continue;
                }

                let (kind, title, section_key) = match h2_lower.as_str() {
                    "user profile" => (
                        "preference",
                        "Codex 用户画像".to_string(),
                        "user-profile".to_string(),
                    ),
                    "user preferences" => (
                        "preference",
                        "Codex 用户偏好".to_string(),
                        "user-preferences".to_string(),
                    ),
                    "general tips" => (
                        "convention",
                        "Codex 通用建议".to_string(),
                        "general-tips".to_string(),
                    ),
                    "" => ("fact", "Codex 记忆摘要".to_string(), String::new()),
                    _ => (
                        "fact",
                        format!("Codex · {}", h2_heading.trim()),
                        slugify(&h2_heading),
                    ),
                };

                out.push(ParsedNativeEntry {
                    source_agent: "codex",
                    scope: "global",
                    project: String::new(),
                    project_path: String::new(),
                    kind,
                    title,
                    body: h2_body.trim().to_string(),
                    origin_path: norm_path.clone(),
                    section_key,
                    origin_session_id: None,
                    file_mtime: mtime,
                });
            }
        }
    }

    sync_single_global_md(
        &roots.codex_dir.join("AGENTS.md"),
        "codex",
        "Codex",
        "convention",
        ctx,
        out,
        stats,
    );
}

fn sync_antigravity_native(
    roots: &NativeMemoryRoots,
    known_projects: &[(String, String)],
    ctx: &mut NativeScanCtx<'_>,
    out: &mut Vec<ParsedNativeEntry>,
    stats: &mut NativeMemorySyncStats,
) {
    sync_single_global_md(
        &roots.antigravity_gemini_md,
        "antigravity",
        "Antigravity",
        "preference",
        ctx,
        out,
        stats,
    );

    for kdir in &roots.antigravity_knowledge_dirs {
        if !kdir.is_dir() {
            continue;
        }
        let walker = WalkDir::new(kdir)
            .min_depth(2)
            .max_depth(3)
            .follow_links(false);
        for entry in walker.into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if !entry.file_type().is_file() || !is_indexable_memory_md(path) {
                continue;
            }
            let Ok(rel) = path.strip_prefix(kdir) else {
                continue;
            };
            let components: Vec<&str> = rel
                .components()
                .filter_map(|c| c.as_os_str().to_str())
                .collect();
            // Accept only `*/*.md` or `*/artifacts/*.md`.
            let valid = components.len() == 2
                || (components.len() == 3 && components[1] == "artifacts");
            if !valid || components.iter().any(|s| s.starts_with('.')) {
                continue;
            }

            stats.scanned_files += 1;
            let Some((raw, mtime)) = read_md_if_changed(path, ctx, stats) else {
                continue;
            };
            let (fm, content) = parse_yaml_frontmatter(&raw);
            let body = content.trim();
            if body.is_empty() {
                continue;
            }

            let item_dir = kdir.join(components[0]);
            let meta_val = read_sibling_metadata_json(path, &item_dir);
            let meta_title = meta_val
                .as_ref()
                .and_then(|v| v.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let meta_project = meta_val
                .as_ref()
                .and_then(|v| v.get("project").or_else(|| v.get("project_path")))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let (scope, project, project_path) = if let Some(mp) = meta_project {
                let (p, pp, _) = canonical_project_from_path(mp);
                ("project", p, pp)
            } else if let Some((p, pp)) = known_projects
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(components[0]))
            {
                ("project", p.clone(), pp.clone())
            } else {
                ("global", String::new(), String::new())
            };

            let title = meta_title.unwrap_or_else(|| derive_md_title(&fm, body, path));
            out.push(ParsedNativeEntry {
                source_agent: "antigravity",
                scope,
                project,
                project_path,
                kind: map_frontmatter_kind(fm.mem_type.as_deref().unwrap_or("")),
                title,
                body: body.to_string(),
                origin_path: normalize_origin_path(path),
                section_key: String::new(),
                origin_session_id: fm.origin_session_id,
                file_mtime: mtime,
            });
        }
    }
}

fn sync_single_global_md(
    path: &Path,
    agent: &'static str,
    label: &str,
    default_kind: &'static str,
    ctx: &mut NativeScanCtx<'_>,
    out: &mut Vec<ParsedNativeEntry>,
    stats: &mut NativeMemorySyncStats,
) {
    if !path.is_file() {
        return;
    }
    stats.scanned_files += 1;
    let Some((raw, mtime)) = read_md_if_changed(path, ctx, stats) else {
        return;
    };
    let (_, content) = parse_yaml_frontmatter(&raw);
    let sections = split_md_headings(content, "## ");
    let file_label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("notes.md");
    let norm_path = normalize_origin_path(path);

    let non_empty: Vec<(String, String)> = sections
        .into_iter()
        .filter(|(_, b)| !b.trim().is_empty())
        .collect();
    if non_empty.is_empty() {
        return;
    }

    let multiple = non_empty.len() > 1;
    for (heading, body) in non_empty {
        let (title, section_key) = if heading.is_empty() {
            (
                format!("{label} 全局 · {file_label}"),
                if multiple { "intro".to_string() } else { String::new() },
            )
        } else {
            (
                format!("{label} · {heading}"),
                slugify(&heading),
            )
        };
        out.push(ParsedNativeEntry {
            source_agent: agent,
            scope: "global",
            project: String::new(),
            project_path: String::new(),
            kind: default_kind,
            title,
            body: body.trim().to_string(),
            origin_path: norm_path.clone(),
            section_key,
            origin_session_id: None,
            file_mtime: mtime,
        });
    }
}

fn sync_cursor_rules(
    rules_dir: &Path,
    ctx: &mut NativeScanCtx<'_>,
    out: &mut Vec<ParsedNativeEntry>,
    stats: &mut NativeMemorySyncStats,
) {
    if !rules_dir.is_dir() {
        return;
    }
    for entry in WalkDir::new(rules_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "md" && ext != "mdc" {
            continue;
        }
        stats.scanned_files += 1;
        let Some((raw, mtime)) = read_md_if_changed(path, ctx, stats) else {
            continue;
        };
        let (fm, content) = parse_yaml_frontmatter(&raw);
        let body = content.trim();
        if body.is_empty() {
            continue;
        }
        let title = derive_md_title(&fm, body, path);
        let has_globs = !fm.globs.is_empty();
        let always_apply = match fm.always_apply {
            Some(val) => val,
            None => !has_globs && ext == "md",
        };
        let body = if !always_apply || has_globs {
            format!(
                "{}\n{body}",
                format_cursor_applicability_header(&fm.globs, always_apply)
            )
        } else {
            body.to_string()
        };
        out.push(ParsedNativeEntry {
            source_agent: "cursor",
            scope: "global",
            project: String::new(),
            project_path: String::new(),
            kind: "rule",
            title,
            body,
            origin_path: normalize_origin_path(path),
            section_key: String::new(),
            origin_session_id: fm.origin_session_id,
            file_mtime: mtime,
        });
    }
}

// ---------------------------------------------------------------------------
// Parsing & DB helpers
// ---------------------------------------------------------------------------

fn is_indexable_memory_md(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.starts_with('.') || name.eq_ignore_ascii_case("MEMORY.md") {
        return false;
    }
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("md"))
        .unwrap_or(false)
}

fn read_md_if_changed(
    path: &Path,
    ctx: &mut NativeScanCtx<'_>,
    stats: &mut NativeMemorySyncStats,
) -> Option<(String, i64)> {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            stats
                .warnings
                .push(format!("stat {}: {e}", path.display()));
            return None;
        }
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let size = meta.len();
    let norm = normalize_origin_path(path);
    ctx.seen_origins.insert(norm.clone());
    if ctx.file_fps.get(&norm) == Some(&(mtime, size)) {
        return None;
    }
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            stats
                .warnings
                .push(format!("read {}: {e}", path.display()));
            return None;
        }
    };
    ctx.file_fps.insert(norm, (mtime, size));
    *ctx.fp_dirty = true;
    Some((strip_bom(&raw).to_string(), mtime))
}

fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn normalize_origin_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn make_native_id(agent: &str, normalized_origin_path: &str, section_key: &str) -> String {
    let digest = fnv1a_64(format!("{normalized_origin_path}::{section_key}").as_bytes());
    format!("native:{agent}:{digest:016x}")
}

fn parse_yaml_frontmatter(raw: &str) -> (Frontmatter, &str) {
    let s = strip_bom(raw);
    let after_open = if let Some(rest) = s.strip_prefix("---\r\n") {
        rest
    } else if let Some(rest) = s.strip_prefix("---\n") {
        rest
    } else {
        return (Frontmatter::default(), s);
    };

    let mut fm = Frontmatter::default();
    let mut in_metadata = false;
    let mut in_globs = false;
    let mut offset = 0usize;
    let mut found_end = None;

    for line in after_open.split_inclusive('\n') {
        let trimmed_line = line.trim_end_matches(['\r', '\n']);
        if trimmed_line.trim() == "---" {
            found_end = Some(offset + line.len());
            break;
        }
        offset += line.len();

        let is_indented = trimmed_line.starts_with(' ') || trimmed_line.starts_with('\t');
        let trimmed = trimmed_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if in_globs {
            if let Some(item_raw) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("-\t"))
            {
                let item = unquote_yaml_value(item_raw.trim());
                if !item.is_empty() && !matches!(item.as_str(), "null" | "~") {
                    fm.globs.push(item);
                }
                continue;
            }
            if is_indented {
                continue;
            }
            in_globs = false;
        }
        let Some((key, val_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val_trimmed = val_raw.trim();
        let val = unquote_yaml_value(val_trimmed);

        if !is_indented {
            if key == "metadata" {
                in_metadata = true;
                in_globs = false;
                continue;
            }
            in_metadata = false;
            match key {
                "name" if !val.is_empty() => fm.name = Some(val),
                "description" if !val.is_empty() => fm.description = Some(val),
                "type" if !val.is_empty() => fm.mem_type = Some(val),
                "originSessionId" | "origin_session_id" if !val.is_empty() => {
                    fm.origin_session_id = Some(val);
                }
                "globs" => {
                    if val_trimmed.is_empty() {
                        in_globs = true;
                    } else {
                        fm.globs = parse_yaml_globs_value(val_trimmed);
                    }
                }
                "alwaysApply" | "always_apply" => {
                    fm.always_apply = parse_yaml_bool(&val);
                }
                _ => {}
            }
        } else if in_metadata {
            match key {
                "node_type" | "type" if !val.is_empty() => {
                    if fm.mem_type.is_none() || key == "type" {
                        fm.mem_type = Some(val);
                    }
                }
                "originSessionId" | "origin_session_id" if !val.is_empty() => {
                    if fm.origin_session_id.is_none() {
                        fm.origin_session_id = Some(val);
                    }
                }
                "name" if !val.is_empty() && fm.name.is_none() => fm.name = Some(val),
                "description" if !val.is_empty() && fm.description.is_none() => {
                    fm.description = Some(val);
                }
                _ => {}
            }
        }
    }

    match found_end {
        Some(end) => (fm, &after_open[end..]),
        None => (Frontmatter::default(), s),
    }
}

fn parse_yaml_globs_value(val_trimmed: &str) -> Vec<String> {
    if matches!(val_trimmed, "[]" | "null" | "~") {
        return Vec::new();
    }
    if val_trimmed.starts_with('[') && val_trimmed.ends_with(']') {
        let inner = &val_trimmed[1..val_trimmed.len() - 1];
        return inner
            .split(',')
            .map(|part| unquote_yaml_value(part.trim()))
            .filter(|s| !s.is_empty() && !matches!(s.as_str(), "null" | "~"))
            .collect();
    }
    let single = unquote_yaml_value(val_trimmed);
    if single.is_empty() || matches!(single.as_str(), "null" | "~") {
        Vec::new()
    } else {
        vec![single]
    }
}

fn parse_yaml_bool(val: &str) -> Option<bool> {
    match val.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn format_cursor_applicability_header(globs: &[String], always_apply: bool) -> String {
    if globs.is_empty() {
        format!("[适用范围: alwaysApply={always_apply}]")
    } else {
        format!("[适用范围: globs={} | alwaysApply={always_apply}]", globs.join(", "))
    }
}

fn is_conditional_cursor_rule(rec: &NativeMemoryRecord) -> bool {
    if rec.source_agent != "cursor" {
        return false;
    }
    let first_line = rec.body.lines().next().unwrap_or("").trim();
    let Some(inner) = first_line
        .strip_prefix("[适用范围: ")
        .and_then(|s| s.strip_suffix(']'))
    else {
        return false;
    };
    inner.split('|').map(str::trim).any(|part| {
        part == "alwaysApply=false"
            || part
                .strip_prefix("globs=")
                .map(|g| !g.trim().is_empty())
                .unwrap_or(false)
    })
}

fn unquote_yaml_value(v: &str) -> String {
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        v[1..v.len() - 1].trim().to_string()
    } else {
        v.to_string()
    }
}

fn map_frontmatter_kind(raw_type: &str) -> &'static str {
    match raw_type.trim().to_ascii_lowercase().as_str() {
        "feedback" => "convention",
        "user" => "preference",
        "project" => "decision",
        "reference" => "fact",
        _ => "fact",
    }
}

fn derive_md_title(fm: &Frontmatter, body: &str, path: &Path) -> String {
    if let Some(ref name) = fm.name {
        if !name.trim().is_empty() {
            return truncate_chars(name.trim(), 72);
        }
    }
    if let Some(ref desc) = fm.description {
        if !desc.trim().is_empty() {
            return truncate_chars(&compact_whitespace(desc), 72);
        }
    }
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(h) = trimmed.strip_prefix("# ") {
            if !h.trim().is_empty() {
                return truncate_chars(h.trim(), 72);
            }
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.replace(['-', '_'], " "))
        .unwrap_or_else(|| "Memory".to_string())
}

fn split_md_headings(md: &str, prefix: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut current_heading = String::new();
    let mut current_lines: Vec<&str> = Vec::new();
    let mut in_fence = false;

    for line in md.lines() {
        let trimmed_start = line.trim_start();
        if trimmed_start.starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && line.starts_with(prefix) {
            let body = current_lines.join("\n");
            if !current_heading.is_empty() || !body.trim().is_empty() {
                sections.push((current_heading.clone(), body));
            }
            current_heading = line[prefix.len()..].trim().to_string();
            current_lines.clear();
        } else {
            current_lines.push(line);
        }
    }
    let body = current_lines.join("\n");
    if !current_heading.is_empty() || !body.trim().is_empty() {
        sections.push((current_heading, body));
    }
    sections
}

fn load_known_projects(db: &MemoryDb) -> Vec<(String, String)> {
    let Ok(mut stmt) = db.conn().prepare(
        "SELECT DISTINCT project, project_path FROM sessions WHERE TRIM(project) != ''",
    ) else {
        return Vec::new();
    };
    let rows = match stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
        Ok(it) => it,
        Err(_) => return Vec::new(),
    };
    let mut seen: HashMap<String, String> = HashMap::new();
    for (p, pp) in rows.filter_map(|r| r.ok()) {
        seen.entry(p)
            .and_modify(|existing| {
                if existing.is_empty() && !pp.is_empty() {
                    *existing = pp.clone();
                }
            })
            .or_insert(pp);
    }
    seen.into_iter().collect()
}

fn session_project_by_id(db: &MemoryDb, session_id: &str) -> Option<(String, String)> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return None;
    }
    db.conn()
        .query_row(
            "SELECT project, project_path FROM sessions WHERE session_id = ?1",
            params![sid],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .ok()
        .flatten()
        .filter(|(p, _)| !p.trim().is_empty())
}

fn load_claude_origin_projects(db: &MemoryDb) -> Vec<(String, String, String)> {
    let Ok(mut stmt) = db.conn().prepare_cached(
        "SELECT origin_path, project, project_path FROM sessions
         WHERE source = 'claude' AND TRIM(origin_path) != '' AND TRIM(project) != ''
         ORDER BY last_ts_epoch DESC",
    ) else {
        return Vec::new();
    };
    stmt.query_map([], |r| {
        let origin: String = r.get(0)?;
        Ok((
            origin.replace('\\', "/"),
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })
    .ok()
    .map(|it| it.filter_map(|r| r.ok()).collect())
    .unwrap_or_default()
}

fn session_project_by_origin_prefix_cached(
    claude_origins: &[(String, String, String)],
    encoded_dir: &Path,
) -> Option<(String, String)> {
    let norm_prefix = format!(
        "{}/",
        encoded_dir
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
    );
    claude_origins
        .iter()
        .find(|(origin, _, _)| origin.starts_with(&norm_prefix))
        .map(|(_, proj, ppath)| (proj.clone(), ppath.clone()))
}

fn split_container_segments(mut s: String) -> String {
    const CONTAINERS: &[&str] = &[
        "Dev",
        "Projects",
        "projects",
        "repos",
        "Repos",
        "Code",
        "code",
        "Workspace",
        "workspace",
        "GitHub",
        "Github",
        "github",
        "self",
        "workFile",
    ];
    for name in CONTAINERS {
        let mut out = String::with_capacity(s.len());
        let mut i = 0usize;
        let bytes = s.as_bytes();
        while i < bytes.len() {
            let rest = &s[i..];
            if rest.starts_with(name) {
                let left_delim = i > 0 && matches!(bytes[i - 1], b'-' | b'/');
                let right_pos = i + name.len();
                let right_delim = right_pos < bytes.len() && bytes[right_pos] == b'-';
                if left_delim && right_delim {
                    if out.ends_with('-') {
                        out.pop();
                        out.push('/');
                    }
                    out.push_str(name);
                    out.push('/');
                    i = right_pos + 1;
                    continue;
                }
            }
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        s = out;
    }
    s
}

fn resolve_claude_encoded_dir(
    encoded: &str,
    known_projects: &[(String, String)],
) -> (String, String) {
    // Prefer matching a known session project whose encoded path equals or prefixes `encoded`.
    let base = encoded
        .split("--claude-worktrees-")
        .next()
        .unwrap_or(encoded);
    let base_lower = base.to_ascii_lowercase();
    let encoded_lower = encoded.to_ascii_lowercase();

    for (proj, ppath) in known_projects {
        if !ppath.is_empty() {
            let enc_lower = encode_claude_project_dir(ppath).to_ascii_lowercase();
            if enc_lower == base_lower
                || enc_lower == encoded_lower
                || base_lower.starts_with(&format!("{enc_lower}-"))
            {
                return (proj.clone(), ppath.clone());
            }
        }
    }

    // Longest-name-first suffix match so `D--home-repo` -> `home-repo` and `E--File-self-github-dbx` -> `dbx`.
    let mut by_len: Vec<&(String, String)> = known_projects
        .iter()
        .filter(|(p, _)| !p.trim().is_empty())
        .collect();
    by_len.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    for (proj, ppath) in by_len {
        let proj_lower = proj.trim().to_ascii_lowercase();
        if base_lower == proj_lower || base_lower.ends_with(&format!("-{proj_lower}")) {
            return (proj.clone(), ppath.clone());
        }
    }

    // Reconstruct path-like separators for worktree/bot collapsing via `canonical_project_from_path`.
    let mut reconstructed = base.replace("--orca-bots-", "/.orca/bots/");
    reconstructed = reconstructed.replace("-orca-workspaces-", "/orca/workspaces/");
    reconstructed = reconstructed.replace("--worktrees-", "/.worktrees/");
    let rb = reconstructed.as_bytes();
    if rb.len() >= 4 && rb[0].is_ascii_alphabetic() && rb[1] == b'-' && rb[2] == b'-' {
        reconstructed = format!("{}:/{}", &reconstructed[..1], &reconstructed[3..]);
    } else if let Some(rest) = reconstructed.strip_prefix('-') {
        reconstructed = format!("/{rest}");
    }
    let decoded = if reconstructed.contains('/') {
        let mut s = reconstructed;
        // Convert leading known OS prefixes only so hyphenated repo names stay intact.
        for prefix in ["/Users-", "/home-", "/var-", "/opt-", "/tmp-"] {
            if let Some(tail) = s.strip_prefix(prefix) {
                let first_seg = &prefix[..prefix.len() - 1];
                s = format!("{first_seg}/{tail}");
                break;
            }
        }
        split_container_segments(s)
    } else {
        base.to_string()
    };

    let (canon_name, canon_path, _) = canonical_project_from_path(&decoded);
    // If decoded still contains a hyphenated known project suffix, return that canonical name.
    for (proj, ppath) in known_projects {
        if canon_name.eq_ignore_ascii_case(proj) {
            return (proj.clone(), ppath.clone());
        }
    }
    (canon_name, canon_path)
}

fn strip_zcode_slug_hash(dir_name: &str) -> &str {
    let bytes = dir_name.as_bytes();
    if bytes.len() > 17 && bytes[bytes.len() - 17] == b'-' {
        let suffix = &bytes[bytes.len() - 16..];
        if suffix.iter().all(|b| b.is_ascii_hexdigit()) {
            return &dir_name[..dir_name.len() - 17];
        }
    }
    dir_name
}

fn extract_codex_heading_path(heading: &str) -> Option<&str> {
    let trimmed = heading.trim();
    if trimmed.is_empty() {
        return None;
    }
    for delim in ['`', '"', '\''] {
        if let Some(after) = trimmed.strip_prefix(delim) {
            if let Some(end_idx) = after.find(delim) {
                let candidate = after[..end_idx].trim();
                let rest = &after[end_idx + delim.len_utf8()..];
                let trailing_ok = rest.is_empty()
                    || rest.chars().next().is_some_and(|c| {
                        c.is_whitespace()
                            || matches!(c, '(' | '（' | ':' | '：' | '-' | '—' | '·' | ',' | ';')
                    });
                if trailing_ok && is_filesystem_path(candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    is_filesystem_path(trimmed).then_some(trimmed)
}

fn is_filesystem_path(s: &str) -> bool {
    let t = s.trim();
    if t.starts_with('/') || t.starts_with("~/") || t.starts_with("~\\") {
        return true;
    }
    let b = t.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn read_sibling_metadata_json(md_path: &Path, item_dir: &Path) -> Option<Value> {
    let candidates = [
        md_path.parent().map(|p| p.join("metadata.json")),
        Some(item_dir.join("metadata.json")),
    ];
    for cand in candidates.into_iter().flatten() {
        if cand.is_file() {
            if let Ok(raw) = fs::read_to_string(&cand) {
                if let Ok(val) = serde_json::from_str::<Value>(strip_bom(&raw)) {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn map_native_memory_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NativeMemoryRecord> {
    Ok(NativeMemoryRecord {
        id: row.get(0)?,
        source_agent: row.get(1)?,
        scope: row.get(2)?,
        project: row.get(3)?,
        project_path: row.get(4)?,
        kind: row.get(5)?,
        title: row.get(6)?,
        summary: row.get(7)?,
        body: row.get(8)?,
        origin_path: row.get(9)?,
        section_key: row.get(10)?,
        origin_session_id: row.get(11)?,
        file_mtime: row.get(12)?,
        token_estimate: row.get(13)?,
        adopted_memory_id: row.get(14)?,
        dismissed: row.get::<_, i64>(15)? != 0,
        updated_at: row.get(16)?,
    })
}
