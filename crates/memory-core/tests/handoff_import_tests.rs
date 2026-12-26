use std::fs;
use std::sync::{atomic::AtomicBool, Arc};

use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::TempDir;

use memory_core::{
    delete_handoff, discover_cc_switch_configs, discover_magpie_configs,
    format_terminal_launch_command, launch_resume_in_terminal, list_handoffs,
    migrate_session_native, migrate_session_native_with_options, parse_magpie_providers_json,
    resolve_auto_organize_ai_config, retry_auto_organize_project_with_builtin_invoker,
    run_auto_organize_tick, set_handoff_active_next, write_l0, AiApiStyle, AiAuthMethod,
    AiConfigItem, AiProvider, AppConfig, AutoOrganizeConfig, AutoOrganizeMode, BuiltinLlmResponse,
    MemoryDb, MemoryHome, MigrationRequest, MigrationSupport, OrganizeEngine, TargetRoots,
    MAGPIE_GATEWAY_IMPORT_ID,
};

#[test]
fn magpie_parser_handles_real_schema_keys_protocols_and_delisted() {
    let secret_claude = "sk-ant-magpie-secret-99999";
    let secret_deepseek = "sk-ds-active-88888";
    let secret_off = "sk-ds-disabled-00000";
    let secret_responses = "sk-resp-77777";
    let secret_gemini = "AIza-gemini-66666";

    let raw = json!({
        "providers": [
            {
                "id": "anthropic-main",
                "name": "Anthropic Main",
                "preset": "anthropic",
                "key": secret_claude,
                "anthropic": "https://api.anthropic.com/v1",
                "models": ["claude-sonnet-4-5", "claude-old-delisted"],
                "accountModels": {
                    "pro": ["claude-opus-4-1", "claude-sonnet-4-5"]
                },
                "delisted": ["claude-old-delisted"]
            },
            {
                "id": "ds-relay",
                "name": "DeepSeek Pool",
                "preset": "deepseek",
                "key": "",
                "keys": [
                    { "name": "dead", "key": secret_off, "off": true },
                    { "name": "live", "key": secret_deepseek, "off": false }
                ],
                "chat": "https://api.deepseek.com/v1",
                "models": ["deepseek-chat", "deepseek-reasoner"]
            },
            {
                "id": "oai-resp",
                "name": "OpenAI Responses",
                "preset": "openai",
                "key": secret_responses,
                "responses": "https://api.openai.com/v1/responses",
                "models": ["gpt-5-codex"]
            },
            {
                "id": "gem-main",
                "name": "Gemini Direct",
                "preset": "gemini",
                "key": secret_gemini,
                "gemini": "https://generativelanguage.googleapis.com",
                "models": ["gemini-2.5-pro"]
            },
            {
                "id": "local-ollama",
                "name": "Local Ollama",
                "preset": "ollama",
                "key": "",
                "chat": "http://127.0.0.1:11434/v1",
                "models": ["qwen2.5-coder"]
            },
            {
                "id": "no-key-remote",
                "name": "Missing Key",
                "preset": "openai",
                "key": "",
                "keys": [{ "name": "disabled", "key": "sk-never-leak-me", "off": true }],
                "chat": "https://api.openai.com/v1"
            },
            {
                "id": "no-url",
                "name": "Missing Endpoint",
                "preset": "custom",
                "key": "sk-also-never-leak-me"
            }
        ]
    })
    .to_string();

    let report = parse_magpie_providers_json(&raw).unwrap();
    assert_eq!(report.source, "magpie");
    assert_eq!(report.configs.len(), 5);
    assert_eq!(report.skipped.len(), 2);

    // Secrets must never appear in skipped reasons or names.
    for sk in &report.skipped {
        assert!(!sk.name.contains("sk-"));
        assert!(!sk.reason.contains("sk-"));
    }

    let claude = &report.configs[0];
    assert_eq!(claude.name, "Anthropic Main");
    assert_eq!(claude.config.provider, AiProvider::Claude);
    assert_eq!(claude.config.api_style, AiApiStyle::AnthropicMessages);
    assert_eq!(claude.config.api_key, secret_claude);
    assert_eq!(claude.config.model, "claude-sonnet-4-5");
    assert_eq!(
        report.available_models.get(&claude.id).unwrap(),
        &vec![
            "claude-sonnet-4-5".to_string(),
            "claude-opus-4-1".to_string()
        ]
    );

    let ds = &report.configs[1];
    assert_eq!(ds.config.provider, AiProvider::Deepseek);
    assert_eq!(ds.config.api_style, AiApiStyle::Completions);
    assert_eq!(ds.config.api_key, secret_deepseek);
    assert_eq!(ds.config.model, "deepseek-chat");

    let resp = &report.configs[2];
    assert_eq!(resp.config.provider, AiProvider::Openai);
    assert_eq!(resp.config.api_style, AiApiStyle::Responses);
    assert_eq!(resp.config.endpoint, "https://api.openai.com/v1/responses");

    let gem = &report.configs[3];
    assert_eq!(gem.config.provider, AiProvider::Gemini);
    assert_eq!(gem.config.model, "gemini-2.5-pro");

    let ollama = &report.configs[4];
    assert_eq!(ollama.config.provider, AiProvider::Ollama);
    assert!(ollama.config.api_key.is_empty());
}

#[test]
fn discover_magpie_configs_reads_override_home_and_handles_missing() {
    let tmp = TempDir::new().unwrap();
    let empty = discover_magpie_configs(Some(tmp.path())).unwrap();
    assert_eq!(empty.source, "magpie");
    assert!(empty.found_path.is_none());
    assert!(empty.configs.is_empty());

    let magpie_dir = tmp.path().join(".config").join("magpie");
    fs::create_dir_all(&magpie_dir).unwrap();
    let file = magpie_dir.join("providers.json");
    fs::write(
        &file,
        json!({
            "providers": [{
                "id": "kimi-1",
                "name": "Kimi",
                "preset": "kimi",
                "key": "sk-kimi-123456",
                "chat": "https://api.moonshot.cn/v1",
                "models": ["moonshot-v1-32k"]
            }]
        })
        .to_string(),
    )
    .unwrap();

    let found = discover_magpie_configs(Some(tmp.path())).unwrap();
    assert_eq!(
        found.found_path.as_deref(),
        Some(file.to_string_lossy().as_ref())
    );
    assert_eq!(found.configs.len(), 1);
    assert_eq!(found.configs[0].config.provider, AiProvider::Kimi);
    assert_eq!(found.configs[0].config.model, "moonshot-v1-32k");
}

#[test]
fn discover_magpie_configs_imports_local_gateway_first_with_routed_models() {
    let tmp = TempDir::new().unwrap();
    let magpie_dir = tmp.path().join(".config").join("magpie");
    fs::create_dir_all(&magpie_dir).unwrap();

    fs::write(
        magpie_dir.join("gateway.json"),
        json!({ "addr": "127.0.0.1:3425", "serves": "app" }).to_string(),
    )
    .unwrap();
    fs::write(
        magpie_dir.join("applied.json"),
        json!({
            "claude": { "fields": { "model": "opencode-go/deepseek-v4.1-flash[1m]" } },
            "dsh": { "fields": { "model": "magpie/auto/glm-5.3-flash" } }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        magpie_dir.join("caller-keys.json"),
        json!([{ "id": "k1", "secret": "sk-magpie-lan-secret-1234" }]).to_string(),
    )
    .unwrap();
    fs::write(
        magpie_dir.join("providers.json"),
        json!({
            "providers": [
                {
                    "id": "zhipu",
                    "name": "Zhipu GLM",
                    "preset": "zhipu",
                    "key": "sk-zhipu-99999",
                    "chat": "https://open.bigmodel.cn/api/coding/paas/v4",
                    "models": ["glm-5.3"]
                },
                {
                    "id": "opencode-zen-free",
                    "name": "Free Zen",
                    "key": "",
                    "models": ["big-pickle", "old-dead"],
                    "delisted": ["old-dead"]
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let report = discover_magpie_configs(Some(tmp.path())).unwrap();
    assert_eq!(
        report.found_path.as_deref(),
        Some(magpie_dir.to_string_lossy().as_ref())
    );
    assert!(report.configs.len() >= 2);

    let gw = &report.configs[0];
    assert_eq!(gw.id, MAGPIE_GATEWAY_IMPORT_ID);
    assert_eq!(gw.name, "Magpie 本地网关 (127.0.0.1:3425)");
    assert_eq!(gw.config.provider, AiProvider::OpenaiCompatible);
    assert_eq!(gw.config.api_style, AiApiStyle::Completions);
    assert_eq!(gw.config.endpoint, "http://127.0.0.1:3425/v1");
    assert_eq!(gw.config.api_key, "magpie");
    assert_eq!(gw.config.model, "opencode-go/deepseek-v4.1-flash");

    let models = report.available_models.get(MAGPIE_GATEWAY_IMPORT_ID).unwrap();
    assert!(models.contains(&"opencode-go/deepseek-v4.1-flash".to_string()));
    assert!(models.contains(&"auto/glm-5.3-flash".to_string()));
    assert!(models.contains(&"zhipu/glm-5.3".to_string()));
    assert!(models.contains(&"opencode-zen-free/big-pickle".to_string()));
    assert!(!models.contains(&"opencode-zen-free/old-dead".to_string()));

    // Direct upstream provider remains available after index 0.
    assert_eq!(report.configs[1].name, "Zhipu GLM");

    // Wildcard bind address normalizes to 127.0.0.1.
    fs::write(
        magpie_dir.join("gateway.json"),
        json!({ "addr": "0.0.0.0:3425" }).to_string(),
    )
    .unwrap();
    let wildcard_report = discover_magpie_configs(Some(tmp.path())).unwrap();
    assert_eq!(
        wildcard_report.configs[0].config.endpoint,
        "http://127.0.0.1:3425/v1"
    );
}

#[test]
fn discover_magpie_configs_works_with_gateway_only_and_lan_caller_key() {
    let tmp = TempDir::new().unwrap();
    let magpie_dir = tmp.path().join(".config").join("magpie");
    fs::create_dir_all(&magpie_dir).unwrap();

    let gw_file = magpie_dir.join("gateway.json");
    fs::write(
        &gw_file,
        json!({ "addr": "192.168.1.50:3425" }).to_string(),
    )
    .unwrap();
    fs::write(
        magpie_dir.join("caller-keys.json"),
        json!([{ "id": "k1", "secret": "sk-lan-caller-secret" }]).to_string(),
    )
    .unwrap();

    let report = discover_magpie_configs(Some(tmp.path())).unwrap();
    assert_eq!(
        report.found_path.as_deref(),
        Some(gw_file.to_string_lossy().as_ref())
    );
    assert_eq!(report.configs.len(), 1);
    let gw = &report.configs[0];
    assert_eq!(gw.id, MAGPIE_GATEWAY_IMPORT_ID);
    assert_eq!(gw.config.endpoint, "http://192.168.1.50:3425/v1");
    assert_eq!(gw.config.api_key, "sk-lan-caller-secret");
}

#[test]
fn discover_cc_switch_configs_reads_sqlite_readonly_and_handles_missing() {
    let tmp = TempDir::new().unwrap();

    // Missing DB returns empty report cleanly.
    let missing = discover_cc_switch_configs(Some(tmp.path())).unwrap();
    assert_eq!(missing.source, "cc-switch");
    assert!(missing.found_path.is_none());
    assert!(missing.configs.is_empty());

    let dir = tmp.path().join(".cc-switch");
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("cc-switch.db");
    fs::write(
        dir.join("settings.json"),
        json!({ "currentProviderClaude": "p-claude-proxy" }).to_string(),
    )
    .unwrap();

    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE providers (
            id TEXT PRIMARY KEY,
            app_type TEXT NOT NULL,
            name TEXT NOT NULL,
            settings_config TEXT NOT NULL,
            is_current INTEGER DEFAULT 0
        );",
    )
    .unwrap();

    let claude_proxy = json!({
        "env": {
            "ANTHROPIC_AUTH_TOKEN": "tok-claude-proxy-abc",
            "ANTHROPIC_BASE_URL": "https://relay.example.com/anthropic",
            "ANTHROPIC_MODEL": "claude-sonnet-4-5",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-opus-4-1"
        }
    })
    .to_string();
    let claude_official = json!({
        "env": {
            "ANTHROPIC_API_KEY": "sk-ant-official-xyz",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-4-20250514"
        }
    })
    .to_string();
    let codex_cfg = json!({
        "auth": { "OPENAI_API_KEY": "sk-codex-123" },
        "config": "model = \"gpt-5-codex\"\n\n[model_providers.custom]\nbase_url = \"https://codex-relay.example.com/v1\"\nwire_api = \"responses\"\n"
    })
    .to_string();
    let gemini_cfg = json!({
        "env": {
            "GEMINI_API_KEY": "AIza-cc-switch-gem",
            "GOOGLE_GEMINI_BASE_URL": "https://gem.example.com",
            "GEMINI_MODEL": "gemini-2.5-flash"
        }
    })
    .to_string();
    let claude_empty = json!({ "env": {} }).to_string();

    for (id, app, name, cfg, cur) in [
        ("p-claude-official", "claude", "Claude Official", claude_official, 0),
        ("p-claude-proxy", "claude", "Claude Relay", claude_proxy, 0),
        ("p-codex", "codex", "Codex Relay", codex_cfg, 1),
        ("p-gemini", "gemini", "Gemini Relay", gemini_cfg, 0),
        ("p-empty", "claude", "OAuth Only", claude_empty, 0),
    ] {
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, is_current) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, app, name, cfg, cur],
        )
        .unwrap();
    }
    drop(conn);

    let report = discover_cc_switch_configs(Some(tmp.path())).unwrap();
    assert_eq!(report.source, "cc-switch");
    assert_eq!(
        report.found_path.as_deref(),
        Some(db_path.to_string_lossy().as_ref())
    );
    assert_eq!(report.configs.len(), 4);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].name, "OAuth Only");

    // Active providers (from settings.json / is_current) are sorted first.
    let relay = report
        .configs
        .iter()
        .find(|c| c.name == "Claude Relay")
        .unwrap();
    assert_eq!(relay.config.provider, AiProvider::AnthropicCompatible);
    assert_eq!(relay.config.auth_method, AiAuthMethod::Bearer);
    assert_eq!(relay.config.api_style, AiApiStyle::AnthropicMessages);
    assert_eq!(relay.config.endpoint, "https://relay.example.com/anthropic");
    assert_eq!(relay.config.model, "claude-sonnet-4-5");
    assert_eq!(
        report.available_models.get(&relay.id).unwrap(),
        &vec![
            "claude-sonnet-4-5".to_string(),
            "claude-opus-4-1".to_string()
        ]
    );

    let official = report
        .configs
        .iter()
        .find(|c| c.name == "Claude Official")
        .unwrap();
    assert_eq!(official.config.provider, AiProvider::Claude);
    assert_eq!(official.config.auth_method, AiAuthMethod::ApiKey);

    let codex = report
        .configs
        .iter()
        .find(|c| c.name == "Codex Relay")
        .unwrap();
    assert_eq!(codex.config.provider, AiProvider::OpenaiCompatible);
    assert_eq!(codex.config.api_style, AiApiStyle::Responses);
    assert_eq!(codex.config.endpoint, "https://codex-relay.example.com/v1");
    assert_eq!(codex.config.model, "gpt-5-codex");

    let gemini = report
        .configs
        .iter()
        .find(|c| c.name == "Gemini Relay")
        .unwrap();
    assert_eq!(gemini.config.provider, AiProvider::Gemini);
    assert_eq!(gemini.config.endpoint, "https://gem.example.com");
    assert_eq!(gemini.config.model, "gemini-2.5-flash");
}

#[test]
fn auto_organize_ai_config_id_routing_and_serde_default() {
    // Missing `ai_config_id` in legacy JSON deserializes cleanly to None.
    let legacy: AutoOrganizeConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(legacy.ai_config_id, None);

    let mut default_profile = AiConfigItem::from_provider("Default OpenAI", AiProvider::Openai);
    default_profile.is_default = true;
    default_profile.config.api_key = "sk-default-ready".into();

    let mut dedicated_profile = AiConfigItem::from_provider("Fast DeepSeek", AiProvider::Deepseek);
    dedicated_profile.config.api_key = "sk-deepseek-ready".into();

    let incomplete_profile = AiConfigItem::from_provider("Incomplete Claude", AiProvider::Claude);

    let mut cfg = AppConfig::default();
    cfg.default_ai_config_id = Some(default_profile.id.clone());
    cfg.ai_configs = vec![
        default_profile.clone(),
        dedicated_profile.clone(),
        incomplete_profile.clone(),
    ];

    // 1. None -> app default.
    assert_eq!(
        resolve_auto_organize_ai_config(&cfg).map(|c| c.id.as_str()),
        Some(default_profile.id.as_str())
    );

    // 2. Explicit ready ai_config_id -> honored over app default.
    cfg.auto_organize.ai_config_id = Some(dedicated_profile.id.clone());
    assert_eq!(
        resolve_auto_organize_ai_config(&cfg).map(|c| c.id.as_str()),
        Some(dedicated_profile.id.as_str())
    );

    // 3. Explicit incomplete ai_config_id -> falls back to ready app default.
    cfg.auto_organize.ai_config_id = Some(incomplete_profile.id.clone());
    assert_eq!(
        resolve_auto_organize_ai_config(&cfg).map(|c| c.id.as_str()),
        Some(default_profile.id.as_str())
    );

    // 4. BuiltinApi tick with only incomplete profile skips cleanly without panicking.
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    home.ensure_dirs().unwrap();
    let db = MemoryDb::open(&home.db_path()).unwrap();

    let mut only_incomplete = AppConfig::default();
    only_incomplete.organize_engine = OrganizeEngine::BuiltinApi;
    only_incomplete.auto_organize.mode = AutoOrganizeMode::Auto;
    only_incomplete.auto_organize.min_new_events = 0;
    only_incomplete.auto_organize.min_new_sessions = 0;
    only_incomplete.auto_organize.min_new_native_memories = 0;
    only_incomplete.auto_organize.idle_minutes = 0;
    only_incomplete.auto_organize.cooldown_hours = 0;
    only_incomplete.auto_organize.ai_config_id = Some(incomplete_profile.id.clone());
    only_incomplete.ai_configs = vec![incomplete_profile];

    let report = run_auto_organize_tick(
        &db,
        &home,
        &only_incomplete,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert!(report.executed_run.is_none());
    assert!(report.skipped_reason.is_some());
}

#[test]
fn native_handoff_l0_brief_and_claude_jsonl_hardening() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    home.ensure_dirs().unwrap();
    let db = MemoryDb::open(&home.db_path()).unwrap();

    // Seed a session + two events directly into MemoryDb.
    db.conn()
        .execute(
            "INSERT INTO sessions (session_id, source, project, project_path, title, first_ts, last_ts, last_ts_epoch, turn_count, event_count)
             VALUES ('s-codex-1', 'codex', 'demo-app', '/tmp/demo-app', 'Fix auth race', '2026-04-01T10:00:00Z', '2026-04-01T10:05:00Z', 1775037900, 1, 2)",
            [],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, search_text, search_title, ts, ts_epoch)
             VALUES ('e1', 'codex', 's-codex-1', 'demo-app', '/tmp/demo-app', 'Fix auth race', 'user', 'Please fix the token refresh race.', 'Please fix the token refresh race.', 'Fix auth race', '2026-04-01T10:00:00Z', 1775037600)",
            [],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, search_text, search_title, ts, ts_epoch)
             VALUES ('e2', 'codex', 's-codex-1', 'demo-app', '/tmp/demo-app', 'Fix auth race', 'assistant', 'Added a mutex around refresh().', 'Added a mutex around refresh().', 'Fix auth race', '2026-04-01T10:05:00Z', 1775037900)",
            [],
        )
        .unwrap();

    // Write an active L0 brief and also inject a raw secret into DB directly so we verify
    // `migrate_session_native_with_options` redacts L0 content on read even if unredacted in DB.
    let l0 = write_l0(
        &db,
        "demo-app",
        "Architecture: Rust backend + GPUI desktop.",
        Some("claude"),
    )
    .unwrap();
    db.conn()
        .execute(
            "UPDATE memories SET body = ?1 WHERE id = ?2",
            rusqlite::params![
                "Architecture: Rust backend + GPUI desktop.\nDo not leak sk-proj-1234567890abcdef123456.",
                l0.id
            ],
        )
        .unwrap();

    let targets = TargetRoots::under_root(tmp.path().join("targets"));

    // 1. Default migrate_session_native keeps exact event count (2) without L0 turn.
    let plain = migrate_session_native(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "s-codex-1".into(),
            target_agent: "claude".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
    )
    .unwrap();
    assert_eq!(plain.support, MigrationSupport::Native);
    assert_eq!(plain.events_written, 2);

    // 2. With include_l0_brief == true: prepends redacted L0 user turn (3 events total).
    let with_l0 = migrate_session_native_with_options(
        &db,
        &home,
        &targets,
        &MigrationRequest {
            session_id: "s-codex-1".into(),
            target_agent: "claude".into(),
            selected_event_ids: None,
            force_new: true,
            allow_experimental: false,
        },
        true,
    )
    .unwrap();
    assert_eq!(with_l0.events_written, 3);
    assert!(with_l0.secrets_redacted >= 1);

    let jsonl = fs::read_to_string(&with_l0.target_path).unwrap();
    let rows: Vec<Value> = jsonl
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    // ai-title + 3 message rows + last-prompt = 5 rows.
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["type"], "ai-title");

    // First message row is the redacted L0 opening context.
    assert_eq!(rows[1]["type"], "user");
    assert_eq!(rows[1]["userType"], "external");
    assert_eq!(rows[1]["version"], "2.1.0");
    let opening_text = rows[1]["message"]["content"].as_str().unwrap();
    assert!(opening_text.contains("Fix auth race"));
    assert!(opening_text.contains("Architecture: Rust backend + GPUI desktop."));
    assert!(!opening_text.contains("sk-proj-1234567890abcdef123456"));

    // Final row is last-prompt pointing at the last message's uuid.
    let last_msg_uuid = rows[3]["uuid"].as_str().unwrap();
    assert_eq!(rows[4]["type"], "last-prompt");
    assert_eq!(rows[4]["sessionId"], with_l0.target_session_id);
    assert_eq!(rows[4]["leafUuid"], last_msg_uuid);
}

#[test]
fn terminal_launch_command_escaping_and_control_char_validation() {
    let cmd = format_terminal_launch_command(
        "claude --resume abc-123",
        "/Users/alice/O'Brien's Project/app",
    );
    if cfg!(windows) {
        assert_eq!(
            cmd,
            "cd /d \"/Users/alice/O'Brien's Project/app\" && claude --resume abc-123"
        );
    } else {
        assert_eq!(
            cmd,
            "cd '/Users/alice/O'\\''Brien'\\''s Project/app' && claude --resume abc-123"
        );
    }

    assert_eq!(
        format_terminal_launch_command("codex resume xyz", "   "),
        "codex resume xyz"
    );

    // Control characters / newlines must be rejected before spawning any process.
    assert!(launch_resume_in_terminal("claude --resume abc\nrm -rf /", "/tmp").is_err());
    assert!(launch_resume_in_terminal("claude --resume abc\r", "/tmp").is_err());
    assert!(launch_resume_in_terminal("   ", "/tmp").is_err());
    assert!(launch_resume_in_terminal("claude --resume abc", "/tmp/bad\npath").is_err());
}

#[test]
fn handoff_active_next_toggle_and_delete() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    home.ensure_dirs().unwrap();
    let db = MemoryDb::open(&home.db_path()).unwrap();

    db.conn()
        .execute_batch(
            "INSERT INTO handoffs (id, project, title, mode, target_agent, source_session_ids_json, selected_memory_ids_json, content_md, resume_command, backup_path, is_active_next, created_at)
             VALUES
             ('h1', 'proj-a', 'Draft 1', 'selective_handoff', 'codex', '[]', '[]', 'body 1', '', NULL, 1, '2026-12-25T10:00:00Z'),
             ('h2', 'proj-a', 'Draft 2', 'selective_handoff', 'claude', '[]', '[]', 'body 2', '', NULL, 0, '2026-12-25T11:00:00Z'),
             ('h3', 'proj-b', 'Draft B', 'selective_handoff', 'dsh', '[]', '[]', 'body b', '', NULL, 1, '2026-12-25T12:00:00Z');",
        )
        .unwrap();

    // Turning on h2 clears h1 in proj-a, leaves proj-b untouched.
    assert!(set_handoff_active_next(&db, "h2", true).unwrap());
    let rows_a = list_handoffs(&db, Some("proj-a")).unwrap();
    assert_eq!(rows_a.iter().find(|r| r.id == "h1").unwrap().is_active_next, false);
    assert_eq!(rows_a.iter().find(|r| r.id == "h2").unwrap().is_active_next, true);
    let rows_b = list_handoffs(&db, Some("proj-b")).unwrap();
    assert_eq!(rows_b.iter().find(|r| r.id == "h3").unwrap().is_active_next, true);

    // Turning off h2 clears it.
    assert!(set_handoff_active_next(&db, "h2", false).unwrap());
    let rows_a = list_handoffs(&db, Some("proj-a")).unwrap();
    assert!(rows_a.iter().all(|r| !r.is_active_next));

    // Unknown id returns false.
    assert_eq!(set_handoff_active_next(&db, "missing", true).unwrap(), false);

    // Delete returns true once, then false.
    assert!(delete_handoff(&db, "h1").unwrap());
    assert_eq!(delete_handoff(&db, "h1").unwrap(), false);
    assert_eq!(list_handoffs(&db, Some("proj-a")).unwrap().len(), 1);
}

#[test]
fn retry_auto_organize_project_clears_backoff_and_succeeds() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    home.ensure_dirs().unwrap();
    let db = MemoryDb::open(&home.db_path()).unwrap();

    // Seed an active session + event and a backed-off failed watermark far in the future.
    let (_, now_epoch) = memory_core::now_iso_and_epoch();
    db.conn()
        .execute(
            "INSERT INTO sessions (session_id, source, project, project_path, title, first_ts, last_ts, last_ts_epoch, turn_count, event_count)
             VALUES ('s-retry', 'claude', 'proj-r', '/tmp/proj-r', 'Retry test', '2026-12-25T10:00:00Z', '2026-12-25T10:05:00Z', ?1, 1, 1)",
            rusqlite::params![now_epoch - 60],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO events (event_uid, source, session_id, project, project_path, title, role, content, search_text, search_title, ts, ts_epoch)
             VALUES ('ev-retry-1', 'claude', 's-retry', 'proj-r', '/tmp/proj-r', 'Retry test', 'user', 'We decided to use Rust for updater verification.', 'We decided to use Rust for updater verification.', 'Retry test', '2026-12-25T10:00:00Z', ?1)",
            rusqlite::params![now_epoch - 60],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO organize_watermarks (project, last_event_id, last_event_epoch, last_native_mtime, last_run_at, last_run_epoch, last_status, consecutive_failures, next_retry_epoch)
             VALUES ('proj-r', 0, 0, 0, '2026-12-25T10:00:00Z', ?1, 'failed', 3, ?2)",
            rusqlite::params![now_epoch - 10, now_epoch + 86_400],
        )
        .unwrap();

    let mut ai = AiConfigItem::from_provider("Test API", AiProvider::Openai);
    ai.is_default = true;
    ai.config.api_key = "sk-test-ready".into();
    let cfg = AppConfig::default();

    let report = retry_auto_organize_project_with_builtin_invoker(
        &db,
        &home,
        &cfg,
        "proj-r",
        &ai,
        now_epoch,
        Arc::new(AtomicBool::new(false)),
        |_cfg, _sys, _usr, _cancel| {
            Ok(BuiltinLlmResponse {
                text: r#"{"brief":"Rust desktop app with verified updater.","cards":[],"obsolete_ids":[]}"#.into(),
                model_used: "gpt-4o-mini".into(),
                input_tokens: Some(120),
                output_tokens: Some(40),
                latency_ms: 12,
                finish_reason: None,
            })
        },
        |_| {},
    )
    .unwrap();

    let run = report.executed_run.expect("retry should bypass backoff and execute");
    assert_eq!(run.status, "ok");
    let wm = memory_core::get_organize_watermark(&db, "proj-r")
        .unwrap()
        .unwrap();
    assert_eq!(wm.consecutive_failures, 0);
    assert_eq!(wm.next_retry_epoch, 0);
}
