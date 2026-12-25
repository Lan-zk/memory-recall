//! Headless CLI Agent Organizer: detects local coding-agent CLIs (`claude`, `codex`,
//! `opencode`, `dsh`), builds token-budgeted redacted session digests, invokes agents in
//! isolated headless mode with progress/cancel/timeout control, parses strict JSON output,
//! and applies brief/card/obsolete updates safely.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::resolve_user_home_dir;
use crate::db::MemoryDb;
use crate::distill::{is_candidate_noise, is_xml_noise};
use crate::error::{MemoryError, Result};
use crate::memory_mgr::{invalidate_memory, list_memories, propose_memory, read_l0, write_l0};
use crate::models::{MemoryInput, MemoryRecord, SessionFilter};
use crate::native_memories::list_native_memories;
use crate::redact::redact_secrets;
use crate::text::{compact_whitespace, estimate_tokens, now_iso_and_epoch, truncate_chars};

const DEFAULT_AGENT_TIMEOUT_SECS: u64 = 180;
const CANCEL_POLL_MS: u64 = 150;
const PROGRESS_TICK_MS: u64 = 400;
const DIGEST_PREVIEW_CHARS: usize = 1200;
const MAX_EVENTS_PER_SESSION: usize = 80;

/// How a detected CLI executable should be launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliLaunchKind {
    Direct,
    CmdScript,
    PowerShellScript,
}

/// Metadata and availability for a supported headless CLI coding agent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CliAgentInfo {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub executable_path: Option<PathBuf>,
    pub launch_kind: CliLaunchKind,
    pub models: Vec<String>,
    pub efforts: Vec<String>,
    pub supports_effort: bool,
    pub default_model: String,
    pub default_effort: String,
}

/// Controls whether organizer results queue for review or apply directly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeWriteMode {
    #[default]
    PendingReview,
    DirectApply,
}

fn default_true() -> bool {
    true
}

/// Input parameters for previewing and executing a headless CLI organize run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeRequest {
    pub project_key: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub days: Option<u32>,
    pub sources: Vec<String>,
    pub max_sessions: usize,
    pub token_cap: usize,
    pub generate_brief: bool,
    pub extract_memories: bool,
    pub check_obsolete: bool,
    pub write_mode: OrganizeWriteMode,
    #[serde(default = "default_true")]
    pub include_native_memories: bool,
}

impl Default for OrganizeRequest {
    fn default() -> Self {
        Self {
            project_key: String::new(),
            agent_id: "claude".to_string(),
            model: None,
            effort: None,
            days: Some(30),
            sources: Vec::new(),
            max_sessions: 25,
            token_cap: 24_000,
            generate_brief: true,
            extract_memories: true,
            check_obsolete: true,
            write_mode: OrganizeWriteMode::PendingReview,
            include_native_memories: true,
        }
    }
}

/// Read-only scope estimate and redacted digest prepared before invoking any CLI agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizePreview {
    pub project_key: String,
    pub project_name: String,
    pub session_count: usize,
    pub event_count: usize,
    pub excluded_noise_count: usize,
    pub estimated_input_tokens: usize,
    pub estimated_output_tokens: usize,
    pub token_cap: usize,
    pub will_truncate: bool,
    pub sources_breakdown: Vec<(String, usize)>,
    pub existing_memory_count: usize,
    pub native_memory_count: usize,
    pub global_native_memory_count: usize,
    pub digest_preview: String,
    pub digest: String,
}

/// Lifecycle stage reported during an organize run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeStage {
    Preparing,
    RunningAgent,
    Parsing,
    Applying,
    Done,
    Cancelled,
    Failed,
}

/// Progress snapshot delivered to UI or CLI callbacks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeProgress {
    pub stage: OrganizeStage,
    pub percent: u8,
    pub elapsed_ms: u64,
    pub message: String,
}

/// One memory card extracted (and persisted, unless filtered) by the organizer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizedCardPreview {
    pub memory_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub confidence: f32,
    pub status: String,
    pub evidence_event_ids: Vec<i64>,
}

/// Parsed card prior to DB insertion.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ParsedOrganizeCard {
    pub kind: String,
    pub title: String,
    pub content: String,
    pub confidence: f32,
    pub evidence_event_ids: Vec<i64>,
}

/// Structured result extracted from raw agent CLI output.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ParsedOrganizeOutput {
    pub brief: Option<String>,
    pub cards: Vec<ParsedOrganizeCard>,
    pub obsolete_memory_ids: Vec<String>,
    pub actual_input_tokens: Option<u64>,
    pub actual_output_tokens: Option<u64>,
    pub raw_warning: Option<String>,
}

/// Final outcome returned after parsing and applying an organize run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeResult {
    pub agent_id: String,
    pub model_used: Option<String>,
    pub effort_used: Option<String>,
    pub elapsed_ms: u64,
    pub estimated_input_tokens: usize,
    pub actual_input_tokens: Option<u64>,
    pub actual_output_tokens: Option<u64>,
    pub proposed_brief: Option<String>,
    pub brief_applied: bool,
    pub cards: Vec<OrganizedCardPreview>,
    pub obsolete_memory_ids: Vec<String>,
    pub obsolete_marked_count: usize,
    pub raw_warning: Option<String>,
}

/// Concrete OS command specification built for a CLI agent invocation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CliCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub stdin_text: Option<String>,
    pub output_file: Option<PathBuf>,
}

/// Raw outputs returned by executing a [`CliCommandSpec`].
#[derive(Debug, Clone, Default)]
pub struct CliRunnerOutput {
    pub stdout: String,
    pub stderr: String,
    pub output_file_text: Option<String>,
    pub exit_code: Option<i32>,
    pub cancelled: bool,
    pub timed_out: bool,
}

struct AgentPreset {
    id: &'static str,
    label: &'static str,
    models: &'static [&'static str],
    efforts: &'static [&'static str],
    supports_effort: bool,
    default_model: &'static str,
    default_effort: &'static str,
}

const AGENT_PRESETS: &[AgentPreset] = &[
    AgentPreset {
        id: "claude",
        label: "Claude Code",
        models: &["default", "sonnet", "opus", "haiku"],
        efforts: &["low", "medium", "high", "max"],
        supports_effort: true,
        default_model: "default",
        default_effort: "medium",
    },
    AgentPreset {
        id: "codex",
        label: "Codex CLI",
        models: &["default", "gpt-5.4", "gpt-5.3-codex", "o3"],
        efforts: &["low", "medium", "high", "xhigh"],
        supports_effort: true,
        default_model: "default",
        default_effort: "medium",
    },
    AgentPreset {
        id: "opencode",
        label: "OpenCode",
        models: &["default"],
        efforts: &["minimal", "low", "medium", "high", "max"],
        supports_effort: true,
        default_model: "default",
        default_effort: "medium",
    },
    AgentPreset {
        id: "dsh",
        label: "DSH",
        models: &["default"],
        efforts: &["medium"],
        supports_effort: false,
        default_model: "default",
        default_effort: "medium",
    },
];

/// Probe `PATH` and common per-OS installation directories for supported headless CLI agents.
pub fn detect_cli_agents() -> Vec<CliAgentInfo> {
    let search_dirs = default_cli_search_dirs();
    AGENT_PRESETS
        .iter()
        .map(|preset| {
            let resolved = resolve_executable_in_dirs(preset.id, &search_dirs, cfg!(windows));
            let (available, executable_path, launch_kind) = match resolved {
                Some((path, kind)) => (true, Some(path), kind),
                None => (false, None, CliLaunchKind::Direct),
            };
            CliAgentInfo {
                id: preset.id.to_string(),
                label: preset.label.to_string(),
                available,
                executable_path,
                launch_kind,
                models: preset.models.iter().map(|s| (*s).to_string()).collect(),
                efforts: preset.efforts.iter().map(|s| (*s).to_string()).collect(),
                supports_effort: preset.supports_effort,
                default_model: preset.default_model.to_string(),
                default_effort: preset.default_effort.to_string(),
            }
        })
        .collect()
}

fn default_cli_search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut push = |p: PathBuf| {
        if !p.as_os_str().is_empty() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    };

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            push(dir);
        }
    }

    let home = resolve_user_home_dir();
    if cfg!(windows) {
        if let Some(ref h) = home {
            push(h.join(".local").join("bin"));
            push(h.join(".bun").join("bin"));
        }
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            push(PathBuf::from(appdata).join("npm"));
        }
    } else {
        if let Some(ref h) = home {
            push(h.join(".local/bin"));
        }
        push(PathBuf::from("/opt/homebrew/bin"));
        push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

pub(crate) fn resolve_executable_in_dirs(
    name: &str,
    dirs: &[PathBuf],
    is_windows: bool,
) -> Option<(PathBuf, CliLaunchKind)> {
    if is_windows {
        let candidates = [
            (format!("{name}.exe"), CliLaunchKind::Direct),
            (format!("{name}.cmd"), CliLaunchKind::CmdScript),
            (format!("{name}.bat"), CliLaunchKind::CmdScript),
            (format!("{name}.ps1"), CliLaunchKind::PowerShellScript),
        ];
        for dir in dirs {
            for (file_name, kind) in &candidates {
                let p = dir.join(file_name);
                if p.is_file() {
                    return Some((p, *kind));
                }
            }
        }
        None
    } else {
        for dir in dirs {
            let p = dir.join(name);
            if p.is_file() && is_executable_unix(&p) {
                return Some((p, CliLaunchKind::Direct));
            }
        }
        None
    }
}

#[cfg(unix)]
fn is_executable_unix(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_unix(path: &Path) -> bool {
    path.is_file()
}

/// Build a redacted, token-capped conversation digest preview without launching any agent.
pub fn preview_organize_scope(db: &MemoryDb, req: &OrganizeRequest) -> Result<OrganizePreview> {
    let project_key = req.project_key.trim().to_string();
    let max_sessions = req.max_sessions.clamp(1, 200);
    let token_cap = req.token_cap.max(128);
    let since_epoch = req.days.filter(|&d| d > 0).map(|d| {
        let (_, now_ep) = now_iso_and_epoch();
        now_ep.saturating_sub((d as i64).saturating_mul(86_400))
    });

    let source_filter: HashSet<String> = req
        .sources
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let fetch_limit = if source_filter.is_empty() {
        max_sessions
    } else {
        (max_sessions * 4).clamp(100, 1000)
    };

    let mut sessions = if project_key.is_empty() {
        Vec::new()
    } else {
        db.list_sessions(&SessionFilter {
            project: Some(project_key.clone()),
            since_epoch,
            include_private: false,
            limit: Some(fetch_limit),
            ..Default::default()
        })?
    };

    if !source_filter.is_empty() {
        sessions.retain(|s| source_filter.contains(&s.source.to_ascii_lowercase()));
    }
    sessions.truncate(max_sessions);

    let existing_memories = if project_key.is_empty() {
        Vec::new()
    } else {
        list_memories(db, Some("project"), Some(&project_key), None, None)?
            .into_iter()
            .filter(|m| m.status != "archived")
            .collect()
    };
    let existing_memory_count = existing_memories.len();

    let mut sources_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut digest_parts: Vec<String> = Vec::new();
    let mut used_tokens = 0usize;
    let mut event_count = 0usize;
    let mut excluded_noise_count = 0usize;
    let mut will_truncate = false;
    let mut native_memory_count = 0usize;
    let mut global_native_memory_count = 0usize;

    if req.include_native_memories {
        let mut proj_native = if project_key.is_empty() {
            Vec::new()
        } else {
            list_native_memories(db, Some("project"), Some(&project_key), None, false)?
        };
        let mut global_native = list_native_memories(db, Some("global"), None, None, false)?;
        if !source_filter.is_empty() {
            proj_native.retain(|m| source_filter.contains(&m.source_agent.to_ascii_lowercase()));
            global_native.retain(|m| source_filter.contains(&m.source_agent.to_ascii_lowercase()));
        }

        if !proj_native.is_empty() || !global_native.is_empty() {
            let section_hdr = "## 各 Agent 原生记忆（跨 Agent 去重整合）".to_string();
            let hdr_tokens = estimate_tokens(&section_hdr);
            if used_tokens + hdr_tokens <= token_cap {
                let mut native_lines = vec![section_hdr];
                used_tokens += hdr_tokens;
                for m in &proj_native {
                    let line = format!(
                        "- [native:project agent={} kind={}] {} — {}",
                        m.source_agent,
                        m.kind,
                        truncate_chars(&redact_secrets(&m.title), 64),
                        truncate_chars(&compact_whitespace(&redact_secrets(&m.body)), 240)
                    );
                    let lt = estimate_tokens(&line);
                    if used_tokens + lt > token_cap {
                        will_truncate = true;
                        break;
                    }
                    native_lines.push(line);
                    used_tokens += lt;
                    native_memory_count += 1;
                }
                if !will_truncate {
                    for m in global_native.iter().take(10) {
                        let line = format!(
                            "- [native:global agent={} kind={}] {} — {}",
                            m.source_agent,
                            m.kind,
                            truncate_chars(&redact_secrets(&m.title), 64),
                            truncate_chars(&compact_whitespace(&redact_secrets(&m.body)), 160)
                        );
                        let lt = estimate_tokens(&line);
                        if used_tokens + lt > token_cap {
                            will_truncate = true;
                            break;
                        }
                        native_lines.push(line);
                        used_tokens += lt;
                        global_native_memory_count += 1;
                    }
                }
                if native_lines.len() > 1 {
                    digest_parts.push(native_lines.join("\n"));
                }
            } else {
                will_truncate = true;
            }
        }
    }

    'outer: for sess in &sessions {
        let Some(detail) = db.get_session_detail(&sess.session_id, MAX_EVENTS_PER_SESSION)? else {
            continue;
        };
        let title_clean = compact_whitespace(&redact_secrets(&sess.title));
        let header = format!(
            "\n### Session {} [source={} title={}]",
            sess.session_id,
            sess.source,
            truncate_chars(&title_clean, 64)
        );
        let header_tokens = estimate_tokens(&header);
        if used_tokens + header_tokens > token_cap && !digest_parts.is_empty() {
            will_truncate = true;
            break 'outer;
        }
        let mut added_session_header = false;

        for ev in &detail.events {
            if ev.role.eq_ignore_ascii_case("tool") {
                excluded_noise_count += 1;
                continue;
            }
            let raw = ev.content.trim();
            if raw.is_empty() {
                excluded_noise_count += 1;
                continue;
            }
            if is_xml_noise(raw) || is_candidate_noise(raw) {
                excluded_noise_count += 1;
                continue;
            }

            let redacted = compact_whitespace(&redact_secrets(raw));
            let clipped = truncate_chars(&redacted, 900);
            let date: String = ev.ts.chars().take(10).collect();
            let line = format!(
                "- [event:{} {} {}] {}",
                ev.id, ev.role, date, clipped
            );
            let line_tokens = estimate_tokens(&line);
            let extra_header = if added_session_header {
                0
            } else {
                header_tokens
            };

            if used_tokens + extra_header + line_tokens > token_cap {
                if digest_parts.is_empty() {
                    let remaining = token_cap.saturating_sub(extra_header).max(16);
                    let max_chars = (remaining * 2).min(clipped.chars().count());
                    if !added_session_header {
                        digest_parts.push(header.clone());
                        *sources_map.entry(sess.source.clone()).or_insert(0) += 1;
                    }
                    let short_line = format!(
                        "- [event:{} {} {}] {}",
                        ev.id,
                        ev.role,
                        date,
                        truncate_chars(&clipped, max_chars)
                    );
                    digest_parts.push(short_line);
                    event_count += 1;
                }
                will_truncate = true;
                break 'outer;
            }

            if !added_session_header {
                digest_parts.push(header.clone());
                used_tokens += header_tokens;
                *sources_map.entry(sess.source.clone()).or_insert(0) += 1;
                added_session_header = true;
            }
            digest_parts.push(line);
            used_tokens += line_tokens;
            event_count += 1;
        }
    }

    let digest = digest_parts.join("\n").trim().to_string();
    let estimated_input_tokens = estimate_tokens(&digest);
    let mut estimated_output_tokens = 0usize;
    if req.generate_brief {
        estimated_output_tokens += 260;
    }
    if req.extract_memories {
        estimated_output_tokens += 650;
    }
    if req.check_obsolete {
        estimated_output_tokens += 140;
    }
    let sources_breakdown: Vec<(String, usize)> = sources_map.into_iter().collect();
    let digest_preview = truncate_chars(&digest, DIGEST_PREVIEW_CHARS);

    Ok(OrganizePreview {
        project_key: project_key.clone(),
        project_name: project_key,
        session_count: sessions.len(),
        event_count,
        excluded_noise_count,
        estimated_input_tokens,
        estimated_output_tokens,
        token_cap,
        will_truncate,
        sources_breakdown,
        existing_memory_count,
        native_memory_count,
        global_native_memory_count,
        digest_preview,
        digest,
    })
}

/// Construct the exact OS command specification for invoking a supported CLI agent headlessly.
pub fn build_cli_command_spec(
    agent: &CliAgentInfo,
    req: &OrganizeRequest,
    prompt: &str,
    tmp_output_file: Option<&Path>,
) -> Result<CliCommandSpec> {
    let exe_str = agent
        .executable_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| agent.id.clone());

    let model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("default"));
    let effort = req
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .filter(|_| agent.supports_effort);

    let mut agent_args: Vec<String> = Vec::new();
    let mut stdin_text: Option<String> = None;
    let mut output_file: Option<PathBuf> = None;

    match agent.id.as_str() {
        "claude" => {
            agent_args.extend([
                "-p".to_string(),
                "--no-session-persistence".to_string(),
                "--tools".to_string(),
                String::new(),
                "--output-format".to_string(),
                "json".to_string(),
            ]);
            if let Some(m) = model {
                agent_args.push("--model".to_string());
                agent_args.push(m.to_string());
            }
            if let Some(e) = effort {
                agent_args.push("--effort".to_string());
                agent_args.push(e.to_string());
            }
            stdin_text = Some(prompt.to_string());
        }
        "codex" => {
            agent_args.extend([
                "exec".to_string(),
                "--ephemeral".to_string(),
                "--skip-git-repo-check".to_string(),
                "--sandbox".to_string(),
                "read-only".to_string(),
            ]);
            if let Some(m) = model {
                agent_args.push("-m".to_string());
                agent_args.push(m.to_string());
            }
            if let Some(e) = effort {
                agent_args.push("-c".to_string());
                agent_args.push(format!("model_reasoning_effort={e}"));
            }
            let out_path = tmp_output_file
                .map(Path::to_path_buf)
                .unwrap_or_else(|| {
                    std::env::temp_dir().join(format!("mrecall-codex-{}.txt", uuid::Uuid::new_v4()))
                });
            agent_args.push("-o".to_string());
            agent_args.push(out_path.to_string_lossy().into_owned());
            agent_args.push("-".to_string());
            output_file = Some(out_path);
            stdin_text = Some(prompt.to_string());
        }
        "opencode" => {
            agent_args.extend([
                "run".to_string(),
                "--format".to_string(),
                "json".to_string(),
            ]);
            if let Some(m) = model {
                agent_args.push("-m".to_string());
                agent_args.push(m.to_string());
            }
            if let Some(e) = effort {
                agent_args.push("--variant".to_string());
                agent_args.push(e.to_string());
            }
            agent_args.push(prompt.to_string());
        }
        "dsh" => {
            agent_args.push("headless".to_string());
            agent_args.push(prompt.to_string());
        }
        other => {
            return Err(MemoryError::Unsupported(format!(
                "unsupported CLI organizer agent: {other}"
            )));
        }
    }

    let (program, args) = match agent.launch_kind {
        CliLaunchKind::Direct => (exe_str, agent_args),
        CliLaunchKind::CmdScript => {
            let mut wrapped = Vec::with_capacity(agent_args.len() + 2);
            wrapped.push("/C".to_string());
            wrapped.push(exe_str);
            wrapped.extend(agent_args);
            ("cmd.exe".to_string(), wrapped)
        }
        CliLaunchKind::PowerShellScript => {
            let mut wrapped = Vec::with_capacity(agent_args.len() + 5);
            wrapped.push("-NoProfile".to_string());
            wrapped.push("-ExecutionPolicy".to_string());
            wrapped.push("Bypass".to_string());
            wrapped.push("-File".to_string());
            wrapped.push(exe_str);
            wrapped.extend(agent_args);
            ("powershell.exe".to_string(), wrapped)
        }
    };

    Ok(CliCommandSpec {
        program,
        args,
        stdin_text,
        output_file,
    })
}

/// Build the strict-JSON organizer prompt grounded solely in the redacted digest.
pub fn build_organize_prompt(
    req: &OrganizeRequest,
    preview: &OrganizePreview,
    existing_brief: Option<&str>,
    existing_memories: &[MemoryRecord],
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "你是项目 `{}` 的记忆整理助手。请仅依据下方脱敏对话摘要输出**严格 JSON**，不要调用任何工具，不要输出任何额外说明或客套话。\n\n",
        preview.project_key
    ));
    out.push_str("## 任务开关\n");
    out.push_str(&format!(
        "- generate_brief: {}\n- extract_memories: {}\n- check_obsolete: {}\n\n",
        req.generate_brief, req.extract_memories, req.check_obsolete
    ));
    out.push_str("## 输出格式（严格 JSON，使用中文）\n");
    out.push_str(
        "```json\n{\n  \"brief\": \"<= 6 行项目速览（技术栈、关键目录/命令、核心约定、当前主线）；若 generate_brief=false 或信息不足则返回 null\",\n  \"cards\": [\n    {\n      \"kind\": \"decision | rule | pitfall\",\n      \"title\": \"简短标题（6-28字）\",\n      \"content\": \"可复用结论与依据（禁止密钥、禁止 skill 注入或复述套话）\",\n      \"confidence\": 0.85,\n      \"evidence_event_ids\": [123]\n    }\n  ],\n  \"obsolete_memory_ids\": [\"已过时或被新决策替代的现有记忆 ID\"]\n}\n```\n\n",
    );
    out.push_str("约束：\n");
    out.push_str("- 只能引用摘要中真实出现的 `event:<id>`。\n");
    out.push_str("- 忽略 skill 注入提示、Agent 复述确认话术、临时 git/build 状态日志。\n");
    out.push_str("- 若 `extract_memories=false` 返回 `\"cards\": []`；若 `check_obsolete=false` 返回 `\"obsolete_memory_ids\": []`。\n");
    if req.include_native_memories {
        out.push_str("- 若摘要包含 `## 各 Agent 原生记忆（跨 Agent 去重整合）`，请融合不同 Agent 的原生记忆与近期会话：去重合并相同规则/偏好、识别并消解冲突（以最新有证据的结论为准）。\n");
    }
    out.push_str("- 不要编造目录、会话数统计或未出现的事实。\n\n");

    if req.generate_brief {
        if let Some(brief) = existing_brief.map(str::trim).filter(|s| !s.is_empty()) {
            out.push_str("## 现有 L0 简报（参考并按新证据更新）\n");
            out.push_str(&redact_secrets(brief));
            out.push_str("\n\n");
        }
    }

    if (req.check_obsolete || req.extract_memories) && !existing_memories.is_empty() {
        out.push_str("## 现有项目记忆（避免重复；仅将明确过时的 ID 放入 obsolete_memory_ids）\n");
        for m in existing_memories.iter().take(40) {
            out.push_str(&format!(
                "- `{}` | {} | {} | {}\n",
                m.id,
                m.kind,
                m.status,
                truncate_chars(&redact_secrets(&m.title), 60)
            ));
        }
        out.push('\n');
    }

    out.push_str("## 脱敏历史对话摘要\n");
    if preview.digest.is_empty() {
        out.push_str("（无有效对话内容）\n");
    } else {
        out.push_str(&preview.digest);
        out.push('\n');
    }
    out
}

/// Parse structured JSON output from Claude JSON envelope, OpenCode JSONL events,
/// Codex `-o` output file, fenced ```` ```json ```` blocks, or raw JSON.
pub fn parse_agent_organize_output(
    agent_id: &str,
    stdout: &str,
    output_file_text: Option<&str>,
) -> Result<ParsedOrganizeOutput> {
    let mut actual_input_tokens: Option<u64> = None;
    let mut actual_output_tokens: Option<u64> = None;
    let mut raw_warning: Option<String> = None;

    let candidate_text: String = match agent_id {
        "claude" => {
            if let Ok(env_val) = serde_json::from_str::<Value>(stdout.trim()) {
                if let Some(usage) = env_val.get("usage") {
                    actual_input_tokens = usage.get("input_tokens").and_then(Value::as_u64);
                    actual_output_tokens = usage.get("output_tokens").and_then(Value::as_u64);
                }
                if let Some(res_val) = env_val.get("result") {
                    if let Some(s) = res_val.as_str() {
                        s.to_string()
                    } else {
                        res_val.to_string()
                    }
                } else {
                    stdout.to_string()
                }
            } else {
                stdout.to_string()
            }
        }
        "codex" => output_file_text
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| stdout.to_string()),
        "opencode" => {
            let (text, in_tok, out_tok) = extract_opencode_events_text(stdout);
            actual_input_tokens = in_tok;
            actual_output_tokens = out_tok;
            if text.trim().is_empty() {
                stdout.to_string()
            } else {
                text
            }
        }
        _ => output_file_text
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| stdout.to_string()),
    };

    let Some(payload) = extract_organize_json_object(&candidate_text) else {
        let fallback_err = truncate_chars(&compact_whitespace(&candidate_text), 180);
        return Err(MemoryError::Other(format!(
            "failed parsing strict JSON organize output from `{agent_id}`: {fallback_err}"
        )));
    };

    let brief = payload
        .get("brief")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&redact_secrets(s), 1200));

    let mut cards = Vec::new();
    if let Some(arr) = payload.get("cards").and_then(Value::as_array) {
        for item in arr {
            let Some(title_raw) = item.get("title").and_then(Value::as_str) else {
                continue;
            };
            let content_raw = item
                .get("content")
                .or_else(|| item.get("body"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let title = redact_secrets(title_raw.trim());
            let content = redact_secrets(content_raw.trim());
            if title.is_empty() || content.is_empty() {
                continue;
            }
            if is_candidate_noise(&content) {
                raw_warning = Some("filtered noisy card returned by agent".to_string());
                continue;
            }
            let kind_raw = item
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("decision")
                .trim()
                .to_ascii_lowercase();
            let kind = match kind_raw.as_str() {
                "rule" | "pitfall" | "decision" | "fact" => kind_raw,
                _ => "decision".to_string(),
            };
            let confidence = item
                .get("confidence")
                .and_then(Value::as_f64)
                .map(|c| (c as f32).clamp(0.0, 1.0))
                .unwrap_or(0.75);
            let evidence_event_ids = item
                .get("evidence_event_ids")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();

            cards.push(ParsedOrganizeCard {
                kind,
                title,
                content,
                confidence,
                evidence_event_ids,
            });
        }
    }

    let obsolete_memory_ids = payload
        .get("obsolete_memory_ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    Ok(ParsedOrganizeOutput {
        brief,
        cards,
        obsolete_memory_ids,
        actual_input_tokens,
        actual_output_tokens,
        raw_warning,
    })
}

fn extract_opencode_events_text(stdout: &str) -> (String, Option<u64>, Option<u64>) {
    let mut texts = Vec::new();
    let mut in_tok: Option<u64> = None;
    let mut out_tok: Option<u64> = None;
    let mut saw_json = false;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        saw_json = true;

        if let Some(tokens) = val
            .get("part")
            .and_then(|p| p.get("tokens"))
            .or_else(|| val.get("tokens"))
        {
            if let Some(n) = tokens.get("input").and_then(Value::as_u64) {
                in_tok = Some(in_tok.unwrap_or(0) + n);
            }
            if let Some(n) = tokens.get("output").and_then(Value::as_u64) {
                out_tok = Some(out_tok.unwrap_or(0) + n);
            }
        } else if let Some(usage) = val.get("usage") {
            if let Some(n) = usage.get("input_tokens").and_then(Value::as_u64) {
                in_tok = Some(n);
            }
            if let Some(n) = usage.get("output_tokens").and_then(Value::as_u64) {
                out_tok = Some(n);
            }
        }

        if let Some(t) = val
            .get("part")
            .and_then(|p| p.get("text"))
            .and_then(Value::as_str)
        {
            texts.push(t.to_string());
        } else if val.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(t) = val.get("text").and_then(Value::as_str) {
                texts.push(t.to_string());
            }
        } else if let Some(t) = val.get("result").and_then(Value::as_str) {
            texts.push(t.to_string());
        }
    }

    if !saw_json {
        return (stdout.to_string(), None, None);
    }
    (texts.join(""), in_tok, out_tok)
}

fn is_organize_payload(v: &Value) -> bool {
    v.is_object()
        && (v.get("brief").is_some()
            || v.get("cards").is_some()
            || v.get("obsolete_memory_ids").is_some())
}

fn extract_organize_json_object(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if is_organize_payload(&v) {
            return Some(v);
        }
    }

    // Fenced ```json ... ``` or ``` ... ``` blocks.
    let mut rest = trimmed;
    while let Some(start) = rest.find("```") {
        let after_fence = &rest[start + 3..];
        let body_start = after_fence.find('\n').map(|i| i + 1).unwrap_or(0);
        let body_region = &after_fence[body_start..];
        if let Some(end) = body_region.find("```") {
            let block = body_region[..end].trim();
            if let Ok(v) = serde_json::from_str::<Value>(block) {
                if is_organize_payload(&v) {
                    return Some(v);
                }
            }
            rest = &body_region[end + 3..];
        } else {
            break;
        }
    }

    // Scan outermost {...} substring fallback.
    if let (Some(first), Some(last)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if first < last {
            if let Ok(v) = serde_json::from_str::<Value>(&trimmed[first..=last]) {
                if is_organize_payload(&v) {
                    return Some(v);
                }
            }
        }
    }

    None
}

struct TempFileGuard(Option<PathBuf>);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Run the organizer pipeline using an injectable command runner (enables deterministic tests
/// without spawning external CLI binaries).
pub fn run_agent_organize_with_runner<R, F>(
    db: &MemoryDb,
    req: &OrganizeRequest,
    agent: &CliAgentInfo,
    cancel: Arc<AtomicBool>,
    runner: R,
    mut on_progress: F,
) -> Result<OrganizeResult>
where
    R: FnOnce(
        &CliCommandSpec,
        &Arc<AtomicBool>,
        &mut dyn FnMut(OrganizeProgress),
    ) -> Result<CliRunnerOutput>,
    F: FnMut(OrganizeProgress),
{
    let start = Instant::now();
    let emit = |cb: &mut F, stage: OrganizeStage, percent: u8, msg: &str| {
        cb(OrganizeProgress {
            stage,
            percent,
            elapsed_ms: start.elapsed().as_millis() as u64,
            message: msg.to_string(),
        });
    };

    if cancel.load(Ordering::Relaxed) {
        emit(&mut on_progress, OrganizeStage::Cancelled, 0, "cancelled");
        return Err(MemoryError::Other("organize cancelled".into()));
    }

    emit(
        &mut on_progress,
        OrganizeStage::Preparing,
        8,
        "Preparing redacted project digest",
    );
    let preview = preview_organize_scope(db, req)?;
    let existing_brief = read_l0(db, &preview.project_key)?.map(|m| m.body);
    let existing_memories = list_memories(db, Some("project"), Some(&preview.project_key), None, None)?
        .into_iter()
        .filter(|m| m.status != "archived")
        .collect::<Vec<_>>();
    let valid_obsolete_ids: HashSet<String> = existing_memories
        .iter()
        .filter(|m| m.status != "stale")
        .map(|m| m.id.clone())
        .collect();

    let prompt = build_organize_prompt(req, &preview, existing_brief.as_deref(), &existing_memories);
    let tmp_out_path = if agent.id == "codex" {
        Some(std::env::temp_dir().join(format!("mrecall-codex-{}.txt", uuid::Uuid::new_v4())))
    } else {
        None
    };
    let _tmp_guard = TempFileGuard(tmp_out_path.clone());
    let spec = build_cli_command_spec(agent, req, &prompt, tmp_out_path.as_deref())?;

    if cancel.load(Ordering::Relaxed) {
        emit(&mut on_progress, OrganizeStage::Cancelled, 10, "cancelled");
        return Err(MemoryError::Other("organize cancelled".into()));
    }

    emit(
        &mut on_progress,
        OrganizeStage::RunningAgent,
        18,
        &format!("Running {}", agent.label),
    );
    let raw = runner(&spec, &cancel, &mut on_progress)?;

    if raw.cancelled || cancel.load(Ordering::Relaxed) {
        emit(
            &mut on_progress,
            OrganizeStage::Cancelled,
            0,
            "Organize cancelled",
        );
        return Err(MemoryError::Other("organize cancelled".into()));
    }
    if raw.timed_out {
        emit(
            &mut on_progress,
            OrganizeStage::Failed,
            0,
            "Agent timed out",
        );
        return Err(MemoryError::Other(format!(
            "{} timed out after {}s",
            agent.label, DEFAULT_AGENT_TIMEOUT_SECS
        )));
    }
    if let Some(code) = raw.exit_code {
        if code != 0 {
            let err_snippet = truncate_chars(&compact_whitespace(&raw.stderr), 220);
            emit(&mut on_progress, OrganizeStage::Failed, 0, "Agent failed");
            return Err(MemoryError::Other(format!(
                "{} exited with status {code}: {err_snippet}",
                agent.label
            )));
        }
    }

    emit(
        &mut on_progress,
        OrganizeStage::Parsing,
        85,
        "Parsing agent JSON output",
    );
    let parsed = match parse_agent_organize_output(
        &agent.id,
        &raw.stdout,
        raw.output_file_text.as_deref(),
    ) {
        Ok(p) => p,
        Err(e) => {
            emit(&mut on_progress, OrganizeStage::Failed, 0, "Parse failed");
            return Err(e);
        }
    };

    emit(
        &mut on_progress,
        OrganizeStage::Applying,
        92,
        "Applying organized memories",
    );

    let proposed_brief = if req.generate_brief {
        parsed.brief.clone()
    } else {
        None
    };
    let mut brief_applied = false;
    if req.write_mode == OrganizeWriteMode::DirectApply {
        if let Some(ref brief_text) = proposed_brief {
            let _ = write_l0(db, &preview.project_key, brief_text, Some(&agent.id))?;
            brief_applied = true;
        }
    }

    let mut applied_cards = Vec::new();
    if req.extract_memories {
        let target_status = match req.write_mode {
            OrganizeWriteMode::PendingReview => "pending",
            OrganizeWriteMode::DirectApply => "active",
        };
        let auto_load = req.write_mode == OrganizeWriteMode::DirectApply;
        for card in &parsed.cards {
            let summary = truncate_chars(&compact_whitespace(&card.content), 110);
            let first_ev = card.evidence_event_ids.first().copied();
            let rec = propose_memory(
                db,
                &MemoryInput {
                    id: None,
                    scope: "project".to_string(),
                    project: preview.project_key.clone(),
                    tier: "l1".to_string(),
                    kind: card.kind.clone(),
                    title: card.title.clone(),
                    summary,
                    body: card.content.clone(),
                    status: Some(target_status.to_string()),
                    auto_load,
                    source_session_id: None,
                    source_event_id: first_ev,
                    source_agent: Some(agent.id.clone()),
                },
            )?;
            applied_cards.push(OrganizedCardPreview {
                memory_id: Some(rec.id),
                kind: rec.kind,
                title: rec.title,
                content: rec.body,
                confidence: card.confidence,
                status: rec.status,
                evidence_event_ids: card.evidence_event_ids.clone(),
            });
        }
    }

    let mut obsolete_marked_count = 0usize;
    let mut obsolete_applied = Vec::new();
    if req.check_obsolete {
        let mut seen_obsolete = HashSet::new();
        for id in &parsed.obsolete_memory_ids {
            if !seen_obsolete.insert(id.clone()) {
                continue;
            }
            if !valid_obsolete_ids.contains(id) {
                continue;
            }
            if invalidate_memory(db, id).is_ok() {
                obsolete_marked_count += 1;
                obsolete_applied.push(id.clone());
            }
        }
    }

    let model_used = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("default"))
        .map(str::to_string);
    let effort_used = if agent.supports_effort {
        req.effort
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(str::to_string)
    } else {
        None
    };

    emit(&mut on_progress, OrganizeStage::Done, 100, "Done");

    Ok(OrganizeResult {
        agent_id: agent.id.clone(),
        model_used,
        effort_used,
        elapsed_ms: start.elapsed().as_millis() as u64,
        estimated_input_tokens: preview.estimated_input_tokens,
        actual_input_tokens: parsed.actual_input_tokens,
        actual_output_tokens: parsed.actual_output_tokens,
        proposed_brief,
        brief_applied,
        cards: applied_cards,
        obsolete_memory_ids: obsolete_applied,
        obsolete_marked_count,
        raw_warning: parsed.raw_warning,
    })
}

/// Detect the requested CLI agent and execute a headless organize run with 180s timeout,
/// ~400ms progress ticks, and ~150ms cancellation polling.
pub fn run_agent_organize<F>(
    db: &MemoryDb,
    req: &OrganizeRequest,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<OrganizeResult>
where
    F: FnMut(OrganizeProgress),
{
    let agents = detect_cli_agents();
    let agent = agents
        .into_iter()
        .find(|a| a.id.eq_ignore_ascii_case(req.agent_id.trim()))
        .ok_or_else(|| {
            MemoryError::Unsupported(format!("unknown CLI organizer agent: {}", req.agent_id))
        })?;
    if !agent.available {
        return Err(MemoryError::NotFound(format!(
            "CLI agent `{}` ({}) was not found on PATH",
            agent.id, agent.label
        )));
    }

    let agent_label = agent.label.clone();
    run_agent_organize_with_runner(
        db,
        req,
        &agent,
        cancel,
        move |spec, cancel_flag, progress_cb| spawn_cli_runner(spec, &agent_label, cancel_flag, progress_cb),
        on_progress,
    )
}

fn spawn_cli_runner(
    spec: &CliCommandSpec,
    agent_label: &str,
    cancel: &Arc<AtomicBool>,
    on_progress: &mut dyn FnMut(OrganizeProgress),
) -> Result<CliRunnerOutput> {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if spec.stdin_text.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| MemoryError::Other(format!("failed launching `{}`: {e}", spec.program)))?;

    if let (Some(text), Some(mut stdin)) = (spec.stdin_text.clone(), child.stdin.take()) {
        thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
            let _ = stdin.flush();
        });
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut out) = stdout_pipe {
            let _ = out.read_to_string(&mut buf);
        }
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut err) = stderr_pipe {
            let _ = err.read_to_string(&mut buf);
        }
        buf
    });

    let started = Instant::now();
    let mut last_tick = Instant::now();
    let timeout = Duration::from_secs(DEFAULT_AGENT_TIMEOUT_SECS);
    let mut cancelled = false;
    let mut timed_out = false;

    let status = loop {
        if let Some(st) = child.try_wait()? {
            break Some(st);
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if last_tick.elapsed() >= Duration::from_millis(PROGRESS_TICK_MS) {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let pct = (18 + ((elapsed_ms / 1500).min(64) as u8)).min(82);
            on_progress(OrganizeProgress {
                stage: OrganizeStage::RunningAgent,
                percent: pct,
                elapsed_ms,
                message: format!("Running {agent_label} ({:.1}s)", elapsed_ms as f64 / 1000.0),
            });
            last_tick = Instant::now();
        }
        thread::sleep(Duration::from_millis(CANCEL_POLL_MS));
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    let output_file_text = spec
        .output_file
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok());

    Ok(CliRunnerOutput {
        stdout,
        stderr,
        output_file_text,
        exit_code: status.and_then(|s| s.code()),
        cancelled,
        timed_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_windows_cli_extensions_by_priority() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let dirs = vec![dir.clone()];

        let ps1 = dir.join("codex.ps1");
        std::fs::write(&ps1, "").unwrap();
        assert_eq!(
            resolve_executable_in_dirs("codex", &dirs, true),
            Some((ps1.clone(), CliLaunchKind::PowerShellScript))
        );

        let cmd = dir.join("codex.cmd");
        std::fs::write(&cmd, "").unwrap();
        assert_eq!(
            resolve_executable_in_dirs("codex", &dirs, true),
            Some((cmd.clone(), CliLaunchKind::CmdScript))
        );

        let exe = dir.join("codex.exe");
        std::fs::write(&exe, "").unwrap();
        assert_eq!(
            resolve_executable_in_dirs("codex", &dirs, true),
            Some((exe, CliLaunchKind::Direct))
        );
    }
}
