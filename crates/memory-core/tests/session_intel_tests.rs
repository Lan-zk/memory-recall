use std::fs;
use std::path::Path;

use memory_core::adapters::antigravity::sync_antigravity;
use memory_core::adapters::claude::sync_claude;
use memory_core::{
    list_memories, now_iso_and_epoch, tokenize_for_fts, MemoryDb, MemoryHome, NewEvent,
    SearchQuery, SessionFilter,
};
use rusqlite::{params, Connection};
use serde_json::json;
use tempfile::TempDir;

fn create_conversation_summaries_db(
    db_path: &Path,
    rows: &[(&str, &str, &str, &str, i64, &str, i64)],
) {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let conn = Connection::open(db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE conversation_summaries (
            conversation_id TEXT PRIMARY KEY,
            title TEXT NOT NULL DEFAULT '',
            workspace_uris TEXT NOT NULL DEFAULT '[]',
            parent_conversation_id TEXT NOT NULL DEFAULT '',
            nesting_depth INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT '',
            not_fully_idle NUMERIC NOT NULL DEFAULT 0
        );",
    )
    .unwrap();
    for (conv_id, title, uris, parent_id, depth, status, not_idle) in rows {
        conn.execute(
            "INSERT INTO conversation_summaries
             (conversation_id, title, workspace_uris, parent_conversation_id, nesting_depth, status, not_fully_idle)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![conv_id, title, uris, parent_id, depth, status, not_idle],
        )
        .unwrap();
    }
}

fn write_agy_transcript(root: &Path, hex_root: &str, conv_id: &str, lines: &[serde_json::Value]) {
    let dir = root
        .join(hex_root)
        .join("brain")
        .join(conv_id)
        .join(".system_generated/logs");
    fs::create_dir_all(&dir).unwrap();
    let body = lines
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(dir.join("transcript.jsonl"), format!("{body}\n")).unwrap();
}

#[test]
fn antigravity_reads_conversation_summaries_workspace_title_subagent_and_tool_role() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let agy_root = tmp.path().join("orca/agy-sessions");
    let hex_root = "cae6fd42de133c9806b1b5f4379f31d6";

    let summary_db = agy_root.join(hex_root).join("conversation_summaries.db");
    create_conversation_summaries_db(
        &summary_db,
        &[
            (
                "conv-main",
                "Agent Memory Visualization App Design",
                r#"["file:///tmp/scratch","file:///Users/alice/Library/Application%20Support/orca/chat-scratch/cae6fd42de133c9806b1b5f4379f31d6","file:///Users/alice/Dev/My%20Projects/memory-recall"]"#,
                "",
                0,
                "CASCADE_RUN_STATUS_RUNNING",
                1,
            ),
            (
                "conv-sub-parent",
                "Swarm Worker Core",
                r#"["file:///Users/alice/Dev/My%20Projects/memory-recall"]"#,
                "conv-main",
                1,
                "CASCADE_RUN_STATUS_IDLE",
                0,
            ),
            (
                "conv-sub-depth",
                "Deep Nested Tool Runner",
                r#"["file:///Users/alice/Dev/My%20Projects/memory-recall"]"#,
                "",
                2,
                "CASCADE_RUN_STATUS_IDLE",
                0,
            ),
            (
                "conv-scratch-only",
                "Scratch Only Chat",
                r#"["file:///Users/alice/Library/Application%20Support/orca/chat-scratch/cae6fd42de133c9806b1b5f4379f31d6"]"#,
                "",
                0,
                "CASCADE_RUN_STATUS_IDLE",
                0,
            ),
            (
                "conv-win-cjk",
                "Windows Path Decoding",
                r#"["file:///C%3A/Users/lzk/Dev/My%20App/%E8%AE%B0%E5%BF%86"]"#,
                "",
                0,
                "CASCADE_RUN_STATUS_IDLE",
                0,
            ),
        ],
    );

    // Use old timestamps so only AGY running flag makes conv-main active.
    let old_ts = "2025-06-01T10:00:00Z";
    let old_ts2 = "2025-06-01T10:01:00Z";
    let old_ts3 = "2025-06-01T10:02:00Z";
    let old_ts4 = "2025-06-01T10:03:00Z";

    write_agy_transcript(
        &agy_root,
        hex_root,
        "conv-main",
        &[
            json!({"step_index": 1, "type": "USER_INPUT", "created_at": old_ts, "content": "<USER_REQUEST>\n优化会话智能与标题解析\n</USER_REQUEST>"}),
            json!({"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": old_ts2, "content": "", "tool_calls": [{"name": "read_board"}]}),
            json!({"step_index": 3, "type": "PLANNER_RESPONSE", "created_at": old_ts3, "content": "已完成数据库迁移设计。", "tool_calls": [{"name": "edit_file"}]}),
            json!({"step_index": 4, "type": "CHECKPOINT", "created_at": old_ts4, "content": "里程碑完成"}),
        ],
    );

    write_agy_transcript(
        &agy_root,
        hex_root,
        "conv-sub-parent",
        &[
            json!({"step_index": 1, "type": "USER_INPUT", "created_at": old_ts, "content": "Implement subagent detection"}),
            json!({"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": old_ts2, "content": "Done implementing."}),
        ],
    );

    write_agy_transcript(
        &agy_root,
        hex_root,
        "conv-sub-depth",
        &[
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "created_at": old_ts, "content": "", "tool_calls": [{"name": "read_board"}, {"name": "swarm_wait"}]}),
        ],
    );

    write_agy_transcript(
        &agy_root,
        hex_root,
        "conv-scratch-only",
        &[
            json!({"step_index": 1, "type": "USER_INPUT", "created_at": old_ts, "content": "Quick scratch note"}),
            json!({"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": old_ts2, "content": "Noted."}),
        ],
    );

    write_agy_transcript(
        &agy_root,
        hex_root,
        "conv-win-cjk",
        &[
            json!({"step_index": 1, "type": "USER_INPUT", "created_at": old_ts, "content": "检查 Windows URI 路径"}),
            json!({"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": old_ts2, "content": "路径解码正确。"}),
        ],
    );

    let stats1 = sync_antigravity(&db, &agy_root).unwrap();
    assert_eq!(stats1.files_scanned, 5);
    assert!(stats1.warnings.is_empty(), "warnings={:?}", stats1.warnings);
    assert_eq!(stats1.events_inserted, 11);

    // 2nd sync is idempotent.
    let stats2 = sync_antigravity(&db, &agy_root).unwrap();
    assert_eq!(stats2.events_inserted, 0);
    assert_eq!(stats2.files_skipped, 5);

    // Verify conv-main project, title, live status, and tool-only role classification.
    let main_detail = db.get_session_detail("conv-main", 50).unwrap().unwrap();
    assert_eq!(main_detail.session.project, "memory-recall");
    assert_eq!(
        main_detail.session.project_path,
        "/Users/alice/Dev/My Projects/memory-recall"
    );
    assert_eq!(
        main_detail.session.title,
        "Agent Memory Visualization App Design"
    );
    assert!(!main_detail.session.is_subagent);
    assert!(main_detail.session.parent_session_id.is_empty());
    assert!(main_detail.session.has_human_turns);
    assert_eq!(main_detail.session.handoff_state, "active");

    // Step 2 tool-only PLANNER_RESPONSE MUST be role="tool" with raw_tool_summary populated!
    let tool_ev = &main_detail.events[1];
    assert_eq!(tool_ev.role, "tool");
    assert_eq!(tool_ev.content, "[tools: read_board]");
    assert_eq!(tool_ev.raw_tool_summary, "read_board");

    // Step 3 text+tool PLANNER_RESPONSE remains role="assistant".
    let assistant_ev = &main_detail.events[2];
    assert_eq!(assistant_ev.role, "assistant");
    assert_eq!(assistant_ev.content, "已完成数据库迁移设计。");
    assert_eq!(assistant_ev.raw_tool_summary, "edit_file");

    // Verify subagents.
    let sub1 = db.get_session_detail("conv-sub-parent", 20).unwrap().unwrap();
    assert!(sub1.session.is_subagent);
    assert_eq!(sub1.session.parent_session_id, "conv-main");
    assert_eq!(sub1.session.project, "memory-recall");
    assert_eq!(sub1.session.title, "Swarm Worker Core");

    let sub2 = db.get_session_detail("conv-sub-depth", 20).unwrap().unwrap();
    assert!(sub2.session.is_subagent);
    assert!(!sub2.session.has_human_turns);
    assert_eq!(sub2.events[0].role, "tool");
    assert_eq!(sub2.events[0].raw_tool_summary, "read_board, swarm_wait");

    // Verify scratch-only avoids 32-char hex project.
    let scratch = db
        .get_session_detail("conv-scratch-only", 20)
        .unwrap()
        .unwrap();
    assert_eq!(scratch.session.project, "antigravity");
    assert_ne!(scratch.session.project, hex_root);

    // Verify Windows percent-encoded CJK URI.
    let win = db.get_session_detail("conv-win-cjk", 20).unwrap().unwrap();
    assert_eq!(win.session.project, "记忆");
    assert_eq!(win.session.project_path, "C:/Users/lzk/Dev/My App/记忆");

    // No 32-char hex project in project list.
    let projects = db.list_projects().unwrap();
    assert!(projects.iter().all(|p| p.project != hex_root));

    // Default list_sessions hides subagents & tool-only sessions.
    let visible = db.list_sessions(&SessionFilter::default()).unwrap();
    let visible_ids: Vec<&str> = visible.iter().map(|s| s.session_id.as_str()).collect();
    assert!(visible_ids.contains(&"conv-main"));
    assert!(visible_ids.contains(&"conv-scratch-only"));
    assert!(visible_ids.contains(&"conv-win-cjk"));
    assert!(!visible_ids.contains(&"conv-sub-parent"));
    assert!(!visible_ids.contains(&"conv-sub-depth"));

    // include_subagents=true shows all 5.
    let all = db
        .list_sessions(&SessionFilter {
            include_subagents: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(all.len(), 5);
}

#[test]
fn claude_subagent_detection_covers_subagents_dir_agent_prefix_and_is_sidechain() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let projects_dir = tmp.path().join("claude/projects");
    let proj_dir = projects_dir.join("-Users-alice-Dev-demo-app");
    let subagents_dir = proj_dir.join("main-parent-uuid").join("subagents");
    fs::create_dir_all(&subagents_dir).unwrap();

    // 1. Normal main Claude session
    fs::write(
        proj_dir.join("main-parent-uuid.jsonl"),
        [
            json!({
                "type": "user",
                "sessionId": "main-parent-uuid",
                "isSidechain": false,
                "cwd": "/Users/alice/Dev/demo-app",
                "uuid": "m-u1",
                "timestamp": "2025-07-01T10:00:00Z",
                "message": {"role": "user", "content": "重构支付模块"}
            }),
            json!({
                "type": "assistant",
                "sessionId": "main-parent-uuid",
                "isSidechain": false,
                "cwd": "/Users/alice/Dev/demo-app",
                "uuid": "m-a1",
                "timestamp": "2025-07-01T10:01:00Z",
                "message": {"role": "assistant", "content": "已完成支付模块重构。"}
            }),
        ]
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n"),
    )
    .unwrap();

    // 2. Real Claude Code nested subagent (`<parent>/subagents/agent-<id>.jsonl`), where
    //    `sessionId` in JSON lines is the parent UUID!
    fs::write(
        subagents_dir.join("agent-a21d87c.jsonl"),
        [
            json!({
                "type": "user",
                "sessionId": "main-parent-uuid",
                "agentId": "a21d87c",
                "isSidechain": true,
                "cwd": "/Users/alice/Dev/demo-app",
                "uuid": "s1-u1",
                "timestamp": "2025-07-01T10:00:30Z",
                "message": {"role": "user", "content": "Search payment callers"}
            }),
            json!({
                "type": "assistant",
                "sessionId": "main-parent-uuid",
                "agentId": "a21d87c",
                "isSidechain": true,
                "cwd": "/Users/alice/Dev/demo-app",
                "uuid": "s1-a1",
                "timestamp": "2025-07-01T10:00:40Z",
                "message": {"role": "assistant", "content": "Found 3 callers."}
            }),
        ]
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n"),
    )
    .unwrap();

    // 3. Flat `agent-*.jsonl` file
    fs::write(
        proj_dir.join("agent-flat-worker.jsonl"),
        json!({
            "type": "user",
            "sessionId": "agent-flat-worker",
            "cwd": "/Users/alice/Dev/demo-app",
            "uuid": "s2-u1",
            "timestamp": "2025-07-01T10:02:00Z",
            "message": {"role": "user", "content": "Flat agent task"}
        })
        .to_string(),
    )
    .unwrap();

    // 4. Plain filename with `"isSidechain": true`
    fs::write(
        proj_dir.join("sidechain-custom.jsonl"),
        json!({
            "type": "user",
            "sessionId": "sidechain-custom",
            "parentSessionId": "main-parent-uuid",
            "isSidechain": true,
            "cwd": "/Users/alice/Dev/demo-app",
            "uuid": "s3-u1",
            "timestamp": "2025-07-01T10:03:00Z",
            "message": {"role": "user", "content": "Sidechain exploration"}
        })
        .to_string(),
    )
    .unwrap();

    let stats = sync_claude(&db, &projects_dir).unwrap();
    assert_eq!(stats.files_scanned, 4);
    assert_eq!(stats.events_inserted, 6);

    // Parent session stays clean & non-subagent!
    let main = db
        .get_session_detail("main-parent-uuid", 20)
        .unwrap()
        .unwrap();
    assert!(!main.session.is_subagent);
    assert_eq!(main.events.len(), 2);

    // Nested subagent has its own session_id, is_subagent=true, parent_session_id=main-parent-uuid!
    let nested = db
        .get_session_detail("agent-a21d87c", 20)
        .unwrap()
        .unwrap();
    assert!(nested.session.is_subagent);
    assert_eq!(nested.session.parent_session_id, "main-parent-uuid");

    let flat = db
        .get_session_detail("agent-flat-worker", 20)
        .unwrap()
        .unwrap();
    assert!(flat.session.is_subagent);

    let sidechain = db
        .get_session_detail("sidechain-custom", 20)
        .unwrap()
        .unwrap();
    assert!(sidechain.session.is_subagent);
    assert_eq!(sidechain.session.parent_session_id, "main-parent-uuid");

    // Default filter returns only the main session.
    let visible = db.list_sessions(&SessionFilter::default()).unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].session_id, "main-parent-uuid");

    // include_subagents=true returns all 4.
    let all = db
        .list_sessions(&SessionFilter {
            include_subagents: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(all.len(), 4);
}

#[test]
fn session_handoff_state_and_handoff_first_sorting() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (_, now) = now_iso_and_epoch();

    let mk = |uid: &str, sid: &str, role: &str, content: &str, tool: &str, epoch: i64, meta: &str| {
        NewEvent {
            event_uid: uid.to_string(),
            source: "codex".to_string(),
            session_id: sid.to_string(),
            project: "demo".to_string(),
            project_path: "/Users/alice/Dev/demo".to_string(),
            title: sid.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            raw_tool_summary: tool.to_string(),
            ts: memory_core::text::epoch_to_iso_and_secs(epoch).0,
            ts_epoch: epoch,
            origin_path: "test".to_string(),
            meta_json: meta.to_string(),
        }
    };

    db.insert_events_batch(&[
        // 1. Starred normal session (3h ago)
        mk("e1", "s-starred-normal", "user", "Plan release", "", now - 10800, "{}"),
        mk("e2", "s-starred-normal", "assistant", "Release plan ready.", "", now - 10790, "{}"),
        // 2. Active recent session (5 min ago)
        mk("e3", "s-active-recent", "user", "Check build", "", now - 300, "{}"),
        mk("e4", "s-active-recent", "assistant", "Build green.", "", now - 290, "{}"),
        // 3. Active via AGY live running flag (even though 4h ago)
        mk("e5", "s-active-agy", "user", "Long migration", "", now - 14400, r#"{"agy_running":true}"#),
        mk("e6", "s-active-agy", "assistant", "Running step 3...", "", now - 14390, r#"{"agy_running":true}"#),
        // 4. Interrupted: unanswered user turn followed only by tool event (2h ago)
        mk("e7", "s-interrupted-unanswered", "user", "Fix crash on startup", "", now - 7200, "{}"),
        mk("e8", "s-interrupted-unanswered", "tool", "[tools: read_file]", "read_file", now - 7190, "{}"),
        // 5. Interrupted: assistant quota/429 error (2.5h ago)
        mk("e9", "s-interrupted-quota", "user", "Summarize repo", "", now - 9000, "{}"),
        mk("e10", "s-interrupted-quota", "assistant", "HTTP 429: rate limit exceeded", "", now - 8990, "{}"),
        // 6. Interrupted: Chinese quota/timeout signal in tool event (2.6h ago)
        mk("e11", "s-interrupted-zh", "user", "运行全量测试", "", now - 9360, "{}"),
        mk("e12", "s-interrupted-zh", "assistant", "正在执行", "", now - 9355, "{}"),
        mk("e13", "s-interrupted-zh", "tool", "请求超时，模型限额已耗尽", "run_command", now - 9350, "{}"),
        // 7. Normal session newer than interrupted sessions (1h ago; contains "54290" which must NOT trigger "429")
        mk("e14", "s-normal-newer", "user", "Check server port", "", now - 3600, "{}"),
        mk("e15", "s-normal-newer", "assistant", "Server listening on port 54290.", "", now - 3590, "{}"),
        // 8. Tool-only recent session (has_human_turns=false -> hidden by default)
        mk("e16", "s-tool-only", "tool", "[tools: read_board]", "read_board", now - 60, "{}"),
        // 9. Subagent recent session (is_subagent=true -> hidden by default)
        mk("e17", "s-subagent", "user", "Helper task", "", now - 50, r#"{"is_subagent":true,"parent_session_id":"s-active-recent"}"#),
        mk("e18", "s-subagent", "assistant", "Helper finished.", "", now - 40, r#"{"is_subagent":true,"parent_session_id":"s-active-recent"}"#),
    ])
    .unwrap();
    db.set_session_starred("s-starred-normal", true).unwrap();

    // Verify computed states individually.
    assert_eq!(
        db.get_session_detail("s-starred-normal", 10).unwrap().unwrap().session.handoff_state,
        "normal"
    );
    assert_eq!(
        db.get_session_detail("s-active-recent", 10).unwrap().unwrap().session.handoff_state,
        "active"
    );
    assert_eq!(
        db.get_session_detail("s-active-agy", 10).unwrap().unwrap().session.handoff_state,
        "active"
    );
    assert_eq!(
        db.get_session_detail("s-interrupted-unanswered", 10).unwrap().unwrap().session.handoff_state,
        "interrupted"
    );
    assert_eq!(
        db.get_session_detail("s-interrupted-quota", 10).unwrap().unwrap().session.handoff_state,
        "interrupted"
    );
    assert_eq!(
        db.get_session_detail("s-interrupted-zh", 10).unwrap().unwrap().session.handoff_state,
        "interrupted"
    );
    assert_eq!(
        db.get_session_detail("s-normal-newer", 10).unwrap().unwrap().session.handoff_state,
        "normal"
    );
    let tool_only = db.get_session_detail("s-tool-only", 10).unwrap().unwrap().session;
    assert!(!tool_only.has_human_turns);
    assert_eq!(tool_only.handoff_state, "normal");

    // Handoff-first sorting: starred -> active (newest first) -> interrupted (newest first) -> normal (newest first)
    let handoff_ordered = db
        .list_sessions(&SessionFilter {
            handoff_first: true,
            ..Default::default()
        })
        .unwrap();
    let ordered_ids: Vec<&str> = handoff_ordered
        .iter()
        .map(|s| s.session_id.as_str())
        .collect();
    assert_eq!(
        ordered_ids,
        vec![
            "s-starred-normal",
            "s-active-recent",
            "s-active-agy",
            "s-interrupted-unanswered",
            "s-interrupted-quota",
            "s-interrupted-zh",
            "s-normal-newer",
        ]
    );

    // Default (time-ordered) puts s-normal-newer (1h ago) ahead of s-interrupted-unanswered (2h ago).
    let time_ordered = db.list_sessions(&SessionFilter::default()).unwrap();
    let time_ids: Vec<&str> = time_ordered.iter().map(|s| s.session_id.as_str()).collect();
    assert_eq!(
        time_ids,
        vec![
            "s-starred-normal",
            "s-active-recent",
            "s-normal-newer",
            "s-interrupted-unanswered",
            "s-interrupted-quota",
            "s-interrupted-zh",
            "s-active-agy",
        ]
    );

    // include_subagents=true exposes tool-only and subagent sessions too.
    let with_all = db
        .list_sessions(&SessionFilter {
            include_subagents: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(with_all.len(), 9);
}

#[test]
fn legacy_schema_migration_and_hex_project_and_tool_role_reconciliation_idempotent() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mhome"));
    home.ensure_dirs().unwrap();
    let hex_root = "cae6fd42de133c9806b1b5f4379f31d6";

    // Create sibling conversation_summaries.db in TempDir (never touches real user files).
    let agy_session_root = tmp.path().join("agy-sessions").join(hex_root);
    let summary_db = agy_session_root.join("conversation_summaries.db");
    create_conversation_summaries_db(
        &summary_db,
        &[
            (
                "conv-legacy-main",
                "Legacy Main Migrated",
                r#"["file:///Users/alice/Library/Application%20Support/orca/chat-scratch/cae6fd42de133c9806b1b5f4379f31d6","file:///Users/alice/Dev/memory-recall"]"#,
                "",
                0,
                "CASCADE_RUN_STATUS_RUNNING",
                1,
            ),
            (
                "conv-legacy-sub",
                "Legacy Sub Migrated",
                r#"["file:///Users/alice/Dev/memory-recall"]"#,
                "conv-legacy-main",
                1,
                "CASCADE_RUN_STATUS_IDLE",
                0,
            ),
        ],
    );

    let main_origin = agy_session_root
        .join("brain/conv-legacy-main/.system_generated/logs/transcript.jsonl")
        .to_string_lossy()
        .into_owned();
    let sub_origin = agy_session_root
        .join("brain/conv-legacy-sub/.system_generated/logs/transcript.jsonl")
        .to_string_lossy()
        .into_owned();

    // Seed a PRE-MIGRATION database with the old 15-column `sessions` table (no new columns)
    // and legacy hex-ID Antigravity sessions, legacy `[tools: ...]` assistant events, and legacy hex memories.
    {
        let raw = Connection::open(home.db_path()).unwrap();
        raw.execute_batch(
            "CREATE TABLE events (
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
            CREATE VIRTUAL TABLE events_fts USING fts5(
                search_text, search_title, project,
                content='events', content_rowid='id',
                tokenize='unicode61 remove_diacritics 2'
            );
            CREATE TRIGGER events_ai AFTER INSERT ON events BEGIN
                INSERT INTO events_fts(rowid, search_text, search_title, project)
                VALUES (new.id, new.search_text, new.search_title, new.project);
            END;
            CREATE TRIGGER events_au AFTER UPDATE ON events BEGIN
                INSERT INTO events_fts(events_fts, rowid, search_text, search_title, project)
                VALUES ('delete', old.id, old.search_text, old.search_title, old.project);
                INSERT INTO events_fts(rowid, search_text, search_title, project)
                VALUES (new.id, new.search_text, new.search_title, new.project);
            END;
            CREATE TABLE sessions (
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
            CREATE TABLE memories (
                id TEXT PRIMARY KEY,
                scope TEXT NOT NULL DEFAULT 'project',
                project TEXT NOT NULL DEFAULT '',
                tier TEXT NOT NULL DEFAULT 'l1',
                kind TEXT NOT NULL DEFAULT 'decision',
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'active',
                conflict_with_id TEXT,
                auto_load INTEGER NOT NULL DEFAULT 1,
                source_session_id TEXT,
                source_event_id INTEGER,
                source_agent TEXT,
                token_estimate INTEGER NOT NULL DEFAULT 10,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                invalidated_at TEXT
            );",
        )
        .unwrap();

        let search_leg1 = tokenize_for_fts("LegacyNeedle99 fix schema");
        raw.execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json)
             VALUES (?1, 'antigravity', 'conv-legacy-main', ?2, '', '', 'user', 'LegacyNeedle99 fix schema', '', '2025-05-01T10:00:00Z', 1746093600, ?3, '', '{}')",
            params!["leg-1", hex_root, search_leg1],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json)
             VALUES (?1, 'antigravity', 'conv-legacy-main', ?2, '', '', 'assistant', '[tools: read_board]', 'read_board', '2025-05-01T10:01:00Z', 1746093660, 'tools read_board', '', '{}')",
            params!["leg-2", hex_root],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json)
             VALUES (?1, 'antigravity', 'conv-legacy-main', ?2, '', '', 'assistant', 'Schema fixed.', '', '2025-05-01T10:02:00Z', 1746093720, 'schema fixed', '', '{}')",
            params!["leg-3", hex_root],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO sessions VALUES ('conv-legacy-main', 'antigravity', ?1, '', 'antigravity session', '[tools: read_board]', '2025-05-01T10:00:00Z', '2025-05-01T10:02:00Z', 1746093720, 3, 3, 0, 0, ?2, '[]')",
            params![hex_root, main_origin],
        )
        .unwrap();

        // Legacy tool-only subagent session
        raw.execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, raw_tool_summary, ts, ts_epoch, search_text, search_title, meta_json)
             VALUES (?1, 'antigravity', 'conv-legacy-sub', ?2, '', '', 'assistant', '[tools: search_web]', 'search_web', '2025-05-01T10:03:00Z', 1746093780, 'tools search_web', '', '{}')",
            params!["leg-4", hex_root],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO sessions VALUES ('conv-legacy-sub', 'antigravity', ?1, '', 'antigravity session', '[tools: search_web]', '2025-05-01T10:03:00Z', '2025-05-01T10:03:00Z', 1746093780, 1, 1, 0, 0, ?2, '[]')",
            params![hex_root, sub_origin],
        )
        .unwrap();

        // Legacy hex-project memories: one linked to session, one L0 brief without source_session_id
        raw.execute(
            "INSERT INTO memories (id, scope, project, tier, kind, title, summary, body, status, auto_load, source_session_id, source_agent, token_estimate, created_at, updated_at)
             VALUES ('mem-l1', 'project', ?1, 'l1', 'decision', 'WAL Rule', 'Use WAL', 'Always use WAL', 'active', 1, 'conv-legacy-main', 'antigravity', 20, '2025-05-01T10:00:00Z', '2025-05-01T10:00:00Z')",
            params![hex_root],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO memories (id, scope, project, tier, kind, title, summary, body, status, auto_load, source_session_id, source_agent, token_estimate, created_at, updated_at)
             VALUES ('mem-l0', 'project', ?1, 'l0', 'summary', 'Project Brief', 'Brief', 'Brief body', 'active', 1, NULL, 'antigravity', 30, '2025-05-01T10:00:00Z', '2025-05-01T10:00:00Z')",
            params![hex_root],
        )
        .unwrap();
    }

    // Opening home runs schema ALTER TABLE + reconcile_session_projects automatically.
    let db = MemoryDb::open_home(&home).unwrap();

    let main = db
        .get_session_detail("conv-legacy-main", 20)
        .unwrap()
        .unwrap();
    assert_eq!(main.session.project, "memory-recall");
    assert_eq!(main.session.project_path, "/Users/alice/Dev/memory-recall");
    assert_eq!(main.session.title, "Legacy Main Migrated");
    assert!(!main.session.is_subagent);
    assert!(main.session.has_human_turns);
    assert_eq!(main.session.handoff_state, "active");
    assert_eq!(main.session.turn_count, 2);
    assert_eq!(main.events[1].role, "tool");
    assert_eq!(main.events[0].project, "memory-recall");
    assert_eq!(main.events[1].project, "memory-recall");

    let sub = db
        .get_session_detail("conv-legacy-sub", 20)
        .unwrap()
        .unwrap();
    assert_eq!(sub.session.project, "memory-recall");
    assert_eq!(sub.session.title, "Legacy Sub Migrated");
    assert!(sub.session.is_subagent);
    assert_eq!(sub.session.parent_session_id, "conv-legacy-main");
    assert!(!sub.session.has_human_turns);
    assert_eq!(sub.session.turn_count, 0);
    assert_eq!(sub.events[0].role, "tool");

    // Default list hides the migrated subagent/tool-only session and shows only main.
    let visible = db.list_sessions(&SessionFilter::default()).unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].session_id, "conv-legacy-main");

    // Both session-linked and L0 project-level memories migrated off the hex ID.
    let migrated_mems = list_memories(&db, Some("project"), Some("memory-recall"), None, None).unwrap();
    assert_eq!(migrated_mems.len(), 2);
    let old_hex_mems = list_memories(&db, Some("project"), Some(hex_root), None, None).unwrap();
    assert!(old_hex_mems.is_empty());

    // FTS5 index reflects updated project name and migrated title.
    let hits = db
        .search_events(&SearchQuery {
            text: "LegacyNeedle99".into(),
            project: Some("memory-recall".into()),
            limit: Some(10),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].session_id, "conv-legacy-main");

    let title_hits = db
        .search_events(&SearchQuery {
            text: "Legacy Main Migrated".into(),
            project: Some("memory-recall".into()),
            limit: Some(10),
            ..Default::default()
        })
        .unwrap();
    assert!(!title_hits.is_empty());
    assert_eq!(title_hits[0].session_id, "conv-legacy-main");

    // Subsequent reconcile MUST be a fast idempotent no-op!
    assert_eq!(db.reconcile_session_projects().unwrap(), 0);
}

#[test]
fn tightened_interrupted_rules_eliminate_false_positives_and_apply_recency_window() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (_, now) = now_iso_and_epoch();
    let day = 86_400i64;

    let mk = |uid: &str, sid: &str, role: &str, content: &str, tool: &str, epoch: i64| NewEvent {
        event_uid: uid.to_string(),
        source: "codex".to_string(),
        session_id: sid.to_string(),
        project: "demo".to_string(),
        project_path: "/Users/alice/Dev/demo".to_string(),
        title: sid.to_string(),
        role: role.to_string(),
        content: content.to_string(),
        raw_tool_summary: tool.to_string(),
        ts: memory_core::text::epoch_to_iso_and_secs(epoch).0,
        ts_epoch: epoch,
        origin_path: "test".to_string(),
        meta_json: "{}".to_string(),
    };

    let long_review = format!(
        "## Review Summary\n{}\n\nAll tests passed and no blockers remain.",
        "This section analyzes 限额, 超时, quota, 耗尽, exceeded, interrupted, and HTTP 429 handling in the client code. ".repeat(10)
    );

    db.insert_events_batch(&[
        // 1. Short assistant prose mentioning ordinary engineering words must stay normal.
        mk("r1", "s-short-prose", "user", "Review retry config", "", now - 3 * 3600),
        mk(
            "r2",
            "s-short-prose",
            "assistant",
            "当前策略忽略限额与超时参数，建议统一配额阈值。",
            "",
            now - 3 * 3600 + 10,
        ),
        // 2. Long assistant review mentioning all legacy broad keywords must stay normal.
        mk("r3", "s-long-prose", "user", "Audit API client", "", now - 3 * 3600 + 20),
        mk("r4", "s-long-prose", "assistant", &long_review, "", now - 3 * 3600 + 30),
        // 3. `/compact` followed by summary must stay normal.
        mk("r5", "s-compact-summary", "user", "Ship release", "", now - 3 * 3600 + 40),
        mk("r6", "s-compact-summary", "assistant", "Pushed to origin/main.", "", now - 3 * 3600 + 50),
        mk("r7", "s-compact-summary", "user", "/compact", "", now - 3 * 3600 + 60),
        mk("r8", "s-compact-summary", "summary", "# Resuming from compaction", "", now - 3 * 3600 + 70),
        // 4. Completion tool (`finish` / `complete_task`) resolves the user turn.
        mk("r9", "s-tool-finish", "user", "Run blinded review", "", now - 3 * 3600 + 80),
        mk("r10", "s-tool-finish", "tool", "[tools: finish]", "finish", now - 3 * 3600 + 90),
        mk("r11", "s-tool-complete-task", "user", "Verify migration", "", now - 3 * 3600 + 100),
        mk("r12", "s-tool-complete-task", "tool", "[tools: complete_task]", "complete_task", now - 3 * 3600 + 110),
        // 5. Synthetic CLI XML user envelopes after an assistant turn must stay normal.
        mk("r13", "s-synth-xml", "user", "Refactor module", "", now - 3 * 3600 + 120),
        mk("r14", "s-synth-xml", "assistant", "Done refactoring.", "", now - 3 * 3600 + 130),
        mk("r15", "s-synth-xml", "user", "<local-command-stdout>Set model to Opus</local-command-stdout>", "", now - 3 * 3600 + 140),
        mk("r16", "s-synth-xml", "user", "<local-command-caveat>local command</local-command-caveat>", "", now - 3 * 3600 + 150),
        mk("r17", "s-synth-xml", "user", "<subagent_notification>{\"id\":\"abc\"}</subagent_notification>", "", now - 3 * 3600 + 160),
        mk("r18", "s-synth-xml", "user", "<recommended_plugins>list</recommended_plugins>", "", now - 3 * 3600 + 170),
        // 6. Single-event user-only stub (no assistant/tool events) stays normal.
        mk("r19", "s-user-only-stub", "user", "[cospan delegation context]", "", now - 3 * 3600 + 180),
        // 7. Explicit user abort marks interrupted...
        mk("r20", "s-explicit-abort", "user", "Run big job", "", now - 2 * day),
        mk("r21", "s-explicit-abort", "assistant", "Working...", "", now - 2 * day + 10),
        mk("r22", "s-explicit-abort", "user", "[Request interrupted by user]", "", now - 2 * day + 20),
        // 8. ...and `<turn_aborted>` followed by a later assistant reply resets to normal.
        mk("r23", "s-abort-recovered", "user", "<turn_aborted>cancelled</turn_aborted>", "", now - 2 * day + 30),
        mk("r24", "s-abort-recovered", "assistant", "Resumed and completed cleanly.", "", now - 2 * day + 40),
        // 9. Recent normal session (1h ago) vs old interrupted session (10d ago) vs recent interrupted (3d ago).
        mk("r25", "s-recent-normal", "user", "Fix typo", "", now - 3600),
        mk("r26", "s-recent-normal", "assistant", "Fixed.", "", now - 3590),
        mk("r27", "s-old-interrupted", "user", "Old aborted run", "", now - 10 * day),
        mk("r28", "s-old-interrupted", "assistant", "HTTP 429 rate limit exceeded", "", now - 10 * day + 10),
        mk("r29", "s-recent-interrupted", "user", "Recent aborted run", "", now - 3 * day),
        mk("r30", "s-recent-interrupted", "assistant", "HTTP 529 overloaded", "", now - 3 * day + 10),
    ])
    .unwrap();

    for normal_sid in [
        "s-short-prose",
        "s-long-prose",
        "s-compact-summary",
        "s-tool-finish",
        "s-tool-complete-task",
        "s-synth-xml",
        "s-user-only-stub",
        "s-abort-recovered",
        "s-recent-normal",
    ] {
        assert_eq!(
            db.get_session_detail(normal_sid, 10)
                .unwrap()
                .unwrap()
                .session
                .handoff_state,
            "normal",
            "expected {normal_sid} to be normal"
        );
    }

    for intr_sid in ["s-explicit-abort", "s-old-interrupted", "s-recent-interrupted"] {
        assert_eq!(
            db.get_session_detail(intr_sid, 10)
                .unwrap()
                .unwrap()
                .session
                .handoff_state,
            "interrupted",
            "expected {intr_sid} to be interrupted"
        );
    }

    // Handoff-first sorting: <=7d interrupted outranks newer normal, while >7d interrupted stays at its natural position.
    let ordered = db
        .list_sessions(&SessionFilter {
            handoff_first: true,
            ..Default::default()
        })
        .unwrap();
    let pos = |sid: &str| {
        ordered
            .iter()
            .position(|s| s.session_id == sid)
            .unwrap_or_else(|| panic!("missing {sid}"))
    };
    assert!(pos("s-explicit-abort") < pos("s-recent-normal"));
    assert!(pos("s-recent-interrupted") < pos("s-recent-normal"));
    assert!(pos("s-recent-normal") < pos("s-old-interrupted"));
}

#[test]
fn reconcile_session_projects_repairs_stale_interrupted_rows_idempotently() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    home.ensure_dirs().unwrap();
    let db = MemoryDb::open(&home.db_path()).unwrap();
    let (_, now) = now_iso_and_epoch();

    db.insert_events_batch(&[
        NewEvent {
            event_uid: "si1".into(),
            source: "codex".into(),
            session_id: "s-stale-false-pos".into(),
            project: "demo".into(),
            project_path: "/Users/alice/Dev/demo".into(),
            title: "Code review".into(),
            role: "user".into(),
            content: "Check rate limiting".into(),
            raw_tool_summary: String::new(),
            ts: memory_core::text::epoch_to_iso_and_secs(now - 7200).0,
            ts_epoch: now - 7200,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "si2".into(),
            source: "codex".into(),
            session_id: "s-stale-false-pos".into(),
            project: "demo".into(),
            project_path: "/Users/alice/Dev/demo".into(),
            title: "Code review".into(),
            role: "assistant".into(),
            content: "当前逻辑忽略限额与超时设置，建议补充回归测试。".into(),
            raw_tool_summary: String::new(),
            ts: memory_core::text::epoch_to_iso_and_secs(now - 7190).0,
            ts_epoch: now - 7190,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "si3".into(),
            source: "claude".into(),
            session_id: "s-real-interrupted".into(),
            project: "demo".into(),
            project_path: "/Users/alice/Dev/demo".into(),
            title: "Aborted run".into(),
            role: "user".into(),
            content: "Run tests".into(),
            raw_tool_summary: String::new(),
            ts: memory_core::text::epoch_to_iso_and_secs(now - 7200).0,
            ts_epoch: now - 7200,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "si4".into(),
            source: "claude".into(),
            session_id: "s-real-interrupted".into(),
            project: "demo".into(),
            project_path: "/Users/alice/Dev/demo".into(),
            title: "Aborted run".into(),
            role: "assistant".into(),
            content: "HTTP 429 rate limit exceeded".into(),
            raw_tool_summary: String::new(),
            ts: memory_core::text::epoch_to_iso_and_secs(now - 7190).0,
            ts_epoch: now - 7190,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();

    // Simulate a legacy DB row that was previously stamped `interrupted`.
    let raw = Connection::open(home.db_path()).unwrap();
    raw.execute(
        "UPDATE sessions SET handoff_state = 'interrupted' WHERE session_id = 's-stale-false-pos'",
        [],
    )
    .unwrap();
    drop(raw);

    assert_eq!(db.reconcile_session_projects().unwrap(), 1);
    assert_eq!(
        db.get_session_detail("s-stale-false-pos", 10)
            .unwrap()
            .unwrap()
            .session
            .handoff_state,
        "normal"
    );
    assert_eq!(
        db.get_session_detail("s-real-interrupted", 10)
            .unwrap()
            .unwrap()
            .session
            .handoff_state,
        "interrupted"
    );
    // Strict idempotency
    assert_eq!(db.reconcile_session_projects().unwrap(), 0);
}

#[test]
fn count_sessions_reports_true_total_beyond_list_page_cap() {
    let db = MemoryDb::open_in_memory().unwrap();
    let events: Vec<NewEvent> = (0..505)
        .map(|i| NewEvent {
            event_uid: format!("cnt-ev-{i}"),
            source: "codex".into(),
            session_id: format!("cnt-s-{i:04}"),
            project: "demo".into(),
            project_path: "/tmp/demo".into(),
            title: format!("Session {i}"),
            role: "user".into(),
            content: format!("hello {i}"),
            raw_tool_summary: String::new(),
            ts: "2026-01-01T00:00:00Z".into(),
            ts_epoch: 1_767_225_600 + i,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        })
        .collect();
    db.insert_events_batch(&events).unwrap();

    let capped = SessionFilter {
        limit: Some(500),
        ..Default::default()
    };
    assert_eq!(db.list_sessions(&capped).unwrap().len(), 500);
    assert_eq!(db.count_sessions(&capped).unwrap(), 505);

    // count_sessions honours the same WHERE filters as list_sessions.
    assert_eq!(
        db.count_sessions(&SessionFilter {
            source: Some("claude".into()),
            ..Default::default()
        })
        .unwrap(),
        0
    );
    assert_eq!(
        db.count_sessions(&SessionFilter {
            project: Some("demo".into()),
            starred_only: true,
            ..Default::default()
        })
        .unwrap(),
        0
    );
    assert_eq!(
        db.count_sessions(&SessionFilter {
            project: Some("demo".into()),
            ..Default::default()
        })
        .unwrap(),
        505
    );
}
