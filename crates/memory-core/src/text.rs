use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};

/// UTF-8 char-boundary-safe truncation. Never byte-slices CJK or emoji.
pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = input.chars().count();
    if count <= max_chars {
        return input.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let end = input
        .char_indices()
        .nth(max_chars - 1)
        .map(|(idx, _)| idx)
        .unwrap_or(input.len());
    let mut out = String::with_capacity(end + 3);
    out.push_str(&input[..end]);
    out.push('…');
    out
}

/// UTF-8 char-boundary-safe substring slice by character indices.
pub fn slice_chars(input: &str, start_char: usize, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    let mut iter = input.char_indices();
    let start_byte = match iter.nth(start_char) {
        Some((idx, _)) => idx,
        None => return "",
    };
    let end_byte = input[start_byte..]
        .char_indices()
        .nth(max_chars)
        .map(|(rel, _)| start_byte + rel)
        .unwrap_or(input.len());
    &input[start_byte..end_byte]
}

/// Collapse runs of whitespace into single spaces and trim.
pub fn compact_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Return true if `c` belongs to common CJK/Kana/Hangul Unicode blocks.
pub fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// CJK-aware approximate token count used for budget previews.
pub fn estimate_tokens(input: &str) -> usize {
    if input.is_empty() {
        return 0;
    }
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in input.chars() {
        if is_cjk(ch) {
            cjk += 1;
        } else if !ch.is_whitespace() {
            other += 1;
        }
    }
    // ~1.0 token per CJK char (conservative for Claude/GPT/DeepSeek tokenizers), ~1 token per 4 non-CJK chars
    let non_cjk_tokens = (other + 3) / 4;
    let cjk_tokens = (cjk * 3 + 1) / 2;
    (non_cjk_tokens + cjk_tokens).max(1)
}

/// Extract a char-boundary-safe snippet centered around the first match of any query term.
pub fn snippet_around(text: &str, query: &str, max_chars: usize) -> String {
    let compact = compact_whitespace(text);
    if compact.chars().count() <= max_chars {
        return compact;
    }
    let lower = compact.to_lowercase();
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let match_char_idx = terms.iter().find_map(|term| {
        lower.find(term).map(|byte_idx| lower[..byte_idx].chars().count())
    });

    match match_char_idx {
        Some(pos) => {
            let lead = max_chars / 3;
            let start = pos.saturating_sub(lead);
            let total = compact.chars().count();
            let adjusted_start = if start + max_chars > total {
                total.saturating_sub(max_chars)
            } else {
                start
            };
            let body = slice_chars(&compact, adjusted_start, max_chars);
            let mut out = String::new();
            if adjusted_start > 0 {
                out.push('…');
            }
            out.push_str(body.trim());
            if adjusted_start + max_chars < total {
                out.push('…');
            }
            out
        }
        None => truncate_chars(&compact, max_chars),
    }
}

/// Derive a short human-readable project name from a directory path.
pub fn project_name_from_path(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return "general".to_string();
    }
    trimmed
        .rsplit(['/', '\\'])
        .find(|seg| !seg.is_empty())
        .unwrap_or("general")
        .to_string()
}

const GENERIC_LEAF_DIRS: &[&str] = &[
    "src", "out", "config", "docs", "web", "dist", "build", "tests", "scripts", "target", "bin",
];

struct PathSeg<'a> {
    text: &'a str,
    lower: String,
    end: usize,
}

fn split_path_segments(trimmed: &str) -> Vec<PathSeg<'_>> {
    let mut segs = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, ch) in trimmed.char_indices() {
        if ch == '/' || ch == '\\' {
            if let Some(s) = start.take() {
                let text = &trimmed[s..idx];
                segs.push(PathSeg {
                    text,
                    lower: text.to_ascii_lowercase(),
                    end: idx,
                });
            }
        } else if start.is_none() {
            start = Some(idx);
        }
    }
    if let Some(s) = start {
        let text = &trimmed[s..];
        segs.push(PathSeg {
            text,
            lower: text.to_ascii_lowercase(),
            end: trimmed.len(),
        });
    }
    segs
}

fn is_windows_drive(seg: &str) -> bool {
    let bytes = seg.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn find_git_ancestor(path: &std::path::Path, max_levels: usize) -> Option<std::path::PathBuf> {
    let mut current = Some(path);
    for _ in 0..=max_levels {
        let dir = current?;
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

/// Canonical prefix for Orca Bot session/project keys derived from `~/.orca/bots/<slug>`.
pub const ORCA_BOT_PROJECT_PREFIX: &str = "orca/";
/// Group filter token selecting all Orca Bot sessions/projects in DB and UI filters.
pub const ORCA_BOTS_GROUP_FILTER: &str = "orca/*";

/// Return true when `path` points inside an Orca Bot directory (`.../.orca/bots/<bot>/...`).
pub fn is_orca_bot_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let segs = split_path_segments(trimmed);
    for i in 0..segs.len().saturating_sub(1) {
        if segs[i].lower == ".orca" && segs[i + 1].lower == "bots" {
            return true;
        }
    }
    false
}

/// Return true when either the project key carries the `orca/` prefix or `project_path`
/// points inside `~/.orca/bots/<bot>`.
pub fn is_orca_bot_project(project: &str, project_path: &str) -> bool {
    project
        .trim()
        .to_ascii_lowercase()
        .starts_with(ORCA_BOT_PROJECT_PREFIX)
        || is_orca_bot_path(project_path)
}

/// Strip the `orca/` prefix (case-insensitively) from an Orca Bot project key.
pub fn orca_bot_slug(project: &str) -> &str {
    let trimmed = project.trim();
    if trimmed.len() >= ORCA_BOT_PROJECT_PREFIX.len()
        && trimmed[..ORCA_BOT_PROJECT_PREFIX.len()].eq_ignore_ascii_case(ORCA_BOT_PROJECT_PREFIX)
    {
        &trimmed[ORCA_BOT_PROJECT_PREFIX.len()..]
    } else {
        trimmed
    }
}

/// Read the human-friendly bot display name from `<project_path>/bot.json` (field `"name"`),
/// falling back to [`orca_bot_slug(project)`].
pub fn read_orca_bot_display_name(project: &str, project_path: &str) -> String {
    let trimmed_path = project_path.trim();
    if !trimmed_path.is_empty() {
        let bot_json = std::path::Path::new(trimmed_path).join("bot.json");
        if let Ok(raw) = std::fs::read_to_string(bot_json) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(name) = val
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    return name.to_string();
                }
            }
        }
    }
    orca_bot_slug(project).to_string()
}

/// Return true when env markers identify an Orca Bot session (`ORCA_BOT_TOOLS_TOKEN` is only
/// injected into Orca Bot processes, never regular human Orca chats).
pub fn is_orca_bot_env_lookup<F: Fn(&str) -> bool>(has: F) -> bool {
    has("ORCA_BOT_TOOLS_TOKEN")
}

/// Return true when the current process environment indicates an Orca Bot session.
pub fn is_orca_bot_env() -> bool {
    is_orca_bot_env_lookup(|k| std::env::var_os(k).map(|v| !v.is_empty()).unwrap_or(false))
}

/// Canonicalize a project directory path into `(canonical_name, canonical_path, is_noise_or_bot)`.
///
/// Matches path segments case-insensitively across `/` and `\` while preserving the original
/// separators and casing in `canonical_path`:
/// - `.../orca/workspaces/<repo>/<worktree>...` -> `<repo>` (not noise)
/// - `.../worktrees/<repo>/<branch>...` -> `<repo>` (not noise)
/// - `<repo>/.worktrees/<branch>...` -> `<repo>` (not noise)
/// - `.../.orca/bots/<bot>/...` -> `orca/<bot>` (`is_noise = true`, avoids colliding with `<bot>` repos)
/// - `.../.zcode/workspace/<entry>/...`, `/tmp/`, `/temp/`, `/appdata/local/temp/` -> `is_noise = true`
/// - Generic leaf dirs (`src`, `out`, `config`, ...) walk up to nearest local `.git` ancestor
///   (within 4 levels) or parent directory name.
pub fn canonical_project_from_path(path: &str) -> (String, String, bool) {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return ("general".to_string(), String::new(), false);
    }

    let segs = split_path_segments(trimmed);
    if segs.is_empty() {
        return ("general".to_string(), trimmed.to_string(), false);
    }

    // 1. Bot & scratch workspace prefixes: /.orca/bots/<bot>/... and /.zcode/workspace/<dir>/...
    for i in 0..segs.len().saturating_sub(1) {
        if segs[i].lower == ".orca" && segs[i + 1].lower == "bots" {
            let idx = (i + 2).min(segs.len() - 1);
            let seg = &segs[idx];
            return (
                format!("{ORCA_BOT_PROJECT_PREFIX}{}", seg.text),
                trimmed[..seg.end].to_string(),
                true,
            );
        }
        if segs[i].lower == ".zcode" && segs[i + 1].lower == "workspace" {
            let idx = (i + 2).min(segs.len() - 1);
            let seg = &segs[idx];
            return (seg.text.to_string(), trimmed[..seg.end].to_string(), true);
        }
    }

    // 2. Orca worktrees: .../orca/workspaces/<repo>/<worktree>...
    for i in 0..segs.len().saturating_sub(1) {
        if segs[i].lower == "orca" && segs[i + 1].lower == "workspaces" && i + 2 < segs.len() {
            let repo = &segs[i + 2];
            return (repo.text.to_string(), trimmed[..repo.end].to_string(), false);
        }
    }

    // 3. Dot-worktrees: <repo>/.worktrees/<branch>...
    for i in 0..segs.len() {
        if segs[i].lower == ".worktrees" && i >= 1 && !is_windows_drive(segs[i - 1].text) {
            let repo = &segs[i - 1];
            return (repo.text.to_string(), trimmed[..repo.end].to_string(), false);
        }
    }

    // 4. Generic worktrees: .../worktrees/<repo>/<branch>...
    for i in 0..segs.len() {
        if segs[i].lower == "worktrees" && i + 1 < segs.len() {
            let repo = &segs[i + 1];
            return (repo.text.to_string(), trimmed[..repo.end].to_string(), false);
        }
    }

    // Detect temp/scratch noise paths across POSIX & Windows layouts.
    let joined_lower = segs
        .iter()
        .map(|s| s.lower.as_str())
        .collect::<Vec<_>>()
        .join("/");
    let norm = format!("/{joined_lower}/");
    let is_noise = norm.contains("/tmp/")
        || norm.contains("/temp/")
        || norm.contains("/appdata/local/temp/");

    // 5. Generic leaf dirs: walk up to nearest local `.git` ancestor (<= 4 levels) or parent dir.
    let last = &segs[segs.len() - 1];
    if GENERIC_LEAF_DIRS.contains(&last.lower.as_str()) {
        let local_path = std::path::Path::new(trimmed);
        if local_path.exists() {
            if let Some(git_root) = find_git_ancestor(local_path, 4) {
                let root_str = git_root
                    .to_string_lossy()
                    .trim_end_matches(['/', '\\'])
                    .to_string();
                let name = project_name_from_path(&root_str);
                return (name, root_str, is_noise);
            }
        }
        if segs.len() >= 2 && !is_windows_drive(segs[segs.len() - 2].text) {
            let parent = &segs[segs.len() - 2];
            return (
                parent.text.to_string(),
                trimmed[..parent.end].to_string(),
                is_noise,
            );
        }
    }

    (last.text.to_string(), trimmed.to_string(), is_noise)
}

/// Return true if `path` belongs to a bot, draft workspace, or temporary scratch directory.
pub fn is_noise_project_path(path: &str) -> bool {
    canonical_project_from_path(path).2
}

/// Resolve a raw project query or directory path into a canonical project key.
///
/// Empty strings map to `"general"`. Existing filesystem paths (canonicalized when
/// possible) and strings containing `/` or `\` are normalized via
/// [`canonical_project_from_path`]; bare project names are returned trimmed as-is.
pub fn resolve_project_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "general".to_string();
    }
    let path = std::path::Path::new(trimmed);
    let exists = path.exists();
    if exists || trimmed.contains('/') || trimmed.contains('\\') {
        let path_str = if exists {
            std::fs::canonicalize(path)
                .unwrap_or_else(|_| path.to_path_buf())
                .to_string_lossy()
                .into_owned()
        } else {
            trimmed.to_string()
        };
        canonical_project_from_path(&path_str).0
    } else {
        trimmed.to_string()
    }
}

/// Encode a filesystem path into Claude Code's project directory naming style (`/a/b_c` -> `-a-b-c`).
pub fn encode_claude_project_dir(path: &str) -> String {
    path.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// Slugify a title for safe filenames (keeps ASCII alnum/dash/underscore, hashes non-ASCII fallback).
pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for c in input.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        let hash = fnv1a_64(input.as_bytes());
        format!("card-{hash:08x}")
    } else {
        trimmed
    }
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Parse an ISO-8601 / RFC3339 timestamp string or unix seconds/millis into `(iso_string, epoch_secs)`.
pub fn normalize_timestamp(raw: Option<&str>, epoch_hint: Option<i64>) -> (String, i64) {
    if let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            let utc = dt.with_timezone(&Utc);
            return (utc.to_rfc3339(), utc.timestamp());
        }
        if let Ok(num) = s.parse::<i64>() {
            return epoch_to_iso_and_secs(num);
        }
        for fmt in [
            "%Y-%m-%d %H:%M:%S",
            "%Y-%m-%dT%H:%M:%S",
            "%Y-%m-%d %H:%M:%S%.f",
            "%Y-%m-%dT%H:%M:%S%.f",
        ] {
            if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
                let utc = Utc.from_utc_datetime(&ndt);
                return (utc.to_rfc3339(), utc.timestamp());
            }
        }
    }
    if let Some(ep) = epoch_hint {
        return epoch_to_iso_and_secs(ep);
    }
    let now = Utc::now();
    (now.to_rfc3339(), now.timestamp())
}

pub fn epoch_to_iso_and_secs(raw: i64) -> (String, i64) {
    let secs = if raw.abs() > 100_000_000_000 {
        raw / 1000
    } else {
        raw
    };
    let dt = Utc
        .timestamp_opt(secs, 0)
        .single()
        .unwrap_or_else(Utc::now);
    (dt.to_rfc3339(), dt.timestamp())
}

pub fn now_iso_and_epoch() -> (String, i64) {
    let now = Utc::now();
    (now.to_rfc3339(), now.timestamp())
}

/// Parse a `YYYY-MM-DD` date or RFC3339 timestamp into a UTC unix epoch second bound.
///
/// For `YYYY-MM-DD`, `end_of_day = false` returns `00:00:00Z` and `end_of_day = true` returns
/// `23:59:59Z`. RFC3339 timestamps are returned as-is.
pub fn parse_date_bound(s: &str, end_of_day: bool) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let ndt = if end_of_day {
            date.and_hms_opt(23, 59, 59)?
        } else {
            date.and_hms_opt(0, 0, 0)?
        };
        return Some(Utc.from_utc_datetime(&ndt).timestamp());
    }
    None
}

/// Normalize a raw client/caller identifier into a canonical agent key.
pub fn normalize_caller_agent(raw: Option<&str>, fallback: &str) -> String {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback.to_string();
    };
    let lower = s.to_ascii_lowercase();
    if lower.contains("claude") {
        "claude".to_string()
    } else if lower.contains("codex") {
        "codex".to_string()
    } else if lower.contains("zcode") {
        "zcode".to_string()
    } else if lower.contains("opencode") || lower.contains("open-code") {
        "opencode".to_string()
    } else if lower.contains("cursor") {
        "cursor".to_string()
    } else if lower.contains("gemini-cli") || lower.contains("gemini_cli") {
        "gemini_cli".to_string()
    } else if lower == "orca_bot" || lower == "orca-bot" || lower == "orcabot" {
        "orca_bot".to_string()
    } else if lower.contains("antigravity")
        || lower.contains("orca")
        || lower.contains("gemini")
        || lower.contains("agy")
    {
        "antigravity".to_string()
    } else if lower.contains("dsh") || lower.contains("deepseek") {
        "dsh".to_string()
    } else if lower.contains("cli") {
        "cli".to_string()
    } else if lower.contains("mcp") {
        "mcp".to_string()
    } else if lower.contains("hook") {
        "hook".to_string()
    } else {
        fallback.to_string()
    }
}

/// Detect the calling coding agent from an env-key predicate in strict precedence order.
/// Orca Bot (`ORCA_BOT_TOOLS_TOKEN`) precedes underlying CLI markers (Bots run Claude Agent SDK).
/// Specific CLI markers precede generic host markers (e.g., Orca can host Claude or Codex).
pub fn detect_caller_agent_from_lookup<F: Fn(&str) -> bool>(has: F) -> String {
    let any = |keys: &[&str]| keys.iter().any(|k| has(k));
    if is_orca_bot_env_lookup(&has) {
        "orca_bot".to_string()
    } else if any(&["CLAUDECODE", "CLAUDE_CODE", "CLAUDE_PROJECT_DIR", "CLAUDE_SESSION_ID"]) {
        "claude".to_string()
    } else if any(&[
        "CODEX_CI",
        "CODEX_SESSION_ID",
        "CODEX_THREAD_ID",
        "CODEX_HOME",
        "CODEX_SANDBOX",
        "CODEX_MANAGED_BY_NPM",
    ]) {
        "codex".to_string()
    } else if any(&["ZCODE_SESSION_ID", "ZCODE_HOME", "ZCODE_CLI"]) {
        "zcode".to_string()
    } else if any(&["OPENCODE", "OPENCODE_SESSION_ID"]) {
        "opencode".to_string()
    } else if any(&["DSH_SESSION_ID", "DSH_HOME"]) {
        "dsh".to_string()
    } else if any(&["CURSOR_AGENT", "CURSOR_TRACE_ID"]) {
        "cursor".to_string()
    } else if any(&["GEMINI_CLI", "GEMINI_SESSION_ID"]) {
        "gemini_cli".to_string()
    } else if any(&[
        "ANTIGRAVITY_AGENT",
        "ANTIGRAVITY_SESSION_ID",
        "ANTIGRAVITY_CONVERSATION_ID",
        "ANTIGRAVITY_ROOT_CONVERSATION_ID",
        "ANTIGRAVITY_APP_DATA_DIR",
        "ANTIGRAVITY_TRAJECTORY_ID",
        "ORCA_AGENT_SESSION_ID",
        "ORCA_SESSION_ID",
        "ORCA_STRUCTURED_SESSION",
    ]) {
        "antigravity".to_string()
    } else {
        "cli".to_string()
    }
}

/// Detect the calling coding agent from standard environment variables, falling back to `"cli"`.
pub fn detect_caller_agent_from_env() -> String {
    if let Ok(explicit) = std::env::var("MEMORY_RECALL_AGENT") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return normalize_caller_agent(Some(trimmed), "cli");
        }
    }
    let detected =
        detect_caller_agent_from_lookup(|k| std::env::var_os(k).map(|v| !v.is_empty()).unwrap_or(false));
    if detected != "orca_bot"
        && std::env::current_dir()
            .ok()
            .and_then(|p| p.to_str().map(is_orca_bot_path))
            .unwrap_or(false)
    {
        return "orca_bot".to_string();
    }
    detected
}

#[inline]
fn starts_with_ascii_ci(hay: &str, prefix: &str) -> bool {
    let pb = prefix.as_bytes();
    let hb = hay.as_bytes();
    hb.len() >= pb.len() && hb[..pb.len()].eq_ignore_ascii_case(pb)
}

/// Detect harness-injected "user" messages (system reminders, environment blocks, todo nudges,
/// skill/tool listings, XML wrappers) that are not typed by the human user.
///
/// Most coding agents inject framework context as `role=user` because LLM APIs only expose
/// user/assistant roles. We keep the original logs untouched but avoid treating these as
/// human turns in L2 / memory distillation / UI.
pub fn is_synthetic_user_text(s: &str) -> bool {
    let t = s.trim_start();
    if t.is_empty() {
        return false;
    }
    const TAG_PREFIXES: &[&str] = &[
        "<system-reminder",
        "<local-command-",
        "<command-",
        "<environment_context>",
        "<permissions instructions>",
        "<task-notification>",
        "<ide_opened_file>",
        "<ide_selection>",
        "<user_instructions>",
    ];
    if TAG_PREFIXES.iter().any(|p| starts_with_ascii_ci(t, p)) {
        return true;
    }
    const TEXT_PREFIXES: &[&str] = &[
        "# environment",
        "you have been invoked in the following environment",
        "codebase and user instructions are shown below",
        "you are powered by the model",
        "available agent types for the agent tool",
        "the following skills are available for use with the skill tool",
        "the following tools are available",
        "today's date is",
        "the date has changed",
        "the user hasn't heard from you in a while",
        "the todowrite tool hasn't been used recently",
        "here are the existing contents of your todo list",
        "the user named this session",
        "this session is being continued from a previous conversation",
        "the messages below were generated by the user while running local commands",
        "the user opened the file",
        "this session is running in",
        "as you answer the user's questions, you can use the following context",
        "instruction files were re-read when this session started",
        "<total_tokens>",
        "[request interrupted by user",
        "plan mode is active",
        "plan mode still active",
        "## exited plan mode",
        "the following agent types are no longer available",
        "[truncated: partial view",
    ];
    if TEXT_PREFIXES.iter().any(|p| starts_with_ascii_ci(t, p)) {
        return true;
    }
    if starts_with_ascii_ci(t, "called the ") {
        static CALLED_TOOL_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let re = CALLED_TOOL_RE
            .get_or_init(|| regex::Regex::new("(?i) tool with the following input:").unwrap());
        if re.is_match(t) {
            return true;
        }
    }
    if starts_with_ascii_ci(t, "result of calling the ") {
        return true;
    }
    false
}

/// Detect subagent session IDs used by coding agents (e.g. ZCode `sess_subagent_*`,
/// Claude subagent `agent-*`, including source-namespaced `source:sess_subagent_*`).
pub fn is_subagent_session_id(session_id: &str) -> bool {
    let bare = session_id
        .split_once(':')
        .map(|(_, rest)| rest)
        .unwrap_or(session_id);
    bare.starts_with("sess_subagent_") || bare.starts_with("agent-")
}
