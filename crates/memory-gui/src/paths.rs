//! Bundle-aware resolution helpers for sibling `mrecall` executable and `SKILL.md`.

use std::path::{Path, PathBuf};

fn current_exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

pub fn mrecall_binary_name(is_windows: bool) -> &'static str {
    if is_windows {
        "mrecall.exe"
    } else {
        "mrecall"
    }
}

/// Resolve the sibling `mrecall` binary next to `exe_dir`, falling back to `"mrecall"` on `PATH`.
pub fn resolve_mrecall_from_exe_dir(exe_dir: Option<&Path>, is_windows: bool) -> String {
    if let Some(dir) = exe_dir {
        let candidate = dir.join(mrecall_binary_name(is_windows));
        if candidate.is_file() {
            return candidate.to_string_lossy().into_owned();
        }
    }
    "mrecall".to_string()
}

pub fn resolve_bundled_mrecall() -> String {
    resolve_mrecall_from_exe_dir(current_exe_dir().as_deref(), cfg!(windows))
}

/// Resolve the `mrecall` path written into agent MCP / Hook configs.
/// In live mode, promotes a bundled sibling binary to `<home>/bin/mrecall` (or `.exe`)
/// so moving or upgrading the desktop app never breaks existing agent configs.
pub fn resolve_connect_mrecall(home: &memory_core::MemoryHome, is_demo_mode: bool) -> String {
    let bundled = resolve_bundled_mrecall();
    if !is_demo_mode {
        let bundled_path = Path::new(&bundled);
        if bundled_path.is_file() {
            if let Ok(stable) = memory_core::ensure_stable_mrecall_link(home, bundled_path) {
                return stable.to_string_lossy().into_owned();
            }
        }
    }
    bundled
}

/// Ordered candidate locations for `skills/memory-recall/SKILL.md`:
/// 1. macOS `.app`: `<exe_dir>/../Resources/skills/memory-recall/SKILL.md`
/// 2. Windows install dir: `<exe_dir>/skills/memory-recall/SKILL.md`
/// 3. Repo cwd: `<cwd>/skills/memory-recall/SKILL.md`
/// 4. Dev target dir: `<exe_dir>/../../skills/memory-recall/SKILL.md`
pub fn skill_path_candidates(exe_dir: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::with_capacity(4);
    if let Some(dir) = exe_dir {
        out.push(dir.join("../Resources/skills/memory-recall/SKILL.md"));
        out.push(dir.join("skills/memory-recall/SKILL.md"));
    }
    out.push(match cwd {
        Some(dir) => dir.join("skills/memory-recall/SKILL.md"),
        None => PathBuf::from("skills/memory-recall/SKILL.md"),
    });
    if let Some(dir) = exe_dir {
        out.push(dir.join("../../skills/memory-recall/SKILL.md"));
    }
    out
}

pub fn resolve_skill_path_from(exe_dir: Option<&Path>, cwd: Option<&Path>) -> Option<PathBuf> {
    skill_path_candidates(exe_dir, cwd)
        .into_iter()
        .find(|p| p.is_file())
}

pub fn resolve_bundled_skill_path() -> Option<PathBuf> {
    resolve_skill_path_from(current_exe_dir().as_deref(), None)
}

/// Open a local directory in the operating system's default file manager.
pub fn open_dir_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(path);
        memory_core::configure_background_command(&mut cmd);
        cmd.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn write_file(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn resolves_sibling_mrecall_per_platform_with_path_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let mac_bin_dir = tmp.path().join("Memory Recall.app/Contents/MacOS");
        fs::create_dir_all(&mac_bin_dir).unwrap();
        assert_eq!(resolve_mrecall_from_exe_dir(Some(&mac_bin_dir), false), "mrecall");

        let mac_mrecall = mac_bin_dir.join("mrecall");
        write_file(&mac_mrecall, "");
        assert_eq!(
            resolve_mrecall_from_exe_dir(Some(&mac_bin_dir), false),
            mac_mrecall.to_string_lossy()
        );
        // Windows lookup ignores extensionless sibling
        assert_eq!(resolve_mrecall_from_exe_dir(Some(&mac_bin_dir), true), "mrecall");

        let win_bin_dir = tmp.path().join("Program Files/Memory Recall");
        let win_mrecall = win_bin_dir.join("mrecall.exe");
        write_file(&win_mrecall, "");
        assert_eq!(
            resolve_mrecall_from_exe_dir(Some(&win_bin_dir), true),
            win_mrecall.to_string_lossy()
        );
        assert_eq!(resolve_mrecall_from_exe_dir(None, false), "mrecall");
    }

    #[test]
    fn resolves_skill_path_in_bundle_precedence_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mac_exe_dir = root.join("Memory Recall.app/Contents/MacOS");
        let cwd = root.join("repo");
        fs::create_dir_all(&mac_exe_dir).unwrap();
        fs::create_dir_all(&cwd).unwrap();

        let mac_skill = mac_exe_dir.join("../Resources/skills/memory-recall/SKILL.md");
        let win_skill = mac_exe_dir.join("skills/memory-recall/SKILL.md");
        let cwd_skill = cwd.join("skills/memory-recall/SKILL.md");
        let dev_skill = mac_exe_dir.join("../../skills/memory-recall/SKILL.md");

        assert_eq!(resolve_skill_path_from(Some(&mac_exe_dir), Some(&cwd)), None);

        write_file(&dev_skill, "dev");
        assert_eq!(
            resolve_skill_path_from(Some(&mac_exe_dir), Some(&cwd)).as_deref(),
            Some(dev_skill.as_path())
        );

        write_file(&cwd_skill, "cwd");
        assert_eq!(
            resolve_skill_path_from(Some(&mac_exe_dir), Some(&cwd)).as_deref(),
            Some(cwd_skill.as_path())
        );

        write_file(&win_skill, "win");
        assert_eq!(
            resolve_skill_path_from(Some(&mac_exe_dir), Some(&cwd)).as_deref(),
            Some(win_skill.as_path())
        );

        write_file(&mac_skill, "mac");
        assert_eq!(
            resolve_skill_path_from(Some(&mac_exe_dir), Some(&cwd)).as_deref(),
            Some(mac_skill.as_path())
        );
    }

    #[test]
    fn resolve_connect_mrecall_handles_demo_mode_without_panic() {
        let tmp = tempfile::tempdir().unwrap();
        let home = memory_core::MemoryHome::from_path(tmp.path());
        let demo_path = resolve_connect_mrecall(&home, true);
        assert_eq!(demo_path, resolve_bundled_mrecall());
        assert!(!tmp.path().join("bin").exists());
    }
}
