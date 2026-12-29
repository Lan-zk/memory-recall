---
name: Memory Recall
description: Mica Quiet (云母静室 · 外虚内实) Graphite & Glacier Slate desktop design system for cross-agent memory orchestration and session handoff.
colors:
  indigo-primary: "#2563a8"
  indigo-hover: "#1e5490"
  indigo-active: "#1a4678"
  indigo-soft: "#e6f0fa"
  indigo-border: "#b8d2ee"
  indigo-primary-dark: "#356fb0"
  indigo-hover-dark: "#427ec2"
  indigo-soft-dark: "#172536"
  indigo-border-dark: "#2b496d"
  teal-index: "#1f7a72"
  teal-soft: "#e2f5f3"
  teal-border: "#99d9d2"
  teal-index-dark: "#56b3a7"
  teal-soft-dark: "#122928"
  teal-border-dark: "#24524e"
  ochre-archive: "#8a6235"
  ochre-soft: "#f9f1e2"
  ochre-border: "#c49558"
  ochre-archive-dark: "#c9a26b"
  ochre-soft-dark: "#2b2216"
  ochre-border-dark: "#634b2b"
  emerald-live: "#166e50"
  emerald-dot: "#1b8a64"
  emerald-soft: "#e2f4ed"
  emerald-border: "#a7dcc9"
  emerald-live-dark: "#42b88d"
  emerald-dot-dark: "#34b388"
  emerald-soft-dark: "#102a22"
  emerald-border-dark: "#215444"
  rose-danger: "#b83248"
  rose-soft: "#fce8ec"
  rose-border: "#f2b8c2"
  rose-danger-dark: "#e06c7a"
  rose-soft-dark: "#30181d"
  rose-border-dark: "#6b2c37"
  chrome-frost-light: "rgba(242, 244, 248, 0.82)"
  inset-glass-light: "rgba(247, 249, 251, 0.88)"
  surface-card-light: "#ffffff"
  surface-soft-light: "#f8fafc"
  surface-well-light: "#edf1f5"
  surface-hover-light: "#e6ecf2"
  surface-selected-light: "#dfeaf6"
  border-soft-light: "#e2e7ee"
  border-light: "#cfd7e1"
  ink-focal-light: "#11161d"
  ink-body-light: "#1f2733"
  ink-secondary-light: "#344052"
  ink-muted-light: "#556274"
  chrome-frost-dark: "rgba(16, 19, 23, 0.80)"
  inset-glass-dark: "rgba(19, 22, 27, 0.88)"
  surface-card-dark: "#1a1e24"
  surface-soft-dark: "#161a20"
  surface-well-dark: "#22272f"
  surface-hover-dark: "#262c36"
  surface-selected-dark: "#1b2b3e"
  border-soft-dark: "#242a33"
  border-dark: "#2e3540"
  ink-focal-dark: "#eef1f5"
  ink-body-dark: "#d8dee7"
  ink-secondary-dark: "#bcc6d4"
  ink-muted-dark: "#8b95a5"
typography:
  page-title:
    fontFamily: ".SystemUIFont, 'Segoe UI', sans-serif"
    fontSize: "19px"
    fontWeight: 600
    lineHeight: 1.25
  section-title:
    fontFamily: ".SystemUIFont, 'Segoe UI', sans-serif"
    fontSize: "18px"
    fontWeight: 600
    lineHeight: 1.3
  card-title:
    fontFamily: ".SystemUIFont, 'Segoe UI', sans-serif"
    fontSize: "13.5px"
    fontWeight: 600
    lineHeight: 1.35
  body:
    fontFamily: ".SystemUIFont, 'Segoe UI', sans-serif"
    fontSize: "13.5px"
    fontWeight: 400
    lineHeight: 1.45
  ui-sm:
    fontFamily: ".SystemUIFont, 'Segoe UI', sans-serif"
    fontSize: "12px"
    fontWeight: 500
    lineHeight: 1.35
  caption:
    fontFamily: ".SystemUIFont, 'Segoe UI', sans-serif"
    fontSize: "11.5px"
    fontWeight: 500
    lineHeight: 1.3
  mono-body:
    fontFamily: "Menlo, Consolas, monospace"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.5
  mono-meta:
    fontFamily: "Menlo, Consolas, monospace"
    fontSize: "11px"
    fontWeight: 500
    lineHeight: 1.35
rounded:
  xs: "5px"
  sm: "6px"
  nav: "7px"
  md: "8px"
  inner: "11px"
  lg: "12px"
  pill: "9999px"
spacing:
  inline: "4px"
  group: "8px"
  well: "12px"
  section: "16px"
  card: "16px"
  wide: "20px"
  page: "24px"
components:
  button-primary:
    backgroundColor: "{colors.indigo-primary}"
    textColor: "{colors.surface-card-light}"
    typography: "ui-sm"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "30px"
  button-primary-hover:
    backgroundColor: "{colors.indigo-hover}"
    textColor: "{colors.surface-card-light}"
  button-secondary:
    backgroundColor: "{colors.surface-card-light}"
    textColor: "{colors.ink-body-light}"
    typography: "ui-sm"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "30px"
  button-secondary-hover:
    backgroundColor: "{colors.surface-hover-light}"
    textColor: "{colors.ink-body-light}"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.ink-secondary-light}"
    typography: "ui-sm"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "30px"
  button-danger:
    backgroundColor: "{colors.rose-soft}"
    textColor: "{colors.rose-danger}"
    typography: "ui-sm"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "30px"
  button-danger-hover:
    backgroundColor: "#fecdd3"
    textColor: "{colors.rose-danger}"
  pill-accent:
    backgroundColor: "{colors.indigo-soft}"
    textColor: "{colors.indigo-active}"
    typography: "caption"
    rounded: "{rounded.pill}"
    padding: "0 8px"
    height: "22px"
  pill-teal:
    backgroundColor: "{colors.teal-soft}"
    textColor: "{colors.teal-index}"
    typography: "caption"
    rounded: "{rounded.pill}"
    padding: "0 8px"
    height: "22px"
  pill-ochre:
    backgroundColor: "{colors.ochre-soft}"
    textColor: "{colors.ochre-archive}"
    typography: "caption"
    rounded: "{rounded.pill}"
    padding: "0 8px"
    height: "22px"
  card-surface:
    backgroundColor: "{colors.surface-card-light}"
    textColor: "{colors.ink-body-light}"
    rounded: "{rounded.lg}"
    padding: "16px"
  tonal-well:
    backgroundColor: "{colors.surface-soft-light}"
    textColor: "{colors.ink-body-light}"
    rounded: "{rounded.md}"
    padding: "12px"
  code-well:
    backgroundColor: "{colors.surface-well-light}"
    textColor: "{colors.ink-secondary-light}"
    typography: "mono-body"
    rounded: "{rounded.md}"
    padding: "12px"
  nav-item-active:
    backgroundColor: "{colors.surface-card-light}"
    textColor: "{colors.ink-focal-light}"
    typography: "ui-sm"
    rounded: "{rounded.nav}"
    padding: "0 8px"
    height: "28px"
  status-dot:
    backgroundColor: "{colors.emerald-dot}"
    rounded: "{rounded.pill}"
    size: "7px"
---

# Design System: Memory Recall

## Overview
**Creative North Star: "Mica Quiet (云母静室 · 外虚内实)"**

Memory Recall is an Operate-mode native desktop workbench built with Rust and GPUI for coding-agent developers. Its Nordic cool-slate glass shell borrows atmosphere from the operating system (`WindowBackgroundAppearance::Blurred` on macOS, `MicaBackdrop` on Windows) along the outer perimeter—titlebar, left navigation rail, and status bar—while anchoring daily reading and action inside a quiet matte floating inset sheet (~86% opacity) and crisp, opaque inner cards. The material contract is intentional: the frame breathes with the desktop, and the workspace stays utterly calm and high-contrast over any wallpaper.

Every visual choice prioritizes low-intervention clarity over spectacle or raw database exposure. Controls use plain, bilingual (`zh-CN` / `en`) engineering labels via `rust-i18n` and semantic status pills rather than manual-like walls of explanatory prose. Sci-fi telemetry vocabulary (`神经能量蒸馏`, `蒸馏核`, `突触`, `会话海洋`, `开场热核`), murky light-mode glass that swallows sidebar contrast, raw SQLite-table aesthetics, and misleading completion-style progress bars for token budgets are explicitly rejected.

The app adapts automatically to OS Light and Dark appearances (`System` default, with explicit `Light` and `Dark` overrides in Settings), anchored by the geometric **E · 折翼书签 M** brand mark rendered natively via GPU vector paths.

**Key Characteristics:**
- **Outer-frost, inner-clarity**: Frosted outer chrome over native OS blur frames a matte floating inset sheet and solid opaque inner cards.
- **Graphite & Glacier Slate palette**: Neutral cool graphite neutrals (zero purple cast, OKLCH `C ≤ 0.008` in Dark) pair with restrained Glacier Steel Blue (`L0`), Sea-Teal (`L1`), and Sandstone Gold (`L2`) for long-session eye comfort and instant tier recognition.
- **Flat tonal layering**: Zero drop shadows on cards; crisp 1px borders and subtle surface steps define hierarchy, reserving shadows exclusively for floating modals and toasts.
- **Operate-mode restraint**: Compact controls (26–30px height), 11px typographic hard floor, monospace numerals/paths, and minimal prose.
- **Cohesive live motion**: Fast `ease_out_expo` view/drill transitions (130–220ms) paired with seamless integer-harmonic ambient motion in the constellation flow canvas, frozen in `--demo` mode.

## Colors
The **Graphite & Glacier Slate (石墨冰青)** palette pairs low-fatigue neutral graphite surfaces (eliminating blue-violet glare in Dark mode) with disciplined, de-neonized semantic hues that map directly onto the three-tier memory architecture (`L0` / `L1` / `L2`), connection liveness, and destructive actions. Canonical source of truth lives in `crates/memory-gui/src/theme.rs` (`LIGHT_PALETTE` and `DARK_PALETTE`).

### Primary
- **Glacier Steel Blue** (`#2563a8` Light / `#356fb0` Dark, WCAG AA+ `#f8fafc` contrast): Primary actions, active focus rings, and the **L0 (Hot Brief / 开场热缓存)** memory tier. Hover shifts to `#1e5490` (Light) or `#427ec2` (Dark); soft tinted fills use `#e6f0fa` (Light) or `#172536` (Dark) with `#b8d2ee` / `#2b496d` hairline borders.
- **Glacier Active Ink** (`#1a4678` Light / `#7cb2e8` Dark): High-contrast label text inside soft steel-blue pills and active links.

### Secondary
- **Sea-Teal** (`#1f7a72` Light / `#56b3a7` Dark): Represents the **L1 (Memory Index / 记忆索引)** tier, pitfalls, and personal preferences. Soft pill surfaces use `#e2f5f3` / `#122928` with `#99d9d2` / `#24524e` borders.
- **Sandstone Gold** (`#8a6235` Light / `#c9a26b` Dark): Represents the **L2 (Session Archive / 会话归档)** tier, pending verifications, handoffs, and warning notices. Soft surfaces use `#f9f1e2` / `#2b2216` with `#c49558` / `#634b2b` borders.

### Tertiary
- **Emerald Live** (`#166e50` ink, `#1b8a64` dot Light / `#42b88d` ink, `#34b388` dot Dark): Active listeners, successful AI connectivity tests, wired agents, and healthy L0 budgets. Soft fills use `#e2f4ed` / `#102a22` with `#a7dcc9` / `#215444` borders.
- **Rose Danger** (`#b83248` Light / `#e06c7a` Dark): Failed runs, test errors, error dots, and destructive uninstall/delete controls. Soft fills use `#fce8ec` / `#30181d` with `#f2b8c2` / `#6b2c37` borders.
- **Per-Agent Chip Hues** (`agent_chip_colors`): Distinct low-chroma pill triads identify the 15 local coding agents in both modes:
  - Claude Code: Amber (`#fef3c7` / `#92400e` Light; `#332510` / `#fcd34d` Dark)
  - Codex CLI: Emerald (`#d1fae5` / `#065f46` Light; `#0e2d24` / `#6ee7b7` Dark)
  - DSH: Sky (`#e0f2fe` / `#075985` Light; `#0c2940` / `#7dd3fc` Dark)
  - OpenCode: Violet (`#ede9fe` / `#5b21b6` Light; `#251b45` / `#c4b5fd` Dark)
  - Antigravity / AGY: Pink (`#fce7f3` / `#9d174d` Light; `#3b152a` / `#f9a8d4` Dark)
  - ZCode: Slate (`#e2e8f0` / `#475569` Light; `#202a3d` / `#cbd5e1` Dark)
  - Cursor: Indigo (`#e0e7ff` / `#3730a3` Light; `#1f254a` / `#a5b4fc` Dark)
  - Gemini CLI: Blue (`#dbeafe` / `#1d4ed8` Light; `#172554` / `#93c5fd` Dark)
  - WorkBuddy: Teal (`#ccfbf1` / `#0f766e` Light; `#102e30` / `#5eead4` Dark)
  - Hermes: Orange (`#ffedd5` / `#9a3412` Light; `#3b1d0d` / `#fdba74` Dark)
  - Pi CLI: Lime (`#ecfccb` / `#3f6212` Light; `#1f2e0f` / `#bef264` Dark)
  - oh-my-pi: Cyan (`#cffafe` / `#155e75` Light; `#0e2c36` / `#67e8f9` Dark)
  - 千问办公: Purple (`#f3e8ff` / `#6b21a8` Light; `#2c1640` / `#d8b4fe` Dark)
  - Trae CN: Rose (`#ffe4e6` / `#be123c` Light; `#361520` / `#fda4af` Dark)
  - Grok Bot: Cool Stone (`#f1f5f9` / `#334155` Light; `#1e293b` / `#e2e8f0` Dark)

### Neutral
- **Frosted Outer Chrome** (`rgba(242, 244, 248, 0.82)` Light / `rgba(16, 19, 23, 0.80)` Dark): Single-layer neutral graphite translucent wash over native OS blur. Titlebar and status bar add an ultra-light tint (`#f6f8fb44` Light / `#00000018` Dark) separated by hairline chrome borders (`#11161d1a` Light / `#ffffff18` Dark).
- **Floating Inset Glass** (`rgba(247, 249, 251, 0.88)` Light / `rgba(19, 22, 27, 0.88)` Dark): Main workspace container with subtle inner edge highlight (`#ffffffcc` Light / `#ffffff1c` Dark).
- **Opaque Surfaces**: Cards use pure `#ffffff` (Light) or `#1a1e24` (Dark). Soft tonal wells use `#f8fafc` / `#161a20`; recessed code wells use `#edf1f5` / `#22272f`; hover surfaces step to `#e6ecf2` / `#262c36`; selected surfaces use `#dfeaf6` / `#1b2b3e`.
- **Borders**: Hairline soft borders `#e2e7ee` / `#242a33`, standard borders `#cfd7e1` / `#2e3540`, control borders `#738194` / `#454f5e`, strong borders `#627083` / `#5c6778`.
- **Three-Tier Ink**: Focal `#11161d` / `#eef1f5`, body `#1f2733` / `#d8dee7`, secondary `#344052` / `#bcc6d4`, muted `#556274` / `#8b95a5`, disabled `#788496` / `#5e6775`.
- **Chart Series Palette**: `[#2563a8, #1f7a72, #3b76b8, #626ca8, #9a7241, #627083]` (Light) and `[#5891cc, #56b3a7, #6ca3de, #8f8bc4, #c9a26b, #7c8798]` (Dark).

### Named Rules
**The Outer-Frost, Inner-Clarity Rule.** Never paint translucent glass behind multi-line reading text, session transcripts, or form controls. Native OS blur shines only through outer chrome (`chrome_rgba`); the workspace sheet uses 86% matte glass, and readable cards stay 100% solid (`bg_card`).

**The Three-Tier Hue Grammar Rule.** Reserve Indigo for L0 Hot Brief and primary actions, Teal for L1 Memory Index and reusable rules/pitfalls, and Ochre for L2 Session Archive, handoffs, and warnings. Audit test: a user glancing at any pill, orb, or strata plate must tell which memory tier it belongs to without reading its prefix.

**The Luminous Milk Glass Rule.** Light-mode outer chrome uses ~80% luminous milky opacity (`rgba(240, 244, 250, 0.80)`) rather than murky 40% gray tint, preserving crisp slate sidebar text contrast even over dark desktop wallpapers.

## Typography
**UI / Mono Fonts:** Native system sans-serif for crisp OS text rendering (`.SystemUIFont` on macOS, `Segoe UI` on Windows, `sans-serif` on Linux) paired with platform monospace (`Menlo` on macOS, `Consolas` on Windows, `monospace` on Linux) for token counts, paths, IDs, shortcuts, and code/JSON wells.

### Hierarchy
- **Page Title** (Semibold 600, `19px`, line-height `1.25`): Top heading inside each inset workspace view (`实时总览`, `记忆缓存`, `会话与交接`, `设置`).
- **Section Title** (Semibold 600, `18px`, line-height `1.3`): Secondary major headings inside drill-down views and modal headers.
- **Card Title** (Semibold 600, `13.5px`, line-height `1.35`): Card headers, modal subtitles, and empty-state titles.
- **Body** (Regular 400, `13.5px`, line-height `1.45`): Session excerpts, memory card bodies, and brief prose.
- **UI Small** (Medium 500, `12px`, line-height `1.35`): Standard buttons, sidebar navigation items, notice banners, titlebar breadcrumb, and control labels.
- **Caption** (Medium 500, `11.5px`, line-height `1.3`): Compact buttons, inline pills, agent chips, sidebar section counts, and status bar indicators.
- **Mono Body** (Regular 400, `12px`, line-height `1.5`): Recessed `code_well` excerpts, CLI snippets, and redacted JSON previews.
- **Mono Meta** (Medium 500, `11px`, line-height `1.35`): Keyboard shortcut badges (`⌘K` / `Ctrl+K`), timestamps, token counts, and numeric chart axes.

### Named Rules
**The 11px Hard Floor Rule.** Never render any label, badge, axis tick, or metadata glyph smaller than `11px` (`FONT_MONO_META`). Density comes from tight vertical rhythm and terse wording, never microscopic type.

**The 1rem = 16px Invariant.** Keep `gpui-component`'s `theme.font_size` strictly at `px(16.)` so `1rem` internal control metrics (`Input`, `TabBar`, `Checkbox`, `Spinner`) stay properly proportioned. Express all visual text sizes through explicit `FONT_*` constants.

## Layout
Memory Recall uses a desktop three-zone shell sized for wide-screen multitasking and clean compact reflow:
- **Window Dimensions**: Default `1360×860`, minimum `960×640`. Optional Tray Micro-Capsule floats at `412×504` near the system tray / menu bar.
- **Breakpoints**: `compact` triggers below `1120px` viewport width; `short` triggers at or below `680px` viewport height.
- **Shell Anatomy**:
  - **TitleBar** (top frosted strip): native OS window controls, `20px` `E · 折翼书签 M` mark, `Memory Recall / <breadcrumb>`, optional busy spinner pill (`同步中…` / `提炼中…` / `迁移中…`), and `⌘K` / `Ctrl+K` command-palette trigger.
  - **Global Busy Beam** (conditional): `2px` indeterminate indigo bar directly beneath the titlebar while background sync/distill/migrate runs.
  - **Left Navigation Rail** (frosted transparent over `chrome_rgba`): `214px` wide (`190px` compact). Primary order is fixed as `实时总览` → `记忆缓存` → `会话与交接`; the middle region adapts strictly to the active view (`Overview`: `已接入回流` vs `仅旁路采集` health groups; `Project`: inline-searchable `项目档案` with `全部项目` and `L0`/`L1·N` badges; `Conversations`/`Transfer`: combinable `按来源筛选` 2-column chip cloud × `按项目筛选` list; `Connect`/`Settings`: clean rail). Operation controls (section toggles, filter/search inputs, action rows such as `管理所有项目`) stay pinned while only content rows scroll inside the middle region. Pinned bottom rows hold `连接 Agent` and `设置`.
  - **Floating Inset Workspace**: `flex-1` area padded `pr: 8px`, `py: 8px`, enclosing the rounded (`12px`) `bg_inset_rgba` container with a crisp 1px `border_inset_rgba` frame.
  - **Status Bar** (bottom frosted strip): `28px` high with live listener dot, detected source count, last sync timestamp, and instant sync trigger.
- **Page Archetypes & Spacing Rhythm**:
  - **Overview (`实时总览`)**: Full-width `实时记忆流转` Aurora Starport × Phase-Change Distillation canvas (`516px` tall, `420px` compact + `36px` min-height Focus Inspector Dock), `24h` hit timeline strip, two-column chart rows (collapsing single-column below `1120px`), and compact agent readiness matrix.
  - **Memory Cache (`记忆缓存`)**: Landing view pairs the 2.5D Strata canvas (`436px` tall, `350px` compact) with matched right-side tier summary cards (`L0` / `L1` / `L2`), drilling down directly into tier detail views.
  - **Sessions & Handoff (`会话与交接`)**: Master-detail split with list column `296px` wide (`222px` compact) prioritizing active and interrupted sessions first.
  - **Settings (`设置`)**: Two-pane sticky inner TOC (`216px` wide, `rounded_l(11px)`) with instant search filter and live status micro-badges paired with a continuous centered (`780px` max-width) scroll canvas across 8 anchors in 4 groups (`系统偏好`, `智能引擎`, `记忆数据`, `安全维护`); below `1120px` compact mode collapses the TOC into a sticky wrapping anchor-chip bar. Secondary controls are pruned or folded (engine override inside AI Models, custom import and watcher troubleshooting inside Local Sources, update source picker revealed on check failure, 3-level auto-organize frequency presets, and mandatory redaction header badge), and explanations live inside hover tooltips (`info_tip`).
  - **Modals**: Centered floating dialogs (`520px`, `540px`, `560px`, `580px`, `620px`, and `700px` for AI Organize) over a translucent backdrop (`#0f172a5c` Light / `#0206178f` Dark), with `p(24)` backdrop inset, `px(24) py(16)` header/body, `px(24) py(12)` footer, `16px` cross-group rhythm, and `8px` intra-group rhythm (see `## Spacing` below).

## Spacing
Every padding, margin, and gap in `crates/memory-gui/src/**` is built on a **4px base scale** (`SPACE_*` constants in `crates/memory-gui/src/theme.rs`). Raw numeric spacing literals (`px(4.)`, `px(8.)`, `px(12.)`, `px(16.)`, `px(24.)`) are disallowed in new or edited UI code; always reference the named `SPACE_*` tokens so hierarchy stays consistent across views and modals.

### 1. 4px Base Scale & Outer-to-Inner Cascade
Spacing strictly tightens from outer viewport containers down to inline micro-pairs:

| Token | Value | Hierarchy Role |
|---|---|---|
| `SPACE_PAGE` / `SPACE_6` | `24px` | Normal page margin (matched across view header `px` and scroll body `p`), modal viewport backdrop inset (`p`), modal horizontal padding (`px`), and empty-state padding. |
| `SPACE_PAGE_COMPACT` / `SPACE_SECTION` / `SPACE_CARD` / `SPACE_4` | `16px` | Compact (`<1120px`) page margin, sibling card-to-card / distinct group separation (`gap`), primary `card_surface()` padding, and modal header/body vertical padding (`py`). |
| `SPACE_WELL` / `SPACE_3` | `12px` | Nested `tonal_well()` / `code_well()` padding, sub-block gaps inside a `16px` card, list-row horizontal padding (`px`), and modal footer vertical padding (`py`). |
| `SPACE_GROUP` / `SPACE_2` | `8px` | Intra-group title + description, toolbar title row + legend/filter sub-row, sibling buttons (toolbar / modal footer), sibling pill/chip clusters, and list-row vertical padding (`py`). |
| `SPACE_INLINE` / `SPACE_1` | `4px` | Tightest micro-pairs: single-line icon/dot/spinner + label (including button icons and modal headers), stacked micro footnotes, and compact label + input pairs. |
| `SPACE_5` | `20px` | Reserved rare optical offset — prefer `16px` or `24px`. |

**Same-Tier Parity Rule.** Elements at the same hierarchy level must share the exact same spacing token across the entire app:
- All sibling action buttons (headers, toolbars, left/right modal footers, inline card actions): `SPACE_GROUP` (`8px`).
- All sibling pill/tag/chip clusters: `SPACE_GROUP` (`8px`).
- All single-line icon / `status_dot` / `Spinner` + label pairs: `SPACE_INLINE` (`4px`).
- All modal backdrops: `p(SPACE_6)` (`24px`) on all four edges (never `px`-only).

### 2. Proximity Principle (亲密性原则)
Visual grouping is encoded through spacing contrast rather than extra borders or dividers:
- **Intra-group (`8px` / `4px`)**: Keep related content tight so it reads as one unit — e.g. card title + description/hint (`8px`), toolbar heading/filters + legend/search row (`8px`), modal subtitle + its target list (`8px`), secondary footnotes + safety/backup assurance (`8px`), stacked footnote lines (`4px`), and nested alert title/notes (`8px` inside a `12px`-gapped action block).
- **Inter-group (`16px` page/modal · `12px` inside card)**: Separate unrelated groups cleanly — e.g. modal target list group vs footnote group (`16px`), sibling cards (`16px`), and inside a `16px`-padded card: header+description group vs content/pills vs footer bar (`12px`).

### 3. Combined Visual Distance (真实视觉间距合并计算)
Never assign padding to each child in isolation without summing the total visible gap around it:
- **Formula**: `visual_gap = parent_padding + parent_gap + child_margin + child_padding` (plus optical breathing room from transparent pill/button height or line-height leading).
- **No Stacked Gaps**: Inside a flex container with `.gap(px(G))`, never add `.pt(...)` or `.mt(...)` to a child solely to push it further away. Either promote the element to a parent container whose `.gap(...)` already matches the desired tier (e.g., moving a truncation notice out of an `8px` list into a `12px` card) or wrap the tighter pair in its own sub-container.
- **Dead-Center Hairline Dividers**: When inserting a `border_t_1()` hairline inside a container with `.gap(px(G))`, pair it with `.pt(px(G))` and zero extra `mt` so the divider sits dead-center (`G` above, `G` below); alternatively, build edge-flush row lists inside a `p(0)` card using uniform `px(16) py(12)` rows.
- **No Primitive Padding Override**: Do not override `tonal_well()`'s `12px` padding token with `SPACE_CARD` (`16px`) for a full-width sibling card strip; use a dedicated flat `h_flex()` with `px(SPACE_CARD).py(SPACE_WELL).rounded(12.)` matching sibling cards' outer edges.
- **Explicit-Height Small Controls**: Center pills, chips, and compact buttons via explicit height (`h(20/22/24/26px)`) rather than sub-4px vertical padding (`py(1)`/`py(2)`/`py(3)`).

## Elevation & Depth
Memory Recall is intentionally flat inside the workspace (`theme.shadow = false`). Depth is communicated through material opacity tiers and surface stepping rather than blurred drop shadows:
1. **OS Wallpaper / Native Blur** (backmost atmospheric plane).
2. **Frosted Outer Chrome** (`chrome_rgba`).
3. **Floating Inset Glass Sheet** (`bg_inset_rgba` + `border_inset_rgba`).
4. **Solid Inner Cards** (`bg_card` + `border_soft`).
5. **Tonal & Code Wells** (`bg_soft` / `bg_well`, recessed inside cards).
6. **Floating Interrupts** (modals, command palette, toasts — the only planes permitted drop shadows).

**Shadow Vocabulary** *(note: GPUI `blur_radius` is Gaussian sigma = CSS blur / 2)*:
- `modal-shadow-light`: CSS `0 12px 30px -6px rgba(15, 23, 42, 0.18), 0 0 0 1px rgba(15, 23, 42, 0.10)` (GPUI `blur_radius: 15px`). Used on all centered dialogs and command palette.
- `modal-shadow-dark`: CSS `0 14px 36px -6px rgba(0, 0, 0, 0.40), 0 0 0 1px rgba(255, 255, 255, 0.10)` (GPUI `blur_radius: 18px`).
- `toast-shadow-light`: CSS `0 6px 14px -3px rgba(15, 23, 42, 0.20)` (GPUI `blur_radius: 7px`). Used on transient bottom-center feedback toasts.
- `toast-shadow-dark`: CSS `0 6px 14px -3px rgba(0, 0, 0, 0.40)` (GPUI `blur_radius: 7px`).

### Named Rules
**The Flat Workbench, Lifted Interrupt Rule.** Reserve cast shadows exclusively for modals, the command palette, and transient toasts. Standard cards, nested wells, pills, and buttons achieve separation purely through surface tone and 1px hairline borders.

## Shapes
Memory Recall favors disciplined geometric rounding that tightens progressively from window container to inline micro-controls:
- **Xs (`5px`)**: Small status badges inside the status bar.
- **Sm (`6px`)**: Compact buttons (`26px` height), titlebar `⌘K` trigger, and small sidebar action rows.
- **Nav (`7px`)**: Sidebar navigation items.
- **Md (`8px`)**: Standard buttons (`30px` height), tonal wells, code wells, notice banners, and form controls.
- **Inner (`11px`)**: Explicit inner corner radius for edge-flush header/column children nested inside a `12px` bordered container.
- **Lg (`12px`)**: Floating inset workspace container, standard `card_surface`, `empty_state_card`, and modal sheets.
- **Pill (`9999px`)**: Inline status pills, agent chips, `7px` status dots, and the busy progress beam.
- **Brand Mark (`E · 折翼书签 M`)**: Vector GPU tile with `radius = size × 0.24` on an ice-slate `#e8eef6` square (`1px` subtle border `#0f172a1c` Light / `#ffffff48` Dark), composed of four crisp geometric facets: left stem (`#0f172a`), upper-left folded crown (`#334155`), right ascending wing (`#4f46e5`), and forward bookmark chevron (`#0ea5e9`).

### Named Rules
**The 12px / 11px Nested Clip Rule.** Because GPUI's `overflow_hidden()` clips to an axis-aligned rectangle rather than `corner_radii`, every edge-flush child placed inside a `rounded(12px).border_1()` surface must explicitly declare matching `11px` inner radii (`rounded_t`, `rounded_l`, `rounded_r`, or `rounded_b`) so square corners never poke past the outer rim.

## Components

### Buttons (`action_btn`, `spinner_action_btn`, `icon_action_btn`)
Crisp, non-wrapping single-line controls built for high scanability across toolbars and modal footers.
- **Geometry**: Standard height `30px`, horizontal padding `12px`, `8px` radius, `12px` Medium UI label; compact height `26px`, horizontal padding `8px`, `6px` radius, `11.5px` label; icon-only square `30×30px`, `8px` radius; `4px` icon-to-label gap.
- **Variants**: `Primary` (solid indigo fill, `#ffffff` Light / `#f8fafc` Dark text), `Secondary` (card fill, standard `border`, `ink` text), `Ghost` (transparent idle fill, `bg_hover` on hover), tinted semantic variants (`Teal`, `Ochre`, `Ok`, `Danger`), and `DangerSolid` (solid rose fill for irreversible confirmations).
- **States**: Hover shifts background and intensifies border; active steps one shade deeper; disabled renders `bg_well` fill, `border_soft` border, and `ink_disabled` text with default cursor. `spinner_action_btn` swaps the icon for an inline `Spinner` while preserving variant fill during loading.

### Pills, Agent Chips & Status Dots (`pill`, `pill_with_icon`, `mono_pill`, `agent_chip`, `status_dot`)
Compact inline markers that carry tier, health, or agent identity without visual clutter.
- **Pills**: Full-pill radius (`9999px`), `22px` height, `0 8px` padding, `4px` icon gap, `11.5px` Medium text, `1px` soft border matching tone (`Neutral`, `Accent`, `Teal`, `Ochre`, `Ok`, `Rose`). `mono_pill` switches label text to monospace.
- **Agent Chips**: Full-pill radius, `20px` height, `0 8px` padding, `11.5px` Semibold text using the fifteen per-agent hue triads.
- **Status Dots**: `7×7px` solid circles indicating active/wired (`emerald-dot`), capture-only (`teal`), warning/override (`ochre`), error/failed (`rose`), or idle (`#64748b`).

### Cards, Tonal Wells & Notice Banners
Containment surfaces structured around quiet contrast rather than heavy lines or shadows.
- **Card Surface (`card_surface`)**: Solid `bg_card`, `1px` `border_soft`, `12px` radius, `16px` padding.
- **Tonal Well (`tonal_well`)**: Borderless `bg_soft`, `8px` radius, `12px` padding for nested metrics and grouped controls.
- **Code Well (`code_well`)**: Borderless `bg_well`, `8px` radius, `12px` padding, `12px` monospace body (`18px` line-height), `ink_2` color.
- **Notice Banner (`notice_banner`)**: Full-perimeter soft tinted fill with `1px` tone border (no thick left side-stripes), `8px` radius, `8px 12px` padding, `8px` icon gap with leading small icon aligned to the first line.
- **Empty State Card (`empty_state_card`)**: Centered column in `bg_soft`, `1px` `border_soft`, `12px` radius, `24px` padding, `8px` internal rhythm (`16px` before optional CTA), `36px` circular `bg_well` icon badge, `13.5px` title, max-width `380px` helper line, and optional action button.

### Inputs, Segmented Tabs, Switches & Modals
Native `gpui-component` controls styled via solid `Theme::colors.background = bg_card` so frosted outer glass never bleeds inside text fields or toggles.
- **Segmented Tabs**: Track uses `#e2e8f0` (Light) / `#202a3d` (Dark); active tab uses solid `bg_card` with `ink_focal` text.
- **Switches**: Off track `#94a3b8` / `#475569`; active track `#047857` / `#10b981`; white circular thumb.
- **Inputs & Focus**: Control borders `#748499` / `#4f6382`; focus ring and caret use `border_focus` (`#4f46e5` / `#818cf8`).
- **Modals**: `12px` radius floating `bg_card` sheets with `modal_shadow()`, locked internal scrolling (wheel events never leak to the underlying page), and `Escape` dismissal when not actively running a task.

### Navigation Rail & Tray Micro-Capsule
Minimal persistent chrome that stays visually lighter than the inset workspace.
- **Sidebar Items**: `7px` radius, `12px` Medium UI label; active item receives elevated solid white/card pill contrast over the frosted rail. The contextual middle rail scopes every control to the active view (solid `status_dot` for wired agents vs hollow `status_ring` for capture-only agents, compact 2-column source chips in `会话与交接`, and inline project search + `L0`/`L1·N` tier badges in `记忆缓存`), eliminating cross-view teleportation.
- **Tray Micro-Capsule**: Standalone `412×504` frosted popover displaying compact health metrics, recent flow, quick view jumps, and instant sync.

### Signature Canvases
- **`实时记忆流转` Aurora Starport × Phase-Change Distillation (`route_canvas.rs`)**: `516px`-tall (`420px` compact) GPU canvas combining an upper **Orbital Starport** arc (radial ticks, ceiling watercolor aurora light fields, gliding sector highlight, official brand SVG medallions centered concentrically on the orbital tick curve with independent layer focus) with a **12-layer 3D extruded M Core** (deliberate 3/4 resting tilt showing machined metallic thickness slices before any click, crisp outer rim, and 1.65s 3-stage physical flipping between the front M mark and the dark-slate `L0 HOT` telemetry dial + shockwave ring), **data-driven organic morphing L1 droplets** dynamically grouped by actual non-empty L1 and non-adopted native memory kinds (empty pill when none) with hover tooltip cards and calm column-aligned **zero-gravity L2→L1 liquid condensation drops** (meniscus lift, concave metaball fusion neck, jelly wobble, and concentric absorption ripple), and a **56-bar smooth traveling-wave L2 session archive horizon**. Live hits, 24h replay, and clicks trigger **Dual-Helix Silk Aurora** recall plumes or 3-stage amber archive gravity drops. Ambient motion runs on a constant animation ID (`"gateway-constellation-live"`, `5600ms` linear loop, integer `TAU` harmonics), while 3D flips and click bursts drive a decoupled overlay canvas so the base loop never stutters.
- **`记忆缓存` 2.5D Strata (`cache_strata_canvas.rs`)**: `436px`-tall (`350px` compact) layered isometric overview presenting `L0` (Indigo), `L1` (Teal), and `L2` (Ochre) stacked planes side by side with matched summary cards. Hover transitions run at `220ms` (`ease_out_expo`); clicking any plane drills smoothly (`170ms`) into that tier's full contents.

## Do's and Don'ts

### Do:
- **Do** keep readable workspace cards solid (`#ffffff` Light / `#1a2232` Dark) inside the 86% matte inset glass sheet, confining native blur strictly to the outer chrome.
- **Do** pair every edge-flush child inside a `12px` bordered container with an explicit `11px` inner radius (`rounded_t`/`rounded_l`/`rounded_r`/`rounded_b`) to match GPUI's rectangular clip behavior.
- **Do** maintain the `11px` typographic hard floor across all labels, timestamps, badges, and chart axes, and keep `Theme.font_size` pinned at `16px`.
- **Do** express L0 budget consumption with semantic health pills (`轻量 · 预算充裕`, etc.) plus exact monospace token counts (`~X / 4,000 tok`).
- **Do** use plain, calm bilingual (`zh-CN` / `en`) engineering copy tailored to Operate-mode scanning, with concise labels and zero instructional filler. Keep both `crates/memory-gui/locales/zh-CN.yml` and `en.yml` in sync.
- **Do** test both Light and Dark appearances against dark and light wallpapers so luminous milk glass (`rgba(240, 244, 250, 0.80)`) and ink contrast stay crisp.
- **Do** drive continuous ambient canvas loops with a constant `ElementId` and strictly integer multiples of `TAU` / `1.0`, freezing frames in `--demo` mode.
- **Do** use full-perimeter `1px` soft bordered `notice_banner` containers for alerts and status notices.
- **Do** keep every spacing call on the `4px` `SPACE_*` scale (`4 / 8 / 12 / 16 / 20 / 24px`) and match header horizontal padding with the scroll body (`24px` normal, `16px` compact).

### Don't:
- **Don't** stack redundant paddings, margins, and gaps across nested containers (compute combined visual distance instead, especially around hairline dividers).
- **Don't** introduce sci-fi telemetry terminology (`神经能量蒸馏`, `蒸馏核`, `突触`, `会话海洋`, `开场热核`) anywhere in UI headings, labels, tooltips, or empty states.
- **Don't** use completion-style progress bars for L0 token budgets; low utilization reads visually as an incomplete task.
- **Don't** paint murky low-opacity light-mode glass (such as 40% gray) behind sidebar navigation text.
- **Don't** add drop shadows to regular cards, wells, buttons, or pills; shadows belong strictly to floating modals, the command palette, and toasts.
- **Don't** use thick colored left/top side-stripe accent bars on banners or cards.
- **Don't** place transparent `Theme::colors.background` behind `gpui-component` inputs, segmented tabs, checkboxes, or dialogs.
- **Don't** format changing frame or state counters into loop animation IDs, which resets animation phase and causes visible flicker.
- **Don't** crowd views with multi-paragraph documentation prose or expose raw SQLite tables as the primary user experience.
