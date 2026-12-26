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
const DSH_YAML_START: &str = "# >>> memory-recall-mcp-start >>>";
const DSH_YAML_END: &str = "# <<< memory-recall-mcp-end <<<";

#[derive(Debug, Clone, Copy)]
pub(crate) struct AgentSpec {
    pub id: &'static str,
    pub display: &'static str,
    pub mcp_supported: bool,
    pub skill_supported: bool,
    pub hook_supported: bool,
}

pub(crate) const KNOWN_AGENTS: &[AgentSpec] = &[
    AgentSpec {
        id: "claude",
        display: "Claude Code",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: true,
    },
    AgentSpec {
        id: "codex",
        display: "Codex CLI",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: true,
    },
    AgentSpec {
        id: "opencode",
        display: "OpenCode",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: false,
    },
    AgentSpec {
        id: "antigravity",
        display: "Antigravity",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: false,
    },
    AgentSpec {
        id: "dsh",
        display: "DSH",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: false,
    },
    AgentSpec {
        id: "zcode",
        display: "ZCode",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: true,
    },
    AgentSpec {
        id: "cursor",
        display: "Cursor",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: false,
    },
    AgentSpec {
        id: "gemini_cli",
        display: "Gemini CLI",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: false,
    },
    AgentSpec {
        id: "workbuddy",
        display: "WorkBuddy",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: false,
    },
    AgentSpec {
        id: "trae_cn",
        display: "Trae CN",
        mcp_supported: false,
        skill_supported: false,
        hook_supported: true,
    },
    AgentSpec {
        id: "hermes",
        display: "Hermes",
        mcp_supported: false,
        skill_supported: false,
        hook_supported: false,
    },
    AgentSpec {
        id: "pi",
        display: "Pi CLI",
        mcp_supported: false,
        skill_supported: false,
        hook_supported: false,
    },
    AgentSpec {
        id: "omp",
        display: "oh-my-pi",
        mcp_supported: false,
        skill_supported: false,
        hook_supported: false,
    },
    AgentSpec {
        id: "qwen_work",
        display: "千问办公",
        mcp_supported: false,
        skill_supported: false,
        hook_supported: false,
    },
    AgentSpec {
        id: "grok_bot",
        display: "Grok Bot",
        mcp_supported: false,
        skill_supported: false,
        hook_supported: false,
    },
];

pub(crate) fn agent_spec(agent: &str) -> Result<&'static AgentSpec> {
    let norm = normalize_agent(agent)?;
    KNOWN_AGENTS
        .iter()
        .find(|s| s.id == norm)
        .ok_or_else(|| MemoryError::Unsupported(format!("unknown agent: {norm}")))
}

/// Injectable home-directory layout for agent detection, MCP config patching, skills, and hooks.
#[derive(Debug, Clone)]
pub struct HomePaths {
    pub home_dir: PathBuf,
    pub config_dir: Option<PathBuf>,
    pub is_isolated: bool,
}

impl HomePaths {
    pub fn default_local() -> Self {
        Self {
            home_dir: resolve_user_home_dir().unwrap_or_else(|| PathBuf::from(".")),
            config_dir: dirs::config_dir(),
            is_isolated: false,
        }
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        let home_dir = root.into();
        let config_dir = Some(home_dir.join("AppConfig"));
        Self {
            home_dir,
            config_dir,
            is_isolated: true,
        }
    }

    fn effective_config_dir(&self) -> PathBuf {
        self.config_dir
            .clone()
            .unwrap_or_else(|| self.home_dir.join(".config"))
    }

    fn codex_home(&self) -> PathBuf {
        if self.is_isolated {
            self.home_dir.join(".codex")
        } else {
            crate::adapters::resolve_codex_home(&self.home_dir)
        }
    }

    fn has_cli_binary(&self, bin: &str) -> bool {
        if self.is_isolated {
            return false;
        }
        let exts: &[&str] = if cfg!(target_os = "windows") {
            &[".exe", ".cmd", ".bat", ""]
        } else {
            &[""]
        };
        let check_dir = |dir: &Path| {
            exts.iter()
                .any(|ext| dir.join(format!("{bin}{ext}")).is_file())
        };
        if let Some(path_var) = std::env::var_os("PATH") {
            if std::env::split_paths(&path_var).any(|d| check_dir(&d)) {
                return true;
            }
        }
        for dir in [
            self.home_dir.join(".local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ] {
            if check_dir(&dir) {
                return true;
            }
        }
        false
    }

    /// Exact session/DB directory shown in UI for capture-only agents (aligned with `AdapterRoots`).
    pub fn display_source_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "pi" => Ok(if self.is_isolated {
                self.home_dir.join(".pi/agent/sessions")
            } else {
                crate::adapters::pi_omp::resolve_pi_sessions_dir(&self.home_dir)
            }),
            "omp" => Ok(self.home_dir.join(".omp/agent/sessions")),
            "hermes" => Ok(if self.is_isolated {
                self.home_dir.join(".hermes/state.db")
            } else {
                crate::adapters::hermes::resolve_hermes_db_path(&self.home_dir)
            }),
            "grok_bot" => Ok(self.home_dir.join(".grokbot/exports")),
            "qwen_work" => {
                let primary = self.home_dir.join(".qwenworkcn");
                let alt = self.home_dir.join(".qwen");
                if !primary.exists() && alt.exists() {
                    Ok(alt)
                } else {
                    Ok(primary)
                }
            }
            other => self.agent_dir(other),
        }
    }

    pub fn mcp_config_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude.json")),
            "codex" => Ok(self.codex_home().join("config.toml")),
            "opencode" => Ok(self.home_dir.join(".config/opencode/opencode.json")),
            "antigravity" => {
                let primary = self.home_dir.join(".gemini/antigravity/mcp_config.json");
                let alt = self.home_dir.join(".gemini/config/mcp_config.json");
                if !primary.exists() && alt.exists() {
                    Ok(alt)
                } else {
                    Ok(primary)
                }
            }
            "dsh" => {
                let cordis = self.home_dir.join(".dsh/cordis.patch.yml");
                if cordis.exists() {
                    Ok(cordis)
                } else {
                    Ok(self.home_dir.join(".dsh/config.json"))
                }
            }
            "zcode" => {
                let cli_cfg = self.home_dir.join(".zcode/cli/config.json");
                let legacy_cfg = self.home_dir.join(".zcode/config.json");
                let agents_mcp = self.home_dir.join(".agents/mcp.json");
                if cli_cfg.exists() || self.home_dir.join(".zcode/cli").exists() {
                    Ok(cli_cfg)
                } else if !legacy_cfg.exists() && agents_mcp.exists() {
                    Ok(agents_mcp)
                } else {
                    Ok(legacy_cfg)
                }
            }
            "cursor" => Ok(self.home_dir.join(".cursor/mcp.json")),
            "gemini_cli" => Ok(self.home_dir.join(".gemini/settings.json")),
            "workbuddy" => Ok(self.home_dir.join(".workbuddy/mcp.json")),
            other => Err(MemoryError::Unsupported(format!(
                "MCP auto-configuration is not supported for {other}"
            ))),
        }
    }

    pub fn agent_dir(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude")),
            "codex" => Ok(self.codex_home()),
            "opencode" => Ok(self.home_dir.join(".config/opencode")),
            "antigravity" => Ok(self.home_dir.join(".gemini/antigravity")),
            "dsh" => Ok(self.home_dir.join(".dsh")),
            "zcode" => Ok(self.home_dir.join(".zcode")),
            "cursor" => Ok(self.home_dir.join(".cursor")),
            "gemini_cli" => Ok(self.home_dir.join(".gemini/tmp")),
            "workbuddy" => Ok(self.home_dir.join(".workbuddy")),
            "trae_cn" => Ok(self.home_dir.join(".trae-cn")),
            "hermes" => Ok(self.home_dir.join(".hermes")),
            "pi" => Ok(self.home_dir.join(".pi")),
            "omp" => Ok(self.home_dir.join(".omp")),
            "qwen_work" => Ok(self.home_dir.join(".qwenworkcn")),
            "grok_bot" => Ok(self.home_dir.join(".grokbot")),
            other => Err(MemoryError::Unsupported(format!("unknown agent: {other}"))),
        }
    }

    fn is_agent_detected(&self, id: &str, cfg_exists: bool) -> bool {
        if cfg_exists {
            return true;
        }
        if self.agent_dir(id).map(|p| p.exists()).unwrap_or(false) {
            return true;
        }
        if let Ok(src_path) = self.display_source_path(id) {
            if src_path.exists() {
                return true;
            }
            if !self.is_isolated && matches!(id, "hermes" | "pi" | "omp") {
                if let Some(parent) = src_path.parent() {
                    if parent.exists() {
                        return true;
                    }
                }
            }
        }
        let cfg = self.effective_config_dir();
        match id {
            "antigravity" => {
                self.home_dir.join(".gemini/config").exists()
                    || self.home_dir.join(".gemini/antigravity-cli").exists()
                    || self.home_dir.join(".gemini/antigravity-ide").exists()
            }
            "cursor" => cfg.join("Cursor/User/workspaceStorage").exists(),
            "gemini_cli" => self.home_dir.join(".gemini/settings.json").exists(),
            "qwen_work" => self.home_dir.join(".qwen").exists(),
            "pi" => self.has_cli_binary("pi"),
            "omp" => self.has_cli_binary("omp"),
            "trae_cn" => {
                cfg.join("Trae CN").exists()
                    || cfg.join("TRAE SOLO CN").exists()
                    || (!self.is_isolated
                        && cfg!(target_os = "macos")
                        && Path::new("/Applications/Trae CN.app").exists())
                    || (!self.is_isolated
                        && cfg!(target_os = "windows")
                        && dirs::data_local_dir()
                            .map(|d| d.join("Programs/Trae CN/Trae CN.exe").exists())
                            .unwrap_or(false))
            }
            "hermes" => {
                if !self.is_isolated && cfg!(target_os = "windows") {
                    dirs::data_local_dir()
                        .map(|d| d.join("hermes").exists())
                        .unwrap_or(false)
                } else {
                    false
                }
            }
            "grok_bot" => self.home_dir.join(".grokbot/exports").exists(),
            _ => false,
        }
    }

    pub fn hook_config_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude/settings.json")),
            "codex" => Ok(self.codex_home().join("hooks.json")),
            "zcode" => Ok(self.home_dir.join(".zcode/settings.json")),
            "trae_cn" => Ok(self.home_dir.join(".trae-cn/hooks.json")),
            other => Err(MemoryError::Unsupported(format!(
                "hooks are not supported for {other}"
            ))),
        }
    }

    pub fn skill_target_path(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude/skills/memory-recall/SKILL.md")),
            "codex" => Ok(self.codex_home().join("skills/memory-recall/SKILL.md")),
            "opencode" => Ok(self.home_dir.join(".config/opencode/skills/memory-recall/SKILL.md")),
            "antigravity" => Ok(self.home_dir.join(".gemini/config/skills/memory-recall/SKILL.md")),
            "dsh" => Ok(self.home_dir.join(".dsh/skills/memory-recall/SKILL.md")),
            "zcode" => Ok(self.home_dir.join(".zcode/skills/memory-recall/SKILL.md")),
            "cursor" => Ok(self.home_dir.join(".cursor/skills/memory-recall/SKILL.md")),
            "gemini_cli" => Ok(self.home_dir.join(".gemini/skills/memory-recall/SKILL.md")),
            "workbuddy" => Ok(self.home_dir.join(".workbuddy/skills/memory-recall/SKILL.md")),
            other => Err(MemoryError::Unsupported(format!(
                "skills are not supported for {other}"
            ))),
        }
    }
}

pub fn detect_agents(paths: &HomePaths) -> Vec<AgentConnectStatus> {
    KNOWN_AGENTS
        .iter()
        .map(|spec| {
            let cfg_path_opt = if spec.mcp_supported {
                paths.mcp_config_path(spec.id).ok()
            } else if spec.hook_supported {
                paths.hook_config_path(spec.id).ok()
            } else {
                paths.display_source_path(spec.id).ok()
            };
            let cfg_path = cfg_path_opt.unwrap_or_else(|| paths.home_dir.clone());
            let cfg_exists = cfg_path.exists() && spec.mcp_supported;
            let detected = paths.is_agent_detected(
                spec.id,
                cfg_exists || (spec.hook_supported && cfg_path.exists()),
            );
            let (mcp_configured, configured_scope) = if spec.mcp_supported && cfg_path.exists() {
                inspect_mcp_config(&cfg_path, spec.id)
            } else {
                (false, None)
            };
            let (hook_enabled, prompt_recall_enabled) = if spec.hook_supported {
                paths
                    .hook_config_path(spec.id)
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
            let skill_installed = if spec.skill_supported {
                paths
                    .skill_target_path(spec.id)
                    .map(|p| p.exists())
                    .unwrap_or(false)
            } else {
                false
            };

            AgentConnectStatus {
                agent: spec.id.to_string(),
                display_name: spec.display.to_string(),
                detected,
                config_path: cfg_path.to_string_lossy().into_owned(),
                config_exists: cfg_exists,
                mcp_supported: spec.mcp_supported,
                mcp_configured,
                configured_scope,
                skill_supported: spec.skill_supported,
                hook_supported: spec.hook_supported,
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
    let spec = agent_spec(agent)?;
    if !spec.mcp_supported {
        return Err(MemoryError::Unsupported(format!(
            "MCP auto-configuration is not supported for {}",
            spec.display
        )));
    }
    let agent = spec.id;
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

    let is_yaml = cfg_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("yml") || s.eq_ignore_ascii_case("yaml"))
        .unwrap_or(false);

    let proposed = match agent {
        "codex" => patch_codex_toml(&original, binary_path, &args),
        "opencode" => patch_opencode_json(&original, binary_path, &args)?,
        "dsh" if is_yaml => patch_dsh_yaml(&original, binary_path, &args)?,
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
    let mut child = match cmd.spawn() {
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
            "clientInfo": { "name": "memory-recall-test", "version": "0.2.0" }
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
    let info = parsed.get("result").and_then(|r| r.get("serverInfo"));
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
    let spec = agent_spec(agent)?;
    if !spec.skill_supported {
        return Err(MemoryError::Unsupported(format!(
            "skills are not supported for {}",
            spec.display
        )));
    }
    if !skill_source.exists() {
        return Err(MemoryError::NotFound(format!(
            "skill source missing: {}",
            skill_source.display()
        )));
    }
    let dst = paths.skill_target_path(spec.id)?;
    let _ = backup_file(&dst, backups_dir, &format!("skill-{}", spec.id))?;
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
    let spec = agent_spec(agent)?;
    if !spec.mcp_supported {
        return Ok((None, None));
    }
    let agent = spec.id;
    let cfg_path = paths.mcp_config_path(agent)?;
    if !cfg_path.exists() {
        return Ok((None, None));
    }
    let original = fs::read_to_string(&cfg_path)?;
    let is_yaml = cfg_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("yml") || s.eq_ignore_ascii_case("yaml"))
        .unwrap_or(false);
    let (updated, removed) = match agent {
        "codex" => remove_codex_toml_section(&original),
        "opencode" => remove_json_server_key(&original, "mcp")?,
        "dsh" if is_yaml => remove_dsh_yaml_block(&original)?,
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
    let spec = agent_spec(agent)?;
    if !spec.skill_supported {
        return Ok((None, None));
    }
    let agent = spec.id;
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
        .filter(|spec| spec.hook_supported)
        .map(|spec| {
            let p = paths.hook_config_path(spec.id).unwrap();
            let installed = has_managed_hooks(&p);
            HookStatus {
                agent: spec.id.to_string(),
                display_name: spec.display.to_string(),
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

/// Install or remove memory-recall hooks for supported agents (`claude`, `codex`, `zcode`, `trae_cn`)
/// WITHOUT clobbering existing user hooks.
pub fn set_hook_enabled(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
    enabled: bool,
) -> Result<HookStatus> {
    set_hook_enabled_with_bin(paths, backups_dir, agent, enabled, "mrecall")
}

pub fn set_hook_enabled_with_bin(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
    enabled: bool,
    binary_path: &str,
) -> Result<HookStatus> {
    set_hook_enabled_with_options(paths, backups_dir, agent, enabled, binary_path, false)
}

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
    let clean = original.trim_start_matches('\u{feff}');
    let mut doc: Value = serde_json::from_str(clean)
        .map_err(|e| MemoryError::Config(format!("invalid json in {}: {e}", cfg_path.display())))?;
    let root = doc
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("hook config root must be a JSON object".into()))?;
    if agent == "trae_cn" && !root.contains_key("version") {
        root.insert("version".to_string(), json!(1));
    }
    let hooks_obj = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("hooks field must be a JSON object".into()))?;

    strip_managed_hooks_from_obj(hooks_obj);

    if agent == "trae_cn" {
        let capture_dir = paths.home_dir.join(".trae-cn/memory-recall");
        fs::create_dir_all(&capture_dir)?;
        let cmd = format_hook_command_for(binary_path, "trae-capture");
        for ev in ["UserPromptSubmit", "Stop"] {
            let arr = hooks_obj
                .entry(ev)
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| MemoryError::Config(format!("hooks.{ev} must be an array")))?;
            arr.push(json!({
                "hooks": [{
                    "type": "command",
                    "command": cmd,
                    "timeout": 10,
                    "_managed_by": HOOK_MARKER
                }]
            }));
        }
    } else {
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
                .ok_or_else(|| {
                    MemoryError::Config("hooks.UserPromptSubmit must be an array".into())
                })?;
            prompt_arr.push(json!({
                "matcher": "",
                "hooks": [{
                    "type": "command",
                    "command": prompt_cmd,
                    "_managed_by": HOOK_MARKER
                }]
            }));
        }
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
    let spec = agent_spec(agent)?;
    if !spec.hook_supported {
        return Ok((None, None));
    }
    let agent = spec.id;
    let cfg_path = paths.hook_config_path(agent)?;
    if !cfg_path.exists() {
        return Ok((None, None));
    }
    let original = fs::read_to_string(&cfg_path)?;
    let clean = original.trim_start_matches('\u{feff}');
    let mut doc: Value = serde_json::from_str(clean)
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
                    .map(|c| {
                        c.contains(HOOK_MARKER)
                            || c.contains("mrecall hook ")
                            || c.contains("trae-capture")
                    })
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
    let Ok(doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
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
    let Ok(doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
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
    let is_yaml = cfg_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("yml") || s.eq_ignore_ascii_case("yaml"))
        .unwrap_or(false);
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
        "dsh" if is_yaml => {
            let found = raw.contains(DSH_YAML_START) && raw.contains(DSH_YAML_END);
            let scope = found.then(|| {
                if raw.contains("\"--project\"") || raw.contains("'--project'") {
                    "project_scoped".to_string()
                } else {
                    "full_archive".to_string()
                }
            });
            (found, scope)
        }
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

fn patch_dsh_yaml(original: &str, binary_path: &str, args: &[String]) -> Result<String> {
    let (stripped, _) = remove_dsh_yaml_block(original)?;
    let cmd_json = serde_json::to_string(binary_path).unwrap_or_else(|_| format!("\"{binary_path}\""));
    let mut block = vec![
        DSH_YAML_START.to_string(),
        "- insert:".to_string(),
        "    - id: memory-recall".to_string(),
        "      name: \"@deepseek-ai/dsh-mcp-client\"".to_string(),
        "      config:".to_string(),
        "        serverName: memory-recall".to_string(),
        "        transport: stdio".to_string(),
        format!("        command: {cmd_json}"),
        "        args:".to_string(),
    ];
    for a in args {
        let aj = serde_json::to_string(a).unwrap_or_else(|_| format!("\"{a}\""));
        block.push(format!("          - {aj}"));
    }
    block.push(DSH_YAML_END.to_string());

    let trimmed = stripped.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        Ok(format!("{}\n", block.join("\n")))
    } else {
        Ok(format!("{}\n\n{}\n", stripped.trim_end(), block.join("\n")))
    }
}

fn remove_dsh_yaml_block(original: &str) -> Result<(String, bool)> {
    let mut kept = Vec::new();
    let mut inside = false;
    let mut removed = false;
    let mut has_entry = false;
    let normalized = original.replace("\r\n", "\n");
    for line in normalized.lines() {
        let trim = line.trim();
        if trim == DSH_YAML_START {
            if inside {
                return Err(MemoryError::Config(
                    "DSH YAML contains nested memory-recall start marker".into(),
                ));
            }
            inside = true;
            removed = true;
            continue;
        }
        if trim == DSH_YAML_END {
            if !inside {
                return Err(MemoryError::Config(
                    "DSH YAML contains unmatched memory-recall end marker".into(),
                ));
            }
            inside = false;
            removed = true;
            continue;
        }
        if inside {
            continue;
        }
        if !trim.is_empty() && !trim.starts_with('#') {
            has_entry = true;
        }
        kept.push(line);
    }
    if inside {
        return Err(MemoryError::Config(
            "DSH YAML is missing memory-recall end marker".into(),
        ));
    }
    if !removed {
        return Ok((original.to_string(), false));
    }
    let content = kept.join("\n").trim_end().to_string();
    if content.is_empty() || !has_entry {
        Ok(("[]\n".to_string(), true))
    } else {
        Ok((format!("{content}\n"), true))
    }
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
        .find(|s| s.id == agent)
        .map(|s| s.display)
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
    let block = format!("{section_header}\ncommand = \"{escaped_bin}\"\nargs = [{args_toml}]\n");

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
        "claude" | "claude-code" | "claude_code" | "claudecode" => Ok("claude"),
        "codex" | "codex-cli" | "codex_cli" => Ok("codex"),
        "opencode" | "open-code" | "open_code" => Ok("opencode"),
        "antigravity" | "agy" | "orca" => Ok("antigravity"),
        "dsh" | "deepseek_harness" | "deepseek-harness" => Ok("dsh"),
        "zcode" => Ok("zcode"),
        "cursor" => Ok("cursor"),
        "gemini_cli" | "gemini-cli" | "geminicli" => Ok("gemini_cli"),
        "workbuddy" | "work-buddy" | "work_buddy" => Ok("workbuddy"),
        "trae_cn" | "trae-cn" | "trae" | "traecn" => Ok("trae_cn"),
        "hermes" => Ok("hermes"),
        "pi" | "pi-cli" | "pi_cli" => Ok("pi"),
        "omp" | "oh-my-pi" | "oh_my_pi" => Ok("omp"),
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => Ok("qwen_work"),
        "grok_bot" | "grok-bot" | "grokbot" => Ok("grok_bot"),
        other => Err(MemoryError::Unsupported(format!("unknown agent: {other}"))),
    }
}
