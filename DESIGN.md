---
name: Memory Recall
description: Mica Quiet (云母静室 · 外虚内实) Nordic Fog Blue desktop design system for cross-agent memory orchestration and session handoff.
colors:
  indigo-primary: "#4f46e5"
  indigo-hover: "#4338ca"
  indigo-active: "#3730a3"
  indigo-soft: "#e0e7ff"
  indigo-border: "#c7d2fe"
  indigo-primary-dark: "#6366f1"
  indigo-hover-dark: "#818cf8"
  indigo-soft-dark: "#1f254a"
  indigo-border-dark: "#3b4482"
  teal-index: "#0f766e"
  teal-soft: "#ccfbf1"
  teal-border: "#5eead4"
  teal-index-dark: "#2dd4bf"
  teal-soft-dark: "#102e30"
  teal-border-dark: "#1e5e5a"
  ochre-archive: "#92400e"
  ochre-soft: "#fef3c7"
  ochre-border: "#d97706"
  ochre-archive-dark: "#fbbf24"
  ochre-soft-dark: "#332510"
  ochre-border-dark: "#785216"
  emerald-live: "#065f46"
  emerald-dot: "#059669"
  emerald-soft: "#d1fae5"
  emerald-border: "#6ee7b7"
  emerald-live-dark: "#34d399"
  emerald-dot-dark: "#10b981"
  emerald-soft-dark: "#0e2d24"
  emerald-border-dark: "#1c5c46"
  rose-danger: "#be123c"
  rose-soft: "#ffe4e6"
  rose-border: "#fda4af"
  rose-danger-dark: "#fb7185"
  rose-soft-dark: "#361520"
  rose-border-dark: "#7f2239"
  chrome-frost-light: "rgba(240, 244, 250, 0.80)"
  inset-glass-light: "rgba(248, 250, 252, 0.86)"
  surface-card-light: "#ffffff"
  surface-soft-light: "#f8fafd"
  surface-well-light: "#eef3f8"
  surface-hover-light: "#e6eef7"
  surface-selected-light: "#dbeafe"
  border-soft-light: "#e2e8f0"
  border-light: "#cbd5e1"
  ink-focal-light: "#0f172a"
  ink-body-light: "#1e293b"
  ink-secondary-light: "#334155"
  ink-muted-light: "#4b5b70"
  chrome-frost-dark: "rgba(11, 16, 27, 0.60)"
  inset-glass-dark: "rgba(19, 25, 38, 0.86)"
  surface-card-dark: "#1a2232"
  surface-soft-dark: "#161d2b"
  surface-well-dark: "#202a3d"
  surface-hover-dark: "#263248"
  surface-selected-dark: "#1e3354"
  border-soft-dark: "#263248"
  border-dark: "#33425c"
  ink-focal-dark: "#f1f5f9"
  ink-body-dark: "#e2e8f0"
  ink-secondary-dark: "#cbd5e1"
  ink-muted-dark: "#94a3b8"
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
  xs: "4px"
  sm: "6px"
  md: "8px"
  control: "10px"
  gutter: "12px"
  card: "14px"
  empty: "24px"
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
    padding: "2px 8px"
  pill-teal:
    backgroundColor: "{colors.teal-soft}"
    textColor: "{colors.teal-index}"
    typography: "caption"
    rounded: "{rounded.pill}"
    padding: "2px 8px"
  pill-ochre:
    backgroundColor: "{colors.ochre-soft}"
    textColor: "{colors.ochre-archive}"
    typography: "caption"
    rounded: "{rounded.pill}"
    padding: "2px 8px"
  card-surface:
    backgroundColor: "{colors.surface-card-light}"
    textColor: "{colors.ink-body-light}"
    rounded: "{rounded.lg}"
    padding: "14px"
  tonal-well:
    backgroundColor: "{colors.surface-soft-light}"
    textColor: "{colors.ink-body-light}"
    rounded: "{rounded.md}"
    padding: "10px"
  code-well:
    backgroundColor: "{colors.surface-well-light}"
    textColor: "{colors.ink-secondary-light}"
    typography: "mono-body"
    rounded: "{rounded.md}"
    padding: "10px"
  nav-item-active:
    backgroundColor: "{colors.surface-card-light}"
    textColor: "{colors.ink-focal-light}"
    typography: "ui-sm"
    rounded: "{rounded.nav}"
    padding: "0 10px"
  status-dot:
    backgroundColor: "{colors.emerald-dot}"
    rounded: "{rounded.pill}"
    size: "7px"
---

# Design System: Memory Recall

## Overview
**Creative North Star: "Mica Quiet (云母静室 · 外虚内实)"**

Memory Recall is an Operate-mode native desktop workbench built with Rust and GPUI for coding-agent developers. Its Nordic cool-slate glass shell borrows atmosphere from the operating system (`WindowBackgroundAppearance::Blurred` on macOS, `MicaBackdrop` on Windows) along the outer perimeter—titlebar, left navigation rail, and status bar—while anchoring daily reading and action inside a quiet matte floating inset sheet (~86% opacity) and crisp, opaque inner cards. The material contract is intentional: the frame breathes with the desktop, and the workspace stays utterly calm and high-contrast over any wallpaper.

Every visual choice prioritizes low-intervention clarity over spectacle or raw database exposure. Controls use plain engineering Chinese labels and semantic status pills rather than manual-like walls of explanatory prose. Sci-fi telemetry vocabulary (`神经能量蒸馏`, `蒸馏核`, `突触`, `会话海洋`, `开场热核`), murky light-mode glass that swallows sidebar contrast, raw SQLite-table aesthetics, and misleading completion-style progress bars for token budgets are explicitly rejected.

The app adapts automatically to OS Light and Dark appearances (`System` default, with explicit `Light` and `Dark` overrides in Settings), anchored by the geometric **E · 折翼书签 M** brand mark rendered natively via GPU vector paths.

**Key Characteristics:**
- **Outer-frost, inner-clarity**: Frosted outer chrome over native OS blur frames a matte floating inset sheet and solid opaque inner cards.
- **Nordic Fog Blue palette**: Cool slate neutrals pair with electric indigo (`L0`), deep teal (`L1`), and warm ochre (`L2`) for instant tier recognition.
- **Flat tonal layering**: Zero drop shadows on cards; crisp 1px borders and subtle surface steps define hierarchy, reserving shadows exclusively for floating modals and toasts.
- **Operate-mode restraint**: Compact controls (26–30px height), 11px typographic hard floor, monospace numerals/paths, and minimal prose.
- **Cohesive live motion**: Fast `ease_out_expo` view/drill transitions (130–220ms) paired with seamless integer-harmonic ambient motion in the constellation flow canvas, frozen in `--demo` mode.

## Colors
The Nordic Fog Blue palette pairs high-legibility cool slates with disciplined semantic hues that map directly onto the three-tier memory architecture (`L0` / `L1` / `L2`), connection liveness, and destructive actions. Canonical source of truth lives in `crates/memory-gui/src/theme.rs` (`LIGHT_PALETTE` and `DARK_PALETTE`).

### Primary
- **Electric Indigo** (`#4f46e5` Light / `#6366f1` Dark): Primary actions, active focus rings, and the **L0 (Hot Brief / 开场热缓存)** memory tier. Hover shifts to `#4338ca` (Light) or `#818cf8` (Dark); soft tinted fills use `#e0e7ff` (Light) or `#1f254a` (Dark) with `#c7d2fe` / `#3b4482` hairline borders.
- **Indigo Active Ink** (`#3730a3` Light / `#a5b4fc` Dark): High-contrast label text inside soft indigo pills and active links.

### Secondary
- **Deep Teal** (`#0f766e` Light / `#2dd4bf` Dark): Represents the **L1 (Memory Index / 记忆索引)** tier, pitfalls, and personal preferences. Soft pill surfaces use `#ccfbf1` / `#102e30` with `#5eead4` / `#1e5e5a` borders.
- **Warm Ochre** (`#92400e` Light / `#fbbf24` Dark): Represents the **L2 (Session Archive / 会话归档)** tier, pending verifications, handoffs, and warning notices. Soft surfaces use `#fef3c7` / `#332510` with `#d97706` / `#785216` borders.

### Tertiary
- **Emerald Live** (`#065f46` ink, `#059669` dot Light / `#34d399` ink, `#10b981` dot Dark): Active listeners, successful AI connectivity tests, wired agents, and healthy L0 budgets. Soft fills use `#d1fae5` / `#0e2d24` with `#6ee7b7` / `#1c5c46` borders.
- **Rose Danger** (`#be123c` Light / `#fb7185` Dark): Failed runs, test errors, error dots, and destructive uninstall/delete controls. Soft fills use `#ffe4e6` / `#361520` with `#fda4af` / `#7f2239` borders.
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
- **Frosted Outer Chrome** (`rgba(240, 244, 250, 0.80)` Light / `rgba(11, 16, 27, 0.60)` Dark): Single-layer translucent wash over native OS blur. Titlebar and status bar add an ultra-light tint (`#f4f7fc44` Light / `#00000014` Dark) separated by hairline chrome borders (`#0f172a1c` Light / `#ffffff1c` Dark).
- **Floating Inset Glass** (`rgba(248, 250, 252, 0.86)` Light / `rgba(19, 25, 38, 0.86)` Dark): Main workspace container with subtle inner edge highlight (`#ffffffc4` Light / `#ffffff22` Dark).
- **Opaque Surfaces**: Cards use pure `#ffffff` (Light) or `#1a2232` (Dark). Soft tonal wells use `#f8fafd` / `#161d2b`; recessed code wells use `#eef3f8` / `#202a3d`; hover surfaces step to `#e6eef7` / `#263248`; selected surfaces use `#dbeafe` / `#1e3354`.
- **Borders**: Hairline soft borders `#e2e8f0` / `#263248`, standard borders `#cbd5e1` / `#33425c`, control borders `#748499` / `#4f6382`, strong borders `#64748b`.
- **Three-Tier Ink**: Focal `#0f172a` / `#f1f5f9`, body `#1e293b` / `#e2e8f0`, secondary `#334155` / `#cbd5e1`, muted `#4b5b70` / `#94a3b8`, disabled `#64748b`.
- **Chart Series Palette**: `[#4f46e5, #0f766e, #0369a1, #7c3aed, #b45309, #64748b]` (Light) and `[#818cf8, #2dd4bf, #38bdf8, #c084fc, #fbbf24, #94a3b8]` (Dark).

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
  - **Left Navigation Rail** (frosted transparent over `chrome_rgba`): `214px` wide (`190px` compact). Primary order is fixed as `实时总览` → `记忆缓存` → `会话与交接`, followed by collapsible `本地来源` and `项目档案` groups, plus pinned bottom `连接 Agent` and `设置` rows.
  - **Floating Inset Workspace**: `flex-1` area padded `pr: 8px`, `py: 6px`, enclosing the rounded (`12px`) `bg_inset_rgba` container with a crisp 1px `border_inset_rgba` frame.
  - **Status Bar** (bottom frosted strip): `28px` high with live listener dot, detected source count, last sync timestamp, and instant sync trigger.
- **Page Archetypes & Spacing Rhythm**:
  - **Overview (`实时总览`)**: Full-width `实时记忆流转` constellation canvas (`336px` tall + `36px` min-height Focus Inspector Dock), `24h` hit timeline strip, two-column chart rows (collapsing single-column below `1120px`), and compact agent readiness matrix.
  - **Memory Cache (`记忆缓存`)**: Landing view pairs the 2.5D Strata canvas (`436px` tall, `350px` compact) with matched right-side tier summary cards (`L0` / `L1` / `L2`), drilling down directly into tier detail views.
  - **Sessions & Handoff (`会话与交接`)**: Master-detail split with list column `296px` wide (`222px` compact) prioritizing active and interrupted sessions first.
  - **Settings (`设置`)**: Four segmented tabs (`通用与外观`, `AI 与自动整理`, `来源与同步`, `隐私、备份与卸载`).
  - **Spacing Scale**: `4px` micro gaps, `6px` inset vertical margin and compact button gaps, `8px` inline element spacing and inset right margin, `10px` well padding, `12px` card grid gutters and banner horizontal padding, `14px` card padding (`12px` compact overview padding), `24px` empty-state padding.
  - **Modals**: Centered floating dialogs (`520px`, `540px`, `560px`, `580px`, `620px`, and `700px` for AI Organize) over a translucent backdrop (`#0f172a5c` Light / `#0206178f` Dark).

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
- **Geometry**: Standard height `30px`, horizontal padding `12px`, `8px` radius, `12px` Medium UI label; compact height `26px`, horizontal padding `9px`, `6px` radius, `11.5px` label; icon-only square `30×30px`, `8px` radius.
- **Variants**: `Primary` (solid indigo fill, `#ffffff` Light / `#f8fafc` Dark text), `Secondary` (card fill, standard `border`, `ink` text), `Ghost` (transparent idle fill, `bg_hover` on hover), tinted semantic variants (`Teal`, `Ochre`, `Ok`, `Danger`), and `DangerSolid` (solid rose fill for irreversible confirmations).
- **States**: Hover shifts background and intensifies border; active steps one shade deeper; disabled renders `bg_well` fill, `border_soft` border, and `ink_disabled` text with default cursor. `spinner_action_btn` swaps the icon for an inline `Spinner` while preserving variant fill during loading.

### Pills, Agent Chips & Status Dots (`pill`, `pill_with_icon`, `mono_pill`, `agent_chip`, `status_dot`)
Compact inline markers that carry tier, health, or agent identity without visual clutter.
- **Pills**: Full-pill radius (`9999px`), `2px 8px` padding, `11.5px` Medium text, `1px` soft border matching tone (`Neutral`, `Accent`, `Teal`, `Ochre`, `Ok`, `Rose`). `mono_pill` switches label text to monospace.
- **Agent Chips**: Full-pill radius, `1.5px 7px` padding, `11.5px` Semibold text using the fifteen per-agent hue triads.
- **Status Dots**: `7×7px` solid circles indicating active/wired (`emerald-dot`), capture-only (`teal`), warning/override (`ochre`), error/failed (`rose`), or idle (`#64748b`).

### Cards, Tonal Wells & Notice Banners
Containment surfaces structured around quiet contrast rather than heavy lines or shadows.
- **Card Surface (`card_surface`)**: Solid `bg_card`, `1px` `border_soft`, `12px` radius, `14px` padding.
- **Tonal Well (`tonal_well`)**: Borderless `bg_soft`, `8px` radius, `10px` padding for nested metrics and grouped controls.
- **Code Well (`code_well`)**: Borderless `bg_well`, `8px` radius, `10px` padding, `12px` monospace body (`18px` line-height), `ink_2` color.
- **Notice Banner (`notice_banner`)**: Full-perimeter soft tinted fill with `1px` tone border (no thick left side-stripes), `8px` radius, `9px 12px` padding, leading small icon aligned to the first line.
- **Empty State Card (`empty_state_card`)**: Centered column in `bg_soft`, `1px` `border_soft`, `12px` radius, `24px` padding, `36px` circular `bg_well` icon badge, `13.5px` title, max-width `380px` helper line, and optional action button.

### Inputs, Segmented Tabs, Switches & Modals
Native `gpui-component` controls styled via solid `Theme::colors.background = bg_card` so frosted outer glass never bleeds inside text fields or toggles.
- **Segmented Tabs**: Track uses `#e2e8f0` (Light) / `#202a3d` (Dark); active tab uses solid `bg_card` with `ink_focal` text.
- **Switches**: Off track `#94a3b8` / `#475569`; active track `#047857` / `#10b981`; white circular thumb.
- **Inputs & Focus**: Control borders `#748499` / `#4f6382`; focus ring and caret use `border_focus` (`#4f46e5` / `#818cf8`).
- **Modals**: `12px` radius floating `bg_card` sheets with `modal_shadow()`, locked internal scrolling (wheel events never leak to the underlying page), and `Escape` dismissal when not actively running a task.

### Navigation Rail & Tray Micro-Capsule
Minimal persistent chrome that stays visually lighter than the inset workspace.
- **Sidebar Items**: `7px` radius, `12px` Medium UI label; active item receives elevated solid white/card pill contrast over the frosted rail. Collapsible `本地来源` and `项目档案` sections keep long project lists out of the way of local source status.
- **Tray Micro-Capsule**: Standalone `412×504` frosted popover displaying compact health metrics, recent flow, quick view jumps, and instant sync.

### Signature Canvases
- **`实时记忆流转` Constellation Flow (`route_canvas.rs`)**: `336px`-tall GPU canvas dynamically ranking top agent pills from all 15 local agents (`ALL_ROUTE_AGENTS`) by detection, wiring, recent hits, and session activity, alongside the central **E · 折翼书签 M** gateway tile, a 12-orb `L1 · 记忆索引` constellation, and an `L2 · 会话归档` bar strip anchored directly via luminous sockets. Hovering or pinning any node illuminates its optical circuit and populates the reserved `36px` Focus Inspector Dock below without layout shift. Motion runs on a constant animation ID (`"gateway-constellation-live"`) with a `4200ms` linear loop using strictly integer harmonics of `TAU` / `1.0`.
- **`记忆缓存` 2.5D Strata (`cache_strata_canvas.rs`)**: `436px`-tall (`350px` compact) layered isometric overview presenting `L0` (Indigo), `L1` (Teal), and `L2` (Ochre) stacked planes side by side with matched summary cards. Hover transitions run at `220ms` (`ease_out_expo`); clicking any plane drills smoothly (`170ms`) into that tier's full contents.

## Do's and Don'ts

### Do:
- **Do** keep readable workspace cards solid (`#ffffff` Light / `#1a2232` Dark) inside the 86% matte inset glass sheet, confining native blur strictly to the outer chrome.
- **Do** pair every edge-flush child inside a `12px` bordered container with an explicit `11px` inner radius (`rounded_t`/`rounded_l`/`rounded_r`/`rounded_b`) to match GPUI's rectangular clip behavior.
- **Do** maintain the `11px` typographic hard floor across all labels, timestamps, badges, and chart axes, and keep `Theme.font_size` pinned at `16px`.
- **Do** express L0 budget consumption with semantic health pills (`轻量 · 预算充裕`, etc.) plus exact monospace token counts (`~X / 4,000 tok`).
- **Do** use plain, calm engineering Chinese copy tailored to Operate-mode scanning, with concise labels and zero instructional filler.
- **Do** test both Light and Dark appearances against dark and light wallpapers so luminous milk glass (`rgba(240, 244, 250, 0.80)`) and ink contrast stay crisp.
- **Do** drive continuous ambient canvas loops with a constant `ElementId` and strictly integer multiples of `TAU` / `1.0`, freezing frames in `--demo` mode.
- **Do** use full-perimeter `1px` soft bordered `notice_banner` containers for alerts and status notices.

### Don't:
- **Don't** introduce sci-fi telemetry terminology (`神经能量蒸馏`, `蒸馏核`, `突触`, `会话海洋`, `开场热核`) anywhere in UI headings, labels, tooltips, or empty states.
- **Don't** use completion-style progress bars for L0 token budgets; low utilization reads visually as an incomplete task.
- **Don't** paint murky low-opacity light-mode glass (such as 40% gray) behind sidebar navigation text.
- **Don't** add drop shadows to regular cards, wells, buttons, or pills; shadows belong strictly to floating modals, the command palette, and toasts.
- **Don't** use thick colored left/top side-stripe accent bars on banners or cards.
- **Don't** place transparent `Theme::colors.background` behind `gpui-component` inputs, segmented tabs, checkboxes, or dialogs.
- **Don't** format changing frame or state counters into loop animation IDs, which resets animation phase and causes visible flicker.
- **Don't** crowd views with multi-paragraph documentation prose or expose raw SQLite tables as the primary user experience.
