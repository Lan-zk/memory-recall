//! Stdio JSON-RPC 2.0 MCP server for `memory-recall`.
//!
//! Supports both standard MCP newline-delimited JSON-RPC framing and
//! `Content-Length` framing over stdio. Logs every `tools/call` invocation
//! (redacted arguments, latency, and ok/error status) into `mcp_traces`.

pub mod resources;
pub mod tools;

use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::time::Instant;

use memory_core::{
    project_name_from_path, redact_secrets, truncate_chars, MemoryDb, MemoryHome, TargetRoots,
};
use serde_json::{json, Value};

pub use resources::{
    list_resource_templates_json, list_resources_json, read_resource, ResourceReadError,
    URI_L0_HOT, URI_PROJECTS,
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
        let trimmed = arg.trim();
        let path = Path::new(trimmed);
        let resolved = if path.exists() {
            std::fs::canonicalize(path)
                .map(|p| project_name_from_path(&p.to_string_lossy()))
                .unwrap_or_else(|_| project_name_from_path(trimmed))
        } else {
            project_name_from_path(trimmed)
        };
        McpScope::Project(resolved)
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
}

impl McpServer {
    pub fn new(db: MemoryDb, home: MemoryHome, scope: McpScope) -> Self {
        Self {
            db,
            home,
            scope,
            targets: TargetRoots::default_local(),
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
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        let version = requested
            .filter(|v| SUPPORTED_PROTOCOL_VERSIONS.contains(v))
            .unwrap_or(DEFAULT_PROTOCOL_VERSION);

        let instructions = match &self.scope {
            McpScope::Archive => {
                "memory-recall MCP (full archive mode). Progressive retrieval: get_project_context / memory_overview -> memory_search -> memory_sql_query (read-only) -> memory_session_read -> memory_handoff / propose_project_memory."
            }
            McpScope::Project(_) => {
                "memory-recall MCP (project-scoped mode). Progressive retrieval: get_project_context -> memory_search -> memory_sql_query (read-only) -> memory_session_read -> memory_handoff / propose_project_memory."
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
        let safe_args_str = truncate_chars(&redact_secrets(&raw_args_str), 600);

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
        let _ = self.db.record_mcp_trace(
            name,
            outcome.project.as_deref().or_else(|| self.scope.project()),
            &safe_args_str,
            &redact_secrets(&outcome.summary),
            elapsed,
            outcome.is_error,
        );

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

    fn handle_resource_read(&self, params: &Value) -> Result<Value, (i64, String)> {
        let Some(uri) = params
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Err((ERR_INVALID_PARAMS, "resources/read requires non-empty `uri`".into()));
        };
        let default_budget = self
            .home
            .load_config()
            .map(|c| c.ui.context_token_budget)
            .unwrap_or(4000);
        match resources::read_resource(&self.db, &self.scope, uri, default_budget) {
            Ok(val) => Ok(val),
            Err(ResourceReadError::NotFound(msg)) => Err((ERR_RESOURCE_NOT_FOUND, msg)),
            Err(ResourceReadError::InvalidScope(msg)) => Err((ERR_INVALID_PARAMS, msg)),
            Err(ResourceReadError::Internal(msg)) => Err((ERR_INTERNAL, msg)),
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
