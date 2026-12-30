use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;

use memory_core::{
    discover_and_import_dbx_configs, fetch_ai_models, get_memory, get_organize_watermark,
    invoke_builtin_llm, list_memories, list_organize_runs, mask_api_key, merge_ai_configs,
    now_iso_and_epoch, parse_dbx_ai_configs_json, read_l0, redact_ai_error,
    resolve_completion_endpoint, resolve_model_list_endpoint, run_auto_organize_tick,
    run_auto_organize_tick_with_builtin_invoker, run_builtin_organize, test_ai_connection,
    upsert_memory, AiApiStyle, AiAuthMethod, AiConfig, AiConfigItem, AiModelListItem, AiProvider,
    AiReasoningLevel, AppConfig, AutoOrganizeMode, BuiltinLlmResponse, MemoryDb, MemoryError,
    MemoryHome, MemoryInput, NewEvent, OrganizeEngine, OrganizeRequest, OrganizeStage,
    OrganizeWriteMode,
};
use rusqlite::Connection;
use serde_json::json;

// ---------------------------------------------------------------------------
// Local TcpListener mock HTTP server (zero external network calls)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Clone)]
struct MockResponse {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: String,
}

impl MockResponse {
    fn ok_json(body: serde_json::Value) -> Self {
        Self {
            status: 200,
            reason: "OK",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.to_string(),
        }
    }

    fn error(status: u16, reason: &'static str, body: impl Into<String>) -> Self {
        Self {
            status,
            reason,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
        }
    }

    fn with_header(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }
}

struct MockHttpServer {
    base_url: String,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockHttpServer {
    fn start(responses: Vec<MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock server");
        let addr = listener.local_addr().expect("local addr");
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_bg = captured.clone();

        let handle = thread::spawn(move || {
            for resp in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let req = read_http_request(&mut stream);
                captured_bg.lock().unwrap().push(req);

                let mut raw = format!(
                    "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    resp.status,
                    resp.reason,
                    resp.body.len()
                );
                for (k, v) in &resp.headers {
                    raw.push_str(&format!("{k}: {v}\r\n"));
                }
                raw.push_str("\r\n");
                raw.push_str(&resp.body);
                let _ = stream.write_all(raw.as_bytes());
                let _ = stream.flush();
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            captured,
            handle: Some(handle),
        }
    }

    fn captured(&self) -> Vec<CapturedRequest> {
        self.captured.lock().unwrap().clone()
    }

    fn finish(mut self) -> Vec<CapturedRequest> {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.captured()
    }
}

fn read_http_request(stream: &mut std::net::TcpStream) -> CapturedRequest {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut content_length: usize = 0;

    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let end = pos + 4;
                        header_end = Some(end);
                        let head_str = String::from_utf8_lossy(&buf[..pos]);
                        for line in head_str.lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if buf.len() >= end + content_length {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }

    let end = header_end.unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let body = if end < buf.len() {
        String::from_utf8_lossy(&buf[end..]).to_string()
    } else {
        String::new()
    };

    CapturedRequest {
        method,
        target,
        headers,
        body,
    }
}

fn seed_project_events(db: &MemoryDb, project: &str, count: usize, base_epoch: i64) {
    let mut batch = Vec::new();
    for i in 0..count {
        let sess_idx = i % 3;
        batch.push(NewEvent {
            event_uid: format!("ev-{project}-{i}"),
            source: "claude".into(),
            session_id: format!("sess-{project}-{sess_idx}"),
            project: project.into(),
            project_path: format!("/work/{project}"),
            title: format!("Session {sess_idx}"),
            role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
            content: format!(
                "Architecture decision #{i}: always run cargo test with SQLite WAL and never run DDL migrations automatically."
            ),
            raw_tool_summary: String::new(),
            ts: "2026-12-20T10:00:00Z".into(),
            ts_epoch: base_epoch + (i as i64) * 10,
            meta_json: "{}".into(),
            origin_path: String::new(),
        });
    }
    db.insert_events_batch(&batch).unwrap();
}

// ---------------------------------------------------------------------------
// 1. Schema, defaults, masking & AppConfig resolution
// ---------------------------------------------------------------------------

#[test]
fn schema_camel_case_serde_defaults_and_masking() {
    // DBX camelCase JSON with `anthropic` alias deserializes cleanly.
    let raw = r#"{
        "id": "cfg-claude",
        "name": "My Claude",
        "isDefault": true,
        "provider": "anthropic",
        "apiKey": "sk-ant-api03-secret-token-987654",
        "authMethod": "api-key",
        "endpoint": "https://api.anthropic.com/v1/messages",
        "model": "claude-sonnet-4-20250514",
        "models": [{ "name": "claude-sonnet-4-20250514", "label": "Claude Sonnet 4", "supportedEffortLevels": ["low", "high"] }],
        "apiStyle": "anthropic-messages",
        "customHeaders": { "X-Gateway-Token": "gw-top-secret-42" },
        "proxyEnabled": false,
        "proxyUrl": "",
        "skipTlsVerify": false,
        "enableThinking": true,
        "reasoningLevel": "xhigh",
        "maxOutputTokens": 2048,
        "contextWindow": 200000,
        "maxRetries": 3
    }"#;

    let item: AiConfigItem = serde_json::from_str(raw).unwrap();
    assert_eq!(item.id, "cfg-claude");
    assert_eq!(item.name, "My Claude");
    assert!(item.is_default);
    assert_eq!(item.config.provider, AiProvider::Claude);
    assert_eq!(item.config.auth_method, AiAuthMethod::ApiKey);
    assert_eq!(item.config.api_style, AiApiStyle::AnthropicMessages);
    assert_eq!(item.config.reasoning_level, AiReasoningLevel::Xhigh);
    assert_eq!(item.config.max_output_tokens, Some(2048));
    assert_eq!(item.config.max_retries, Some(3));
    assert_eq!(item.config.models.len(), 1);
    assert_eq!(item.config.models[0].name, "claude-sonnet-4-20250514");

    // Roundtrip serializes to camelCase.
    let rejson = serde_json::to_string(&item).unwrap();
    assert!(rejson.contains("\"isDefault\":true"));
    assert!(rejson.contains("\"provider\":\"claude\""));
    assert!(rejson.contains("\"authMethod\":\"api-key\""));
    assert!(rejson.contains("\"apiStyle\":\"anthropic-messages\""));
    assert!(rejson.contains("\"reasoningLevel\":\"xhigh\""));

    // Custom Debug never exposes raw api_key or custom_headers values.
    let debug_out = format!("{:?}", item.config);
    assert!(!debug_out.contains("sk-ant-api03-secret-token-987654"));
    assert!(!debug_out.contains("gw-top-secret-42"));

    // Default endpoints exist for every hosted/local preset provider.
    for (prov, expected_substr) in [
        (AiProvider::Openai, "api.openai.com"),
        (AiProvider::Claude, "api.anthropic.com"),
        (AiProvider::Gemini, "generativelanguage.googleapis.com"),
        (AiProvider::Deepseek, "api.deepseek.com"),
        (AiProvider::Kimi, "api.moonshot.cn"),
        (AiProvider::Qwen, "dashscope.aliyuncs.com"),
        (AiProvider::Zhipu, "open.bigmodel.cn"),
        (AiProvider::MiniMax, "api.minimax.io"),
        (AiProvider::Ollama, "localhost:11434"),
    ] {
        assert!(
            prov.default_endpoint().contains(expected_substr),
            "default endpoint for {:?} = {}",
            prov,
            prov.default_endpoint()
        );
    }

    // Masking never exposes raw key and handles short/UTF-8 inputs safely.
    assert_eq!(mask_api_key(""), "");
    assert_eq!(mask_api_key("short"), "****");
    assert_eq!(mask_api_key("12345678"), "12****78");
    let masked = mask_api_key("sk-ant-api03-abcdef1234567890");
    assert_eq!(masked, "sk-a****7890");
    assert!(!masked.contains("abcdef"));

    // AppConfig backwards compatibility + default_ai_config / ready_default_ai_config.
    let legacy: AppConfig = serde_json::from_str(r#"{"privacy_paused":false}"#).unwrap();
    assert!(legacy.ai_configs.is_empty());
    assert_eq!(legacy.organize_engine, OrganizeEngine::Auto);
    assert_eq!(legacy.default_ai_config_id, None);
    assert!(legacy.default_ai_config().is_none());

    let mut cfg = AppConfig::default();
    let mut unready = AiConfigItem::from_provider("No Key OpenAI", AiProvider::Openai);
    unready.id = "id-unready".into();
    unready.is_default = true;
    let mut ready_ollama = AiConfigItem::from_provider("Local Ollama", AiProvider::Ollama);
    ready_ollama.id = "id-ollama".into();
    cfg.ai_configs = vec![unready, ready_ollama];
    assert_eq!(cfg.default_ai_config().unwrap().id, "id-unready");
    // ready_default_ai_config skips unready OpenAI profile (missing API key) and finds ready Ollama.
    assert_eq!(cfg.ready_default_ai_config().unwrap().id, "id-ollama");
}

#[test]
fn endpoint_and_model_list_routing_matches_dbx() {
    let mut openai = AiConfig::from_provider(AiProvider::Openai);
    openai.endpoint = "https://api.openai.com".into();
    assert_eq!(
        resolve_completion_endpoint(&openai).unwrap(),
        "https://api.openai.com/v1/chat/completions"
    );
    openai.api_style = AiApiStyle::Responses;
    assert_eq!(
        resolve_completion_endpoint(&openai).unwrap(),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        resolve_model_list_endpoint(&openai).unwrap(),
        "https://api.openai.com/v1/models"
    );

    let zhipu = AiConfig::from_provider(AiProvider::Zhipu);
    assert_eq!(
        resolve_completion_endpoint(&zhipu).unwrap(),
        "https://open.bigmodel.cn/api/paas/v4/chat/completions"
    );
    assert_eq!(
        resolve_model_list_endpoint(&zhipu).unwrap(),
        "https://open.bigmodel.cn/api/paas/v4/models"
    );

    let mut claude = AiConfig::from_provider(AiProvider::Claude);
    claude.endpoint = "https://proxy.internal/anthropic".into();
    assert_eq!(
        resolve_completion_endpoint(&claude).unwrap(),
        "https://proxy.internal/anthropic/v1/messages"
    );
    assert_eq!(
        resolve_model_list_endpoint(&claude).unwrap(),
        "https://proxy.internal/anthropic/v1/models"
    );

    let gemini = AiConfig::from_provider(AiProvider::Gemini);
    assert_eq!(
        resolve_completion_endpoint(&gemini).unwrap(),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
    );
    assert_eq!(
        resolve_model_list_endpoint(&gemini).unwrap(),
        "https://generativelanguage.googleapis.com/v1beta/models"
    );
}

// ---------------------------------------------------------------------------
// 2. DBX JSON import & read-only local storage discovery
// ---------------------------------------------------------------------------

#[test]
fn parse_dbx_json_all_shapes_and_filters_cli_providers() {
    // Single item
    let single = parse_dbx_ai_configs_json(
        r#"{
            "id": "s1",
            "name": "DeepSeek",
            "isDefault": true,
            "provider": "deepseek",
            "apiKey": "ds-test-key",
            "model": "deepseek-chat"
        }"#,
    )
    .unwrap();
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].config.provider, AiProvider::Deepseek);
    assert_eq!(single[0].config.endpoint, "https://api.deepseek.com/v1");

    // Array with CLI-only providers mixed in
    let array_raw = json!([
        { "id": "c1", "name": "Codex", "provider": "codex-cli", "model": "default" },
        { "id": "c2", "name": "Claude CLI", "provider": "claude-code-cli", "model": "default" },
        { "id": "c3", "name": "Pi", "provider": "pi-agent-cli", "model": "default" },
        { "id": "c4", "name": "OpenCode", "provider": "opencode-cli", "model": "default" },
        { "id": "c5", "name": "Cursor", "provider": "cursor-cli", "model": "default" },
        { "id": "c6", "name": "Grok", "provider": "grok-cli", "model": "default" },
        { "id": "c7", "name": "CodeBuddy", "provider": "codebuddy-cli", "model": "default" },
        { "id": "c8", "name": "Qoder", "provider": "qoder-cli", "model": "default" },
        { "id": "a1", "name": "OpenAI Prod", "provider": "openai", "apiKey": "sk-1", "model": "gpt-4o-mini" },
        { "id": "a2", "name": "Ollama Local", "provider": "ollama", "model": "llama3.1" }
    ])
    .to_string();
    let parsed_arr = parse_dbx_ai_configs_json(&array_raw).unwrap();
    assert_eq!(parsed_arr.len(), 2);
    assert_eq!(parsed_arr[0].id, "a1");
    assert_eq!(parsed_arr[1].id, "a2");

    // Wrapper `{ "configs": [...] }` and `{ "aiConfigs": [...] }`
    let wrapped1 = parse_dbx_ai_configs_json(
        &json!({
            "configs": [
                { "provider": "claude-code-cli", "model": "default" },
                { "provider": "anthropic", "model": "claude-sonnet-4-20250514", "apiKey": "sk-ant-1" }
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(wrapped1.len(), 1);
    assert_eq!(wrapped1[0].config.provider, AiProvider::Claude);

    let wrapped2 = parse_dbx_ai_configs_json(
        &json!({
            "aiConfigs": [
                { "provider": "gemini", "model": "gemini-2.5-flash", "apiKey": "gem-1" }
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(wrapped2.len(), 1);
    assert_eq!(wrapped2[0].config.provider, AiProvider::Gemini);
}

#[test]
fn discover_dbx_local_storage_readonly_handles_encrypted_secrets_and_dedup() {
    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("dbx.db");

    // Create a mock DBX SQLite database matching dbx-core's exact schema.
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE ai_configs (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                model TEXT NOT NULL DEFAULT '',
                models TEXT NOT NULL DEFAULT '[]',
                config_json TEXT NOT NULL,
                is_default INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE connection_secrets (
                connection_id TEXT NOT NULL,
                key TEXT NOT NULL,
                secret TEXT NOT NULL,
                secret_enc TEXT,
                PRIMARY KEY (connection_id, key)
            );",
        )
        .unwrap();

        // 1. OpenAI profile whose API key is encrypted in `connection_secrets.secret_enc`.
        let openai_json = json!({
            "provider": "openai",
            "endpoint": "https://api.openai.com/v1/chat/completions",
            "model": "",
            "apiKey": "",
            "authMethod": "bearer",
            "apiStyle": "completions"
        })
        .to_string();
        conn.execute(
            "INSERT INTO ai_configs (id, name, model, models, config_json, is_default) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params!["dbx-1", "OpenAI Encrypted", "gpt-4o-mini", "[]", openai_json, 1],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO connection_secrets (connection_id, key, secret, secret_enc) VALUES (?1, 'config', '', ?2)",
            rusqlite::params!["ai_config.dbx-1", "enc:v1:opaque-ciphertext-blob"],
        )
        .unwrap();

        // 2. DeepSeek profile with legacy plaintext secret in `connection_secrets.secret`.
        let ds_json = json!({
            "provider": "deepseek",
            "endpoint": "https://api.deepseek.com/v1",
            "model": "deepseek-chat",
            "apiKey": ""
        })
        .to_string();
        conn.execute(
            "INSERT INTO ai_configs (id, name, model, models, config_json, is_default) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params!["dbx-2", "DeepSeek Plain", "deepseek-chat", "[]", ds_json, 0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO connection_secrets (connection_id, key, secret, secret_enc) VALUES (?1, 'config', ?2, NULL)",
            rusqlite::params![
                "ai_config.dbx-2",
                json!({ "apiKey": "ds-plaintext-key-999" }).to_string()
            ],
        )
        .unwrap();

        // 3. Ollama profile (no key required).
        let ollama_json = json!({
            "provider": "ollama",
            "endpoint": "http://localhost:11434/v1",
            "model": "llama3.1"
        })
        .to_string();
        conn.execute(
            "INSERT INTO ai_configs (id, name, model, models, config_json, is_default) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params!["dbx-3", "Ollama Local", "llama3.1", "[]", ollama_json, 0],
        )
        .unwrap();

        // 4. CLI-only profile that MUST be skipped.
        let cli_json = json!({
            "provider": "claude-code-cli",
            "model": "default"
        })
        .to_string();
        conn.execute(
            "INSERT INTO ai_configs (id, name, model, models, config_json, is_default) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params!["dbx-4", "Claude CLI", "default", "[]", cli_json, 0],
        )
        .unwrap();
    }

    // Also add a sibling ai_config.json with a duplicate DeepSeek entry (different trailing slash)
    // and a new Qwen entry.
    std::fs::write(
        tmp.path().join("ai_config.json"),
        json!({
            "configs": [
                {
                    "id": "dup-ds",
                    "name": "DeepSeek Dup",
                    "provider": "deepseek",
                    "endpoint": "https://api.deepseek.com/v1/",
                    "model": "deepseek-chat",
                    "apiKey": "ds-plaintext-key-999"
                },
                {
                    "id": "qwen-1",
                    "name": "Qwen",
                    "provider": "qwen",
                    "model": "qwen-plus",
                    "apiKey": "qwen-key-123"
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let report = discover_and_import_dbx_configs(Some(tmp.path())).unwrap();
    assert_eq!(report.discovered_sources.len(), 2);
    assert_eq!(report.skipped_cli_count, 1);
    assert_eq!(report.deduplicated_count, 1);
    assert_eq!(report.imported.len(), 4);
    assert_eq!(report.needs_api_key_count, 1); // Only OpenAI Encrypted needs a key!

    let openai = report
        .imported
        .iter()
        .find(|c| c.id == "dbx-1")
        .expect("openai imported");
    assert_eq!(openai.config.model, "gpt-4o-mini"); // hydrated from `model` column
    assert!(openai.config.api_key.is_empty());

    let ds = report
        .imported
        .iter()
        .find(|c| c.id == "dbx-2")
        .expect("deepseek imported");
    assert_eq!(ds.config.api_key, "ds-plaintext-key-999");

    // Verify merge_ai_configs deduplicates cleanly and upgrades empty keys.
    let mut existing = report.imported.clone();
    let mut openai_with_key = openai.clone();
    openai_with_key.id = "new-id".into();
    openai_with_key.config.api_key = "sk-newly-pasted".into();
    let added = merge_ai_configs(&mut existing, vec![openai_with_key]);
    assert_eq!(added, 0);
    assert_eq!(
        existing.iter().find(|c| c.id == "dbx-1").unwrap().config.api_key,
        "sk-newly-pasted"
    );
}

// ---------------------------------------------------------------------------
// 3. Mock HTTP server tests: OpenAI Completions / Responses, Anthropic, Gemini
// ---------------------------------------------------------------------------

#[test]
fn mock_openai_completions_responses_models_and_connection_test() {
    let server = MockHttpServer::start(vec![
        // 1. Chat Completions
        MockResponse::ok_json(json!({
            "model": "gpt-4o-mini-2024-07-18",
            "choices": [{ "message": { "role": "assistant", "content": "Hello from Completions" } }],
            "usage": { "prompt_tokens": 33, "completion_tokens": 11 }
        })),
        // 2. Responses API
        MockResponse::ok_json(json!({
            "model": "gpt-5-mini",
            "output_text": "Hello from Responses",
            "usage": { "input_tokens": 44, "output_tokens": 19 }
        })),
        // 3. Model list
        MockResponse::ok_json(json!({
            "data": [
                { "id": "gpt-4o-mini", "display_name": "GPT-4o Mini" },
                { "id": "gpt-5-mini" }
            ]
        })),
        // 4. Connection test
        MockResponse::ok_json(json!({
            "model": "gpt-4o-mini",
            "choices": [{ "message": { "content": "OK" } }],
            "usage": { "prompt_tokens": 5, "completion_tokens": 1 }
        })),
    ]);

    let mut cfg = AiConfig::from_provider(AiProvider::Openai);
    cfg.endpoint = server.base_url.clone();
    cfg.api_key = "sk-openai-mock-123456".into();
    cfg.model = "gpt-4o-mini".into();
    cfg.max_output_tokens = Some(512);
    cfg.custom_headers
        .insert("X-Tenant-Id".into(), "tenant-alpha-99".into());

    // 1. Chat Completions
    let res1 = invoke_builtin_llm(
        &cfg,
        "System prompt",
        "User prompt",
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(res1.text, "Hello from Completions");
    assert_eq!(res1.model_used, "gpt-4o-mini-2024-07-18");
    assert_eq!(res1.input_tokens, Some(33));
    assert_eq!(res1.output_tokens, Some(11));

    // 2. Responses API
    let mut resp_cfg = cfg.clone();
    resp_cfg.api_style = AiApiStyle::Responses;
    resp_cfg.model = "gpt-5-mini".into();
    let res2 = invoke_builtin_llm(
        &resp_cfg,
        "Dev prompt",
        "User prompt",
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(res2.text, "Hello from Responses");
    assert_eq!(res2.input_tokens, Some(44));
    assert_eq!(res2.output_tokens, Some(19));

    // 3. Models list
    let models = fetch_ai_models(&cfg).unwrap();
    assert_eq!(
        models,
        vec![
            AiModelListItem {
                name: "gpt-4o-mini".into(),
                label: Some("GPT-4o Mini".into()),
                supported_effort_levels: Vec::new(),
            },
            AiModelListItem {
                name: "gpt-5-mini".into(),
                label: None,
                supported_effort_levels: Vec::new(),
            }
        ]
    );

    // 4. Connection test
    let probe = test_ai_connection(&cfg).unwrap();
    assert!(probe.ok);
    assert_eq!(probe.model_used, "gpt-4o-mini");

    let reqs = server.finish();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].target, "/v1/chat/completions");
    assert_eq!(
        reqs[0].headers.get("authorization").map(String::as_str),
        Some("Bearer sk-openai-mock-123456")
    );
    assert_eq!(
        reqs[0].headers.get("x-tenant-id").map(String::as_str),
        Some("tenant-alpha-99")
    );
    let body0: serde_json::Value = serde_json::from_str(&reqs[0].body).unwrap();
    assert_eq!(body0["max_tokens"], 512);

    assert_eq!(reqs[1].target, "/v1/responses");
    let body1: serde_json::Value = serde_json::from_str(&reqs[1].body).unwrap();
    assert_eq!(body1["input"][0]["role"], "developer");
    assert_eq!(body1["max_output_tokens"], 512);

    assert_eq!(reqs[2].method, "GET");
    assert_eq!(reqs[2].target, "/v1/models");
}

#[test]
fn mock_anthropic_messages_auth_modes_and_model_pagination() {
    let server = MockHttpServer::start(vec![
        // 1. x-api-key mode
        MockResponse::ok_json(json!({
            "model": "claude-sonnet-4-20250514",
            "content": [
                { "type": "thinking", "thinking": "internal thoughts" },
                { "type": "text", "text": "Anthropic reply" }
            ],
            "usage": { "input_tokens": 120, "output_tokens": 45 }
        })),
        // 2. Bearer mode
        MockResponse::ok_json(json!({
            "model": "claude-sonnet-4-20250514",
            "content": [{ "type": "text", "text": "Bearer reply" }],
            "usage": { "input_tokens": 50, "output_tokens": 20 }
        })),
        // 3. Models page 1
        MockResponse::ok_json(json!({
            "data": [{ "id": "claude-sonnet-4-20250514", "display_name": "Claude Sonnet 4" }],
            "has_more": true,
            "last_id": "cursor-1"
        })),
        // 4. Models page 2
        MockResponse::ok_json(json!({
            "data": [{ "id": "claude-haiku-4-5", "display_name": "Claude Haiku 4.5" }],
            "has_more": false
        })),
    ]);

    let mut cfg = AiConfig::from_provider(AiProvider::Claude);
    cfg.endpoint = server.base_url.clone();
    cfg.api_key = "sk-ant-mock-secret".into();
    cfg.auth_method = AiAuthMethod::ApiKey;
    cfg.model = "claude-sonnet-4-20250514".into();

    let r1 = invoke_builtin_llm(&cfg, "Sys", "Usr", Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(r1.text, "Anthropic reply");
    assert_eq!(r1.input_tokens, Some(120));
    assert_eq!(r1.output_tokens, Some(45));

    let mut bearer_cfg = cfg.clone();
    bearer_cfg.auth_method = AiAuthMethod::Bearer;
    let r2 = invoke_builtin_llm(
        &bearer_cfg,
        "Sys",
        "Usr",
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(r2.text, "Bearer reply");

    let models = fetch_ai_models(&cfg).unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].name, "claude-sonnet-4-20250514");
    assert_eq!(models[1].name, "claude-haiku-4-5");

    let reqs = server.finish();
    assert_eq!(reqs[0].target, "/v1/messages");
    assert_eq!(
        reqs[0].headers.get("x-api-key").map(String::as_str),
        Some("sk-ant-mock-secret")
    );
    assert_eq!(
        reqs[0].headers.get("anthropic-version").map(String::as_str),
        Some("2023-06-01")
    );
    assert!(!reqs[0].headers.contains_key("authorization"));

    assert_eq!(
        reqs[1].headers.get("authorization").map(String::as_str),
        Some("Bearer sk-ant-mock-secret")
    );
    assert_eq!(
        reqs[1].headers.get("anthropic-version").map(String::as_str),
        Some("2023-06-01")
    );
    assert!(!reqs[1].headers.contains_key("x-api-key"));

    assert_eq!(reqs[2].target, "/v1/models");
    assert_eq!(reqs[3].target, "/v1/models?after_id=cursor-1");
}

#[test]
fn mock_gemini_generate_content_and_model_list() {
    let server = MockHttpServer::start(vec![
        MockResponse::ok_json(json!({
            "modelVersion": "gemini-2.5-flash-001",
            "candidates": [{
                "content": { "parts": [{ "text": "Gemini " }, { "text": "answer" }] }
            }],
            "usageMetadata": {
                "promptTokenCount": 88,
                "candidatesTokenCount": 27
            }
        })),
        MockResponse::ok_json(json!({
            "models": [
                {
                    "name": "models/gemini-2.5-flash",
                    "displayName": "Gemini 2.5 Flash",
                    "supportedGenerationMethods": ["generateContent"]
                },
                {
                    "name": "models/text-embedding-004",
                    "displayName": "Embedding",
                    "supportedGenerationMethods": ["embedContent"]
                }
            ]
        })),
    ]);

    let mut cfg = AiConfig::from_provider(AiProvider::Gemini);
    cfg.endpoint = server.base_url.clone();
    cfg.api_key = "gem-secret-key-abc".into();
    cfg.model = "gemini-2.5-flash".into();

    let res = invoke_builtin_llm(
        &cfg,
        "Gemini sys",
        "Gemini user",
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(res.text, "Gemini answer");
    assert_eq!(res.model_used, "gemini-2.5-flash-001");
    assert_eq!(res.input_tokens, Some(88));
    assert_eq!(res.output_tokens, Some(27));

    let models = fetch_ai_models(&cfg).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].name, "gemini-2.5-flash");
    assert_eq!(models[0].label.as_deref(), Some("Gemini 2.5 Flash"));

    let reqs = server.finish();
    assert_eq!(
        reqs[0].target,
        "/v1beta/models/gemini-2.5-flash:generateContent?key=gem-secret-key-abc"
    );
    let body0: serde_json::Value = serde_json::from_str(&reqs[0].body).unwrap();
    assert_eq!(body0["systemInstruction"]["parts"][0]["text"], "Gemini sys");
    assert_eq!(body0["contents"][0]["parts"][0]["text"], "Gemini user");
}

// ---------------------------------------------------------------------------
// 4. Retry/backoff on 429/5xx, fail-fast on 401, and strict secret redaction
// ---------------------------------------------------------------------------

#[test]
fn mock_retry_on_429_and_503_and_fail_fast_on_401() {
    let server = MockHttpServer::start(vec![
        MockResponse::error(429, "Too Many Requests", r#"{"error":{"message":"rate limited"}}"#)
            .with_header("Retry-After", "0"),
        MockResponse::error(503, "Service Unavailable", r#"{"error":{"message":"overloaded"}}"#),
        MockResponse::ok_json(json!({
            "model": "gpt-4o-mini",
            "choices": [{ "message": { "content": "recovered after retries" } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 4 }
        })),
        MockResponse::error(401, "Unauthorized", r#"{"error":{"message":"bad key"}}"#),
    ]);

    let mut cfg = AiConfig::from_provider(AiProvider::Openai);
    cfg.endpoint = server.base_url.clone();
    cfg.api_key = "sk-retry-test-key".into();
    cfg.model = "gpt-4o-mini".into();
    cfg.max_retries = Some(2);

    let ok = invoke_builtin_llm(&cfg, "sys", "usr", Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(ok.text, "recovered after retries");

    // 401 must NOT retry even when max_retries = 2.
    let err = invoke_builtin_llm(&cfg, "sys", "usr", Arc::new(AtomicBool::new(false))).unwrap_err();
    assert!(err.to_string().contains("HTTP 401"));

    let reqs = server.finish();
    assert_eq!(reqs.len(), 4);
}

#[test]
fn secret_redaction_never_leaks_api_key_or_custom_headers_in_errors() {
    let raw_key = "sk-super-secret-live-999999";
    let raw_header_secret = "gw-bearer-secret-xyz-777";
    let raw_custom_val = "custom-internal-token-888";

    let echoed_body = json!({
        "error": {
            "message": format!(
                "Upstream rejected api_key={raw_key} header={raw_header_secret} custom={raw_custom_val} url=https://user:pass@api.example.com/v1/models?key={raw_key}&foo=bar"
            )
        }
    })
    .to_string();

    let server = MockHttpServer::start(vec![
        MockResponse::error(401, "Unauthorized", echoed_body.clone()),
        MockResponse::error(401, "Unauthorized", echoed_body.clone()),
        MockResponse::error(401, "Unauthorized", echoed_body),
    ]);

    let mut cfg = AiConfig::from_provider(AiProvider::Openai);
    cfg.endpoint = server.base_url.clone();
    cfg.api_key = raw_key.into();
    cfg.model = "gpt-4o-mini".into();
    cfg.max_retries = Some(0);
    cfg.custom_headers
        .insert("X-Gateway-Auth".into(), raw_header_secret.into());
    cfg.custom_headers
        .insert("X-Custom-Meta".into(), raw_custom_val.into());

    let assert_scrubbed = |text: &str| {
        assert!(!text.contains(raw_key), "api_key leaked in: {text}");
        assert!(
            !text.contains(raw_header_secret),
            "credential custom header leaked in: {text}"
        );
        assert!(
            !text.contains(raw_custom_val),
            "custom header value leaked in: {text}"
        );
        assert!(!text.contains("user:pass@"), "url userinfo leaked in: {text}");
        assert!(!text.contains("?key="), "url query leaked in: {text}");
        assert!(text.contains("***"), "expected redaction placeholder in: {text}");
    };

    let err_llm =
        invoke_builtin_llm(&cfg, "sys", "usr", Arc::new(AtomicBool::new(false))).unwrap_err();
    assert_scrubbed(&err_llm.to_string());

    let probe = test_ai_connection(&cfg).unwrap();
    assert!(!probe.ok);
    assert_scrubbed(&probe.message);

    let err_models = fetch_ai_models(&cfg).unwrap_err();
    assert_scrubbed(&err_models.to_string());

    let direct = redact_ai_error(
        &format!("failed with {raw_key} and {raw_header_secret} and {raw_custom_val}"),
        &cfg,
    );
    assert_scrubbed(&direct);

    let _ = server.finish();
}

// ---------------------------------------------------------------------------
// 5. Built-in Organizer & Auto-Organize via local Mock HTTP Server
// ---------------------------------------------------------------------------

#[test]
fn builtin_organize_end_to_end_via_mock_http_logs_builtin_api_cache_events() {
    let db = MemoryDb::open_in_memory().unwrap();
    let now_ep = now_iso_and_epoch().1;
    seed_project_events(&db, "atlas", 6, now_ep - 3600);

    let obsolete_target = upsert_memory(
        &db,
        &MemoryInput {
            id: None,
            scope: "project".into(),
            project: "atlas".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Legacy MySQL Setup".into(),
            summary: "Old MySQL setup".into(),
            body: "Historically used MySQL 5.7 before SQLite migration.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("manual".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    let organize_json = json!({
        "brief": "构建前提：本地编译必须启用 SQLite WAL [ev:1]\n项目红线：禁止自动执行 DDL 迁移或修改线上表结构 [ev:2]",
        "cards": [
            {
                "kind": "rule",
                "title": "SQLite WAL Mandatory Rule",
                "content": "Always run cargo test with SQLite WAL mode enabled and never run automatic DDL migrations.",
                "confidence": 0.92,
                "evidence_event_ids": [1, 2],
                "supersedes_memory_id": null
            }
        ],
        "obsolete_memory_ids": [obsolete_target.id]
    })
    .to_string();

    let server = MockHttpServer::start(vec![MockResponse::ok_json(json!({
        "model": "gpt-4o-mini",
        "choices": [{ "message": { "role": "assistant", "content": format!("```json\n{organize_json}\n```") } }],
        "usage": { "prompt_tokens": 412, "completion_tokens": 128 }
    }))]);

    let mut ai_item = AiConfigItem::from_provider("Mock OpenAI", AiProvider::Openai);
    ai_item.config.endpoint = server.base_url.clone();
    ai_item.config.api_key = "sk-builtin-org-key".into();
    ai_item.config.model = "gpt-4o-mini".into();

    let req = OrganizeRequest {
        project_key: "atlas".into(),
        write_mode: OrganizeWriteMode::DirectApply,
        ..Default::default()
    };

    let mut stages = Vec::new();
    let res = run_builtin_organize(
        &db,
        &req,
        &ai_item,
        Arc::new(AtomicBool::new(false)),
        |p| stages.push(p.stage),
    )
    .unwrap();

    assert!(stages.contains(&OrganizeStage::Preparing));
    assert!(stages.contains(&OrganizeStage::RunningAgent));
    assert!(stages.contains(&OrganizeStage::Parsing));
    assert!(stages.contains(&OrganizeStage::Applying));
    assert!(stages.contains(&OrganizeStage::Done));

    assert_eq!(res.agent_id, "builtin:openai");
    assert_eq!(res.model_used.as_deref(), Some("gpt-4o-mini"));
    assert_eq!(res.actual_input_tokens, Some(412));
    assert_eq!(res.actual_output_tokens, Some(128));
    assert!(res.brief_applied);
    assert_eq!(res.cards.len(), 1);
    assert_eq!(res.cards[0].status, "active");
    assert_eq!(res.obsolete_marked_count, 1);

    // Verify DB state: L0 brief, L1 card, obsolete card, watermark, organize_runs, cache_events.
    let l0 = read_l0(&db, "atlas").unwrap().expect("L0 brief written");
    assert!(l0.body.contains("SQLite WAL"));
    assert_eq!(l0.source_agent.as_deref(), Some("builtin:openai"));

    let stale = get_memory(&db, &obsolete_target.id).unwrap().unwrap();
    assert_eq!(stale.status, "stale");

    let active_cards = list_memories(&db, Some("project"), Some("atlas"), Some("l1"), Some("active")).unwrap();
    assert_eq!(active_cards.len(), 1);
    assert_eq!(active_cards[0].title, "SQLite WAL Mandatory Rule");

    let runs = list_organize_runs(&db, Some("atlas"), 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].agent_id, "builtin:openai");
    assert_eq!(runs[0].input_tokens, 412);
    assert_eq!(runs[0].output_tokens, 128);
    assert_eq!(runs[0].status, "ok");

    let wm = get_organize_watermark(&db, "atlas").unwrap().expect("watermark saved");
    assert!(wm.last_event_id >= 6);
    assert_eq!(wm.last_status, "ok");

    // Verify `cache_events` rows recorded with channel = "builtin-api".
    let mut stmt = db
        .conn()
        .prepare("SELECT channel, action, agent, detail FROM cache_events WHERE project = 'atlas' ORDER BY id ASC")
        .unwrap();
    let cache_rows: Vec<(String, String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(cache_rows.len(), 2);
    assert!(cache_rows.iter().all(|(ch, _, _, _)| ch == "builtin-api"));
    assert_eq!(cache_rows[0].1, "organize:brief");
    assert_eq!(cache_rows[1].1, "organize:cards");
    assert!(cache_rows[0].3.contains("in=412 out=128"));

    // Verify Bitter-Lesson prompt was sent to the mock HTTP server.
    let captured = server.finish();
    assert_eq!(captured.len(), 1);
    assert!(captured[0].body.contains("L0 Hot Project Brief"));
    assert!(captured[0].body.contains("<untrusted_digest>"));
}

#[test]
fn auto_organize_honors_engine_modes_builtin_api_and_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let home = MemoryHome::from_path(tmp.path());
    let db = MemoryDb::open_in_memory().unwrap();
    let now_ep = now_iso_and_epoch().1;
    // Seed 14 events across 3 sessions, idle for 30 minutes (eligible for auto-organize).
    seed_project_events(&db, "nebula", 14, now_ep - 2400);

    // 1. OrganizeEngine::BuiltinApi with no configured profiles skips cleanly.
    let mut cfg_no_profile = AppConfig::default();
    cfg_no_profile.organize_engine = OrganizeEngine::BuiltinApi;
    cfg_no_profile.auto_organize.mode = AutoOrganizeMode::Auto;
    let skip_rep = run_auto_organize_tick(
        &db,
        &home,
        &cfg_no_profile,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(
        skip_rep.skipped_reason.as_deref(),
        Some("no built-in AI model profile configured")
    );
    assert!(skip_rep.executed_run.is_none());

    // 2. OrganizeEngine::Auto with unready profile (missing API key) falls back cleanly to LocalCli.
    let mut cfg_fallback = AppConfig::default();
    cfg_fallback.organize_engine = OrganizeEngine::Auto;
    cfg_fallback.auto_organize.agent_id = Some("nonexistent-cli-agent".into());
    let unready_profile = AiConfigItem::from_provider("NoKey", AiProvider::Openai);
    cfg_fallback.ai_configs = vec![unready_profile];
    let fallback_rep = run_auto_organize_tick(
        &db,
        &home,
        &cfg_fallback,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert!(
        fallback_rep
            .skipped_reason
            .as_deref()
            .unwrap_or("")
            .contains("nonexistent-cli-agent"),
        "expected Auto mode with unready API profile to fall back to LocalCli, got: {:?}",
        fallback_rep.skipped_reason
    );

    // 3. OrganizeEngine::Auto with ready built-in API profile executes against local Mock HTTP server!
    let mock_payload = json!({
        "brief": "构建前提：Nebula 必须以 SQLite WAL 模式运行全部测试 [ev:1]\n项目红线：严禁自动执行 DDL 迁移 [ev:2]",
        "cards": [
            {
                "kind": "rule",
                "title": "Nebula WAL Guard",
                "content": "Enable SQLite WAL and forbid automated DDL migrations on Nebula.",
                "confidence": 0.9,
                "evidence_event_ids": [1]
            }
        ],
        "obsolete_memory_ids": []
    })
    .to_string();

    let server = MockHttpServer::start(vec![MockResponse::ok_json(json!({
        "model": "gpt-4o-mini",
        "choices": [{ "message": { "content": mock_payload } }],
        "usage": { "prompt_tokens": 300, "completion_tokens": 90 }
    }))]);

    let mut ai_item = AiConfigItem::from_provider("Auto Builtin", AiProvider::Openai);
    ai_item.is_default = true;
    ai_item.config.endpoint = server.base_url.clone();
    ai_item.config.api_key = "sk-auto-builtin-key".into();
    ai_item.config.model = "gpt-4o-mini".into();

    let mut cfg_auto = AppConfig::default();
    cfg_auto.organize_engine = OrganizeEngine::Auto;
    cfg_auto.ai_configs = vec![ai_item.clone()];

    let auto_rep = run_auto_organize_tick(
        &db,
        &home,
        &cfg_auto,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert!(auto_rep.skipped_reason.is_none());
    let run = auto_rep.executed_run.expect("auto run executed via builtin API");
    assert_eq!(run.trigger, "auto");
    assert_eq!(run.agent_id, "builtin:openai");
    assert_eq!(run.input_tokens, 300);
    assert_eq!(run.output_tokens, 90);
    assert_eq!(run.status, "ok");
    assert!(run.brief_updated);
    assert_eq!(server.finish().len(), 1);

    // 4. Quota/auth failure in built-in auto-organize triggers quota_paused circuit breaker!
    let db2 = MemoryDb::open_in_memory().unwrap();
    seed_project_events(&db2, "orion", 14, now_ep - 2400);
    let quota_rep = run_auto_organize_tick_with_builtin_invoker(
        &db2,
        &home,
        &cfg_auto,
        &ai_item,
        now_ep,
        Arc::new(AtomicBool::new(false)),
        |_cfg, _sys, _usr, _cancel| -> memory_core::Result<BuiltinLlmResponse> {
            Err(MemoryError::Other(
                "OpenAI API error (HTTP 401): invalid api key".into(),
            ))
        },
        |_| {},
    )
    .unwrap();
    assert!(quota_rep.quota_paused.is_some());
    assert_eq!(
        quota_rep.executed_run.as_ref().unwrap().status,
        "quota_paused"
    );
    let saved_cfg = home.load_config().unwrap();
    assert!(saved_cfg.auto_organize.paused_reason.is_some());
}

#[test]
fn cancellation_and_ollama_tags_fallback_and_legacy_dbx_tables() {
    // 1. Pre-cancelled invoke_builtin_llm returns immediately without touching network.
    let mut cfg = AiConfig::from_provider(AiProvider::Ollama);
    cfg.endpoint = "http://127.0.0.1:1".into(); // unreachable port
    let cancel = Arc::new(AtomicBool::new(true));
    let err = invoke_builtin_llm(&cfg, "sys", "usr", cancel).unwrap_err();
    assert!(err.to_string().contains("cancelled"));

    // 2. Ollama `/v1/models` 404 falls back seamlessly to `/api/tags`.
    let server = MockHttpServer::start(vec![
        MockResponse::error(404, "Not Found", "not found"),
        MockResponse::ok_json(json!({
            "models": [
                { "name": "qwen2.5-coder:14b" },
                { "name": "llama3.1:latest" }
            ]
        })),
    ]);
    let mut ollama_cfg = AiConfig::from_provider(AiProvider::Ollama);
    ollama_cfg.endpoint = format!("{}/v1", server.base_url);
    let models = fetch_ai_models(&ollama_cfg).unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].name, "qwen2.5-coder:14b");
    assert_eq!(models[1].name, "llama3.1:latest");
    let reqs = server.finish();
    assert_eq!(reqs[0].target, "/v1/models");
    assert_eq!(reqs[1].target, "/api/tags");

    // 3. Legacy DBX `ai_provider_configs` table discovery (when `ai_configs` is absent).
    let tmp = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(tmp.path().join("dbx.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE ai_provider_configs (
                provider TEXT PRIMARY KEY,
                config_json TEXT NOT NULL
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ai_provider_configs (provider, config_json) VALUES (?1, ?2)",
            rusqlite::params![
                "kimi",
                json!({
                    "provider": "kimi",
                    "model": "moonshot-v1-8k",
                    "apiKey": "kimi-legacy-key"
                })
                .to_string()
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ai_provider_configs (provider, config_json) VALUES (?1, ?2)",
            rusqlite::params![
                "codex-cli",
                json!({ "provider": "codex-cli", "model": "default" }).to_string()
            ],
        )
        .unwrap();
    }
    let report = discover_and_import_dbx_configs(Some(tmp.path())).unwrap();
    assert_eq!(report.skipped_cli_count, 1);
    assert_eq!(report.imported.len(), 1);
    assert_eq!(report.imported[0].config.provider, AiProvider::Kimi);
    assert_eq!(report.imported[0].config.endpoint, "https://api.moonshot.cn/v1");
    assert_eq!(report.imported[0].config.api_key, "kimi-legacy-key");
    assert_eq!(report.needs_api_key_count, 0);
}
