use std::path::{Component, Path, PathBuf};

use memory_core::{
    adopt_native_memory, build_handoff_draft, describe_schema, distill_project_memories,
    execute_readonly_sql, find_git_worktree_root, find_similar_memories, get_memory,
    get_native_memory, get_project_context_for_cwd, ground_anchors, invalidate_memory,
    list_memories, list_native_memories, migrate_session_native, parse_anchor_spec,
    propose_memory, read_l0, redact_secrets, redact_secrets_cow, redact_with_count, save_handoff,
    search_memories,
    target_migration_support, upsert_memory, write_l0, HandoffDraftRequest, MemoryAnchor,
    MemoryDb, MemoryHome, MemoryInput, MigrationRequest, MigrationSupport, SaveHandoffRequest,
    SearchQuery, SessionFilter, TargetRoots, DEFAULT_ROW_LIMIT, MAX_ROW_LIMIT,
};
use serde_json::{json, Value};

use crate::McpScope;

fn anchors_schema() -> Value {
    json!({
        "type": "array",
        "description": "Optional code anchors ({ path, symbol? }) verified against cwd/project_path at write time.",
        "items": {
            "type": "object",
            "required": ["path"],
            "properties": {
                "path": { "type": "string" },
                "symbol": { "type": "string" }
            }
        }
    })
}

pub fn list_tools_json(scope: &McpScope) -> Value {
    let scope_note = match scope {
        McpScope::Archive => "Full-archive mode (all projects accessible).".to_string(),
        McpScope::Project(p) => {
            format!("Project-scoped mode (pinned to project `{p}`).")
        }
    };

    json!({
        "tools": [
            {
                "name": "memory_describe",
                "description": format!("获取数据库 Schema、统计概览和表计数 / Describe SQLite schema, overview stats, and counts. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "include_schema": {
                            "type": "boolean",
                            "description": "Whether to include table and column schemas (default: true)."
                        }
                    }
                }
            },
            {
                "name": "memory_search",
                "description": format!("同时检索精选 L1 记忆卡与跨 Agent L2 会话归档（BM25）/ Search both curated L1 memory cards (`memory_hits`) and L2 archived conversations (`hits`). {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["query"],
                    "properties": {
                        "query": { "type": "string", "description": "Search query (Chinese or English keywords)." },
                        "tier": { "type": "string", "enum": ["all", "l1", "l2"], "description": "Search tier: all (default, L1 + L2), l1 (memory cards only), or l2 (session archive only)." },
                        "source": { "type": "string", "description": "Optional agent source filter (claude, codex, dsh, opencode, antigravity, zcode, cursor, gemini_cli, workbuddy, hermes, pi, omp, qwen_work, trae_cn, grok_bot, orca_bot, generic, manual)." },
                        "project": { "type": "string", "description": "Optional project filter (must match pinned project in project-scoped mode; supports orca/* for all Orca Bots)." },
                        "role": { "type": "string", "description": "Optional role filter (user, assistant, summary, tool)." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Max L2 hits to return (default: 20; L1 memory_hits capped at 20)." },
                        "per_session": { "type": "integer", "minimum": 0, "maximum": 50, "description": "Max hits returned per session (default: 2, 0 = unlimited)." },
                        "include_private": { "type": "boolean", "description": "Include sessions marked private (default: false)." }
                    }
                }
            },
            {
                "name": "memory_sql_query",
                "description": format!("只读 SQLite 查询（默认上限 {DEFAULT_ROW_LIMIT} 行，最大 {MAX_ROW_LIMIT} 行；仅全库 Archive 模式可用，ProjectScoped 模式禁用）/ Execute a read-only SELECT/WITH/EXPLAIN SQL query against memory.db (default cap {DEFAULT_ROW_LIMIT} rows, max {MAX_ROW_LIMIT}; returns row_limit and warning when truncated)."),
                "inputSchema": {
                    "type": "object",
                    "required": ["sql"],
                    "properties": {
                        "sql": { "type": "string", "description": "Single read-only SELECT/WITH/EXPLAIN statement." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": MAX_ROW_LIMIT, "description": format!("Max rows to return (default: {DEFAULT_ROW_LIMIT}, max: {MAX_ROW_LIMIT}).") }
                    }
                }
            },
            {
                "name": "memory_overview",
                "description": format!("查看统计概览、最近会话、活跃项目和待审/冲突计数 / Get overview stats, recent sessions, top projects, and pending/conflict memory counts. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "recent_limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Max recent sessions to return (default: 10)." },
                        "project_limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Max top projects to return (default: 10)." }
                    }
                }
            },
            {
                "name": "memory_session_read",
                "description": format!("读取指定会话元数据与对话轮次（支持关键词过滤与分页）/ Read session metadata and turns with optional query filter and pagination. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["session_id"],
                    "properties": {
                        "session_id": { "type": "string", "description": "Session ID to inspect." },
                        "query": { "type": "string", "description": "Optional case-insensitive substring filter over turn content." },
                        "offset": { "type": "integer", "minimum": 0, "description": "Turn offset for pagination (default: 0)." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Max turns to return (default: 100)." },
                        "include_private": { "type": "boolean", "description": "Allow reading private sessions (default: false)." }
                    }
                }
            },
            {
                "name": "memory_handoff",
                "description": format!("构建或保存精选续聊交接稿（支持自动脱敏与设为下一步激活交接）/ Build or save a selective redacted handoff draft. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["target_agent"],
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "target_agent": { "type": "string", "description": "Target agent (claude, codex, dsh, opencode, antigravity, zcode, cursor, gemini_cli, workbuddy, hermes, pi, omp, qwen_work, trae_cn, grok_bot)." },
                        "title": { "type": "string", "description": "Optional handoff title." },
                        "session_ids": { "type": "array", "items": { "type": "string" }, "description": "Source session IDs to summarize." },
                        "event_ids": { "type": "array", "items": { "type": "integer" }, "description": "Specific event IDs to include." },
                        "memory_ids": { "type": "array", "items": { "type": "string" }, "description": "Selected memory card IDs to embed." },
                        "next_steps": { "type": "string", "description": "Follow-up prompt or next steps." },
                        "include_open_questions": { "type": "boolean", "description": "Include open questions section (default: true)." },
                        "save": { "type": "boolean", "description": "Persist the handoff draft to SQLite (default: false)." },
                        "set_active_next": { "type": "boolean", "description": "Mark saved handoff as active next for the project (default: false)." },
                        "write_repo_file": { "type": "string", "description": "Optional repo root dir to also write .ai-memory/HANDOFF.md (with backup)." }
                    }
                }
            },
            {
                "name": "get_project_context",
                "description": format!("获取自动装载的项目上下文、全局偏好与当前激活交接稿（受 Token 预算控制）/ Load project context, global preferences, L0 brief, active handoff, and budget-trimmed L1 cards. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "budget_tokens": { "type": "integer", "minimum": 200, "maximum": 100000, "description": "Token budget (default: 4000)." },
                        "include_cold": { "type": "boolean", "description": "Also load active L1 cards with auto_load=false within budget (default: false)." },
                        "cwd": { "type": "string", "description": "Optional working directory path to silently suppress code-anchor-mismatched L1 cards for the current git worktree." }
                    }
                }
            },
            {
                "name": "propose_project_memory",
                "description": format!("提议新的项目或全局记忆卡（自动检测标题重叠冲突并脱敏）/ Propose a memory card with overlap conflict detection and secret redaction. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["title", "body"],
                    "properties": {
                        "scope": { "type": "string", "enum": ["project", "global"], "description": "Memory scope (default: project)." },
                        "project": { "type": "string", "description": "Project name for project-scoped memories." },
                        "tier": { "type": "string", "enum": ["l0", "l1"], "description": "Memory tier (default: l1)." },
                        "kind": { "type": "string", "description": "Card kind such as decision, constraint, architecture, preference, pitfall (default: decision)." },
                        "title": { "type": "string", "description": "Concise memory title." },
                        "summary": { "type": "string", "description": "Optional 1-line summary." },
                        "body": { "type": "string", "description": "Detailed memory content (auto-redacted)." },
                        "auto_load": { "type": "boolean", "description": "Include in auto-loaded project context (default: true)." },
                        "source_session_id": { "type": "string", "description": "Optional source session ID." },
                        "source_event_id": { "type": "integer", "description": "Optional source event ID." },
                        "source_agent": { "type": "string", "description": "Optional source agent name." },
                        "cwd": { "type": "string", "description": "Optional repo working directory used to ground anchors at write time." },
                        "anchors": anchors_schema()
                    }
                }
            },
            {
                "name": "memory_l0_read",
                "description": format!("读取项目 L0 热摘要简报 / Read the active L0 brief for a project. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." }
                    }
                }
            },
            {
                "name": "memory_l0_write",
                "description": format!("写入或更新项目 L0 热摘要简报（自动脱敏）/ Write or update the active L0 brief for a project. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["body"],
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "body": { "type": "string", "description": "Concise project brief markdown." },
                        "source_agent": { "type": "string", "description": "Optional agent name recording the update." }
                    }
                }
            },
            {
                "name": "memory_l0_invalidate",
                "description": format!("将项目 L0 简报或指定 L0 记忆标记为失效 / Invalidate the active L0 brief for a project (or by memory_id). {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "memory_id": { "type": "string", "description": "Optional specific L0 memory ID to invalidate." }
                    }
                }
            },
            {
                "name": "memory_l1_read",
                "description": format!("读取项目或全局 L1 知识卡 / Read L1 memory cards by project/status or single memory_id. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "memory_id": { "type": "string", "description": "Optional specific card ID." },
                        "scope": { "type": "string", "enum": ["project", "global"], "description": "Optional scope filter." },
                        "status": { "type": "string", "enum": ["active", "pending", "conflict", "stale", "archived"], "description": "Status filter (default: active)." }
                    }
                }
            },
            {
                "name": "memory_l1_write",
                "description": format!("直接写入或更新 L1 知识卡（自动脱敏）/ Upsert an L1 knowledge card directly. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["title", "body"],
                    "properties": {
                        "id": { "type": "string", "description": "Optional existing card ID to update." },
                        "scope": { "type": "string", "enum": ["project", "global"], "description": "Card scope (default: project)." },
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "kind": { "type": "string", "description": "Card kind (default: decision)." },
                        "title": { "type": "string", "description": "Card title." },
                        "summary": { "type": "string", "description": "Optional summary." },
                        "body": { "type": "string", "description": "Card markdown body (auto-redacted)." },
                        "status": { "type": "string", "enum": ["active", "pending", "stale", "archived"], "description": "Card status (default: active)." },
                        "auto_load": { "type": "boolean", "description": "Include in auto-loaded project context (default: true)." },
                        "source_session_id": { "type": "string", "description": "Optional source session ID." },
                        "source_event_id": { "type": "integer", "description": "Optional source event ID." },
                        "source_agent": { "type": "string", "description": "Optional source agent name." },
                        "cwd": { "type": "string", "description": "Optional repo working directory used to ground anchors at write time." },
                        "anchors": anchors_schema()
                    }
                }
            },
            {
                "name": "memory_transfer_native",
                "description": format!("安全迁移会话到目标 Agent 原生格式（默认 dry_run=true 预览脱敏与路径；execute 时先备份再写入）/ Safely preview or execute native cross-agent session migration with backup and secret redaction. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["session_id", "target_agent"],
                    "properties": {
                        "session_id": { "type": "string", "description": "Source session ID." },
                        "target_agent": { "type": "string", "description": "Target agent (claude, codex, dsh, opencode, antigravity, zcode, cursor, gemini_cli, workbuddy, hermes, pi, omp, qwen_work, trae_cn, grok_bot)." },
                        "selected_event_ids": { "type": "array", "items": { "type": "integer" }, "description": "Optional subset of event IDs to migrate." },
                        "force_new": { "type": "boolean", "description": "Always create a new target session instead of reusing (default: false)." },
                        "allow_experimental": { "type": "boolean", "description": "Allow experimental targets such as antigravity (default: false)." },
                        "dry_run": { "type": "boolean", "description": "Preview only without writing target files (default: true)." }
                    }
                }
            },
            {
                "name": "memory_distill_project",
                "description": format!("零 LLM 本地提炼：从项目最近对话生成缺失的 L0 项目简报与最多 6 条高价值 L1 候选记忆（幂等去重）/ Deterministically distill L0 brief and L1 candidate cards from L2 history without an LLM. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Project name (defaults to pinned project in project-scoped mode)." },
                        "auto_approve": { "type": "boolean", "description": "Directly activate distilled L1 cards instead of queuing for review (default: false)." }
                    }
                }
            },
            {
                "name": "memory_list_native_memories",
                "description": format!("只读查看从各 Agent 原生文件索引的记忆（Claude/ZCode/Codex/Antigravity/DSH/OpenCode）/ List read-only native memories indexed from coding agents. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Optional project filter (must match pinned project in project-scoped mode)." },
                        "include_global": { "type": "boolean", "description": "Include global-scoped native memories (default: true)." },
                        "agent": { "type": "string", "description": "Optional source agent filter (claude, zcode, codex, antigravity, dsh, opencode)." },
                        "include_dismissed": { "type": "boolean", "description": "Include dismissed native memories (default: false)." }
                    }
                }
            },
            {
                "name": "memory_adopt_native_memory",
                "description": format!("将一条原生记忆幂等采纳为 L1 活跃记忆（不重复创建）/ Idempotently adopt a native memory record into active L1 memories. {scope_note}"),
                "inputSchema": {
                    "type": "object",
                    "required": ["native_id"],
                    "properties": {
                        "native_id": { "type": "string", "description": "Native memory ID (from memory_list_native_memories)." },
                        "auto_load": { "type": "boolean", "description": "Enable auto_load on the adopted L1 memory (default: true)." }
                    }
                }
            }
        ]
    })
}

pub(crate) fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "memory_describe"
            | "memory_search"
            | "memory_sql_query"
            | "memory_overview"
            | "memory_session_read"
            | "memory_handoff"
            | "get_project_context"
            | "propose_project_memory"
            | "memory_l0_read"
            | "memory_l0_write"
            | "memory_l0_invalidate"
            | "memory_l1_read"
            | "memory_l1_write"
            | "memory_transfer_native"
            | "memory_distill_project"
            | "memory_list_native_memories"
            | "memory_adopt_native_memory"
    )
}

pub(crate) struct ToolOutcome {
    pub payload: Value,
    pub project: Option<String>,
    pub summary: String,
    pub is_error: bool,
}

impl ToolOutcome {
    fn ok(payload: Value, project: Option<String>, summary: impl Into<String>) -> Self {
        Self {
            payload,
            project,
            summary: summary.into(),
            is_error: false,
        }
    }

    fn err(message: impl Into<String>, project: Option<String>) -> Self {
        let msg = message.into();
        Self {
            payload: json!({ "error": msg }),
            project,
            summary: msg,
            is_error: true,
        }
    }
}

pub(crate) fn dispatch_tool(
    db: &MemoryDb,
    home: &MemoryHome,
    scope: &McpScope,
    targets: &TargetRoots,
    name: &str,
    args: &Value,
) -> ToolOutcome {
    match name {
        "memory_describe" => tool_describe(db, scope, args),
        "memory_search" => tool_search(db, scope, args),
        "memory_sql_query" => tool_sql_query(db, scope, args),
        "memory_overview" => tool_overview(db, scope, args),
        "memory_session_read" => tool_session_read(db, scope, args),
        "memory_handoff" => tool_handoff(db, home, scope, args),
        "get_project_context" => tool_get_project_context(db, home, scope, args),
        "propose_project_memory" => tool_propose_project_memory(db, scope, args),
        "memory_l0_read" => tool_l0_read(db, scope, args),
        "memory_l0_write" => tool_l0_write(db, scope, args),
        "memory_l0_invalidate" => tool_l0_invalidate(db, scope, args),
        "memory_l1_read" => tool_l1_read(db, scope, args),
        "memory_l1_write" => tool_l1_write(db, scope, args),
        "memory_transfer_native" => tool_transfer_native(db, home, scope, targets, args),
        "memory_distill_project" => tool_distill_project(db, scope, args),
        "memory_list_native_memories" => tool_list_native_memories(db, scope, args),
        "memory_adopt_native_memory" => tool_adopt_native_memory(db, scope, args),
        other => ToolOutcome::err(format!("unknown tool: {other}"), scope.project().map(str::to_string)),
    }
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn opt_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn opt_usize(args: &Value, key: &str, default: usize) -> usize {
    args.get(key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(default)
}

fn opt_str_vec(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn opt_i64_vec(args: &Value, key: &str) -> Vec<i64> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

/// Resolve optional project parameter while enforcing `McpScope::Project`.
fn resolve_optional_project(scope: &McpScope, arg: Option<&str>) -> Result<Option<String>, String> {
    match scope {
        McpScope::Archive => Ok(arg.map(memory_core::resolve_project_key)),
        McpScope::Project(pinned) => {
            if let Some(req) = arg {
                let normalized = memory_core::resolve_project_key(req);
                if normalized != *pinned {
                    return Err(format!(
                        "project-scoped MCP server is pinned to `{pinned}`; cannot access `{normalized}`"
                    ));
                }
            }
            Ok(Some(pinned.clone()))
        }
    }
}

fn resolve_path_preserving_tail(raw: &Path) -> Result<PathBuf, String> {
    if raw
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("write_repo_file must not contain `..` path traversal".to_string());
    }
    let abs = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("failed to resolve current directory: {e}"))?
            .join(raw)
    };
    let mut existing = abs.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        if let Some(name) = existing.file_name() {
            tail.push(name.to_os_string());
        }
        match existing.parent() {
            Some(parent) => existing = parent,
            None => return Ok(abs),
        }
    }
    let mut resolved = std::fs::canonicalize(existing).unwrap_or_else(|_| existing.to_path_buf());
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

fn validate_handoff_repo_dir(db: &MemoryDb, pinned: &str, repo_arg: &str) -> Result<(), String> {
    let target = resolve_path_preserving_tail(Path::new(repo_arg))?;
    let mut known_paths: Vec<String> = Vec::new();
    if let Ok(sessions) = db.list_sessions(&SessionFilter {
        project: Some(pinned.to_string()),
        include_private: true,
        include_subagents: true,
        limit: Some(1000),
        ..Default::default()
    }) {
        for s in sessions {
            let p = s.project_path.trim();
            if !p.is_empty() && !known_paths.iter().any(|existing| existing == p) {
                known_paths.push(p.to_string());
            }
        }
    }
    if known_paths.is_empty() {
        let key = memory_core::resolve_project_key(&target.to_string_lossy());
        if key != pinned {
            return Err(format!(
                "write_repo_file `{repo_arg}` resolves to project `{key}`, outside scoped project `{pinned}`"
            ));
        }
        return Ok(());
    }
    let allowed = known_paths.iter().any(|kp| {
        resolve_path_preserving_tail(Path::new(kp))
            .map(|resolved_kp| target.starts_with(&resolved_kp))
            .unwrap_or(false)
    });
    if !allowed {
        return Err(format!(
            "write_repo_file `{repo_arg}` is outside scoped project `{pinned}` directory"
        ));
    }
    Ok(())
}

/// Resolve required project parameter while enforcing `McpScope::Project`.
fn resolve_required_project(scope: &McpScope, arg: Option<&str>) -> Result<String, String> {
    match resolve_optional_project(scope, arg)? {
        Some(p) => Ok(p),
        None => Err("`project` is required in full-archive mode".to_string()),
    }
}

fn tool_describe(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let include_schema = opt_bool(args, "include_schema", true);
    let stats = match db.overview_stats() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    };
    let tables = if include_schema {
        match db.path() {
            Some(path) => match describe_schema(path) {
                Ok(t) => Some(t),
                Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
            },
            None => Some(Vec::new()),
        }
    } else {
        None
    };

    let mode = match scope {
        McpScope::Archive => "archive",
        McpScope::Project(_) => "project",
    };
    let table_count = tables.as_ref().map(|t| t.len()).unwrap_or(0);
    let payload = json!({
        "mode": mode,
        "scoped_project": scope.project(),
        "overview": stats,
        "schema": tables,
    });
    ToolOutcome::ok(
        payload,
        scope.project().map(str::to_string),
        format!("mode={mode} sessions={} events={} tables={table_count}", stats.total_sessions, stats.total_events),
    )
}

fn tool_search(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let Some(query_text) = opt_str(args, "query") else {
        return ToolOutcome::err("missing required field: query", scope.project().map(str::to_string));
    };
    let project = match resolve_optional_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    let limit = opt_usize(args, "limit", 20).clamp(1, 500);
    let tier = opt_str(args, "tier").unwrap_or("all").to_ascii_lowercase();
    let search_l1 = tier != "l2";
    let search_l2 = tier != "l1";
    let mut memory_hits = if search_l1 {
        match search_memories(db, query_text, project.as_deref(), None, None, limit.min(20)) {
            Ok(mut cards) => {
                for c in &mut cards {
                    c.title = redact_secrets(&c.title);
                    c.summary = redact_secrets(&c.summary);
                    c.body = redact_secrets(&c.body);
                }
                cards
            }
            Err(e) => return ToolOutcome::err(e.to_string(), project),
        }
    } else {
        Vec::new()
    };
    let hits_res = if search_l2 {
        let q = SearchQuery {
            text: query_text.to_string(),
            source: opt_str(args, "source").map(str::to_string),
            project: project.clone(),
            role: opt_str(args, "role").map(str::to_string),
            include_private: opt_bool(args, "include_private", false),
            limit: Some(limit),
            per_session: Some(opt_usize(args, "per_session", 2)),
            ..Default::default()
        };
        db.search_events(&q)
    } else {
        Ok(Vec::new())
    };
    match hits_res {
        Ok(mut hits) => {
            for hit in &mut hits {
                hit.title = redact_secrets(&hit.title);
                hit.snippet = redact_secrets(&hit.snippet);
                hit.content = redact_secrets(&hit.content);
            }
            let safe_query = redact_secrets(query_text);
            let mem_count = memory_hits.len();
            let count = hits.len();
            let mut payload = json!({
                "query": safe_query,
                "project": project,
                "tier": tier,
                "memory_count": mem_count,
                "memory_hits": std::mem::take(&mut memory_hits),
                "count": count,
                "hits": hits,
            });
            if mem_count == 0 && count == 0 {
                payload["hint"] = json!(
                    "No matching L1 memory cards or L2 session events. Try broader keywords or `memory_l1_read`."
                );
            }
            ToolOutcome::ok(
                payload,
                project,
                format!("memory_hits={mem_count} hits={count} query={safe_query}"),
            )
        }
        Err(e) => ToolOutcome::err(e.to_string(), project),
    }
}

fn tool_sql_query(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    if let McpScope::Project(pinned) = scope {
        return ToolOutcome::err(
            format!(
                "arbitrary SQL queries are disabled in project-scoped mode (pinned to `{pinned}`) because raw SQL bypasses project and privacy filtering; use `memory_search`, `memory_session_read`, or `get_project_context` instead"
            ),
            Some(pinned.clone()),
        );
    }
    let Some(sql) = opt_str(args, "sql") else {
        return ToolOutcome::err("missing required field: sql", scope.project().map(str::to_string));
    };
    let Some(db_path) = db.path() else {
        return ToolOutcome::err(
            "SQL query tool requires a file-backed SQLite database",
            scope.project().map(str::to_string),
        );
    };
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    match execute_readonly_sql(db_path, sql, limit, None) {
        Ok(res) => {
            let summary = format!(
                "rows={} truncated={} elapsed_ms={}",
                res.row_count, res.truncated, res.elapsed_ms
            );
            ToolOutcome::ok(
                serde_json::to_value(&res).unwrap_or(Value::Null),
                scope.project().map(str::to_string),
                summary,
            )
        }
        Err(e) => ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    }
}

fn tool_overview(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let recent_limit = opt_usize(args, "recent_limit", 10).clamp(1, 100);
    let project_limit = opt_usize(args, "project_limit", 10).clamp(1, 100);
    let stats = match db.overview_stats() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    };
    let recent_sessions = match db.list_sessions(&SessionFilter {
        project: scope.project().map(str::to_string),
        include_private: false,
        limit: Some(recent_limit),
        ..Default::default()
    }) {
        Ok(v) => v,
        Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    };
    let top_projects = match db.list_projects() {
        Ok(mut v) => {
            if let Some(p) = scope.project() {
                v.retain(|item| item.project == p);
            }
            v.truncate(project_limit);
            v
        }
        Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    };

    let payload = json!({
        "mode": if scope.project().is_some() { "project" } else { "archive" },
        "scoped_project": scope.project(),
        "stats": stats,
        "pending_count": stats.pending_memories,
        "conflict_count": stats.conflict_memories,
        "recent_sessions": recent_sessions,
        "top_projects": top_projects,
    });
    ToolOutcome::ok(
        payload,
        scope.project().map(str::to_string),
        format!(
            "sessions={} events={} pending={} conflicts={}",
            stats.total_sessions, stats.total_events, stats.pending_memories, stats.conflict_memories
        ),
    )
}

fn redact_in_place(s: &mut String) {
    if let std::borrow::Cow::Owned(redacted) = redact_secrets_cow(s) {
        *s = redacted;
    }
}

fn tool_session_read(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let Some(session_id) = opt_str(args, "session_id") else {
        return ToolOutcome::err("missing required field: session_id", scope.project().map(str::to_string));
    };
    let query = opt_str(args, "query").map(|s| s.to_lowercase());
    let offset = opt_usize(args, "offset", 0);
    let limit = opt_usize(args, "limit", 100).clamp(1, 500);
    let include_private = opt_bool(args, "include_private", false);

    let (mut session, total_matching, mut page) = match query {
        None => match db.get_session_events_page(session_id, offset, limit) {
            Ok(Some((s, total, events))) => (s, total, events),
            Ok(None) => {
                return ToolOutcome::err(
                    format!("session not found: {session_id}"),
                    scope.project().map(str::to_string),
                )
            }
            Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
        },
        Some(ref q) => {
            let mut detail = match db.get_session_detail(session_id, 5000) {
                Ok(Some(d)) => d,
                Ok(None) => {
                    return ToolOutcome::err(
                        format!("session not found: {session_id}"),
                        scope.project().map(str::to_string),
                    )
                }
                Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
            };
            // Check scope/privacy before redacting events.
            if let Some(pinned) = scope.project() {
                if detail.session.project != pinned {
                    return ToolOutcome::err(
                        format!("session `{session_id}` belongs to `{}`, outside scoped project `{pinned}`", detail.session.project),
                        Some(pinned.to_string()),
                    );
                }
            }
            if detail.session.is_private && !include_private {
                return ToolOutcome::err(
                    format!("session `{session_id}` is marked private (pass include_private=true to read)"),
                    Some(detail.session.project.clone()),
                );
            }
            // Redact before filtering so query substrings cannot probe raw secrets.
            let mut matched = Vec::new();
            for mut ev in detail.events {
                redact_in_place(&mut ev.title);
                redact_in_place(&mut ev.content);
                redact_in_place(&mut ev.raw_tool_summary);
                if ev.content.to_lowercase().contains(q)
                    || ev.raw_tool_summary.to_lowercase().contains(q)
                {
                    matched.push(ev);
                }
            }
            let total = matched.len();
            let page: Vec<_> = matched.into_iter().skip(offset).take(limit).collect();
            redact_in_place(&mut detail.session.title);
            redact_in_place(&mut detail.session.summary);
            let returned = page.len();
            let proj = Some(detail.session.project.clone());
            let payload = json!({
                "session": detail.session,
                "total_matching_events": total,
                "offset": offset,
                "limit": limit,
                "returned": returned,
                "events": page,
            });
            return ToolOutcome::ok(payload, proj, format!("session={session_id} returned={returned}/{total}"));
        }
    };

    if let Some(pinned) = scope.project() {
        if session.project != pinned {
            return ToolOutcome::err(
                format!("session `{session_id}` belongs to `{}`, outside scoped project `{pinned}`", session.project),
                Some(pinned.to_string()),
            );
        }
    }
    if session.is_private && !include_private {
        return ToolOutcome::err(
            format!("session `{session_id}` is marked private (pass include_private=true to read)"),
            Some(session.project.clone()),
        );
    }

    redact_in_place(&mut session.title);
    redact_in_place(&mut session.summary);
    for ev in &mut page {
        redact_in_place(&mut ev.title);
        redact_in_place(&mut ev.content);
        redact_in_place(&mut ev.raw_tool_summary);
    }

    let returned = page.len();
    let proj = Some(session.project.clone());
    let payload = json!({
        "session": session,
        "total_matching_events": total_matching,
        "offset": offset,
        "limit": limit,
        "returned": returned,
        "events": page,
    });
    ToolOutcome::ok(payload, proj, format!("session={session_id} returned={returned}/{total_matching}"))
}

fn tool_handoff(db: &MemoryDb, home: &MemoryHome, scope: &McpScope, args: &Value) -> ToolOutcome {
    let project = match resolve_required_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    if let McpScope::Project(pinned) = scope {
        if project != *pinned {
            return ToolOutcome::err(
                format!("project-scoped MCP server is pinned to `{pinned}`; cannot hand off `{project}`"),
                Some(pinned.clone()),
            );
        }
        if let Some(repo_arg) = opt_str(args, "write_repo_file") {
            if let Err(e) = validate_handoff_repo_dir(db, pinned, repo_arg) {
                return ToolOutcome::err(e, Some(pinned.clone()));
            }
        }
    }
    let Some(target_agent) = opt_str(args, "target_agent") else {
        return ToolOutcome::err("missing required field: target_agent", Some(project));
    };
    let req = HandoffDraftRequest {
        project: project.clone(),
        title: opt_str(args, "title").map(str::to_string),
        target_agent: target_agent.to_string(),
        session_ids: opt_str_vec(args, "session_ids"),
        event_ids: opt_i64_vec(args, "event_ids"),
        memory_ids: opt_str_vec(args, "memory_ids"),
        next_steps: opt_str(args, "next_steps").map(str::to_string),
        include_open_questions: opt_bool(args, "include_open_questions", true),
    };
    let draft = match build_handoff_draft(db, &req) {
        Ok(d) => d,
        Err(e) => return ToolOutcome::err(e.to_string(), Some(project)),
    };

    let should_save = opt_bool(args, "save", false);
    if should_save {
        let save_req = SaveHandoffRequest {
            draft,
            set_active_next: opt_bool(args, "set_active_next", false),
            write_repo_file: opt_str(args, "write_repo_file").map(str::to_string),
        };
        match save_handoff(db, home, &save_req) {
            Ok(rec) => ToolOutcome::ok(
                json!({ "saved": true, "handoff": rec }),
                Some(project),
                format!("saved handoff id={} active={}", rec.id, rec.is_active_next),
            ),
            Err(e) => ToolOutcome::err(e.to_string(), Some(project)),
        }
    } else {
        let summary = format!(
            "draft target={target_agent} tokens={} redacted={}",
            draft.token_estimate, draft.redacted_count
        );
        ToolOutcome::ok(json!({ "saved": false, "draft": draft }), Some(project), summary)
    }
}

fn tool_get_project_context(
    db: &MemoryDb,
    home: &MemoryHome,
    scope: &McpScope,
    args: &Value,
) -> ToolOutcome {
    let project = match resolve_required_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    let default_budget = home
        .load_config()
        .map(|c| c.ui.context_token_budget)
        .unwrap_or(4000);
    let budget = opt_usize(args, "budget_tokens", default_budget).clamp(200, 100_000);
    let include_cold = opt_bool(args, "include_cold", false);
    let cwd = opt_str(args, "cwd").map(Path::new);
    match get_project_context_for_cwd(db, &project, budget, include_cold, cwd) {
        Ok(mut ctx) => {
            for g in &mut ctx.global_preferences {
                redact_in_place(&mut g.title);
                redact_in_place(&mut g.summary);
                redact_in_place(&mut g.body);
            }
            if let Some(ref mut l0) = ctx.l0_summary {
                redact_in_place(&mut l0.title);
                redact_in_place(&mut l0.summary);
                redact_in_place(&mut l0.body);
            }
            if let Some(ref mut ho) = ctx.active_handoff {
                redact_in_place(&mut ho.title);
                redact_in_place(&mut ho.content_md);
            }
            for c in &mut ctx.l1_cards {
                redact_in_place(&mut c.title);
                redact_in_place(&mut c.summary);
                redact_in_place(&mut c.body);
            }
            for c in &mut ctx.cold_card_titles {
                c.title = redact_secrets(&c.title);
            }
            let summary = format!(
                "project={} tokens={}/{} l1={} pending={} conflicts={}",
                ctx.project,
                ctx.total_tokens,
                ctx.budget_tokens,
                ctx.l1_cards.len(),
                ctx.pending_count,
                ctx.conflict_count
            );
            ToolOutcome::ok(
                serde_json::to_value(&ctx).unwrap_or(Value::Null),
                Some(project),
                summary,
            )
        }
        Err(e) => ToolOutcome::err(e.to_string(), Some(project)),
    }
}

fn tool_propose_project_memory(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let Some(title) = opt_str(args, "title") else {
        return ToolOutcome::err("missing required field: title", scope.project().map(str::to_string));
    };
    let Some(body) = opt_str(args, "body") else {
        return ToolOutcome::err("missing required field: body", scope.project().map(str::to_string));
    };
    let mem_scope = opt_str(args, "scope").unwrap_or("project");
    let project = if mem_scope.eq_ignore_ascii_case("global") {
        String::new()
    } else {
        match resolve_required_project(scope, opt_str(args, "project")) {
            Ok(p) => p,
            Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
        }
    };
    let anchors = resolve_mcp_anchors(db, &project, args, title, body);
    let input = MemoryInput {
        id: None,
        scope: mem_scope.to_string(),
        project: project.clone(),
        tier: opt_str(args, "tier").unwrap_or("l1").to_string(),
        kind: opt_str(args, "kind").unwrap_or("decision").to_string(),
        title: title.to_string(),
        summary: opt_str(args, "summary").unwrap_or("").to_string(),
        body: body.to_string(),
        status: None,
        auto_load: opt_bool(args, "auto_load", true),
        source_session_id: opt_str(args, "source_session_id").map(str::to_string),
        source_event_id: args.get("source_event_id").and_then(Value::as_i64),
        source_agent: opt_str(args, "source_agent").map(str::to_string),
        anchors,
        superseded_by_id: None,
    };
    let proj_opt = if project.is_empty() { None } else { Some(project) };
    match propose_memory(db, &input) {
        Ok(rec) => ToolOutcome::ok(
            serde_json::to_value(&rec).unwrap_or(Value::Null),
            proj_opt,
            format!("proposed id={} status={}", rec.id, rec.status),
        ),
        Err(e) => ToolOutcome::err(e.to_string(), proj_opt),
    }
}

fn resolve_mcp_anchors(
    db: &MemoryDb,
    project: &str,
    args: &Value,
    title: &str,
    body: &str,
) -> Vec<MemoryAnchor> {
    let explicit: Vec<MemoryAnchor> = args
        .get("anchors")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| match v {
                    Value::String(s) => parse_anchor_spec(s),
                    Value::Object(map) => {
                        let path = map
                            .get("path")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())?;
                        let symbol = map
                            .get("symbol")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        Some(MemoryAnchor {
                            path: path.to_string(),
                            symbol,
                        })
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let cwd_path = opt_str(args, "cwd")
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| {
            if project.trim().is_empty() {
                return None;
            }
            db.conn()
                .query_row(
                    "SELECT project_path FROM sessions
                     WHERE project = ?1 AND project_path != ''
                     ORDER BY last_ts_epoch DESC LIMIT 1",
                    [project.trim()],
                    |row| row.get::<_, String>(0),
                )
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.exists())
        });
    let Some(root) = cwd_path.as_deref().and_then(find_git_worktree_root) else {
        return Vec::new();
    };
    ground_anchors(&root, &explicit, &format!("{title}\n{body}"))
}

fn tool_l0_read(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let project = match resolve_required_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    match read_l0(db, &project) {
        Ok(rec) => {
            let found = rec.is_some();
            ToolOutcome::ok(
                json!({ "project": project, "l0": rec }),
                Some(project),
                format!("l0 found={found}"),
            )
        }
        Err(e) => ToolOutcome::err(e.to_string(), Some(project)),
    }
}

fn tool_l0_write(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let project = match resolve_required_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    let Some(body) = opt_str(args, "body") else {
        return ToolOutcome::err("missing required field: body", Some(project));
    };
    match write_l0(db, &project, body, opt_str(args, "source_agent")) {
        Ok(rec) => ToolOutcome::ok(
            serde_json::to_value(&rec).unwrap_or(Value::Null),
            Some(project),
            format!("wrote l0 id={} tokens={}", rec.id, rec.token_estimate),
        ),
        Err(e) => ToolOutcome::err(e.to_string(), Some(project)),
    }
}

fn tool_l0_invalidate(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    if let Some(mem_id) = opt_str(args, "memory_id") {
        let existing = match get_memory(db, mem_id) {
            Ok(Some(m)) => m,
            Ok(None) => return ToolOutcome::err(format!("memory not found: {mem_id}"), scope.project().map(str::to_string)),
            Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
        };
        if let Some(pinned) = scope.project() {
            if existing.project != pinned {
                return ToolOutcome::err(
                    format!("memory `{mem_id}` is outside scoped project `{pinned}`"),
                    Some(pinned.to_string()),
                );
            }
        }
        return match invalidate_memory(db, mem_id) {
            Ok(rec) => ToolOutcome::ok(
                serde_json::to_value(&rec).unwrap_or(Value::Null),
                if rec.project.is_empty() { None } else { Some(rec.project.clone()) },
                format!("invalidated l0 id={}", rec.id),
            ),
            Err(e) => ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
        };
    }

    let project = match resolve_required_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    match read_l0(db, &project) {
        Ok(Some(rec)) => match invalidate_memory(db, &rec.id) {
            Ok(updated) => ToolOutcome::ok(
                serde_json::to_value(&updated).unwrap_or(Value::Null),
                Some(project),
                format!("invalidated l0 id={}", updated.id),
            ),
            Err(e) => ToolOutcome::err(e.to_string(), Some(project)),
        },
        Ok(None) => ToolOutcome::ok(
            json!({ "project": project, "invalidated": false, "reason": "no active L0 brief" }),
            Some(project),
            "no active l0 to invalidate",
        ),
        Err(e) => ToolOutcome::err(e.to_string(), Some(project)),
    }
}

fn tool_l1_read(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    if let Some(mem_id) = opt_str(args, "memory_id") {
        return match get_memory(db, mem_id) {
            Ok(Some(rec)) => {
                if let Some(pinned) = scope.project() {
                    if rec.scope == "project" && rec.project != pinned {
                        return ToolOutcome::err(
                            format!("memory `{mem_id}` is outside scoped project `{pinned}`"),
                            Some(pinned.to_string()),
                        );
                    }
                }
                let proj = if rec.project.is_empty() { None } else { Some(rec.project.clone()) };
                ToolOutcome::ok(
                    json!({ "card": rec }),
                    proj,
                    format!("l1 read id={mem_id}"),
                )
            }
            Ok(None) => ToolOutcome::err(format!("memory not found: {mem_id}"), scope.project().map(str::to_string)),
            Err(e) => ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
        };
    }

    let mem_scope = opt_str(args, "scope");
    let project = if mem_scope == Some("global") {
        None
    } else {
        match resolve_optional_project(scope, opt_str(args, "project")) {
            Ok(p) => p,
            Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
        }
    };
    let status = opt_str(args, "status").or(Some("active"));
    match list_memories(db, mem_scope, project.as_deref(), Some("l1"), status) {
        Ok(cards) => {
            let count = cards.len();
            ToolOutcome::ok(
                json!({ "project": project, "count": count, "cards": cards }),
                project,
                format!("l1 cards={count}"),
            )
        }
        Err(e) => ToolOutcome::err(e.to_string(), project),
    }
}

fn tool_l1_write(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let Some(title) = opt_str(args, "title") else {
        return ToolOutcome::err("missing required field: title", scope.project().map(str::to_string));
    };
    let Some(body) = opt_str(args, "body") else {
        return ToolOutcome::err("missing required field: body", scope.project().map(str::to_string));
    };
    let mem_scope = opt_str(args, "scope").unwrap_or("project");
    let is_global = mem_scope.eq_ignore_ascii_case("global");
    let kind = opt_str(args, "kind").unwrap_or("decision");
    let explicit_id = opt_str(args, "id").map(str::to_string);
    let project = if is_global {
        if let McpScope::Project(pinned) = scope {
            if !kind.eq_ignore_ascii_case("preference") {
                return ToolOutcome::err(
                    format!(
                        "project-scoped MCP server (pinned to `{pinned}`) only allows global writes with kind=\"preference\""
                    ),
                    Some(pinned.clone()),
                );
            }
            if explicit_id.is_some() {
                return ToolOutcome::err(
                    format!(
                        "project-scoped MCP server (pinned to `{pinned}`) cannot overwrite an existing global memory by id; omit `id` to create a new global preference"
                    ),
                    Some(pinned.clone()),
                );
            }
        }
        String::new()
    } else {
        let proj = match resolve_required_project(scope, opt_str(args, "project")) {
            Ok(p) => p,
            Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
        };
        if let (McpScope::Project(pinned), Some(ref existing_id)) = (scope, &explicit_id) {
            match get_memory(db, existing_id) {
                Ok(Some(existing))
                    if existing.scope != "project"
                        || existing.project != *pinned
                        || existing.tier != "l1" =>
                {
                    return ToolOutcome::err(
                        format!(
                            "cannot overwrite memory `{existing_id}`: outside scoped project `{pinned}` L1 ownership ({}/{}/{})",
                            existing.scope, existing.project, existing.tier
                        ),
                        Some(pinned.clone()),
                    );
                }
                Ok(_) => {}
                Err(e) => return ToolOutcome::err(e.to_string(), Some(pinned.clone())),
            }
        }
        proj
    };
    let anchors = resolve_mcp_anchors(db, &project, args, title, body);
    let input = MemoryInput {
        id: explicit_id,
        scope: mem_scope.to_string(),
        project: project.clone(),
        tier: "l1".to_string(),
        kind: kind.to_string(),
        title: title.to_string(),
        summary: opt_str(args, "summary").unwrap_or("").to_string(),
        body: body.to_string(),
        status: Some(opt_str(args, "status").unwrap_or("active").to_string()),
        auto_load: opt_bool(args, "auto_load", true),
        source_session_id: opt_str(args, "source_session_id").map(str::to_string),
        source_event_id: args.get("source_event_id").and_then(Value::as_i64),
        source_agent: opt_str(args, "source_agent").map(str::to_string),
        anchors,
        superseded_by_id: None,
    };
    let proj_opt = if project.is_empty() { None } else { Some(project) };
    match upsert_memory(db, &input) {
        Ok(rec) => {
            let similar = find_similar_memories(
                db,
                &rec.scope,
                &rec.project,
                &rec.tier,
                &rec.title,
                Some(&rec.id),
                5,
            )
            .unwrap_or_default();
            let mut payload = serde_json::to_value(&rec).unwrap_or(Value::Null);
            if let Some(obj) = payload.as_object_mut() {
                obj.insert(
                    "similar_cards".to_string(),
                    serde_json::to_value(&similar).unwrap_or_else(|_| json!([])),
                );
            }
            ToolOutcome::ok(
                payload,
                proj_opt,
                format!(
                    "wrote l1 id={} status={} similar={}",
                    rec.id,
                    rec.status,
                    similar.len()
                ),
            )
        }
        Err(e) => ToolOutcome::err(e.to_string(), proj_opt),
    }
}

fn tool_transfer_native(
    db: &MemoryDb,
    home: &MemoryHome,
    scope: &McpScope,
    targets: &TargetRoots,
    args: &Value,
) -> ToolOutcome {
    let Some(session_id) = opt_str(args, "session_id") else {
        return ToolOutcome::err("missing required field: session_id", scope.project().map(str::to_string));
    };
    let Some(target_agent) = opt_str(args, "target_agent") else {
        return ToolOutcome::err("missing required field: target_agent", scope.project().map(str::to_string));
    };
    let detail = match db.get_session_detail(session_id, 5000) {
        Ok(Some(d)) => d,
        Ok(None) => {
            return ToolOutcome::err(
                format!("session not found: {session_id}"),
                scope.project().map(str::to_string),
            )
        }
        Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    };
    if let Some(pinned) = scope.project() {
        if detail.session.project != pinned {
            return ToolOutcome::err(
                format!("session `{session_id}` belongs to `{}`, outside scoped project `{pinned}`", detail.session.project),
                Some(pinned.to_string()),
            );
        }
    }

    let selected_ids: Option<Vec<i64>> = args
        .get("selected_event_ids")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
        .filter(|v: &Vec<i64>| !v.is_empty());
    let force_new = opt_bool(args, "force_new", false);
    let allow_experimental = opt_bool(args, "allow_experimental", false);
    let dry_run = opt_bool(args, "dry_run", true);
    let proj = Some(detail.session.project.clone());

    if dry_run {
        let mut events_to_write = 0usize;
        let mut secrets_redacted = 0usize;
        for ev in &detail.events {
            if let Some(ref ids) = selected_ids {
                if !ids.contains(&ev.id) {
                    continue;
                }
            }
            if !matches!(ev.role.as_str(), "user" | "assistant" | "summary") {
                continue;
            }
            let (_, cnt) = redact_with_count(&ev.content);
            secrets_redacted += cnt;
            events_to_write += 1;
        }
        let target_norm = target_agent.to_ascii_lowercase();
        let (support, preview_path, warning) = preview_target_path(
            targets,
            &target_norm,
            &detail.session.project,
            &detail.session.project_path,
        );
        let payload = json!({
            "dry_run": true,
            "source_session_id": session_id,
            "target_agent": target_norm,
            "support": support,
            "preview_target_path": preview_path,
            "events_to_write": events_to_write,
            "secrets_redacted": secrets_redacted,
            "force_new": force_new,
            "allow_experimental": allow_experimental,
            "warning": warning,
            "note": "Dry run only. Set dry_run=false to execute backup + redacted native migration.",
        });
        return ToolOutcome::ok(
            payload,
            proj,
            format!("dry_run target={target_norm} events={events_to_write} redacted={secrets_redacted}"),
        );
    }

    let req = MigrationRequest {
        session_id: session_id.to_string(),
        target_agent: target_agent.to_string(),
        selected_event_ids: selected_ids,
        force_new,
        allow_experimental,
    };
    match migrate_session_native(db, home, targets, &req) {
        Ok(res) => ToolOutcome::ok(
            serde_json::to_value(&res).unwrap_or(Value::Null),
            proj,
            format!(
                "migrated target={} events={} redacted={} reused={}",
                res.target_agent, res.events_written, res.secrets_redacted, res.reused
            ),
        ),
        Err(e) => ToolOutcome::err(e.to_string(), proj),
    }
}

fn preview_target_path(
    targets: &TargetRoots,
    target: &str,
    project: &str,
    project_path: &str,
) -> (MigrationSupport, String, Option<String>) {
    target_migration_support(targets, target, project, project_path)
}

fn tool_distill_project(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let proj = match resolve_optional_project(scope, opt_str(args, "project")) {
        Ok(Some(p)) => p,
        Ok(None) => return ToolOutcome::err("project is required in archive mode", None),
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    let auto_approve = opt_bool(args, "auto_approve", false);
    match distill_project_memories(db, &proj, auto_approve) {
        Ok(report) => ToolOutcome::ok(
            json!(report),
            Some(proj),
            format!(
                "brief_created={}, candidates_created={}, skipped={}",
                report.brief_created, report.candidates_created, report.candidates_skipped
            ),
        ),
        Err(e) => ToolOutcome::err(e.to_string(), Some(proj)),
    }
}

fn tool_list_native_memories(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let proj = match resolve_optional_project(scope, opt_str(args, "project")) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::err(e, scope.project().map(str::to_string)),
    };
    let include_global = opt_bool(args, "include_global", true);
    let agent = opt_str(args, "agent");
    let include_dismissed = opt_bool(args, "include_dismissed", false);

    let mut items = match proj.as_deref() {
        Some(p) => match list_native_memories(db, Some("project"), Some(p), agent, include_dismissed) {
            Ok(v) => v,
            Err(e) => return ToolOutcome::err(e.to_string(), proj),
        },
        None => match list_native_memories(db, Some("project"), None, agent, include_dismissed) {
            Ok(v) => v,
            Err(e) => return ToolOutcome::err(e.to_string(), proj),
        },
    };
    if include_global {
        match list_native_memories(db, Some("global"), None, agent, include_dismissed) {
            Ok(mut g) => items.append(&mut g),
            Err(e) => return ToolOutcome::err(e.to_string(), proj),
        }
    }
    let count = items.len();
    ToolOutcome::ok(
        json!({
            "project": proj,
            "count": count,
            "items": items,
        }),
        proj,
        format!("native_memories={count}"),
    )
}

fn tool_adopt_native_memory(db: &MemoryDb, scope: &McpScope, args: &Value) -> ToolOutcome {
    let Some(native_id) = opt_str(args, "native_id") else {
        return ToolOutcome::err("native_id is required", scope.project().map(str::to_string));
    };
    let auto_load = opt_bool(args, "auto_load", true);
    let existing = match get_native_memory(db, native_id) {
        Ok(Some(rec)) => rec,
        Ok(None) => {
            return ToolOutcome::err(
                format!("native memory not found: {native_id}"),
                scope.project().map(str::to_string),
            )
        }
        Err(e) => return ToolOutcome::err(e.to_string(), scope.project().map(str::to_string)),
    };

    if let McpScope::Project(pinned) = scope {
        if existing.scope == "project" && existing.project != *pinned {
            return ToolOutcome::err(
                format!(
                    "native memory `{native_id}` belongs to `{}`; outside scoped project `{pinned}`",
                    existing.project
                ),
                Some(pinned.clone()),
            );
        }
    }

    let trace_proj = if existing.scope == "project" {
        Some(existing.project.clone())
    } else {
        scope.project().map(str::to_string)
    };
    match adopt_native_memory(db, native_id, auto_load) {
        Ok(rec) => ToolOutcome::ok(
            json!(rec),
            trace_proj,
            format!("adopted {} -> {}", native_id, rec.id),
        ),
        Err(e) => ToolOutcome::err(e.to_string(), trace_proj),
    }
}
