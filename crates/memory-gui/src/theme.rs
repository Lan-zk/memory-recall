//! Nordic Mist (北欧雾蓝) design tokens, theme bootstrap, and shared UI primitives.
//!
//! Strictly implements `docs/design/nordic-gpui-spec.md`:
//! - Single-elevation discipline: resting cards use 1px border only; shadows are reserved
//!   for floating overlays (`Dialog`, Command Palette, Toast) and active segmented pills.
//! - Hard 11px floor on all functional UI text (12px preferred for CJK nav/buttons/pills).
//! - Hue-derived secondary ink on every tinted surface.
//! - Zero gradients, zero fake traffic lights, zero side-stripe accent bars, zero emoji icons.

use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable, Theme};
use gpui_kit::*;

// ---------------------------------------------------------------------------
// Motion Easing (matches impeccable/reference/animate.md)
// ---------------------------------------------------------------------------
pub fn ease_out_expo(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else if t <= 0.0 {
        0.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * t)
    }
}

// ---------------------------------------------------------------------------
// Surface & Border Tokens
// ---------------------------------------------------------------------------
pub const BG_CANVAS: u32 = 0xeaf0f6;
pub const BG_SIDEBAR: u32 = 0xe0e8f1;
pub const BG_LIST_COL: u32 = 0xf2f6fb;
pub const BG_CARD: u32 = 0xffffff;
pub const BG_SOFT: u32 = 0xf8fafd;
pub const BG_WELL: u32 = 0xf1f5f9;
pub const BG_HOVER: u32 = 0xe6eef7;
pub const BG_SELECTED: u32 = 0xdbeafe;
pub const BG_BACKDROP: u32 = 0x0f172a5c;

pub const BORDER_SOFT: u32 = 0xdbe3ed;
pub const BORDER: u32 = 0xcbd5e1;
pub const BORDER_CONTROL: u32 = 0x748499;
pub const BORDER_STRONG: u32 = 0x64748b;
pub const BORDER_FOCUS: u32 = 0x4f46e5;
pub const BORDER_SELECTED: u32 = 0x6366f1;

// ---------------------------------------------------------------------------
// Ink Hierarchy (3-tier: Focal L1 -> Primary L2 -> Quiet Slate L3)
// ---------------------------------------------------------------------------
pub const INK_FOCAL: u32 = 0x0f172a;
pub const INK: u32 = 0x1e293b;
pub const INK_2: u32 = 0x334155;
pub const INK_MUTED: u32 = 0x526378;
pub const INK_DISABLED: u32 = 0x5b6b80;
pub const INK_INVERSE: u32 = 0xf8fafc;

// ---------------------------------------------------------------------------
// Brand & Semantic Accents (with Hue-Derived Secondary Inks)
// ---------------------------------------------------------------------------
pub const INDIGO: u32 = 0x4f46e5;
pub const INDIGO_HOVER: u32 = 0x4338ca;
pub const INDIGO_ACTIVE: u32 = 0x3730a3;
pub const INDIGO_SOFT: u32 = 0xe0e7ff;
pub const INDIGO_WASH: u32 = 0xeef2ff;
pub const INDIGO_BORDER: u32 = 0xc7d2fe;
pub const INDIGO_META: u32 = 0x3f4f73;

pub const TEAL: u32 = 0x0f766e;
pub const TEAL_SOFT: u32 = 0xccfbf1;
pub const TEAL_BORDER: u32 = 0x5eead4;

pub const OCHRE: u32 = 0x92400e;
pub const OCHRE_SOFT: u32 = 0xfef3c7;
pub const OCHRE_BORDER: u32 = 0xd97706;
pub const OCHRE_SUBTLE_BORDER: u32 = 0xfcd34d;
pub const OCHRE_META: u32 = 0x78350f;
pub const STAR_GOLD: u32 = 0xb45309;

pub const OK: u32 = 0x065f46;
pub const OK_SWITCH: u32 = 0x047857;
pub const OK_DOT: u32 = 0x059669;
pub const OK_SOFT: u32 = 0xd1fae5;
pub const OK_BORDER: u32 = 0x6ee7b7;
pub const OK_META: u32 = 0x064e3b;

pub const ROSE: u32 = 0xbe123c;
pub const ROSE_SOFT: u32 = 0xffe4e6;
pub const ROSE_BORDER: u32 = 0xfda4af;
pub const ROSE_STRONG_BORDER: u32 = 0xe11d48;

pub const DIFF_ADD_BG: u32 = 0xdcfce7;
pub const DIFF_ADD_FG: u32 = 0x166534;
pub const DIFF_REM_BG: u32 = 0xffe4e6;
pub const DIFF_REM_FG: u32 = 0x9f1239;

pub const DOT_IDLE: u32 = 0x64748b;

// ---------------------------------------------------------------------------
// Typography Scale (11px hard floor; theme.font_size stays 16px!)
// Clear 3-tier hierarchy: L1 18-19px Bold / L2 13.5px / L3 11.5-12px muted
// ---------------------------------------------------------------------------
pub const FONT_PAGE_TITLE: f32 = 19.0;
pub const FONT_SECTION_TITLE: f32 = 18.0;
pub const FONT_CARD_TITLE: f32 = 13.5;
pub const FONT_BODY: f32 = 13.5;
pub const FONT_UI_SM: f32 = 12.0;
pub const FONT_CAPTION: f32 = 11.5;
pub const FONT_MONO_BODY: f32 = 12.0;
pub const FONT_MONO_META: f32 = 11.0;

#[cfg(target_os = "macos")]
pub const UI_FONT: &str = ".SystemUIFont";
#[cfg(target_os = "windows")]
pub const UI_FONT: &str = "Segoe UI";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const UI_FONT: &str = "sans-serif";

#[cfg(target_os = "macos")]
pub const MONO_FONT: &str = "Menlo";
#[cfg(target_os = "windows")]
pub const MONO_FONT: &str = "Consolas";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const MONO_FONT: &str = "monospace";

#[cfg(target_os = "macos")]
pub const PALETTE_SHORTCUT_LABEL: &str = "⌘K";
#[cfg(not(target_os = "macos"))]
pub const PALETTE_SHORTCUT_LABEL: &str = "Ctrl+K";

pub fn apply_nordic_mist_theme(cx: &mut App) {
    Theme::update(cx, |theme| {
        // Leave theme.font_size at px(16.) so Root::render preserves 1rem = 16px for gpui-component.
        theme.font_family = UI_FONT.into();
        theme.mono_font_family = MONO_FONT.into();
        theme.mono_font_size = px(FONT_MONO_BODY);
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
        theme.shadow = false;
        theme.focus_ring = true;

        let c = &mut theme.colors;
        c.background = rgb(BG_CANVAS).into();
        c.foreground = rgb(INK).into();
        c.sidebar = rgb(BG_SIDEBAR).into();
        c.sidebar_foreground = rgb(INK_2).into();
        c.sidebar_border = rgb(BORDER).into();
        c.sidebar_accent = rgb(BG_HOVER).into();
        c.sidebar_accent_foreground = rgb(INK).into();
        c.sidebar_primary = rgb(INDIGO).into();
        c.sidebar_primary_foreground = rgb(BG_CARD).into();
        c.title_bar = rgb(BG_SIDEBAR).into();
        c.title_bar_border = rgb(BORDER).into();
        c.status_bar = rgb(BG_SIDEBAR).into();
        c.status_bar_border = rgb(BORDER).into();
        c.border = rgb(BORDER).into();
        c.input = rgb(BORDER_CONTROL).into();
        c.ring = rgb(BORDER_FOCUS).into();
        c.caret = rgb(BORDER_FOCUS).into();
        c.selection = rgb(BG_SELECTED).into();
        c.muted = rgb(BG_WELL).into();
        c.muted_foreground = rgb(INK_MUTED).into();
        c.accent = rgb(BG_HOVER).into();
        c.accent_foreground = rgb(INK).into();
        c.popover = rgb(BG_CARD).into();
        c.popover_foreground = rgb(INK).into();
        c.overlay = rgba(BG_BACKDROP).into();
        c.primary = rgb(INDIGO).into();
        c.primary_hover = rgb(INDIGO_HOVER).into();
        c.primary_active = rgb(INDIGO_ACTIVE).into();
        c.primary_foreground = rgb(BG_CARD).into();
        c.secondary = rgb(BG_CARD).into();
        c.secondary_hover = rgb(BG_HOVER).into();
        c.secondary_active = rgb(BORDER_SOFT).into();
        c.secondary_foreground = rgb(INK).into();
        c.button = rgb(BG_CARD).into();
        c.button_hover = rgb(BG_HOVER).into();
        c.button_active = rgb(BORDER_SOFT).into();
        c.button_foreground = rgb(INK).into();
        c.button_primary = rgb(INDIGO).into();
        c.button_primary_hover = rgb(INDIGO_HOVER).into();
        c.button_primary_active = rgb(INDIGO_ACTIVE).into();
        c.button_primary_foreground = rgb(BG_CARD).into();
        c.info = rgb(INDIGO_ACTIVE).into();
        c.info_foreground = rgb(BG_CARD).into();
        c.success = rgb(OK).into();
        c.success_foreground = rgb(BG_CARD).into();
        c.warning = rgb(OCHRE).into();
        c.warning_foreground = rgb(BG_CARD).into();
        c.danger = rgb(ROSE).into();
        c.danger_foreground = rgb(BG_CARD).into();
        c.link = rgb(INDIGO_ACTIVE).into();
        c.link_hover = rgb(INDIGO_HOVER).into();
        c.link_active = rgb(0x312e81).into();
        c.switch = rgb(0x94a3b8).into();
        c.switch_thumb = rgb(BG_CARD).into();
        c.tab_bar = rgb(0xe2e8f0).into();
        c.tab_bar_segmented = rgb(0xe2e8f0).into();
        c.tab = gpui::transparent_black();
        c.tab_foreground = rgb(INK_MUTED).into();
        c.tab_active = rgb(BG_CARD).into();
        c.tab_active_foreground = rgb(INK).into();
        c.list = rgb(BG_LIST_COL).into();
        c.list_head = rgb(BG_WELL).into();
        c.list_even = rgb(BG_SOFT).into();
        c.list_hover = rgb(BG_HOVER).into();
        c.list_active = rgb(BG_CARD).into();
        c.list_active_border = rgb(BORDER_SELECTED).into();
        c.list_highlight_foreground = rgb(INDIGO_ACTIVE).into();
        c.table = rgb(BG_CARD).into();
        c.table_head = rgb(BG_WELL).into();
        c.table_head_foreground = rgb(INK_2).into();
        c.table_even = rgb(BG_SOFT).into();
        c.table_hover = rgb(BG_HOVER).into();
        c.table_active = rgb(INDIGO_WASH).into();
        c.table_active_border = rgb(BORDER_SELECTED).into();
        c.table_row_border = rgb(BORDER_SOFT).into();
        c.scrollbar = gpui::transparent_black();
        c.scrollbar_thumb = rgba(0x47586c52).into();
        c.scrollbar_thumb_hover = rgba(0x47586c80).into();
    });
}

// ---------------------------------------------------------------------------
// Shadows (GPUI blur_radius is Gaussian sigma = CSS blur / 2)
// ---------------------------------------------------------------------------
pub fn modal_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(12.), rgba(0x0f172a2e).into())
            .blur_radius(px(15.))
            .spread_radius(px(-6.)),
        BoxShadow::new(px(0.), px(0.), rgba(0x0f172a1a).into())
            .blur_radius(px(0.))
            .spread_radius(px(1.)),
    ]
}

pub fn toast_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(6.), rgba(0x0f172a33).into())
        .blur_radius(px(7.))
        .spread_radius(px(-3.))]
}

// ---------------------------------------------------------------------------
// Shared Primitives
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillTone {
    Neutral,
    Accent,
    Teal,
    Ochre,
    Ok,
    Rose,
}

impl PillTone {
    pub fn colors(self) -> (u32, u32, u32) {
        match self {
            PillTone::Neutral => (BG_WELL, INK_2, BORDER_SOFT),
            PillTone::Accent => (INDIGO_SOFT, INDIGO_ACTIVE, INDIGO_BORDER),
            PillTone::Teal => (TEAL_SOFT, TEAL, TEAL_BORDER),
            PillTone::Ochre => (OCHRE_SOFT, OCHRE, OCHRE_SUBTLE_BORDER),
            PillTone::Ok => (OK_SOFT, OK, OK_BORDER),
            PillTone::Rose => (ROSE_SOFT, ROSE, ROSE_BORDER),
        }
    }
}

/// Inline rounded pill (NOT `gpui_component::Badge`, which is an absolute overlay dot).
pub fn pill(label: impl Into<SharedString>, tone: PillTone) -> Div {
    let (bg, fg, brd) = tone.colors();
    h_flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(2.))
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .text_color(rgb(fg))
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(15.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(label.into())
}

pub fn pill_with_icon(
    icon: IconName,
    label: impl Into<SharedString>,
    tone: PillTone,
) -> Div {
    let (bg, fg, brd) = tone.colors();
    h_flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(2.))
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .text_color(rgb(fg))
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(15.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(Icon::new(icon).xsmall().text_color(rgb(fg)))
        .child(label.into())
}

pub fn mono_pill(label: impl Into<SharedString>) -> Div {
    pill(label, PillTone::Neutral).font_family(MONO_FONT)
}

pub fn agent_short_name(agent: &str) -> &'static str {
    match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => "Claude Code",
        "codex" | "codex-cli" => "Codex CLI",
        "dsh" => "DSH",
        "opencode" => "OpenCode",
        "antigravity" | "agy" | "orca" => "Antigravity",
        "zcode" => "ZCode",
        "generic" => "自定义",
        "manual" => "手动",
        _ => "其他",
    }
}

pub fn agent_chip_colors(agent: &str) -> (u32, u32, u32) {
    match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => (0xfef3c7, 0x92400e, 0xfcd34d),
        "codex" | "codex-cli" => (0xd1fae5, 0x065f46, 0x6ee7b7),
        "dsh" => (0xe0f2fe, 0x075985, 0x7dd3fc),
        "opencode" => (0xede9fe, 0x5b21b6, 0xc4b5fd),
        "antigravity" | "agy" | "orca" => (0xfce7f3, 0x9d174d, 0xf9a8d4),
        "zcode" => (0xe2e8f0, 0x475569, 0xcbd5e1),
        _ => (BG_WELL, INK_2, BORDER_SOFT),
    }
}

pub fn agent_chip(agent: &str) -> Div {
    let (bg, fg, brd) = agent_chip_colors(agent);
    h_flex()
        .items_center()
        .px(px(7.))
        .py(px(1.5))
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .text_color(rgb(fg))
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(15.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(agent_short_name(agent))
}

pub fn status_dot(color_hex: u32) -> Div {
    div()
        .size(px(7.))
        .rounded_full()
        .bg(rgb(color_hex))
        .flex_shrink_0()
}

pub fn card_surface() -> Div {
    v_flex()
        .bg(rgb(BG_CARD))
        .border_1()
        .border_color(rgb(BORDER_SOFT))
        .rounded(px(12.))
        .p(px(14.))
}

pub fn tonal_well() -> Div {
    v_flex()
        .bg(rgb(BG_SOFT))
        .rounded(px(8.))
        .p(px(10.))
}

pub fn code_well() -> Div {
    v_flex()
        .bg(rgb(BG_WELL))
        .rounded(px(8.))
        .p(px(10.))
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_BODY))
        .line_height(px(18.))
        .text_color(rgb(INK_2))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    Teal,
    Ochre,
    Ok,
    Danger,
    DangerSolid,
}

/// Crisp Nordic Mist button with uniform hover, active, disabled, and icon geometry.
/// Single elevation (border only, no blurred shadows on resting buttons).
pub fn action_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    icon: Option<IconName>,
    compact: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, fg, brd, hover_bg, active_bg, hover_brd) = match kind {
        BtnKind::Primary => (INDIGO, BG_CARD, INDIGO, INDIGO_HOVER, INDIGO_ACTIVE, INDIGO_HOVER),
        BtnKind::Secondary => (BG_CARD, INK, BORDER, BG_HOVER, BORDER_SOFT, BORDER_STRONG),
        BtnKind::Ghost => (BG_SOFT, INK_2, BG_SOFT, BG_HOVER, BORDER_SOFT, BG_HOVER),
        BtnKind::Teal => (TEAL_SOFT, TEAL, TEAL_BORDER, 0xb2f5ea, 0x99f6e4, TEAL),
        BtnKind::Ochre => (OCHRE_SOFT, OCHRE, OCHRE_BORDER, 0xfde68a, 0xfcd34d, OCHRE),
        BtnKind::Ok => (OK_SOFT, OK, OK_BORDER, 0xa7f3d0, 0x6ee7b7, OK),
        BtnKind::Danger => (ROSE_SOFT, ROSE, ROSE_BORDER, 0xfecdd3, 0xfda4af, ROSE_STRONG_BORDER),
        BtnKind::DangerSolid => (ROSE, BG_CARD, ROSE, 0x9f1239, 0x881337, 0x9f1239),
    };

    let height = if compact { px(26.) } else { px(30.) };
    let pad_x = if compact { px(9.) } else { px(12.) };
    let font_sz = if compact { px(FONT_CAPTION) } else { px(FONT_UI_SM) };

    let base_bg = if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if disabled {
        rgb(BG_WELL).into()
    } else {
        rgb(bg).into()
    };
    let base_brd = if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if disabled {
        rgb(BORDER_SOFT).into()
    } else {
        rgb(brd).into()
    };
    let text_col = if disabled { INK_DISABLED } else { fg };

    let label_str: SharedString = label.into();
    let mut el = div()
        .id(id.into())
        .aria_label(label_str.clone())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .h(height)
        .px(pad_x)
        .rounded(px(if compact { 6. } else { 8. }))
        .bg(base_bg)
        .border_1()
        .border_color(base_brd)
        .text_color(rgb(text_col))
        .text_size(font_sz)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .flex_shrink_0();

    if let Some(ic) = icon {
        let icon_el = if compact {
            Icon::new(ic).xsmall()
        } else {
            Icon::new(ic).small()
        };
        el = el.child(icon_el.text_color(rgb(text_col)));
    }
    el = el.child(label_str);

    if disabled {
        el.cursor_default()
    } else {
        let hover_border = if matches!(kind, BtnKind::Ghost) {
            gpui::transparent_black()
        } else {
            rgb(hover_brd).into()
        };
        el.cursor_pointer()
            .hover(move |s| s.bg(rgb(hover_bg)).border_color(hover_border))
            .active(move |s| s.bg(rgb(active_bg)))
            .on_click(on_click)
    }
}

/// Compact ghost button for transparent rows (sidebar/toolbar/inline cards).
pub fn ghost_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Option<IconName>,
    compact: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    action_btn(id, label, BtnKind::Ghost, icon, compact, false, on_click)
}

/// Button with built-in `Spinner` (honors `reduce_motion`) while `loading` is true.
pub fn spinner_action_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    icon: Option<IconName>,
    compact: bool,
    loading: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let is_disabled = disabled || loading;
    let (bg, fg, brd, hover_bg, active_bg, hover_brd) = match kind {
        BtnKind::Primary => (INDIGO, BG_CARD, INDIGO, INDIGO_HOVER, INDIGO_ACTIVE, INDIGO_HOVER),
        BtnKind::Secondary => (BG_CARD, INK, BORDER, BG_HOVER, BORDER_SOFT, BORDER_STRONG),
        BtnKind::Ghost => (BG_SOFT, INK_2, BG_SOFT, BG_HOVER, BORDER_SOFT, BG_HOVER),
        BtnKind::Teal => (TEAL_SOFT, TEAL, TEAL_BORDER, 0xb2f5ea, 0x99f6e4, TEAL),
        BtnKind::Ochre => (OCHRE_SOFT, OCHRE, OCHRE_BORDER, 0xfde68a, 0xfcd34d, OCHRE),
        BtnKind::Ok => (OK_SOFT, OK, OK_BORDER, 0xa7f3d0, 0x6ee7b7, OK),
        BtnKind::Danger => (ROSE_SOFT, ROSE, ROSE_BORDER, 0xfecdd3, 0xfda4af, ROSE_STRONG_BORDER),
        BtnKind::DangerSolid => (ROSE, BG_CARD, ROSE, 0x9f1239, 0x881337, 0x9f1239),
    };

    let height = if compact { px(26.) } else { px(30.) };
    let pad_x = if compact { px(9.) } else { px(12.) };
    let font_sz = if compact { px(FONT_CAPTION) } else { px(FONT_UI_SM) };

    let base_bg = if loading && matches!(kind, BtnKind::Primary) {
        rgb(INDIGO).into()
    } else if loading && matches!(kind, BtnKind::DangerSolid) {
        rgb(ROSE).into()
    } else if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if is_disabled && !loading {
        rgb(BG_WELL).into()
    } else {
        rgb(bg).into()
    };
    let base_brd = if loading && matches!(kind, BtnKind::Primary) {
        rgb(INDIGO).into()
    } else if loading && matches!(kind, BtnKind::DangerSolid) {
        rgb(ROSE).into()
    } else if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if is_disabled && !loading {
        rgb(BORDER_SOFT).into()
    } else {
        rgb(brd).into()
    };
    let text_col = if is_disabled && !loading {
        INK_DISABLED
    } else {
        fg
    };

    let label_str: SharedString = label.into();
    let mut el = div()
        .id(id.into())
        .aria_label(label_str.clone())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .h(height)
        .px(pad_x)
        .rounded(px(if compact { 6. } else { 8. }))
        .bg(base_bg)
        .border_1()
        .border_color(base_brd)
        .text_color(rgb(text_col))
        .text_size(font_sz)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .flex_shrink_0();

    if loading {
        el = el.child(Spinner::new().xsmall().color(Hsla::from(rgb(text_col))));
    } else if let Some(ic) = icon {
        let icon_el = if compact {
            Icon::new(ic).xsmall()
        } else {
            Icon::new(ic).small()
        };
        el = el.child(icon_el.text_color(rgb(text_col)));
    }
    el = el.child(label_str);

    if is_disabled {
        el.cursor_default()
    } else {
        let hover_border = if matches!(kind, BtnKind::Ghost) {
            gpui::transparent_black()
        } else {
            rgb(hover_brd).into()
        };
        el.cursor_pointer()
            .hover(move |s| s.bg(rgb(hover_bg)).border_color(hover_border))
            .active(move |s| s.bg(rgb(active_bg)))
            .on_click(on_click)
    }
}

/// Square icon-only button for compact toolbars and action rows.
pub fn icon_action_btn(
    id: impl Into<ElementId>,
    aria_label: impl Into<SharedString>,
    icon: IconName,
    kind: BtnKind,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, fg, brd, hover_bg, active_bg, hover_brd) = match kind {
        BtnKind::Primary => (INDIGO, BG_CARD, INDIGO, INDIGO_HOVER, INDIGO_ACTIVE, INDIGO_HOVER),
        BtnKind::Secondary => (BG_CARD, INK_2, BORDER, BG_HOVER, BORDER_SOFT, BORDER_STRONG),
        _ => (BG_SOFT, INK_2, BG_SOFT, BG_HOVER, BORDER_SOFT, BG_HOVER),
    };
    let text_col = if disabled { INK_DISABLED } else { fg };
    let el = div()
        .id(id.into())
        .aria_label(aria_label.into())
        .size(px(30.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(if matches!(kind, BtnKind::Ghost) {
            gpui::transparent_black()
        } else if disabled {
            rgb(BG_WELL).into()
        } else {
            rgb(bg).into()
        })
        .border_1()
        .border_color(if matches!(kind, BtnKind::Ghost) {
            gpui::transparent_black()
        } else if disabled {
            rgb(BORDER_SOFT).into()
        } else {
            rgb(brd).into()
        })
        .child(Icon::new(icon).small().text_color(rgb(text_col)));

    if disabled {
        el.cursor_default()
    } else {
        let hover_border = if matches!(kind, BtnKind::Ghost) {
            gpui::transparent_black()
        } else {
            rgb(hover_brd).into()
        };
        el.cursor_pointer()
            .hover(move |s| s.bg(rgb(hover_bg)).border_color(hover_border))
            .active(move |s| s.bg(rgb(active_bg)))
            .on_click(on_click)
    }
}

/// Soft Nordic Mist info/ok/warn/error banner without side-stripe accent bars.
pub fn notice_banner(
    icon: IconName,
    tone: PillTone,
    message: impl Into<SharedString>,
) -> Div {
    let (bg, fg, brd) = tone.colors();
    h_flex()
        .items_start()
        .gap(px(8.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(8.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .text_color(rgb(fg))
        .text_size(px(FONT_UI_SM))
        .line_height(px(17.))
        .child(Icon::new(icon).small().text_color(rgb(fg)).mt(px(1.)).flex_shrink_0())
        .child(div().flex_1().min_w_0().child(message.into()))
}

pub fn empty_state_card(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    action: Option<AnyElement>,
) -> Div {
    let mut box_el = v_flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(24.))
        .rounded(px(12.))
        .bg(rgb(BG_SOFT))
        .border_1()
        .border_color(rgb(BORDER_SOFT))
        .child(
            div()
                .size(px(36.))
                .rounded_full()
                .bg(rgb(BG_WELL))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).text_color(rgb(INK_MUTED))),
        )
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(INK_MUTED))
                .max_w(px(380.))
                .child(description.into()),
        );
    if let Some(btn) = action {
        box_el = box_el.child(div().pt(px(4.)).child(btn));
    }
    box_el
}

pub fn memory_kind_label(kind: &str) -> &'static str {
    match kind {
        "decision" => "已决定",
        "pitfall" => "避坑",
        "rule" => "经验规则",
        "verify" => "待验证",
        "handoff" => "交接",
        "brief" => "简报",
        "preference" => "个人偏好",
        _ => "记忆",
    }
}

pub fn memory_kind_tone(kind: &str) -> PillTone {
    match kind {
        "pitfall" => PillTone::Teal,
        "handoff" | "verify" => PillTone::Ochre,
        "preference" => PillTone::Teal,
        _ => PillTone::Accent,
    }
}
