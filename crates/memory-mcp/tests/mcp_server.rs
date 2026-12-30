use std::io::{BufReader, Cursor};

use memory_core::{
    sync_native_memories, MemoryDb, MemoryHome, NativeMemoryRoots, NewEvent, TargetRoots,
};
use memory_mcp::{serve_io, McpScope, McpServer};
use serde_json::{json, Value};
use tempfile::TempDir;

fn setup_server(scope: McpScope) -> (TempDir, McpServer, i64) {
    let dir = TempDir::new().expect("tempdir");
    let home = MemoryHome::from_path(dir.path().join("mhome"));
    let db = MemoryDb::open_home(&home).expect("open db");
    let targets = TargetRoots::under_root(dir.path().join("targets"));

    let events = vec![
        NewEvent {
            event_uid: "ev-1".into(),
            source: "claude".into(),
            session_id: "sess-alpha".into(),
            project: "alpha".into(),
            project_path: "/work/alpha".into(),
            title: "Rust 搜索优化".into(),
            role: "user".into(),
            content: "请帮我优化中文全文检索 BM25 排序，token=sk-1234567890abcdefghijklmnop".into(),
            raw_tool_summary: "read_file".into(),
            ts: "2026-12-01T10:00:00Z".into(),
            ts_epoch: 1796119200,
            origin_path: "/fake/alpha.jsonl".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "ev-2".into(),
            source: "claude".into(),
            session_id: "sess-alpha".into(),
            project: "alpha".into(),
            project_path: "/work/alpha".into(),
            title: "Rust 搜索优化".into(),
            role: "assistant".into(),
            content: "已改用 overlapping bigram 分词并调整 bm25 权重。".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-01T10:01:00Z".into(),
            ts_epoch: 1796119260,
            origin_path: "/fake/alpha.jsonl".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "ev-3".into(),
            source: "codex".into(),
            session_id: "sess-beta".into(),
            project: "beta".into(),
            project_path: "/work/beta".into(),
            title: "Beta API".into(),
            role: "user".into(),
            content: "Implement rate limiting middleware for beta service".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-02T10:00:00Z".into(),
            ts_epoch: 1796205600,
            origin_path: "/fake/beta.jsonl".into(),
            meta_json: "{}".into(),
        },
        NewEvent {
            event_uid: "ev-4".into(),
            source: "claude".into(),
            session_id: "sess-priv".into(),
            project: "alpha".into(),
            project_path: "/work/alpha".into(),
            title: "Private Note".into(),
            role: "user".into(),
            content: "Sensitive secret note should stay private".into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-03T10:00:00Z".into(),
            ts_epoch: 1796292000,
            origin_path: "/fake/priv.jsonl".into(),
            meta_json: "{}".into(),
        },
    ];
    db.insert_events_batch(&events).expect("seed events");
    db.set_session_private("sess-priv", true).expect("set private");

    let first_ev_id = db
        .get_session_detail("sess-alpha", 10)
        .unwrap()
        .unwrap()
        .events[0]
        .id;

    let server = McpServer::new(db, home, scope).with_targets(targets);
    (dir, server, first_ev_id)
}

fn call_tool(server: &McpServer, id: i64, name: &str, args: Value) -> (bool, Value) {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": args }
    });
    let resp = server.handle_message(&req).expect("response");
    let result = resp.get("result").expect("result");
    let is_error = result.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let text = result["content"][0]["text"].as_str().unwrap_or("{}");
    let parsed: Value = serde_json::from_str(text).expect("tool json payload");
    (is_error, parsed)
}

#[test]
fn stdio_newline_and_protocol_basics() {
    let (_dir, server, _) = setup_server(McpScope::Archive);
    let input = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}).to_string(),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string(),
        json!({"jsonrpc":"2.0","id":2,"method":"ping"}).to_string(),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}).to_string(),
        json!({"jsonrpc":"2.0","id":4,"method":"no/such"}).to_string(),
        "{broken json".to_string(),
    ]
    .join("\n")
        + "\n";

    let mut out = Vec::new();
    serve_io(&server, BufReader::new(Cursor::new(input.as_bytes())), &mut out).expect("serve");
    let lines: Vec<&str> = std::str::from_utf8(&out).unwrap().lines().collect();
    // notification emits no line: expect 5 responses (init, ping, tools/list, method_not_found, parse_error)
    assert_eq!(lines.len(), 5);

    let init: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["serverInfo"]["name"], "memory-recall");

    let ping: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(ping["result"], json!({}));

    let tools: Value = serde_json::from_str(lines[2]).unwrap();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "memory_describe",
        "memory_search",
        "memory_sql_query",
        "memory_overview",
        "memory_session_read",
        "memory_handoff",
        "get_project_context",
        "propose_project_memory",
        "memory_l0_read",
        "memory_l0_write",
        "memory_l0_invalidate",
        "memory_l1_read",
        "memory_l1_write",
        "memory_transfer_native",
        "memory_distill_project",
        "memory_list_native_memories",
        "memory_adopt_native_memory",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
    assert_eq!(names.len(), 17);

    let missing: Value = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(missing["error"]["code"], -32601);

    let parse_err: Value = serde_json::from_str(lines[4]).unwrap();
    assert_eq!(parse_err["error"]["code"], -32700);
}

#[test]
fn stdio_content_length_framing() {
    let (_dir, server, _) = setup_server(McpScope::Archive);
    let body = json!({"jsonrpc":"2.0","id":7,"method":"ping"}).to_string();
    let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
    let mut out = Vec::new();
    serve_io(&server, BufReader::new(Cursor::new(frame.as_bytes())), &mut out).unwrap();
    let resp_str = String::from_utf8(out).unwrap();
    assert!(resp_str.starts_with("Content-Length: "));
    let json_part = resp_str.split("\r\n\r\n").nth(1).unwrap();
    let parsed: Value = serde_json::from_str(json_part).unwrap();
    assert_eq!(parsed["id"], 7);
    assert_eq!(parsed["result"], json!({}));
}

#[test]
fn tools_sql_guard_traces_and_workflows() {
    let (dir, server, first_ev_id) = setup_server(McpScope::Archive);

    // describe
    let (err, desc) = call_tool(&server, 1, "memory_describe", json!({}));
    assert!(!err);
    assert_eq!(desc["overview"]["total_sessions"], 3);
    assert!(!desc["schema"].as_array().unwrap().is_empty());

    // search (CJK + private excluded)
    let (err, search) = call_tool(&server, 2, "memory_search", json!({"query": "全文检索"}));
    assert!(!err);
    assert_eq!(search["count"], 1);
    assert_eq!(search["hits"][0]["session_id"], "sess-alpha");

    // overview
    let (err, ov) = call_tool(&server, 3, "memory_overview", json!({}));
    assert!(!err);
    assert_eq!(ov["stats"]["total_events"], 4);

    // sql read succeeds
    let (err, sql_ok) = call_tool(
        &server,
        4,
        "memory_sql_query",
        json!({"sql": "SELECT session_id, project FROM sessions ORDER BY session_id"}),
    );
    assert!(!err);
    assert_eq!(sql_ok["row_count"], 3);

    // sql write rejected & traced
    let (err, sql_bad) = call_tool(
        &server,
        5,
        "memory_sql_query",
        json!({"sql": "DELETE FROM sessions"}),
    );
    assert!(err);
    assert!(sql_bad["error"].as_str().unwrap().contains("SELECT"));

    // session read pagination & private rejection
    let (err, sr) = call_tool(
        &server,
        6,
        "memory_session_read",
        json!({"session_id": "sess-alpha", "offset": 1, "limit": 1}),
    );
    assert!(!err);
    assert_eq!(sr["returned"], 1);
    assert_eq!(sr["total_matching_events"], 2);

    let (err, priv_sr) = call_tool(
        &server,
        7,
        "memory_session_read",
        json!({"session_id": "sess-priv"}),
    );
    assert!(err);
    assert!(priv_sr["error"].as_str().unwrap().contains("private"));

    // L0 write / read / invalidate
    let (err, l0w) = call_tool(
        &server,
        8,
        "memory_l0_write",
        json!({"project": "alpha", "body": "Alpha uses Rust FTS5 bigram search.", "source_agent": "claude"}),
    );
    assert!(!err);
    assert_eq!(l0w["tier"], "l0");

    let (err, l0r) = call_tool(&server, 9, "memory_l0_read", json!({"project": "alpha"}));
    assert!(!err);
    assert!(l0r["l0"]["body"].as_str().unwrap().contains("FTS5"));

    let (err, l0i) = call_tool(&server, 10, "memory_l0_invalidate", json!({"project": "alpha"}));
    assert!(!err);
    assert_eq!(l0i["status"], "stale");

    // Re-write L0 for context & resource read
    let (err, _) = call_tool(
        &server,
        11,
        "memory_l0_write",
        json!({"project": "alpha", "body": "Alpha active brief"}),
    );
    assert!(!err);

    // L1 write + propose conflict detection + redaction in trace args
    let (err, l1w) = call_tool(
        &server,
        12,
        "memory_l1_write",
        json!({
            "project": "alpha",
            "title": "FTS5 Tokenizer Strategy",
            "body": "Use overlapping CJK bigrams and preserve ASCII tokens."
        }),
    );
    assert!(!err);
    assert_eq!(l1w["status"], "active");

    let (err, l1r) = call_tool(&server, 13, "memory_l1_read", json!({"project": "alpha"}));
    assert!(!err);
    assert_eq!(l1r["count"], 1);

    let (err, prop) = call_tool(
        &server,
        14,
        "propose_project_memory",
        json!({
            "project": "alpha",
            "title": "FTS5 Tokenizer Strategy",
            "body": "Switch to trigram tokenizer, api_key=sk-99999999999999999999999999"
        }),
    );
    assert!(!err);
    assert_eq!(prop["status"], "conflict");
    assert!(!prop["body"].as_str().unwrap().contains("sk-99999999999999999999999999"));

    // Handoff save + active next + repo file
    let repo_dir = dir.path().join("alpha-repo");
    let (err, ho) = call_tool(
        &server,
        15,
        "memory_handoff",
        json!({
            "project": "alpha",
            "target_agent": "codex",
            "session_ids": ["sess-alpha"],
            "event_ids": [first_ev_id],
            "next_steps": "Verify bigram recall on mixed CJK queries",
            "save": true,
            "set_active_next": true,
            "write_repo_file": repo_dir.to_string_lossy()
        }),
    );
    assert!(!err);
    assert_eq!(ho["saved"], true);
    assert_eq!(ho["handoff"]["is_active_next"], true);
    assert!(repo_dir.join(".ai-memory/HANDOFF.md").exists());

    // Project context
    let (err, ctx) = call_tool(
        &server,
        16,
        "get_project_context",
        json!({"project": "alpha", "budget_tokens": 2000}),
    );
    assert!(!err);
    assert_eq!(ctx["conflict_count"], 1);
    assert!(ctx["active_handoff"].is_object());
    assert!(ctx["l0_summary"].is_object());

    // Transfer native dry-run (default) -> secrets already redacted at ingest; no files created
    let (err, dry) = call_tool(
        &server,
        17,
        "memory_transfer_native",
        json!({"session_id": "sess-alpha", "target_agent": "claude"}),
    );
    assert!(!err);
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["secrets_redacted"], 0);
    assert!(!dir.path().join("targets/claude/projects").exists());

    // Transfer native execute -> writes redacted target file with zero raw secret leaks
    let (err, exec) = call_tool(
        &server,
        18,
        "memory_transfer_native",
        json!({"session_id": "sess-alpha", "target_agent": "claude", "dry_run": false}),
    );
    assert!(!err);
    assert_eq!(exec["reused"], false);
    assert_eq!(exec["secrets_redacted"], 0);
    let target_path = exec["target_path"].as_str().unwrap();
    let written = std::fs::read_to_string(target_path).unwrap();
    assert!(written.contains("***"));
    assert!(!written.contains("sk-1234567890abcdefghijklmnop"));

    // Verify traces recorded all calls & redacted secret in args_json
    let traces = server.db.list_mcp_traces(50).expect("traces");
    assert_eq!(traces.len(), 18);
    assert!(traces.iter().any(|t| t.tool_name == "memory_sql_query" && t.is_error));
    let prop_trace = traces
        .iter()
        .find(|t| t.tool_name == "propose_project_memory")
        .unwrap();
    assert!(!prop_trace.args_json.contains("sk-99999999999999999999999999"));

    // Verify resources
    let res_list = server
        .handle_message(&json!({"jsonrpc":"2.0","id":20,"method":"resources/list"}))
        .unwrap();
    let uris: Vec<&str> = res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&"memory://projects"));
    assert!(uris.contains(&"memory://l0/hot"));
    assert!(uris.contains(&"memory://project/alpha/context"));
    assert!(uris.contains(&"memory://project/alpha/handoff"));

    for uri in [
        "memory://projects",
        "memory://l0/hot",
        "memory://project/alpha/context",
        "memory://project/alpha/handoff",
    ] {
        let r = server
            .handle_message(&json!({"jsonrpc":"2.0","id":21,"method":"resources/read","params":{"uri": uri}}))
            .unwrap();
        assert!(r["result"]["contents"][0]["text"].is_string(), "failed uri {uri}");
    }

    let missing_res = server
        .handle_message(&json!({"jsonrpc":"2.0","id":22,"method":"resources/read","params":{"uri": "memory://nope"}}))
        .unwrap();
    assert_eq!(missing_res["error"]["code"], -32002);
}

#[test]
fn project_scope_isolation() {
    let (dir, server, _) = setup_server(McpScope::from_project_arg("/work/alpha"));
    assert_eq!(server.scope.project(), Some("alpha"));

    // Seed isolated native memories (alpha, beta, global)
    let nm_roots = NativeMemoryRoots::under_root(dir.path().join("nm"));
    let alpha_md = nm_roots.claude_projects_dir.join("-work-alpha/memory/rule.md");
    std::fs::create_dir_all(alpha_md.parent().unwrap()).unwrap();
    std::fs::write(
        &alpha_md,
        "---\nname: Alpha Rule\ntype: feedback\noriginSessionId: sess-alpha\n---\nKeep alpha modular.\n",
    )
    .unwrap();
    let beta_md = nm_roots.claude_projects_dir.join("-work-beta/memory/rule.md");
    std::fs::create_dir_all(beta_md.parent().unwrap()).unwrap();
    std::fs::write(
        &beta_md,
        "---\nname: Beta Rule\ntype: feedback\noriginSessionId: sess-beta\n---\nKeep beta fast.\n",
    )
    .unwrap();
    std::fs::create_dir_all(nm_roots.dsh_agents_md.parent().unwrap()).unwrap();
    std::fs::write(&nm_roots.dsh_agents_md, "Prefer concise Chinese output.\n").unwrap();
    sync_native_memories(&server.db, &nm_roots).unwrap();

    // Project-scoped list sees alpha + global, never beta
    let (err, nm_list) = call_tool(&server, 10, "memory_list_native_memories", json!({"include_global": true}));
    assert!(!err);
    assert_eq!(nm_list["count"], 2);
    let beta_id = memory_core::list_native_memories(&server.db, Some("project"), Some("beta"), None, false)
        .unwrap()[0]
        .id
        .clone();
    let alpha_id = memory_core::list_native_memories(&server.db, Some("project"), Some("alpha"), None, false)
        .unwrap()[0]
        .id
        .clone();

    // Project-scoped adopt rejects beta, allows alpha (idempotent)
    let (err, bad_adopt) = call_tool(&server, 11, "memory_adopt_native_memory", json!({"native_id": beta_id}));
    assert!(err);
    assert!(bad_adopt["error"].as_str().unwrap().contains("outside scoped project"));

    let (err, ok_adopt1) = call_tool(&server, 12, "memory_adopt_native_memory", json!({"native_id": alpha_id, "auto_load": true}));
    assert!(!err);
    let (err, ok_adopt2) = call_tool(&server, 13, "memory_adopt_native_memory", json!({"native_id": alpha_id, "auto_load": true}));
    assert!(!err);
    assert_eq!(ok_adopt1["id"], ok_adopt2["id"]);

    // Search pinned to alpha cannot query beta
    let (err, res) = call_tool(&server, 1, "memory_search", json!({"query": "rate", "project": "beta"}));
    assert!(err);
    assert!(res["error"].as_str().unwrap().contains("pinned"));

    // Default search only finds alpha
    let (err, res) = call_tool(&server, 2, "memory_search", json!({"query": "rate"}));
    assert!(!err);
    assert_eq!(res["count"], 0);

    // Reading beta session denied
    let (err, res) = call_tool(&server, 3, "memory_session_read", json!({"session_id": "sess-beta"}));
    assert!(err);
    assert!(res["error"].as_str().unwrap().contains("outside scoped project"));

    // Reading beta context resource denied
    let resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "resources/read",
            "params": { "uri": "memory://project/beta/context" }
        }))
        .unwrap();
    assert_eq!(resp["error"]["code"], -32602);
}

#[test]
fn mcp_records_cache_events_with_client_agent() {
    let (_dir, server, _) = setup_server(McpScope::Archive);
    let init = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "claude-code", "version": "1.0" }
            }
        }))
        .unwrap();
    assert!(init["result"].is_object());

    // Populate L0 and L1 (writes emit operation="write" events for the live route canvas, NOT read stats)
    let (err, _) = call_tool(
        &server,
        2,
        "memory_l0_write",
        json!({"project": "alpha", "body": "Alpha brief for hit telemetry."}),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &server,
        3,
        "memory_l1_write",
        json!({"project": "alpha", "title": "Hit Card", "body": "Indexed decision card."}),
    );
    assert!(!err);
    let after_writes = server.db.cache_telemetry_summary(None, 20).unwrap();
    assert_eq!(after_writes.total_calls_7d, 0);
    assert_eq!(after_writes.recent_events.len(), 2);
    assert!(after_writes.recent_events.iter().all(|e| e.operation == "write"));

    // Reads emit L0/L1/L2 telemetry tagged with agent="claude"
    let (err, _) = call_tool(
        &server,
        4,
        "get_project_context",
        json!({"project": "alpha", "budget_tokens": 2000}),
    );
    assert!(!err);
    let (err, _) = call_tool(&server, 5, "memory_search", json!({"query": "全文检索"}));
    assert!(!err);
    let (err, _) = call_tool(&server, 6, "memory_search", json!({"query": "nonexistenttermxyz"}));
    assert!(!err);
    let res = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "resources/read",
            "params": { "uri": "memory://l0/hot" }
        }))
        .unwrap();
    assert!(res["result"]["contents"][0]["text"].is_string());

    let summary = server.db.cache_telemetry_summary(None, 20).unwrap();
    assert_eq!(summary.total_calls_7d, 5);
    assert_eq!(summary.total_hits_7d, 4);
    assert_eq!(summary.by_agent.len(), 1);
    assert_eq!(summary.by_agent[0].agent, "claude");
    assert_eq!(summary.by_agent[0].l0_hits_7d, 2);
    assert_eq!(summary.by_agent[0].l1_hits_7d, 1);
    assert_eq!(summary.by_agent[0].l2_hits_7d, 1);
    assert_eq!(summary.by_agent[0].channels, vec!["mcp".to_string()]);
    assert!(server
        .db
        .list_mcp_traces(20)
        .unwrap()
        .iter()
        .any(|t| t.tool_name == "resource:memory://l0/hot" && !t.is_error));
}

#[test]
fn project_scope_hardening_and_outbound_redaction() {
    // Worktree path resolves to canonical repo key `alpha`
    let (dir, server, _) = setup_server(McpScope::from_project_arg(
        "/Users/dev/orca/workspaces/alpha/feat-branch",
    ));
    assert_eq!(server.scope.project(), Some("alpha"));

    // Arbitrary SQL disabled in ProjectScoped mode
    let (err, sql_resp) = call_tool(
        &server,
        1,
        "memory_sql_query",
        json!({"sql": "SELECT session_id FROM sessions"}),
    );
    assert!(err);
    let sql_err = sql_resp["error"].as_str().unwrap();
    assert!(sql_err.contains("disabled"));
    assert!(sql_err.contains("memory_search"));

    // Global preference creation (id=None, kind="preference") IS allowed
    let (err, new_pref) = call_tool(
        &server,
        2,
        "memory_l1_write",
        json!({
            "scope": "global",
            "kind": "preference",
            "title": "Concise Responses",
            "body": "Keep replies concise."
        }),
    );
    assert!(!err, "expected new global preference to succeed: {new_pref}");
    let pref_id = new_pref["id"].as_str().unwrap().to_string();
    assert_eq!(new_pref["scope"], "global");
    assert_eq!(new_pref["kind"], "preference");

    // Global non-preference write rejected
    let (err, bad_global_kind) = call_tool(
        &server,
        3,
        "memory_l1_write",
        json!({
            "scope": "global",
            "kind": "decision",
            "title": "Global Override",
            "body": "Should be rejected."
        }),
    );
    assert!(err);
    assert!(bad_global_kind["error"].as_str().unwrap().contains("preference"));

    // Global overwrite by explicit id rejected
    let (err, bad_global_id) = call_tool(
        &server,
        4,
        "memory_l1_write",
        json!({
            "id": pref_id,
            "scope": "global",
            "kind": "preference",
            "title": "Hijacked Preference",
            "body": "Should be rejected."
        }),
    );
    assert!(err);
    assert!(bad_global_id["error"].as_str().unwrap().contains("overwrite"));

    // Cross-project and cross-tier overwrite by explicit id rejected
    let beta_card = memory_core::upsert_memory(
        &server.db,
        &memory_core::MemoryInput {
            id: None,
            scope: "project".into(),
            project: "beta".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Beta Card".into(),
            summary: String::new(),
            body: "Beta body".into(),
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
    let alpha_l0 = memory_core::write_l0(&server.db, "alpha", "Alpha L0 brief", None).unwrap();

    let (err, hijack_beta) = call_tool(
        &server,
        5,
        "memory_l1_write",
        json!({
            "id": beta_card.id,
            "project": "alpha",
            "title": "Hijack Beta",
            "body": "Should fail"
        }),
    );
    assert!(err);
    assert!(hijack_beta["error"].as_str().unwrap().contains("outside scoped project"));

    let (err, hijack_l0) = call_tool(
        &server,
        6,
        "memory_l1_write",
        json!({
            "id": alpha_l0.id,
            "project": "alpha",
            "title": "Hijack L0",
            "body": "Should fail"
        }),
    );
    assert!(err);
    assert!(hijack_l0["error"].as_str().unwrap().contains("outside scoped project"));

    // memory_handoff rejects write_repo_file outside scoped project directory (and `..` traversal)
    let outside_dir = dir.path().join("beta-repo");
    let (err, bad_ho) = call_tool(
        &server,
        7,
        "memory_handoff",
        json!({
            "project": "alpha",
            "target_agent": "codex",
            "save": true,
            "write_repo_file": outside_dir.to_string_lossy()
        }),
    );
    assert!(err);
    assert!(bad_ho["error"].as_str().unwrap().contains("outside scoped project"));
    assert!(!outside_dir.join(".ai-memory/HANDOFF.md").exists());

    let (err, traversal_ho) = call_tool(
        &server,
        8,
        "memory_handoff",
        json!({
            "project": "alpha",
            "target_agent": "codex",
            "save": true,
            "write_repo_file": "/work/alpha/../beta"
        }),
    );
    assert!(err);
    assert!(traversal_ho["error"].as_str().unwrap().contains(".."));

    // Outbound redaction on tool_session_read, tool_search, and tool_get_project_context
    server
        .db
        .conn()
        .execute(
            "UPDATE sessions SET title = 'Alpha sk-sessrawsecret123456' WHERE session_id = 'sess-alpha'",
            [],
        )
        .unwrap();
    server
        .db
        .conn()
        .execute(
            "UPDATE events SET title = 'Evt sk-evtitleraw123456', content = '中文全文检索 sk-evbodyraw123456', raw_tool_summary = 'Bearer rawbearertoken12345' WHERE event_uid = 'ev-1'",
            [],
        )
        .unwrap();
    server
        .db
        .conn()
        .execute(
            &format!(
                "UPDATE memories SET body = 'Brief sk-l0rawsecret123456', summary = 'Sum sk-l0sumsecret123456' WHERE id = '{}'",
                alpha_l0.id.replace('\'', "''")
            ),
            [],
        )
        .unwrap();

    let (err, sr) = call_tool(
        &server,
        9,
        "memory_session_read",
        json!({"session_id": "sess-alpha"}),
    );
    assert!(!err);
    let sr_str = serde_json::to_string(&sr).unwrap();
    for leaked in [
        "sk-sessrawsecret123456",
        "sk-evtitleraw123456",
        "sk-evbodyraw123456",
        "rawbearertoken12345",
    ] {
        assert!(!sr_str.contains(leaked), "leaked secret {leaked} in session_read: {sr_str}");
    }

    let (err, search) = call_tool(&server, 10, "memory_search", json!({"query": "全文检索"}));
    assert!(!err);
    let search_str = serde_json::to_string(&search).unwrap();
    assert!(!search_str.contains("sk-evbodyraw123456"));
    assert!(!search_str.contains("sk-sessrawsecret123456"));

    let (err, ctx) = call_tool(
        &server,
        11,
        "get_project_context",
        json!({"project": "alpha", "budget_tokens": 2000}),
    );
    assert!(!err);
    let ctx_str = serde_json::to_string(&ctx).unwrap();
    assert!(!ctx_str.contains("sk-l0rawsecret123456"));
    assert!(!ctx_str.contains("sk-l0sumsecret123456"));
}

#[test]
fn mcp_feedback_search_l1_cold_context_similar_and_sql_warning() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mem"));
    home.ensure_dirs().unwrap();
    let db = MemoryDb::open_home(&home).unwrap();
    let server = McpServer::new(db, home, McpScope::Archive);

    let (err, w1) = call_tool(
        &server,
        1,
        "memory_l1_write",
        json!({
            "project": "zoe",
            "title": "Node Grammar Rule",
            "body": "Uses clsLoopNodeGrammar for parsing",
            "auto_load": false
        }),
    );
    assert!(!err);
    assert_eq!(w1["similar_cards"].as_array().unwrap().len(), 0);

    let (err, w2) = call_tool(
        &server,
        2,
        "memory_l1_write",
        json!({
            "project": "zoe",
            "title": "Node Grammar Rule v2",
            "body": "Extra detail on clsLoopNodeGrammar",
            "auto_load": false
        }),
    );
    assert!(!err);
    assert_eq!(w2["similar_cards"].as_array().unwrap().len(), 1);

    let (err, sr) = call_tool(
        &server,
        3,
        "memory_search",
        json!({"project": "zoe", "query": "clsLoopNodeGrammar"}),
    );
    assert!(!err);
    assert_eq!(sr["memory_count"], 2);
    assert_eq!(sr["count"], 0);

    let (err, ctx_default) = call_tool(
        &server,
        4,
        "get_project_context",
        json!({"project": "zoe", "budget_tokens": 2000}),
    );
    assert!(!err);
    assert_eq!(ctx_default["cold_cards_count"], 2);
    assert!(ctx_default["hint"].as_str().unwrap().contains("auto_load=false"));

    let (err, ctx_cold) = call_tool(
        &server,
        5,
        "get_project_context",
        json!({"project": "zoe", "budget_tokens": 2000, "include_cold": true}),
    );
    assert!(!err);
    assert_eq!(ctx_cold["l1_cards"].as_array().unwrap().len(), 2);

    let (err, sql) = call_tool(
        &server,
        6,
        "memory_sql_query",
        json!({"sql": "SELECT id FROM memories", "limit": 1}),
    );
    assert!(!err);
    assert_eq!(sql["truncated"], true);
    assert_eq!(sql["row_limit"], 1);
    assert!(sql["warning"].as_str().unwrap().contains("truncated"));
}
