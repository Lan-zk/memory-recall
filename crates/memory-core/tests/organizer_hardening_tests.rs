use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use memory_core::{
    build_organize_prompt, get_memory, get_organize_watermark, list_memories, list_organize_runs,
    now_iso_and_epoch, parse_agent_organize_output, preview_organize_scope, read_l0,
    rollback_organize_run_brief, run_agent_organize_with_runner, run_builtin_organize_with_invoker,
    sync_native_memories, upsert_memory, write_l0, AiConfigItem, AiProvider, BuiltinLlmResponse,
    CliAgentInfo, CliLaunchKind, CliRunnerOutput, MemoryDb, MemoryInput, NativeMemoryRoots,
    NewEvent, OrganizeRequest, OrganizeWriteMode,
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
    role: &str,
    content: &str,
    ts_epoch: i64,
) -> i64 {
    db.insert_events_batch(&[NewEvent {
        event_uid: uid.into(),
        source: "claude".into(),
        session_id: session_id.into(),
        project: project.into(),
        project_path: format!("/work/{project}"),
        title: format!("Session {session_id}"),
        role: role.into(),
        content: content.into(),
        raw_tool_summary: String::new(),
        ts: "2026-12-20T10:00:00Z".into(),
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

fn mk_l1(db: &MemoryDb, project: &str, title: &str, body: &str, status: &str, auto_load: bool) -> memory_core::MemoryRecord {
    upsert_memory(
        db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: project.into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: title.into(),
            summary: body.into(),
            body: body.into(),
            status: Some(status.into()),
            auto_load,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("manual".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap()
}

#[test]
fn missing_confidence_defaults_to_half_and_hallucinated_evidence_rejected() {
    let parsed = parse_agent_organize_output(
        "claude",
        &json!({
            "result": json!({
                "brief": null,
                "cards": [
                    {
                        "kind": "rule",
                        "title": "Omitted Confidence Card",
                        "content": "Always run clippy before releasing workspace crates.",
                        "evidence_event_ids": [1]
                    }
                ],
                "obsolete_memory_ids": []
            }).to_string()
        })
        .to_string(),
        None,
    )
    .unwrap();
    assert_eq!(parsed.cards.len(), 1);
    assert!((parsed.cards[0].confidence - 0.50).abs() < 1e-6);

    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-conf-1",
        "s1",
        "conf-app",
        "user",
        "Decision: run cargo clippy and cargo test before tagging a release.",
        now - 100,
    );

    let res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "conf-app".into(),
            include_native_memories: false,
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [
                            {
                                "kind": "rule",
                                "title": "Default Confidence Dropped",
                                "content": "Card with omitted confidence defaults to 0.50 and must be dropped.",
                                "evidence_event_ids": [ev1]
                            },
                            {
                                "kind": "decision",
                                "title": "Hallucinated Evidence Only",
                                "content": "High confidence card citing only nonexistent event ID 999999.",
                                "confidence": 0.95,
                                "evidence_event_ids": [999_999]
                            },
                            {
                                "kind": "decision",
                                "title": "Mixed Real And Fake Evidence",
                                "content": "Valid card citing real event plus one hallucinated ID that must be filtered.",
                                "confidence": 0.88,
                                "evidence_event_ids": [ev1, 888_888]
                            }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();

    assert_eq!(res.cards.len(), 1);
    assert_eq!(res.cards[0].title, "Mixed Real And Fake Evidence");
    assert_eq!(res.cards[0].evidence_event_ids, vec![ev1]);
    let warn = res.raw_warning.unwrap_or_default();
    assert!(warn.contains("unverified evidence"), "warning was: {warn}");
    assert!(warn.contains("dropped 2"), "warning was: {warn}");

    let stored = list_memories(&db, Some("project"), Some("conf-app"), Some("l1"), None).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].title, "Mixed Real And Fake Evidence");
    assert_eq!(stored[0].source_event_id, Some(ev1));
}

#[test]
fn three_tier_admission_hot_cold_native_and_drop() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-t3-1",
        "s1",
        "tier-app",
        "user",
        "Always use SQLite WAL mode with busy_timeout=5000 for local indexing.",
        now - 200,
    );

    // Case A: no native memories fed -> zero-evidence card dropped even at confidence 0.95
    let res_no_nm = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "tier-app".into(),
            include_native_memories: false,
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [
                            {
                                "kind": "rule",
                                "title": "WAL Journal Requirement",
                                "content": "Confidence 0.75 with real event evidence enters hot auto-loaded L1.",
                                "confidence": 0.75,
                                "evidence_event_ids": [ev1]
                            },
                            {
                                "kind": "pitfall",
                                "title": "Streaming Parser Caveat",
                                "content": "Confidence 0.62 with real event evidence enters cold searchable L1.",
                                "confidence": 0.62,
                                "evidence_event_ids": [ev1]
                            },
                            {
                                "kind": "fact",
                                "title": "Below Floor Dropped",
                                "content": "Confidence 0.54 with real event evidence must still be dropped silently.",
                                "confidence": 0.54,
                                "evidence_event_ids": [ev1]
                            },
                            {
                                "kind": "rule",
                                "title": "Zero Evidence Dropped",
                                "content": "High confidence without event or native memory evidence must be dropped.",
                                "confidence": 0.95,
                                "evidence_event_ids": []
                            }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();

    assert_eq!(res_no_nm.cards.len(), 2);
    let mems = list_memories(&db, Some("project"), Some("tier-app"), Some("l1"), None).unwrap();
    let hot = mems
        .iter()
        .find(|m| m.title == "WAL Journal Requirement")
        .unwrap();
    assert_eq!(hot.status, "active");
    assert!(hot.auto_load);
    let cold = mems
        .iter()
        .find(|m| m.title == "Streaming Parser Caveat")
        .unwrap();
    assert_eq!(cold.status, "active");
    assert!(!cold.auto_load);
    assert!(!mems.iter().any(|m| m.title == "Below Floor Dropped"));
    assert!(!mems.iter().any(|m| m.title == "Zero Evidence Dropped"));

    // Case B: project native memories present & included -> confidence >= 0.75 with empty event IDs lands in Cold L1
    let nm_roots = NativeMemoryRoots::under_root(tmp.path().join("nm"));
    let nm_file = nm_roots
        .claude_projects_dir
        .join("-work-tier-app")
        .join("memory/rules.md");
    std::fs::create_dir_all(nm_file.parent().unwrap()).unwrap();
    std::fs::write(
        &nm_file,
        "---\nname: Native Release Rule\ntype: project\n---\nNever skip smoke tests before release.\n",
    )
    .unwrap();
    seed_ev(
        &db,
        "ev-t3-nm-anchor",
        "s-nm",
        "tier-app",
        "user",
        "Smoke test anchor event for native memory project matching.",
        now - 150,
    );
    sync_native_memories(&db, &nm_roots).unwrap();

    let preview_nm = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "tier-app".into(),
            include_native_memories: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(preview_nm.native_memory_count > 0);

    let res_nm = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "tier-app".into(),
            include_native_memories: true,
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [
                            {
                                "kind": "rule",
                                "title": "Native Grounded Cold Card",
                                "content": "Grounded solely in fed project native memory at confidence 0.85.",
                                "confidence": 0.85,
                                "evidence_event_ids": []
                            },
                            {
                                "kind": "rule",
                                "title": "Native Low Conf Dropped",
                                "content": "Confidence 0.65 with no event IDs must be dropped even with native memories.",
                                "confidence": 0.65,
                                "evidence_event_ids": []
                            }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(res_nm.cards.len(), 1);
    let mems2 = list_memories(&db, Some("project"), Some("tier-app"), Some("l1"), None).unwrap();
    let nm_card = mems2
        .iter()
        .find(|m| m.title == "Native Grounded Cold Card")
        .unwrap();
    assert_eq!(nm_card.status, "active");
    assert!(!nm_card.auto_load);
    assert!(!mems2.iter().any(|m| m.title == "Native Low Conf Dropped"));
}

#[test]
fn obsolete_ids_never_kill_l0_and_pending_review_never_mutates_live_memories() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let _ev1 = seed_ev(
        &db,
        "ev-obs-1",
        "s1",
        "obs-app",
        "user",
        "Keep L0 brief safe and review obsolete L1 cards carefully.",
        now - 100,
    );
    let l0 = write_l0(
        &db,
        "obs-app",
        "构建硬前提：必须启用 SQLite WAL 与本地 Cargo 离线依赖 [ev:1]",
        Some("manual"),
    )
    .unwrap();
    let active_l1 = mk_l1(
        &db,
        "obs-app",
        "Legacy Webpack Pipeline",
        "Historic frontend build used webpack before Vite migration.",
        "active",
        true,
    );
    let pending_l1 = mk_l1(
        &db,
        "obs-app",
        "Draft Queue Rule",
        "Pending proposal that must not be touched by obsolete_memory_ids.",
        "pending",
        false,
    );

    // PendingReview must NOT invalidate any live memory (even active L1)
    let pending_res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "obs-app".into(),
            write_mode: OrganizeWriteMode::PendingReview,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [],
                        "obsolete_memory_ids": [l0.id, active_l1.id, pending_l1.id]
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(pending_res.obsolete_marked_count, 0);
    assert!(pending_res.obsolete_memory_ids.is_empty());
    assert!(
        pending_res
            .raw_warning
            .as_deref()
            .unwrap_or("")
            .contains(&active_l1.id)
    );
    assert_eq!(get_memory(&db, &l0.id).unwrap().unwrap().status, "active");
    assert_eq!(get_memory(&db, &active_l1.id).unwrap().unwrap().status, "active");
    assert_eq!(get_memory(&db, &pending_l1.id).unwrap().unwrap().status, "pending");

    // DirectApply can invalidate active L1, NEVER L0 or pending cards
    let direct_res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "obs-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [],
                        "obsolete_memory_ids": [l0.id, pending_l1.id, active_l1.id]
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(direct_res.obsolete_marked_count, 1);
    assert_eq!(direct_res.obsolete_memory_ids, vec![active_l1.id.clone()]);
    assert_eq!(get_memory(&db, &l0.id).unwrap().unwrap().status, "active");
    assert_eq!(get_memory(&db, &pending_l1.id).unwrap().unwrap().status, "pending");
    assert_eq!(get_memory(&db, &active_l1.id).unwrap().unwrap().status, "stale");
}

#[test]
fn title_overlap_demotes_to_cold_while_explicit_supersede_marks_stale() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-ov-1",
        "s1",
        "ov-app",
        "user",
        "Update cache backend policy and migrate job queue to SQLite.",
        now - 100,
    );

    let overlap_old = mk_l1(
        &db,
        "ov-app",
        "Cache Storage Strategy",
        "Historically stored short-lived session cache inside Redis cluster.",
        "active",
        true,
    );
    let supersede_old = mk_l1(
        &db,
        "ov-app",
        "Queue Backend",
        "Stored background jobs in an unbounded in-memory Tokio channel.",
        "active",
        true,
    );
    let other_proj_l1 = mk_l1(
        &db,
        "other-app",
        "Foreign Card",
        "Must never be superseded from ov-app.",
        "active",
        true,
    );

    let supersede_old_id = supersede_old.id.clone();
    let other_proj_l1_id = other_proj_l1.id.clone();
    let res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "ov-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": null,
                        "cards": [
                            {
                                "kind": "decision",
                                "title": "Cache Storage Strategy",
                                "content": "Switch hot session cache to local SQLite mmap database.",
                                "confidence": 0.90,
                                "evidence_event_ids": [ev1]
                            },
                            {
                                "kind": "decision",
                                "title": "Durable SQLite Queue",
                                "content": "Replace in-memory job channel with persistent SQLite queue.",
                                "confidence": 0.92,
                                "evidence_event_ids": [ev1],
                                "supersedes_memory_id": supersede_old_id
                            },
                            {
                                "kind": "rule",
                                "title": "Cross Project Guard",
                                "content": "Ensure foreign project ID in supersedes_memory_id is ignored.",
                                "confidence": 0.88,
                                "evidence_event_ids": [ev1],
                                "supersedes_memory_id": other_proj_l1_id
                            }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();

    assert_eq!(res.cards.len(), 3);
    assert_eq!(res.obsolete_marked_count, 2);
    assert!(res.obsolete_memory_ids.contains(&supersede_old.id));
    assert!(res.obsolete_memory_ids.contains(&overlap_old.id));

    let old_ov = get_memory(&db, &overlap_old.id).unwrap().unwrap();
    let new_ov_id = res
        .cards
        .iter()
        .find(|c| c.title == "Cache Storage Strategy")
        .and_then(|c| c.memory_id.clone())
        .expect("new cache card id");
    assert_eq!(
        old_ov.status, "stale",
        "strong overlapping card must supersede old active card into stale"
    );
    assert!(!old_ov.auto_load, "superseded old card must leave hot pool");
    assert_eq!(old_ov.superseded_by_id.as_deref(), Some(new_ov_id.as_str()));

    let old_sup = get_memory(&db, &supersede_old.id).unwrap().unwrap();
    let new_sup_id = res
        .cards
        .iter()
        .find(|c| c.title == "Durable SQLite Queue")
        .and_then(|c| c.memory_id.clone())
        .expect("new queue card id");
    assert_eq!(old_sup.status, "stale");
    assert_eq!(old_sup.superseded_by_id.as_deref(), Some(new_sup_id.as_str()));

    let foreign = get_memory(&db, &other_proj_l1.id).unwrap().unwrap();
    assert_eq!(foreign.status, "active");
    assert!(foreign.auto_load);
}

#[test]
fn periodic_regrounding_omits_existing_brief_every_eighth_update() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-rg-1",
        "s1",
        "rg-app",
        "user",
        "Build requires JDK 17 and private Maven settings.xml.",
        now - 100,
    );
    let old_brief = "旧简报标记_OLD_ANCHOR_TEXT：早期采用旧构建脚本，可能已经过时 [ev:1]";
    write_l0(&db, "rg-app", old_brief, Some("manual")).unwrap();

    // Direct prompt check: explicitly states source-of-truth hierarchy
    let preview = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "rg-app".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let direct_prompt = build_organize_prompt(
        &OrganizeRequest {
            project_key: "rg-app".into(),
            ..Default::default()
        },
        &preview,
        Some(old_brief),
        &[],
    );
    assert!(direct_prompt.contains("<existing_l0>"));
    assert!(direct_prompt.contains("OLD_ANCHOR_TEXT"));
    assert!(memory_core::CLAUDE_ORGANIZE_SYSTEM_PROMPT.contains("Truth hierarchy"));

    // Seed 7 prior brief_updated = 1 runs -> next run (count = 7) MUST include existing_brief
    for i in 0..7 {
        db.conn()
            .execute(
                "INSERT INTO organize_runs (
                    id, project, trigger, agent_id, model, effort,
                    events_consumed, native_memories_consumed, input_tokens, output_tokens,
                    cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                    previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                    l1_snapshot_json
                ) VALUES (?1, 'rg-app', 'manual', 'claude', '', '', 1, 0, 100, 10, 0, 0, 0, 1, NULL, 'b', 'ok', '', '2026-12-20T00:00:00Z', ?2, '')",
                rusqlite::params![format!("rg-run-{i}"), now - 1000 + i],
            )
            .unwrap();
    }

    let mut ai_item = AiConfigItem::from_provider("Mock", AiProvider::Ollama);
    ai_item.config.model = "test-model".into();

    let mut seen_prompt_7 = String::new();
    run_builtin_organize_with_invoker(
        &db,
        &OrganizeRequest {
            project_key: "rg-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &ai_item,
        Arc::new(AtomicBool::new(false)),
        |_cfg, _sys, prompt, _cancel| {
            seen_prompt_7 = prompt.to_string();
            Ok(BuiltinLlmResponse {
                text: json!({
                    "brief": format!("构建前提：必须指定 JDK 17 与 settings.xml [ev:{ev1}]"),
                    "cards": [],
                    "obsolete_memory_ids": []
                })
                .to_string(),
                model_used: "test-model".into(),
                input_tokens: Some(50),
                output_tokens: Some(20),
                latency_ms: 0,
                finish_reason: Some("stop".into()),
            })
        },
        |_| {},
    )
    .unwrap();
    assert!(
        seen_prompt_7.contains("OLD_ANCHOR_TEXT"),
        "7 prior brief updates should still include existing_brief"
    );

    // Now there are 8 prior brief_updated = 1 runs -> MUST omit existing_brief!
    let mut seen_prompt_8 = String::new();
    run_builtin_organize_with_invoker(
        &db,
        &OrganizeRequest {
            project_key: "rg-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &ai_item,
        Arc::new(AtomicBool::new(false)),
        |_cfg, _sys, prompt, _cancel| {
            seen_prompt_8 = prompt.to_string();
            Ok(BuiltinLlmResponse {
                text: json!({
                    "brief": format!("重新锚定简报：仅保留 JDK 17 与 settings.xml [ev:{ev1}]"),
                    "cards": [],
                    "obsolete_memory_ids": []
                })
                .to_string(),
                model_used: "test-model".into(),
                input_tokens: Some(50),
                output_tokens: Some(20),
                latency_ms: 0,
                finish_reason: Some("stop".into()),
            })
        },
        |_| {},
    )
    .unwrap();
    assert!(
        !seen_prompt_8.contains("<existing_l0>"),
        "8th brief update run must omit existing_brief for clean re-grounding"
    );
    assert!(!seen_prompt_8.contains("JDK 17 与 settings.xml [ev:"));

    // 9 prior brief_updated = 1 runs -> includes existing_brief again
    let mut seen_prompt_9 = String::new();
    run_builtin_organize_with_invoker(
        &db,
        &OrganizeRequest {
            project_key: "rg-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &ai_item,
        Arc::new(AtomicBool::new(false)),
        |_cfg, _sys, prompt, _cancel| {
            seen_prompt_9 = prompt.to_string();
            Ok(BuiltinLlmResponse {
                text: json!({
                    "brief": null,
                    "cards": [],
                    "obsolete_memory_ids": []
                })
                .to_string(),
                model_used: "test-model".into(),
                input_tokens: Some(40),
                output_tokens: Some(10),
                latency_ms: 0,
                finish_reason: Some("stop".into()),
            })
        },
        |_| {},
    )
    .unwrap();
    assert!(seen_prompt_9.contains("<existing_l0>"));
    assert!(seen_prompt_9.contains("重新锚定简报"));
}

#[test]
fn incremental_contiguous_cursor_never_skips_unconsumed_delta_events() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;

    // 1. max_sessions = 1 with interleaved sessions [ev1:s1, ev2:s2, ev3:s1]
    let e1 = seed_ev(
        &db,
        "cur-1",
        "s1",
        "cur-app",
        "user",
        "Session 1 first architectural decision about WAL mode.",
        now - 500,
    );
    let e2 = seed_ev(
        &db,
        "cur-2",
        "s2",
        "cur-app",
        "user",
        "Session 2 critical rule about atomic file writes.",
        now - 400,
    );
    let e3 = seed_ev(
        &db,
        "cur-3",
        "s1",
        "cur-app",
        "user",
        "Session 1 follow-up confirming rollback semantics.",
        now - 300,
    );

    let p1 = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "cur-app".into(),
            since_event_id: Some(0),
            max_sessions: 1,
            token_cap: 8000,
            include_native_memories: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p1.will_truncate);
    assert_eq!(p1.max_event_id, e1, "must NOT jump past unconsumed ev2 to ev3");
    assert_eq!(p1.next_event_id, Some(e2));
    assert_eq!(p1.included_event_ids, vec![e1]);

    // Resuming from p1.max_event_id must pick up e2 next and stop before e3
    let p2 = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "cur-app".into(),
            since_event_id: Some(p1.max_event_id),
            max_sessions: 1,
            token_cap: 8000,
            include_native_memories: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p2.will_truncate);
    assert_eq!(p2.max_event_id, e2);
    assert_eq!(p2.next_event_id, Some(e3));
    assert_eq!(p2.included_event_ids, vec![e2]);

    // Running agent organize persists contiguous watermark p1.max_event_id (not e3)
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "cur-app".into(),
            since_event_id: Some(0),
            max_sessions: 1,
            token_cap: 8000,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({"brief": null, "cards": [], "obsolete_memory_ids": []}).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        get_organize_watermark(&db, "cur-app").unwrap().unwrap().last_event_id,
        e1
    );

    // 2. token_cap truncation stops at highest contiguous consumed event ID
    let t1 = seed_ev(
        &db,
        "tok-1",
        "ts1",
        "tok-app",
        "user",
        &format!("First large token-budget event {}", "architecture_detail ".repeat(40)),
        now - 300,
    );
    let t2 = seed_ev(
        &db,
        "tok-2",
        "ts2",
        "tok-app",
        "user",
        &format!("Second large token-budget event {}", "migration_constraint ".repeat(40)),
        now - 200,
    );
    let _t3 = seed_ev(
        &db,
        "tok-3",
        "ts3",
        "tok-app",
        "user",
        &format!("Third large token-budget event {}", "verification_policy ".repeat(40)),
        now - 100,
    );
    let p_tok = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "tok-app".into(),
            since_event_id: Some(0),
            max_sessions: 10,
            token_cap: 128,
            include_native_memories: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p_tok.will_truncate);
    assert_eq!(p_tok.max_event_id, t1);
    assert_eq!(p_tok.next_event_id, Some(t2));

    // 3. MAX_EVENTS_PER_SESSION = 80 cap must not jump past event #81 to another session
    let mut s_long_ids = Vec::new();
    for i in 0..85 {
        let id = seed_ev(
            &db,
            &format!("cap-long-{i}"),
            "s-long",
            "cap-app",
            "user",
            &format!("Long session event #{i} documenting subsystem contract."),
            now - 1000 + i,
        );
        s_long_ids.push(id);
    }
    let _later_sess_ev = seed_ev(
        &db,
        "cap-later-0",
        "s-later",
        "cap-app",
        "user",
        "Later session event that must not push watermark past event 81.",
        now - 10,
    );
    let p_cap = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "cap-app".into(),
            since_event_id: Some(0),
            max_sessions: 10,
            token_cap: 50_000,
            include_native_memories: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p_cap.will_truncate);
    assert_eq!(p_cap.event_count, 80);
    assert_eq!(p_cap.max_event_id, s_long_ids[79]);
    assert_eq!(p_cap.next_event_id, Some(s_long_ids[80]));
}

#[test]
fn rollback_restores_both_l0_and_l1_and_handles_legacy_empty_snapshot() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-rb-1",
        "s1",
        "rb-app",
        "user",
        "Switch queue to SQLite and update caching policy.",
        now - 100,
    );

    let orig_brief = "原始 L0 简报：构建前必须加载私有 settings.xml [ev:1]";
    write_l0(&db, "rb-app", orig_brief, Some("manual")).unwrap();
    let superseded = mk_l1(
        &db,
        "rb-app",
        "Job Queue Backend",
        "Use in-memory channel for background tasks.",
        "active",
        true,
    );
    let demoted = mk_l1(
        &db,
        "rb-app",
        "Cache Policy Strategy",
        "Use Redis cluster for short-lived responses.",
        "active",
        true,
    );
    let untouched = mk_l1(
        &db,
        "rb-app",
        "Logging Format",
        "Use structured tracing fields.",
        "active",
        true,
    );

    let superseded_id = superseded.id.clone();
    let res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "rb-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": "新 L0 简报：迁移至 SQLite 持久化队列并启用 WAL 模式 [ev:1]",
                        "cards": [
                            {
                                "kind": "decision",
                                "title": "Durable SQLite Job Queue",
                                "content": "Persist background jobs in SQLite table with atomic leases.",
                                "confidence": 0.92,
                                "evidence_event_ids": [ev1],
                                "supersedes_memory_id": superseded_id
                            },
                            {
                                "kind": "decision",
                                "title": "Cache Policy Strategy",
                                "content": "Switch hot response cache to local SQLite mmap.",
                                "confidence": 0.88,
                                "evidence_event_ids": [ev1]
                            }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();

    let run_id = res.run_id.expect("run_id returned");
    let created_ids: Vec<String> = res
        .cards
        .iter()
        .filter_map(|c| c.memory_id.clone())
        .collect();
    assert_eq!(created_ids.len(), 2);

    // Pre-rollback state verified
    assert!(read_l0(&db, "rb-app").unwrap().unwrap().body.contains("新 L0 简报"));
    assert_eq!(get_memory(&db, &superseded.id).unwrap().unwrap().status, "stale");
    assert!(get_memory(&db, &superseded.id).unwrap().unwrap().superseded_by_id.is_some());
    assert_eq!(get_memory(&db, &demoted.id).unwrap().unwrap().status, "stale");
    assert!(!get_memory(&db, &demoted.id).unwrap().unwrap().auto_load);
    assert!(get_memory(&db, &demoted.id).unwrap().unwrap().superseded_by_id.is_some());
    let runs = list_organize_runs(&db, Some("rb-app"), 5).unwrap();
    assert!(!runs[0].l1_snapshot_json.is_empty());

    // Roll back both L0 and L1
    let restored = rollback_organize_run_brief(&db, &run_id).unwrap();
    assert_eq!(restored.as_deref(), Some(orig_brief));
    assert_eq!(read_l0(&db, "rb-app").unwrap().unwrap().body, orig_brief);
    for cid in &created_ids {
        assert!(
            get_memory(&db, cid).unwrap().is_none(),
            "created card {cid} must be deleted on rollback"
        );
    }
    let sup_after = get_memory(&db, &superseded.id).unwrap().unwrap();
    assert_eq!(sup_after.status, "active");
    assert!(sup_after.auto_load);
    assert_eq!(sup_after.invalidated_at, None);
    assert_eq!(sup_after.superseded_by_id, None);
    assert_eq!(sup_after.updated_at, superseded.updated_at);
    let dem_after = get_memory(&db, &demoted.id).unwrap().unwrap();
    assert_eq!(dem_after.status, "active");
    assert!(dem_after.auto_load);
    assert_eq!(dem_after.invalidated_at, None);
    assert_eq!(dem_after.superseded_by_id, None);
    assert_eq!(dem_after.updated_at, demoted.updated_at);
    assert_eq!(get_memory(&db, &untouched.id).unwrap().unwrap().status, "active");

    // Legacy row with empty l1_snapshot_json still rolls back L0 cleanly
    let legacy_brief = "Legacy L0 Before Run";
    write_l0(&db, "legacy-rb", "Legacy L0 After Run", Some("claude")).unwrap();
    db.conn()
        .execute(
            "INSERT INTO organize_runs (
                id, project, trigger, agent_id, model, effort,
                events_consumed, native_memories_consumed, input_tokens, output_tokens,
                cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                l1_snapshot_json
            ) VALUES ('legacy-run-1', 'legacy-rb', 'manual', 'claude', '', '', 0, 0, 0, 0, 0, 0, 0, 1, ?1, 'Legacy L0 After Run', 'ok', '', '2026-12-20T00:00:00Z', ?2, '')",
            rusqlite::params![legacy_brief, now],
        )
        .unwrap();
    let legacy_restored = rollback_organize_run_brief(&db, "legacy-run-1").unwrap();
    assert_eq!(legacy_restored.as_deref(), Some(legacy_brief));
    assert_eq!(
        read_l0(&db, "legacy-rb").unwrap().unwrap().body,
        legacy_brief
    );
}

#[test]
fn guild_single_project_organize_blocks_global_native_leak_and_sanitizes_l0() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;

    // Seed guild skills events and another project's event.
    let ev_guild_1 = seed_ev(
        &db,
        "ev-guild-1",
        "s-guild",
        "guild",
        "user",
        "guild skill definitions focus on delivery outcomes and quality boundaries.",
        now - 300,
    );
    let ev_guild_2 = seed_ev(
        &db,
        "ev-guild-2",
        "s-guild",
        "guild",
        "assistant",
        "proto-ui annotation cards expand in place up to two levels.",
        now - 200,
    );
    let ev_other = seed_ev(
        &db,
        "ev-java-1",
        "s-java",
        "java-svc",
        "user",
        "Java service builds require JDK 21 and Maven 3.9.6.",
        now - 250,
    );

    // Seed global Codex AGENTS.md containing Java/dbx rules.
    let roots = NativeMemoryRoots::under_root(tmp.path().join("nm-guild"));
    std::fs::create_dir_all(&roots.codex_dir).unwrap();
    std::fs::write(
        roots.codex_dir.join("AGENTS.md"),
        "## 构建与查证\nJDK 21 与 Maven 3.9.6 须显式前置 JAVA_HOME；查库统一走 dbx-mcp。\n",
    )
    .unwrap();
    // Seed a genuine project-scoped Claude native memory on `inc-proj`.
    let claude_mem_dir = roots.claude_projects_dir.join("-work-inc-proj/memory");
    std::fs::create_dir_all(&claude_mem_dir).unwrap();
    std::fs::write(
        claude_mem_dir.join("inc-rule.md"),
        "---\nname: Incremental Rule\ntype: feedback\n---\nKeep project contracts concise.\n",
    )
    .unwrap();
    let ev_inc = seed_ev(
        &db,
        "ev-inc-1",
        "s-inc",
        "inc-proj",
        "user",
        "Incremental session update for inc-proj.",
        now - 100,
    );
    sync_native_memories(&db, &roots).unwrap();

    // 1. preview_organize_scope excludes global Codex native memories from guild.
    let preview = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "guild".into(),
            include_native_memories: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(preview.global_native_memory_count, 0);
    assert_eq!(preview.native_memory_count, 0);
    assert!(!preview.digest.contains("JDK 21"));
    assert!(!preview.digest.contains("dbx-mcp"));
    assert!(!preview.digest.contains("[native:global"));
    assert!(preview.digest.contains("guild skill definitions"));

    // Seed polluted existing L0 on guild so we verify overwrite cleans it.
    write_l0(
        &db,
        "guild",
        "构建：JDK 21 与 Maven 3.9.6 [native:codex]",
        Some("builtin:openai"),
    )
    .unwrap();

    // 2 & 3. Unauthorized [native:codex], [native:global], and cross-project [ev:other]
    // lines are dropped; mixed valid+unauthorized line keeps text with invalid tag stripped.
    let proposed = format!(
        concat!(
            "构建：JDK 21 与 Maven 3.9.6 [native:codex]\n",
            "查证：查表统一走 dbx-mcp [native:global]\n",
            "红线：Java 仓规则 [ev:{other}]\n",
            "guild skill 以结果和边界为主 [ev:{g1}] [native:codex]\n",
            "proto-ui 批注两级展开 [ev:{g2}]"
        ),
        other = ev_other,
        g1 = ev_guild_1,
        g2 = ev_guild_2
    );
    let res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "guild".into(),
            include_native_memories: true,
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": proposed,
                        "cards": [],
                        "obsolete_memory_ids": []
                    })
                    .to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(res.brief_applied);
    let stored = read_l0(&db, "guild").unwrap().unwrap().body;
    assert_eq!(
        stored,
        format!("guild skill 以结果和边界为主 [ev:{ev_guild_1}]\nproto-ui 批注两级展开 [ev:{ev_guild_2}]")
    );
    assert!(!stored.contains("JDK 21"));
    assert!(!stored.contains("dbx-mcp"));
    assert!(!stored.contains("[native:codex]"));
    assert!(!stored.contains("[native:global]"));
    assert!(!stored.contains("Java 仓规则"));
    let warn = res.raw_warning.unwrap_or_default();
    assert!(warn.contains("dropped 3 L0 brief line(s)"), "warn={warn}");
    assert!(warn.contains("stripped 1 unverified"), "warn={warn}");

    // 4. Brief consisting exclusively of unauthorized [native:codex] lines reduces to None.
    let res_only_bad = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "guild".into(),
            include_native_memories: true,
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": "构建：JDK 21 须前置 JAVA_HOME [native:codex]\n查证：dbx-mcp [native:codex]",
                        "cards": [],
                        "obsolete_memory_ids": []
                    })
                    .to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(res_only_bad.proposed_brief.is_none());
    assert!(!res_only_bad.brief_applied);
    assert!(
        res_only_bad
            .raw_warning
            .unwrap_or_default()
            .contains("dropped 2 L0 brief line(s)")
    );

    // 5. Incremental run still preserves [native:claude] when project has a persisted claude native memory.
    let inc_native = memory_core::list_native_memories(
        &db,
        Some("project"),
        Some("inc-proj"),
        Some("claude"),
        false,
    )
    .unwrap();
    assert_eq!(inc_native.len(), 1);
    let mtime = inc_native[0].file_mtime;
    let inc_brief = format!("本项目约定：保持契约精简 [native:claude]\n本次增量更新 [ev:{ev_inc}]");
    let res_inc = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "inc-proj".into(),
            include_native_memories: true,
            since_native_mtime: Some(mtime),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": inc_brief,
                        "cards": [],
                        "obsolete_memory_ids": []
                    })
                    .to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(res_inc.brief_applied);
    assert_eq!(
        read_l0(&db, "inc-proj").unwrap().unwrap().body,
        format!("本项目约定：保持契约精简 [native:claude]\n本次增量更新 [ev:{ev_inc}]")
    );
}
