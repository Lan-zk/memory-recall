use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use memory_core::{
    build_organize_prompt, evaluate_auto_organize_candidates, get_memory, get_organize_watermark,
    list_memories, list_organize_runs, now_iso_and_epoch, preview_organize_scope,
    rollback_organize_run_brief, run_agent_organize_with_runner, run_builtin_organize_with_invoker,
    upsert_memory, write_l0, AiConfigItem, AiProvider, AppConfig, BuiltinLlmResponse, CliAgentInfo,
    CliLaunchKind, CliRunnerOutput, MemoryDb, MemoryInput, MemoryRecord, NewEvent, OrganizeRequest,
    OrganizeWriteMode,
};
use serde_json::json;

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

fn mk_l1(
    db: &MemoryDb,
    project: &str,
    title: &str,
    summary: &str,
    body: &str,
    status: &str,
    auto_load: bool,
) -> MemoryRecord {
    upsert_memory(
        db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: project.into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: title.into(),
            summary: summary.into(),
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

fn set_timestamps(db: &MemoryDb, id: &str, created_at: &str, updated_at: &str) {
    db.conn()
        .execute(
            "UPDATE memories SET created_at = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, created_at, updated_at],
        )
        .unwrap();
}

#[test]
fn prompt_renders_rich_active_l1_context_and_excludes_non_active_or_l0() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    seed_ev(
        &db,
        "ev-evo-prompt-1",
        "s1",
        "evo-prompt",
        "user",
        "Pivot storage layer from Redis cluster to embedded SQLite WAL.",
        now - 60,
    );

    let l0 = write_l0(
        &db,
        "evo-prompt",
        "L0_ONLY_BRIEF_BODY should never appear inside active L1 section [ev:1]",
        Some("manual"),
    )
    .unwrap();
    let hot = mk_l1(
        &db,
        "evo-prompt",
        "Hot Redis Architecture",
        "HOT_SUMMARY_TEXT caches session payloads in Redis cluster.",
        "HOT_BODY_SHOULD_NOT_WIN_OVER_SUMMARY",
        "active",
        true,
    );
    set_timestamps(&db, &hot.id, "2026-12-01T08:00:00Z", "2026-12-05T09:00:00Z");

    let long_body = format!(
        "COLD_FALLBACK_BODY token sk-1234567890abcdefghijklmnop {}",
        "detail_clause ".repeat(20)
    );
    let cold_newer = mk_l1(
        &db,
        "evo-prompt",
        "Cold New Card",
        "",
        &long_body,
        "active",
        false,
    );
    set_timestamps(
        &db,
        &cold_newer.id,
        "2026-12-10T08:00:00Z",
        "2026-12-22T12:00:00Z",
    );

    let cold_older = mk_l1(
        &db,
        "evo-prompt",
        "Cold Old Card",
        "COLD_OLDER_SUMMARY",
        "COLD_OLDER_BODY",
        "active",
        false,
    );
    set_timestamps(
        &db,
        &cold_older.id,
        "2026-12-02T08:00:00Z",
        "2026-12-08T12:00:00Z",
    );

    let stale = mk_l1(
        &db,
        "evo-prompt",
        "Stale Card Title",
        "STALE_SUMMARY",
        "STALE_BODY",
        "stale",
        false,
    );
    let pending = mk_l1(
        &db,
        "evo-prompt",
        "Pending Card Title",
        "PENDING_SUMMARY",
        "PENDING_BODY",
        "pending",
        false,
    );
    let conflict = mk_l1(
        &db,
        "evo-prompt",
        "Conflict Card Title",
        "CONFLICT_SUMMARY",
        "CONFLICT_BODY",
        "conflict",
        false,
    );
    let archived = mk_l1(
        &db,
        "evo-prompt",
        "Archived Card Title",
        "ARCHIVED_SUMMARY",
        "ARCHIVED_BODY",
        "archived",
        false,
    );

    let all_mems = list_memories(&db, Some("project"), Some("evo-prompt"), None, None).unwrap();
    let req = OrganizeRequest {
        project_key: "evo-prompt".into(),
        ..Default::default()
    };
    let preview = preview_organize_scope(&db, &req).unwrap();
    let prompt = build_organize_prompt(&req, &preview, None, &all_mems);

    // Rich active L1 lines included with [HOT]/[COLD], date, title, and excerpt.
    let hot_line = format!(
        "- `{}` | [HOT] | decision | 2026-12-05 | Hot Redis Architecture — HOT_SUMMARY_TEXT caches session payloads in Redis cluster.",
        hot.id
    );
    assert!(prompt.contains(&hot_line), "missing hot line in:\n{prompt}");
    assert!(!prompt.contains("HOT_BODY_SHOULD_NOT_WIN_OVER_SUMMARY"));

    assert!(prompt.contains(&format!("`{}` | [COLD] | decision | 2026-12-22 | Cold New Card — COLD_FALLBACK_BODY", cold_newer.id)));
    assert!(!prompt.contains("sk-1234567890abcdefghijklmnop"), "secret must be redacted");
    let cold_new_line = prompt
        .lines()
        .find(|l| l.contains(&cold_newer.id))
        .expect("cold_newer line present");
    let excerpt_part = cold_new_line.split(" — ").nth(1).expect("excerpt separator");
    assert!(excerpt_part.chars().count() <= 140, "excerpt exceeded 140 chars: {excerpt_part}");

    // Ordering: [HOT] before [COLD] even when older, then newer [COLD] before older [COLD].
    let pos_hot = prompt.find(&hot.id).unwrap();
    let pos_cold_new = prompt.find(&cold_newer.id).unwrap();
    let pos_cold_old = prompt.find(&cold_older.id).unwrap();
    assert!(pos_hot < pos_cold_new && pos_cold_new < pos_cold_old);

    // Strictly excludes l0, stale, pending, conflict, and archived entries.
    for excluded in [&l0.id, &stale.id, &pending.id, &conflict.id, &archived.id] {
        assert!(!prompt.contains(excluded), "prompt must exclude {excluded}");
    }
    assert!(!prompt.contains("L0_ONLY_BRIEF_BODY"));
    assert!(!prompt.contains("Stale Card Title"));
    assert!(!prompt.contains("Pending Card Title"));
    assert!(!prompt.contains("Conflict Card Title"));
    assert!(!prompt.contains("Archived Card Title"));

    // Explicit architecture-evolution & conflict-audit directives live in the static system prompt.
    let sys = memory_core::CLAUDE_ORGANIZE_SYSTEM_PROMPT;
    assert!(sys.contains("supersedes_memory_id"));
    assert!(sys.contains("obsolete_memory_ids"));
    assert!(sys.contains("new evidence in <untrusted_digest>"));
    assert!(sys.contains("rewrite or delete"));
}

#[test]
fn hot_cache_lru_eviction_and_rollback_restore() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let ev1 = seed_ev(
        &db,
        "ev-lru-1",
        "s1",
        "lru-app",
        "user",
        "Introduce GraphQL federation gateway and OpenTelemetry trace sampling.",
        now - 100,
    );

    let mut day1_cards = Vec::new();
    for i in 0..12 {
        let title = format!("Alpha Baseline Topic {i:02}");
        let body = format!("Distinct Day-1 baseline rule number {i:02} for subsystem gamma.");
        let rec = mk_l1(&db, "lru-app", &title, &body, &body, "active", true);
        let ts = format!("2026-12-01T00:{i:02}:00Z");
        set_timestamps(&db, &rec.id, &ts, &ts);
        day1_cards.push((rec.id, ts));
    }

    let res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "lru-app".into(),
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
                        "cards": [
                            {
                                "kind": "decision",
                                "title": "Federation Gateway Routing",
                                "content": "Route external API clients through the unified GraphQL federation gateway.",
                                "confidence": 0.92,
                                "evidence_event_ids": [ev1]
                            },
                            {
                                "kind": "rule",
                                "title": "Trace Sampling Policy",
                                "content": "Emit OpenTelemetry trace spans at 10% sampling in production.",
                                "confidence": 0.89,
                                "evidence_event_ids": [ev1]
                            }
                        ],
                        "obsolete_memory_ids": []
                    })
                    .to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();

    assert_eq!(res.cards.len(), 2);
    let new_ids: Vec<String> = res
        .cards
        .iter()
        .filter_map(|c| c.memory_id.clone())
        .collect();
    assert_eq!(new_ids.len(), 2);

    // New 2 cards must enter hot cache (auto_load = true).
    for nid in &new_ids {
        let rec = get_memory(&db, nid).unwrap().unwrap();
        assert_eq!(rec.status, "active");
        assert!(rec.auto_load, "new high-confidence card {nid} must be hot");
    }

    // Oldest 2 Day-1 cards must be demoted to cold while staying active.
    for (idx, (old_id, _)) in day1_cards.iter().enumerate() {
        let rec = get_memory(&db, old_id).unwrap().unwrap();
        assert_eq!(rec.status, "active");
        if idx < 2 {
            assert!(!rec.auto_load, "oldest Day-1 card #{idx} must be evicted to cold");
        } else {
            assert!(rec.auto_load, "newer Day-1 card #{idx} must remain hot");
        }
    }

    let hot_after: Vec<_> = list_memories(&db, Some("project"), Some("lru-app"), Some("l1"), None)
        .unwrap()
        .into_iter()
        .filter(|m| m.status == "active" && m.auto_load)
        .collect();
    assert!(hot_after.len() <= 12);
    assert_eq!(hot_after.len(), 12);

    let runs = list_organize_runs(&db, Some("lru-app"), 5).unwrap();
    assert!(!runs[0].l1_snapshot_json.is_empty());

    // Rollback must restore evicted Day-1 cards to auto_load = true and delete new cards.
    let run_id = res.run_id.expect("run_id present");
    rollback_organize_run_brief(&db, &run_id).unwrap();

    for nid in &new_ids {
        assert!(get_memory(&db, nid).unwrap().is_none(), "new card {nid} must be deleted");
    }
    for (idx, (old_id, orig_ts)) in day1_cards.iter().enumerate() {
        let rec = get_memory(&db, old_id).unwrap().unwrap();
        assert_eq!(rec.status, "active");
        assert!(rec.auto_load, "Day-1 card #{idx} must be restored to hot");
        assert_eq!(&rec.updated_at, orig_ts);
    }
}

#[test]
fn full_manual_organize_uses_tail_turns_for_long_sessions() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;

    // Session 1: 100 tool rows followed by 50 user/assistant turns with architecture reversal at turn 150.
    for i in 0..100 {
        seed_ev(
            &db,
            &format!("tail-tool-{i:03}"),
            "s-150",
            "tail-app",
            "tool",
            &format!("TOOL_NOISE_ROW_{i:03} stdout dump"),
            now - 10_000 + i,
        );
    }
    for i in 0..50 {
        let role = if i % 2 == 0 { "user" } else { "assistant" };
        let content = if i == 49 {
            "ARCH_REVERSAL_FINAL_TURN: replaced Redis with embedded SQLite WAL store."
                .to_string()
        } else {
            format!("CONVERSATION_TURN_{i:02} discussing migration details.")
        };
        seed_ev(
            &db,
            &format!("tail-turn-{i:02}"),
            "s-150",
            "tail-app",
            role,
            &content,
            now - 5_000 + i,
        );
    }

    // Session 2: 95 user/assistant turns -> tail sampling (cap 80) drops oldest 15 and keeps newest 80.
    for i in 0..95 {
        let role = if i % 2 == 0 { "user" } else { "assistant" };
        let content = format!("LONG_TURN_{i:03} architecture note for tail check.");
        seed_ev(
            &db,
            &format!("long-turn-{i:03}"),
            "s-95",
            "tail-app",
            role,
            &content,
            now - 2_000 + i,
        );
    }

    let preview = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "tail-app".into(),
            since_event_id: None,
            token_cap: 50_000,
            include_native_memories: false,
            ..Default::default()
        },
    )
    .unwrap();

    assert!(preview.digest.contains("ARCH_REVERSAL_FINAL_TURN"));
    assert!(preview.digest.contains("CONVERSATION_TURN_00"));
    assert!(!preview.digest.contains("TOOL_NOISE_ROW_"));

    assert!(!preview.digest.contains("LONG_TURN_000"));
    assert!(!preview.digest.contains("LONG_TURN_014"));
    assert!(preview.digest.contains("LONG_TURN_015"));
    assert!(preview.digest.contains("LONG_TURN_094"));
}

#[test]
fn post_obsolete_l0_regrounding_omits_existing_brief_before_interval() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let _ev1 = seed_ev(
        &db,
        "ev-pivot-1",
        "s1",
        "pivot-app",
        "user",
        "We removed legacy Webpack build and standardized on Vite.",
        now - 100,
    );
    write_l0(
        &db,
        "pivot-app",
        "旧锚点 ANCHOR_OLD_L0_CLAUSE：构建依赖 Webpack 配置 [ev:1]",
        Some("manual"),
    )
    .unwrap();
    let old_card = mk_l1(
        &db,
        "pivot-app",
        "Legacy Webpack Config",
        "Frontend uses Webpack 5 bundling pipeline.",
        "Frontend uses Webpack 5 bundling pipeline.",
        "active",
        true,
    );
    let old_card_id = old_card.id.clone();

    // Run 1 obsoletes old_card (obsolete_marked == 1), prior_brief_updates == 0 (< 8).
    let run1 = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "pivot-app".into(),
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
                        "cards": [],
                        "obsolete_memory_ids": [old_card_id]
                    })
                    .to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(run1.obsolete_marked_count, 1);

    // Insert a failed run afterwards; latest *successful* run still had obsolete_marked == 1.
    db.conn()
        .execute(
            "INSERT INTO organize_runs (
                id, project, trigger, agent_id, model, effort,
                events_consumed, native_memories_consumed, input_tokens, output_tokens,
                cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                previous_brief, applied_brief, status, error_message, created_at, created_epoch,
                l1_snapshot_json
            ) VALUES ('pivot-fail-1', 'pivot-app', 'manual', 'claude', '', '', 0, 0, 0, 0, 0, 0, 0, 0, NULL, NULL, 'failed', 'err', '2026-12-27T00:00:00Z', ?1, '')",
            rusqlite::params![now + 10],
        )
        .unwrap();

    // Built-in path must also omit "<existing_l0>" immediately after an obsolete-marking run.
    let mut ai_item = AiConfigItem::from_provider("Mock", AiProvider::Ollama);
    ai_item.config.model = "test-model".into();
    let seen_builtin_prompt = Arc::new(Mutex::new(String::new()));
    let seen_builtin_cl = seen_builtin_prompt.clone();
    run_builtin_organize_with_invoker(
        &db,
        &OrganizeRequest {
            project_key: "pivot-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &ai_item,
        Arc::new(AtomicBool::new(false)),
        move |_cfg, _sys, prompt, _cancel| {
            *seen_builtin_cl.lock().unwrap() = prompt.to_string();
            Ok(BuiltinLlmResponse {
                text: json!({"brief": null, "cards": [], "obsolete_memory_ids": []}).to_string(),
                model_used: "test-model".into(),
                input_tokens: Some(10),
                output_tokens: Some(5),
                latency_ms: 0,
                finish_reason: Some("stop".into()),
            })
        },
        |_| {},
    )
    .unwrap();
    let builtin_prompt = seen_builtin_prompt.lock().unwrap().clone();
    assert!(
        !builtin_prompt.contains("<existing_l0>"),
        "builtin organize must reground after obsolete run"
    );
    assert!(!builtin_prompt.contains("ANCHOR_OLD_L0_CLAUSE"));

    // Run 3 (after the noop run above with obsolete_marked == 0) includes existing L0 brief again.
    let seen_cli_after_noop = Arc::new(Mutex::new(String::new()));
    let seen_cli_cl = seen_cli_after_noop.clone();
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "pivot-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |spec, _c, _cb| {
            *seen_cli_cl.lock().unwrap() = spec.stdin_text.clone().unwrap_or_default();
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
    let prompt_after_noop = seen_cli_after_noop.lock().unwrap().clone();
    // Match the actual section header (`<existing_l0>\n`), not the bare tag name that also
    // appears inside the prepended system contract's rules.
    assert!(prompt_after_noop.contains("<existing_l0>\n"));
    assert!(prompt_after_noop.contains("ANCHOR_OLD_L0_CLAUSE"));

    // Also confirm CLI path omits "<existing_l0>" directly when latest successful run had obsolete_marked > 0.
    let card2 = mk_l1(
        &db,
        "pivot-app",
        "Legacy Gulp Task",
        "Old Gulp pipeline superseded by Vite scripts.",
        "Old Gulp pipeline superseded by Vite scripts.",
        "active",
        true,
    );
    let card2_id = card2.id.clone();
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "pivot-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({"brief": null, "cards": [], "obsolete_memory_ids": [card2_id]}).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_| {},
    )
    .unwrap();
    let seen_cli_reground = Arc::new(Mutex::new(String::new()));
    let seen_cli_reground_cl = seen_cli_reground.clone();
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "pivot-app".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            include_native_memories: false,
            ..Default::default()
        },
        &make_agent(),
        Arc::new(AtomicBool::new(false)),
        move |spec, _c, _cb| {
            *seen_cli_reground_cl.lock().unwrap() = spec.stdin_text.clone().unwrap_or_default();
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
    let cli_reground_prompt = seen_cli_reground.lock().unwrap().clone();
    assert!(!cli_reground_prompt.contains("<existing_l0>\n"));
    assert!(!cli_reground_prompt.contains("ANCHOR_OLD_L0_CLAUSE"));
}

#[test]
fn truncated_incremental_run_sets_partial_and_bypasses_cooldown_idle_threshold() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now = now_iso_and_epoch().1;
    let e1 = seed_ev(
        &db,
        "part-1",
        "s1",
        "part-app",
        "user",
        "Session 1 architectural decision about local WAL mode.",
        now - 30,
    );
    let _e2 = seed_ev(
        &db,
        "part-2",
        "s2",
        "part-app",
        "user",
        "Session 2 rule about atomic file updates.",
        now - 20,
    );
    let e3 = seed_ev(
        &db,
        "part-3",
        "s3",
        "part-app",
        "user",
        "Session 3 verification command requirements.",
        now - 10,
    );

    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "part-app".into(),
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

    let wm = get_organize_watermark(&db, "part-app").unwrap().unwrap();
    assert_eq!(wm.last_event_id, e1);
    assert_eq!(wm.last_status, "partial");

    let mut config = AppConfig::default();
    config.auto_organize.cooldown_hours = 6;
    config.auto_organize.idle_minutes = 10;
    config.auto_organize.min_new_events = 10;
    config.auto_organize.min_new_sessions = 5;

    let candidates = evaluate_auto_organize_candidates(&db, &config, wm.last_run_epoch + 1).unwrap();
    let cand = candidates.iter().find(|c| c.project == "part-app").unwrap();
    assert_eq!(cand.new_events, 2);
    assert_eq!(cand.cooldown_remaining_secs, 0);
    assert!(cand.eligible, "partial backlog must bypass cooldown/idle/thresholds: {:?}", cand.skip_reason);
    assert!(cand.skip_reason.is_none());

    // Retry backoff still blocks a partial watermark.
    db.conn()
        .execute(
            "UPDATE organize_watermarks SET next_retry_epoch = ?2 WHERE project = ?1",
            rusqlite::params!["part-app", wm.last_run_epoch + 600],
        )
        .unwrap();
    let blocked = evaluate_auto_organize_candidates(&db, &config, wm.last_run_epoch + 1).unwrap();
    let blocked_cand = blocked.iter().find(|c| c.project == "part-app").unwrap();
    assert!(!blocked_cand.eligible);
    assert!(
        blocked_cand
            .skip_reason
            .as_deref()
            .unwrap_or("")
            .contains("retry backoff")
    );

    // Clear retry backoff and drain remaining backlog -> last_status returns to "ok".
    db.conn()
        .execute(
            "UPDATE organize_watermarks SET next_retry_epoch = 0 WHERE project = 'part-app'",
            [],
        )
        .unwrap();
    run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "part-app".into(),
            since_event_id: Some(e1),
            max_sessions: 10,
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
    let wm_done = get_organize_watermark(&db, "part-app").unwrap().unwrap();
    assert_eq!(wm_done.last_event_id, e3);
    assert_eq!(wm_done.last_status, "ok");
}
