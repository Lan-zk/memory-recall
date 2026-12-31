//! Autonomous incremental AI organize engine: watermark tracking, run audit log,
//! project delta evaluation, daily budget enforcement, cross-process file locking,
//! quota/auth circuit breaker, exponential failure backoff, and L0 brief rollback.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::SystemTime;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::ai_provider::{invoke_builtin_llm, AiConfig, AiConfigItem, BuiltinLlmResponse};
use crate::config::{
    AppConfig, AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeScope, MemoryHome, OrganizeEngine,
};
use crate::db::MemoryDb;
use crate::distill::{is_candidate_noise, is_xml_noise};
use crate::error::{MemoryError, Result};
use crate::memory_mgr::{invalidate_memory, read_l0, write_l0};
use crate::organizer::{
    detect_cli_agents, run_agent_organize_inner, run_builtin_organize_inner, spawn_cli_runner,
    CliAgentInfo, CliCommandSpec, CliRunnerOutput, OrganizeFailure, OrganizeProgress,
    OrganizeRequest, OrganizeResult, OrganizeWriteMode,
};
use crate::text::{estimate_tokens, is_noise_project_path, now_iso_and_epoch};

const LOCK_FILE_NAME: &str = "organize.lock";
const STALE_LOCK_SECS: u64 = 600;
const AUTO_AGENT_PRIORITY: &[&str] = &["claude", "codex", "opencode", "dsh"];
const BACKOFF_FIRST_SECS: i64 = 3_600;
const BACKOFF_SECOND_SECS: i64 = 21_600;
const BACKOFF_MAX_SECS: i64 = 86_400;

/// Per-project incremental organize watermark and failure-backoff state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrganizeWatermarkRecord {
    pub project: String,
    pub last_event_id: i64,
    pub last_event_epoch: i64,
    pub last_native_mtime: i64,
    pub last_run_at: String,
    pub last_run_epoch: i64,
    pub last_status: String,
    pub consecutive_failures: i64,
    pub next_retry_epoch: i64,
}

/// Persisted audit record for a single manual or autonomous organize run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrganizeRunRecord {
    pub id: String,
    pub project: String,
    pub trigger: String,
    pub agent_id: String,
    pub model: String,
    pub effort: String,
    pub events_consumed: i64,
    pub native_memories_consumed: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cards_applied: i64,
    pub cards_conflicted: i64,
    pub obsolete_marked: i64,
    pub brief_updated: bool,
    pub previous_brief: Option<String>,
    pub applied_brief: Option<String>,
    pub status: String,
    pub error_message: String,
    pub created_at: String,
    pub created_epoch: i64,
    #[serde(default)]
    pub l1_snapshot_json: String,
}

fn default_anchors_json() -> String {
    "[]".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct L1RowSnapshot {
    pub id: String,
    pub status: String,
    pub auto_load: bool,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub updated_at: String,
    pub invalidated_at: Option<String>,
    #[serde(default = "default_anchors_json")]
    pub anchors_json: String,
    #[serde(default)]
    pub superseded_by_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct OrganizeL1Snapshot {
    pub before: Vec<L1RowSnapshot>,
    pub created_ids: Vec<String>,
}

pub(crate) fn count_project_brief_updates(db: &MemoryDb, project: &str) -> Result<i64> {
    let count: i64 = db.conn().query_row(
        "SELECT COUNT(*) FROM organize_runs WHERE project = ?1 AND brief_updated = 1",
        params![project.trim()],
        |row| row.get(0),
    )?;
    Ok(count)
}

pub(crate) fn last_successful_run_had_obsolete(db: &MemoryDb, project: &str) -> Result<bool> {
    let obsolete_marked: Option<i64> = db
        .conn()
        .query_row(
            "SELECT obsolete_marked
             FROM organize_runs
             WHERE project = ?1 AND status IN ('ok', 'noop')
             ORDER BY created_epoch DESC, rowid DESC
             LIMIT 1",
            params![project.trim()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(obsolete_marked.unwrap_or(0) > 0)
}

pub(crate) fn capture_project_l1_snapshot(
    db: &MemoryDb,
    project: &str,
) -> Result<OrganizeL1Snapshot> {
    let mut stmt = db.conn().prepare(
        "SELECT id, status, auto_load, title, summary, body, updated_at, invalidated_at,
                anchors_json, superseded_by_id
         FROM memories
         WHERE scope = 'project'
           AND project = ?1
           AND tier = 'l1'
           AND status IN ('active', 'stale', 'pending', 'conflict')
         ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project.trim()], |row| {
        Ok(L1RowSnapshot {
            id: row.get(0)?,
            status: row.get(1)?,
            auto_load: row.get::<_, i64>(2)? != 0,
            title: row.get(3)?,
            summary: row.get(4)?,
            body: row.get(5)?,
            updated_at: row.get(6)?,
            invalidated_at: row.get(7)?,
            anchors_json: row.get::<_, Option<String>>(8)?.unwrap_or_else(default_anchors_json),
            superseded_by_id: row.get(9)?,
        })
    })?;
    let mut before = Vec::new();
    for r in rows {
        before.push(r?);
    }
    Ok(OrganizeL1Snapshot {
        before,
        created_ids: Vec::new(),
    })
}

/// Delta metrics and eligibility verdict for one project during auto-organize evaluation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectDeltaCandidate {
    pub project: String,
    pub project_path: String,
    pub new_events: usize,
    pub new_sessions: usize,
    pub new_native_memories: usize,
    pub latest_event_epoch: i64,
    pub max_event_id: i64,
    pub max_native_mtime: i64,
    pub idle_secs: i64,
    pub cooldown_remaining_secs: i64,
    pub eligible: bool,
    pub skip_reason: Option<String>,
}

/// Daily autonomous organize consumption versus configured caps.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyOrganizeUsage {
    pub runs_today: usize,
    pub input_tokens_today: usize,
    pub runs_limit: usize,
    pub tokens_limit: usize,
}

/// Result returned by a single autonomous organize scheduler tick.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoOrganizeTickReport {
    pub mode: AutoOrganizeMode,
    pub skipped_reason: Option<String>,
    pub usage: DailyOrganizeUsage,
    pub candidates: Vec<ProjectDeltaCandidate>,
    pub executed_run: Option<OrganizeRunRecord>,
    pub quota_paused: Option<String>,
}

/// RAII guard for the cross-process `<MEMORY_RECALL_HOME>/organize.lock` file.
pub struct OrganizeLockGuard {
    path: PathBuf,
}

impl Drop for OrganizeLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Fetch the incremental organize watermark for `project`, if any.
pub fn get_organize_watermark(
    db: &MemoryDb,
    project: &str,
) -> Result<Option<OrganizeWatermarkRecord>> {
    db.conn()
        .query_row(
            "SELECT project, last_event_id, last_event_epoch, last_native_mtime,
                    last_run_at, last_run_epoch, last_status, consecutive_failures,
                    next_retry_epoch
             FROM organize_watermarks WHERE project = ?1",
            params![project.trim()],
            |row| {
                Ok(OrganizeWatermarkRecord {
                    project: row.get(0)?,
                    last_event_id: row.get(1)?,
                    last_event_epoch: row.get(2)?,
                    last_native_mtime: row.get(3)?,
                    last_run_at: row.get(4)?,
                    last_run_epoch: row.get(5)?,
                    last_status: row.get(6)?,
                    consecutive_failures: row.get(7)?,
                    next_retry_epoch: row.get(8)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
}

pub(crate) fn upsert_organize_watermark(db: &MemoryDb, wm: &OrganizeWatermarkRecord) -> Result<()> {
    db.conn().execute(
        "INSERT INTO organize_watermarks (
            project, last_event_id, last_event_epoch, last_native_mtime,
            last_run_at, last_run_epoch, last_status, consecutive_failures, next_retry_epoch
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        ON CONFLICT(project) DO UPDATE SET
            last_event_id = excluded.last_event_id,
            last_event_epoch = excluded.last_event_epoch,
            last_native_mtime = excluded.last_native_mtime,
            last_run_at = excluded.last_run_at,
            last_run_epoch = excluded.last_run_epoch,
            last_status = excluded.last_status,
            consecutive_failures = excluded.consecutive_failures,
            next_retry_epoch = excluded.next_retry_epoch",
        params![
            wm.project,
            wm.last_event_id,
            wm.last_event_epoch,
            wm.last_native_mtime,
            wm.last_run_at,
            wm.last_run_epoch,
            wm.last_status,
            wm.consecutive_failures,
            wm.next_retry_epoch,
        ],
    )?;
    Ok(())
}

pub(crate) fn insert_organize_run(db: &MemoryDb, run: &OrganizeRunRecord) -> Result<()> {
    db.conn().execute(
        "INSERT INTO organize_runs (
            id, project, trigger, agent_id, model, effort,
            events_consumed, native_memories_consumed, input_tokens, output_tokens,
            cards_applied, cards_conflicted, obsolete_marked, brief_updated,
            previous_brief, applied_brief, status, error_message, created_at, created_epoch,
            l1_snapshot_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
        params![
            run.id,
            run.project,
            run.trigger,
            run.agent_id,
            run.model,
            run.effort,
            run.events_consumed,
            run.native_memories_consumed,
            run.input_tokens,
            run.output_tokens,
            run.cards_applied,
            run.cards_conflicted,
            run.obsolete_marked,
            if run.brief_updated { 1 } else { 0 },
            run.previous_brief,
            run.applied_brief,
            run.status,
            run.error_message,
            run.created_at,
            run.created_epoch,
            run.l1_snapshot_json,
        ],
    )?;
    Ok(())
}

/// List recent organize audit records, optionally filtered by project.
pub fn list_organize_runs(
    db: &MemoryDb,
    project: Option<&str>,
    limit: usize,
) -> Result<Vec<OrganizeRunRecord>> {
    let lim = limit.clamp(1, 500) as i64;
    let project_clean = project.map(str::trim).filter(|s| !s.is_empty());

    let mut out = Vec::new();
    if let Some(proj) = project_clean {
        let mut stmt = db.conn().prepare(
            "SELECT id, project, trigger, agent_id, model, effort,
                    events_consumed, native_memories_consumed, input_tokens, output_tokens,
                    cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                    previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                    l1_snapshot_json
             FROM organize_runs
             WHERE project = ?1
             ORDER BY created_epoch DESC, rowid DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![proj, lim], map_organize_run_row)?;
        for r in rows {
            out.push(r?);
        }
    } else {
        let mut stmt = db.conn().prepare(
            "SELECT id, project, trigger, agent_id, model, effort,
                    events_consumed, native_memories_consumed, input_tokens, output_tokens,
                    cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                    previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                    l1_snapshot_json
             FROM organize_runs
             ORDER BY created_epoch DESC, rowid DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![lim], map_organize_run_row)?;
        for r in rows {
            out.push(r?);
        }
    }
    Ok(out)
}

/// Compute today's UTC autonomous organize usage (`ok` and `noop` auto runs) against configured limits.
pub fn get_daily_organize_usage(
    db: &MemoryDb,
    cfg: &AutoOrganizeConfig,
    now_epoch: i64,
) -> Result<DailyOrganizeUsage> {
    let day_start = now_epoch - now_epoch.rem_euclid(86_400);
    let (runs_today, tokens_today): (i64, i64) = db.conn().query_row(
        "SELECT COUNT(*), COALESCE(SUM(input_tokens), 0)
         FROM organize_runs
         WHERE created_epoch >= ?1
           AND trigger = 'auto'
           AND status IN ('ok', 'noop')",
        params![day_start],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(DailyOrganizeUsage {
        runs_today: runs_today.max(0) as usize,
        input_tokens_today: tokens_today.max(0) as usize,
        runs_limit: cfg.max_runs_per_day,
        tokens_limit: cfg.max_daily_input_tokens,
    })
}

/// Evaluate all non-hidden, non-noise projects for incremental auto-organize eligibility,
/// sorted by most recent activity descending.
pub fn evaluate_auto_organize_candidates(
    db: &MemoryDb,
    config: &AppConfig,
    now_epoch: i64,
) -> Result<Vec<ProjectDeltaCandidate>> {
    let cfg = &config.auto_organize;
    let hidden: HashSet<String> = config
        .hidden_projects
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let pinned: HashSet<String> = config
        .pinned_projects
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let cooldown_secs = (cfg.cooldown_hours as i64).saturating_mul(3_600);
    let idle_threshold_secs = (cfg.idle_minutes as i64).saturating_mul(60);
    let recent_cutoff = if cfg.recent_active_days > 0 {
        Some(now_epoch.saturating_sub((cfg.recent_active_days as i64).saturating_mul(86_400)))
    } else {
        None
    };

    let projects = db.list_projects()?;
    let mut watermarks_map: HashMap<String, OrganizeWatermarkRecord> = HashMap::new();
    {
        let mut wstmt = db.conn().prepare_cached(
            "SELECT project, last_event_id, last_event_epoch, last_native_mtime,
                    last_run_at, last_run_epoch, last_status, consecutive_failures,
                    next_retry_epoch
             FROM organize_watermarks",
        )?;
        let wrows = wstmt.query_map([], |row| {
            Ok(OrganizeWatermarkRecord {
                project: row.get(0)?,
                last_event_id: row.get(1)?,
                last_event_epoch: row.get(2)?,
                last_native_mtime: row.get(3)?,
                last_run_at: row.get(4)?,
                last_run_epoch: row.get(5)?,
                last_status: row.get(6)?,
                consecutive_failures: row.get(7)?,
                next_retry_epoch: row.get(8)?,
            })
        })?;
        for wr in wrows {
            let wm = wr?;
            watermarks_map.insert(wm.project.clone(), wm);
        }
    }
    let mut candidates = Vec::new();

    for proj in projects {
        let name = proj.project.trim();
        if name.is_empty() {
            continue;
        }
        let name_lower = name.to_ascii_lowercase();
        if hidden.contains(&name_lower) {
            continue;
        }
        if !proj.project_path.trim().is_empty() && is_noise_project_path(&proj.project_path) {
            continue;
        }
        if cfg.scope == AutoOrganizeScope::PinnedOnly && !pinned.contains(&name_lower) {
            continue;
        }

        let watermark = watermarks_map.get(name);
        let last_event_id = watermark.map(|w| w.last_event_id).unwrap_or(0);
        let last_native_mtime = watermark.map(|w| w.last_native_mtime).unwrap_or(0);
        let last_run_epoch = watermark.map(|w| w.last_run_epoch).unwrap_or(0);
        let next_retry_epoch = watermark.map(|w| w.next_retry_epoch).unwrap_or(0);

        let (new_native_memories_i64, max_native_mtime, new_native_max_mtime): (i64, i64, i64) = db
            .conn()
            .query_row(
                "SELECT COUNT(*), COALESCE(MAX(file_mtime), ?2), COALESCE(MAX(file_mtime), 0)
                 FROM native_memories
                 WHERE scope = 'project'
                   AND project = ?1
                   AND dismissed = 0
                   AND file_mtime > ?2",
                params![name, last_native_mtime],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
        let new_native_memories = new_native_memories_i64.max(0) as usize;
        let est_latest_activity = proj.last_ts_epoch.max(if new_native_memories > 0 {
            new_native_max_mtime
        } else {
            0
        });

        // Fast-path skip gates before scanning potentially huge `events.content` rows.
        if next_retry_epoch > now_epoch {
            candidates.push(ProjectDeltaCandidate {
                project: name.to_string(),
                project_path: proj.project_path,
                new_events: 0,
                new_sessions: 0,
                new_native_memories,
                latest_event_epoch: proj.last_ts_epoch,
                max_event_id: last_event_id,
                max_native_mtime,
                idle_secs: (now_epoch - est_latest_activity).max(0),
                cooldown_remaining_secs: if last_run_epoch > 0 {
                    (last_run_epoch + cooldown_secs - now_epoch).max(0)
                } else {
                    0
                },
                eligible: false,
                skip_reason: Some(format!(
                    "retry backoff ({}s remaining)",
                    next_retry_epoch - now_epoch
                )),
            });
            continue;
        }
        if watermark.is_none()
            && recent_cutoff.is_some_and(|cutoff| est_latest_activity < cutoff)
        {
            candidates.push(ProjectDeltaCandidate {
                project: name.to_string(),
                project_path: proj.project_path,
                new_events: 0,
                new_sessions: 0,
                new_native_memories,
                latest_event_epoch: proj.last_ts_epoch,
                max_event_id: last_event_id,
                max_native_mtime,
                idle_secs: (now_epoch - est_latest_activity).max(0),
                cooldown_remaining_secs: 0,
                eligible: false,
                skip_reason: Some(format!(
                    "inactive (> {}d, first-run guard)",
                    cfg.recent_active_days
                )),
            });
            continue;
        }

        let mut ev_stmt = db.conn().prepare_cached(
            "SELECT e.id, e.session_id, e.content, e.ts_epoch
             FROM events e
             LEFT JOIN sessions s ON s.session_id = e.session_id
             WHERE e.project = ?1
               AND e.id > ?2
               AND COALESCE(s.is_private, 0) = 0
               AND LOWER(e.role) != 'tool'
               AND TRIM(e.content) != ''
             ORDER BY e.id ASC",
        )?;
        let ev_rows = ev_stmt.query_map(params![name, last_event_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;

        let mut new_events = 0usize;
        let mut sessions_seen: HashSet<String> = HashSet::new();
        let mut latest_event_epoch = 0i64;
        let mut max_event_id = last_event_id;
        for row in ev_rows {
            let (ev_id, sid, content, ts_epoch) = row?;
            if ev_id > max_event_id {
                max_event_id = ev_id;
            }
            let trimmed = content.trim();
            if trimmed.is_empty() || is_xml_noise(trimmed) || is_candidate_noise(trimmed) {
                continue;
            }
            new_events += 1;
            sessions_seen.insert(sid);
            if ts_epoch > latest_event_epoch {
                latest_event_epoch = ts_epoch;
            }
        }
        let new_sessions = sessions_seen.len();

        let mut latest_activity_epoch = if new_events > 0 {
            latest_event_epoch
        } else {
            proj.last_ts_epoch
        };
        if new_native_memories > 0 && new_native_max_mtime > latest_activity_epoch {
            latest_activity_epoch = new_native_max_mtime;
        }
        if latest_event_epoch == 0 {
            latest_event_epoch = proj.last_ts_epoch;
        }

        let idle_secs = (now_epoch - latest_activity_epoch).max(0);
        let is_partial_backlog =
            watermark.is_some_and(|w| w.last_status == "partial") && new_events > 0;
        let cooldown_remaining_secs = if is_partial_backlog {
            0
        } else if last_run_epoch > 0 {
            (last_run_epoch + cooldown_secs - now_epoch).max(0)
        } else {
            0
        };

        let events_threshold_met = is_partial_backlog
            || (new_events >= cfg.min_new_events && new_sessions >= cfg.min_new_sessions);
        let native_threshold_met = new_native_memories >= cfg.min_new_native_memories;

        let skip_reason = if next_retry_epoch > now_epoch {
            Some(format!(
                "retry backoff ({}s remaining)",
                next_retry_epoch - now_epoch
            ))
        } else if watermark.is_none()
            && recent_cutoff.is_some_and(|cutoff| latest_activity_epoch < cutoff)
        {
            Some(format!(
                "inactive (> {}d, first-run guard)",
                cfg.recent_active_days
            ))
        } else if new_events == 0 && new_native_memories == 0 {
            Some("no new delta".to_string())
        } else if !events_threshold_met && !native_threshold_met {
            Some(format!(
                "below threshold (events={new_events}/{}, sessions={new_sessions}/{}, native={new_native_memories}/{})",
                cfg.min_new_events, cfg.min_new_sessions, cfg.min_new_native_memories
            ))
        } else if cooldown_remaining_secs > 0 {
            Some(format!("cooldown ({cooldown_remaining_secs}s remaining)"))
        } else if !is_partial_backlog && idle_secs < idle_threshold_secs {
            Some(format!(
                "active recently (idle {idle_secs}s < {idle_threshold_secs}s)"
            ))
        } else {
            None
        };

        candidates.push(ProjectDeltaCandidate {
            project: name.to_string(),
            project_path: proj.project_path,
            new_events,
            new_sessions,
            new_native_memories,
            latest_event_epoch,
            max_event_id,
            max_native_mtime,
            idle_secs,
            cooldown_remaining_secs,
            eligible: skip_reason.is_none(),
            skip_reason,
        });
    }

    candidates.sort_by(|a, b| {
        let a_act = a
            .latest_event_epoch
            .max(if a.new_native_memories > 0 {
                a.max_native_mtime
            } else {
                0
            });
        let b_act = b
            .latest_event_epoch
            .max(if b.new_native_memories > 0 {
                b.max_native_mtime
            } else {
                0
            });
        b_act.cmp(&a_act).then_with(|| a.project.cmp(&b.project))
    });

    Ok(candidates)
}

/// Atomically acquire `<home>/organize.lock` using `create_new(true)`.
/// Recovers stale locks older than 10 minutes; returns `Ok(None)` when held by an active run.
pub fn try_acquire_organize_lock(home: &MemoryHome) -> Result<Option<OrganizeLockGuard>> {
    home.ensure_dirs()?;
    let lock_path = home.root().join(LOCK_FILE_NAME);
    match create_lock_file(&lock_path) {
        Ok(guard) => Ok(Some(guard)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            if is_lock_stale(&lock_path) {
                let _ = fs::remove_file(&lock_path);
                match create_lock_file(&lock_path) {
                    Ok(guard) => Ok(Some(guard)),
                    Err(retry_err) if retry_err.kind() == ErrorKind::AlreadyExists => Ok(None),
                    Err(retry_err) => Err(retry_err.into()),
                }
            } else {
                Ok(None)
            }
        }
        Err(e) => Err(e.into()),
    }
}

fn create_lock_file(lock_path: &PathBuf) -> std::io::Result<OrganizeLockGuard> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(lock_path)?;
    let _ = writeln!(file, "{} {}", std::process::id(), now_iso_and_epoch().1);
    Ok(OrganizeLockGuard {
        path: lock_path.clone(),
    })
}

fn is_lock_stale(lock_path: &PathBuf) -> bool {
    let Ok(meta) = fs::metadata(lock_path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(age) = SystemTime::now().duration_since(modified) else {
        return false;
    };
    age.as_secs() > STALE_LOCK_SECS
}

/// Return true if an agent CLI error message indicates quota exhaustion, rate limiting,
/// billing failure, or missing/expired authentication.
pub fn is_quota_or_auth_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "quota",
        "rate limit",
        "rate_limit",
        "ratelimit",
        "too many requests",
        "unauthorized",
        "not logged in",
        "please login",
        "login required",
        "authentication",
        "invalid api key",
        "api key",
        "credit",
        "billing",
        "insufficient balance",
        "exceeded your current",
        "usage limit",
        "limit reached",
        "resource_exhausted",
        "permission_denied",
    ];
    if PATTERNS.iter().any(|p| lower.contains(p)) {
        return true;
    }
    contains_http_code(&lower, "429") || contains_http_code(&lower, "401")
}

fn contains_http_code(s: &str, code: &str) -> bool {
    let bytes = s.as_bytes();
    let needle = code.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = s[start..].find(code) {
        let idx = start + rel;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_digit();
        let right_idx = idx + needle.len();
        let right_ok = right_idx >= bytes.len() || !bytes[right_idx].is_ascii_digit();
        if left_ok && right_ok {
            return true;
        }
        start = idx + needle.len();
    }
    false
}

/// Run one autonomous incremental organize tick using an injectable CLI runner.
/// Executes at most one highest-priority eligible project per tick in `DirectApply` mode.
pub fn run_auto_organize_tick_with_runner<R, F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    agent: &CliAgentInfo,
    now_epoch: i64,
    cancel: Arc<AtomicBool>,
    runner: R,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    R: FnOnce(
        &CliCommandSpec,
        &Arc<AtomicBool>,
        &mut dyn FnMut(OrganizeProgress),
    ) -> Result<CliRunnerOutput>,
    F: FnMut(OrganizeProgress),
{
    let (usage, candidates, early_skip, early_quota_pause) =
        precheck_auto_tick(db, config, now_epoch)?;
    if let Some(reason) = early_skip {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some(reason),
            usage,
            candidates,
            executed_run: None,
            quota_paused: early_quota_pause,
        });
    }
    run_auto_organize_tick_with_runner_prechecked(
        db,
        home,
        config,
        agent,
        now_epoch,
        usage,
        candidates,
        cancel,
        runner,
        on_progress,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_auto_organize_tick_with_runner_prechecked<R, F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    agent: &CliAgentInfo,
    now_epoch: i64,
    usage: DailyOrganizeUsage,
    candidates: Vec<ProjectDeltaCandidate>,
    cancel: Arc<AtomicBool>,
    runner: R,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    R: FnOnce(
        &CliCommandSpec,
        &Arc<AtomicBool>,
        &mut dyn FnMut(OrganizeProgress),
    ) -> Result<CliRunnerOutput>,
    F: FnMut(OrganizeProgress),
{
    let Some(_lock) = try_acquire_organize_lock(home)? else {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some("organize lock busy".to_string()),
            usage,
            candidates,
            executed_run: None,
            quota_paused: None,
        });
    };

    let Some(target) = candidates.iter().find(|c| c.eligible).cloned() else {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some("no eligible projects".to_string()),
            usage,
            candidates,
            executed_run: None,
            quota_paused: None,
        });
    };

    let prev_wm = get_organize_watermark(db, &target.project)?;
    let since_event_id = prev_wm
        .as_ref()
        .map(|w| w.last_event_id)
        .filter(|&id| id > 0);
    let since_native_mtime = prev_wm
        .as_ref()
        .map(|w| w.last_native_mtime)
        .filter(|&m| m > 0);

    let first_run_days = config.auto_organize.recent_active_days.max(30);
    let req = OrganizeRequest {
        project_key: target.project.clone(),
        agent_id: agent.id.clone(),
        model: config.auto_organize.model.clone(),
        effort: config.auto_organize.effort.clone(),
        days: if since_event_id.is_some() {
            None
        } else {
            Some(first_run_days)
        },
        sources: Vec::new(),
        max_sessions: 30,
        token_cap: config.auto_organize.per_run_token_cap.max(1024),
        generate_brief: true,
        extract_memories: true,
        check_obsolete: true,
        write_mode: OrganizeWriteMode::DirectApply,
        include_native_memories: true,
        since_event_id,
        since_native_mtime,
    };

    let outcome = run_agent_organize_inner(
        db,
        &req,
        agent,
        "auto",
        now_epoch,
        cancel,
        runner,
        on_progress,
    )?;
    finalize_auto_organize_outcome(
        db,
        home,
        config,
        &target.project,
        prev_wm,
        usage,
        candidates,
        now_epoch,
        outcome,
    )
}

/// Run one autonomous incremental organize tick using the built-in pure-Rust HTTP LLM provider
/// with an injectable invoker (for deterministic tests without external network calls).
#[allow(clippy::too_many_arguments)]
pub fn run_auto_organize_tick_with_builtin_invoker<I, F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    ai_item: &AiConfigItem,
    now_epoch: i64,
    cancel: Arc<AtomicBool>,
    invoker: I,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    I: FnOnce(&AiConfig, &str, &str, Arc<AtomicBool>) -> Result<BuiltinLlmResponse>,
    F: FnMut(OrganizeProgress),
{
    let (usage, candidates, early_skip, early_quota_pause) =
        precheck_auto_tick(db, config, now_epoch)?;
    if let Some(reason) = early_skip {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some(reason),
            usage,
            candidates,
            executed_run: None,
            quota_paused: early_quota_pause,
        });
    }
    run_auto_organize_tick_with_builtin_prechecked(
        db,
        home,
        config,
        ai_item,
        now_epoch,
        usage,
        candidates,
        cancel,
        invoker,
        on_progress,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_auto_organize_tick_with_builtin_prechecked<I, F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    ai_item: &AiConfigItem,
    now_epoch: i64,
    usage: DailyOrganizeUsage,
    candidates: Vec<ProjectDeltaCandidate>,
    cancel: Arc<AtomicBool>,
    invoker: I,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    I: FnOnce(&AiConfig, &str, &str, Arc<AtomicBool>) -> Result<BuiltinLlmResponse>,
    F: FnMut(OrganizeProgress),
{
    let Some(_lock) = try_acquire_organize_lock(home)? else {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some("organize lock busy".to_string()),
            usage,
            candidates,
            executed_run: None,
            quota_paused: None,
        });
    };

    let Some(target) = candidates.iter().find(|c| c.eligible).cloned() else {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some("no eligible projects".to_string()),
            usage,
            candidates,
            executed_run: None,
            quota_paused: None,
        });
    };

    let prev_wm = get_organize_watermark(db, &target.project)?;
    let since_event_id = prev_wm
        .as_ref()
        .map(|w| w.last_event_id)
        .filter(|&id| id > 0);
    let since_native_mtime = prev_wm
        .as_ref()
        .map(|w| w.last_native_mtime)
        .filter(|&m| m > 0);

    let first_run_days = config.auto_organize.recent_active_days.max(30);
    let req = OrganizeRequest {
        project_key: target.project.clone(),
        agent_id: format!("builtin:{}", ai_item.config.provider.as_str()),
        model: Some(ai_item.config.model.clone()),
        effort: ai_item
            .config
            .reasoning_level
            .as_effort_str()
            .map(str::to_string),
        days: if since_event_id.is_some() {
            None
        } else {
            Some(first_run_days)
        },
        sources: Vec::new(),
        max_sessions: 30,
        token_cap: config.auto_organize.per_run_token_cap.max(1024),
        generate_brief: true,
        extract_memories: true,
        check_obsolete: true,
        write_mode: OrganizeWriteMode::DirectApply,
        include_native_memories: true,
        since_event_id,
        since_native_mtime,
    };

    let outcome = run_builtin_organize_inner(
        db,
        &req,
        ai_item,
        "auto",
        now_epoch,
        cancel,
        invoker,
        on_progress,
    )?;
    finalize_auto_organize_outcome(
        db,
        home,
        config,
        &target.project,
        prev_wm,
        usage,
        candidates,
        now_epoch,
        outcome,
    )
}

#[allow(clippy::too_many_arguments)]
fn finalize_auto_organize_outcome(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    project: &str,
    prev_wm: Option<OrganizeWatermarkRecord>,
    usage: DailyOrganizeUsage,
    candidates: Vec<ProjectDeltaCandidate>,
    now_epoch: i64,
    outcome: std::result::Result<(OrganizeResult, OrganizeRunRecord), OrganizeFailure>,
) -> Result<AutoOrganizeTickReport> {
    match outcome {
        Ok((_res, run_rec)) => {
            let updated_usage = get_daily_organize_usage(db, &config.auto_organize, now_epoch)?;
            Ok(AutoOrganizeTickReport {
                mode: config.auto_organize.mode,
                skipped_reason: None,
                usage: updated_usage,
                candidates,
                executed_run: Some(run_rec),
                quota_paused: None,
            })
        }
        Err(failure) => {
            let (now_iso, _) = now_iso_and_epoch();
            let base_wm = prev_wm.unwrap_or_else(|| OrganizeWatermarkRecord {
                project: project.to_string(),
                last_event_id: 0,
                last_event_epoch: 0,
                last_native_mtime: 0,
                last_run_at: String::new(),
                last_run_epoch: 0,
                last_status: String::new(),
                consecutive_failures: 0,
                next_retry_epoch: 0,
            });

            if failure.run.status == "cancelled" {
                return Ok(AutoOrganizeTickReport {
                    mode: config.auto_organize.mode,
                    skipped_reason: Some("cancelled".to_string()),
                    usage,
                    candidates,
                    executed_run: Some(failure.run),
                    quota_paused: None,
                });
            }

            let fails = base_wm.consecutive_failures + 1;
            if failure.run.status == "quota_paused" {
                let pause_msg = failure.run.error_message.clone();
                upsert_organize_watermark(
                    db,
                    &OrganizeWatermarkRecord {
                        last_run_at: now_iso,
                        last_run_epoch: now_epoch,
                        last_status: "quota_paused".to_string(),
                        consecutive_failures: fails,
                        next_retry_epoch: now_epoch + BACKOFF_MAX_SECS,
                        ..base_wm
                    },
                )?;
                let mut updated_cfg = config.clone();
                updated_cfg.auto_organize.paused_reason = Some(pause_msg.clone());
                let _ = home.save_config(&updated_cfg);
                return Ok(AutoOrganizeTickReport {
                    mode: config.auto_organize.mode,
                    skipped_reason: None,
                    usage,
                    candidates,
                    executed_run: Some(failure.run),
                    quota_paused: Some(pause_msg),
                });
            }

            let backoff_secs = match fails {
                1 => BACKOFF_FIRST_SECS,
                2 => BACKOFF_SECOND_SECS,
                _ => BACKOFF_MAX_SECS,
            };
            upsert_organize_watermark(
                db,
                &OrganizeWatermarkRecord {
                    last_run_at: now_iso,
                    last_run_epoch: now_epoch,
                    last_status: "failed".to_string(),
                    consecutive_failures: fails,
                    next_retry_epoch: now_epoch + backoff_secs,
                    ..base_wm
                },
            )?;
            Ok(AutoOrganizeTickReport {
                mode: config.auto_organize.mode,
                skipped_reason: None,
                usage,
                candidates,
                executed_run: Some(failure.run),
                quota_paused: None,
            })
        }
    }
}

/// Resolve the ready built-in AI profile for autonomous organize: checks
/// `auto_organize.ai_config_id` first via `resolve_ai_config` (verifying readiness)
/// before falling back to `ready_default_ai_config()`.
pub fn resolve_auto_organize_ai_config(
    config: &AppConfig,
) -> Option<&crate::ai_provider::AiConfigItem> {
    if let Some(item) = config
        .resolve_ai_config(config.auto_organize.ai_config_id.as_deref())
        .filter(|c| c.config.is_ready())
    {
        return Some(item);
    }
    config.ready_default_ai_config()
}

/// Honor `AppConfig.organize_engine` (`Auto` / `BuiltinApi` / `LocalCli`) and execute one
/// autonomous incremental organize tick.
///
/// In `Auto` mode, uses the ready built-in API profile (honoring `auto_organize.ai_config_id`)
/// when configured and falls back seamlessly to the local coding-agent CLI runner otherwise.
pub fn run_auto_organize_tick<F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    F: FnMut(OrganizeProgress),
{
    let (_, now_epoch) = now_iso_and_epoch();
    let (usage, candidates, early_skip, early_quota_pause) =
        precheck_auto_tick(db, config, now_epoch)?;
    if let Some(reason) = early_skip {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some(reason),
            usage,
            candidates,
            executed_run: None,
            quota_paused: early_quota_pause,
        });
    }

    match config.organize_engine {
        OrganizeEngine::BuiltinApi => {
            let item = if let Some(ready) = resolve_auto_organize_ai_config(config) {
                ready
            } else if let Some(incomplete) =
                config.resolve_ai_config(config.auto_organize.ai_config_id.as_deref())
            {
                return Ok(AutoOrganizeTickReport {
                    mode: config.auto_organize.mode,
                    skipped_reason: Some(format!(
                        "built-in AI profile `{}` is incomplete (missing endpoint, model, or API key)",
                        incomplete.name
                    )),
                    usage,
                    candidates,
                    executed_run: None,
                    quota_paused: None,
                });
            } else {
                return Ok(AutoOrganizeTickReport {
                    mode: config.auto_organize.mode,
                    skipped_reason: Some("no built-in AI model profile configured".to_string()),
                    usage,
                    candidates,
                    executed_run: None,
                    quota_paused: None,
                });
            };
            return run_auto_organize_tick_with_builtin_prechecked(
                db,
                home,
                config,
                item,
                now_epoch,
                usage,
                candidates,
                cancel,
                invoke_builtin_llm,
                on_progress,
            );
        }
        OrganizeEngine::Auto => {
            if let Some(item) = resolve_auto_organize_ai_config(config) {
                return run_auto_organize_tick_with_builtin_prechecked(
                    db,
                    home,
                    config,
                    item,
                    now_epoch,
                    usage,
                    candidates,
                    cancel,
                    invoke_builtin_llm,
                    on_progress,
                );
            }
            // No ready built-in API profile configured — fall back seamlessly to Local CLI.
        }
        OrganizeEngine::LocalCli => {}
    }

    let Some(agent) = resolve_auto_organize_agent(&config.auto_organize) else {
        let reason = match config.auto_organize.agent_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => format!("configured agent `{id}` is not available"),
            None => "no available CLI agent found".to_string(),
        };
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some(reason),
            usage,
            candidates,
            executed_run: None,
            quota_paused: None,
        });
    };

    let agent_label = agent.label.clone();
    run_auto_organize_tick_with_runner_prechecked(
        db,
        home,
        config,
        &agent,
        now_epoch,
        usage,
        candidates,
        cancel,
        move |spec, cancel_flag, progress_cb| {
            spawn_cli_runner(spec, &agent_label, cancel_flag, progress_cb)
        },
        on_progress,
    )
}

/// Clear retry backoff and consecutive failure counter for a single project so an
/// explicit user retry runs immediately.
pub fn clear_project_retry_backoff(db: &MemoryDb, project: &str) -> Result<()> {
    db.conn().execute(
        "UPDATE organize_watermarks SET next_retry_epoch = 0, consecutive_failures = 0 WHERE project = ?1",
        params![project.trim()],
    )?;
    Ok(())
}

/// Retry organizing a specific project using the built-in HTTP LLM invoker, bypassing
/// threshold / idle / cooldown / retry-backoff gates.
#[allow(clippy::too_many_arguments)]
pub fn retry_auto_organize_project_with_builtin_invoker<I, F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    project: &str,
    ai_item: &AiConfigItem,
    now_epoch: i64,
    cancel: Arc<AtomicBool>,
    invoker: I,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    I: FnOnce(&AiConfig, &str, &str, Arc<AtomicBool>) -> Result<BuiltinLlmResponse>,
    F: FnMut(OrganizeProgress),
{
    let project = project.trim();
    clear_project_retry_backoff(db, project)?;
    let usage = get_daily_organize_usage(db, &config.auto_organize, now_epoch)?;
    let Some(_lock) = try_acquire_organize_lock(home)? else {
        return Ok(AutoOrganizeTickReport {
            mode: config.auto_organize.mode,
            skipped_reason: Some("organize lock busy".to_string()),
            usage,
            candidates: Vec::new(),
            executed_run: None,
            quota_paused: None,
        });
    };

    let prev_wm = get_organize_watermark(db, project)?;
    let since_event_id = prev_wm
        .as_ref()
        .map(|w| w.last_event_id)
        .filter(|&id| id > 0);
    let since_native_mtime = prev_wm
        .as_ref()
        .map(|w| w.last_native_mtime)
        .filter(|&m| m > 0);
    let first_run_days = config.auto_organize.recent_active_days.max(30);

    let req = OrganizeRequest {
        project_key: project.to_string(),
        agent_id: format!("builtin:{}", ai_item.config.provider.as_str()),
        model: Some(ai_item.config.model.clone()),
        effort: ai_item
            .config
            .reasoning_level
            .as_effort_str()
            .map(str::to_string),
        days: if since_event_id.is_some() {
            None
        } else {
            Some(first_run_days)
        },
        sources: Vec::new(),
        max_sessions: 30,
        token_cap: config.auto_organize.per_run_token_cap.max(1024),
        generate_brief: true,
        extract_memories: true,
        check_obsolete: true,
        write_mode: OrganizeWriteMode::DirectApply,
        include_native_memories: true,
        since_event_id,
        since_native_mtime,
    };

    let outcome = run_builtin_organize_inner(
        db,
        &req,
        ai_item,
        "auto",
        now_epoch,
        cancel,
        invoker,
        on_progress,
    )?;
    finalize_auto_organize_outcome(
        db,
        home,
        config,
        project,
        prev_wm,
        usage,
        Vec::new(),
        now_epoch,
        outcome,
    )
}

/// Explicitly retry autonomous organize for `project`, bypassing threshold, cooldown, idle,
/// and retry-backoff checks, and honoring `AppConfig.organize_engine`.
pub fn retry_auto_organize_project<F>(
    db: &MemoryDb,
    home: &MemoryHome,
    config: &AppConfig,
    project: &str,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<AutoOrganizeTickReport>
where
    F: FnMut(OrganizeProgress),
{
    let project = project.trim();
    let (_, now_epoch) = now_iso_and_epoch();
    clear_project_retry_backoff(db, project)?;

    let mut effective_cfg = config.clone();
    if effective_cfg.auto_organize.paused_reason.is_some() {
        effective_cfg.auto_organize.paused_reason = None;
        let _ = home.save_config(&effective_cfg);
    }
    let usage = get_daily_organize_usage(db, &effective_cfg.auto_organize, now_epoch)?;

    match effective_cfg.organize_engine {
        OrganizeEngine::BuiltinApi => {
            let Some(item) = resolve_auto_organize_ai_config(&effective_cfg) else {
                return Ok(AutoOrganizeTickReport {
                    mode: effective_cfg.auto_organize.mode,
                    skipped_reason: Some("no ready built-in AI model profile configured".to_string()),
                    usage,
                    candidates: Vec::new(),
                    executed_run: None,
                    quota_paused: None,
                });
            };
            return retry_auto_organize_project_with_builtin_invoker(
                db,
                home,
                &effective_cfg,
                project,
                item,
                now_epoch,
                cancel,
                invoke_builtin_llm,
                on_progress,
            );
        }
        OrganizeEngine::Auto => {
            if let Some(item) = resolve_auto_organize_ai_config(&effective_cfg) {
                return retry_auto_organize_project_with_builtin_invoker(
                    db,
                    home,
                    &effective_cfg,
                    project,
                    item,
                    now_epoch,
                    cancel,
                    invoke_builtin_llm,
                    on_progress,
                );
            }
        }
        OrganizeEngine::LocalCli => {}
    }

    let Some(agent) = resolve_auto_organize_agent(&effective_cfg.auto_organize) else {
        let reason = match effective_cfg
            .auto_organize
            .agent_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(id) => format!("configured agent `{id}` is not available"),
            None => "no available CLI agent found".to_string(),
        };
        return Ok(AutoOrganizeTickReport {
            mode: effective_cfg.auto_organize.mode,
            skipped_reason: Some(reason),
            usage,
            candidates: Vec::new(),
            executed_run: None,
            quota_paused: None,
        });
    };

    let Some(_lock) = try_acquire_organize_lock(home)? else {
        return Ok(AutoOrganizeTickReport {
            mode: effective_cfg.auto_organize.mode,
            skipped_reason: Some("organize lock busy".to_string()),
            usage,
            candidates: Vec::new(),
            executed_run: None,
            quota_paused: None,
        });
    };
    let prev_wm = get_organize_watermark(db, project)?;
    let since_event_id = prev_wm
        .as_ref()
        .map(|w| w.last_event_id)
        .filter(|&id| id > 0);
    let since_native_mtime = prev_wm
        .as_ref()
        .map(|w| w.last_native_mtime)
        .filter(|&m| m > 0);
    let first_run_days = effective_cfg.auto_organize.recent_active_days.max(30);

    let req = OrganizeRequest {
        project_key: project.to_string(),
        agent_id: agent.id.clone(),
        model: effective_cfg.auto_organize.model.clone(),
        effort: effective_cfg.auto_organize.effort.clone(),
        days: if since_event_id.is_some() {
            None
        } else {
            Some(first_run_days)
        },
        sources: Vec::new(),
        max_sessions: 30,
        token_cap: effective_cfg.auto_organize.per_run_token_cap.max(1024),
        generate_brief: true,
        extract_memories: true,
        check_obsolete: true,
        write_mode: OrganizeWriteMode::DirectApply,
        include_native_memories: true,
        since_event_id,
        since_native_mtime,
    };
    let agent_label = agent.label.clone();
    let outcome = run_agent_organize_inner(
        db,
        &req,
        &agent,
        "auto",
        now_epoch,
        cancel,
        move |spec, cancel_flag, progress_cb| {
            spawn_cli_runner(spec, &agent_label, cancel_flag, progress_cb)
        },
        on_progress,
    )?;
    finalize_auto_organize_outcome(
        db,
        home,
        &effective_cfg,
        project,
        prev_wm,
        usage,
        Vec::new(),
        now_epoch,
        outcome,
    )
}

fn precheck_auto_tick(
    db: &MemoryDb,
    config: &AppConfig,
    now_epoch: i64,
) -> Result<(
    DailyOrganizeUsage,
    Vec<ProjectDeltaCandidate>,
    Option<String>,
    Option<String>,
)> {
    let usage = get_daily_organize_usage(db, &config.auto_organize, now_epoch)?;
    if config.privacy_paused {
        return Ok((
            usage,
            Vec::new(),
            Some("privacy_paused".to_string()),
            None,
        ));
    }
    if let Some(reason) = config
        .auto_organize
        .paused_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok((
            usage,
            Vec::new(),
            Some(format!("paused: {reason}")),
            Some(reason.to_string()),
        ));
    }
    if config.auto_organize.mode == AutoOrganizeMode::Off {
        return Ok((usage, Vec::new(), Some("mode is off".to_string()), None));
    }

    let candidates = evaluate_auto_organize_candidates(db, config, now_epoch)?;
    if config.auto_organize.mode == AutoOrganizeMode::Remind {
        return Ok((
            usage,
            candidates,
            Some("mode is remind (no auto execution)".to_string()),
            None,
        ));
    }
    if usage.runs_today >= usage.runs_limit {
        return Ok((
            usage,
            candidates,
            Some("daily run budget exhausted".to_string()),
            None,
        ));
    }
    if usage.input_tokens_today >= usage.tokens_limit {
        return Ok((
            usage,
            candidates,
            Some("daily input token budget exhausted".to_string()),
            None,
        ));
    }
    if !candidates.iter().any(|c| c.eligible) {
        return Ok((
            usage,
            candidates,
            Some("no eligible projects".to_string()),
            None,
        ));
    }
    Ok((usage, candidates, None, None))
}

fn resolve_auto_organize_agent(cfg: &AutoOrganizeConfig) -> Option<CliAgentInfo> {
    let agents = detect_cli_agents();
    if let Some(req_id) = cfg
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return agents
            .into_iter()
            .find(|a| a.available && a.id.eq_ignore_ascii_case(req_id));
    }
    for id in AUTO_AGENT_PRIORITY {
        if let Some(found) = agents
            .iter()
            .find(|a| a.available && a.id.eq_ignore_ascii_case(id))
        {
            return Some(found.clone());
        }
    }
    None
}

/// Roll back a project's L0 brief (and L1 card snapshot when recorded) to the state
/// captured immediately before `run_id` inside a single SQLite transaction.
/// If `previous_brief` was `None` or empty, invalidates the current active L0 brief.
pub fn rollback_organize_run_brief(db: &MemoryDb, run_id: &str) -> Result<Option<String>> {
    let run = db
        .conn()
        .query_row(
            "SELECT id, project, trigger, agent_id, model, effort,
                    events_consumed, native_memories_consumed, input_tokens, output_tokens,
                    cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                    previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                    l1_snapshot_json
             FROM organize_runs WHERE id = ?1",
            params![run_id.trim()],
            map_organize_run_row,
        )
        .optional()?
        .ok_or_else(|| MemoryError::NotFound(format!("organize run not found: {run_id}")))?;

    let snapshot = if run.l1_snapshot_json.trim().is_empty() {
        None
    } else {
        Some(
            serde_json::from_str::<OrganizeL1Snapshot>(&run.l1_snapshot_json).map_err(|e| {
                MemoryError::Other(format!(
                    "invalid l1_snapshot_json for organize run {}: {e}",
                    run.id
                ))
            })?,
        )
    };

    let tx = db.conn().unchecked_transaction()?;

    let restored_brief = match run
        .previous_brief
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(prev) => {
            let _ = write_l0(db, &run.project, prev, Some("rollback"))?;
            Some(prev.to_string())
        }
        None => {
            if let Some(current_l0) = read_l0(db, &run.project)? {
                let _ = invalidate_memory(db, &current_l0.id)?;
            }
            None
        }
    };

    if let Some(snap) = snapshot {
        for created_id in &snap.created_ids {
            db.conn().execute(
                "DELETE FROM memories
                 WHERE id = ?1 AND scope = 'project' AND project = ?2 AND tier = 'l1'",
                params![created_id, run.project],
            )?;
        }
        for row in &snap.before {
            let token_estimate =
                estimate_tokens(&format!("{}\n{}\n{}", row.title, row.summary, row.body)) as i64;
            db.conn().execute(
                "UPDATE memories
                 SET status = ?2,
                     auto_load = ?3,
                     title = ?4,
                     summary = ?5,
                     body = ?6,
                     token_estimate = ?7,
                     updated_at = ?8,
                     invalidated_at = ?9,
                     anchors_json = ?10,
                     superseded_by_id = ?11
                 WHERE id = ?1 AND scope = 'project' AND project = ?12 AND tier = 'l1'",
                params![
                    row.id,
                    row.status,
                    if row.auto_load { 1 } else { 0 },
                    row.title,
                    row.summary,
                    row.body,
                    token_estimate,
                    row.updated_at,
                    row.invalidated_at,
                    row.anchors_json,
                    row.superseded_by_id,
                    run.project,
                ],
            )?;
        }
    }

    tx.commit()?;
    Ok(restored_brief)
}

/// Roll back only the project's L0 brief to the version captured immediately before
/// `run_id`, leaving L1 memory cards and obsolete markers untouched.
/// If `previous_brief` was `None` or empty, invalidates the current active L0 brief.
pub fn rollback_organize_run_l0_only(db: &MemoryDb, run_id: &str) -> Result<Option<String>> {
    let (project, previous_brief, brief_updated): (String, Option<String>, bool) = db
        .conn()
        .query_row(
            "SELECT project, previous_brief, brief_updated FROM organize_runs WHERE id = ?1",
            params![run_id.trim()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? != 0)),
        )
        .optional()?
        .ok_or_else(|| MemoryError::NotFound(format!("organize run not found: {run_id}")))?;
    if !brief_updated {
        return Err(MemoryError::Other(format!(
            "organize run {run_id} did not update the project brief"
        )));
    }

    let tx = db.conn().unchecked_transaction()?;
    let restored_brief = match previous_brief
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(prev) => {
            let _ = write_l0(db, &project, prev, Some("rollback"))?;
            Some(prev.to_string())
        }
        None => {
            if let Some(current_l0) = read_l0(db, &project)? {
                let _ = invalidate_memory(db, &current_l0.id)?;
            }
            None
        }
    };
    tx.commit()?;
    Ok(restored_brief)
}

fn map_organize_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OrganizeRunRecord> {
    Ok(OrganizeRunRecord {
        id: row.get(0)?,
        project: row.get(1)?,
        trigger: row.get(2)?,
        agent_id: row.get(3)?,
        model: row.get(4)?,
        effort: row.get(5)?,
        events_consumed: row.get(6)?,
        native_memories_consumed: row.get(7)?,
        input_tokens: row.get(8)?,
        output_tokens: row.get(9)?,
        cards_applied: row.get(10)?,
        cards_conflicted: row.get(11)?,
        obsolete_marked: row.get(12)?,
        brief_updated: row.get::<_, i64>(13)? != 0,
        previous_brief: row.get(14)?,
        applied_brief: row.get(15)?,
        status: row.get(16)?,
        error_message: row.get(17)?,
        created_at: row.get(18)?,
        created_epoch: row.get(19)?,
        l1_snapshot_json: row.get(20)?,
    })
}

/// Format an epoch second timestamp as RFC3339 UTC for watermark/run rows.
pub(crate) fn epoch_to_iso_rfc3339(epoch: i64) -> String {
    crate::text::epoch_to_iso_and_secs(epoch).0
}
