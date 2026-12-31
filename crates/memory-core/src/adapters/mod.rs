use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::Value;

use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, NewEvent, SourceKind, WatermarkRecord};
use crate::text::{canonical_project_from_path, fnv1a_64, now_iso_and_epoch, truncate_chars};

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod dsh;
pub mod gemini_cli;
pub mod generic;
pub mod grok_bot;
pub mod hermes;
pub mod opencode;
pub mod pi_omp;
pub mod qwen_work;
pub mod trae_cn;
pub mod workbuddy;
pub mod zcode;

/// Injectable filesystem roots for reading each agent's native memory/instruction files.
#[derive(Debug, Clone)]
pub struct NativeMemoryRoots {
    pub claude_projects_dir: PathBuf,
    pub claude_global_md: PathBuf,
    pub zcode_memories_dir: PathBuf,
    pub codex_dir: PathBuf,
    pub antigravity_gemini_md: PathBuf,
    pub antigravity_knowledge_dirs: Vec<PathBuf>,
    pub dsh_agents_md: PathBuf,
    pub opencode_agents_md: PathBuf,
    pub cursor_rules_dir: PathBuf,
}

impl NativeMemoryRoots {
    pub fn default_local() -> Self {
        let home = crate::config::resolve_user_home_dir().unwrap_or_else(|| PathBuf::from("."));
        Self::from_home(&home)
    }

    pub fn from_home(home: &Path) -> Self {
        Self {
            claude_projects_dir: home.join(".claude/projects"),
            claude_global_md: home.join(".claude/CLAUDE.md"),
            zcode_memories_dir: home.join(".zcode/cli/memories"),
            codex_dir: home.join(".codex"),
            antigravity_gemini_md: home.join(".gemini/GEMINI.md"),
            antigravity_knowledge_dirs: vec![
                home.join(".gemini/antigravity/knowledge"),
                home.join(".gemini/antigravity-cli/knowledge"),
            ],
            dsh_agents_md: home.join(".dsh/AGENTS.md"),
            opencode_agents_md: home.join(".config/opencode/AGENTS.md"),
            cursor_rules_dir: home.join(".cursor/rules"),
        }
    }

    /// Build strictly isolated native memory roots under `root` for tests.
    pub fn under_root(root: impl AsRef<Path>) -> Self {
        let r = root.as_ref();
        Self {
            claude_projects_dir: r.join("claude/projects"),
            claude_global_md: r.join("claude/CLAUDE.md"),
            zcode_memories_dir: r.join("zcode/cli/memories"),
            codex_dir: r.join("codex"),
            antigravity_gemini_md: r.join("gemini/GEMINI.md"),
            antigravity_knowledge_dirs: vec![
                r.join("gemini/antigravity/knowledge"),
                r.join("gemini/antigravity-cli/knowledge"),
            ],
            dsh_agents_md: r.join("dsh/AGENTS.md"),
            opencode_agents_md: r.join("opencode/AGENTS.md"),
            cursor_rules_dir: r.join("cursor/rules"),
        }
    }
}

/// Injectable filesystem roots for all built-in session adapters.
/// Production uses `AdapterRoots::default_local()`; tests inject a temp directory.
#[derive(Debug, Clone)]
pub struct AdapterRoots {
    pub claude_projects_dir: PathBuf,
    pub codex_sessions_dir: PathBuf,
    pub codex_archived_sessions_dir: PathBuf,
    pub dsh_sessions_dir: PathBuf,
    pub opencode_db_path: PathBuf,
    pub opencode_storage_dir: PathBuf,
    pub antigravity_sessions_dir: PathBuf,
    pub antigravity_extra_dirs: Vec<PathBuf>,
    pub zcode_db_path: PathBuf,
    pub zcode_sessions_dir: PathBuf,
    pub cursor_workspace_storage_dir: PathBuf,
    pub gemini_cli_dir: PathBuf,
    pub workbuddy_projects_dir: PathBuf,
    pub hermes_db_path: PathBuf,
    pub pi_sessions_dir: PathBuf,
    pub omp_sessions_dir: PathBuf,
    pub qwen_work_dirs: Vec<PathBuf>,
    pub trae_cn_capture_dirs: Vec<PathBuf>,
    pub grok_bot_exports_dir: PathBuf,
    pub native_memories: NativeMemoryRoots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostOs {
    Macos,
    Windows,
    Other,
}

impl HostOs {
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Other
        }
    }
}

pub(crate) fn resolve_antigravity_sessions_dir(
    home: &Path,
    data_dir: Option<&Path>,
    os: HostOs,
) -> PathBuf {
    match os {
        HostOs::Macos => home.join("Library/Application Support/orca/agy-sessions"),
        HostOs::Windows => data_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("orca/agy-sessions"),
        HostOs::Other => home.join(".local/share/orca/agy-sessions"),
    }
}

pub(crate) fn resolve_opencode_db_path(
    home: &Path,
    data_local_dir: Option<&Path>,
    os: HostOs,
) -> PathBuf {
    if os == HostOs::Windows {
        if let Some(local_dir) = data_local_dir {
            let candidate = local_dir.join("opencode/opencode.db");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    home.join(".local/share/opencode/opencode.db")
}

pub(crate) fn default_antigravity_sessions_dir(home: &Path) -> PathBuf {
    resolve_antigravity_sessions_dir(home, dirs::data_dir().as_deref(), HostOs::current())
}

pub(crate) fn default_opencode_db_path(home: &Path) -> PathBuf {
    resolve_opencode_db_path(home, dirs::data_local_dir().as_deref(), HostOs::current())
}

pub(crate) fn resolve_codex_home(home: &Path) -> PathBuf {
    if let Some(custom) = std::env::var_os("CODEX_HOME") {
        let trimmed = custom.to_string_lossy().trim().to_string();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    home.join(".codex")
}

pub(crate) fn default_cursor_workspace_storage_dir(home: &Path) -> PathBuf {
    let config_dir = dirs::config_dir().unwrap_or_else(|| match HostOs::current() {
        HostOs::Macos => home.join("Library/Application Support"),
        HostOs::Windows => home.join("AppData/Roaming"),
        HostOs::Other => home.join(".config"),
    });
    config_dir.join("Cursor/User/workspaceStorage")
}

impl AdapterRoots {
    pub fn default_local() -> Self {
        let home = crate::config::resolve_user_home_dir().unwrap_or_else(|| PathBuf::from("."));
        let codex_home = resolve_codex_home(&home);
        let antigravity_sessions_dir = default_antigravity_sessions_dir(&home);
        let mut antigravity_extra_dirs = vec![
            home.join(".gemini/antigravity/brain"),
            home.join(".gemini/antigravity-cli/brain"),
            home.join(".gemini/antigravity-ide/brain"),
        ];
        let mut push_agy_extra = |cand: PathBuf| {
            if cand != antigravity_sessions_dir && !antigravity_extra_dirs.contains(&cand) {
                antigravity_extra_dirs.push(cand);
            }
        };
        if cfg!(target_os = "windows") {
            if let Some(local_dir) = dirs::data_local_dir() {
                push_agy_extra(local_dir.join("orca/agy-sessions"));
            }
        }
        if let Some(orca_data) = std::env::var_os("ORCA_USER_DATA_PATH") {
            let s = orca_data.to_string_lossy();
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                push_agy_extra(PathBuf::from(trimmed).join("agy-sessions"));
            }
        }
        if let Some(agy_app_dir) = std::env::var_os("ANTIGRAVITY_APP_DATA_DIR") {
            let s = agy_app_dir.to_string_lossy();
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                push_agy_extra(PathBuf::from(trimmed).join("brain"));
            }
        }
        Self {
            claude_projects_dir: home.join(".claude/projects"),
            codex_sessions_dir: codex_home.join("sessions"),
            codex_archived_sessions_dir: codex_home.join("archived_sessions"),
            dsh_sessions_dir: home.join(".dsh/sessions"),
            opencode_db_path: default_opencode_db_path(&home),
            opencode_storage_dir: home.join(".local/share/opencode/storage"),
            antigravity_sessions_dir,
            antigravity_extra_dirs,
            zcode_db_path: home.join(".zcode/cli/db/db.sqlite"),
            zcode_sessions_dir: home.join(".zcode/sessions"),
            cursor_workspace_storage_dir: default_cursor_workspace_storage_dir(&home),
            gemini_cli_dir: home.join(".gemini/tmp"),
            workbuddy_projects_dir: home.join(".workbuddy/projects"),
            hermes_db_path: hermes::resolve_hermes_db_path(&home),
            pi_sessions_dir: pi_omp::resolve_pi_sessions_dir(&home),
            omp_sessions_dir: home.join(".omp/agent/sessions"),
            qwen_work_dirs: vec![home.join(".qwenworkcn"), home.join(".qwen")],
            trae_cn_capture_dirs: vec![
                home.join(".trae-cn/memory-recall"),
                home.join(".trae-cn/memodock"),
            ],
            grok_bot_exports_dir: home.join(".grokbot/exports"),
            native_memories: NativeMemoryRoots::from_home(&home),
        }
    }

    /// Build isolated roots under `root` for unit/integration tests.
    pub fn under_root(root: impl AsRef<Path>) -> Self {
        let r = root.as_ref();
        Self {
            claude_projects_dir: r.join("claude/projects"),
            codex_sessions_dir: r.join("codex/sessions"),
            codex_archived_sessions_dir: r.join("codex/archived_sessions"),
            dsh_sessions_dir: r.join("dsh/sessions"),
            opencode_db_path: r.join("opencode/opencode.db"),
            opencode_storage_dir: r.join("opencode/storage"),
            antigravity_sessions_dir: r.join("orca/agy-sessions"),
            antigravity_extra_dirs: vec![r.join("gemini/antigravity/brain")],
            zcode_db_path: r.join("zcode/cli/db/db.sqlite"),
            zcode_sessions_dir: r.join("zcode/sessions"),
            cursor_workspace_storage_dir: r.join("cursor/User/workspaceStorage"),
            gemini_cli_dir: r.join("gemini/tmp"),
            workbuddy_projects_dir: r.join("workbuddy/projects"),
            hermes_db_path: r.join("hermes/state.db"),
            pi_sessions_dir: r.join("pi/agent/sessions"),
            omp_sessions_dir: r.join("omp/agent/sessions"),
            qwen_work_dirs: vec![r.join("qwenworkcn")],
            trae_cn_capture_dirs: vec![r.join("trae-cn/memory-recall")],
            grok_bot_exports_dir: r.join("grokbot/exports"),
            native_memories: NativeMemoryRoots::under_root(r),
        }
    }

    pub fn watch_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![
            self.claude_projects_dir.clone(),
            self.codex_sessions_dir.clone(),
            self.codex_archived_sessions_dir.clone(),
            self.dsh_sessions_dir.clone(),
            self.opencode_storage_dir.clone(),
            self.antigravity_sessions_dir.clone(),
            self.zcode_sessions_dir.clone(),
            self.cursor_workspace_storage_dir.clone(),
            self.gemini_cli_dir.clone(),
            self.workbuddy_projects_dir.clone(),
            self.pi_sessions_dir.clone(),
            self.omp_sessions_dir.clone(),
            self.grok_bot_exports_dir.clone(),
            self.native_memories.zcode_memories_dir.clone(),
            self.native_memories.codex_dir.join("memories"),
            self.native_memories.cursor_rules_dir.clone(),
        ];
        if let Some(user_dir) = self.cursor_workspace_storage_dir.parent() {
            dirs.push(user_dir.join("globalStorage"));
        }
        dirs.extend(self.antigravity_extra_dirs.iter().cloned());
        dirs.extend(self.qwen_work_dirs.iter().cloned());
        dirs.extend(self.trae_cn_capture_dirs.iter().cloned());
        if let Some(parent) = self.opencode_db_path.parent() {
            dirs.push(parent.to_path_buf());
        }
        if let Some(parent) = self.zcode_db_path.parent() {
            dirs.push(parent.to_path_buf());
        }
        if let Some(parent) = self.hermes_db_path.parent() {
            dirs.push(parent.to_path_buf());
        }
        for dir in &self.native_memories.antigravity_knowledge_dirs {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        dirs
    }

    /// Map changed filesystem paths to the deduplicated built-in sources they belong to,
    /// preserving `SourceKind::all_builtin()` order.
    pub fn sources_for_paths(&self, paths: &[PathBuf]) -> Vec<SourceKind> {
        if paths.is_empty() {
            return Vec::new();
        }
        let mut matched = Vec::new();
        for &kind in SourceKind::all_builtin() {
            if self.paths_match_source(kind, paths) {
                matched.push(kind);
            }
        }
        matched
    }

    /// Return true when any changed path falls within configured native memory files or dirs.
    /// Carefully ignores regular Claude `.jsonl` and Codex `sessions/` transcripts.
    pub fn touches_native_memories(&self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let nm = &self.native_memories;
        let codex_memories = nm.codex_dir.join("memories");
        let codex_memories_v2 = nm.codex_dir.join("memories_v2");
        let codex_agents_md = nm.codex_dir.join("AGENTS.md");
        let single_roots = [
            nm.claude_global_md.as_path(),
            nm.zcode_memories_dir.as_path(),
            codex_memories.as_path(),
            codex_memories_v2.as_path(),
            codex_agents_md.as_path(),
            nm.antigravity_gemini_md.as_path(),
            nm.dsh_agents_md.as_path(),
            nm.opencode_agents_md.as_path(),
            nm.cursor_rules_dir.as_path(),
        ];
        paths.iter().any(|path| {
            if single_roots
                .iter()
                .any(|root| path_starts_with_normalized(path, root))
                || nm
                    .antigravity_knowledge_dirs
                    .iter()
                    .any(|root| path_starts_with_normalized(path, root))
            {
                return true;
            }
            if path_starts_with_normalized(path, &nm.claude_projects_dir) {
                let is_md = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("md"));
                let in_memory_dir = path
                    .components()
                    .any(|c| c.as_os_str().eq_ignore_ascii_case("memory"));
                return is_md || in_memory_dir;
            }
            false
        })
    }

    fn paths_match_source(&self, kind: SourceKind, paths: &[PathBuf]) -> bool {
        let any_matches = |root: &Path| {
            paths
                .iter()
                .any(|path| path_starts_with_normalized(path, root))
        };
        let parent_matches = |file_path: &Path| {
            file_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .is_some_and(any_matches)
        };
        match kind {
            SourceKind::Claude => any_matches(&self.claude_projects_dir),
            SourceKind::Codex => {
                any_matches(&self.codex_sessions_dir)
                    || any_matches(&self.codex_archived_sessions_dir)
            }
            SourceKind::Dsh => any_matches(&self.dsh_sessions_dir),
            SourceKind::Opencode => {
                any_matches(&self.opencode_storage_dir) || parent_matches(&self.opencode_db_path)
            }
            SourceKind::Antigravity => {
                any_matches(&self.antigravity_sessions_dir)
                    || self.antigravity_extra_dirs.iter().any(|d| any_matches(d))
            }
            SourceKind::Zcode => {
                any_matches(&self.zcode_sessions_dir) || parent_matches(&self.zcode_db_path)
            }
            SourceKind::Cursor => {
                any_matches(&self.cursor_workspace_storage_dir)
                    || self
                        .cursor_workspace_storage_dir
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .map(|user_dir| user_dir.join("globalStorage"))
                        .is_some_and(|dir| any_matches(&dir))
            }
            SourceKind::GeminiCli => any_matches(&self.gemini_cli_dir),
            SourceKind::Workbuddy => any_matches(&self.workbuddy_projects_dir),
            SourceKind::Hermes => parent_matches(&self.hermes_db_path),
            SourceKind::Pi => any_matches(&self.pi_sessions_dir),
            SourceKind::Omp => any_matches(&self.omp_sessions_dir),
            SourceKind::QwenWork => self.qwen_work_dirs.iter().any(|d| any_matches(d)),
            SourceKind::TraeCn => self.trae_cn_capture_dirs.iter().any(|d| any_matches(d)),
            SourceKind::GrokBot => any_matches(&self.grok_bot_exports_dir),
            SourceKind::Generic | SourceKind::Manual => false,
        }
    }
}

fn normalized_path_components(path: &Path) -> Vec<Component<'_>> {
    let mut out = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.last(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !matches!(out.last(), Some(Component::RootDir | Component::Prefix(_))) {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Component-wise normalized prefix match (handles trailing separators, `.` and `..`,
/// and avoids false matches against sibling directories sharing a string prefix).
pub(crate) fn path_starts_with_normalized(path: &Path, root: &Path) -> bool {
    let root_comps = normalized_path_components(root);
    if root_comps.is_empty() {
        return false;
    }
    let path_comps = normalized_path_components(path);
    path_comps.len() >= root_comps.len() && path_comps[..root_comps.len()] == root_comps[..]
}

pub(crate) fn file_mtime_and_size(path: &Path) -> Option<(i64, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Some((mtime, meta.len() as i64))
}

pub(crate) fn should_skip_file(db: &MemoryDb, source_key: &str, mtime: i64, size: i64) -> Option<WatermarkRecord> {
    if let Ok(Some(wm)) = db.get_watermark(source_key) {
        if wm.mtime == mtime && wm.size == size {
            return Some(wm);
        }
    }
    None
}

pub(crate) fn make_watermark(
    source_key: String,
    source: &str,
    path: &Path,
    mtime: i64,
    size: i64,
    byte_offset: i64,
    last_rowid: i64,
) -> WatermarkRecord {
    let (updated_at, _) = now_iso_and_epoch();
    WatermarkRecord {
        source_key,
        source: source.to_string(),
        path: path.to_string_lossy().into_owned(),
        mtime,
        size,
        byte_offset,
        last_rowid,
        updated_at,
    }
}

pub(crate) fn save_file_watermark(
    db: &MemoryDb,
    source_key: &str,
    source: &str,
    path: &Path,
    mtime: i64,
    size: i64,
    byte_offset: i64,
    last_rowid: i64,
) -> Result<()> {
    db.set_watermark(&make_watermark(
        source_key.to_string(),
        source,
        path,
        mtime,
        size,
        byte_offset,
        last_rowid,
    ))
}

pub(crate) fn flush_events_and_watermarks(
    db: &MemoryDb,
    events: &mut Vec<NewEvent>,
    watermarks: &mut Vec<WatermarkRecord>,
    stats: &mut AdapterSyncStats,
) -> Result<()> {
    if events.is_empty() && watermarks.is_empty() {
        return Ok(());
    }
    let (ins, ign) = db.insert_events_and_watermarks(events, watermarks)?;
    stats.events_inserted += ins;
    stats.events_ignored += ign;
    events.clear();
    watermarks.clear();
    Ok(())
}

pub(crate) fn make_uid(source: &str, session_id: &str, key: &str, content: &str) -> String {
    let digest = fnv1a_64(format!("{source}|{session_id}|{key}|{content}").as_bytes());
    format!("{source}:{session_id}:{digest:016x}")
}

/// Extract text and compact tool summaries from Anthropic/OpenAI/DSH style message content.
pub(crate) fn extract_content_and_tools(value: &Value) -> (String, String) {
    match value {
        Value::String(s) => (s.trim().to_string(), String::new()),
        Value::Array(items) => {
            let mut texts = Vec::new();
            let mut tools = Vec::new();
            for item in items {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                let btype = obj.get("type").and_then(Value::as_str).unwrap_or("");
                match btype {
                    "text" | "input_text" | "output_text" => {
                        if let Some(t) = obj.get("text").and_then(Value::as_str) {
                            let trimmed = t.trim();
                            if !trimmed.is_empty() {
                                texts.push(trimmed.to_string());
                            }
                        }
                    }
                    "tool_use" | "tool-call" => {
                        let name = obj
                            .get("name")
                            .or_else(|| obj.get("toolName"))
                            .and_then(Value::as_str)
                            .unwrap_or("tool");
                        tools.push(name.to_string());
                    }
                    "tool_result" => {
                        if let Some(t) = obj.get("content").and_then(Value::as_str) {
                            let summary = truncate_chars(t.trim(), 120);
                            if !summary.is_empty() {
                                tools.push(format!("result:{summary}"));
                            }
                        }
                    }
                    _ => {}
                }
            }
            (texts.join("\n"), tools.join(", "))
        }
        Value::Object(map) => {
            if let Some(t) = map.get("text").and_then(Value::as_str) {
                (t.trim().to_string(), String::new())
            } else {
                (String::new(), String::new())
            }
        }
        _ => (String::new(), String::new()),
    }
}

pub(crate) fn finalize_project_cached(
    cache: &mut HashMap<String, (String, String)>,
    project_path: &str,
    fallback_name: &str,
) -> (String, String) {
    let cleaned_path = project_path.trim();
    if !cleaned_path.is_empty() {
        if let Some(hit) = cache.get(cleaned_path) {
            return hit.clone();
        }
        let (canonical_name, canonical_path, _) = canonical_project_from_path(cleaned_path);
        let pair = (canonical_name, canonical_path);
        cache.insert(cleaned_path.to_string(), pair.clone());
        return pair;
    }
    let project = if !fallback_name.trim().is_empty() {
        fallback_name.trim().to_string()
    } else {
        "general".to_string()
    };
    (project, String::new())
}

pub(crate) fn finalize_project(project_path: &str, fallback_name: &str) -> (String, String) {
    let cleaned_path = project_path.trim();
    if !cleaned_path.is_empty() {
        let (canonical_name, canonical_path, _) = canonical_project_from_path(cleaned_path);
        return (canonical_name, canonical_path);
    }
    let project = if !fallback_name.trim().is_empty() {
        fallback_name.trim().to_string()
    } else {
        "general".to_string()
    };
    (project, String::new())
}

pub(crate) fn apply_batch_stats(
    db: &MemoryDb,
    events: &[NewEvent],
    stats: &mut AdapterSyncStats,
) -> Result<()> {
    let (ins, ign) = db.insert_events_batch(events)?;
    stats.events_inserted += ins;
    stats.events_ignored += ign;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_antigravity_sessions_dir_per_os() {
        let home = Path::new("/users/alice");
        let roaming = Path::new("/users/alice/AppData/Roaming");
        assert_eq!(
            resolve_antigravity_sessions_dir(home, Some(roaming), HostOs::Macos),
            home.join("Library/Application Support/orca/agy-sessions")
        );
        assert_eq!(
            resolve_antigravity_sessions_dir(home, Some(roaming), HostOs::Windows),
            roaming.join("orca/agy-sessions")
        );
        assert_eq!(
            resolve_antigravity_sessions_dir(home, None, HostOs::Windows),
            home.join("AppData/Roaming").join("orca/agy-sessions")
        );
        assert_eq!(
            resolve_antigravity_sessions_dir(home, Some(roaming), HostOs::Other),
            home.join(".local/share/orca/agy-sessions")
        );
    }

    #[test]
    fn resolves_opencode_db_path_prefers_local_app_data_on_windows_when_present() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let local_app_data = tmp.path().join("local");
        let win_db = local_app_data.join("opencode/opencode.db");
        let fallback = home.join(".local/share/opencode/opencode.db");

        // Missing in local_app_data -> falls back to ~/.local/share/opencode/opencode.db
        assert_eq!(
            resolve_opencode_db_path(&home, Some(&local_app_data), HostOs::Windows),
            fallback
        );

        // Exists in local_app_data -> Windows prefers it; macOS/Linux still use ~/.local/share
        std::fs::create_dir_all(win_db.parent().unwrap()).unwrap();
        std::fs::write(&win_db, b"").unwrap();
        assert_eq!(
            resolve_opencode_db_path(&home, Some(&local_app_data), HostOs::Windows),
            win_db
        );
        assert_eq!(
            resolve_opencode_db_path(&home, Some(&local_app_data), HostOs::Macos),
            fallback
        );
        assert_eq!(
            resolve_opencode_db_path(&home, Some(&local_app_data), HostOs::Other),
            fallback
        );
    }
}
