//! Pure-Rust local code-anchor grounding, stateless read-time staleness gating,
//! and manual memory-vs-worktree auditing. Zero subprocess spawns.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::MemoryDb;
use crate::error::{MemoryError, Result};
use crate::memory_mgr::{invalidate_memory, list_memories};
use crate::models::{AnchorVerdict, MemoryAnchor};
use crate::redact::contains_secret;

/// Maximum number of grounded anchors persisted per L1 memory card.
pub const MAX_CARD_ANCHORS: usize = 3;

const MAX_ANCHOR_FILE_BYTES: u64 = 512 * 1024;
const MAX_WALK_ENTRIES: usize = 10_000;
const MIN_SYMBOL_CHARS: usize = 3;
const MAX_SYMBOL_CHARS: usize = 80;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    ".venv",
    "venv",
    "dist",
    "build",
    ".next",
    ".cache",
    ".ai-memory",
];

const KNOWN_FILE_EXTS: &[&str] = &[
    ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".go", ".md", ".toml", ".yml",
    ".yaml", ".json", ".sql", ".sh", ".ps1", ".css", ".scss", ".html", ".swift", ".kt", ".java",
    ".c", ".h", ".cpp", ".cc", ".hpp", ".xml", ".ini", ".cfg",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryAuditItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub auto_load: bool,
    pub anchors: Vec<MemoryAnchor>,
    pub verdict: AnchorVerdict,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryAuditReport {
    pub project: String,
    pub repo_root: String,
    pub verified: Vec<MemoryAuditItem>,
    pub unanchored: Vec<MemoryAuditItem>,
    pub mismatched: Vec<MemoryAuditItem>,
    pub invalidated_count: usize,
}

/// Walk upward from `start` to locate the enclosing Git repository or worktree root.
/// Uses `.exists()` (not `.is_dir()`) because Git/Orca worktrees store `.git` as a file.
pub fn find_git_worktree_root(start: &Path) -> Option<PathBuf> {
    let base = if start.is_file() {
        start.parent()?
    } else {
        start
    };
    for ancestor in base.ancestors() {
        if ancestor.join(".git").exists() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

/// Parse CLI `--anchor path[:symbol]` syntax into an ungrounded [`MemoryAnchor`].
pub fn parse_anchor_spec(raw: &str) -> Option<MemoryAnchor> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (path_part, symbol_part) = if let Some(idx) = trimmed.rfind(':') {
        let prefix = &trimmed[..idx];
        let suffix = &trimmed[idx + 1..];
        let is_windows_drive =
            prefix.len() == 1 && prefix.as_bytes()[0].is_ascii_alphabetic();
        if !is_windows_drive && !prefix.is_empty() && !suffix.trim().is_empty() {
            (prefix, Some(suffix.trim().to_string()))
        } else {
            (trimmed, None)
        }
    } else {
        (trimmed, None)
    };
    let norm = normalize_rel_path(path_part)?;
    let symbol = symbol_part.and_then(|s| normalize_symbol(&s));
    Some(MemoryAnchor { path: norm, symbol })
}

/// Reusable cache for grounding multiple memory cards against the same repository root
/// without repeatedly walking the directory tree or re-reading the same source files.
pub struct AnchorGroundingContext<'a> {
    repo_root: &'a Path,
    file_cache: std::collections::HashMap<String, Option<String>>,
    walked_index: Option<std::collections::HashMap<String, Vec<String>>>,
}

impl<'a> AnchorGroundingContext<'a> {
    pub fn new(repo_root: &'a Path) -> Self {
        Self {
            repo_root,
            file_cache: std::collections::HashMap::new(),
            walked_index: None,
        }
    }

    fn resolve_path(&mut self, raw_path: &str) -> Option<String> {
        let norm = normalize_rel_path(raw_path)?;
        if self.repo_root.join(&norm).is_file() {
            return Some(norm);
        }
        if !norm.contains('/') {
            let root = self.repo_root;
            let idx = self
                .walked_index
                .get_or_insert_with(|| build_filename_index(root));
            if let Some(matches) = idx.get(&norm) {
                if matches.len() == 1 {
                    return Some(matches[0].clone());
                }
            }
        }
        None
    }

    fn read_file_text(&mut self, rel: &str) -> Option<String> {
        if let Some(cached) = self.file_cache.get(rel) {
            return cached.clone();
        }
        let full = self.repo_root.join(rel);
        let text = match fs::metadata(&full) {
            Ok(meta) if meta.is_file() && meta.len() <= MAX_ANCHOR_FILE_BYTES => {
                fs::read(&full)
                    .ok()
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            }
            _ => None,
        };
        self.file_cache.insert(rel.to_string(), text.clone());
        text
    }

    pub fn ground(&mut self, explicit: &[MemoryAnchor], fallback_text: &str) -> Vec<MemoryAnchor> {
        let mut verified: Vec<MemoryAnchor> = Vec::new();

        // 1. Validate explicit anchors first.
        for cand in explicit {
            let Some(rel) = self.resolve_path(&cand.path) else {
                continue;
            };
            let Some(content) = self.read_file_text(&rel) else {
                continue;
            };
            let sym = cand
                .symbol
                .as_deref()
                .and_then(normalize_symbol)
                .filter(|s| content.contains(s.as_str()));
            verified.push(MemoryAnchor {
                path: rel,
                symbol: sym,
            });
        }

        // 2. Heuristic extraction from fallback text (title + body) for legacy backfill or omissions.
        let (file_cands, symbol_cands) = extract_heuristic_candidates(fallback_text);
        for raw_file in file_cands {
            let Some(rel) = self.resolve_path(&raw_file) else {
                continue;
            };
            let Some(content) = self.read_file_text(&rel) else {
                continue;
            };
            let matched_sym = symbol_cands
                .iter()
                .find(|sym| {
                    !sym.eq_ignore_ascii_case(&raw_file)
                        && !sym.eq_ignore_ascii_case(&rel)
                        && !rel.ends_with(sym.as_str())
                        && content.contains(sym.as_str())
                })
                .cloned();
            verified.push(MemoryAnchor {
                path: rel,
                symbol: matched_sym,
            });
        }

        dedupe_and_cap_anchors(verified)
    }
}

enum CachedAnchorFile {
    Missing,
    ExistsUnloaded,
    Loaded(String),
}

/// Reusable per-call cache for read-time anchor verification across multiple cards.
#[derive(Default)]
pub struct AnchorEvalCache {
    files: std::collections::HashMap<String, CachedAnchorFile>,
}

/// Ground explicit and heuristically extracted code anchors against `repo_root`.
/// Only anchors whose file exists (`<= 512 KB`) and whose optional symbol matches verbatim
/// inside that file are returned (max [`MAX_CARD_ANCHORS`]).
pub fn ground_anchors(
    repo_root: &Path,
    explicit: &[MemoryAnchor],
    fallback_text: &str,
) -> Vec<MemoryAnchor> {
    let mut ctx = AnchorGroundingContext::new(repo_root);
    ctx.ground(explicit, fallback_text)
}

/// Stateless read-time anchor evaluation against `repo_root`.
/// Returns `Suppressed` if any grounded anchor file disappeared or its symbol is missing.
pub fn evaluate_anchors(repo_root: Option<&Path>, anchors: &[MemoryAnchor]) -> AnchorVerdict {
    let mut cache = AnchorEvalCache::default();
    evaluate_anchors_cached(repo_root, anchors, &mut cache)
}

/// Same as [`evaluate_anchors`], reusing file contents cached in `cache` across cards.
pub fn evaluate_anchors_cached(
    repo_root: Option<&Path>,
    anchors: &[MemoryAnchor],
    cache: &mut AnchorEvalCache,
) -> AnchorVerdict {
    if anchors.is_empty() {
        return AnchorVerdict::Unanchored;
    }
    let Some(root) = repo_root else {
        return AnchorVerdict::Unanchored;
    };
    for anchor in anchors {
        if evaluate_single_anchor_cached(root, anchor, cache).is_err() {
            return AnchorVerdict::Suppressed;
        }
    }
    AnchorVerdict::Verified
}

/// Format anchor scope label for `<context_pointers>` (e.g. `crates/memory-core/src/watcher.rs`
/// or `project-wide`).
pub fn format_anchor_scope(anchors: &[MemoryAnchor]) -> String {
    if anchors.is_empty() {
        return "project-wide".to_string();
    }
    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();
    for a in anchors {
        let p = a.path.trim();
        if !p.is_empty() && seen.insert(p.to_string()) {
            paths.push(p.to_string());
            if paths.len() == 2 {
                break;
            }
        }
    }
    if paths.is_empty() {
        "project-wide".to_string()
    } else {
        paths.join(", ")
    }
}

/// Returns true if `text` contains plausible file paths or backticked code references worth
/// attempting lazy anchor backfill on.
pub fn text_has_anchor_hints(text: &str) -> bool {
    if text.contains('`') || text.contains('/') || text.contains('\\') {
        return true;
    }
    KNOWN_FILE_EXTS.iter().any(|ext| text.contains(ext))
}

/// Manually audit active L1 project memories against the current Git worktree.
/// When `apply == false` (default), strictly read-only. When `apply == true`, marks
/// mismatched cards `stale` via [`invalidate_memory`].
pub fn audit_project_memories(
    db: &MemoryDb,
    project: &str,
    cwd: &Path,
    apply: bool,
) -> Result<MemoryAuditReport> {
    let repo_root = find_git_worktree_root(cwd).ok_or_else(|| {
        MemoryError::InvalidInput(format!(
            "directory `{}` is not inside a git repository or worktree",
            cwd.display()
        ))
    })?;
    let cards = list_memories(db, Some("project"), Some(project), Some("l1"), Some("active"))?;
    let mut verified = Vec::new();
    let mut unanchored = Vec::new();
    let mut mismatched = Vec::new();

    let mut eval_cache = AnchorEvalCache::default();
    for card in cards {
        if card.anchors.is_empty() {
            unanchored.push(MemoryAuditItem {
                id: card.id,
                kind: card.kind,
                title: card.title,
                auto_load: card.auto_load,
                anchors: Vec::new(),
                verdict: AnchorVerdict::Unanchored,
                reason: "no code anchors".to_string(),
            });
            continue;
        }
        let mut failure_reason = None;
        for anchor in &card.anchors {
            if let Err(reason) = evaluate_single_anchor_cached(&repo_root, anchor, &mut eval_cache) {
                failure_reason = Some(reason);
                break;
            }
        }
        match failure_reason {
            None => verified.push(MemoryAuditItem {
                id: card.id,
                kind: card.kind,
                title: card.title,
                auto_load: card.auto_load,
                anchors: card.anchors,
                verdict: AnchorVerdict::Verified,
                reason: "all anchors verified".to_string(),
            }),
            Some(reason) => mismatched.push(MemoryAuditItem {
                id: card.id,
                kind: card.kind,
                title: card.title,
                auto_load: card.auto_load,
                anchors: card.anchors,
                verdict: AnchorVerdict::Suppressed,
                reason,
            }),
        }
    }

    let mut invalidated_count = 0usize;
    if apply {
        for item in &mismatched {
            invalidate_memory(db, &item.id)?;
            invalidated_count += 1;
        }
    }

    Ok(MemoryAuditReport {
        project: project.to_string(),
        repo_root: repo_root.to_string_lossy().into_owned(),
        verified,
        unanchored,
        mismatched,
        invalidated_count,
    })
}

fn evaluate_single_anchor_cached(
    root: &Path,
    anchor: &MemoryAnchor,
    cache: &mut AnchorEvalCache,
) -> std::result::Result<(), String> {
    let Some(norm) = normalize_rel_path(&anchor.path) else {
        return Err(format!("invalid anchor path `{}`", anchor.path));
    };
    let full = root.join(&norm);
    let sym_opt = anchor
        .symbol
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match cache.files.get(&norm) {
        Some(CachedAnchorFile::Missing) => return Err(format!("missing file `{norm}`")),
        Some(CachedAnchorFile::Loaded(text)) => {
            if let Some(sym_trimmed) = sym_opt {
                if !text.contains(sym_trimmed) {
                    return Err(format!("missing symbol `{sym_trimmed}` in `{norm}`"));
                }
            }
            return Ok(());
        }
        Some(CachedAnchorFile::ExistsUnloaded) => {
            if sym_opt.is_none() {
                return Ok(());
            }
        }
        None => {}
    }

    let meta = match fs::metadata(&full) {
        Ok(m) if m.is_file() => m,
        _ => {
            cache.files.insert(norm.clone(), CachedAnchorFile::Missing);
            return Err(format!("missing file `{norm}`"));
        }
    };
    let Some(sym_trimmed) = sym_opt else {
        cache
            .files
            .entry(norm)
            .or_insert(CachedAnchorFile::ExistsUnloaded);
        return Ok(());
    };
    if meta.len() > MAX_ANCHOR_FILE_BYTES {
        cache
            .files
            .insert(norm, CachedAnchorFile::ExistsUnloaded);
        return Ok(());
    }
    let bytes = fs::read(&full).map_err(|e| format!("failed reading `{norm}`: {e}"))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let ok = text.contains(sym_trimmed);
    cache.files.insert(norm.clone(), CachedAnchorFile::Loaded(text));
    if !ok {
        return Err(format!("missing symbol `{sym_trimmed}` in `{norm}`"));
    }
    Ok(())
}

fn normalize_rel_path(raw: &str) -> Option<String> {
    let mut s = raw.trim().replace('\\', "/");
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_string();
    }
    let s = s.trim_end_matches('/').trim();
    if s.is_empty() || s.starts_with('/') || s.starts_with("~/") {
        return None;
    }
    if s.len() >= 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' {
        return None;
    }
    if s.contains("://") {
        return None;
    }
    let mut parts = Vec::new();
    for seg in s.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn normalize_symbol(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.contains('\n') || s.contains('\r') {
        return None;
    }
    let len = s.chars().count();
    if !(MIN_SYMBOL_CHARS..=MAX_SYMBOL_CHARS).contains(&len) {
        return None;
    }
    if contains_secret(s) {
        return None;
    }
    Some(s.to_string())
}

fn looks_like_file_candidate(tok: &str) -> bool {
    let s = tok.trim();
    if s.is_empty() || s.len() > 200 || s.contains(' ') || s.contains("://") {
        return false;
    }
    if s.contains('/') && !s.starts_with('/') && !s.ends_with('/') {
        return !s.contains('*');
    }
    let lower = s.to_ascii_lowercase();
    KNOWN_FILE_EXTS
        .iter()
        .any(|ext| lower.ends_with(ext) && lower.len() > ext.len())
}

fn looks_like_symbol_candidate(tok: &str) -> bool {
    let Some(s) = normalize_symbol(tok) else {
        return false;
    };
    if s.contains(' ') || s.contains('/') || s.contains('\\') || s.contains("://") {
        return false;
    }
    if s.contains('*') || s.contains('?') {
        return false;
    }
    if looks_like_file_candidate(&s) {
        return false;
    }
    // Accept dot-files/markers (`.live-signal`), SNAKE_CASE, camel/PascalCase, or identifier-like tokens.
    s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        && s.chars().any(|c| c.is_ascii_alphabetic())
}

fn extract_heuristic_candidates(text: &str) -> (Vec<String>, Vec<String>) {
    let mut files = Vec::new();
    let mut symbols = Vec::new();
    let mut seen_files = HashSet::new();
    let mut seen_syms = HashSet::new();

    // Backticked spans carry high signal for both paths and symbols.
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('`') else {
            break;
        };
        let span = after[..close].trim();
        rest = &after[close + 1..];
        if span.is_empty() || span.contains('\n') {
            continue;
        }
        let clean = span.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '"'));
        let path_token = clean.split('#').next().unwrap_or(clean).trim();
        if looks_like_file_candidate(path_token) {
            if let Some(norm) = normalize_rel_path(path_token) {
                if seen_files.insert(norm.clone()) {
                    files.push(norm);
                }
            }
        } else if looks_like_symbol_candidate(clean) && seen_syms.insert(clean.to_string()) {
            symbols.push(clean.to_string());
        }
    }

    // Also scan plain whitespace-delimited tokens for explicit file paths.
    for raw_tok in text.split(|c: char| {
        c.is_whitespace() || matches!(c, '`' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '"' | '\'' | '，' | '。' | '：' | '；' | '（' | '）')
    }) {
        let trimmed = raw_tok
            .split('#')
            .next()
            .unwrap_or(raw_tok)
            .trim_matches(|c: char| matches!(c, ':' | '.' | '`'));
        let stripped = if raw_tok.starts_with('.') {
            raw_tok.split('#').next().unwrap_or(raw_tok).trim_end_matches(':')
        } else {
            trimmed
        };
        if looks_like_file_candidate(stripped) {
            if let Some(norm) = normalize_rel_path(stripped) {
                if seen_files.insert(norm.clone()) {
                    files.push(norm);
                }
            }
        }
    }

    (files, symbols)
}

fn build_filename_index(repo_root: &Path) -> std::collections::HashMap<String, Vec<String>> {
    let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0usize;

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_WALK_ENTRIES {
                return map;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if ft.is_dir() {
                if IGNORED_DIRS.iter().any(|ig| *ig == name_str.as_ref()) {
                    continue;
                }
                stack.push(path);
            } else if ft.is_file() {
                if let Ok(rel) = path.strip_prefix(repo_root) {
                    let norm = rel.to_string_lossy().replace('\\', "/");
                    map.entry(name_str.into_owned()).or_default().push(norm);
                }
            }
        }
    }

    map
}

fn dedupe_and_cap_anchors(anchors: Vec<MemoryAnchor>) -> Vec<MemoryAnchor> {
    let mut by_path: std::collections::BTreeMap<String, Option<String>> =
        std::collections::BTreeMap::new();
    for a in anchors {
        match by_path.get(&a.path) {
            None => {
                by_path.insert(a.path, a.symbol);
            }
            Some(None) if a.symbol.is_some() => {
                by_path.insert(a.path, a.symbol);
            }
            _ => {}
        }
    }

    let mut out: Vec<MemoryAnchor> = by_path
        .into_iter()
        .map(|(path, symbol)| MemoryAnchor { path, symbol })
        .collect();
    out.sort_by(|a, b| {
        b.symbol
            .is_some()
            .cmp(&a.symbol.is_some())
            .then_with(|| b.path.matches('/').count().cmp(&a.path.matches('/').count()))
            .then_with(|| a.path.cmp(&b.path))
    });
    out.truncate(MAX_CARD_ANCHORS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_anchor_spec_handles_path_and_symbol() {
        assert_eq!(
            parse_anchor_spec("crates/memory-core/src/watcher.rs:.live-signal"),
            Some(MemoryAnchor {
                path: "crates/memory-core/src/watcher.rs".into(),
                symbol: Some(".live-signal".into()),
            })
        );
        assert_eq!(
            parse_anchor_spec("./crates\\memory-core\\src\\db.rs"),
            Some(MemoryAnchor {
                path: "crates/memory-core/src/db.rs".into(),
                symbol: None,
            })
        );
        assert_eq!(parse_anchor_spec("../secret.rs"), None);
        assert_eq!(parse_anchor_spec("/etc/passwd"), None);
    }

    #[test]
    fn find_git_worktree_root_handles_dot_git_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let wt = dir.path().join("wt");
        let nested = wt.join("crates/core/src");
        fs::create_dir_all(&nested).unwrap();
        fs::write(wt.join(".git"), "gitdir: /repo/.git/worktrees/wt\n").unwrap();
        assert_eq!(find_git_worktree_root(&nested), Some(wt));
    }
}
