use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use similar::TextDiff;

use crate::config::{atomic_write, backup_file, resolve_user_home_dir};
use crate::error::{MemoryError, Result};
use crate::models::{
    AgentConnectStatus, ConfigApplyResult, ConfigPatchPreview, ConnectScope, HookStatus,
    McpPingResult,
};

const HOOK_MARKER: &str = "memory-recall";
const HOOK_EVENTS: &[&str] = &["SessionStart", "UserPromptSubmit", "Stop", "PreCompact"];
const CODEX_MCP_SECTION: &str = "[mcp_servers.memory-recall]";

pub(crate) const KNOWN_AGENTS: &[(&str, &str, bool)] = &[
    ("claude", "Claude Code", true),
    ("codex", "Codex CLI", true),
    ("opencode", "OpenCode", false),
    ("antigravity", "Antigravity", false),
    ("dsh", "DSH", false),
    ("zcode", "ZCode", true),
];

/// Injectable home-directory layout for agent detection, MCP config patching, skills, and hooks.
#[derive(Debug, Clone)]
pub struct HomePaths {
    pub home_dir: PathBuf,
}

impl HomePaths {
    pub fn default_local() -> Self {
        Self {
            home_dir: resolve_user_home_dir().unwrap_or_else(|| PathBuf::from(".")),
        }
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self {
            home_dir: root.into(),
        }
    }

    pub fn mcp_config_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude.json")),
            "codex" => Ok(self.home_dir.join(".codex/config.toml")),
            "opencode" => Ok(self.home_dir.join(".config/opencode/opencode.json")),
            "antigravity" => Ok(self.home_dir.join(".gemini/antigravity/mcp_config.json")),
            "dsh" => Ok(self.home_dir.join(".dsh/config.json")),
            "zcode" => {
                let cli_cfg = self.home_dir.join(".zcode/cli/config.json");
                if cli_cfg.exists() || self.home_dir.join(".zcode/cli").exists() {
                    Ok(cli_cfg)
                } else {
                    Ok(self.home_dir.join(".zcode/config.json"))
                }
            }
            other => Err(MemoryError::Unsupported(format!("unknown agent: {other}"))),
        }
    }

    pub fn agent_dir(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude")),
            "codex" => Ok(self.home_dir.join(".codex")),
            "opencode" => Ok(self.home_dir.join(".config/opencode")),
            "antigravity" => Ok(self.home_dir.join(".gemini/antigravity")),
            "dsh" => Ok(self.home_dir.join(".dsh")),
            "zcode" => Ok(self.home_dir.join(".zcode")),
            other => Err(MemoryError::Unsupported(format!("unknown agent: {other}"))),
        }
    }

    pub fn hook_config_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude/settings.json")),
            "codex" => Ok(self.home_dir.join(".codex/hooks.json")),
            "zcode" => Ok(self.home_dir.join(".zcode/settings.json")),
            other => Err(MemoryError::Unsupported(format!(
                "hooks are not supported for {other}"
            ))),
        }
    }

    pub fn skill_target_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude/skills/memory-recall/SKILL.md")),
            "codex" => Ok(self.home_dir.join(".codex/skills/memory-recall/SKILL.md")),
            "opencode" => Ok(self.home_dir.join(".config/opencode/skills/memory-recall/SKILL.md")),
            "antigravity" => Ok(self.home_dir.join(".gemini/config/skills/memory-recall/SKILL.md")),
            "dsh" => Ok(self.home_dir.join(".dsh/skills/memory-recall/SKILL.md")),
            "zcode" => Ok(self.home_dir.join(".zcode/skills/memory-recall/SKILL.md")),
            other => Err(MemoryError::Unsupported(format!("unknown agent: {other}"))),
        }
    }
}

pub fn detect_agents(paths: &HomePaths) -> Vec<AgentConnectStatus> {
    KNOWN_AGENTS
        .iter()
        .map(|&(id, display, hook_supported)| {
            let dir = paths.agent_dir(id).unwrap();
            let cfg_path = paths.mcp_config_path(id).unwrap();
            let cfg_exists = cfg_path.exists();
            let detected = dir.exists() || cfg_exists;
            let (mcp_configured, configured_scope) = if cfg_exists {
                inspect_mcp_config(&cfg_path, id)
            } else {
                (false, None)
            };
            let (hook_enabled, prompt_recall_enabled) = if hook_supported {
                paths
                    .hook_config_path(id)
                    .ok()
                    .map(|p| {
                        (
                            has_managed_hooks(&p),
                            has_managed_hook_event(&p, "UserPromptSubmit"),
                        )
                    })
                    .unwrap_or((false, false))
            } else {
                (false, false)
            };
            let skill_installed = paths
                .skill_target_path(id)
                .map(|p| p.exists())
                .unwrap_or(false);

            AgentConnectStatus {
                agent: id.to_string(),
                display_name: display.to_string(),
                detected,
                config_path: cfg_path.to_string_lossy().into_owned(),
                config_exists: cfg_exists,
                mcp_configured,
                configured_scope,
                hook_supported,
                hook_enabled,
                prompt_recall_enabled,
                skill_installed,
            }
        })
        .collect()
}

/// Preview an MCP configuration patch (Full-Archive or Project-Scoped) with a real unified diff.
pub fn preview_mcp_patch(
    paths: &HomePaths,
    agent: &str,
    scope: ConnectScope,
    project_dir: Option<&str>,
    binary_path: &str,
) -> Result<ConfigPatchPreview> {
    let agent = normalize_agent(agent)?;
    let cfg_path = paths.mcp_config_path(agent)?;
    let original_exists = cfg_path.exists();
    let original = if original_exists {
        fs::read_to_string(&cfg_path)?
    } else {
        String::new()
    };

    let args: Vec<String> = match scope {
        ConnectScope::FullArchive => vec!["mcp".to_string()],
        ConnectScope::ProjectScoped => {
            let dir = project_dir
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MemoryError::InvalidInput("project_dir is required for ProjectScoped".into())
                })?;
            vec!["--project".to_string(), dir.to_string(), "mcp".to_string()]
        }
    };

    let proposed = match agent {
        "codex" => patch_codex_toml(&original, binary_path, &args),
        "opencode" => patch_opencode_json(&original, binary_path, &args)?,
        _ => patch_mcp_servers_json(&original, binary_path, &args)?,
    };

    let diff = TextDiff::from_lines(&original, &proposed)
        .unified_diff()
        .context_radius(3)
        .header(
            &format!("a/{}", cfg_path.display()),
            &format!("b/{}", cfg_path.display()),
        )
        .to_string();

    Ok(ConfigPatchPreview {
        agent: agent.to_string(),
        config_path: cfg_path.to_string_lossy().into_owned(),
        scope,
        project_dir: project_dir.map(str::to_string),
        unified_diff: diff,
        proposed_content: proposed,
        original_exists,
    })
}

/// Apply a previewed config patch safely: backs up existing file first, then writes atomically.
pub fn apply_mcp_patch(
    backups_dir: &Path,
    preview: &ConfigPatchPreview,
) -> Result<ConfigApplyResult> {
    let path = Path::new(&preview.config_path);
    let backup_path = backup_file(path, backups_dir, &format!("mcp-{}", preview.agent))?
        .map(|p| p.to_string_lossy().into_owned());
    let bytes = preview.proposed_content.as_bytes();
    atomic_write(path, bytes)?;
    Ok(ConfigApplyResult {
        agent: preview.agent.clone(),
        config_path: preview.config_path.clone(),
        backup_path,
        bytes_written: bytes.len(),
    })
}

/// Spawn `<binary_path> mcp` and send a JSON-RPC `initialize` ping to verify connectivity.
pub fn test_mcp_binary(binary_path: &str, timeout: Duration) -> Result<McpPingResult> {
    let start = Instant::now();
    let mut cmd = Command::new(binary_path);
    cmd.arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::config::configure_background_command(&mut cmd);
    let mut child = match cmd.spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return Ok(McpPingResult {
                ok: false,
                server_name: None,
                server_version: None,
                latency_ms: start.elapsed().as_millis() as u64,
                error: Some(format!("failed launching {binary_path}: {e}")),
            });
        }
    };

    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "memory-recall-test", "version": "0.1.0" }
        }
    });

    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{}", init_req);
        let _ = stdin.flush();
    }

    let stdout = child.stdout.take();
    let line = if let Some(out) = stdout {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(out);
            let mut buf = String::new();
            let _ = reader.read_line(&mut buf);
            let _ = tx.send(buf);
        });
        rx.recv_timeout(timeout).unwrap_or_default()
    } else {
        String::new()
    };
    let read_ok = !line.trim().is_empty();
    let _ = child.kill();
    let _ = child.wait();

    if !read_ok || line.trim().is_empty() {
        return Ok(McpPingResult {
            ok: false,
            server_name: None,
            server_version: None,
            latency_ms: start.elapsed().as_millis() as u64,
            error: Some("no initialize response from MCP server".into()),
        });
    }

    let parsed: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
    let info = parsed
        .get("result")
        .and_then(|r| r.get("serverInfo"));
    let server_name = info
        .and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let server_version = info
        .and_then(|i| i.get("version"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let ok = parsed.get("result").is_some();

    Ok(McpPingResult {
        ok,
        server_name,
        server_version,
        latency_ms: start.elapsed().as_millis() as u64,
        error: if ok {
            None
        } else {
            Some("unexpected initialize response".into())
        },
    })
}

/// Copy `SKILL.md` into the target agent's skills directory with backup before overwrite.
pub fn install_skill(
    paths: &HomePaths,
    skill_source: &Path,
    agent: &str,
    backups_dir: &Path,
) -> Result<PathBuf> {
    if !skill_source.exists() {
        return Err(MemoryError::NotFound(format!(
            "skill source missing: {}",
            skill_source.display()
        )));
    }
    let dst = paths.skill_target_path(agent)?;
    let _ = backup_file(&dst, backups_dir, &format!("skill-{agent}"))?;
    let bytes = fs::read(skill_source)?;
    atomic_write(&dst, &bytes)?;
    Ok(dst)
}

/// Surgically remove ONLY the `memory-recall` MCP server entry from an agent's config file,
/// backing up first and preserving every other key/server. Returns the modified config path if
/// an entry was removed, or `None` if absent.
pub fn remove_mcp_config(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
) -> Result<Option<PathBuf>> {
    let (modified, _) = remove_mcp_config_inner(paths, Some(backups_dir), agent)?;
    Ok(modified)
}

pub(crate) fn remove_mcp_config_inner(
    paths: &HomePaths,
    backups_dir: Option<&Path>,
    agent: &str,
) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
    let agent = normalize_agent(agent)?;
    let cfg_path = paths.mcp_config_path(agent)?;
    if !cfg_path.exists() {
        return Ok((None, None));
    }
    let original = fs::read_to_string(&cfg_path)?;
    let (updated, removed) = match agent {
        "codex" => remove_codex_toml_section(&original),
        "opencode" => remove_json_server_key(&original, "mcp")?,
        _ => remove_json_server_key(&original, "mcpServers")?,
    };
    if !removed {
        return Ok((None, None));
    }
    let backup = match backups_dir {
        Some(dir) => backup_file(&cfg_path, dir, &format!("mcp-uninstall-{agent}"))?,
        None => None,
    };
    atomic_write(&cfg_path, updated.as_bytes())?;
    Ok((Some(cfg_path), backup))
}

/// Back up and remove `<agent>/skills/memory-recall/SKILL.md`, then delete the `memory-recall`
/// directory if it is now empty. Returns the removed skill path if it existed.
pub fn remove_skill(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
) -> Result<Option<PathBuf>> {
    let (removed, _) = remove_skill_inner(paths, Some(backups_dir), agent)?;
    Ok(removed)
}

pub(crate) fn remove_skill_inner(
    paths: &HomePaths,
    backups_dir: Option<&Path>,
    agent: &str,
) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
    let agent = normalize_agent(agent)?;
    let dst = paths.skill_target_path(agent)?;
    if !dst.exists() {
        return Ok((None, None));
    }
    let backup = match backups_dir {
        Some(dir) => backup_file(&dst, dir, &format!("skill-uninstall-{agent}"))?,
        None => None,
    };
    fs::remove_file(&dst)?;
    if let Some(parent) = dst.parent() {
        if parent.file_name().and_then(|n| n.to_str()) == Some(HOOK_MARKER) {
            let is_empty = fs::read_dir(parent)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = fs::remove_dir(parent);
            }
        }
    }
    Ok((Some(dst), backup))
}

pub fn list_hooks(paths: &HomePaths) -> Vec<HookStatus> {
    KNOWN_AGENTS
        .iter()
        .filter(|&&(_, _, hook_supported)| hook_supported)
        .map(|&(id, display, _)| {
            let p = paths.hook_config_path(id).unwrap();
            let installed = has_managed_hooks(&p);
            HookStatus {
                agent: id.to_string(),
                display_name: display.to_string(),
                supported: true,
                config_path: p.to_string_lossy().into_owned(),
                installed,
                enabled: installed,
            }
        })
        .collect()
}

/// Format a hook command string for `session-start`, quoting executable paths that contain
/// whitespace or quotes.
pub fn format_hook_command(binary_path: &str) -> String {
    format_hook_command_for(binary_path, "session-start")
}

/// Format a hook command string for a specific `mrecall hook <subcommand>`, quoting executable
/// paths that contain whitespace or quotes.
pub fn format_hook_command_for(binary_path: &str, hook_subcmd: &str) -> String {
    let trimmed = binary_path.trim();
    let bin = if trimmed.is_empty() {
        "mrecall"
    } else {
        trimmed
    };
    let already_quoted = bin.len() >= 2 && bin.starts_with('"') && bin.ends_with('"');
    if !already_quoted && (bin.chars().any(char::is_whitespace) || bin.contains('"')) {
        let escaped = bin.replace('"', "\\\"");
        format!("\"{escaped}\" hook {hook_subcmd}")
    } else {
        format!("{bin} hook {hook_subcmd}")
    }
}

/// Format a hook command string for a specific `mrecall hook <subcommand>` tagged with `--agent`.
pub fn format_hook_command_for_agent(
    binary_path: &str,
    hook_subcmd: &str,
    agent: &str,
) -> String {
    format!("{} --agent {agent}", format_hook_command_for(binary_path, hook_subcmd))
}

/// Install or remove memory-recall hooks for `claude`, `codex`, or `zcode` WITHOUT clobbering
/// existing user hooks.
pub fn set_hook_enabled(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
    enabled: bool,
) -> Result<HookStatus> {
    set_hook_enabled_with_bin(paths, backups_dir, agent, enabled, "mrecall")
}

/// Install or remove memory-recall hooks using an explicit `mrecall` executable path, quoting
/// paths that contain spaces (for macOS `.app` and Windows `Program Files` bundles).
pub fn set_hook_enabled_with_bin(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
    enabled: bool,
    binary_path: &str,
) -> Result<HookStatus> {
    set_hook_enabled_with_options(paths, backups_dir, agent, enabled, binary_path, false)
}

/// Install or remove memory-recall hooks with explicit binary path and optional
/// `UserPromptSubmit` auto-recall hook (`mrecall hook user-prompt-submit`).
///
/// When `enabled == false`, strips only `memory-recall`-managed entries across all hook events
/// (`SessionStart`, `UserPromptSubmit`, `Stop`, `PreCompact`) without touching unrelated hooks.
pub fn set_hook_enabled_with_options(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
    enabled: bool,
    binary_path: &str,
    include_prompt_recall: bool,
) -> Result<HookStatus> {
    let agent = normalize_agent(agent)?;
    let cfg_path = paths.hook_config_path(agent)?;
    let display = agent_display_name(agent);

    if !enabled {
        let _ = remove_all_hooks_inner(paths, Some(backups_dir), agent)?;
        return Ok(HookStatus {
            agent: agent.to_string(),
            display_name: display.to_string(),
            supported: true,
            config_path: cfg_path.to_string_lossy().into_owned(),
            installed: false,
            enabled: false,
        });
    }

    let original = if cfg_path.exists() {
        fs::read_to_string(&cfg_path)?
    } else {
        "{}".to_string()
    };
    let mut doc: Value = serde_json::from_str(&original)
        .map_err(|e| MemoryError::Config(format!("invalid json in {}: {e}", cfg_path.display())))?;
    let root = doc
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("hook config root must be a JSON object".into()))?;
    let hooks_obj = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("hooks field must be a JSON object".into()))?;

    // Strip any existing managed entries across all hook events first so toggling options is clean.
    strip_managed_hooks_from_obj(hooks_obj);

    let session_start_cmd = format_hook_command_for_agent(binary_path, "session-start", agent);
    let session_arr = hooks_obj
        .entry("SessionStart")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| MemoryError::Config("hooks.SessionStart must be an array".into()))?;
    session_arr.push(json!({
        "matcher": "",
        "hooks": [{
            "type": "command",
            "command": session_start_cmd,
            "_managed_by": HOOK_MARKER
        }]
    }));

    if include_prompt_recall {
        let prompt_cmd = format_hook_command_for_agent(binary_path, "user-prompt-submit", agent);
        let prompt_arr = hooks_obj
            .entry("UserPromptSubmit")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| MemoryError::Config("hooks.UserPromptSubmit must be an array".into()))?;
        prompt_arr.push(json!({
            "matcher": "",
            "hooks": [{
                "type": "command",
                "command": prompt_cmd,
                "_managed_by": HOOK_MARKER
            }]
        }));
    }

    let _ = backup_file(&cfg_path, backups_dir, &format!("hook-{agent}"))?;
    let updated = format!("{}\n", serde_json::to_string_pretty(&doc)?);
    atomic_write(&cfg_path, updated.as_bytes())?;

    Ok(HookStatus {
        agent: agent.to_string(),
        display_name: display.to_string(),
        supported: true,
        config_path: cfg_path.to_string_lossy().into_owned(),
        installed: true,
        enabled: true,
    })
}

pub(crate) fn remove_all_hooks_inner(
    paths: &HomePaths,
    backups_dir: Option<&Path>,
    agent: &str,
) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
    let agent = normalize_agent(agent)?;
    let cfg_path = paths.hook_config_path(agent)?;
    if !cfg_path.exists() {
        return Ok((None, None));
    }
    let original = fs::read_to_string(&cfg_path)?;
    let mut doc: Value = serde_json::from_str(&original)
        .map_err(|e| MemoryError::Config(format!("invalid json in {}: {e}", cfg_path.display())))?;
    let Some(root) = doc.as_object_mut() else {
        return Ok((None, None));
    };
    let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return Ok((None, None));
    };
    let removed = strip_managed_hooks_from_obj(hooks_obj);
    if !removed {
        return Ok((None, None));
    }
    if hooks_obj.is_empty() {
        root.remove("hooks");
    }
    let backup = match backups_dir {
        Some(dir) => backup_file(&cfg_path, dir, &format!("hook-{agent}"))?,
        None => None,
    };
    let updated = format!("{}\n", serde_json::to_string_pretty(&doc)?);
    atomic_write(&cfg_path, updated.as_bytes())?;
    Ok((Some(cfg_path), backup))
}

fn is_managed_hook_entry(entry: &Value) -> bool {
    if entry.get("_managed_by").and_then(Value::as_str) == Some(HOOK_MARKER) {
        return true;
    }
    if let Some(arr) = entry.get("hooks").and_then(Value::as_array) {
        if arr.iter().any(|h| {
            h.get("_managed_by").and_then(Value::as_str) == Some(HOOK_MARKER)
                || h.get("command")
                    .and_then(Value::as_str)
                    .map(|c| c.contains(HOOK_MARKER) || c.contains("mrecall hook "))
                    .unwrap_or(false)
        }) {
            return true;
        }
    }
    entry.to_string().contains(HOOK_MARKER)
}

fn strip_managed_hooks_from_obj(hooks_obj: &mut Map<String, Value>) -> bool {
    let mut removed_any = false;
    for &event_key in HOOK_EVENTS {
        let mut became_empty = false;
        if let Some(arr) = hooks_obj.get_mut(event_key).and_then(Value::as_array_mut) {
            let before = arr.len();
            arr.retain(|entry| !is_managed_hook_entry(entry));
            if arr.len() < before {
                removed_any = true;
                became_empty = arr.is_empty();
            }
        }
        if became_empty {
            hooks_obj.remove(event_key);
        }
    }
    removed_any
}

pub(crate) fn has_managed_hooks(cfg_path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    let Some(hooks_obj) = doc.get("hooks").and_then(Value::as_object) else {
        return false;
    };
    HOOK_EVENTS.iter().any(|&event_key| {
        hooks_obj
            .get(event_key)
            .and_then(Value::as_array)
            .map(|arr| arr.iter().any(is_managed_hook_entry))
            .unwrap_or(false)
    })
}

pub(crate) fn has_managed_hook_event(cfg_path: &Path, event_key: &str) -> bool {
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    doc.get("hooks")
        .and_then(Value::as_object)
        .and_then(|hooks_obj| hooks_obj.get(event_key))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().any(is_managed_hook_entry))
        .unwrap_or(false)
}

pub(crate) fn has_mcp_config(cfg_path: &Path, agent: &str) -> bool {
    inspect_mcp_config(cfg_path, agent).0
}

fn inspect_mcp_config(cfg_path: &Path, agent: &str) -> (bool, Option<String>) {
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return (false, None);
    };
    match agent {
        "codex" => {
            let mut in_section = false;
            let mut found = false;
            let mut project_scoped = false;
            for line in raw.lines() {
                let trimmed = line.trim();
                if is_codex_memory_recall_header(trimmed) {
                    in_section = true;
                    found = true;
                    continue;
                }
                if in_section && trimmed.starts_with('[') && trimmed.ends_with(']') {
                    in_section = false;
                }
                if in_section && trimmed.contains("--project") {
                    project_scoped = true;
                }
            }
            let scope = found.then(|| {
                if project_scoped {
                    "project_scoped".to_string()
                } else {
                    "full_archive".to_string()
                }
            });
            (found, scope)
        }
        "opencode" => inspect_json_mcp_config(&raw, "mcp"),
        _ => inspect_json_mcp_config(&raw, "mcpServers"),
    }
}

fn inspect_json_mcp_config(raw: &str, container_key: &str) -> (bool, Option<String>) {
    let Ok(doc) = serde_json::from_str::<Value>(raw) else {
        return (false, None);
    };
    let Some(entry) = doc
        .get(container_key)
        .and_then(Value::as_object)
        .and_then(|m| m.get(HOOK_MARKER))
    else {
        return (false, None);
    };
    let project_scoped = entry.to_string().contains("--project");
    let scope = if project_scoped {
        "project_scoped".to_string()
    } else {
        "full_archive".to_string()
    };
    (true, Some(scope))
}

fn remove_json_server_key(original: &str, container_key: &str) -> Result<(String, bool)> {
    let mut doc: Value = serde_json::from_str(original)
        .map_err(|e| MemoryError::Config(format!("invalid JSON config: {e}")))?;
    let Some(root) = doc.as_object_mut() else {
        return Ok((original.to_string(), false));
    };
    let Some(servers) = root.get_mut(container_key).and_then(Value::as_object_mut) else {
        return Ok((original.to_string(), false));
    };
    if servers.remove(HOOK_MARKER).is_none() {
        return Ok((original.to_string(), false));
    }
    Ok((format!("{}\n", serde_json::to_string_pretty(&doc)?), true))
}

fn is_codex_memory_recall_header(trimmed: &str) -> bool {
    trimmed == CODEX_MCP_SECTION
        || (trimmed.starts_with("[mcp_servers.memory-recall.") && trimmed.ends_with(']'))
}

fn remove_codex_toml_section(original: &str) -> (String, bool) {
    let mut out_lines: Vec<&str> = Vec::new();
    let mut skipping = false;
    let mut removed = false;
    let mut just_exited_removed = false;

    for line in original.lines() {
        let trimmed = line.trim();
        if is_codex_memory_recall_header(trimmed) {
            skipping = true;
            removed = true;
            just_exited_removed = false;
            continue;
        }
        if skipping && trimmed.starts_with('[') && trimmed.ends_with(']') {
            skipping = false;
            just_exited_removed = true;
        }
        if skipping {
            continue;
        }
        if just_exited_removed
            && trimmed.is_empty()
            && out_lines.last().map(|l| l.trim().is_empty()).unwrap_or(true)
        {
            just_exited_removed = false;
            continue;
        }
        if !trimmed.is_empty() {
            just_exited_removed = false;
        }
        out_lines.push(line);
    }

    if !removed {
        return (original.to_string(), false);
    }
    while out_lines.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        out_lines.pop();
    }
    let result = if out_lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", out_lines.join("\n"))
    };
    (result, true)
}

fn agent_display_name(agent: &str) -> &str {
    KNOWN_AGENTS
        .iter()
        .find(|&&(id, _, _)| id == agent)
        .map(|&(_, display, _)| display)
        .unwrap_or(agent)
}

fn patch_mcp_servers_json(original: &str, binary_path: &str, args: &[String]) -> Result<String> {
    let mut doc: Value = if original.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(original)
            .map_err(|e| MemoryError::Config(format!("invalid JSON config: {e}")))?
    };
    let root = doc
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("config root must be a JSON object".into()))?;
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("mcpServers must be a JSON object".into()))?;
    servers.insert(
        "memory-recall".to_string(),
        json!({
            "command": binary_path,
            "args": args,
        }),
    );
    Ok(format!("{}\n", serde_json::to_string_pretty(&doc)?))
}

fn patch_opencode_json(original: &str, binary_path: &str, args: &[String]) -> Result<String> {
    let mut doc: Value = if original.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(original)
            .map_err(|e| MemoryError::Config(format!("invalid OpenCode JSON config: {e}")))?
    };
    let root = doc
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("config root must be a JSON object".into()))?;
    let mcp = root
        .entry("mcp")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("mcp field must be a JSON object".into()))?;
    let mut cmd = vec![binary_path.to_string()];
    cmd.extend(args.iter().cloned());
    mcp.insert(
        "memory-recall".to_string(),
        json!({
            "type": "local",
            "command": cmd,
            "enabled": true,
        }),
    );
    Ok(format!("{}\n", serde_json::to_string_pretty(&doc)?))
}

fn patch_codex_toml(original: &str, binary_path: &str, args: &[String]) -> String {
    let section_header = "[mcp_servers.memory-recall]";
    let args_toml = args
        .iter()
        .map(|a| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ");
    let escaped_bin = binary_path.replace('\\', "\\\\").replace('"', "\\\"");
    let block = format!(
        "{section_header}\ncommand = \"{escaped_bin}\"\nargs = [{args_toml}]\n"
    );

    // Strip any existing [mcp_servers.memory-recall] section while preserving everything else.
    let mut out_lines = Vec::new();
    let mut skipping = false;
    for line in original.lines() {
        let trimmed = line.trim();
        if trimmed == section_header {
            skipping = true;
            continue;
        }
        if skipping && trimmed.starts_with('[') && trimmed.ends_with(']') {
            skipping = false;
        }
        if !skipping {
            out_lines.push(line);
        }
    }

    let mut result = out_lines.join("\n");
    if !result.trim().is_empty() {
        result.push_str("\n\n");
    }
    result.push_str(&block);
    result
}

fn normalize_agent(agent: &str) -> Result<&'static str> {
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claudecode" => Ok("claude"),
        "codex" | "codex-cli" => Ok("codex"),
        "opencode" | "open-code" => Ok("opencode"),
        "antigravity" | "agy" | "orca" => Ok("antigravity"),
        "dsh" => Ok("dsh"),
        "zcode" => Ok("zcode"),
        other => Err(MemoryError::Unsupported(format!("unknown agent: {other}"))),
    }
}
