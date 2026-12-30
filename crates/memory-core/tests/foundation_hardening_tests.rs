use std::fs;

use memory_core::adapters::generic::import_generic_file;
use memory_core::config::{backup_file, backup_sqlite_file};
use memory_core::text::now_iso_and_epoch;
use memory_core::{
    get_project_context, resolve_project_key, upsert_memory, MemoryDb, MemoryError, MemoryInput,
    NewEvent, SearchQuery, SessionFilter, MEMORY_GUARDRAIL_NOTICE,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;

fn make_event(
    uid: &str,
    source: &str,
    session_id: &str,
    title: &str,
    role: &str,
    content: &str,
    raw_tool_summary: &str,
    ts_epoch: i64,
    meta_json: &str,
) -> NewEvent {
    NewEvent {
        event_uid: uid.to_string(),
        source: source.to_string(),
        session_id: session_id.to_string(),
        project: "demo".to_string(),
        project_path: "/Users/alice/Dev/demo".to_string(),
        title: title.to_string(),
        role: role.to_string(),
        content: content.to_string(),
        raw_tool_summary: raw_tool_summary.to_string(),
        ts: memory_core::text::epoch_to_iso_and_secs(ts_epoch).0,
        ts_epoch,
        origin_path: "test".to_string(),
        meta_json: meta_json.to_string(),
    }
}

#[test]
fn resolve_project_key_unifies_empty_names_worktrees_and_disk_paths() {
    assert_eq!(resolve_project_key(""), "general");
    assert_eq!(resolve_project_key("   \t  "), "general");
    assert_eq!(resolve_project_key("  memory-recall  "), "memory-recall");
    assert_eq!(
        resolve_project_key("/Users/alice/orca/workspaces/my-repo/feat-a"),
        "my-repo"
    );
    assert_eq!(
        resolve_project_key("/Users/alice/dev/my-repo/.worktrees/hotfix"),
        "my-repo"
    );
    assert_eq!(
        resolve_project_key(r"C:\Users\alice\worktrees\win-repo\branch-1"),
        "win-repo"
    );

    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("disk-proj");
    let src_dir = repo.join("src");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&src_dir).unwrap();
    assert_eq!(resolve_project_key(src_dir.to_str().unwrap()), "disk-proj");
}

#[test]
fn backup_sqlite_file_handles_missing_wal_sqlite_and_non_sqlite_fallback() {
    let tmp = TempDir::new().unwrap();
    let backups = tmp.path().join("backups");

    // Missing source -> Ok(None)
    let missing = tmp.path().join("does-not-exist.db");
    assert!(backup_sqlite_file(&missing, &backups, "missing")
        .unwrap()
        .is_none());

    // Valid WAL-mode SQLite file with uncheckpointed rows
    let src_db = tmp.path().join("live.db");
    let conn = Connection::open(&src_db).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL);",
    )
    .unwrap();
    conn.execute("INSERT INTO notes (body) VALUES (?1)", params!["in-wal-row"])
        .unwrap();
    // Keep `conn` open so the committed WAL frame stays live in -wal.
    let backed_up = backup_sqlite_file(&src_db, &backups, "wal")
        .unwrap()
        .expect("expected sqlite backup path");
    assert!(backed_up.exists());
    let verify_conn = Connection::open(&backed_up).unwrap();
    let row_body: String = verify_conn
        .query_row("SELECT body FROM notes WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(row_body, "in-wal-row");
    drop(verify_conn);
    drop(conn);

    // Non-SQLite file falls back to copying main + sibling -wal / -shm
    let bad_db = tmp.path().join("corrupt.db");
    let bad_wal = tmp.path().join("corrupt.db-wal");
    let bad_shm = tmp.path().join("corrupt.db-shm");
    fs::write(&bad_db, b"not a sqlite database").unwrap();
    fs::write(&bad_wal, b"wal-bytes").unwrap();
    fs::write(&bad_shm, b"shm-bytes").unwrap();

    let fallback = backup_sqlite_file(&bad_db, &backups, "corrupt")
        .unwrap()
        .expect("expected fallback backup path");
    assert_eq!(fs::read(&fallback).unwrap(), b"not a sqlite database");
    let mut wal_path_os = fallback.as_os_str().to_os_string();
    wal_path_os.push("-wal");
    let mut shm_path_os = fallback.as_os_str().to_os_string();
    shm_path_os.push("-shm");
    assert_eq!(fs::read(&wal_path_os).unwrap(), b"wal-bytes");
    assert_eq!(fs::read(&shm_path_os).unwrap(), b"shm-bytes");

    // Existing text backup helper stays intact
    let cfg = tmp.path().join("config.json");
    fs::write(&cfg, br#"{"ok":true}"#).unwrap();
    let cfg_backup = backup_file(&cfg, &backups, "cfg")
        .unwrap()
        .expect("expected text backup");
    assert_eq!(fs::read(&cfg_backup).unwrap(), br#"{"ok":true}"#);
}

#[test]
fn insert_events_batch_redacts_secrets_before_sqlite_and_fts() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (_, now) = now_iso_and_epoch();
    let secret_sk = "sk-projSecretValue1234567890";
    let secret_pw = "hunter2SuperSecret";
    let secret_zh = "myCnSecret88";
    let secret_bearer = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc";

    db.insert_events_batch(&[make_event(
        "e-red-1",
        "claude",
        "s-red",
        &format!("Debug Bearer {secret_bearer}"),
        "user",
        &format!("Using key {secret_sk} and password={secret_pw}"),
        &format!("数据库密码：{secret_zh}"),
        now,
        "{}",
    )])
    .unwrap();

    let detail = db.get_session_detail("s-red", 10).unwrap().unwrap();
    assert_eq!(detail.events.len(), 1);
    let ev = &detail.events[0];
    assert!(!ev.content.contains(secret_sk));
    assert!(!ev.content.contains(secret_pw));
    assert!(!ev.title.contains(secret_bearer));
    assert!(!ev.raw_tool_summary.contains(secret_zh));
    assert!(!detail.session.title.contains(secret_bearer));

    for needle in [secret_sk, secret_pw, secret_zh, secret_bearer] {
        let hits = db
            .search_events(&SearchQuery {
                text: needle.to_string(),
                ..Default::default()
            })
            .unwrap();
        assert!(hits.is_empty(), "FTS leaked raw secret: {needle}");
    }

    // Non-secret text remains searchable
    let hits = db
        .search_events(&SearchQuery {
            text: "Using key".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn insert_events_batch_guards_cross_source_session_collisions() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (_, now) = now_iso_and_epoch();

    // First batch establishes `shared-1` as `claude`
    db.insert_events_batch(&[make_event(
        "u1",
        "claude",
        "shared-1",
        "Claude session",
        "user",
        "From Claude",
        "",
        now - 100,
        "{}",
    )])
    .unwrap();

    // Second batch from `codex` with same raw session_id must namespace to `codex:shared-1`
    db.insert_events_batch(&[
        make_event(
            "u2",
            "codex",
            "shared-1",
            "Codex session",
            "user",
            "From Codex 1",
            "",
            now - 90,
            "{}",
        ),
        make_event(
            "u3",
            "codex",
            "shared-1",
            "Codex session",
            "assistant",
            "From Codex 2",
            "",
            now - 80,
            "{}",
        ),
    ])
    .unwrap();

    // Intra-batch collision when sessions table does not yet have `intra-1`
    db.insert_events_batch(&[
        make_event(
            "u4",
            "claude",
            "intra-1",
            "Intra Claude",
            "user",
            "Intra from Claude",
            "",
            now - 70,
            "{}",
        ),
        make_event(
            "u5",
            "opencode",
            "intra-1",
            "Intra OpenCode",
            "user",
            "Intra from OpenCode",
            "",
            now - 60,
            "{}",
        ),
    ])
    .unwrap();

    let claude = db.get_session_detail("shared-1", 10).unwrap().unwrap();
    assert_eq!(claude.session.source, "claude");
    assert_eq!(claude.events.len(), 1);

    let codex = db.get_session_detail("codex:shared-1", 10).unwrap().unwrap();
    assert_eq!(codex.session.source, "codex");
    assert_eq!(codex.events.len(), 2);

    let intra_claude = db.get_session_detail("intra-1", 10).unwrap().unwrap();
    assert_eq!(intra_claude.session.source, "claude");
    assert_eq!(intra_claude.events.len(), 1);

    let intra_oc = db.get_session_detail("opencode:intra-1", 10).unwrap().unwrap();
    assert_eq!(intra_oc.session.source, "opencode");
    assert_eq!(intra_oc.events.len(), 1);

    let sessions = db.list_sessions(&SessionFilter::default()).unwrap();
    assert_eq!(sessions.len(), 4);
}

#[test]
fn tail_queries_return_latest_events_and_turns_in_chronological_order() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (_, now) = now_iso_and_epoch();

    db.insert_events_batch(&[
        make_event("t1", "claude", "s-tail", "Tail", "user", "turn 1", "", now - 50, "{}"),
        make_event("t2", "claude", "s-tail", "Tail", "tool", "[tools: grep]", "grep", now - 40, "{}"),
        make_event("t3", "claude", "s-tail", "Tail", "assistant", "turn 2", "", now - 30, "{}"),
        make_event("t4", "claude", "s-tail", "Tail", "user", "   ", "", now - 25, "{}"),
        make_event("t5", "claude", "s-tail", "Tail", "summary", "turn 3 summary", "", now - 20, "{}"),
        make_event("t6", "claude", "s-tail", "Tail", "tool", "[tools: read]", "read", now - 10, "{}"),
        make_event("t7", "claude", "s-tail", "Tail", "ASSISTANT", "turn 4 final", "", now - 5, "{}"),
    ])
    .unwrap();

    assert!(db.get_session_tail_turns("s-tail", 0).unwrap().is_empty());
    let turns = db.get_session_tail_turns("s-tail", 2).unwrap();
    let turn_contents: Vec<&str> = turns.iter().map(|e| e.content.as_str()).collect();
    assert_eq!(turn_contents, vec!["turn 3 summary", "turn 4 final"]);

    assert!(db.get_session_events_tail("missing", 10).unwrap().is_none());
    let tail = db.get_session_events_tail("s-tail", 3).unwrap().unwrap();
    let tail_uids: Vec<&str> = tail.events.iter().map(|e| e.event_uid.as_str()).collect();
    assert_eq!(tail_uids, vec!["t5", "t6", "t7"]);
}

#[test]
fn compute_session_signals_prioritizes_abort_over_active() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (_, now) = now_iso_and_epoch();

    db.insert_events_batch(&[
        make_event(
            "a1",
            "claude",
            "s-active-abort",
            "Abort while recent",
            "user",
            "Run refactor",
            "",
            now - 30,
            r#"{"agy_running":true}"#,
        ),
        make_event(
            "a2",
            "claude",
            "s-active-abort",
            "Abort while recent",
            "assistant",
            "HTTP 429 rate limit exceeded",
            "",
            now - 20,
            r#"{"agy_running":true}"#,
        ),
        make_event(
            "a3",
            "claude",
            "s-active-clean",
            "Clean active",
            "user",
            "Run refactor",
            "",
            now - 30,
            r#"{"agy_running":true}"#,
        ),
        make_event(
            "a4",
            "claude",
            "s-active-clean",
            "Clean active",
            "assistant",
            "Working smoothly.",
            "",
            now - 20,
            r#"{"agy_running":true}"#,
        ),
    ])
    .unwrap();

    assert_eq!(
        db.get_session_detail("s-active-abort", 10)
            .unwrap()
            .unwrap()
            .session
            .handoff_state,
        "interrupted"
    );
    assert_eq!(
        db.get_session_detail("s-active-clean", 10)
            .unwrap()
            .unwrap()
            .session
            .handoff_state,
        "active"
    );
}

#[test]
fn organize_runs_migrates_l1_snapshot_json_idempotently() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("legacy.db");
    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE organize_runs (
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
        );",
    )
    .unwrap();
    drop(conn);

    // First reopen adds column
    let db = MemoryDb::open(&db_path).unwrap();
    let has_col: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('organize_runs') WHERE name = 'l1_snapshot_json'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(has_col, 1);
    drop(db);

    // Second reopen is idempotent
    let db2 = MemoryDb::open(&db_path).unwrap();
    let has_col_again: i64 = db2
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('organize_runs') WHERE name = 'l1_snapshot_json'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(has_col_again, 1);
}

#[test]
fn generic_adapter_namespaces_short_and_non_uuid_session_ids() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("import.jsonl");
    let uuid_sid = "550e8400-e29b-41d4-a716-446655440000";
    let no_dash_long = "abcdefghijklmnopqrstuvwxyz0123";
    let content = [
        format!(r#"{{"id":"1","session_id":"short","role":"user","content":"msg 1","project":"p"}}"#),
        format!(r#"{{"id":"2","session_id":"{no_dash_long}","role":"user","content":"msg 2","project":"p"}}"#),
        format!(r#"{{"id":"3","session_id":"mytool:already","role":"user","content":"msg 3","project":"p"}}"#),
        format!(r#"{{"id":"4","session_id":"{uuid_sid}","role":"user","content":"msg 4","project":"p"}}"#),
    ]
    .join("\n");
    fs::write(&file, content).unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    let (ins, ign) = import_generic_file(&db, &file, "mytool").unwrap();
    assert_eq!((ins, ign), (4, 0));

    assert!(db.get_session_detail("mytool:short", 5).unwrap().is_some());
    assert!(db.get_session_detail("short", 5).unwrap().is_none());
    assert!(db
        .get_session_detail(&format!("mytool:{no_dash_long}"), 5)
        .unwrap()
        .is_some());
    assert!(db.get_session_detail("mytool:already", 5).unwrap().is_some());
    assert!(db
        .get_session_detail("mytool:mytool:already", 5)
        .unwrap()
        .is_none());
    assert!(db.get_session_detail(uuid_sid, 5).unwrap().is_some());
}

#[test]
fn upsert_memory_protects_ownership_and_exports_guardrail_notice() {
    assert!(MEMORY_GUARDRAIL_NOTICE.contains("Hot summary only"));
    assert!(MEMORY_GUARDRAIL_NOTICE.contains("memory_search"));
    assert!(MEMORY_GUARDRAIL_NOTICE.contains("memory_session_read"));
    assert!(MEMORY_GUARDRAIL_NOTICE.contains("mrecall search"));
    assert!(!MEMORY_GUARDRAIL_NOTICE.contains("memory_l1_write("));

    let db = MemoryDb::open_in_memory().unwrap();
    let original = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-1".into()),
            scope: "project".into(),
            project: "alpha".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Original".into(),
            summary: "".into(),
            body: "Use WAL".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    assert_eq!(original.id, "card-1");

    // Different project rejected
    let err = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-1".into()),
            scope: "project".into(),
            project: "beta".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Hijack".into(),
            summary: "".into(),
            body: "Overwrite".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));

    // Different scope rejected
    let err_scope = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-1".into()),
            scope: "global".into(),
            project: "".into(),
            tier: "l1".into(),
            kind: "preference".into(),
            title: "Hijack scope".into(),
            summary: "".into(),
            body: "Overwrite".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err_scope, MemoryError::InvalidInput(_)));

    // Different tier rejected
    let err_tier = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-1".into()),
            scope: "project".into(),
            project: "alpha".into(),
            tier: "l0".into(),
            kind: "brief".into(),
            title: "Hijack tier".into(),
            summary: "".into(),
            body: "Overwrite".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err_tier, MemoryError::InvalidInput(_)));

    // Same ownership succeeds
    let updated = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-1".into()),
            scope: "project".into(),
            project: "alpha".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Updated".into(),
            summary: "".into(),
            body: "Use WAL + backup API".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    assert_eq!(updated.title, "Updated");
}

#[test]
fn get_project_context_enforces_hot_cold_separation_and_hard_budget() {
    let db = MemoryDb::open_in_memory().unwrap();

    // Oversized CJK L0 (triggers summary + body truncation even at minimum budget=200)
    let huge_l0 = "系统架构规范与核心模块说明。".repeat(80);
    memory_core::write_l0(&db, "ctxproj", &huge_l0, Some("cli")).unwrap();

    // Oversized active handoff
    let huge_handoff = "handoff detail line with context tokens. ".repeat(120);
    db.conn()
        .execute(
            "INSERT INTO handoffs (
                id, project, title, mode, target_agent, source_session_ids_json,
                selected_memory_ids_json, content_md, resume_command, backup_path,
                is_active_next, created_at
            ) VALUES ('ho-1', 'ctxproj', 'Next', 'selective_handoff', 'codex', '[]', '[]', ?1, '', NULL, 1, '2026-12-26T00:00:00Z')",
            params![huge_handoff],
        )
        .unwrap();

    // Oversized global preference MUST NOT be forced past budget
    upsert_memory(
        &db,
        &MemoryInput {
            id: Some("g-big".into()),
            scope: "global".into(),
            project: "".into(),
            tier: "l1".into(),
            kind: "preference".into(),
            title: "Huge Global".into(),
            summary: "".into(),
            body: "global rule text ".repeat(300),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    // Small global preference should fit if room remains
    upsert_memory(
        &db,
        &MemoryInput {
            id: Some("g-small".into()),
            scope: "global".into(),
            project: "".into(),
            tier: "l1".into(),
            kind: "preference".into(),
            title: "Concise".into(),
            summary: "".into(),
            body: "Keep replies brief.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    // Cold L1 card must stay out of opening context even under huge budget
    upsert_memory(
        &db,
        &MemoryInput {
            id: Some("l1-cold".into()),
            scope: "project".into(),
            project: "ctxproj".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Cold Rule".into(),
            summary: "".into(),
            body: "Only load on demand.".into(),
            status: Some("active".into()),
            auto_load: false,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    // Hot L1 card
    upsert_memory(
        &db,
        &MemoryInput {
            id: Some("l1-hot".into()),
            scope: "project".into(),
            project: "ctxproj".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Hot Rule".into(),
            summary: "".into(),
            body: "Always load.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    // Tight budget (clamped to 200): hard cap holds, L0 <= 120, handoff <= 70, g-big excluded
    let tight = get_project_context(&db, "ctxproj", 200).unwrap();
    assert_eq!(tight.budget_tokens, 200);
    assert!(
        tight.total_tokens <= tight.budget_tokens,
        "tight total_tokens {} exceeded budget {}",
        tight.total_tokens,
        tight.budget_tokens
    );
    let tight_l0 = tight.l0_summary.unwrap();
    assert!(tight_l0.token_estimate <= 120);
    let tight_ho = tight.active_handoff.unwrap();
    assert!(memory_core::estimate_tokens(&tight_ho.content_md) <= 70);
    assert!(tight.global_preferences.iter().all(|g| g.id != "g-big"));
    assert!(tight.l1_cards.iter().all(|c| c.auto_load));

    // Generous budget (4000): still excludes cold card and counts it in truncated_cards
    let wide = get_project_context(&db, "ctxproj", 4000).unwrap();
    assert!(wide.total_tokens <= wide.budget_tokens);
    assert_eq!(wide.l1_cards.len(), 1);
    assert_eq!(wide.l1_cards[0].id, "l1-hot");
    assert_eq!(wide.truncated_cards, 1);
    assert!(wide.global_preferences.iter().any(|g| g.id == "g-small"));
}
