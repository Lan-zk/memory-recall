use std::fs;
use std::process::Command;

use memory_core::text::epoch_to_iso_and_secs;
use memory_core::{
    build_handoff_draft, invalidate_memory, list_handoffs, migrate_session_native,
    migrate_session_native_with_options, save_handoff, target_migration_support, upsert_memory,
    HandoffDraftRequest, MemoryDb, MemoryError, MemoryHome, MemoryInput, MigrationRequest,
    MigrationSupport, NewEvent, SaveHandoffRequest, TargetRoots,
};
use rusqlite::{params, Connection};
use serde_json::json;
use tempfile::TempDir;

fn make_event(
    uid: &str,
    source: &str,
    session_id: &str,
    project: &str,
    project_path: &str,
    title: &str,
    role: &str,
    content: &str,
    ts_epoch: i64,
) -> NewEvent {
    NewEvent {
        event_uid: uid.to_string(),
        source: source.to_string(),
        session_id: session_id.to_string(),
        project: project.to_string(),
        project_path: project_path.to_string(),
        title: title.to_string(),
        role: role.to_string(),
        content: content.to_string(),
        raw_tool_summary: String::new(),
        ts: epoch_to_iso_and_secs(ts_epoch).0,
        ts_epoch,
        origin_path: "test".to_string(),
        meta_json: String::new(),
    }
}

fn make_memory_input(
    scope: &str,
    project: &str,
    kind: &str,
    title: &str,
    body: &str,
    auto_load: bool,
) -> MemoryInput {
    MemoryInput {
        id: None,
        scope: scope.into(),
        project: project.into(),
        tier: "l1".into(),
        kind: kind.into(),
        title: title.into(),
        summary: String::new(),
        body: body.into(),
        status: Some("active".into()),
        auto_load,
        source_session_id: None,
        source_event_id: None,
        source_agent: None,
        anchors: Vec::new(),
        superseded_by_id: None,
    }
}

fn setup_cursor_dbs(targets: &TargetRoots, project_path: &str, composer_data: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let ws_dir = targets.cursor_workspace_storage_dir.join("ws-hardening");
    fs::create_dir_all(&ws_dir).unwrap();
    fs::write(
        ws_dir.join("workspace.json"),
        json!({ "folder": format!("file://{project_path}") }).to_string(),
    )
    .unwrap();
    let ws_db = ws_dir.join("state.vscdb");
    let wsc = Connection::open(&ws_db).unwrap();
    wsc.execute_batch("CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT);")
        .unwrap();
    wsc.execute(
        "INSERT INTO ItemTable (key, value) VALUES ('composer.composerData', ?1)",
        params![composer_data],
    )
    .unwrap();
    drop(wsc);

    let global_dir = targets
        .cursor_workspace_storage_dir
        .parent()
        .unwrap()
        .join("globalStorage");
    fs::create_dir_all(&global_dir).unwrap();
    let global_db = global_dir.join("state.vscdb");
    let gc = Connection::open(&global_db).unwrap();
    gc.execute_batch("CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value TEXT);")
        .unwrap();
    drop(gc);

    (ws_db, global_db)
}

#[test]
fn tail_queries_capture_latest_corrections_in_long_sessions() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mem-home"));
    home.ensure_dirs().unwrap();
    let targets = TargetRoots::under_root(tmp.path().join("targets"));
    let db = MemoryDb::open_in_memory().unwrap();

    // 5002 early events (mostly tool calls) so both get_session_detail(200) and
    // get_session_detail(5000) would drop the latest corrections at the tail.
    let base_ts = 1_775_000_000i64;
    let mut events = Vec::with_capacity(5006);
    events.push(make_event(
        "ev-early-user",
        "claude",
        "long-s1",
        "demo-app",
        "/tmp/nonexistent-demo-app",
        "Long refactoring session",
        "user",
        "EARLY_INITIAL_PROMPT_DO_NOT_EXPECT_ONLY_THIS",
        base_ts,
    ));
    for i in 1..5002 {
        events.push(make_event(
            &format!("ev-tool-{i}"),
            "claude",
            "long-s1",
            "demo-app",
            "/tmp/nonexistent-demo-app",
            "Long refactoring session",
            "tool",
            &format!("tool output chunk {i}"),
            base_ts + i as i64,
        ));
    }
    events.push(make_event(
        "ev-tail-u1",
        "claude",
        "long-s1",
        "demo-app",
        "/tmp/nonexistent-demo-app",
        "Long refactoring session",
        "user",
        "TAIL_CORRECTION_USER_USE_SQLITE_BACKUP_API",
        base_ts + 5010,
    ));
    events.push(make_event(
        "ev-tail-a1",
        "claude",
        "long-s1",
        "demo-app",
        "/tmp/nonexistent-demo-app",
        "Long refactoring session",
        "assistant",
        "TAIL_CORRECTION_ASSISTANT_SWITCHED_TO_BACKUP_API",
        base_ts + 5011,
    ));
    events.push(make_event(
        "ev-tail-s1",
        "claude",
        "long-s1",
        "demo-app",
        "/tmp/nonexistent-demo-app",
        "Long refactoring session",
        "summary",
        "TAIL_SUMMARY_READY_FOR_HANDOFF",
        base_ts + 5012,
    ));
    db.insert_events_batch(&events).unwrap();

    // 1. build_handoff_draft uses get_session_tail_turns(sid, 6)
    let draft = build_handoff_draft(
        &db,
        &HandoffDraftRequest {
            project: "demo-app".into(),
            title: None,
            target_agent: "codex".into(),
            session_ids: vec!["long-s1".into()],
            event_ids: vec![],
            memory_ids: vec![],
            next_steps: None,
            include_open_questions: false,
        },
    )
    .unwrap();
    assert!(draft.content_md.contains("TAIL_CORRECTION_USER_USE_SQLITE_BACKUP_API"));
    assert!(draft.content_md.contains("TAIL_CORRECTION_ASSISTANT_SWITCHED_TO_BACKUP_API"));
    assert!(draft.content_md.contains("TAIL_SUMMARY_READY_FOR_HANDOFF"));

    // 2. migrate_session_native_with_options uses get_session_events_tail(sid, 5000)
    let mig = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "long-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    let written = fs::read_to_string(&mig.target_path).unwrap();
    assert!(written.contains("TAIL_CORRECTION_USER_USE_SQLITE_BACKUP_API"));
    assert!(written.contains("TAIL_CORRECTION_ASSISTANT_SWITCHED_TO_BACKUP_API"));
    assert!(written.contains("TAIL_SUMMARY_READY_FOR_HANDOFF"));
}

#[test]
fn handoff_draft_rejects_cross_project_private_stale_ids_and_redacts_titles() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mem-home"));
    home.ensure_dirs().unwrap();
    let targets = TargetRoots::under_root(tmp.path().join("targets"));
    let db = MemoryDb::open_in_memory().unwrap();

    db.insert_events_batch(&[
        make_event(
            "a1",
            "claude",
            "sess-a",
            "proj-a",
            "/tmp/no-git-a",
            "Alpha session",
            "user",
            "Alpha turn",
            1_775_000_100,
        ),
        make_event(
            "a-priv",
            "claude",
            "sess-a-priv",
            "proj-a",
            "/tmp/no-git-a",
            "Private session",
            "user",
            "Sensitive private note",
            1_775_000_110,
        ),
        make_event(
            "b1",
            "claude",
            "sess-b",
            "proj-b",
            "/tmp/no-git-b",
            "Beta session",
            "user",
            "Beta secret context",
            1_775_000_120,
        ),
    ])
    .unwrap();
    db.set_session_private("sess-a-priv", true).unwrap();

    let ev_b: i64 = db
        .conn()
        .query_row("SELECT id FROM events WHERE event_uid='b1'", [], |r| r.get(0))
        .unwrap();
    let ev_priv: i64 = db
        .conn()
        .query_row("SELECT id FROM events WHERE event_uid='a-priv'", [], |r| r.get(0))
        .unwrap();

    let mem_a_active = upsert_memory(
        &db,
        &make_memory_input("project", "proj-a", "decision", "Use safe key", "Safe decision body", true),
    )
    .unwrap();
    // Inject raw secrets directly into DB titles to verify handoff draft redacts titles on read.
    db.conn()
        .execute(
            "UPDATE memories SET title = 'Key sk-proj-1234567890abcdef123456 rotated' WHERE id = ?1",
            params![mem_a_active.id],
        )
        .unwrap();
    db.conn()
        .execute(
            "UPDATE sessions SET title = 'Debug sk-9876543210abcdefghijklmnop leak' WHERE session_id = 'sess-a'",
            [],
        )
        .unwrap();

    let mem_a_stale = upsert_memory(
        &db,
        &make_memory_input("project", "proj-a", "rule", "Old rule", "Deprecated", false),
    )
    .unwrap();
    invalidate_memory(&db, &mem_a_stale.id).unwrap();

    let mem_b = upsert_memory(
        &db,
        &make_memory_input("project", "proj-b", "decision", "Other project decision", "Belongs to proj-b", false),
    )
    .unwrap();

    let mem_global = upsert_memory(
        &db,
        &make_memory_input("global", "global", "preference", "Global Rust pref", "Keep 0 warnings", false),
    )
    .unwrap();

    // Reject stale memory
    assert!(matches!(
        build_handoff_draft(
            &db,
            &HandoffDraftRequest {
                project: "proj-a".into(),
                title: None,
                target_agent: "codex".into(),
                session_ids: vec![],
                event_ids: vec![],
                memory_ids: vec![mem_a_stale.id],
                next_steps: None,
                include_open_questions: false,
            },
        ),
        Err(MemoryError::InvalidInput(_))
    ));

    // Reject cross-project memory
    assert!(matches!(
        build_handoff_draft(
            &db,
            &HandoffDraftRequest {
                project: "proj-a".into(),
                title: None,
                target_agent: "codex".into(),
                session_ids: vec![],
                event_ids: vec![],
                memory_ids: vec![mem_b.id],
                next_steps: None,
                include_open_questions: false,
            },
        ),
        Err(MemoryError::InvalidInput(_))
    ));

    // Reject cross-project session & private session
    for bad_sid in ["sess-b", "sess-a-priv"] {
        assert!(matches!(
            build_handoff_draft(
                &db,
                &HandoffDraftRequest {
                    project: "proj-a".into(),
                    title: None,
                    target_agent: "codex".into(),
                    session_ids: vec![bad_sid.into()],
                    event_ids: vec![],
                    memory_ids: vec![],
                    next_steps: None,
                    include_open_questions: false,
                },
            ),
            Err(MemoryError::InvalidInput(_))
        ));
    }

    // Reject cross-project event & private event
    for bad_eid in [ev_b, ev_priv] {
        assert!(matches!(
            build_handoff_draft(
                &db,
                &HandoffDraftRequest {
                    project: "proj-a".into(),
                    title: None,
                    target_agent: "codex".into(),
                    session_ids: vec![],
                    event_ids: vec![bad_eid],
                    memory_ids: vec![],
                    next_steps: None,
                    include_open_questions: false,
                },
            ),
            Err(MemoryError::InvalidInput(_))
        ));
    }

    // Reject migrating a private session natively
    assert!(matches!(
        migrate_session_native(
            &db,
            &home,
            &targets,
            &MigrationRequest {
                session_id: "sess-a-priv".into(),
                target_agent: "codex".into(),
                selected_event_ids: None,
                force_new: false,
                allow_experimental: false,
            },
        ),
        Err(MemoryError::InvalidInput(_))
    ));

    // Active project + global memories and valid session succeed with redacted titles
    let ok = build_handoff_draft(
        &db,
        &HandoffDraftRequest {
            project: "proj-a".into(),
            title: None,
            target_agent: "codex".into(),
            session_ids: vec!["sess-a".into()],
            event_ids: vec![],
            memory_ids: vec![mem_a_active.id, mem_global.id],
            next_steps: None,
            include_open_questions: false,
        },
    )
    .unwrap();
    assert!(ok.redacted_count >= 2);
    assert!(!ok.content_md.contains("sk-proj-1234567890abcdef123456"));
    assert!(!ok.content_md.contains("sk-9876543210abcdefghijklmnop"));
    assert!(ok.content_md.contains("Global Rust pref"));

    // save_handoff rejects empty and traversal paths
    for bad_repo in ["", "   ", "../escape", "/tmp/repo/../escape"] {
        assert!(matches!(
            save_handoff(
                &db,
                &home,
                &SaveHandoffRequest {
                    draft: ok.clone(),
                    set_active_next: false,
                    write_repo_file: Some(bad_repo.into()),
                },
            ),
            Err(MemoryError::InvalidInput(_))
        ));
    }

    #[cfg(unix)]
    {
        let repo = tmp.path().join("repo");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, repo.join(".ai-memory")).unwrap();
        assert!(matches!(
            save_handoff(
                &db,
                &home,
                &SaveHandoffRequest {
                    draft: ok,
                    set_active_next: false,
                    write_repo_file: Some(repo.to_string_lossy().into_owned()),
                },
            ),
            Err(MemoryError::InvalidInput(_))
        ));
    }
}

#[test]
fn migration_reuse_fingerprint_tracks_growth_selection_and_l0_option() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mem-home"));
    home.ensure_dirs().unwrap();
    let targets = TargetRoots::under_root(tmp.path().join("targets"));
    let db = MemoryDb::open_in_memory().unwrap();

    db.insert_events_batch(&[
        make_event(
            "r1",
            "claude",
            "reuse-s1",
            "demo-app",
            "/tmp/no-git-reuse",
            "Reuse session",
            "user",
            "First question",
            1_775_001_000,
        ),
        make_event(
            "r2",
            "claude",
            "reuse-s1",
            "demo-app",
            "/tmp/no-git-reuse",
            "Reuse session",
            "assistant",
            "First answer",
            1_775_001_001,
        ),
    ])
    .unwrap();
    let e1: i64 = db
        .conn()
        .query_row("SELECT id FROM events WHERE event_uid='r1'", [], |r| r.get(0))
        .unwrap();

    // 1. Initial migration embeds 16-hex migration_fp comment
    let m1 = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "reuse-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(!m1.reused);
    let rec = list_handoffs(&db, Some("demo-app")).unwrap();
    let fp_marker = rec[0]
        .content_md
        .lines()
        .find(|l| l.starts_with("<!-- migration_fp: "))
        .expect("missing migration_fp metadata comment");
    let fp_hex = fp_marker
        .trim_start_matches("<!-- migration_fp: ")
        .trim_end_matches(" -->");
    assert_eq!(fp_hex.len(), 16);
    assert!(fp_hex.chars().all(|c| c.is_ascii_hexdigit()));

    // 2. Identical request reuses m1
    let m1_reuse = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "reuse-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(m1_reuse.reused);
    assert_eq!(m1_reuse.target_path, m1.target_path);

    // 3. include_l0_brief=true produces a distinct fingerprint and new target file
    let m_l0 = migrate_session_native_with_options(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "reuse-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
        true,
    )
    .unwrap();
    assert!(!m_l0.reused);
    assert_ne!(m_l0.target_path, m1.target_path);

    // 4. Changing selected_event_ids produces a new migration, then reuses that exact subset
    let m_sub = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "reuse-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: Some(vec![e1]),
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(!m_sub.reused);
    assert_ne!(m_sub.target_path, m1.target_path);
    assert_eq!(m_sub.events_written, 1);

    let m_sub_reuse = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "reuse-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: Some(vec![e1]),
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(m_sub_reuse.reused);
    assert_eq!(m_sub_reuse.target_path, m_sub.target_path);

    // 5. Appending a new event invalidates reuse for ALL migration
    db.insert_events_batch(&[make_event(
        "r3",
        "claude",
        "reuse-s1",
        "demo-app",
        "/tmp/no-git-reuse",
        "Reuse session",
        "user",
        "BRAND_NEW_FOLLOWUP_TURN",
        1_775_001_005,
    )])
    .unwrap();

    let m_grown = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "reuse-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(!m_grown.reused);
    assert_ne!(m_grown.target_path, m1.target_path);
    let grown_body = fs::read_to_string(&m_grown.target_path).unwrap();
    assert!(grown_body.contains("BRAND_NEW_FOLLOWUP_TURN"));
}

#[test]
fn zcode_requires_allow_experimental_and_reports_experimental() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mem-home"));
    home.ensure_dirs().unwrap();
    let targets = TargetRoots::under_root(tmp.path().join("targets"));
    fs::create_dir_all(&targets.zcode_root).unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        make_event(
            "z1",
            "claude",
            "zc-s1",
            "demo-app",
            "/tmp/no-git-zc",
            "ZCode test",
            "user",
            "Hello ZCode",
            1_775_002_000,
        ),
        make_event(
            "z2",
            "claude",
            "zc-s1",
            "demo-app",
            "/tmp/no-git-zc",
            "ZCode test",
            "assistant",
            "Hi from assistant",
            1_775_002_001,
        ),
    ])
    .unwrap();

    let (support, _, warn) =
        target_migration_support(&targets, "zcode", "demo-app", "/tmp/no-git-zc");
    assert_eq!(support, MigrationSupport::Experimental);
    assert!(warn.unwrap_or_default().contains("allow_experimental"));

    let blocked = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "zc-s1".into(),
            target_agent: "zcode".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(blocked.support, MigrationSupport::Experimental);
    assert_eq!(blocked.events_written, 0);
    assert!(blocked.target_path.is_empty());
    assert!(!targets.zcode_root.join("sessions").exists());

    let allowed = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "zc-s1".into(),
            target_agent: "zcode".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: true,
        },
    )
    .unwrap();
    assert_eq!(allowed.support, MigrationSupport::Experimental);
    assert_eq!(allowed.events_written, 2);
    assert!(std::path::Path::new(&allowed.target_path).is_file());

    // Calling again without allow_experimental must still be gated (no silent reuse).
    let blocked_again = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "zc-s1".into(),
            target_agent: "zcode".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(!blocked_again.reused);
    assert_eq!(blocked_again.events_written, 0);
    assert_eq!(blocked_again.support, MigrationSupport::Experimental);

    // Calling again with allow_experimental=true reuses and preserves Experimental support.
    let reused = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "zc-s1".into(),
            target_agent: "zcode".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: true,
        },
    )
    .unwrap();
    assert!(reused.reused);
    assert_eq!(reused.support, MigrationSupport::Experimental);
    assert_eq!(reused.target_path, allowed.target_path);
}

#[test]
fn cursor_refuses_corrupt_composer_data_without_overwriting() {
    let cases = [
        "{not valid json",
        r#"{"allComposers":{"bad":true}}"#,
        "[]",
    ];
    for (idx, payload) in cases.iter().enumerate() {
        let tmp = TempDir::new().unwrap();
        let home = MemoryHome::from_path(tmp.path().join("mem-home"));
        home.ensure_dirs().unwrap();
        let targets = TargetRoots::under_root(tmp.path().join("targets"));
        let project_path = format!("/Users/dev/corrupt-cursor-{idx}");
        let (ws_db, global_db) = setup_cursor_dbs(&targets, &project_path, payload);

        let db = MemoryDb::open_in_memory().unwrap();
        db.insert_events_batch(&[make_event(
            "c1",
            "claude",
            "cur-s1",
            "demo-app",
            &project_path,
            "Cursor guard",
            "user",
            "Do not corrupt index",
            1_775_003_000,
        )])
        .unwrap();

        let err = migrate_session_native(
            &db,
            &home,
            &targets,
            &MigrationRequest {
                session_id: "cur-s1".into(),
                target_agent: "cursor".into(),
                selected_event_ids: None,
                force_new: true,
                allow_experimental: false,
            },
        );
        assert!(err.is_err(), "case {idx} ({payload}) should fail");

        let wsc = Connection::open(&ws_db).unwrap();
        let stored: String = wsc
            .query_row(
                "SELECT CAST(value AS TEXT) FROM ItemTable WHERE key='composer.composerData'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, *payload, "case {idx} overwrote existing composerData");

        let gc = Connection::open(&global_db).unwrap();
        let kv_cnt: i64 = gc
            .query_row("SELECT COUNT(*) FROM cursorDiskKV", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kv_cnt, 0, "case {idx} committed cursorDiskKV despite failure");
    }
}

#[test]
fn git_snapshot_included_for_git_repo_and_skipped_for_non_git_dir() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("git-repo");
    fs::create_dir_all(&repo).unwrap();

    let run = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .output()
            .expect("git must be installed for snapshot test");
        assert!(out.status.success(), "git {:?} failed", args);
    };
    run(&["init"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Test User"]);
    fs::write(repo.join("README.md"), "hello\n").unwrap();
    run(&["add", "README.md"]);
    run(&["commit", "-m", "init"]);

    // Modify tracked file for diff --stat and add >20 untracked files for truncation.
    fs::write(repo.join("README.md"), "hello\nworld\n").unwrap();
    for i in 0..23 {
        fs::write(repo.join(format!("extra_{i:02}.txt")), "x").unwrap();
    }

    let plain_dir = tmp.path().join("plain-dir");
    fs::create_dir_all(&plain_dir).unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        make_event(
            "g1",
            "claude",
            "git-s1",
            "git-proj",
            repo.to_str().unwrap(),
            "Git snapshot session",
            "user",
            "Check repo state",
            1_775_004_000,
        ),
        make_event(
            "p1",
            "claude",
            "plain-s1",
            "plain-proj",
            plain_dir.to_str().unwrap(),
            "Plain dir session",
            "user",
            "No git here",
            1_775_004_001,
        ),
    ])
    .unwrap();

    let git_draft = build_handoff_draft(
        &db,
        &HandoffDraftRequest {
            project: "git-proj".into(),
            title: None,
            target_agent: "codex".into(),
            session_ids: vec!["git-s1".into()],
            event_ids: vec![],
            memory_ids: vec![],
            next_steps: None,
            include_open_questions: false,
        },
    )
    .unwrap();
    assert!(git_draft.content_md.contains("## Repository Snapshot"));
    assert!(git_draft.content_md.contains("- Branch: `"));
    assert!(git_draft.content_md.contains("- HEAD: `"));
    assert!(git_draft.content_md.contains("### Working Tree (`git status --short`)"));
    assert!(git_draft.content_md.contains("... (+4 more lines)")); // 1 modified + 23 untracked = 24 lines -> 20 shown + 4 more
    assert!(git_draft.content_md.contains("### Diff Summary (`git diff --stat`)"));

    let plain_draft = build_handoff_draft(
        &db,
        &HandoffDraftRequest {
            project: "plain-proj".into(),
            title: None,
            target_agent: "codex".into(),
            session_ids: vec!["plain-s1".into()],
            event_ids: vec![],
            memory_ids: vec![],
            next_steps: None,
            include_open_questions: false,
        },
    )
    .unwrap();
    assert!(!plain_draft.content_md.contains("## Repository Snapshot"));
}
