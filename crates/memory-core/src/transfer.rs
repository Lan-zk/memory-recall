use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::config::{atomic_write, backup_file, backup_sqlite_file, configure_background_command, MemoryHome};
use crate::db::MemoryDb;
use crate::error::{MemoryError, Result};
use crate::memory_mgr::get_memory;
use crate::models::{
    EventRecord, HandoffDraft, HandoffDraftRequest, HandoffRecord, MigrationRequest,
    MigrationResult, MigrationSupport, SaveHandoffRequest,
};
use crate::redact::redact_with_count;
use crate::text::{encode_claude_project_dir, estimate_tokens, now_iso_and_epoch, truncate_chars};

/// Injectable target directories for native session migration.
/// Tests MUST use `TargetRoots::under_root(temp_dir)`.
#[derive(Debug, Clone)]
pub struct TargetRoots {
    pub claude_root: PathBuf,
    pub codex_root: PathBuf,
    pub dsh_root: PathBuf,
    pub opencode_db_path: PathBuf,
    pub antigravity_root: PathBuf,
    pub zcode_root: PathBuf,
    pub cursor_workspace_storage_dir: PathBuf,
    pub gemini_cli_dir: PathBuf,
    pub workbuddy_root: PathBuf,
    pub hermes_db_path: PathBuf,
    pub pi_sessions_dir: PathBuf,
    pub omp_sessions_dir: PathBuf,
    pub qwen_work_root: PathBuf,
}

impl TargetRoots {
    pub fn default_local() -> Self {
        let home = crate::config::resolve_user_home_dir().unwrap_or_else(|| PathBuf::from("."));
        let codex_root = crate::adapters::resolve_codex_home(&home);
        Self {
            claude_root: home.join(".claude"),
            codex_root,
            dsh_root: home.join(".dsh"),
            opencode_db_path: crate::adapters::default_opencode_db_path(&home),
            antigravity_root: crate::adapters::default_antigravity_sessions_dir(&home),
            zcode_root: home.join(".zcode"),
            cursor_workspace_storage_dir: crate::adapters::default_cursor_workspace_storage_dir(&home),
            gemini_cli_dir: home.join(".gemini/tmp"),
            workbuddy_root: home.join(".workbuddy"),
            hermes_db_path: crate::adapters::hermes::resolve_hermes_db_path(&home),
            pi_sessions_dir: crate::adapters::pi_omp::resolve_pi_sessions_dir(&home),
            omp_sessions_dir: home.join(".omp/agent/sessions"),
            qwen_work_root: home.join(".qwenworkcn"),
        }
    }

    pub fn under_root(root: impl AsRef<Path>) -> Self {
        let r = root.as_ref();
        Self {
            claude_root: r.join("claude"),
            codex_root: r.join("codex"),
            dsh_root: r.join("dsh"),
            opencode_db_path: r.join("opencode/opencode.db"),
            antigravity_root: r.join("orca/agy-sessions"),
            zcode_root: r.join("zcode"),
            cursor_workspace_storage_dir: r.join("cursor/User/workspaceStorage"),
            gemini_cli_dir: r.join("gemini/tmp"),
            workbuddy_root: r.join("workbuddy"),
            hermes_db_path: r.join("hermes/state.db"),
            pi_sessions_dir: r.join("pi/agent/sessions"),
            omp_sessions_dir: r.join("omp/agent/sessions"),
            qwen_work_root: r.join("qwenworkcn"),
        }
    }
}

/// Shared single source of truth for native migration support level, target path preview,
/// and human-readable warning across CLI, MCP, and GUI.
pub fn target_migration_support(
    targets: &TargetRoots,
    target: &str,
    project: &str,
    project_path: &str,
) -> (MigrationSupport, String, Option<String>) {
    let ppath = if !project_path.is_empty() {
        project_path.to_string()
    } else {
        format!("/{project}")
    };
    match target.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => {
            let p = targets
                .claude_root
                .join("projects")
                .join(encode_claude_project_dir(&ppath))
                .join("<new-session-id>.jsonl");
            (MigrationSupport::Native, p.to_string_lossy().into_owned(), None)
        }
        "codex" | "codex-cli" | "codex_cli" => {
            let p = targets
                .codex_root
                .join("sessions")
                .join("<YYYY/MM/DD/rollout-*.jsonl>");
            (MigrationSupport::Native, p.to_string_lossy().into_owned(), None)
        }
        "dsh" | "deepseek_harness" | "deepseek-harness" => {
            let p = targets.dsh_root.join("sessions/<new-session-id>.jsonl.zstd");
            (MigrationSupport::Native, p.to_string_lossy().into_owned(), None)
        }
        "opencode" | "open-code" | "open_code" => (
            MigrationSupport::Native,
            targets.opencode_db_path.to_string_lossy().into_owned(),
            None,
        ),
        "antigravity" | "agy" | "orca" => (
            MigrationSupport::Experimental,
            targets
                .antigravity_root
                .join("<new-session-id>")
                .to_string_lossy()
                .into_owned(),
            Some("Antigravity migration is experimental; pass allow_experimental=true to execute.".into()),
        ),
        "zcode" => {
            let exists = targets.zcode_root.exists();
            (
                if exists {
                    MigrationSupport::Experimental
                } else {
                    MigrationSupport::Unavailable
                },
                targets.zcode_root.to_string_lossy().into_owned(),
                if exists {
                    Some("ZCode format support is experimental; pass allow_experimental=true to execute.".into())
                } else {
                    Some("ZCode target directory does not exist.".into())
                },
            )
        }
        "gemini_cli" | "gemini-cli" | "geminicli" => (
            MigrationSupport::Native,
            targets
                .gemini_cli_dir
                .join("<slug>/chats/session-*.json")
                .to_string_lossy()
                .into_owned(),
            None,
        ),
        "workbuddy" | "work-buddy" | "work_buddy" => (
            MigrationSupport::Native,
            targets
                .workbuddy_root
                .join("projects/<slug>/<new-session-id>.jsonl")
                .to_string_lossy()
                .into_owned(),
            None,
        ),
        "pi" | "pi-cli" | "pi_cli" => (
            MigrationSupport::Native,
            targets
                .pi_sessions_dir
                .join("<encoded-cwd>/<new-session>.jsonl")
                .to_string_lossy()
                .into_owned(),
            None,
        ),
        "omp" | "oh-my-pi" | "oh_my_pi" => (
            MigrationSupport::Native,
            targets
                .omp_sessions_dir
                .join("<encoded-cwd>/<new-session>.jsonl")
                .to_string_lossy()
                .into_owned(),
            None,
        ),
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => {
            let flash_db = targets
                .qwen_work_root
                .join(".harness/flash-cli/qwenwork/qwenwork.db");
            let path = if flash_db.is_file() {
                flash_db
            } else {
                targets
                    .qwen_work_root
                    .join("projects/<slug>/<new-session-id>.jsonl")
            };
            (MigrationSupport::Native, path.to_string_lossy().into_owned(), None)
        }
        "hermes" => {
            let exists = targets.hermes_db_path.is_file();
            (
                if exists {
                    MigrationSupport::Native
                } else {
                    MigrationSupport::Unavailable
                },
                targets.hermes_db_path.to_string_lossy().into_owned(),
                (!exists).then(|| {
                    "Hermes state.db not found; open Hermes once or use a handoff draft.".into()
                }),
            )
        }
        "cursor" => {
            let global_db = targets
                .cursor_workspace_storage_dir
                .parent()
                .map(|p| p.join("globalStorage/state.vscdb"));
            let has_global = global_db.as_ref().map(|p| p.is_file()).unwrap_or(false);
            let has_ws = find_cursor_workspace_db(&targets.cursor_workspace_storage_dir, &ppath).is_some();
            let ready = has_global && has_ws;
            (
                if ready {
                    MigrationSupport::Native
                } else {
                    MigrationSupport::Unavailable
                },
                targets
                    .cursor_workspace_storage_dir
                    .to_string_lossy()
                    .into_owned(),
                (!ready).then(|| {
                    "Cursor workspace state.vscdb for this project or globalStorage/state.vscdb not found; open the project in Cursor first or use a handoff draft.".into()
                }),
            )
        }
        "trae_cn" | "trae-cn" | "trae" | "traecn" | "grok_bot" | "grok-bot" | "grokbot" => (
            MigrationSupport::Unavailable,
            String::new(),
            Some("This client does not support native session write-back; use a handoff draft instead.".into()),
        ),
        other => (
            MigrationSupport::Unavailable,
            String::new(),
            Some(format!("unsupported target agent: {other}")),
        ),
    }
}

/// Migrate a stored session natively into a target agent's on-disk session format.
/// Always redacts secrets and backs up existing files before modifying anything.
pub fn migrate_session_native(
    db: &MemoryDb,
    home: &MemoryHome,
    targets: &TargetRoots,
    req: &MigrationRequest,
) -> Result<MigrationResult> {
    migrate_session_native_with_options(db, home, targets, req, false)
}

/// Like [`migrate_session_native`], optionally prepending a redacted opening `user` turn
/// that carries the project's active L0 brief and a source-session banner so the target
/// agent starts with the full project context plus the whole conversation history.
pub fn migrate_session_native_with_options(
    db: &MemoryDb,
    home: &MemoryHome,
    targets: &TargetRoots,
    req: &MigrationRequest,
    include_l0_brief: bool,
) -> Result<MigrationResult> {
    home.ensure_dirs()?;
    let target = req.target_agent.trim().to_ascii_lowercase();
    let detail = db
        .get_session_events_tail(&req.session_id, 5000)?
        .ok_or_else(|| MemoryError::NotFound(format!("session {}", req.session_id)))?;

    if detail.session.is_private {
        return Err(MemoryError::InvalidInput(format!(
            "session {} is marked private and cannot be migrated",
            req.session_id
        )));
    }

    let latest_source_event = detail.events.last().map(|e| (e.id, e.ts_epoch));
    let selected: Vec<EventRecord> = match req.selected_event_ids {
        Some(ref ids) if !ids.is_empty() => {
            let allow: HashSet<i64> = ids.iter().copied().collect();
            detail
                .events
                .into_iter()
                .filter(|e| allow.contains(&e.id))
                .collect()
        }
        _ => detail.events,
    };

    if selected.is_empty() {
        return Err(MemoryError::InvalidInput("no events selected for migration".into()));
    }

    let migration_fp = compute_migration_fingerprint(
        &req.session_id,
        &target,
        include_l0_brief,
        req.selected_event_ids.as_deref(),
        &selected,
        latest_source_event,
    );

    // Check content-bound idempotent reuse after resolving selected events
    let experimental_blocked =
        !req.allow_experimental && matches!(target.as_str(), "antigravity" | "agy" | "zcode");
    if !req.force_new && !experimental_blocked {
        if let Some(existing) = find_reusable_migration(db, &req.session_id, &target, &migration_fp)? {
            if let Some(target_path) = extract_meta_target_path(&existing.content_md) {
                if Path::new(&target_path).exists() {
                    let target_sid = extract_resume_id(&existing.resume_command)
                        .unwrap_or_else(|| existing.id.clone());
                    let support = if matches!(target.as_str(), "antigravity" | "agy" | "zcode") {
                        MigrationSupport::Experimental
                    } else {
                        MigrationSupport::Native
                    };
                    return Ok(MigrationResult {
                        handoff_id: existing.id,
                        source_session_id: req.session_id.clone(),
                        target_agent: target,
                        target_session_id: target_sid,
                        target_path,
                        resume_command: existing.resume_command,
                        backup_path: existing.backup_path,
                        support,
                        reused: true,
                        events_written: 0,
                        secrets_redacted: 0,
                        warnings: vec!["Reused existing native migration (force_new=false)".into()],
                    });
                }
            }
        }
    }

    let mut redacted_events = Vec::with_capacity(selected.len());
    let mut secrets_redacted = 0usize;
    let (clean_title, title_redacted) = redact_with_count(&detail.session.title);
    secrets_redacted += title_redacted;
    for mut ev in selected {
        if !matches!(ev.role.as_str(), "user" | "assistant" | "summary") {
            continue;
        }
        let (clean, count) = redact_with_count(&ev.content);
        secrets_redacted += count;
        ev.content = clean;
        redacted_events.push(ev);
    }

    if include_l0_brief {
        let l0_body = crate::memory_mgr::read_l0(db, &detail.session.project)?
            .map(|m| m.body)
            .filter(|b| !b.trim().is_empty());
        let (banner, count) = redact_with_count(&build_l0_opening_context(
            l0_body.as_deref(),
            &clean_title,
            &detail.session.source,
            &detail.session.project,
            &req.session_id,
        ));
        secrets_redacted += count;
        let first = redacted_events.first();
        let opening = EventRecord {
            id: 0,
            event_uid: format!("l0-brief-{}", req.session_id),
            source: detail.session.source.clone(),
            session_id: req.session_id.clone(),
            project: detail.session.project.clone(),
            project_path: detail.session.project_path.clone(),
            title: clean_title.clone(),
            role: "user".to_string(),
            content: banner,
            raw_tool_summary: String::new(),
            ts: first.map(|e| e.ts.clone()).unwrap_or_default(),
            ts_epoch: first.map(|e| e.ts_epoch).unwrap_or_default(),
            meta_json: String::new(),
        };
        redacted_events.insert(0, opening);
    }

    let target_sid = uuid::Uuid::new_v4().to_string();
    let project_path = if !detail.session.project_path.is_empty() {
        detail.session.project_path.clone()
    } else {
        format!("/{}", detail.session.project)
    };
    let (now_iso, now_epoch) = now_iso_and_epoch();
    let mut warnings = Vec::new();
    let mut backup_path: Option<PathBuf> = None;

    let (target_path, resume_command, support) = match target.as_str() {
        "claude" | "claude-code" => {
            let encoded = encode_claude_project_dir(&project_path);
            let dir = targets.claude_root.join("projects").join(&encoded);
            fs::create_dir_all(&dir)?;
            let path = dir.join(format!("{target_sid}.jsonl"));
            backup_path = backup_file(&path, &home.backups_dir(), "migrate-claude")?;

            let mut lines = Vec::new();
            lines.push(
                json!({
                    "type": "ai-title",
                    "sessionId": target_sid,
                    "aiTitle": clean_title,
                })
                .to_string(),
            );
            let mut prev_uuid: Option<String> = None;
            for ev in &redacted_events {
                let role = if ev.role == "user" { "user" } else { "assistant" };
                let u = uuid::Uuid::new_v4().to_string();
                let content = if role == "user" {
                    json!(ev.content)
                } else {
                    json!([{"type": "text", "text": ev.content}])
                };
                lines.push(
                    json!({
                        "type": role,
                        "uuid": u,
                        "parentUuid": prev_uuid,
                        "sessionId": target_sid,
                        "cwd": project_path,
                        "timestamp": ev.ts,
                        "isSidechain": false,
                        "userType": "external",
                        "version": "2.1.0",
                        "message": {
                            "role": role,
                            "content": content,
                        }
                    })
                    .to_string(),
                );
                prev_uuid = Some(u);
            }
            lines.push(
                json!({
                    "type": "last-prompt",
                    "sessionId": target_sid,
                    "leafUuid": prev_uuid,
                })
                .to_string(),
            );
            let body = format!("{}\n", lines.join("\n"));
            atomic_write(&path, body.as_bytes())?;
            (
                path,
                format!("claude --resume {target_sid}"),
                MigrationSupport::Native,
            )
        }
        "codex" | "codex-cli" => {
            let dt = chrono::Utc::now();
            let dir = targets
                .codex_root
                .join("sessions")
                .join(dt.format("%Y").to_string())
                .join(dt.format("%m").to_string())
                .join(dt.format("%d").to_string());
            fs::create_dir_all(&dir)?;
            let ts_slug = dt.format("%Y-%m-%dT%H-%M-%S").to_string();
            let path = dir.join(format!("rollout-{ts_slug}-{target_sid}.jsonl"));
            backup_path = backup_file(&path, &home.backups_dir(), "migrate-codex")?;

            let mut lines = Vec::new();
            lines.push(
                json!({
                    "timestamp": now_iso,
                    "type": "session_meta",
                    "payload": {
                        "id": target_sid,
                        "session_id": target_sid,
                        "timestamp": now_iso,
                        "cwd": project_path,
                        "originator": "memory-recall",
                    }
                })
                .to_string(),
            );
            for ev in &redacted_events {
                let role = if ev.role == "user" { "user" } else { "assistant" };
                let ctype = if role == "user" { "input_text" } else { "output_text" };
                lines.push(
                    json!({
                        "timestamp": ev.ts,
                        "type": "response_item",
                        "payload": {
                            "type": "message",
                            "id": uuid::Uuid::new_v4().to_string(),
                            "role": role,
                            "content": [{"type": ctype, "text": ev.content}],
                        }
                    })
                    .to_string(),
                );
            }
            let body = format!("{}\n", lines.join("\n"));
            atomic_write(&path, body.as_bytes())?;
            (
                path,
                format!("codex resume {target_sid}"),
                MigrationSupport::Native,
            )
        }
        "dsh" => {
            let encoded = format!("--{}--", encode_claude_project_dir(&project_path).trim_matches('-'));
            let dir = targets
                .dsh_root
                .join("sessions")
                .join(&encoded)
                .join(format!("session-{target_sid}"));
            fs::create_dir_all(&dir)?;
            let path = dir.join("session.v4.jsonl.zstd");
            backup_path = backup_file(&path, &home.backups_dir(), "migrate-dsh")?;

            let mut compressed = Vec::new();
            let write_frame = |out: &mut Vec<u8>, line: &str| -> Result<()> {
                let frame = zstd::stream::encode_all(format!("{line}\n").as_bytes(), 3)
                    .map_err(|e| MemoryError::Other(format!("zstd encode error: {e}")))?;
                out.extend_from_slice(&frame);
                Ok(())
            };
            write_frame(
                &mut compressed,
                &json!({
                    "type": "session",
                    "version": 4,
                    "id": target_sid,
                    "createdAt": now_epoch * 1000,
                    "cwd": project_path,
                    "isSeeded": false,
                    "delegationDepth": 0,
                })
                .to_string(),
            )?;
            write_frame(
                &mut compressed,
                &json!({
                    "type": "session/title",
                    "seq": 1,
                    "time": now_epoch * 1000,
                    "data": { "title": clean_title, "source": "memory-recall" }
                })
                .to_string(),
            )?;
            for (idx, ev) in redacted_events.iter().enumerate() {
                let seq = (idx + 2) as i64;
                let line = if ev.role == "user" {
                    json!({
                        "type": "user/message",
                        "seq": seq,
                        "time": ev.ts_epoch * 1000,
                        "data": {
                            "id": uuid::Uuid::new_v4().to_string(),
                            "role": "user",
                            "content": [{"type": "text", "text": ev.content}],
                        }
                    })
                } else {
                    json!({
                        "type": "assistant/message",
                        "seq": seq,
                        "time": ev.ts_epoch * 1000,
                        "data": {
                            "turn": idx + 1,
                            "step": 1,
                            "message": {
                                "id": uuid::Uuid::new_v4().to_string(),
                                "role": "assistant",
                                "content": [{"type": "text", "text": ev.content}],
                            }
                        }
                    })
                };
                write_frame(&mut compressed, &line.to_string())?;
            }
            atomic_write(&path, &compressed)?;
            (
                path,
                format!("dsh --resume {target_sid}"),
                MigrationSupport::Native,
            )
        }
        "opencode" => {
            if let Some(parent) = targets.opencode_db_path.parent() {
                fs::create_dir_all(parent)?;
            }
            backup_path = backup_sqlite_file(&targets.opencode_db_path, &home.backups_dir(), "migrate-opencode")?;
            write_opencode_session(
                &targets.opencode_db_path,
                &target_sid,
                &detail.session.project,
                &project_path,
                &clean_title,
                &redacted_events,
                now_epoch * 1000,
            )?;
            (
                targets.opencode_db_path.clone(),
                format!("opencode --session {target_sid}"),
                MigrationSupport::Native,
            )
        }
        "antigravity" | "agy" => {
            warnings.push(
                "Antigravity/Orca native migration is experimental; writing portable handoff transcript only."
                    .into(),
            );
            if !req.allow_experimental {
                return Ok(MigrationResult {
                    handoff_id: String::new(),
                    source_session_id: req.session_id.clone(),
                    target_agent: "antigravity".to_string(),
                    target_session_id: String::new(),
                    target_path: String::new(),
                    resume_command: String::new(),
                    backup_path: None,
                    support: MigrationSupport::Experimental,
                    reused: false,
                    events_written: 0,
                    secrets_redacted,
                    warnings,
                });
            }
            let dir = targets
                .antigravity_root
                .join("imported")
                .join("brain")
                .join(&target_sid)
                .join(".system_generated")
                .join("logs");
            fs::create_dir_all(&dir)?;
            let path = dir.join("transcript.jsonl");
            let mut lines = Vec::new();
            for (idx, ev) in redacted_events.iter().enumerate() {
                let t = if ev.role == "user" {
                    "USER_INPUT"
                } else {
                    "PLANNER_RESPONSE"
                };
                let content = if t == "USER_INPUT" {
                    format!("<USER_REQUEST>\n{}\n</USER_REQUEST>", ev.content)
                } else {
                    ev.content.clone()
                };
                lines.push(
                    json!({
                        "step_index": idx,
                        "type": t,
                        "status": "DONE",
                        "created_at": ev.ts,
                        "content": content,
                    })
                    .to_string(),
                );
            }
            atomic_write(&path, format!("{}\n", lines.join("\n")).as_bytes())?;
            (path, String::new(), MigrationSupport::Experimental)
        }
        "zcode" => {
            if !targets.zcode_root.exists() {
                return Ok(MigrationResult {
                    handoff_id: String::new(),
                    source_session_id: req.session_id.clone(),
                    target_agent: "zcode".to_string(),
                    target_session_id: String::new(),
                    target_path: String::new(),
                    resume_command: String::new(),
                    backup_path: None,
                    support: MigrationSupport::Unavailable,
                    reused: false,
                    events_written: 0,
                    secrets_redacted,
                    warnings: vec![format!(
                        "ZCode directory not found at {}; install ZCode or use selective handoff Markdown instead.",
                        targets.zcode_root.display()
                    )],
                });
            }
            warnings.push(
                "ZCode native migration is experimental; pass allow_experimental=true to execute."
                    .into(),
            );
            if !req.allow_experimental {
                return Ok(MigrationResult {
                    handoff_id: String::new(),
                    source_session_id: req.session_id.clone(),
                    target_agent: "zcode".to_string(),
                    target_session_id: String::new(),
                    target_path: String::new(),
                    resume_command: String::new(),
                    backup_path: None,
                    support: MigrationSupport::Experimental,
                    reused: false,
                    events_written: 0,
                    secrets_redacted,
                    warnings,
                });
            }
            let dir = targets.zcode_root.join("sessions");
            fs::create_dir_all(&dir)?;
            let path = dir.join(format!("{target_sid}.jsonl"));
            backup_path = backup_file(&path, &home.backups_dir(), "migrate-zcode")?;
            let mut lines = Vec::new();
            for ev in &redacted_events {
                lines.push(
                    json!({
                        "session_id": target_sid,
                        "cwd": project_path,
                        "title": clean_title,
                        "role": if ev.role == "user" { "user" } else { "assistant" },
                        "content": ev.content,
                        "timestamp": ev.ts,
                    })
                    .to_string(),
                );
            }
            atomic_write(&path, format!("{}\n", lines.join("\n")).as_bytes())?;
            (
                path,
                format!("zcode --resume {target_sid}"),
                MigrationSupport::Experimental,
            )
        }
        "gemini_cli" | "gemini-cli" | "geminicli" => {
            let (path, resume) = write_gemini_cli_session(
                &targets.gemini_cli_dir,
                &home.backups_dir(),
                &target_sid,
                &project_path,
                &clean_title,
                &redacted_events,
                &now_iso,
                &mut backup_path,
            )?;
            (path, resume, MigrationSupport::Native)
        }
        "workbuddy" | "work-buddy" | "work_buddy" => {
            let (path, resume) = write_workbuddy_session(
                &targets.workbuddy_root,
                &home.backups_dir(),
                &target_sid,
                &project_path,
                &clean_title,
                &redacted_events,
                now_epoch * 1000,
                &mut backup_path,
            )?;
            (path, resume, MigrationSupport::Native)
        }
        "pi" | "pi-cli" | "pi_cli" => {
            let (path, resume) = write_pi_omp_session(
                &targets.pi_sessions_dir,
                &home.backups_dir(),
                &target_sid,
                &project_path,
                &clean_title,
                &redacted_events,
                now_epoch * 1000,
                false,
                &mut backup_path,
            )?;
            (path, resume, MigrationSupport::Native)
        }
        "omp" | "oh-my-pi" | "oh_my_pi" => {
            let (path, resume) = write_pi_omp_session(
                &targets.omp_sessions_dir,
                &home.backups_dir(),
                &target_sid,
                &project_path,
                &clean_title,
                &redacted_events,
                now_epoch * 1000,
                true,
                &mut backup_path,
            )?;
            (path, resume, MigrationSupport::Native)
        }
        "hermes" => {
            if !targets.hermes_db_path.is_file() {
                return Ok(MigrationResult {
                    handoff_id: String::new(),
                    source_session_id: req.session_id.clone(),
                    target_agent: "hermes".to_string(),
                    target_session_id: String::new(),
                    target_path: String::new(),
                    resume_command: String::new(),
                    backup_path: None,
                    support: MigrationSupport::Unavailable,
                    reused: false,
                    events_written: 0,
                    secrets_redacted,
                    warnings: vec![format!(
                        "Hermes state.db not found at {}; open Hermes once or use a handoff draft.",
                        targets.hermes_db_path.display()
                    )],
                });
            }
            backup_path = backup_sqlite_file(&targets.hermes_db_path, &home.backups_dir(), "migrate-hermes")?;
            let (path, resume) = write_hermes_session(
                &targets.hermes_db_path,
                &target_sid,
                &project_path,
                &clean_title,
                &redacted_events,
            )?;
            (path, resume, MigrationSupport::Native)
        }
        "cursor" => {
            let global_db = targets
                .cursor_workspace_storage_dir
                .parent()
                .map(|p| p.join("globalStorage/state.vscdb"));
            let ws_db = find_cursor_workspace_db(&targets.cursor_workspace_storage_dir, &project_path);
            let (Some(global_db), Some(ws_db)) = (global_db.filter(|p| p.is_file()), ws_db) else {
                return Ok(MigrationResult {
                    handoff_id: String::new(),
                    source_session_id: req.session_id.clone(),
                    target_agent: "cursor".to_string(),
                    target_session_id: String::new(),
                    target_path: String::new(),
                    resume_command: String::new(),
                    backup_path: None,
                    support: MigrationSupport::Unavailable,
                    reused: false,
                    events_written: 0,
                    secrets_redacted,
                    warnings: vec![
                        "Cursor workspace state.vscdb for this project or globalStorage/state.vscdb not found; open the project in Cursor first or use a handoff draft."
                            .into(),
                    ],
                });
            };
            let _ = backup_sqlite_file(&ws_db, &home.backups_dir(), "migrate-cursor-ws")?;
            backup_path = backup_sqlite_file(&global_db, &home.backups_dir(), "migrate-cursor-global")?;
            let path = write_cursor_session(
                &global_db,
                &ws_db,
                &target_sid,
                &clean_title,
                &redacted_events,
                now_epoch * 1000,
            )?;
            (path, String::new(), MigrationSupport::Native)
        }
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => {
            let flash_db = targets
                .qwen_work_root
                .join(".harness/flash-cli/qwenwork/qwenwork.db");
            if flash_db.is_file() {
                backup_path = backup_sqlite_file(&flash_db, &home.backups_dir(), "migrate-qwen-work")?;
                write_opencode_session(
                    &flash_db,
                    &target_sid,
                    &detail.session.project,
                    &project_path,
                    &clean_title,
                    &redacted_events,
                    now_epoch * 1000,
                )?;
                (flash_db, String::new(), MigrationSupport::Native)
            } else {
                let (path, resume) = write_qwen_work_jsonl_session(
                    &targets.qwen_work_root,
                    &home.backups_dir(),
                    &target_sid,
                    &project_path,
                    &clean_title,
                    &redacted_events,
                    now_epoch * 1000,
                    &mut backup_path,
                )?;
                (path, resume, MigrationSupport::Native)
            }
        }
        "trae_cn" | "trae-cn" | "trae" | "traecn" | "grok_bot" | "grok-bot" | "grokbot" => {
            return Ok(MigrationResult {
                handoff_id: String::new(),
                source_session_id: req.session_id.clone(),
                target_agent: target,
                target_session_id: String::new(),
                target_path: String::new(),
                resume_command: String::new(),
                backup_path: None,
                support: MigrationSupport::Unavailable,
                reused: false,
                events_written: 0,
                secrets_redacted,
                warnings: vec![
                    "This client does not support native session write-back; use a selective handoff draft instead."
                        .into(),
                ],
            });
        }
        other => {
            return Err(MemoryError::Unsupported(format!(
                "unsupported migration target: {other}"
            )));
        }
    };

    let handoff_id = uuid::Uuid::new_v4().to_string();
    let target_path_str = target_path.to_string_lossy().into_owned();
    let content_md = format!(
        "<!-- target_path: {target_path_str} -->\n<!-- migration_fp: {migration_fp} -->\n# Native Migration: {}\n\n- Source session: `{}` ({})\n- Target agent: `{target}`\n- Target session: `{target_sid}`\n- Resume command: `{resume_command}`\n- Events written: {}\n- Secrets redacted: {secrets_redacted}\n",
        clean_title,
        req.session_id,
        detail.session.source,
        redacted_events.len()
    );
    let backup_str = backup_path.as_ref().map(|p| p.to_string_lossy().into_owned());
    let src_ids_json = serde_json::to_string(&vec![req.session_id.clone()])?;

    db.conn().execute(
        "INSERT INTO handoffs (
            id, project, title, mode, target_agent, source_session_ids_json,
            selected_memory_ids_json, content_md, resume_command, backup_path,
            is_active_next, created_at
        ) VALUES (?1, ?2, ?3, 'native_migration', ?4, ?5, '[]', ?6, ?7, ?8, 0, ?9)",
        params![
            handoff_id,
            detail.session.project,
            format!("Migrate: {}", clean_title),
            target,
            src_ids_json,
            content_md,
            resume_command,
            backup_str,
            now_iso,
        ],
    )?;

    Ok(MigrationResult {
        handoff_id,
        source_session_id: req.session_id.clone(),
        target_agent: target,
        target_session_id: target_sid,
        target_path: target_path_str,
        resume_command,
        backup_path: backup_str,
        support,
        reused: false,
        events_written: redacted_events.len(),
        secrets_redacted,
        warnings,
    })
}

fn build_l0_opening_context(
    l0_body: Option<&str>,
    title: &str,
    source: &str,
    project: &str,
    session_id: &str,
) -> String {
    let mut out = format!(
        "<memory-recall-handoff source=\"{source}\" session_id=\"{session_id}\" project=\"{project}\">\n\
This session was migrated from `{source}` session `{session_id}` (\"{title}\"). The prior conversation follows; verify assumptions against current repo/git state and continue from where it left off.\n"
    );
    if let Some(body) = l0_body {
        let trimmed = body.trim();
        if !trimmed.is_empty() {
            out.push_str("<project_brief>\n");
            out.push_str(trimmed);
            out.push_str("\n</project_brief>\n");
        }
    }
    out.push_str("</memory-recall-handoff>\n");
    out
}

fn has_control_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

fn posix_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn posix_launch_command(resume_command: &str, project_path: &str) -> String {
    let resume = resume_command.trim();
    if project_path.trim().is_empty() {
        resume.to_string()
    } else {
        format!("cd {} && {resume}", posix_single_quote(project_path.trim()))
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_launch_command(resume_command: &str, project_path: &str) -> String {
    let resume = resume_command.trim();
    if project_path.trim().is_empty() {
        resume.to_string()
    } else {
        format!("cd /d \"{}\" && {resume}", project_path.trim())
    }
}

/// Build the shell line that changes into `project_path` and runs `resume_command`.
///
/// POSIX platforms single-quote the path (embedded quotes escaped as `'\''`); Windows uses
/// `cd /d "<path>" && <resume>`. This is a pure formatter and performs no validation.
pub fn format_terminal_launch_command(resume_command: &str, project_path: &str) -> String {
    if cfg!(windows) {
        windows_launch_command(resume_command, project_path)
    } else {
        posix_launch_command(resume_command, project_path)
    }
}

fn validate_launch_inputs(resume_command: &str, project_path: &str) -> Result<()> {
    if resume_command.trim().is_empty() {
        return Err(MemoryError::InvalidInput("resume command is empty".into()));
    }
    if has_control_chars(resume_command) {
        return Err(MemoryError::InvalidInput(
            "resume command contains newlines or control characters".into(),
        ));
    }
    if has_control_chars(project_path) {
        return Err(MemoryError::InvalidInput(
            "project path contains newlines or control characters".into(),
        ));
    }
    if cfg!(windows) {
        let bad = |s: &str| s.chars().any(|c| matches!(c, '"' | '%' | '^' | '&' | '|' | '<' | '>'));
        if bad(resume_command) || project_path.chars().any(|c| matches!(c, '"' | '%')) {
            return Err(MemoryError::InvalidInput(
                "resume command or path contains characters unsafe for cmd.exe".into(),
            ));
        }
    }
    Ok(())
}

/// Open a new terminal window running `resume_command` inside `project_path`.
///
/// macOS drives Terminal.app through `osascript`, Windows uses `cmd /C start`, and other
/// platforms try common terminal emulators. Rejects newlines/control characters.
pub fn launch_resume_in_terminal(resume_command: &str, project_path: &str) -> Result<()> {
    validate_launch_inputs(resume_command, project_path)?;
    let line = format_terminal_launch_command(resume_command, project_path);
    spawn_terminal(&line)
}

#[cfg(target_os = "macos")]
fn spawn_terminal(line: &str) -> Result<()> {
    let escaped = line.replace('\\', "\\\\").replace('"', "\\\"");
    std::process::Command::new("osascript")
        .arg("-e")
        .arg("tell application \"Terminal\" to activate")
        .arg("-e")
        .arg(format!("tell application \"Terminal\" to do script \"{escaped}\""))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| MemoryError::Other(format!("failed to launch Terminal via osascript: {e}")))
}

#[cfg(windows)]
fn spawn_terminal(line: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd")
        .raw_arg(format!("/C start \"\" cmd /K \"{line}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| MemoryError::Other(format!("failed to launch cmd.exe: {e}")))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn spawn_terminal(line: &str) -> Result<()> {
    let shell_line = format!("{line}; exec \"${{SHELL:-sh}}\"");
    let candidates: [(&str, &[&str]); 4] = [
        ("x-terminal-emulator", &["-e"]),
        ("gnome-terminal", &["--"]),
        ("konsole", &["-e"]),
        ("xterm", &["-e"]),
    ];
    for (bin, prefix) in candidates {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(prefix).args(["sh", "-c", &shell_line]);
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }
    Err(MemoryError::Other("no supported terminal emulator found".into()))
}

fn write_opencode_session(
    db_path: &Path,
    target_sid: &str,
    project_name: &str,
    project_path: &str,
    title: &str,
    events: &[EventRecord],
    now_ms: i64,
) -> Result<()> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch("PRAGMA busy_timeout = 5000;")?;

    let has_v2: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_v2')",
        [],
        |r| r.get(0),
    )?;
    let has_v1: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='session')",
        [],
        |r| r.get(0),
    )?;

    if !has_v2 && !has_v1 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS project (
                id TEXT PRIMARY KEY,
                worktree TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                sandboxes TEXT NOT NULL DEFAULT '[]'
            );
            CREATE TABLE IF NOT EXISTS session_v2 (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                slug TEXT NOT NULL,
                directory TEXT NOT NULL,
                title TEXT,
                version TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS session_message (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                type TEXT NOT NULL,
                seq INTEGER NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                data TEXT NOT NULL
            );",
        )?;
    }

    let use_v2 = has_v2 || !has_v1;
    let tx = conn.unchecked_transaction()?;
    if use_v2 {
        let mut proj_id = format!("proj-{project_name}");
        let has_proj_table: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='project')",
            [],
            |r| r.get(0),
        )?;
        if has_proj_table {
            let existing_proj: Option<String> = tx
                .query_row(
                    "SELECT id FROM project WHERE worktree = ?1 LIMIT 1",
                    params![project_path],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(eid) = existing_proj {
                proj_id = eid;
            } else {
                let mut col_stmt = tx.prepare("PRAGMA table_info(project)")?;
                let cols: Vec<String> = col_stmt
                    .query_map([], |r| r.get::<_, String>(1))?
                    .collect::<rusqlite::Result<_>>()?;
                drop(col_stmt);
                if cols.iter().any(|c| c == "sandboxes") && cols.iter().any(|c| c == "name") {
                    tx.execute(
                        "INSERT OR IGNORE INTO project (id, worktree, name, time_created, time_updated, sandboxes)
                         VALUES (?1, ?2, ?3, ?4, ?4, '[]')",
                        params![proj_id, project_path, project_name, now_ms],
                    )?;
                } else if cols.iter().any(|c| c == "sandboxes") {
                    tx.execute(
                        "INSERT OR IGNORE INTO project (id, worktree, time_created, time_updated, sandboxes)
                         VALUES (?1, ?2, ?3, ?3, '[]')",
                        params![proj_id, project_path, now_ms],
                    )?;
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO project (id, worktree, time_created, time_updated)
                         VALUES (?1, ?2, ?3, ?3)",
                        params![proj_id, project_path, now_ms],
                    )?;
                }
            }
        }
        tx.execute(
            "INSERT INTO session_v2 (id, project_id, slug, directory, title, version, time_created, time_updated)
             VALUES (?1, ?2, ?3, ?4, ?5, '2.0', ?6, ?6)",
            params![target_sid, proj_id, project_name, project_path, title, now_ms],
        )?;
        for (idx, ev) in events.iter().enumerate() {
            let msg_type = if ev.role == "user" { "user" } else { "assistant" };
            let data = if msg_type == "user" {
                json!({
                    "time": { "created": ev.ts_epoch * 1000 },
                    "text": ev.content,
                    "files": [],
                    "agents": [],
                })
            } else {
                json!({
                    "time": { "created": ev.ts_epoch * 1000, "completed": ev.ts_epoch * 1000 },
                    "content": [{ "type": "text", "text": ev.content }],
                })
            };
            tx.execute(
                "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                params![
                    format!("msg-{}", uuid::Uuid::new_v4().simple()),
                    target_sid,
                    msg_type,
                    (idx + 1) as i64,
                    ev.ts_epoch * 1000,
                    data.to_string(),
                ],
            )?;
        }
    } else {
        tx.execute(
            "INSERT INTO session (id, project_id, directory, title, version, time_created, time_updated)
             VALUES (?1, ?2, ?3, ?4, '1.0', ?5, ?5)",
            params![target_sid, project_name, project_path, title, now_ms],
        )?;
        for ev in events {
            let msg_id = format!("msg-{}", uuid::Uuid::new_v4().simple());
            let role = if ev.role == "user" { "user" } else { "assistant" };
            tx.execute(
                "INSERT INTO message (id, session_id, time_created, time_updated, data)
                 VALUES (?1, ?2, ?3, ?3, ?4)",
                params![
                    msg_id,
                    target_sid,
                    ev.ts_epoch * 1000,
                    json!({ "role": role, "content": ev.content }).to_string(),
                ],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn same_project_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let trimmed = s.trim().trim_end_matches(['/', '\\']).replace('\\', "/");
        if cfg!(windows) {
            trimmed.to_ascii_lowercase()
        } else {
            trimmed
        }
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

fn find_cursor_workspace_db(workspace_storage_dir: &Path, project_path: &str) -> Option<PathBuf> {
    if !workspace_storage_dir.is_dir() {
        return None;
    }
    let mut found: Option<PathBuf> = None;
    if let Ok(entries) = fs::read_dir(workspace_storage_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let cwd = crate::adapters::cursor::read_cursor_workspace_cwd(&dir);
            if same_project_path(&cwd, project_path) {
                if found.is_some() {
                    return None;
                }
                let db_path = dir.join("state.vscdb");
                if db_path.is_file() {
                    found = Some(db_path);
                }
            }
        }
    }
    found
}

fn sha256_hex_short(input: &str, len: usize) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    hex.chars().take(len).collect()
}

fn write_gemini_cli_session(
    gemini_cli_dir: &Path,
    backups_dir: &Path,
    target_sid: &str,
    project_path: &str,
    title: &str,
    events: &[EventRecord],
    now_iso: &str,
    backup_path: &mut Option<PathBuf>,
) -> Result<(PathBuf, String)> {
    let proj_hash = sha256_hex_short(project_path, 64);
    let mut slug = format!("memory-recall-{}", &proj_hash[..16]);

    if let Some(parent) = gemini_cli_dir.parent() {
        let projects_json = parent.join("projects.json");
        if projects_json.is_file() {
            if let Ok(raw) = fs::read_to_string(&projects_json) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(map) = val.get("projects").and_then(serde_json::Value::as_object) {
                        for (k, v) in map {
                            if same_project_path(k, project_path) {
                                if let Some(s) = v.as_str() {
                                    if !s.is_empty() && !s.contains(['/', '\\']) {
                                        slug = s.to_string();
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let proj_dir = gemini_cli_dir.join(&slug);
    let chats_dir = proj_dir.join("chats");
    fs::create_dir_all(&chats_dir)?;
    let marker = proj_dir.join(".project_root");
    if !marker.exists() {
        atomic_write(&marker, project_path.as_bytes())?;
    }

    let start = events
        .first()
        .map(|e| e.ts.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| now_iso.to_string());
    let mut last = start.clone();
    let mut messages = Vec::new();
    for ev in events {
        let role = if ev.role == "user" { "user" } else { "gemini" };
        if !ev.ts.is_empty() && ev.ts > last {
            last = ev.ts.clone();
        }
        messages.push(json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "type": role,
            "timestamp": if ev.ts.is_empty() { now_iso } else { &ev.ts },
            "content": [{"text": ev.content}],
        }));
    }
    let prefix = start
        .chars()
        .take(16)
        .collect::<String>()
        .replace(':', "-");
    let id8: String = target_sid.chars().take(8).collect();
    let path = chats_dir.join(format!("session-{prefix}-{id8}.json"));
    *backup_path = backup_file(&path, backups_dir, "migrate-gemini-cli")?;
    let record = json!({
        "sessionId": target_sid,
        "projectHash": proj_hash,
        "startTime": start,
        "lastUpdated": last,
        "cwd": project_path,
        "summary": title,
        "kind": "main",
        "messages": messages,
    });
    atomic_write(&path, format!("{}\n", serde_json::to_string_pretty(&record)?).as_bytes())?;
    Ok((path, format!("gemini --resume {target_sid}")))
}

fn workbuddy_project_slug(cwd: &str) -> String {
    let parts: Vec<&str> = cwd
        .split(|c| matches!(c, '/' | '\\' | ':' | '-'))
        .filter(|s| !s.is_empty())
        .collect();
    let name = parts.join("-");
    if name.len() <= 255 {
        return name;
    }
    let mut hash: u32 = 5381;
    for b in name.bytes() {
        hash = hash.wrapping_mul(33) ^ (b as u32);
    }
    format!("{}-{hash:x}", truncate_chars(&name, 160))
}

#[allow(clippy::too_many_arguments)]
fn write_workbuddy_session(
    workbuddy_root: &Path,
    backups_dir: &Path,
    target_sid: &str,
    project_path: &str,
    title: &str,
    events: &[EventRecord],
    now_ms: i64,
    backup_path: &mut Option<PathBuf>,
) -> Result<(PathBuf, String)> {
    let slug = workbuddy_project_slug(project_path);
    let dir = workbuddy_root.join("projects").join(&slug);
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{target_sid}.jsonl"));
    *backup_path = backup_file(&path, backups_dir, "migrate-workbuddy")?;

    let mut lines = Vec::new();
    for ev in events {
        let role = if ev.role == "user" { "user" } else { "assistant" };
        let kind = if role == "user" {
            "input_text"
        } else {
            "output_text"
        };
        lines.push(
            json!({
                "type": "message",
                "id": uuid::Uuid::new_v4().to_string(),
                "role": role,
                "content": [{"type": kind, "text": ev.content}],
                "sessionId": target_sid,
                "cwd": project_path,
                "timestamp": ev.ts,
            })
            .to_string(),
        );
    }
    lines.push(
        json!({
            "type": "custom-title",
            "id": uuid::Uuid::new_v4().to_string(),
            "sessionId": target_sid,
            "customTitle": title,
        })
        .to_string(),
    );
    atomic_write(&path, format!("{}\n", lines.join("\n")).as_bytes())?;

    let wb_db = workbuddy_root.join("workbuddy.db");
    if wb_db.is_file() {
        let _ = backup_sqlite_file(&wb_db, backups_dir, "migrate-workbuddy-db")?;
        if let Ok(conn) = Connection::open(&wb_db) {
            let _ = conn.execute_batch("PRAGMA busy_timeout = 3000;");
            let cols: HashSet<String> = conn
                .prepare("SELECT name FROM pragma_table_info('sessions')")
                .ok()
                .and_then(|mut s| {
                    s.query_map([], |r| r.get::<_, String>(0))
                        .ok()
                        .map(|rows| rows.flatten().collect())
                })
                .unwrap_or_default();
            if cols.contains("id") && cols.contains("cwd") {
                let mut pairs: Vec<(&str, rusqlite::types::Value)> = vec![
                    ("id", target_sid.to_string().into()),
                    ("cwd", project_path.to_string().into()),
                ];
                if cols.contains("created_at") {
                    pairs.push(("created_at", now_ms.into()));
                }
                if cols.contains("updated_at") {
                    pairs.push(("updated_at", now_ms.into()));
                }
                if cols.contains("last_active_at") {
                    pairs.push(("last_active_at", now_ms.into()));
                }
                if cols.contains("title") {
                    pairs.push(("title", title.to_string().into()));
                }
                if cols.contains("custom_title") {
                    pairs.push(("custom_title", title.to_string().into()));
                }
                if cols.contains("name") {
                    pairs.push(("name", title.to_string().into()));
                }
                if cols.contains("status") {
                    pairs.push(("status", "Completed".to_string().into()));
                }
                if cols.contains("mode") {
                    pairs.push(("mode", "ask".to_string().into()));
                }
                if cols.contains("is_background_automation") {
                    pairs.push(("is_background_automation", 0i64.into()));
                }
                if cols.contains("user_id") {
                    let users: Vec<String> = conn
                        .prepare("SELECT DISTINCT user_id FROM sessions WHERE user_id IS NOT NULL AND user_id<>'' LIMIT 2")
                        .ok()
                        .and_then(|mut s| {
                            s.query_map([], |r| r.get::<_, String>(0))
                                .ok()
                                .map(|rows| rows.flatten().collect())
                        })
                        .unwrap_or_default();
                    if users.len() == 1 {
                        pairs.push(("user_id", users[0].clone().into()));
                    } else if users.len() > 1 {
                        return Err(MemoryError::Config(
                            "multiple WorkBuddy accounts detected in workbuddy.db; cannot uniquely assign user_id"
                                .into(),
                        ));
                    }
                }
                let col_names = pairs.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(",");
                let placeholders = (1..=pairs.len())
                    .map(|i| format!("?{i}"))
                    .collect::<Vec<_>>()
                    .join(",");
                let sql = format!("INSERT OR IGNORE INTO sessions ({col_names}) VALUES ({placeholders})");
                let params_vec: Vec<rusqlite::types::Value> =
                    pairs.into_iter().map(|(_, v)| v).collect();
                conn.execute(&sql, rusqlite::params_from_iter(params_vec))?;
            }
        }
    }

    Ok((path, String::new()))
}

fn omp_title_line(title: &str, stamp: &str) -> String {
    let mut current = title.to_string();
    loop {
        let mut obj = serde_json::Map::new();
        obj.insert("type".into(), json!("title"));
        obj.insert("v".into(), json!(1));
        obj.insert("source".into(), json!("user"));
        obj.insert("updatedAt".into(), json!(stamp));
        obj.insert("title".into(), json!(current));
        obj.insert("pad".into(), json!(""));
        let line = serde_json::Value::Object(obj.clone()).to_string();
        if line.len() < 256 {
            let pad = " ".repeat(255 - line.len());
            obj.insert("pad".into(), json!(pad));
            return serde_json::Value::Object(obj).to_string();
        }
        if current.pop().is_none() {
            return line;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_pi_omp_session(
    sessions_dir: &Path,
    backups_dir: &Path,
    target_sid: &str,
    project_path: &str,
    title: &str,
    events: &[EventRecord],
    now_ms: i64,
    is_omp: bool,
    backup_path: &mut Option<PathBuf>,
) -> Result<(PathBuf, String)> {
    let home = crate::config::resolve_user_home_dir();
    let slug = crate::adapters::pi_omp::encode_pi_project_dir(project_path, home.as_deref(), is_omp);
    let dir = sessions_dir.join(slug);
    fs::create_dir_all(&dir)?;

    let dt = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_else(chrono::Utc::now);
    let iso = dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let file_ts = iso.replace([':', '.'], "-");
    let path = dir.join(format!("{file_ts}_{target_sid}.jsonl"));
    *backup_path = backup_file(
        &path,
        backups_dir,
        if is_omp { "migrate-omp" } else { "migrate-pi" },
    )?;

    let mut lines = Vec::new();
    if is_omp {
        lines.push(omp_title_line(title, &iso));
        lines.push(
            json!({
                "type": "session",
                "version": 3,
                "id": target_sid,
                "cwd": project_path,
                "timestamp": iso,
                "title": title,
                "titleSource": "user",
            })
            .to_string(),
        );
    } else {
        lines.push(
            json!({
                "type": "session",
                "version": 3,
                "id": target_sid,
                "cwd": project_path,
                "timestamp": iso,
            })
            .to_string(),
        );
        if !title.is_empty() {
            lines.push(
                json!({
                    "type": "session_info",
                    "id": uuid::Uuid::new_v4().to_string(),
                    "parentId": "",
                    "name": title,
                    "timestamp": iso,
                })
                .to_string(),
            );
        }
    }

    let mut parent_id: Option<String> = None;
    for ev in events {
        let mid = uuid::Uuid::new_v4().to_string();
        let role = if ev.role == "user" { "user" } else { "assistant" };
        lines.push(
            json!({
                "type": "message",
                "id": mid,
                "parentId": parent_id.as_deref().unwrap_or(""),
                "timestamp": if ev.ts.is_empty() { &iso } else { &ev.ts },
                "message": {
                    "role": role,
                    "content": [{"type": "text", "text": ev.content}],
                }
            })
            .to_string(),
        );
        parent_id = Some(mid);
    }
    atomic_write(&path, format!("{}\n", lines.join("\n")).as_bytes())?;
    let bin = if is_omp { "omp" } else { "pi" };
    let cmd = format!("{bin} --session {}", posix_single_quote(&path.to_string_lossy()));
    Ok((path, cmd))
}

fn write_hermes_session(
    db_path: &Path,
    target_sid: &str,
    project_path: &str,
    title: &str,
    events: &[EventRecord],
) -> Result<(PathBuf, String)> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch("PRAGMA busy_timeout = 5000;")?;

    let get_cols = |table: &str| -> HashSet<String> {
        conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .ok()
            .and_then(|mut s| {
                s.query_map([], |r| r.get::<_, String>(0))
                    .ok()
                    .map(|rows| rows.flatten().collect())
            })
            .unwrap_or_default()
    };
    let s_cols = get_cols("sessions");
    let m_cols = get_cols("messages");
    if !s_cols.contains("id") || !m_cols.contains("session_id") || !m_cols.contains("content") {
        return Err(MemoryError::Config("unrecognized Hermes state.db schema".into()));
    }

    let suffix: String = target_sid.replace('-', "").chars().take(24).collect();
    let now = chrono::Utc::now();
    let hermes_sid = format!("{}_{suffix}", now.format("%Y%m%d_%H%M%S"));
    let profile = crate::adapters::hermes::hermes_profile_name(db_path);
    let first_ts = (now.timestamp_millis() - (events.len() as i64)).max(0) as f64 / 1000.0;

    let tx = conn.unchecked_transaction()?;
    let mut pairs: Vec<(&str, rusqlite::types::Value)> = vec![
        ("id", hermes_sid.clone().into()),
        ("source", "cli".to_string().into()),
        ("started_at", first_ts.into()),
    ];
    if s_cols.contains("cwd") {
        pairs.push(("cwd", project_path.to_string().into()));
    }
    if s_cols.contains("title") {
        pairs.push(("title", title.to_string().into()));
    }
    if s_cols.contains("profile_name") {
        pairs.push(("profile_name", profile.into()));
    }
    if s_cols.contains("message_count") {
        pairs.push(("message_count", (events.len() as i64).into()));
    }
    let col_names = pairs.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(",");
    let placeholders = (1..=pairs.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(",");
    tx.execute(
        &format!("INSERT INTO sessions ({col_names}) VALUES ({placeholders})"),
        rusqlite::params_from_iter(pairs.into_iter().map(|(_, v)| v)),
    )?;

    for (idx, ev) in events.iter().enumerate() {
        let role = if ev.role == "user" { "user" } else { "assistant" };
        let ts = first_ts + (idx as f64) * 0.001;
        tx.execute(
            "INSERT INTO messages (session_id, role, content, timestamp) VALUES (?1, ?2, ?3, ?4)",
            params![hermes_sid, role, ev.content, ts],
        )?;
    }
    tx.commit()?;
    Ok((db_path.to_path_buf(), format!("hermes --resume {hermes_sid}")))
}

fn write_cursor_session(
    global_db: &Path,
    ws_db: &Path,
    target_sid: &str,
    title: &str,
    events: &[EventRecord],
    now_ms: i64,
) -> Result<PathBuf> {
    let conn = Connection::open(global_db)?;
    conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
    conn.execute(
        "ATTACH DATABASE ?1 AS workspace",
        params![ws_db.to_string_lossy().into_owned()],
    )?;

    let tx = conn.unchecked_transaction()?;
    let has_migrated: bool = tx
        .query_row(
            "SELECT CAST(value AS TEXT) FROM main.cursorDiskKV WHERE key='composer.composerHeaders.migratedToTable'",
            [],
            |r| r.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    let mut headers = Vec::new();
    for (idx, ev) in events.iter().enumerate() {
        let role = if ev.role == "user" { 1 } else { 2 };
        let bid = uuid::Uuid::new_v4().to_string();
        headers.push(json!({ "bubbleId": bid, "type": role }));
        let ts_ms = now_ms - (events.len().saturating_sub(idx) as i64);
        let iso = chrono::DateTime::from_timestamp_millis(ts_ms)
            .unwrap_or_else(chrono::Utc::now)
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string();
        let bubble = json!({
            "bubbleId": bid,
            "type": role,
            "text": ev.content,
            "createdAt": iso,
        });
        tx.execute(
            "INSERT INTO main.cursorDiskKV (key, value) VALUES (?1, ?2)",
            params![format!("bubbleId:{target_sid}:{bid}"), bubble.to_string()],
        )?;
    }

    let mut meta = json!({
        "composerId": target_sid,
        "name": title,
        "createdAt": now_ms,
        "lastUpdatedAt": now_ms,
        "unifiedMode": "agent",
    });

    if has_migrated {
        let ws_id = ws_db
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("type".into(), json!("head"));
            obj.insert("isDraft".into(), json!(false));
            obj.insert("hasUnreadMessages".into(), json!(true));
        }
        tx.execute(
            "INSERT INTO main.composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, recency, subagentTypeName, value)
             VALUES (?1, ?2, ?3, ?3, 0, 0, ?3, '', ?4)",
            params![target_sid, ws_id, now_ms, meta.to_string()],
        )?;
        if let Some(obj) = meta.as_object_mut() {
            obj.remove("type");
            obj.insert("_v".into(), json!(18));
            obj.insert("context".into(), json!({}));
            obj.insert("codeBlockData".into(), json!({}));
            obj.insert("status".into(), json!("none"));
            obj.insert("richText".into(), json!(""));
            obj.insert("conversationMap".into(), json!({}));
        }
    } else {
        let old_raw: Option<String> = tx
            .query_row(
                "SELECT CAST(value AS TEXT) FROM workspace.ItemTable WHERE key='composer.composerData'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let mut index: serde_json::Value = match old_raw {
            None => json!({"allComposers": []}),
            Some(raw) => serde_json::from_str(&raw).map_err(|e| {
                MemoryError::Config(format!(
                    "refusing to overwrite corrupt Cursor composer.composerData JSON: {e}"
                ))
            })?,
        };
        let obj = index.as_object_mut().ok_or_else(|| {
            MemoryError::Config(
                "refusing to overwrite Cursor composer.composerData: expected JSON object".into(),
            )
        })?;
        let entry = obj.entry("allComposers").or_insert_with(|| json!([]));
        let arr = entry.as_array_mut().ok_or_else(|| {
            MemoryError::Config(
                "refusing to overwrite Cursor composer.composerData: allComposers is not an array"
                    .into(),
            )
        })?;
        arr.insert(0, meta.clone());
        tx.execute(
            "INSERT OR REPLACE INTO workspace.ItemTable (key, value) VALUES ('composer.composerData', ?1)",
            params![index.to_string()],
        )?;
    }

    if let Some(obj) = meta.as_object_mut() {
        obj.insert("fullConversationHeadersOnly".into(), json!(headers));
        obj.insert("text".into(), json!(""));
    }
    tx.execute(
        "INSERT INTO main.cursorDiskKV (key, value) VALUES (?1, ?2)",
        params![format!("composerData:{target_sid}"), meta.to_string()],
    )?;
    tx.commit()?;
    Ok(ws_db.to_path_buf())
}

#[allow(clippy::too_many_arguments)]
fn write_qwen_work_jsonl_session(
    qwen_work_root: &Path,
    backups_dir: &Path,
    target_sid: &str,
    project_path: &str,
    title: &str,
    events: &[EventRecord],
    now_ms: i64,
    backup_path: &mut Option<PathBuf>,
) -> Result<(PathBuf, String)> {
    let _ = now_ms;
    let slug = encode_claude_project_dir(project_path);
    let dir = qwen_work_root.join("projects").join(slug);
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{target_sid}.jsonl"));
    *backup_path = backup_file(&path, backups_dir, "migrate-qwen-work")?;

    let mut lines = Vec::new();
    for ev in events {
        let role = if ev.role == "user" { "user" } else { "assistant" };
        lines.push(
            json!({
                "type": role,
                "uuid": uuid::Uuid::new_v4().to_string(),
                "sessionId": target_sid,
                "cwd": project_path,
                "timestamp": ev.ts,
                "message": {
                    "role": role,
                    "content": ev.content,
                }
            })
            .to_string(),
        );
    }
    lines.push(
        json!({
            "type": "custom-title",
            "sessionId": target_sid,
            "customTitle": title,
        })
        .to_string(),
    );
    atomic_write(&path, format!("{}\n", lines.join("\n")).as_bytes())?;
    Ok((path, String::new()))
}

/// Build a redacted selective handoff draft from chosen sessions, events, and memory cards.
pub fn build_handoff_draft(db: &MemoryDb, req: &HandoffDraftRequest) -> Result<HandoffDraft> {
    let mut md = String::new();
    let raw_title = req
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{} → {} Handoff", req.project, req.target_agent));
    let mut redacted_count = 0usize;
    let (title, title_c) = redact_with_count(&raw_title);
    redacted_count += title_c;
    let mut resolved_project_path: Option<String> = None;

    md.push_str(&format!("# {title}\n\n"));
    md.push_str(&format!(
        "- Project: `{}`\n- Target Agent: `{}`\n- Generated: `{}`\n\n",
        req.project,
        req.target_agent,
        now_iso_and_epoch().0
    ));

    if !req.memory_ids.is_empty() {
        md.push_str("## Selected Project Context\n\n");
        for mid in &req.memory_ids {
            if let Some(mem) = get_memory(db, mid)? {
                if mem.status != "active" {
                    return Err(MemoryError::InvalidInput(format!(
                        "memory {mid} is not active (status={})",
                        mem.status
                    )));
                }
                if mem.scope == "project" && mem.project != req.project {
                    return Err(MemoryError::InvalidInput(format!(
                        "memory {mid} belongs to project '{}', not '{}'",
                        mem.project, req.project
                    )));
                }
                let (clean_mem_title, tc) = redact_with_count(&mem.title);
                let (body, bc) = redact_with_count(&mem.body);
                redacted_count += tc + bc;
                md.push_str(&format!("### {}\n\n{}\n\n", clean_mem_title, body.trim()));
            }
        }
    }

    // Validate all requested session IDs up front (ownership, privacy, and git path resolution).
    let mut validated_sessions = Vec::new();
    for sid in &req.session_ids {
        if let Some(detail) = db.get_session_detail(sid, 1)? {
            if detail.session.project != req.project {
                return Err(MemoryError::InvalidInput(format!(
                    "session {sid} belongs to project '{}', not '{}'",
                    detail.session.project, req.project
                )));
            }
            if detail.session.is_private {
                return Err(MemoryError::InvalidInput(format!(
                    "session {sid} is marked private and cannot be included in a handoff"
                )));
            }
            if resolved_project_path.is_none() && !detail.session.project_path.trim().is_empty() {
                resolved_project_path = Some(detail.session.project_path.clone());
            }
            validated_sessions.push(detail.session);
        }
    }

    if !req.event_ids.is_empty() {
        md.push_str("## Selected Conversation Highlights\n\n");
        for eid in &req.event_ids {
            if let Some((role, content, ev_project, is_private, ev_ppath)) = db
                .conn()
                .query_row(
                    "SELECT e.role, e.content, e.project, COALESCE(s.is_private, 0), e.project_path
                     FROM events e
                     JOIN sessions s ON s.session_id = e.session_id
                     WHERE e.id = ?1",
                    params![eid],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    },
                )
                .optional()?
            {
                if ev_project != req.project {
                    return Err(MemoryError::InvalidInput(format!(
                        "event {eid} belongs to project '{ev_project}', not '{}'",
                        req.project
                    )));
                }
                if is_private != 0 {
                    return Err(MemoryError::InvalidInput(format!(
                        "event {eid} belongs to a private session and cannot be included in a handoff"
                    )));
                }
                if resolved_project_path.is_none() && !ev_ppath.trim().is_empty() {
                    resolved_project_path = Some(ev_ppath);
                }
                let (clean, c) = redact_with_count(&content);
                redacted_count += c;
                md.push_str(&format!("**{}**: {}\n\n", role, truncate_chars(clean.trim(), 800)));
            }
        }
    } else if !validated_sessions.is_empty() {
        md.push_str("## Source Sessions\n\n");
        for session in &validated_sessions {
            let (clean_sess_title, tc) = redact_with_count(&session.title);
            redacted_count += tc;
            md.push_str(&format!("### {} ({})\n\n", clean_sess_title, session.source));
            for ev in db.get_session_tail_turns(&session.session_id, 6)? {
                let (clean, c) = redact_with_count(&ev.content);
                redacted_count += c;
                md.push_str(&format!("- **{}**: {}\n", ev.role, truncate_chars(clean.trim(), 320)));
            }
            md.push('\n');
        }
    }

    if resolved_project_path.is_none() {
        resolved_project_path = db
            .conn()
            .query_row(
                "SELECT project_path FROM sessions
                 WHERE project = ?1 AND TRIM(project_path) != '' AND COALESCE(is_private, 0) = 0
                 ORDER BY last_ts_epoch DESC LIMIT 1",
                params![req.project],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
    }

    if let Some(ref ppath) = resolved_project_path {
        if let Some(snapshot) = collect_git_snapshot(Path::new(ppath)) {
            let (clean_snapshot, sc) = redact_with_count(&snapshot);
            redacted_count += sc;
            md.push_str(&clean_snapshot);
        }
    }

    if let Some(ref steps) = req.next_steps {
        let (clean, c) = redact_with_count(steps.trim());
        redacted_count += c;
        if !clean.is_empty() {
            md.push_str("## Next Steps\n\n");
            md.push_str(&clean);
            md.push_str("\n\n");
        }
    }

    // Open Questions is omitted unless concrete unresolved questions exist; do not
    // emit an empty placeholder section.

    let token_estimate = estimate_tokens(&md);
    Ok(HandoffDraft {
        project: req.project.clone(),
        title,
        target_agent: req.target_agent.clone(),
        source_session_ids: req.session_ids.clone(),
        selected_memory_ids: req.memory_ids.clone(),
        content_md: md,
        redacted_count,
        token_estimate,
    })
}

fn truncate_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() <= max_lines {
        return lines.join("\n");
    }
    let extra = lines.len() - max_lines;
    let mut out = lines[..max_lines].join("\n");
    out.push_str(&format!("\n... (+{extra} more lines)"));
    out
}

fn run_git_readonly(repo: &Path, args: &[&str], timeout: std::time::Duration) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Instant;

    let mut cmd = Command::new("git");
    cmd.args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    configure_background_command(&mut cmd);

    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        const MAX_CAPTURE: usize = 64 * 1024;
        let mut captured = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if captured.len() < MAX_CAPTURE {
                let keep = (MAX_CAPTURE - captured.len()).min(n);
                captured.extend_from_slice(&chunk[..keep]);
            }
        }
        let _ = tx.send(captured);
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    let bytes = rx
        .recv_timeout(remaining.max(std::time::Duration::from_millis(20)))
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn collect_git_snapshot(repo: &Path) -> Option<String> {
    if !repo.is_dir() || !repo.join(".git").exists() {
        return None;
    }
    let timeout = std::time::Duration::from_millis(500);
    let branch = run_git_readonly(repo, &["rev-parse", "--abbrev-ref", "HEAD"], timeout)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let head = run_git_readonly(repo, &["rev-parse", "--short", "HEAD"], timeout)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let status = run_git_readonly(repo, &["status", "--short"], timeout);
    let diff_stat = run_git_readonly(repo, &["diff", "--stat"], timeout);

    if branch.is_none() && head.is_none() && status.is_none() && diff_stat.is_none() {
        return None;
    }

    let mut out = String::from("## Repository Snapshot\n\n");
    if let Some(b) = branch {
        out.push_str(&format!("- Branch: `{b}`\n"));
    }
    if let Some(h) = head {
        out.push_str(&format!("- HEAD: `{h}`\n"));
    }
    if let Some(st) = status {
        let trimmed = truncate_lines(&st, 20);
        if trimmed.is_empty() {
            out.push_str("- Status: clean\n");
        } else {
            out.push_str(&format!("\n### Working Tree (`git status --short`)\n\n```text\n{trimmed}\n```\n"));
        }
    }
    if let Some(ds) = diff_stat {
        let trimmed = truncate_lines(&ds, 20);
        if !trimmed.is_empty() {
            out.push_str(&format!("\n### Diff Summary (`git diff --stat`)\n\n```text\n{trimmed}\n```\n"));
        }
    }
    out.push('\n');
    Some(out)
}

fn resolve_safe_repo_handoff_path(repo: &str) -> Result<PathBuf> {
    let trimmed = repo.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(MemoryError::InvalidInput(
            "write_repo_file path must not be empty".into(),
        ));
    }
    let repo_path = Path::new(trimmed);
    if repo_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(MemoryError::InvalidInput(
            "write_repo_file path must not contain '..' traversal segments".into(),
        ));
    }
    if repo_path.exists() {
        if !repo_path.is_dir() {
            return Err(MemoryError::InvalidInput(
                "write_repo_file path must be a directory".into(),
            ));
        }
        let repo_canon = fs::canonicalize(repo_path)?;
        let ai_dir = repo_canon.join(".ai-memory");
        if ai_dir.exists() {
            let ai_dir_canon = fs::canonicalize(&ai_dir)?;
            if !ai_dir_canon.starts_with(&repo_canon) {
                return Err(MemoryError::InvalidInput(
                    "write_repo_file .ai-memory directory escapes repository root".into(),
                ));
            }
        }
        let target = ai_dir.join("HANDOFF.md");
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                if let Ok(target_canon) = fs::canonicalize(&target) {
                    if !target_canon.starts_with(&repo_canon) {
                        return Err(MemoryError::InvalidInput(
                            "write_repo_file HANDOFF.md symlink escapes repository root".into(),
                        ));
                    }
                } else {
                    return Err(MemoryError::InvalidInput(
                        "write_repo_file HANDOFF.md is a dangling symlink".into(),
                    ));
                }
            }
        }
        Ok(target)
    } else {
        Ok(repo_path.join(".ai-memory").join("HANDOFF.md"))
    }
}

/// Persist a selective handoff draft, optionally marking it `is_active_next` for the project
/// and exporting `<repo>/.ai-memory/HANDOFF.md` with backup.
pub fn save_handoff(
    db: &MemoryDb,
    home: &MemoryHome,
    req: &SaveHandoffRequest,
) -> Result<HandoffRecord> {
    let id = uuid::Uuid::new_v4().to_string();
    let (now, _) = now_iso_and_epoch();
    let (clean_md, _) = redact_with_count(&req.draft.content_md);

    let mut backup_path: Option<String> = None;
    if let Some(ref repo) = req.write_repo_file {
        let target = resolve_safe_repo_handoff_path(repo)?;
        if let Some(bak) = backup_file(&target, &home.backups_dir(), "handoff-md")? {
            backup_path = Some(bak.to_string_lossy().into_owned());
        }
        atomic_write(&target, clean_md.as_bytes())?;
    }

    let tx = db.conn().unchecked_transaction()?;
    if req.set_active_next {
        tx.execute(
            "UPDATE handoffs SET is_active_next = 0 WHERE project = ?1",
            params![req.draft.project],
        )?;
    }
    tx.execute(
        "INSERT INTO handoffs (
            id, project, title, mode, target_agent, source_session_ids_json,
            selected_memory_ids_json, content_md, resume_command, backup_path,
            is_active_next, created_at
        ) VALUES (?1, ?2, ?3, 'selective_handoff', ?4, ?5, ?6, ?7, '', ?8, ?9, ?10)",
        params![
            id,
            req.draft.project,
            req.draft.title,
            req.draft.target_agent,
            serde_json::to_string(&req.draft.source_session_ids)?,
            serde_json::to_string(&req.draft.selected_memory_ids)?,
            clean_md,
            backup_path,
            if req.set_active_next { 1 } else { 0 },
            now,
        ],
    )?;
    tx.commit()?;

    db.conn()
        .query_row(
            "SELECT id, project, title, mode, target_agent, source_session_ids_json,
                    selected_memory_ids_json, content_md, resume_command, backup_path,
                    is_active_next, created_at
             FROM handoffs WHERE id = ?1",
            params![id],
            map_handoff_row,
        )
        .map_err(Into::into)
}

pub fn list_handoffs(db: &MemoryDb, project: Option<&str>) -> Result<Vec<HandoffRecord>> {
    let mut sql = String::from(
        "SELECT id, project, title, mode, target_agent, source_session_ids_json,
                selected_memory_ids_json, content_md, resume_command, backup_path,
                is_active_next, created_at
         FROM handoffs",
    );
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(p) = project.map(str::trim).filter(|s| !s.is_empty()) {
        sql.push_str(" WHERE project = ?1");
        vals.push(rusqlite::types::Value::Text(p.to_string()));
    }
    sql.push_str(" ORDER BY is_active_next DESC, created_at DESC");

    let mut stmt = db.conn().prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(vals), map_handoff_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Toggle `is_active_next` for a saved handoff record. When turning `active` on,
/// clears `is_active_next` on all other handoffs in the same project atomically.
pub fn set_handoff_active_next(db: &MemoryDb, handoff_id: &str, active: bool) -> Result<bool> {
    let project: Option<String> = db
        .conn()
        .query_row(
            "SELECT project FROM handoffs WHERE id = ?1",
            params![handoff_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(project) = project else {
        return Ok(false);
    };
    let tx = db.conn().unchecked_transaction()?;
    if active {
        tx.execute(
            "UPDATE handoffs SET is_active_next = 0 WHERE project = ?1",
            params![project],
        )?;
    }
    tx.execute(
        "UPDATE handoffs SET is_active_next = ?1 WHERE id = ?2",
        params![if active { 1 } else { 0 }, handoff_id],
    )?;
    tx.commit()?;
    Ok(true)
}

/// Delete a saved handoff record by ID. Returns `true` if a row was removed.
pub fn delete_handoff(db: &MemoryDb, handoff_id: &str) -> Result<bool> {
    let rows = db
        .conn()
        .execute("DELETE FROM handoffs WHERE id = ?1", params![handoff_id])?;
    Ok(rows > 0)
}

fn compute_migration_fingerprint(
    source_session_id: &str,
    target_agent: &str,
    include_l0_brief: bool,
    selected_event_ids: Option<&[i64]>,
    selected: &[EventRecord],
    latest_source: Option<(i64, i64)>,
) -> String {
    let selection_repr = match selected_event_ids {
        Some(ids) if !ids.is_empty() => {
            let mut sorted: Vec<i64> = selected.iter().map(|e| e.id).collect();
            sorted.sort_unstable();
            sorted.dedup();
            serde_json::to_string(&sorted).unwrap_or_default()
        }
        _ => "ALL".to_string(),
    };
    let (latest_id, latest_ts) = latest_source.unwrap_or((0, 0));
    let payload = json!({
        "source_session_id": source_session_id,
        "target_agent": target_agent,
        "include_l0_brief": include_l0_brief,
        "selected": selection_repr,
        "latest_event_id": latest_id,
        "latest_ts_epoch": latest_ts,
    })
    .to_string();
    sha256_hex_short(&payload, 16)
}

fn find_reusable_migration(
    db: &MemoryDb,
    source_session_id: &str,
    target_agent: &str,
    migration_fp: &str,
) -> Result<Option<HandoffRecord>> {
    let needle = format!("\"{source_session_id}\"");
    let fp_marker = format!("<!-- migration_fp: {migration_fp} -->");
    let mut stmt = db.conn().prepare(
        "SELECT id, project, title, mode, target_agent, source_session_ids_json,
                selected_memory_ids_json, content_md, resume_command, backup_path,
                is_active_next, created_at
         FROM handoffs
         WHERE mode = 'native_migration'
           AND target_agent = ?1
           AND source_session_ids_json LIKE '%' || ?2 || '%'
           AND content_md LIKE '%' || ?3 || '%'
         ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map(params![target_agent, needle, fp_marker], map_handoff_row)?;
    for row in rows {
        let rec = row?;
        if rec.source_session_ids.iter().any(|s| s == source_session_id)
            && extract_meta_migration_fp(&rec.content_md).as_deref() == Some(migration_fp)
            && extract_meta_target_path(&rec.content_md)
                .map(|p| Path::new(&p).exists())
                .unwrap_or(false)
        {
            return Ok(Some(rec));
        }
    }
    Ok(None)
}

fn extract_meta_comment(md: &str, key: &str) -> Option<String> {
    let prefix = format!("<!-- {key}: ");
    let start = md.find(&prefix)? + prefix.len();
    let end = md[start..].find(" -->")? + start;
    Some(md[start..end].trim().to_string())
}

fn extract_meta_target_path(md: &str) -> Option<String> {
    extract_meta_comment(md, "target_path")
}

fn extract_meta_migration_fp(md: &str) -> Option<String> {
    extract_meta_comment(md, "migration_fp")
}

fn extract_resume_id(cmd: &str) -> Option<String> {
    cmd.split_whitespace().last().map(str::to_string)
}

pub(crate) fn map_handoff_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HandoffRecord> {
    let src_json: String = row.get(5)?;
    let mem_json: String = row.get(6)?;
    Ok(HandoffRecord {
        id: row.get(0)?,
        project: row.get(1)?,
        title: row.get(2)?,
        mode: row.get(3)?,
        target_agent: row.get(4)?,
        source_session_ids: serde_json::from_str(&src_json).unwrap_or_default(),
        selected_memory_ids: serde_json::from_str(&mem_json).unwrap_or_default(),
        content_md: row.get(7)?,
        resume_command: row.get(8)?,
        backup_path: row.get(9)?,
        is_active_next: row.get::<_, i64>(10)? != 0,
        created_at: row.get(11)?,
    })
}
