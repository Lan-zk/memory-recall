use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};

use crate::config::{backup_file, MemoryHome};
use crate::error::{MemoryError, Result};
use crate::models::{
    AgentCacheUsage, CacheEventRecord, CacheFlowEdge, CacheTelemetrySummary, DailyCachePoint,
    EventRecord, HourlyCacheBucket, McpTraceRecord, NewCacheEvent, NewEvent, OverviewStats,
    ProjectSummary, RegisteredSourceRecord, SearchHit, SearchQuery, SessionDetail, SessionFilter,
    SessionRecord, SourceKind, SourceStats, TierHitStats, WatermarkRecord,
};
use crate::text::{canonical_project_from_path, now_iso_and_epoch, snippet_around, truncate_chars};
use crate::tokenizer::{build_fts_query, tokenize_for_fts};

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
        let _ = db.reconcile_session_projects();
        Ok(db)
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

    fn init_pragmas_and_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;",
        )?;

        self.conn.execute_batch(
            "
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
            CREATE INDEX IF NOT EXISTS idx_events_source_ts ON events(source, ts_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_events_ts ON events(ts_epoch DESC);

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
                tags_json TEXT NOT NULL DEFAULT '[]'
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
                invalidated_at TEXT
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
                created_epoch INTEGER NOT NULL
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
        Ok(rows > 0)
    }

    /// Batch-insert events inside a single transaction and refresh affected session rollups.
    /// Returns `(inserted_count, ignored_count)`.
    pub fn insert_events_batch(&self, events: &[NewEvent]) -> Result<(usize, usize)> {
        if events.is_empty() {
            return Ok((0, 0));
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut inserted = 0usize;
        let mut ignored = 0usize;
        let mut touched_sessions: BTreeSet<(String, String)> = BTreeSet::new();

        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR IGNORE INTO events (
                    event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;

            for ev in events {
                let search_text = if ev.raw_tool_summary.is_empty() {
                    tokenize_for_fts(&ev.content)
                } else {
                    tokenize_for_fts(&format!("{} {}", ev.content, ev.raw_tool_summary))
                };
                let search_title = tokenize_for_fts(&ev.title);

                let rows = stmt.execute(params![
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
                ])?;
                if rows > 0 {
                    inserted += 1;
                    touched_sessions.insert((ev.session_id.clone(), ev.origin_path.clone()));
                } else {
                    ignored += 1;
                }
            }
        }

        for (sid, origin_path) in &touched_sessions {
            Self::refresh_session_rollup_with_conn(&tx, sid, origin_path)?;
        }

        tx.commit()?;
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
                    SUM(CASE WHEN role IN ('user', 'assistant') THEN 1 ELSE 0 END)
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

        let explicit_title: Option<String> = conn
            .query_row(
                "SELECT title FROM events
                 WHERE session_id = ?1 AND title != ''
                 ORDER BY id DESC LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;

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
                 WHERE session_id = ?1 AND role IN ('assistant', 'user') AND TRIM(content) != ''
                 ORDER BY ts_epoch DESC, id DESC LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;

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
                is_starred, is_private, origin_path, tags_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 0, ?12, '[]')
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
                origin_path = CASE WHEN excluded.origin_path != '' THEN excluded.origin_path ELSE sessions.origin_path END",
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
            ],
        )?;
        Ok(())
    }

    pub fn search_events(&self, q: &SearchQuery) -> Result<Vec<SearchHit>> {
        let limit = q.limit.unwrap_or(50).clamp(1, 500) as i64;
        let fts_match = build_fts_query(&q.text);

        let mut sql = String::new();
        let mut param_values: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(ref fts) = fts_match {
            sql.push_str(
                "SELECT
                    e.id, e.event_uid, e.session_id, e.source, e.project, e.project_path,
                    COALESCE(NULLIF(s.title, ''), e.title), e.role, e.content, e.ts, e.ts_epoch,
                    bm25(events_fts, 1.0, 3.0, 0.5) AS rank_score,
                    COALESCE(s.is_starred, 0),
                    e.raw_tool_summary
                 FROM events_fts
                 JOIN events e ON e.id = events_fts.rowid
                 LEFT JOIN sessions s ON s.session_id = e.session_id
                 WHERE events_fts MATCH ?1",
            );
            param_values.push(rusqlite::types::Value::Text(fts.clone()));
        } else {
            sql.push_str(
                "SELECT
                    e.id, e.event_uid, e.session_id, e.source, e.project, e.project_path,
                    COALESCE(NULLIF(s.title, ''), e.title), e.role, e.content, e.ts, e.ts_epoch,
                    0.0 AS rank_score,
                    COALESCE(s.is_starred, 0),
                    e.raw_tool_summary
                 FROM events e
                 LEFT JOIN sessions s ON s.session_id = e.session_id
                 WHERE 1=1",
            );
        }

        if !q.include_private {
            sql.push_str(" AND COALESCE(s.is_private, 0) = 0");
        }
        if let Some(ref src) = q.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text(src.to_ascii_lowercase()));
            sql.push_str(&format!(" AND e.source = ?{}", param_values.len()));
        }
        if let Some(ref proj) = q.project.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text((*proj).to_string()));
            sql.push_str(&format!(" AND e.project = ?{}", param_values.len()));
        }
        if let Some(ref role) = q.role.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text(role.to_ascii_lowercase()));
            sql.push_str(&format!(" AND e.role = ?{}", param_values.len()));
        }
        if let Some(since) = q.since_epoch {
            param_values.push(rusqlite::types::Value::Integer(since));
            sql.push_str(&format!(" AND e.ts_epoch >= ?{}", param_values.len()));
        }
        if let Some(until) = q.until_epoch {
            param_values.push(rusqlite::types::Value::Integer(until));
            sql.push_str(&format!(" AND e.ts_epoch <= ?{}", param_values.len()));
        }

        if fts_match.is_some() && !q.sort_by_time {
            sql.push_str(" ORDER BY rank_score ASC, e.ts_epoch DESC, e.id DESC");
        } else {
            sql.push_str(" ORDER BY e.ts_epoch DESC, e.id DESC");
        }
        param_values.push(rusqlite::types::Value::Integer(limit));
        sql.push_str(&format!(" LIMIT ?{}", param_values.len()));

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(param_values), |row| {
            let title: String = row.get(6)?;
            let content: String = row.get(8)?;
            let raw_tool_summary: String = row.get(13)?;
            let q_lower = q.text.trim().to_lowercase();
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

    pub fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionRecord>> {
        let limit = filter.limit.unwrap_or(100).clamp(1, 1000) as i64;
        let offset = filter.offset.unwrap_or(0) as i64;
        let mut param_values: Vec<rusqlite::types::Value> = Vec::new();

        let mut sql = String::from(
            "SELECT session_id, source, project, project_path, title, summary,
                    first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                    is_starred, is_private, origin_path, tags_json
             FROM sessions WHERE 1=1",
        );

        if !filter.include_private {
            sql.push_str(" AND is_private = 0");
        }
        if filter.starred_only {
            sql.push_str(" AND is_starred = 1");
        }
        if let Some(ref src) = filter.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text(src.to_ascii_lowercase()));
            sql.push_str(&format!(" AND source = ?{}", param_values.len()));
        }
        if let Some(ref proj) = filter.project.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            param_values.push(rusqlite::types::Value::Text((*proj).to_string()));
            sql.push_str(&format!(" AND project = ?{}", param_values.len()));
        }
        if let Some(since) = filter.since_epoch {
            param_values.push(rusqlite::types::Value::Integer(since));
            sql.push_str(&format!(" AND last_ts_epoch >= ?{}", param_values.len()));
        }
        if let Some(until) = filter.until_epoch {
            param_values.push(rusqlite::types::Value::Integer(until));
            sql.push_str(&format!(" AND last_ts_epoch <= ?{}", param_values.len()));
        }
        if let Some(q) = filter.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(fts) = build_fts_query(q) {
                param_values.push(rusqlite::types::Value::Text(fts));
                sql.push_str(&format!(
                    " AND session_id IN (
                        SELECT DISTINCT e.session_id FROM events_fts
                        JOIN events e ON e.id = events_fts.rowid
                        WHERE events_fts MATCH ?{}
                    )",
                    param_values.len()
                ));
            }
        }

        param_values.push(rusqlite::types::Value::Integer(limit));
        let limit_idx = param_values.len();
        param_values.push(rusqlite::types::Value::Integer(offset));
        let offset_idx = param_values.len();
        sql.push_str(&format!(
            " ORDER BY is_starred DESC, last_ts_epoch DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
        ));

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(param_values), Self::map_session_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_session_detail(&self, session_id: &str, max_events: usize) -> Result<Option<SessionDetail>> {
        let session = self
            .conn
            .query_row(
                "SELECT session_id, source, project, project_path, title, summary,
                        first_ts, last_ts, last_ts_epoch, turn_count, event_count,
                        is_starred, is_private, origin_path, tags_json
                 FROM sessions WHERE session_id = ?1",
                params![session_id],
                Self::map_session_row,
            )
            .optional()?;

        let Some(session) = session else {
            return Ok(None);
        };

        let limit = max_events.clamp(1, 5000) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, event_uid, source, session_id, project, project_path, title, role,
                    content, raw_tool_summary, ts, ts_epoch, meta_json
             FROM events WHERE session_id = ?1
             ORDER BY ts_epoch ASC, id ASC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, limit], |row| {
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
        })?;
        let mut events = Vec::new();
        for r in rows {
            events.push(r?);
        }
        Ok(Some(SessionDetail { session, events }))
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

        for proj in &mut projects {
            let (mem_cnt, pending_cnt, conflict_cnt): (i64, i64, i64) = self.conn.query_row(
                "SELECT
                    COUNT(CASE WHEN status = 'active' THEN 1 END),
                    COUNT(CASE WHEN status = 'pending' THEN 1 END),
                    COUNT(CASE WHEN status = 'conflict' THEN 1 END)
                 FROM memories WHERE scope = 'project' AND project = ?1",
                params![proj.project],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            proj.memory_count = mem_cnt;
            proj.pending_count = pending_cnt;
            proj.conflict_count = conflict_cnt;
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

    /// Reconcile existing `sessions` and `events` rows whose `project` differs from the
    /// canonical repo name derived by [`canonical_project_from_path`].
    /// Fast no-op once clean; returns the number of session rows updated.
    pub fn reconcile_session_projects(&self) -> Result<usize> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT project, project_path FROM sessions WHERE TRIM(project_path) != ''",
        )?;
        let pairs: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut updates: Vec<(String, String, String, String)> = Vec::new();
        for (project, project_path) in pairs {
            let (canon_name, canon_path, _) = canonical_project_from_path(&project_path);
            if canon_name != project {
                updates.push((canon_name, canon_path, project, project_path));
            }
        }
        if updates.is_empty() {
            return Ok(0);
        }

        let tx = self.conn.unchecked_transaction()?;
        let mut sessions_updated = 0usize;
        for (canon_name, canon_path, old_project, old_path) in updates {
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
        tx.commit()?;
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
        Ok(self.conn.last_insert_rowid())
    }

    pub fn latest_cache_event_id(&self) -> Result<i64> {
        let id: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM cache_events", [], |r| r.get(0))?;
        Ok(id)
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
        let mut daily_idx: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for (idx, pt) in daily_7d.iter().enumerate() {
            daily_idx.insert(pt.day.clone(), idx);
        }

        let mut tiers: Vec<TierHitStats> = ["l0", "l1", "l2"]
            .into_iter()
            .map(|t| TierHitStats {
                tier: t.to_string(),
                ..Default::default()
            })
            .collect();

        let mut total_calls_7d = 0i64;
        let mut total_hits_7d = 0i64;
        let mut total_calls_all = 0i64;
        let mut total_hits_all = 0i64;
        let mut tokens_served_7d = 0i64;

        let mut agent_map: std::collections::BTreeMap<String, (AgentCacheUsage, BTreeSet<String>)> =
            std::collections::BTreeMap::new();
        let mut flow_7d: std::collections::BTreeMap<(String, String), i64> =
            std::collections::BTreeMap::new();
        let mut flow_all: std::collections::BTreeMap<(String, String), i64> =
            std::collections::BTreeMap::new();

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
        let mut hourly_tier_counts: Vec<std::collections::BTreeMap<String, i64>> =
            vec![std::collections::BTreeMap::new(); 24];
        let mut hourly_agent_counts: Vec<std::collections::BTreeMap<String, i64>> =
            vec![std::collections::BTreeMap::new(); 24];
        let mut hourly_latest_read: Vec<Option<(i64, i64)>> = vec![None; 24];
        let mut hourly_latest_any: Vec<Option<(i64, i64)>> = vec![None; 24];

        let sql = if proj.is_some() {
            "SELECT id, tier, channel, agent, operation, hit, tokens_served, created_at, created_epoch
             FROM cache_events WHERE project = ?1"
        } else {
            "SELECT id, tier, channel, agent, operation, hit, tokens_served, created_at, created_epoch
             FROM cache_events"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let mapper = |row: &rusqlite::Row<'_>| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)? != 0,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
            ))
        };
        let rows: Vec<_> = if let Some(p) = proj {
            stmt.query_map(params![p], mapper)?
                .collect::<std::result::Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], mapper)?
                .collect::<std::result::Result<Vec<_>, _>>()?
        };
        drop(stmt);

        for (id, tier_raw, channel, agent_raw, operation, hit, tokens, created_at, created_epoch) in rows {
            let tier = match tier_raw.as_str() {
                "l0" => "l0",
                "l1" => "l1",
                _ => "l2",
            };
            let agent_key = if agent_raw.trim().is_empty() {
                "cli".to_string()
            } else {
                agent_raw
            };
            let is_read = operation.is_empty() || operation == "read";

            if created_epoch >= hourly_start && created_epoch < hourly_end {
                let idx = ((created_epoch - hourly_start) / 3600) as usize;
                if let Some(bucket) = hourly_24h.get_mut(idx) {
                    let key = (created_epoch, id);
                    if hourly_latest_any[idx].map_or(true, |prev| key >= prev) {
                        hourly_latest_any[idx] = Some(key);
                    }
                    if is_read {
                        bucket.read_calls += 1;
                        if hit {
                            bucket.hits += 1;
                            bucket.tokens_served += tokens;
                        }
                        *hourly_tier_counts[idx].entry(tier.to_string()).or_insert(0) += 1;
                        *hourly_agent_counts[idx].entry(agent_key.clone()).or_insert(0) += 1;
                        if hourly_latest_read[idx].map_or(true, |prev| key >= prev) {
                            hourly_latest_read[idx] = Some(key);
                        }
                    } else if operation == "write" || operation == "sync" {
                        bucket.writes += 1;
                        *hourly_tier_counts[idx].entry(tier.to_string()).or_insert(0) += 0;
                        *hourly_agent_counts[idx].entry(agent_key.clone()).or_insert(0) += 0;
                    }
                }
            }

            // Read metrics strictly reflect cache reads so autonomous writes/syncs don't skew hit rates.
            if !is_read {
                continue;
            }
            let in_7d = created_epoch >= cutoff_7d;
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

            if let Some(dt) = chrono::DateTime::from_timestamp(created_epoch, 0) {
                let day_key = dt.format("%m-%d").to_string();
                if let Some(&idx) = daily_idx.get(&day_key) {
                    let pt = &mut daily_7d[idx];
                    pt.calls += 1;
                    if hit {
                        pt.hits += 1;
                        pt.tokens_served += tokens;
                        match tier {
                            "l0" => pt.l0_hits += 1,
                            "l1" => pt.l1_hits += 1,
                            _ => pt.l2_hits += 1,
                        }
                    }
                }
            }

            if let Some(ts) = tiers.iter_mut().find(|t| t.tier == tier) {
                ts.calls_total += 1;
                if hit {
                    ts.hits_total += 1;
                    if created_epoch >= ts.last_hit_epoch {
                        ts.last_hit_epoch = created_epoch;
                        ts.last_hit_at = Some(created_at.clone());
                    }
                }
                if in_7d {
                    ts.calls_7d += 1;
                    if hit {
                        ts.hits_7d += 1;
                        ts.tokens_served_7d += tokens;
                    }
                }
            }

            *flow_all.entry((tier.to_string(), agent_key.clone())).or_insert(0) += 1;
            if in_7d {
                *flow_7d.entry((tier.to_string(), agent_key.clone())).or_insert(0) += 1;
            }
            let entry = agent_map.entry(agent_key.clone()).or_insert_with(|| {
                (
                    AgentCacheUsage {
                        agent: agent_key,
                        ..Default::default()
                    },
                    BTreeSet::new(),
                )
            });
            let usage = &mut entry.0;
            if !channel.trim().is_empty() {
                entry.1.insert(channel);
            }
            usage.calls_total += 1;
            if hit {
                usage.hits_total += 1;
            }
            if in_7d {
                usage.calls_7d += 1;
                if hit {
                    usage.hits_7d += 1;
                    match tier {
                        "l0" => usage.l0_hits_7d += 1,
                        "l1" => usage.l1_hits_7d += 1,
                        _ => usage.l2_hits_7d += 1,
                    }
                }
            }
            if created_epoch >= usage.last_active_epoch {
                usage.last_active_epoch = created_epoch;
                usage.last_active_at = Some(created_at);
            }
        }

        for (idx, bucket) in hourly_24h.iter_mut().enumerate() {
            bucket.top_tier = hourly_tier_counts[idx]
                .iter()
                .filter(|(_, &cnt)| cnt > 0)
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(k, _)| k.clone())
                .unwrap_or_default();
            bucket.top_agent = hourly_agent_counts[idx]
                .iter()
                .filter(|(_, &cnt)| cnt > 0)
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(k, _)| k.clone())
                .unwrap_or_default();
            bucket.latest_event_id = hourly_latest_read[idx]
                .or(hourly_latest_any[idx])
                .map(|(_, id)| id);
        }

        let mut by_agent: Vec<AgentCacheUsage> = agent_map
            .into_values()
            .map(|(mut usage, channels)| {
                usage.channels = channels.into_iter().collect();
                usage
            })
            .collect();
        by_agent.sort_by(|a, b| {
            b.calls_7d
                .cmp(&a.calls_7d)
                .then_with(|| b.calls_total.cmp(&a.calls_total))
                .then_with(|| a.agent.cmp(&b.agent))
        });

        let chosen_flows = if flow_7d.is_empty() { flow_all } else { flow_7d };
        let mut tier_agent_flows: Vec<CacheFlowEdge> = chosen_flows
            .into_iter()
            .map(|((tier, agent), count)| CacheFlowEdge { tier, agent, count })
            .collect();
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
            tokens_served_7d,
            tiers,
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
