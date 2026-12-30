use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

fn mrecall_cmd(home_dir: &TempDir, mem_home: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mrecall"));
    cmd.env("HOME", home_dir.path())
        .env("USERPROFILE", home_dir.path())
        .env_remove("DSH_HOME")
        .env("MEMORY_RECALL_HOME", mem_home.path())
        .arg("--home")
        .arg(mem_home.path());
    cmd
}

fn run_json(cmd: &mut Command) -> Value {
    let out = cmd.arg("--json").output().expect("run mrecall");
    assert!(
        out.status.success(),
        "mrecall failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("valid json output")
}

#[test]
fn cli_end_to_end_isolated_home() {
    let fake_home = TempDir::new().expect("fake home");
    let mem_home = TempDir::new().expect("mem home");
    let repo_dir = fake_home.path().join("demo-app");
    fs::create_dir_all(&repo_dir).unwrap();
    fs::create_dir_all(fake_home.path().join(".claude")).unwrap();

    // 1. import generic jsonl + register
    let jsonl = fake_home.path().join("sample.jsonl");
    fs::write(
        &jsonl,
        concat!(
            r#"{"session_id":"s1","project":"demo-app","project_path":"/work/demo-app","title":"Search Plan","role":"user","content":"如何优化中文搜索 bm25 权重 token=sk-secret1234567890abcdef"}"#,
            "\n",
            r#"{"session_id":"s1","project":"demo-app","project_path":"/work/demo-app","title":"Search Plan","role":"assistant","content":"使用 overlapping CJK bigram 并保留英文标识符。"}"#,
            "\n"
        ),
    )
    .unwrap();

    let imp = run_json(
        mrecall_cmd(&fake_home, &mem_home)
            .args(["import", jsonl.to_str().unwrap(), "--source", "generic"]),
    );
    assert_eq!(imp["events_inserted"], 2);

    let reg_src = fake_home.path().join("custom.json");
    fs::write(
        &reg_src,
        r#"[{"session_id":"s2","project":"demo-app","role":"user","content":"Add rate limiter tests"}]"#,
    )
    .unwrap();
    let reg = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "register",
        "--name",
        "custom-log",
        "--path",
        reg_src.to_str().unwrap(),
        "--format",
        "json",
        "--sync",
    ]));
    assert_eq!(reg["sync"]["events_inserted"], 1);

    // 2. save manual turn
    let saved = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "save",
        "--content",
        "Decision: keep MCP server zero-Node in Rust.",
        "--session-id",
        "s-manual",
        "--title",
        "MCP Decision",
    ]));
    assert_eq!(saved["project"], "demo-app");

    // 3. search (CJK)
    let search_res = run_json(
        mrecall_cmd(&fake_home, &mem_home).args(["--project", "demo-app", "search", "中文搜索"]),
    );
    let hits = search_res["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["session_id"], "generic:s1");

    // 4. overview & describe
    let ov = run_json(mrecall_cmd(&fake_home, &mem_home).arg("overview"));
    assert_eq!(ov["stats"]["total_sessions"], 3);
    let desc = run_json(mrecall_cmd(&fake_home, &mem_home).arg("describe"));
    assert!(!desc["schema"].as_array().unwrap().is_empty());

    // 5. session list & inspect & star
    let sessions = run_json(mrecall_cmd(&fake_home, &mem_home).args(["session", "list"]));
    assert_eq!(sessions.as_array().unwrap().len(), 3);
    let detail =
        run_json(mrecall_cmd(&fake_home, &mem_home).args(["session", "generic:s1", "--star", "--tags", "rust,fts"]));
    assert_eq!(detail["detail"]["session"]["is_starred"], true);
    assert_eq!(detail["detail"]["session"]["tags"][0], "rust");
    assert!(!detail["detail"]["events"][0]["content"]
        .as_str()
        .unwrap()
        .contains("sk-secret1234567890abcdef"));

    // 6. sql read & write rejection
    let sql_ok = run_json(
        mrecall_cmd(&fake_home, &mem_home)
            .args(["sql", "SELECT COUNT(*) AS cnt FROM events"]),
    );
    assert_eq!(sql_ok["rows"][0][0], "4");

    let sql_fail = mrecall_cmd(&fake_home, &mem_home)
        .args(["sql", "DROP TABLE events"])
        .output()
        .unwrap();
    assert!(!sql_fail.status.success());

    // 7. memory L0/L1/propose/conflict/resolve/approve/invalidate/archive/delete
    let l0w = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "memory",
        "l0-write",
        "--body",
        "Demo app uses Rust + SQLite FTS5.",
    ]));
    assert_eq!(l0w["tier"], "l0");
    let l0r = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "memory",
        "l0-read",
    ]));
    assert!(l0r["l0"]["body"].as_str().unwrap().contains("FTS5"));

    let l1w = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "memory",
        "l1-write",
        "--title",
        "Tokenizer Design",
        "--body",
        "Use CJK overlapping bigrams.",
        "--auto-load",
    ]));
    let l1_id = l1w["id"].as_str().unwrap().to_string();

    let conflict = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "memory",
        "propose",
        "--title",
        "Tokenizer Design",
        "--body",
        "Switch to trigram tokenizer.",
    ]));
    assert_eq!(conflict["status"], "conflict");
    let conflict_id = conflict["id"].as_str().unwrap().to_string();

    let resolved = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "memory",
        "resolve",
        &conflict_id,
        "--action",
        "merge",
        "--merged-body",
        "Use CJK bigrams; revisit trigram later.",
    ]));
    assert_eq!(resolved["id"], l1_id);
    assert_eq!(resolved["status"], "active");

    let prop2 = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "memory",
        "propose",
        "--title",
        "Backup Rule",
        "--body",
        "Always back up before patching configs.",
    ]));
    let prop2_id = prop2["id"].as_str().unwrap().to_string();
    assert_eq!(prop2["status"], "pending");
    let approved = run_json(mrecall_cmd(&fake_home, &mem_home).args(["memory", "approve", &prop2_id]));
    assert_eq!(approved["status"], "active");
    let stale = run_json(mrecall_cmd(&fake_home, &mem_home).args(["memory", "invalidate", &prop2_id]));
    assert_eq!(stale["status"], "stale");
    let arch = run_json(mrecall_cmd(&fake_home, &mem_home).args(["memory", "archive", &prop2_id]));
    assert_eq!(arch["status"], "archived");
    let del = run_json(mrecall_cmd(&fake_home, &mem_home).args(["memory", "delete", &prop2_id]));
    assert_eq!(del["deleted"], true);

    // 8. handoff save + active + sync-md + context
    let ho = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "handoff",
        "--target",
        "codex",
        "--sessions",
        "generic:s1",
        "--next-steps",
        "Implement pagination tests",
        "--save",
        "--active",
        "--write-repo",
        repo_dir.to_str().unwrap(),
    ]));
    assert_eq!(ho["is_active_next"], true);
    assert!(repo_dir.join(".ai-memory/HANDOFF.md").exists());

    let md = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "sync-md",
        "--repo",
        repo_dir.to_str().unwrap(),
    ]));
    assert_eq!(md["card_count"], 1);
    assert!(repo_dir.join(".ai-memory/L0.md").exists());
    assert!(repo_dir.join(".ai-memory/L1-index.md").exists());

    let ctx = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "demo-app",
        "context",
        "--budget",
        "2000",
    ]));
    assert!(ctx["active_handoff"].is_object());
    assert_eq!(ctx["l1_cards"].as_array().unwrap().len(), 1);

    // 9. transfer dry-run redaction check (already redacted at ingest; no files written)
    let tr = run_json(mrecall_cmd(&fake_home, &mem_home).args(["transfer", "generic:s1", "--to", "claude"]));
    assert_eq!(tr["dry_run"], true);
    assert_eq!(tr["secrets_redacted"], 0);

    // 10. connect detect / diff / apply / install-skill / hooks / test-mcp
    let agents = run_json(mrecall_cmd(&fake_home, &mem_home).args(["connect", "detect"]));
    assert!(agents.as_array().unwrap().iter().any(|a| a["agent"] == "claude" && a["detected"] == true));

    let diff = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "connect",
        "diff",
        "--agent",
        "claude",
        "--scope",
        "project",
        "--project-dir",
        repo_dir.to_str().unwrap(),
    ]));
    assert!(diff["unified_diff"].as_str().unwrap().contains("memory-recall"));

    let applied = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "connect",
        "apply",
        "--agent",
        "claude",
        "--scope",
        "project",
        "--project-dir",
        repo_dir.to_str().unwrap(),
    ]));
    assert!(applied["bytes_written"].as_u64().unwrap() > 0);
    assert!(fake_home.path().join(".claude.json").exists());

    let skill_src = fake_home.path().join("SKILL.md");
    fs::write(&skill_src, "# demo skill\n").unwrap();
    let sk = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "connect",
        "install-skill",
        "--agent",
        "claude",
        "--skill",
        skill_src.to_str().unwrap(),
    ]));
    assert!(sk["installed_path"].as_str().unwrap().contains("SKILL.md"));

    // Preserve existing user hook!
    fs::write(
        fake_home.path().join(".claude/settings.json"),
        r#"{"hooks":{"SessionStart":[{"matcher":"","hooks":[{"type":"command","command":"echo existing"}]}]}}"#,
    )
    .unwrap();
    let hooks = run_json(mrecall_cmd(&fake_home, &mem_home).args(["install-hooks", "--agent", "claude"]));
    assert_eq!(hooks[0]["enabled"], true);
    let settings_raw = fs::read_to_string(fake_home.path().join(".claude/settings.json")).unwrap();
    assert!(settings_raw.contains("echo existing"));
    assert!(settings_raw.contains("memory-recall"));

    // test-mcp against real mrecall binary
    let ping = run_json(mrecall_cmd(&fake_home, &mem_home).args(["connect", "test-mcp"]));
    assert_eq!(ping["ok"], true);
    assert_eq!(ping["server_name"], "memory-recall");

    // 11. hook handlers accept empty/malformed/valid stdin gracefully
    let mut child = mrecall_cmd(&fake_home, &mem_home)
        .args(["hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({ "cwd": repo_dir }).to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let hook_res: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(hook_res["project"], "demo-app");
    assert_eq!(hook_res["has_active_handoff"], true);

    let mut compact_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", "demo-app", "hook", "compact"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    compact_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"not-json")
        .unwrap();
    let compact_out = compact_child.wait_with_output().unwrap();
    assert!(compact_out.status.success());
    let compact_res: Value = serde_json::from_slice(&compact_out.stdout).unwrap();
    assert!(compact_res["reminder"].as_str().unwrap().contains("demo-app"));

    // 12. real mrecall mcp stdio handshake
    let mut mcp_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", "demo-app", "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = mcp_child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"cli-e2e","version":"1"}}})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_project_context","arguments":{}}})
        )
        .unwrap();
    }
    let mcp_out = mcp_child.wait_with_output().unwrap();
    assert!(mcp_out.status.success());
    let mcp_lines: Vec<&str> = std::str::from_utf8(&mcp_out.stdout).unwrap().lines().collect();
    assert_eq!(mcp_lines.len(), 2);
    let ctx_resp: Value = serde_json::from_str(mcp_lines[1]).unwrap();
    assert_eq!(ctx_resp["result"]["isError"], false);
}

#[test]
fn cli_parity_and_uninstall_e2e() {
    let fake_home = TempDir::new().expect("fake home");
    let mem_home_root = TempDir::new().expect("mem home");
    let mem_home_dir = mem_home_root.path().join("memory-recall-data");
    fs::create_dir_all(&mem_home_dir).unwrap();
    let repo_dir = fake_home.path().join("parity-app");
    fs::create_dir_all(&repo_dir).unwrap();
    fs::create_dir_all(fake_home.path().join(".claude")).unwrap();

    let run = |args: &[&str]| -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_mrecall"))
            .env("HOME", fake_home.path())
            .env("USERPROFILE", fake_home.path())
            .env_remove("DSH_HOME")
            .env("MEMORY_RECALL_HOME", &mem_home_dir)
            .arg("--home")
            .arg(&mem_home_dir)
            .args(args)
            .arg("--json")
            .output()
            .expect("run mrecall");
        assert!(
            out.status.success(),
            "mrecall {:?} failed: stdout={} stderr={}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("valid json")
    };

    // Import dated sessions including subagent sessions and multi-turn session
    let jsonl = fake_home.path().join("parity.jsonl");
    fs::write(
        &jsonl,
        concat!(
            r#"{"session_id":"s-oct","project":"parity-app","project_path":"/work/parity-app","title":"alphaword","role":"user","content":"alphaword alphaword alphaword","ts":"2026-10-05T10:00:00Z"}"#, "\n",
            r#"{"session_id":"s-nov","project":"parity-app","project_path":"/work/parity-app","title":"November Work","role":"user","content":"turn zero setup","ts":"2026-11-10T10:00:00Z"}"#, "\n",
            r#"{"session_id":"s-nov","project":"parity-app","project_path":"/work/parity-app","title":"November Work","role":"assistant","content":"turn one 分页报错 alphaword","ts":"2026-11-10T10:01:00Z"}"#, "\n",
            r#"{"session_id":"s-nov","project":"parity-app","project_path":"/work/parity-app","title":"November Work","role":"user","content":"turn two follow up","ts":"2026-11-10T10:02:00Z"}"#, "\n",
            r#"{"session_id":"s-nov","project":"parity-app","project_path":"/work/parity-app","title":"November Work","role":"assistant","content":"turn three done","ts":"2026-11-10T10:03:00Z"}"#, "\n",
            r#"{"session_id":"sess_subagent_1","project":"parity-app","project_path":"/work/parity-app","title":"Subagent task","role":"user","content":"subagent one","ts":"2026-11-12T10:00:00Z"}"#, "\n",
            r#"{"session_id":"agent-worker-2","project":"parity-app","project_path":"/work/parity-app","title":"Agent worker","role":"user","content":"subagent two","ts":"2026-11-13T10:00:00Z"}"#, "\n",
        ),
    )
    .unwrap();
    let imp = run(&["import", jsonl.to_str().unwrap(), "--source", "claude"]);
    assert_eq!(imp["events_inserted"], 7);

    // search --since / --until / --sort time
    let hits_rel = run(&["--project", "parity-app", "search", "alphaword", "--sort", "relevance"]);
    assert_eq!(hits_rel["hits"][0]["session_id"], "claude:s-oct");
    let hits_time = run(&["--project", "parity-app", "search", "alphaword", "--sort", "time"]);
    assert_eq!(hits_time["hits"][0]["session_id"], "claude:s-nov");
    let hits_range = run(&[
        "--project",
        "parity-app",
        "search",
        "alphaword",
        "--since",
        "2026-11-01",
        "--until",
        "2026-11-30",
    ]);
    assert_eq!(hits_range["hits"].as_array().unwrap().len(), 1);
    assert_eq!(hits_range["hits"][0]["session_id"], "claude:s-nov");

    // overview date filter + subagent filtering
    let ov_default = run(&["overview", "--since", "2026-11-01", "--until", "2026-11-30", "--source", "claude", "--limit", "10"]);
    let default_ids: Vec<&str> = ov_default["recent_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["session_id"].as_str().unwrap())
        .collect();
    assert_eq!(default_ids, vec!["claude:s-nov"]);

    let ov_sub = run(&["overview", "--since", "2026-11-01", "--until", "2026-11-30", "--include-subagents", "--limit", "10"]);
    assert_eq!(ov_sub["recent_sessions"].as_array().unwrap().len(), 3);

    // session --query --around 1
    let detail = run(&["session", "claude:s-nov", "--query", "分页报错", "--around", "1"]);
    let events = detail["detail"]["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert!(events[0]["content"].as_str().unwrap().contains("turn zero"));
    assert!(events[1]["content"].as_str().unwrap().contains("turn one"));
    assert!(events[2]["content"].as_str().unwrap().contains("turn two"));

    // discover --needle
    let unknown_log = fake_home.path().join(".mysteryagent/logs/session.log");
    fs::create_dir_all(unknown_log.parent().unwrap()).unwrap();
    fs::write(&unknown_log, "Some debug line with SecretNeedle7890 inside").unwrap();
    let disc = run(&["discover", "--needle", "SecretNeedle7890", "--days", "7"]);
    assert_eq!(disc["matches"].as_array().unwrap().len(), 1);
    assert_eq!(disc["matches"][0]["source_hint"], "mysteryagent");

    // organize --dry-run (never spawns external CLI agent)
    let org_preview = run(&[
        "--project",
        "parity-app",
        "organize",
        "--agent",
        "claude",
        "--days",
        "3650",
        "--source",
        "claude",
        "--max-sessions",
        "10",
        "--token-cap",
        "4000",
        "--dry-run",
    ]);
    assert_eq!(org_preview["project_key"], "parity-app");
    assert!(org_preview["session_count"].as_u64().unwrap() >= 1);
    assert!(org_preview["estimated_input_tokens"].as_u64().unwrap() > 0);

    // native-memories --sync --json & --adopt (strictly inside isolated fake_home)
    let nm_file = fake_home.path().join(".dsh/AGENTS.md");
    fs::create_dir_all(nm_file.parent().unwrap()).unwrap();
    fs::write(&nm_file, "CLI test DSH preference.\n").unwrap();
    let nm_list = run(&["native-memories", "--sync", "--global"]);
    assert_eq!(nm_list["sync"]["upserted"], 1);
    assert_eq!(nm_list["count"], 1);
    let nid = nm_list["items"][0]["id"].as_str().unwrap().to_string();
    let nm_adopted = run(&["native-memories", "--adopt", &nid, "--auto-load"]);
    assert_eq!(nm_adopted["adopted"]["auto_load"], true);
    assert_eq!(nm_adopted["adopted"]["source_agent"], "dsh");

    // install-hooks --with-prompt-recall (preserving unrelated hook)
    let claude_settings = fake_home.path().join(".claude/settings.json");
    fs::write(
        &claude_settings,
        r#"{"hooks":{"SessionStart":[{"matcher":"","hooks":[{"type":"command","command":"echo keep-me"}]}]}}"#,
    )
    .unwrap();
    run(&["install-hooks", "--agent", "claude", "--with-prompt-recall"]);
    let settings_json: Value = serde_json::from_str(&fs::read_to_string(&claude_settings).unwrap()).unwrap();
    assert_eq!(settings_json["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
    assert_eq!(settings_json["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 1);

    // hook user-prompt-submit
    let mut child = Command::new(env!("CARGO_BIN_EXE_mrecall"))
        .env("HOME", fake_home.path())
        .env("USERPROFILE", fake_home.path())
        .env_remove("DSH_HOME")
        .env("MEMORY_RECALL_HOME", &mem_home_dir)
        .args(["--home", mem_home_dir.to_str().unwrap(), "hook", "user-prompt-submit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(
            json!({ "cwd": repo_dir, "prompt": "上次那个分页报错怎么修" })
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let hook_res: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(hook_res["hook"], "user-prompt-submit");
    assert_eq!(hook_res["project"], "parity-app");
    assert!(hook_res["hits"].as_array().unwrap().len() >= 1);
    assert!(hook_res["reminder"].as_str().unwrap().contains("claude:s-nov"));
    assert!(hook_res["reminder"].as_str().unwrap().contains("verify against current code"));
    assert!(hook_res["reminder"].as_str().unwrap().contains("overview"));

    // Setup MCP (with unrelated server) + Skill + original session file for uninstall test
    let claude_cfg = fake_home.path().join(".claude.json");
    fs::write(
        &claude_cfg,
        r#"{"mcpServers":{"other":{"command":"echo","args":["ok"]}}}"#,
    )
    .unwrap();
    run(&["connect", "apply", "--agent", "claude", "--scope", "full"]);
    let skill_src = fake_home.path().join("SKILL.md");
    fs::write(&skill_src, "# demo\n").unwrap();
    run(&["connect", "install-skill", "--agent", "claude", "--skill", skill_src.to_str().unwrap()]);
    let orig_session = fake_home.path().join(".claude/projects/parity-app/real.jsonl");
    fs::create_dir_all(orig_session.parent().unwrap()).unwrap();
    fs::write(&orig_session, "{\"role\":\"user\",\"content\":\"never delete\"}\n").unwrap();

    // uninstall without --yes is strictly dry-run
    let dry = run(&["uninstall"]);
    assert_eq!(dry["agents"].as_array().unwrap().len(), 1);
    assert!(fake_home.path().join(".claude/skills/memory-recall/SKILL.md").exists());

    // uninstall --yes cleans integrations while preserving unrelated MCP/hooks, DB, and original sessions
    let rep = run(&["uninstall", "--yes"]);
    assert_eq!(rep["agents_cleaned"], json!(["claude"]));
    assert_eq!(rep["data_purged"], false);
    assert!(mem_home_dir.join("memory.db").exists());
    assert!(orig_session.exists());
    assert!(!fake_home.path().join(".claude/skills/memory-recall/SKILL.md").exists());
    let cfg_after: Value = serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
    assert!(cfg_after["mcpServers"]["other"].is_object());
    assert!(cfg_after["mcpServers"].get("memory-recall").is_none());
    let hooks_after: Value = serde_json::from_str(&fs::read_to_string(&claude_settings).unwrap()).unwrap();
    assert_eq!(hooks_after["hooks"]["SessionStart"].as_array().unwrap().len(), 1);
    assert!(hooks_after["hooks"].get("UserPromptSubmit").is_none());

    // uninstall --yes --purge-data deletes isolated mem_home_dir only
    let purge = run(&["uninstall", "--yes", "--purge-data"]);
    assert_eq!(purge["data_purged"], true);
    assert!(!mem_home_dir.exists());
    assert!(orig_session.exists());
}

#[test]
fn cli_organize_auto_dry_run_history_and_rollback() {
    let fake_home = TempDir::new().unwrap();
    let mem_home_dir = fake_home.path().join("mem-home");
    let run = |args: &[&str]| -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_mrecall"))
            .env("HOME", fake_home.path())
            .env("USERPROFILE", fake_home.path())
            .env_remove("DSH_HOME")
            .env("MEMORY_RECALL_HOME", &mem_home_dir)
            .args(["--home", mem_home_dir.to_str().unwrap(), "--json"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "args={args:?} failed\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };

    // Seed archive DB via CLI save + direct DB setup inside isolated tempdir
    run(&["--project", "cli-auto-app", "save", "--content", "First event for auto dry-run"]);
    let db = memory_core::MemoryDb::open_home(&memory_core::MemoryHome::from_path(&mem_home_dir)).unwrap();
    memory_core::write_l0(&db, "cli-auto-app", "New applied brief replacing original brief after organize run.", Some("claude")).unwrap();
    let prev_text = "Original brief saved before the autonomous organize run executed.";
    db.conn()
        .execute(
            &format!(
                "INSERT INTO organize_runs (
                    id, project, trigger, agent_id, model, effort,
                    events_consumed, native_memories_consumed, input_tokens, output_tokens,
                    cards_applied, cards_conflicted, obsolete_marked, brief_updated,
                    previous_brief, applied_brief, status, error_message, created_at, created_epoch
                ) VALUES ('run-1', 'cli-auto-app', 'auto', 'claude', 'default', 'medium',
                          12, 0, 1000, 200, 1, 0, 0, 1,
                          '{prev_text}', 'New applied brief replacing original brief after organize run.',
                          'ok', '', '2026-12-25T00:00:00Z', 1798156800)"
            ),
            [],
        )
        .unwrap();
    drop(db);

    let dry = run(&["organize", "--auto", "--dry-run"]);
    assert_eq!(dry["mode"], "auto");
    assert!(dry["usage"]["runs_limit"].as_u64().unwrap() >= 1);
    assert!(dry["candidates"].is_array());
    assert!(dry["executed_run"].is_null());

    let hist = run(&["--project", "cli-auto-app", "organize", "--history"]);
    assert_eq!(hist.as_array().unwrap().len(), 1);
    assert_eq!(hist[0]["id"], "run-1");

    let rb = run(&["organize", "--rollback", "run-1"]);
    assert_eq!(rb["run_id"], "run-1");
    assert_eq!(rb["restored_brief"], prev_text);
    let l0 = run(&["--project", "cli-auto-app", "memory", "l0-read"]);
    assert_eq!(l0["l0"]["body"], prev_text);
}

#[test]
fn cli_hooks_trae_single_stdin_stop_fail_closed_session_start_and_recall_snr() {
    let fake_home = TempDir::new().unwrap();
    let mem_home = TempDir::new().unwrap();
    let home_obj = memory_core::MemoryHome::from_path(mem_home.path());
    home_obj.ensure_dirs().unwrap();

    // 1. Trae CN single-stdin capture writes captured jsonl (not emptied by double stdin read)
    let mut trae_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["hook", "trae-capture"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    trae_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(
            json!({
                "session_id": "trae-sess-1",
                "hook_event_name": "UserPromptSubmit",
                "prompt": "Capture test with secret sk-traesecret1234567890",
                "cwd": "/work/wt-repo"
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    let trae_out = trae_child.wait_with_output().unwrap();
    assert!(
        trae_out.status.success(),
        "trae-capture failed: {}",
        String::from_utf8_lossy(&trae_out.stderr)
    );
    let capture_dir = fake_home.path().join(".trae-cn/memory-recall");
    let captured_files: Vec<_> = fs::read_dir(&capture_dir)
        .expect("capture dir created")
        .filter_map(|e| e.ok())
        .collect();
    assert_eq!(captured_files.len(), 1);
    let captured_text = fs::read_to_string(captured_files[0].path()).unwrap();
    assert!(captured_text.contains("Capture test with secret"));
    assert!(!captured_text.contains("sk-traesecret1234567890"));

    // 2. Stop hook fails closed on corrupt config file
    fs::write(home_obj.config_path(), "{not valid json").unwrap();
    let mut stop_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", "myrepo", "hook", "stop"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    stop_child.stdin.as_mut().unwrap().write_all(b"{}").unwrap();
    let stop_out = stop_child.wait_with_output().unwrap();
    assert!(stop_out.status.success());
    let stop_json: Value = serde_json::from_slice(&stop_out.stdout).unwrap();
    assert_eq!(stop_json["paused"], true);
    assert_eq!(stop_json["reason"], "config_load_error");
    assert_eq!(stop_json["inserted"], 0);
    let _ = fs::remove_file(home_obj.config_path());

    // 3. session-start omits guardrail and L1 telemetry when project has no context
    let mut empty_ss = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", "empty-proj", "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    empty_ss.stdin.as_mut().unwrap().write_all(b"{}").unwrap();
    let empty_ss_out = empty_ss.wait_with_output().unwrap();
    assert!(empty_ss_out.status.success());
    let empty_ss_json: Value = serde_json::from_slice(&empty_ss_out.stdout).unwrap();
    assert_eq!(empty_ss_json["summary"], "");
    assert_eq!(empty_ss_json["tokens"], 0);
    assert!(empty_ss_json.get("hookSpecificOutput").is_none());
    let db = memory_core::MemoryDb::open_home(&home_obj).unwrap();
    let empty_stats = db.cache_telemetry_summary(Some("empty-proj"), 20).unwrap();
    let empty_l1_hits = empty_stats
        .tiers
        .iter()
        .find(|t| t.tier == "l1")
        .map(|t| t.hits_7d)
        .unwrap_or(0);
    assert_eq!(empty_l1_hits, 0);

    // 4. session-start with worktree path resolves canonical repo key, prepends guardrail,
    // emits L1 compact titles, and records accurate L1 hit telemetry.
    let worktree_arg = "/Users/dev/orca/workspaces/myrepo/feat-hardening";
    memory_core::write_l0(&db, "myrepo", "Canonical brief for myrepo.", Some("claude")).unwrap();
    let l1_card = memory_core::upsert_memory(
        &db,
        &memory_core::MemoryInput {
            id: None,
            scope: "project".into(),
            project: "myrepo".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Use WAL SQLite backups".into(),
            summary: "Use online backup API".into(),
            body: "Always use backup_sqlite_file for SQLite databases.".into(),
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
    drop(db);

    let mut ss_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", worktree_arg, "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    ss_child.stdin.as_mut().unwrap().write_all(b"{}").unwrap();
    let ss_out = ss_child.wait_with_output().unwrap();
    assert!(ss_out.status.success());
    let ss_json: Value = serde_json::from_slice(&ss_out.stdout).unwrap();
    assert_eq!(ss_json["project"], "myrepo");
    let summary = ss_json["summary"].as_str().unwrap();
    let expected_date = &l1_card.updated_at[..10];
    let expected_l1_line = format!(
        "<key_memories>\n- [decision {expected_date} id:{}] Use WAL SQLite backups: Use online backup API\n</key_memories>",
        l1_card.id
    );
    assert!(summary.starts_with("<memory-recall-context project=\"myrepo\">\n<guardrail>\n"));
    assert!(summary.contains(memory_core::MEMORY_GUARDRAIL_NOTICE));
    assert!(summary.contains("<project_brief>Canonical brief for myrepo.</project_brief>"));
    assert!(summary.contains(&expected_l1_line));
    assert!(summary.contains(&format!("id:{}", l1_card.id)));
    assert_eq!(ss_json["hookSpecificOutput"]["hookEventName"], "SessionStart");
    assert_eq!(ss_json["hookSpecificOutput"]["additionalContext"], summary);
    assert_eq!(
        ss_json["tokens"].as_u64().unwrap() as usize,
        memory_core::estimate_tokens(summary)
    );
    let db = memory_core::MemoryDb::open_home(&home_obj).unwrap();
    let stats = db.cache_telemetry_summary(Some("myrepo"), 20).unwrap();
    let l1_tier = stats
        .tiers
        .iter()
        .find(|t| t.tier == "l1")
        .expect("l1 tier stats");
    assert_eq!(l1_tier.hits_7d, 1);
    assert_eq!(
        l1_tier.tokens_served_7d as usize,
        memory_core::estimate_tokens(&expected_l1_line)
    );

    // 5. user-prompt-submit recall SNR: filters subagent & tool-only sessions, deduplicates
    // by session_id, drops old weak hits (>180 days), allows 0 hits cleanly, and redacts.
    let now_epoch = memory_core::now_iso_and_epoch().1;
    let old_epoch = now_epoch - (220 * 86_400);
    let recent_epoch = now_epoch - (5 * 86_400);
    let mk_ev = |uid: &str, sid: &str, title: &str, role: &str, content: &str, ep: i64| {
        memory_core::NewEvent {
            event_uid: uid.into(),
            source: "claude".into(),
            session_id: sid.into(),
            project: "myrepo".into(),
            project_path: "/work/myrepo".into(),
            title: title.into(),
            role: role.into(),
            content: content.into(),
            raw_tool_summary: String::new(),
            ts: memory_core::normalize_timestamp(None, Some(ep)).0,
            ts_epoch: ep,
            origin_path: "/fake.jsonl".into(),
            meta_json: "{}".into(),
        }
    };
    db.insert_events_batch(&[
        mk_ev("u1", "sess-good-1", "Retry Logic", "user", "cache_retry_bug event one", recent_epoch),
        mk_ev("u2", "sess-good-1", "Retry Logic", "assistant", "cache_retry_bug event two", recent_epoch + 10),
        mk_ev("u3", "sess-good-2", "Retry Notes", "user", "cache_retry_bug fallback", recent_epoch + 20),
        mk_ev("u4", "sess-subagent", "Subagent", "user", "cache_retry_bug subagent noise", recent_epoch + 30),
        mk_ev("u5", "sess-tool-only", "Tools", "tool", "cache_retry_bug tool output", recent_epoch + 40),
        mk_ev("u6", "sess-old-weak", "Misc", "user", "auth old weak note", old_epoch),
    ])
    .unwrap();
    db.conn()
        .execute("UPDATE sessions SET is_subagent = 1 WHERE session_id = 'sess-subagent'", [])
        .unwrap();
    db.conn()
        .execute("UPDATE sessions SET has_human_turns = 0 WHERE session_id = 'sess-tool-only'", [])
        .unwrap();
    // Inject raw unredacted secret directly into DB row to verify outbound hook redaction.
    db.conn()
        .execute(
            "UPDATE events SET content = 'cache_retry_bug event one sk-rawdbsecret9876543210' WHERE event_uid = 'u1'",
            [],
        )
        .unwrap();
    db.conn()
        .execute(
            "UPDATE sessions SET title = 'Retry Logic sk-titlesecret9876543210' WHERE session_id = 'sess-good-1'",
            [],
        )
        .unwrap();
    drop(db);

    let mut recall_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", "myrepo", "hook", "user-prompt-submit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    recall_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({ "prompt": "fix cache_retry_bug" }).to_string().as_bytes())
        .unwrap();
    let recall_out = recall_child.wait_with_output().unwrap();
    assert!(recall_out.status.success());
    let recall_json: Value = serde_json::from_slice(&recall_out.stdout).unwrap();
    let hits = recall_json["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 2, "expected 1 hit per eligible session: {hits:?}");
    let hit_ids: Vec<&str> = hits
        .iter()
        .map(|h| h["session_id"].as_str().unwrap())
        .collect();
    assert!(hit_ids.contains(&"sess-good-1"));
    assert!(hit_ids.contains(&"sess-good-2"));
    assert!(!hit_ids.contains(&"sess-subagent"));
    assert!(!hit_ids.contains(&"sess-tool-only"));
    let reminder = recall_json["reminder"].as_str().unwrap();
    assert!(reminder.contains("verify against current code"));
    assert!(!reminder.contains("sk-rawdbsecret9876543210"));
    assert!(!reminder.contains("sk-titlesecret9876543210"));
    assert_eq!(
        recall_json["hookSpecificOutput"]["hookEventName"],
        "UserPromptSubmit"
    );
    assert_eq!(
        recall_json["hookSpecificOutput"]["additionalContext"],
        reminder
    );

    // Weak match older than 180 days returns 0 hits cleanly and omits hookSpecificOutput
    let mut old_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", "myrepo", "hook", "user-prompt-submit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    old_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({ "prompt": "auth" }).to_string().as_bytes())
        .unwrap();
    let old_out = old_child.wait_with_output().unwrap();
    assert!(old_out.status.success());
    let old_json: Value = serde_json::from_slice(&old_out.stdout).unwrap();
    assert_eq!(old_json["hits"].as_array().unwrap().len(), 0);
    assert_eq!(old_json["reminder"], "");
    assert!(old_json.get("hookSpecificOutput").is_none());
}

#[test]
fn antigravity_hooks_emit_strict_protojson_and_gate_invocation_num() {
    let fake_home = TempDir::new().expect("fake home");
    let mem_home = TempDir::new().expect("mem home");

    // Seed L0 + L1 + one searchable event for project `agy-proj`.
    run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "agy-proj",
        "memory",
        "l0-write",
        "--body",
        "AGY project uses strict protojson hooks.",
    ]));
    run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "agy-proj",
        "save",
        "--content",
        "Unique token agy_proto_hook_xyz fixed the crash.",
        "--session-id",
        "agy-s1",
        "--title",
        "AGY Fix",
    ]));

    // 1. SessionStart emits ONLY injectSteps (no unknown top-level keys).
    let mut start_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["hook", "session-start", "--agent", "antigravity"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    start_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(
            json!({
                "conversationId": "conv-agy-1",
                "workspacePaths": ["/tmp/agy-proj"]
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    let start_out = start_child.wait_with_output().unwrap();
    assert!(start_out.status.success());
    let start_json: Value = serde_json::from_slice(&start_out.stdout).unwrap();
    let start_obj = start_json.as_object().unwrap();
    assert_eq!(start_obj.len(), 1, "unexpected keys: {start_json:?}");
    let injected = start_json["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .unwrap();
    assert!(injected.contains("strict protojson hooks"));

    // 2. PreInvocation with invocationNum == 0 reads lastUserInput and emits strict protojson.
    let mut pre0 = mrecall_cmd(&fake_home, &mem_home)
        .args(["hook", "user-prompt-submit", "--agent", "antigravity"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    pre0.stdin
        .as_mut()
        .unwrap()
        .write_all(
            json!({
                "conversationId": "conv-agy-1",
                "workspacePaths": ["/tmp/agy-proj"],
                "lastUserInput": "investigate agy_proto_hook_xyz",
                "invocationNum": 0
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    let pre0_out = pre0.wait_with_output().unwrap();
    assert!(pre0_out.status.success());
    let pre0_json: Value = serde_json::from_slice(&pre0_out.stdout).unwrap();
    assert_eq!(pre0_json.as_object().unwrap().len(), 1, "unexpected keys: {pre0_json:?}");
    assert!(pre0_json["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .unwrap()
        .contains("agy_proto_hook_xyz"));

    // 3. PreInvocation with invocationNum > 0 returns empty {} immediately.
    let mut pre1 = mrecall_cmd(&fake_home, &mem_home)
        .args(["hook", "user-prompt-submit", "--agent", "antigravity"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    pre1.stdin
        .as_mut()
        .unwrap()
        .write_all(
            json!({
                "conversationId": "conv-agy-1",
                "workspacePaths": ["/tmp/agy-proj"],
                "lastUserInput": "investigate agy_proto_hook_xyz",
                "invocationNum": 2
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    let pre1_out = pre1.wait_with_output().unwrap();
    assert!(pre1_out.status.success());
    let pre1_json: Value = serde_json::from_slice(&pre1_out.stdout).unwrap();
    assert_eq!(pre1_json, json!({}));

    // Verify telemetry recorded reads attributed to antigravity.
    let stats = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        "agy-proj",
        "cache-stats",
    ]));
    assert!(stats["total_calls_7d"].as_i64().unwrap() >= 2);
    assert!(stats["total_hits_7d"].as_i64().unwrap() >= 2);
}

#[test]
fn cli_dev_clone_status_and_restore_isolated() {
    let fake_home = TempDir::new().unwrap();
    let mem_home = TempDir::new().unwrap();
    let dev_home = TempDir::new().unwrap();
    let prod_home_dir = fake_home.path().join(".memory-recall");
    fs::create_dir_all(&prod_home_dir).unwrap();
    fs::write(
        prod_home_dir.join("config.json"),
        r#"{"auto_organize":{"mode":"auto"}}"#,
    )
    .unwrap();

    // Seed prod DB via explicit --home pointing at fake_home/.memory-recall.
    let mut seed_cmd = Command::new(env!("CARGO_BIN_EXE_mrecall"));
    seed_cmd
        .env("HOME", fake_home.path())
        .env("USERPROFILE", fake_home.path())
        .env_remove("DSH_HOME")
        .env("MEMORY_RECALL_HOME", &prod_home_dir)
        .args(["--home"])
        .arg(&prod_home_dir)
        .args([
            "--project",
            "guild",
            "memory",
            "l0-write",
            "--body",
            "Skills repo brief",
        ]);
    let _ = run_json(&mut seed_cmd);

    // Clone prod -> dev (disables auto_organize by default).
    let cloned = run_json(
        mrecall_cmd(&fake_home, &mem_home)
            .args(["dev", "clone", "--from"])
            .arg(&prod_home_dir)
            .args(["--to"])
            .arg(dev_home.path()),
    );
    assert_eq!(cloned["db_cloned"], true);
    assert_eq!(cloned["config_cloned"], true);
    assert_eq!(cloned["auto_organize_disabled"], true);

    let dev_cfg: Value =
        serde_json::from_str(&fs::read_to_string(dev_home.path().join("config.json")).unwrap())
            .unwrap();
    assert_eq!(dev_cfg["auto_organize"]["mode"], "off");

    // Dev status reports resolved/prod/dev paths cleanly without touching real ~/.memory-recall.
    let status = run_json(mrecall_cmd(&fake_home, &mem_home).args(["dev", "status"]));
    assert_eq!(
        status["prod_home"].as_str().unwrap(),
        prod_home_dir.to_string_lossy()
    );
    assert_eq!(status["dev_override"], Value::Null);

    // Dev restore is safe and idempotent when no override is active.
    let restored = run_json(mrecall_cmd(&fake_home, &mem_home).args(["dev", "restore"]));
    assert_eq!(restored["override_cleared"], false);
    assert_eq!(restored["binary_restored"], false);
}

#[test]
fn cli_feedback_mr_f2_f3_f4_f5_f6_f7_and_orca_bot_attribution() {
    let fake_home = TempDir::new().unwrap();
    let mem_home = TempDir::new().unwrap();
    let body_file = fake_home.path().join("note.md");
    fs::write(&body_file, "- item from file\n- token=dev-token`），保留标点").unwrap();

    // MR-F4: `--body` starting with `- ` works directly without `=` syntax, and `--body-file` works.
    let w1 = run_json(
        mrecall_cmd(&fake_home, &mem_home)
            .env("ORCA_BOT_TOOLS_TOKEN", "masked-test-marker")
            .env("CLAUDECODE", "1")
            .args([
                "--project",
                "zoe-svc",
                "memory",
                "l1-write",
                "--title",
                "标准节点 SQL 配置",
                "--body",
                "- bullet body line",
            ]),
    );
    assert_eq!(w1["body"], "- bullet body line");
    assert_eq!(w1["auto_load"], false);

    // MR-F1 + MR-F4 + MR-F6: `--body-file` redacts token cleanly without swallowing punctuation
    // and returns `similar_cards`.
    let w2 = run_json(
        mrecall_cmd(&fake_home, &mem_home)
            .env("ORCA_BOT_TOOLS_TOKEN", "masked-test-marker")
            .args([
                "--project",
                "zoe-svc",
                "memory",
                "l1-write",
                "--title",
                "标准节点 SQL 配置 v2",
                "--body-file",
                body_file.to_str().unwrap(),
            ]),
    );
    assert_eq!(
        w2["body"],
        "- item from file\n- token=***`），保留标点"
    );
    assert_eq!(w2["similar_cards"].as_array().unwrap().len(), 1);

    // MR-F2: `search` finds L1 memory cards (`memory_hits`).
    let sr = run_json(
        mrecall_cmd(&fake_home, &mem_home)
            .env("ORCA_BOT_TOOLS_TOKEN", "masked-test-marker")
            .env("CLAUDECODE", "1")
            .args([
                "--project",
                "zoe-svc",
                "search",
                "标准节点",
                "--tier",
                "l1",
            ]),
    );
    assert_eq!(sr["memory_count"], 2);
    assert_eq!(sr["count"], 0);

    // MR-F3: `context` reports cold_cards_count & hint; `--include-cold` loads them.
    let ctx = run_json(mrecall_cmd(&fake_home, &mem_home).args(["--project", "zoe-svc", "context"]));
    assert_eq!(ctx["cold_cards_count"], 2);
    assert!(ctx["hint"].as_str().unwrap().contains("auto_load=false"));

    let ctx_cold = run_json(
        mrecall_cmd(&fake_home, &mem_home).args(["--project", "zoe-svc", "context", "--include-cold"]),
    );
    assert_eq!(ctx_cold["l1_cards"].as_array().unwrap().len(), 2);

    // MR-F7: `memory prune-noise` previews and archives noisy L1 card.
    let _ = run_json(
        mrecall_cmd(&fake_home, &mem_home).args([
            "--project",
            "zoe-svc",
            "memory",
            "l1-write",
            "--title",
            "Noise",
            "--body",
            "Base directory for this skill: /tmp/foo",
        ]),
    );
    let dry = run_json(
        mrecall_cmd(&fake_home, &mem_home).args(["--project", "zoe-svc", "memory", "prune-noise"]),
    );
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["count"], 1);
    let applied = run_json(
        mrecall_cmd(&fake_home, &mem_home).args([
            "--project",
            "zoe-svc",
            "memory",
            "prune-noise",
            "--apply",
        ]),
    );
    assert_eq!(applied["dry_run"], false);
    assert_eq!(applied["count"], 1);

    // MR-F5: `sql --limit 1` reports row_limit + warning.
    let sql = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "sql",
        "SELECT id FROM memories",
        "--limit",
        "1",
    ]));
    assert_eq!(sql["truncated"], true);
    assert_eq!(sql["row_limit"], 1);
    assert!(sql["warning"].as_str().unwrap().contains("truncated"));

    // Verify ORCA_BOT_TOOLS_TOKEN telemetry was attributed to `orca_bot` even with CLAUDECODE=1.
    let stats = run_json(
        mrecall_cmd(&fake_home, &mem_home).args(["--project", "zoe-svc", "cache-stats"]),
    );
    assert!(
        stats["by_agent"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["agent"] == "orca_bot"),
        "expected orca_bot telemetry in {stats}"
    );
}

#[test]
fn session_start_three_profiles_anchors_and_memory_audit() {
    let fake_home = TempDir::new().unwrap();
    let mem_home = TempDir::new().unwrap();
    let home_obj = memory_core::MemoryHome::from_path(mem_home.path());
    home_obj.ensure_dirs().unwrap();
    let tmp = TempDir::new().unwrap();
    let wt_dir = tmp.path().join("orca-wt");
    fs::create_dir_all(wt_dir.join("src")).unwrap();
    // Simulate a Git/Orca worktree where `.git` is a regular file.
    fs::write(wt_dir.join(".git"), "gitdir: /repo/.git/worktrees/orca-wt\n").unwrap();
    fs::write(
        wt_dir.join("src/watcher.rs"),
        "pub const WATCH_TARGET: &str = \".live-signal\";\n",
    )
    .unwrap();
    let wt_str = wt_dir.to_string_lossy().into_owned();
    let project_name = memory_core::resolve_project_key(&wt_str);

    // Write L0 brief and an anchored pitfall card + unanchored rule + unanchored decision via CLI.
    let db = memory_core::MemoryDb::open_home(&home_obj).unwrap();
    memory_core::write_l0(&db, &project_name, "Repo invariant brief.", Some("claude")).unwrap();
    drop(db);

    let large_body = format!(
        "Watching memory.db triggers Windows NTFS WAL loop. {}",
        "detailed_regression_context ".repeat(160)
    );
    let anchored_card = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        &wt_str,
        "memory",
        "l1-write",
        "--kind",
        "pitfall",
        "--title",
        "DB signal only watches .live-signal",
        "--body",
        &large_body,
        "--anchor",
        "src/watcher.rs:.live-signal",
        "--anchor",
        "src/missing.rs:nope",
        "--auto-load",
    ]));
    assert_eq!(anchored_card["anchors"].as_array().unwrap().len(), 1);
    assert_eq!(anchored_card["anchors"][0]["path"], "src/watcher.rs");
    assert_eq!(anchored_card["anchors"][0]["symbol"], ".live-signal");
    let anchored_id = anchored_card["id"].as_str().unwrap().to_string();

    let _ = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        &wt_str,
        "memory",
        "l1-write",
        "--kind",
        "rule",
        "--title",
        "Zero Node runtime invariant",
        "--body",
        "Never ship Node or Python runtime dependencies.",
        "--auto-load",
    ]));
    let _ = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        &wt_str,
        "memory",
        "l1-write",
        "--kind",
        "decision",
        "--title",
        "Unanchored historical decision",
        "--body",
        "Historical decision already reflected in code.",
        "--auto-load",
    ]));

    // 1. SubagentClean via MEMORY_RECALL_CLEAN=1 -> 0 tokens
    let mut clean_child = mrecall_cmd(&fake_home, &mem_home)
        .env("MEMORY_RECALL_CLEAN", "1")
        .args(["--project", &wt_str, "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    clean_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({"cwd": wt_str}).to_string().as_bytes())
        .unwrap();
    let clean_json: Value = serde_json::from_slice(&clean_child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(clean_json["profile"], "subagent_clean");
    assert_eq!(clean_json["tokens"], 0);
    assert_eq!(clean_json["summary"], "");

    // 2. SubagentClean via parentConversationId JSON payload -> 0 tokens
    let mut sub_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", &wt_str, "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    sub_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(
            json!({"cwd": wt_str, "parentConversationId": "parent-123"})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    let sub_json: Value = serde_json::from_slice(&sub_child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(sub_json["profile"], "subagent_clean");
    assert_eq!(sub_json["tokens"], 0);

    // 3. RepoCleanContract -> `<context_pointers>`, omits `<status ... />`, hides unanchored decision
    let mut repo_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", &wt_str, "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    repo_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({"cwd": wt_str}).to_string().as_bytes())
        .unwrap();
    let repo_json: Value = serde_json::from_slice(&repo_child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(repo_json["profile"], "repo_clean_contract");
    let repo_summary = repo_json["summary"].as_str().unwrap();
    assert!(repo_summary.contains("<context_pointers "), "missing context_pointers: {repo_summary}");
    assert!(repo_summary.contains(&format!("[src/watcher.rs] pitfall: DB signal only watches .live-signal (id:{anchored_id})")));
    assert!(repo_summary.contains("[project-wide] rule: Zero Node runtime invariant"));
    assert!(!repo_summary.contains("Unanchored historical decision"));
    assert!(!repo_summary.contains("<status "));
    assert!(repo_json["tokens"].as_u64().unwrap() <= 900);

    // 4. Rename symbol in worktree -> card silently suppressed, DB stays active; restore -> reappears
    fs::write(
        wt_dir.join("src/watcher.rs"),
        "pub const WATCH_TARGET: &str = \".other-signal\";\n",
    )
    .unwrap();
    let mut sup_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", &wt_str, "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    sup_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({"cwd": wt_str}).to_string().as_bytes())
        .unwrap();
    let sup_json: Value = serde_json::from_slice(&sup_child.wait_with_output().unwrap().stdout).unwrap();
    assert!(!sup_json["summary"].as_str().unwrap().contains(&anchored_id));

    // Dry-run audit detects mismatch without mutating DB; apply marks stale.
    let audit_dry = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        &wt_str,
        "memory",
        "audit",
    ]));
    assert_eq!(audit_dry["mismatched"].as_array().unwrap().len(), 1);
    assert_eq!(audit_dry["invalidated_count"], 0);

    // Restore symbol -> card reappears before --apply.
    fs::write(
        wt_dir.join("src/watcher.rs"),
        "pub const WATCH_TARGET: &str = \".live-signal\";\n",
    )
    .unwrap();
    let mut rest_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", &wt_str, "hook", "session-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    rest_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({"cwd": wt_str}).to_string().as_bytes())
        .unwrap();
    let rest_json: Value = serde_json::from_slice(&rest_child.wait_with_output().unwrap().stdout).unwrap();
    assert!(rest_json["summary"].as_str().unwrap().contains(&anchored_id));

    // Remove file and apply audit -> marks stale.
    fs::remove_file(wt_dir.join("src/watcher.rs")).unwrap();
    let audit_apply = run_json(mrecall_cmd(&fake_home, &mem_home).args([
        "--project",
        &wt_str,
        "memory",
        "audit",
        "--apply",
    ]));
    assert_eq!(audit_apply["invalidated_count"], 1);
    let db = memory_core::MemoryDb::open_home(&home_obj).unwrap();
    assert_eq!(memory_core::get_memory(&db, &anchored_id).unwrap().unwrap().status, "stale");
    drop(db);

    // 5. CompanionPartner via orca_bot -> full `<key_memories>` summary
    let mut bot_child = mrecall_cmd(&fake_home, &mem_home)
        .args(["--project", &wt_str, "hook", "session-start", "--agent", "orca_bot"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    bot_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(json!({"cwd": wt_str}).to_string().as_bytes())
        .unwrap();
    let bot_json: Value = serde_json::from_slice(&bot_child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(bot_json["profile"], "companion_partner");
    assert!(bot_json["summary"].as_str().unwrap().contains("<key_memories>"));
    assert!(!bot_json["summary"].as_str().unwrap().contains("<status "));
}
