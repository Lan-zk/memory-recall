use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use similar::TextDiff;

use crate::config::{
    atomic_write, backup_file, clear_dev_home_override, paths_equal_normalized,
    read_active_dev_home_override, resolve_user_home_dir, write_dev_home_override, DevHomeOverride,
    MemoryHome, MEMORY_RECALL_HOME_ENV,
};
use crate::error::{MemoryError, Result};
use crate::models::{
    AgentConnectStatus, ConfigApplyResult, ConfigFilePatch, ConfigPatchPreview, ConnectScope,
    HookStatus, McpPingResult,
};
use crate::text::now_iso_and_epoch;

const HOOK_MARKER: &str = "memory-recall";
const HOOK_EVENTS: &[&str] = &["SessionStart", "UserPromptSubmit", "Stop", "PreCompact"];
const CODEX_MCP_SECTION: &str = "[mcp_servers.memory-recall]";
const DSH_YAML_START: &str = "# >>> memory-recall-mcp-start >>>";
const DSH_YAML_END: &str = "# <<< memory-recall-mcp-end <<<";
const DSH_HOOKS_YAML_START: &str = "# >>> memory-recall-hooks-start >>>";
const DSH_HOOKS_YAML_END: &str = "# <<< memory-recall-hooks-end <<<";
const DSH_HOOKS_BRIDGE_PLUGIN_ID: &str = "memory-recall-hooks";
const DSH_TUI_PROFILE_PACKAGE: &str = r#"{
  "name": "dsh-profile-tui",
  "private": true,
  "dependencies": {},
  "dsh": {
    "profile": {
      "bundles": [
        "@deepseek-ai/dsh-base"
      ]
    }
  }
}
"#;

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
        hook_supported: true,
    },
    AgentSpec {
        id: "dsh",
        display: "DSH",
        mcp_supported: true,
        skill_supported: true,
        hook_supported: true,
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
        mcp_supported: true,
        skill_supported: true,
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

    fn dsh_home(&self) -> PathBuf {
        if !self.is_isolated {
            if let Some(value) = std::env::var_os("DSH_HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(value);
            }
        }
        self.home_dir.join(".dsh")
    }

    fn dsh_profile_patch_path(&self, profile: &str) -> PathBuf {
        self.dsh_home()
            .join("profiles")
            .join(profile)
            .join("cordis.patch.yml")
    }

    fn dsh_profile_initialized(&self, profile: &str) -> bool {
        let dir = self.dsh_home().join("profiles").join(profile);
        dir.join("package.json").is_file() || dir.join("cordis.patch.yml").is_file()
    }

    fn dsh_existing_profile_patch_paths(&self) -> Vec<PathBuf> {
        ["desktop", "tui"]
            .into_iter()
            .filter(|profile| self.dsh_profile_initialized(profile))
            .map(|profile| self.dsh_profile_patch_path(profile))
            .collect()
    }

    fn dsh_mcp_target_paths(&self) -> Vec<PathBuf> {
        let mut targets = Vec::new();
        if self.dsh_profile_initialized("desktop") {
            targets.push(self.dsh_profile_patch_path("desktop"));
        }
        targets.push(self.dsh_profile_patch_path("tui"));
        targets
    }

    pub(crate) fn dsh_hooks_bridge_installed(&self) -> bool {
        self.dsh_mcp_target_paths().into_iter().all(|path| {
            fs::read_to_string(path)
                .map(|raw| dsh_yaml_has_hooks_bridge(&raw))
                .unwrap_or(false)
        })
    }

    pub(crate) fn dsh_any_hooks_bridge_installed(&self) -> bool {
        self.dsh_existing_profile_patch_paths()
            .into_iter()
            .any(|path| {
                fs::read_to_string(path)
                    .map(|raw| dsh_yaml_has_hooks_bridge(&raw))
                    .unwrap_or(false)
            })
    }

    /// Pi CLI agent config directory (`$PI_CODING_AGENT_DIR` or `~/.pi/agent`).
    fn pi_agent_dir(&self) -> PathBuf {
        if self.is_isolated {
            self.home_dir.join(".pi").join("agent")
        } else {
            crate::adapters::pi_omp::resolve_pi_agent_dir(&self.home_dir)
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
                let preferred = self.home_dir.join(".gemini/config/mcp_config.json");
                let config_dir = self.home_dir.join(".gemini/config");
                if preferred.exists() || config_dir.exists() {
                    Ok(preferred)
                } else {
                    Ok(self.home_dir.join(".gemini/antigravity/mcp_config.json"))
                }
            }
            "dsh" => Ok(self
                .dsh_existing_profile_patch_paths()
                .into_iter()
                .next()
                .unwrap_or_else(|| self.dsh_profile_patch_path("tui"))),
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
            "pi" => Ok(self.pi_agent_dir().join("mcp.json")),
            other => Err(MemoryError::Unsupported(format!(
                "MCP auto-configuration is not supported for {other}"
            ))),
        }
    }

    pub fn all_mcp_config_paths(&self, agent: &str) -> Result<Vec<PathBuf>> {
        match normalize_agent(agent)? {
            "antigravity" => Ok(vec![
                self.home_dir.join(".gemini/config/mcp_config.json"),
                self.home_dir.join(".gemini/antigravity/mcp_config.json"),
            ]),
            "dsh" => Ok(vec![
                self.dsh_profile_patch_path("desktop"),
                self.dsh_profile_patch_path("tui"),
            ]),
            other => Ok(vec![self.mcp_config_path(other)?]),
        }
    }

    pub fn agent_dir(&self, agent: &str) -> Result<PathBuf> {
        match normalize_agent(agent)? {
            "claude" => Ok(self.home_dir.join(".claude")),
            "codex" => Ok(self.codex_home()),
            "opencode" => Ok(self.home_dir.join(".config/opencode")),
            "antigravity" => Ok(self.home_dir.join(".gemini/antigravity")),
            "dsh" => Ok(self.dsh_home()),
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
            "antigravity" => Ok(self.home_dir.join(".gemini/config/hooks.json")),
            "dsh" => Ok(self.dsh_home().join("memory-recall-hooks.json")),
            "zcode" => Ok(self.home_dir.join(".zcode/cli/config.json")),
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
            "dsh" => Ok(self.dsh_home().join("skills/memory-recall/SKILL.md")),
            "zcode" => Ok(self.home_dir.join(".zcode/skills/memory-recall/SKILL.md")),
            "cursor" => Ok(self.home_dir.join(".cursor/skills/memory-recall/SKILL.md")),
            "gemini_cli" => Ok(self.home_dir.join(".gemini/skills/memory-recall/SKILL.md")),
            "workbuddy" => Ok(self.home_dir.join(".workbuddy/skills/memory-recall/SKILL.md")),
            "pi" => Ok(self.pi_agent_dir().join("skills/memory-recall/SKILL.md")),
            other => Err(MemoryError::Unsupported(format!(
                "skills are not supported for {other}"
            ))),
        }
    }
}

pub fn stable_mrecall_binary_path(home: &MemoryHome) -> PathBuf {
    home.root()
        .join("bin")
        .join(if cfg!(windows) { "mrecall.exe" } else { "mrecall" })
}

fn is_default_memory_home(home: &MemoryHome) -> bool {
    if std::env::var_os(MEMORY_RECALL_HOME_ENV)
        .filter(|v| !v.is_empty())
        .is_some()
    {
        return false;
    }
    let Some(real_home) = resolve_user_home_dir() else {
        return false;
    };
    let default_root = real_home.join(".memory-recall");
    let a = fs::canonicalize(home.root()).unwrap_or_else(|_| home.root().to_path_buf());
    let b = fs::canonicalize(&default_root).unwrap_or(default_root);
    a == b
}

#[cfg(unix)]
fn update_unix_symlink(link_path: &Path, target: &Path) -> Result<()> {
    let parent = link_path.parent().unwrap_or_else(|| Path::new("."));
    let tmp_link = parent.join(format!(".mrecall.{}.tmp", uuid::Uuid::new_v4()));
    let _ = fs::remove_file(&tmp_link);
    std::os::unix::fs::symlink(target, &tmp_link)?;
    if fs::rename(&tmp_link, link_path).is_err() {
        let _ = fs::remove_file(&tmp_link);
        if link_path
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            let _ = fs::remove_file(link_path);
        }
        std::os::unix::fs::symlink(target, link_path)?;
    }
    Ok(())
}

/// Ensure a stable `mrecall` entry exists under `<home>/bin/mrecall(.exe)` pointing to (Unix
/// symlink) or copying (Windows) `source_binary`.
pub fn ensure_stable_mrecall_link(home: &MemoryHome, source_binary: &Path) -> Result<PathBuf> {
    if !source_binary.is_file() {
        return Err(MemoryError::NotFound(format!(
            "source mrecall binary not found: {}",
            source_binary.display()
        )));
    }
    let target = stable_mrecall_binary_path(home);
    if let (Ok(src_canon), Ok(dst_canon)) =
        (fs::canonicalize(source_binary), fs::canonicalize(&target))
    {
        if src_canon == dst_canon {
            return Ok(target);
        }
    }
    if let Some(bin_dir) = target.parent() {
        fs::create_dir_all(bin_dir)?;
    }

    #[cfg(unix)]
    {
        update_unix_symlink(&target, source_binary)?;
        if is_default_memory_home(home) {
            if let Some(real_home) = resolve_user_home_dir() {
                let local_bin = real_home.join(".local/bin/mrecall");
                if local_bin
                    .symlink_metadata()
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                {
                    if let Ok(existing_target) = fs::read_link(&local_bin) {
                        let lower = existing_target.to_string_lossy().to_ascii_lowercase();
                        if lower.contains("memory-recall")
                            || lower.contains("memory recall")
                            || lower.contains("mrecall")
                        {
                            let _ = update_unix_symlink(&local_bin, &target);
                        }
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    {
        let src_meta = fs::metadata(source_binary)?;
        let needs_copy = match fs::metadata(&target) {
            Ok(dst_meta) if dst_meta.is_file() => {
                src_meta.len() != dst_meta.len()
                    || src_meta.modified().ok() != dst_meta.modified().ok()
            }
            _ => true,
        };
        if needs_copy {
            let parent = target.parent().unwrap_or_else(|| Path::new("."));
            let tmp_copy = parent.join(format!(".mrecall.{}.tmp", uuid::Uuid::new_v4()));
            fs::copy(source_binary, &tmp_copy)?;
            if let Err(err) = replace_windows_exe(&tmp_copy, &target) {
                let _ = fs::remove_file(&tmp_copy);
                return Err(err);
            }
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = is_default_memory_home(home);
    }

    Ok(target)
}

#[cfg(windows)]
fn replace_windows_exe(tmp_copy: &Path, target: &Path) -> Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with(".mrecall.old.") && name.ends_with(".exe") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    if fs::rename(tmp_copy, target).is_ok() {
        return Ok(());
    }
    if target.exists() {
        let displaced = parent.join(format!(".mrecall.old.{}.exe", uuid::Uuid::new_v4()));
        fs::rename(target, &displaced)?;
        if let Err(err) = fs::rename(tmp_copy, target) {
            let _ = fs::rename(&displaced, target);
            return Err(err.into());
        }
        let _ = fs::remove_file(&displaced);
        return Ok(());
    }
    fs::rename(tmp_copy, target)?;
    Ok(())
}

/// Result returned when releasing or restoring temporary dev Agent routing.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevRoutingRestoreReport {
    pub override_cleared: bool,
    pub binary_restored: bool,
}

#[cfg(unix)]
const UNIX_PROD_BACKUP_META_NAME: &str = ".mrecall.prod-backup.json";
#[cfg(unix)]
const UNIX_PROD_BACKUP_BIN_NAME: &str = "mrecall.prod-backup";
#[cfg(windows)]
const WIN_PROD_BACKUP_BIN_NAME: &str = "mrecall.prod-backup.exe";

#[cfg(unix)]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct UnixBinBackup {
    symlink_target: Option<String>,
    backup_file: Option<String>,
}

/// Returns `true` when a saved production `mrecall` backup exists under `<prod_home>/bin/`.
pub fn has_prod_mrecall_backup(prod_home: &MemoryHome) -> bool {
    let bin_dir = prod_home.root().join("bin");
    #[cfg(windows)]
    {
        bin_dir.join(WIN_PROD_BACKUP_BIN_NAME).is_file()
    }
    #[cfg(unix)]
    {
        bin_dir.join(UNIX_PROD_BACKUP_META_NAME).is_file()
            || bin_dir.join(UNIX_PROD_BACKUP_BIN_NAME).is_file()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = bin_dir;
        false
    }
}

/// Remove any leftover production `mrecall` backup files after a formal GUI launch self-heals.
pub fn cleanup_stale_prod_mrecall_backup(prod_home: &MemoryHome) {
    let bin_dir = prod_home.root().join("bin");
    #[cfg(windows)]
    {
        let _ = fs::remove_file(bin_dir.join(WIN_PROD_BACKUP_BIN_NAME));
    }
    #[cfg(unix)]
    {
        let _ = fs::remove_file(bin_dir.join(UNIX_PROD_BACKUP_META_NAME));
        let _ = fs::remove_file(bin_dir.join(UNIX_PROD_BACKUP_BIN_NAME));
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = bin_dir;
    }
}

fn backup_prod_mrecall_if_absent(prod_home: &MemoryHome) -> Result<()> {
    let target = stable_mrecall_binary_path(prod_home);
    let bin_dir = target.parent().unwrap_or_else(|| prod_home.root());
    fs::create_dir_all(bin_dir)?;

    #[cfg(windows)]
    {
        let backup = bin_dir.join(WIN_PROD_BACKUP_BIN_NAME);
        if backup.exists() || !target.exists() {
            return Ok(());
        }
        fs::copy(&target, &backup)?;
    }

    #[cfg(unix)]
    {
        let meta_path = bin_dir.join(UNIX_PROD_BACKUP_META_NAME);
        if meta_path.exists() {
            return Ok(());
        }
        let backup = match fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let link_target = fs::read_link(&target)?;
                UnixBinBackup {
                    symlink_target: Some(link_target.to_string_lossy().into_owned()),
                    backup_file: None,
                }
            }
            Ok(meta) if meta.is_file() => {
                let backup_file = bin_dir.join(UNIX_PROD_BACKUP_BIN_NAME);
                fs::copy(&target, &backup_file)?;
                UnixBinBackup {
                    symlink_target: None,
                    backup_file: Some(UNIX_PROD_BACKUP_BIN_NAME.to_string()),
                }
            }
            _ => UnixBinBackup {
                symlink_target: None,
                backup_file: None,
            },
        };
        let json = serde_json::to_string_pretty(&backup)?;
        atomic_write(&meta_path, json.as_bytes())?;
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = target;
    }

    Ok(())
}

fn restore_prod_mrecall_from_backup(prod_home: &MemoryHome) -> Result<bool> {
    let target = stable_mrecall_binary_path(prod_home);
    let bin_dir = target.parent().unwrap_or_else(|| prod_home.root());

    #[cfg(windows)]
    {
        let backup = bin_dir.join(WIN_PROD_BACKUP_BIN_NAME);
        if !backup.is_file() {
            return Ok(false);
        }
        fs::create_dir_all(bin_dir)?;
        let tmp_copy = bin_dir.join(format!(".mrecall.{}.tmp", uuid::Uuid::new_v4()));
        fs::copy(&backup, &tmp_copy)?;
        if let Err(err) = replace_windows_exe(&tmp_copy, &target) {
            let _ = fs::remove_file(&tmp_copy);
            return Err(err);
        }
        let _ = fs::remove_file(&backup);
        return Ok(true);
    }

    #[cfg(unix)]
    {
        let meta_path = bin_dir.join(UNIX_PROD_BACKUP_META_NAME);
        let fallback_bin = bin_dir.join(UNIX_PROD_BACKUP_BIN_NAME);
        if meta_path.is_file() {
            let raw = fs::read_to_string(&meta_path)?;
            let meta: UnixBinBackup = serde_json::from_str(&raw)?;
            let mut restored = false;
            if let Some(ref sym_target) = meta.symlink_target {
                fs::create_dir_all(bin_dir)?;
                update_unix_symlink(&target, Path::new(sym_target))?;
                restored = true;
            } else if let Some(ref file_name) = meta.backup_file {
                let src = bin_dir.join(file_name);
                if src.is_file() {
                    fs::create_dir_all(bin_dir)?;
                    let tmp_copy = bin_dir.join(format!(".mrecall.{}.tmp", uuid::Uuid::new_v4()));
                    fs::copy(&src, &tmp_copy)?;
                    fs::rename(&tmp_copy, &target)?;
                    let _ = fs::remove_file(&src);
                    restored = true;
                }
            } else if fs::symlink_metadata(&target).is_ok() {
                let _ = fs::remove_file(&target);
                restored = true;
            }
            let _ = fs::remove_file(&meta_path);
            return Ok(restored);
        }
        if fallback_bin.is_file() {
            fs::create_dir_all(bin_dir)?;
            let tmp_copy = bin_dir.join(format!(".mrecall.{}.tmp", uuid::Uuid::new_v4()));
            fs::copy(&fallback_bin, &tmp_copy)?;
            fs::rename(&tmp_copy, &target)?;
            let _ = fs::remove_file(&fallback_bin);
            return Ok(true);
        }
        return Ok(false);
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, bin_dir);
        Ok(false)
    }
}

/// Clear `.dev-home-override` and restore `<prod_home>/bin/mrecall(.exe)` from backup when safe.
pub fn restore_dev_agent_routing(
    prod_home: &MemoryHome,
    only_if_owner_pid: Option<u32>,
) -> Result<DevRoutingRestoreReport> {
    let override_cleared = clear_dev_home_override(prod_home, only_if_owner_pid)?;
    let should_restore_bin = only_if_owner_pid.is_none()
        || override_cleared
        || read_active_dev_home_override(prod_home).is_none();
    let binary_restored = if should_restore_bin {
        restore_prod_mrecall_from_backup(prod_home)?
    } else {
        false
    };
    Ok(DevRoutingRestoreReport {
        override_cleared,
        binary_restored,
    })
}

/// RAII guard that temporarily redirects external Agent Skill/Hook/MCP traffic to `dev_home`
/// via `<prod_home>/.dev-home-override` and optionally swaps `<prod_home>/bin/mrecall(.exe)`.
/// Dropping the guard restores the original state automatically.
pub struct DevAgentRoutingGuard {
    prod_home: MemoryHome,
    owner_pid: u32,
    released: bool,
}

impl DevAgentRoutingGuard {
    pub fn activate(
        prod_home: MemoryHome,
        dev_home: &MemoryHome,
        dev_mrecall_bin: Option<&Path>,
        owner_pid: u32,
    ) -> Result<Self> {
        if paths_equal_normalized(prod_home.root(), dev_home.root()) {
            return Err(MemoryError::InvalidInput(
                "dev routing target cannot be the same directory as production home".into(),
            ));
        }
        dev_home.ensure_dirs()?;
        let (started_at, _) = now_iso_and_epoch();
        let override_cfg = DevHomeOverride {
            home_dir: dev_home.root().to_string_lossy().into_owned(),
            owner_pid,
            started_at,
            source_bin: dev_mrecall_bin.map(|p| p.to_string_lossy().into_owned()),
        };
        write_dev_home_override(&prod_home, &override_cfg)?;

        if let Some(bin) = dev_mrecall_bin {
            if bin.is_file() {
                let target = stable_mrecall_binary_path(&prod_home);
                let same_bin = match (fs::canonicalize(bin), fs::canonicalize(&target)) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                };
                if !same_bin {
                    let swap_res = (|| -> Result<()> {
                        backup_prod_mrecall_if_absent(&prod_home)?;
                        let _ = ensure_stable_mrecall_link(&prod_home, bin)?;
                        Ok(())
                    })();
                    if let Err(err) = swap_res {
                        let _ = clear_dev_home_override(&prod_home, Some(owner_pid));
                        return Err(err);
                    }
                }
            }
        }

        Ok(Self {
            prod_home,
            owner_pid,
            released: false,
        })
    }

    /// Idempotently release the override and restore the backed-up production `mrecall` binary.
    pub fn release(&mut self) -> Result<DevRoutingRestoreReport> {
        if self.released {
            return Ok(DevRoutingRestoreReport::default());
        }
        self.released = true;
        restore_dev_agent_routing(&self.prod_home, Some(self.owner_pid))
    }
}

impl Drop for DevAgentRoutingGuard {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

fn is_configured_binary_valid(paths: &HomePaths, bin: &str) -> bool {
    let cleaned = bin.trim().trim_matches(|c| c == '"' || c == '\'').trim();
    if cleaned.is_empty() {
        return false;
    }
    if cleaned.contains('/') || cleaned.contains('\\') {
        Path::new(cleaned).is_file()
    } else if paths.is_isolated {
        true
    } else {
        paths.has_cli_binary("mrecall")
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
            let mut cfg_path = cfg_path_opt.unwrap_or_else(|| paths.home_dir.clone());
            let (cfg_exists, mcp_configured, configured_scope, mcp_binary_path) = if spec.id == "dsh" {
                let mut any_exists = false;
                let mut all_configured = true;
                let mut configured = (false, None, None);
                let mut configured_path: Option<PathBuf> = None;
                for path in paths.dsh_mcp_target_paths() {
                    if !path.exists() {
                        all_configured = false;
                        continue;
                    }
                    any_exists = true;
                    let inspected = inspect_mcp_config(&path, spec.id);
                    if inspected.0 {
                        if configured_path.is_none() {
                            configured = inspected;
                            configured_path = Some(path);
                        }
                    } else {
                        all_configured = false;
                    }
                }
                if all_configured {
                    if let Some(path) = configured_path {
                        cfg_path = path;
                    }
                    (
                        spec.mcp_supported && any_exists,
                        configured.0,
                        configured.1,
                        configured.2,
                    )
                } else {
                    (spec.mcp_supported && any_exists, false, None, None)
                }
            } else {
                let exists = cfg_path.exists() && spec.mcp_supported;
                let inspected = if spec.mcp_supported && cfg_path.exists() {
                    inspect_mcp_config(&cfg_path, spec.id)
                } else {
                    (false, None, None)
                };
                (exists, inspected.0, inspected.1, inspected.2)
            };
            let detected = paths.is_agent_detected(
                spec.id,
                cfg_exists || (spec.hook_supported && cfg_path.exists()),
            );
            let mcp_binary_valid = !mcp_configured
                || mcp_binary_path
                    .as_deref()
                    .is_some_and(|b| is_configured_binary_valid(paths, b));

            let hook_cfg_path_opt = if spec.hook_supported {
                paths.hook_config_path(spec.id).ok()
            } else {
                None
            };
            let dsh_bridge_installed =
                spec.id != "dsh" || paths.dsh_hooks_bridge_installed();
            let (hook_enabled, prompt_recall_enabled, hook_binary_path, hook_cmd) =
                if let Some(ref p) = hook_cfg_path_opt {
                    let info = inspect_hook_file(p);
                    let enabled = info.has_any && dsh_bridge_installed;
                    let bin = if enabled {
                        info.first_command
                            .as_deref()
                            .and_then(extract_command_executable)
                    } else {
                        None
                    };
                    (enabled, info.has_prompt_recall, bin, info.first_command)
                } else {
                    (false, false, None, None)
                };
            let hook_binary_valid = !hook_enabled
                || hook_binary_path
                    .as_deref()
                    .is_some_and(|b| is_configured_binary_valid(paths, b));
            let hook_prereq_warning = if hook_enabled
                && hook_cmd.as_deref().is_some_and(hook_command_shell_unsafe)
            {
                Some("hook_command_unquoted_backslash".to_string())
            } else if spec.id == "codex"
                && hook_enabled
                && !codex_hooks_feature_enabled(&paths.codex_home().join("config.toml"))
            {
                Some("codex_hooks_feature_disabled".to_string())
            } else {
                None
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
                mcp_binary_path,
                mcp_binary_valid,
                skill_supported: spec.skill_supported,
                hook_supported: spec.hook_supported,
                hook_enabled,
                hook_binary_path,
                hook_binary_valid,
                hook_prereq_warning,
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

    if agent == "dsh" {
        let mut primary: Option<ConfigPatchPreview> = None;
        let mut additional = Vec::new();
        for target in paths.dsh_mcp_target_paths() {
            let original_exists = target.exists();
            let original = if original_exists {
                fs::read_to_string(&target)?
            } else {
                String::new()
            };
            let proposed = patch_dsh_yaml(&original, binary_path, &args)?;
            let diff = unified_config_diff(&target, &original, &proposed);
            if primary.is_none() {
                primary = Some(ConfigPatchPreview {
                    agent: agent.to_string(),
                    config_path: target.to_string_lossy().into_owned(),
                    scope,
                    project_dir: project_dir.map(str::to_string),
                    unified_diff: diff,
                    proposed_content: proposed,
                    original_exists,
                    additional_patches: Vec::new(),
                });
            } else {
                additional.push(ConfigFilePatch {
                    config_path: target.to_string_lossy().into_owned(),
                    unified_diff: diff,
                    proposed_content: proposed,
                    original_exists,
                });
            }
        }
        let tui_package = paths.dsh_home().join("profiles/tui/package.json");
        if !tui_package.exists() {
            additional.push(ConfigFilePatch {
                config_path: tui_package.to_string_lossy().into_owned(),
                unified_diff: unified_config_diff(&tui_package, "", DSH_TUI_PROFILE_PACKAGE),
                proposed_content: DSH_TUI_PROFILE_PACKAGE.to_string(),
                original_exists: false,
            });
        }
        let mut preview = primary.ok_or_else(|| {
            MemoryError::Config("DSH profile target list unexpectedly empty".into())
        })?;
        if !additional.is_empty() {
            let extra_diff = additional
                .iter()
                .map(|patch| patch.unified_diff.trim_end_matches('\n'))
                .collect::<Vec<_>>()
                .join("\n");
            if !preview.unified_diff.is_empty() && !preview.unified_diff.ends_with('\n') {
                preview.unified_diff.push('\n');
            }
            preview.unified_diff.push_str(&extra_diff);
            preview.unified_diff.push('\n');
            preview.additional_patches = additional;
        }
        return Ok(preview);
    }

    let cfg_path = paths.mcp_config_path(agent)?;
    let original_exists = cfg_path.exists();
    let original = if original_exists {
        fs::read_to_string(&cfg_path)?
    } else {
        String::new()
    };

    let proposed = match agent {
        "codex" => patch_codex_toml(&original, binary_path, &args),
        "opencode" => patch_opencode_json(&original, binary_path, &args)?,
        "zcode" => patch_zcode_mcp_json(&original, binary_path, &args)?,
        _ => patch_mcp_servers_json(&original, binary_path, &args)?,
    };

    let diff = unified_config_diff(&cfg_path, &original, &proposed);

    Ok(ConfigPatchPreview {
        agent: agent.to_string(),
        config_path: cfg_path.to_string_lossy().into_owned(),
        scope,
        project_dir: project_dir.map(str::to_string),
        unified_diff: diff,
        proposed_content: proposed,
        original_exists,
        additional_patches: Vec::new(),
    })
}

fn unified_config_diff(path: &Path, original: &str, proposed: &str) -> String {
    TextDiff::from_lines(original, proposed)
        .unified_diff()
        .context_radius(3)
        .header(
            &format!("a/{}", path.display()),
            &format!("b/{}", path.display()),
        )
        .to_string()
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
    let mut bytes_written = bytes.len();
    let mut additional_paths = Vec::new();
    for patch in &preview.additional_patches {
        let patch_path = Path::new(&patch.config_path);
        let _ = backup_file(
            patch_path,
            backups_dir,
            &format!("mcp-{}", preview.agent),
        )?;
        let patch_bytes = patch.proposed_content.as_bytes();
        atomic_write(patch_path, patch_bytes)?;
        bytes_written += patch_bytes.len();
        additional_paths.push(patch.config_path.clone());
    }
    Ok(ConfigApplyResult {
        agent: preview.agent.clone(),
        config_path: preview.config_path.clone(),
        backup_path,
        bytes_written,
        additional_paths,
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

/// Test an agent's currently configured MCP binary if configured (failing immediately when its
/// configured path is missing); otherwise fall back to `fallback_bin`.
pub fn test_agent_mcp_connection(
    paths: &HomePaths,
    agent: &str,
    fallback_bin: &str,
    timeout: Duration,
) -> Result<McpPingResult> {
    let spec = agent_spec(agent)?;
    if !spec.mcp_supported {
        return Err(MemoryError::Unsupported(format!(
            "MCP auto-configuration is not supported for {}",
            spec.display
        )));
    }
    let cfg_path = paths.mcp_config_path(spec.id)?;
    if cfg_path.exists() {
        let (configured, _scope, cmd_opt) = inspect_mcp_config(&cfg_path, spec.id);
        if configured {
            if let Some(cmd) = cmd_opt {
                let cleaned = cmd.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                if !is_configured_binary_valid(paths, cleaned) {
                    return Ok(McpPingResult {
                        ok: false,
                        server_name: None,
                        server_version: None,
                        latency_ms: 0,
                        error: Some(format!("configured binary missing: {cleaned}")),
                    });
                }
                return test_mcp_binary(cleaned, timeout);
            }
            return Ok(McpPingResult {
                ok: false,
                server_name: None,
                server_version: None,
                latency_ms: 0,
                error: Some("configured binary missing: <empty>".to_string()),
            });
        }
    }
    test_mcp_binary(fallback_bin, timeout)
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
    let results = remove_mcp_configs_inner(paths, backups_dir, agent)?;
    match results.into_iter().next() {
        Some((modified, backup)) => Ok((Some(modified), backup)),
        None => Ok((None, None)),
    }
}

pub(crate) fn remove_mcp_configs_inner(
    paths: &HomePaths,
    backups_dir: Option<&Path>,
    agent: &str,
) -> Result<Vec<(PathBuf, Option<PathBuf>)>> {
    let spec = agent_spec(agent)?;
    if !spec.mcp_supported {
        return Ok(Vec::new());
    }
    let agent = spec.id;
    let mut results = Vec::new();
    for cfg_path in paths.all_mcp_config_paths(agent)? {
        if !cfg_path.exists() {
            continue;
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
            "zcode" => remove_zcode_mcp_json(&original)?,
            "dsh" if is_yaml => remove_dsh_yaml_block(&original)?,
            _ => remove_json_server_key(&original, "mcpServers")?,
        };
        if !removed {
            continue;
        }
        let backup = match backups_dir {
            Some(dir) => backup_file(&cfg_path, dir, &format!("mcp-uninstall-{agent}"))?,
            None => None,
        };
        atomic_write(&cfg_path, updated.as_bytes())?;
        results.push((cfg_path, backup));
    }
    Ok(results)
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
            let installed = has_managed_hooks(&p)
                && (spec.id != "dsh" || paths.dsh_hooks_bridge_installed());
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
/// whitespace, quotes, or backslashes.
pub fn format_hook_command(binary_path: &str) -> String {
    format_hook_command_for(binary_path, "session-start")
}

/// Format a hook command string for a specific `mrecall hook <subcommand>`, quoting executable
/// paths that contain whitespace, quotes, or backslashes.
///
/// Windows paths use backslashes, and some agents (e.g. Claude Code on Windows) execute hook
/// command strings through a POSIX shell where an unquoted backslash is an escape character:
/// `C:\Users\...\mrecall.exe` collapses to `C:Users...mrecall.exe` and exits 127. Quoting keeps
/// the path intact for POSIX shells, `cmd.exe`, and PowerShell.
pub fn format_hook_command_for(binary_path: &str, hook_subcmd: &str) -> String {
    let trimmed = binary_path.trim();
    let bin = if trimmed.is_empty() {
        "mrecall"
    } else {
        trimmed
    };
    let already_quoted = bin.len() >= 2 && bin.starts_with('"') && bin.ends_with('"');
    let needs_quoting = bin.chars().any(char::is_whitespace)
        || bin.contains('"')
        || bin.contains('\\');
    if !already_quoted && needs_quoting {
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

/// Install or remove memory-recall hooks for supported agents (`claude`, `codex`, `antigravity`, `zcode`, `trae_cn`)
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
    let include_prompt_recall = if enabled {
        let cfg_path = paths.hook_config_path(agent)?;
        cfg_path.exists() && has_managed_hook_event(&cfg_path, "UserPromptSubmit")
    } else {
        false
    };
    set_hook_enabled_with_options(
        paths,
        backups_dir,
        agent,
        enabled,
        binary_path,
        include_prompt_recall,
    )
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
    if agent == "antigravity" {
        let session_start_cmd = format_hook_command_for_agent(binary_path, "session-start", agent);
        let mut entry = Map::new();
        entry.insert(
            "SessionStart".to_string(),
            json!([{
                "type": "command",
                "command": session_start_cmd,
                "timeout": 10
            }]),
        );
        if include_prompt_recall {
            let prompt_cmd =
                format_hook_command_for_agent(binary_path, "user-prompt-submit", agent);
            entry.insert(
                "PreInvocation".to_string(),
                json!([{
                    "type": "command",
                    "command": prompt_cmd,
                    "timeout": 10
                }]),
            );
        }
        root.insert(HOOK_MARKER.to_string(), Value::Object(entry));
    } else if agent == "zcode" {
        // ZCode reads hooks from `hooks.events.<Event>[].hooks[]` with `hooks.enabled: true`
        // (the Claude-style top-level `hooks.<Event>` shape it previously got is ignored).
        let hooks_obj = root
            .entry("hooks")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| MemoryError::Config("hooks field must be a JSON object".into()))?;
        let events_obj = hooks_obj
            .entry("events")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| MemoryError::Config("hooks.events must be a JSON object".into()))?;
        strip_managed_hooks_from_obj(events_obj);
        let session_start_cmd =
            format_hook_command_for_agent(binary_path, "session-start", agent);
        let session_arr = events_obj
            .entry("SessionStart")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(|| {
                MemoryError::Config("hooks.events.SessionStart must be an array".into())
            })?;
        session_arr.push(json!({
            "hooks": [{
                "type": "command",
                "command": session_start_cmd,
                "timeout": 15
            }]
        }));
        if include_prompt_recall {
            let prompt_cmd =
                format_hook_command_for_agent(binary_path, "user-prompt-submit", agent);
            let prompt_arr = events_obj
                .entry("UserPromptSubmit")
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| {
                    MemoryError::Config("hooks.events.UserPromptSubmit must be an array".into())
                })?;
            prompt_arr.push(json!({
                "hooks": [{
                    "type": "command",
                    "command": prompt_cmd,
                    "timeout": 15
                }]
            }));
        }
        hooks_obj.insert("enabled".to_string(), Value::Bool(true));
    } else {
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
            let session_start_cmd =
                format_hook_command_for_agent(binary_path, "session-start", agent);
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
                let prompt_cmd =
                    format_hook_command_for_agent(binary_path, "user-prompt-submit", agent);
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
    }

    let _ = backup_file(&cfg_path, backups_dir, &format!("hook-{agent}"))?;
    let updated = format!("{}\n", serde_json::to_string_pretty(&doc)?);
    atomic_write(&cfg_path, updated.as_bytes())?;

    if agent == "codex" {
        ensure_codex_hooks_feature_enabled(&paths.codex_home().join("config.toml"), backups_dir)?;
    }
    if agent == "dsh" {
        sync_dsh_hooks_bridge(paths, backups_dir, &cfg_path, true)?;
    }

    Ok(HookStatus {
        agent: agent.to_string(),
        display_name: display.to_string(),
        supported: true,
        config_path: cfg_path.to_string_lossy().into_owned(),
        installed: true,
        enabled: true,
    })
}

/// If `agent` supports hooks and already has managed hooks installed, rewrite them with
/// `binary_path` while preserving the existing `UserPromptSubmit` preference.
pub fn refresh_agent_hook_binary(
    paths: &HomePaths,
    backups_dir: &Path,
    agent: &str,
    binary_path: &str,
) -> Result<bool> {
    let spec = agent_spec(agent)?;
    if !spec.hook_supported {
        return Ok(false);
    }
    let cfg_path = paths.hook_config_path(spec.id)?;
    if !cfg_path.exists() || !has_managed_hooks(&cfg_path) {
        return Ok(false);
    }
    let prompt_recall_enabled = has_managed_hook_event(&cfg_path, "UserPromptSubmit");
    set_hook_enabled_with_options(
        paths,
        backups_dir,
        spec.id,
        true,
        binary_path,
        prompt_recall_enabled,
    )?;
    Ok(true)
}

fn codex_hooks_feature_enabled(codex_toml_path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(codex_toml_path) else {
        return false;
    };
    let mut in_features = false;
    for line in raw.lines() {
        let code = line.split('#').next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        if code.starts_with('[') && code.ends_with(']') {
            in_features = code == "[features]";
            continue;
        }
        if in_features {
            if let Some((key, val)) = code.split_once('=') {
                if key.trim() == "hooks" {
                    return val.trim() == "true";
                }
            }
        }
    }
    false
}

fn patch_codex_hooks_feature(original: &str) -> (String, bool) {
    let mut lines: Vec<String> = original.lines().map(str::to_string).collect();
    let mut features_header_idx: Option<usize> = None;
    let mut in_features = false;
    let mut hooks_line_idx: Option<usize> = None;

    for (idx, line) in lines.iter().enumerate() {
        let code = line.split('#').next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        if code.starts_with('[') && code.ends_with(']') {
            if code == "[features]" {
                features_header_idx = Some(idx);
                in_features = true;
            } else {
                in_features = false;
            }
            continue;
        }
        if in_features {
            if let Some((key, val)) = code.split_once('=') {
                if key.trim() == "hooks" {
                    if val.trim() == "true" {
                        return (original.to_string(), false);
                    }
                    hooks_line_idx = Some(idx);
                    break;
                }
            }
        }
    }

    if let Some(idx) = hooks_line_idx {
        lines[idx] = "hooks = true".to_string();
        return (format!("{}\n", lines.join("\n")), true);
    }
    if let Some(header_idx) = features_header_idx {
        lines.insert(header_idx + 1, "hooks = true".to_string());
        return (format!("{}\n", lines.join("\n")), true);
    }
    let trimmed = original.trim_end();
    if trimmed.is_empty() {
        ("[features]\nhooks = true\n".to_string(), true)
    } else {
        (format!("{trimmed}\n\n[features]\nhooks = true\n"), true)
    }
}

fn ensure_codex_hooks_feature_enabled(codex_toml_path: &Path, backups_dir: &Path) -> Result<()> {
    let original = if codex_toml_path.exists() {
        fs::read_to_string(codex_toml_path)?
    } else {
        String::new()
    };
    let (updated, changed) = patch_codex_hooks_feature(&original);
    if !changed {
        return Ok(());
    }
    let _ = backup_file(codex_toml_path, backups_dir, "codex-features")?;
    atomic_write(codex_toml_path, updated.as_bytes())?;
    Ok(())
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
    let bridge_modified = if agent == "dsh" {
        remove_dsh_hooks_bridge(paths, backups_dir)?
    } else {
        None
    };
    if !cfg_path.exists() {
        return Ok((bridge_modified, None));
    }
    let original = fs::read_to_string(&cfg_path)?;
    let clean = original.trim_start_matches('\u{feff}');
    let mut doc: Value = serde_json::from_str(clean)
        .map_err(|e| MemoryError::Config(format!("invalid json in {}: {e}", cfg_path.display())))?;
    let Some(root) = doc.as_object_mut() else {
        return Ok((bridge_modified, None));
    };
    let removed = if agent == "antigravity" {
        root.remove(HOOK_MARKER).is_some()
    } else if agent == "zcode" {
        let r = root
            .get_mut("hooks")
            .and_then(Value::as_object_mut)
            .and_then(|hooks_obj| hooks_obj.get_mut("events"))
            .and_then(Value::as_object_mut)
            .map(strip_managed_hooks_from_obj)
            .unwrap_or(false);
        if r {
            let events_empty = root
                .get("hooks")
                .and_then(Value::as_object)
                .and_then(|h| h.get("events"))
                .and_then(Value::as_object)
                .map(|e| e.is_empty())
                .unwrap_or(false);
            if events_empty {
                if let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) {
                    hooks_obj.remove("events");
                }
            }
        }
        r
    } else {
        let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
            return Ok((bridge_modified, None));
        };
        let r = strip_managed_hooks_from_obj(hooks_obj);
        if r && hooks_obj.is_empty() {
            root.remove("hooks");
        }
        r
    };
    if !removed {
        return Ok((bridge_modified, None));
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

struct HookFileInspection {
    has_any: bool,
    has_prompt_recall: bool,
    first_command: Option<String>,
}

/// Read and parse an agent's hook config JSON file at most once during `detect_agents`.
fn inspect_hook_file(cfg_path: &Path) -> HookFileInspection {
    let empty = HookFileInspection {
        has_any: false,
        has_prompt_recall: false,
        first_command: None,
    };
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return empty;
    };
    let Ok(doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return empty;
    };

    let mut has_any = false;
    let mut has_prompt_recall = false;
    let mut first_command: Option<String> = None;

    if let Some(agy_obj) = doc.get(HOOK_MARKER).and_then(Value::as_object) {
        for event_key in ["SessionStart", "PreInvocation", "Stop"] {
            if let Some(arr) = agy_obj.get(event_key).and_then(Value::as_array) {
                if !arr.is_empty() {
                    has_any = true;
                    if event_key == "PreInvocation" {
                        has_prompt_recall = true;
                    }
                    if first_command.is_none() {
                        first_command = arr
                            .iter()
                            .find_map(|h| h.get("command").and_then(Value::as_str))
                            .map(str::to_string);
                    }
                }
            }
        }
    }

    // ZCode nests its hook events under `hooks.events`; other agents keep them directly
    // under `hooks`.
    let hooks_events = doc.get("hooks").and_then(Value::as_object).and_then(|hooks_obj| {
        hooks_obj
            .get("events")
            .and_then(Value::as_object)
            .or(Some(hooks_obj))
    });
    if let Some(hooks_obj) = hooks_events {
        for &event_key in HOOK_EVENTS {
            let Some(arr) = hooks_obj.get(event_key).and_then(Value::as_array) else {
                continue;
            };
            for entry in arr {
                if !is_managed_hook_entry(entry) {
                    continue;
                }
                has_any = true;
                if event_key == "UserPromptSubmit" {
                    has_prompt_recall = true;
                }
                if first_command.is_none() {
                    if let Some(inner_hooks) = entry.get("hooks").and_then(Value::as_array) {
                        for h in inner_hooks {
                            let is_managed_inner = h.get("_managed_by").and_then(Value::as_str)
                                == Some(HOOK_MARKER)
                                || h.get("command")
                                    .and_then(Value::as_str)
                                    .map(|c| {
                                        c.contains(HOOK_MARKER)
                                            || c.contains("mrecall hook ")
                                            || c.contains("trae-capture")
                                    })
                                    .unwrap_or(false);
                            if is_managed_inner {
                                if let Some(cmd) = h.get("command").and_then(Value::as_str) {
                                    first_command = Some(cmd.to_string());
                                    break;
                                }
                            }
                        }
                    }
                    if first_command.is_none() {
                        if let Some(cmd) = entry.get("command").and_then(Value::as_str) {
                            first_command = Some(cmd.to_string());
                        }
                    }
                }
            }
        }
    }

    HookFileInspection {
        has_any,
        has_prompt_recall,
        first_command,
    }
}

pub(crate) fn has_managed_hooks(cfg_path: &Path) -> bool {
    inspect_hook_file(cfg_path).has_any
}

pub(crate) fn has_managed_hook_event(cfg_path: &Path, event_key: &str) -> bool {
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return false;
    };
    if let Some(agy_obj) = doc.get(HOOK_MARKER).and_then(Value::as_object) {
        let agy_key = if event_key == "UserPromptSubmit" {
            "PreInvocation"
        } else {
            event_key
        };
        if agy_obj
            .get(agy_key)
            .and_then(Value::as_array)
            .map(|arr| !arr.is_empty())
            .unwrap_or(false)
        {
            return true;
        }
    }
    doc.get("hooks")
        .and_then(Value::as_object)
        .and_then(|hooks_obj| {
            hooks_obj
                .get("events")
                .and_then(Value::as_object)
                .or(Some(hooks_obj))
        })
        .and_then(|hooks_obj| hooks_obj.get(event_key))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().any(is_managed_hook_entry))
        .unwrap_or(false)
}

fn extract_command_executable(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\\' && chars.peek() == Some(&'"') {
                out.push('"');
                chars.next();
            } else if ch == '"' {
                let tok = out.trim();
                return (!tok.is_empty()).then(|| tok.to_string());
            } else {
                out.push(ch);
            }
        }
        let tok = out.trim();
        return (!tok.is_empty()).then(|| tok.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        let tok = rest.split('\'').next().unwrap_or("").trim();
        return (!tok.is_empty()).then(|| tok.to_string());
    }
    trimmed
        .split_whitespace()
        .next()
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

/// POSIX shells treat an unquoted backslash as an escape character, so a Windows executable
/// path like `C:\Users\...\mrecall.exe` loses its separators (`C:Users...mrecall.exe`, exit 127).
/// Agents that launch hook commands through a shell fail silently; flag the command at health
/// check time so repair runs before the user notices missing memory injection.
fn hook_command_shell_unsafe(cmd: &str) -> bool {
    let trimmed = cmd.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('"') || trimmed.starts_with('\'') {
        return false;
    }
    trimmed
        .split_whitespace()
        .next()
        .is_some_and(|first| first.contains('\\'))
}

fn parse_toml_or_yaml_string(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Some(inner) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => match chars.next() {
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => return None,
                },
                '"' => return Some(out),
                other => out.push(other),
            }
        }
        return None;
    }
    if let Some(inner) = s.strip_prefix('\'') {
        return inner.split('\'').next().map(str::to_string);
    }
    let bare = s.split('#').next().unwrap_or("").trim();
    (!bare.is_empty()).then(|| bare.to_string())
}

pub(crate) fn has_mcp_config(cfg_path: &Path, agent: &str) -> bool {
    inspect_mcp_config(cfg_path, agent).0
}

fn inspect_mcp_config(cfg_path: &Path, agent: &str) -> (bool, Option<String>, Option<String>) {
    let Ok(raw) = fs::read_to_string(cfg_path) else {
        return (false, None, None);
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
            let mut command_bin: Option<String> = None;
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
                if in_section {
                    if trimmed.contains("--project") {
                        project_scoped = true;
                    }
                    if command_bin.is_none() {
                        if let Some((key, val)) = trimmed.split_once('=') {
                            if key.trim() == "command" {
                                command_bin = parse_toml_or_yaml_string(val)
                                    .filter(|s| !s.trim().is_empty());
                            }
                        }
                    }
                }
            }
            let scope = found.then(|| {
                if project_scoped {
                    "project_scoped".to_string()
                } else {
                    "full_archive".to_string()
                }
            });
            (found, scope, command_bin)
        }
        "opencode" => inspect_json_mcp_config(&raw, "mcp"),
        "dsh" if is_yaml => {
            let mut inside = false;
            let mut has_start = false;
            let mut has_end = false;
            let mut project_scoped = false;
            let mut command_bin: Option<String> = None;
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed == DSH_YAML_START {
                    inside = true;
                    has_start = true;
                    continue;
                }
                if trimmed == DSH_YAML_END {
                    if inside {
                        has_end = true;
                        inside = false;
                    }
                    continue;
                }
                if !inside {
                    continue;
                }
                if trimmed.contains("\"--project\"") || trimmed.contains("'--project'") {
                    project_scoped = true;
                }
                if command_bin.is_none() {
                    if let Some(rest) = trimmed.strip_prefix("command:") {
                        command_bin =
                            parse_toml_or_yaml_string(rest).filter(|s| !s.trim().is_empty());
                    }
                }
            }
            let found = has_start && has_end;
            if !found {
                if let Some(block) = dsh_find_matching_block(&raw, &dsh_block_is_legacy_mcp) {
                    let project_scoped = block.contains("--project");
                    let scope = Some(if project_scoped {
                        "project_scoped".to_string()
                    } else {
                        "full_archive".to_string()
                    });
                    let command_bin = block.lines().find_map(|line| {
                        line.trim()
                            .strip_prefix("command:")
                            .and_then(parse_toml_or_yaml_string)
                            .filter(|s| !s.trim().is_empty())
                    });
                    return (true, scope, command_bin);
                }
            }
            let scope = found.then(|| {
                if project_scoped {
                    "project_scoped".to_string()
                } else {
                    "full_archive".to_string()
                }
            });
            (found, scope, if found { command_bin } else { None })
        }
        "zcode" => inspect_zcode_mcp_config(&raw),
        _ => inspect_json_mcp_config(&raw, "mcpServers"),
    }
}

/// ZCode keeps MCP servers under `mcp.servers`; the legacy top-level `mcpServers` map is ignored.
fn inspect_zcode_mcp_config(raw: &str) -> (bool, Option<String>, Option<String>) {
    let Ok(doc) = serde_json::from_str::<Value>(raw) else {
        return (false, None, None);
    };
    let Some(entry) = doc
        .get("mcp")
        .and_then(Value::as_object)
        .and_then(|mcp| mcp.get("servers"))
        .and_then(Value::as_object)
        .and_then(|servers| servers.get(HOOK_MARKER))
    else {
        return (false, None, None);
    };
    let project_scoped = entry.to_string().contains("--project");
    let scope = if project_scoped {
        "project_scoped".to_string()
    } else {
        "full_archive".to_string()
    };
    let command_bin = match entry.get("command") {
        Some(Value::String(s)) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        Some(Value::Array(arr)) => arr
            .first()
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        _ => None,
    };
    (true, Some(scope), command_bin)
}

fn inspect_json_mcp_config(raw: &str, container_key: &str) -> (bool, Option<String>, Option<String>) {
    let Ok(doc) = serde_json::from_str::<Value>(raw) else {
        return (false, None, None);
    };
    let Some(entry) = doc
        .get(container_key)
        .and_then(Value::as_object)
        .and_then(|m| m.get(HOOK_MARKER))
    else {
        return (false, None, None);
    };
    let project_scoped = entry.to_string().contains("--project");
    let scope = if project_scoped {
        "project_scoped".to_string()
    } else {
        "full_archive".to_string()
    };
    let command_bin = match entry.get("command") {
        Some(Value::String(s)) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        Some(Value::Array(arr)) => arr
            .first()
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        _ => None,
    };
    (true, Some(scope), command_bin)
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

fn line_indent(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ').count()
}

fn is_dsh_marker_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed == DSH_YAML_START
        || trimmed == DSH_YAML_END
        || trimmed == DSH_HOOKS_YAML_START
        || trimmed == DSH_HOOKS_YAML_END
}

fn dsh_block_is_legacy_mcp(block: &str) -> bool {
    block.contains("@deepseek-ai/dsh-mcp-client")
        && (block.contains("serverName: memory-recall")
            || block.contains("serverName: \"memory-recall\"")
            || block.contains("serverName: 'memory-recall'"))
}

fn dsh_block_is_legacy_hooks(block: &str) -> bool {
    block.contains("@deepseek-ai/dsh-hooks-claude-code")
        && block.contains("memory-recall-hooks.json")
}

fn dsh_collect_blocks(original: &str) -> Vec<String> {
    let normalized = original.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if line_indent(lines[i]) != 0 || !lines[i].starts_with("- ") {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < lines.len() {
            if is_dsh_marker_line(lines[end]) {
                break;
            }
            if line_indent(lines[end]) == 0 && lines[end].starts_with("- ") {
                break;
            }
            end += 1;
        }
        let item = &lines[i..end];
        if item[0].trim_start().starts_with("- insert:") {
            let child_indent = item
                .iter()
                .skip(1)
                .filter_map(|line| {
                    let indent = line_indent(line);
                    (indent > 0 && line[indent..].starts_with("- ")).then_some(indent)
                })
                .min();
            if let Some(child_indent) = child_indent {
                let mut k = 0;
                while k < item.len()
                    && !(line_indent(item[k]) == child_indent
                        && item[k][child_indent..].starts_with("- "))
                {
                    k += 1;
                }
                while k < item.len() {
                    if line_indent(item[k]) == child_indent
                        && item[k][child_indent..].starts_with("- ")
                    {
                        let mut j = k + 1;
                        while j < item.len()
                            && !(line_indent(item[j]) == child_indent
                                && item[j][child_indent..].starts_with("- "))
                        {
                            j += 1;
                        }
                        blocks.push(item[k..j].join("\n"));
                        k = j;
                    } else {
                        k += 1;
                    }
                }
            }
        } else {
            blocks.push(item.join("\n"));
        }
        i = end;
    }
    blocks
}

fn dsh_find_matching_block(original: &str, predicate: &dyn Fn(&str) -> bool) -> Option<String> {
    dsh_collect_blocks(original)
        .into_iter()
        .find(|block| predicate(block))
}

fn remove_dsh_legacy_blocks(original: &str, predicate: &dyn Fn(&str) -> bool) -> String {
    let normalized = original.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if line_indent(lines[i]) != 0 || !lines[i].starts_with("- ") {
            out.push(lines[i].to_string());
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < lines.len() {
            if is_dsh_marker_line(lines[end]) {
                break;
            }
            if line_indent(lines[end]) == 0 && lines[end].starts_with("- ") {
                break;
            }
            end += 1;
        }
        let item = &lines[i..end];
        if item[0].trim_start().starts_with("- insert:") {
            let child_indent = item
                .iter()
                .skip(1)
                .filter_map(|line| {
                    let indent = line_indent(line);
                    (indent > 0 && line[indent..].starts_with("- ")).then_some(indent)
                })
                .min();
            if let Some(child_indent) = child_indent {
                let mut header = Vec::new();
                let mut k = 0;
                while k < item.len()
                    && !(line_indent(item[k]) == child_indent
                        && item[k][child_indent..].starts_with("- "))
                {
                    header.push(item[k]);
                    k += 1;
                }
                let mut kept: Vec<&str> = Vec::new();
                let mut any_child_kept = false;
                while k < item.len() {
                    if line_indent(item[k]) == child_indent
                        && item[k][child_indent..].starts_with("- ")
                    {
                        let mut j = k + 1;
                        while j < item.len()
                            && !(line_indent(item[j]) == child_indent
                                && item[j][child_indent..].starts_with("- "))
                        {
                            j += 1;
                        }
                        let block = item[k..j].join("\n");
                        if !predicate(&block) {
                            kept.extend_from_slice(&item[k..j]);
                            any_child_kept = true;
                        }
                        k = j;
                    } else {
                        kept.push(item[k]);
                        k += 1;
                    }
                }
                if any_child_kept {
                    out.extend(header.into_iter().map(str::to_string));
                    out.extend(kept.into_iter().map(str::to_string));
                }
            } else {
                out.extend(item.iter().map(|line| (*line).to_string()));
            }
        } else {
            let block = item.join("\n");
            if !predicate(&block) {
                out.extend(item.iter().map(|line| (*line).to_string()));
            }
        }
        i = end;
    }
    let mut result = out.join("\n");
    if original.ends_with('\n') || original.is_empty() {
        result.push('\n');
    }
    result
}

fn finalize_dsh_yaml(content: &str) -> String {
    let has_entry = content.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#') && trimmed != "[]"
    });
    if !has_entry {
        "[]\n".to_string()
    } else {
        format!("{}\n", content.trim_end())
    }
}

fn remove_dsh_marked_block(
    original: &str,
    start_marker: &str,
    end_marker: &str,
) -> Result<(String, bool)> {
    let mut kept = Vec::new();
    let mut inside = false;
    let mut removed = false;
    let normalized = original.replace("\r\n", "\n");
    for line in normalized.lines() {
        let trim = line.trim();
        if trim == start_marker {
            if inside {
                return Err(MemoryError::Config(format!(
                    "DSH YAML contains nested marker {start_marker}"
                )));
            }
            inside = true;
            removed = true;
            continue;
        }
        if trim == end_marker {
            if !inside {
                return Err(MemoryError::Config(format!(
                    "DSH YAML contains unmatched marker {end_marker}"
                )));
            }
            inside = false;
            removed = true;
            continue;
        }
        if inside {
            continue;
        }
        kept.push(line);
    }
    if inside {
        return Err(MemoryError::Config(format!(
            "DSH YAML is missing marker {end_marker}"
        )));
    }
    if !removed {
        return Ok((original.to_string(), false));
    }
    Ok((kept.join("\n"), true))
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
    let normalized = original.replace("\r\n", "\n");
    let (after_marker, marker_removed) =
        remove_dsh_marked_block(&normalized, DSH_YAML_START, DSH_YAML_END)?;
    let after_marker = if marker_removed {
        after_marker
    } else {
        normalized
    };
    let after_legacy = remove_dsh_legacy_blocks(&after_marker, &dsh_block_is_legacy_mcp);
    let legacy_removed = after_legacy != after_marker;
    if !marker_removed && !legacy_removed {
        return Ok((original.to_string(), false));
    }
    Ok((finalize_dsh_yaml(&after_legacy), true))
}

fn patch_dsh_hooks_yaml(original: &str, hooks_config_path: &Path) -> Result<String> {
    let (stripped, _) = remove_dsh_hooks_yaml_block(original)?;
    let cfg_json = serde_json::to_string(&hooks_config_path.to_string_lossy())
        .unwrap_or_else(|_| format!("\"{}\"", hooks_config_path.display()));
    let block = [
        DSH_HOOKS_YAML_START.to_string(),
        "- insert:".to_string(),
        format!("    - id: {DSH_HOOKS_BRIDGE_PLUGIN_ID}"),
        "      name: \"@deepseek-ai/dsh-hooks-claude-code\"".to_string(),
        "      config:".to_string(),
        format!("        configPath: {cfg_json}"),
        DSH_HOOKS_YAML_END.to_string(),
    ];
    let trimmed = stripped.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        Ok(format!("{}\n", block.join("\n")))
    } else {
        Ok(format!("{}\n\n{}\n", stripped.trim_end(), block.join("\n")))
    }
}

fn remove_dsh_hooks_yaml_block(original: &str) -> Result<(String, bool)> {
    let normalized = original.replace("\r\n", "\n");
    let (after_marker, marker_removed) = remove_dsh_marked_block(
        &normalized,
        DSH_HOOKS_YAML_START,
        DSH_HOOKS_YAML_END,
    )?;
    let after_marker = if marker_removed {
        after_marker
    } else {
        normalized
    };
    let after_legacy = remove_dsh_legacy_blocks(&after_marker, &dsh_block_is_legacy_hooks);
    let legacy_removed = after_legacy != after_marker;
    if !marker_removed && !legacy_removed {
        return Ok((original.to_string(), false));
    }
    Ok((finalize_dsh_yaml(&after_legacy), true))
}

fn dsh_yaml_has_hooks_bridge(raw: &str) -> bool {
    let has_markers = raw.contains(DSH_HOOKS_YAML_START) && raw.contains(DSH_HOOKS_YAML_END);
    has_markers || dsh_find_matching_block(raw, &dsh_block_is_legacy_hooks).is_some()
}

fn sync_dsh_hooks_bridge(
    paths: &HomePaths,
    backups_dir: &Path,
    hooks_config_path: &Path,
    enabled: bool,
) -> Result<()> {
    if !enabled {
        let _ = remove_dsh_hooks_bridge(paths, Some(backups_dir))?;
        return Ok(());
    }
    let tui_package = paths.dsh_home().join("profiles/tui/package.json");
    if !tui_package.exists() {
        atomic_write(&tui_package, DSH_TUI_PROFILE_PACKAGE.as_bytes())?;
    }
    for target in paths.dsh_mcp_target_paths() {
        let original = if target.exists() {
            fs::read_to_string(&target)?
        } else {
            String::new()
        };
        let proposed = patch_dsh_hooks_yaml(&original, hooks_config_path)?;
        if proposed == original {
            continue;
        }
        let _ = backup_file(&target, backups_dir, "dsh-hooks")?;
        atomic_write(&target, proposed.as_bytes())?;
    }
    Ok(())
}

fn remove_dsh_hooks_bridge(
    paths: &HomePaths,
    backups_dir: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let mut first_modified = None;
    for target in paths.dsh_existing_profile_patch_paths() {
        let original = fs::read_to_string(&target)?;
        let (updated, removed) = remove_dsh_hooks_yaml_block(&original)?;
        if !removed {
            continue;
        }
        if let Some(dir) = backups_dir {
            let _ = backup_file(&target, dir, "dsh-hooks")?;
        }
        atomic_write(&target, updated.as_bytes())?;
        if first_modified.is_none() {
            first_modified = Some(target);
        }
    }
    Ok(first_modified)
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

/// Patch ZCode's MCP config at `mcp.servers.memory-recall` and drop any legacy top-level
/// `mcpServers.memory-recall` entry that ZCode never reads.
fn patch_zcode_mcp_json(original: &str, binary_path: &str, args: &[String]) -> Result<String> {
    let mut doc: Value = if original.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(original)
            .map_err(|e| MemoryError::Config(format!("invalid JSON config: {e}")))?
    };
    let root = doc
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("config root must be a JSON object".into()))?;
    let legacy_empty = root
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .map(|legacy| {
            legacy.remove(HOOK_MARKER);
            legacy.is_empty()
        })
        .unwrap_or(false);
    if legacy_empty {
        root.remove("mcpServers");
    }
    let mcp = root
        .entry("mcp")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("mcp field must be a JSON object".into()))?;
    let servers = mcp
        .entry("servers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| MemoryError::Config("mcp.servers must be a JSON object".into()))?;
    servers.insert(
        HOOK_MARKER.to_string(),
        json!({
            "command": binary_path,
            "args": args,
        }),
    );
    Ok(format!("{}\n", serde_json::to_string_pretty(&doc)?))
}

/// Remove the `memory-recall` MCP entry from both `mcp.servers` and the legacy `mcpServers`.
fn remove_zcode_mcp_json(original: &str) -> Result<(String, bool)> {
    let mut doc: Value = serde_json::from_str(original)
        .map_err(|e| MemoryError::Config(format!("invalid JSON config: {e}")))?;
    let Some(root) = doc.as_object_mut() else {
        return Ok((original.to_string(), false));
    };
    let mut removed = false;
    if let Some(servers) = root
        .get_mut("mcp")
        .and_then(Value::as_object_mut)
        .and_then(|mcp| mcp.get_mut("servers"))
        .and_then(Value::as_object_mut)
    {
        removed |= servers.remove(HOOK_MARKER).is_some();
    }
    if let Some(legacy) = root.get_mut("mcpServers").and_then(Value::as_object_mut) {
        removed |= legacy.remove(HOOK_MARKER).is_some();
    }
    if !removed {
        return Ok((original.to_string(), false));
    }
    Ok((format!("{}\n", serde_json::to_string_pretty(&doc)?), true))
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

pub(crate) fn normalize_agent(agent: &str) -> Result<&'static str> {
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
