use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::config::{atomic_write, backup_file};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::memory_mgr::{get_project_context, list_memories};
use crate::models::MarkdownSyncReport;
use crate::redact::redact_secrets_cow;
use crate::text::{fnv1a_64, slugify};

const L0_GUARDRAIL_CALLOUT: &str =
    "> 以下记忆为历史工作参考，可能随代码演进过期；如与当前仓库代码或 git 状态冲突，请以当前代码为准。";

/// Sync project context into `<repo_dir>/.ai-memory/{L0.md, HANDOFF.md, L1-index.md, cards/*.md}`.
/// Redacts secrets before writing, skips redundant backups/rewrites when content is byte-identical,
/// and backs up any overwritten or pruned files into `backups_dir`.
pub fn sync_project_markdown(
    db: &MemoryDb,
    project: &str,
    repo_dir: &Path,
    backups_dir: &Path,
) -> Result<MarkdownSyncReport> {
    let mem_dir = repo_dir.join(".ai-memory");
    let cards_dir = mem_dir.join("cards");
    fs::create_dir_all(&cards_dir)?;

    let ctx = get_project_context(db, project, 100_000)?;
    let all_active_l1 = if ctx.truncated_cards == 0 && ctx.cold_cards_count == 0 {
        ctx.l1_cards.clone()
    } else {
        list_memories(db, Some("project"), Some(project), Some("l1"), Some("active"))?
    };

    let mut files_written = Vec::new();
    let mut backups_created = Vec::new();

    let mut write_file_with_backup = |path: &Path, content: &str, label: &str| -> Result<()> {
        let clean = redact_secrets_cow(content);
        if let Some(bak) = backup_file(path, backups_dir, label)? {
            backups_created.push(bak.to_string_lossy().into_owned());
        }
        atomic_write(path, clean.as_bytes())?;
        files_written.push(path.to_string_lossy().into_owned());
        Ok(())
    };

    // L0.md
    let mut l0_md = format!("{L0_GUARDRAIL_CALLOUT}\n\n# {project} — Project Brief (L0)\n\n");
    if let Some(ref l0) = ctx.l0_summary {
        l0_md.push_str(l0.body.trim());
        l0_md.push('\n');
    } else {
        l0_md.push_str("_No project brief saved yet._\n");
    }
    if !ctx.global_preferences.is_empty() {
        l0_md.push_str("\n## Global Preferences\n\n");
        for g in &ctx.global_preferences {
            l0_md.push_str(&format!("- **{}**: {}\n", g.title, g.summary));
        }
    }
    write_file_with_backup(&mem_dir.join("L0.md"), &l0_md, &format!("{project}-L0"))?;

    // HANDOFF.md
    let handoff_path = mem_dir.join("HANDOFF.md");
    if let Some(ref ho) = ctx.active_handoff {
        write_file_with_backup(
            &handoff_path,
            &ho.content_md,
            &format!("{project}-HANDOFF"),
        )?;
    }

    // L1-index.md + cards/*.md
    let mut active_file_names: HashSet<String> = HashSet::with_capacity(all_active_l1.len());
    let mut index_md = format!("# {project} — Knowledge Cards Index (L1)\n\n");
    if all_active_l1.is_empty() {
        index_md.push_str("_No active knowledge cards yet._\n");
    } else {
        for card in &all_active_l1 {
            let slug = slugify(&card.title);
            let short_id = card_short_id(&card.id);
            let file_name = format!("{slug}-{short_id}.md");
            active_file_names.insert(file_name.clone());
            index_md.push_str(&format!(
                "- [{}](cards/{}) — `{}` ({})\n",
                card.title, file_name, card.kind, card.summary
            ));
            let card_md = format!(
                "---\nid: {}\nkind: {}\nscope: {}\nupdated_at: {}\n---\n\n# {}\n\n{}\n",
                card.id, card.kind, card.scope, card.updated_at, card.title, card.body.trim()
            );
            write_file_with_backup(
                &cards_dir.join(&file_name),
                &card_md,
                &format!("{project}-card-{slug}-{short_id}"),
            )?;
        }
    }
    write_file_with_backup(
        &mem_dir.join("L1-index.md"),
        &index_md,
        &format!("{project}-L1-index"),
    )?;
    drop(write_file_with_backup);

    // Remove stale HANDOFF.md once no active handoff remains (backup first).
    if ctx.active_handoff.is_none() && handoff_path.is_file() {
        if let Some(bak) =
            backup_file(&handoff_path, backups_dir, &format!("{project}-HANDOFF-stale"))?
        {
            backups_created.push(bak.to_string_lossy().into_owned());
        }
        fs::remove_file(&handoff_path)?;
    }

    // Prune stale managed cards/*.md files whose frontmatter id is no longer active.
    let active_ids: HashSet<&str> = all_active_l1.iter().map(|c| c.id.as_str()).collect();
    let mut card_paths: Vec<_> = fs::read_dir(&cards_dir)?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    card_paths.sort();
    for path in card_paths {
        if !path.is_file() {
            continue;
        }
        let is_md = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("md"))
            .unwrap_or(false);
        if !is_md {
            continue;
        }
        if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| active_file_names.contains(n))
        {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let Some(managed_id) = extract_managed_card_id(&content) else {
            continue;
        };
        if !active_ids.contains(managed_id.as_str()) {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("card");
            if let Some(bak) =
                backup_file(&path, backups_dir, &format!("{project}-card-stale-{stem}"))?
            {
                backups_created.push(bak.to_string_lossy().into_owned());
            }
            fs::remove_file(&path)?;
        }
    }

    Ok(MarkdownSyncReport {
        repo_dir: repo_dir.to_string_lossy().into_owned(),
        files_written,
        backups_created,
        card_count: all_active_l1.len(),
    })
}

fn card_short_id(id: &str) -> String {
    let short: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    if short.is_empty() {
        format!("{:08x}", fnv1a_64(id.as_bytes()))
    } else {
        short
    }
}

fn extract_managed_card_id(content: &str) -> Option<String> {
    let s = content.strip_prefix('\u{feff}').unwrap_or(content);
    let after_open = s
        .strip_prefix("---\n")
        .or_else(|| s.strip_prefix("---\r\n"))?;
    let mut lines = after_open.lines();
    let id_line = lines.next()?;
    let id = id_line.strip_prefix("id: ")?.trim();
    if id.is_empty() {
        return None;
    }
    if lines.any(|l| l.trim() == "---") {
        Some(id.to_string())
    } else {
        None
    }
}

/// Return true if `<project_path>/.ai-memory/L0.md` exists (static file sync, untracked by call telemetry).
pub fn has_static_ai_memory_sync(project_path: &str) -> bool {
    let trimmed = project_path.trim();
    !trimmed.is_empty() && Path::new(trimmed).join(".ai-memory/L0.md").is_file()
}
