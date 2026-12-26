use std::fs;
use std::io::Write;

use flate2::write::GzEncoder;
use flate2::Compression;
use memory_core::adapters::trae_cn::capture_trae_hook_event;
use memory_core::{
    list_native_memories, sync_all, sync_source, AdapterRoots, AppConfig, MemoryDb, SearchQuery,
    SourceKind,
};
use rusqlite::{params, Connection};
use serde_json::json;
use tempfile::TempDir;

#[test]
fn syncs_all_nine_new_local_agent_adapters_and_cursor_rules() {
    let tmp = TempDir::new().unwrap();
    let r = tmp.path();
    let roots = AdapterRoots::under_root(r);
    let db = MemoryDb::open_in_memory().unwrap();

    // 1. Cursor: workspaceStorage ItemTable tabs + globalStorage cursorDiskKV + chunked headers + Lexical richText
    let ws_dir = roots.cursor_workspace_storage_dir.join("ws-alpha");
    fs::create_dir_all(&ws_dir).unwrap();
    fs::write(
        ws_dir.join("workspace.json"),
        json!({ "folder": "file:///Users/dev/alpha-cursor" }).to_string(),
    )
    .unwrap();
    let ws_conn = Connection::open(ws_dir.join("state.vscdb")).unwrap();
    ws_conn
        .execute(
            "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT)",
            [],
        )
        .unwrap();
    let chatdata = json!({
        "tabs": [{
            "tabId": "tab-1",
            "chatTitle": "Cursor Tab Chat",
            "bubbles": [
                { "id": "b1", "type": 1, "richText": json!({"root":{"children":[{"text":"Cursor lexical prompt"}]}}).to_string(), "timestamp": 1765000001000i64 },
                { "id": "b2", "type": 2, "text": "Cursor tab reply", "timestamp": 1765000002000i64 }
            ]
        }]
    });
    ws_conn
        .execute(
            "INSERT INTO ItemTable(key,value) VALUES('workbench.panel.aichat.view.aichat.chatdata', ?1)",
            params![chatdata.to_string()],
        )
        .unwrap();
    drop(ws_conn);

    let global_dir = roots
        .cursor_workspace_storage_dir
        .parent()
        .unwrap()
        .join("globalStorage");
    fs::create_dir_all(&global_dir).unwrap();
    let g_conn = Connection::open(global_dir.join("state.vscdb")).unwrap();
    g_conn
        .execute_batch(
            "CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE composerHeaders (composerId TEXT PRIMARY KEY, workspaceId TEXT, createdAt INTEGER, lastUpdatedAt INTEGER, isArchived INTEGER, isSubagent INTEGER, recency INTEGER, subagentTypeName TEXT, value TEXT);",
        )
        .unwrap();
    let comp = json!({
        "composerId": "c1",
        "name": "Chunked Composer",
        "fullConversationHeadersOnly": [],
        "headerLog": { "count": 2, "chunkCount": 1 }
    });
    g_conn
        .execute(
            "INSERT INTO cursorDiskKV(key,value) VALUES('composerData:c1', ?1)",
            params![comp.to_string()],
        )
        .unwrap();
    g_conn
        .execute(
            "INSERT INTO cursorDiskKV(key,value) VALUES('composerConvHeaders:c1:000000', ?1)",
            params![json!([{"bubbleId":"cb1","type":1},{"bubbleId":"cb2","type":2}]).to_string()],
        )
        .unwrap();
    g_conn
        .execute(
            "INSERT INTO cursorDiskKV(key,value) VALUES('bubbleId:c1:cb1', ?1)",
            params![json!({"bubbleId":"cb1","type":1,"text":"Chunked cursor question"}).to_string()],
        )
        .unwrap();
    g_conn
        .execute(
            "INSERT INTO cursorDiskKV(key,value) VALUES('bubbleId:c1:cb2', ?1)",
            params![json!({"bubbleId":"cb2","type":2,"text":"Chunked cursor answer"}).to_string()],
        )
        .unwrap();
    g_conn
        .execute(
            "INSERT INTO composerHeaders VALUES('c1','ws-alpha',1,2,0,0,2,'','{}')",
            [],
        )
        .unwrap();
    drop(g_conn);

    // Cursor native global rules
    fs::create_dir_all(&roots.native_memories.cursor_rules_dir).unwrap();
    fs::write(
        roots.native_memories.cursor_rules_dir.join("rust.mdc"),
        "---\ndescription: Rust rules\n---\n# Strict Zero Warnings\nAlways keep cargo test warning-free.\n",
    )
    .unwrap();

    // 2. Gemini CLI: JSON (with <system-reminder> + .project_root) + JSONL
    let gem_proj = roots.gemini_cli_dir.join("proj-gem");
    let gem_chats = gem_proj.join("chats");
    fs::create_dir_all(&gem_chats).unwrap();
    fs::write(gem_proj.join(".project_root"), "/Users/dev/gem-app\n").unwrap();
    fs::write(
        gem_chats.join("session-2026-01-01-abcd1234.json"),
        json!({
            "sessionId": "gem-1",
            "summary": "Gemini JSON chat",
            "messages": [
                { "id": "m1", "type": "user", "content": [{"text": "<system-reminder>hide</system-reminder>Gemini hello"}] },
                { "id": "m2", "type": "gemini", "content": [{"text": "Gemini reply"}] }
            ]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        gem_chats.join("session-2026-01-02-efgh5678.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"sessionId":"gem-2","summary":"Gemini JSONL chat","type":"user","content":"JSONL question"}),
            json!({"sessionId":"gem-2","type":"gemini","content":"JSONL answer"})
        ),
    )
    .unwrap();

    // 3. WorkBuddy: strip <system-reminder> & <user_query> for title, skip agent-*.jsonl
    let wb_proj = roots.workbuddy_projects_dir.join("Users-dev-wb-app");
    fs::create_dir_all(&wb_proj).unwrap();
    fs::write(
        wb_proj.join("wb1.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type":"message","role":"user","sessionId":"wb-1","cwd":"/Users/dev/wb-app","content":[{"type":"text","text":"<system-reminder>sys</system-reminder><user_query>Clean WB Title</user_query>"}]}),
            json!({"type":"message","role":"assistant","sessionId":"wb-1","cwd":"/Users/dev/wb-app","content":[{"type":"text","text":"WB reply ok"}]})
        ),
    )
    .unwrap();
    fs::write(
        wb_proj.join("agent-sub.jsonl"),
        json!({"type":"message","role":"user","sessionId":"wb-sub","content":"should skip"}).to_string(),
    )
    .unwrap();

    // 4. Hermes: state.db with display_order dedup, active/compacted, hidden, and \x00json:
    fs::create_dir_all(roots.hermes_db_path.parent().unwrap()).unwrap();
    let h_conn = Connection::open(&roots.hermes_db_path).unwrap();
    h_conn
        .execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT, cwd TEXT, title TEXT, started_at REAL, hidden INTEGER DEFAULT 0);
             CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, role TEXT, content TEXT, timestamp REAL, active INTEGER DEFAULT 1, compacted INTEGER DEFAULT 0, display_order INTEGER, display_kind TEXT, _compressed_summary INTEGER DEFAULT 0, display_metadata TEXT);",
        )
        .unwrap();
    h_conn
        .execute(
            "INSERT INTO sessions VALUES('h1','cli','/Users/dev/hermes-app','Hermes Session',1765000000.0,0)",
            [],
        )
        .unwrap();
    h_conn
        .execute(
            "INSERT INTO messages(session_id,role,content,timestamp,active,compacted,display_order,display_kind,_compressed_summary,display_metadata) VALUES
             ('h1','user','old superseded',1765000001.0,0,0,1,NULL,0,NULL),
             ('h1','user','latest display turn',1765000002.0,1,0,1,NULL,0,NULL),
             ('h1','assistant','hidden turn',1765000003.0,1,0,2,'hidden',0,NULL)",
            [],
        )
        .unwrap();
    h_conn
        .execute(
            "INSERT INTO messages(session_id,role,content,timestamp,active,compacted,display_order,display_kind,_compressed_summary,display_metadata) VALUES ('h1','assistant',?1,1765000004.0,1,0,3,NULL,0,NULL)",
            params!["\u{0000}json:[{\"type\":\"text\",\"text\":\"multimodal reply\"}]"],
        )
        .unwrap();
    drop(h_conn);

    // 5. Pi CLI: tree branching (ignore abandoned branch + changes.jsonl)
    let pi_dir = roots.pi_sessions_dir.join("--Users-dev-pi-app--");
    fs::create_dir_all(&pi_dir).unwrap();
    fs::write(
        pi_dir.join("2026-01-01_pi1.jsonl"),
        [
            json!({"type":"session","version":3,"id":"pi-s1","cwd":"/Users/dev/pi-app"}).to_string(),
            json!({"type":"message","id":"n1","parentId":"","message":{"role":"user","content":[{"type":"text","text":"root prompt"}]}}).to_string(),
            json!({"type":"message","id":"n2-dead","parentId":"n1","message":{"role":"assistant","content":[{"type":"text","text":"abandoned branch reply"}]}}).to_string(),
            json!({"type":"message","id":"n2-live","parentId":"n1","message":{"role":"assistant","content":[{"type":"text","text":"active branch reply"}]}}).to_string(),
        ]
        .join("\n"),
    )
    .unwrap();
    fs::write(pi_dir.join("changes.jsonl"), "{\"type\":\"change\"}\n").unwrap();

    // 6. oh-my-pi: 256-byte title slot + .jsonl.gz + skip changes.jsonl.gz
    let omp_dir = roots.omp_sessions_dir.join("-Users-dev-omp-app");
    fs::create_dir_all(&omp_dir).unwrap();
    let omp_content = [
        json!({"type":"title","v":1,"source":"user","title":"OMP GZ Title","pad":""}).to_string(),
        json!({"type":"session","version":3,"id":"omp-s1","cwd":"/Users/dev/omp-app","title":"OMP GZ Title"}).to_string(),
        json!({"type":"message","id":"o1","parentId":"","message":{"role":"user","content":[{"type":"text","text":"omp gz question"}]}}).to_string(),
        json!({"type":"message","id":"o2","parentId":"o1","message":{"role":"assistant","content":[{"type":"text","text":"omp gz answer"}]}}).to_string(),
    ]
    .join("\n");
    let mut gz = GzEncoder::new(
        fs::File::create(omp_dir.join("2026-01-01_omp1.jsonl.gz")).unwrap(),
        Compression::default(),
    );
    gz.write_all(omp_content.as_bytes()).unwrap();
    gz.finish().unwrap();
    let mut gz_skip = GzEncoder::new(
        fs::File::create(omp_dir.join("changes.jsonl.gz")).unwrap(),
        Compression::default(),
    );
    gz_skip.write_all(b"{}\n").unwrap();
    gz_skip.finish().unwrap();

    // 7. Qwen Work: .jsonl, .json, and ignore settings.json / mcp.json
    let qw_dir = &roots.qwen_work_dirs[0];
    fs::create_dir_all(qw_dir).unwrap();
    fs::write(
        qw_dir.join("settings.json"),
        json!({"messages":[{"role":"user","content":"must ignore settings"}]}).to_string(),
    )
    .unwrap();
    fs::write(
        qw_dir.join("mcp.json"),
        json!({"messages":[{"role":"user","content":"must ignore mcp"}]}).to_string(),
    )
    .unwrap();
    fs::write(
        qw_dir.join("chat.json"),
        json!({
            "id": "qw-json-1",
            "title": "Qwen JSON",
            "cwd": "/Users/dev/qw-app",
            "history": [
                {"role":"user","content":"qwen json question"},
                {"role":"qwen","content":"qwen json answer"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        qw_dir.join("chat.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type":"message","role":"user","sessionId":"qw-jl-1","cwd":"/Users/dev/qw-app","content":"qwen jsonl question"}),
            json!({"type":"message","role":"assistant","sessionId":"qw-jl-1","cwd":"/Users/dev/qw-app","content":"qwen jsonl answer"})
        ),
    )
    .unwrap();

    // 8. Trae CN: hook capture (with secret redaction) + markdown with fenced code block
    let trae_dir = &roots.trae_cn_capture_dirs[0];
    let hook_ok = capture_trae_hook_event(
        trae_dir,
        json!({
            "session_id": "trae-s1",
            "hook_event_name": "UserPromptSubmit",
            "cwd": "/Users/dev/trae-app",
            "prompt": "Trae prompt with sk-1234567890abcdefghijklmnop"
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    assert!(hook_ok);
    capture_trae_hook_event(
        trae_dir,
        json!({
            "session_id": "trae-s1",
            "hook_event_name": "Stop",
            "cwd": "/Users/dev/trae-app",
            "last_assistant_message": "Trae reply done"
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    fs::write(
        trae_dir.join("export.md"),
        "# Trae MD Title\n\n**User**: real md question\n```md\nUser: inside code block\n```\n**Trae**: real md answer\n",
    )
    .unwrap();

    // 9. Grok Bot: nested responses[].response
    fs::create_dir_all(&roots.grok_bot_exports_dir).unwrap();
    fs::write(
        roots.grok_bot_exports_dir.join("grok1.json"),
        json!({
            "conversationId": "gb-1",
            "title": "Grok Export",
            "cwd": "/Users/dev/grok-app",
            "responses": [
                {"response":{"role":"human","message":"grok question"}},
                {"response":{"role":"grok","message":"grok answer"}}
            ]
        })
        .to_string(),
    )
    .unwrap();

    let report = sync_all(&db, &roots, &AppConfig::default()).unwrap();
    assert!(!report.paused);
    assert!(report.total_inserted >= 20, "expected >=20 events, got {}", report.total_inserted);

    let search = |source: &str, q: &str| {
        db.search_events(&SearchQuery {
            text: q.into(),
            source: Some(source.into()),
            limit: Some(10),
            ..Default::default()
        })
        .unwrap()
    };

    assert!(!search("cursor", "lexical prompt").is_empty());
    assert!(!search("cursor", "Chunked cursor answer").is_empty());
    assert!(!search("gemini_cli", "Gemini hello").is_empty());
    assert!(!search("gemini_cli", "JSONL answer").is_empty());
    let wb_hits = search("workbuddy", "WB reply ok");
    assert_eq!(wb_hits.len(), 1);
    assert_eq!(wb_hits[0].title, "Clean WB Title");
    assert!(search("workbuddy", "should skip").is_empty());

    assert!(!search("hermes", "latest display turn").is_empty());
    assert!(search("hermes", "old superseded").is_empty());
    assert!(search("hermes", "hidden turn").is_empty());
    assert!(!search("hermes", "multimodal reply").is_empty());

    assert!(!search("pi", "active branch reply").is_empty());
    assert!(search("pi", "abandoned branch reply").is_empty());
    assert!(!search("omp", "omp gz answer").is_empty());

    assert!(!search("qwen_work", "qwen json answer").is_empty());
    assert!(!search("qwen_work", "qwen jsonl answer").is_empty());
    assert!(search("qwen_work", "must ignore").is_empty());

    let trae_hook_hits = search("trae_cn", "Trae prompt");
    assert_eq!(trae_hook_hits.len(), 1);
    assert!(!trae_hook_hits[0].snippet.contains("sk-1234567890"));
    assert!(!search("trae_cn", "real md answer").is_empty());

    assert!(!search("grok_bot", "grok answer").is_empty());

    // Verify Cursor native rule adoption
    let rules = list_native_memories(&db, Some("global"), None, Some("cursor"), false).unwrap();
    assert_eq!(rules.len(), 1);
    assert!(rules[0].body.contains("Strict Zero Warnings"));
}

#[test]
fn enhances_existing_adapters_codex_agy_opencode_dsh_zcode() {
    let tmp = TempDir::new().unwrap();
    let roots = AdapterRoots::under_root(tmp.path());
    let db = MemoryDb::open_in_memory().unwrap();
    let cfg = AppConfig::default();

    // Codex archived_sessions + .jsonl.zst
    fs::create_dir_all(&roots.codex_archived_sessions_dir).unwrap();
    let codex_jsonl = [
        json!({"type":"session_meta","payload":{"id":"cdx-zst","cwd":"/Users/dev/cdx"}}).to_string(),
        json!({"timestamp":"2026-01-01T00:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"codex archived compressed"}]}}).to_string(),
    ]
    .join("\n");
    let compressed = zstd::stream::encode_all(codex_jsonl.as_bytes(), 3).unwrap();
    fs::write(
        roots
            .codex_archived_sessions_dir
            .join("rollout-2026-01-01T00-00-00-cdx.jsonl.zst"),
        compressed,
    )
    .unwrap();
    let st = sync_source(&db, &roots, SourceKind::Codex, &cfg).unwrap();
    assert_eq!(st.events_inserted, 1);

    // Antigravity extra dir + transcript_full.jsonl fallback (no transcript.jsonl sibling)
    let agy_logs = roots.antigravity_extra_dirs[0]
        .join("conv-full-1")
        .join(".system_generated/logs");
    fs::create_dir_all(&agy_logs).unwrap();
    fs::write(
        agy_logs.join("transcript_full.jsonl"),
        json!({"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nAGY full fallback test\n</USER_REQUEST>"}).to_string(),
    )
    .unwrap();
    let st = sync_source(&db, &roots, SourceKind::Antigravity, &cfg).unwrap();
    assert_eq!(st.events_inserted, 1);

    // OpenCode legacy storage/session + split message/part
    let oc_sess = roots.opencode_storage_dir.join("session/proj");
    let oc_msg = roots.opencode_storage_dir.join("message/oc-leg-1");
    let oc_part = roots.opencode_storage_dir.join("part/oc-m1");
    fs::create_dir_all(&oc_sess).unwrap();
    fs::create_dir_all(&oc_msg).unwrap();
    fs::create_dir_all(&oc_part).unwrap();
    fs::write(
        oc_sess.join("oc-leg-1.json"),
        json!({"id":"oc-leg-1","directory":"/Users/dev/oc","title":"Legacy OC"}).to_string(),
    )
    .unwrap();
    fs::write(
        oc_msg.join("oc-m1.json"),
        json!({"id":"oc-m1","role":"user","time":{"created":1765000000000i64}}).to_string(),
    )
    .unwrap();
    fs::write(
        oc_part.join("p1.json"),
        json!({"type":"text","text":"OpenCode split part text"}).to_string(),
    )
    .unwrap();
    let st = sync_source(&db, &roots, SourceKind::Opencode, &cfg).unwrap();
    assert_eq!(st.events_inserted, 1);

    // DSH plain uncompressed .jsonl
    let dsh_sess = roots.dsh_sessions_dir.join("--proj--/s-plain");
    fs::create_dir_all(&dsh_sess).unwrap();
    fs::write(
        dsh_sess.join("session.jsonl"),
        [
            json!({"type":"session","id":"dsh-plain-1","cwd":"/Users/dev/dsh"}).to_string(),
            json!({"type":"user/message","seq":1,"data":{"id":"u1","content":[{"type":"text","text":"DSH plain jsonl message"}]}}).to_string(),
        ]
        .join("\n"),
    )
    .unwrap();
    let st = sync_source(&db, &roots, SourceKind::Dsh, &cfg).unwrap();
    assert_eq!(st.events_inserted, 1);

    // ZCode generic SQLite schema fallback (sessions + messages)
    fs::create_dir_all(roots.zcode_db_path.parent().unwrap()).unwrap();
    let zc = Connection::open(&roots.zcode_db_path).unwrap();
    zc.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, cwd TEXT);
         CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, created_at INTEGER);
         INSERT INTO sessions VALUES('zc-g1','Generic ZCode','/Users/dev/zc');
         INSERT INTO messages VALUES('zm1','zc-g1','human','ZCode generic schema question',1765000000000);",
    )
    .unwrap();
    drop(zc);
    let st = sync_source(&db, &roots, SourceKind::Zcode, &cfg).unwrap();
    assert_eq!(st.events_inserted, 1);
}
