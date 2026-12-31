use std::fs;
use std::time::Duration;

use memory_core::{
    apply_mcp_patch, detect_agents, ensure_stable_mrecall_link, execute_uninstall,
    inspect_uninstall_plan, now_iso_and_epoch, preview_mcp_patch, refresh_agent_hook_binary,
    remove_mcp_config, set_hook_enabled_with_options, test_agent_mcp_connection, ConnectScope,
    HomePaths, MemoryDb, MemoryHome, NewCacheEvent, NewEvent, UninstallOptions,
};
use serde_json::{json, Value};
use tempfile::TempDir;

fn make_fake_binary(dir: &TempDir, name: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    path
}

#[test]
fn ensure_stable_mrecall_link_creates_and_updates_isolated_target() {
    let tmp = TempDir::new().unwrap();
    let mem_home = MemoryHome::from_path(tmp.path().join("mem-home"));
    let missing = tmp.path().join("does-not-exist");
    assert!(ensure_stable_mrecall_link(&mem_home, &missing).is_err());

    let bin_v1 = make_fake_binary(&tmp, "mrecall-v1");
    let link = ensure_stable_mrecall_link(&mem_home, &bin_v1).unwrap();
    let expected_name = if cfg!(windows) { "mrecall.exe" } else { "mrecall" };
    assert_eq!(link, mem_home.root().join("bin").join(expected_name));
    assert!(link.is_file());

    // Calling with the target itself returns as-is without failing.
    let same = ensure_stable_mrecall_link(&mem_home, &link).unwrap();
    assert_eq!(same, link);

    // Updating to a new source replaces the link/copy cleanly.
    let bin_v2 = tmp.path().join("mrecall-v2");
    fs::write(&bin_v2, "#!/bin/sh\necho v2\n").unwrap();
    let updated = ensure_stable_mrecall_link(&mem_home, &bin_v2).unwrap();
    assert_eq!(updated, link);
    assert_eq!(fs::read_to_string(&updated).unwrap(), "#!/bin/sh\necho v2\n");
    #[cfg(unix)]
    assert_eq!(
        fs::canonicalize(&updated).unwrap(),
        fs::canonicalize(&bin_v2).unwrap()
    );
}

#[test]
fn antigravity_mcp_path_priority_fallback_and_dual_uninstall() {
    let tmp = TempDir::new().unwrap();
    let mem_home = MemoryHome::from_path(tmp.path().join("mem-home"));
    mem_home.ensure_dirs().unwrap();
    let paths = HomePaths::from_root(tmp.path());

    let preferred = tmp.path().join(".gemini/config/mcp_config.json");
    let legacy = tmp.path().join(".gemini/antigravity/mcp_config.json");

    // Neither exists -> fallback to legacy path.
    assert_eq!(paths.mcp_config_path("antigravity").unwrap(), legacy);
    assert_eq!(
        paths.all_mcp_config_paths("antigravity").unwrap(),
        vec![preferred.clone(), legacy.clone()]
    );

    // Creating ~/.gemini/config dir switches selection to preferred path.
    fs::create_dir_all(preferred.parent().unwrap()).unwrap();
    assert_eq!(paths.mcp_config_path("antigravity").unwrap(), preferred);

    // Seed both preferred and legacy files with memory-recall + unrelated server.
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    let doc = json!({
        "mcpServers": {
            "memory-recall": { "command": "/missing/mrecall", "args": ["mcp"] },
            "other": { "command": "echo", "args": ["keep"] }
        }
    });
    fs::write(&preferred, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    fs::write(&legacy, serde_json::to_string_pretty(&doc).unwrap()).unwrap();

    // Seed stable bin link in memory home.
    let bin = make_fake_binary(&tmp, "mrecall-src");
    let stable_bin = ensure_stable_mrecall_link(&mem_home, &bin).unwrap();

    let plan = inspect_uninstall_plan(&mem_home, &paths).unwrap();
    assert!(plan.agents.iter().any(|a| a.agent == "antigravity"));
    assert!(plan
        .cli_paths
        .contains(&stable_bin.to_string_lossy().into_owned()));

    // Keep CLI links option preserves stable bin while still cleaning both AGY configs.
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
    assert!(report.agents_cleaned.contains(&"antigravity".to_string()));
    assert_eq!(report.files_modified.len(), 2);
    assert_eq!(report.backups_created.len(), 2);
    assert!(stable_bin.exists());

    for cfg in [&preferred, &legacy] {
        let parsed: Value = serde_json::from_str(&fs::read_to_string(cfg).unwrap()).unwrap();
        assert!(parsed["mcpServers"].get("memory-recall").is_none());
        assert!(parsed["mcpServers"].get("other").is_some());
    }

    // Re-run with remove_cli_links = true removes stable bin inside mem_home/bin.
    let report2 = execute_uninstall(
        &mem_home,
        &paths,
        &UninstallOptions {
            remove_agent_integrations: false,
            remove_cli_links: true,
            disable_watch: false,
            purge_data_dir: false,
        },
    )
    .unwrap();
    assert!(report2
        .cli_links_removed
        .contains(&stable_bin.to_string_lossy().into_owned()));
    assert!(!stable_bin.exists());
}

#[test]
fn detects_dead_mcp_and_hook_binaries_across_json_toml_yaml_and_quoted_spaces() {
    let tmp = TempDir::new().unwrap();
    let paths = HomePaths::from_root(tmp.path());
    let valid_bin = make_fake_binary(&tmp, "real-mrecall");
    let valid_bin_str = valid_bin.to_string_lossy().into_owned();

    // Claude JSON MCP (valid) + quoted hook path with spaces (missing).
    fs::write(
        tmp.path().join(".claude.json"),
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "memory-recall": { "command": valid_bin_str, "args": ["mcp"] }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let claude_hooks = tmp.path().join(".claude/settings.json");
    fs::create_dir_all(claude_hooks.parent().unwrap()).unwrap();
    let missing_spaced = "/nonexistent/Memory Recall.app/Contents/MacOS/mrecall";
    fs::write(
        &claude_hooks,
        serde_json::to_string_pretty(&json!({
            "hooks": {
                "SessionStart": [{
                    "matcher": "",
                    "hooks": [{
                        "type": "command",
                        "command": format!("\"{missing_spaced}\" hook session-start --agent claude"),
                        "_managed_by": "memory-recall"
                    }]
                }]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // OpenCode JSON array MCP (missing).
    let opencode_cfg = tmp.path().join(".config/opencode/opencode.json");
    fs::create_dir_all(opencode_cfg.parent().unwrap()).unwrap();
    fs::write(
        &opencode_cfg,
        serde_json::to_string_pretty(&json!({
            "mcp": {
                "memory-recall": {
                    "type": "local",
                    "command": ["/missing/opencode/mrecall", "mcp"],
                    "enabled": true
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // Codex TOML MCP (escaped backslashes/quotes, missing) + hook with Windows spaced path (missing).
    let codex_cfg = tmp.path().join(".codex/config.toml");
    fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    fs::write(
        &codex_cfg,
        "[mcp_servers.memory-recall]\ncommand = \"C:\\\\Program Files\\\\Memory Recall\\\\mrecall.exe\"\nargs = [\"mcp\"]\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join(".codex/hooks.json"),
        serde_json::to_string_pretty(&json!({
            "hooks": {
                "SessionStart": [{
                    "matcher": "",
                    "hooks": [{
                        "type": "command",
                        "command": "\"C:\\Program Files\\Memory Recall\\mrecall.exe\" hook session-start --agent codex",
                        "_managed_by": "memory-recall"
                    }]
                }]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // DSH YAML MCP in the tui profile (desktop profile is absent).
    let dsh_cfg = tmp.path().join(".dsh/profiles/tui/cordis.patch.yml");
    fs::create_dir_all(dsh_cfg.parent().unwrap()).unwrap();
    fs::write(
        &dsh_cfg,
        concat!(
            "command: \"/should/ignore/outside\"\n",
            "# >>> memory-recall-mcp-start >>>\n",
            "- insert:\n",
            "    - id: memory-recall\n",
            "      config:\n",
            "        command: \"/missing/dsh/mrecall\"\n",
            "        args:\n",
            "          - \"mcp\"\n",
            "# <<< memory-recall-mcp-end <<<\n"
        ),
    )
    .unwrap();

    let agents = detect_agents(&paths);
    let by_id = |id: &str| agents.iter().find(|a| a.agent == id).unwrap();

    let claude = by_id("claude");
    assert!(claude.mcp_configured);
    assert!(claude.mcp_binary_valid);
    assert_eq!(claude.mcp_binary_path.as_deref(), Some(valid_bin_str.as_str()));
    assert!(claude.hook_enabled);
    assert!(!claude.hook_binary_valid);
    assert_eq!(claude.hook_binary_path.as_deref(), Some(missing_spaced));

    let opencode = by_id("opencode");
    assert!(opencode.mcp_configured);
    assert!(!opencode.mcp_binary_valid);
    assert_eq!(
        opencode.mcp_binary_path.as_deref(),
        Some("/missing/opencode/mrecall")
    );

    let codex = by_id("codex");
    assert!(codex.mcp_configured);
    assert!(!codex.mcp_binary_valid);
    assert_eq!(
        codex.mcp_binary_path.as_deref(),
        Some(r"C:\Program Files\Memory Recall\mrecall.exe")
    );
    assert!(codex.hook_enabled);
    assert!(!codex.hook_binary_valid);
    assert_eq!(
        codex.hook_binary_path.as_deref(),
        Some(r"C:\Program Files\Memory Recall\mrecall.exe")
    );
    assert_eq!(
        codex.hook_prereq_warning.as_deref(),
        Some("codex_hooks_feature_disabled")
    );

    let dsh = by_id("dsh");
    assert!(dsh.mcp_configured);
    assert!(!dsh.mcp_binary_valid);
    assert_eq!(dsh.mcp_binary_path.as_deref(), Some("/missing/dsh/mrecall"));
}

#[test]
fn test_agent_mcp_connection_rejects_dead_configured_binary_and_refresh_preserves_prompt_recall() {
    let tmp = TempDir::new().unwrap();
    let backups = tmp.path().join("backups");
    let paths = HomePaths::from_root(tmp.path());

    // Configured with dead binary path -> must reject immediately even with valid fallback.
    fs::write(
        tmp.path().join(".claude.json"),
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "memory-recall": { "command": "/missing/configured/mrecall", "args": ["mcp"] }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let ping = test_agent_mcp_connection(
        &paths,
        "claude",
        "/bin/echo",
        Duration::from_millis(500),
    )
    .unwrap();
    assert!(!ping.ok);
    assert!(ping
        .error
        .as_deref()
        .unwrap_or("")
        .contains("configured binary missing: /missing/configured/mrecall"));

    // No hooks installed -> refresh returns false.
    assert!(!refresh_agent_hook_binary(&paths, &backups, "claude", "/new/mrecall").unwrap());

    // Install with prompt recall enabled, then refresh binary -> preserves UserPromptSubmit.
    set_hook_enabled_with_options(&paths, &backups, "claude", true, "/old/mrecall", true).unwrap();
    assert!(refresh_agent_hook_binary(&paths, &backups, "claude", "/new/mrecall").unwrap());
    let hooks_raw = fs::read_to_string(tmp.path().join(".claude/settings.json")).unwrap();
    assert!(hooks_raw.contains("/new/mrecall"));
    assert!(!hooks_raw.contains("/old/mrecall"));
    assert!(hooks_raw.contains("UserPromptSubmit"));

    // Install without prompt recall, then refresh binary -> keeps UserPromptSubmit absent.
    set_hook_enabled_with_options(&paths, &backups, "zcode", true, "/old/mrecall", false).unwrap();
    assert!(refresh_agent_hook_binary(&paths, &backups, "zcode", "/new/mrecall").unwrap());
    let zcode_raw = fs::read_to_string(tmp.path().join(".zcode/cli/config.json")).unwrap();
    assert!(zcode_raw.contains("/new/mrecall"));
    assert!(!zcode_raw.contains("/old/mrecall"));
    let zcode_doc: Value = serde_json::from_str(&zcode_raw).unwrap();
    assert_eq!(zcode_doc["hooks"]["enabled"], json!(true));
    assert!(zcode_doc["hooks"]["events"]["SessionStart"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));
    assert!(zcode_doc["hooks"]["events"].get("UserPromptSubmit").is_none());
    assert!(zcode_doc["hooks"].get("SessionStart").is_none());
}

#[test]
fn zcode_mcp_patch_uses_mcp_servers_and_migrates_legacy_layout() {
    let tmp = TempDir::new().unwrap();
    let backups = tmp.path().join("backups");
    let paths = HomePaths::from_root(tmp.path());
    let cfg = tmp.path().join(".zcode/cli/config.json");
    fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    fs::write(
        &cfg,
        serde_json::to_string_pretty(&json!({
            "mcp": {
                "servers": {
                    "other": { "command": "echo", "args": ["keep"] }
                }
            },
            "mcpServers": {
                "memory-recall": { "command": "/legacy/mrecall", "args": ["mcp"] }
            },
            "hooks": {
                "events": {
                    "SessionStart": [{
                        "hooks": [{
                            "type": "command",
                            "command": "node \"C:\\x\\skills\\memory-recall\\scripts\\amem-hook.js\" SessionStart",
                            "timeout": 15
                        }]
                    }],
                    "UserPromptSubmit": [{
                        "hooks": [{
                            "type": "command",
                            "command": "node \"C:\\x\\skills\\memory-recall\\scripts\\amem-hook.js\" UserPromptSubmit",
                            "timeout": 15
                        }]
                    }]
                },
                "enabled": true
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let preview =
        preview_mcp_patch(&paths, "zcode", ConnectScope::FullArchive, None, "/bin/mrecall")
            .unwrap();
    apply_mcp_patch(&backups, &preview).unwrap();
    let doc: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
    assert_eq!(
        doc["mcp"]["servers"]["memory-recall"]["command"],
        json!("/bin/mrecall")
    );
    assert_eq!(doc["mcp"]["servers"]["memory-recall"]["args"], json!(["mcp"]));
    assert!(doc["mcp"]["servers"].get("other").is_some());
    assert!(doc["mcpServers"].get("memory-recall").is_none());

    let status = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "zcode")
        .unwrap();
    assert!(status.mcp_configured);
    assert_eq!(status.mcp_binary_path.as_deref(), Some("/bin/mrecall"));

    // Hook install replaces the legacy Node amem-hook entries in hooks.events and enables hooks.
    set_hook_enabled_with_options(&paths, &backups, "zcode", true, "/bin/mrecall", false).unwrap();
    let doc: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
    let events = doc["hooks"]["events"].as_object().unwrap();
    let session_start = events.get("SessionStart").and_then(Value::as_array).unwrap();
    assert_eq!(session_start.len(), 1);
    let cmd = session_start[0]["hooks"][0]["command"].as_str().unwrap();
    assert!(cmd.contains("/bin/mrecall"));
    assert!(cmd.contains("hook session-start --agent zcode"));
    assert!(session_start[0]["hooks"][0]["timeout"].is_number());
    assert!(events.get("UserPromptSubmit").is_none());
    assert_eq!(doc["hooks"]["enabled"], json!(true));

    // Uninstall removes the MCP entry from mcp.servers and strips managed hooks.
    remove_mcp_config(&paths, &backups, "zcode").unwrap();
    let doc: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
    assert!(doc["mcp"]["servers"].get("memory-recall").is_none());
    assert!(doc["mcp"]["servers"].get("other").is_some());
    set_hook_enabled_with_options(&paths, &backups, "zcode", false, "/bin/mrecall", false).unwrap();
    let doc: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
    assert!(!doc["hooks"]["events"]
        .as_object()
        .map(|e| e.contains_key("SessionStart"))
        .unwrap_or(false));
}

#[test]
fn codex_hooks_feature_detection_and_auto_patching() {
    let tmp = TempDir::new().unwrap();
    let backups = tmp.path().join("backups");
    let paths = HomePaths::from_root(tmp.path());
    let codex_toml = tmp.path().join(".codex/config.toml");
    fs::create_dir_all(codex_toml.parent().unwrap()).unwrap();

    // Case 1: missing [features] section -> appended.
    fs::write(&codex_toml, "model = \"gpt-5\"\n").unwrap();
    set_hook_enabled_with_options(&paths, &backups, "codex", true, "mrecall", false).unwrap();
    let after1 = fs::read_to_string(&codex_toml).unwrap();
    assert!(after1.contains("model = \"gpt-5\""));
    assert!(after1.contains("[features]\nhooks = true"));
    let codex1 = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "codex")
        .unwrap();
    assert!(codex1.hook_prereq_warning.is_none());

    // Case 2: existing [features] with hooks = false -> flipped to true.
    fs::write(&codex_toml, "[features]\nother = false\nhooks = false\n").unwrap();
    let codex_warn = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "codex")
        .unwrap();
    assert_eq!(
        codex_warn.hook_prereq_warning.as_deref(),
        Some("codex_hooks_feature_disabled")
    );
    set_hook_enabled_with_options(&paths, &backups, "codex", true, "mrecall", false).unwrap();
    let after2 = fs::read_to_string(&codex_toml).unwrap();
    assert!(after2.contains("other = false"));
    assert!(after2.contains("hooks = true"));
    assert!(!after2.contains("hooks = false"));

    // Case 3: existing [features] without hooks key -> inserted under [features].
    fs::write(
        &codex_toml,
        "[features]\nexperimental = true\n\n[mcp_servers.other]\ncommand = \"echo\"\n",
    )
    .unwrap();
    set_hook_enabled_with_options(&paths, &backups, "codex", true, "mrecall", false).unwrap();
    let after3 = fs::read_to_string(&codex_toml).unwrap();
    assert!(after3.contains("[features]\nhooks = true\nexperimental = true"));
    let codex3 = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "codex")
        .unwrap();
    assert!(codex3.hook_prereq_warning.is_none());
}

#[test]
fn detect_flags_unquoted_backslash_hook_command_and_repair_requotes_it() {
    let tmp = TempDir::new().unwrap();
    let backups = tmp.path().join("backups");
    let paths = HomePaths::from_root(tmp.path());
    let settings = tmp.path().join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let legacy_bin = r"C:\Users\lzk\.memory-recall\bin\mrecall.exe";
    fs::write(
        &settings,
        serde_json::to_string_pretty(&json!({
            "hooks": {
                "SessionStart": [{
                    "matcher": "",
                    "hooks": [{
                        "type": "command",
                        "command": format!("{legacy_bin} hook session-start --agent claude"),
                        "_managed_by": "memory-recall"
                    }]
                }]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let claude = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "claude")
        .unwrap();
    assert!(claude.hook_enabled);
    assert_eq!(
        claude.hook_prereq_warning.as_deref(),
        Some("hook_command_unquoted_backslash")
    );

    assert!(refresh_agent_hook_binary(&paths, &backups, "claude", legacy_bin).unwrap());
    let claude = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "claude")
        .unwrap();
    assert!(claude.hook_prereq_warning.is_none());
    let rewritten: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(
        rewritten["hooks"]["SessionStart"][0]["hooks"][0]["command"].as_str(),
        Some(r#""C:\Users\lzk\.memory-recall\bin\mrecall.exe" hook session-start --agent claude"#)
    );
}

#[test]
fn cache_daily_writes_and_latest_event_id() {
    let db = MemoryDb::open_in_memory().unwrap();
    assert_eq!(db.latest_event_id().unwrap(), 0);

    let (now_iso, now_epoch) = now_iso_and_epoch();
    let ev = NewEvent {
        event_uid: "ev-1".into(),
        source: "claude".into(),
        session_id: "s-1".into(),
        project: "demo".into(),
        project_path: "/work/demo".into(),
        title: "Demo".into(),
        role: "user".into(),
        content: "hello".into(),
        raw_tool_summary: String::new(),
        ts: now_iso.clone(),
        ts_epoch: now_epoch,
        origin_path: "/fake.jsonl".into(),
        meta_json: "{}".into(),
    };
    assert!(db.insert_event(&ev).unwrap());
    assert!(db.latest_event_id().unwrap() >= 1);

    let mk = |op: &str, hit: bool| NewCacheEvent {
        tier: "l1".into(),
        channel: "mcp".into(),
        agent: "claude".into(),
        project: "demo".into(),
        operation: op.into(),
        action: format!("test:{op}"),
        hit,
        items_returned: i64::from(hit),
        tokens_served: 50,
        ..Default::default()
    };
    db.record_cache_event_at(&mk("read", true), &now_iso, now_epoch)
        .unwrap();
    db.record_cache_event_at(&mk("read", false), &now_iso, now_epoch)
        .unwrap();
    db.record_cache_event_at(&mk("write", true), &now_iso, now_epoch)
        .unwrap();
    db.record_cache_event_at(&mk("sync", true), &now_iso, now_epoch)
        .unwrap();

    let summary = db.cache_telemetry_summary(Some("demo"), 10).unwrap();
    assert_eq!(summary.total_calls_7d, 2);
    assert_eq!(summary.total_hits_7d, 1);
    assert_eq!(summary.total_writes_7d, 2);
    let today_pt = summary.daily_7d.last().unwrap();
    assert_eq!(today_pt.calls, 2);
    assert_eq!(today_pt.hits, 1);
    assert_eq!(today_pt.writes, 2);
}

#[test]
fn antigravity_hooks_install_preserve_existing_refresh_and_uninstall() {
    let tmp = TempDir::new().unwrap();
    let mem_home = MemoryHome::from_path(tmp.path().join("mem-home"));
    mem_home.ensure_dirs().unwrap();
    let paths = HomePaths::from_root(tmp.path());

    let hooks_path = paths.hook_config_path("antigravity").unwrap();
    assert_eq!(hooks_path, tmp.path().join(".gemini/config/hooks.json"));
    fs::create_dir_all(hooks_path.parent().unwrap()).unwrap();
    fs::write(
        &hooks_path,
        serde_json::to_string_pretty(&json!({
            "orca-status": {
                "PreInvocation": [{ "type": "command", "command": "/bin/true", "timeout": 10 }]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let bin1 = make_fake_binary(&tmp, "mrecall-agy-1");
    let bin2 = make_fake_binary(&tmp, "mrecall-agy-2");

    // Enable SessionStart + PreInvocation prompt recall.
    let status = set_hook_enabled_with_options(
        &paths,
        &mem_home.backups_dir(),
        "antigravity",
        true,
        bin1.to_str().unwrap(),
        true,
    )
    .unwrap();
    assert!(status.enabled);
    assert!(status.installed);

    let parsed: Value = serde_json::from_str(&fs::read_to_string(&hooks_path).unwrap()).unwrap();
    assert!(parsed.get("orca-status").is_some(), "existing named hook preserved");
    assert!(parsed.get("hooks").is_none(), "must use Antigravity top-level named hook format");
    let mr = &parsed["memory-recall"];
    assert_eq!(mr["SessionStart"][0]["type"], "command");
    assert!(mr["SessionStart"][0]["command"]
        .as_str()
        .unwrap()
        .contains("session-start --agent antigravity"));
    assert!(mr["SessionStart"][0].get("_managed_by").is_none());
    assert!(mr["PreInvocation"][0]["command"]
        .as_str()
        .unwrap()
        .contains("user-prompt-submit --agent antigravity"));

    // Detect sees hook_supported, hook_enabled, prompt_recall_enabled, and valid binary.
    let ag = detect_agents(&paths)
        .into_iter()
        .find(|a| a.agent == "antigravity")
        .unwrap();
    assert!(ag.hook_supported);
    assert!(ag.hook_enabled);
    assert!(ag.prompt_recall_enabled);
    assert!(ag.hook_binary_valid);

    // Refresh preserves PreInvocation and updates executable path.
    assert!(refresh_agent_hook_binary(
        &paths,
        &mem_home.backups_dir(),
        "antigravity",
        bin2.to_str().unwrap()
    )
    .unwrap());
    let refreshed: Value = serde_json::from_str(&fs::read_to_string(&hooks_path).unwrap()).unwrap();
    assert!(refreshed["memory-recall"]["SessionStart"][0]["command"]
        .as_str()
        .unwrap()
        .contains(bin2.to_str().unwrap()));
    assert!(refreshed["memory-recall"]["PreInvocation"][0]["command"]
        .as_str()
        .unwrap()
        .contains(bin2.to_str().unwrap()));

    // Uninstall removes only memory-recall and keeps orca-status intact.
    let plan = inspect_uninstall_plan(&mem_home, &paths).unwrap();
    assert!(plan
        .agents
        .iter()
        .any(|a| a.agent == "antigravity" && a.hook_config_path.is_some()));
    execute_uninstall(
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
    let after: Value = serde_json::from_str(&fs::read_to_string(&hooks_path).unwrap()).unwrap();
    assert!(after.get("memory-recall").is_none());
    assert!(after.get("orca-status").is_some());
}
