<p align="center"><img src="packaging/assets/icon.png" width="84" alt="Memory Recall" /></p>

<h1 align="center">Memory Recall</h1>

<p align="center">
  <b>Local-first cross-Agent memory &amp; native session handoff — desktop app + CLI + MCP + Skill, built in Rust + GPUI.</b>
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.101-F74C00?logo=rust&logoColor=white" />
  <img alt="GPUI" src="https://img.shields.io/badge/UI-GPUI%20Desktop-7C5CFC" />
  <img alt="SQLite FTS5" src="https://img.shields.io/badge/SQLite-WAL%20%2B%20FTS5%20Bigram-003B57?logo=sqlite&logoColor=white" />
  <img alt="MCP" src="https://img.shields.io/badge/MCP-stdio%20JSON--RPC%202.0-111827" />
  <img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-4B5563" />
  <img alt="Local-First" src="https://img.shields.io/badge/privacy-100%25%20Local--First-16A34A" />
  <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-2563EB" />
</p>

<p align="center"><b>English</b> | <a href="README-zh.md">简体中文</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/overview-en-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/overview-en-light.png" />
    <img src="assets/screenshots/overview-en-dark.png" alt="Memory Recall — Live Memory Flow Overview" width="100%" />
  </picture>
</p>

---

## Why Memory Recall?

Modern developers bounce across **15 local coding agents** — including **Claude Code**, **Codex CLI**, **Cursor**, **Gemini CLI**, **WorkBuddy**, **OpenCode**, **Antigravity**, **DeepSeek Harness (DSH)**, **ZCode**, **Hermes**, **Pi CLI**, **oh-my-pi**, **Qwen Work**, **Trae CN**, and **Grok Bot** — yet every agent traps your engineering history in an isolated local silo.

- **Context vanishes when you switch agents.** Two hours of root-cause analysis in Claude Code disappears the moment you open Codex CLI or OpenCode in the same repo.
- **You repeat the same project rules every week.** Architectural constraints, build quirks, and *"we already tried X and it broke Y"* lessons get re-explained from scratch in session after session.
- **Token limits & rate caps kill momentum mid-flight.** When a long session hits a context wall or quota limit, hand-writing a summary prompt loses crucial state and breaks flow.

**Memory Recall** unifies every local coding agent's history into a single private archive (`~/.memory-recall`), distills an always-ready project brief within a strict token budget, and migrates live sessions directly into another agent's **native session format** so you can `--resume` without missing a beat.

---

## 3-Tier Memory Architecture (`L0` / `L1` / `L2`)

Inspired by Hatchery's [*The Bitter Lesson for Agent Memory*](https://hatchery.build/blog/the-bitter-lesson-for-agent-memory): instead of brittle RAG pipelines that stuff noisy chunks into every prompt, give agents a **0-hop hot brief**, a **1-hop distilled index**, and an **immutable searchable log** — and let them pull deeper detail only when needed.

```mermaid
flowchart LR
    Agents["15 Local Coding Agents<br/>Claude Code · Codex · Cursor · Gemini CLI · WorkBuddy<br/>OpenCode · Antigravity · DSH · ZCode · Hermes · Pi/omp · Qwen · Trae · Grok"] -->|"Incremental watermark sync"| L2

    subgraph Store["~/.memory-recall/memory.db (100% Local)"]
        L2["L2 · Immutable Event Log<br/>SQLite WAL + CJK/EN FTS5 Bigram"]
        L1["L1 · Distilled Memory Index<br/>Decisions · Handoffs · Native Agent Memories"]
        L0["L0 · Hot Context<br/>Token-budgeted Project Brief"]
        L2 -->|"distill / AI organize"| L1
        L1 -->|"synthesize & promote"| L0
    end

    L0 -->|"0-hop · Auto-loaded on start"| Target["Active Agent Session"]
    L1 -->|"1-hop · On-demand recall"| Target
    L2 -->|"BM25 search / session read"| Target
```

| Tier | Role | Access Pattern | Backing Store |
| --- | --- | --- | --- |
| **L0 · Hot Context** | Concise per-project brief + global preferences + active handoff, strictly trimmed to a token budget | **0-hop**: injected automatically at session start (Hook, MCP resource, or `mrecall context --budget`) | `memories` (`tier = 'l0'`) |
| **L1 · Distilled Memory Index** | Confirmed decisions, preferences, conflict-checked proposals, saved handoffs, and read-only native memories ingested across agents | **1-hop**: queried on demand via MCP tools (`memory_l1_read`, `get_project_context`) or `mrecall memory` | `memories` (`tier = 'l1'`), `handoffs`, `native_memories` |
| **L2 · Immutable Event Log** | Complete turn-by-turn conversation archive synced via incremental watermarks, indexed with CJK + English BM25 full-text search | **Deep lookup**: `mrecall search`, `memory_search`, `memory_session_read`, or guarded read-only SQL | `events`, `events_fts`, `sessions`, `watermarks` |

---

## Supported Coding Agents

| Coding Agent | Incremental Sync | Native Session Handoff (`--resume`) | MCP / Hook Wiring | Native Memory Ingestion |
| --- | :---: | --- | --- | :---: |
| **Claude Code** | ✅ | ✅ `claude --resume <id>` | ✅ MCP + Hooks + Skill | ✅ |
| **Codex CLI** | ✅ (incl. `archived_sessions` & `.zst`) | ✅ `codex resume <id>` | ✅ MCP + Hooks + Skill | ✅ |
| **OpenCode** | ✅ (SQLite + legacy `storage/`) | ✅ `opencode --session <id>` (backed-up SQLite write) | ✅ MCP + Skill | ✅ |
| **Antigravity** | ✅ (Orca + standalone `brain/`) | 🧪 Portable transcript (`--allow-experimental`) | ✅ MCP + Hooks + Skill | ✅ |
| **DeepSeek Harness (DSH)** | ✅ (`.jsonl.zstd` + `.jsonl`) | ✅ `dsh --resume <id>` | ✅ MCP (JSON / `cordis.patch.yml`) + Hooks (desktop/tui) + Skill | ✅ |
| **ZCode** | ✅ (parts + generic SQLite) | ✅ `zcode --resume <id>` (when local app detected) | ✅ MCP + Hooks + Skill | ✅ |
| **Cursor** | ✅ (read-only `state.vscdb`) | ✅ Composer write-back (when workspace DB found) | ✅ MCP + Skill | ✅ (`rules/*.md(c)`) |
| **Gemini CLI** | ✅ (`session-*.json(l)`) | ✅ `gemini --resume <id>` | ✅ MCP + Skill | — |
| **WorkBuddy** | ✅ (`projects/**/*.jsonl`) | ✅ JSONL + SQLite index | ✅ MCP + Skill | — |
| **Hermes** | ✅ (read-only `state.db`) | ✅ `hermes --resume <id>` (when DB found) | — (capture only) | — |
| **Pi CLI** | ✅ (active-branch JSONL) | ✅ `pi --session <path>` | ✅ MCP + Skill | — |
| **oh-my-pi (`omp`)** | ✅ (`.jsonl` / `.jsonl.gz`) | ✅ `omp --session <path>` | — (capture only) | — |
| **Qwen Work** | ✅ (SQLite / JSONL / JSON) | ✅ SQLite / JSONL write-back | — (capture only) | — |
| **Trae CN** | ✅ (opt-in Hook + manual `.md`) | 📝 Handoff draft | ✅ Capture Hooks (`hooks.json`) | — |
| **Grok Bot** | ✅ (exported `.json`) | 📝 Handoff draft | — (capture only) | — |

> **Using another agent?** Run `mrecall discover --needle "<unique phrase>"` to locate unknown JSON/JSONL logs on disk and attach them via `mrecall register` or `mrecall import`.

---

## Key Features

### Mica Quiet Native Desktop App (Rust + GPUI)
- **Frosted Light & Dark Glass**: Native *Mica Quiet* aesthetic built on `gpui-kit` with hardware-accelerated vibrancy that adapts seamlessly to macOS and Windows system appearance.
- **Bilingual UI (`English` / `简体中文`)**: Live hot-switching in Settings (with OS locale auto-detection and `--lang` override), updating core errors, desktop chrome, widgets, placeholders, and native OS tray menus instantly without restarting.
- **Real-Time Memory Flow Overview**: Upgraded **Aurora Starport × Phase-Change Distillation** canvas featuring official brand SVG medallions centered concentrically on the orbital arc with independent layer focus, a resting 3/4-tilted 12-layer 3D extruded M Core (1.65s 3-stage physical flip to the `L0 HOT` telemetry dial), real-data-driven dynamic L1 clusters with 14-slot asynchronous zero-gravity L2 → L1 liquid condensation & concave metaball fusion, and a smooth 56-bar L2 horizon — paired with 4 native GPU charts (7-day calls/hits/writes trend, per-agent hits, tier distribution, L2 → L1 → L0 → Agent Sankey) and a scrubbable **24h cache-hit timeline**.
- **Live Watcher Auto-Sync & Cross-View Refresh**: Startup incremental sync, debounced path-to-source watching (`sync_changed_paths`), a 45s fallback scan, and cross-view DB polling keep new agent sessions up to date automatically without manual clicks.
- **Honest Connect Health, 1-Click Batch Connect & Repair**: Validates real MCP/Hook executable paths and Codex hook prerequisites instead of assuming green status, provides a **1-Click Connect** confirmation checklist (MCP, CLI Skill, Hooks, and broken-path/Codex prerequisite repair), and surfaces 1-click repair directly from Overview and Connect Agents.
- **Background Auto-Updater**: Silently checks for updates on startup and every 6 hours, showing a compact reminder icon beside `⌘K` when a newer version is available with a release-notes modal and one-click download → SHA-256 verification → install & restart.
- **2.5D 3-Tier Cache Explorer**: Interactive layered cache strata view with per-tier drill-down to inspect, edit, approve, or roll back L0 briefs, L1 cards, and L2 source events.
- **Menu Bar / System Tray Capsule**: Lightweight frosted micro-capsule for one-glance cache readiness, hit rate, manual sync, and quick handoff without leaving your editor.

### Native Cross-Agent Session Handoff
- **True Native Format Migration**: Convert a full session (or cherry-picked turns) plus the project's active **L0 brief** directly into the native on-disk session format of **Claude Code**, **Codex CLI**, **OpenCode**, **DSH**, **ZCode**, **Cursor**, **Gemini CLI**, **WorkBuddy**, **Hermes**, **Pi CLI**, **oh-my-pi**, or **Qwen Work** (plus redacted handoff drafts for **Trae CN** and **Grok Bot**) — and launch supported resumed sessions straight in **Terminal** in one click.
- **Dual-Mode Handoff Drafts**: Prefer a clean slate? Default to a zero-LLM **Pointer Prompt** (session ID, MCP/CLI read commands, and classified origin file path) so the next agent reads original records directly, or trigger an on-demand **AI Summary Handoff** via built-in HTTP AI or local CLI (`mrecall handoff` / `.ai-memory/`).
- **Dry-Run by Default**: CLI and MCP native transfers preview target paths and event counts first; nothing writes until `--execute` (`dry_run: false`) is explicitly passed.

### Built-in Pure-Rust AI Organizer & Zero-Friction Import
- **In-Process Pure-Rust HTTP Engine**: Built on `reqwest` + `rustls-tls` + `socks` with zero Node or Python dependencies. First-class support for **OpenAI**, **Claude (Anthropic)**, **Gemini**, **DeepSeek**, **Kimi**, **Qwen**, **Zhipu**, **MiniMax**, **Ollama**, and custom OpenAI- or Anthropic-compatible gateways.
- **One-Click Preview Import**: Instantly discover and preview existing provider profiles in strict read-only mode from **`cc-switch`**, **`Magpie`**, or pasted JSON — select what you want before importing.
- **Local CLI Fallback & Zero-LLM Distillation**: No API key configured? Fall back to headless local CLI agents (`mrecall organize --agent claude|codex|opencode|dsh`) with 1-click L0 rollback (`--rollback <run_id>`), or run deterministic zero-LLM extraction (`mrecall distill`).
- **Conflict-Aware L0/L1 Evolution & Grounded Code Anchors**: Feeds active L1 cards with IDs, dates, and summaries so overturned decisions are superseded into `stale` (`superseded_by_id`) instead of co-existing as conflicting active cards, drops weak overlapping challengers, protects `rule` cards during 12-slot hot-cache LRU eviction inside the rollback snapshot, keeps `<existing_l0>` intact on incremental runs while still regrounding full runs, grounds optional repo-relative `(path, symbol)` anchors at write time (zero-LLM, max 3 per card), and catches up truncated incremental backlogs without waiting for cooldown.

### Zero-Node CLI (`mrecall`), MCP Server (`memory-mcp`), and Agent Skill
- **`mrecall` CLI**: Single self-contained Rust binary powering incremental sync, file watching, CJK + English BM25 search, memory governance (including dry-run-by-default `mrecall memory audit [--apply]` and `--anchor path[:symbol]`), native migration, and agent wiring (maintaining a stable `<MEMORY_RECALL_HOME>/bin/mrecall(.exe)` link, prioritizing `~/.gemini/config/mcp_config.json` & `~/.gemini/config/hooks.json` for Antigravity with strict protojson `injectSteps` output, auto-enabling Codex `[features] hooks = true`, and routing `session-start` into 3 context-aware profiles: 0-token clean room for subagents / `MEMORY_RECALL_CLEAN=1`, lean L0 + statelessly anchor-gated `<context_pointers>` for Git repo/worktree main sessions, and full continuity summaries for bot / non-Git companions).
- **`memory-mcp` Server**: Fast stdio JSON-RPC 2.0 server supporting both newline-delimited and `Content-Length` framing, exposing **17 tools**, **4 resources**, and full latency/call auditing in `mcp_traces`.
- **Turnkey Agent Skill ([`skills/memory-recall`](skills/memory-recall/SKILL.md))**: Teaches agents *when* to check history (*"what did we decide last week?"*, *"continue from Codex"*, or repeated bug failures) without brittle JS wrapper scripts.

### Local-First Privacy & Clean Uninstall
- **100% Local Storage**: All SQLite WAL indexes, backups, and settings live under `~/.memory-recall` (override via `$MEMORY_RECALL_HOME` or `--home`).
- **Automatic Secret Redaction**: Every memory write, handoff draft, `.ai-memory/` export, native session transfer, and MCP audit log automatically masks `Bearer` tokens, `sk-` keys, `ghp_` / `github_pat_` tokens, `AKIA` keys, `api_key=` / `token=` / `password=`, and PEM private keys.
- **Pre-Write Backups & Guarded SQL**: Every config patch, hook edit, or native DB migration snapshots the original file into `~/.memory-recall/backups/` before atomic rename; `mrecall sql` enforces `SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only = ON`.
- **1-Click Clean Uninstall Wizard**: Preview and cleanly strip MCP entries, hooks, skills, and CLI symlinks from Settings or `mrecall uninstall` — keeping your archive intact unless `--purge-data` is selected, and **never** deleting any agent's original session files.

---

## Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <img src="assets/screenshots/cache-en-light.png" alt="2.5D 3-Tier Cache Explorer" width="100%" /><br />
      <sub><b>2.5D 3-Tier Cache Explorer (L0 / L1 / L2)</b></sub>
    </td>
    <td width="50%" align="center">
      <img src="assets/screenshots/sessions-en-dark.png" alt="Sessions and Cross-Agent Handoff" width="100%" /><br />
      <sub><b>Sessions &amp; Cross-Agent Handoff</b></sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="assets/screenshots/connect-en-light.png" alt="Agent Connect Center" width="100%" /><br />
      <sub><b>Agent Connect Center (MCP / Skill / Hooks)</b></sub>
    </td>
    <td width="50%" align="center">
      <img src="assets/screenshots/settings-en-dark.png" alt="Settings and Live Language Switcher" width="100%" /><br />
      <sub><b>Settings &amp; Live Language Switcher</b></sub>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/screenshots/tray-en-dark.png" alt="Menu Bar / System Tray Micro-Capsule" width="360" /><br />
  <sub><b>Menu Bar / System Tray Micro-Capsule</b></sub>
</p>

---

## Quick Start

### 1. Launch the Desktop App

Download the latest release for macOS (`.dmg`), Windows (`-setup.exe` / `-portable.zip`), or Linux (`.deb` / `.tar.gz`) from [GitHub Releases](https://github.com/Lan-zk/memory-recall/releases) or the [CNB Mirror](https://cnb.cool/waitforit-lan/memory-recall/-/releases) (faster in mainland China), or build from source:

```bash
# macOS first launch (if ad-hoc signed build is blocked by Gatekeeper):
xattr -cr "/Applications/Memory Recall.app"

# Optional: link `mrecall` into /usr/local/bin or ~/.local/bin
bash "/Applications/Memory Recall.app/Contents/Resources/install-cli.sh"
```

### 2. `mrecall` CLI Cheatsheet

Global options: `--home <PATH>`, `-p, --project <PATH_OR_NAME>`, `--json`, `--caller <AGENT>`.

```bash
# 1. Discover & sync local agent histories
mrecall discover
mrecall sync                                   # or --source claude|codex|cursor|gemini_cli|workbuddy|opencode|antigravity|dsh|zcode|hermes|pi|omp|qwen_work|trae_cn|grok_bot
mrecall watch --debounce-ms 800                # live incremental sync watcher

# 2. Retrieve context & search history (CJK + English BM25)
mrecall --project . context --budget 4000      # 0-hop hot context within token budget
mrecall --project . search "auth token refresh" --limit 10
mrecall overview
mrecall session list
mrecall session <session_id> --query " panic " --around 2
mrecall describe
mrecall sql "SELECT source, COUNT(*) AS sessions FROM sessions GROUP BY source"

# 3. Distill, curate & organize L0 / L1 memories
mrecall --project . distill                    # deterministic zero-LLM L0/L1 extraction
mrecall --project . native-memories --sync     # index native agent memory files read-only
mrecall --project . organize --dry-run         # preview scope & token estimate
mrecall --project . organize --agent claude --days 30
mrecall --project . memory list
mrecall --project . memory l0-write --body "Rust workspace; GPUI desktop + stdio MCP"
mrecall --project . memory propose --title "FTS5 Tokenizer" --body "Use CJK bigrams" --auto-load
mrecall memory approve <id>
mrecall --project . sync-md --repo .           # export redacted cards to .ai-memory/

# 4. Cross-agent handoff & native session transfer
mrecall --project . handoff --target codex --sessions <id> --next-steps "Finish tests" --save --active
mrecall transfer <session_id> --to claude              # safe dry-run preview
mrecall transfer <session_id> --to claude --execute    # backup + redact + write native session

# 5. Telemetry & clean uninstall
mrecall cache-stats
mrecall uninstall --dry-run
```

### 3. Wire Up the MCP Server

Patch an agent's MCP config safely with unified diff preview and automatic backup:

```bash
mrecall connect detect
mrecall connect diff  --agent claude --scope project --project-dir /path/to/repo
mrecall connect apply --agent claude --scope project --project-dir /path/to/repo
mrecall connect test-mcp
```

Or add `memory-recall` directly to your MCP JSON configuration (`--project` pins the server to one repository; omit `--project` for full-archive access):

```json
{
  "mcpServers": {
    "memory-recall": {
      "command": "mrecall",
      "args": ["--project", "/path/to/repo", "mcp"]
    }
  }
}
```

> For Codex CLI (`~/.codex/config.toml`), use `[mcp_servers.memory-recall]` — or run `mrecall connect apply --agent codex`.

<details>
<summary><b>View all 17 MCP Tools &amp; 4 MCP Resources</b></summary>

**Tools (17):**
- **Context & Overview**: `get_project_context`, `memory_overview`, `memory_describe`
- **L0 / L1 Memory**: `memory_l0_read`, `memory_l0_write`, `memory_l0_invalidate`, `memory_l1_read`, `memory_l1_write`, `propose_project_memory`, `memory_distill_project`
- **Cross-Agent Native Memories**: `memory_list_native_memories`, `memory_adopt_native_memory`
- **L2 Search & Inspection**: `memory_search`, `memory_session_read`, `memory_sql_query`
- **Handoff & Native Migration**: `memory_handoff`, `memory_transfer_native` (defaults to `dry_run: true`)

**Resources (4):**
- `memory://projects`
- `memory://l0/hot`
- `memory://project/{name}/context`
- `memory://project/{name}/handoff`

</details>

### 4. Install the Agent Skill & Lifecycle Hooks

```bash
# Install SKILL.md for any skill-capable agent (claude, codex, opencode, antigravity, dsh, zcode, cursor, gemini_cli, workbuddy)
mrecall connect install-skill --agent claude

# Non-destructive lifecycle hooks (claude, codex, antigravity, zcode, trae_cn, or all; trae_cn installs UserPromptSubmit/Stop capture hooks)
mrecall install-hooks --agent claude
mrecall install-hooks --agent claude --with-prompt-recall   # optional per-prompt keyword recall

# Generate a copy-paste prompt that lets the user's own agent configure memory-recall
mrecall connect guide --agent pi
mrecall connect guide --agent generic --json
```

---

## Build from Source

The workspace pins stable Rust **`1.101.0`** via [`rust-toolchain.toml`](rust-toolchain.toml) (required by `gpui-kit = "1.1.0"`).

```bash
# Build CLI + stdio MCP binary
cargo build --release --bin mrecall

# Build GPUI native desktop app
cargo build --release --bin memory-recall-app

# Run isolated workspace test suite (never touches your real ~/.memory-recall or $HOME)
cargo test --workspace
```

### Dual-Track Local Dev & Prod Testing (No Tag / Reinstall Required)

- **Sandbox mode** (isolated `~/.memory-recall-dev`, optional read-only WAL snapshot clone with `auto_organize` disabled, `[DEV]` TitleBar badge, OS tray disabled):
  ```powershell
  # Windows (PowerShell 5.1+ / 7+)
  .\scripts\dev-win.ps1 sandbox -CloneProd
  ```
  ```bash
  # macOS / Linux
  ./scripts/dev-run.sh sandbox --clone-prod
  ```
- **Live Agent routing mode** (temporarily routes external Agent Skill / Hook / MCP calls to the dev DB via PID-guarded `.dev-home-override` and swaps `~/.memory-recall/bin/mrecall(.exe)` with automatic backup + restore on window close or `Ctrl+C`; production `memory.db` stays untouched):
  ```powershell
  # Windows: prioritizes %USERPROFILE%\.memory-recall\bin ahead of install dir in User PATH
  .\scripts\dev-win.ps1 route -CloneProd -SyncSkills
  .\scripts\dev-win.ps1 status
  .\scripts\dev-win.ps1 restore   # manual safety net after a crash
  ```
  ```bash
  # macOS / Linux
  ./scripts/dev-run.sh route --clone-prod --sync-skills
  ./scripts/dev-run.sh status
  ./scripts/dev-run.sh restore
  ```
  *(Windows installer NSIS also seeds `%USERPROFILE%\.memory-recall\bin\mrecall.exe` and places it ahead of `$INSTDIR` in User `PATH` so Skill, MCP, and Hook always share one unified entry point.)*

### Package Desktop Releases

- **macOS (`.app` + `.dmg`)**:
  ```bash
  bash packaging/macos/build-macos.sh --arch arm64   # also supports x86_64 | universal
  ```
- **Windows (`-setup.exe` + `-portable.zip`)** — build natively on Windows with Rust `1.101.0`, MSVC Build Tools, Windows SDK (`fxc.exe` compiles GPUI's D3D11 HLSL shaders), and NSIS:
  ```powershell
  pwsh -NoProfile -ExecutionPolicy Bypass -File packaging/windows/build-windows.ps1
  ```
- **Linux (`.deb` + `.tar.gz`)**:
  ```bash
  bash packaging/linux/build-linux.sh
  ```

---

## Workspace Layout

```text
memory-recall/
├── crates/
│   ├── memory-core/   # SQLite WAL + CJK/EN FTS5 bigram engine, secret redaction, 15 agent adapters,
│   │                  # native session transfer, AI provider HTTP engine, cc-switch/Magpie import,
│   │                  # zero-LLM distill, headless CLI organizer, connect/hooks & clean uninstall
│   ├── memory-cli/    # `mrecall` CLI binary (26 subcommands, wraps memory-core & memory-mcp)
│   ├── memory-mcp/    # Stdio JSON-RPC 2.0 MCP server (17 tools, 4 resources, mcp_traces audit log)
│   └── memory-gui/    # `memory-recall-app` native desktop UI (Rust + GPUI / gpui-kit, system tray)
├── skills/
│   └── memory-recall/ # Zero-Node cross-agent SKILL.md
├── packaging/         # macOS (.app / .dmg), Windows (NSIS / portable.zip) & Linux (.deb / .tar.gz)
├── AGENTS.md          # Universal coding-agent operating guide
└── DESIGN.md          # Mica Quiet desktop design system specification
```

---

## Acknowledgements

- The three-tier memory design (`L0` 0-hop hot context, `L1` 1-hop distilled index, and `L2` immutable searchable log) is inspired by Hatchery's article [*The Bitter Lesson for Agent Memory*](https://hatchery.build/blog/the-bitter-lesson-for-agent-memory). Thank you for sharing this clear and pragmatic architecture.

---

## License

Released under the [Apache License 2.0](LICENSE).
