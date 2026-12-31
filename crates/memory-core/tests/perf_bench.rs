//! Isolated release-mode performance benchmark suite for `memory-core`.
//!
//! Run with:
//! `cargo test --release -p memory-core --test perf_bench -- --ignored --nocapture`

use std::fs;
use std::io::Write;
use std::time::Instant;

use memory_core::adapters::{antigravity, claude, cursor};
use memory_core::{
    backfill_project_anchors, evaluate_auto_organize_candidates, get_project_context_for_cwd,
    now_iso_and_epoch, redact_secrets, tokenize_for_fts, upsert_memory, AppConfig, MemoryDb,
    MemoryHome, MemoryInput, NewEvent,
};
use rusqlite::{params, Connection};
use serde_json::json;
use tempfile::TempDir;

fn fmt_ms(d: std::time::Duration) -> String {
    let us = d.as_micros();
    if us >= 1000 {
        format!("{:.2} ms", us as f64 / 1000.0)
    } else {
        format!("{us} us")
    }
}

fn mk_mixed_text(seed: usize, target_len: usize) -> String {
    let base = format!(
        "请排查项目模块 module_{seed} 的数据库查询与缓存同步问题，检查 getSessionDetailHandler、\
        updateCacheTelemetryRow 以及 crates/memory-core/src/db.rs 的索引策略。\
        We should optimize incremental sync throughput without breaking FTS5 unicode61 tokenization \
        or single-active memory supersession semantics in worktree branch feat-{seed}. "
    );
    let mut out = String::with_capacity(target_len + base.len());
    while out.len() < target_len {
        out.push_str(&base);
    }
    out.truncate(out.floor_char_boundary(target_len));
    out
}

fn seed_events_fast(db: &MemoryDb, events: &[NewEvent]) {
    let (ins, _) = db.insert_events_batch(events).unwrap();
    assert_eq!(ins, events.len());
}

#[test]
#[ignore]
fn perf_bench_all() {
    let (_, now) = now_iso_and_epoch();
    println!("=== memory-core perf_bench (isolated TempDir) ===");

    // -----------------------------------------------------------------------
    // 1. open_home_20x on 20,000 events / 200 sessions / 15 projects
    // -----------------------------------------------------------------------
    {
        let tmp = TempDir::new().unwrap();
        let home = MemoryHome::from_path(tmp.path().join("mhome"));
        let db = MemoryDb::open_home(&home).unwrap();
        let mut events = Vec::with_capacity(20_000);
        for s in 0..200usize {
            let proj = format!("proj-{:02}", s % 15);
            let source = if s % 4 == 0 { "antigravity" } else { "claude" };
            let sid = format!("s-{source}-{s:04}");
            let is_interrupted = s % 10 == 0;
            for i in 0..100usize {
                let role = if i == 99 && is_interrupted {
                    "user"
                } else if i % 2 == 0 {
                    "user"
                } else {
                    "assistant"
                };
                let content = if source == "antigravity" && role == "assistant" && i % 5 == 0 {
                    "Executed planner step with summary analysis.".to_string()
                } else {
                    mk_mixed_text(s * 100 + i, 240)
                };
                events.push(NewEvent {
                    event_uid: format!("oh-{s}-{i}"),
                    source: source.into(),
                    session_id: sid.clone(),
                    project: proj.clone(),
                    project_path: format!("/work/{proj}"),
                    title: format!("Session {s}"),
                    role: role.into(),
                    content,
                    raw_tool_summary: String::new(),
                    ts: "2026-12-20T10:00:00Z".into(),
                    ts_epoch: now - 3600 * 48 - (s as i64 * 100) + i as i64,
                    origin_path: format!("/fake/{source}/{sid}.jsonl"),
                    meta_json: "{}".into(),
                });
            }
        }
        seed_events_fast(&db, &events);
        drop(db);

        let t0 = Instant::now();
        for _ in 0..20 {
            let db = MemoryDb::open_home(&home).unwrap();
            let _ = db.latest_event_id().unwrap();
        }
        println!("[open_home_20x]             {}", fmt_ms(t0.elapsed()));
    }

    // -----------------------------------------------------------------------
    // 2. batch_dedup_sync: 2,000 existing + 5 new (1,500 chars each)
    // -----------------------------------------------------------------------
    {
        let db = MemoryDb::open_in_memory().unwrap();
        let mut base = Vec::with_capacity(2005);
        for i in 0..2000usize {
            base.push(NewEvent {
                event_uid: format!("dup-{i:05}"),
                source: "claude".into(),
                session_id: "sess-dup".into(),
                project: "dedup".into(),
                project_path: "/work/dedup".into(),
                title: "Dedup bench".into(),
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: mk_mixed_text(i, 1500),
                raw_tool_summary: String::new(),
                ts: "2026-12-25T10:00:00Z".into(),
                ts_epoch: now - 10_000 + i as i64,
                origin_path: "/fake/dup.jsonl".into(),
                meta_json: "{}".into(),
            });
        }
        seed_events_fast(&db, &base);
        for i in 2000..2005usize {
            base.push(NewEvent {
                event_uid: format!("dup-{i:05}"),
                source: "claude".into(),
                session_id: "sess-dup".into(),
                project: "dedup".into(),
                project_path: "/work/dedup".into(),
                title: "Dedup bench".into(),
                role: "user".into(),
                content: mk_mixed_text(i, 1500),
                raw_tool_summary: String::new(),
                ts: "2026-12-25T10:00:00Z".into(),
                ts_epoch: now - 10_000 + i as i64,
                origin_path: "/fake/dup.jsonl".into(),
                meta_json: "{}".into(),
            });
        }

        let t0 = Instant::now();
        let (ins, ign) = db.insert_events_batch(&base).unwrap();
        let elapsed = t0.elapsed();
        assert_eq!((ins, ign), (5, 2000));
        println!("[batch_dedup_sync]          {}", fmt_ms(elapsed));
    }

    // -----------------------------------------------------------------------
    // 3. sync_claude_incremental: 50 files (49 unchanged + 1 2000-line appended)
    // -----------------------------------------------------------------------
    {
        let tmp = TempDir::new().unwrap();
        let projects_dir = tmp.path().join("claude/projects/-work-proj");
        fs::create_dir_all(&projects_dir).unwrap();
        let big_file = projects_dir.join("big-session.jsonl");
        {
            let mut f = fs::File::create(&big_file).unwrap();
            for i in 0..2000usize {
                let line = json!({
                    "type": if i % 2 == 0 { "user" } else { "assistant" },
                    "uuid": format!("u-{i}"),
                    "sessionId": "big-session",
                    "cwd": "/work/proj",
                    "timestamp": "2026-12-25T10:00:00Z",
                    "message": {
                        "role": if i % 2 == 0 { "user" } else { "assistant" },
                        "content": mk_mixed_text(i, 400),
                    }
                });
                writeln!(f, "{line}").unwrap();
            }
        }
        for s in 0..49usize {
            let p = projects_dir.join(format!("small-{s:02}.jsonl"));
            let mut f = fs::File::create(&p).unwrap();
            for i in 0..10usize {
                let line = json!({
                    "type": if i % 2 == 0 { "user" } else { "assistant" },
                    "uuid": format!("sm-{s}-{i}"),
                    "sessionId": format!("small-{s:02}"),
                    "cwd": "/work/proj",
                    "timestamp": "2026-12-25T10:00:00Z",
                    "message": {
                        "role": if i % 2 == 0 { "user" } else { "assistant" },
                        "content": format!("Small session {s} turn {i}"),
                    }
                });
                writeln!(f, "{line}").unwrap();
            }
        }
        let db = MemoryDb::open(&tmp.path().join("memory.db")).unwrap();
        let _ = claude::sync_claude(&db, tmp.path().join("claude/projects").as_path()).unwrap();

        // Append 2 new lines (bump mtime by rewriting tail cleanly via open append)
        {
            let mut f = fs::OpenOptions::new().append(true).open(&big_file).unwrap();
            for i in 2000..2002usize {
                let line = json!({
                    "type": "user",
                    "uuid": format!("u-{i}"),
                    "sessionId": "big-session",
                    "cwd": "/work/proj",
                    "timestamp": "2026-12-25T12:00:00Z",
                    "message": { "role": "user", "content": mk_mixed_text(i, 400) }
                });
                writeln!(f, "{line}").unwrap();
            }
            let _ = f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2));
        }
        let t0 = Instant::now();
        let st = claude::sync_claude(&db, tmp.path().join("claude/projects").as_path()).unwrap();
        let elapsed = t0.elapsed();
        assert_eq!(st.events_inserted, 2);
        println!("[sync_claude_incremental]   {}", fmt_ms(elapsed));
    }

    // -----------------------------------------------------------------------
    // 4. sync_cursor_incremental: 40 composers x 40 bubbles in cursorDiskKV
    // -----------------------------------------------------------------------
    {
        let tmp = TempDir::new().unwrap();
        let ws_root = tmp.path().join("cursor/User/workspaceStorage");
        let global_dir = tmp.path().join("cursor/User/globalStorage");
        let ws_dir = ws_root.join("ws-1");
        fs::create_dir_all(&ws_dir).unwrap();
        fs::create_dir_all(&global_dir).unwrap();
        fs::write(
            ws_dir.join("workspace.json"),
            r#"{"folder":"file:///work/cursor-proj"}"#,
        )
        .unwrap();
        let global_db = global_dir.join("state.vscdb");
        let cconn = Connection::open(&global_db).unwrap();
        cconn
            .execute_batch(
                "CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value BLOB);
                 CREATE TABLE composerHeaders (composerId TEXT PRIMARY KEY, workspaceId TEXT);",
            )
            .unwrap();
        cconn.execute_batch("BEGIN;").unwrap();
        for c in 0..40usize {
            let cid = format!("comp-{c:03}");
            cconn
                .execute(
                    "INSERT INTO composerHeaders (composerId, workspaceId) VALUES (?1, 'ws-1')",
                    params![cid],
                )
                .unwrap();
            let mut headers = Vec::with_capacity(40);
            for b in 0..40usize {
                let bid = format!("bub-{b:03}");
                let btype = if b % 2 == 0 { 1 } else { 2 };
                headers.push(json!({"bubbleId": bid, "type": btype}));
                let bval = json!({
                    "bubbleId": bid,
                    "type": btype,
                    "text": mk_mixed_text(c * 100 + b, 300),
                    "createdAt": 1798000000000i64 + (c as i64 * 1000) + b as i64,
                });
                cconn
                    .execute(
                        "INSERT INTO cursorDiskKV (key, value) VALUES (?1, ?2)",
                        params![format!("bubbleId:{cid}:{bid}"), bval.to_string()],
                    )
                    .unwrap();
            }
            let comp = json!({
                "composerId": cid,
                "name": format!("Composer {c}"),
                "lastUpdatedAt": 1798000000000i64 + (c as i64 * 1000),
                "fullConversationHeadersOnly": headers,
            });
            cconn
                .execute(
                    "INSERT INTO cursorDiskKV (key, value) VALUES (?1, ?2)",
                    params![format!("composerData:{cid}"), comp.to_string()],
                )
                .unwrap();
        }
        cconn.execute_batch("COMMIT;").unwrap();

        let db = MemoryDb::open(&tmp.path().join("memory.db")).unwrap();
        let t_init = Instant::now();
        let st_init = cursor::sync_cursor(&db, &ws_root).unwrap();
        let init_elapsed = t_init.elapsed();
        assert_eq!(st_init.events_inserted, 1600);

        // Append 1 bubble to composer comp-000
        let cid0 = "comp-000";
        let bid_new = "bub-040";
        let bval_new = json!({
            "bubbleId": bid_new,
            "type": 1,
            "text": "newly appended cursor bubble for incremental sync",
            "createdAt": 1798005000000i64,
        });
        cconn
            .execute(
                "INSERT INTO cursorDiskKV (key, value) VALUES (?1, ?2)",
                params![format!("bubbleId:{cid0}:{bid_new}"), bval_new.to_string()],
            )
            .unwrap();
        let mut headers0: Vec<_> = (0..41usize)
            .map(|b| json!({"bubbleId": format!("bub-{b:03}"), "type": if b % 2 == 0 { 1 } else { 2 }}))
            .collect();
        let _ = &mut headers0;
        let comp0 = json!({
            "composerId": cid0,
            "name": "Composer 0",
            "lastUpdatedAt": 1798005000000i64,
            "fullConversationHeadersOnly": headers0,
        });
        cconn
            .execute(
                "UPDATE cursorDiskKV SET value = ?2 WHERE key = ?1",
                params![format!("composerData:{cid0}"), comp0.to_string()],
            )
            .unwrap();
        drop(cconn);
        // Ensure mtime advances beyond integer-second granularity (realistic later turn).
        let bumped = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
        let _ = fs::OpenOptions::new()
            .write(true)
            .open(&global_db)
            .unwrap()
            .set_modified(bumped);

        let t_inc = Instant::now();
        let st_inc = cursor::sync_cursor(&db, &ws_root).unwrap();
        let inc_elapsed = t_inc.elapsed();
        assert_eq!(st_inc.events_inserted, 1);
        println!(
            "[sync_cursor_initial]       {}\n[sync_cursor_incremental]   {}",
            fmt_ms(init_elapsed),
            fmt_ms(inc_elapsed)
        );
    }

    // -----------------------------------------------------------------------
    // 5. sync_antigravity_scan: 2,000 noise files + 10 transcripts
    // -----------------------------------------------------------------------
    {
        let tmp = TempDir::new().unwrap();
        let agy_root = tmp.path().join("agy-sessions");
        for i in 0..10usize {
            let brain_dir = agy_root.join(format!("root-{i}/brain/conv-{i}"));
            let logs_dir = brain_dir.join(".system_generated/logs");
            let scratch_dir = brain_dir.join("scratch");
            let artifacts_dir = brain_dir.join("artifacts");
            fs::create_dir_all(&logs_dir).unwrap();
            fs::create_dir_all(&scratch_dir).unwrap();
            fs::create_dir_all(&artifacts_dir).unwrap();
            for n in 0..100usize {
                fs::write(scratch_dir.join(format!("tmp-{n}.txt")), "noise").unwrap();
                fs::write(artifacts_dir.join(format!("img-{n}.png")), "png").unwrap();
            }
            let mut f = fs::File::create(logs_dir.join("transcript.jsonl")).unwrap();
            let count = if i == 0 { 1000usize } else { 20usize };
            for j in 0..count {
                let line = json!({
                    "type": if j % 2 == 0 { "USER_INPUT" } else { "PLANNER_RESPONSE" },
                    "step_index": j,
                    "created_at": "2026-12-25T10:00:00Z",
                    "content": mk_mixed_text(i * 1000 + j, 220),
                });
                writeln!(f, "{line}").unwrap();
            }
        }

        let db = MemoryDb::open(&tmp.path().join("memory.db")).unwrap();
        let _ = antigravity::sync_antigravity(&db, &agy_root).unwrap();

        let target_log = agy_root.join("root-0/brain/conv-0/.system_generated/logs/transcript.jsonl");
        {
            let mut f = fs::OpenOptions::new().append(true).open(&target_log).unwrap();
            for j in 1000..1002usize {
                let line = json!({
                    "type": "USER_INPUT",
                    "step_index": j,
                    "created_at": "2026-12-25T11:00:00Z",
                    "content": mk_mixed_text(j, 220),
                });
                writeln!(f, "{line}").unwrap();
            }
            let _ = f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2));
        }
        let t0 = Instant::now();
        let st = antigravity::sync_antigravity(&db, &agy_root).unwrap();
        let elapsed = t0.elapsed();
        assert_eq!(st.events_inserted, 2);
        println!("[sync_antigravity_scan]     {}", fmt_ms(elapsed));
    }

    // -----------------------------------------------------------------------
    // 6. cache_telemetry_20k
    // -----------------------------------------------------------------------
    {
        let db = MemoryDb::open_in_memory().unwrap();
        let tx = db.conn().unchecked_transaction().unwrap();
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO cache_events (
                        tier, channel, agent, project, session_id, session_title, operation,
                        action, hit, items_returned, tokens_served, latency_ms, detail, created_at, created_epoch
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                )
                .unwrap();
            let agents = ["claude", "codex", "antigravity", "dsh", "opencode"];
            let tiers = ["l0", "l1", "l2"];
            for i in 0..20_000i64 {
                let age = (i * 97) % (20 * 86_400);
                let ep = now - age;
                let (iso, _) = memory_core::text::epoch_to_iso_and_secs(ep);
                let op = if i % 10 == 0 { "write" } else { "read" };
                stmt.execute(params![
                    tiers[(i as usize) % 3],
                    if i % 2 == 0 { "mcp" } else { "hook" },
                    agents[(i as usize) % agents.len()],
                    format!("proj-{}", i % 10),
                    format!("s-{}", i % 50),
                    "bench session",
                    op,
                    "mcp:memory_search",
                    if i % 4 != 0 { 1 } else { 0 },
                    3,
                    120,
                    2,
                    "bench",
                    iso,
                    ep,
                ])
                .unwrap();
            }
        }
        tx.commit().unwrap();

        let t0 = Instant::now();
        let summary = db.cache_telemetry_summary(None, 160).unwrap();
        let elapsed = t0.elapsed();
        assert!(summary.total_calls_all > 0);
        println!("[cache_telemetry_20k]       {}", fmt_ms(elapsed));
    }

    // -----------------------------------------------------------------------
    // 7. list_projects_50 (50 projects x 20 memories each)
    // -----------------------------------------------------------------------
    {
        let db = MemoryDb::open_in_memory().unwrap();
        let mut events = Vec::with_capacity(50);
        for p in 0..50usize {
            let proj = format!("proj-{p:02}");
            events.push(NewEvent {
                event_uid: format!("lp-{p}"),
                source: "claude".into(),
                session_id: format!("lp-s-{p}"),
                project: proj.clone(),
                project_path: format!("/work/{proj}"),
                title: proj,
                role: "user".into(),
                content: "project event".into(),
                raw_tool_summary: String::new(),
                ts: "2026-12-25T10:00:00Z".into(),
                ts_epoch: now - p as i64 * 100,
                origin_path: "/fake".into(),
                meta_json: "{}".into(),
            });
        }
        seed_events_fast(&db, &events);
        for p in 0..50usize {
            let proj = format!("proj-{p:02}");
            for m in 0..20usize {
                upsert_memory(
                    &db,
                    &MemoryInput {
                        id: None,
                        scope: "project".into(),
                        project: proj.clone(),
                        tier: "l1".into(),
                        kind: "decision".into(),
                        title: format!("Card {p}-{m}"),
                        summary: "sum".into(),
                        body: "body".into(),
                        status: Some(if m % 5 == 0 { "pending" } else { "active" }.into()),
                        auto_load: m < 4,
                        source_session_id: None,
                        source_event_id: None,
                        source_agent: Some("manual".into()),
                        anchors: Vec::new(),
                        superseded_by_id: None,
                    },
                )
                .unwrap();
            }
        }
        let t0 = Instant::now();
        for _ in 0..20 {
            let projs = db.list_projects().unwrap();
            assert_eq!(projs.len(), 50);
        }
        println!("[list_projects_50_x20]      {}", fmt_ms(t0.elapsed()));
    }

    // -----------------------------------------------------------------------
    // 8. auto_organize_eval: 25 projects (15 ancient unwatermarked, 5 cooldown, 5 active)
    // -----------------------------------------------------------------------
    {
        let db = MemoryDb::open_in_memory().unwrap();
        let mut events = Vec::new();
        for p in 0..25usize {
            let proj = format!("org-{p:02}");
            let base_ep = if p < 15 {
                now - 50 * 86_400 // > 40d old, unwatermarked
            } else {
                now - 3 * 3600
            };
            let ev_count = if p < 15 { 400 } else { 40 };
            for i in 0..ev_count {
                events.push(NewEvent {
                    event_uid: format!("ao-{p}-{i}"),
                    source: "claude".into(),
                    session_id: format!("ao-s-{p}-{}", i % 3),
                    project: proj.clone(),
                    project_path: format!("/work/{proj}"),
                    title: proj.clone(),
                    role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                    content: mk_mixed_text(p * 1000 + i, 500),
                    raw_tool_summary: String::new(),
                    ts: "2026-11-10T10:00:00Z".into(),
                    ts_epoch: base_ep + i as i64,
                    origin_path: "/fake".into(),
                    meta_json: "{}".into(),
                });
            }
        }
        seed_events_fast(&db, &events);
        for p in 15..20usize {
            db.conn()
                .execute(
                    "INSERT INTO organize_watermarks
                     (project, last_event_id, last_event_epoch, last_native_mtime, last_run_at, last_run_epoch, last_status, consecutive_failures, next_retry_epoch)
                     VALUES (?1, 0, 0, 0, '2026-12-30T00:00:00Z', ?2, 'ok', 0, 0)",
                    params![format!("org-{p:02}"), now - 1800],
                )
                .unwrap();
        }
        let cfg = AppConfig::default();
        let t0 = Instant::now();
        let cands = evaluate_auto_organize_candidates(&db, &cfg, now).unwrap();
        let elapsed = t0.elapsed();
        assert_eq!(cands.len(), 25);
        println!("[auto_organize_eval]        {}", fmt_ms(elapsed));
    }

    // -----------------------------------------------------------------------
    // 9. session_start_anchors_5x in a 2,500-file mock repo
    // -----------------------------------------------------------------------
    {
        let tmp = TempDir::new().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        for d in 0..50usize {
            let dir = repo.join(format!("pkg/mod_{d:02}"));
            fs::create_dir_all(&dir).unwrap();
            for f in 0..50usize {
                fs::write(
                    dir.join(format!("file_{d:02}_{f:02}.rs")),
                    format!("pub fn func_{d}_{f}() {{}}\n"),
                )
                .unwrap();
            }
        }
        let db = MemoryDb::open_in_memory().unwrap();
        for i in 0..15usize {
            // Unanchored cards mentioning missing bare filenames trigger filename index walks
            upsert_memory(
                &db,
                &MemoryInput {
                    id: None,
                    scope: "project".into(),
                    project: "repo".into(),
                    tier: "l1".into(),
                    kind: "decision".into(),
                    title: format!("Unanchored rule {i}"),
                    summary: "summary".into(),
                    body: format!("Refer to `nonexistent_{i}.rs` and `missing_helper_{i}.ts`."),
                    status: Some("active".into()),
                    auto_load: false,
                    source_session_id: None,
                    source_event_id: None,
                    source_agent: Some("manual".into()),
                    anchors: Vec::new(),
                    superseded_by_id: None,
                },
            )
            .unwrap();
        }
        for i in 0..5usize {
            upsert_memory(
                &db,
                &MemoryInput {
                    id: None,
                    scope: "project".into(),
                    project: "repo".into(),
                    tier: "l1".into(),
                    kind: "rule".into(),
                    title: format!("Anchored rule {i}"),
                    summary: "summary".into(),
                    body: "anchored".into(),
                    status: Some("active".into()),
                    auto_load: true,
                    source_session_id: None,
                    source_event_id: None,
                    source_agent: Some("manual".into()),
                    anchors: vec![memory_core::MemoryAnchor {
                        path: format!("pkg/mod_00/file_00_{i:02}.rs"),
                        symbol: Some(format!("func_0_{i}")),
                    }],
                    superseded_by_id: None,
                },
            )
            .unwrap();
        }

        let t0 = Instant::now();
        for _ in 0..5 {
            let _ = backfill_project_anchors(&db, "repo", &repo).unwrap();
            let _ = get_project_context_for_cwd(&db, "repo", 900, true, Some(&repo)).unwrap();
        }
        println!("[session_start_anchors_5x]  {}", fmt_ms(t0.elapsed()));
    }

    // -----------------------------------------------------------------------
    // 10. redact_5k_clean + 500 secret strings
    // -----------------------------------------------------------------------
    {
        let clean = mk_mixed_text(7, 1200);
        let dirty = format!(
            "{} api_key=\"sk-proj1234567890abcdef1234\" Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
            mk_mixed_text(8, 1000)
        );
        let mut sink = 0usize;
        let t0 = Instant::now();
        for _ in 0..5000 {
            sink += redact_secrets(&clean).len();
        }
        for _ in 0..500 {
            sink += redact_secrets(&dirty).len();
        }
        let elapsed = t0.elapsed();
        assert!(sink > 0);
        println!("[redact_5k_clean_500_dirty] {}", fmt_ms(elapsed));

        let mut cow_sink = 0usize;
        let t_cow = Instant::now();
        for _ in 0..5000 {
            cow_sink += memory_core::redact_secrets_cow(&clean).len();
        }
        for _ in 0..500 {
            cow_sink += memory_core::redact_secrets_cow(&dirty).len();
        }
        let elapsed_cow = t_cow.elapsed();
        assert_eq!(cow_sink, sink);
        println!("[redact_cow_5k_clean_500_dirty] {}", fmt_ms(elapsed_cow));
    }

    // -----------------------------------------------------------------------
    // 11. tokenize_fts_2k
    // -----------------------------------------------------------------------
    {
        let sample = mk_mixed_text(42, 1000);
        let mut sink = 0usize;
        let t0 = Instant::now();
        for _ in 0..2000 {
            sink += tokenize_for_fts(&sample).len();
        }
        let elapsed = t0.elapsed();
        assert!(sink > 0);
        println!("[tokenize_fts_2k]           {}", fmt_ms(elapsed));
    }

    // -----------------------------------------------------------------------
    // 12. session_read_page: 4,000 events, read offset=0 limit=50 + redact
    // -----------------------------------------------------------------------
    {
        let db = MemoryDb::open_in_memory().unwrap();
        let mut events = Vec::with_capacity(4000);
        for i in 0..4000usize {
            events.push(NewEvent {
                event_uid: format!("sr-{i}"),
                source: "claude".into(),
                session_id: "sr-sess".into(),
                project: "sr-proj".into(),
                project_path: "/work/sr-proj".into(),
                title: "Long session".into(),
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: mk_mixed_text(i, 600),
                raw_tool_summary: String::new(),
                ts: "2026-12-25T10:00:00Z".into(),
                ts_epoch: now - 4000 + i as i64,
                origin_path: "/fake".into(),
                meta_json: "{}".into(),
            });
        }
        seed_events_fast(&db, &events);

        let t0 = Instant::now();
        let detail = db.get_session_detail("sr-sess", 5000).unwrap().unwrap();
        let page: Vec<String> = detail
            .events
            .into_iter()
            .map(|ev| redact_secrets(&ev.content))
            .take(50)
            .collect();
        let elapsed = t0.elapsed();
        assert_eq!(page.len(), 50);
        println!("[session_read_page_legacy]  {}", fmt_ms(elapsed));

        let t_fast = Instant::now();
        let (_, _, fast_events) = db.get_session_events_page("sr-sess", 0, 50).unwrap().unwrap();
        let fast_page: Vec<std::borrow::Cow<'_, str>> = fast_events
            .iter()
            .map(|ev| memory_core::redact_secrets_cow(&ev.content))
            .collect();
        let elapsed_fast = t_fast.elapsed();
        assert_eq!(fast_page.len(), 50);
        println!("[session_read_page_fast]    {}", fmt_ms(elapsed_fast));
    }
}
