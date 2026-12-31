use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use memory_core::{
    audit_project_memories, evaluate_anchors, find_git_worktree_root, get_memory,
    get_project_context_for_cwd, ground_anchors, list_memories, now_iso_and_epoch,
    rollback_organize_run_brief, run_agent_organize_with_runner, search_memories, upsert_memory,
    write_l0, AnchorVerdict, CliAgentInfo, CliLaunchKind, CliRunnerOutput, MemoryAnchor, MemoryDb,
    MemoryInput, NewEvent, OrganizeRequest, OrganizeWriteMode,
};
use serde_json::json;
use tempfile::TempDir;

fn make_agent() -> CliAgentInfo {
    CliAgentInfo {
        id: "claude".into(),
        label: "Claude Code".into(),
        available: true,
        executable_path: Some(PathBuf::from("/usr/local/bin/claude")),
        launch_kind: CliLaunchKind::Direct,
        models: vec!["default".into()],
        efforts: vec!["medium".into()],
        supports_effort: true,
        default_model: "default".into(),
        default_effort: "medium".into(),
    }
}

fn seed_ev(
    db: &MemoryDb,
    uid: &str,
    session_id: &str,
    project: &str,
    project_path: &str,
    content: &str,
    ts_epoch: i64,
) -> i64 {
    db.insert_events_batch(&[NewEvent {
        event_uid: uid.into(),
        source: "claude".into(),
        session_id: session_id.into(),
        project: project.into(),
        project_path: project_path.into(),
        title: format!("Session {session_id}"),
        role: "user".into(),
        content: content.into(),
        raw_tool_summary: String::new(),
        ts: "2026-12-30T10:00:00Z".into(),
        ts_epoch,
        meta_json: "{}".into(),
        origin_path: "test".into(),
    }])
    .unwrap();
    db.conn()
        .query_row("SELECT id FROM events WHERE event_uid = ?1", [uid], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
}

fn mk_card(
    db: &MemoryDb,
    project: &str,
    kind: &str,
    title: &str,
    body: &str,
    auto_load: bool,
    anchors: Vec<MemoryAnchor>,
) -> memory_core::MemoryRecord {
    upsert_memory(
        db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: project.into(),
            tier: "l1".into(),
            kind: kind.into(),
            title: title.into(),
            summary: title.into(),
            body: body.into(),
            status: Some("active".into()),
            auto_load,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("manual".into()),
            anchors,
            superseded_by_id: None,
        },
    )
    .unwrap()
}

fn set_ts(db: &MemoryDb, id: &str, ts: &str) {
    db.conn()
        .execute(
            "UPDATE memories SET created_at = ?2, updated_at = ?2 WHERE id = ?1",
            rusqlite::params![id, ts],
        )
        .unwrap();
}

#[test]
fn ground_anchors_verifies_real_strips_hallucinated_and_caps_at_three() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("src/a")).unwrap();
    fs::create_dir_all(root.join("src/b")).unwrap();
    fs::write(root.join("src/watcher.rs"), "pub const LIVE_SIGNAL: &str = \".live-signal\";\n").unwrap();
    fs::write(root.join("src/a/dup.rs"), "pub fn one() {}\n").unwrap();
    fs::write(root.join("src/b/dup.rs"), "pub fn two() {}\n").unwrap();
    fs::write(root.join("src/f1.rs"), "pub fn alpha() {}\n").unwrap();
    fs::write(root.join("src/f2.rs"), "pub fn beta() {}\n").unwrap();
    fs::write(root.join("src/f3.rs"), "pub fn gamma() {}\n").unwrap();

    let explicit = vec![
        // Real path + real symbol
        MemoryAnchor {
            path: "src/watcher.rs".into(),
            symbol: Some(".live-signal".into()),
        },
        // Non-existent path -> dropped
        MemoryAnchor {
            path: "src/missing.rs".into(),
            symbol: Some("ghost".into()),
        },
        // Real file + missing symbol -> downgraded to path-only
        MemoryAnchor {
            path: "src/f1.rs".into(),
            symbol: Some("DOES_NOT_EXIST".into()),
        },
        // Secret-like symbol -> stripped to path-only
        MemoryAnchor {
            path: "src/f2.rs".into(),
            symbol: Some("sk-1234567890abcdefghijklmnop".into()),
        },
        // Unique basename auto-resolved + extra file to verify cap=3
        MemoryAnchor {
            path: "f3.rs".into(),
            symbol: Some("gamma".into()),
        },
        // Ambiguous basename -> dropped
        MemoryAnchor {
            path: "dup.rs".into(),
            symbol: None,
        },
    ];

    let grounded = ground_anchors(root, &explicit, "");
    assert_eq!(grounded.len(), 3, "must cap at 3 anchors: {grounded:?}");
    assert!(grounded.iter().any(|a| a.path == "src/watcher.rs" && a.symbol.as_deref() == Some(".live-signal")));
    assert!(grounded.iter().any(|a| a.path == "src/f3.rs" && a.symbol.as_deref() == Some("gamma")));
    assert!(grounded.iter().all(|a| a.path != "src/missing.rs" && !a.path.ends_with("dup.rs")));
    assert!(grounded
        .iter()
        .all(|a| a.symbol.as_deref() != Some("DOES_NOT_EXIST")));
    assert!(grounded
        .iter()
        .all(|a| !a.symbol.as_deref().unwrap_or("").starts_with("sk-")));
}

#[test]
fn evaluate_anchors_is_worktree_safe_and_stateless() {
    let tmp = TempDir::new().unwrap();
    let wt_a = tmp.path().join("wt-main");
    let wt_b = tmp.path().join("wt-refactor");
    fs::create_dir_all(wt_a.join("src")).unwrap();
    fs::create_dir_all(wt_b.join("src")).unwrap();
    // Simulate Orca/Git worktrees where `.git` is a regular file.
    fs::write(wt_a.join(".git"), "gitdir: /repo/.git/worktrees/main\n").unwrap();
    fs::write(wt_b.join(".git"), "gitdir: /repo/.git/worktrees/refactor\n").unwrap();

    fs::write(
        wt_a.join("src/watcher.rs"),
        "// unrelated formatting change\npub const SIGNAL: &str = \".live-signal\";\n",
    )
    .unwrap();
    fs::write(
        wt_b.join("src/watcher.rs"),
        "pub const SIGNAL: &str = \".renamed-signal\";\n",
    )
    .unwrap();

    assert_eq!(find_git_worktree_root(&wt_a.join("src")), Some(wt_a.clone()));
    assert_eq!(find_git_worktree_root(&wt_b.join("src")), Some(wt_b.clone()));

    let anchor = vec![MemoryAnchor {
        path: "src/watcher.rs".into(),
        symbol: Some(".live-signal".into()),
    }];
    assert_eq!(evaluate_anchors(Some(&wt_a), &anchor), AnchorVerdict::Verified);
    assert_eq!(evaluate_anchors(Some(&wt_b), &anchor), AnchorVerdict::Suppressed);

    let db = MemoryDb::open_in_memory().unwrap();
    let card = mk_card(&db, "demo", "pitfall", "Only watch .live-signal", "Keep watcher on .live-signal", true, anchor);

    // Worktree B suppresses card silently without mutating DB.
    let ctx_b = get_project_context_for_cwd(&db, "demo", 2000, false, Some(&wt_b)).unwrap();
    assert!(ctx_b.l1_cards.is_empty());
    assert_eq!(get_memory(&db, &card.id).unwrap().unwrap().status, "active");

    // Worktree A still sees the card.
    let ctx_a = get_project_context_for_cwd(&db, "demo", 2000, false, Some(&wt_a)).unwrap();
    assert_eq!(ctx_a.l1_cards.len(), 1);
    assert_eq!(ctx_a.l1_cards[0].id, card.id);
}

#[test]
fn audit_project_memories_dry_run_then_apply() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join(".git")).unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("src/ok.rs"), "pub fn ok_symbol() {}\n").unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    let ok_card = mk_card(
        &db,
        "aud",
        "rule",
        "OK card",
        "Anchored to live file",
        true,
        vec![MemoryAnchor {
            path: "src/ok.rs".into(),
            symbol: Some("ok_symbol".into()),
        }],
    );
    let dead_card = mk_card(
        &db,
        "aud",
        "pitfall",
        "Dead card",
        "Anchored to removed file",
        true,
        vec![MemoryAnchor {
            path: "src/gone.rs".into(),
            symbol: None,
        }],
    );
    let unanchored = mk_card(&db, "aud", "rule", "Global invariant", "No file anchor", true, vec![]);

    let dry = audit_project_memories(&db, "aud", tmp.path(), false).unwrap();
    assert_eq!(dry.verified.len(), 1);
    assert_eq!(dry.unanchored.len(), 1);
    assert_eq!(dry.mismatched.len(), 1);
    assert_eq!(dry.invalidated_count, 0);
    assert_eq!(get_memory(&db, &dead_card.id).unwrap().unwrap().status, "active");

    let applied = audit_project_memories(&db, "aud", tmp.path(), true).unwrap();
    assert_eq!(applied.invalidated_count, 1);
    assert_eq!(get_memory(&db, &dead_card.id).unwrap().unwrap().status, "stale");
    assert_eq!(get_memory(&db, &ok_card.id).unwrap().unwrap().status, "active");
    assert_eq!(get_memory(&db, &unanchored.id).unwrap().unwrap().status, "active");
}

#[test]
fn incremental_organize_preserves_existing_l0_even_at_reground_interval() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    seed_ev(&db, "inc-ev-1", "s1", "inc-l0", "/work/inc-l0", "Add small helper function.", now - 50);
    let brief = "CORE_L0_INVARIANT: pure Rust zero Node runtime [ev:1]";
    write_l0(&db, "inc-l0", brief, Some("manual")).unwrap();

    // Seed 8 brief_updated runs so prior_brief_updates % L0_REGROUND_INTERVAL == 0.
    for i in 0..8 {
        db.conn()
            .execute(
                "INSERT INTO organize_runs (
                    id, project, trigger, agent_id, model, effort,
                    events_consumed, native_memories_consumed, input_tokens, output_tokens,
                    cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                    previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                    l1_snapshot_json
                ) VALUES (?1, 'inc-l0', 'auto', 'claude', '', '', 1, 0, 10, 5, 0, 0, 1, 1, NULL, 'b', 'ok', '', '2026-12-20T00:00:00Z', ?2, '')",
                rusqlite::params![format!("r-{i}"), now - 100 + i],
            )
            .unwrap();
    }

    // Incremental run MUST keep `<existing_l0>`.
    let seen_inc = Arc::new(Mutex::new(String::new()));
    let seen_inc_cl = seen_inc.clone();
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "inc-l0".into(),
            since_event_id: Some(0),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |spec, _c, _cb| {
            *seen_inc_cl.lock().unwrap() = spec.stdin_text.clone().unwrap_or_default();
            Ok(CliRunnerOutput {
                stdout: json!({"result": json!({"brief": null, "cards": [], "obsolete_memory_ids": []}).to_string()}).to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    // Match the actual section header (`<existing_l0>\n`), not the bare tag name that also
    // appears inside the prepended system contract's rules.
    assert!(seen_inc.lock().unwrap().contains("<existing_l0>\n"));
    assert!(seen_inc.lock().unwrap().contains("CORE_L0_INVARIANT"));

    // Full run still omits `<existing_l0>` to reground.
    let seen_full = Arc::new(Mutex::new(String::new()));
    let seen_full_cl = seen_full.clone();
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "inc-l0".into(),
            since_event_id: None,
            since_native_mtime: None,
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |spec, _c, _cb| {
            *seen_full_cl.lock().unwrap() = spec.stdin_text.clone().unwrap_or_default();
            Ok(CliRunnerOutput {
                stdout: json!({"result": json!({"brief": null, "cards": [], "obsolete_memory_ids": []}).to_string()}).to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert!(!seen_full.lock().unwrap().contains("<existing_l0>\n"));
    assert!(!seen_full.lock().unwrap().contains("CORE_L0_INVARIANT"));
}

#[test]
fn direct_apply_supersedes_strong_drops_weak_and_rolls_back_anchors() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join(".git")).unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("src/store.rs"), "pub struct SqliteStore;\n").unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "sup-ev-1",
        "s1",
        "sup-app",
        &tmp.path().to_string_lossy(),
        "Confirmed migration of session store from Redis to SqliteStore.",
        now - 30,
    );

    let orig_anchor = vec![MemoryAnchor {
        path: "src/store.rs".into(),
        symbol: Some("SqliteStore".into()),
    }];
    let old_card = mk_card(
        &db,
        "sup-app",
        "decision",
        "Session Store Backend",
        "Previously persisted active sessions inside Redis cluster.",
        true,
        orig_anchor.clone(),
    );

    // 1. Weak challenger (0.65) contradicting existing active card must be dropped.
    let weak_res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "sup-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [{
                            "kind": "decision",
                            "title": "Session Store Backend",
                            "content": "Tentative suggestion to try Memcached instead.",
                            "confidence": 0.65,
                            "evidence_event_ids": [ev1]
                        }],
                        "obsolete_memory_ids": []
                    }).to_string()
                }).to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert!(weak_res.cards.is_empty());
    assert_eq!(get_memory(&db, &old_card.id).unwrap().unwrap().status, "active");

    // 2. Strong verified card (0.90) supersedes old card cleanly into `stale` with `superseded_by_id`.
    let strong_res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "sup-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [{
                            "kind": "decision",
                            "title": "Session Store Backend",
                            "content": "Use embedded SqliteStore instead of Redis cluster.",
                            "confidence": 0.90,
                            "evidence_event_ids": [ev1],
                            "anchors": [{"path": "src/store.rs", "symbol": "SqliteStore"}]
                        }],
                        "obsolete_memory_ids": []
                    }).to_string()
                }).to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    let new_id = strong_res.cards[0].memory_id.clone().unwrap();
    let old_after = get_memory(&db, &old_card.id).unwrap().unwrap();
    assert_eq!(old_after.status, "stale");
    assert!(!old_after.auto_load);
    assert_eq!(old_after.superseded_by_id.as_deref(), Some(new_id.as_str()));

    let new_rec = get_memory(&db, &new_id).unwrap().unwrap();
    assert_eq!(new_rec.anchors, orig_anchor);

    let hits = search_memories(&db, "Session Store Backend", Some("sup-app"), Some("project"), Some("l1"), 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, new_id);

    // 3. Rollback restores old card status, superseded_by_id=None, and original anchors.
    let run_id = strong_res.run_id.unwrap();
    rollback_organize_run_brief(&db, &run_id).unwrap();
    let old_rb = get_memory(&db, &old_card.id).unwrap().unwrap();
    assert_eq!(old_rb.status, "active");
    assert!(old_rb.auto_load);
    assert_eq!(old_rb.superseded_by_id, None);
    assert_eq!(old_rb.anchors, orig_anchor);
}

#[test]
fn hot_slot_eviction_protects_rules_before_decisions() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-rule-protect-1",
        "s1",
        "rp-app",
        "/work/rp-app",
        "Adopt new API pagination contract.",
        now - 20,
    );

    // Oldest card is a durable `rule`; cards 1..11 are newer `decision`s.
    let old_rule = mk_card(&db, "rp-app", "rule", "Oldest Durable Rule", "Never leak secrets in logs.", true, vec![]);
    set_ts(&db, &old_rule.id, "2026-11-01T00:00:00Z");

    let oldest_decision = mk_card(&db, "rp-app", "decision", "Oldest Decision Zero", "Initial choice zero for API pagination.", true, vec![]);
    set_ts(&db, &oldest_decision.id, "2026-12-01T00:01:00Z");

    for i in 1..11 {
        let c = mk_card(
            &db,
            "rp-app",
            "decision",
            &format!("Decision Slot {i:02}"),
            &format!("Distinct body for slot {i:02} module."),
            true,
            vec![],
        );
        set_ts(&db, &c.id, &format!("2026-12-01T00:{:02}:00Z", i + 1));
    }

    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "rp-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [{
                            "kind": "decision",
                            "title": "Cursor Pagination Standard",
                            "content": "Use opaque cursor tokens for timeline listing endpoints.",
                            "confidence": 0.90,
                            "evidence_event_ids": [ev1]
                        }],
                        "obsolete_memory_ids": []
                    }).to_string()
                }).to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();

    assert!(get_memory(&db, &old_rule.id).unwrap().unwrap().auto_load, "durable rule must remain hot");
    assert!(!get_memory(&db, &oldest_decision.id).unwrap().unwrap().auto_load, "oldest decision must be evicted first");
    let hot_count = list_memories(&db, Some("project"), Some("rp-app"), Some("l1"), Some("active"))
        .unwrap()
        .into_iter()
        .filter(|m| m.auto_load)
        .count();
    assert_eq!(hot_count, 12);
}
