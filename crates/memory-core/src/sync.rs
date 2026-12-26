use std::path::Path;
use std::time::Instant;

use crate::adapters::{
    antigravity, claude, codex, cursor, dsh, gemini_cli, generic, grok_bot, hermes, opencode,
    pi_omp, qwen_work, trae_cn, workbuddy, zcode, AdapterRoots,
};
use crate::config::AppConfig;
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::{AdapterSyncStats, SourceKind, SyncReport};
use crate::text::now_iso_and_epoch;

/// Run incremental watermark sync across all built-in adapters plus registered generic sources.
/// Respects `config.privacy_paused`: when paused, returns immediately with `paused = true`.
pub fn sync_all(db: &MemoryDb, roots: &AdapterRoots, config: &AppConfig) -> Result<SyncReport> {
    let start = Instant::now();
    if config.privacy_paused {
        return Ok(SyncReport {
            paused: true,
            total_inserted: 0,
            total_ignored: 0,
            duration_ms: start.elapsed().as_millis() as u64,
            adapters: Vec::new(),
            finished_at: now_iso_and_epoch().0,
        });
    }

    let mut adapters = Vec::new();
    for kind in SourceKind::all_builtin() {
        adapters.push(sync_source_inner(db, roots, *kind)?);
    }

    // Sync DB-registered generic sources
    if let Ok(reg_sources) = db.list_registered_sources() {
        for rs in reg_sources {
            if !rs.enabled {
                continue;
            }
            let st = generic::sync_generic_path(db, &rs.name, Path::new(&rs.path))?;
            let _ = db.mark_registered_source_synced(&rs.id, st.events_inserted);
            adapters.push(st);
        }
    }

    // Also sync config-listed custom sources (if not already registered in DB)
    for cs in &config.registered_sources {
        if !cs.enabled {
            continue;
        }
        let st = generic::sync_generic_path(db, &cs.name, Path::new(&cs.path))?;
        adapters.push(st);
    }

    let _ = db.reconcile_session_projects();
    let _ = crate::native_memories::sync_native_memories(db, &roots.native_memories);

    let total_inserted = adapters.iter().map(|a| a.events_inserted).sum();
    let total_ignored = adapters.iter().map(|a| a.events_ignored).sum();

    Ok(SyncReport {
        paused: false,
        total_inserted,
        total_ignored,
        duration_ms: start.elapsed().as_millis() as u64,
        adapters,
        finished_at: now_iso_and_epoch().0,
    })
}

/// Sync a single built-in source kind, respecting `config.privacy_paused`.
pub fn sync_source(
    db: &MemoryDb,
    roots: &AdapterRoots,
    kind: SourceKind,
    config: &AppConfig,
) -> Result<AdapterSyncStats> {
    if config.privacy_paused {
        return Ok(AdapterSyncStats {
            source: kind.as_str().to_string(),
            warnings: vec!["sync paused by privacy setting".to_string()],
            ..Default::default()
        });
    }
    sync_source_inner(db, roots, kind)
}

fn sync_source_inner(
    db: &MemoryDb,
    roots: &AdapterRoots,
    kind: SourceKind,
) -> Result<AdapterSyncStats> {
    match kind {
        SourceKind::Claude => claude::sync_claude(db, &roots.claude_projects_dir),
        SourceKind::Codex => codex::sync_codex_dirs(
            db,
            &[
                roots.codex_sessions_dir.as_path(),
                roots.codex_archived_sessions_dir.as_path(),
            ],
        ),
        SourceKind::Dsh => dsh::sync_dsh(db, &roots.dsh_sessions_dir),
        SourceKind::Opencode => {
            opencode::sync_opencode_all(db, &roots.opencode_db_path, &roots.opencode_storage_dir)
        }
        SourceKind::Antigravity => {
            let mut dirs = vec![roots.antigravity_sessions_dir.as_path()];
            for d in &roots.antigravity_extra_dirs {
                dirs.push(d.as_path());
            }
            antigravity::sync_antigravity_dirs(db, &dirs)
        }
        SourceKind::Zcode => {
            zcode::sync_zcode(db, &roots.zcode_db_path, &roots.zcode_sessions_dir)
        }
        SourceKind::Cursor => cursor::sync_cursor(db, &roots.cursor_workspace_storage_dir),
        SourceKind::GeminiCli => gemini_cli::sync_gemini_cli(db, &roots.gemini_cli_dir),
        SourceKind::Workbuddy => workbuddy::sync_workbuddy(db, &roots.workbuddy_projects_dir),
        SourceKind::Hermes => hermes::sync_hermes(db, &roots.hermes_db_path),
        SourceKind::Pi => pi_omp::sync_pi(db, &roots.pi_sessions_dir),
        SourceKind::Omp => pi_omp::sync_omp(db, &roots.omp_sessions_dir),
        SourceKind::QwenWork => qwen_work::sync_qwen_work(db, &roots.qwen_work_dirs),
        SourceKind::TraeCn => trae_cn::sync_trae_cn(db, &roots.trae_cn_capture_dirs),
        SourceKind::GrokBot => grok_bot::sync_grok_bot(db, &roots.grok_bot_exports_dir),
        SourceKind::Generic | SourceKind::Manual => Ok(AdapterSyncStats {
            source: kind.as_str().to_string(),
            ..Default::default()
        }),
    }
}
