use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ai_provider::AiConfigItem;
use crate::error::{MemoryError, Result};

pub const MEMORY_RECALL_HOME_ENV: &str = "MEMORY_RECALL_HOME";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomSourceConfig {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default = "default_source_format")]
    pub format: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomProjectConfig {
    pub name: String,
    pub path: String,
}

fn default_source_format() -> String {
    "jsonl".to_string()
}

fn default_true() -> bool {
    true
}

fn default_sync_interval() -> u64 {
    120
}

fn default_context_budget() -> usize {
    4000
}

fn default_theme_mode() -> String {
    "system".to_string()
}

fn default_language_mode() -> String {
    "system".to_string()
}

fn default_organize_agent_id() -> String {
    "claude".to_string()
}

fn default_organize_days() -> u32 {
    30
}

fn default_organize_max_sessions() -> usize {
    25
}

fn default_organize_token_cap() -> usize {
    24_000
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrganizePreferences {
    #[serde(default = "default_organize_agent_id")]
    pub agent_id: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default = "default_organize_days")]
    pub days: u32,
    #[serde(default = "default_organize_max_sessions")]
    pub max_sessions: usize,
    #[serde(default = "default_organize_token_cap")]
    pub token_cap: usize,
    #[serde(default)]
    pub write_mode: crate::organizer::OrganizeWriteMode,
    #[serde(default = "default_true")]
    pub generate_brief: bool,
    #[serde(default = "default_true")]
    pub extract_memories: bool,
    #[serde(default = "default_true")]
    pub check_obsolete: bool,
    #[serde(default = "default_true")]
    pub include_native_memories: bool,
}

impl Default for OrganizePreferences {
    fn default() -> Self {
        Self {
            agent_id: default_organize_agent_id(),
            model: None,
            effort: None,
            days: default_organize_days(),
            max_sessions: default_organize_max_sessions(),
            token_cap: default_organize_token_cap(),
            write_mode: crate::organizer::OrganizeWriteMode::default(),
            generate_brief: true,
            extract_memories: true,
            check_obsolete: true,
            include_native_memories: true,
        }
    }
}

/// Controls whether autonomous incremental organize runs silently, reminds only, or is disabled.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoOrganizeMode {
    Off,
    Remind,
    #[default]
    Auto,
}

/// Controls which projects are eligible for autonomous incremental organize runs.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoOrganizeScope {
    #[default]
    Curated,
    PinnedOnly,
}

fn default_auto_organize_effort() -> Option<String> {
    Some("medium".to_string())
}

fn default_min_new_events() -> usize {
    12
}

fn default_min_new_sessions() -> usize {
    2
}

fn default_min_new_native_memories() -> usize {
    2
}

fn default_idle_minutes() -> u64 {
    15
}

fn default_cooldown_hours() -> u64 {
    6
}

fn default_recent_active_days() -> u32 {
    7
}

fn default_max_runs_per_day() -> usize {
    6
}

fn default_max_daily_input_tokens() -> usize {
    80_000
}

fn default_per_run_token_cap() -> usize {
    20_000
}

/// Policy and budget configuration for autonomous incremental AI organize runs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutoOrganizeConfig {
    #[serde(default)]
    pub mode: AutoOrganizeMode,
    #[serde(default)]
    pub scope: AutoOrganizeScope,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "default_auto_organize_effort")]
    pub effort: Option<String>,
    #[serde(default = "default_min_new_events")]
    pub min_new_events: usize,
    #[serde(default = "default_min_new_sessions")]
    pub min_new_sessions: usize,
    #[serde(default = "default_min_new_native_memories")]
    pub min_new_native_memories: usize,
    #[serde(default = "default_idle_minutes")]
    pub idle_minutes: u64,
    #[serde(default = "default_cooldown_hours")]
    pub cooldown_hours: u64,
    #[serde(default = "default_recent_active_days")]
    pub recent_active_days: u32,
    #[serde(default = "default_max_runs_per_day")]
    pub max_runs_per_day: usize,
    #[serde(default = "default_max_daily_input_tokens")]
    pub max_daily_input_tokens: usize,
    #[serde(default = "default_per_run_token_cap")]
    pub per_run_token_cap: usize,
    #[serde(default)]
    pub paused_reason: Option<String>,
    /// Optional built-in AI profile id (`AppConfig.ai_configs[].id`) used for autonomous
    /// organize runs. `None` falls back to the app default profile.
    #[serde(default)]
    pub ai_config_id: Option<String>,
}

impl Default for AutoOrganizeConfig {
    fn default() -> Self {
        Self {
            mode: AutoOrganizeMode::default(),
            scope: AutoOrganizeScope::default(),
            agent_id: None,
            model: None,
            effort: default_auto_organize_effort(),
            min_new_events: default_min_new_events(),
            min_new_sessions: default_min_new_sessions(),
            min_new_native_memories: default_min_new_native_memories(),
            idle_minutes: default_idle_minutes(),
            cooldown_hours: default_cooldown_hours(),
            recent_active_days: default_recent_active_days(),
            max_runs_per_day: default_max_runs_per_day(),
            max_daily_input_tokens: default_max_daily_input_tokens(),
            per_run_token_cap: default_per_run_token_cap(),
            paused_reason: None,
            ai_config_id: None,
        }
    }
}

/// Selects which release mirror the in-app auto-updater queries first.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateSource {
    /// Try CNB mirror first (fast in mainland China), then fall back to GitHub.
    #[default]
    Auto,
    /// Only check CNB mirror releases.
    Cnb,
    /// Only check GitHub releases.
    Github,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiPreferences {
    #[serde(default = "default_theme_mode")]
    pub theme: String,
    #[serde(default = "default_language_mode")]
    pub language: String,
    #[serde(default = "default_context_budget")]
    pub context_token_budget: usize,
    #[serde(default)]
    pub developer_insights_expanded: bool,
    #[serde(default)]
    pub last_selected_project: Option<String>,
    #[serde(default = "default_true")]
    pub redact_on_export: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub update_source: UpdateSource,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: default_theme_mode(),
            language: default_language_mode(),
            context_token_budget: default_context_budget(),
            developer_insights_expanded: false,
            last_selected_project: None,
            redact_on_export: true,
            minimize_to_tray: true,
            auto_check_updates: true,
            skipped_update_version: None,
            update_source: UpdateSource::Auto,
        }
    }
}

/// Selects which organizer execution engine runs memory curation.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeEngine {
    /// Uses BuiltinApi if a ready default API profile is configured, else falls back to LocalCli.
    #[default]
    Auto,
    /// Always use the built-in pure-Rust HTTP LLM provider.
    BuiltinApi,
    /// Always use a local coding-agent CLI binary (claude / codex / opencode / dsh).
    LocalCli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub privacy_paused: bool,
    #[serde(default = "default_true")]
    pub watch_enabled: bool,
    #[serde(default = "default_sync_interval")]
    pub auto_sync_interval_secs: u64,
    #[serde(default)]
    pub registered_sources: Vec<CustomSourceConfig>,
    #[serde(default)]
    pub ui: UiPreferences,
    #[serde(default)]
    pub excluded_projects: Vec<String>,
    #[serde(default)]
    pub pinned_projects: Vec<String>,
    #[serde(default)]
    pub hidden_projects: Vec<String>,
    #[serde(default)]
    pub custom_projects: Vec<CustomProjectConfig>,
    #[serde(default)]
    pub hook_enabled_agents: Vec<String>,
    #[serde(default)]
    pub organize: OrganizePreferences,
    #[serde(default)]
    pub auto_organize: AutoOrganizeConfig,
    #[serde(default)]
    pub ai_configs: Vec<AiConfigItem>,
    #[serde(default)]
    pub organize_engine: OrganizeEngine,
    #[serde(default)]
    pub default_ai_config_id: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            privacy_paused: false,
            watch_enabled: true,
            auto_sync_interval_secs: default_sync_interval(),
            registered_sources: Vec::new(),
            ui: UiPreferences::default(),
            excluded_projects: Vec::new(),
            pinned_projects: Vec::new(),
            hidden_projects: Vec::new(),
            custom_projects: Vec::new(),
            hook_enabled_agents: Vec::new(),
            organize: OrganizePreferences::default(),
            auto_organize: AutoOrganizeConfig::default(),
            ai_configs: Vec::new(),
            organize_engine: OrganizeEngine::default(),
            default_ai_config_id: None,
        }
    }
}

impl AppConfig {
    /// Resolve the default built-in AI profile configured on `AppConfig`.
    ///
    /// Priority:
    /// 1. `default_ai_config_id` matching an entry in `ai_configs`
    /// 2. First entry with `is_default == true`
    /// 3. First entry in `ai_configs`
    pub fn default_ai_config(&self) -> Option<&AiConfigItem> {
        if let Some(id) = self
            .default_ai_config_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(found) = self.ai_configs.iter().find(|c| c.id == id) {
                return Some(found);
            }
        }
        if let Some(found) = self.ai_configs.iter().find(|c| c.is_default) {
            return Some(found);
        }
        self.ai_configs.first()
    }

    /// Resolve a built-in AI profile by explicit `config_id`, falling back to [`Self::default_ai_config`].
    pub fn resolve_ai_config(&self, config_id: Option<&str>) -> Option<&AiConfigItem> {
        if let Some(id) = config_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(found) = self.ai_configs.iter().find(|c| c.id == id) {
                return Some(found);
            }
        }
        self.default_ai_config()
    }

    /// Return the default built-in AI profile only when it is ready to execute HTTP requests
    /// (has endpoint, model, and API key if required by the provider).
    pub fn ready_default_ai_config(&self) -> Option<&AiConfigItem> {
        if let Some(id) = self
            .default_ai_config_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(found) = self
                .ai_configs
                .iter()
                .find(|c| c.id == id && c.config.is_ready())
            {
                return Some(found);
            }
        }
        if let Some(found) = self
            .ai_configs
            .iter()
            .find(|c| c.is_default && c.config.is_ready())
        {
            return Some(found);
        }
        self.ai_configs.iter().find(|c| c.config.is_ready())
    }
}

#[derive(Debug, Clone)]
pub struct MemoryHome {
    root: PathBuf,
}

/// Resolve the user home directory, honoring `USERPROFILE` on Windows.
///
/// `dirs::home_dir()` calls `SHGetKnownFolderPath(FOLDERID_Profile)` on Windows,
/// which ignores environment overrides used by isolated CLI tests and sandboxed runs.
pub(crate) fn resolve_user_home_dir() -> Option<PathBuf> {
    resolve_user_home_dir_from(
        cfg!(windows),
        std::env::var_os("USERPROFILE").map(PathBuf::from),
        dirs::home_dir(),
    )
}

fn resolve_user_home_dir_from(
    is_windows: bool,
    userprofile: Option<PathBuf>,
    os_home: Option<PathBuf>,
) -> Option<PathBuf> {
    if is_windows {
        if let Some(p) = userprofile.filter(|p| !p.as_os_str().is_empty()) {
            return Some(p);
        }
    }
    os_home
}

impl MemoryHome {
    /// Resolve `MEMORY_RECALL_HOME` if set and non-empty, otherwise `~/.memory-recall`.
    pub fn resolve() -> Result<Self> {
        if let Ok(val) = std::env::var(MEMORY_RECALL_HOME_ENV) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Ok(Self {
                    root: PathBuf::from(trimmed),
                });
            }
        }
        let home = resolve_user_home_dir()
            .ok_or_else(|| MemoryError::Config("cannot determine user home directory".into()))?;
        Ok(Self {
            root: home.join(".memory-recall"),
        })
    }

    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self { root: path.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db_path(&self) -> PathBuf {
        self.root.join("memory.db")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn config_path(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.root.join("exports")
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        fs::create_dir_all(self.backups_dir())?;
        fs::create_dir_all(self.exports_dir())?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<AppConfig> {
        let path = self.config_path();
        if !path.exists() {
            return Ok(AppConfig::default());
        }
        let text = fs::read_to_string(&path)?;
        let cfg: AppConfig = serde_json::from_str(&text)
            .map_err(|e| MemoryError::Config(format!("failed parsing {}: {e}", path.display())))?;
        Ok(cfg)
    }

    pub fn save_config(&self, cfg: &AppConfig) -> Result<()> {
        self.ensure_dirs()?;
        let json = serde_json::to_string_pretty(cfg)?;
        atomic_write(&self.config_path(), json.as_bytes())
    }
}

/// Hide console windows on Windows when spawning background helper subprocesses.
pub fn configure_background_command(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Write bytes atomically via sibling temp file + rename.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn build_backup_path(src: &Path, backups_dir: &Path, label: &str) -> PathBuf {
    let ts = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
    let base = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("backup");
    let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let safe_label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    backups_dir.join(format!("{ts}-{safe_label}-{short_id}-{base}"))
}

fn sibling_sqlite_sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Create a timestamped backup copy of `src` inside `backups_dir`. Returns `None` if `src` does not exist.
pub fn backup_file(src: &Path, backups_dir: &Path, label: &str) -> Result<Option<PathBuf>> {
    if !src.exists() {
        return Ok(None);
    }
    fs::create_dir_all(backups_dir)?;
    let dst = build_backup_path(src, backups_dir, label);
    fs::copy(src, &dst)?;
    Ok(Some(dst))
}

fn has_sqlite_magic_header(path: &Path) -> bool {
    use std::io::Read;
    const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    file.read_exact(&mut header).is_ok() && &header == SQLITE_MAGIC
}

/// Create a consistent timestamped backup of a SQLite database file inside `backups_dir`.
///
/// Opens `src` read-only and snapshots it with SQLite's online Backup API so uncheckpointed
/// WAL state is preserved consistently without mutating the source. If `src` is not a valid
/// SQLite database, falls back to copying the main file plus any sibling `-wal` and `-shm`
/// files. Returns `Ok(None)` if `src` does not exist.
pub fn backup_sqlite_file(src: &Path, backups_dir: &Path, label: &str) -> Result<Option<PathBuf>> {
    if !src.exists() {
        return Ok(None);
    }
    fs::create_dir_all(backups_dir)?;
    let dst = build_backup_path(src, backups_dir, label);

    let sqlite_backup_ok = if has_sqlite_magic_header(src) {
        (|| -> std::result::Result<(), rusqlite::Error> {
            let src_conn = rusqlite::Connection::open_with_flags(
                src,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            let _ = src_conn.busy_timeout(std::time::Duration::from_millis(500));
            let mut dst_conn = rusqlite::Connection::open(&dst)?;
            let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)?;
            backup.run_to_completion(100, std::time::Duration::from_millis(10), None)?;
            Ok(())
        })()
        .is_ok()
    } else {
        false
    };

    if !sqlite_backup_ok {
        let _ = fs::remove_file(&dst);
        fs::copy(src, &dst)?;
        for suffix in ["-wal", "-shm"] {
            let sidecar_src = sibling_sqlite_sidecar(src, suffix);
            if sidecar_src.exists() {
                let sidecar_dst = sibling_sqlite_sidecar(&dst, suffix);
                fs::copy(&sidecar_src, &sidecar_dst)?;
            }
        }
    }

    Ok(Some(dst))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_user_home_dir_honors_non_empty_userprofile_on_windows() {
        let os_home = Some(PathBuf::from("/real/home"));
        assert_eq!(
            resolve_user_home_dir_from(true, Some(PathBuf::from("/fake/profile")), os_home.clone()),
            Some(PathBuf::from("/fake/profile"))
        );
        assert_eq!(
            resolve_user_home_dir_from(true, Some(PathBuf::from("")), os_home.clone()),
            os_home
        );
        assert_eq!(
            resolve_user_home_dir_from(false, Some(PathBuf::from("/fake/profile")), os_home.clone()),
            os_home
        );
    }
}
