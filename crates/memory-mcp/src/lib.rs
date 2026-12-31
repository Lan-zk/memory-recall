//! Stdio JSON-RPC 2.0 MCP server for `memory-recall`.
//!
//! Supports both standard MCP newline-delimited JSON-RPC framing and
//! `Content-Length` framing over stdio. Logs every `tools/call` invocation
//! (redacted arguments, latency, and ok/error status) into `mcp_traces`.

pub mod resources;
pub mod tools;

use std::io::{self, BufRead, BufReader, Write};
use std::sync::Mutex;
use std::time::Instant;

use memory_core::{
    normalize_caller_agent, redact_secrets_cow, resolve_project_key, truncate_chars, AppConfig,
    MemoryDb, MemoryHome, NewCacheEvent, TargetRoots,
};
use serde_json::{json, Value};

pub use resources::{
    list_resource_templates_json, list_resources_json, read_resource, read_resource_with_payload,
    ResourceReadError, URI_L0_HOT, URI_PROJECTS,
};
pub use tools::list_tools_json;

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_RESOURCE_NOT_FOUND: i64 = -32002;
const ERR_INTERNAL: i64 = -32603;

/// Access mode for the MCP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpScope {
    /// Full archive access across all indexed projects.
    Archive,
    /// Pinned to a single project name.
    Project(String),
}

impl McpScope {
    /// Resolve a project scope from either a directory path or a project name.
    pub fn from_project_arg(arg: &str) -> Self {
        McpScope::Project(resolve_project_key(arg))
    }

    pub fn project(&self) -> Option<&str> {
        match self {
            McpScope::Archive => None,
            McpScope::Project(p) => Some(p.as_str()),
        }
    }
}

/// Stateful MCP request processor wrapping `MemoryDb`, `MemoryHome`, scope, and migration targets.
pub struct McpServer {
    pub db: MemoryDb,
    pub home: MemoryHome,
    pub scope: McpScope,
    pub targets: TargetRoots,
    client_agent: Mutex<Option<String>>,
    config_cache: Mutex<Option<(u64, u64, AppConfig)>>,
}

impl McpServer {
    pub fn new(db: MemoryDb, home: MemoryHome, scope: McpScope) -> Self {
        Self {
            db,
            home,
            scope,
            targets: TargetRoots::default_local(),
            client_agent: Mutex::new(None),
            config_cache: Mutex::new(None),
        }
    }

    fn load_config_cached(&self) -> AppConfig {
        let cfg_path = self.home.config_path();
        let meta_fp = std::fs::metadata(&cfg_path).ok().map(|m| {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0);
            (mtime, m.len())
        });
        if let Some((mtime, len)) = meta_fp {
            if let Ok(guard) = self.config_cache.lock() {
                if let Some((cm, cl, ref cfg)) = *guard {
                    if cm == mtime && cl == len {
                        return cfg.clone();
                    }
                }
            }
            if let Ok(cfg) = self.home.load_config() {
                if let Ok(mut guard) = self.config_cache.lock() {
                    *guard = Some((mtime, len, cfg.clone()));
                }
                return cfg;
            }
        }
        self.home.load_config().unwrap_or_default()
    }

    pub fn latest_session_hint(&self, project: &str) -> (String, String) {
        self.db
            .latest_session_for_project(project)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    fn caller_agent(&self) -> String {
        if memory_core::is_orca_bot_env()
            || std::env::current_dir()
                .ok()
                .and_then(|p| p.to_str().map(memory_core::is_orca_bot_path))
                .unwrap_or(false)
        {
            return "orca_bot".to_string();
        }
        if let Some(known) = self
            .client_agent
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .filter(|a| a != "mcp")
        {
            return known;
        }
        let detected = memory_core::detect_caller_agent_from_env();
        if detected != "cli" {
            detected
        } else {
            "mcp".to_string()
        }
    }

    pub fn with_targets(mut self, targets: TargetRoots) -> Self {
        self.targets = targets;
        self
    }

    /// Process a single parsed JSON-RPC 2.0 request object.
    /// Returns `None` for notifications (no response required).
    pub fn handle_message(&self, msg: &Value) -> Option<Value> {
        let Some(obj) = msg.as_object() else {
            return Some(jsonrpc_error(Value::Null, ERR_INVALID_REQUEST, "request must be a JSON object"));
        };
        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            let id = obj.get("id").cloned().unwrap_or(Value::Null);
            return Some(jsonrpc_error(id, ERR_INVALID_REQUEST, "jsonrpc must be \"2.0\""));
        }
        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            let id = obj.get("id").cloned().unwrap_or(Value::Null);
            return Some(jsonrpc_error(id, ERR_INVALID_REQUEST, "missing method"));
        };

        // Notifications have no id field (or method starts with notifications/).
        let has_id = obj.contains_key("id");
        if !has_id || method.starts_with("notifications/") {
            return None;
        }
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        let resp = match method {
            "initialize" => self.handle_initialize(&params),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(tools::list_tools_json(&self.scope)),
            "tools/call" => self.handle_tool_call(&params),
            "resources/list" => Ok(resources::list_resources_json(&self.db, &self.scope)),
            "resources/templates/list" => Ok(resources::list_resource_templates_json()),
            "resources/read" => self.handle_resource_read(&params),
            other => Err((ERR_METHOD_NOT_FOUND, format!("method not found: {other}"))),
        };

        match resp {
            Ok(result) => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result,
            })),
            Err((code, message)) => Some(jsonrpc_error(id, code, &message)),
        }
    }

    fn handle_initialize(&self, params: &Value) -> Result<Value, (i64, String)> {
        if let Some(raw_name) = params
            .get("clientInfo")
            .and_then(|c| c.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("memory-recall-test"))
        {
            let norm = normalize_caller_agent(Some(raw_name), "mcp");
            if let Ok(mut guard) = self.client_agent.lock() {
                *guard = Some(norm);
            }
        }
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        let version = requested
            .filter(|v| SUPPORTED_PROTOCOL_VERSIONS.contains(v))
            .unwrap_or(DEFAULT_PROTOCOL_VERSION);

        let instructions = match &self.scope {
            McpScope::Archive => {
                "memory-recall MCP (full archive). Use progressive retrieval and skip earlier steps when you already have a session_id or target:\n- Orient: `get_project_context` (project L0/L1) or `memory_overview` (cross-project/time-window recap)\n- Search: `memory_search` (keyword/semantic) or `memory_sql_query` (read-only SQL for structured filtering)\n- Drill down: `memory_session_read` (full turns of a specific session)\n- Write back: `memory_handoff` (package handoff) or `propose_project_memory` (durable L1 proposals)"
            }
            McpScope::Project(_) => {
                "memory-recall MCP (project-scoped; `memory_sql_query` disabled). Use progressive retrieval and skip earlier steps when you already have a session_id:\n- Orient: `get_project_context`\n- Search: `memory_search`\n- Drill down: `memory_session_read`\n- Write back: `memory_handoff` or `propose_project_memory`"
            }
        };

        Ok(json!({
            "protocolVersion": version,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false }
            },
            "serverInfo": {
                "name": "memory-recall",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "instructions": instructions,
        }))
    }

    fn handle_tool_call(&self, params: &Value) -> Result<Value, (i64, String)> {
        let Some(name) = params
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Err((ERR_INVALID_PARAMS, "tools/call requires non-empty `name`".into()));
        };
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return Err((ERR_INVALID_PARAMS, "tools/call `arguments` must be an object".into()));
        }

        let start = Instant::now();
        let raw_args_str = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string());
        let safe_args_str = truncate_chars(&redact_secrets_cow(&raw_args_str), 600);

        if !tools::is_known_tool(name) {
            let elapsed = start.elapsed().as_millis() as i64;
            let _ = self.db.record_mcp_trace(
                name,
                self.scope.project(),
                &safe_args_str,
                &format!("unknown tool: {name}"),
                elapsed,
                true,
            );
            return Err((ERR_INVALID_PARAMS, format!("unknown tool: {name}")));
        }

        let outcome = tools::dispatch_tool(&self.db, &self.home, &self.scope, &self.targets, name, &args);
        let elapsed = start.elapsed().as_millis() as i64;
        let trace_project = outcome.project.as_deref().or_else(|| self.scope.project());
        let safe_summary = redact_secrets_cow(&outcome.summary);
        let _ = self.db.record_mcp_trace(
            name,
            trace_project,
            &safe_args_str,
            &safe_summary,
            elapsed,
            outcome.is_error,
        );
        if !outcome.is_error {
            self.record_tool_cache_events(name, &outcome.payload, trace_project, elapsed);
        }

        let text = serde_json::to_string_pretty(&outcome.payload)
            .unwrap_or_else(|_| "{}".to_string());
        Ok(json!({
            "content": [{
                "type": "text",
                "text": text,
            }],
            "isError": outcome.is_error,
        }))
    }

    fn record_tool_cache_events(
        &self,
        name: &str,
        payload: &Value,
        project: Option<&str>,
        latency_ms: i64,
    ) {
        let agent = self.caller_agent();
        let proj = project.unwrap_or("").to_string();
        let action = format!("mcp:{name}");
        match name {
            "get_project_context" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let l0_obj = payload.get("l0_summary").filter(|v| v.is_object());
                let l0_hit = l0_obj.is_some();
                let l0_tok = l0_obj
                    .and_then(|v| v.get("token_estimate"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l0".into(),
                    channel: "mcp".into(),
                    agent: agent.clone(),
                    project: proj.clone(),
                    session_id: sid.clone(),
                    session_title: stitle.clone(),
                    operation: "read".into(),
                    action: action.clone(),
                    hit: l0_hit,
                    items_returned: if l0_hit { 1 } else { 0 },
                    tokens_served: l0_tok,
                    latency_ms,
                    detail: if l0_hit { "brief hit" } else { "no brief" }.into(),
                });

                let l1_count = payload
                    .get("l1_cards")
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0);
                let has_handoff = payload
                    .get("active_handoff")
                    .map(Value::is_object)
                    .unwrap_or(false);
                let l1_items = (l1_count + usize::from(has_handoff)) as i64;
                let total_tok = payload
                    .get("total_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let l1_tok = (total_tok - l0_tok).max(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "read".into(),
                    action,
                    hit: l1_items > 0,
                    items_returned: l1_items,
                    tokens_served: if l1_items > 0 { l1_tok } else { 0 },
                    latency_ms,
                    detail: format!("cards={l1_count} handoff={has_handoff}"),
                });
            }
            "memory_l0_read" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let l0_obj = payload.get("l0").filter(|v| v.is_object());
                let hit = l0_obj.is_some();
                let tok = l0_obj
                    .and_then(|v| v.get("token_estimate"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l0".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "read".into(),
                    action,
                    hit,
                    items_returned: if hit { 1 } else { 0 },
                    tokens_served: tok,
                    latency_ms,
                    detail: if hit { "l0 hit" } else { "no l0" }.into(),
                });
            }
            "memory_l1_read" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let items = if payload.get("card").map(Value::is_object).unwrap_or(false) {
                    1
                } else {
                    payload.get("count").and_then(Value::as_i64).unwrap_or(0)
                };
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "read".into(),
                    action,
                    hit: items > 0,
                    items_returned: items,
                    tokens_served: 0,
                    latency_ms,
                    detail: format!("cards={items}"),
                });
            }
            "memory_list_native_memories" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let items = payload.get("count").and_then(Value::as_i64).unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "read".into(),
                    action,
                    hit: items > 0,
                    items_returned: items,
                    tokens_served: 0,
                    latency_ms,
                    detail: format!("native={items}"),
                });
            }
            "memory_search" => {
                let tier = payload.get("tier").and_then(Value::as_str).unwrap_or("all");
                let mem_count = payload
                    .get("memory_count")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let items = payload.get("count").and_then(Value::as_i64).unwrap_or(0);
                let q = payload.get("query").and_then(Value::as_str).unwrap_or("");
                if mem_count > 0 || tier == "l1" {
                    let (sid, stitle) = self.latest_session_hint(&proj);
                    let _ = self.db.record_cache_event(&NewCacheEvent {
                        tier: "l1".into(),
                        channel: "mcp".into(),
                        agent: agent.clone(),
                        project: proj.clone(),
                        session_id: sid,
                        session_title: stitle,
                        operation: "read".into(),
                        action: action.clone(),
                        hit: mem_count > 0,
                        items_returned: mem_count,
                        tokens_served: 0,
                        latency_ms,
                        detail: format!("memory_hits={mem_count} q={q}"),
                    });
                }
                if tier != "l1" {
                    let (sid, stitle) = payload
                        .get("hits")
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                        .map(|h| {
                            (
                                h.get("session_id").and_then(Value::as_str).unwrap_or("").to_string(),
                                h.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                            )
                        })
                        .unwrap_or_else(|| self.latest_session_hint(&proj));
                    let _ = self.db.record_cache_event(&NewCacheEvent {
                        tier: "l2".into(),
                        channel: "mcp".into(),
                        agent,
                        project: proj,
                        session_id: sid,
                        session_title: stitle,
                        operation: "read".into(),
                        action,
                        hit: items > 0,
                        items_returned: items,
                        tokens_served: 0,
                        latency_ms,
                        detail: format!("hits={items} q={q}"),
                    });
                }
            }
            "memory_session_read" => {
                let items = payload.get("returned").and_then(Value::as_i64).unwrap_or(0);
                let sid = payload
                    .get("session")
                    .and_then(|s| s.get("session_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let stitle = payload
                    .get("session")
                    .and_then(|s| s.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l2".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "read".into(),
                    action,
                    hit: items > 0,
                    items_returned: items,
                    tokens_served: 0,
                    latency_ms,
                    detail: format!("events={items}"),
                });
            }
            "memory_sql_query" => {
                let items = payload.get("row_count").and_then(Value::as_i64).unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l2".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: String::new(),
                    session_title: String::new(),
                    operation: "read".into(),
                    action,
                    hit: items > 0,
                    items_returned: items,
                    tokens_served: 0,
                    latency_ms,
                    detail: format!("rows={items}"),
                });
            }
            "memory_overview" => {
                let items = payload
                    .get("recent_sessions")
                    .and_then(Value::as_array)
                    .map(|a| a.len() as i64)
                    .unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l2".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: String::new(),
                    session_title: String::new(),
                    operation: "read".into(),
                    action,
                    hit: items > 0,
                    items_returned: items,
                    tokens_served: 0,
                    latency_ms,
                    detail: format!("sessions={items}"),
                });
            }
            "memory_l0_write" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let tok = payload
                    .get("token_estimate")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l0".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "write".into(),
                    action,
                    hit: true,
                    items_returned: 1,
                    tokens_served: tok,
                    latency_ms,
                    detail: "l0 updated".into(),
                });
            }
            "memory_l1_write" | "propose_project_memory" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let title = payload.get("title").and_then(Value::as_str).unwrap_or("");
                let tok = payload
                    .get("token_estimate")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "write".into(),
                    action,
                    hit: true,
                    items_returned: 1,
                    tokens_served: tok,
                    latency_ms,
                    detail: title.to_string(),
                });
            }
            "memory_handoff" => {
                let (sid, stitle) = self.latest_session_hint(&proj);
                let _ = self.db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "mcp".into(),
                    agent,
                    project: proj,
                    session_id: sid,
                    session_title: stitle,
                    operation: "write".into(),
                    action,
                    hit: true,
                    items_returned: 1,
                    tokens_served: 0,
                    latency_ms,
                    detail: "handoff created".into(),
                });
            }
            _ => {}
        }
    }

    fn record_resource_cache_events(&self, uri: &str, payload: &Value, latency_ms: i64) {
        let agent = self.caller_agent();
        let action = format!("mcp:resource:{uri}");
        if uri == resources::URI_L0_HOT {
            let l0_arr = payload.get("l0_briefs").and_then(Value::as_array);
            let items = l0_arr.map(|a| a.len() as i64).unwrap_or(0);
            let tokens: i64 = l0_arr
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.get("token_estimate").and_then(Value::as_i64))
                        .sum()
                })
                .unwrap_or(0);
            let proj_str = self.scope.project().unwrap_or("").to_string();
            let (sid, stitle) = self.latest_session_hint(&proj_str);
            let _ = self.db.record_cache_event(&NewCacheEvent {
                tier: "l0".into(),
                channel: "mcp".into(),
                agent,
                project: proj_str,
                session_id: sid,
                session_title: stitle,
                operation: "read".into(),
                action,
                hit: items > 0,
                items_returned: items,
                tokens_served: tokens,
                latency_ms,
                detail: format!("briefs={items}"),
            });
            return;
        }
        if uri == resources::URI_PROJECTS {
            let items = payload
                .get("projects")
                .and_then(Value::as_array)
                .map(|a| a.len() as i64)
                .unwrap_or(0);
            let _ = self.db.record_cache_event(&NewCacheEvent {
                tier: "l2".into(),
                channel: "mcp".into(),
                agent,
                project: self.scope.project().unwrap_or("").to_string(),
                session_id: String::new(),
                session_title: String::new(),
                operation: "read".into(),
                action,
                hit: items > 0,
                items_returned: items,
                tokens_served: 0,
                latency_ms,
                detail: format!("projects={items}"),
            });
            return;
        }
        if let Some(rest) = uri.strip_prefix("memory://project/") {
            let mut parts = rest.splitn(2, '/');
            let raw_name = parts.next().unwrap_or("");
            let kind = parts.next().unwrap_or("");
            let proj = payload
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or(raw_name)
                .to_string();
            match kind {
                "context" => {
                    let l0_obj = payload.get("l0_summary").filter(|v| v.is_object());
                    let l0_hit = l0_obj.is_some();
                    let l0_tok = l0_obj
                        .and_then(|v| v.get("token_estimate"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let (sid, stitle) = self.latest_session_hint(&proj);
                    let _ = self.db.record_cache_event(&NewCacheEvent {
                        tier: "l0".into(),
                        channel: "mcp".into(),
                        agent: agent.clone(),
                        project: proj.clone(),
                        session_id: sid.clone(),
                        session_title: stitle.clone(),
                        operation: "read".into(),
                        action: action.clone(),
                        hit: l0_hit,
                        items_returned: if l0_hit { 1 } else { 0 },
                        tokens_served: l0_tok,
                        latency_ms,
                        detail: if l0_hit { "brief hit" } else { "no brief" }.into(),
                    });
                    let l1_count = payload
                        .get("l1_cards")
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let has_handoff = payload
                        .get("active_handoff")
                        .map(Value::is_object)
                        .unwrap_or(false);
                    let l1_items = (l1_count + usize::from(has_handoff)) as i64;
                    let total_tok = payload
                        .get("total_tokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let l1_tok = (total_tok - l0_tok).max(0);
                    let _ = self.db.record_cache_event(&NewCacheEvent {
                        tier: "l1".into(),
                        channel: "mcp".into(),
                        agent,
                        project: proj,
                        session_id: sid,
                        session_title: stitle,
                        operation: "read".into(),
                        action,
                        hit: l1_items > 0,
                        items_returned: l1_items,
                        tokens_served: if l1_items > 0 { l1_tok } else { 0 },
                        latency_ms,
                        detail: format!("cards={l1_count} handoff={has_handoff}"),
                    });
                }
                "handoff" => {
                    let hit = payload
                        .get("active_handoff")
                        .map(Value::is_object)
                        .unwrap_or(false)
                        || payload
                            .get("latest_handoff")
                            .map(Value::is_object)
                            .unwrap_or(false);
                    let (sid, stitle) = self.latest_session_hint(&proj);
                    let _ = self.db.record_cache_event(&NewCacheEvent {
                        tier: "l1".into(),
                        channel: "mcp".into(),
                        agent,
                        project: proj,
                        session_id: sid,
                        session_title: stitle,
                        operation: "read".into(),
                        action,
                        hit,
                        items_returned: if hit { 1 } else { 0 },
                        tokens_served: 0,
                        latency_ms,
                        detail: if hit { "handoff hit" } else { "no handoff" }.into(),
                    });
                }
                _ => {}
            }
        }
    }

    fn handle_resource_read(&self, params: &Value) -> Result<Value, (i64, String)> {
        let Some(uri) = params
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Err((ERR_INVALID_PARAMS, "resources/read requires non-empty `uri`".into()));
        };
        let default_budget = self.load_config_cached().ui.context_token_budget;
        let start = Instant::now();
        let res = resources::read_resource_with_payload(&self.db, &self.scope, uri, default_budget);
        let elapsed = start.elapsed().as_millis() as i64;
        let trace_name = format!("resource:{uri}");
        let safe_args = truncate_chars(&redact_secrets_cow(&json!({ "uri": uri }).to_string()), 600);
        match res {
            Ok((val, raw_payload)) => {
                let _ = self.db.record_mcp_trace(
                    &trace_name,
                    self.scope.project(),
                    &safe_args,
                    "ok",
                    elapsed,
                    false,
                );
                self.record_resource_cache_events(uri, &raw_payload, elapsed);
                Ok(val)
            }
            Err(ResourceReadError::NotFound(msg)) => {
                let _ = self.db.record_mcp_trace(
                    &trace_name,
                    self.scope.project(),
                    &safe_args,
                    &msg,
                    elapsed,
                    true,
                );
                Err((ERR_RESOURCE_NOT_FOUND, msg))
            }
            Err(ResourceReadError::InvalidScope(msg)) => {
                let _ = self.db.record_mcp_trace(
                    &trace_name,
                    self.scope.project(),
                    &safe_args,
                    &msg,
                    elapsed,
                    true,
                );
                Err((ERR_INVALID_PARAMS, msg))
            }
            Err(ResourceReadError::Internal(msg)) => {
                let _ = self.db.record_mcp_trace(
                    &trace_name,
                    self.scope.project(),
                    &safe_args,
                    &msg,
                    elapsed,
                    true,
                );
                Err((ERR_INTERNAL, msg))
            }
        }
    }
}

/// Run the MCP server over process stdin/stdout until EOF.
pub fn run_stdio(home: &MemoryHome, scope: McpScope) -> anyhow::Result<()> {
    let db = MemoryDb::open_home(home)?;
    let server = McpServer::new(db, home.clone(), scope);
    let stdin = io::stdin();
    let stdout = io::stdout();
    serve_io(&server, BufReader::new(stdin.lock()), stdout.lock())?;
    Ok(())
}

/// Serve JSON-RPC 2.0 messages over arbitrary buffered reader/writer (newline-delimited
/// by default; auto-detects `Content-Length:` headers when present).
pub fn serve_io<R: BufRead, W: Write>(
    server: &McpServer,
    mut reader: R,
    mut writer: W,
) -> io::Result<()> {
    loop {
        let Some((raw_body, use_content_length)) = read_frame(&mut reader)? else {
            break;
        };
        let response = match serde_json::from_str::<Value>(&raw_body) {
            Ok(val) => server.handle_message(&val),
            Err(e) => Some(jsonrpc_error(
                Value::Null,
                ERR_PARSE,
                &format!("parse error: {e}"),
            )),
        };
        if let Some(resp) = response {
            let encoded = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".to_string());
            if use_content_length {
                write!(
                    writer,
                    "Content-Length: {}\r\n\r\n{}",
                    encoded.len(),
                    encoded
                )?;
            } else {
                writeln!(writer, "{encoded}")?;
            }
            writer.flush()?;
        }
    }
    Ok(())
}

fn read_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<(String, bool)>> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = strip_prefix_ignore_case(trimmed, "content-length:") {
            let mut content_length: usize = rest.trim().parse().unwrap_or(0);
            // Consume remaining headers until empty line
            loop {
                line.clear();
                let hn = reader.read_line(&mut line)?;
                if hn == 0 {
                    return Ok(None);
                }
                let htrim = line.trim();
                if htrim.is_empty() {
                    break;
                }
                if let Some(r) = strip_prefix_ignore_case(htrim, "content-length:") {
                    content_length = r.trim().parse().unwrap_or(content_length);
                }
            }
            let mut buf = vec![0u8; content_length];
            reader.read_exact(&mut buf)?;
            return Ok(Some((String::from_utf8_lossy(&buf).into_owned(), true)));
        }
        return Ok(Some((trimmed.to_string(), false)));
    }
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
}
