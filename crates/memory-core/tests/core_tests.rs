use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use rusqlite::Connection;
use serde_json::json;
use tempfile::TempDir;

use memory_core::{
    adapters::{generic, AdapterRoots},
    adopt_native_memory, apply_mcp_patch, build_cli_command_spec, build_fts_query,
    build_handoff_draft, build_organize_prompt, describe_schema, detect_agents, discover_by_needle,
    dismiss_native_memory, evaluate_auto_organize_candidates, execute_readonly_sql,
    format_hook_command, format_hook_command_for, format_hook_command_for_agent,
    get_daily_organize_usage, get_native_memory,
    get_organize_watermark, get_project_context, install_skill, invalidate_memory,
    is_quota_or_auth_error, list_handoffs, list_hooks, list_memories, list_native_memories,
    list_organize_runs, migrate_session_native, normalize_caller_agent,
    parse_agent_organize_output, parse_date_bound,
    preview_mcp_patch, preview_organize_scope, propose_memory, redact_secrets, remove_mcp_config,
    remove_skill, resolve_conflict, rollback_organize_run_brief, rollback_organize_run_l0_only,
    run_agent_organize_with_runner,
    run_auto_organize_tick_with_runner, save_handoff, set_hook_enabled, set_hook_enabled_with_bin,
    set_hook_enabled_with_options, slice_chars, snippet_around, sync_all, sync_native_memories,
    sync_project_markdown, tokenize_for_fts, truncate_chars, try_acquire_organize_lock, write_l0,
    AppConfig, AutoOrganizeMode, AutoOrganizeScope, CliAgentInfo,
    CliLaunchKind, CliRunnerOutput, ConflictResolution, ConnectScope, HandoffDraftRequest,
    HomePaths, MemoryDb, MemoryHome, MemoryInput, MigrationRequest, MigrationSupport,
    NativeMemoryRoots, NewCacheEvent, OrganizePreferences, OrganizeRequest, OrganizeStage,
    OrganizeWriteMode, SaveHandoffRequest, SearchQuery, SessionFilter, TargetRoots,
};
#[cfg(unix)]
use memory_core::{execute_uninstall, inspect_uninstall_plan, UninstallOptions};

#[test]
fn text_utf8_cjk_safe() {
    let s = "你好世界🚀测试跨会话记忆检索功能";
    assert_eq!(truncate_chars(s, 5), "你好世界…");
    assert_eq!(truncate_chars(s, 100), s);
    assert_eq!(slice_chars(s, 2, 3), "世界🚀");
    let snip = snippet_around(
        "这是一段很长的前缀文本用于测试中文搜索片段截取不会在多字节字符中间切割导致崩溃，核心关键词是跨会话迁移，后面还有很长的后缀文本。",
        "跨会话迁移",
        24,
    );
    assert!(snip.contains("跨会话迁移"));
}

#[test]
fn redaction_masks_all_secret_patterns() {
    let raw = "\
Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc.def
openai=sk-proj-1234567890abcdef123456
gh=ghp_1234567890abcdefghij123456
aws=AKIAIOSFODNN7EXAMPLE
api_key=\"my_super_secret_key\"
token=abcdef1234567890
password: 'hunter2password'
密码：超级秘密123
-----BEGIN RSA PRIVATE KEY-----
MIIEowIBAAKCAQEAv
-----END RSA PRIVATE KEY-----
";
    let clean = redact_secrets(raw);
    assert!(clean.contains("Bearer ***"), "got: {clean}");
    assert!(clean.contains("sk-***"), "got: {clean}");
    assert!(clean.contains("ghp_***"), "got: {clean}");
    assert!(clean.contains("AKIA***"), "got: {clean}");
    assert!(clean.contains("api_key=\"***\""), "got: {clean}");
    assert!(clean.contains("token=***"), "got: {clean}");
    assert!(clean.contains("password: '***'"), "got: {clean}");
    assert!(clean.contains("密码：***"), "got: {clean}");
    assert!(clean.contains("[REDACTED PEM BLOCK]"), "got: {clean}");
    assert!(!clean.contains("eyJhbGci"));
    assert!(!clean.contains("hunter2password"));
    assert!(!clean.contains("超级秘密123"));
    assert!(!clean.contains("MIIEowIBAAKCAQEAv"));
}

#[test]
fn tokenizer_and_safe_fts_query() {
    let toks = tokenize_for_fts("跨会话记忆 sync_claudeV2");
    assert!(toks.contains("跨会"));
    assert!(toks.contains("会话"));
    assert!(toks.contains("话记"));
    assert!(toks.contains("记忆"));
    assert!(toks.contains("sync_claudev2"));
    assert!(toks.contains("sync"));
    assert!(toks.contains("claude"));

    let q = build_fts_query("AND OR NOT NEAR \"foo*\" (跨会话):bar").unwrap();
    assert!(q.contains("\"and\""));
    assert!(q.contains("\"跨会\""));
    assert!(q.contains("\"会话\""));
    assert!(!q.contains('*'));
    assert!(!q.contains('('));
    assert!(!q.contains(')'));
}

#[test]
fn sql_exec_readonly_guards_and_schema() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("memory.db");
    let db = MemoryDb::open(&db_path).unwrap();
    generic::save_turn(&db, "manual", "s1", "proj", "/tmp/proj", "Title", "user", "hello").unwrap();

    let schema = describe_schema(&db_path).unwrap();
    let names: Vec<&str> = schema.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"events"));
    assert!(names.contains(&"sessions"));
    assert!(names.contains(&"memories"));
    assert!(names.contains(&"handoffs"));
    assert!(names.contains(&"watermarks"));
    assert!(names.contains(&"registered_sources"));
    assert!(names.contains(&"mcp_traces"));

    let res = execute_readonly_sql(
        &db_path,
        "SELECT source, project, '; DROP TABLE events' AS safe_lit FROM events;",
        Some(10),
        Some(Duration::from_secs(5)),
    )
    .unwrap();
    assert_eq!(res.row_count, 1);
    assert!(!res.truncated);
    assert_eq!(res.rows[0][0], "manual");

    for bad in [
        "SELECT 1; SELECT 2",
        "ATTACH DATABASE '/tmp/x.db' AS x",
        "DELETE FROM events",
        "INSERT INTO events VALUES (1)",
        "UPDATE sessions SET title = 'x'",
        "DROP TABLE events",
        "PRAGMA journal_mode = DELETE",
    ] {
        let err = execute_readonly_sql(&db_path, bad, None, None);
        assert!(err.is_err(), "expected rejection for: {bad}");
    }

    // Verify row truncation
    for i in 0..5 {
        generic::save_turn(
            &db,
            "manual",
            "s2",
            "proj",
            "/tmp/proj",
            "Bulk",
            "user",
            &format!("entry {i}"),
        )
        .unwrap();
    }
    let capped = execute_readonly_sql(&db_path, "SELECT id FROM events", Some(2), None).unwrap();
    assert_eq!(capped.row_count, 2);
    assert!(capped.truncated);
}

fn create_synthetic_adapter_fixtures(root: &std::path::Path) -> AdapterRoots {
    let roots = AdapterRoots::under_root(root);

    // 1. Claude Code JSONL
    let claude_dir = roots.claude_projects_dir.join("-tmp-demo-app");
    fs::create_dir_all(&claude_dir).unwrap();
    let claude_file = claude_dir.join("claude-s1.jsonl");
    let claude_lines = [
        json!({"type": "ai-title", "sessionId": "claude-s1", "aiTitle": "重构鉴权中间件"}).to_string(),
        json!({
            "type": "user",
            "uuid": "c-u1",
            "sessionId": "claude-s1",
            "cwd": "/tmp/demo-app",
            "timestamp": "2026-12-20T10:00:00Z",
            "message": {"role": "user", "content": "请帮我检查 Bearer eyJhbGciOiJIUzI1NiJ9.secret.jwt 鉴权逻辑和跨会话记忆"}
        })
        .to_string(),
        json!({
            "type": "assistant",
            "uuid": "c-a1",
            "sessionId": "claude-s1",
            "cwd": "/tmp/demo-app",
            "timestamp": "2026-12-20T10:01:00Z",
            "message": {"role": "assistant", "content": [
                {"type": "text", "text": "已检查完成，建议使用中间件统一验证。"},
                {"type": "tool_use", "name": "edit_file", "input": {}}
            ]}
        })
        .to_string(),
    ];
    fs::write(&claude_file, format!("{}\n", claude_lines.join("\n"))).unwrap();

    // 2. Codex CLI rollout-*.jsonl (includes developer block that MUST be skipped!)
    let codex_dir = roots.codex_sessions_dir.join("2026/12/20");
    fs::create_dir_all(&codex_dir).unwrap();
    let codex_file = codex_dir.join("rollout-2026-12-20T10-00-00-codex-s1.jsonl");
    let codex_lines = [
        json!({
            "timestamp": "2026-12-20T10:00:00Z",
            "type": "session_meta",
            "payload": {"id": "codex-s1", "cwd": "/tmp/demo-app"}
        })
        .to_string(),
        json!({
            "timestamp": "2026-12-20T10:00:01Z",
            "type": "response_item",
            "payload": {
                "type": "message",
                "id": "x-dev",
                "role": "developer",
                "content": [{"type": "input_text", "text": "MASSIVE_DEVELOPER_PROMPT_SHOULD_BE_SKIPPED"}]
            }
        })
        .to_string(),
        json!({
            "timestamp": "2026-12-20T10:00:02Z",
            "type": "response_item",
            "payload": {
                "type": "additional_tools",
                "id": "x-tools",
                "role": "developer",
                "tools": []
            }
        })
        .to_string(),
        json!({
            "timestamp": "2026-12-20T10:00:03Z",
            "type": "response_item",
            "payload": {
                "type": "message",
                "id": "x-env",
                "role": "user",
                "content": [{"type": "input_text", "text": "<environment_context>\nENV_CONTEXT_SHOULD_BE_SKIPPED\n</environment_context>"}]
            }
        })
        .to_string(),
        json!({
            "timestamp": "2026-12-20T10:00:04Z",
            "type": "response_item",
            "payload": {
                "type": "message",
                "id": "x-agents",
                "role": "user",
                "content": [{"type": "input_text", "text": "# AGENTS.md instructions for /tmp/demo-app\nAGENTS_MD_SHOULD_BE_SKIPPED"}]
            }
        })
        .to_string(),
        json!({
            "timestamp": "2026-12-20T10:02:00Z",
            "type": "response_item",
            "payload": {
                "type": "message",
                "id": "x-u1",
                "role": "user",
                "content": [{"type": "input_text", "text": "修复 Cargo workspace 编译告警"}]
            }
        })
        .to_string(),
        json!({
            "timestamp": "2026-12-20T10:03:00Z",
            "type": "response_item",
            "payload": {
                "type": "message",
                "id": "x-a1",
                "role": "assistant",
                "content": [{"type": "output_text", "text": "告警已全部消除。"}]
            }
        })
        .to_string(),
    ];
    fs::write(&codex_file, format!("{}\n", codex_lines.join("\n"))).unwrap();

    // 3. DSH concatenated zstd frames + truncated trailing frame
    let dsh_dir = roots.dsh_sessions_dir.join("--tmp-demo-app--/session-dsh-s1");
    fs::create_dir_all(&dsh_dir).unwrap();
    let dsh_file = dsh_dir.join("session.v4.jsonl.zstd");
    let mut dsh_bytes = Vec::new();
    for line in [
        json!({"type": "session", "version": 4, "id": "dsh-s1", "cwd": "/tmp/demo-app", "createdAt": 1766224800000i64}),
        json!({"type": "session/title", "seq": 1, "time": 1766224801000i64, "data": {"title": "DSH Zstd 会话"}}),
        json!({"type": "user/message", "seq": 2, "time": 1766224802000i64, "data": {"id": "d-u1", "role": "user", "content": [{"type": "text", "text": "测试分帧压缩增量读取"}]}}),
        json!({"type": "assistant/message", "seq": 3, "time": 1766224803000i64, "data": {"turn": 1, "step": 1, "message": {"id": "d-a1", "role": "assistant", "content": [{"type": "text", "text": "已成功解压多个 zstd 帧。"}]}}}),
    ] {
        let frame = zstd::stream::encode_all(format!("{line}\n").as_bytes(), 1).unwrap();
        dsh_bytes.extend_from_slice(&frame);
    }
    // Append a truncated trailing frame (magic + garbage)
    dsh_bytes.extend_from_slice(&[0x28, 0xb5, 0x2f, 0xfd, 0x00, 0xaa, 0xbb]);
    fs::write(&dsh_file, dsh_bytes).unwrap();

    // 4. OpenCode v2 SQLite DB
    fs::create_dir_all(roots.opencode_db_path.parent().unwrap()).unwrap();
    let oc = Connection::open(&roots.opencode_db_path).unwrap();
    oc.execute_batch(
        "CREATE TABLE project (id TEXT PRIMARY KEY, worktree TEXT, time_created INTEGER, time_updated INTEGER);
         CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT, slug TEXT, directory TEXT, title TEXT, version TEXT, time_created INTEGER, time_updated INTEGER);
         CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, type TEXT, seq INTEGER, time_created INTEGER, time_updated INTEGER, data TEXT);",
    )
    .unwrap();
    oc.execute(
        "INSERT INTO session_v2 VALUES ('oc-s1', 'p1', 'demo', '/tmp/demo-app', 'OpenCode V2 会话', '2.0', 1766224900000, 1766224910000)",
        [],
    )
    .unwrap();
    for (id, mtype, seq, data) in [
        ("m1", "user", 1, json!({"text": "优化 SQLite FTS5 查询速度", "time": {"created": 1766224900000i64}})),
        ("m2", "idle", 2, json!({"note": "SHOULD_SKIP_IDLE"})),
        ("m3", "agent-switched", 3, json!({"note": "SHOULD_SKIP_SWITCH"})),
        ("m4", "system", 4, json!({"note": "SHOULD_SKIP_SYSTEM"})),
        ("m5", "assistant", 5, json!({"content": [{"type": "text", "text": "建议添加复合索引并使用 WAL 模式。"}]})),
        ("m6", "compaction", 6, json!({"summary": "已完成 FTS5 索引优化讨论"})),
    ] {
        oc.execute(
            "INSERT INTO session_message VALUES (?1, 'oc-s1', ?2, ?3, 1766224905000, 1766224905000, ?4)",
            rusqlite::params![id, mtype, seq, data.to_string()],
        )
        .unwrap();
    }
    drop(oc);

    // 5. Antigravity/Orca transcript.jsonl
    let agy_dir = roots
        .antigravity_sessions_dir
        .join("ws-demo/brain/agy-conv-1/.system_generated/logs");
    fs::create_dir_all(&agy_dir).unwrap();
    let agy_file = agy_dir.join("transcript.jsonl");
    let agy_lines = [
        json!({"step_index": 1, "type": "SYSTEM_MESSAGE", "created_at": "2026-12-20T10:10:00Z", "content": "NOISY_SYSTEM_SKIP"}).to_string(),
        json!({"step_index": 2, "type": "GENERIC", "created_at": "2026-12-20T10:10:01Z", "content": "NOISY_GENERIC_SKIP"}).to_string(),
        json!({"step_index": 3, "type": "USER_INPUT", "created_at": "2026-12-20T10:10:02Z", "content": "meta\n<USER_REQUEST>\n实现北欧雾蓝桌面端\n</USER_REQUEST>\ntrailer"}).to_string(),
        json!({"step_index": 4, "type": "PLANNER_RESPONSE", "created_at": "2026-12-20T10:10:05Z", "content": "已完成视图布局规划。", "tool_calls": [{"name": "write_file"}]}).to_string(),
        json!({"step_index": 5, "type": "CHECKPOINT", "created_at": "2026-12-20T10:10:10Z", "content": "阶段一核心引擎完成"}).to_string(),
    ];
    fs::write(&agy_file, format!("{}\n", agy_lines.join("\n"))).unwrap();

    // 6. ZCode JSONL
    fs::create_dir_all(&roots.zcode_sessions_dir).unwrap();
    let zc_file = roots.zcode_sessions_dir.join("zc-s1.jsonl");
    let zc_lines = [
        json!({"session_id": "zc-s1", "cwd": "/tmp/demo-app", "title": "ZCode 会话", "role": "user", "content": "配置项目级 MCP", "timestamp": "2026-12-20T10:12:00Z"}).to_string(),
        json!({"session_id": "zc-s1", "cwd": "/tmp/demo-app", "role": "assistant", "content": "已生成 diff 预览。", "timestamp": "2026-12-20T10:12:10Z"}).to_string(),
    ];
    fs::write(&zc_file, format!("{}\n", zc_lines.join("\n"))).unwrap();

    roots
}

#[test]
fn all_six_adapters_sync_idempotency_and_cjk_search() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    let db = MemoryDb::open_home(&home).unwrap();
    let roots = create_synthetic_adapter_fixtures(&tmp.path().join("fixtures"));
    let cfg = AppConfig::default();

    let report1 = sync_all(&db, &roots, &cfg).unwrap();
    assert!(!report1.paused);
    assert!(report1.total_inserted >= 13, "report1={report1:?}");

    // Ensure noisy blocks were skipped across Codex, OpenCode v2, and Antigravity
    let all_text = execute_readonly_sql(
        db.path().unwrap(),
        "SELECT GROUP_CONCAT(content, ' | ') FROM events",
        Some(10),
        None,
    )
    .unwrap();
    let blob = &all_text.rows[0][0];
    assert!(!blob.contains("MASSIVE_DEVELOPER_PROMPT_SHOULD_BE_SKIPPED"));
    assert!(!blob.contains("ENV_CONTEXT_SHOULD_BE_SKIPPED"));
    assert!(!blob.contains("AGENTS_MD_SHOULD_BE_SKIPPED"));
    assert!(!blob.contains("SHOULD_SKIP_IDLE"));
    assert!(!blob.contains("SHOULD_SKIP_SWITCH"));
    assert!(!blob.contains("SHOULD_SKIP_SYSTEM"));
    assert!(!blob.contains("NOISY_SYSTEM_SKIP"));
    assert!(!blob.contains("NOISY_GENERIC_SKIP"));
    assert!(!blob.contains("<USER_REQUEST>"));
    assert!(blob.contains("实现北欧雾蓝桌面端"));
    assert!(blob.contains("已完成 FTS5 索引优化讨论"));

    // Verify CJK FTS5 search hits expected sources
    let hits = db
        .search_events(&SearchQuery {
            text: "跨会话记忆".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source, "claude");

    let hits_zstd = db
        .search_events(&SearchQuery {
            text: "分帧压缩".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits_zstd.len(), 1);
    assert_eq!(hits_zstd[0].source, "dsh");

    // 2nd sync MUST be idempotent (0 new events)
    let report2 = sync_all(&db, &roots, &cfg).unwrap();
    assert_eq!(report2.total_inserted, 0, "expected 0 duplicates on 2nd sync: {report2:?}");

    // Privacy pause skips sync
    let mut paused_cfg = AppConfig::default();
    paused_cfg.privacy_paused = true;
    let report_paused = sync_all(&db, &roots, &paused_cfg).unwrap();
    assert!(report_paused.paused);
    assert_eq!(report_paused.total_inserted, 0);

    // Privacy filter hides private sessions from default search/list
    db.set_session_private("claude-s1", true).unwrap();
    let hidden = db
        .search_events(&SearchQuery {
            text: "跨会话记忆".into(),
            include_private: false,
            ..Default::default()
        })
        .unwrap();
    assert!(hidden.is_empty());
    let shown = db
        .search_events(&SearchQuery {
            text: "跨会话记忆".into(),
            include_private: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(shown.len(), 1);
}

#[test]
fn opencode_v1_legacy_and_missing_zcode() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    fs::create_dir_all(roots.opencode_db_path.parent().unwrap()).unwrap();
    let oc = Connection::open(&roots.opencode_db_path).unwrap();
    oc.execute_batch(
        "CREATE TABLE session (id TEXT PRIMARY KEY, directory TEXT, title TEXT);
         CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
         CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, data TEXT);",
    )
    .unwrap();
    oc.execute("INSERT INTO session VALUES ('v1-s1', '/tmp/legacy', 'Legacy V1')", [])
        .unwrap();
    oc.execute(
        "INSERT INTO message VALUES ('m1', 'v1-s1', 1766224900000, '{\"role\":\"user\"}')",
        [],
    )
    .unwrap();
    oc.execute(
        "INSERT INTO part VALUES ('p1', 'm1', '{\"type\":\"text\",\"text\":\"旧版 OpenCode 记录\"}')",
        [],
    )
    .unwrap();
    drop(oc);

    // zcode dir intentionally absent
    let report = sync_all(&db, &roots, &AppConfig::default()).unwrap();
    assert_eq!(report.total_inserted, 1);
    let sessions = db.list_sessions(&SessionFilter::default()).unwrap();
    assert_eq!(sessions[0].source, "opencode");
}

#[test]
fn native_migration_redaction_reuse_and_handoff() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    let db = MemoryDb::open_home(&home).unwrap();
    let src_roots = create_synthetic_adapter_fixtures(&tmp.path().join("src"));
    sync_all(&db, &src_roots, &AppConfig::default()).unwrap();

    let targets = TargetRoots::under_root(tmp.path().join("targets"));

    // Migrate Claude session -> Codex
    let m_codex = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "claude-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(m_codex.support, MigrationSupport::Native);
    assert!(m_codex.resume_command.starts_with("codex resume "));
    // Secrets are now redacted at ingest before SQLite/FTS storage, so transfer sees 0 remaining raw secrets.
    let stored_claude = db.get_session_detail("claude-s1", 20).unwrap().unwrap();
    assert!(stored_claude
        .events
        .iter()
        .all(|ev| !ev.content.contains("eyJhbGciOiJIUzI1NiJ9")));
    assert!(stored_claude
        .events
        .iter()
        .any(|ev| ev.content.contains("Bearer ***")));
    let codex_written = fs::read_to_string(&m_codex.target_path).unwrap();
    assert!(codex_written.contains("Bearer ***"));
    assert!(!codex_written.contains("eyJhbGciOiJIUzI1NiJ9"));

    // Reuse idempotently when force_new=false
    let m_codex_reuse = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "claude-s1".into(),
            target_agent: "codex".into(),
            selected_event_ids: None,
            force_new: false,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(m_codex_reuse.reused);
    assert_eq!(m_codex_reuse.target_path, m_codex.target_path);

    // Migrate Codex session -> Claude
    let m_claude = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "codex-s1".into(),
            target_agent: "claude".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(m_claude.support, MigrationSupport::Native);
    assert!(m_claude.resume_command.starts_with("claude --resume "));
    assert!(PathBuf::from(&m_claude.target_path).exists());

    // Migrate -> DSH (.jsonl.zstd) and re-parse with DSH adapter
    let m_dsh = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "codex-s1".into(),
            target_agent: "dsh".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(m_dsh.target_path.ends_with(".jsonl.zstd"));
    let verify_db = MemoryDb::open_in_memory().unwrap();
    let dsh_verify = memory_core::adapters::dsh::sync_dsh(&verify_db, &targets.dsh_root.join("sessions")).unwrap();
    assert!(dsh_verify.events_inserted >= 2);

    // Migrate -> OpenCode (creates backup if DB existed)
    let m_oc1 = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "codex-s1".into(),
            target_agent: "opencode".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(m_oc1.support, MigrationSupport::Native);
    let m_oc2 = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "claude-s1".into(),
            target_agent: "opencode".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert!(m_oc2.backup_path.is_some());
    let verify_oc_db = MemoryDb::open_in_memory().unwrap();
    let oc_verify =
        memory_core::adapters::opencode::sync_opencode(&verify_oc_db, &targets.opencode_db_path)
            .unwrap();
    assert!(oc_verify.events_inserted >= 4);

    // Antigravity marked experimental
    let m_agy = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "codex-s1".into(),
            target_agent: "antigravity".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(m_agy.support, MigrationSupport::Experimental);

    // Missing ZCode marked unavailable
    let m_zc = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "codex-s1".into(),
            target_agent: "zcode".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(m_zc.support, MigrationSupport::Unavailable);

    // Selective Handoff Draft + Save + Repo export
    let repo_dir = tmp.path().join("repo");
    fs::create_dir_all(&repo_dir).unwrap();
    let draft = build_handoff_draft(
        &db,
        &HandoffDraftRequest {
            project: "demo-app".into(),
            title: Some("交接鉴权重构".into()),
            target_agent: "codex".into(),
            session_ids: vec!["claude-s1".into()],
            event_ids: vec![],
            memory_ids: vec![],
            next_steps: Some("继续补全单元测试".into()),
            include_open_questions: true,
        },
    )
    .unwrap();
    // Already redacted on ingest, so handoff builder sees no raw secrets left to mask.
    assert_eq!(draft.redacted_count, 0);
    assert!(draft.content_md.contains("Bearer ***"));
    assert!(!draft.content_md.contains("eyJhbGciOiJIUzI1NiJ9"));
    let saved = save_handoff(
        &db,
        &home,
        &SaveHandoffRequest {
            draft,
            set_active_next: true,
            write_repo_file: Some(repo_dir.to_string_lossy().into_owned()),
        },
    )
    .unwrap();
    assert!(saved.is_active_next);
    assert!(repo_dir.join(".ai-memory/HANDOFF.md").exists());
    assert!(!list_handoffs(&db, Some("demo-app")).unwrap().is_empty());
}

#[test]
fn memory_curation_conflicts_and_markdown_sync() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let repo = tmp.path().join("repo");
    let backups = tmp.path().join("backups");
    fs::create_dir_all(&repo).unwrap();

    write_l0(&db, "demo", "使用 Rust workspace 构建跨会话记忆工具", Some("claude")).unwrap();
    let c1 = propose_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "demo".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "SQLite 索引策略".into(),
            summary: "".into(),
            body: "使用 WAL 模式和 FTS5 unicode61 分词。".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    assert_eq!(c1.status, "active");

    // Overlapping title with different body triggers conflict status
    let c2 = propose_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "demo".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "SQLite 索引策略调整".into(),
            summary: "".into(),
            body: "改用只读连接执行 SQL 控制台。".into(),
            status: Some("pending".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("codex".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    assert_eq!(c2.status, "conflict");
    assert_eq!(c2.conflict_with_id.as_deref(), Some(c1.id.as_str()));

    let merged = resolve_conflict(&db, &c2.id, ConflictResolution::Merge, None).unwrap();
    assert_eq!(merged.status, "active");
    assert!(merged.body.contains("WAL 模式"));
    assert!(merged.body.contains("只读连接"));

    let ctx = get_project_context(&db, "demo", 4000).unwrap();
    assert!(ctx.l0_summary.is_some());
    assert_eq!(ctx.l1_cards.len(), 1);
    assert_eq!(ctx.conflict_count, 0);

    let report = sync_project_markdown(&db, "demo", &repo, &backups).unwrap();
    assert_eq!(report.card_count, 1);
    assert!(repo.join(".ai-memory/L0.md").exists());
    assert!(repo.join(".ai-memory/L1-index.md").exists());
    assert!(repo.join(".ai-memory/cards").exists());

    // 2nd markdown sync creates backups
    let report2 = sync_project_markdown(&db, "demo", &repo, &backups).unwrap();
    assert!(!report2.backups_created.is_empty());

    let stale = invalidate_memory(&db, &merged.id).unwrap();
    assert_eq!(stale.status, "stale");
    assert!(stale.invalidated_at.is_some());
    assert!(list_memories(&db, Some("project"), Some("demo"), Some("l1"), Some("active"))
        .unwrap()
        .is_empty());
}

#[test]
fn connect_diff_backup_apply_skill_and_hooks() {
    let tmp = TempDir::new().unwrap();
    let paths = HomePaths::from_root(tmp.path().join("fake-home"));
    let backups = tmp.path().join("backups");

    // Seed existing Claude MCP config and hooks (must NOT be clobbered)
    let claude_json = paths.mcp_config_path("claude").unwrap();
    fs::create_dir_all(claude_json.parent().unwrap()).unwrap();
    fs::write(
        &claude_json,
        json!({"theme": "dark", "mcpServers": {"other": {"command": "foo"}}}).to_string(),
    )
    .unwrap();

    let claude_settings = paths.hook_config_path("claude").unwrap();
    fs::create_dir_all(claude_settings.parent().unwrap()).unwrap();
    fs::write(
        &claude_settings,
        json!({"hooks": {"SessionStart": [{"matcher": "", "hooks": [{"type": "command", "command": "echo existing"}]}]}}).to_string(),
    )
    .unwrap();

    let preview = preview_mcp_patch(
        &paths,
        "claude",
        ConnectScope::ProjectScoped,
        Some("/tmp/my-repo"),
        "/usr/local/bin/mrecall",
    )
    .unwrap();
    assert!(preview.unified_diff.contains("memory-recall"));
    assert!(preview.unified_diff.contains("--project"));
    assert!(preview.proposed_content.contains("\"other\""));

    let applied = apply_mcp_patch(&backups, &preview).unwrap();
    assert!(applied.backup_path.is_some());
    let after = fs::read_to_string(&claude_json).unwrap();
    assert!(after.contains("memory-recall"));
    assert!(after.contains("other"));

    // Codex TOML patch preserves existing config
    let codex_cfg = paths.mcp_config_path("codex").unwrap();
    fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    fs::write(&codex_cfg, "model = \"o3\"\n[mcp_servers.existing]\ncommand = \"bar\"\n").unwrap();
    let codex_prev = preview_mcp_patch(
        &paths,
        "codex",
        ConnectScope::FullArchive,
        None,
        "/usr/local/bin/mrecall",
    )
    .unwrap();
    assert!(codex_prev.proposed_content.contains("model = \"o3\""));
    assert!(codex_prev.proposed_content.contains("[mcp_servers.existing]"));
    assert!(codex_prev.proposed_content.contains("[mcp_servers.memory-recall]"));
    apply_mcp_patch(&backups, &codex_prev).unwrap();

    // Hook install preserves existing hook; disabling removes only memory-recall hook
    let h_on = set_hook_enabled(&paths, &backups, "claude", true).unwrap();
    assert!(h_on.enabled);
    let raw_on = fs::read_to_string(&claude_settings).unwrap();
    assert!(raw_on.contains("echo existing"));
    assert!(raw_on.contains("mrecall hook session-start"));

    let h_off = set_hook_enabled(&paths, &backups, "claude", false).unwrap();
    assert!(!h_off.enabled);
    let raw_off = fs::read_to_string(&claude_settings).unwrap();
    assert!(raw_off.contains("echo existing"));
    assert!(!raw_off.contains("memory-recall"));

    // Skill install
    let skill_src = tmp.path().join("SKILL.md");
    fs::write(&skill_src, "# memory-recall skill\n").unwrap();
    let installed_skill = install_skill(&paths, &skill_src, "claude", &backups).unwrap();
    assert!(installed_skill.exists());

    let agents = detect_agents(&paths);
    let claude = agents.iter().find(|a| a.agent == "claude").unwrap();
    assert!(claude.detected);
    assert!(claude.mcp_configured);
    assert_eq!(claude.configured_scope.as_deref(), Some("project_scoped"));
    assert!(claude.skill_installed);
    let hooks = list_hooks(&paths);
    assert_eq!(hooks.len(), 6);
    assert!(hooks.iter().any(|h| h.agent == "antigravity"));
    assert!(hooks.iter().any(|h| h.agent == "dsh"));
}

#[test]
fn search_snippet_falls_back_to_tool_summary_and_skips_caveat_title() {
    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "u-caveat".into(),
            source: "claude".into(),
            session_id: "s-caveat".into(),
            project: "demo".into(),
            project_path: "/tmp/demo".into(),
            title: String::new(),
            role: "user".into(),
            content: "<local-command-caveat>Caveat: local command noise</local-command-caveat>".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:00:00Z".into(),
            ts_epoch: 1766224800,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "u-real".into(),
            source: "claude".into(),
            session_id: "s-caveat".into(),
            project: "demo".into(),
            project_path: "/tmp/demo".into(),
            title: String::new(),
            role: "user".into(),
            content: "梳理跨会话记忆架构方案".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:00:05Z".into(),
            ts_epoch: 1766224805,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "u-tool-hit".into(),
            source: "claude".into(),
            session_id: "s-caveat".into(),
            project: "demo".into(),
            project_path: "/tmp/demo".into(),
            title: String::new(),
            role: "assistant".into(),
            content: String::new(),
            raw_tool_summary: "result:115:- [ADR 0005：可追溯、可修正的学习记忆]".into(),
            ts: "2026-12-20T10:00:10Z".into(),
            ts_epoch: 1766224810,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();

    let detail = db.get_session_detail("s-caveat", 20).unwrap().unwrap();
    assert_eq!(detail.session.title, "梳理跨会话记忆架构方案");

    let hits = db
        .search_events(&SearchQuery {
            text: "可追溯".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("ADR 0005：可追溯"));
}

#[test]
fn hook_command_quotes_paths_with_spaces_and_preserves_existing_hooks() {
    assert_eq!(format_hook_command(""), "mrecall hook session-start");
    assert_eq!(format_hook_command("mrecall"), "mrecall hook session-start");
    assert_eq!(
        format_hook_command("/usr/local/bin/mrecall"),
        "/usr/local/bin/mrecall hook session-start"
    );
    let mac_bin = "/Applications/Memory Recall.app/Contents/MacOS/mrecall";
    assert_eq!(
        format_hook_command(mac_bin),
        "\"/Applications/Memory Recall.app/Contents/MacOS/mrecall\" hook session-start"
    );
    let win_bin = r"C:\Program Files\Memory Recall\mrecall.exe";
    assert_eq!(
        format_hook_command(win_bin),
        "\"C:\\Program Files\\Memory Recall\\mrecall.exe\" hook session-start"
    );
    // Windows paths without spaces still need quoting: Claude Code runs hook command strings
    // through a POSIX shell on Windows, where an unquoted `\` is an escape character.
    let win_plain_bin = r"C:\Users\lzk\.memory-recall\bin\mrecall.exe";
    assert_eq!(
        format_hook_command(win_plain_bin),
        "\"C:\\Users\\lzk\\.memory-recall\\bin\\mrecall.exe\" hook session-start"
    );
    assert_eq!(
        format_hook_command(&format!("\"{mac_bin}\"")),
        "\"/Applications/Memory Recall.app/Contents/MacOS/mrecall\" hook session-start"
    );

    let tmp = TempDir::new().unwrap();
    let paths = HomePaths::from_root(tmp.path().join("home"));
    let backups = tmp.path().join("backups");
    let settings_path = paths.hook_config_path("claude").unwrap();
    fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    fs::write(
        &settings_path,
        json!({"hooks": {"SessionStart": [{"matcher": "", "hooks": [{"type": "command", "command": "echo keep"}]}]}}).to_string(),
    )
    .unwrap();

    set_hook_enabled_with_bin(&paths, &backups, "claude", true, mac_bin).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    let arr = doc["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["hooks"][0]["command"], "echo keep");
    assert_eq!(
        arr[1]["hooks"][0]["command"],
        "\"/Applications/Memory Recall.app/Contents/MacOS/mrecall\" hook session-start --agent claude"
    );

    set_hook_enabled_with_bin(&paths, &backups, "claude", true, win_bin).unwrap();
    let doc2: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    let arr2 = doc2["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(arr2.len(), 2);
    assert_eq!(
        arr2[1]["hooks"][0]["command"],
        "\"C:\\Program Files\\Memory Recall\\mrecall.exe\" hook session-start --agent claude"
    );

    set_hook_enabled(&paths, &backups, "claude", false).unwrap();
    let doc3: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    let arr3 = doc3["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(arr3.len(), 1);
    assert_eq!(arr3[0]["hooks"][0]["command"], "echo keep");
}

#[test]
fn zcode_sqlite_syncs_text_and_tool_parts_idempotently() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mhome"));
    let roots = AdapterRoots::under_root(tmp.path().join("roots"));
    fs::create_dir_all(roots.zcode_db_path.parent().unwrap()).unwrap();

    let zconn = rusqlite::Connection::open(&roots.zcode_db_path).unwrap();
    zconn
        .execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, project_id TEXT, slug TEXT, directory TEXT, path TEXT, title TEXT, version TEXT, time_created INTEGER, time_updated INTEGER, time_deleted INTEGER);
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT, sequence INTEGER);
             CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT, sequence INTEGER);",
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO session VALUES ('s1','p1','slug','/tmp/zproj','','ZCode 测试','1',1794302297000,1794302298000,NULL)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO session VALUES ('s-del','p1','del','/tmp/zproj','','Deleted','1',1794302297000,1794302298000,1794302299000)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO message VALUES ('m1','s1',1794302297000,1794302297000,'{\"role\":\"user\"}',1)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO message VALUES ('m2','s1',1794302298000,1794302298000,'{\"role\":\"assistant\"}',2)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO message VALUES ('m3','s-del',1794302297000,1794302297000,'{\"role\":\"user\"}',1)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO part VALUES ('p1','m1','s1',1794302297000,1794302297000,'{\"type\":\"text\",\"text\":\"给个备份语法\"}',1)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO part VALUES ('p2','m2','s1',1794302298000,1794302298000,'{\"type\":\"reasoning\",\"text\":\"hidden\"}',1)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO part VALUES ('p3','m2','s1',1794302298100,1794302298100,'{\"type\":\"tool\",\"tool\":\"bash\",\"state\":{\"title\":\"run backup\"}}',2)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO part VALUES ('p3b','m2','s1',1794302298150,1794302298150,'{\"type\":\"tool\",\"tool\":\"Read\",\"state\":{\"title\":\"Read\"}}',2)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO part VALUES ('p4','m2','s1',1794302298200,1794302298200,'{\"type\":\"text\",\"text\":\"决定使用快照表备份 Iceberg 数据。\"}',3)",
            [],
        )
        .unwrap();
    zconn
        .execute(
            "INSERT INTO part VALUES ('p5','m3','s-del',1794302297000,1794302297000,'{\"type\":\"text\",\"text\":\"should skip\"}',1)",
            [],
        )
        .unwrap();
    drop(zconn);

    let db = MemoryDb::open_home(&home).unwrap();
    let cfg = AppConfig::default();
    let r1 = sync_all(&db, &roots, &cfg).unwrap();
    let z1 = r1.adapters.iter().find(|a| a.source == "zcode").unwrap();
    assert_eq!(z1.events_inserted, 4);
    let detail = db.get_session_detail("s1", 20).unwrap().unwrap();
    assert!(detail.events.iter().any(|e| e.role == "tool" && e.content == "[tool: bash: run backup]"));
    assert!(detail.events.iter().any(|e| e.role == "tool" && e.content == "[tool: Read]"));
    assert!(detail.events.iter().all(|e| !e.content.contains("hidden")));

    let r2 = sync_all(&db, &roots, &cfg).unwrap();
    let z2 = r2.adapters.iter().find(|a| a.source == "zcode").unwrap();
    assert_eq!(z2.events_inserted, 0);
}

#[test]
fn claude_tool_only_message_is_classified_as_tool_not_blank_assistant() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mhome"));
    let roots = AdapterRoots::under_root(tmp.path().join("roots"));
    let proj_dir = roots.claude_projects_dir.join("-tmp-demo");
    fs::create_dir_all(&proj_dir).unwrap();
    let jsonl = [
        json!({"type":"user","sessionId":"cs1","cwd":"/tmp/demo","uuid":"u1","timestamp":"2026-12-25T10:00:00Z","message":{"role":"user","content":"查一下配置"}}).to_string(),
        json!({"type":"assistant","sessionId":"cs1","cwd":"/tmp/demo","uuid":"a1","timestamp":"2026-12-25T10:00:01Z","message":{"role":"assistant","content":[{"type":"tool_use","name":"Read"}]}}).to_string(),
    ].join("\n");
    fs::write(proj_dir.join("cs1.jsonl"), jsonl).unwrap();

    let db = MemoryDb::open_home(&home).unwrap();
    let _ = sync_all(&db, &roots, &AppConfig::default()).unwrap();
    let detail = db.get_session_detail("cs1", 10).unwrap().unwrap();
    assert_eq!(detail.events.len(), 2);
    assert_eq!(detail.events[1].role, "tool");
    assert!(!detail.events[1].content.trim().is_empty());
}

#[test]
fn distill_project_memories_creates_l0_and_l1_idempotently() {
    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "d-u1".into(),
            source: "codex".into(),
            session_id: "ds1".into(),
            project: "alpha".into(),
            project_path: "/tmp/alpha".into(),
            title: "缓存策略".into(),
            role: "user".into(),
            content: "我们需要决定本地缓存配置和端口约定".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:00Z".into(),
            ts_epoch: 1766656800,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "d-a1".into(),
            source: "codex".into(),
            session_id: "ds1".into(),
            project: "alpha".into(),
            project_path: "/tmp/alpha".into(),
            title: "缓存策略".into(),
            role: "assistant".into(),
            content: "决定采用 SQLite WAL 方案，注意不要在只读连接里执行写操作，默认端口配置为 8080。\n- 避免多进程锁冲突\n- 根因已确认".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:10Z".into(),
            ts_epoch: 1766656810,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();

    let r1 = memory_core::distill_project_memories(&db, "alpha", false).unwrap();
    assert!(r1.brief_created);
    assert!(r1.candidates_created >= 1);
    let l0 = memory_core::read_l0(&db, "alpha").unwrap().unwrap();
    assert!(l0.body.starts_with("- "));
    assert!(!l0.body.contains("已归档会话："));
    assert!(!l0.body.contains("目录："));

    let r2 = memory_core::distill_project_memories(&db, "alpha", false).unwrap();
    assert!(!r2.brief_created);
    assert_eq!(r2.candidates_created, 0);
}

#[test]
fn distill_filters_raw_json_and_subagent_boilerplate() {
    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "dn-1".into(),
            source: "zcode".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "assistant".into(),
            content: "{\"error\":\"\",\"decision\":\"must avoid config default port crash\"}".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:00Z".into(),
            ts_epoch: 1766656800,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-2".into(),
            source: "zcode".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "assistant".into(),
            content: "[{\"kind\":\"decision\",\"rule\":\"must configure default port\"}]".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:01Z".into(),
            ts_epoch: 1766656801,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-3".into(),
            source: "zcode".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "user".into(),
            content: "Available agent types for the Agent tool: must use default config and avoid regression.".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:02Z".into(),
            ts_epoch: 1766656802,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-4".into(),
            source: "zcode".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "user".into(),
            content: "Tool result: root cause confirmed, must avoid default port crash in config.".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:03Z".into(),
            ts_epoch: 1766656803,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-5".into(),
            source: "zcode".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "user".into(),
            content: "<task-notification>Worker done: decision to avoid crash and configure default port.</task-notification>".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:04Z".into(),
            ts_epoch: 1766656804,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-skill-1".into(),
            source: "claude".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "user".into(),
            content: "Base directory for this skill: /Users/me/.claude/skills/foo\n## 项目识别\n本 skill 是用于默认配置和避免回归冲突的约定。".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:05Z".into(),
            ts_epoch: 1766656805,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-clarify-1".into(),
            source: "codex".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "assistant".into(),
            content: "我先复述一下你的需求，我目前做的假设是默认配置端口 8080，你想知道架构选型吗？请确认无误后再继续。".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:06Z".into(),
            ts_epoch: 1766656806,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-git-1".into(),
            source: "codex".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "assistant".into(),
            content: "本地工作区原本处于干净状态，已执行 git checkout main 和 git pull 同步 master 分支，默认配置完成 clean compile 避免报错。".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:07Z".into(),
            ts_epoch: 1766656807,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "dn-6".into(),
            source: "zcode".into(),
            session_id: "dns1".into(),
            project: "beta".into(),
            project_path: "/tmp/beta".into(),
            title: "Noise filtering".into(),
            role: "assistant".into(),
            content: "决定统一使用 SQLite WAL 模式，避免只读连接执行写操作导致锁冲突，默认端口配置为 8080。".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-25T10:00:08Z".into(),
            ts_epoch: 1766656808,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();

    let report = memory_core::distill_project_memories(&db, "beta", false).unwrap();
    assert!(report.brief_created);
    assert_eq!(report.candidates_created, 1);
    let l0 = memory_core::read_l0(&db, "beta").unwrap().unwrap();
    assert!(!l0.body.contains("已归档会话："));
    assert!(!l0.body.contains("目录："));
    assert!(l0.body.contains("SQLite WAL"));
    let l1 = memory_core::list_memories(&db, Some("project"), Some("beta"), Some("l1"), None).unwrap();
    assert_eq!(l1.len(), 1);
    assert!(l1[0].title.contains("SQLite WAL"));

    // Noise-only project must leave L0 empty rather than fabricating metadata filler.
    db.insert_events_batch(&[memory_core::NewEvent {
        event_uid: "dn-empty-1".into(),
        source: "claude".into(),
        session_id: "dnse1".into(),
        project: "noise-only".into(),
        project_path: "/tmp/noise-only".into(),
        title: "Just a clarification".into(),
        role: "assistant".into(),
        content: "我先复述一下，请确认是否继续同步 master 分支并执行 git pull 保持 clean compile。".into(),
        raw_tool_summary: String::new(),
        ts: "2026-12-25T10:00:09Z".into(),
        ts_epoch: 1766656809,
        origin_path: "test".into(),
        meta_json: "{}".into(),
    }])
    .unwrap();
    let empty_report = memory_core::distill_project_memories(&db, "noise-only", false).unwrap();
    assert!(!empty_report.brief_created);
    assert_eq!(empty_report.candidates_created, 0);
    assert!(memory_core::read_l0(&db, "noise-only").unwrap().is_none());
}

#[test]
fn canonical_project_merges_worktrees_flags_noise_and_walks_leaf_dirs() {
    use memory_core::{canonical_project_from_path, is_noise_project_path};

    assert_eq!(
        canonical_project_from_path(
            r"C:\Users\lzk\orca\workspaces\zoe-datagovernance-service\meta-om-push-bounded-pool"
        ),
        (
            "zoe-datagovernance-service".to_string(),
            r"C:\Users\lzk\orca\workspaces\zoe-datagovernance-service".to_string(),
            false
        )
    );
    assert_eq!(
        canonical_project_from_path(r"C:\Users\lzk\orca\workspaces\label-studio\预标注开发"),
        (
            "label-studio".to_string(),
            r"C:\Users\lzk\orca\workspaces\label-studio".to_string(),
            false
        )
    );
    assert_eq!(
        canonical_project_from_path(r"C:\Users\lzk\ORCA\WorkSpaces\Motty\swordtail\src"),
        (
            "Motty".to_string(),
            r"C:\Users\lzk\ORCA\WorkSpaces\Motty".to_string(),
            false
        )
    );
    assert_eq!(
        canonical_project_from_path("/Users/alice/dev/worktrees/my-app/feat-x"),
        (
            "my-app".to_string(),
            "/Users/alice/dev/worktrees/my-app".to_string(),
            false
        )
    );
    assert_eq!(
        canonical_project_from_path("/Users/alice/dev/my-app/.worktrees/fix-y"),
        (
            "my-app".to_string(),
            "/Users/alice/dev/my-app".to_string(),
            false
        )
    );
    assert_eq!(
        canonical_project_from_path(r"C:\Users\lzk\.orca\bots\news\out"),
        (
            "orca/news".to_string(),
            r"C:\Users\lzk\.orca\bots\news".to_string(),
            true
        )
    );
    assert_eq!(
        canonical_project_from_path(r"C:\Users\lzk\.zcode\workspace\draft-123\config"),
        (
            "draft-123".to_string(),
            r"C:\Users\lzk\.zcode\workspace\draft-123".to_string(),
            true
        )
    );
    assert!(is_noise_project_path(r"C:\Users\lzk\AppData\Local\Temp\scratch"));
    assert!(is_noise_project_path("/tmp/demo-proj"));
    assert!(!is_noise_project_path(r"D:\WorkLocal\Code\foo\out"));
    assert_eq!(
        canonical_project_from_path(r"D:\WorkLocal\Code\foo\out"),
        ("foo".to_string(), r"D:\WorkLocal\Code\foo".to_string(), false)
    );
    assert_eq!(
        canonical_project_from_path(r"D:\out"),
        ("out".to_string(), r"D:\out".to_string(), false)
    );

    // Local .git ancestor wins over single-level parent for generic leaf dirs.
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("real-repo");
    let leaf = repo.join("packages/api/src");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&leaf).unwrap();
    let (name, canon_path, _noise) = canonical_project_from_path(&leaf.to_string_lossy());
    assert_eq!(name, "real-repo");
    assert_eq!(canon_path, repo.to_string_lossy());
}

#[test]
fn reconcile_session_projects_merges_sessions_events_and_runs_on_open_home() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mhome"));

    {
        let db = MemoryDb::open_home(&home).unwrap();
        db.insert_events_batch(&[
            memory_core::NewEvent {
                event_uid: "rec-1".into(),
                source: "claude".into(),
                session_id: "rs1".into(),
                project: "meta-om-push-bounded-pool".into(),
                project_path: r"C:\Users\lzk\orca\workspaces\zoe-datagovernance-service\meta-om-push-bounded-pool".into(),
                title: "Pool tuning".into(),
                role: "user".into(),
                content: "bounded pool tuning query".into(),
                raw_tool_summary: String::new(),
                ts: "2026-12-25T10:00:00Z".into(),
                ts_epoch: 1766656800,
                origin_path: "test".into(),
                meta_json: "{}".into(),
            },
            memory_core::NewEvent {
                event_uid: "rec-2".into(),
                source: "zcode".into(),
                session_id: "rs2".into(),
                project: "out".into(),
                project_path: r"C:\Users\lzk\.orca\bots\news\out".into(),
                title: "News bot".into(),
                role: "assistant".into(),
                content: "generated digest".into(),
                raw_tool_summary: String::new(),
                ts: "2026-12-25T10:05:00Z".into(),
                ts_epoch: 1766657100,
                origin_path: "test".into(),
                meta_json: "{}".into(),
            },
        ])
        .unwrap();
    }

    // Re-opening home automatically reconciles existing DB rows.
    let db = MemoryDb::open_home(&home).unwrap();
    let s1 = db.get_session_detail("rs1", 10).unwrap().unwrap();
    assert_eq!(s1.session.project, "zoe-datagovernance-service");
    assert_eq!(
        s1.session.project_path,
        r"C:\Users\lzk\orca\workspaces\zoe-datagovernance-service"
    );
    assert_eq!(s1.events[0].project, "zoe-datagovernance-service");

    let s2 = db.get_session_detail("rs2", 10).unwrap().unwrap();
    assert_eq!(s2.session.project, "orca/news");
    assert_eq!(s2.events[0].project, "orca/news");

    // FTS5 trigger updated project column so project-scoped search finds the merged event.
    let hits = db
        .search_events(&SearchQuery {
            text: "bounded pool".into(),
            project: Some("zoe-datagovernance-service".into()),
            limit: Some(10),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);

    // Second reconcile is a fast no-op.
    assert_eq!(db.reconcile_session_projects().unwrap(), 0);
}

#[test]
fn app_config_project_fields_default_backwards_compatibly() {
    let legacy: AppConfig = serde_json::from_str(r#"{"privacy_paused":true}"#).unwrap();
    assert!(legacy.privacy_paused);
    assert!(legacy.pinned_projects.is_empty());
    assert!(legacy.hidden_projects.is_empty());
    assert!(legacy.custom_projects.is_empty());

    let cfg = AppConfig {
        pinned_projects: vec!["memory-recall".into()],
        hidden_projects: vec!["news".into()],
        custom_projects: vec![memory_core::CustomProjectConfig {
            name: "alpha".into(),
            path: "/work/alpha".into(),
        }],
        ..Default::default()
    };
    let roundtrip: AppConfig = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
    assert_eq!(roundtrip.pinned_projects, vec!["memory-recall"]);
    assert_eq!(roundtrip.hidden_projects, vec!["news"]);
    assert_eq!(roundtrip.custom_projects, cfg.custom_projects);
}

#[test]
fn build_agent_summary_prompt_groups_by_source_and_excludes_private() {
    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "ap-1".into(),
            source: "claude".into(),
            session_id: "aps-1".into(),
            project: "gamma".into(),
            project_path: "/work/gamma".into(),
            title: "Fix token=sk-1234567890abcdefghijklmnop leak".into(),
            role: "user".into(),
            content: "Please fix token leak".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:00:00Z".into(),
            ts_epoch: 1766224800,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "ap-2".into(),
            source: "zcode".into(),
            session_id: "aps-2".into(),
            project: "gamma".into(),
            project_path: "/work/gamma".into(),
            title: "WAL optimization".into(),
            role: "assistant".into(),
            content: "Switched to WAL mode".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-21T10:00:00Z".into(),
            ts_epoch: 1766311200,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "ap-3".into(),
            source: "codex".into(),
            session_id: "aps-priv".into(),
            project: "gamma".into(),
            project_path: "/work/gamma".into(),
            title: "Secret private session".into(),
            role: "user".into(),
            content: "Should not appear".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-22T10:00:00Z".into(),
            ts_epoch: 1766397600,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();
    db.set_session_private("aps-priv", true).unwrap();

    let prompt = memory_core::build_agent_summary_prompt(&db, "gamma").unwrap();
    assert!(prompt.contains("gamma"));
    assert!(prompt.contains("/work/gamma"));
    assert!(prompt.contains("### claude"));
    assert!(prompt.contains("### zcode"));
    assert!(prompt.contains("aps-1"));
    assert!(prompt.contains("aps-2"));
    assert!(!prompt.contains("aps-priv"));
    assert!(!prompt.contains("sk-1234567890abcdefghijklmnop"));
    assert!(prompt.contains("memory_l0_write"));
    assert!(prompt.contains("propose_project_memory"));
}

#[test]
fn remove_mcp_config_preserves_unrelated_servers_json_opencode_and_codex_toml() {
    let tmp = TempDir::new().unwrap();
    let paths = HomePaths::from_root(tmp.path().join("home"));
    let backups = tmp.path().join("backups");

    // Claude JSON with unrelated top-level keys and MCP server
    let claude_cfg = paths.mcp_config_path("claude").unwrap();
    fs::create_dir_all(claude_cfg.parent().unwrap()).unwrap();
    fs::write(
        &claude_cfg,
        json!({
            "theme": "dark",
            "mcpServers": {
                "other-server": { "command": "npx", "args": ["other"] },
                "memory-recall": { "command": "mrecall", "args": ["mcp"] }
            }
        })
        .to_string(),
    )
    .unwrap();
    let removed = remove_mcp_config(&paths, &backups, "claude").unwrap();
    assert_eq!(removed.as_deref(), Some(claude_cfg.as_path()));
    let claude_after: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
    assert_eq!(claude_after["theme"], "dark");
    assert!(claude_after["mcpServers"]["other-server"].is_object());
    assert!(claude_after["mcpServers"].get("memory-recall").is_none());
    assert!(remove_mcp_config(&paths, &backups, "claude").unwrap().is_none());

    // OpenCode JSON using `mcp` map
    let opencode_cfg = paths.mcp_config_path("opencode").unwrap();
    fs::create_dir_all(opencode_cfg.parent().unwrap()).unwrap();
    fs::write(
        &opencode_cfg,
        json!({
            "model": "claude-sonnet",
            "mcp": {
                "keep-me": { "type": "local", "command": ["keep"] },
                "memory-recall": { "type": "local", "command": ["mrecall", "mcp"], "enabled": true }
            }
        })
        .to_string(),
    )
    .unwrap();
    assert!(remove_mcp_config(&paths, &backups, "opencode").unwrap().is_some());
    let oc_after: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&opencode_cfg).unwrap()).unwrap();
    assert_eq!(oc_after["model"], "claude-sonnet");
    assert!(oc_after["mcp"]["keep-me"].is_object());
    assert!(oc_after["mcp"].get("memory-recall").is_none());

    // Codex TOML with subtable [mcp_servers.memory-recall.env] and unrelated servers
    let codex_cfg = paths.mcp_config_path("codex").unwrap();
    fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    fs::write(
        &codex_cfg,
        concat!(
            "model = \"o3\"\n\n",
            "[mcp_servers.existing]\ncommand = \"foo\"\n\n",
            "[mcp_servers.memory-recall]\ncommand = \"mrecall\"\nargs = [\"mcp\"]\n\n",
            "[mcp_servers.memory-recall.env]\nFOO = \"bar\"\n\n",
            "[mcp_servers.tail]\ncommand = \"bar\"\n",
        ),
    )
    .unwrap();
    assert!(remove_mcp_config(&paths, &backups, "codex").unwrap().is_some());
    let codex_after = fs::read_to_string(&codex_cfg).unwrap();
    assert!(codex_after.contains("model = \"o3\""));
    assert!(codex_after.contains("[mcp_servers.existing]"));
    assert!(codex_after.contains("[mcp_servers.tail]"));
    assert!(!codex_after.contains("memory-recall"));
    assert!(!codex_after.contains("FOO = \"bar\""));

    // Verify backups were created for all three configs
    let backup_count = fs::read_dir(&backups).unwrap().count();
    assert_eq!(backup_count, 3);
}

#[test]
fn remove_skill_backs_up_removes_file_and_empty_dir_only() {
    let tmp = TempDir::new().unwrap();
    let paths = HomePaths::from_root(tmp.path().join("home"));
    let backups = tmp.path().join("backups");
    let src = tmp.path().join("SKILL.md");
    fs::write(&src, "# test skill\n").unwrap();

    let claude_dst = install_skill(&paths, &src, "claude", &backups).unwrap();
    assert!(claude_dst.exists());
    let removed = remove_skill(&paths, &backups, "claude").unwrap();
    assert_eq!(removed.as_deref(), Some(claude_dst.as_path()));
    assert!(!claude_dst.exists());
    assert!(!claude_dst.parent().unwrap().exists());
    assert!(remove_skill(&paths, &backups, "claude").unwrap().is_none());

    // Non-empty skill dir should be preserved even after SKILL.md removal
    let codex_dst = install_skill(&paths, &src, "codex", &backups).unwrap();
    let extra = codex_dst.parent().unwrap().join("notes.txt");
    fs::write(&extra, "keep me").unwrap();
    assert!(remove_skill(&paths, &backups, "codex").unwrap().is_some());
    assert!(!codex_dst.exists());
    assert!(extra.exists());
}

#[test]
fn hooks_multi_event_toggle_and_disable_preserves_unrelated_entries() {
    assert_eq!(
        format_hook_command_for("/opt/My App/mrecall", "user-prompt-submit"),
        "\"/opt/My App/mrecall\" hook user-prompt-submit"
    );

    let tmp = TempDir::new().unwrap();
    let paths = HomePaths::from_root(tmp.path().join("home"));
    let backups = tmp.path().join("backups");
    let settings_path = paths.hook_config_path("claude").unwrap();
    fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    fs::write(
        &settings_path,
        json!({
            "hooks": {
                "SessionStart": [
                    { "matcher": "", "hooks": [{ "type": "command", "command": "echo keep-start" }] }
                ],
                "UserPromptSubmit": [
                    { "matcher": "", "hooks": [{ "type": "command", "command": "echo keep-prompt" }] }
                ],
                "Stop": [
                    { "matcher": "", "hooks": [{ "type": "command", "command": "echo keep-stop" }] },
                    { "matcher": "", "hooks": [{ "type": "command", "command": "mrecall hook stop", "_managed_by": "memory-recall" }] }
                ],
                "PreCompact": [
                    { "matcher": "", "hooks": [{ "type": "command", "command": "mrecall hook compact", "_managed_by": "memory-recall" }] }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    set_hook_enabled_with_options(&paths, &backups, "claude", true, "mrecall", true).unwrap();
    let on_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(on_doc["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
    assert_eq!(on_doc["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 2);
    assert_eq!(on_doc["hooks"]["Stop"].as_array().unwrap().len(), 1);
    assert!(on_doc["hooks"].get("PreCompact").is_none());

    // Toggling include_prompt_recall off strips UserPromptSubmit managed entry only
    set_hook_enabled_with_options(&paths, &backups, "claude", true, "mrecall", false).unwrap();
    let no_prompt_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(no_prompt_doc["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
    assert_eq!(no_prompt_doc["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 1);
    assert_eq!(
        no_prompt_doc["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"],
        "echo keep-prompt"
    );

    // Disabling strips all managed entries across all events and leaves user hooks intact
    set_hook_enabled_with_options(&paths, &backups, "claude", false, "mrecall", false).unwrap();
    let off_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(off_doc["hooks"]["SessionStart"].as_array().unwrap().len(), 1);
    assert_eq!(off_doc["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 1);
    assert_eq!(off_doc["hooks"]["Stop"].as_array().unwrap().len(), 1);
    assert_eq!(off_doc["hooks"]["SessionStart"][0]["hooks"][0]["command"], "echo keep-start");
    assert_eq!(off_doc["hooks"]["Stop"][0]["hooks"][0]["command"], "echo keep-stop");
}

#[cfg(unix)]
#[test]
fn uninstall_inspect_execute_and_safety_guards() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new().unwrap();
    let fake_home = tmp.path().join("user-home");
    let mem_home = MemoryHome::from_path(tmp.path().join("mem-home"));
    let paths = HomePaths::from_root(&fake_home);
    mem_home.ensure_dirs().unwrap();
    let _db = MemoryDb::open_home(&mem_home).unwrap();
    let mut cfg = AppConfig::default();
    cfg.watch_enabled = true;
    mem_home.save_config(&cfg).unwrap();

    // Fake original session file (MUST NEVER BE TOUCHED)
    let session_file = fake_home.join(".claude/projects/demo/s1.jsonl");
    fs::create_dir_all(session_file.parent().unwrap()).unwrap();
    fs::write(&session_file, "{\"role\":\"user\",\"content\":\"precious\"}\n").unwrap();

    // Configure Claude MCP + skill + hook
    let prev = preview_mcp_patch(
        &paths,
        "claude",
        ConnectScope::FullArchive,
        None,
        "/opt/memory-recall/mrecall",
    )
    .unwrap();
    apply_mcp_patch(&mem_home.backups_dir(), &prev).unwrap();
    let skill_src = tmp.path().join("SKILL.md");
    fs::write(&skill_src, "# skill\n").unwrap();
    install_skill(&paths, &skill_src, "claude", &mem_home.backups_dir()).unwrap();
    set_hook_enabled_with_options(
        &paths,
        &mem_home.backups_dir(),
        "claude",
        true,
        "/opt/memory-recall/mrecall",
        true,
    )
    .unwrap();

    // Configure a removable ~/.local/bin/mrecall symlink pointing to non-target binary
    let local_bin = fake_home.join(".local/bin");
    fs::create_dir_all(&local_bin).unwrap();
    let app_bin = tmp.path().join("app/mrecall");
    fs::create_dir_all(app_bin.parent().unwrap()).unwrap();
    fs::write(&app_bin, b"binary").unwrap();
    let cli_link = local_bin.join("mrecall");
    symlink(&app_bin, &cli_link).unwrap();

    // Inspect plan
    let plan = inspect_uninstall_plan(&mem_home, &paths).unwrap();
    assert_eq!(plan.agents.len(), 1);
    assert_eq!(plan.agents[0].agent, "claude");
    assert!(plan.agents[0].mcp_config_path.is_some());
    assert!(plan.agents[0].skill_path.is_some());
    assert!(plan.agents[0].hook_config_path.is_some());
    assert_eq!(plan.cli_paths, vec![cli_link.to_string_lossy().into_owned()]);
    assert!(plan.watch_active);
    assert!(plan.data_size_bytes > 0);

    // Unsafe purge targets MUST fail before any mutation
    for unsafe_path in [
        PathBuf::from("/"),
        fake_home.clone(),
        PathBuf::from("/Users/alice"),
        PathBuf::from("/tmp/shallow"),
        tmp.path().join("mem-home/../mem-home"),
    ] {
        let bad_home = MemoryHome::from_path(unsafe_path);
        let err = execute_uninstall(
            &bad_home,
            &paths,
            &UninstallOptions {
                purge_data_dir: true,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("unsafe"), "unexpected error: {err}");
    }
    // Claude integration is still untouched because safety check ran first
    assert!(paths.skill_target_path("claude").unwrap().exists());

    // Default uninstall: removes integrations/symlink/watch, backs up, keeps DB & original sessions
    let report = execute_uninstall(&mem_home, &paths, &UninstallOptions::default()).unwrap();
    assert_eq!(report.agents_cleaned, vec!["claude"]);
    assert!(!report.backups_created.is_empty());
    assert_eq!(report.cli_links_removed, vec![cli_link.to_string_lossy().into_owned()]);
    assert!(report.watch_disabled);
    assert!(!report.data_purged);
    assert!(!cli_link.exists());
    assert!(app_bin.exists());
    assert!(mem_home.db_path().exists());
    assert!(!mem_home.load_config().unwrap().watch_enabled);
    assert!(session_file.exists());
    assert!(inspect_uninstall_plan(&mem_home, &paths).unwrap().agents.is_empty());

    // Cargo target symlink must NOT be detected or removed
    let cargo_bin = tmp.path().join("repo/target/release/mrecall");
    fs::create_dir_all(cargo_bin.parent().unwrap()).unwrap();
    fs::write(&cargo_bin, b"cargo-bin").unwrap();
    symlink(&cargo_bin, &cli_link).unwrap();
    assert!(inspect_uninstall_plan(&mem_home, &paths).unwrap().cli_paths.is_empty());

    // Explicit purge_data_dir removes mem-home while keeping original session file
    let purge_report = execute_uninstall(
        &mem_home,
        &paths,
        &UninstallOptions {
            remove_agent_integrations: false,
            remove_cli_links: false,
            disable_watch: false,
            purge_data_dir: true,
        },
    )
    .unwrap();
    assert!(purge_report.data_purged);
    assert!(!mem_home.root().exists());
    assert!(session_file.exists());
}

#[test]
fn parse_date_bound_and_search_sort_by_time() {
    assert_eq!(parse_date_bound("2026-11-01", false), Some(1793491200));
    assert_eq!(parse_date_bound("2026-11-01", true), Some(1793577599));
    assert_eq!(
        parse_date_bound("2026-11-01T12:30:00Z", false),
        Some(1793536200)
    );
    assert_eq!(parse_date_bound("not-a-date", false), None);

    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "st-old".into(),
            source: "claude".into(),
            session_id: "s-old".into(),
            project: "proj".into(),
            project_path: "/work/proj".into(),
            title: "needleword".into(),
            role: "user".into(),
            content: "needleword needleword needleword".into(),
            raw_tool_summary: String::new(),
            ts: "2026-10-01T10:00:00Z".into(),
            ts_epoch: 1790848800,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "st-new".into(),
            source: "codex".into(),
            session_id: "s-new".into(),
            project: "proj".into(),
            project_path: "/work/proj".into(),
            title: "other".into(),
            role: "user".into(),
            content: "a much longer message containing needleword only once at the end".into(),
            raw_tool_summary: String::new(),
            ts: "2026-11-15T10:00:00Z".into(),
            ts_epoch: 1794736800,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();

    let by_rel = db
        .search_events(&SearchQuery {
            text: "needleword".into(),
            sort_by_time: false,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_rel[0].session_id, "s-old");

    let by_time = db
        .search_events(&SearchQuery {
            text: "needleword".into(),
            sort_by_time: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_time[0].session_id, "s-new");
}

#[test]
fn discover_by_needle_skips_noisy_dirs_and_matches_recent_logs() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let good = root.join(".customagent/sessions/chat.jsonl");
    fs::create_dir_all(good.parent().unwrap()).unwrap();
    fs::write(&good, "{\"role\":\"user\",\"content\":\"UniqueMarkerXYZ 中文线索\"}\n").unwrap();

    let skip_git = root.join(".git/info.log");
    fs::create_dir_all(skip_git.parent().unwrap()).unwrap();
    fs::write(&skip_git, "UniqueMarkerXYZ").unwrap();

    let skip_nm = root.join("node_modules/pkg/readme.md");
    fs::create_dir_all(skip_nm.parent().unwrap()).unwrap();
    fs::write(&skip_nm, "UniqueMarkerXYZ").unwrap();

    let skip_mem = root.join(".memory-recall/export.json");
    fs::create_dir_all(skip_mem.parent().unwrap()).unwrap();
    fs::write(&skip_mem, "UniqueMarkerXYZ").unwrap();

    let skip_ext = root.join("notes.txt");
    fs::write(&skip_ext, "UniqueMarkerXYZ").unwrap();

    let hits = discover_by_needle(root, "uniquemarkerxyz", 7, 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source_hint, "customagent");
    assert!(hits[0].path.ends_with("chat.jsonl"));
    assert!(hits[0].snippet.contains("UniqueMarkerXYZ"));
}

#[test]
fn organize_command_specs_cover_all_agents_and_windows_wrappers() {
    let make_agent = |id: &str, exe: &str, kind: CliLaunchKind, supports_effort: bool| CliAgentInfo {
        id: id.into(),
        label: id.into(),
        available: true,
        executable_path: Some(PathBuf::from(exe)),
        launch_kind: kind,
        models: vec!["default".into()],
        efforts: vec!["high".into()],
        supports_effort,
        default_model: "default".into(),
        default_effort: "medium".into(),
    };

    // Claude omits --model when "default", passes prompt via stdin
    let claude = make_agent("claude", "/usr/local/bin/claude", CliLaunchKind::Direct, true);
    let spec_claude = build_cli_command_spec(
        &claude,
        &OrganizeRequest {
            agent_id: "claude".into(),
            model: Some("default".into()),
            effort: Some("high".into()),
            ..Default::default()
        },
        "hello prompt",
        None,
    )
    .unwrap();
    assert_eq!(spec_claude.program, "/usr/local/bin/claude");
    assert!(spec_claude.args.contains(&"-p".to_string()));
    assert!(spec_claude.args.contains(&"--safe-mode".to_string()));
    assert!(!spec_claude.args.iter().any(|a| a == "--system-prompt"));
    assert!(!spec_claude
        .args
        .iter()
        .any(|a| a.contains('\n') || a.contains('\r')));
    assert!(spec_claude.args.contains(&"--no-session-persistence".to_string()));
    assert!(spec_claude.args.contains(&"--tools".to_string()));
    assert!(spec_claude.args.contains(&"".to_string()));
    assert!(spec_claude.args.contains(&"--output-format".to_string()));
    assert!(!spec_claude.args.contains(&"--model".to_string()));
    assert!(spec_claude.args.contains(&"--effort".to_string()));
    // build_cli_command_spec passes the prompt through stdin unchanged; the static
    // system contract is prepended by run_agent_organize_inner (covered by the
    // auto-organize tick tests that inspect the dispatched stdin prompt).
    assert_eq!(spec_claude.stdin_text.as_deref(), Some("hello prompt"));

    // Codex with Windows .ps1 wrapper and tmp output file
    let codex_ps1 = make_agent(
        "codex",
        r"C:\Users\alice\AppData\Roaming\npm\codex.ps1",
        CliLaunchKind::PowerShellScript,
        true,
    );
    let out_file = PathBuf::from("/tmp/codex-out.txt");
    let spec_codex = build_cli_command_spec(
        &codex_ps1,
        &OrganizeRequest {
            agent_id: "codex".into(),
            model: Some("gpt-5.4".into()),
            effort: Some("xhigh".into()),
            ..Default::default()
        },
        "codex prompt",
        Some(&out_file),
    )
    .unwrap();
    assert_eq!(spec_codex.program, "powershell.exe");
    assert!(spec_codex.args.contains(&"-File".to_string()));
    assert!(spec_codex.args.contains(&"exec".to_string()));
    assert!(spec_codex.args.contains(&"--ephemeral".to_string()));
    assert!(spec_codex.args.contains(&"--sandbox".to_string()));
    assert!(spec_codex.args.contains(&"read-only".to_string()));
    assert!(spec_codex.args.contains(&"-m".to_string()));
    assert!(spec_codex.args.contains(&"model_reasoning_effort=xhigh".to_string()));
    assert_eq!(spec_codex.args.last().map(String::as_str), Some("-"));
    assert_eq!(spec_codex.output_file.as_deref(), Some(out_file.as_path()));
    assert_eq!(spec_codex.stdin_text.as_deref(), Some("codex prompt"));

    // OpenCode with Windows .cmd wrapper
    let opencode_cmd = make_agent(
        "opencode",
        r"C:\Users\alice\AppData\Roaming\npm\opencode.cmd",
        CliLaunchKind::CmdScript,
        true,
    );
    let spec_oc = build_cli_command_spec(
        &opencode_cmd,
        &OrganizeRequest {
            agent_id: "opencode".into(),
            model: Some("anthropic/claude-sonnet".into()),
            effort: Some("max".into()),
            ..Default::default()
        },
        "oc prompt",
        None,
    )
    .unwrap();
    assert_eq!(spec_oc.program, "cmd.exe");
    assert_eq!(spec_oc.args[0], "/C");
    assert!(spec_oc.args.contains(&"run".to_string()));
    assert!(spec_oc.args.contains(&"--format".to_string()));
    assert!(spec_oc.args.contains(&"json".to_string()));
    assert!(spec_oc.args.contains(&"-m".to_string()));
    assert!(spec_oc.args.contains(&"--variant".to_string()));
    assert_eq!(spec_oc.args.last().map(String::as_str), Some("oc prompt"));
    assert!(spec_oc.stdin_text.is_none());

    // Windows .cmd wrapper must flatten multi-line args: cmd.exe /C truncates the command
    // line at the first newline and silently drops all following flags.
    let spec_oc_multi = build_cli_command_spec(
        &opencode_cmd,
        &OrganizeRequest {
            agent_id: "opencode".into(),
            ..Default::default()
        },
        "line1\nline2\r\nline3",
        None,
    )
    .unwrap();
    assert!(spec_oc_multi
        .args
        .iter()
        .all(|a| !a.contains('\n') && !a.contains('\r')));
    assert_eq!(
        spec_oc_multi.args.last().map(String::as_str),
        Some("line1 line2 line3")
    );

    // DSH headless ignores effort because supports_effort=false
    let dsh = make_agent("dsh", "/usr/local/bin/dsh", CliLaunchKind::Direct, false);
    let spec_dsh = build_cli_command_spec(
        &dsh,
        &OrganizeRequest {
            agent_id: "dsh".into(),
            effort: Some("high".into()),
            ..Default::default()
        },
        "dsh prompt",
        None,
    )
    .unwrap();
    assert_eq!(spec_dsh.program, "/usr/local/bin/dsh");
    assert_eq!(spec_dsh.args, vec!["headless", "dsh prompt"]);
}

#[test]
fn organize_preview_filters_noise_redacts_secrets_and_caps_tokens() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now_ep = memory_core::now_iso_and_epoch().1;
    let now_iso = memory_core::now_iso_and_epoch().0;
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "org-tool".into(),
            source: "claude".into(),
            session_id: "os1".into(),
            project: "orgproj".into(),
            project_path: "/work/orgproj".into(),
            title: "Org Demo".into(),
            role: "tool".into(),
            content: "raw tool stdout".into(),
            raw_tool_summary: String::new(),
            ts: now_iso.clone(),
            ts_epoch: now_ep - 60,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "org-noise".into(),
            source: "claude".into(),
            session_id: "os1".into(),
            project: "orgproj".into(),
            project_path: "/work/orgproj".into(),
            title: "Org Demo".into(),
            role: "assistant".into(),
            content: "我先复述一下你的需求，请确认无误后再继续。".into(),
            raw_tool_summary: String::new(),
            ts: now_iso.clone(),
            ts_epoch: now_ep - 50,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "org-secret".into(),
            source: "claude".into(),
            session_id: "os1".into(),
            project: "orgproj".into(),
            project_path: "/work/orgproj".into(),
            title: "Org Demo".into(),
            role: "user".into(),
            content: format!("决定迁移到 Rust SQLite WAL，token=sk-1234567890abcdefghijklmnop {}", "细节内容".repeat(120)),
            raw_tool_summary: String::new(),
            ts: now_iso.clone(),
            ts_epoch: now_ep - 40,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "org-2".into(),
            source: "codex".into(),
            session_id: "os2".into(),
            project: "orgproj".into(),
            project_path: "/work/orgproj".into(),
            title: "Second Session".into(),
            role: "assistant".into(),
            content: format!("第二条会话约定 {}", "测试信息".repeat(120)),
            raw_tool_summary: String::new(),
            ts: now_iso,
            ts_epoch: now_ep - 80,
            origin_path: "test".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();
    propose_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "orgproj".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Existing Rule".into(),
            summary: "s".into(),
            body: "b".into(),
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

    let preview = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "orgproj".into(),
            token_cap: 1000,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(preview.session_count, 2);
    assert_eq!(preview.excluded_noise_count, 1);
    assert_eq!(preview.existing_memory_count, 1);
    assert!(preview.will_truncate);
    assert!(preview.estimated_input_tokens > 0);
    assert!(preview.estimated_output_tokens > 0);
    assert!(!preview.digest.contains("sk-1234567890abcdefghijklmnop"));
    assert!(!preview.digest_preview.contains("sk-1234567890abcdefghijklmnop"));
    assert_eq!(preview.sources_breakdown, vec![("claude".to_string(), 1)]);
}

#[test]
fn parse_agent_organize_output_supports_all_formats() {
    // 1. Claude envelope + usage + fenced json
    let claude_out = json!({
        "result": "```json\n{\"brief\":\"项目简报\",\"cards\":[{\"kind\":\"decision\",\"title\":\"使用 WAL\",\"content\":\"统一使用 WAL 模式\",\"confidence\":0.9,\"evidence_event_ids\":[1,2]}],\"obsolete_memory_ids\":[\"old-1\"]}\n```",
        "usage": { "input_tokens": 1200, "output_tokens": 340 }
    })
    .to_string();
    let p1 = parse_agent_organize_output("claude", &claude_out, None).unwrap();
    assert_eq!(p1.actual_input_tokens, Some(1200));
    assert_eq!(p1.actual_output_tokens, Some(340));
    assert_eq!(p1.brief.as_deref(), Some("项目简报"));
    assert_eq!(p1.cards.len(), 1);
    assert_eq!(p1.cards[0].evidence_event_ids, vec![1, 2]);
    assert_eq!(p1.obsolete_memory_ids, vec!["old-1"]);

    // 2. OpenCode JSONL events
    let oc_out = concat!(
        r#"{"type":"text","part":{"text":"{\"brief\":\"OC 简报\",","tokens":{"input":50,"output":10}}}"#,
        "\n",
        r#"{"type":"text","part":{"text":"\"cards\":[],\"obsolete_memory_ids\":[]}","tokens":{"input":25,"output":15}}}"#,
        "\n"
    );
    let p2 = parse_agent_organize_output("opencode", oc_out, None).unwrap();
    assert_eq!(p2.brief.as_deref(), Some("OC 简报"));
    assert_eq!(p2.actual_input_tokens, Some(75));
    assert_eq!(p2.actual_output_tokens, Some(25));

    // 3. Codex -o file preferred over stdout
    let p3 = parse_agent_organize_output(
        "codex",
        "noisy stdout",
        Some(r#"{"brief":"Codex 简报","cards":[],"obsolete_memory_ids":[]}"#),
    )
    .unwrap();
    assert_eq!(p3.brief.as_deref(), Some("Codex 简报"));

    // 4. Raw JSON
    let p4 = parse_agent_organize_output(
        "dsh",
        r#"{"brief":null,"cards":[{"kind":"pitfall","title":"避免死锁","content":"不要嵌套事务","evidence_event_ids":[9]}],"obsolete_memory_ids":[]}"#,
        None,
    )
    .unwrap();
    assert!(p4.brief.is_none());
    assert_eq!(p4.cards[0].kind, "pitfall");
}

#[test]
fn organize_runner_modes_conflicts_obsolete_cancel_and_config_defaults() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    // Backwards-compatible AppConfig deserialization populates default OrganizePreferences (DirectApply)
    let old_cfg: AppConfig = serde_json::from_str(r#"{"privacy_paused":false}"#).unwrap();
    assert_eq!(old_cfg.organize, OrganizePreferences::default());
    assert_eq!(old_cfg.organize.write_mode, OrganizeWriteMode::DirectApply);

    let db = MemoryDb::open_in_memory().unwrap();
    let now_ep = memory_core::now_iso_and_epoch().1;
    seed_event(&db, "org-ev-1", "os-t", "orgtest", "/work/orgtest", "user", "Run cargo fmt across the workspace.", now_ep - 300);
    seed_event(&db, "org-ev-2", "os-t", "orgtest", "/work/orgtest", "user", "Switch cache backend to SQLite mmap.", now_ep - 200);
    seed_event(&db, "org-ev-3", "os-t", "orgtest", "/work/orgtest", "user", "Cap digest tokens before spawning CLI.", now_ep - 100);
    write_l0(&db, "orgtest", "Original L0 Brief", Some("user")).unwrap();
    let existing = propose_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "orgtest".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Caching Strategy".into(),
            summary: "Use Redis".into(),
            body: "Use Redis cluster for cache.".into(),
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
    let obsolete_target = propose_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "orgtest".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Legacy Build Script".into(),
            summary: "Use gulp".into(),
            body: "Build with gulp.".into(),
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

    let agent = CliAgentInfo {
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
    };

    // PendingReview must NOT overwrite L0 brief, queues new card as pending, ignores unknown obsolete ID
    let mut stages = Vec::new();
    let pending_res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "orgtest".into(),
            agent_id: "claude".into(),
            write_mode: OrganizeWriteMode::PendingReview,
            ..Default::default()
        },
        &agent,
        Arc::new(AtomicBool::new(false)),
        |_spec, _cancel, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": "Updated L0 Brief",
                        "cards": [
                            { "kind": "rule", "title": "Rust Formatting Rule", "content": "Run cargo fmt", "confidence": 0.9, "evidence_event_ids": [1] }
                        ],
                        "obsolete_memory_ids": [obsolete_target.id, "does-not-exist-id"]
                    }).to_string(),
                    "usage": { "input_tokens": 100, "output_tokens": 40 }
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |p| stages.push(p.stage),
    )
    .unwrap();
    assert!(!pending_res.brief_applied);
    assert_eq!(pending_res.proposed_brief.as_deref(), Some("Updated L0 Brief"));
    assert_eq!(memory_core::read_l0(&db, "orgtest").unwrap().unwrap().body, "Original L0 Brief");
    assert_eq!(pending_res.cards[0].status, "pending");
    assert_eq!(pending_res.obsolete_marked_count, 0);
    assert!(pending_res.obsolete_memory_ids.is_empty());
    assert!(
        pending_res
            .raw_warning
            .as_deref()
            .unwrap_or("")
            .contains(&obsolete_target.id),
        "expected skipped obsolete id in warning: {:?}",
        pending_res.raw_warning
    );
    assert_eq!(
        memory_core::get_memory(&db, &obsolete_target.id).unwrap().unwrap().status,
        "active"
    );
    assert!(stages.contains(&OrganizeStage::Done));

    // DirectApply writes L0 brief, activates high-confidence cards, and auto-supersedes overlapping card
    let apply_res = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "orgtest".into(),
            agent_id: "claude".into(),
            write_mode: OrganizeWriteMode::DirectApply,
            ..Default::default()
        },
        &agent,
        Arc::new(AtomicBool::new(false)),
        |_spec, _cancel, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": "Direct L0 Brief covering Rust architecture, SQLite WAL storage, CLI workflow, and safety rules.",
                        "cards": [
                            { "kind": "decision", "title": "Caching Strategy", "content": "Switch cache to SQLite mmap.", "confidence": 0.8, "evidence_event_ids": [2] },
                            { "kind": "pitfall", "title": "Token Limit Guard", "content": "Cap digest tokens before spawn.", "confidence": 0.95, "evidence_event_ids": [3] }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(apply_res.brief_applied);
    assert_eq!(
        memory_core::read_l0(&db, "orgtest").unwrap().unwrap().body,
        "Direct L0 Brief covering Rust architecture, SQLite WAL storage, CLI workflow, and safety rules."
    );
    assert_eq!(apply_res.cards.len(), 2);
    let replaced_card = apply_res.cards.iter().find(|c| c.title == "Caching Strategy").unwrap();
    let active_card = apply_res.cards.iter().find(|c| c.title == "Token Limit Guard").unwrap();
    assert_eq!(replaced_card.status, "active");
    assert_eq!(active_card.status, "active");
    let old_existing = memory_core::get_memory(&db, &existing.id).unwrap().unwrap();
    assert_eq!(old_existing.status, "stale");
    assert!(!old_existing.auto_load);
    assert_eq!(
        old_existing.superseded_by_id.as_deref(),
        replaced_card.memory_id.as_deref()
    );

    // Cancel path returns promptly with Cancelled stage
    let cancel = Arc::new(AtomicBool::new(true));
    let mut cancel_stages = Vec::new();
    let err = run_agent_organize_with_runner(
        &db,
        &OrganizeRequest {
            project_key: "orgtest".into(),
            agent_id: "claude".into(),
            ..Default::default()
        },
        &agent,
        cancel,
        |_spec, _c, _cb| panic!("runner must not execute when already cancelled"),
        |p| cancel_stages.push(p.stage),
    )
    .unwrap_err();
    assert!(err.to_string().contains("cancelled"));
    assert!(cancel_stages.contains(&OrganizeStage::Cancelled));
}

#[test]
fn native_memories_sync_all_agents_idempotency_adopt_prune_and_organizer_fusion() {
    let tmp = TempDir::new().unwrap();
    let roots = NativeMemoryRoots::under_root(tmp.path().join("nm"));
    let db = MemoryDb::open_in_memory().unwrap();

    // Seed sessions so originSessionId and origin_path prefix resolution work.
    db.insert_events_batch(&[
        memory_core::NewEvent {
            event_uid: "nm-s1".into(),
            source: "claude".into(),
            session_id: "claude-sess-1".into(),
            project: "my-app".into(),
            project_path: "/Users/alice/Dev/Github/my-app".into(),
            title: "Architecture".into(),
            role: "user".into(),
            content: "Use Rust workspace crates.".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:00:00Z".into(),
            ts_epoch: memory_core::now_iso_and_epoch().1 - 120,
            origin_path: format!(
                "{}/-Users-alice-Dev-Github-my-app/claude-sess-1.jsonl",
                roots.claude_projects_dir.display()
            ),
            meta_json: "{}".into(),
        },
        memory_core::NewEvent {
            event_uid: "nm-s2".into(),
            source: "zcode".into(),
            session_id: "zcode-sess-1".into(),
            project: "my-app".into(),
            project_path: "/Users/alice/Dev/Github/my-app".into(),
            title: "Testing".into(),
            role: "assistant".into(),
            content: "Isolate tests via TempDir.".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:05:00Z".into(),
            ts_epoch: memory_core::now_iso_and_epoch().1 - 60,
            origin_path: "/fake/zcode.db".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();

    // 1. Claude Code: nested metadata.type + originSessionId + dir fallback + skip MEMORY.md & dotfiles + secret redaction + global CLAUDE.md
    let claude_mem_dir = roots
        .claude_projects_dir
        .join("-Users-alice-Dev-Github-my-app--claude-worktrees-feat/memory");
    fs::create_dir_all(&claude_mem_dir).unwrap();
    fs::write(claude_mem_dir.join("MEMORY.md"), "# Index\nShould be skipped\n").unwrap();
    fs::write(claude_mem_dir.join(".consolidate-lock"), "lock").unwrap();
    let claude_card = claude_mem_dir.join("rule_wal.md");
    fs::write(
        &claude_card,
        "\u{feff}---\nname: SQLite WAL Rule\ndescription: Always enable WAL\nmetadata:\n  type: feedback\n  originSessionId: claude-sess-1\n---\nEnable WAL mode and token=sk-1234567890abcdefghijklmnop.\n",
    )
    .unwrap();
    let claude_fallback = claude_mem_dir.join("dir_fallback.md");
    fs::write(
        &claude_fallback,
        "---\nname: Dir Fallback Decision\ntype: project\n---\nResolved from worktree encoded dir.\n",
    )
    .unwrap();
    fs::create_dir_all(roots.claude_global_md.parent().unwrap()).unwrap();
    fs::write(
        &roots.claude_global_md,
        "## Style\nKeep answers concise.\n\n## Safety\nNever commit secrets.\n",
    )
    .unwrap();

    // 2. ZCode: <slug>-<16hex>, originSessionId, draft skip vs global user/feedback rule
    let zcode_proj = roots
        .zcode_memories_dir
        .join("projects/my-app-0123456789abcdef/memory");
    fs::create_dir_all(&zcode_proj).unwrap();
    fs::write(zcode_proj.join("MEMORY.md"), "# Skip index\n").unwrap();
    fs::write(
        zcode_proj.join("test_rule.md"),
        "---\nname: ZCode Test Isolation\nmetadata:\n  type: feedback\n  originSessionId: zcode-sess-1\n---\nAlways isolate tests with TempDir.\n",
    )
    .unwrap();
    let zcode_draft = roots
        .zcode_memories_dir
        .join("projects/draft-abc-fedcba9876543210/memory");
    fs::create_dir_all(&zcode_draft).unwrap();
    fs::write(
        zcode_draft.join("skip_me.md"),
        "---\nname: Draft Project Note\nmetadata:\n  type: project\n---\nShould be skipped.\n",
    )
    .unwrap();
    fs::write(
        zcode_draft.join("global_pref.md"),
        "---\nname: Global User Pref\nmetadata:\n  type: user\n---\nPrefer Rust over JS wrappers.\n",
    )
    .unwrap();

    // 3. Codex CLI: memory_summary.md (global + per-project ### /path/...) + AGENTS.md
    let codex_mem = roots.codex_dir.join("memories/memory_summary.md");
    fs::create_dir_all(codex_mem.parent().unwrap()).unwrap();
    fs::write(
        &codex_mem,
        concat!(
            "## User Profile\nSystems engineer working on Rust CLIs.\n\n",
            "## General Tips\nRun cargo test before commit.\n\n",
            "## What's in Memory\n\n",
            "### /Users/alice/Dev/Github/my-app\nUses SQLite FTS5 with CJK bigrams.\n\n",
            "### Older Memory Topics\nLegacy migration notes.\n",
        ),
    )
    .unwrap();
    fs::write(roots.codex_dir.join("AGENTS.md"), "## Conventions\nKeep modules small.\n").unwrap();

    // 4. Antigravity / Gemini: GEMINI.md + knowledge item with metadata.json
    fs::create_dir_all(roots.antigravity_gemini_md.parent().unwrap()).unwrap();
    fs::write(&roots.antigravity_gemini_md, "Always verify screenshots visually.\n").unwrap();
    let agy_item = roots.antigravity_knowledge_dirs[0].join("my-app/artifacts");
    fs::create_dir_all(&agy_item).unwrap();
    fs::write(
        roots.antigravity_knowledge_dirs[0].join("my-app/metadata.json"),
        json!({ "title": "AGY Knowledge Note" }).to_string(),
    )
    .unwrap();
    fs::write(agy_item.join("summary.md"), "Zero-Node pure Rust architecture.\n").unwrap();

    // 5. DSH & OpenCode AGENTS.md
    fs::create_dir_all(roots.dsh_agents_md.parent().unwrap()).unwrap();
    fs::write(&roots.dsh_agents_md, "DSH prefers compact JSON outputs.\n").unwrap();
    fs::create_dir_all(roots.opencode_agents_md.parent().unwrap()).unwrap();
    fs::write(&roots.opencode_agents_md, "OpenCode follows workspace lint rules.\n").unwrap();

    let stats1 = sync_native_memories(&db, &roots).unwrap();
    assert!(stats1.upserted >= 13, "expected >=13 upserted, got {:?}", stats1);
    assert_eq!(stats1.removed, 0);

    let all_native = list_native_memories(&db, None, None, None, true).unwrap();
    assert!(all_native.iter().all(|m| !m.origin_path.ends_with("MEMORY.md")));
    assert!(all_native.iter().all(|m| !m.title.contains("Draft Project Note")));
    assert!(all_native.iter().all(|m| !m.body.contains("sk-1234567890abcdefghijklmnop")));

    let claude_rule = all_native
        .iter()
        .find(|m| m.title == "SQLite WAL Rule")
        .unwrap();
    assert_eq!(claude_rule.scope, "project");
    assert_eq!(claude_rule.project, "my-app");
    assert_eq!(claude_rule.kind, "convention");
    assert_eq!(claude_rule.origin_session_id.as_deref(), Some("claude-sess-1"));

    let claude_fb = all_native
        .iter()
        .find(|m| m.title == "Dir Fallback Decision")
        .unwrap();
    assert_eq!(claude_fb.project, "my-app");
    assert_eq!(claude_fb.kind, "decision");

    let zcode_global = all_native
        .iter()
        .find(|m| m.title == "Global User Pref")
        .unwrap();
    assert_eq!(zcode_global.scope, "global");
    assert_eq!(zcode_global.kind, "preference");

    let codex_proj = all_native
        .iter()
        .find(|m| m.title == "Codex 项目记忆 · my-app")
        .unwrap();
    assert_eq!(codex_proj.scope, "project");
    assert_eq!(codex_proj.project, "my-app");

    assert!(all_native.iter().any(|m| m.title == "Codex 用户画像" && m.scope == "global"));
    assert!(all_native.iter().any(|m| m.title == "Codex 记忆 · Older Memory Topics" && m.scope == "global"));
    assert!(all_native.iter().any(|m| m.title == "AGY Knowledge Note" && m.project == "my-app"));
    assert!(all_native.iter().any(|m| m.source_agent == "dsh" && m.scope == "global"));
    assert!(all_native.iter().any(|m| m.source_agent == "opencode" && m.scope == "global"));

    // Idempotent adoption into L1 memories
    let adopted1 = adopt_native_memory(&db, &claude_rule.id, true).unwrap();
    let adopted2 = adopt_native_memory(&db, &claude_rule.id, false).unwrap();
    assert_eq!(adopted1.id, adopted2.id);
    assert!(!adopted2.auto_load);
    assert_eq!(adopted2.source_agent.as_deref(), Some("claude"));

    // Dismiss one native memory
    dismiss_native_memory(&db, &zcode_global.id, true).unwrap();
    let visible = list_native_memories(&db, Some("global"), None, None, false).unwrap();
    assert!(!visible.iter().any(|m| m.id == zcode_global.id));

    // Re-sync after editing content preserves adopted_memory_id and dismissed
    fs::write(
        &claude_card,
        "---\nname: SQLite WAL Rule\nmetadata:\n  type: feedback\n  originSessionId: claude-sess-1\n---\nUpdated WAL guidance.\n",
    )
    .unwrap();
    let _stats2 = sync_native_memories(&db, &roots).unwrap();
    let claude_after = get_native_memory(&db, &claude_rule.id).unwrap().unwrap();
    assert_eq!(claude_after.adopted_memory_id.as_deref(), Some(adopted1.id.as_str()));
    assert!(claude_after.body.contains("Updated WAL guidance."));
    assert!(get_native_memory(&db, &zcode_global.id).unwrap().unwrap().dismissed);

    // Organizer fusion includes only project-scoped non-dismissed native memories (never global).
    let org_req = OrganizeRequest {
        project_key: "my-app".into(),
        include_native_memories: true,
        token_cap: 8000,
        ..Default::default()
    };
    let preview = preview_organize_scope(&db, &org_req).unwrap();
    assert!(preview.native_memory_count >= 4);
    assert_eq!(preview.global_native_memory_count, 0);
    assert!(preview.digest.contains("## 本项目各 Agent 原生记忆"));
    assert!(!preview.digest.contains("[native:global"));
    assert!(preview.digest_preview.contains("原生记忆"));
    assert!(!preview.digest.contains("Global User Pref"));
    let org_prompt = build_organize_prompt(&org_req, &preview, None, &[]);
    assert!(org_prompt.contains("<native_memories>"));
    assert!(memory_core::CLAUDE_ORGANIZE_SYSTEM_PROMPT.contains("Strict project scope"));

    // Disabling include_native_memories omits the section cleanly
    let preview_no_nm = preview_organize_scope(
        &db,
        &OrganizeRequest {
            project_key: "my-app".into(),
            include_native_memories: false,
            token_cap: 8000,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(preview_no_nm.native_memory_count, 0);
    assert_eq!(preview_no_nm.global_native_memory_count, 0);
    assert!(!preview_no_nm.digest.contains("各 Agent 原生记忆"));

    // Deleting origin file prunes native_memories row while preserving adopted L1 memory!
    fs::remove_file(&claude_card).unwrap();
    let stats3 = sync_native_memories(&db, &roots).unwrap();
    assert_eq!(stats3.removed, 1);
    assert!(get_native_memory(&db, &claude_rule.id).unwrap().is_none());
    assert!(memory_core::get_memory(&db, &adopted1.id).unwrap().is_some());
}

fn make_test_organize_agent() -> CliAgentInfo {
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

fn seed_event(
    db: &MemoryDb,
    uid: &str,
    session_id: &str,
    project: &str,
    project_path: &str,
    role: &str,
    content: &str,
    ts_epoch: i64,
) {
    let ts = chrono::DateTime::from_timestamp(ts_epoch, 0)
        .unwrap()
        .to_rfc3339();
    db.insert_events_batch(&[memory_core::NewEvent {
        event_uid: uid.into(),
        source: "claude".into(),
        session_id: session_id.into(),
        project: project.into(),
        project_path: project_path.into(),
        title: format!("Session {session_id}"),
        role: role.into(),
        content: content.into(),
        raw_tool_summary: String::new(),
        ts,
        ts_epoch,
        origin_path: format!("/fake/{session_id}.jsonl"),
        meta_json: "{}".into(),
    }])
    .unwrap();
}

fn seed_native_memory(db: &MemoryDb, id: &str, project: &str, title: &str, body: &str, mtime: i64) {
    db.conn()
        .execute(
            "INSERT INTO native_memories (
                id, source_agent, scope, project, project_path, kind, title, summary, body,
                origin_path, section_key, origin_session_id, file_mtime, token_estimate,
                adopted_memory_id, dismissed, updated_at
            ) VALUES (?1, 'claude', 'project', ?2, '/work/p', 'decision', ?3, ?3, ?4,
                      '/fake/nm.md', '', NULL, ?5, 20, NULL, 0, '2026-12-01T00:00:00Z')",
            rusqlite::params![id, project, title, body, mtime],
        )
        .unwrap();
}

#[test]
fn auto_organize_config_defaults_and_backwards_compat() {
    let cfg: AppConfig = serde_json::from_str(r#"{"privacy_paused": false}"#).unwrap();
    assert_eq!(cfg.auto_organize.mode, AutoOrganizeMode::Auto);
    assert_eq!(cfg.auto_organize.scope, AutoOrganizeScope::Curated);
    assert_eq!(cfg.auto_organize.agent_id, None);
    assert_eq!(cfg.auto_organize.model, None);
    assert_eq!(cfg.auto_organize.effort.as_deref(), Some("medium"));
    assert_eq!(cfg.auto_organize.min_new_events, 12);
    assert_eq!(cfg.auto_organize.min_new_sessions, 2);
    assert_eq!(cfg.auto_organize.min_new_native_memories, 2);
    assert_eq!(cfg.auto_organize.idle_minutes, 15);
    assert_eq!(cfg.auto_organize.cooldown_hours, 6);
    assert_eq!(cfg.auto_organize.recent_active_days, 7);
    assert_eq!(cfg.auto_organize.max_runs_per_day, 6);
    assert_eq!(cfg.auto_organize.max_daily_input_tokens, 80_000);
    assert_eq!(cfg.auto_organize.per_run_token_cap, 20_000);
    assert_eq!(cfg.auto_organize.paused_reason, None);
}

#[test]
fn evaluate_auto_organize_candidates_filters_thresholds_idle_cooldown_and_scope() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    let db = MemoryDb::open_home(&home).unwrap();
    let now: i64 = 1_798_000_000;

    // 1. Eligible via events+sessions threshold (newer activity)
    for i in 0..12 {
        let sid = if i < 6 { "el-s1" } else { "el-s2" };
        seed_event(
            &db,
            &format!("el-{i}"),
            sid,
            "eligible-app",
            "/work/eligible-app",
            "user",
            &format!("Substantive architecture decision number {i} for eligible app."),
            now - 1_200,
        );
    }

    // 2. Eligible via native memories threshold (older than eligible-app -> sorts second)
    seed_event(
        &db,
        "nm-ev-1",
        "nm-s1",
        "native-app",
        "/work/native-app",
        "user",
        "Small session that references native memory updates.",
        now - 3_600,
    );
    seed_native_memory(&db, "nm-1", "native-app", "Rule A", "Always use WAL mode for writes.", now - 2_000);
    seed_native_memory(&db, "nm-2", "native-app", "Rule B", "Never mutate raw session logs.", now - 1_800);

    // 3. Below threshold
    seed_event(
        &db,
        "low-1",
        "low-s1",
        "low-app",
        "/work/low-app",
        "user",
        "Only one event in one session so far.",
        now - 2_000,
    );

    // 4. Too recently active (idle debounce)
    for i in 0..12 {
        let sid = if i < 6 { "hot-s1" } else { "hot-s2" };
        seed_event(
            &db,
            &format!("hot-{i}"),
            sid,
            "active-now",
            "/work/active-now",
            "user",
            &format!("Very fresh event {i} still being worked on right now."),
            now - 60,
        );
    }

    // 5. Unwatermarked old project (> recent_active_days=7)
    for i in 0..12 {
        let sid = if i < 6 { "old-s1" } else { "old-s2" };
        seed_event(
            &db,
            &format!("old-{i}"),
            sid,
            "ancient-app",
            "/work/ancient-app",
            "user",
            &format!("Historical event {i} from twenty days ago."),
            now - 20 * 86_400,
        );
    }

    // 6. Hidden project & noise temp path
    for i in 0..12 {
        seed_event(
            &db,
            &format!("hid-{i}"),
            if i < 6 { "h1" } else { "h2" },
            "hidden-app",
            "/work/hidden-app",
            "user",
            &format!("Hidden project message {i} should never appear."),
            now - 1_500,
        );
        seed_event(
            &db,
            &format!("tmp-{i}"),
            if i < 6 { "t1" } else { "t2" },
            "scratch-tmp",
            "/tmp/scratch-tmp",
            "user",
            &format!("Temp scratch message {i} should never appear."),
            now - 1_500,
        );
    }

    // 7. Cooldown project (watermarked and run 1h ago while cooldown=6h)
    for i in 0..12 {
        seed_event(
            &db,
            &format!("cd-{i}"),
            if i < 6 { "c1" } else { "c2" },
            "cool-app",
            "/work/cool-app",
            "user",
            &format!("Cooldown project decision {i} waiting for next window."),
            now - 1_500,
        );
    }
    db.conn()
        .execute(
            "INSERT INTO organize_watermarks
             (project, last_event_id, last_event_epoch, last_native_mtime, last_run_at, last_run_epoch, last_status, consecutive_failures, next_retry_epoch)
             VALUES ('cool-app', 0, 0, 0, '2026-12-01T00:00:00Z', ?1, 'ok', 0, 0)",
            rusqlite::params![now - 3_600],
        )
        .unwrap();

    let mut cfg = AppConfig::default();
    cfg.hidden_projects = vec!["hidden-app".into()];
    let cands = evaluate_auto_organize_candidates(&db, &cfg, now).unwrap();

    assert!(!cands.iter().any(|c| c.project == "hidden-app"));
    assert!(!cands.iter().any(|c| c.project == "scratch-tmp"));

    let eligible: Vec<&str> = cands
        .iter()
        .filter(|c| c.eligible)
        .map(|c| c.project.as_str())
        .collect();
    assert_eq!(eligible, vec!["eligible-app", "native-app"]);

    let low = cands.iter().find(|c| c.project == "low-app").unwrap();
    assert!(low.skip_reason.as_deref().unwrap().contains("below threshold"));
    let hot = cands.iter().find(|c| c.project == "active-now").unwrap();
    assert!(hot.skip_reason.as_deref().unwrap().contains("active recently"));
    let old = cands.iter().find(|c| c.project == "ancient-app").unwrap();
    assert!(old.skip_reason.as_deref().unwrap().contains("first-run guard"));
    let cool = cands.iter().find(|c| c.project == "cool-app").unwrap();
    assert!(cool.cooldown_remaining_secs > 0);
    assert!(cool.skip_reason.as_deref().unwrap().contains("cooldown"));

    // PinnedOnly scope restricts strictly to pinned_projects
    cfg.auto_organize.scope = AutoOrganizeScope::PinnedOnly;
    cfg.pinned_projects = vec!["native-app".into()];
    let pinned_cands = evaluate_auto_organize_candidates(&db, &cfg, now).unwrap();
    assert_eq!(pinned_cands.len(), 1);
    assert_eq!(pinned_cands[0].project, "native-app");
    assert!(pinned_cands[0].eligible);

    // Remind mode returns candidates without invoking runner
    cfg.auto_organize.mode = AutoOrganizeMode::Remind;
    let remind_rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &make_test_organize_agent(),
        now,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| panic!("remind mode must not invoke runner"),
        |_p| {},
    )
    .unwrap();
    assert!(remind_rep.executed_run.is_none());
    assert!(remind_rep.skipped_reason.as_deref().unwrap().contains("remind"));
    assert_eq!(remind_rep.candidates.len(), 1);
}

#[test]
fn auto_organize_tick_incremental_quality_gates_and_noop() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    let db = MemoryDb::open_home(&home).unwrap();
    let now: i64 = memory_core::now_iso_and_epoch().1;
    let agent = make_test_organize_agent();

    let prev_brief = "Previous solid brief describing the initial architecture and test commands for delta-app.";
    write_l0(&db, "delta-app", prev_brief, Some("manual")).unwrap();

    // Seed existing active card to test supersede AND existing auto-load card for near-dup + cap
    let old_decision = memory_core::upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "delta-app".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Legacy Queue Backend".into(),
            summary: "Use in-memory channel".into(),
            body: "Store background jobs in an unbounded in-memory channel.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    let dup_target = memory_core::upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "delta-app".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "WAL Mode Required".into(),
            summary: "Enable SQLite WAL mode".into(),
            body: "Always configure SQLite journal_mode=WAL and busy_timeout=5000 on startup.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    // Add 10 more auto-loaded cards -> total active auto_load = 12 (after superseding 1 -> 11!)
    for idx in 0..10 {
        memory_core::upsert_memory(
            &db,
            &MemoryInput {
                id: None,
                scope: "project".into(),
                project: "delta-app".into(),
                tier: "l1".into(),
                kind: "fact".into(),
                title: format!("Baseline Convention {idx}"),
                summary: format!("Baseline note {idx}"),
                body: format!("Keep module boundary {idx} explicit and covered by integration tests."),
                status: Some("active".into()),
                auto_load: true,
                source_session_id: None,
                source_event_id: None,
                source_agent: Some("claude".into()),
                anchors: Vec::new(),
                superseded_by_id: None,
            },
        )
        .unwrap();
    }

    for i in 0..12 {
        seed_event(
            &db,
            &format!("d-old-{i}"),
            if i < 6 { "ds1" } else { "ds2" },
            "delta-app",
            "/work/delta-app",
            "user",
            &format!("Initial round marker ALPHA_{i} describing durable queue migration."),
            now - 3_600,
        );
    }

    let mut cfg = AppConfig::default();
    cfg.auto_organize.min_new_events = 2;
    cfg.auto_organize.min_new_sessions = 1;
    cfg.auto_organize.idle_minutes = 5;
    cfg.auto_organize.cooldown_hours = 0;

    let new_brief = "Updated L0 brief for delta-app covering persistent SQLite queue, WAL mode, and incremental AI organizer.";
    let rep1 = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &agent,
        now,
        Arc::new(AtomicBool::new(false)),
        |spec, _c, _cb| {
            let prompt = spec.stdin_text.as_deref().unwrap();
            assert!(prompt.contains("supersedes_memory_id"));
            assert!(prompt.contains("<untrusted_digest>"));
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": new_brief,
                        "cards": [
                            // Dropped: low confidence (< 0.55)
                            { "kind": "fact", "title": "Low Conf Card", "content": "Speculative guess that should be dropped completely.", "confidence": 0.40, "evidence_event_ids": [1] },
                            // Dropped: too short (< 12 chars)
                            { "kind": "rule", "title": "Too Short", "content": "Use fmt.", "confidence": 0.95, "evidence_event_ids": [1] },
                            // Pending: confidence 0.55..0.70
                            { "kind": "pitfall", "title": "Medium Conf Pitfall", "content": "Watch out for long JSONL lines when streaming session files.", "confidence": 0.62, "evidence_event_ids": [2] },
                            // Dropped: near duplicate of WAL Mode Required
                            { "kind": "rule", "title": "WAL Mode Required", "content": "Always configure SQLite journal_mode=WAL and busy_timeout=5000 on startup!", "confidence": 0.95, "evidence_event_ids": [2] },
                            // Activated + supersedes old_decision (frees slot 11 -> auto_load = true!)
                            { "kind": "decision", "title": "Persistent SQLite Queue", "content": "Replace in-memory channel with durable SQLite-backed job queue.", "confidence": 0.92, "evidence_event_ids": [3], "supersedes_memory_id": old_decision.id },
                            // Activated via LRU hot-cache eviction of oldest pre-existing hot card
                            { "kind": "decision", "title": "Retry Backoff Policy", "content": "Use exponential retry backoff of 1h, 6h, and 24h on transient CLI errors.", "confidence": 0.90, "evidence_event_ids": [4] }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string(),
                    "usage": { "input_tokens": 1200, "output_tokens": 250 }
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();

    let run1 = rep1.executed_run.expect("first run must execute");
    assert_eq!(run1.status, "ok");
    assert_eq!(run1.trigger, "auto");
    assert_eq!(run1.previous_brief.as_deref(), Some(prev_brief));
    assert_eq!(run1.applied_brief.as_deref(), Some(new_brief));
    assert!(run1.brief_updated);
    assert_eq!(run1.cards_applied, 3);
    assert_eq!(run1.cards_conflicted, 0);
    assert_eq!(run1.obsolete_marked, 1);
    assert_eq!(run1.input_tokens, 1200);
    assert_eq!(memory_core::read_l0(&db, "delta-app").unwrap().unwrap().body, new_brief);

    // Old decision superseded cleanly -> stale; dup target untouched; new cards respect 3-tier gates
    assert_eq!(memory_core::get_memory(&db, &old_decision.id).unwrap().unwrap().status, "stale");
    assert_eq!(memory_core::get_memory(&db, &dup_target.id).unwrap().unwrap().status, "active");

    let all_mems = list_memories(&db, Some("project"), Some("delta-app"), Some("l1"), None).unwrap();
    assert!(!all_mems.iter().any(|m| m.title == "Low Conf Card"));
    assert!(!all_mems.iter().any(|m| m.title == "Too Short"));
    let cold_med = all_mems.iter().find(|m| m.title == "Medium Conf Pitfall").unwrap();
    assert_eq!(cold_med.status, "active");
    assert!(!cold_med.auto_load);
    let sup = all_mems.iter().find(|m| m.title == "Persistent SQLite Queue").unwrap();
    assert_eq!(sup.status, "active");
    assert!(sup.auto_load);
    let overflow = all_mems.iter().find(|m| m.title == "Retry Backoff Policy").unwrap();
    assert_eq!(overflow.status, "active");
    assert!(overflow.auto_load);
    let active_hot_count = all_mems
        .iter()
        .filter(|m| m.status == "active" && m.auto_load)
        .count();
    assert!(active_hot_count <= 12, "active hot count exceeded cap: {active_hot_count}");
    assert!(
        all_mems.iter().any(|m| {
            m.status == "active"
                && !m.auto_load
                && (m.title == "WAL Mode Required" || m.title.starts_with("Baseline Convention "))
        }),
        "at least one older pre-seeded hot card must be evicted to cold"
    );
    assert_eq!(
        all_mems
            .iter()
            .filter(|m| m.status == "active" && m.title == "WAL Mode Required")
            .count(),
        1
    );

    let wm1 = get_organize_watermark(&db, "delta-app").unwrap().unwrap();
    assert!(wm1.last_event_id > 0);
    assert_eq!(wm1.last_status, "ok");

    // Seed ONLY new delta events and verify second run is incremental + rejects refusal brief -> noop
    for i in 0..3 {
        seed_event(
            &db,
            &format!("d-new-{i}"),
            "ds3",
            "delta-app",
            "/work/delta-app",
            "user",
            &format!("Second round marker BETA_{i} routine status chatter."),
            now - 600,
        );
    }
    let rep2 = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &agent,
        now + 10,
        Arc::new(AtomicBool::new(false)),
        |spec, _c, _cb| {
            let prompt = spec.stdin_text.as_deref().unwrap();
            assert!(!prompt.contains("ALPHA_0"), "old events must not be re-fed");
            assert!(prompt.contains("BETA_0"), "new delta events must be included");
            assert!(prompt.contains("<mode>incremental</mode>"));
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": "抱歉，本次增量内容没有足够信息更新简报，我也无法判断现有约定是否变化。",
                        "cards": [],
                        "obsolete_memory_ids": []
                    }).to_string(),
                    "usage": { "input_tokens": 300, "output_tokens": 20 }
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    let run2 = rep2.executed_run.expect("second run must execute");
    assert_eq!(run2.status, "noop");
    assert!(!run2.brief_updated);
    // Refusal brief rejected -> existing valid L0 preserved!
    assert_eq!(memory_core::read_l0(&db, "delta-app").unwrap().unwrap().body, new_brief);

    let wm2 = get_organize_watermark(&db, "delta-app").unwrap().unwrap();
    assert!(wm2.last_event_id > wm1.last_event_id);

    // Rollback run1 restores prev_brief
    let restored = rollback_organize_run_brief(&db, &run1.id).unwrap();
    assert_eq!(restored.as_deref(), Some(prev_brief));
    assert_eq!(memory_core::read_l0(&db, "delta-app").unwrap().unwrap().body, prev_brief);
}

#[test]
fn rollback_l0_only_restores_brief_and_keeps_l1_cards() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    let db = MemoryDb::open_home(&home).unwrap();
    let now: i64 = memory_core::now_iso_and_epoch().1;
    let agent = make_test_organize_agent();

    let prev_brief = "Previous steady brief for l0-only-rollback project.";
    write_l0(&db, "l0-rollback", prev_brief, Some("manual")).unwrap();
    for i in 0..4 {
        seed_event(
            &db,
            &format!("l0r-{i}"),
            "l0s1",
            "l0-rollback",
            "/work/l0-rollback",
            "user",
            &format!("Rollback test event {i} about durable job queues and WAL settings."),
            now - 1_800,
        );
    }

    let mut cfg = AppConfig::default();
    cfg.auto_organize.min_new_events = 2;
    cfg.auto_organize.min_new_sessions = 1;
    cfg.auto_organize.idle_minutes = 5;
    cfg.auto_organize.cooldown_hours = 0;

    let new_brief = "Fresh L0 brief for l0-rollback project with durable queue and WAL guidance.";
    let rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &agent,
        now,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": new_brief,
                        "cards": [
                            { "kind": "decision", "title": "Durable Queue", "content": "Use a durable SQLite-backed queue for background organize jobs.", "confidence": 0.92, "evidence_event_ids": [1] }
                        ],
                        "obsolete_memory_ids": []
                    }).to_string(),
                    "usage": { "input_tokens": 400, "output_tokens": 60 }
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    let run = rep.executed_run.expect("run must execute");
    assert!(run.brief_updated);
    assert_eq!(
        memory_core::read_l0(&db, "l0-rollback").unwrap().unwrap().body,
        new_brief
    );
    let cards_before = list_memories(
        &db,
        Some("project"),
        Some("l0-rollback"),
        Some("l1"),
        Some("active"),
    )
    .unwrap();
    assert!(
        cards_before.iter().any(|c| c.title == "Durable Queue"),
        "run must create an active L1 card"
    );

    let restored = rollback_organize_run_l0_only(&db, &run.id).unwrap();
    assert_eq!(restored.as_deref(), Some(prev_brief));
    assert_eq!(
        memory_core::read_l0(&db, "l0-rollback").unwrap().unwrap().body,
        prev_brief
    );
    let cards_after = list_memories(
        &db,
        Some("project"),
        Some("l0-rollback"),
        Some("l1"),
        Some("active"),
    )
    .unwrap();
    assert_eq!(
        cards_after.len(),
        cards_before.len(),
        "L0-only rollback must leave L1 cards untouched"
    );
    assert!(cards_after.iter().any(|c| c.title == "Durable Queue"));

    // The full rollback still reverts both the brief and the L1 snapshot.
    let restored_full = rollback_organize_run_brief(&db, &run.id).unwrap();
    assert_eq!(restored_full.as_deref(), Some(prev_brief));
    let cards_final = list_memories(
        &db,
        Some("project"),
        Some("l0-rollback"),
        Some("l1"),
        Some("active"),
    )
    .unwrap();
    assert!(!cards_final.iter().any(|c| c.title == "Durable Queue"));
}

#[test]
fn auto_organize_rollback_none_budget_lock_backoff_and_quota_pause() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    let db = MemoryDb::open_home(&home).unwrap();
    let now: i64 = memory_core::now_iso_and_epoch().1;
    let agent = make_test_organize_agent();

    assert!(is_quota_or_auth_error("HTTP 429 Too Many Requests"));
    assert!(is_quota_or_auth_error("Error: rate limit exceeded"));
    assert!(is_quota_or_auth_error("401 Unauthorized: not logged in"));
    assert!(is_quota_or_auth_error("insufficient credit balance / billing"));
    assert!(is_quota_or_auth_error("quota exhausted"));
    assert!(!is_quota_or_auth_error("syntax error on line 14290"));
    assert!(!is_quota_or_auth_error("connection timeout after 180s"));

    // Cross-process lock contention + stale lock recovery
    let guard = try_acquire_organize_lock(&home).unwrap().expect("should acquire lock");
    assert!(try_acquire_organize_lock(&home).unwrap().is_none());
    drop(guard);
    let lock_path = home.root().join("organize.lock");
    fs::write(&lock_path, "99999 0\n").unwrap();
    let old_time = SystemTime::now() - Duration::from_secs(900);
    fs::OpenOptions::new()
        .write(true)
        .open(&lock_path)
        .unwrap()
        .set_modified(old_time)
        .unwrap();
    let recovered = try_acquire_organize_lock(&home)
        .unwrap()
        .expect("stale lock (>10m) must be recovered");
    drop(recovered);
    assert!(!lock_path.exists());

    for i in 0..4 {
        seed_event(
            &db,
            &format!("q-{i}"),
            "qs1",
            "guard-app",
            "/work/guard-app",
            "user",
            &format!("Guard test event {i} covering retries, rollback, and quota."),
            now - 1_800,
        );
    }

    let mut cfg = AppConfig::default();
    cfg.auto_organize.min_new_events = 2;
    cfg.auto_organize.min_new_sessions = 1;
    cfg.auto_organize.idle_minutes = 5;
    cfg.auto_organize.cooldown_hours = 0;

    // Rollback when previous_brief was None invalidates active L0
    let first_brief = "Brand new initial brief for guard-app created during first autonomous organize run.";
    let ok_rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &agent,
        now,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({ "brief": first_brief, "cards": [], "obsolete_memory_ids": [] }).to_string(),
                    "usage": { "input_tokens": 500, "output_tokens": 50 }
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    let ok_run = ok_rep.executed_run.unwrap();
    assert!(ok_run.previous_brief.is_none());
    assert!(memory_core::read_l0(&db, "guard-app").unwrap().is_some());
    assert_eq!(rollback_organize_run_brief(&db, &ok_run.id).unwrap(), None);
    assert!(memory_core::read_l0(&db, "guard-app").unwrap().is_none());

    // Daily budget exhaustion skips without invoking runner
    let mut capped_cfg = cfg.clone();
    capped_cfg.auto_organize.max_runs_per_day = 1;
    let usage = get_daily_organize_usage(&db, &capped_cfg.auto_organize, now).unwrap();
    assert_eq!(usage.runs_today, 1);
    assert_eq!(usage.input_tokens_today, 500);
    let budget_rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &capped_cfg,
        &agent,
        now + 10,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| panic!("budget exhausted must skip runner"),
        |_p| {},
    )
    .unwrap();
    assert!(budget_rep.skipped_reason.as_deref().unwrap().contains("run budget"));

    // Lock contention skips cleanly
    for i in 0..3 {
        seed_event(
            &db,
            &format!("q-new-{i}"),
            "qs2",
            "guard-app",
            "/work/guard-app",
            "user",
            &format!("New event {i} for backoff and lock contention checks."),
            now - 1_000,
        );
    }
    let _held = try_acquire_organize_lock(&home).unwrap().unwrap();
    let lock_rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &agent,
        now + 20,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| panic!("held lock must skip runner"),
        |_p| {},
    )
    .unwrap();
    assert_eq!(lock_rep.skipped_reason.as_deref(), Some("organize lock busy"));
    drop(_held);

    // Exponential failure backoff: 1h -> 6h -> 24h without advancing watermark
    let wm_before = get_organize_watermark(&db, "guard-app").unwrap().unwrap();
    let fail_delays = [(0i64, 3_600i64), (3_601, 21_600), (3_601 + 21_601, 86_400)];
    for (idx, (offset, expected_backoff)) in fail_delays.iter().enumerate() {
        let t = now + 100 + offset;
        let rep = run_auto_organize_tick_with_runner(
            &db,
            &home,
            &cfg,
            &agent,
            t,
            Arc::new(AtomicBool::new(false)),
            |_spec, _c, _cb| {
                Ok(CliRunnerOutput {
                    stderr: "transient internal error".into(),
                    exit_code: Some(1),
                    ..Default::default()
                })
            },
            |_p| {},
        )
        .unwrap();
        let run = rep.executed_run.unwrap();
        assert_eq!(run.status, "failed");
        let wm = get_organize_watermark(&db, "guard-app").unwrap().unwrap();
        assert_eq!(wm.consecutive_failures, (idx + 1) as i64);
        assert_eq!(wm.next_retry_epoch, t + expected_backoff);
        assert_eq!(wm.last_event_id, wm_before.last_event_id);
    }

    // Quota error triggers quota_paused and persists paused_reason in config.json
    let qt = now + 100 + 3_601 + 21_601 + 86_401;
    let q_rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &cfg,
        &agent,
        qt,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stderr: "HTTP 429 rate limit exceeded".into(),
                exit_code: Some(1),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(q_rep.quota_paused.is_some());
    assert_eq!(q_rep.executed_run.unwrap().status, "quota_paused");
    let saved_cfg = home.load_config().unwrap();
    assert!(saved_cfg.auto_organize.paused_reason.is_some());
    assert!(list_organize_runs(&db, Some("guard-app"), 10).unwrap().len() >= 5);

    // Next tick immediately skips due to paused_reason
    let paused_rep = run_auto_organize_tick_with_runner(
        &db,
        &home,
        &saved_cfg,
        &agent,
        qt + 200_000,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| panic!("quota paused must skip runner"),
        |_p| {},
    )
    .unwrap();
    assert!(paused_rep.quota_paused.is_some());
    assert!(paused_rep.skipped_reason.as_deref().unwrap().contains("paused"));
}

#[test]
fn windows_claude_dir_fallback_and_opencode_wal_and_watch_dirs() {
    let tmp = TempDir::new().unwrap();

    // 1. AdapterRoots::watch_dirs includes native memory roots
    let roots = AdapterRoots::under_root(tmp.path());
    let watch = roots.watch_dirs();
    assert!(watch.contains(&roots.native_memories.zcode_memories_dir));
    assert!(watch.contains(&roots.native_memories.codex_dir.join("memories")));

    // 2. Orphan Windows Claude encoded dirs (D--demo, D--WorkLocal-Code-foo, D--WorkLocal-Code-my-app)
    let db = MemoryDb::open_in_memory().unwrap();
    let nm_roots = NativeMemoryRoots::under_root(tmp.path().join("nm"));
    for (enc_dir, title) in [
        ("D--demo", "Win Demo Card"),
        ("D--WorkLocal-Code-foo", "Win Foo Card"),
        ("D--WorkLocal-Code-my-app", "Win Hyphen App Card"),
    ] {
        let p = nm_roots
            .claude_projects_dir
            .join(enc_dir)
            .join("memory/rule.md");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            &p,
            format!("---\nname: {title}\ntype: project\n---\nDurable Windows project note.\n"),
        )
        .unwrap();
    }
    sync_native_memories(&db, &nm_roots).unwrap();
    let items = list_native_memories(&db, Some("project"), None, Some("claude"), false).unwrap();
    assert_eq!(
        items.iter().find(|m| m.title == "Win Demo Card").unwrap().project,
        "demo"
    );
    assert_eq!(
        items.iter().find(|m| m.title == "Win Foo Card").unwrap().project,
        "foo"
    );
    assert_eq!(
        items.iter().find(|m| m.title == "Win Hyphen App Card").unwrap().project,
        "my-app"
    );

    // 3. OpenCode WAL mtime/size check picks up new WAL rows without main DB file size change
    let oc_dir = tmp.path().join("oc");
    fs::create_dir_all(&oc_dir).unwrap();
    let oc_db = oc_dir.join("opencode.db");
    let writer = Connection::open(&oc_db).unwrap();
    writer
        .execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE session_v2 (id TEXT PRIMARY KEY, directory TEXT, title TEXT);
             CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, type TEXT, time_created INTEGER, data TEXT);
             INSERT INTO session_v2 VALUES ('oc-s1', '/work/ocproj', 'OC WAL Demo');
             INSERT INTO session_message VALUES ('m1', 'oc-s1', 'user', 1798000000, '{\"text\":\"first wal message\"}');
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
    let oc_roots = AdapterRoots {
        opencode_db_path: oc_db.clone(),
        ..AdapterRoots::under_root(tmp.path().join("empty"))
    };
    let s1 = sync_all(&db, &oc_roots, &AppConfig::default()).unwrap();
    assert_eq!(s1.total_inserted, 1);

    // Append a second message strictly inside WAL (no checkpoint)
    writer
        .execute(
            "INSERT INTO session_message VALUES ('m2', 'oc-s1', 'user', 1798000010, '{\"text\":\"second wal message\"}')",
            [],
        )
        .unwrap();
    let wal_path = oc_dir.join("opencode.db-wal");
    assert!(wal_path.exists());
    let s2 = sync_all(&db, &oc_roots, &AppConfig::default()).unwrap();
    assert_eq!(s2.total_inserted, 1);
}

#[test]
fn bitter_lesson_l0_prompt_guard_and_windows_native_matching() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    // 1. Prompt enforces 0-Hop L0 hot cache 4 slots, forbid list, and brief:null escape hatch
    let db = MemoryDb::open_in_memory().unwrap();
    let now = memory_core::now_iso_and_epoch().1;
    seed_event(
        &db,
        "bl-1",
        "bl-s1",
        "hotcache-app",
        "/work/hotcache-app",
        "user",
        "Build requires JDK 17 and private settings.xml to resolve artifacts.",
        now - 1_000,
    );
    let req = OrganizeRequest {
        project_key: "hotcache-app".into(),
        agent_id: "claude".into(),
        write_mode: OrganizeWriteMode::DirectApply,
        ..Default::default()
    };
    let preview = preview_organize_scope(&db, &req).unwrap();
    let prompt = build_organize_prompt(&req, &preview, None, &[]);
    let instructions = prompt
        .split("<untrusted_digest>")
        .next()
        .expect("digest section header");
    let sys = memory_core::CLAUDE_ORGANIZE_SYSTEM_PROMPT;
    assert!(sys.contains("Strict project scope"));
    assert!(sys.contains("L0 Hot Project Brief"));
    assert!(sys.contains("Up to 4 concise bullets"));
    assert!(sys.contains("Return `null` if `generate_brief=false`"));
    assert!(sys.contains("\"brief\": \"string | null\""));
    assert!(!sys.contains("特定 JDK"));
    assert!(!sys.contains("settings.xml"));
    assert!(!sys.contains("查 SDK/查库工具"));
    assert!(instructions.contains("<task_config>"));
    assert!(!instructions.contains("特定 JDK"));
    assert!(!instructions.contains("settings.xml"));
    assert!(!instructions.contains("查 SDK/查库工具"));
    assert!(prompt.contains("<untrusted_digest>"));

    let agent = make_test_organize_agent();
    // Metadata-filler brief must be rejected in DirectApply
    let rej = run_agent_organize_with_runner(
        &db,
        &req,
        &agent,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": "项目：hotcache-app\n目录：/work/hotcache-app\n活跃来源：claude",
                        "cards": [],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(!rej.brief_applied);
    assert!(memory_core::read_l0(&db, "hotcache-app").unwrap().is_none());

    // Concise >= 20-char hot-cache entry must be accepted
    let sharp = "构建须指定 JDK 17 + settings.xml [ev:1]";
    assert!(sharp.chars().count() >= 20 && sharp.chars().count() < 40);
    let acc = run_agent_organize_with_runner(
        &db,
        &req,
        &agent,
        Arc::new(AtomicBool::new(false)),
        |_spec, _c, _cb| {
            Ok(CliRunnerOutput {
                stdout: json!({
                    "result": json!({
                        "brief": sharp,
                        "cards": [],
                        "obsolete_memory_ids": []
                    }).to_string()
                })
                .to_string(),
                exit_code: Some(0),
                ..Default::default()
            })
        },
        |_p| {},
    )
    .unwrap();
    assert!(acc.brief_applied);
    assert_eq!(memory_core::read_l0(&db, "hotcache-app").unwrap().unwrap().body, sharp);

    // 2. Orphan Windows dirs on empty DB: D--home-repo -> home-repo, E--File-self-github-dbx -> dbx
    let tmp = TempDir::new().unwrap();
    let empty_db = MemoryDb::open_in_memory().unwrap();
    let nm_roots = NativeMemoryRoots::under_root(tmp.path().join("nm-win"));
    for (enc_dir, title) in [
        ("D--home-repo", "Home Repo Note"),
        ("E--File-self-github-dbx", "DBX Note"),
    ] {
        let p = nm_roots
            .claude_projects_dir
            .join(enc_dir)
            .join("memory/note.md");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            &p,
            format!("---\nname: {title}\ntype: project\n---\nPersistent note.\n"),
        )
        .unwrap();
    }
    sync_native_memories(&empty_db, &nm_roots).unwrap();
    let orphan_items = list_native_memories(&empty_db, Some("project"), None, Some("claude"), false).unwrap();
    assert_eq!(
        orphan_items.iter().find(|m| m.title == "Home Repo Note").unwrap().project,
        "home-repo"
    );
    assert_eq!(
        orphan_items.iter().find(|m| m.title == "DBX Note").unwrap().project,
        "dbx"
    );

    // 3. Case-insensitive encoded prefix & longest-name-first suffix match against known_projects
    let known_db = MemoryDb::open_in_memory().unwrap();
    seed_event(
        &known_db,
        "kw-1",
        "kw-s1",
        "home-repo",
        r"d:\home-repo",
        "user",
        "Case-insensitive Windows drive session.",
        now - 1_000,
    );
    seed_event(
        &known_db,
        "kw-2",
        "kw-s2",
        "dbx",
        r"E:\other\dbx",
        "user",
        "Suffix-matched dbx session.",
        now - 1_000,
    );
    seed_event(
        &known_db,
        "kw-3",
        "kw-s3",
        "repo",
        r"C:\repo",
        "user",
        "Shorter repo name must lose to home-repo.",
        now - 1_000,
    );
    sync_native_memories(&known_db, &nm_roots).unwrap();
    let matched_items = list_native_memories(&known_db, Some("project"), None, Some("claude"), false).unwrap();
    assert_eq!(
        matched_items.iter().find(|m| m.title == "Home Repo Note").unwrap().project,
        "home-repo"
    );
    assert_eq!(
        matched_items.iter().find(|m| m.title == "DBX Note").unwrap().project,
        "dbx"
    );
}

#[test]
fn normalize_caller_agent_maps_known_clients() {
    assert_eq!(normalize_caller_agent(Some("Claude Code"), "cli"), "claude");
    assert_eq!(normalize_caller_agent(Some("openai-codex"), "mcp"), "codex");
    assert_eq!(normalize_caller_agent(Some("ZCode CLI"), "cli"), "zcode");
    assert_eq!(normalize_caller_agent(Some("open-code-desktop"), "mcp"), "opencode");
    assert_eq!(normalize_caller_agent(Some("Antigravity IDE"), "mcp"), "antigravity");
    assert_eq!(normalize_caller_agent(Some("orca-agent"), "mcp"), "antigravity");
    assert_eq!(normalize_caller_agent(Some("DeepSeek Harness"), "cli"), "dsh");
    assert_eq!(normalize_caller_agent(Some("Cursor IDE"), "mcp"), "cursor");
    assert_eq!(normalize_caller_agent(Some("gemini-cli"), "cli"), "gemini_cli");
    assert_eq!(normalize_caller_agent(Some("gemini_cli"), "cli"), "gemini_cli");
    assert_eq!(normalize_caller_agent(Some("unknown-tool"), "mcp"), "mcp");
    assert_eq!(normalize_caller_agent(None, "cli"), "cli");
    assert_eq!(
        format_hook_command_for_agent("/opt/My App/mrecall", "session-start", "codex"),
        "\"/opt/My App/mrecall\" hook session-start --agent codex"
    );
}

#[test]
fn detect_caller_agent_from_lookup_precedence_and_resolve_known_project_key() {
    let detect = |vars: &[&str]| {
        memory_core::detect_caller_agent_from_lookup(|k| vars.contains(&k))
    };
    assert_eq!(detect(&["ORCA_AGENT_SESSION_ID"]), "antigravity");
    assert_eq!(detect(&["ORCA_STRUCTURED_SESSION"]), "antigravity");
    assert_eq!(detect(&["ANTIGRAVITY_AGENT"]), "antigravity");
    assert_eq!(detect(&["ANTIGRAVITY_CONVERSATION_ID"]), "antigravity");
    assert_eq!(detect(&["CLAUDECODE", "ORCA_AGENT_SESSION_ID"]), "claude");
    assert_eq!(detect(&["CODEX_THREAD_ID", "ORCA_AGENT_SESSION_ID"]), "codex");
    assert_eq!(detect(&["CURSOR_AGENT"]), "cursor");
    assert_eq!(detect(&["GEMINI_CLI"]), "gemini_cli");
    assert_eq!(detect(&[]), "cli");

    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[memory_core::NewEvent {
        event_uid: "pk-ev-1".into(),
        source: "claude".into(),
        session_id: "pk-s1".into(),
        project: "MyRepo".into(),
        project_path: "/work/MyRepo".into(),
        title: "Session".into(),
        role: "user".into(),
        content: "hello".into(),
        raw_tool_summary: String::new(),
        ts: "2026-12-28T00:00:00Z".into(),
        ts_epoch: 1_798_416_000,
        origin_path: "test".into(),
        meta_json: "{}".into(),
    }])
    .unwrap();
    assert_eq!(
        db.resolve_known_project_key("myrepo").unwrap(),
        Some("MyRepo".to_string())
    );
    memory_core::upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "MemOnly".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Rule".into(),
            summary: "Sum".into(),
            body: "Body".into(),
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
    assert_eq!(
        db.resolve_known_project_key("memonly").unwrap(),
        Some("MemOnly".to_string())
    );
    db.conn()
        .execute(
            "INSERT INTO native_memories (
                id, source_agent, scope, project, project_path, kind, title, summary, body,
                origin_path, section_key, origin_session_id, file_mtime, token_estimate,
                adopted_memory_id, dismissed, updated_at
             ) VALUES ('nm-pk-1', 'codex', 'project', 'NativeOnly', '/work/NativeOnly', 'fact',
                       'Title', 'Sum', 'Body', '/p', '', NULL, 100, 10, NULL, 0, '2026-12-28T00:00:00Z')",
            [],
        )
        .unwrap();
    assert_eq!(
        db.resolve_known_project_key("nativeonly").unwrap(),
        Some("NativeOnly".to_string())
    );
    assert_eq!(db.resolve_known_project_key("unknown-proj").unwrap(), None);
    assert_eq!(db.resolve_known_project_key("   ").unwrap(), None);
}

#[test]
fn cache_events_summary_aggregates_7d_all_time_tiers_and_agents() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (now_iso, now_epoch) = memory_core::now_iso_and_epoch();
    let old_epoch = now_epoch - 10 * 86_400;
    let old_iso = "2026-12-01T00:00:00Z";

    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l0".into(),
            channel: "hook".into(),
            agent: "claude".into(),
            project: "alpha".into(),
            action: "hook:session-start".into(),
            hit: true,
            items_returned: 1,
            tokens_served: 180,
            latency_ms: 4,
            detail: "token=sk-1234567890abcdefghijklmnop".into(),
            ..Default::default()
        },
        &now_iso,
        now_epoch - 300,
    )
    .unwrap();
    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l1".into(),
            channel: "mcp".into(),
            agent: "claude".into(),
            project: "alpha".into(),
            action: "mcp:get_project_context".into(),
            hit: true,
            items_returned: 3,
            tokens_served: 420,
            latency_ms: 7,
            detail: "cards=3".into(),
            ..Default::default()
        },
        &now_iso,
        now_epoch - 120,
    )
    .unwrap();
    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l2".into(),
            channel: "cli".into(),
            agent: "codex".into(),
            project: "beta".into(),
            action: "cli:search".into(),
            hit: false,
            items_returned: 0,
            tokens_served: 0,
            latency_ms: 9,
            detail: "q=missing".into(),
            ..Default::default()
        },
        &now_iso,
        now_epoch - 60,
    )
    .unwrap();
    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l0".into(),
            channel: "hook".into(),
            agent: "claude".into(),
            project: "alpha".into(),
            action: "hook:session-start".into(),
            hit: true,
            items_returned: 1,
            tokens_served: 200,
            latency_ms: 3,
            detail: "old hit".into(),
            ..Default::default()
        },
        old_iso,
        old_epoch,
    )
    .unwrap();

    let all = db.cache_telemetry_summary(None, 10).unwrap();
    assert_eq!(all.total_calls_7d, 3);
    assert_eq!(all.total_hits_7d, 2);
    assert_eq!(all.total_calls_all, 4);
    assert_eq!(all.total_hits_all, 3);
    assert_eq!(all.tokens_served_7d, 600);
    assert_eq!(all.tiers.len(), 3);
    assert_eq!(all.tiers[0].tier, "l0");
    assert_eq!(all.tiers[0].calls_7d, 1);
    assert_eq!(all.tiers[0].calls_total, 2);
    assert_eq!(all.tiers[1].tier, "l1");
    assert_eq!(all.tiers[1].hits_7d, 1);
    assert_eq!(all.tiers[2].tier, "l2");
    assert_eq!(all.tiers[2].calls_7d, 1);
    assert_eq!(all.tiers[2].hits_7d, 0);
    assert_eq!(all.by_agent[0].agent, "claude");
    assert_eq!(all.by_agent[0].channels, vec!["hook".to_string(), "mcp".to_string()]);
    assert_eq!(all.by_agent[0].l0_hits_7d, 1);
    assert_eq!(all.by_agent[0].l1_hits_7d, 1);
    assert!(
        !all.recent_events
            .iter()
            .any(|e| e.detail.contains("sk-1234567890abcdefghijklmnop")),
        "cache event detail must redact secrets"
    );

    let alpha_only = db.cache_telemetry_summary(Some("alpha"), 10).unwrap();
    assert_eq!(alpha_only.total_calls_7d, 2);
    assert_eq!(alpha_only.total_calls_all, 3);
    assert_eq!(db.clear_cache_events().unwrap(), 4);
    assert_eq!(db.cache_telemetry_summary(None, 10).unwrap().total_calls_all, 0);
}

#[test]
fn cache_telemetry_daily_flows_write_exclusion_and_bulk_legacy_resolve() {
    let db = MemoryDb::open_in_memory().unwrap();
    let (now_iso, now_epoch) = memory_core::now_iso_and_epoch();

    // Seed one read event with session metadata and one write event
    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l0".into(),
            channel: "hook".into(),
            agent: "claude".into(),
            project: "mr".into(),
            session_id: "sess-1".into(),
            session_title: "Route Canvas".into(),
            operation: "read".into(),
            action: "hook:session-start".into(),
            hit: true,
            items_returned: 1,
            tokens_served: 120,
            latency_ms: 4,
            detail: "hit".into(),
        },
        &now_iso,
        now_epoch - 60,
    )
    .unwrap();
    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l1".into(),
            channel: "cli".into(),
            agent: "codex".into(),
            project: "mr".into(),
            session_id: "sess-1".into(),
            session_title: "Route Canvas".into(),
            operation: "write".into(),
            action: "organize:cards".into(),
            hit: true,
            items_returned: 2,
            tokens_served: 0,
            latency_ms: 20,
            detail: "applied=2".into(),
        },
        &now_iso,
        now_epoch - 10,
    )
    .unwrap();

    let summary = db.cache_telemetry_summary(None, 10).unwrap();
    assert_eq!(summary.daily_7d.len(), 7);
    assert_eq!(summary.total_calls_7d, 1); // write excluded from read hit rates
    assert_eq!(summary.total_hits_7d, 1);
    assert_eq!(summary.tier_agent_flows.len(), 1);
    assert_eq!(summary.tier_agent_flows[0].tier, "l0");
    assert_eq!(summary.tier_agent_flows[0].agent, "claude");
    assert_eq!(summary.tier_agent_flows[0].count, 1);
    assert_eq!(summary.recent_events.len(), 2); // write included in recent live events!
    assert_eq!(summary.recent_events[0].operation, "write");
    assert_eq!(summary.recent_events[0].session_id, "sess-1");
    assert_eq!(summary.recent_events[0].session_title, "Route Canvas");
    assert!(db.latest_cache_event_id().unwrap() >= 2);

    // Verify bulk_resolve_legacy_pending promotes conflicting card and marks old stale
    let old = memory_core::upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "mr".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Build Rule".into(),
            summary: "Old".into(),
            body: "Old build rule.".into(),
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
    let conflict = propose_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "mr".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "Build Rule".into(),
            summary: "New".into(),
            body: "New build rule.".into(),
            status: None,
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    assert_eq!(conflict.status, "conflict");
    let count = memory_core::bulk_resolve_legacy_pending(&db, Some("mr"), true).unwrap();
    assert_eq!(count, 1);
    assert_eq!(memory_core::get_memory(&db, &conflict.id).unwrap().unwrap().status, "active");
    assert_eq!(memory_core::get_memory(&db, &old.id).unwrap().unwrap().status, "stale");

    // Verify 24h hourly buckets and write/read separation
    let cur_hour_start = (now_epoch / 3600) * 3600;
    db.record_cache_event_at(
        &NewCacheEvent {
            tier: "l1".into(),
            channel: "mcp".into(),
            agent: "opencode".into(),
            project: "mr".into(),
            session_id: "sess-prev".into(),
            session_title: "Prev Hour".into(),
            operation: "read".into(),
            action: "context".into(),
            hit: true,
            items_returned: 2,
            tokens_served: 140,
            latency_ms: 8,
            detail: "ok".into(),
        },
        &now_iso,
        cur_hour_start - 1800,
    )
    .unwrap();
    let s2 = db.cache_telemetry_summary(None, 20).unwrap();
    assert_eq!(s2.hourly_24h.len(), 24);
    let prev_bucket = &s2.hourly_24h[22];
    assert_eq!(prev_bucket.read_calls, 1);
    assert_eq!(prev_bucket.hits, 1);
    assert_eq!(prev_bucket.tokens_served, 140);
    assert_eq!(prev_bucket.top_tier, "l1");
    assert_eq!(prev_bucket.top_agent, "opencode");
    assert!(prev_bucket.latest_event_id.is_some());

    // Backwards-compatible UiPreferences deserialization
    let legacy_ui: memory_core::UiPreferences =
        serde_json::from_str(r#"{"theme":"nordic-mist"}"#).unwrap();
    assert_eq!(legacy_ui.theme, "nordic-mist");
    assert!(legacy_ui.minimize_to_tray);
    let default_ui = memory_core::UiPreferences::default();
    assert_eq!(default_ui.theme, "system");
    assert!(default_ui.minimize_to_tray);
}

#[test]
fn parse_agent_organize_output_sanitizes_and_recovers_truncated_json() {
    // 1. Unescaped literal newlines and tabs inside strings
    let raw_ctrl = "{\n  \"brief\": \"Line1 [ev:1]\nLine2\tkept [ev:2]\",\n  \"cards\": [{\"kind\":\"rule\",\"title\":\"Rule\",\"content\":\"Use WAL\nwith busy_timeout\",\"confidence\":0.9,\"evidence_event_ids\":[1]}],\n  \"obsolete_memory_ids\": []\n}";
    let parsed1 = parse_agent_organize_output("builtin-api", raw_ctrl, None).unwrap();
    assert!(parsed1.brief.unwrap().contains("Line2\tkept"));
    assert_eq!(parsed1.cards.len(), 1);
    assert!(parsed1.raw_warning.is_none());

    // 2. Trailing commas before `]` and `}`
    let trailing = r#"{ "brief": "OK [ev:1]", "cards": [{ "kind": "decision", "title": "Choice A", "content": "Keep it simple", "confidence": 0.8, "evidence_event_ids": [1], },], "obsolete_memory_ids": [], }"#;
    let parsed2 = parse_agent_organize_output("builtin-api", trailing, None).unwrap();
    assert_eq!(parsed2.cards.len(), 1);
    assert_eq!(parsed2.cards[0].title, "Choice A");

    // 3. Prose containing stray `{extra}` braces around the real JSON object
    let wrapped = "Note {example} before:\n{\"brief\":\"Real brief [ev:3]\",\"cards\":[],\"obsolete_memory_ids\":[]}\nTrailing {note}.";
    let parsed3 = parse_agent_organize_output("builtin-api", wrapped, None).unwrap();
    assert_eq!(parsed3.brief.as_deref(), Some("Real brief [ev:3]"));

    // 4. Truncated mid-card JSON recovers complete brief + closed cards and sets warning
    let truncated = r#"{ "brief": "DBX client redline [ev:44058]", "cards": [{"kind":"decision","title":"Complete card","content":"Saved cleanly","confidence":0.9,"evidence_event_ids":[44058]}, {"kind":"rule","title":"Cut off card","content":"Half writ"#;
    let parsed4 = parse_agent_organize_output("builtin-api", truncated, None).unwrap();
    assert_eq!(parsed4.brief.as_deref(), Some("DBX client redline [ev:44058]"));
    assert_eq!(parsed4.cards.len(), 1);
    assert_eq!(parsed4.cards[0].title, "Complete card");
    assert_eq!(
        parsed4.raw_warning.as_deref(),
        Some("模型输出被截断，已自动恢复完整部分")
    );
}

#[test]
fn codex_memory_summary_extracts_quoted_and_backtick_paths() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let roots = NativeMemoryRoots::under_root(tmp.path().join("nm-codex"));
    let summary_path = roots.codex_dir.join("memories/memory_summary.md");
    fs::create_dir_all(summary_path.parent().unwrap()).unwrap();
    fs::write(
        &summary_path,
        concat!(
            "## What's in memory\n",
            "### `D:\\work\\java-svc`\n",
            "Requires JDK 21 and private Maven mirror.\n\n",
            "### `/Users/dev/guild` (skills)\n",
            "Guild skills repo focuses on delivery outcomes.\n\n",
            "### General Notes\n",
            "Cross-project general reminder.\n"
        ),
    )
    .unwrap();

    sync_native_memories(&db, &roots).unwrap();
    let all = list_native_memories(&db, None, None, Some("codex"), false).unwrap();

    let java = all
        .iter()
        .find(|m| m.project == "java-svc")
        .expect("java-svc project entry");
    assert_eq!(java.scope, "project");
    assert_eq!(java.project_path, "D:\\work\\java-svc");
    assert_eq!(java.title, "Codex 项目记忆 · java-svc");

    let guild = all
        .iter()
        .find(|m| m.project == "guild")
        .expect("guild project entry");
    assert_eq!(guild.scope, "project");
    assert_eq!(guild.project_path, "/Users/dev/guild");
    assert_eq!(guild.title, "Codex 项目记忆 · guild");

    let general = all
        .iter()
        .find(|m| m.title == "Codex 记忆 · General Notes")
        .expect("non-path heading remains global");
    assert_eq!(general.scope, "global");
    assert!(general.project.is_empty());
}

#[test]
fn orca_bot_collision_free_keys_reconcile_env_precedence_and_display_name() {
    use memory_core::{
        canonical_project_from_path, detect_caller_agent_from_lookup, is_orca_bot_path,
        is_orca_bot_project, normalize_caller_agent, read_orca_bot_display_name, NewEvent,
        ORCA_BOTS_GROUP_FILTER,
    };

    // 1. Path & key canonicalization keeps `home-repo` repo separate from `orca/home-repo` bot.
    assert_eq!(
        canonical_project_from_path(r"C:\Users\lzk\.orca\bots\home-repo"),
        (
            "orca/home-repo".to_string(),
            r"C:\Users\lzk\.orca\bots\home-repo".to_string(),
            true
        )
    );
    assert_eq!(
        canonical_project_from_path(r"D:\home-repo"),
        ("home-repo".to_string(), r"D:\home-repo".to_string(), false)
    );
    assert!(is_orca_bot_path(r"C:\Users\lzk\.orca\bots\zt-leader"));
    assert!(!is_orca_bot_path(r"D:\home-repo"));
    assert!(is_orca_bot_project("orca/zt-leader", ""));
    assert!(is_orca_bot_project("zt-leader", r"C:\Users\lzk\.orca\bots\zt-leader"));

    // 2. Bot display name reads bot.json and falls back to slug.
    let tmp = TempDir::new().unwrap();
    let bot_dir = tmp.path().join(".orca/bots/zt-leader");
    fs::create_dir_all(&bot_dir).unwrap();
    fs::write(
        bot_dir.join("bot.json"),
        r#"{"id":"1","name":"ZT-Leader","agent":"claude"}"#,
    )
    .unwrap();
    assert_eq!(
        read_orca_bot_display_name("orca/zt-leader", &bot_dir.to_string_lossy()),
        "ZT-Leader"
    );
    assert_eq!(read_orca_bot_display_name("orca/analyst", ""), "analyst");

    // 3. Env precedence: ORCA_BOT_TOOLS_TOKEN beats CLAUDECODE; plain ORCA_AGENT_SESSION_ID does not.
    assert_eq!(
        detect_caller_agent_from_lookup(|k| matches!(k, "CLAUDECODE" | "ORCA_BOT_TOOLS_TOKEN")),
        "orca_bot"
    );
    assert_eq!(
        detect_caller_agent_from_lookup(|k| matches!(k, "CLAUDECODE" | "ORCA_AGENT_SESSION_ID")),
        "claude"
    );
    assert_eq!(
        detect_caller_agent_from_lookup(|k| k == "ORCA_AGENT_SESSION_ID"),
        "antigravity"
    );
    assert_eq!(normalize_caller_agent(Some("orca_bot"), "cli"), "orca_bot");
    assert_eq!(normalize_caller_agent(Some("orca-bot"), "cli"), "orca_bot");
    assert_eq!(normalize_caller_agent(Some("orca"), "cli"), "antigravity");

    // 4. Reconcile migrates ONLY bot sessions into `orca/home-repo`, leaving `D:\home-repo` intact.
    let db = MemoryDb::open_in_memory().unwrap();
    db.insert_events_batch(&[
        NewEvent {
            event_uid: "ev-bot-hr".into(),
            source: "claude".into(),
            session_id: "sess-bot-hr".into(),
            project: "home-repo".into(),
            project_path: bot_dir.to_string_lossy().into_owned(),
            title: "Bot home-repo session".into(),
            role: "user".into(),
            content: "bot note".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-28T00:00:00Z".into(),
            ts_epoch: 1_798_416_000,
            origin_path: String::new(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "ev-real-hr".into(),
            source: "claude".into(),
            session_id: "sess-real-hr".into(),
            project: "home-repo".into(),
            project_path: r"D:\home-repo".into(),
            title: "Real home-repo session".into(),
            role: "user".into(),
            content: "repo note".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-28T00:01:00Z".into(),
            ts_epoch: 1_798_416_060,
            origin_path: String::new(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();
    let updated = db.reconcile_session_projects().unwrap();
    assert_eq!(updated, 1);

    let bot_only = db
        .list_sessions(&SessionFilter {
            project: Some(ORCA_BOTS_GROUP_FILTER.to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(bot_only.len(), 1);
    assert_eq!(bot_only[0].session_id, "sess-bot-hr");
    assert_eq!(bot_only[0].project, "orca/zt-leader");

    let real_only = db
        .list_sessions(&SessionFilter {
            project: Some("home-repo".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(real_only.len(), 1);
    assert_eq!(real_only[0].session_id, "sess-real-hr");
}

#[test]
fn core_feedback_mr_f2_f3_f5_f6_f7_end_to_end() {
    use memory_core::{
        execute_readonly_sql, find_similar_memories, get_project_context,
        get_project_context_with_options, prune_noise_memories, search_memories, upsert_memory,
        MemoryInput,
    };

    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open(tmp.path().join("memory.db")).unwrap();

    // Seed L0, 1 hot L1, 1 cold L1, 1 similar L1, and 1 noisy L1.
    memory_core::write_l0(&db, "zoe", "Zoe backend brief", Some("recorder")).unwrap();
    let hot = upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "zoe".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "标准节点 SQL 配置 clsLoopNodeGrammar".into(),
            summary: String::new(),
            body: "节点解析使用 clsLoopNodeGrammar".into(),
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
    let _cold = upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "zoe".into(),
            tier: "l1".into(),
            kind: "pitfall".into(),
            title: "冷卡节点配置注意事项".into(),
            summary: String::new(),
            body: "这是一张默认 auto_load=false 的冷卡".into(),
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
    let _noise = upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "zoe".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Skill header noise".into(),
            summary: String::new(),
            body: "Base directory for this skill: /Users/demo/.claude/skills/foo".into(),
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

    // MR-F2: search_memories finds L1 cards with CJK + identifier.
    let mem_hits = search_memories(&db, "clsLoopNodeGrammar", Some("zoe"), None, None, 10).unwrap();
    assert_eq!(mem_hits.len(), 1);
    assert_eq!(mem_hits[0].id, hot.id);

    // MR-F3: context separates cold cards from budget truncation and includes cold titles + hint.
    let ctx_default = get_project_context(&db, "zoe", 4000).unwrap();
    assert_eq!(ctx_default.l1_cards.len(), 1);
    assert_eq!(ctx_default.cold_cards_count, 2);
    assert_eq!(ctx_default.budget_truncated_cards, 0);
    assert_eq!(ctx_default.cold_card_titles.len(), 2);
    assert!(ctx_default.hint.as_deref().unwrap().contains("auto_load=false"));

    let ctx_with_cold = get_project_context_with_options(&db, "zoe", 4000, true).unwrap();
    assert_eq!(ctx_with_cold.l1_cards.len(), 3);
    assert_eq!(ctx_with_cold.cold_cards_count, 0);

    // MR-F6: find_similar_memories detects overlapping title and skips exclude_id.
    let similar = find_similar_memories(
        &db,
        "project",
        "zoe",
        "l1",
        "标准节点 SQL 配置 clsLoopNodeGrammar v2",
        None,
        5,
    )
    .unwrap();
    assert_eq!(similar.len(), 1);
    assert_eq!(similar[0].id, hot.id);
    assert!(find_similar_memories(
        &db,
        "project",
        "zoe",
        "l1",
        "标准节点 SQL 配置 clsLoopNodeGrammar",
        Some(&hot.id),
        5,
    )
    .unwrap()
    .is_empty());

    // MR-F7: prune_noise_memories dry-run previews then archives only noisy L1 card (never L0).
    let dry = prune_noise_memories(&db, Some("zoe"), true).unwrap();
    assert_eq!(dry.len(), 1);
    assert_eq!(dry[0].title, "Skill header noise");
    assert_eq!(get_project_context(&db, "zoe", 4000).unwrap().cold_cards_count, 2);

    let applied = prune_noise_memories(&db, Some("zoe"), false).unwrap();
    assert_eq!(applied.len(), 1);
    let after = get_project_context(&db, "zoe", 4000).unwrap();
    assert!(after.l0_summary.is_some());
    assert_eq!(after.cold_cards_count, 1);

    // MR-F5: SQL truncation reports row_limit and warning.
    let sql_res = execute_readonly_sql(
        &tmp.path().join("memory.db"),
        "SELECT id FROM memories",
        Some(1),
        None,
    )
    .unwrap();
    assert!(sql_res.truncated);
    assert_eq!(sql_res.row_limit, 1);
    assert!(sql_res.warning.as_deref().unwrap().contains("truncated"));
}

#[test]
fn search_per_session_cap_breaks_long_session_flooding() {
    let db = MemoryDb::open_in_memory().unwrap();
    let mut events = Vec::new();
    for i in 0..20 {
        events.push(memory_core::NewEvent {
            event_uid: format!("long-{i}"),
            source: "zcode".into(),
            session_id: "long-session".into(),
            project: "p".into(),
            project_path: String::new(),
            title: "long".into(),
            role: "user".into(),
            content: format!("needle alpha {i}"),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:00:00Z".into(),
            ts_epoch: 1000 + i as i64,
            origin_path: String::new(),
            meta_json: "{}".into(),
        });
    }
    events.push(memory_core::NewEvent {
        event_uid: "short-0".into(),
        source: "claude".into(),
        session_id: "short-session".into(),
        project: "p".into(),
        project_path: String::new(),
        title: "short".into(),
        role: "user".into(),
        content: "needle alpha short".into(),
        raw_tool_summary: String::new(),
        ts: "2026-12-20T09:00:00Z".into(),
        ts_epoch: 900,
        origin_path: String::new(),
        meta_json: "{}".into(),
    });
    db.insert_events_batch(&events).unwrap();

    let capped = db
        .search_events(&SearchQuery {
            text: "needle".into(),
            limit: Some(10),
            per_session: Some(2),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(capped.len(), 3);
    assert_eq!(
        capped.iter().filter(|h| h.session_id == "long-session").count(),
        2
    );
    assert!(capped.iter().any(|h| h.session_id == "short-session"));

    let unlimited = db
        .search_events(&SearchQuery {
            text: "needle".into(),
            limit: Some(10),
            per_session: Some(0),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(unlimited.len(), 10);
    assert!(!unlimited.iter().any(|h| h.session_id == "short-session"));
}

#[test]
fn synthetic_user_text_classifier_covers_zcode_and_claude_reminders() {
    let synthetic = [
        "The user hasn't heard from you in a while. As you continue, keep them updated...",
        "The TodoWrite tool hasn't been used recently. If you're working on tasks...",
        "Here are the existing contents of your todo list:\n1. [completed] ...",
        "Available agent types for the Agent tool:\n- Explore: ...",
        "You are powered by the model named magpie/group/ds.",
        "# Environment You have been invoked in the following environment:\n- Primary working directory...",
        "The following skills are available for use with the Skill tool:\n- ...",
        "<system-reminder>Some reminder</system-reminder>",
        "<local-command-caveat>Caveat: ...</local-command-caveat>",
        "Today's date is 2026-12-28.",
        "# Environment update\n- Primary working directory: D:\\work (was D:\\work-old)",
        "The date has changed. Today's date is now 2026-12-24.",
        "Called the Read tool with the following input: {\"file_path\":\"D:\\\\work\\\\a.java\"}",
        "Result of calling the Read tool: hello",
        "<total_tokens>15000000 tokens left</total_tokens>",
        "As you answer the user's questions, you can use the following context:",
    ];
    for text in synthetic {
        assert!(
            memory_core::is_synthetic_user_text(text),
            "expected synthetic: {text}"
        );
    }
    let real = [
        "请帮我查一下上次事件追踪的报错怎么修的",
        "The TodoWrite tool 的用法可以再解释一下吗？",
        "修改 LIS 的 FTP 账号密码",
        "<div>这不是系统提醒，只是我贴的 HTML</div>",
    ];
    for text in real {
        assert!(
            !memory_core::is_synthetic_user_text(text),
            "expected real user text: {text}"
        );
    }
}
