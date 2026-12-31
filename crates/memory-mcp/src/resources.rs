use memory_core::{get_project_context, list_handoffs, list_memories, read_l0, MemoryDb};
use serde_json::{json, Value};

use crate::McpScope;

pub const URI_PROJECTS: &str = "memory://projects";
pub const URI_L0_HOT: &str = "memory://l0/hot";

pub fn list_resources_json(db: &MemoryDb, scope: &McpScope) -> Value {
    let mut resources = vec![
        json!({
            "uri": URI_PROJECTS,
            "name": "Projects",
            "description": "List of indexed projects with session, event, memory, pending, and conflict counts.",
            "mimeType": "application/json"
        }),
        json!({
            "uri": URI_L0_HOT,
            "name": "L0 Hot Briefs",
            "description": "Active L0 hot project briefs and global preferences.",
            "mimeType": "application/json"
        }),
    ];

    if let Ok(mut projects) = db.list_projects() {
        if let Some(pinned) = scope.project() {
            projects.retain(|p| p.project == pinned);
        }
        for p in projects.into_iter().take(50) {
            resources.push(json!({
                "uri": format!("memory://project/{}/context", encode_segment(&p.project)),
                "name": format!("{} Context", p.project),
                "description": format!("Auto-loaded project context within token budget for `{}`.", p.project),
                "mimeType": "application/json"
            }));
            resources.push(json!({
                "uri": format!("memory://project/{}/handoff", encode_segment(&p.project)),
                "name": format!("{} Handoff", p.project),
                "description": format!("Active or latest handoff record for `{}`.", p.project),
                "mimeType": "application/json"
            }));
        }
    } else if let Some(pinned) = scope.project() {
        resources.push(json!({
            "uri": format!("memory://project/{}/context", encode_segment(pinned)),
            "name": format!("{pinned} Context"),
            "description": format!("Auto-loaded project context for `{pinned}`."),
            "mimeType": "application/json"
        }));
        resources.push(json!({
            "uri": format!("memory://project/{}/handoff", encode_segment(pinned)),
            "name": format!("{pinned} Handoff"),
            "description": format!("Active or latest handoff for `{pinned}`."),
            "mimeType": "application/json"
        }));
    }

    json!({ "resources": resources })
}

pub fn list_resource_templates_json() -> Value {
    json!({
        "resourceTemplates": [
            {
                "uriTemplate": "memory://project/{name}/context",
                "name": "Project Context",
                "description": "Auto-loaded project context (global prefs, L0 brief, active handoff, budget-trimmed L1 cards).",
                "mimeType": "application/json"
            },
            {
                "uriTemplate": "memory://project/{name}/handoff",
                "name": "Project Handoff",
                "description": "Active next handoff (or most recent handoff) for a project.",
                "mimeType": "application/json"
            }
        ]
    })
}

pub enum ResourceReadError {
    NotFound(String),
    InvalidScope(String),
    Internal(String),
}

pub fn read_resource(
    db: &MemoryDb,
    scope: &McpScope,
    uri: &str,
    default_budget: usize,
) -> Result<Value, ResourceReadError> {
    read_resource_with_payload(db, scope, uri, default_budget).map(|(wrapped, _)| wrapped)
}

/// Same as [`read_resource`], also returning the raw JSON payload to avoid re-parsing
/// the serialized string for cache telemetry.
pub fn read_resource_with_payload(
    db: &MemoryDb,
    scope: &McpScope,
    uri: &str,
    default_budget: usize,
) -> Result<(Value, Value), ResourceReadError> {
    let uri = uri.trim();
    if uri == URI_PROJECTS {
        let mut projects = db
            .list_projects()
            .map_err(|e| ResourceReadError::Internal(e.to_string()))?;
        if let Some(pinned) = scope.project() {
            projects.retain(|p| p.project == pinned);
        }
        return Ok(wrap_json_resource_with_payload(
            uri,
            json!({ "projects": projects }),
        ));
    }

    if uri == URI_L0_HOT {
        let global_preferences = list_memories(db, Some("global"), None, None, Some("active"))
            .map_err(|e| ResourceReadError::Internal(e.to_string()))?;
        let l0_cards = match scope {
            McpScope::Archive => list_memories(db, Some("project"), None, Some("l0"), Some("active"))
                .map_err(|e| ResourceReadError::Internal(e.to_string()))?,
            McpScope::Project(pinned) => match read_l0(db, pinned)
                .map_err(|e| ResourceReadError::Internal(e.to_string()))?
            {
                Some(card) => vec![card],
                None => Vec::new(),
            },
        };
        return Ok(wrap_json_resource_with_payload(
            uri,
            json!({
                "scoped_project": scope.project(),
                "global_preferences": global_preferences,
                "l0_briefs": l0_cards,
            }),
        ));
    }

    if let Some(rest) = uri.strip_prefix("memory://project/") {
        let mut parts = rest.splitn(2, '/');
        let raw_name = parts.next().unwrap_or("");
        let kind = parts.next().unwrap_or("");
        let name = decode_segment(raw_name);
        if name.is_empty() {
            return Err(ResourceReadError::NotFound(format!("invalid resource URI: {uri}")));
        }
        if let Some(pinned) = scope.project() {
            if name != pinned {
                return Err(ResourceReadError::InvalidScope(format!(
                    "project-scoped MCP server is pinned to `{pinned}`; cannot read `{name}`"
                )));
            }
        }
        match kind {
            "context" => {
                let ctx = get_project_context(db, &name, default_budget)
                    .map_err(|e| ResourceReadError::Internal(e.to_string()))?;
                return Ok(wrap_json_resource_with_payload(
                    uri,
                    serde_json::to_value(&ctx).unwrap_or(Value::Null),
                ));
            }
            "handoff" => {
                let handoffs = list_handoffs(db, Some(&name))
                    .map_err(|e| ResourceReadError::Internal(e.to_string()))?;
                let active = handoffs.iter().find(|h| h.is_active_next).cloned();
                let latest = handoffs.into_iter().next();
                return Ok(wrap_json_resource_with_payload(
                    uri,
                    json!({
                        "project": name,
                        "active_handoff": active,
                        "latest_handoff": latest,
                    }),
                ));
            }
            _ => {}
        }
    }

    Err(ResourceReadError::NotFound(format!("resource not found: {uri}")))
}

fn wrap_json_resource_with_payload(uri: &str, payload: Value) -> (Value, Value) {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    let wrapped = json!({
        "contents": [{
            "uri": uri,
            "mimeType": "application/json",
            "text": text,
        }]
    });
    (wrapped, payload)
}

fn encode_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode_segment(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
