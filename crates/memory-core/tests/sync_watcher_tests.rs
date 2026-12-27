use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use memory_core::sync::sync_changed_paths;
use memory_core::{
    AdapterRoots, AppConfig, CustomSourceConfig, MemoryDb, SessionFilter, SourceKind,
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
