use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

fn mrecall_cmd(home_dir: &TempDir, mem_home: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mrecall"));
    cmd.env("HOME", home_dir.path())
        .env("USERPROFILE", home_dir.path())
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
    let hits = run_json(
        mrecall_cmd(&fake_home, &mem_home).args(["--project", "demo-app", "search", "中文搜索"]),
    );
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["session_id"], "s1");

    // 4. overview & describe
    let ov = run_json(mrecall_cmd(&fake_home, &mem_home).arg("overview"));
    assert_eq!(ov["stats"]["total_sessions"], 3);
    let desc = run_json(mrecall_cmd(&fake_home, &mem_home).arg("describe"));
    assert!(!desc["schema"].as_array().unwrap().is_empty());

    // 5. session list & inspect & star
    let sessions = run_json(mrecall_cmd(&fake_home, &mem_home).args(["session", "list"]));
    assert_eq!(sessions.as_array().unwrap().len(), 3);
    let detail =
        run_json(mrecall_cmd(&fake_home, &mem_home).args(["session", "s1", "--star", "--tags", "rust,fts"]));
    assert_eq!(detail["detail"]["session"]["is_starred"], true);
    assert_eq!(detail["detail"]["session"]["tags"][0], "rust");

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
        "s1",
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

    // 9. transfer dry-run redaction check (no files written)
    let tr = run_json(mrecall_cmd(&fake_home, &mem_home).args(["transfer", "s1", "--to", "claude"]));
    assert_eq!(tr["dry_run"], true);
    assert!(tr["secrets_redacted"].as_u64().unwrap() >= 1);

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
