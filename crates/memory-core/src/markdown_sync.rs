use std::fs;
use std::path::Path;

use crate::config::{atomic_write, backup_file};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::memory_mgr::{get_project_context, list_memories};
use crate::models::MarkdownSyncReport;
use crate::redact::redact_secrets;
use crate::text::slugify;

/// Sync project context into `<repo_dir>/.ai-memory/{L0.md, HANDOFF.md, L1-index.md, cards/*.md}`.
/// Redacts secrets before writing and backs up any overwritten files into `backups_dir`.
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
    let all_active_l1 =
        list_memories(db, Some("project"), Some(project), Some("l1"), Some("active"))?;

    let mut files_written = Vec::new();
    let mut backups_created = Vec::new();

    let mut write_file_with_backup = |path: &Path, content: &str, label: &str| -> Result<()> {
        if let Some(bak) = backup_file(path, backups_dir, label)? {
            backups_created.push(bak.to_string_lossy().into_owned());
        }
        let clean = redact_secrets(content);
        atomic_write(path, clean.as_bytes())?;
        files_written.push(path.to_string_lossy().into_owned());
        Ok(())
    };

    // L0.md
    let mut l0_md = format!("# {project} — Project Brief (L0)\n\n");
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
    if let Some(ref ho) = ctx.active_handoff {
        write_file_with_backup(
            &mem_dir.join("HANDOFF.md"),
            &ho.content_md,
            &format!("{project}-HANDOFF"),
        )?;
    }

    // L1-index.md + cards/*.md
    let mut index_md = format!("# {project} — Knowledge Cards Index (L1)\n\n");
    if all_active_l1.is_empty() {
        index_md.push_str("_No active knowledge cards yet._\n");
    } else {
        for card in &all_active_l1 {
            let slug = slugify(&card.title);
            let file_name = format!("{slug}.md");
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
                &format!("{project}-card-{slug}"),
            )?;
        }
    }
    write_file_with_backup(
        &mem_dir.join("L1-index.md"),
        &index_md,
        &format!("{project}-L1-index"),
    )?;

    Ok(MarkdownSyncReport {
        repo_dir: repo_dir.to_string_lossy().into_owned(),
        files_written,
        backups_created,
        card_count: all_active_l1.len(),
    })
}

/// Return true if `<project_path>/.ai-memory/L0.md` exists (static file sync, untracked by call telemetry).
pub fn has_static_ai_memory_sync(project_path: &str) -> bool {
    let trimmed = project_path.trim();
    !trimmed.is_empty() && Path::new(trimmed).join(".ai-memory/L0.md").is_file()
}
