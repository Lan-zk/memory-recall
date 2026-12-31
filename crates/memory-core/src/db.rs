use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::adapters::antigravity::{
    is_hex_session_root_id, load_conversation_summaries, sibling_summary_db_path,
    ConversationSummaryMeta,
};
use crate::adapters::finalize_project;
use crate::config::{backup_file, MemoryHome};
use crate::error::{MemoryError, Result};
use crate::models::{
    AgentCacheUsage, CacheEventRecord, CacheFlowEdge, CacheTelemetrySummary, DailyCachePoint,
    EventRecord, HourlyCacheBucket, McpTraceRecord, NewCacheEvent, NewEvent, OverviewStats,
    ProjectSummary, RegisteredSourceRecord, SearchHit, SearchQuery, SessionDetail, SessionFilter,
    SessionRecord, SourceKind, SourceStats, TierHitStats, WatermarkRecord,
};
use crate::text::{
    canonical_project_from_path, is_subagent_session_id, now_iso_and_epoch, snippet_around,
    truncate_chars,
    ORCA_BOTS_GROUP_FILTER,
};
use crate::tokenizer::{build_fts_query, tokenize_for_fts};

/// Lightweight sibling marker file touched after live-visible DB writes so OS file watchers
/// (especially Windows `ReadDirectoryChangesW` where SQLite WAL mmap writes can lag) wake immediately.
pub const LIVE_SIGNAL_FILE_NAME: &str = ".live-signal";

const SCHEMA_VERSION: i64 = 1;

pub struct MemoryDb {
    conn: Connection,
    path: Option<PathBuf>,
}

impl MemoryDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path)?;
        let db = Self {
            conn,
            path: Some(path),
        };
        db.init_pragmas_and_schema()?;
        Ok(db)
    }

    pub fn open_home(home: &MemoryHome) -> Result<Self> {
        home.ensure_dirs()?;
        let db = Self::open(home.db_path())?;
        let fp = db.reconcile_fingerprint()?;
        if db.get_meta("reconcile_state")?.as_deref() != Some(fp.as_str()) {
            let _ = db.reconcile_session_projects();
        }
        Ok(db)
    }

    pub(crate) fn get_meta(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM db_meta WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO db_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    fn reconcile_fingerprint(&self) -> Result<String> {
        let max_eid: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM events", [], |r| r.get(0))?;
        let (sess_cnt, max_ts): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(MAX(last_ts_epoch), 0) FROM sessions",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(format!("{SCHEMA_VERSION}:{max_eid}:{sess_cnt}:{max_ts}"))
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn, path: None };
        db.init_pragmas_and_schema()?;
        Ok(db)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn touch_live_signal(&self, token: i64) {
        let Some(parent) = self.path.as_deref().and_then(|p| p.parent()) else {
            return;
        };
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let _ = std::fs::write(
            parent.join(LIVE_SIGNAL_FILE_NAME),
            format!("{token}:{nanos}").as_bytes(),
        );
    }

    fn init_pragmas_and_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;
             PRAGMA cache_size = -16000;
             PRAGMA temp_store = MEMORY;",
        )?;

        let current_ver: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap_or(0);
        if current_ver == SCHEMA_VERSION {
            return Ok(());
        }

        self.conn.execute_batch("PRAGMA journal_mode = WAL;")?;

        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS db_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                event_uid TEXT NOT NULL UNIQUE,
                source TEXT NOT NULL,
                session_id TEXT NOT NULL,
                project TEXT NOT NULL,
                project_path TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                raw_tool_summary TEXT NOT NULL DEFAULT '',
                ts TEXT NOT NULL,
                ts_epoch INTEGER NOT NULL,
                search_text TEXT NOT NULL,
                search_title TEXT NOT NULL,
                meta_json TEXT NOT NULL DEFAULT '{}'
            );

            CREATE INDEX IF NOT EXISTS idx_events_session ON events(session_id, ts_epoch, id);
            CREATE INDEX IF NOT EXISTS idx_events_project_ts ON events(project, ts_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_events_project_id ON events(project, id);
            CREATE INDEX IF NOT EXISTS idx_events_source_ts ON events(source, ts_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_events_ts ON events(ts_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_events_agy_legacy_tools
                ON events(session_id)
                WHERE source = 'antigravity' AND role = 'assistant' AND LTRIM(content) LIKE '[tools:%';

            CREATE VIRTUAL TABLE IF NOT EXISTS events_fts USING fts5(
                search_text,
                search_title,
                project,
                content='events',
                content_rowid='id',
                tokenize='unicode61 remove_diacritics 2'
            );

            CREATE TRIGGER IF NOT EXISTS events_ai AFTER INSERT ON events BEGIN
                INSERT INTO events_fts(rowid, search_text, search_title, project)
                VALUES (new.id, new.search_text, new.search_title, new.project);
            END;

            CREATE TRIGGER IF NOT EXISTS events_ad AFTER DELETE ON events BEGIN
                INSERT INTO events_fts(events_fts, rowid, search_text, search_title, project)
                VALUES ('delete', old.id, old.search_text, old.search_title, old.project);
            END;

            CREATE TRIGGER IF NOT EXISTS events_au AFTER UPDATE ON events BEGIN
                INSERT INTO events_fts(events_fts, rowid, search_text, search_title, project)
                VALUES ('delete', old.id, old.search_text, old.search_title, old.project);
                INSERT INTO events_fts(rowid, search_text, search_title, project)
                VALUES (new.id, new.search_text, new.search_title, new.project);
            END;

            CREATE TABLE IF NOT EXISTS sessions (
                session_id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                project TEXT NOT NULL,
                project_path TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                summary TEXT NOT NULL DEFAULT '',
                first_ts TEXT NOT NULL,
                last_ts TEXT NOT NULL,
                last_ts_epoch INTEGER NOT NULL,
                turn_count INTEGER NOT NULL DEFAULT 0,
                event_count INTEGER NOT NULL DEFAULT 0,
                is_starred INTEGER NOT NULL DEFAULT 0,
                is_private INTEGER NOT NULL DEFAULT 0,
                origin_path TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                is_subagent INTEGER NOT NULL DEFAULT 0,
                parent_session_id TEXT NOT NULL DEFAULT '',
                handoff_state TEXT NOT NULL DEFAULT 'normal',
                has_human_turns INTEGER NOT NULL DEFAULT 1
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_last_ts ON sessions(last_ts_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_sessions_project ON sessions(project, last_ts_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_sessions_source ON sessions(source, last_ts_epoch DESC);

            CREATE TABLE IF NOT EXISTS watermarks (
                source_key TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                path TEXT NOT NULL,
                mtime INTEGER NOT NULL DEFAULT 0,
                size INTEGER NOT NULL DEFAULT 0,
                byte_offset INTEGER NOT NULL DEFAULT 0,
                last_rowid INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS memories (
                id TEXT PRIMARY KEY,
                scope TEXT NOT NULL DEFAULT 'project',
                project TEXT NOT NULL DEFAULT '',
                tier TEXT NOT NULL DEFAULT 'l1',
                kind TEXT NOT NULL DEFAULT 'decision',
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'pending',
                conflict_with_id TEXT,
                auto_load INTEGER NOT NULL DEFAULT 0,
                source_session_id TEXT,
                source_event_id INTEGER,
                source_agent TEXT,
                token_estimate INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                invalidated_at TEXT,
                anchors_json TEXT NOT NULL DEFAULT '[]',
                superseded_by_id TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_memories_scope_proj ON memories(scope, project, status, updated_at DESC);

            CREATE TABLE IF NOT EXISTS handoffs (
                id TEXT PRIMARY KEY,
                project TEXT NOT NULL,
                title TEXT NOT NULL,
                mode TEXT NOT NULL DEFAULT 'selective_handoff',
                target_agent TEXT NOT NULL,
                source_session_ids_json TEXT NOT NULL DEFAULT '[]',
                selected_memory_ids_json TEXT NOT NULL DEFAULT '[]',
                content_md TEXT NOT NULL,
                resume_command TEXT NOT NULL DEFAULT '',
                backup_path TEXT,
                is_active_next INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_handoffs_project ON handoffs(project, is_active_next DESC, created_at DESC);

            CREATE TABLE IF NOT EXISTS registered_sources (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                path TEXT NOT NULL UNIQUE,
                format TEXT NOT NULL DEFAULT 'jsonl',
                enabled INTEGER NOT NULL DEFAULT 1,
                last_synced_at TEXT,
                event_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS mcp_traces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                tool_name TEXT NOT NULL,
                project TEXT,
                args_json TEXT NOT NULL DEFAULT '{}',
                result_summary TEXT NOT NULL DEFAULT '',
                duration_ms INTEGER NOT NULL DEFAULT 0,
                is_error INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_mcp_traces_created ON mcp_traces(id DESC);

            CREATE TABLE IF NOT EXISTS native_memories (
                id TEXT PRIMARY KEY,
                source_agent TEXT NOT NULL,
                scope TEXT NOT NULL DEFAULT 'project',
                project TEXT NOT NULL DEFAULT '',
                project_path TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL DEFAULT 'fact',
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                origin_path TEXT NOT NULL,
                section_key TEXT NOT NULL DEFAULT '',
                origin_session_id TEXT,
                file_mtime INTEGER NOT NULL DEFAULT 0,
                token_estimate INTEGER NOT NULL DEFAULT 0,
                adopted_memory_id TEXT,
                dismissed INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_native_memories_lookup
                ON native_memories(scope, project, source_agent, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_native_memories_origin
                ON native_memories(origin_path);

            CREATE TABLE IF NOT EXISTS organize_watermarks (
                project TEXT PRIMARY KEY,
                last_event_id INTEGER NOT NULL DEFAULT 0,
                last_event_epoch INTEGER NOT NULL DEFAULT 0,
                last_native_mtime INTEGER NOT NULL DEFAULT 0,
                last_run_at TEXT NOT NULL DEFAULT '',
                last_run_epoch INTEGER NOT NULL DEFAULT 0,
                last_status TEXT NOT NULL DEFAULT '',
                consecutive_failures INTEGER NOT NULL DEFAULT 0,
                next_retry_epoch INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS organize_runs (
                id TEXT PRIMARY KEY,
                project TEXT NOT NULL,
                trigger TEXT NOT NULL DEFAULT 'manual',
                agent_id TEXT NOT NULL,
                model TEXT NOT NULL DEFAULT '',
                effort TEXT NOT NULL DEFAULT '',
                events_consumed INTEGER NOT NULL DEFAULT 0,
                native_memories_consumed INTEGER NOT NULL DEFAULT 0,
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0,
                cards_applied INTEGER NOT NULL DEFAULT 0,
                cards_conflicted INTEGER NOT NULL DEFAULT 0,
                obsolete_marked INTEGER NOT NULL DEFAULT 0,
                brief_updated INTEGER NOT NULL DEFAULT 0,
                previous_brief TEXT,
                applied_brief TEXT,
                status TEXT NOT NULL DEFAULT 'ok',
                error_message TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                created_epoch INTEGER NOT NULL,
                l1_snapshot_json TEXT NOT NULL DEFAULT ''
            );

            CREATE INDEX IF NOT EXISTS idx_organize_runs_created
                ON organize_runs(created_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_organize_runs_project
                ON organize_runs(project, created_epoch DESC);

            CREATE TABLE IF NOT EXISTS cache_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                tier TEXT NOT NULL,
                channel TEXT NOT NULL,
                agent TEXT NOT NULL DEFAULT '',
                project TEXT NOT NULL DEFAULT '',
                session_id TEXT NOT NULL DEFAULT '',
                session_title TEXT NOT NULL DEFAULT '',
                operation TEXT NOT NULL DEFAULT 'read',
                action TEXT NOT NULL,
                hit INTEGER NOT NULL DEFAULT 0,
                items_returned INTEGER NOT NULL DEFAULT 0,
                tokens_served INTEGER NOT NULL DEFAULT 0,
                latency_ms INTEGER NOT NULL DEFAULT 0,
                detail TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                created_epoch INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_cache_events_epoch
                ON cache_events(created_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_cache_events_tier_epoch
                ON cache_events(tier, created_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_cache_events_agent_epoch
                ON cache_events(agent, created_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_cache_events_project_epoch
                ON cache_events(project, created_epoch DESC);
            ",
        )?;

        // Idempotent migration for existing databases created before route/operation columns.
        let mut col_stmt = self.conn.prepare("PRAGMA table_info(cache_events)")?;
        let existing_cols: BTreeSet<String> = col_stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        drop(col_stmt);
        for (col, ddl) in [
            (
                "session_id",
                "ALTER TABLE cache_events ADD COLUMN session_id TEXT NOT NULL DEFAULT ''",
            ),
            (
                "session_title",
                "ALTER TABLE cache_events ADD COLUMN session_title TEXT NOT NULL DEFAULT ''",
            ),
            (
                "operation",
                "ALTER TABLE cache_events ADD COLUMN operation TEXT NOT NULL DEFAULT 'read'",
            ),
        ] {
            if !existing_cols.contains(col) {
                self.conn.execute(ddl, [])?;
            }
        }

        // Idempotent migration for existing databases created before session intelligence columns.
        let mut sess_col_stmt = self.conn.prepare("PRAGMA table_info(sessions)")?;
        let existing_sess_cols: BTreeSet<String> = sess_col_stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        drop(sess_col_stmt);
        for (col, ddl) in [
            (
                "is_subagent",
                "ALTER TABLE sessions ADD COLUMN is_subagent INTEGER NOT NULL DEFAULT 0",
            ),
            (
                "parent_session_id",
                "ALTER TABLE sessions ADD COLUMN parent_session_id TEXT NOT NULL DEFAULT ''",
            ),
            (
                "handoff_state",
                "ALTER TABLE sessions ADD COLUMN handoff_state TEXT NOT NULL DEFAULT 'normal'",
            ),
            (
                "has_human_turns",
                "ALTER TABLE sessions ADD COLUMN has_human_turns INTEGER NOT NULL DEFAULT 1",
            ),
        ] {
            if !existing_sess_cols.contains(col) {
                self.conn.execute(ddl, [])?;
            }
        }
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_sessions_handoff
             ON sessions(is_subagent, has_human_turns, is_starred DESC, last_ts_epoch DESC)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_sessions_interrupted
             ON sessions(session_id, last_ts_epoch)
             WHERE handoff_state = 'interrupted'",
            [],
        )?;

        // Repair existing rows synced before subagent ID detection existed.
        let _ = self.conn.execute(
            "UPDATE sessions SET is_subagent = 1
             WHERE is_subagent = 0 AND (
                session_id LIKE 'sess_subagent_%'
                OR session_id LIKE 'agent-%'
                OR session_id LIKE '%:sess_subagent_%'
                OR session_id LIKE '%:agent-%'
             )",
            [],
        );

        // Idempotent migration for organize_runs snapshot rollback column.
        let mut org_col_stmt = self.conn.prepare("PRAGMA table_info(organize_runs)")?;
        let existing_org_cols: BTreeSet<String> = org_col_stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        drop(org_col_stmt);
        if !existing_org_cols.contains("l1_snapshot_json") {
            self.conn.execute(
                "ALTER TABLE organize_runs ADD COLUMN l1_snapshot_json TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }

        // Idempotent migration for code-anchor grounding and single-active supersession columns.
        let mut mem_col_stmt = self.conn.prepare("PRAGMA table_info(memories)")?;
        let existing_mem_cols: BTreeSet<String> = mem_col_stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        drop(mem_col_stmt);
        for (col, ddl) in [
            (
                "anchors_json",
                "ALTER TABLE memories ADD COLUMN anchors_json TEXT NOT NULL DEFAULT '[]'",
            ),
            (
                "superseded_by_id",
                "ALTER TABLE memories ADD COLUMN superseded_by_id TEXT",
            ),
        ] {
            if !existing_mem_cols.contains(col) {
                self.conn.execute(ddl, [])?;
            }
        }
        self.conn
            .pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(())
    }

    /// Insert a single event via `INSERT OR IGNORE`, returning `true` if newly inserted.
    pub fn insert_event(&self, ev: &NewEvent) -> Result<bool> {
        let search_text = if ev.raw_tool_summary.is_empty() {
            tokenize_for_fts(&ev.content)
        } else {
            tokenize_for_fts(&format!("{} {}", ev.content, ev.raw_tool_summary))
        };
        let search_title = tokenize_for_fts(&ev.title);

        let rows = self.conn.execute(
            "INSERT OR IGNORE INTO events (
                event_uid, source, session_id, project, project_path, title, role,
                content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                ev.event_uid,
                ev.source,
                ev.session_id,
                ev.project,
                ev.project_path,
                ev.title,
                ev.role,
                ev.content,
                ev.raw_tool_summary,
                ev.ts,
                ev.ts_epoch,
                search_text,
                search_title,
                ev.meta_json,
            ],
        )?;
        if rows > 0 {
            self.touch_live_signal(rows as i64);
        }
        Ok(rows > 0)
    }

    /// Batch-insert events inside a single transaction and refresh affected session rollups.
    /// Checks `event_uid` existence before redacting/FTS-tokenizing duplicates, and namespaces
    /// cross-source `session_id` collisions to prevent merging unrelated sessions.
    /// Returns `(inserted_count, ignored_count)`.
    pub fn insert_events_batch(&self, events: &[NewEvent]) -> Result<(usize, usize)> {
        self.insert_events_and_watermarks(events, &[])
    }

    /// Atomically batch-insert events, refresh touched session rollups, and upsert watermarks
    /// in a single SQLite transaction (touching `.live-signal` at most once).
    pub fn insert_events_and_watermarks(
        &self,
        events: &[NewEvent],
        watermarks: &[WatermarkRecord],
    ) -> Result<(usize, usize)> {
        if events.is_empty() && watermarks.is_empty() {
            return Ok((0, 0));
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut inserted = 0usize;
        let mut ignored = 0usize;
        let mut touched_sessions: BTreeSet<(String, String)> = BTreeSet::new();
        let mut session_sources: HashMap<String, String> = HashMap::new();
        let mut in_batch_seen: HashSet<&str> = HashSet::with_capacity(events.len());

        if !events.is_empty() {
            let mut exists_stmt =
                tx.prepare_cached("SELECT 1 FROM events WHERE event_uid = ?1")?;
            let mut sess_src_stmt =
                tx.prepare_cached("SELECT source FROM sessions WHERE session_id = ?1")?;
            let mut stmt = tx.prepare_cached(
                "INSERT OR IGNORE INTO events (
                    event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;

            for ev in events {
                if !in_batch_seen.insert(ev.event_uid.as_str()) {
                    ignored += 1;
                    continue;
                }
                let already_exists = exists_stmt
                    .query_row(params![ev.event_uid], |_| Ok(()))
                    .optional()?
                    .is_some();
                if already_exists {
                    ignored += 1;
                    continue;
                }

                let known_source = if let Some(s) = session_sources.get(&ev.session_id) {
                    Some(s.clone())
                } else {
                    let db_src: Option<String> = sess_src_stmt
                        .query_row(params![ev.session_id], |row| row.get(0))
                        .optional()?;
                    if let Some(ref s) = db_src {
                        session_sources.insert(ev.session_id.clone(), s.clone());
                    }
                    db_src
                };

                let effective_sid = match known_source {
                    Some(ref existing_source) if existing_source != &ev.source => {
                        format!("{}:{}", ev.source, ev.session_id)
                    }
                    Some(_) => ev.session_id.clone(),
                    None => {
                        session_sources.insert(ev.session_id.clone(), ev.source.clone());
                        ev.session_id.clone()
                    }
                };

                let safe_content = crate::redact::redact_secrets_cow(&ev.content);
                let safe_title = crate::redact::redact_secrets_cow(&ev.title);
                let safe_tool_summary = crate::redact::redact_secrets_cow(&ev.raw_tool_summary);
                let search_text = if safe_tool_summary.is_empty() {
                    tokenize_for_fts(&safe_content)
                } else {
                    let mut combined =
                        String::with_capacity(safe_content.len() + 1 + safe_tool_summary.len());
                    combined.push_str(&safe_content);
                    combined.push(' ');
                    combined.push_str(&safe_tool_summary);
                    tokenize_for_fts(&combined)
                };
                let search_title = tokenize_for_fts(&safe_title);

                let rows = stmt.execute(params![
                    ev.event_uid,
                    ev.source,
                    effective_sid,
                    ev.project,
                    ev.project_path,
                    safe_title.as_ref(),
                    ev.role,
                    safe_content.as_ref(),
                    safe_tool_summary.as_ref(),
                    ev.ts,
                    ev.ts_epoch,
                    search_text,
                    search_title,
                    ev.meta_json,
                ])?;
                if rows > 0 {
                    inserted += 1;
                    touched_sessions.insert((effective_sid, ev.origin_path.clone()));
                } else {
                    ignored += 1;
                }
            }
        }

        for (sid, origin_path) in &touched_sessions {
            Self::refresh_session_rollup_with_conn(&tx, sid, origin_path)?;
        }

        if !watermarks.is_empty() {
            let mut wm_stmt = tx.prepare_cached(
                "INSERT INTO watermarks (source_key, source, path, mtime, size, byte_offset, last_rowid, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(source_key) DO UPDATE SET
                    mtime = excluded.mtime,
                    size = excluded.size,
                    byte_offset = excluded.byte_offset,
                    last_rowid = excluded.last_rowid,
                    updated_at = excluded.updated_at",
            )?;
            for wm in watermarks {
                wm_stmt.execute(params![
                    wm.source_key,
                    wm.source,
                    wm.path,
                    wm.mtime,
                    wm.size,
                    wm.byte_offset,
                    wm.last_rowid,
                    wm.updated_at,
                ])?;
            }
        }

        tx.commit()?;
        if inserted > 0 {
            self.touch_live_signal(inserted as i64);
        }
        Ok((inserted, ignored))
    }

    pub fn refresh_session_rollup(&self, session_id: &str, origin_path: &str) -> Result<()> {
        Self::refresh_session_rollup_with_conn(&self.conn, session_id, origin_path)
    }

    fn refresh_session_rollup_with_conn(
        conn: &Connection,
        session_id: &str,
        origin_path: &str,
    ) -> Result<()> {
        Self::refresh_session_rollup_with_options(conn, session_id, origin_path, None, None, None)
    }

    fn refresh_session_rollup_with_options(
        conn: &Connection,
        session_id: &str,
        origin_path: &str,
        agy_running_override: Option<bool>,
        subagent_override: Option<(bool, &str)>,
        title_override: Option<&str>,
    ) -> Result<()> {
        let stats: Option<(String, String, String, String, String, i64, i64, i64)> = conn
            .query_row(
                "SELECT
                    source,
                    project,
                    project_path,
                    MIN(ts),
                    MAX(ts),
                    MAX(ts_epoch),
                    COUNT(*),
                    SUM(CASE
                        WHEN role = 'user'
                          OR (role = 'assistant' AND LTRIM(content) NOT LIKE '[tools:%')
                        THEN 1 ELSE 0
                    END)
                 FROM events WHERE session_id = ?1",
                params![session_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?;

        let Some((source, project, project_path, first_ts, last_ts, last_ts_epoch, event_count, turn_count)) = stats else {
            return Ok(());
        };
        if event_count == 0 {
            return Ok(());
        }

        let explicit_title: Option<String> = title_override
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or(conn
                .query_row(
                    "SELECT title FROM events
                     WHERE session_id = ?1 AND title != ''
                     ORDER BY id DESC LIMIT 1",
                    params![session_id],
                    |row| row.get(0),
                )
                .optional()?);

        let first_user_content: Option<String> = conn
            .query_row(
                "SELECT content FROM events
                 WHERE session_id = ?1 AND role = 'user' AND TRIM(content) != ''
                   AND LTRIM(content) NOT LIKE '<local-command-caveat>%'
                   AND LTRIM(content) NOT LIKE '<command-%'
                   AND LTRIM(content) NOT LIKE '<environment_context>%'
                   AND LTRIM(content) NOT LIKE '<system-reminder>%'
                 ORDER BY ts_epoch ASC, id ASC LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .or(conn
                .query_row(
                    "SELECT content FROM events
                     WHERE session_id = ?1 AND role = 'user' AND TRIM(content) != ''
                     ORDER BY ts_epoch ASC, id ASC LIMIT 1",
                    params![session_id],
                    |row| row.get(0),
                )
                .optional()?);

        let last_summary_content: Option<String> = conn
            .query_row(
                "SELECT content FROM events
                 WHERE session_id = ?1
                   AND (
                       (role = 'user' AND TRIM(content) != '')
                       OR (role = 'assistant' AND TRIM(content) != '' AND LTRIM(content) NOT LIKE '[tools:%')
                   )
                 ORDER BY ts_epoch DESC, id DESC LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;

        let (_, now_epoch) = now_iso_and_epoch();
        let signals = compute_session_signals(
            conn,
            session_id,
            last_ts_epoch,
            now_epoch,
            agy_running_override,
        )?;
        let (is_subagent, parent_session_id, force_subagent_override) = match subagent_override {
            Some((sub, parent)) => (sub, parent.trim().to_string(), true),
            None => (signals.is_subagent, signals.parent_session_id, false),
        };

        let title = explicit_title
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                first_user_content
                    .as_deref()
                    .map(|s| truncate_chars(&s.lines().next().unwrap_or(s).trim(), 72))
            })
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("{} session", source));

        let summary = last_summary_content
            .or(first_user_content)
            .map(|s| truncate_chars(&s.split_whitespace().collect::<Vec<_>>().join(" "), 160))
            .unwrap_or_default();

        conn.execute(
            "INSERT INTO sessions (
                session_id, source, project, project_path, title, summary,
                first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                is_starred, is_private, origin_path, tags_json,
                is_subagent, parent_session_id, handoff_state, has_human_turns
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 0, ?12, '[]', ?13, ?14, ?15, ?16)
            ON CONFLICT(session_id) DO UPDATE SET
                project = CASE WHEN excluded.project != '' THEN excluded.project ELSE sessions.project END,
                project_path = CASE WHEN excluded.project_path != '' THEN excluded.project_path ELSE sessions.project_path END,
                title = CASE WHEN excluded.title != '' THEN excluded.title ELSE sessions.title END,
                summary = CASE WHEN excluded.summary != '' THEN excluded.summary ELSE sessions.summary END,
                first_ts = excluded.first_ts,
                last_ts = excluded.last_ts,
                last_ts_epoch = excluded.last_ts_epoch,
                turn_count = excluded.turn_count,
                event_count = excluded.event_count,
                origin_path = CASE WHEN excluded.origin_path != '' THEN excluded.origin_path ELSE sessions.origin_path END,
                is_subagent = CASE WHEN ?17 != 0 THEN excluded.is_subagent WHEN excluded.is_subagent != 0 THEN 1 ELSE sessions.is_subagent END,
                parent_session_id = CASE WHEN ?17 != 0 THEN excluded.parent_session_id WHEN excluded.parent_session_id != '' THEN excluded.parent_session_id ELSE sessions.parent_session_id END,
                handoff_state = excluded.handoff_state,
                has_human_turns = excluded.has_human_turns",
            params![
                session_id,
                source,
                project,
                project_path,
                title,
                summary,
                first_ts,
                last_ts,
                last_ts_epoch,
                turn_count,
                event_count,
                origin_path,
                if is_subagent { 1 } else { 0 },
                parent_session_id,
                signals.handoff_state,
                if signals.has_human_turns { 1 } else { 0 },
                if force_subagent_override { 1 } else { 0 },
            ],
        )?;
        Ok(())
    }

    pub fn search_events(&self, q: &SearchQuery) -> Result<Vec<SearchHit>> {
        let limit = q.limit.unwrap_or(50).clamp(1, 500) as i64;
        // 0 or None = unlimited per-session
        let per_session = q.per_session.unwrap_or(0) as i64;
        let fts_match = build_fts_query(&q.text);

        let mut param_values: Vec<rusqlite::types::Value> = Vec::new();
        let mut inner_sql = String::new();

        if let Some(ref fts) = fts_match {
            inner_sql.push_str(
                "SELECT
                    e.id, e.event_uid, e.session_id, e.source, e.project, e.project_path,
                    COALESCE(NULLIF(s.title, ''), e.title) AS title, e.role, e.content, e.ts, e.ts_epoch,
                    bm25(events_fts, 1.0, 3.0, 0.5) AS rank_score,
                    COALESCE(s.is_starred, 0) AS is_starred,
                    e.raw_tool_summary
                 FROM events_fts
                 JOIN events e ON e.id = events_fts.rowid
                 LEFT JOIN sessions s ON s.session_id = e.session_id
                 WHERE events_fts MATCH ?1",
            );
            param_values.push(rusqlite::types::Value::Text(fts.clone()));
        } else {
            inner_sql.push_str(
                "SELECT
                    e.id, e.event_uid, e.session_id, e.source, e.project, e.project_path,
                    COALESCE(NULLIF(s.title, ''), e.title) AS title, e.role, e.content, e.ts, e.ts_epoch,
                    0.0 AS rank_score,
                    COALESCE(s.is_starred, 0) AS is_starred,
                    e.raw_tool_summary
                 FROM events e
                 LEFT JOIN sessions s ON s.session_id = e.session_id
                 WHERE 1=1",
            );
        }

        if !q.include_private {
            inner_sql.push_str(" AND COALESCE(s.is_private, 0) = 0");
        }
        if let Some(ref src) = q.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text(src.to_ascii_lowercase()));
            inner_sql.push_str(&format!(" AND e.source = ?{}", param_values.len()));
        }
        if let Some(ref proj) = q.project.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if *proj == ORCA_BOTS_GROUP_FILTER {
                inner_sql.push_str(
                    " AND (e.project LIKE 'orca/%' OR LOWER(REPLACE(e.project_path, '\\', '/')) LIKE '%/.orca/bots/%')",
                );
            } else {
                param_values.push(rusqlite::types::Value::Text((*proj).to_string()));
                inner_sql.push_str(&format!(" AND e.project = ?{}", param_values.len()));
            }
        }
        if let Some(ref role) = q.role.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text(role.to_ascii_lowercase()));
            inner_sql.push_str(&format!(" AND e.role = ?{}", param_values.len()));
        }
        if let Some(since) = q.since_epoch {
            param_values.push(rusqlite::types::Value::Integer(since));
            inner_sql.push_str(&format!(" AND e.ts_epoch >= ?{}", param_values.len()));
        }
        if let Some(until) = q.until_epoch {
            param_values.push(rusqlite::types::Value::Integer(until));
            inner_sql.push_str(&format!(" AND e.ts_epoch <= ?{}", param_values.len()));
        }

        let relevance_order = fts_match.is_some() && !q.sort_by_time;
        let order_by = if relevance_order {
            "rank_score ASC, ts_epoch DESC, id DESC"
        } else {
            "ts_epoch DESC, id DESC"
        };

        let sql = if per_session > 0 {
            let rn_param = param_values.len() + 1;
            let limit_param = param_values.len() + 2;
            param_values.push(rusqlite::types::Value::Integer(per_session));
            param_values.push(rusqlite::types::Value::Integer(limit));
            format!(
                "SELECT id, event_uid, session_id, source, project, project_path, title, role,
                        content, ts, ts_epoch, rank_score, is_starred, raw_tool_summary
                 FROM (
                    SELECT scored.*,
                           ROW_NUMBER() OVER (PARTITION BY session_id ORDER BY {order_by}) AS rn
                    FROM ({inner_sql}) scored
                 )
                 WHERE rn <= ?{rn_param}
                 ORDER BY {order_by}
                 LIMIT ?{limit_param}"
            )
        } else {
            let limit_param = param_values.len() + 1;
            param_values.push(rusqlite::types::Value::Integer(limit));
            format!("{inner_sql} ORDER BY {order_by} LIMIT ?{limit_param}")
        };

        let q_lower = q.text.trim().to_lowercase();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(param_values), |row| {
            let title: String = row.get(6)?;
            let content: String = row.get(8)?;
            let raw_tool_summary: String = row.get(13)?;
            let snippet_source = if !content.trim().is_empty()
                && (q_lower.is_empty()
                    || content.to_lowercase().contains(&q_lower)
                    || raw_tool_summary.trim().is_empty())
            {
                content.as_str()
            } else if !raw_tool_summary.trim().is_empty() {
                raw_tool_summary.as_str()
            } else {
                title.as_str()
            };
            let snippet = snippet_around(snippet_source, &q.text, 180);
            let raw_score: f64 = row.get(11)?;
            Ok(SearchHit {
                event_id: row.get(0)?,
                event_uid: row.get(1)?,
                session_id: row.get(2)?,
                source: row.get(3)?,
                project: row.get(4)?,
                project_path: row.get(5)?,
                title,
                role: row.get(7)?,
                snippet,
                content,
                ts: row.get(9)?,
                ts_epoch: row.get(10)?,
                score: -raw_score,
                is_starred: row.get::<_, i64>(12)? != 0,
            })
        })?;

        let mut hits = Vec::new();
        for r in rows {
            hits.push(r?);
        }
        Ok(hits)
    }

    /// Build the shared `WHERE` clause (and bound params) for session queries so
    /// `list_sessions` and `count_sessions` always agree on filter semantics.
    fn session_filter_where(filter: &SessionFilter) -> (String, Vec<rusqlite::types::Value>) {
        let mut param_values: Vec<rusqlite::types::Value> = Vec::new();
        let mut clause = String::from(" WHERE 1=1");

        if !filter.include_private {
            clause.push_str(" AND is_private = 0");
        }
        if !filter.include_subagents {
            clause.push_str(" AND is_subagent = 0 AND has_human_turns = 1");
        }
        if filter.starred_only {
            clause.push_str(" AND is_starred = 1");
        }
        if let Some(ref src) = filter.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text(src.to_ascii_lowercase()));
            clause.push_str(&format!(" AND source = ?{}", param_values.len()));
        }
        if let Some(ref proj) = filter.project.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if *proj == ORCA_BOTS_GROUP_FILTER {
                clause.push_str(
                    " AND (project LIKE 'orca/%' OR LOWER(REPLACE(project_path, '\\', '/')) LIKE '%/.orca/bots/%')",
                );
            } else {
                param_values.push(rusqlite::types::Value::Text((*proj).to_string()));
                clause.push_str(&format!(" AND project = ?{}", param_values.len()));
            }
        }
        if let Some(since) = filter.since_epoch {
            param_values.push(rusqlite::types::Value::Integer(since));
            clause.push_str(&format!(" AND last_ts_epoch >= ?{}", param_values.len()));
        }
        if let Some(until) = filter.until_epoch {
            param_values.push(rusqlite::types::Value::Integer(until));
            clause.push_str(&format!(" AND last_ts_epoch <= ?{}", param_values.len()));
        }
        if let Some(q) = filter.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(fts) = build_fts_query(q) {
                param_values.push(rusqlite::types::Value::Text(fts));
                clause.push_str(&format!(
                    " AND session_id IN (
                        SELECT DISTINCT e.session_id FROM events_fts
                        JOIN events e ON e.id = events_fts.rowid
                        WHERE events_fts MATCH ?{}
                    )",
                    param_values.len()
                ));
            }
        }
        (clause, param_values)
    }

    /// Count sessions matching `filter` (ignoring `limit` / `offset`) without materializing rows.
    pub fn count_sessions(&self, filter: &SessionFilter) -> Result<i64> {
        let (clause, param_values) = Self::session_filter_where(filter);
        let sql = format!("SELECT COUNT(*) FROM sessions{clause}");
        let count: i64 = self
            .conn
            .query_row(&sql, rusqlite::params_from_iter(param_values), |row| row.get(0))?;
        Ok(count)
    }

    pub fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionRecord>> {
        let limit = filter.limit.unwrap_or(100).clamp(1, 1000) as i64;
        let offset = filter.offset.unwrap_or(0) as i64;
        let (clause, mut param_values) = Self::session_filter_where(filter);

        let mut sql = format!(
            "SELECT session_id, source, project, project_path, title, summary,
                    first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                    is_starred, is_private, origin_path, tags_json,
                    is_subagent, parent_session_id, handoff_state, has_human_turns
             FROM sessions{clause}"
        );

        param_values.push(rusqlite::types::Value::Integer(limit));
        let limit_idx = param_values.len();
        param_values.push(rusqlite::types::Value::Integer(offset));
        let offset_idx = param_values.len();
        if filter.handoff_first {
            let interrupted_cutoff =
                now_iso_and_epoch().1 - HANDOFF_INTERRUPTED_PRIORITY_WINDOW_SECS;
            param_values.push(rusqlite::types::Value::Integer(interrupted_cutoff));
            let cutoff_idx = param_values.len();
            sql.push_str(&format!(
                " ORDER BY is_starred DESC, CASE WHEN handoff_state = 'active' THEN 0 WHEN handoff_state = 'interrupted' AND last_ts_epoch >= ?{cutoff_idx} THEN 1 ELSE 2 END ASC, last_ts_epoch DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
            ));
        } else {
            sql.push_str(&format!(
                " ORDER BY is_starred DESC, last_ts_epoch DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
            ));
        }

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(param_values), Self::map_session_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Fetch a single event together with its owning session when non-private.
    pub fn get_event_with_session(
        &self,
        event_id: i64,
    ) -> Result<Option<(SessionRecord, EventRecord)>> {
        let event = self
            .conn
            .query_row(
                "SELECT id, event_uid, source, session_id, project, project_path, title, role,
                        content, raw_tool_summary, ts, ts_epoch, meta_json
                 FROM events WHERE id = ?1",
                params![event_id],
                Self::map_event_row,
            )
            .optional()?;

        let Some(event) = event else {
            return Ok(None);
        };

        let session = self
            .conn
            .query_row(
                "SELECT session_id, source, project, project_path, title, summary,
                        first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                        is_starred, is_private, origin_path, tags_json,
                        is_subagent, parent_session_id, handoff_state, has_human_turns
                 FROM sessions WHERE session_id = ?1",
                params![event.session_id],
                Self::map_session_row,
            )
            .optional()?;

        match session {
            Some(sess) if !sess.is_private => Ok(Some((sess, event))),
            _ => Ok(None),
        }
    }

    /// Fetch a session header row by primary key without querying its events.
    pub fn get_session_by_id(&self, session_id: &str) -> Result<Option<SessionRecord>> {
        self.conn
            .query_row(
                "SELECT session_id, source, project, project_path, title, summary,
                        first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                        is_starred, is_private, origin_path, tags_json,
                        is_subagent, parent_session_id, handoff_state, has_human_turns
                 FROM sessions WHERE session_id = ?1",
                params![session_id],
                Self::map_session_row,
            )
            .optional()
            .map_err(Into::into)
    }

    /// Load a single chronological page of events for a session (`(session, total_events, page_events)`).
    pub fn get_session_events_page(
        &self,
        session_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<(SessionRecord, usize, Vec<EventRecord>)>> {
        let Some(session) = self.get_session_by_id(session_id)? else {
            return Ok(None);
        };
        let total: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM events WHERE session_id = ?1",
            params![session_id],
            |r| r.get(0),
        )?;
        let lim = limit.clamp(1, 50_000) as i64;
        let off = offset as i64;
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, meta_json
             FROM events WHERE session_id = ?1
             ORDER BY ts_epoch ASC, id ASC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt.query_map(params![session_id, lim, off], Self::map_event_row)?;
        let mut events = Vec::new();
        for r in rows {
            events.push(r?);
        }
        Ok(Some((session, total.max(0) as usize, events)))
    }

    pub fn get_session_detail(&self, session_id: &str, max_events: usize) -> Result<Option<SessionDetail>> {
        let Some(session) = self.get_session_by_id(session_id)? else {
            return Ok(None);
        };

        let limit = max_events.clamp(1, 50_000) as i64;
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, meta_json
             FROM events WHERE session_id = ?1
             ORDER BY ts_epoch ASC, id ASC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, limit], Self::map_event_row)?;
        let mut events = Vec::new();
        for r in rows {
            events.push(r?);
        }
        Ok(Some(SessionDetail { session, events }))
    }

    /// Return the latest `max_turns` non-empty `user`/`assistant`/`summary` events for a session
    /// in chronological order.
    pub fn get_session_tail_turns(
        &self,
        session_id: &str,
        max_turns: usize,
    ) -> Result<Vec<EventRecord>> {
        if max_turns == 0 {
            return Ok(Vec::new());
        }
        let limit = max_turns.min(50_000) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, meta_json
             FROM events
             WHERE session_id = ?1
               AND LOWER(role) IN ('user', 'assistant', 'summary')
               AND TRIM(content) != ''
             ORDER BY ts_epoch DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, limit], Self::map_event_row)?;
        let mut events = Vec::new();
        for r in rows {
            events.push(r?);
        }
        events.reverse();
        Ok(events)
    }

    /// Load a session together with its latest `max_events` events (clamped `1..=50000`)
    /// returned in chronological order.
    pub fn get_session_events_tail(
        &self,
        session_id: &str,
        max_events: usize,
    ) -> Result<Option<SessionDetail>> {
        let session = self
            .conn
            .query_row(
                "SELECT session_id, source, project, project_path, title, summary,
                        first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                        is_starred, is_private, origin_path, tags_json,
                        is_subagent, parent_session_id, handoff_state, has_human_turns
                 FROM sessions WHERE session_id = ?1",
                params![session_id],
                Self::map_session_row,
            )
            .optional()?;

        let Some(session) = session else {
            return Ok(None);
        };

        let limit = max_events.clamp(1, 50_000) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, meta_json
             FROM events WHERE session_id = ?1
             ORDER BY ts_epoch DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, limit], Self::map_event_row)?;
        let mut events = Vec::new();
        for r in rows {
            events.push(r?);
        }
        events.reverse();
        Ok(Some(SessionDetail { session, events }))
    }

    fn map_event_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventRecord> {
        Ok(EventRecord {
            id: row.get(0)?,
            event_uid: row.get(1)?,
            source: row.get(2)?,
            session_id: row.get(3)?,
            project: row.get(4)?,
            project_path: row.get(5)?,
            title: row.get(6)?,
            role: row.get(7)?,
            content: row.get(8)?,
            raw_tool_summary: row.get(9)?,
            ts: row.get(10)?,
            ts_epoch: row.get(11)?,
            meta_json: row.get(12)?,
        })
    }

    pub fn set_session_starred(&self, session_id: &str, starred: bool) -> Result<bool> {
        let rows = self.conn.execute(
            "UPDATE sessions SET is_starred = ?2 WHERE session_id = ?1",
            params![session_id, if starred { 1 } else { 0 }],
        )?;
        Ok(rows > 0)
    }

    pub fn set_session_private(&self, session_id: &str, is_private: bool) -> Result<bool> {
        let rows = self.conn.execute(
            "UPDATE sessions SET is_private = ?2 WHERE session_id = ?1",
            params![session_id, if is_private { 1 } else { 0 }],
        )?;
        Ok(rows > 0)
    }

    pub fn set_session_tags(&self, session_id: &str, tags: &[String]) -> Result<bool> {
        let json = serde_json::to_string(tags)?;
        let rows = self.conn.execute(
            "UPDATE sessions SET tags_json = ?2 WHERE session_id = ?1",
            params![session_id, json],
        )?;
        Ok(rows > 0)
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT
                project,
                COALESCE(MAX(NULLIF(project_path, '')), ''),
                COUNT(*),
                COALESCE(SUM(event_count), 0),
                MAX(last_ts),
                MAX(last_ts_epoch),
                GROUP_CONCAT(DISTINCT source)
             FROM sessions
             WHERE project != ''
             GROUP BY project
             ORDER BY MAX(last_ts_epoch) DESC",
        )?;

        let rows = stmt.query_map([], |row| {
            let sources_csv: Option<String> = row.get(6)?;
            let sources = sources_csv
                .unwrap_or_default()
                .split(',')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            Ok(ProjectSummary {
                project: row.get(0)?,
                project_path: row.get(1)?,
                session_count: row.get(2)?,
                event_count: row.get(3)?,
                memory_count: 0,
                pending_count: 0,
                conflict_count: 0,
                last_ts: row.get(4)?,
                last_ts_epoch: row.get(5)?,
                sources,
            })
        })?;

        let mut projects: Vec<ProjectSummary> = Vec::new();
        for r in rows {
            projects.push(r?);
        }

        let mut mem_counts: HashMap<String, (i64, i64, i64)> = HashMap::new();
        {
            let mut mstmt = self.conn.prepare_cached(
                "SELECT
                    project,
                    COUNT(CASE WHEN status = 'active' THEN 1 END),
                    COUNT(CASE WHEN status = 'pending' THEN 1 END),
                    COUNT(CASE WHEN status = 'conflict' THEN 1 END)
                 FROM memories
                 WHERE scope = 'project'
                 GROUP BY project",
            )?;
            let mrows = mstmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    (
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ),
                ))
            })?;
            for mr in mrows {
                let (proj_key, counts) = mr?;
                mem_counts.insert(proj_key, counts);
            }
        }

        for proj in &mut projects {
            if let Some(&(mem_cnt, pending_cnt, conflict_cnt)) = mem_counts.get(&proj.project) {
                proj.memory_count = mem_cnt;
                proj.pending_count = pending_cnt;
                proj.conflict_count = conflict_cnt;
            }
        }
        Ok(projects)
    }

    pub fn list_sources(&self) -> Result<Vec<SourceStats>> {
        let mut stmt = self.conn.prepare(
            "SELECT source, COUNT(*), COALESCE(SUM(event_count), 0), MAX(last_ts), MAX(last_ts_epoch)
             FROM sessions
             GROUP BY source
             ORDER BY COALESCE(SUM(event_count), 0) DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let source: String = row.get(0)?;
            let display_name = SourceKind::parse(&source)
                .map(|k| k.display_name().to_string())
                .unwrap_or_else(|| source.clone());
            Ok(SourceStats {
                source,
                display_name,
                session_count: row.get(1)?,
                event_count: row.get(2)?,
                last_ts: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                last_ts_epoch: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn overview_stats(&self) -> Result<OverviewStats> {
        let (total_sessions, private_sessions, total_projects): (i64, i64, i64) =
            self.conn.query_row(
                "SELECT COUNT(*), COALESCE(SUM(CASE WHEN is_private = 1 THEN 1 ELSE 0 END), 0), COUNT(DISTINCT project)
                 FROM sessions",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
        let total_events: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        let (total_memories, pending_memories, conflict_memories): (i64, i64, i64) =
            self.conn.query_row(
                "SELECT
                    COUNT(CASE WHEN status = 'active' THEN 1 END),
                    COUNT(CASE WHEN status = 'pending' THEN 1 END),
                    COUNT(CASE WHEN status = 'conflict' THEN 1 END)
                 FROM memories",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
        let total_handoffs: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM handoffs", [], |row| row.get(0))?;
        let last_sync_at: Option<String> = self
            .conn
            .query_row("SELECT MAX(updated_at) FROM watermarks", [], |row| row.get(0))
            .optional()?
            .flatten();
        let db_size_bytes = self
            .path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        let sources = self.list_sources()?;

        Ok(OverviewStats {
            total_sessions,
            total_events,
            total_projects,
            total_memories,
            pending_memories,
            conflict_memories,
            total_handoffs,
            private_sessions,
            db_size_bytes,
            last_sync_at,
            sources,
        })
    }

    pub fn get_watermark(&self, source_key: &str) -> Result<Option<WatermarkRecord>> {
        self.conn
            .query_row(
                "SELECT source_key, source, path, mtime, size, byte_offset, last_rowid, updated_at
                 FROM watermarks WHERE source_key = ?1",
                params![source_key],
                |row| {
                    Ok(WatermarkRecord {
                        source_key: row.get(0)?,
                        source: row.get(1)?,
                        path: row.get(2)?,
                        mtime: row.get(3)?,
                        size: row.get(4)?,
                        byte_offset: row.get(5)?,
                        last_rowid: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_watermarks_for_source(&self, source: &str) -> Result<HashMap<String, WatermarkRecord>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT source_key, source, path, mtime, size, byte_offset, last_rowid, updated_at
             FROM watermarks WHERE source = ?1",
        )?;
        let rows = stmt.query_map(params![source], |row| {
            Ok((
                row.get::<_, String>(0)?,
                WatermarkRecord {
                    source_key: row.get(0)?,
                    source: row.get(1)?,
                    path: row.get(2)?,
                    mtime: row.get(3)?,
                    size: row.get(4)?,
                    byte_offset: row.get(5)?,
                    last_rowid: row.get(6)?,
                    updated_at: row.get(7)?,
                },
            ))
        })?;
        let mut map = HashMap::new();
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn set_watermark(&self, wm: &WatermarkRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO watermarks (source_key, source, path, mtime, size, byte_offset, last_rowid, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(source_key) DO UPDATE SET
                mtime = excluded.mtime,
                size = excluded.size,
                byte_offset = excluded.byte_offset,
                last_rowid = excluded.last_rowid,
                updated_at = excluded.updated_at",
            params![
                wm.source_key,
                wm.source,
                wm.path,
                wm.mtime,
                wm.size,
                wm.byte_offset,
                wm.last_rowid,
                wm.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn register_source(&self, name: &str, path: &str, format: &str) -> Result<RegisteredSourceRecord> {
        let id = uuid::Uuid::new_v4().to_string();
        let (now, _) = now_iso_and_epoch();
        self.conn.execute(
            "INSERT INTO registered_sources (id, name, path, format, enabled, last_synced_at, event_count, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, NULL, 0, ?5)
             ON CONFLICT(path) DO UPDATE SET
                name = excluded.name,
                format = excluded.format,
                enabled = 1",
            params![id, name, path, format, now],
        )?;
        self.conn
            .query_row(
                "SELECT id, name, path, format, enabled, last_synced_at, event_count, created_at
                 FROM registered_sources WHERE path = ?1",
                params![path],
                Self::map_registered_source_row,
            )
            .map_err(Into::into)
    }

    pub fn list_registered_sources(&self) -> Result<Vec<RegisteredSourceRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, path, format, enabled, last_synced_at, event_count, created_at
             FROM registered_sources ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], Self::map_registered_source_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn remove_registered_source(&self, id: &str) -> Result<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM registered_sources WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    pub fn mark_registered_source_synced(&self, id: &str, added_events: usize) -> Result<()> {
        let (now, _) = now_iso_and_epoch();
        self.conn.execute(
            "UPDATE registered_sources
             SET last_synced_at = ?2, event_count = event_count + ?3
             WHERE id = ?1",
            params![id, now, added_events as i64],
        )?;
        Ok(())
    }

    pub fn record_mcp_trace(
        &self,
        tool_name: &str,
        project: Option<&str>,
        args_json: &str,
        result_summary: &str,
        duration_ms: i64,
        is_error: bool,
    ) -> Result<i64> {
        let (now, _) = now_iso_and_epoch();
        self.conn.execute(
            "INSERT INTO mcp_traces (tool_name, project, args_json, result_summary, duration_ms, is_error, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                tool_name,
                project,
                args_json,
                truncate_chars(result_summary, 400),
                duration_ms,
                if is_error { 1 } else { 0 },
                now,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_mcp_traces(&self, limit: usize) -> Result<Vec<McpTraceRecord>> {
        let lim = limit.clamp(1, 500) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, tool_name, project, args_json, result_summary, duration_ms, is_error, created_at
             FROM mcp_traces ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![lim], |row| {
            Ok(McpTraceRecord {
                id: row.get(0)?,
                tool_name: row.get(1)?,
                project: row.get(2)?,
                args_json: row.get(3)?,
                result_summary: row.get(4)?,
                duration_ms: row.get(5)?,
                is_error: row.get::<_, i64>(6)? != 0,
                created_at: row.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Reconcile existing `sessions`, `events`, and `memories`:
    /// 1. Canonicalize `project` from `project_path` via [`canonical_project_from_path`].
    /// 2. Migrate legacy Antigravity `[tools: ...]` events from `role='assistant'` to `role='tool'`.
    /// 3. Detect legacy Antigravity sessions whose `project` is a 32-char lowercase hex ID, look up
    ///    their `origin_path`'s sibling `conversation_summaries.db` (if present on disk), and migrate
    ///    `project`, `project_path`, `title`, `is_subagent`, `parent_session_id`, and `handoff_state`.
    /// 4. Recompute `has_human_turns` & `handoff_state` for affected or stale tool-only sessions.
    ///
    /// Fast idempotent no-op once clean; returns the number of session rows updated.
    pub fn reconcile_session_projects(&self) -> Result<usize> {
        // 1. Canonical project_path reconciliation
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT project, project_path FROM sessions WHERE TRIM(project_path) != ''",
        )?;
        let pairs: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut path_updates: Vec<(String, String, String, String)> = Vec::new();
        for (project, project_path) in pairs {
            let (canon_name, canon_path, _) = canonical_project_from_path(&project_path);
            if canon_name != project {
                path_updates.push((canon_name, canon_path, project, project_path));
            }
        }

        // 2. Legacy Antigravity `[tools: ...]` assistant events needing role='tool' migration
        let mut tool_stmt = self.conn.prepare(
            "SELECT DISTINCT session_id FROM events
             WHERE source = 'antigravity' AND role = 'assistant' AND LTRIM(content) LIKE '[tools:%'",
        )?;
        let tool_role_sids: Vec<String> = tool_stmt
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(tool_stmt);

        // 3. Legacy Antigravity 32-char lowercase hex project rows
        let mut hex_stmt = self.conn.prepare(
            "SELECT session_id, project, origin_path FROM sessions
             WHERE source = 'antigravity' AND LENGTH(project) = 32",
        )?;
        let hex_candidates: Vec<(String, String, String)> = hex_stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|(_, proj, _)| is_hex_session_root_id(proj))
            .collect();
        drop(hex_stmt);

        let mut hex_to_db_path: HashMap<String, PathBuf> = HashMap::new();
        for (_, old_hex, origin_path) in &hex_candidates {
            if !origin_path.trim().is_empty() && !hex_to_db_path.contains_key(old_hex) {
                if let Some(db_path) = sibling_summary_db_path(Path::new(origin_path)) {
                    hex_to_db_path.insert(old_hex.clone(), db_path);
                }
            }
        }

        let mut summary_cache: HashMap<PathBuf, HashMap<String, ConversationSummaryMeta>> =
            HashMap::new();
        let mut hex_migrations: Vec<(String, String, ConversationSummaryMeta)> = Vec::new();
        for (sid, old_hex, origin_path) in hex_candidates {
            let db_path = if !origin_path.trim().is_empty() {
                sibling_summary_db_path(Path::new(&origin_path))
                    .or_else(|| hex_to_db_path.get(&old_hex).cloned())
            } else {
                hex_to_db_path.get(&old_hex).cloned()
            };
            let Some(db_path) = db_path else {
                continue;
            };
            let rows = summary_cache
                .entry(db_path.clone())
                .or_insert_with(|| load_conversation_summaries(&db_path).unwrap_or_default());
            if let Some(meta) = rows.get(&sid) {
                hex_migrations.push((sid, old_hex, meta.clone()));
            }
        }

        // 4. Stale sessions whose `has_human_turns = 1` despite having zero human turns
        let mut stale_stmt = self.conn.prepare(
            "SELECT s.session_id FROM sessions s
             WHERE s.has_human_turns = 1
               AND EXISTS (SELECT 1 FROM events e WHERE e.session_id = s.session_id)
               AND NOT EXISTS (
                   SELECT 1 FROM events e
                   WHERE e.session_id = s.session_id
                     AND (
                         (e.role = 'user' AND TRIM(e.content) != '')
                         OR (e.role = 'assistant' AND TRIM(e.content) != '' AND LTRIM(e.content) NOT LIKE '[tools:%')
                     )
               )",
        )?;
        let stale_human_sids: Vec<String> = stale_stmt
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stale_stmt);

        // 5. Recompute legacy false-positive `interrupted` rows under the tightened signal rules.
        let mut intr_stmt = self.conn.prepare(
            "SELECT session_id, last_ts_epoch FROM sessions WHERE handoff_state = 'interrupted'",
        )?;
        let intr_candidates: Vec<(String, i64)> = intr_stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(intr_stmt);

        let now_epoch = now_iso_and_epoch().1;
        let mut stale_interrupted_updates: Vec<(String, &'static str)> = Vec::new();
        for (sid, last_ts_epoch) in intr_candidates {
            let signals =
                compute_session_signals(&self.conn, &sid, last_ts_epoch, now_epoch, None)?;
            if signals.handoff_state != "interrupted" {
                stale_interrupted_updates.push((sid, signals.handoff_state));
            }
        }

        if path_updates.is_empty()
            && tool_role_sids.is_empty()
            && hex_migrations.is_empty()
            && stale_human_sids.is_empty()
            && stale_interrupted_updates.is_empty()
        {
            if let Ok(fp) = self.reconcile_fingerprint() {
                let _ = self.set_meta("reconcile_state", &fp);
            }
            return Ok(0);
        }

        let tx = self.conn.unchecked_transaction()?;
        let mut sessions_updated = 0usize;

        for (canon_name, canon_path, old_project, old_path) in path_updates {
            let n = tx.execute(
                "UPDATE sessions SET project = ?1, project_path = ?2 WHERE project = ?3 AND project_path = ?4",
                params![canon_name, canon_path, old_project, old_path],
            )?;
            sessions_updated += n;
            tx.execute(
                "UPDATE events SET project = ?1, project_path = ?2 WHERE project = ?3 AND project_path = ?4",
                params![canon_name, canon_path, old_project, old_path],
            )?;
        }

        let mut sessions_needing_refresh: BTreeSet<String> = BTreeSet::new();
        if !tool_role_sids.is_empty() {
            tx.execute(
                "UPDATE events SET role = 'tool'
                 WHERE source = 'antigravity' AND role = 'assistant' AND LTRIM(content) LIKE '[tools:%'",
                [],
            )?;
            for sid in tool_role_sids {
                sessions_needing_refresh.insert(sid);
            }
        }

        let mut migrated_hex_sids: BTreeSet<String> = BTreeSet::new();
        let mut hex_project_votes: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for (sid, old_hex, meta) in hex_migrations {
            let (new_project, new_project_path) =
                if let Some(ws_path) = meta.first_real_workspace_path() {
                    finalize_project(&ws_path, "")
                } else {
                    ("antigravity".to_string(), String::new())
                };
            let new_title = meta.title.trim();
            let new_search_title = if new_title.is_empty() {
                String::new()
            } else {
                tokenize_for_fts(new_title)
            };

            tx.execute(
                "UPDATE events
                 SET project = ?1,
                     project_path = ?2,
                     title = CASE WHEN ?3 != '' THEN ?3 ELSE title END,
                     search_title = CASE WHEN ?3 != '' THEN ?4 ELSE search_title END
                 WHERE session_id = ?5",
                params![new_project, new_project_path, new_title, new_search_title, sid],
            )?;

            // Merge structured AGY flags onto the latest event's meta_json so future rollups stay consistent.
            if let Some((latest_ev_id, existing_meta)) = tx
                .query_row(
                    "SELECT id, meta_json FROM events WHERE session_id = ?1 ORDER BY ts_epoch DESC, id DESC LIMIT 1",
                    params![sid],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()?
            {
                let merged_meta = merge_meta_json(&existing_meta, &meta.to_meta_json());
                tx.execute(
                    "UPDATE events SET meta_json = ?1 WHERE id = ?2",
                    params![merged_meta, latest_ev_id],
                )?;
            }

            tx.execute(
                "UPDATE memories SET project = ?1 WHERE source_session_id = ?2 AND project = ?3",
                params![new_project, sid, old_hex],
            )?;

            *hex_project_votes
                .entry(old_hex)
                .or_default()
                .entry(new_project)
                .or_insert(0) += 1;

            Self::refresh_session_rollup_with_options(
                &tx,
                &sid,
                "",
                Some(meta.is_running()),
                Some((meta.is_subagent(), meta.parent_conversation_id.as_str())),
                if new_title.is_empty() {
                    None
                } else {
                    Some(new_title)
                },
            )?;
            migrated_hex_sids.insert(sid.clone());
            sessions_needing_refresh.remove(&sid);
            sessions_updated += 1;
        }

        // Migrate any remaining project-level memories (e.g. L0 briefs without source_session_id)
        // and orphan events still referencing a reconciled hex project ID.
        for (old_hex, votes) in hex_project_votes {
            let best_project = votes
                .iter()
                .filter(|(proj, _)| proj.as_str() != "antigravity")
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .or_else(|| votes.iter().max_by_key(|(_, cnt)| *cnt))
                .map(|(proj, _)| proj.clone());
            if let Some(target_proj) = best_project {
                tx.execute(
                    "UPDATE memories SET project = ?1 WHERE project = ?2",
                    params![target_proj, old_hex],
                )?;
                tx.execute(
                    "UPDATE events SET project = ?1
                     WHERE project = ?2 AND source = 'antigravity'
                       AND session_id NOT IN (SELECT session_id FROM sessions)",
                    params![target_proj, old_hex],
                )?;
            }
        }

        for sid in stale_human_sids {
            if !migrated_hex_sids.contains(&sid) {
                sessions_needing_refresh.insert(sid);
            }
        }
        let refreshed_sids = sessions_needing_refresh.clone();
        for sid in sessions_needing_refresh {
            Self::refresh_session_rollup_with_conn(&tx, &sid, "")?;
            sessions_updated += 1;
        }
        for (sid, new_state) in stale_interrupted_updates {
            if migrated_hex_sids.contains(&sid) || refreshed_sids.contains(&sid) {
                continue;
            }
            let n = tx.execute(
                "UPDATE sessions SET handoff_state = ?1 WHERE session_id = ?2 AND handoff_state = 'interrupted'",
                params![new_state, sid],
            )?;
            sessions_updated += n;
        }

        tx.commit()?;
        if let Ok(fp) = self.reconcile_fingerprint() {
            let _ = self.set_meta("reconcile_state", &fp);
        }
        Ok(sessions_updated)
    }

    pub fn clear_mcp_traces(&self) -> Result<usize> {
        let rows = self.conn.execute("DELETE FROM mcp_traces", [])?;
        Ok(rows)
    }

    pub fn record_cache_event(&self, ev: &NewCacheEvent) -> Result<i64> {
        let (now, epoch) = now_iso_and_epoch();
        self.record_cache_event_at(ev, &now, epoch)
    }

    pub fn record_cache_event_at(
        &self,
        ev: &NewCacheEvent,
        created_at: &str,
        created_epoch: i64,
    ) -> Result<i64> {
        let tier = match ev.tier.trim().to_ascii_lowercase().as_str() {
            "l0" => "l0",
            "l1" => "l1",
            _ => "l2",
        };
        let operation = match ev.operation.trim().to_ascii_lowercase().as_str() {
            "write" => "write",
            "sync" => "sync",
            _ => "read",
        };
        let safe_detail = truncate_chars(&crate::redact::redact_secrets(&ev.detail), 240);
        let safe_session_title =
            truncate_chars(&crate::redact::redact_secrets(&ev.session_title), 120);
        self.conn.execute(
            "INSERT INTO cache_events (
                tier, channel, agent, project, session_id, session_title, operation,
                action, hit, items_returned, tokens_served, latency_ms, detail, created_at, created_epoch
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                tier,
                ev.channel.trim().to_ascii_lowercase(),
                ev.agent.trim().to_ascii_lowercase(),
                ev.project.trim(),
                ev.session_id.trim(),
                safe_session_title,
                operation,
                ev.action.trim(),
                if ev.hit { 1 } else { 0 },
                ev.items_returned.max(0),
                ev.tokens_served.max(0),
                ev.latency_ms.max(0),
                safe_detail,
                created_at,
                created_epoch,
            ],
        )?;
        let row_id = self.conn.last_insert_rowid();
        self.touch_live_signal(row_id);
        Ok(row_id)
    }

    pub fn latest_cache_event_id(&self) -> Result<i64> {
        let id: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM cache_events", [], |r| r.get(0))?;
        Ok(id)
    }

    pub fn latest_event_id(&self) -> Result<i64> {
        let id: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM events", [], |r| r.get(0))?;
        Ok(id)
    }

    /// Resolve a candidate project key case-insensitively against stored projects
    /// (`sessions` -> project `memories` -> project `native_memories`).
    pub fn resolve_known_project_key(&self, candidate: &str) -> Result<Option<String>> {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT project FROM (
                    SELECT project, 0 AS prio FROM sessions
                    WHERE TRIM(project) != '' AND LOWER(project) = LOWER(?1)
                    UNION ALL
                    SELECT project, 1 AS prio FROM memories
                    WHERE scope = 'project' AND TRIM(project) != '' AND LOWER(project) = LOWER(?1)
                    UNION ALL
                    SELECT project, 2 AS prio FROM native_memories
                    WHERE scope = 'project' AND TRIM(project) != '' AND LOWER(project) = LOWER(?1)
                 )
                 ORDER BY prio ASC
                 LIMIT 1",
                params![trimmed],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn latest_session_for_project(&self, project: &str) -> Result<Option<(String, String)>> {
        let trimmed = project.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT session_id, title FROM sessions
                 WHERE project = ?1 AND is_private = 0
                 ORDER BY last_ts_epoch DESC LIMIT 1",
                params![trimmed],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_cache_events(
        &self,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CacheEventRecord>> {
        let lim = limit.clamp(1, 500) as i64;
        let proj = project.map(str::trim).filter(|s| !s.is_empty());
        let mut out = Vec::new();
        if let Some(p) = proj {
            let mut stmt = self.conn.prepare(
                "SELECT id, tier, channel, agent, project, session_id, session_title, operation,
                        action, hit, items_returned, tokens_served, latency_ms, detail, created_at, created_epoch
                 FROM cache_events WHERE project = ?1
                 ORDER BY created_epoch DESC, id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![p, lim], Self::map_cache_event_row)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, tier, channel, agent, project, session_id, session_title, operation,
                        action, hit, items_returned, tokens_served, latency_ms, detail, created_at, created_epoch
                 FROM cache_events
                 ORDER BY created_epoch DESC, id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![lim], Self::map_cache_event_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn cache_telemetry_summary(
        &self,
        project: Option<&str>,
        recent_limit: usize,
    ) -> Result<CacheTelemetrySummary> {
        let (_, now_epoch) = now_iso_and_epoch();
        let cutoff_7d = now_epoch - 7 * 86_400;
        let proj = project.map(str::trim).filter(|s| !s.is_empty());

        let today = chrono::Utc::now().date_naive();
        let day0_epoch = (today - chrono::Duration::days(6))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let mut daily_7d: Vec<DailyCachePoint> = (0..7)
            .rev()
            .map(|days_ago| {
                let d = today - chrono::Duration::days(days_ago);
                DailyCachePoint {
                    day: d.format("%m-%d").to_string(),
                    ..Default::default()
                }
            })
            .collect();

        const TIER_NAMES: [&str; 3] = ["l0", "l1", "l2"];
        let mut tiers: [TierHitStats; 3] = [
            TierHitStats {
                tier: "l0".to_string(),
                ..Default::default()
            },
            TierHitStats {
                tier: "l1".to_string(),
                ..Default::default()
            },
            TierHitStats {
                tier: "l2".to_string(),
                ..Default::default()
            },
        ];
        let mut tier_last_hit_id: [Option<i64>; 3] = [None, None, None];

        let mut total_calls_7d = 0i64;
        let mut total_hits_7d = 0i64;
        let mut total_calls_all = 0i64;
        let mut total_hits_all = 0i64;
        let mut total_writes_7d = 0i64;
        let mut total_writes_all = 0i64;
        let mut tokens_served_7d = 0i64;

        struct AgentAccum {
            usage: AgentCacheUsage,
            channels: Vec<String>,
            flow_7d: [i64; 3],
            flow_all: [i64; 3],
            last_active_id: Option<i64>,
        }
        let mut agents: Vec<AgentAccum> = Vec::new();
        let mut agent_idx_by_name: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut has_flow_7d = false;

        let current_hour_start = (now_epoch / 3600) * 3600;
        let hourly_start = current_hour_start - 23 * 3600;
        let hourly_end = current_hour_start + 3600;
        let mut hourly_24h: Vec<HourlyCacheBucket> = (0..24)
            .map(|i| {
                let start = hourly_start + i * 3600;
                let end = start + 3600;
                let hour_label = chrono::DateTime::from_timestamp(start, 0)
                    .map(|dt| dt.with_timezone(&chrono::Local).format("%H:00").to_string())
                    .unwrap_or_else(|| format!("{:02}:00", i));
                HourlyCacheBucket {
                    hour_label,
                    start_epoch: start,
                    end_epoch: end,
                    ..Default::default()
                }
            })
            .collect();
        let mut hourly_tier_counts: [[i64; 3]; 24] = [[0; 3]; 24];
        let mut hourly_agent_counts: Vec<Vec<(usize, i64)>> = vec![Vec::new(); 24];
        let mut hourly_latest_read: [Option<(i64, i64)>; 24] = [None; 24];
        let mut hourly_latest_any: [Option<(i64, i64)>; 24] = [None; 24];

        // Single streaming pass with borrowed text reads (zero per-row String allocations).
        let sql = if proj.is_some() {
            "SELECT id, tier, channel, agent, operation, hit, tokens_served, created_epoch
             FROM cache_events
             WHERE project = ?1"
        } else {
            "SELECT id, tier, channel, agent, operation, hit, tokens_served, created_epoch
             FROM cache_events"
        };
        {
            let mut stmt = self.conn.prepare_cached(sql)?;
            let mut rows = if let Some(p) = proj {
                stmt.query(params![p])?
            } else {
                stmt.query([])?
            };
            fn col_str<'a>(row: &'a rusqlite::Row<'_>, idx: usize) -> Result<&'a str> {
                row.get_ref(idx)?
                    .as_str()
                    .map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            idx,
                            rusqlite::types::Type::Text,
                            Box::new(e),
                        )
                        .into()
                    })
            }
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                let tier_raw = col_str(row, 1)?;
                let channel_raw = col_str(row, 2)?;
                let agent_raw = col_str(row, 3)?;
                let operation = col_str(row, 4)?;
                let hit = row.get::<_, i64>(5)? != 0;
                let tokens: i64 = row.get(6)?;
                let created_epoch: i64 = row.get(7)?;

                let tier_idx = match tier_raw {
                    "l0" => 0usize,
                    "l1" => 1usize,
                    _ => 2usize,
                };
                let agent_str = if agent_raw.trim().is_empty() {
                    "cli"
                } else {
                    agent_raw
                };
                let is_read = operation.is_empty() || operation == "read";
                let is_write = !is_read && (operation == "write" || operation == "sync");

                if !is_read && !is_write {
                    // Preserve original hourly_latest_any tracking for non-read/non-write rows.
                    if created_epoch >= hourly_start && created_epoch < hourly_end {
                        let idx = ((created_epoch - hourly_start) / 3600) as usize;
                        if idx < 24 {
                            let key = (created_epoch, id);
                            if hourly_latest_any[idx].map_or(true, |prev| key >= prev) {
                                hourly_latest_any[idx] = Some(key);
                            }
                        }
                    }
                    continue;
                }

                let in_7d = created_epoch >= cutoff_7d;
                if is_write {
                    total_writes_all += 1;
                    if in_7d {
                        total_writes_7d += 1;
                    }
                    if created_epoch >= day0_epoch {
                        let day_offset = ((created_epoch - day0_epoch) / 86_400) as usize;
                        if day_offset < 7 {
                            daily_7d[day_offset].writes += 1;
                        }
                    }
                    if created_epoch >= hourly_start && created_epoch < hourly_end {
                        let idx = ((created_epoch - hourly_start) / 3600) as usize;
                        if idx < 24 {
                            hourly_24h[idx].writes += 1;
                            let key = (created_epoch, id);
                            if hourly_latest_any[idx].map_or(true, |prev| key >= prev) {
                                hourly_latest_any[idx] = Some(key);
                            }
                        }
                    }
                    continue;
                }

                let agent_idx = if let Some(&idx) = agent_idx_by_name.get(agent_str) {
                    idx
                } else {
                    let idx = agents.len();
                    let owned = agent_str.to_string();
                    agent_idx_by_name.insert(owned.clone(), idx);
                    agents.push(AgentAccum {
                        usage: AgentCacheUsage {
                            agent: owned,
                            ..Default::default()
                        },
                        channels: Vec::new(),
                        flow_7d: [0; 3],
                        flow_all: [0; 3],
                        last_active_id: None,
                    });
                    idx
                };

                total_calls_all += 1;
                if hit {
                    total_hits_all += 1;
                }
                if in_7d {
                    total_calls_7d += 1;
                    if hit {
                        total_hits_7d += 1;
                        tokens_served_7d += tokens;
                    }
                }

                if created_epoch >= day0_epoch {
                    let day_offset = ((created_epoch - day0_epoch) / 86_400) as usize;
                    if day_offset < 7 {
                        let pt = &mut daily_7d[day_offset];
                        pt.calls += 1;
                        if hit {
                            pt.hits += 1;
                            pt.tokens_served += tokens;
                            match tier_idx {
                                0 => pt.l0_hits += 1,
                                1 => pt.l1_hits += 1,
                                _ => pt.l2_hits += 1,
                            }
                        }
                    }
                }

                if created_epoch >= hourly_start && created_epoch < hourly_end {
                    let idx = ((created_epoch - hourly_start) / 3600) as usize;
                    if idx < 24 {
                        let bucket = &mut hourly_24h[idx];
                        let key = (created_epoch, id);
                        if hourly_latest_any[idx].map_or(true, |prev| key >= prev) {
                            hourly_latest_any[idx] = Some(key);
                        }
                        bucket.read_calls += 1;
                        if hit {
                            bucket.hits += 1;
                            bucket.tokens_served += tokens;
                        }
                        hourly_tier_counts[idx][tier_idx] += 1;
                        if let Some(pair) = hourly_agent_counts[idx]
                            .iter_mut()
                            .find(|(ai, _)| *ai == agent_idx)
                        {
                            pair.1 += 1;
                        } else {
                            hourly_agent_counts[idx].push((agent_idx, 1));
                        }
                        if hourly_latest_read[idx].map_or(true, |prev| key >= prev) {
                            hourly_latest_read[idx] = Some(key);
                        }
                    }
                }

                let ts = &mut tiers[tier_idx];
                ts.calls_total += 1;
                if hit {
                    ts.hits_total += 1;
                    if tier_last_hit_id[tier_idx].is_none() || created_epoch >= ts.last_hit_epoch {
                        ts.last_hit_epoch = created_epoch;
                        tier_last_hit_id[tier_idx] = Some(id);
                    }
                }
                if in_7d {
                    ts.calls_7d += 1;
                    if hit {
                        ts.hits_7d += 1;
                        ts.tokens_served_7d += tokens;
                    }
                }

                let acc = &mut agents[agent_idx];
                acc.flow_all[tier_idx] += 1;
                if in_7d {
                    acc.flow_7d[tier_idx] += 1;
                    has_flow_7d = true;
                }
                if !channel_raw.trim().is_empty()
                    && !acc.channels.iter().any(|c| c == channel_raw)
                {
                    acc.channels.push(channel_raw.to_string());
                }
                acc.usage.calls_total += 1;
                if hit {
                    acc.usage.hits_total += 1;
                }
                if acc.last_active_id.is_none() || created_epoch >= acc.usage.last_active_epoch {
                    acc.usage.last_active_epoch = created_epoch;
                    acc.last_active_id = Some(id);
                }
                if in_7d {
                    acc.usage.calls_7d += 1;
                    if hit {
                        acc.usage.hits_7d += 1;
                        match tier_idx {
                            0 => acc.usage.l0_hits_7d += 1,
                            1 => acc.usage.l1_hits_7d += 1,
                            _ => acc.usage.l2_hits_7d += 1,
                        }
                    }
                }
            }
        }

        // Look up exact `created_at` only for the handful of latest-hit/latest-active rows.
        {
            let mut ts_stmt = self
                .conn
                .prepare_cached("SELECT created_at FROM cache_events WHERE id = ?1")?;
            for (idx, maybe_id) in tier_last_hit_id.into_iter().enumerate() {
                if let Some(id) = maybe_id {
                    tiers[idx].last_hit_at = ts_stmt.query_row(params![id], |r| r.get(0)).ok();
                }
            }
            for acc in &mut agents {
                if let Some(id) = acc.last_active_id {
                    acc.usage.last_active_at = ts_stmt.query_row(params![id], |r| r.get(0)).ok();
                }
            }
        }

        for (idx, bucket) in hourly_24h.iter_mut().enumerate() {
            let mut best_tier: Option<(usize, i64)> = None;
            for (t_idx, &cnt) in hourly_tier_counts[idx].iter().enumerate() {
                if cnt > 0 && best_tier.map_or(true, |(_, best_cnt)| cnt > best_cnt) {
                    best_tier = Some((t_idx, cnt));
                }
            }
            bucket.top_tier = best_tier
                .map(|(t_idx, _)| TIER_NAMES[t_idx].to_string())
                .unwrap_or_default();

            let mut best_agent: Option<(&str, i64)> = None;
            for &(a_idx, cnt) in &hourly_agent_counts[idx] {
                if cnt <= 0 {
                    continue;
                }
                let name = agents[a_idx].usage.agent.as_str();
                if best_agent.map_or(true, |(best_name, best_cnt)| {
                    cnt > best_cnt || (cnt == best_cnt && name < best_name)
                }) {
                    best_agent = Some((name, cnt));
                }
            }
            bucket.top_agent = best_agent
                .map(|(name, _)| name.to_string())
                .unwrap_or_default();
            bucket.latest_event_id = hourly_latest_read[idx]
                .or(hourly_latest_any[idx])
                .map(|(_, id)| id);
        }

        let mut tier_agent_flows: Vec<CacheFlowEdge> = Vec::new();
        let mut by_agent: Vec<AgentCacheUsage> = Vec::with_capacity(agents.len());
        for mut acc in agents {
            let flows = if has_flow_7d {
                acc.flow_7d
            } else {
                acc.flow_all
            };
            for (t_idx, cnt) in flows.into_iter().enumerate() {
                if cnt > 0 {
                    tier_agent_flows.push(CacheFlowEdge {
                        tier: TIER_NAMES[t_idx].to_string(),
                        agent: acc.usage.agent.clone(),
                        count: cnt,
                    });
                }
            }
            acc.channels.sort();
            acc.usage.channels = acc.channels;
            by_agent.push(acc.usage);
        }
        by_agent.sort_by(|a, b| {
            b.calls_7d
                .cmp(&a.calls_7d)
                .then_with(|| b.calls_total.cmp(&a.calls_total))
                .then_with(|| a.agent.cmp(&b.agent))
        });
        tier_agent_flows.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.tier.cmp(&b.tier))
                .then_with(|| a.agent.cmp(&b.agent))
        });

        let recent_events = self.list_cache_events(proj, recent_limit.clamp(1, 200))?;
        Ok(CacheTelemetrySummary {
            total_calls_7d,
            total_hits_7d,
            total_calls_all,
            total_hits_all,
            total_writes_7d,
            total_writes_all,
            tokens_served_7d,
            tiers: tiers.to_vec(),
            by_agent,
            recent_events,
            daily_7d,
            tier_agent_flows,
            hourly_24h,
        })
    }

    pub fn clear_cache_events(&self) -> Result<usize> {
        let rows = self.conn.execute("DELETE FROM cache_events", [])?;
        Ok(rows)
    }

    fn map_cache_event_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CacheEventRecord> {
        Ok(CacheEventRecord {
            id: row.get(0)?,
            tier: row.get(1)?,
            channel: row.get(2)?,
            agent: row.get(3)?,
            project: row.get(4)?,
            session_id: row.get(5)?,
            session_title: row.get(6)?,
            operation: row.get(7)?,
            action: row.get(8)?,
            hit: row.get::<_, i64>(9)? != 0,
            items_returned: row.get(10)?,
            tokens_served: row.get(11)?,
            latency_ms: row.get(12)?,
            detail: row.get(13)?,
            created_at: row.get(14)?,
            created_epoch: row.get(15)?,
        })
    }

    /// Create a consistent SQLite backup file inside `backups_dir`.
    pub fn backup_database(&self, backups_dir: &Path, label: &str) -> Result<PathBuf> {
        let src = self
            .path
            .as_ref()
            .ok_or_else(|| MemoryError::InvalidInput("cannot back up in-memory database".into()))?;
        self.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")?;
        std::fs::create_dir_all(backups_dir)?;
        let ts = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
        let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let safe_label: String = label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let dst = backups_dir.join(format!("{ts}-{safe_label}-{short_id}-memory.db"));
        // Use VACUUM INTO for a consistent single-file snapshot even under WAL.
        let escaped = dst.to_string_lossy().replace('\'', "''");
        if self.conn.execute_batch(&format!("VACUUM INTO '{escaped}';")).is_err() {
            // Fallback to file copy
            backup_file(src, backups_dir, label)?
                .ok_or_else(|| MemoryError::Other("database file missing during backup".into()))
        } else {
            Ok(dst)
        }
    }

    /// Export sessions, memories, and handoffs as a portable JSON snapshot.
    pub fn export_snapshot_json(&self, out_path: &Path) -> Result<usize> {
        let sessions = self.list_sessions(&SessionFilter {
            include_private: false,
            limit: Some(1000),
            ..Default::default()
        })?;
        let count = sessions.len();
        let payload = serde_json::json!({
            "exported_at": now_iso_and_epoch().0,
            "stats": self.overview_stats()?,
            "sessions": sessions,
            "projects": self.list_projects()?,
        });
        let bytes = serde_json::to_vec_pretty(&payload)?;
        crate::config::atomic_write(out_path, &bytes)?;
        Ok(count)
    }

    fn map_session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
        let tags_json: String = row.get(14)?;
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
        Ok(SessionRecord {
            session_id: row.get(0)?,
            source: row.get(1)?,
            project: row.get(2)?,
            project_path: row.get(3)?,
            title: row.get(4)?,
            summary: row.get(5)?,
            first_ts: row.get(6)?,
            last_ts: row.get(7)?,
            last_ts_epoch: row.get(8)?,
            turn_count: row.get(9)?,
            event_count: row.get(10)?,
            is_starred: row.get::<_, i64>(11)? != 0,
            is_private: row.get::<_, i64>(12)? != 0,
            origin_path: row.get(13)?,
            tags,
            is_subagent: row.get::<_, i64>(15)? != 0,
            parent_session_id: row.get(16)?,
            handoff_state: row.get(17)?,
            has_human_turns: row.get::<_, i64>(18)? != 0,
        })
    }

    fn map_registered_source_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RegisteredSourceRecord> {
        Ok(RegisteredSourceRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            path: row.get(2)?,
            format: row.get(3)?,
            enabled: row.get::<_, i64>(4)? != 0,
            last_synced_at: row.get(5)?,
            event_count: row.get(6)?,
            created_at: row.get(7)?,
        })
    }
}

/// Only sessions marked `interrupted` within this recency window are boosted in
/// `handoff_first` ordering; older interrupted sessions keep their badge at their
/// natural chronological position.
pub const HANDOFF_INTERRUPTED_PRIORITY_WINDOW_SECS: i64 = 7 * 86_400;

struct SessionSignals {
    is_subagent: bool,
    parent_session_id: String,
    has_human_turns: bool,
    handoff_state: &'static str,
}

fn compute_session_signals(
    conn: &Connection,
    session_id: &str,
    last_ts_epoch: i64,
    now_epoch: i64,
    agy_running_override: Option<bool>,
) -> Result<SessionSignals> {
    let mut stmt = conn.prepare_cached(
        "SELECT role, content, raw_tool_summary, meta_json
         FROM events WHERE session_id = ?1
         ORDER BY ts_epoch ASC, id ASC",
    )?;
    let rows = stmt.query_map(params![session_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;

    let mut is_subagent = is_subagent_session_id(session_id);
    let mut parent_session_id = String::new();
    let mut latest_agy_running: Option<bool> = None;
    let mut has_human_turns = false;
    let mut has_assistant_or_tool = false;
    let mut last_turn_resolved = true;
    let mut last_abort_signal = false;

    for row in rows {
        let (role, content, raw_tool_summary, meta_json) = row?;

        let meta_trimmed = meta_json.trim();
        if meta_trimmed.len() > 2 && meta_trimmed.starts_with('{') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(meta_trimmed) {
                if val
                    .get("is_subagent")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    is_subagent = true;
                }
                if parent_session_id.is_empty() {
                    if let Some(psid) = val
                        .get("parent_session_id")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        parent_session_id = psid.to_string();
                    }
                }
                if let Some(flag) = extract_agy_running_from_meta(&val) {
                    latest_agy_running = Some(flag);
                }
            }
        }

        let trimmed = content.trim();
        let is_tool_prefix = trimmed.starts_with("[tools:");
        if role == "user" && !trimmed.is_empty() {
            has_human_turns = true;
            if is_explicit_user_abort_marker(trimmed) {
                last_abort_signal = true;
                last_turn_resolved = false;
            } else if !is_synthetic_non_question_user_event(trimmed) {
                last_turn_resolved = false;
                last_abort_signal = false;
            }
        } else if role == "assistant" && !trimmed.is_empty() && !is_tool_prefix {
            has_human_turns = true;
            has_assistant_or_tool = true;
            last_turn_resolved = true;
            last_abort_signal = is_abort_message("assistant", &content, &raw_tool_summary);
        } else if role == "summary" && !trimmed.is_empty() {
            has_assistant_or_tool = true;
            last_turn_resolved = true;
            last_abort_signal = false;
        } else if role == "tool" {
            has_assistant_or_tool = true;
            if is_completion_tool_event(trimmed, &raw_tool_summary) {
                last_turn_resolved = true;
                last_abort_signal = false;
            } else {
                last_abort_signal = is_abort_message("tool", &content, &raw_tool_summary);
            }
        }
    }

    let agy_running = agy_running_override.unwrap_or_else(|| latest_agy_running.unwrap_or(false));
    let is_active = agy_running || (has_human_turns && last_ts_epoch >= now_epoch - 1800);
    let is_unanswered_user = !last_turn_resolved && has_assistant_or_tool;

    let handoff_state = if last_abort_signal {
        "interrupted"
    } else if is_active {
        "active"
    } else if is_unanswered_user {
        "interrupted"
    } else {
        "normal"
    };

    Ok(SessionSignals {
        is_subagent,
        parent_session_id,
        has_human_turns,
        handoff_state,
    })
}

fn extract_agy_running_from_meta(val: &serde_json::Value) -> Option<bool> {
    let obj = val.as_object()?;
    let has_agy_running = obj.contains_key("agy_running");
    let has_not_fully_idle = obj.contains_key("not_fully_idle");
    let has_status = obj.contains_key("agy_status") || obj.contains_key("status");
    if !has_agy_running && !has_not_fully_idle && !has_status {
        return None;
    }
    let running_flag = obj
        .get("agy_running")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let idle_flag = obj
        .get("not_fully_idle")
        .map(|v| match v {
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
            serde_json::Value::String(s) => {
                s.trim().eq_ignore_ascii_case("true") || s.trim() == "1"
            }
            _ => false,
        })
        .unwrap_or(false);
    let status_running = obj
        .get("agy_status")
        .or_else(|| obj.get("status"))
        .and_then(serde_json::Value::as_str)
        .map(|s| s.to_ascii_uppercase().contains("RUNNING"))
        .unwrap_or(false);
    Some(running_flag || idle_flag || status_running)
}

const STRICT_ABORT_PHRASES: &[&str] = &[
    "rate limit exceeded",
    "rate_limit_exceeded",
    "rate_limit_error",
    "too many requests",
    "quota exceeded",
    "insufficient_quota",
    "usage limit reached",
    "usage limit exceeded",
    "token limit exceeded",
    "out of tokens",
    "context length exceeded",
    "maximum context length",
    "context_length_exceeded",
    "context window exceeded",
    "context window is full",
    "credit balance is too low",
    "billing hard limit",
    "overloaded_error",
    "api is overloaded",
    "server is overloaded",
    "temporarily overloaded",
    "http 429",
    "status 429",
    "status code 429",
    "error 429",
    "code 429",
    "429 too many requests",
    "429 rate limit",
    "http 529",
    "status 529",
    "529 overloaded",
    "request timed out",
    "connection timed out",
    "context deadline exceeded",
    "interrupted by user",
    "request interrupted",
    "execution interrupted",
    "turn interrupted",
    "aborted by user",
    "request aborted",
    "task cancelled",
    "task canceled",
    "模型限额",
    "限额已耗尽",
    "额度不足",
    "额度已耗尽",
    "配额不足",
    "配额已耗尽",
    "请求超时",
    "连接超时",
    "响应超时",
    "执行超时",
    "上下文超限",
    "上下文已满",
    "token 耗尽",
    "token耗尽",
    "达到使用上限",
    "请求频率超限",
    "对话已中断",
    "任务已中断",
    "请求已中断",
    "被用户中断",
];

fn matches_strict_abort_phrase(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    static ABORT_RE: OnceLock<Regex> = OnceLock::new();
    let re = ABORT_RE.get_or_init(|| {
        let joined = STRICT_ABORT_PHRASES
            .iter()
            .map(|p| regex::escape(p))
            .collect::<Vec<_>>()
            .join("|");
        Regex::new(&format!("(?i)(?:{joined})")).unwrap()
    });
    re.is_match(text)
}

fn is_abort_message(role: &str, content: &str, tool_summary: &str) -> bool {
    let trimmed = content.trim();
    if role == "tool" {
        if matches_strict_abort_phrase(tool_summary) {
            return true;
        }
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.chars().count() <= 800 {
            return matches_strict_abort_phrase(trimmed);
        }
        return trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .rev()
            .take(2)
            .any(|line| line.chars().count() <= 240 && matches_strict_abort_phrase(line));
    }

    if role == "assistant" {
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.chars().count() <= 400 {
            return matches_strict_abort_phrase(trimmed);
        }
        return trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .last()
            .is_some_and(|line| line.chars().count() <= 240 && matches_strict_abort_phrase(line));
    }

    false
}

fn is_synthetic_non_question_user_event(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    const SYNTHETIC_PREFIXES: &[&str] = &[
        "<local-command-caveat>",
        "<local-command-stdout>",
        "<command-name>",
        "<subagent_notification>",
        "<recommended_plugins>",
        "<system-reminder>",
        "<task-notification>",
    ];
    if SYNTHETIC_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }

    if !trimmed.contains('\n') && trimmed.chars().count() <= 40 {
        if let Some(first_tok) = lower.split_whitespace().next() {
            const SLASH_CMDS: &[&str] = &[
                "/compact", "/clear", "/exit", "/quit", "/reset", "/new", "/help", "/status",
                "/model", "/cost", "/context", "/login", "/logout", "/doctor",
            ];
            if SLASH_CMDS.contains(&first_tok) {
                return true;
            }
        }
    }

    false
}

fn is_explicit_user_abort_marker(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("[request interrupted by user]")
        || lower.starts_with("<turn_aborted>")
        || (lower.chars().count() <= 240 && lower.contains("<turn_aborted>"))
}

fn is_completion_tool_event(content: &str, tool_summary: &str) -> bool {
    const COMPLETION_TOOLS: &[&str] = &[
        "finish",
        "complete_task",
        "attempt_completion",
        "worker_done",
        "notify_user",
    ];
    let combined = format!("{content} {tool_summary}").to_ascii_lowercase();
    let bytes = combined.as_bytes();
    COMPLETION_TOOLS.iter().any(|tool| {
        let mut start = 0;
        while let Some(rel) = combined[start..].find(tool) {
            let idx = start + rel;
            let end = idx + tool.len();
            let before_ok =
                idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_');
            let after_ok =
                end >= bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
            if before_ok && after_ok {
                return true;
            }
            start = end;
        }
        false
    })
}

fn merge_meta_json(existing: &str, overlay: &str) -> String {
    let mut base = serde_json::from_str::<serde_json::Value>(existing)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    if let Ok(serde_json::Value::Object(over)) = serde_json::from_str::<serde_json::Value>(overlay)
    {
        for (k, v) in over {
            base.insert(k, v);
        }
    }
    serde_json::Value::Object(base).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::NewEvent;
    use tempfile::TempDir;

    #[test]
    fn get_event_with_session_respects_privacy_and_missing_id() {
        let tmp = TempDir::new().unwrap();
        let db = MemoryDb::open(&tmp.path().join("memory.db")).unwrap();

        let pub_ev = NewEvent {
            event_uid: "pub-1".into(),
            source: "claude".into(),
            session_id: "sess-pub".into(),
            project: "proj-a".into(),
            project_path: "/tmp/proj-a".into(),
            title: "Public Session".into(),
            role: "user".into(),
            content: "hello cross-project trace".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-01T00:00:00Z".into(),
            ts_epoch: 1_700_000_000,
            origin_path: "/tmp/pub.jsonl".into(),
            meta_json: "{}".into(),
        };
        let priv_ev = NewEvent {
            event_uid: "priv-1".into(),
            source: "codex".into(),
            session_id: "sess-priv".into(),
            project: "proj-b".into(),
            project_path: "/tmp/proj-b".into(),
            title: "Private Session".into(),
            role: "user".into(),
            content: "secret content".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-01T00:01:00Z".into(),
            ts_epoch: 1_700_000_060,
            origin_path: "/tmp/priv.jsonl".into(),
            meta_json: "{}".into(),
        };
        db.insert_events_batch(&[pub_ev, priv_ev]).unwrap();
        db.set_session_private("sess-priv", true).unwrap();

        let pub_id = db
            .get_session_detail("sess-pub", 10)
            .unwrap()
            .unwrap()
            .events[0]
            .id;
        let priv_id = db
            .get_session_detail("sess-priv", 10)
            .unwrap()
            .unwrap()
            .events[0]
            .id;

        let hit = db.get_event_with_session(pub_id).unwrap().unwrap();
        assert_eq!(hit.0.session_id, "sess-pub");
        assert_eq!(hit.1.id, pub_id);
        assert_eq!(hit.1.project, "proj-a");

        assert!(db.get_event_with_session(priv_id).unwrap().is_none());
        assert!(db.get_event_with_session(999_999).unwrap().is_none());
    }
}
