use std::process::{Command, Stdio};

use memory_core::{write_l0, MemoryDb, MemoryHome, NewEvent};
use serde_json::{json, Value};

#[test]
fn cli_hooks_context_and_cache_stats_record_telemetry() {
    let tmp = tempfile::tempdir().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mhome"));
    let db = MemoryDb::open_home(&home).unwrap();
    db.insert_event(&NewEvent {
        event_uid: "cli-ev-1".into(),
        source: "claude".into(),
        session_id: "cli-s1".into(),
        project: "demo".into(),
        project_path: "/work/demo".into(),
        title: "Cache Test".into(),
        role: "user".into(),
        content: "optimize pagination_fix query performance".into(),
        raw_tool_summary: String::new(),
        ts: "2026-12-25T10:00:00Z".into(),
        ts_epoch: 1798192800,
        origin_path: "/fake.jsonl".into(),
        meta_json: "{}".into(),
    })
    .unwrap();
    write_l0(&db, "demo", "Demo L0 hot cache brief.", Some("claude")).unwrap();
    drop(db);

    let bin = env!("CARGO_BIN_EXE_mrecall");
    let home_arg = home.root().to_string_lossy().into_owned();

    let run_cli = |args: &[&str]| {
        let out = Command::new(bin)
            .arg("--home")
            .arg(&home_arg)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("spawn mrecall");
        assert!(
            out.status.success(),
            "mrecall {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let s_out = run_cli(&["-p", "demo", "hook", "session-start", "--agent", "claude"]);
    assert!(s_out.contains("session-start"));

    let p_out = run_cli(&["-p", "demo", "hook", "--agent", "codex", "user-prompt-submit"]);
    assert!(p_out.contains("user-prompt-submit"));

    let c_out = run_cli(&["-p", "demo", "--caller", "opencode", "context", "--json"]);
    assert!(c_out.contains("Demo L0 hot cache brief."));

    let stats_out = run_cli(&["cache-stats", "--recent", "5", "--json"]);
    let parsed: Value = serde_json::from_str(&stats_out).expect("cache-stats json");
    assert_eq!(parsed["total_calls_7d"], 4);
    assert_eq!(parsed["total_hits_7d"], 2);
    let agents = parsed["by_agent"].as_array().unwrap();
    assert!(agents.iter().any(|a| a["agent"] == "claude" && a["channels"] == json!(["hook"])));
    assert!(agents.iter().any(|a| a["agent"] == "codex" && a["channels"] == json!(["hook"])));
    assert!(agents.iter().any(|a| a["agent"] == "opencode" && a["channels"] == json!(["cli"])));
}

#[test]
fn cli_full_skill_telemetry_orca_attribution_and_cwd_auto_scoping() {
    use std::path::Path;

    const AGENT_ENV_VARS: &[&str] = &[
        "MEMORY_RECALL_AGENT",
        "CLAUDECODE",
        "CLAUDE_CODE",
        "CLAUDE_PROJECT_DIR",
        "CLAUDE_SESSION_ID",
        "CODEX_CI",
        "CODEX_SESSION_ID",
        "CODEX_THREAD_ID",
        "CODEX_HOME",
        "CODEX_SANDBOX",
        "CODEX_MANAGED_BY_NPM",
        "ZCODE_SESSION_ID",
        "ZCODE_HOME",
        "ZCODE_CLI",
        "OPENCODE",
        "OPENCODE_SESSION_ID",
        "DSH_SESSION_ID",
        "DSH_HOME",
        "CURSOR_AGENT",
        "CURSOR_TRACE_ID",
        "GEMINI_CLI",
        "GEMINI_SESSION_ID",
        "ANTIGRAVITY_AGENT",
        "ANTIGRAVITY_SESSION_ID",
        "ANTIGRAVITY_CONVERSATION_ID",
        "ANTIGRAVITY_ROOT_CONVERSATION_ID",
        "ANTIGRAVITY_APP_DATA_DIR",
        "ANTIGRAVITY_TRAJECTORY_ID",
        "ORCA_AGENT_SESSION_ID",
        "ORCA_SESSION_ID",
        "ORCA_STRUCTURED_SESSION",
        "ORCA_ENVIRONMENT",
        "ORCA_USER_DATA_PATH",
    ];

    let tmp = tempfile::tempdir().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("mhome"));
    let db = MemoryDb::open_home(&home).unwrap();
    let non_tmp_base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    std::fs::create_dir_all(&non_tmp_base).unwrap();
    let cwd_tmp = tempfile::tempdir_in(&non_tmp_base).unwrap();
    let alpha_dir = cwd_tmp.path().join("alpha-repo");
    let beta_dir = cwd_tmp.path().join("beta-repo");
    let unknown_dir = cwd_tmp.path().join("unknown-dir");
    std::fs::create_dir_all(&alpha_dir).unwrap();
    std::fs::create_dir_all(&beta_dir).unwrap();
    std::fs::create_dir_all(&unknown_dir).unwrap();

    for (uid, sid, proj, dir, content) in [
        ("ev-a", "s-alpha", "alpha-repo", &alpha_dir, "alpha_token details"),
        ("ev-b", "s-beta", "beta-repo", &beta_dir, "beta_token details"),
    ] {
        db.insert_events_batch(&[NewEvent {
            event_uid: uid.into(),
            source: "antigravity".into(),
            session_id: sid.into(),
            project: proj.into(),
            project_path: dir.to_string_lossy().into_owned(),
            title: format!("{proj} session"),
            role: "user".into(),
            content: content.into(),
            raw_tool_summary: String::new(),
            ts: "2026-12-28T01:00:00Z".into(),
            ts_epoch: 1_798_419_600,
            origin_path: "/fake.jsonl".into(),
            meta_json: "{}".into(),
        }])
        .unwrap();
        memory_core::upsert_memory(
            &db,
            &memory_core::MemoryInput {
                id: None,
                scope: "project".into(),
                project: proj.into(),
                tier: "l1".into(),
                kind: "decision".into(),
                title: format!("{proj} card"),
                summary: format!("{proj} summary"),
                body: format!("{proj} body"),
                status: Some("active".into()),
                auto_load: true,
                source_session_id: None,
                source_event_id: None,
                source_agent: Some("antigravity".into()),
                anchors: Vec::new(),
                superseded_by_id: None,
            },
        )
        .unwrap();
    }
    drop(db);

    let bin = env!("CARGO_BIN_EXE_mrecall");
    let home_arg = home.root().to_string_lossy().into_owned();
    let run_in = |cwd: &Path, extra_env: &[(&str, &str)], args: &[&str]| -> Value {
        let mut cmd = Command::new(bin);
        cmd.current_dir(cwd)
            .arg("--home")
            .arg(&home_arg)
            .args(args)
            .stdin(Stdio::null());
        for k in AGENT_ENV_VARS {
            cmd.env_remove(k);
        }
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("spawn mrecall");
        assert!(
            out.status.success(),
            "mrecall {args:?} failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("json output")
    };

    let orca_env = [("ORCA_AGENT_SESSION_ID", "sess-win-1")];
    let ov_alpha = run_in(&alpha_dir, &orca_env, &["overview", "--json"]);
    let ov_projs: Vec<&str> = ov_alpha["recent_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["project"].as_str().unwrap())
        .collect();
    assert_eq!(ov_projs, vec!["alpha-repo"]);

    let hit_alpha = run_in(&alpha_dir, &orca_env, &["search", "alpha_token", "--json"]);
    assert_eq!(hit_alpha["hits"].as_array().unwrap().len(), 1);
    let miss_beta = run_in(&alpha_dir, &orca_env, &["search", "beta_token", "--json"]);
    assert_eq!(miss_beta["hits"].as_array().unwrap().len(), 0);
    let hit_beta_all = run_in(
        &alpha_dir,
        &orca_env,
        &["search", "beta_token", "--all-projects", "--json"],
    );
    assert_eq!(hit_beta_all["hits"].as_array().unwrap().len(), 1);

    let sess_alpha = run_in(&alpha_dir, &orca_env, &["session", "list", "--json"]);
    assert_eq!(sess_alpha.as_array().unwrap().len(), 1);
    assert_eq!(sess_alpha[0]["project"], "alpha-repo");

    let mem_alpha = run_in(&alpha_dir, &orca_env, &["memory", "list", "--json"]);
    assert_eq!(mem_alpha.as_array().unwrap().len(), 1);
    assert_eq!(mem_alpha[0]["project"], "alpha-repo");

    let _ = run_in(
        &alpha_dir,
        &orca_env,
        &["sql", "SELECT COUNT(*) FROM sessions", "--json"],
    );
    let _ = run_in(&alpha_dir, &orca_env, &["native-memories", "--json"]);
    let _ = run_in(
        &alpha_dir,
        &orca_env,
        &[
            "memory",
            "propose",
            "--title",
            "Orca Proposed",
            "--body",
            "Test proposal body",
            "--json",
        ],
    );
    let _ = run_in(
        &alpha_dir,
        &orca_env,
        &["handoff", "--target", "codex", "--next-steps", "Continue", "--json"],
    );

    // Specific CLI env marker overrides Orca host marker.
    let claude_in_orca = [("CLAUDECODE", "1"), ("ORCA_AGENT_SESSION_ID", "sess-win-1")];
    let _ = run_in(&alpha_dir, &claude_in_orca, &["describe", "--json"]);

    // Unknown directory falls back to all projects.
    let ov_unknown = run_in(&unknown_dir, &orca_env, &["overview", "--json"]);
    assert_eq!(ov_unknown["recent_sessions"].as_array().unwrap().len(), 2);

    let db = MemoryDb::open_home(&home).unwrap();
    let events = db.list_cache_events(None, 50).unwrap();
    for action in [
        "cli:overview",
        "cli:search",
        "cli:session-list",
        "cli:memory-list",
        "cli:sql",
        "cli:native-memories",
        "cli:memory-propose",
        "cli:handoff",
    ] {
        assert!(
            events
                .iter()
                .any(|e| e.action == action && e.agent == "antigravity"),
            "missing antigravity event for {action}: {events:?}"
        );
    }
    assert!(
        events
            .iter()
            .any(|e| e.action == "cli:describe" && e.agent == "claude"),
        "expected cli:describe to attribute to claude inside Orca: {events:?}"
    );
}
