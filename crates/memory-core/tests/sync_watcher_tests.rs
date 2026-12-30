use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use memory_core::sync::sync_changed_paths;
use memory_core::{
    is_db_signal_path, upsert_memory, AdapterRoots, AppConfig, CustomSourceConfig, MemoryDb,
    MemoryInput, MemoryWatcher, NewCacheEvent, NewEvent, SessionFilter, SourceKind,
    LIVE_SIGNAL_FILE_NAME,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;

fn write_claude_fixture(roots: &AdapterRoots) -> PathBuf {
    let session_file = roots
        .claude_projects_dir
        .join("-tmp-demo-claude")
        .join("claude-sess-1.jsonl");
    fs::create_dir_all(session_file.parent().unwrap()).unwrap();
    let lines = [
        r#"{"type":"ai-title","aiTitle":"Claude Session Title","cwd":"/tmp/demo-claude"}"#,
        r#"{"type":"user","sessionId":"claude-sess-1","cwd":"/tmp/demo-claude","timestamp":"2026-12-26T10:00:00Z","message":{"role":"user","content":"Hello from Claude"}}"#,
        r#"{"type":"assistant","sessionId":"claude-sess-1","cwd":"/tmp/demo-claude","timestamp":"2026-12-26T10:00:05Z","message":{"role":"assistant","content":[{"type":"text","text":"Hi from Claude assistant"}]}}"#,
    ];
    fs::write(&session_file, format!("{}\n", lines.join("\n"))).unwrap();
    session_file
}

fn write_agy_fixture(roots: &AdapterRoots, conv_id: &str) -> (PathBuf, PathBuf) {
    let agy_root = roots
        .antigravity_sessions_dir
        .join("0123456789abcdef0123456789abcdef");
    let transcript = agy_root
        .join("brain")
        .join(conv_id)
        .join(".system_generated/logs/transcript.jsonl");
    fs::create_dir_all(transcript.parent().unwrap()).unwrap();

    let summary_db = agy_root.join("conversation_summaries.db");
    let conn = Connection::open(&summary_db).unwrap();
    conn.execute_batch(
        "CREATE TABLE conversation_summaries (
            conversation_id TEXT PRIMARY KEY,
            title TEXT,
            workspace_uris TEXT,
            parent_conversation_id TEXT,
            nesting_depth INTEGER,
            status TEXT,
            not_fully_idle INTEGER
        );",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO conversation_summaries (conversation_id, title, workspace_uris, parent_conversation_id, nesting_depth, status, not_fully_idle)
         VALUES (?1, ?2, ?3, '', 0, 'IDLE', 0)",
        params![
            conv_id,
            "AGY Targeted Sync Title",
            r#"["file:///Users/dev/demo-agy"]"#
        ],
    )
    .unwrap();
    drop(conn);

    let lines = [
        r#"{"type":"USER_INPUT","step_index":0,"created_at":"2026-12-26T11:00:00Z","content":"<USER_REQUEST>First AGY prompt</USER_REQUEST>"}"#,
        r#"{"type":"PLANNER_RESPONSE","step_index":1,"created_at":"2026-12-26T11:00:05Z","content":"First AGY reply"}"#,
    ];
    fs::write(&transcript, format!("{}\n", lines.join("\n"))).unwrap();
    (transcript, summary_db)
}

fn append_line(path: &Path, line: &str) {
    let mut f = OpenOptions::new().append(true).open(path).unwrap();
    writeln!(f, "{line}").unwrap();
}

#[test]
fn sources_for_paths_and_watch_dirs_map_cleanly() {
    let tmp = TempDir::new().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    let (agy_transcript, agy_db) = write_agy_fixture(&roots, "conv-map-1");

    assert_eq!(
        roots.sources_for_paths(&[agy_transcript.clone()]),
        vec![SourceKind::Antigravity]
    );
    assert_eq!(
        roots.sources_for_paths(&[agy_db.clone()]),
        vec![SourceKind::Antigravity]
    );
    assert_eq!(
        roots.sources_for_paths(&[agy_transcript, agy_db]),
        vec![SourceKind::Antigravity]
    );

    let codex_path = roots.codex_sessions_dir.join("2026/12/26/rollout.jsonl");
    let codex_archived = roots.codex_archived_sessions_dir.join("old.jsonl");
    assert_eq!(
        roots.sources_for_paths(&[codex_path]),
        vec![SourceKind::Codex]
    );
    assert_eq!(
        roots.sources_for_paths(&[codex_archived]),
        vec![SourceKind::Codex]
    );

    // Trailing slash and normalized component traversal match; sibling prefix must not.
    let mut codex_with_sep = roots.codex_sessions_dir.as_os_str().to_os_string();
    codex_with_sep.push(std::path::MAIN_SEPARATOR_STR);
    assert_eq!(
        roots.sources_for_paths(&[PathBuf::from(codex_with_sep)]),
        vec![SourceKind::Codex]
    );
    assert_eq!(
        roots.sources_for_paths(&[roots.codex_sessions_dir.join("./2026/../2026/s.jsonl")]),
        vec![SourceKind::Codex]
    );
    assert!(roots
        .sources_for_paths(&[tmp.path().join("codex/sessions2/not-codex.jsonl")])
        .is_empty());

    // Parent dir matching for DB-backed adapters and Cursor globalStorage.
    assert_eq!(
        roots.sources_for_paths(&[roots.opencode_db_path.with_file_name("opencode.db-wal")]),
        vec![SourceKind::Opencode]
    );
    assert_eq!(
        roots.sources_for_paths(&[roots.zcode_db_path.with_file_name("db.sqlite-wal")]),
        vec![SourceKind::Zcode]
    );
    assert_eq!(
        roots.sources_for_paths(&[roots.hermes_db_path.with_file_name("state.db-shm")]),
        vec![SourceKind::Hermes]
    );
    let cursor_global = roots
        .cursor_workspace_storage_dir
        .parent()
        .unwrap()
        .join("globalStorage/state.vscdb");
    assert_eq!(
        roots.sources_for_paths(&[cursor_global]),
        vec![SourceKind::Cursor]
    );

    // Watch dirs include antigravity knowledge dirs, and touches_native_memories detects them.
    let watch = roots.watch_dirs();
    for dir in &roots.native_memories.antigravity_knowledge_dirs {
        assert!(watch.contains(dir), "missing watch dir: {}", dir.display());
        assert!(roots.touches_native_memories(&[dir.join("note.md")]));
    }
    assert!(roots.touches_native_memories(&[roots.native_memories.claude_global_md.clone()]));
    assert!(roots.touches_native_memories(&[roots.native_memories.cursor_rules_dir.join("r.mdc")]));
    assert!(roots.touches_native_memories(&[roots.native_memories.dsh_agents_md.clone()]));
    assert!(roots.touches_native_memories(&[roots.native_memories.opencode_agents_md.clone()]));
    assert!(roots.touches_native_memories(&[roots.native_memories.antigravity_gemini_md.clone()]));
    assert!(roots.touches_native_memories(&[roots.native_memories.zcode_memories_dir.join("m.md")]));
    assert!(roots.touches_native_memories(&[roots.native_memories.codex_dir.join("AGENTS.md")]));
    assert!(!roots.touches_native_memories(&[tmp.path().join("unrelated/file.txt")]));
}

#[test]
fn sync_changed_paths_targets_agy_and_picks_up_appended_lines() {
    let tmp = TempDir::new().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    let _claude_file = write_claude_fixture(&roots);
    let (agy_transcript, _agy_db) = write_agy_fixture(&roots, "conv-targeted-1");

    let db = MemoryDb::open_in_memory().unwrap();
    let config = AppConfig::default();

    let report = sync_changed_paths(&db, &roots, &config, &[agy_transcript.clone()]).unwrap();
    assert!(!report.paused);
    assert_eq!(report.adapters.len(), 1);
    assert_eq!(report.adapters[0].source, "antigravity");
    assert_eq!(report.total_inserted, 2);

    let sessions = db.list_sessions(&SessionFilter::default()).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].source, "antigravity");
    assert_eq!(sessions[0].session_id, "conv-targeted-1");
    assert_eq!(sessions[0].title, "AGY Targeted Sync Title");
    assert_eq!(sessions[0].project, "demo-agy");

    // Append a new turn and re-run targeted sync: picks up the new event only.
    append_line(
        &agy_transcript,
        r#"{"type":"USER_INPUT","step_index":2,"created_at":"2026-12-26T11:01:00Z","content":"<USER_REQUEST>Follow-up AGY prompt</USER_REQUEST>"}"#,
    );
    let report2 = sync_changed_paths(&db, &roots, &config, &[agy_transcript]).unwrap();
    assert!(!report2.paused);
    assert_eq!(report2.adapters.len(), 1);
    assert_eq!(report2.adapters[0].source, "antigravity");
    assert_eq!(report2.total_inserted, 1);

    let detail = db
        .get_session_events_tail("conv-targeted-1", 50)
        .unwrap()
        .expect("agy session detail");
    assert_eq!(detail.events.len(), 3);
    assert_eq!(detail.events[2].content, "Follow-up AGY prompt");

    // Claude session remains unsynced because only AGY changed.
    let claude_sessions = db
        .list_sessions(&SessionFilter {
            source: Some("claude".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert!(claude_sessions.is_empty());
}

#[test]
fn sync_changed_paths_respects_privacy_paused() {
    let tmp = TempDir::new().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    let _claude_file = write_claude_fixture(&roots);
    let (agy_transcript, _agy_db) = write_agy_fixture(&roots, "conv-paused-1");

    let db = MemoryDb::open_in_memory().unwrap();
    let mut config = AppConfig::default();
    config.privacy_paused = true;

    let report = sync_changed_paths(&db, &roots, &config, &[agy_transcript]).unwrap();
    assert!(report.paused);
    assert_eq!(report.total_inserted, 0);
    assert!(report.adapters.is_empty());
    assert!(db
        .list_sessions(&SessionFilter::default())
        .unwrap()
        .is_empty());
}

#[test]
fn sync_changed_paths_empty_falls_back_to_sync_all() {
    let tmp = TempDir::new().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    let _claude_file = write_claude_fixture(&roots);
    let (_agy_transcript, _agy_db) = write_agy_fixture(&roots, "conv-fallback-1");

    let db = MemoryDb::open_in_memory().unwrap();
    let config = AppConfig::default();

    let report = sync_changed_paths(&db, &roots, &config, &[]).unwrap();
    assert!(!report.paused);
    assert_eq!(report.adapters.len(), SourceKind::all_builtin().len());
    assert_eq!(report.total_inserted, 4);

    let sessions = db.list_sessions(&SessionFilter::default()).unwrap();
    let sources: Vec<_> = sessions.iter().map(|s| s.source.as_str()).collect();
    assert!(sources.contains(&"claude"));
    assert!(sources.contains(&"antigravity"));
}

#[test]
fn sync_changed_paths_unmatched_falls_back_and_custom_file_parent_matches() {
    let tmp = TempDir::new().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    let _claude_file = write_claude_fixture(&roots);
    let custom_dir = tmp.path().join("custom");
    fs::create_dir_all(&custom_dir).unwrap();
    let custom_file = custom_dir.join("export.jsonl");
    fs::write(
        &custom_file,
        r#"{"role":"user","content":"Hello custom","session_id":"custom-1","project":"custom-proj"}"#,
    )
    .unwrap();
    let sibling_file = custom_dir.join("export.jsonl.tmp");

    let db = MemoryDb::open_in_memory().unwrap();
    let mut config = AppConfig::default();
    config.registered_sources.push(CustomSourceConfig {
        id: "cs-1".to_string(),
        name: "custom_feed".to_string(),
        path: custom_file.to_string_lossy().into_owned(),
        format: "jsonl".to_string(),
        enabled: true,
    });

    // Sibling file in parent directory of custom file triggers only the custom source.
    let report = sync_changed_paths(&db, &roots, &config, &[sibling_file]).unwrap();
    assert!(!report.paused);
    assert_eq!(report.adapters.len(), 1);
    assert_eq!(report.adapters[0].source, "custom_feed");
    assert_eq!(report.total_inserted, 1);
    assert!(db
        .list_sessions(&SessionFilter {
            source: Some("claude".to_string()),
            ..Default::default()
        })
        .unwrap()
        .is_empty());

    // Completely unmatched path falls back to sync_all and picks up Claude.
    let fallback =
        sync_changed_paths(&db, &roots, &config, &[tmp.path().join("unknown/x.log")]).unwrap();
    assert!(!fallback.paused);
    assert!(fallback.adapters.len() >= SourceKind::all_builtin().len());
    assert_eq!(
        db.list_sessions(&SessionFilter {
            source: Some("claude".to_string()),
            ..Default::default()
        })
        .unwrap()
        .len(),
        1
    );
}

#[test]
fn is_db_signal_path_filters_to_live_db_files_only() {
    for positive in ["/tmp/mem/.live-signal", "/tmp/mem/.LIVE-SIGNAL"] {
        assert!(
            is_db_signal_path(Path::new(positive)),
            "expected positive match for {positive}"
        );
    }

    for negative in [
        "/tmp/mem/memory.db",
        "/tmp/mem/memory.db-wal",
        "/tmp/mem/memory.db-shm",
        "/tmp/mem/MEMORY.DB-WAL",
        "/tmp/mem/config.json",
        "/tmp/mem/organize.lock",
        "/tmp/mem/.live-signal.tmp",
        "/tmp/mem/sessions.jsonl",
    ] {
        assert!(
            !is_db_signal_path(Path::new(negative)),
            "expected negative match for {negative}"
        );
    }
}

#[test]
fn db_signal_watcher_fires_on_writes_and_ignores_unrelated_files() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open(tmp.path().join("memory.db")).unwrap();
    let signal_path = tmp.path().join(LIVE_SIGNAL_FILE_NAME);

    let (tx, rx) = mpsc::channel::<()>();
    let _watcher = MemoryWatcher::start_db_signal(
        tmp.path().to_path_buf(),
        Duration::from_millis(40),
        move || {
            let _ = tx.send(());
        },
    )
    .unwrap();

    // Let OS watcher (macOS FSEvents) settle and discard any startup events.
    thread::sleep(Duration::from_millis(120));
    while rx.try_recv().is_ok() {}

    fs::write(tmp.path().join("config.json"), b"{}").unwrap();
    fs::write(tmp.path().join("organize.lock"), b"1").unwrap();
    // Never truncate the live mmap'd `memory.db-shm` file directly (causes SIGBUS on POSIX);
    // verify real read-only WAL access does not trigger the watcher either.
    let reader = MemoryDb::open(tmp.path().join("memory.db")).unwrap();
    let _ = reader.latest_cache_event_id().unwrap();
    let _ = reader.latest_event_id().unwrap();
    drop(reader);
    assert!(
        rx.recv_timeout(Duration::from_millis(250)).is_err(),
        "unrelated files and read-only DB opens must not trigger db signal watcher"
    );

    db.record_cache_event(&NewCacheEvent {
        tier: "l0".to_string(),
        channel: "cli".to_string(),
        agent: "codex".to_string(),
        project: "demo".to_string(),
        session_id: "s1".to_string(),
        session_title: "Demo".to_string(),
        operation: "read".to_string(),
        action: "context".to_string(),
        hit: true,
        items_returned: 1,
        tokens_served: 10,
        latency_ms: 2,
        detail: "ok".to_string(),
    })
    .unwrap();
    assert!(signal_path.exists());
    assert!(
        rx.recv_timeout(Duration::from_secs(5)).is_ok(),
        "record_cache_event should trigger db signal watcher"
    );

    thread::sleep(Duration::from_millis(100));
    while rx.try_recv().is_ok() {}

    let ev = NewEvent {
        event_uid: "uid-live-signal-1".to_string(),
        source: "claude".to_string(),
        session_id: "sess-live-1".to_string(),
        project: "demo".to_string(),
        project_path: "/tmp/demo".to_string(),
        title: "Live Signal".to_string(),
        role: "user".to_string(),
        content: "hello".to_string(),
        raw_tool_summary: String::new(),
        ts: "2026-12-28T00:00:00Z".to_string(),
        ts_epoch: 1_798_416_000,
        origin_path: "/tmp/demo.jsonl".to_string(),
        meta_json: "{}".to_string(),
    };
    let (inserted, ignored) = db.insert_events_batch(&[ev.clone()]).unwrap();
    assert_eq!((inserted, ignored), (1, 0));
    assert!(
        rx.recv_timeout(Duration::from_secs(5)).is_ok(),
        "insert_events_batch with inserted > 0 should trigger db signal watcher"
    );

    let before_dup = fs::read_to_string(&signal_path).unwrap();
    let (inserted2, ignored2) = db.insert_events_batch(&[ev]).unwrap();
    assert_eq!((inserted2, ignored2), (0, 1));
    let after_dup = fs::read_to_string(&signal_path).unwrap();
    assert_eq!(
        before_dup, after_dup,
        "duplicate insert_events_batch must not rewrite .live-signal"
    );

    thread::sleep(Duration::from_millis(100));
    while rx.try_recv().is_ok() {}

    upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".to_string(),
            project: "demo".to_string(),
            tier: "l1".to_string(),
            kind: "decision".to_string(),
            title: "Signal on upsert".to_string(),
            summary: "verify doorbell".to_string(),
            body: "verify upsert_memory rings .live-signal".to_string(),
            status: Some("active".to_string()),
            auto_load: false,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".to_string()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    assert!(
        rx.recv_timeout(Duration::from_secs(5)).is_ok(),
        "upsert_memory should trigger db signal watcher"
    );
}
