use std::path::Path;

use walkdir::WalkDir;

use crate::adapters::qwen_work::parse_local_chat_json;
use crate::adapters::{apply_batch_stats, file_mtime_and_size, save_file_watermark, should_skip_file};
use crate::db::MemoryDb;
use crate::error::Result;
use crate::models::AdapterSyncStats;

/// Sync Grok Bot exported JSON conversations from `<exports_dir>/**/*.json`.
pub fn sync_grok_bot(db: &MemoryDb, exports_dir: &Path) -> Result<AdapterSyncStats> {
    let mut stats = AdapterSyncStats {
        source: "grok_bot".to_string(),
        ..Default::default()
    };
    if !exports_dir.exists() {
        return Ok(stats);
    }

    for entry in WalkDir::new(exports_dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !lower.ends_with(".json") {
            continue;
        }
        stats.files_scanned += 1;
        let Some((mtime, size)) = file_mtime_and_size(path) else {
            continue;
        };
        let source_key = format!("grok_bot:{}", path.display());
        if should_skip_file(db, &source_key, mtime, size).is_some() {
            stats.files_skipped += 1;
            continue;
        }

        match parse_local_chat_json(path, "grok_bot", "grok") {
            Ok(events) => {
                if !events.is_empty() {
                    apply_batch_stats(db, &events, &mut stats)?;
                }
                save_file_watermark(db, &source_key, "grok_bot", path, mtime, size, size, 0)?;
            }
            Err(e) => {
                stats.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }

    Ok(stats)
}
