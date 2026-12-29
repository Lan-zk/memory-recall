use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ai_provider::AiConfigItem;
use crate::error::{MemoryError, Result};

pub const MEMORY_RECALL_HOME_ENV: &str = "MEMORY_RECALL_HOME";
pub const MEMORY_RECALL_DEV_ENV: &str = "MEMORY_RECALL_DEV";
pub const DEV_HOME_OVERRIDE_FILE_NAME: &str = ".dev-home-override";
pub const DEFAULT_DEV_HOME_DIR_NAME: &str = ".memory-recall-dev";

/// Active development home redirect written to `<prod_home>/.dev-home-override`
/// so external Agent Skill / Hook / MCP processes route to an isolated dev DB while the
/// owning dev GUI process is alive.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevHomeOverride {
    pub home_dir: String,
    pub owner_pid: u32,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_bin: Option<String>,
}

/// Summary returned when cloning production SQLite + config into a dev home.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevCloneReport {
    pub source_home: PathBuf,
    pub target_home: PathBuf,
    pub db_cloned: bool,
    pub config_cloned: bool,
    pub auto_organize_disabled: bool,
}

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
    pub last_selected_project: Option<String>,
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
            last_selected_project: None,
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
    #[serde(default)]
    pub registered_sources: Vec<CustomSourceConfig>,
    #[serde(default)]
    pub ui: UiPreferences,
    #[serde(default)]
    pub pinned_projects: Vec<String>,
    #[serde(default)]
    pub hidden_projects: Vec<String>,
    #[serde(default)]
    pub custom_projects: Vec<CustomProjectConfig>,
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
            registered_sources: Vec::new(),
            ui: UiPreferences::default(),
            pinned_projects: Vec::new(),
            hidden_projects: Vec::new(),
            custom_projects: Vec::new(),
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

pub(crate) fn paths_equal_normalized(a: &Path, b: &Path) -> bool {
    let ca = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let cb = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    #[cfg(windows)]
    {
        ca.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(cb.to_string_lossy().trim_end_matches(['\\', '/']))
    }
    #[cfg(not(windows))]
    {
        ca == cb
    }
}

fn is_truthy_env(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true")
    )
}

/// Check whether `pid` is currently alive without extra crate dependencies.
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let Ok(raw_pid) = i32::try_from(pid) else {
            return false;
        };
        // SAFETY: signal 0 only checks process existence/permission without delivering a signal.
        let rc = unsafe { kill(raw_pid, 0) };
        if rc == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(1) // EPERM
    }
    #[cfg(windows)]
    {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const ERROR_ACCESS_DENIED: i32 = 5;
        const STILL_ACTIVE: u32 = 259;

        #[link(name = "kernel32")]
        extern "system" {
            fn OpenProcess(
                desired_access: u32,
                inherit_handle: i32,
                process_id: u32,
            ) -> *mut std::ffi::c_void;
            fn GetExitCodeProcess(handle: *mut std::ffi::c_void, exit_code: *mut u32) -> i32;
            fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
        }

        // SAFETY: Win32 handle is checked for null and always closed when non-null.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return std::io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code);
            let _ = CloseHandle(handle);
            ok != 0 && exit_code == STILL_ACTIVE
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

pub fn dev_home_override_path(prod_home: &MemoryHome) -> PathBuf {
    prod_home.root().join(DEV_HOME_OVERRIDE_FILE_NAME)
}

/// Read an active `.dev-home-override` inside `prod_home`, automatically removing stale,
/// corrupt, self-pointing, or dead-PID entries.
pub fn read_active_dev_home_override(prod_home: &MemoryHome) -> Option<DevHomeOverride> {
    read_active_dev_home_override_with(prod_home, is_process_alive)
}

/// Testable variant of [`read_active_dev_home_override`] with injectable PID liveness check.
pub fn read_active_dev_home_override_with<F>(
    prod_home: &MemoryHome,
    is_alive: F,
) -> Option<DevHomeOverride>
where
    F: FnOnce(u32) -> bool,
{
    let path = dev_home_override_path(prod_home);
    let raw = fs::read_to_string(&path).ok()?;
    let parsed = serde_json::from_str::<DevHomeOverride>(&raw).ok();
    let Some(record) = parsed else {
        let _ = fs::remove_file(&path);
        return None;
    };
    let trimmed = record.home_dir.trim();
    if trimmed.is_empty()
        || paths_equal_normalized(Path::new(trimmed), prod_home.root())
        || !is_alive(record.owner_pid)
    {
        let _ = fs::remove_file(&path);
        return None;
    }
    Some(record)
}

/// Atomically persist a `.dev-home-override` record under `prod_home`.
pub fn write_dev_home_override(
    prod_home: &MemoryHome,
    override_cfg: &DevHomeOverride,
) -> Result<PathBuf> {
    let trimmed = override_cfg.home_dir.trim();
    if trimmed.is_empty() {
        return Err(MemoryError::InvalidInput(
            "dev home override path cannot be empty".into(),
        ));
    }
    if paths_equal_normalized(Path::new(trimmed), prod_home.root()) {
        return Err(MemoryError::InvalidInput(
            "dev home override cannot point to the production home directory".into(),
        ));
    }
    prod_home.ensure_dirs()?;
    let path = dev_home_override_path(prod_home);
    let json = serde_json::to_string_pretty(override_cfg)?;
    atomic_write(&path, json.as_bytes())?;
    Ok(path)
}

/// Clear `.dev-home-override` under `prod_home`. When `only_if_owner_pid` is `Some(pid)`,
/// refuses to clobber a valid override owned by a different PID.
pub fn clear_dev_home_override(
    prod_home: &MemoryHome,
    only_if_owner_pid: Option<u32>,
) -> Result<bool> {
    let path = dev_home_override_path(prod_home);
    if !path.exists() {
        return Ok(false);
    }
    if let Some(expected_pid) = only_if_owner_pid {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(record) = serde_json::from_str::<DevHomeOverride>(&raw) {
                if record.owner_pid != expected_pid {
                    return Ok(false);
                }
            }
        }
    }
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

/// Safely clone production SQLite database (via SQLite online Backup API, safe while WAL is open)
/// and `config.json` into `dev`, optionally forcing `auto_organize.enabled = false`.
pub fn clone_home_for_dev(
    prod: &MemoryHome,
    dev: &MemoryHome,
    disable_auto_organize: bool,
) -> Result<DevCloneReport> {
    if paths_equal_normalized(prod.root(), dev.root()) {
        return Err(MemoryError::InvalidInput(
            "dev clone target cannot be the same directory as production home".into(),
        ));
    }
    dev.ensure_dirs()?;

    for stale in ["memory.db-wal", "memory.db-shm", ".live-signal"] {
        match fs::remove_file(dev.root().join(stale)) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }

    let mut db_cloned = false;
    let src_db = prod.db_path();
    if src_db.is_file() {
        let tmp_db = dev.root().join(".memory.db.clone.tmp");
        let _ = fs::remove_file(&tmp_db);
        let backup_res = (|| -> std::result::Result<(), rusqlite::Error> {
            let src_conn = rusqlite::Connection::open_with_flags(
                &src_db,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            let _ = src_conn.busy_timeout(std::time::Duration::from_millis(1000));
            let mut dst_conn = rusqlite::Connection::open(&tmp_db)?;
            let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)?;
            backup.run_to_completion(100, std::time::Duration::from_millis(10), None)?;
            Ok(())
        })();
        if let Err(err) = backup_res {
            let _ = fs::remove_file(&tmp_db);
            return Err(err.into());
        }
        let dst_db = dev.db_path();
        if let Err(first_err) = fs::rename(&tmp_db, &dst_db) {
            if dst_db.exists() {
                let _ = fs::remove_file(&dst_db);
                if let Err(err) = fs::rename(&tmp_db, &dst_db) {
                    let _ = fs::remove_file(&tmp_db);
                    return Err(err.into());
                }
            } else {
                let _ = fs::remove_file(&tmp_db);
                return Err(first_err.into());
            }
        }
        db_cloned = true;
    }

    let mut config_cloned = false;
    let mut auto_organize_disabled = false;
    let src_cfg = prod.config_path();
    if src_cfg.is_file() {
        if disable_auto_organize {
            match prod.load_config() {
                Ok(mut cfg) => {
                    cfg.auto_organize.mode = AutoOrganizeMode::Off;
                    dev.save_config(&cfg)?;
                    auto_organize_disabled = true;
                }
                Err(_) => {
                    let bytes = fs::read(&src_cfg)?;
                    atomic_write(&dev.config_path(), &bytes)?;
                }
            }
        } else {
            let bytes = fs::read(&src_cfg)?;
            atomic_write(&dev.config_path(), &bytes)?;
        }
        config_cloned = true;
    }

    Ok(DevCloneReport {
        source_home: prod.root().to_path_buf(),
        target_home: dev.root().to_path_buf(),
        db_cloned,
        config_cloned,
        auto_organize_disabled,
    })
}

impl MemoryHome {
    /// Default production memory home: `~/.memory-recall`.
    pub fn resolve_default_prod() -> Result<Self> {
        let home = resolve_user_home_dir()
            .ok_or_else(|| MemoryError::Config("cannot determine user home directory".into()))?;
        Ok(Self {
            root: home.join(".memory-recall"),
        })
    }

    /// Default isolated development memory home: `~/.memory-recall-dev`.
    pub fn resolve_default_dev() -> Result<Self> {
        let home = resolve_user_home_dir()
            .ok_or_else(|| MemoryError::Config("cannot determine user home directory".into()))?;
        Ok(Self {
            root: home.join(DEFAULT_DEV_HOME_DIR_NAME),
        })
    }

    /// Resolve `MEMORY_RECALL_HOME` if set and non-empty, otherwise `~/.memory-recall`,
    /// ignoring `MEMORY_RECALL_DEV` and `.dev-home-override` (used by formal GUI launches).
    pub fn resolve_direct() -> Result<Self> {
        if let Ok(val) = std::env::var(MEMORY_RECALL_HOME_ENV) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Ok(Self {
                    root: PathBuf::from(trimmed),
                });
            }
        }
        Self::resolve_default_prod()
    }

    /// Resolve active memory home:
    /// 1. Explicit non-empty `MEMORY_RECALL_HOME`
    /// 2. `MEMORY_RECALL_DEV=1` / `true` -> `<user_home>/.memory-recall-dev`
    /// 3. Active PID-guarded `<user_home>/.memory-recall/.dev-home-override`
    /// 4. Default `<user_home>/.memory-recall`
    pub fn resolve() -> Result<Self> {
        let env_home = std::env::var(MEMORY_RECALL_HOME_ENV).ok();
        let env_dev = std::env::var(MEMORY_RECALL_DEV_ENV).ok();
        let user_home = resolve_user_home_dir();
        Self::resolve_from(
            env_home.as_deref(),
            env_dev.as_deref(),
            user_home.as_deref(),
            is_process_alive,
        )
    }

    /// Testable core resolver for [`MemoryHome::resolve`].
    pub fn resolve_from<F>(
        env_home: Option<&str>,
        env_dev: Option<&str>,
        user_home: Option<&Path>,
        is_alive: F,
    ) -> Result<Self>
    where
        F: FnOnce(u32) -> bool,
    {
        if let Some(trimmed) = env_home.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(Self {
                root: PathBuf::from(trimmed),
            });
        }
        let home = user_home
            .ok_or_else(|| MemoryError::Config("cannot determine user home directory".into()))?;
        if is_truthy_env(env_dev) {
            return Ok(Self {
                root: home.join(DEFAULT_DEV_HOME_DIR_NAME),
            });
        }
        let prod = Self {
            root: home.join(".memory-recall"),
        };
        if let Some(active) = read_active_dev_home_override_with(&prod, is_alive) {
            return Ok(Self {
                root: PathBuf::from(active.home_dir.trim()),
            });
        }
        Ok(prod)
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

    #[test]
    fn legacy_config_json_with_removed_fields_deserializes_cleanly() {
        let raw = r#"{
            "privacy_paused": false,
            "watch_enabled": true,
            "auto_sync_interval_secs": 90,
            "excluded_projects": ["old-proj"],
            "hook_enabled_agents": ["claude"],
            "ui": {
                "theme": "dark",
                "language": "zh",
                "developer_insights_expanded": true,
                "redact_on_export": false
            }
        }"#;
        let cfg: AppConfig = serde_json::from_str(raw).expect("legacy config must deserialize");
        assert!(cfg.watch_enabled);
        assert_eq!(cfg.ui.theme, "dark");
        assert_eq!(cfg.ui.language, "zh");
    }
}
