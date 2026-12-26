use std::fs;

use memory_core::{
    apply_mcp_patch, detect_agents, execute_uninstall, inspect_uninstall_plan, install_skill,
    migrate_session_native, preview_mcp_patch, set_hook_enabled_with_bin, sync_source,
    target_migration_support, AdapterRoots, AppConfig, ConnectScope, HomePaths, MemoryDb,
    MemoryHome, MigrationRequest, MigrationSupport, NewEvent, SearchQuery, SourceKind, TargetRoots,
    UninstallOptions,
};
use rusqlite::{params, Connection};
use serde_json::json;
use tempfile::TempDir;

fn seed_session(db: &MemoryDb) {
    db.insert_events_batch(&[
        NewEvent {
            event_uid: "seed-u1".into(),
            source: "claude".into(),
            session_id: "seed-s1".into(),
            project: "demo-app".into(),
            project_path: "/Users/dev/demo-app".into(),
            title: "Demo Transfer Session".into(),
            role: "user".into(),
            content: "Please check key sk-9876543210abcdefghijklmnop and continue.".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-01T10:00:00Z".into(),
            ts_epoch: 1796119200,
            origin_path: "/Users/dev/.claude/seed.jsonl".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "seed-a1".into(),
            source: "claude".into(),
            session_id: "seed-s1".into(),
            project: "demo-app".into(),
            project_path: "/Users/dev/demo-app".into(),
            title: "Demo Transfer Session".into(),
            role: "assistant".into(),
            content: "Verified migration target schema.".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-01T10:00:05Z".into(),
            ts_epoch: 1796119205,
            origin_path: "/Users/dev/.claude/seed.jsonl".into(),
            meta_json: "{}".into(),
        },
    ])
    .unwrap();
}

#[test]
fn connect_and_uninstall_roundtrip_new_agents_dsh_yaml_and_trae_hooks() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let mem_home = MemoryHome::from_path(root.join("mem-home"));
    mem_home.ensure_dirs().unwrap();
    let paths = HomePaths::from_root(root);

    let skill_src = root.join("SKILL.md");
    fs::write(&skill_src, "# memory-recall skill\n").unwrap();

    // Prepare agent dirs and existing user configs to verify preservation
    for dir in [".cursor", ".gemini", ".workbuddy", ".dsh", ".trae-cn", ".pi", ".hermes"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(
        root.join(".dsh/cordis.patch.yml"),
        "- insert:\n    - id: other-plugin\n      name: \"other\"\n",
    )
    .unwrap();
    fs::write(
        root.join(".trae-cn/hooks.json"),
        json!({
            "version": 1,
            "hooks": {
                "Stop": [{"hooks":[{"type":"command","command":"echo keep-me"}]}]
            }
        })
        .to_string(),
    )
    .unwrap();

    // Sync-only agents reject MCP / Skill operations cleanly
    assert!(preview_mcp_patch(&paths, "pi", ConnectScope::FullArchive, None, "mrecall").is_err());
    assert!(install_skill(&paths, &skill_src, "hermes", &mem_home.backups_dir()).is_err());

    // MCP + Skill patch for cursor, gemini_cli, workbuddy, and DSH YAML
    for agent in ["cursor", "gemini_cli", "workbuddy", "dsh"] {
        let preview =
            preview_mcp_patch(&paths, agent, ConnectScope::FullArchive, None, "mrecall").unwrap();
        apply_mcp_patch(&mem_home.backups_dir(), &preview).unwrap();
        install_skill(&paths, &skill_src, agent, &mem_home.backups_dir()).unwrap();
    }
    let dsh_after = fs::read_to_string(root.join(".dsh/cordis.patch.yml")).unwrap();
    assert!(dsh_after.contains("other-plugin"));
    assert!(dsh_after.contains("# >>> memory-recall-mcp-start >>>"));

    // Trae CN capture hooks
    let hs = set_hook_enabled_with_bin(
        &paths,
        &mem_home.backups_dir(),
        "trae_cn",
        true,
        "/usr/local/bin/mrecall",
    )
    .unwrap();
    assert!(hs.enabled);
    assert!(root.join(".trae-cn/memory-recall").is_dir());
    let trae_cfg = fs::read_to_string(root.join(".trae-cn/hooks.json")).unwrap();
    assert!(trae_cfg.contains("echo keep-me"));
    assert!(trae_cfg.contains("trae-capture"));

    let detected = detect_agents(&paths);
    let find = |id: &str| detected.iter().find(|a| a.agent == id).unwrap();
    assert!(find("cursor").mcp_configured && find("cursor").skill_installed);
    assert!(find("gemini_cli").mcp_configured && find("gemini_cli").skill_installed);
    assert!(find("workbuddy").mcp_configured && find("workbuddy").skill_installed);
    assert!(find("dsh").mcp_configured && find("dsh").skill_installed);
    assert!(find("trae_cn").hook_enabled && !find("trae_cn").mcp_supported);
    assert!(find("pi").detected && !find("pi").mcp_supported && !find("pi").hook_supported);
    assert_eq!(
        find("pi").config_path,
        root.join(".pi/agent/sessions").to_string_lossy()
    );
    assert_eq!(
        find("omp").config_path,
        root.join(".omp/agent/sessions").to_string_lossy()
    );
    assert_eq!(
        find("hermes").config_path,
        root.join(".hermes/state.db").to_string_lossy()
    );
    assert_eq!(
        find("grok_bot").config_path,
        root.join(".grokbot/exports").to_string_lossy()
    );
    fs::create_dir_all(root.join(".qwen")).unwrap();
    let detected_qwen = detect_agents(&paths);
    let qwen_alt = detected_qwen.iter().find(|a| a.agent == "qwen_work").unwrap();
    assert!(qwen_alt.detected);
    assert_eq!(qwen_alt.config_path, root.join(".qwen").to_string_lossy());

    // Uninstall plan & execution must cleanly remove everything without touching user entries
    let plan = inspect_uninstall_plan(&mem_home, &paths).unwrap();
    assert_eq!(plan.agents.len(), 5);
    let report = execute_uninstall(
        &mem_home,
        &paths,
        &UninstallOptions {
            remove_agent_integrations: true,
            remove_cli_links: false,
            disable_watch: false,
            purge_data_dir: false,
        },
    )
    .unwrap();
    assert!(report.warnings.is_empty());

    let dsh_cleaned = fs::read_to_string(root.join(".dsh/cordis.patch.yml")).unwrap();
    assert!(dsh_cleaned.contains("other-plugin"));
    assert!(!dsh_cleaned.contains("memory-recall-mcp-start"));

    let trae_cleaned = fs::read_to_string(root.join(".trae-cn/hooks.json")).unwrap();
    assert!(trae_cleaned.contains("echo keep-me"));
    assert!(!trae_cleaned.contains("trae-capture"));
}

#[test]
fn native_transfer_roundtrip_for_new_targets_and_draft_only_clients() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let mem_home = MemoryHome::from_path(root.join("mem-home"));
    mem_home.ensure_dirs().unwrap();
    let targets = TargetRoots::under_root(root);
    let roots = AdapterRoots::under_root(root);

    let db = MemoryDb::open_in_memory().unwrap();
    seed_session(&db);
    // Secrets are redacted at ingest before SQLite/FTS storage.
    let seeded = db.get_session_detail("seed-s1", 10).unwrap().unwrap();
    assert!(seeded
        .events
        .iter()
        .all(|ev| !ev.content.contains("sk-9876543210abcdefghijklmnop")));
    assert!(seeded.events.iter().any(|ev| ev.content.contains("sk-***")));

    // Draft-only clients report Unavailable
    assert_eq!(
        target_migration_support(&targets, "trae_cn", "demo-app", "/Users/dev/demo-app").0,
        MigrationSupport::Unavailable
    );
    assert_eq!(
        target_migration_support(&targets, "grok_bot", "demo-app", "/Users/dev/demo-app").0,
        MigrationSupport::Unavailable
    );

    // Prepare Hermes DB
    fs::create_dir_all(targets.hermes_db_path.parent().unwrap()).unwrap();
    let hc = Connection::open(&targets.hermes_db_path).unwrap();
    hc.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT, cwd TEXT, title TEXT, profile_name TEXT, started_at REAL, message_count INTEGER);
         CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, role TEXT, content TEXT, timestamp REAL);",
    )
    .unwrap();
    drop(hc);

    // Prepare WorkBuddy DB (optional index)
    fs::create_dir_all(&targets.workbuddy_root).unwrap();
    let wbc = Connection::open(targets.workbuddy_root.join("workbuddy.db")).unwrap();
    wbc.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY, cwd TEXT, created_at INTEGER, updated_at INTEGER, last_active_at INTEGER, title TEXT, custom_title TEXT, name TEXT, status TEXT, mode TEXT, is_background_automation INTEGER, user_id TEXT);
         INSERT INTO sessions(id,cwd,user_id) VALUES('old','/Users/dev/other','u-1');",
    )
    .unwrap();
    drop(wbc);

    // Prepare Cursor legacy workspace + global DBs
    let ws_legacy = targets.cursor_workspace_storage_dir.join("ws-demo");
    fs::create_dir_all(&ws_legacy).unwrap();
    fs::write(
        ws_legacy.join("workspace.json"),
        json!({"folder":"file:///Users/dev/demo-app"}).to_string(),
    )
    .unwrap();
    let wsc = Connection::open(ws_legacy.join("state.vscdb")).unwrap();
    wsc.execute_batch(
        "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT);
         INSERT INTO ItemTable VALUES('composer.composerData', '{\"allComposers\":[]}');",
    )
    .unwrap();
    drop(wsc);
    let global_dir = targets
        .cursor_workspace_storage_dir
        .parent()
        .unwrap()
        .join("globalStorage");
    fs::create_dir_all(&global_dir).unwrap();
    let gc = Connection::open(global_dir.join("state.vscdb")).unwrap();
    gc.execute_batch("CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value TEXT);")
        .unwrap();
    drop(gc);

    // Migrate to all 7 new native targets and re-parse into a fresh DB
    let roundtrip_targets = [
        ("gemini_cli", SourceKind::GeminiCli),
        ("workbuddy", SourceKind::Workbuddy),
        ("pi", SourceKind::Pi),
        ("omp", SourceKind::Omp),
        ("hermes", SourceKind::Hermes),
        ("cursor", SourceKind::Cursor),
        ("qwen_work", SourceKind::QwenWork),
    ];

    for (agent, kind) in roundtrip_targets {
        let res = migrate_session_native(
            &db,
            &mem_home,
            &targets,
            &MigrationRequest {
                session_id: "seed-s1".into(),
                target_agent: agent.into(),
                selected_event_ids: None,
                force_new: true,
                allow_experimental: false,
            },
        )
        .unwrap();
        assert_eq!(res.support, MigrationSupport::Native, "target {agent}");
        // Already redacted on ingest, so migration sees no raw secrets left to mask.
        assert_eq!(res.secrets_redacted, 0, "expected pre-redacted ingest for {agent}");
        assert_eq!(res.events_written, 2, "events written for {agent}");

        let verify_db = MemoryDb::open_in_memory().unwrap();
        let st = sync_source(&verify_db, &roots, kind, &AppConfig::default()).unwrap();
        assert!(
            st.events_inserted >= 2,
            "roundtrip sync for {agent} inserted {}",
            st.events_inserted
        );
        let hits = verify_db
            .search_events(&SearchQuery {
                text: "Verified migration target".into(),
                source: Some(kind.as_str().into()),
                limit: Some(5),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(hits.len(), 1, "roundtrip search for {agent}");
        let leak = verify_db
            .search_events(&SearchQuery {
                text: "sk-9876543210abcdefghijklmnop".into(),
                source: Some(kind.as_str().into()),
                limit: Some(5),
                ..Default::default()
            })
            .unwrap();
        assert!(leak.is_empty(), "secret leaked in {agent}");
    }

    // Also test Cursor migrated composerHeaders mode
    let gc = Connection::open(global_dir.join("state.vscdb")).unwrap();
    gc.execute_batch(
        "CREATE TABLE composerHeaders (composerId TEXT PRIMARY KEY, workspaceId TEXT, createdAt INTEGER, lastUpdatedAt INTEGER, isArchived INTEGER, isSubagent INTEGER, recency INTEGER, subagentTypeName TEXT, value TEXT);
         INSERT INTO cursorDiskKV VALUES('composerData:dummy', '{}');
         INSERT INTO cursorDiskKV VALUES('composer.composerHeaders.migratedToTable', '1');",
    )
    .unwrap();
    drop(gc);

    let res_mig = migrate_session_native(
        &db,
        &mem_home,
        &targets,
        &MigrationRequest {
            session_id: "seed-s1".into(),
            target_agent: "cursor".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(res_mig.support, MigrationSupport::Native);
    let gc = Connection::open(global_dir.join("state.vscdb")).unwrap();
    let header_cnt: i64 = gc
        .query_row(
            "SELECT COUNT(*) FROM composerHeaders WHERE composerId=?1",
            params![res_mig.target_session_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(header_cnt, 1);
}
