//! Mica Quiet (云母静室 · 外虚内实) design tokens, Light/Dark reactive theme engine,
//! brand mark, and shared UI primitives.
//!
//! Architecture:
//! - Outer chrome (titlebar, left rail, status bar) uses a single-layer ~40% frosted
//!   rgba tint (`chrome_rgba`) over native OS blur (`WindowBackgroundAppearance::Blurred`
//!   on macOS, `MicaBackdrop` on Windows). A lightweight `TransparentRootSurfacePlugin`
//!   clears `gpui-base` `Root`'s window-surface fill to transparent after `gpui-component`
//!   styles it, so OS blur shines straight through while `Theme::colors.background` stays
//!   crisp `bg_card` for widgets (`TabBar::segmented`, `Input`, `Textarea`, `Checkbox`, `Dialog`).
//! - Main workspace sits inside an ~86% quiet matte glass floating inset sheet
//!   (`bg_inset_rgba` + `border_inset_rgba`) while inner cards stay crisp (`bg_card`)
//!   for zero readability noise over any wallpaper.
//! - Follows OS Light/Dark appearance automatically unless overridden in Settings.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable, Theme, ThemeMode};
use gpui_kit::*;

// ---------------------------------------------------------------------------
// Theme Preference & Reactive Dark/Light State
// ---------------------------------------------------------------------------

static IS_DARK: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn as_config_str(self) -> &'static str {
        match self {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        }
    }

    pub fn index(self) -> usize {
        match self {
            ThemePreference::System => 0,
            ThemePreference::Light => 1,
            ThemePreference::Dark => 2,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => ThemePreference::Light,
            2 => ThemePreference::Dark,
            _ => ThemePreference::System,
        }
    }
}

pub fn parse_theme_preference(raw: &str) -> ThemePreference {
    match raw.trim().to_ascii_lowercase().as_str() {
        "light" => ThemePreference::Light,
        "dark" => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

pub fn resolve_is_dark(pref: ThemePreference, appearance: WindowAppearance) -> bool {
    match pref {
        ThemePreference::Light => false,
        ThemePreference::Dark => true,
        ThemePreference::System => matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

pub fn is_dark_mode() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    // Frosted outer chrome (RGBA)
    pub chrome_rgba: u32,
    pub titlebar_rgba: u32,
    pub sidebar_rgba: u32,
    pub statusbar_rgba: u32,
    pub chrome_border_rgba: u32,

    // Frosted floating inset sheet (RGBA) & crisp inner surfaces (RGB)
    pub bg_inset_rgba: u32,
    pub border_inset_rgba: u32,
    #[allow(dead_code)]
    pub bg_inset: u32,
    #[allow(dead_code)]
    pub border_inset: u32,
    pub bg_canvas: u32,
    pub bg_list_col: u32,
    pub bg_card: u32,
    pub bg_soft: u32,
    pub bg_well: u32,
    pub bg_hover: u32,
    pub bg_selected: u32,
    pub bg_backdrop: u32,

    pub border_soft: u32,
    pub border: u32,
    pub border_control: u32,
    pub border_strong: u32,
    pub border_focus: u32,
    pub border_selected: u32,

    // Ink hierarchy (3-tier)
    pub ink_focal: u32,
    pub ink: u32,
    pub ink_2: u32,
    pub ink_muted: u32,
    pub ink_disabled: u32,
    pub ink_inverse: u32,

    // Brand & semantic accents
    pub indigo: u32,
    pub indigo_hover: u32,
    pub indigo_active: u32,
    pub indigo_soft: u32,
    pub indigo_wash: u32,
    pub indigo_border: u32,
    pub indigo_meta: u32,

    pub teal: u32,
    pub teal_soft: u32,
    pub teal_border: u32,

    pub ochre: u32,
    pub ochre_soft: u32,
    pub ochre_border: u32,
    pub ochre_subtle_border: u32,
    pub ochre_meta: u32,
    pub star_gold: u32,

    pub ok: u32,
    pub ok_switch: u32,
    pub ok_dot: u32,
    pub ok_soft: u32,
    pub ok_border: u32,
    pub ok_meta: u32,

    pub rose: u32,
    pub rose_soft: u32,
    pub rose_border: u32,
    pub rose_strong_border: u32,

    pub diff_add_bg: u32,
    pub diff_add_fg: u32,
    pub diff_rem_bg: u32,
    pub diff_rem_fg: u32,

    pub dot_idle: u32,

    // Button hover/active secondary fills
    pub teal_hover: u32,
    pub teal_active: u32,
    pub ochre_hover: u32,
    pub ochre_active: u32,
    pub ok_hover: u32,
    pub ok_active: u32,
    pub rose_hover: u32,
    pub rose_active: u32,
    pub danger_solid_hover: u32,
    pub danger_solid_active: u32,

    // Charts, chrome controls & route canvas
    pub tab_bar: u32,
    pub switch_off: u32,
    pub scroll_thumb_rgba: u32,
    pub scroll_thumb_hover_rgba: u32,
    pub area_fill_1_rgba: u32,
    pub area_fill_2_rgba: u32,
    pub bar_palette: [u32; 6],
    pub pulse_core: u32,
    pub toast_undo_bg: u32,
    pub toast_undo_hover: u32,
    pub link_active: u32,
    pub indigo_tint_strong: u32,
}

pub const LIGHT_PALETTE: Palette = Palette {
    // ~80% luminous milky glass: stays bright & legible even over a dark wallpaper
    // (40% tint used to turn murky gray and kill sidebar contrast).
    chrome_rgba: 0xf0f4facc,
    titlebar_rgba: 0xf4f7fc44,
    sidebar_rgba: 0x00000000,
    statusbar_rgba: 0xf4f7fc44,
    chrome_border_rgba: 0x0f172a1c,

    bg_inset_rgba: 0xf8fafcdc,
    border_inset_rgba: 0xffffffc4,
    bg_inset: 0xf7f9fc,
    border_inset: 0xd4dfec,
    bg_canvas: 0xf7f9fc,
    bg_list_col: 0xf2f6fb,
    bg_card: 0xffffff,
    bg_soft: 0xf8fafd,
    bg_well: 0xeef3f8,
    bg_hover: 0xe6eef7,
    bg_selected: 0xdbeafe,
    bg_backdrop: 0x0f172a5c,

    border_soft: 0xe2e8f0,
    border: 0xcbd5e1,
    border_control: 0x748499,
    border_strong: 0x64748b,
    border_focus: 0x4f46e5,
    border_selected: 0x6366f1,

    ink_focal: 0x0f172a,
    ink: 0x1e293b,
    ink_2: 0x334155,
    ink_muted: 0x4b5b70,
    ink_disabled: 0x64748b,
    ink_inverse: 0xf8fafc,

    indigo: 0x4f46e5,
    indigo_hover: 0x4338ca,
    indigo_active: 0x3730a3,
    indigo_soft: 0xe0e7ff,
    indigo_wash: 0xeef2ff,
    indigo_border: 0xc7d2fe,
    indigo_meta: 0x3f4f73,

    teal: 0x0f766e,
    teal_soft: 0xccfbf1,
    teal_border: 0x5eead4,

    ochre: 0x92400e,
    ochre_soft: 0xfef3c7,
    ochre_border: 0xd97706,
    ochre_subtle_border: 0xfcd34d,
    ochre_meta: 0x78350f,
    star_gold: 0xb45309,

    ok: 0x065f46,
    ok_switch: 0x047857,
    ok_dot: 0x059669,
    ok_soft: 0xd1fae5,
    ok_border: 0x6ee7b7,
    ok_meta: 0x064e3b,

    rose: 0xbe123c,
    rose_soft: 0xffe4e6,
    rose_border: 0xfda4af,
    rose_strong_border: 0xe11d48,

    diff_add_bg: 0xdcfce7,
    diff_add_fg: 0x166534,
    diff_rem_bg: 0xffe4e6,
    diff_rem_fg: 0x9f1239,

    dot_idle: 0x64748b,

    teal_hover: 0xb2f5ea,
    teal_active: 0x99f6e4,
    ochre_hover: 0xfde68a,
    ochre_active: 0xfcd34d,
    ok_hover: 0xa7f3d0,
    ok_active: 0x6ee7b7,
    rose_hover: 0xfecdd3,
    rose_active: 0xfda4af,
    danger_solid_hover: 0x9f1239,
    danger_solid_active: 0x881337,

    tab_bar: 0xe2e8f0,
    switch_off: 0x94a3b8,
    scroll_thumb_rgba: 0x47586c52,
    scroll_thumb_hover_rgba: 0x47586c80,
    area_fill_1_rgba: 0x4f46e524,
    area_fill_2_rgba: 0x0f766e22,
    bar_palette: [0x4f46e5, 0x0f766e, 0x0369a1, 0x7c3aed, 0xb45309, 0x64748b],
    pulse_core: 0xffffff,
    toast_undo_bg: 0x334155,
    toast_undo_hover: 0x475569,
    link_active: 0x312e81,
    indigo_tint_strong: 0xdbe3ff,
};

pub const DARK_PALETTE: Palette = Palette {
    chrome_rgba: 0x0b101b99,
    titlebar_rgba: 0x00000014,
    sidebar_rgba: 0x00000000,
    statusbar_rgba: 0x00000014,
    chrome_border_rgba: 0xffffff1c,

    bg_inset_rgba: 0x131926dc,
    border_inset_rgba: 0xffffff22,
    bg_inset: 0x121823,
    border_inset: 0x253044,
    bg_canvas: 0x121823,
    bg_list_col: 0x151c29,
    bg_card: 0x1a2232,
    bg_soft: 0x161d2b,
    bg_well: 0x202a3d,
    bg_hover: 0x263248,
    bg_selected: 0x1e3354,
    bg_backdrop: 0x0206178f,

    border_soft: 0x263248,
    border: 0x33425c,
    border_control: 0x4f6382,
    border_strong: 0x64748b,
    border_focus: 0x818cf8,
    border_selected: 0x818cf8,

    ink_focal: 0xf1f5f9,
    ink: 0xe2e8f0,
    ink_2: 0xcbd5e1,
    ink_muted: 0x94a3b8,
    ink_disabled: 0x64748b,
    ink_inverse: 0x0b1120,

    indigo: 0x6366f1,
    indigo_hover: 0x818cf8,
    indigo_active: 0xa5b4fc,
    indigo_soft: 0x1f254a,
    indigo_wash: 0x1a2040,
    indigo_border: 0x3b4482,
    indigo_meta: 0xa5b4fc,

    teal: 0x2dd4bf,
    teal_soft: 0x102e30,
    teal_border: 0x1e5e5a,

    ochre: 0xfbbf24,
    ochre_soft: 0x332510,
    ochre_border: 0x785216,
    ochre_subtle_border: 0x5c4014,
    ochre_meta: 0xfcd34d,
    star_gold: 0xfbbf24,

    ok: 0x34d399,
    ok_switch: 0x10b981,
    ok_dot: 0x10b981,
    ok_soft: 0x0e2d24,
    ok_border: 0x1c5c46,
    ok_meta: 0x6ee7b7,

    rose: 0xfb7185,
    rose_soft: 0x361520,
    rose_border: 0x7f2239,
    rose_strong_border: 0xe11d48,

    diff_add_bg: 0x102b1d,
    diff_add_fg: 0x86efac,
    diff_rem_bg: 0x34151e,
    diff_rem_fg: 0xfda4af,

    dot_idle: 0x64748b,

    teal_hover: 0x143e42,
    teal_active: 0x1a5054,
    ochre_hover: 0x453214,
    ochre_active: 0x573e18,
    ok_hover: 0x133e32,
    ok_active: 0x194f3f,
    rose_hover: 0x471c2b,
    rose_active: 0x592335,
    danger_solid_hover: 0xf43f5e,
    danger_solid_active: 0xe11d48,

    tab_bar: 0x202a3d,
    switch_off: 0x475569,
    scroll_thumb_rgba: 0x94a3b84a,
    scroll_thumb_hover_rgba: 0x94a3b87a,
    area_fill_1_rgba: 0x818cf830,
    area_fill_2_rgba: 0x2dd4bf2a,
    bar_palette: [0x818cf8, 0x2dd4bf, 0x38bdf8, 0xc084fc, 0xfbbf24, 0x94a3b8],
    pulse_core: 0xffffff,
    toast_undo_bg: 0x334155,
    toast_undo_hover: 0x475569,
    link_active: 0xc7d2fe,
    indigo_tint_strong: 0x2b3466,
};

#[inline]
pub fn pal() -> &'static Palette {
    if is_dark_mode() {
        &DARK_PALETTE
    } else {
        &LIGHT_PALETTE
    }
}

// ---------------------------------------------------------------------------
// Motion Easing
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
// Typography Scale (11px hard floor; theme.font_size stays 16px!)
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

/// Clears the window `#root` surface fill painted by `gpui-component`'s `WindowStateHost`
/// so native OS blur (`Blurred` on macOS / `MicaBackdrop` on Windows) shines straight
/// through our single-layer `chrome_rgba`, without making `theme.tokens.background`
/// transparent for opaque widgets (`TabBar::segmented`, `Input`, `Textarea`, `Checkbox`, `Dialog`).
struct TransparentRootSurfacePlugin;

impl Render for TransparentRootSurfacePlugin {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl gpui_kit::base::RootPlugin for TransparentRootSurfacePlugin {
    fn style(&self, surface: &mut Stateful<Div>, _window: &mut Window, _cx: &mut App) {
        surface.style().background = Some(gpui::transparent_black().into());
    }

    fn has_open_layers(&self, _cx: &App) -> bool {
        false
    }
}

pub fn apply_mica_quiet_theme(dark: bool, cx: &mut App) {
    IS_DARK.store(dark, Ordering::Relaxed);
    gpui_kit::base::Root::register_plugin::<TransparentRootSurfacePlugin>(cx, |_, _| {
        TransparentRootSurfacePlugin
    });
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    let p = pal();
    let primary_fg = if dark { 0xf8fafc } else { p.bg_card };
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
        // Keep widget surface background crisp solid `bg_card` (used by `TabBar::segmented`,
        // `Input`, `Textarea`, `Checkbox`, `Dialog`, and `AreaChart` dot halos); the window
        // `#root` surface itself is cleared to transparent by `TransparentRootSurfacePlugin`.
        c.background = rgb(p.bg_card).into();
        c.foreground = rgb(p.ink).into();
        c.sidebar = rgba(p.sidebar_rgba).into();
        c.sidebar_foreground = rgb(p.ink_2).into();
        c.sidebar_border = rgba(p.chrome_border_rgba).into();
        c.sidebar_accent = rgb(p.bg_hover).into();
        c.sidebar_accent_foreground = rgb(p.ink).into();
        c.sidebar_primary = rgb(p.indigo).into();
        c.sidebar_primary_foreground = rgb(primary_fg).into();
        c.title_bar = rgba(p.titlebar_rgba).into();
        c.title_bar_border = rgba(p.chrome_border_rgba).into();
        c.status_bar = rgba(p.statusbar_rgba).into();
        c.status_bar_border = rgba(p.chrome_border_rgba).into();
        c.border = rgb(p.border).into();
        c.input = rgb(p.border_control).into();
        c.ring = rgb(p.border_focus).into();
        c.caret = rgb(p.border_focus).into();
        c.selection = rgb(p.bg_selected).into();
        c.muted = rgb(p.bg_well).into();
        c.muted_foreground = rgb(p.ink_muted).into();
        c.accent = rgb(p.bg_hover).into();
        c.accent_foreground = rgb(p.ink).into();
        c.popover = rgb(p.bg_card).into();
        c.popover_foreground = rgb(p.ink).into();
        c.overlay = rgba(p.bg_backdrop).into();
        c.primary = rgb(p.indigo).into();
        c.primary_hover = rgb(p.indigo_hover).into();
        c.primary_active = rgb(p.indigo_active).into();
        c.primary_foreground = rgb(primary_fg).into();
        c.secondary = rgb(p.bg_card).into();
        c.secondary_hover = rgb(p.bg_hover).into();
        c.secondary_active = rgb(p.border_soft).into();
        c.secondary_foreground = rgb(p.ink).into();
        c.button = rgb(p.bg_card).into();
        c.button_hover = rgb(p.bg_hover).into();
        c.button_active = rgb(p.border_soft).into();
        c.button_foreground = rgb(p.ink).into();
        c.button_primary = rgb(p.indigo).into();
        c.button_primary_hover = rgb(p.indigo_hover).into();
        c.button_primary_active = rgb(p.indigo_active).into();
        c.button_primary_foreground = rgb(primary_fg).into();
        c.info = rgb(p.indigo_active).into();
        c.info_foreground = rgb(primary_fg).into();
        c.success = rgb(p.ok).into();
        c.success_foreground = rgb(p.ink_inverse).into();
        c.warning = rgb(p.ochre).into();
        c.warning_foreground = rgb(p.ink_inverse).into();
        c.danger = rgb(p.rose).into();
        c.danger_foreground = rgb(p.ink_inverse).into();
        c.link = rgb(p.indigo_active).into();
        c.link_hover = rgb(p.indigo_hover).into();
        c.link_active = rgb(p.link_active).into();
        c.switch = rgb(p.switch_off).into();
        c.switch_thumb = rgb(0xffffff).into();
        c.tab_bar = rgb(p.tab_bar).into();
        c.tab_bar_segmented = rgb(p.tab_bar).into();
        c.tab = gpui::transparent_black();
        c.tab_foreground = rgb(p.ink_muted).into();
        c.tab_active = rgb(p.bg_card).into();
        c.tab_active_foreground = rgb(p.ink_focal).into();
        c.list = rgb(p.bg_list_col).into();
        c.list_head = rgb(p.bg_well).into();
        c.list_even = rgb(p.bg_soft).into();
        c.list_hover = rgb(p.bg_hover).into();
        c.list_active = rgb(p.bg_card).into();
        c.list_active_border = rgb(p.border_selected).into();
        c.list_highlight_foreground = rgb(p.indigo_active).into();
        c.table = rgb(p.bg_card).into();
        c.table_head = rgb(p.bg_well).into();
        c.table_head_foreground = rgb(p.ink_2).into();
        c.table_even = rgb(p.bg_soft).into();
        c.table_hover = rgb(p.bg_hover).into();
        c.table_active = rgb(p.indigo_wash).into();
        c.table_active_border = rgb(p.border_selected).into();
        c.table_row_border = rgb(p.border_soft).into();
        c.scrollbar = gpui::transparent_black();
        c.scrollbar_thumb = rgba(p.scroll_thumb_rgba).into();
        c.scrollbar_thumb_hover = rgba(p.scroll_thumb_hover_rgba).into();
    });
}

// ---------------------------------------------------------------------------
// Brand Mark: E · 折翼书签 M (vector GPU canvas matching app icon)
// ---------------------------------------------------------------------------
#[inline]
fn bounds_centered_tile(cx: f32, cy: f32, size_px: f32) -> Bounds<Pixels> {
    Bounds::centered_at(point(px(cx), px(cy)), size(px(size_px), px(size_px)))
}

fn paint_brand_mark_glyphs(window: &mut Window, ox: f32, oy: f32, w: f32, h: f32) {
    let pt = |nx: f32, ny: f32| point(px(ox + nx * w), px(oy + ny * h));

    // Left vertical stem (slate-ink)
    let mut stem = PathBuilder::fill();
    stem.move_to(pt(0.18, 0.26));
    stem.line_to(pt(0.35, 0.43));
    stem.line_to(pt(0.35, 0.78));
    stem.line_to(pt(0.18, 0.78));
    stem.close();
    if let Ok(path) = stem.build() {
        window.paint_path(path, Hsla::from(rgb(0x0f172a)));
    }

    // Upper-left folded crown (mid slate)
    let mut crown = PathBuilder::fill();
    crown.move_to(pt(0.18, 0.26));
    crown.line_to(pt(0.28, 0.16));
    crown.line_to(pt(0.60, 0.46));
    crown.line_to(pt(0.47, 0.60));
    crown.line_to(pt(0.18, 0.34));
    crown.close();
    if let Ok(path) = crown.build() {
        window.paint_path(path, Hsla::from(rgb(0x334155)));
    }

    // Right ascending wing (electric indigo)
    let mut wing = PathBuilder::fill();
    wing.move_to(pt(0.41, 0.54));
    wing.line_to(pt(0.74, 0.20));
    wing.line_to(pt(0.84, 0.28));
    wing.line_to(pt(0.55, 0.67));
    wing.close();
    if let Ok(path) = wing.build() {
        window.paint_path(path, Hsla::from(rgb(0x4f46e5)));
    }

    // Forward bookmark chevron (sky blue)
    let mut chev = PathBuilder::fill();
    chev.move_to(pt(0.61, 0.78));
    chev.line_to(pt(0.82, 0.50));
    chev.line_to(pt(0.82, 0.78));
    chev.close();
    if let Ok(path) = chev.build() {
        window.paint_path(path, Hsla::from(rgb(0x0ea5e9)));
    }
}

pub fn paint_brand_mark_at(window: &mut Window, cx: f32, cy: f32, size_px: f32) {
    let dst = bounds_centered_tile(cx, cy, size_px);
    window.paint_quad(
        fill(dst, rgb(0xe8eef6))
            .corner_radii(px(size_px * 0.24))
            .border_widths(px(1.))
            .border_color(rgba(if is_dark_mode() {
                0xffffff48
            } else {
                0x0f172a1c
            })),
    );
    paint_brand_mark_glyphs(
        window,
        cx - size_px * 0.5,
        cy - size_px * 0.5,
        size_px,
        size_px,
    );
}

pub fn brand_mark(size_px: f32) -> impl IntoElement {
    let radius = size_px * 0.24;
    div()
        .size(px(size_px))
        .rounded(px(radius))
        .flex_shrink_0()
        .bg(rgb(0xe8eef6))
        .border_1()
        .border_color(rgba(if is_dark_mode() {
            0xffffff48
        } else {
            0x0f172a1c
        }))
        .overflow_hidden()
        .child(
            canvas(
                |_bounds, _window, _cx| (),
                move |bounds, (), window, _cx| {
                    paint_brand_mark_glyphs(
                        window,
                        bounds.origin.x.as_f32(),
                        bounds.origin.y.as_f32(),
                        bounds.size.width.as_f32(),
                        bounds.size.height.as_f32(),
                    );
                },
            )
            .size_full(),
        )
}

// ---------------------------------------------------------------------------
// Shadows (GPUI blur_radius is Gaussian sigma = CSS blur / 2)
// ---------------------------------------------------------------------------
pub fn modal_shadow() -> Vec<BoxShadow> {
    if is_dark_mode() {
        vec![
            BoxShadow::new(px(0.), px(14.), rgba(0x00000066).into())
                .blur_radius(px(18.))
                .spread_radius(px(-6.)),
            BoxShadow::new(px(0.), px(0.), rgba(0xffffff1a).into())
                .blur_radius(px(0.))
                .spread_radius(px(1.)),
        ]
    } else {
        vec![
            BoxShadow::new(px(0.), px(12.), rgba(0x0f172a2e).into())
                .blur_radius(px(15.))
                .spread_radius(px(-6.)),
            BoxShadow::new(px(0.), px(0.), rgba(0x0f172a1a).into())
                .blur_radius(px(0.))
                .spread_radius(px(1.)),
        ]
    }
}

pub fn toast_shadow() -> Vec<BoxShadow> {
    let col = if is_dark_mode() {
        0x00000066
    } else {
        0x0f172a33
    };
    vec![BoxShadow::new(px(0.), px(6.), rgba(col).into())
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
        let p = pal();
        match self {
            PillTone::Neutral => (p.bg_well, p.ink_2, p.border_soft),
            PillTone::Accent => (p.indigo_soft, p.indigo_active, p.indigo_border),
            PillTone::Teal => (p.teal_soft, p.teal, p.teal_border),
            PillTone::Ochre => (p.ochre_soft, p.ochre, p.ochre_subtle_border),
            PillTone::Ok => (p.ok_soft, p.ok, p.ok_border),
            PillTone::Rose => (p.rose_soft, p.rose, p.rose_border),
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
        "claude" | "claude-code" | "claude_code" => "Claude Code",
        "codex" | "codex-cli" | "codex_cli" => "Codex CLI",
        "dsh" | "deepseek_harness" | "deepseek-harness" => "DSH",
        "opencode" | "open-code" | "open_code" => "OpenCode",
        "antigravity" | "agy" | "orca" => "Antigravity",
        "zcode" => "ZCode",
        "cursor" => "Cursor",
        "gemini_cli" | "gemini-cli" | "geminicli" => "Gemini CLI",
        "workbuddy" | "work-buddy" | "work_buddy" => "WorkBuddy",
        "hermes" => "Hermes",
        "pi" | "pi-cli" | "pi_cli" => "Pi CLI",
        "omp" | "oh-my-pi" | "oh_my_pi" => "oh-my-pi",
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => "千问办公",
        "trae_cn" | "trae-cn" | "trae" | "traecn" => "Trae CN",
        "grok_bot" | "grok-bot" | "grokbot" => "Grok Bot",
        "generic" => "自定义",
        "manual" => "手动",
        _ => "其他",
    }
}

pub fn agent_chip_colors(agent: &str) -> (u32, u32, u32) {
    let p = pal();
    if is_dark_mode() {
        match agent.to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => (0x332510, 0xfcd34d, 0x785216),
            "codex" | "codex-cli" | "codex_cli" => (0x0e2d24, 0x6ee7b7, 0x1c5c46),
            "dsh" | "deepseek_harness" | "deepseek-harness" => (0x0c2940, 0x7dd3fc, 0x1d4e75),
            "opencode" | "open-code" | "open_code" => (0x251b45, 0xc4b5fd, 0x4c378a),
            "antigravity" | "agy" | "orca" => (0x3b152a, 0xf9a8d4, 0x732850),
            "zcode" => (0x202a3d, 0xcbd5e1, 0x3b4c6b),
            "cursor" => (0x1f254a, 0xa5b4fc, 0x3b4482),
            "gemini_cli" | "gemini-cli" | "geminicli" => (0x172554, 0x93c5fd, 0x1e40af),
            "workbuddy" | "work-buddy" | "work_buddy" => (0x102e30, 0x5eead4, 0x1e5e5a),
            "hermes" => (0x3b1d0d, 0xfdba74, 0x9a3412),
            "pi" | "pi-cli" | "pi_cli" => (0x1f2e0f, 0xbef264, 0x3f6212),
            "omp" | "oh-my-pi" | "oh_my_pi" => (0x0e2c36, 0x67e8f9, 0x155e75),
            "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => (0x2c1640, 0xd8b4fe, 0x6b21a8),
            "trae_cn" | "trae-cn" | "trae" | "traecn" => (0x361520, 0xfda4af, 0x7f2239),
            "grok_bot" | "grok-bot" | "grokbot" => (0x1e293b, 0xe2e8f0, 0x475569),
            _ => (p.bg_well, p.ink_2, p.border_soft),
        }
    } else {
        match agent.to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => (0xfef3c7, 0x92400e, 0xfcd34d),
            "codex" | "codex-cli" | "codex_cli" => (0xd1fae5, 0x065f46, 0x6ee7b7),
            "dsh" | "deepseek_harness" | "deepseek-harness" => (0xe0f2fe, 0x075985, 0x7dd3fc),
            "opencode" | "open-code" | "open_code" => (0xede9fe, 0x5b21b6, 0xc4b5fd),
            "antigravity" | "agy" | "orca" => (0xfce7f3, 0x9d174d, 0xf9a8d4),
            "zcode" => (0xe2e8f0, 0x475569, 0xcbd5e1),
            "cursor" => (0xe0e7ff, 0x3730a3, 0xc7d2fe),
            "gemini_cli" | "gemini-cli" | "geminicli" => (0xdbeafe, 0x1d4ed8, 0x93c5fd),
            "workbuddy" | "work-buddy" | "work_buddy" => (0xccfbf1, 0x0f766e, 0x5eead4),
            "hermes" => (0xffedd5, 0x9a3412, 0xfdba74),
            "pi" | "pi-cli" | "pi_cli" => (0xecfccb, 0x3f6212, 0xbef264),
            "omp" | "oh-my-pi" | "oh_my_pi" => (0xcffafe, 0x155e75, 0x67e8f9),
            "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => (0xf3e8ff, 0x6b21a8, 0xd8b4fe),
            "trae_cn" | "trae-cn" | "trae" | "traecn" => (0xffe4e6, 0xbe123c, 0xfda4af),
            "grok_bot" | "grok-bot" | "grokbot" => (0xf1f5f9, 0x334155, 0xcbd5e1),
            _ => (p.bg_well, p.ink_2, p.border_soft),
        }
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
    let p = pal();
    v_flex()
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(p.border_soft))
        .rounded(px(12.))
        .p(px(14.))
}

pub fn tonal_well() -> Div {
    v_flex()
        .bg(rgb(pal().bg_soft))
        .rounded(px(8.))
        .p(px(10.))
}

pub fn code_well() -> Div {
    let p = pal();
    v_flex()
        .bg(rgb(p.bg_well))
        .rounded(px(8.))
        .p(px(10.))
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_BODY))
        .line_height(px(18.))
        .text_color(rgb(p.ink_2))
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

/// Crisp button with uniform hover, active, disabled, and icon geometry.
pub fn action_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    icon: Option<IconName>,
    compact: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let p = pal();
    let solid_fg = if is_dark_mode() { 0xf8fafc } else { p.bg_card };
    let (bg, fg, brd, hover_bg, active_bg, hover_brd) = match kind {
        BtnKind::Primary => (
            p.indigo,
            solid_fg,
            p.indigo,
            p.indigo_hover,
            p.indigo_active,
            p.indigo_hover,
        ),
        BtnKind::Secondary => (
            p.bg_card,
            p.ink,
            p.border,
            p.bg_hover,
            p.border_soft,
            p.border_strong,
        ),
        BtnKind::Ghost => (
            p.bg_soft,
            p.ink_2,
            p.bg_soft,
            p.bg_hover,
            p.border_soft,
            p.bg_hover,
        ),
        BtnKind::Teal => (
            p.teal_soft,
            p.teal,
            p.teal_border,
            p.teal_hover,
            p.teal_active,
            p.teal,
        ),
        BtnKind::Ochre => (
            p.ochre_soft,
            p.ochre,
            p.ochre_border,
            p.ochre_hover,
            p.ochre_active,
            p.ochre,
        ),
        BtnKind::Ok => (
            p.ok_soft,
            p.ok,
            p.ok_border,
            p.ok_hover,
            p.ok_active,
            p.ok,
        ),
        BtnKind::Danger => (
            p.rose_soft,
            p.rose,
            p.rose_border,
            p.rose_hover,
            p.rose_active,
            p.rose_strong_border,
        ),
        BtnKind::DangerSolid => (
            p.rose,
            if is_dark_mode() { 0x0b1120 } else { 0xffffff },
            p.rose,
            p.danger_solid_hover,
            p.danger_solid_active,
            p.danger_solid_hover,
        ),
    };

    let height = if compact { px(26.) } else { px(30.) };
    let pad_x = if compact { px(9.) } else { px(12.) };
    let font_sz = if compact {
        px(FONT_CAPTION)
    } else {
        px(FONT_UI_SM)
    };

    let base_bg = if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if disabled {
        rgb(p.bg_well).into()
    } else {
        rgb(bg).into()
    };
    let base_brd = if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if disabled {
        rgb(p.border_soft).into()
    } else {
        rgb(brd).into()
    };
    let text_col = if disabled { p.ink_disabled } else { fg };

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
    let p = pal();
    let is_disabled = disabled || loading;
    let solid_fg = if is_dark_mode() { 0xf8fafc } else { p.bg_card };
    let (bg, fg, brd, hover_bg, active_bg, hover_brd) = match kind {
        BtnKind::Primary => (
            p.indigo,
            solid_fg,
            p.indigo,
            p.indigo_hover,
            p.indigo_active,
            p.indigo_hover,
        ),
        BtnKind::Secondary => (
            p.bg_card,
            p.ink,
            p.border,
            p.bg_hover,
            p.border_soft,
            p.border_strong,
        ),
        BtnKind::Ghost => (
            p.bg_soft,
            p.ink_2,
            p.bg_soft,
            p.bg_hover,
            p.border_soft,
            p.bg_hover,
        ),
        BtnKind::Teal => (
            p.teal_soft,
            p.teal,
            p.teal_border,
            p.teal_hover,
            p.teal_active,
            p.teal,
        ),
        BtnKind::Ochre => (
            p.ochre_soft,
            p.ochre,
            p.ochre_border,
            p.ochre_hover,
            p.ochre_active,
            p.ochre,
        ),
        BtnKind::Ok => (
            p.ok_soft,
            p.ok,
            p.ok_border,
            p.ok_hover,
            p.ok_active,
            p.ok,
        ),
        BtnKind::Danger => (
            p.rose_soft,
            p.rose,
            p.rose_border,
            p.rose_hover,
            p.rose_active,
            p.rose_strong_border,
        ),
        BtnKind::DangerSolid => (
            p.rose,
            if is_dark_mode() { 0x0b1120 } else { 0xffffff },
            p.rose,
            p.danger_solid_hover,
            p.danger_solid_active,
            p.danger_solid_hover,
        ),
    };

    let height = if compact { px(26.) } else { px(30.) };
    let pad_x = if compact { px(9.) } else { px(12.) };
    let font_sz = if compact {
        px(FONT_CAPTION)
    } else {
        px(FONT_UI_SM)
    };

    let base_bg = if loading && matches!(kind, BtnKind::Primary) {
        rgb(p.indigo).into()
    } else if loading && matches!(kind, BtnKind::DangerSolid) {
        rgb(p.rose).into()
    } else if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if is_disabled && !loading {
        rgb(p.bg_well).into()
    } else {
        rgb(bg).into()
    };
    let base_brd = if loading && matches!(kind, BtnKind::Primary) {
        rgb(p.indigo).into()
    } else if loading && matches!(kind, BtnKind::DangerSolid) {
        rgb(p.rose).into()
    } else if matches!(kind, BtnKind::Ghost) {
        gpui::transparent_black()
    } else if is_disabled && !loading {
        rgb(p.border_soft).into()
    } else {
        rgb(brd).into()
    };
    let text_col = if is_disabled && !loading {
        p.ink_disabled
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
    let p = pal();
    let solid_fg = if is_dark_mode() { 0xf8fafc } else { p.bg_card };
    let (bg, fg, brd, hover_bg, active_bg, hover_brd) = match kind {
        BtnKind::Primary => (
            p.indigo,
            solid_fg,
            p.indigo,
            p.indigo_hover,
            p.indigo_active,
            p.indigo_hover,
        ),
        BtnKind::Secondary => (
            p.bg_card,
            p.ink_2,
            p.border,
            p.bg_hover,
            p.border_soft,
            p.border_strong,
        ),
        _ => (
            p.bg_soft,
            p.ink_2,
            p.bg_soft,
            p.bg_hover,
            p.border_soft,
            p.bg_hover,
        ),
    };
    let text_col = if disabled { p.ink_disabled } else { fg };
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
            rgb(p.bg_well).into()
        } else {
            rgb(bg).into()
        })
        .border_1()
        .border_color(if matches!(kind, BtnKind::Ghost) {
            gpui::transparent_black()
        } else if disabled {
            rgb(p.border_soft).into()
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

/// Soft info/ok/warn/error banner without side-stripe accent bars.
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
        .child(
            Icon::new(icon)
                .small()
                .text_color(rgb(fg))
                .mt(px(1.))
                .flex_shrink_0(),
        )
        .child(div().flex_1().min_w_0().child(message.into()))
}

pub fn empty_state_card(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    action: Option<AnyElement>,
) -> Div {
    let p = pal();
    let mut box_el = v_flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(24.))
        .rounded(px(12.))
        .bg(rgb(p.bg_soft))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(
            div()
                .size(px(36.))
                .rounded_full()
                .bg(rgb(p.bg_well))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).text_color(rgb(p.ink_muted))),
        )
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(p.ink_muted))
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
