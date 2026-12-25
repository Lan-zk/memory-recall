use std::path::Path;
use std::time::Instant;

use crate::adapters::{antigravity, claude, codex, dsh, generic, opencode, zcode, AdapterRoots};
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
        SourceKind::Codex => codex::sync_codex(db, &roots.codex_sessions_dir),
        SourceKind::Dsh => dsh::sync_dsh(db, &roots.dsh_sessions_dir),
        SourceKind::Opencode => opencode::sync_opencode(db, &roots.opencode_db_path),
        SourceKind::Antigravity => antigravity::sync_antigravity(db, &roots.antigravity_sessions_dir),
        SourceKind::Zcode => {
            zcode::sync_zcode(db, &roots.zcode_db_path, &roots.zcode_sessions_dir)
        }
        SourceKind::Generic | SourceKind::Manual => Ok(AdapterSyncStats {
            source: kind.as_str().to_string(),
            ..Default::default()
        }),
    }
}
