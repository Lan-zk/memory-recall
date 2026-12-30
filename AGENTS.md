# AGENTS.md

Operating guide for coding agents working in `memory-recall`.

## Mission & Architecture

Local-first, pure-Rust, zero-Node workbench for cross-agent coding memory and session handoff across four workspace crates:

- **`memory-core`** — SQLite/FTS5 store, incremental source adapters (`claude`, `codex`, `opencode`, `antigravity`, `dsh`, `zcode`, `cursor`, `gemini_cli`, `workbuddy`, `hermes`, `pi`, `omp`, `qwen_work`, `trae_cn`, `grok_bot`, `generic`), native memory adoption (`native_memories.rs`, including Cursor Rules), pure-Rust code-anchor grounding & read-time worktree gating (`anchors.rs`), bidirectional Markdown sync (`memory/` under `MEMORY_RECALL_HOME`), built-in HTTP & CLI organizer (`ai_provider.rs`, `organizer.rs`, `auto_organize.rs`), cross-agent handoff/migration (`transfer.rs`), agent wiring/unwiring (`connect.rs`, `uninstall.rs`), secret redaction (`redact.rs`), and dual-source updater (`updater.rs`).
- **`memory-cli` (`mrecall`)** — Scriptable CLI mirroring core capabilities for humans and Agent Skills.
- **`memory-mcp`** — STDIO MCP server exposing 17 tools and 4 resource endpoints (`memory://projects`, `memory://l0/hot`, `memory://project/{project}/context`, `memory://project/{project}/handoff`).
- **`memory-gui` (`memory-recall-app`)** — Native desktop workbench built on `gpui-kit`.

Memory follows a three-tier model adapted from Hatchery's *The Bitter Lesson for Agent Memory*:

- **L0 (Hot Brief)** — Always-loaded project/global briefing budgeted to `~4,000 tok` (`config.rs`).
- **L1 (Memory Index)** — Curated structured cards (`decision`, `pitfall`, `rule`, `verify`, `handoff`, `preference`), adopted agent-native memories, and Markdown-synced entries.
- **L2 (Session Archive)** — Incremental SQLite + FTS5 archive of normalized conversations and events across local agents.

Background organization runs either via pure-Rust OpenAI/Anthropic-compatible HTTP providers (including `cc-switch` and `Magpie` gateway import) or local CLI agents. LLM JSON parsing uses a 3-stage recovery pipeline (`finish_reason` detection, `8192` default `max_output_tokens`, balanced-brace extraction → sanitization → truncated recovery).

## Context Pointers

Load only the target matching the files you are changing:

- **Frontend / GPUI (`crates/memory-gui/**`)** → Read [DESIGN.md](DESIGN.md) before changing colors, typography, layout, components, canvases, or animations.
- **CLI / MCP / Skill contract (`crates/memory-cli/**`, `crates/memory-mcp/**`, `skills/memory-recall/SKILL.md`)** → Read [skills/memory-recall/SKILL.md](skills/memory-recall/SKILL.md) whenever changing commands, flags, JSON outputs, MCP tools/resources, or connect/uninstall flows so CLI, MCP, and Skill stay in sync.
- **Packaging, CI & releases (`packaging/**`, `.github/workflows/**`, `.cnb.yml`)** → Read [.github/workflows/release.yml](.github/workflows/release.yml) and [.github/workflows/sync-mirrors.yml](.github/workflows/sync-mirrors.yml) before editing builds, `latest.json` manifests, or mirror sync.
- **User-facing documentation (`README.md`, `README-zh.md`)** → Update both English and Simplified Chinese READMEs together when user-visible features, supported agents, or install paths change.

## Build & Verification

Use the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml) and keep every workspace check at **0 compiler warnings**.

```text
# Full workspace test suite (0 warnings required)
cargo test --workspace

# Release binaries for desktop app and CLI (0 warnings required)
cargo build --release -p memory-gui -p memory-cli

# Isolated GUI QA (set MEMORY_RECALL_HOME to a disposable temp directory first;
# demo mode freezes animations and skips real OS tray / CLI agents)
cargo run --release --bin memory-recall-app -- --seed-demo --view <overview|project|conversations|transfer|connect|settings|tray-capsule> --theme <light|dark> --lang <zh|en|system>
```

Before handing back UI work, capture or inspect both `--theme light` and `--theme dark` when touching colors, chrome contrast, or canvases.

## Safety & Codebase Invariants

- **Isolate all storage**: Point tests and manual QA at a temporary directory (`TempDir` or a disposable `MEMORY_RECALL_HOME`). Leave the user's default memory home and real agent configuration/session directories untouched.
- **Safe external mutations**: Create pre-write backups and write atomically in `connect.rs`, `uninstall.rs`, and `transfer.rs`. Keep native session transfer dry-run by default.
- **Mandatory secret redaction**: Route persisted excerpts, LLM payloads, handoff packs, and logs through `redact.rs`.
- **Pure-Rust runtime**: Ship zero Node.js or Python runtime dependencies inside built binaries.
- **Silent Windows subprocesses**: Pass every spawned background command through `configure_background_command` (`CREATE_NO_WINDOW`), and keep `#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]` in `crates/memory-gui/src/main.rs`.

## Non-Obvious Gotchas

- **GPUI `1rem = 16px` invariant**: Keep `theme.font_size` pinned at `px(16.)` in `crates/memory-gui/src/theme.rs` so `gpui-component` widget proportions stay intact; size visible text exclusively with `FONT_*` constants (`11px` hard floor).
- **GPUI rounded clipping**: `overflow_hidden()` clips to an axis-aligned rectangle rather than `corner_radii`. Every edge-flush child inside a `rounded(px(12.)).border_1()` container must set matching `px(11.)` inner radii (`rounded_t`, `rounded_l`, `rounded_r`, or `rounded_b`).
- **Frosted chrome vs opaque widgets**: `TransparentRootSurfacePlugin` clears `#root`'s window fill so native OS blur (`Blurred` on macOS, `MicaBackdrop` on Windows) shows through `chrome_rgba`, while `Theme::colors.background` stays solid `bg_card` so `Input`, `TabBar`, `Checkbox`, and `Dialog` remain legible.
- **Seamless loop animations**: Keep a constant `ElementId` (such as `"gateway-constellation-live"`) across frames and use strictly integer multiples of `TAU` / `1.0` over `phase ∈ [0, 1]` so loop wraps never stutter. Freeze animations when demo mode is active.
- **GPUI shadow blur sigma**: `BoxShadow::blur_radius` specifies Gaussian sigma (`CSS blur / 2`).
- **AI default vs auto-organize override**: Changing the default AI profile clears `auto_organize.ai_config_id` overrides so background organization follows the default unless explicitly pinned.
- **Updater manifest compatibility**: Keep `updater.rs`'s `latest.json` parsing consistent across `UpdateSource::{Auto, Cnb, Github}`.
- **Stable CLI link & real connect health**: `connect.rs` maintains `<MEMORY_RECALL_HOME>/bin/mrecall(.exe)` via `ensure_stable_mrecall_link`, prioritizes `~/.gemini/config/mcp_config.json` and `~/.gemini/config/hooks.json` (named `memory-recall` entry, strict protojson `injectSteps` output, `invocationNum == 0` gating for `PreInvocation`) for Antigravity (cleaning legacy `~/.gemini/antigravity/mcp_config.json` on uninstall), checks real MCP/Hook executable existence (including `test_agent_mcp_connection`), and ensures Codex `[features] hooks = true` when enabling Hooks.
- **Live GUI watcher & cross-view refresh**: `MemoryWatcher` feeds `sync_changed_paths` (path-to-source targeted incremental sync) alongside startup sync, a 45s fallback scan, and cross-view `(latest_cache_event_id, latest_event_id)` polling.
- **L0/L1 evolution, grounded anchors & 3-profile SessionStart**: The organizer passes active L1 summaries/dates for conflict auditing, samples long sessions via `get_session_tail_turns` for full organize, preserves `<existing_l0>` during incremental runs (`L0_REGROUND_INTERVAL` and post-obsolete regrounding apply to full runs only), enforces single-active truth in `DirectApply` (superseding overturned cards to `stale` with `superseded_by_id` and dropping weak overlapping challengers), rotates the 12-slot hot cache (`auto_load = 1`) via `rule`-protected LRU eviction inside the rollback snapshot transaction, and marks truncated incremental watermarks `"partial"` to bypass cooldown. `anchors.rs` enforces write-time born-verified `(path, symbol)` anchors (`anchors_json`, max 3 per card) and stateless read-time worktree-safe suppression (detecting `.git` files/dirs with `.exists()` so multi-worktree branches never mutate shared DB state). `SessionStart` routes into `subagent_clean` (0 tokens for subagents or `MEMORY_RECALL_CLEAN=1`, also injected into spawned headless organizer/handoff CLI processes), `repo_clean_contract` (Git worktrees get concise L0 + `<context_pointers>` up to `900 tok` / 12 pointers), and `companion_partner` (`orca_bot`, `grok_bot`, or non-Git dirs keep `2000 tok` full summaries), omitting `<status ... />` chatter across all profiles.
