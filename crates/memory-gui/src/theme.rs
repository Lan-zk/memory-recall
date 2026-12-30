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
//! - Windows 10 (build < 22621) has no Mica system backdrop: GPUI silently skips
//!   `MicaBackdrop` there, and Win10's acrylic variant (`Blurred`) paints the
//!   non-client resize border as a visible rim, so `pal()` swaps the frosted chrome
//!   tokens for opaque equivalents composited over `bg_inset` instead of revealing
//!   the raw desktop.
//! - Follows OS Light/Dark appearance automatically unless overridden in Settings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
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
    // ~82% luminous milky neutral glass: zero purple cast, stays crisp over dark wallpapers.
    chrome_rgba: 0xf2f4f8d2,
    titlebar_rgba: 0xf6f8fb44,
    sidebar_rgba: 0x00000000,
    statusbar_rgba: 0xf6f8fb44,
    chrome_border_rgba: 0x11161d1a,

    bg_inset_rgba: 0xf7f9fbe0,
    border_inset_rgba: 0xffffffcc,
    bg_inset: 0xf6f8fa,
    border_inset: 0xd4dce5,
    bg_canvas: 0xf6f8fa,
    bg_list_col: 0xf2f5f8,
    bg_card: 0xffffff,
    bg_soft: 0xf8fafc,
    bg_well: 0xedf1f5,
    bg_hover: 0xe6ecf2,
    bg_selected: 0xdfeaf6,
    bg_backdrop: 0x11161d58,

    border_soft: 0xe2e7ee,
    border: 0xcfd7e1,
    border_control: 0x738194,
    border_strong: 0x627083,
    border_focus: 0x2563a8,
    border_selected: 0x3b76b8,

    ink_focal: 0x11161d,
    ink: 0x1f2733,
    ink_2: 0x344052,
    ink_muted: 0x556274,
    ink_disabled: 0x788496,
    ink_inverse: 0xf8fafc,

    indigo: 0x2563a8,
    indigo_hover: 0x1e5490,
    indigo_active: 0x1a4678,
    indigo_soft: 0xe6f0fa,
    indigo_wash: 0xf0f6fc,
    indigo_border: 0xb8d2ee,
    indigo_meta: 0x3b5878,

    teal: 0x1f7a72,
    teal_soft: 0xe2f5f3,
    teal_border: 0x99d9d2,

    ochre: 0x8a6235,
    ochre_soft: 0xf9f1e2,
    ochre_border: 0xc49558,
    ochre_subtle_border: 0xe2c496,
    ochre_meta: 0x73512b,
    star_gold: 0xb07d3c,

    ok: 0x166e50,
    ok_switch: 0x1b8a64,
    ok_dot: 0x1b8a64,
    ok_soft: 0xe2f4ed,
    ok_border: 0xa7dcc9,
    ok_meta: 0x145941,

    rose: 0xb83248,
    rose_soft: 0xfce8ec,
    rose_border: 0xf2b8c2,
    rose_strong_border: 0xd44058,

    diff_add_bg: 0xdcfce7,
    diff_add_fg: 0x166534,
    diff_rem_bg: 0xffe4e6,
    diff_rem_fg: 0x9f1239,

    dot_idle: 0x64748b,

    teal_hover: 0xccece8,
    teal_active: 0xb5e3de,
    ochre_hover: 0xf2e4ca,
    ochre_active: 0xe8d4ae,
    ok_hover: 0xcbeadf,
    ok_active: 0xb2dfd0,
    rose_hover: 0xf8d4dc,
    rose_active: 0xf3bfc9,
    danger_solid_hover: 0xa1293d,
    danger_solid_active: 0x8a2133,

    tab_bar: 0xe4e9f0,
    switch_off: 0x94a1b2,
    scroll_thumb_rgba: 0x5562744a,
    scroll_thumb_hover_rgba: 0x55627478,
    area_fill_1_rgba: 0x2563a822,
    area_fill_2_rgba: 0x1f7a7220,
    bar_palette: [0x2563a8, 0x1f7a72, 0x3b76b8, 0x626ca8, 0x9a7241, 0x627083],
    pulse_core: 0xffffff,
    toast_undo_bg: 0x2c3645,
    toast_undo_hover: 0x3c495c,
    link_active: 0x163b66,
    indigo_tint_strong: 0xd6e6f7,
};

pub const DARK_PALETTE: Palette = Palette {
    // Pure neutral cool graphite (OKLCH C <= 0.008, zero blue-violet cast) + Glacier Steel Blue.
    chrome_rgba: 0x101317cc,
    titlebar_rgba: 0x00000018,
    sidebar_rgba: 0x00000000,
    statusbar_rgba: 0x00000018,
    chrome_border_rgba: 0xffffff18,

    bg_inset_rgba: 0x13161be0,
    border_inset_rgba: 0xffffff1c,
    bg_inset: 0x13161b,
    border_inset: 0x242a33,
    bg_canvas: 0x13161b,
    bg_list_col: 0x161a20,
    bg_card: 0x1a1e24,
    bg_soft: 0x161a20,
    bg_well: 0x22272f,
    bg_hover: 0x262c36,
    bg_selected: 0x1b2b3e,
    bg_backdrop: 0x05070a94,

    border_soft: 0x242a33,
    border: 0x2e3540,
    border_control: 0x454f5e,
    border_strong: 0x5c6778,
    border_focus: 0x6ca3de,
    border_selected: 0x568bc4,

    ink_focal: 0xeef1f5,
    ink: 0xd8dee7,
    ink_2: 0xbcc6d4,
    ink_muted: 0x8b95a5,
    ink_disabled: 0x5e6775,
    ink_inverse: 0x0d0f12,

    indigo: 0x356fb0,
    indigo_hover: 0x427ec2,
    indigo_active: 0x7cb2e8,
    indigo_soft: 0x172536,
    indigo_wash: 0x152130,
    indigo_border: 0x2b496d,
    indigo_meta: 0x8dbce8,

    teal: 0x56b3a7,
    teal_soft: 0x122928,
    teal_border: 0x24524e,

    ochre: 0xc9a26b,
    ochre_soft: 0x2b2216,
    ochre_border: 0x634b2b,
    ochre_subtle_border: 0x4d3b22,
    ochre_meta: 0xd9b887,
    star_gold: 0xd4a96a,

    ok: 0x42b88d,
    ok_switch: 0x289972,
    ok_dot: 0x34b388,
    ok_soft: 0x102a22,
    ok_border: 0x215444,
    ok_meta: 0x72cfa9,

    rose: 0xe06c7a,
    rose_soft: 0x30181d,
    rose_border: 0x6b2c37,
    rose_strong_border: 0xc44b5b,

    diff_add_bg: 0x102b1d,
    diff_add_fg: 0x86efac,
    diff_rem_bg: 0x34151e,
    diff_rem_fg: 0xfda4af,

    dot_idle: 0x64748b,

    teal_hover: 0x173634,
    teal_active: 0x1e4442,
    ochre_hover: 0x382c1c,
    ochre_active: 0x453622,
    ok_hover: 0x15372d,
    ok_active: 0x1b4538,
    rose_hover: 0x3e1f26,
    rose_active: 0x4d262f,
    danger_solid_hover: 0xd65b6b,
    danger_solid_active: 0xb84353,

    tab_bar: 0x22272f,
    switch_off: 0x454f5e,
    scroll_thumb_rgba: 0x8b95a544,
    scroll_thumb_hover_rgba: 0x8b95a570,
    area_fill_1_rgba: 0x6ca3de28,
    area_fill_2_rgba: 0x56b3a724,
    bar_palette: [0x5891cc, 0x56b3a7, 0x6ca3de, 0x8f8bc4, 0xc9a26b, 0x7c8798],
    pulse_core: 0xffffff,
    toast_undo_bg: 0x2e3540,
    toast_undo_hover: 0x3d4654,
    link_active: 0x9ec7ef,
    indigo_tint_strong: 0x1f344d,
};

/// Windows 10 (build < 22621) lacks `DWMWA_SYSTEMBACKDROP_TYPE`; GPUI's
/// `dwm_set_window_composition_attribute` skips `MicaBackdrop` there, so the
/// frosted chrome tokens would reveal the sharp desktop behind the window.
pub(crate) fn mica_backdrop_available() -> bool {
    #[cfg(target_os = "windows")]
    {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(|| windows_build_number() >= 22621)
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

#[cfg(target_os = "windows")]
fn windows_build_number() -> u32 {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major_version: u32,
        minor_version: u32,
        build_number: u32,
        platform_id: u32,
        csd_version: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        // RtlGetVersion instead of GetVersionExW, which reports the shimmed version.
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut info = OsVersionInfoW {
        size: std::mem::size_of::<OsVersionInfoW>() as u32,
        major_version: 0,
        minor_version: 0,
        build_number: 0,
        platform_id: 0,
        csd_version: [0; 128],
    };
    let status = unsafe { RtlGetVersion(&mut info) };
    if status == 0 {
        info.build_number
    } else {
        0
    }
}

/// Alpha-composite `0xRRGGBBAA` over an opaque `0xRRGGBB`, returning `0xRRGGBBFF`.
fn blend_over_opaque(fg_rgba: u32, base_rgb: u32) -> u32 {
    let alpha = fg_rgba & 0xff;
    let blend = |fg_shift: u32, base_shift: u32| -> u32 {
        let fg = (fg_rgba >> fg_shift) & 0xff;
        let bg = (base_rgb >> base_shift) & 0xff;
        ((fg * alpha + bg * (255 - alpha) + 127) / 255) & 0xff
    };
    (blend(24, 16) << 24) | (blend(16, 8) << 16) | (blend(8, 0) << 8) | 0xff
}

/// Opaque stand-in for the frosted chrome tokens when no native Mica backdrop
/// exists: each translucent chrome color is pre-composited over the solid inset base.
fn opaque_chrome_fallback(base: &Palette) -> Palette {
    let solid = base.bg_inset;
    Palette {
        chrome_rgba: blend_over_opaque(base.chrome_rgba, solid),
        titlebar_rgba: blend_over_opaque(base.titlebar_rgba, solid),
        sidebar_rgba: blend_over_opaque(base.sidebar_rgba, solid),
        statusbar_rgba: blend_over_opaque(base.statusbar_rgba, solid),
        chrome_border_rgba: blend_over_opaque(base.chrome_border_rgba, solid),
        bg_inset_rgba: blend_over_opaque(base.bg_inset_rgba, solid),
        border_inset_rgba: blend_over_opaque(base.border_inset_rgba, solid),
        ..*base
    }
}

static LIGHT_PALETTE_OPAQUE: LazyLock<Palette> =
    LazyLock::new(|| opaque_chrome_fallback(&LIGHT_PALETTE));
static DARK_PALETTE_OPAQUE: LazyLock<Palette> =
    LazyLock::new(|| opaque_chrome_fallback(&DARK_PALETTE));

#[inline]
pub fn pal() -> &'static Palette {
    let opaque_chrome = !mica_backdrop_available();
    match (is_dark_mode(), opaque_chrome) {
        (true, true) => &DARK_PALETTE_OPAQUE,
        (true, false) => &DARK_PALETTE,
        (false, true) => &LIGHT_PALETTE_OPAQUE,
        (false, false) => &LIGHT_PALETTE,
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

// ---------------------------------------------------------------------------
// 4px-Grid Spacing Scale & Semantic Hierarchy (outer → inner strictly decreasing)
// ---------------------------------------------------------------------------
pub const SPACE_1: f32 = 4.0; // Icon/dot + text, compact 2-line list meta, label + input
pub const SPACE_2: f32 = 8.0; // Same-group title + description, related chips/controls, sidebar row icon+label
pub const SPACE_3: f32 = 12.0; // Inside-card sub-blocks, nested well padding, compact tile grids, modal footer py
pub const SPACE_4: f32 = 16.0; // Card-to-card & cross-group separation, primary card padding, compact page margin
#[allow(dead_code)]
pub const SPACE_5: f32 = 20.0; // Rare wide optical offset (prefer 16 or 24)
pub const SPACE_6: f32 = 24.0; // Normal page margin (header px + scroll body p), modal horizontal padding, empty state

pub const SPACE_PAGE: f32 = SPACE_6; // 24px page margin
pub const SPACE_PAGE_COMPACT: f32 = SPACE_4; // 16px compact (<1120px) page margin
pub const SPACE_SECTION: f32 = SPACE_4; // 16px sibling cards & distinct groups
pub const SPACE_CARD: f32 = SPACE_4; // 16px primary card_surface padding
pub const SPACE_WELL: f32 = SPACE_3; // 12px nested tonal_well / code_well padding & sub-block rhythm
pub const SPACE_GROUP: f32 = SPACE_2; // 8px same-group title + subtitle / control cluster
pub const SPACE_INLINE: f32 = SPACE_1; // 4px icon/dot + text micro-pair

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

    // Right ascending wing (glacier steel blue)
    let mut wing = PathBuilder::fill();
    wing.move_to(pt(0.41, 0.54));
    wing.line_to(pt(0.74, 0.20));
    wing.line_to(pt(0.84, 0.28));
    wing.line_to(pt(0.55, 0.67));
    wing.close();
    if let Ok(path) = wing.build() {
        window.paint_path(path, Hsla::from(rgb(0x2b6cb0)));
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
        .h(px(22.))
        .items_center()
        .gap(px(SPACE_INLINE))
        .px(px(SPACE_2))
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
        .h(px(22.))
        .items_center()
        .gap(px(SPACE_INLINE))
        .px(px(SPACE_2))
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

pub fn agent_short_name(agent: &str) -> String {
    match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => "Claude Code".to_string(),
        "codex" | "codex-cli" | "codex_cli" => "Codex CLI".to_string(),
        "dsh" | "deepseek_harness" | "deepseek-harness" => "DSH".to_string(),
        "opencode" | "open-code" | "open_code" => "OpenCode".to_string(),
        "antigravity" | "agy" | "orca" => "Antigravity".to_string(),
        "zcode" => "ZCode".to_string(),
        "cursor" => "Cursor".to_string(),
        "gemini_cli" | "gemini-cli" | "geminicli" => "Gemini CLI".to_string(),
        "workbuddy" | "work-buddy" | "work_buddy" => "WorkBuddy".to_string(),
        "hermes" => "Hermes".to_string(),
        "pi" | "pi-cli" | "pi_cli" => "Pi CLI".to_string(),
        "omp" | "oh-my-pi" | "oh_my_pi" => "oh-my-pi".to_string(),
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => t!("agent.qwen_work").into_owned(),
        "trae_cn" | "trae-cn" | "trae" | "traecn" => "Trae CN".to_string(),
        "grok_bot" | "grok-bot" | "grokbot" => "Grok Bot".to_string(),
        "orca_bot" | "orca-bot" | "orcabot" => "Orca Bot".to_string(),
        s if s == "builtin" || s.starts_with("builtin:") => t!("agent.builtin_ai").into_owned(),
        "generic" => t!("agent.generic").into_owned(),
        "manual" => t!("agent.manual").into_owned(),
        _ => t!("agent.other").into_owned(),
    }
}

/// Returns `true` when `agent` refers to the app's own built-in AI organizer
/// (`"builtin"` or `"builtin:<provider>"`), which is noise on memory/L0 rows
/// while remaining meaningful in organize engine settings and run history logs.
pub fn is_builtin_ai_source(agent: &str) -> bool {
    let trimmed = agent.trim();
    trimmed.eq_ignore_ascii_case("builtin")
        || trimmed
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("builtin:"))
}

/// Filter a memory/L0 `source_agent` for badge display: hides empty values and
/// built-in AI tags (`builtin` / `builtin:*`), returning only real external agents.
pub fn display_memory_source_agent(agent: Option<&str>) -> Option<&str> {
    agent
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_builtin_ai_source(s))
}

pub fn agent_chip_colors(agent: &str) -> (u32, u32, u32) {
    let p = pal();
    if is_dark_mode() {
        match agent.to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => (0x2b2216, 0xe0b97e, 0x634b2b),
            "codex" | "codex-cli" | "codex_cli" => (0x102a22, 0x6cc9a4, 0x215444),
            "dsh" | "deepseek_harness" | "deepseek-harness" => (0x132636, 0x7cc0e6, 0x254b6b),
            "opencode" | "open-code" | "open_code" => (0x211e33, 0xb0a7e0, 0x443d6b),
            "antigravity" | "agy" | "orca" => (0x2f1925, 0xe299bc, 0x61314b),
            "zcode" => (0x22272f, 0xbcc6d4, 0x3b4452),
            "cursor" => (0x172536, 0x8dbce8, 0x2b496d),
            "gemini_cli" | "gemini-cli" | "geminicli" => (0x15233b, 0x89b4e8, 0x27426e),
            "workbuddy" | "work-buddy" | "work_buddy" => (0x122928, 0x6cc7bc, 0x24524e),
            "hermes" => (0x301f15, 0xe6ac80, 0x6b432b),
            "pi" | "pi-cli" | "pi_cli" => (0x1f2b17, 0xb0d17b, 0x3e592b),
            "omp" | "oh-my-pi" | "oh_my_pi" => (0x112830, 0x73c7d6, 0x225161),
            "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => (0x271e36, 0xc4abe0, 0x523e73),
            "trae_cn" | "trae-cn" | "trae" | "traecn" => (0x30181d, 0xe09aa4, 0x6b2c37),
            "grok_bot" | "grok-bot" | "grokbot" => (0x1e242c, 0xd8dee7, 0x3e4754),
            "orca_bot" | "orca-bot" | "orcabot" => (0x122142, 0x7fb2ff, 0x284680),
            s if s == "builtin" || s.starts_with("builtin:") => {
                (p.indigo_soft, p.indigo_meta, p.indigo_border)
            }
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
            "orca_bot" | "orca-bot" | "orcabot" => (0xe4edff, 0x0f4bd8, 0x9cbcff),
            s if s == "builtin" || s.starts_with("builtin:") => {
                (p.indigo_soft, p.indigo_active, p.indigo_border)
            }
            _ => (p.bg_well, p.ink_2, p.border_soft),
        }
    }
}

pub fn agent_compact_name(agent: &str) -> String {
    match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => "Claude".to_string(),
        "codex" | "codex-cli" | "codex_cli" => "Codex".to_string(),
        "dsh" | "deepseek_harness" | "deepseek-harness" => "DSH".to_string(),
        "opencode" | "open-code" | "open_code" => "OpenCode".to_string(),
        "antigravity" | "agy" | "orca" => "AGY".to_string(),
        "zcode" => "ZCode".to_string(),
        "cursor" => "Cursor".to_string(),
        "gemini_cli" | "gemini-cli" | "geminicli" => "Gemini".to_string(),
        "workbuddy" | "work-buddy" | "work_buddy" => "WorkBuddy".to_string(),
        "hermes" => "Hermes".to_string(),
        "pi" | "pi-cli" | "pi_cli" => "Pi".to_string(),
        "omp" | "oh-my-pi" | "oh_my_pi" => "omp".to_string(),
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => t!("agent.qwen_compact").into_owned(),
        "trae_cn" | "trae-cn" | "trae" | "traecn" => "Trae".to_string(),
        "grok_bot" | "grok-bot" | "grokbot" => "Grok".to_string(),
        "orca_bot" | "orca-bot" | "orcabot" => "Orca Bot".to_string(),
        s if s == "builtin" || s.starts_with("builtin:") => {
            t!("agent.builtin_ai_short").into_owned()
        }
        _ => agent_short_name(agent),
    }
}

pub fn agent_brand_svg_bytes(agent: &str) -> Option<&'static [u8]> {
    match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => {
            Some(include_bytes!("../assets/agents/claude.svg"))
        }
        "codex" | "codex-cli" | "codex_cli" => Some(include_bytes!("../assets/agents/codex.svg")),
        "antigravity" | "agy" | "orca" => {
            Some(include_bytes!("../assets/agents/antigravity.svg"))
        }
        "opencode" | "open-code" | "open_code" => {
            Some(include_bytes!("../assets/agents/opencode.svg"))
        }
        "dsh" | "deepseek_harness" | "deepseek-harness" => {
            Some(include_bytes!("../assets/agents/deepseek.svg"))
        }
        "cursor" => Some(include_bytes!("../assets/agents/cursor.svg")),
        "gemini_cli" | "gemini-cli" | "geminicli" => {
            Some(include_bytes!("../assets/agents/gemini.svg"))
        }
        "workbuddy" | "work-buddy" | "work_buddy" => {
            Some(include_bytes!("../assets/agents/workbuddy.svg"))
        }
        "zcode" => Some(include_bytes!("../assets/agents/zai.svg")),
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => {
            Some(include_bytes!("../assets/agents/qwen.svg"))
        }
        "trae_cn" | "trae-cn" | "trae" | "traecn" => {
            Some(include_bytes!("../assets/agents/trae.svg"))
        }
        "grok_bot" | "grok-bot" | "grokbot" => Some(include_bytes!("../assets/agents/grok.svg")),
        "orca_bot" | "orca-bot" | "orcabot" => {
            Some(include_bytes!("../assets/agents/orca_bot.svg"))
        }
        "hermes" => Some(include_bytes!("../assets/agents/hermes.svg")),
        "pi" | "pi-cli" | "pi_cli" | "omp" | "oh-my-pi" | "oh_my_pi" => {
            Some(include_bytes!("../assets/agents/pi.svg"))
        }
        _ => None,
    }
}

pub fn agent_brand_icon(agent: &str, size_px: f32, color: Hsla) -> AnyElement {
    if let Some(bytes) = agent_brand_svg_bytes(agent) {
        svg()
            .data(bytes)
            .size(px(size_px))
            .text_color(color)
            .flex_shrink_0()
            .into_any_element()
    } else {
        div()
            .size(px((size_px * 0.45).max(6.0)))
            .rounded_full()
            .bg(color)
            .flex_shrink_0()
            .into_any_element()
    }
}

pub fn agent_dot_color(agent: &str) -> u32 {
    if is_dark_mode() {
        match agent.to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => 0xe58e70,
            "codex" | "codex-cli" | "codex_cli" => 0x2bc49e,
            "dsh" | "deepseek_harness" | "deepseek-harness" => 0x6e88ff,
            "opencode" | "open-code" | "open_code" => 0xe4e4e7,
            "antigravity" | "agy" | "orca" => 0x60a5fa,
            "zcode" => 0xa5b4fc,
            "cursor" => 0xff6b2b,
            "gemini_cli" | "gemini-cli" | "geminicli" => 0x60a5fa,
            "workbuddy" | "work-buddy" | "work_buddy" => 0x28d4a8,
            "hermes" => 0xf59e56,
            "pi" | "pi-cli" | "pi_cli" => 0x9ad444,
            "omp" | "oh-my-pi" | "oh_my_pi" => 0x22d3ee,
            "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => 0x8b87f5,
            "trae_cn" | "trae-cn" | "trae" | "traecn" => 0x32f08c,
            "grok_bot" | "grok-bot" | "grokbot" => 0xf1f5f9,
            "orca_bot" | "orca-bot" | "orcabot" => 0x4d8dff,
            s if s == "builtin" || s.starts_with("builtin:") => 0x5891cc,
            _ => pal().dot_idle,
        }
    } else {
        match agent.to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => 0xd97757,
            "codex" | "codex-cli" | "codex_cli" => 0x10a37f,
            "dsh" | "deepseek_harness" | "deepseek-harness" => 0x4d6bfe,
            "opencode" | "open-code" | "open_code" => 0x211e1e,
            "antigravity" | "agy" | "orca" => 0x3186ff,
            "zcode" => 0x4f46e5,
            "cursor" => 0xf54e00,
            "gemini_cli" | "gemini-cli" | "geminicli" => 0x1a73e8,
            "workbuddy" | "work-buddy" | "work_buddy" => 0x00b578,
            "hermes" => 0xe06d1f,
            "pi" | "pi-cli" | "pi_cli" => 0x5e9e0d,
            "omp" | "oh-my-pi" | "oh_my_pi" => 0x0891b2,
            "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => 0x615ced,
            "trae_cn" | "trae-cn" | "trae" | "traecn" => 0x10b968,
            "grok_bot" | "grok-bot" | "grokbot" => 0x18181b,
            "orca_bot" | "orca-bot" | "orcabot" => 0x1c6cff,
            s if s == "builtin" || s.starts_with("builtin:") => 0x2563a8,
            _ => pal().dot_idle,
        }
    }
}

/// Luminous hue for aurora ceiling glows, sector highlights, and recall helices so
/// monochrome dark/white brands (`opencode`, `grok_bot`) still read clearly on both themes.
pub fn agent_aurora_color(agent: &str) -> u32 {
    match agent.to_ascii_lowercase().as_str() {
        "opencode" | "open-code" | "open_code" | "grok_bot" | "grok-bot" | "grokbot" => {
            if is_dark_mode() {
                0x94a3b8
            } else {
                0x64748b
            }
        }
        _ => agent_dot_color(agent),
    }
}

pub fn agent_chip(agent: &str) -> Div {
    let (bg, fg, brd) = agent_chip_colors(agent);
    h_flex()
        .h(px(20.))
        .items_center()
        .px(px(SPACE_2))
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

pub fn status_ring(color_hex: u32) -> Div {
    div()
        .size(px(7.))
        .rounded_full()
        .border(px(1.5))
        .border_color(rgb(color_hex))
        .flex_shrink_0()
}

pub fn card_surface() -> Div {
    let p = pal();
    v_flex()
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(p.border_soft))
        .rounded(px(12.))
        .p(px(SPACE_CARD))
}

pub fn tonal_well() -> Div {
    v_flex()
        .bg(rgb(pal().bg_soft))
        .rounded(px(8.))
        .p(px(SPACE_WELL))
}

pub fn code_well() -> Div {
    let p = pal();
    v_flex()
        .bg(rgb(p.bg_well))
        .rounded(px(8.))
        .p(px(SPACE_WELL))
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
    let pad_x = if compact { px(SPACE_2) } else { px(SPACE_3) };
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
        .gap(px(SPACE_INLINE))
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
    let pad_x = if compact { px(SPACE_2) } else { px(SPACE_3) };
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
        .gap(px(SPACE_INLINE))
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

/// Compact circular hover target displaying a calm, wrapped `Tooltip` on hover.
pub fn info_tip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
) -> Stateful<Div> {
    let tip: SharedString = text.into();
    div()
        .id(id.into())
        .aria_label(tip.clone())
        .size(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_default()
        .text_color(rgb(pal().ink_muted))
        .hover(|s| s.bg(rgb(pal().bg_hover)).text_color(rgb(pal().ink)))
        .child(Icon::new(IconName::Info).xsmall())
        .tooltip(move |window, cx| {
            let msg = tip.clone();
            Tooltip::element(move |_window, _cx| {
                div()
                    .max_w(px(280.))
                    .text_size(px(FONT_CAPTION))
                    .line_height(px(17.))
                    .text_color(rgb(pal().ink))
                    .child(msg.clone())
            })
            .py(px(SPACE_2))
            .px(px(SPACE_3))
            .build(window, cx)
        })
}

/// Inline label paired with a trailing hover `info_tip` icon.
pub fn label_with_tip(
    tip_id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tip: impl Into<SharedString>,
    font_size: f32,
    weight: FontWeight,
    color: u32,
) -> Div {
    h_flex()
        .items_center()
        .gap(px(SPACE_INLINE))
        .min_w_0()
        .child(
            div()
                .text_size(px(font_size))
                .font_weight(weight)
                .text_color(rgb(color))
                .child(label.into()),
        )
        .child(info_tip(tip_id, tip))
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
        .gap(px(SPACE_GROUP))
        .px(px(SPACE_3))
        .py(px(SPACE_2))
        .rounded(px(8.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .text_color(rgb(fg))
        .text_size(px(FONT_UI_SM))
        .line_height(px(17.))
        .child(
            div()
                .h(px(16.))
                .flex()
                .items_center()
                .flex_shrink_0()
                .child(Icon::new(icon).small().text_color(rgb(fg))),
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
        .gap(px(SPACE_GROUP))
        .p(px(SPACE_6))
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
        box_el = box_el.child(div().pt(px(SPACE_2)).child(btn));
    }
    box_el
}

pub fn memory_kind_label(kind: &str) -> String {
    match kind {
        "decision" => t!("memory_kind.decision").into_owned(),
        "pitfall" => t!("memory_kind.pitfall").into_owned(),
        "rule" => t!("memory_kind.rule").into_owned(),
        "verify" => t!("memory_kind.verify").into_owned(),
        "handoff" => t!("memory_kind.handoff").into_owned(),
        "brief" => t!("memory_kind.brief").into_owned(),
        "preference" => t!("memory_kind.preference").into_owned(),
        _ => t!("memory_kind.default").into_owned(),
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

#[cfg(test)]
mod tests {
    use super::{
        agent_brand_svg_bytes, agent_compact_name, agent_dot_color, blend_over_opaque,
        opaque_chrome_fallback, DARK_PALETTE, LIGHT_PALETTE,
    };

    #[test]
    fn opaque_chrome_fallback_makes_frosted_tokens_solid() {
        assert_eq!(blend_over_opaque(0xffffff00, 0x123456), 0x123456ff);
        assert_eq!(blend_over_opaque(0xffffff80, 0x000000), 0x808080ff);

        for base in [&LIGHT_PALETTE, &DARK_PALETTE] {
            let opaque = opaque_chrome_fallback(base);
            for token in [
                opaque.chrome_rgba,
                opaque.titlebar_rgba,
                opaque.sidebar_rgba,
                opaque.statusbar_rgba,
                opaque.chrome_border_rgba,
                opaque.bg_inset_rgba,
                opaque.border_inset_rgba,
            ] {
                assert_eq!(token & 0xff, 0xff, "chrome token stayed translucent");
            }
            assert_eq!(opaque.bg_inset, base.bg_inset);
            assert_eq!(opaque.bg_card, base.bg_card);
            assert_eq!(opaque.ink, base.ink);
            assert_eq!(opaque.scroll_thumb_rgba, base.scroll_thumb_rgba);
        }
    }

    #[test]
    fn canonical_agents_have_brand_svgs_and_colors() {
        let canonical = [
            "codex",
            "claude",
            "cursor",
            "gemini_cli",
            "workbuddy",
            "opencode",
            "antigravity",
            "dsh",
            "zcode",
            "hermes",
            "pi",
            "omp",
            "qwen_work",
            "trae_cn",
            "grok_bot",
            "orca_bot",
        ];
        for id in canonical {
            assert!(!agent_compact_name(id).is_empty(), "empty compact name for {id}");
            assert_ne!(agent_dot_color(id), 0, "zero dot color for {id}");
            let svg = agent_brand_svg_bytes(id)
                .unwrap_or_else(|| panic!("missing brand svg for {id}"));
            let txt = std::str::from_utf8(svg).expect("utf8 svg");
            assert!(txt.starts_with("<svg"), "invalid svg prefix for {id}");
        }
    }
}
