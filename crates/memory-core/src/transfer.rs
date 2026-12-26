use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::config::{atomic_write, backup_file, MemoryHome};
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
}

impl TargetRoots {
    pub fn default_local() -> Self {
        let home = crate::config::resolve_user_home_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            claude_root: home.join(".claude"),
            codex_root: home.join(".codex"),
            dsh_root: home.join(".dsh"),
            opencode_db_path: crate::adapters::default_opencode_db_path(&home),
            antigravity_root: crate::adapters::default_antigravity_sessions_dir(&home),
            zcode_root: home.join(".zcode"),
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
        }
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
        .get_session_detail(&req.session_id, 5000)?
        .ok_or_else(|| MemoryError::NotFound(format!("session {}", req.session_id)))?;

    // Check idempotent reuse when force_new is false
    if !req.force_new {
        if let Some(existing) = find_reusable_migration(db, &req.session_id, &target)? {
            if let Some(target_path) = extract_meta_target_path(&existing.content_md) {
                if Path::new(&target_path).exists() {
                    let target_sid = extract_resume_id(&existing.resume_command)
                        .unwrap_or_else(|| existing.id.clone());
                    return Ok(MigrationResult {
                        handoff_id: existing.id,
                        source_session_id: req.session_id.clone(),
                        target_agent: target,
                        target_session_id: target_sid,
                        target_path,
                        resume_command: existing.resume_command,
                        backup_path: existing.backup_path,
                        support: MigrationSupport::Native,
                        reused: true,
                        events_written: 0,
                        secrets_redacted: 0,
                        warnings: vec!["Reused existing native migration (force_new=false)".into()],
                    });
                }
            }
        }
    }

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

    let mut redacted_events = Vec::with_capacity(selected.len());
    let mut secrets_redacted = 0usize;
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
            &detail.session.title,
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
            title: detail.session.title.clone(),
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
                    "aiTitle": detail.session.title,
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
                    "data": { "title": detail.session.title, "source": "memory-recall" }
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
            backup_path = backup_file(&targets.opencode_db_path, &home.backups_dir(), "migrate-opencode")?;
            write_opencode_session(
                &targets.opencode_db_path,
                &target_sid,
                &detail.session.project,
                &project_path,
                &detail.session.title,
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
                        "title": detail.session.title,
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
                MigrationSupport::Native,
            )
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
        "<!-- target_path: {target_path_str} -->\n# Native Migration: {}\n\n- Source session: `{}` ({})\n- Target agent: `{target}`\n- Target session: `{target_sid}`\n- Resume command: `{resume_command}`\n- Events written: {}\n- Secrets redacted: {secrets_redacted}\n",
        detail.session.title,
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
            format!("Migrate: {}", detail.session.title),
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
        "[memory-recall handoff] This session was migrated from `{source}` session `{session_id}` (\"{title}\", project `{project}`). The full prior conversation follows; continue from where it left off.\n"
    );
    match l0_body {
        Some(body) => {
            out.push_str("\n## Project L0 brief\n\n");
            out.push_str(body.trim());
            out.push('\n');
        }
        None => out.push_str("\n(No active L0 brief exists for this project.)\n"),
    }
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

/// Build a redacted selective handoff draft from chosen sessions, events, and memory cards.
pub fn build_handoff_draft(db: &MemoryDb, req: &HandoffDraftRequest) -> Result<HandoffDraft> {
    let mut md = String::new();
    let title = req
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{} → {} Handoff", req.project, req.target_agent));
    let mut redacted_count = 0usize;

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
                let (body, c) = redact_with_count(&mem.body);
                redacted_count += c;
                md.push_str(&format!("### {}\n\n{}\n\n", mem.title, body.trim()));
            }
        }
    }

    if !req.event_ids.is_empty() {
        md.push_str("## Selected Conversation Highlights\n\n");
        for eid in &req.event_ids {
            if let Some((role, content)) = db
                .conn()
                .query_row(
                    "SELECT role, content FROM events WHERE id = ?1",
                    params![eid],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                let (clean, c) = redact_with_count(&content);
                redacted_count += c;
                md.push_str(&format!("**{}**: {}\n\n", role, truncate_chars(clean.trim(), 800)));
            }
        }
    } else if !req.session_ids.is_empty() {
        md.push_str("## Source Sessions\n\n");
        for sid in &req.session_ids {
            if let Some(detail) = db.get_session_detail(sid, 200)? {
                md.push_str(&format!("### {} ({})\n\n", detail.session.title, detail.session.source));
                for ev in detail.events.iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
                    if !matches!(ev.role.as_str(), "user" | "assistant") {
                        continue;
                    }
                    let (clean, c) = redact_with_count(&ev.content);
                    redacted_count += c;
                    md.push_str(&format!("- **{}**: {}\n", ev.role, truncate_chars(clean.trim(), 320)));
                }
                md.push('\n');
            }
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

    if req.include_open_questions {
        md.push_str("## Open Questions\n\n- Confirm any assumptions before editing production files.\n");
    }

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
        let target = Path::new(repo).join(".ai-memory/HANDOFF.md");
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

fn find_reusable_migration(
    db: &MemoryDb,
    source_session_id: &str,
    target_agent: &str,
) -> Result<Option<HandoffRecord>> {
    let needle = format!("\"{source_session_id}\"");
    db.conn()
        .query_row(
            "SELECT id, project, title, mode, target_agent, source_session_ids_json,
                    selected_memory_ids_json, content_md, resume_command, backup_path,
                    is_active_next, created_at
             FROM handoffs
             WHERE mode = 'native_migration'
               AND target_agent = ?1
               AND source_session_ids_json LIKE '%' || ?2 || '%'
             ORDER BY created_at DESC LIMIT 1",
            params![target_agent, needle],
            map_handoff_row,
        )
        .optional()
        .map_err(Into::into)
}

fn extract_meta_target_path(md: &str) -> Option<String> {
    let prefix = "<!-- target_path: ";
    let start = md.find(prefix)? + prefix.len();
    let end = md[start..].find(" -->")? + start;
    Some(md[start..end].trim().to_string())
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
