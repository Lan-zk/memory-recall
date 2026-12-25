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
