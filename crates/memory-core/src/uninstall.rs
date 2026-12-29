use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::MemoryHome;
use crate::connect::{
    has_managed_hooks, has_mcp_config, remove_all_hooks_inner, remove_mcp_configs_inner,
    remove_skill_inner, stable_mrecall_binary_path, HomePaths, KNOWN_AGENTS,
};
use crate::error::{MemoryError, Result};

/// Per-agent `memory-recall` integration artifacts detected on disk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UninstallAgentItem {
    pub agent: String,
    pub display_name: String,
    pub mcp_config_path: Option<String>,
    pub skill_path: Option<String>,
    pub hook_config_path: Option<String>,
}

/// Read-only plan returned before mutating any config, CLI link, or archive directory.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UninstallPlan {
    pub agents: Vec<UninstallAgentItem>,
    pub cli_paths: Vec<String>,
    pub watch_active: bool,
    pub data_dir: String,
    pub data_size_bytes: u64,
}

/// Controls which artifacts [`execute_uninstall`] removes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UninstallOptions {
    pub remove_agent_integrations: bool,
    pub remove_cli_links: bool,
    pub disable_watch: bool,
    pub purge_data_dir: bool,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self {
            remove_agent_integrations: true,
            remove_cli_links: true,
            disable_watch: true,
            purge_data_dir: false,
        }
    }
}

/// Summary of mutations performed by [`execute_uninstall`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UninstallReport {
    pub agents_cleaned: Vec<String>,
    pub files_modified: Vec<String>,
    pub backups_created: Vec<String>,
    pub cli_links_removed: Vec<String>,
    pub watch_disabled: bool,
    pub data_purged: bool,
    pub warnings: Vec<String>,
}

/// Inspect installed `memory-recall` agent integrations, CLI symlinks/PATH entries, watcher state,
/// and database size without modifying anything.
pub fn inspect_uninstall_plan(home: &MemoryHome, paths: &HomePaths) -> Result<UninstallPlan> {
    let mut agents = Vec::new();
    for spec in KNOWN_AGENTS {
        let mcp_config_path = if spec.mcp_supported {
            paths
                .all_mcp_config_paths(spec.id)?
                .into_iter()
                .find(|p| p.exists() && has_mcp_config(p, spec.id))
                .map(|p| p.to_string_lossy().into_owned())
        } else {
            None
        };

        let skill_path = if spec.skill_supported {
            let skill_cfg = paths.skill_target_path(spec.id)?;
            if skill_cfg.exists() {
                Some(skill_cfg.to_string_lossy().into_owned())
            } else {
                None
            }
        } else {
            None
        };

        let hook_config_path = if spec.hook_supported {
            let hook_cfg = paths.hook_config_path(spec.id)?;
            let has_json_hooks = hook_cfg.exists() && has_managed_hooks(&hook_cfg);
            let has_dsh_bridge =
                spec.id == "dsh" && paths.dsh_any_hooks_bridge_installed();
            if has_json_hooks || has_dsh_bridge {
                Some(hook_cfg.to_string_lossy().into_owned())
            } else {
                None
            }
        } else {
            None
        };

        if mcp_config_path.is_some() || skill_path.is_some() || hook_config_path.is_some() {
            agents.push(UninstallAgentItem {
                agent: spec.id.to_string(),
                display_name: spec.display.to_string(),
                mcp_config_path,
                skill_path,
                hook_config_path,
            });
        }
    }

    let cli_paths = detect_cli_paths(home, paths);
    let watch_active = if home.config_path().exists() {
        home.load_config().map(|c| c.watch_enabled).unwrap_or(false)
    } else {
        false
    };
    let data_size_bytes = std::fs::metadata(home.db_path())
        .map(|m| m.len())
        .unwrap_or(0);

    Ok(UninstallPlan {
        agents,
        cli_paths,
        watch_active,
        data_dir: home.root().to_string_lossy().into_owned(),
        data_size_bytes,
    })
}

/// Execute clean uninstall according to `opts`.
///
/// - Never touches any agent's original session history.
/// - Surgically removes only `memory-recall` MCP, Skill, and Hook entries (backing up first
///   unless `opts.purge_data_dir == true`).
/// - Refuses to purge unsafe paths (`$HOME`, root `/`, drive roots, or shallow directories).
/// - Never deletes cargo `target/` binaries.
pub fn execute_uninstall(
    home: &MemoryHome,
    paths: &HomePaths,
    opts: &UninstallOptions,
) -> Result<UninstallReport> {
    if opts.purge_data_dir && !is_safe_purge_dir(home.root(), &paths.home_dir) {
        return Err(MemoryError::InvalidInput(format!(
            "refusing to purge unsafe data directory: {}",
            home.root().display()
        )));
    }

    let plan = inspect_uninstall_plan(home, paths)?;
    let backups_dir = (!opts.purge_data_dir).then(|| home.backups_dir());
    let mut report = UninstallReport::default();

    if opts.remove_agent_integrations {
        for item in &plan.agents {
            let mut cleaned_any = false;
            if item.mcp_config_path.is_some() {
                match remove_mcp_configs_inner(paths, backups_dir.as_deref(), &item.agent) {
                    Ok(results) => {
                        for (modified, backup) in results {
                            report
                                .files_modified
                                .push(modified.to_string_lossy().into_owned());
                            cleaned_any = true;
                            if let Some(b) = backup {
                                report.backups_created.push(b.to_string_lossy().into_owned());
                            }
                        }
                    }
                    Err(e) => report
                        .warnings
                        .push(format!("failed removing {} MCP config: {e}", item.agent)),
                }
            }

            if item.skill_path.is_some() {
                match remove_skill_inner(paths, backups_dir.as_deref(), &item.agent) {
                    Ok((removed, backup)) => {
                        if let Some(p) = removed {
                            report.files_modified.push(p.to_string_lossy().into_owned());
                            cleaned_any = true;
                        }
                        if let Some(b) = backup {
                            report.backups_created.push(b.to_string_lossy().into_owned());
                        }
                    }
                    Err(e) => report
                        .warnings
                        .push(format!("failed removing {} skill: {e}", item.agent)),
                }
            }

            if item.hook_config_path.is_some() {
                match remove_all_hooks_inner(paths, backups_dir.as_deref(), &item.agent) {
                    Ok((modified, backup)) => {
                        if let Some(p) = modified {
                            report.files_modified.push(p.to_string_lossy().into_owned());
                            cleaned_any = true;
                        }
                        if let Some(b) = backup {
                            report.backups_created.push(b.to_string_lossy().into_owned());
                        }
                    }
                    Err(e) => report
                        .warnings
                        .push(format!("failed removing {} hooks: {e}", item.agent)),
                }
            }

            if cleaned_any {
                report.agents_cleaned.push(item.agent.clone());
            }
        }
    }

    if opts.remove_cli_links {
        remove_cli_entries(home, &plan.cli_paths, &mut report);
    }

    if opts.disable_watch {
        if opts.purge_data_dir {
            if plan.watch_active {
                report.watch_disabled = true;
            }
        } else if home.config_path().exists() {
            match home.load_config() {
                Ok(mut cfg) if cfg.watch_enabled => {
                    cfg.watch_enabled = false;
                    match home.save_config(&cfg) {
                        Ok(()) => {
                            report.watch_disabled = true;
                            report
                                .files_modified
                                .push(home.config_path().to_string_lossy().into_owned());
                        }
                        Err(e) => report
                            .warnings
                            .push(format!("failed disabling watch_enabled: {e}")),
                    }
                }
                Ok(_) => {}
                Err(e) => report
                    .warnings
                    .push(format!("failed loading config to disable watch: {e}")),
            }
        }
    }

    if opts.purge_data_dir && home.root().exists() {
        std::fs::remove_dir_all(home.root())?;
        report.data_purged = true;
    }

    Ok(report)
}

fn is_cargo_target_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    lower.contains("/target/debug") || lower.contains("/target/release") || lower.ends_with("/target")
}

#[cfg(not(windows))]
fn is_real_user_home(paths: &HomePaths) -> bool {
    let Some(real_home) = crate::config::resolve_user_home_dir() else {
        return false;
    };
    let a = std::fs::canonicalize(&paths.home_dir).unwrap_or_else(|_| paths.home_dir.clone());
    let b = std::fs::canonicalize(&real_home).unwrap_or(real_home);
    a == b
}

fn detect_cli_paths(home: &MemoryHome, paths: &HomePaths) -> Vec<String> {
    let mut found = Vec::new();
    let stable_bin = stable_mrecall_binary_path(home);
    if std::fs::symlink_metadata(&stable_bin).is_ok() {
        found.push(stable_bin.to_string_lossy().into_owned());
    }
    #[cfg(windows)]
    {
        let _ = paths;
        for entry in detect_windows_cli_path_entries() {
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let mut candidates = vec![paths.home_dir.join(".local/bin/mrecall")];
        if is_real_user_home(paths) {
            candidates.push(PathBuf::from("/usr/local/bin/mrecall"));
            candidates.push(PathBuf::from("/opt/homebrew/bin/mrecall"));
        }
        for cand in candidates {
            if is_removable_unix_symlink(&cand) {
                let s = cand.to_string_lossy().into_owned();
                if !found.contains(&s) {
                    found.push(s);
                }
            }
        }
    }
    found
}

#[cfg(not(windows))]
fn is_removable_unix_symlink(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.file_type().is_symlink() {
        return false;
    }
    if let Ok(target) = std::fs::read_link(path) {
        if is_cargo_target_path(&target) {
            return false;
        }
    }
    true
}

#[cfg(windows)]
fn detect_windows_cli_path_entries() -> Vec<String> {
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        "[Environment]::GetEnvironmentVariable('Path','User')",
    ])
    .stdin(std::process::Stdio::null());
    crate::config::configure_background_command(&mut cmd);
    let output = cmd.output();
    let Ok(out) = output else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    raw.split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|entry| {
            let dir = Path::new(entry);
            !is_cargo_target_path(dir)
                && dir.join("mrecall.exe").exists()
                && !is_unsafe_path_entry(dir)
        })
        .map(str::to_string)
        .collect()
}

#[cfg(windows)]
fn is_unsafe_path_entry(dir: &Path) -> bool {
    let normal_count = dir
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    normal_count < 2
}

fn remove_cli_entries(home: &MemoryHome, cli_paths: &[String], report: &mut UninstallReport) {
    let stable_bin = stable_mrecall_binary_path(home);
    #[cfg(windows)]
    {
        for entry in cli_paths {
            let dir = Path::new(entry);
            if dir == stable_bin {
                if std::fs::symlink_metadata(dir).is_ok() {
                    match std::fs::remove_file(dir) {
                        Ok(()) => report.cli_links_removed.push(entry.clone()),
                        Err(e) => report
                            .warnings
                            .push(format!("failed removing stable CLI binary {entry}: {e}")),
                    }
                }
                continue;
            }
            if is_cargo_target_path(dir) || is_unsafe_path_entry(dir) {
                report
                    .warnings
                    .push(format!("skipped unsafe Windows PATH entry: {entry}"));
                continue;
            }
            let mut cmd = std::process::Command::new("powershell.exe");
            cmd.env("MRECALL_TARGET_DIR", entry)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    "$target = [Environment]::GetEnvironmentVariable('MRECALL_TARGET_DIR','Process').Trim().TrimEnd('\\'); $raw = [Environment]::GetEnvironmentVariable('Path','User'); if ($null -eq $raw) { exit 0 }; $parts = @($raw -split ';' | Where-Object { $t = $_.Trim(); $t -ne '' -and -not $t.TrimEnd('\\').Equals($target, [StringComparison]::OrdinalIgnoreCase) }); [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')",
                ])
                .stdin(std::process::Stdio::null());
            crate::config::configure_background_command(&mut cmd);
            let status = cmd.status();
            match status {
                Ok(st) if st.success() => report.cli_links_removed.push(entry.clone()),
                Ok(st) => report.warnings.push(format!(
                    "failed removing {entry} from Windows User PATH (exit {st})"
                )),
                Err(e) => report.warnings.push(format!(
                    "failed invoking powershell to clean {entry}: {e}"
                )),
            }
        }
    }
    #[cfg(not(windows))]
    {
        for entry in cli_paths {
            let p = Path::new(entry);
            let is_stable_home_bin = p == stable_bin;
            if !is_stable_home_bin && !is_removable_unix_symlink(p) {
                continue;
            }
            if std::fs::symlink_metadata(p).is_err() {
                continue;
            }
            match std::fs::remove_file(p) {
                Ok(()) => report.cli_links_removed.push(entry.clone()),
                Err(e) => report
                    .warnings
                    .push(format!("failed removing CLI symlink {entry}: {e}")),
            }
        }
    }
}

/// Strictly validate that `dir` is safe to delete recursively during `--purge-data`.
/// Refuses roots, drive roots, `$HOME` / `USERPROFILE` / `user_home` (or any ancestor of them),
/// paths containing `..`, and shallow paths with fewer than 3 normal path segments.
pub(crate) fn is_safe_purge_dir(dir: &Path, user_home: &Path) -> bool {
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        return false;
    }
    if dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let candidate = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let normal_count = candidate
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if normal_count < 3 {
        return false;
    }

    let mut protected_homes = vec![user_home.to_path_buf()];
    if let Some(h) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        protected_homes.push(PathBuf::from(h));
    }
    if let Some(h) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        protected_homes.push(PathBuf::from(h));
    }
    if let Some(h) = dirs::home_dir() {
        protected_homes.push(h);
    }

    for home in protected_homes {
        let canon_home = std::fs::canonicalize(&home).unwrap_or(home);
        if candidate == canon_home || canon_home.starts_with(&candidate) {
            return false;
        }
    }
    true
}
