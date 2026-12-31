use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, OptionalExtension};

use crate::anchors::{
    evaluate_anchors_cached, find_git_worktree_root, text_has_anchor_hints, AnchorEvalCache,
    AnchorGroundingContext,
};
use crate::db::MemoryDb;
use crate::error::{MemoryError, Result};
use crate::models::{
    AnchorVerdict, ConflictResolution, HandoffRecord, MemoryAnchor, MemoryInput, MemoryRecord,
    ProjectContext,
};
use crate::redact::redact_secrets;
use crate::text::{estimate_tokens, now_iso_and_epoch, truncate_chars};
use crate::tokenizer::tokenize_for_fts;

/// Anti-anchoring notice attached to recalled memory context for coding agents (English default).
pub const MEMORY_GUARDRAIL_NOTICE: &str = "Hot summary only; current repo code and git state always take precedence. Drill down via `memory_search` / `memory_session_read` (or `mrecall search`) only when debugging unfamiliar errors, making architectural trade-offs, or checking past context. Update or invalidate stale entries only if a conflict directly affects the current task.";

/// Chinese variant of [`MEMORY_GUARDRAIL_NOTICE`] used when the host/project locale is `zh`.
pub const MEMORY_GUARDRAIL_NOTICE_ZH: &str = "以下仅为项目热摘要，可能随代码演进过期，一切以当前仓库代码和 git 状态为准。仅在遇到陌生报错、涉及架构取舍或需要核对历史背景时，调用 `memory_search` / `memory_session_read`（或 `mrecall search`）按需下钻；仅当确认记忆与当前任务直接冲突时，再按需更新或废止过期条目。";

/// Upsert a memory record directly (without overlap conflict gating).
pub fn upsert_memory(db: &MemoryDb, input: &MemoryInput) -> Result<MemoryRecord> {
    let explicit_id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let id = explicit_id
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let (now, _) = now_iso_and_epoch();
    let scope = normalize_scope(&input.scope);
    let tier = normalize_tier(&input.tier);
    let status = input
        .status
        .as_deref()
        .map(normalize_status)
        .unwrap_or_else(|| "active".to_string());
    let project = if scope == "global" {
        String::new()
    } else {
        input.project.trim().to_string()
    };
    if let Some(ref existing_id) = explicit_id {
        if let Some(existing) = get_memory(db, existing_id)? {
            if existing.scope != scope || existing.project != project || existing.tier != tier {
                return Err(MemoryError::InvalidInput(format!(
                    "cannot overwrite memory '{existing_id}': ownership mismatch (existing={}/{}/{}, requested={scope}/{project}/{tier})",
                    existing.scope, existing.project, existing.tier
                )));
            }
        }
    }
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return Err(MemoryError::InvalidInput("memory title cannot be empty".into()));
    }
    let body = redact_secrets(input.body.trim());
    let summary = if input.summary.trim().is_empty() {
        truncate_chars(&body.lines().next().unwrap_or(&body), 160)
    } else {
        redact_secrets(input.summary.trim())
    };
    let token_estimate = estimate_tokens(&format!("{title}\n{summary}\n{body}")) as i64;
    let invalidated_at: Option<String> = if matches!(status.as_str(), "stale" | "archived") {
        Some(now.clone())
    } else {
        None
    };
    let anchors_json = serialize_anchors(&input.anchors);
    let superseded_by_id = input
        .superseded_by_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    db.conn().execute(
        "INSERT INTO memories (
            id, scope, project, tier, kind, title, summary, body, status,
            conflict_with_id, auto_load, source_session_id, source_event_id,
            source_agent, token_estimate, created_at, updated_at, invalidated_at,
            anchors_json, superseded_by_id
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?11, ?12, ?13, ?14, ?15, ?15, ?16, ?17, ?18)
        ON CONFLICT(id) DO UPDATE SET
            scope = excluded.scope,
            project = excluded.project,
            tier = excluded.tier,
            kind = excluded.kind,
            title = excluded.title,
            summary = excluded.summary,
            body = excluded.body,
            status = excluded.status,
            auto_load = excluded.auto_load,
            source_session_id = COALESCE(excluded.source_session_id, memories.source_session_id),
            source_event_id = COALESCE(excluded.source_event_id, memories.source_event_id),
            source_agent = COALESCE(excluded.source_agent, memories.source_agent),
            token_estimate = excluded.token_estimate,
            updated_at = excluded.updated_at,
            invalidated_at = excluded.invalidated_at,
            anchors_json = CASE WHEN excluded.anchors_json != '[]' THEN excluded.anchors_json ELSE memories.anchors_json END,
            superseded_by_id = COALESCE(excluded.superseded_by_id, memories.superseded_by_id)",
        params![
            id,
            scope,
            project,
            tier,
            input.kind.trim(),
            title,
            summary,
            body,
            status,
            if input.auto_load { 1 } else { 0 },
            input.source_session_id,
            input.source_event_id,
            input.source_agent,
            token_estimate,
            now,
            invalidated_at,
            anchors_json,
            superseded_by_id,
        ],
    )?;

    db.touch_live_signal(1);
    get_memory(db, &id)?.ok_or_else(|| MemoryError::NotFound(format!("memory {id}")))
}

/// Propose a new memory card; detects overlap against existing active memories in the same
/// scope+project. If overlap >= 0.5 and body differs, records `status = "conflict"` linking
/// `conflict_with_id`. Otherwise saves as `"pending"` (or caller-requested status).
pub fn propose_memory(db: &MemoryDb, input: &MemoryInput) -> Result<MemoryRecord> {
    let scope = normalize_scope(&input.scope);
    let project = if scope == "global" {
        String::new()
    } else {
        input.project.trim().to_string()
    };
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return Err(MemoryError::InvalidInput("memory title cannot be empty".into()));
    }
    let body = redact_secrets(input.body.trim());
    let summary = if input.summary.trim().is_empty() {
        truncate_chars(&body.lines().next().unwrap_or(&body), 160)
    } else {
        redact_secrets(input.summary.trim())
    };

    let existing = list_memories(db, Some(&scope), Some(&project), None, Some("active"))?;
    let mut conflict_with_id: Option<String> = None;
    for card in &existing {
        let overlap = title_overlap_score(&title, &card.title);
        if overlap >= 0.5 && card.body.trim() != body.trim() {
            conflict_with_id = Some(card.id.clone());
            break;
        }
    }

    let status = if conflict_with_id.is_some() {
        "conflict".to_string()
    } else {
        input
            .status
            .as_deref()
            .map(normalize_status)
            .unwrap_or_else(|| "pending".to_string())
    };

    let id = input
        .id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let (now, _) = now_iso_and_epoch();
    let tier = normalize_tier(&input.tier);
    let token_estimate = estimate_tokens(&format!("{title}\n{summary}\n{body}")) as i64;
    let anchors_json = serialize_anchors(&input.anchors);
    let superseded_by_id = input
        .superseded_by_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    db.conn().execute(
        "INSERT INTO memories (
            id, scope, project, tier, kind, title, summary, body, status,
            conflict_with_id, auto_load, source_session_id, source_event_id,
            source_agent, token_estimate, created_at, updated_at, invalidated_at,
            anchors_json, superseded_by_id
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16, NULL, ?17, ?18)",
        params![
            id,
            scope,
            project,
            tier,
            input.kind.trim(),
            title,
            summary,
            body,
            status,
            conflict_with_id,
            if input.auto_load { 1 } else { 0 },
            input.source_session_id,
            input.source_event_id,
            input.source_agent,
            token_estimate,
            now,
            anchors_json,
            superseded_by_id,
        ],
    )?;

    db.touch_live_signal(1);
    get_memory(db, &id)?.ok_or_else(|| MemoryError::NotFound(format!("memory {id}")))
}

/// Resolve a conflicting memory proposal (`keep_existing`, `replace`, or `merge`).
pub fn resolve_conflict(
    db: &MemoryDb,
    memory_id: &str,
    resolution: ConflictResolution,
    merged_body: Option<&str>,
) -> Result<MemoryRecord> {
    let incoming = get_memory(db, memory_id)?
        .ok_or_else(|| MemoryError::NotFound(format!("memory {memory_id}")))?;
    let existing_id = incoming.conflict_with_id.clone();
    let (now, _) = now_iso_and_epoch();

    match resolution {
        ConflictResolution::KeepExisting => {
            db.conn().execute(
                "UPDATE memories SET status = 'archived', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![memory_id, now],
            )?;
            db.touch_live_signal(1);
            if let Some(eid) = existing_id {
                if let Some(card) = get_memory(db, &eid)? {
                    return Ok(card);
                }
            }
            get_memory(db, memory_id)?.ok_or_else(|| MemoryError::NotFound(memory_id.to_string()))
        }
        ConflictResolution::Replace => {
            if let Some(eid) = existing_id {
                db.conn().execute(
                    "UPDATE memories SET status = 'stale', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                    params![eid, now],
                )?;
            }
            db.conn().execute(
                "UPDATE memories SET status = 'active', conflict_with_id = NULL, updated_at = ?2, invalidated_at = NULL WHERE id = ?1",
                params![memory_id, now],
            )?;
            db.touch_live_signal(1);
            get_memory(db, memory_id)?.ok_or_else(|| MemoryError::NotFound(memory_id.to_string()))
        }
        ConflictResolution::Merge => {
            let target_id = existing_id.unwrap_or_else(|| incoming.id.clone());
            let target = get_memory(db, &target_id)?
                .ok_or_else(|| MemoryError::NotFound(format!("memory {target_id}")))?;
            let new_body = match merged_body.map(str::trim).filter(|s| !s.is_empty()) {
                Some(b) => redact_secrets(b),
                None => {
                    if target_id == incoming.id {
                        incoming.body.clone()
                    } else {
                        redact_secrets(&format!("{}\n\n---\n\n{}", target.body.trim(), incoming.body.trim()))
                    }
                }
            };
            let new_summary = truncate_chars(&new_body.lines().next().unwrap_or(&new_body), 160);
            let tok = estimate_tokens(&format!("{}\n{}\n{}", target.title, new_summary, new_body)) as i64;
            db.conn().execute(
                "UPDATE memories
                 SET body = ?2, summary = ?3, token_estimate = ?4, status = 'active',
                     conflict_with_id = NULL, updated_at = ?5, invalidated_at = NULL
                 WHERE id = ?1",
                params![target_id, new_body, new_summary, tok, now],
            )?;
            if target_id != incoming.id {
                db.conn().execute(
                    "UPDATE memories SET status = 'archived', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                    params![incoming.id, now],
                )?;
            }
            db.touch_live_signal(1);
            get_memory(db, &target_id)?.ok_or_else(|| MemoryError::NotFound(target_id))
        }
    }
}

pub fn approve_memory(db: &MemoryDb, memory_id: &str) -> Result<MemoryRecord> {
    let (now, _) = now_iso_and_epoch();
    let rows = db.conn().execute(
        "UPDATE memories SET status = 'active', conflict_with_id = NULL, invalidated_at = NULL, updated_at = ?2 WHERE id = ?1",
        params![memory_id, now],
    )?;
    if rows == 0 {
        return Err(MemoryError::NotFound(format!("memory {memory_id}")));
    }
    db.touch_live_signal(1);
    get_memory(db, memory_id)?.ok_or_else(|| MemoryError::NotFound(memory_id.to_string()))
}

pub fn invalidate_memory(db: &MemoryDb, memory_id: &str) -> Result<MemoryRecord> {
    let (now, _) = now_iso_and_epoch();
    let rows = db.conn().execute(
        "UPDATE memories SET status = 'stale', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
        params![memory_id, now],
    )?;
    if rows == 0 {
        return Err(MemoryError::NotFound(format!("memory {memory_id}")));
    }
    db.touch_live_signal(1);
    get_memory(db, memory_id)?.ok_or_else(|| MemoryError::NotFound(memory_id.to_string()))
}

/// Transition an active memory card to superseded `stale` state without bumping `updated_at`,
/// keeping a pointer to the replacing card for traceability.
pub fn supersede_memory(
    db: &MemoryDb,
    old_id: &str,
    superseded_by_id: &str,
) -> Result<MemoryRecord> {
    let (now, _) = now_iso_and_epoch();
    let rows = db.conn().execute(
        "UPDATE memories
         SET status = 'stale', auto_load = 0, invalidated_at = ?2, superseded_by_id = ?3
         WHERE id = ?1",
        params![old_id, now, superseded_by_id],
    )?;
    if rows == 0 {
        return Err(MemoryError::NotFound(format!("memory {old_id}")));
    }
    db.touch_live_signal(1);
    get_memory(db, old_id)?.ok_or_else(|| MemoryError::NotFound(old_id.to_string()))
}

/// Persist grounded code anchors for a memory card without bumping `updated_at`.
pub fn update_memory_anchors(
    db: &MemoryDb,
    memory_id: &str,
    anchors: &[MemoryAnchor],
) -> Result<()> {
    let anchors_json = serialize_anchors(anchors);
    db.conn().execute(
        "UPDATE memories SET anchors_json = ?2 WHERE id = ?1",
        params![memory_id, anchors_json],
    )?;
    Ok(())
}

/// Lazily ground anchors for active L1 project cards that currently have empty `anchors_json`
/// and contain plausible file/backtick hints. Uses a `db_meta` fingerprint so unchanged
/// projects skip walking the repository entirely on subsequent `SessionStart` calls.
pub fn backfill_project_anchors(
    db: &MemoryDb,
    project: &str,
    repo_root: &Path,
) -> Result<usize> {
    let (unanchored_count, max_updated): (i64, String) = db.conn().query_row(
        "SELECT COUNT(*), COALESCE(MAX(updated_at), '')
         FROM memories
         WHERE scope = 'project' AND project = ?1 AND tier = 'l1' AND status = 'active'
           AND (anchors_json = '[]' OR anchors_json = '')",
        params![project],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if unanchored_count == 0 {
        return Ok(0);
    }
    let meta_key = format!("anchor_backfill:{project}");
    let fingerprint = format!("{}:{unanchored_count}:{max_updated}", repo_root.display());
    if db.get_meta(&meta_key)?.as_deref() == Some(fingerprint.as_str()) {
        return Ok(0);
    }

    let cards = list_memories(db, Some("project"), Some(project), Some("l1"), Some("active"))?;
    let mut ctx = AnchorGroundingContext::new(repo_root);
    let mut updated = 0usize;
    for card in cards {
        if !card.anchors.is_empty() {
            continue;
        }
        let text = format!("{}\n{}", card.title, card.body);
        if !text_has_anchor_hints(&text) {
            continue;
        }
        let grounded = ctx.ground(&[], &text);
        if !grounded.is_empty() {
            update_memory_anchors(db, &card.id, &grounded)?;
            updated += 1;
        }
    }
    let new_fp = format!(
        "{}:{}:{max_updated}",
        repo_root.display(),
        (unanchored_count - updated as i64).max(0)
    );
    let _ = db.set_meta(&meta_key, &new_fp);
    Ok(updated)
}

pub fn archive_memory(db: &MemoryDb, memory_id: &str) -> Result<MemoryRecord> {
    let (now, _) = now_iso_and_epoch();
    let rows = db.conn().execute(
        "UPDATE memories SET status = 'archived', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
        params![memory_id, now],
    )?;
    if rows == 0 {
        return Err(MemoryError::NotFound(format!("memory {memory_id}")));
    }
    db.touch_live_signal(1);
    get_memory(db, memory_id)?.ok_or_else(|| MemoryError::NotFound(memory_id.to_string()))
}

pub fn delete_memory(db: &MemoryDb, memory_id: &str) -> Result<bool> {
    let rows = db
        .conn()
        .execute("DELETE FROM memories WHERE id = ?1", params![memory_id])?;
    if rows > 0 {
        db.touch_live_signal(1);
    }
    Ok(rows > 0)
}

pub fn get_memory(db: &MemoryDb, memory_id: &str) -> Result<Option<MemoryRecord>> {
    db.conn()
        .query_row(
            "SELECT id, scope, project, tier, kind, title, summary, body, status,
                    conflict_with_id, auto_load, source_session_id, source_event_id,
                    source_agent, token_estimate, created_at, updated_at, invalidated_at,
                    anchors_json, superseded_by_id
             FROM memories WHERE id = ?1",
            params![memory_id],
            map_memory_row,
        )
        .optional()
        .map_err(Into::into)
}

pub fn list_memories(
    db: &MemoryDb,
    scope: Option<&str>,
    project: Option<&str>,
    tier: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<MemoryRecord>> {
    let mut sql = String::from(
        "SELECT id, scope, project, tier, kind, title, summary, body, status,
                conflict_with_id, auto_load, source_session_id, source_event_id,
                source_agent, token_estimate, created_at, updated_at, invalidated_at,
                anchors_json, superseded_by_id
         FROM memories WHERE 1=1",
    );
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(s) = scope.map(str::trim).filter(|s| !s.is_empty()) {
        params_vec.push(rusqlite::types::Value::Text(normalize_scope(s)));
        sql.push_str(&format!(" AND scope = ?{}", params_vec.len()));
    }
    if let Some(p) = project {
        let trimmed = p.trim();
        if trimmed == crate::text::ORCA_BOTS_GROUP_FILTER {
            sql.push_str(" AND project LIKE 'orca/%'");
        } else {
            params_vec.push(rusqlite::types::Value::Text(trimmed.to_string()));
            sql.push_str(&format!(" AND project = ?{}", params_vec.len()));
        }
    }
    if let Some(t) = tier.map(str::trim).filter(|s| !s.is_empty()) {
        params_vec.push(rusqlite::types::Value::Text(normalize_tier(t)));
        sql.push_str(&format!(" AND tier = ?{}", params_vec.len()));
    }
    if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty()) {
        params_vec.push(rusqlite::types::Value::Text(normalize_status(st)));
        sql.push_str(&format!(" AND status = ?{}", params_vec.len()));
    }
    sql.push_str(" ORDER BY auto_load DESC, updated_at DESC");

    let mut stmt = db.conn().prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params_vec), map_memory_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn read_l0(db: &MemoryDb, project: &str) -> Result<Option<MemoryRecord>> {
    list_memories(db, Some("project"), Some(project), Some("l0"), Some("active"))
        .map(|mut v| v.drain(..).next())
}

pub fn write_l0(db: &MemoryDb, project: &str, body: &str, source_agent: Option<&str>) -> Result<MemoryRecord> {
    let existing = read_l0(db, project)?;
    let input = MemoryInput {
        id: existing.map(|m| m.id),
        scope: "project".to_string(),
        project: project.to_string(),
        tier: "l0".to_string(),
        kind: "brief".to_string(),
        title: format!("{project} Project Brief"),
        summary: truncate_chars(body.trim(), 160),
        body: body.to_string(),
        status: Some("active".to_string()),
        auto_load: true,
        source_session_id: None,
        source_event_id: None,
        source_agent: source_agent.map(str::to_string),
        anchors: Vec::new(),
        superseded_by_id: None,
    };
    upsert_memory(db, &input)
}

/// Aggregate project context within a hard token budget: project L0 brief (capped at
/// 45% of budget, min 120 tok), active handoff (capped at 35% of budget), global preferences
/// that fit remaining budget, and hot (`auto_load == true`) L1 cards filling remaining budget.
/// Cold (`auto_load == false`) and budget-exceeded L1 cards are excluded and reported separately
/// in `cold_cards_count`, `budget_truncated_cards`, `cold_card_titles`, and `truncated_cards`.
pub fn get_project_context(
    db: &MemoryDb,
    project: &str,
    budget_tokens: usize,
) -> Result<ProjectContext> {
    get_project_context_with_options(db, project, budget_tokens, false)
}

/// Variant of [`get_project_context`] allowing callers to opt into loading cold (`auto_load == false`)
/// L1 cards after hot cards within `budget_tokens`.
pub fn get_project_context_with_options(
    db: &MemoryDb,
    project: &str,
    budget_tokens: usize,
    include_cold: bool,
) -> Result<ProjectContext> {
    get_project_context_for_cwd(db, project, budget_tokens, include_cold, None)
}

/// Variant of [`get_project_context_with_options`] that performs stateless read-time
/// code-anchor gating against `cwd` (when inside a Git repo/worktree) without mutating DB state.
pub fn get_project_context_for_cwd(
    db: &MemoryDb,
    project: &str,
    budget_tokens: usize,
    include_cold: bool,
    cwd: Option<&Path>,
) -> Result<ProjectContext> {
    let budget = budget_tokens.max(200);
    let repo_root = cwd.and_then(find_git_worktree_root);
    let global_preferences = list_memories(db, Some("global"), None, None, Some("active"))?;
    let mut l0_summary = read_l0(db, project)?;
    let mut active_handoff: Option<HandoffRecord> = db
        .conn()
        .query_row(
            "SELECT id, project, title, mode, target_agent, source_session_ids_json,
                    selected_memory_ids_json, content_md, resume_command, backup_path,
                    is_active_next, created_at
             FROM handoffs
             WHERE project = ?1 AND is_active_next = 1
             ORDER BY created_at DESC LIMIT 1",
            params![project],
            crate::transfer::map_handoff_row,
        )
        .optional()?;

    let mut total_tokens = 0usize;

    // 1. L0 brief: truncate body (then summary/title if needed) if exceeding 45% of budget (min 120 tok).
    if let Some(ref mut l0) = l0_summary {
        let l0_cap = ((budget * 45) / 100).max(120).min(budget);
        let current_tok = estimate_tokens(&format!("{}\n{}\n{}", l0.title, l0.summary, l0.body))
            .max(l0.token_estimate.max(0) as usize);
        if current_tok > l0_cap {
            let fits_with = |title: &str, summary: &str, body: &str| {
                estimate_tokens(&format!("{title}\n{summary}\n{body}")) <= l0_cap
            };
            if fits_with(&l0.title, &l0.summary, "") {
                l0.body = truncate_with_predicate(&l0.body, |cand| {
                    fits_with(&l0.title, &l0.summary, cand)
                });
            } else {
                l0.body.clear();
                if fits_with(&l0.title, "", "") {
                    l0.summary = truncate_with_predicate(&l0.summary, |cand| {
                        fits_with(&l0.title, cand, "")
                    });
                } else {
                    l0.summary.clear();
                    l0.title = truncate_with_predicate(&l0.title, |cand| fits_with(cand, "", ""));
                }
            }
            let updated_tok =
                estimate_tokens(&format!("{}\n{}\n{}", l0.title, l0.summary, l0.body));
            l0.token_estimate = updated_tok as i64;
            total_tokens += updated_tok;
        } else {
            total_tokens += current_tok;
        }
    }

    // 2. Active handoff: truncate content_md if exceeding 35% of budget or remaining budget.
    if let Some(ref mut ho) = active_handoff {
        let remaining = budget.saturating_sub(total_tokens);
        let ho_cap = ((budget * 35) / 100).min(remaining);
        if ho_cap == 0 {
            active_handoff = None;
        } else {
            if estimate_tokens(&ho.content_md) > ho_cap {
                ho.content_md = truncate_with_predicate(&ho.content_md, |cand| {
                    estimate_tokens(cand) <= ho_cap
                });
            }
            total_tokens += estimate_tokens(&ho.content_md);
        }
    }

    // 3. Global preferences: only include items that fit remaining budget (never exceed budget).
    let mut kept_globals = Vec::new();
    for g in global_preferences {
        let tok = g.token_estimate.max(1) as usize;
        if total_tokens + tok <= budget {
            total_tokens += tok;
            kept_globals.push(g);
        }
    }

    // 4. Hot L1 cards first (`auto_load == true`); cold cards stay out unless `include_cold == true`.
    let all_l1 = list_memories(db, Some("project"), Some(project), Some("l1"), Some("active"))?;
    let mut l1_cards = Vec::new();
    let mut cold_cards_count = 0usize;
    let mut budget_truncated_cards = 0usize;
    let mut cold_card_titles = Vec::new();
    let mut eval_cache = AnchorEvalCache::default();
    for card in all_l1 {
        if repo_root.is_some()
            && evaluate_anchors_cached(repo_root.as_deref(), &card.anchors, &mut eval_cache)
                == AnchorVerdict::Suppressed
        {
            continue;
        }
        if !card.auto_load && !include_cold {
            cold_cards_count += 1;
            if cold_card_titles.len() < 30 {
                cold_card_titles.push(crate::models::ColdCardIndexItem {
                    id: card.id,
                    kind: card.kind,
                    title: card.title,
                    token_estimate: card.token_estimate,
                    anchors: card.anchors,
                });
            }
            continue;
        }
        let tok = card.token_estimate.max(1) as usize;
        if total_tokens + tok <= budget {
            total_tokens += tok;
            l1_cards.push(card);
        } else {
            budget_truncated_cards += 1;
        }
    }
    let truncated_cards = cold_cards_count + budget_truncated_cards;
    let hint = if cold_cards_count > 0 {
        Some(format!(
            "{cold_cards_count} active L1 card(s) have auto_load=false and were omitted from opening context. Use `memory_l1_read` / `mrecall memory l1-read` / `mrecall context --include-cold`, or pass `--auto-load` when writing essential cards."
        ))
    } else {
        None
    };

    let (pending_count, conflict_count): (i64, i64) = db.conn().query_row(
        "SELECT
            COUNT(CASE WHEN status = 'pending' THEN 1 END),
            COUNT(CASE WHEN status = 'conflict' THEN 1 END)
         FROM memories WHERE scope = 'project' AND project = ?1",
        params![project],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;

    Ok(ProjectContext {
        project: project.to_string(),
        global_preferences: kept_globals,
        l0_summary,
        active_handoff,
        l1_cards,
        pending_count: pending_count as usize,
        conflict_count: conflict_count as usize,
        budget_tokens: budget,
        total_tokens,
        truncated_cards,
        cold_cards_count,
        budget_truncated_cards,
        cold_card_titles,
        hint,
    })
}

/// Search active curated L0/L1 memory cards across title, summary, and body (weighted
/// CJK-bigram + English token scoring with exact-phrase boost).
pub fn search_memories(
    db: &MemoryDb,
    query: &str,
    project: Option<&str>,
    scope: Option<&str>,
    tier: Option<&str>,
    limit: usize,
) -> Result<Vec<MemoryRecord>> {
    let q_trimmed = query.trim();
    if q_trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let q_lower = q_trimmed.to_ascii_lowercase();
    let mut query_tokens: HashSet<String> = HashSet::new();
    for tok in q_trimmed.split_whitespace() {
        let low = tok.to_lowercase();
        if !low.is_empty() {
            query_tokens.insert(low);
        }
    }
    for tok in tokenize_for_fts(q_trimmed).split_whitespace() {
        let low = tok.to_lowercase();
        if !low.is_empty() {
            query_tokens.insert(low);
        }
    }

    let cards = list_memories(db, scope, project, tier, Some("active"))?;
    let mut scored: Vec<(i32, MemoryRecord)> = Vec::new();
    for card in cards {
        let title_low = card.title.to_lowercase();
        let summary_low = card.summary.to_lowercase();
        let body_low = card.body.to_lowercase();

        let mut score = 0i32;
        if title_low.contains(&q_lower) {
            score += 10;
        }
        if summary_low.contains(&q_lower) {
            score += 6;
        }
        if body_low.contains(&q_lower) {
            score += 4;
        }
        for tok in &query_tokens {
            if title_low.contains(tok) {
                score += 4;
            }
            if summary_low.contains(tok) {
                score += 2;
            }
            if body_low.contains(tok) {
                score += 1;
            }
        }
        if score > 0 {
            scored.push((score, card));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.updated_at.cmp(&a.1.updated_at)));
    scored.truncate(limit.clamp(1, 200));
    Ok(scored.into_iter().map(|(_, c)| c).collect())
}

/// Find active memory cards with overlapping titles in the same `(scope, project, tier)`.
pub fn find_similar_memories(
    db: &MemoryDb,
    scope: &str,
    project: &str,
    tier: &str,
    title: &str,
    exclude_id: Option<&str>,
    limit: usize,
) -> Result<Vec<crate::models::SimilarMemoryHint>> {
    let norm_scope = normalize_scope(scope);
    let norm_tier = normalize_tier(tier);
    let proj_opt = if norm_scope == "global" {
        Some("")
    } else {
        Some(project.trim())
    };
    let existing = list_memories(
        db,
        Some(&norm_scope),
        proj_opt,
        Some(&norm_tier),
        Some("active"),
    )?;
    let mut hints = Vec::new();
    for card in existing {
        if exclude_id.is_some_and(|ex| ex == card.id) {
            continue;
        }
        let score = title_overlap_score(title, &card.title);
        if score >= 0.45 {
            hints.push(crate::models::SimilarMemoryHint {
                id: card.id,
                kind: card.kind,
                title: card.title,
                score,
            });
        }
    }
    hints.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hints.truncate(limit.clamp(1, 20));
    Ok(hints)
}

/// Archive active L1 memory cards that match [`crate::distill::is_candidate_noise`].
/// Never touches L0 briefs. When `dry_run == true`, only returns matched cards.
pub fn prune_noise_memories(
    db: &MemoryDb,
    project: Option<&str>,
    dry_run: bool,
) -> Result<Vec<MemoryRecord>> {
    let cards = list_memories(db, Some("project"), project, Some("l1"), Some("active"))?;
    let matched: Vec<MemoryRecord> = cards
        .into_iter()
        .filter(|c| {
            crate::distill::is_candidate_noise(&c.title)
                || crate::distill::is_candidate_noise(&c.body)
        })
        .collect();
    if !dry_run && !matched.is_empty() {
        let (now, _) = now_iso_and_epoch();
        for card in &matched {
            db.conn().execute(
                "UPDATE memories SET status = 'archived', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![card.id, now],
            )?;
        }
        db.touch_live_signal(matched.len() as i64);
    }
    Ok(matched)
}

fn truncate_with_predicate(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if text.is_empty() || fits(text) {
        return text.to_string();
    }
    let total_chars = text.chars().count();
    let mut lo = 0usize;
    let mut hi = total_chars;
    let mut best = String::new();
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = truncate_chars(text, mid);
        if fits(&candidate) {
            best = candidate;
            if mid == total_chars {
                break;
            }
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    best
}

pub(crate) fn title_overlap_score(a: &str, b: &str) -> f64 {
    let ta: HashSet<String> = tokenize_for_fts(a)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let tb: HashSet<String> = tokenize_for_fts(b)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Bulk-promote or archive legacy `pending`/`conflict` memories without manual per-card review.
/// When `activate == true`, promotes each card to `active` and marks any linked `conflict_with_id`
/// target as `stale`. When `false`, sets status to `archived`.
pub fn bulk_resolve_legacy_pending(
    db: &MemoryDb,
    project: Option<&str>,
    activate: bool,
) -> Result<usize> {
    let (now, _) = now_iso_and_epoch();
    let mut targets = list_memories(db, None, project, None, Some("pending"))?;
    targets.extend(list_memories(db, None, project, None, Some("conflict"))?);
    let mut count = 0usize;
    for card in targets {
        if activate {
            if let Some(ref old_id) = card.conflict_with_id {
                let _ = db.conn().execute(
                    "UPDATE memories SET status = 'stale', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                    params![old_id, now],
                );
            }
            db.conn().execute(
                "UPDATE memories SET status = 'active', conflict_with_id = NULL, invalidated_at = NULL, updated_at = ?2 WHERE id = ?1",
                params![card.id, now],
            )?;
        } else {
            db.conn().execute(
                "UPDATE memories SET status = 'archived', conflict_with_id = NULL, invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![card.id, now],
            )?;
        }
        count += 1;
    }
    if count > 0 {
        db.touch_live_signal(count as i64);
    }
    Ok(count)
}

fn normalize_scope(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "global" => "global".to_string(),
        _ => "project".to_string(),
    }
}

fn normalize_tier(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "l0" => "l0".to_string(),
        _ => "l1".to_string(),
    }
}

fn normalize_status(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "active" | "pending" | "conflict" | "stale" | "archived" => s.trim().to_ascii_lowercase(),
        _ => "pending".to_string(),
    }
}

fn serialize_anchors(anchors: &[MemoryAnchor]) -> String {
    if anchors.is_empty() {
        "[]".to_string()
    } else {
        serde_json::to_string(anchors).unwrap_or_else(|_| "[]".to_string())
    }
}

fn parse_anchors_json(raw: Option<String>) -> Vec<MemoryAnchor> {
    let Some(s) = raw else {
        return Vec::new();
    };
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        return Vec::new();
    }
    serde_json::from_str(trimmed).unwrap_or_default()
}

fn map_memory_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryRecord> {
    Ok(MemoryRecord {
        id: row.get(0)?,
        scope: row.get(1)?,
        project: row.get(2)?,
        tier: row.get(3)?,
        kind: row.get(4)?,
        title: row.get(5)?,
        summary: row.get(6)?,
        body: row.get(7)?,
        status: row.get(8)?,
        conflict_with_id: row.get(9)?,
        auto_load: row.get::<_, i64>(10)? != 0,
        source_session_id: row.get(11)?,
        source_event_id: row.get(12)?,
        source_agent: row.get(13)?,
        token_estimate: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        invalidated_at: row.get(17)?,
        anchors: parse_anchors_json(row.get::<_, Option<String>>(18)?),
        superseded_by_id: row.get(19)?,
    })
}
