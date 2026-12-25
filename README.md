# memory-recall

Cross-agent local conversation archive, curated project memory, and session handoff workbench built in pure Rust (zero Node runtime).

纯 Rust 跨 Agent 本地对话记忆与接力工作台：统一索引 **Claude Code / Codex CLI / DSH / OpenCode / Antigravity / ZCode** 历史会话，支持中文+英文 BM25 全文检索、安全跨 Agent 迁移/精选交接、项目级记忆治理，以及原生 macOS 桌面应用、CLI (`mrecall`) 和 stdio MCP Server。

---

## Architecture / 架构

Three-tier memory engine under a human-centered cross-agent workflow:

| Layer | Role | Storage |
| --- | --- | --- |
| **L0 (Hot Brief)** | Concise auto-loaded project brief & active status | `memories` (`tier = 'l0'`) |
| **L1 (Curated Cards & Handoffs)** | Confirmed decisions, global preferences, conflict-checked proposals, active handoffs, `.ai-memory/` Markdown export | `memories` (`tier = 'l1'`), `handoffs` |
| **L2 (Full Archive)** | Incremental watermarked conversation events with CJK+EN FTS5 BM25 index | `events`, `events_fts`, `sessions`, `watermarks` |

Workspace crates:
- `crates/memory-core`: SQLite/WAL storage, CJK+EN bigram tokenizer, secret redaction, read-only SQL executor, 6 built-in adapters + generic import, native migration, handoff builder, conflict detection, Markdown sync, connect/diff/hooks engine.
- `crates/memory-mcp`: Stdio JSON-RPC 2.0 MCP server (newline-delimited & `Content-Length` framing, 14 tools, 4 resources, `mcp_traces` audit log).
- `crates/memory-cli`: `mrecall` CLI wrapping `memory-core` and `memory-mcp`.
- `crates/memory-gui`: Native macOS desktop app (`memory-recall-app`) built with `gpui-kit = "1.1.0"`.

---

## Requirements & Build / 构建

Pinned to stable Rust **`1.101.0`** via [`rust-toolchain.toml`](rust-toolchain.toml) (required by `gpui-kit = "1.1.0"`).

```bash
# Build CLI (includes MCP server)
cargo build --bin mrecall

# Build Desktop App
cargo build --bin memory-recall-app
```

Default storage directory: `~/.memory-recall/` (override with `MEMORY_RECALL_HOME` or `--home <path>`).

---

## CLI (`mrecall`)

Global flags: `--home <path>`, `--project <path-or-name>`, `--json`.

```bash
# Discover & sync local agent histories
mrecall discover
mrecall sync
mrecall watch --debounce-ms 800

# Progressive retrieval
mrecall --project . context --budget 4000
mrecall --project . search "中文检索 bm25" --limit 10
mrecall describe
mrecall sql "SELECT session_id, source, title FROM sessions LIMIT 10"
mrecall session list --starred
mrecall session <session_id> --query "keyword"

# Register / import / capture
mrecall register --name team-logs --path ./logs --format jsonl --sync
mrecall import ./history.jsonl --source generic
mrecall --project . save --content "Key finding from debugging"

# Project memory curation & Markdown export
mrecall --project . memory list
mrecall --project . memory l0-write --body "Concise project brief"
mrecall --project . memory propose --title "Tokenizer" --body "Use CJK bigrams" --auto-load
mrecall memory approve <id>
mrecall memory resolve <id> --action merge --merged-body "..."
mrecall --project . sync-md --repo .

# Cross-agent handoff & native migration (dry-run by default)
mrecall --project . handoff --target codex --sessions <id1> --next-steps "Add tests" --save --active --write-repo .
mrecall transfer <session_id> --to claude            # dry-run preview
mrecall transfer <session_id> --to claude --execute  # backup + redact + write
```

---

## MCP Integration / MCP 接入

Run `mrecall mcp` in **full-archive** mode or pin it to one repository in **project-scoped** mode:

```bash
# Full-archive mode
mrecall mcp

# Project-scoped mode (recommended per repo)
mrecall --project /path/to/repo mcp
```

Preview and apply configs safely with backup + unified diff:

```bash
mrecall connect detect
mrecall connect diff --agent claude --scope project --project-dir /path/to/repo
mrecall connect apply --agent claude --scope project --project-dir /path/to/repo
mrecall connect test-mcp
```

**14 Tools:**
`memory_describe`, `memory_search`, `memory_sql_query`, `memory_overview`, `memory_session_read`, `memory_handoff`, `get_project_context`, `propose_project_memory`, `memory_l0_read`, `memory_l0_write`, `memory_l0_invalidate`, `memory_l1_read`, `memory_l1_write`, `memory_transfer_native` (defaults to `dry_run: true`).

**4 Resources:**
`memory://projects`, `memory://project/{name}/context`, `memory://project/{name}/handoff`, `memory://l0/hot`.

Every `tools/call` invocation is audited in `mcp_traces` (tool name, scoped project, redacted args summary, latency ms, ok/error).

---

## Skill & Hooks / Skill 与生命周期 Hooks

Install the zero-Node Agent Skill ([`skills/memory-recall/SKILL.md`](skills/memory-recall/SKILL.md)):

```bash
mrecall connect install-skill --agent claude
```

Install lifecycle hooks (`claude`, `codex`, `zcode`, or `all`) **without clobbering existing hooks**:

```bash
mrecall install-hooks --agent claude
mrecall connect hooks list
mrecall install-hooks --agent claude --disable
```

Hook handlers (`mrecall hook session-start`, `stop`, `compact`) gracefully tolerate empty or malformed JSON on stdin.

---

## Safety & Privacy / 安全与隐私

- **Automatic secret redaction** on memory writes, handoffs, Markdown exports, native migrations, and MCP trace logs (PEM keys, Bearer tokens, `sk-`, `ghp_`/`github_pat_`, `AKIA`, `api_key=`, `token=`, `password=`, `密码：`).
- **Backup before overwrite**: every config patch, hook edit, skill install, `.ai-memory/` export, and native migration backs up the previous file into `<home>/backups/`.
- **Atomic writes**: sibling temp file + rename.
- **Read-only SQL guard**: `SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only = ON`, `stmt.readonly()`, comment/literal stripping, multi-statement and write/ATTACH/PRAGMA blocking, 5s timeout, 200 default / 1000 max row cap.
- **Dry-run by default** for `transfer` / `memory_transfer_native`.
- **Privacy controls**: per-session `is_private` exclusion (`--private`) and global `privacy_paused` toggle.

---

## Testing / 测试

All tests run against isolated `TempDir` directories (`MEMORY_RECALL_HOME` / `HOME`) and never touch real user configs or histories.

```bash
cargo test -p memory-core -p memory-mcp -p memory-cli
```
