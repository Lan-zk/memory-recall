//! 2.5D Isometric Architectural Glass Strata Canvas (`三层记忆缓存全景`) for `记忆缓存` (方案 D).
//!
//! Renders 3 graduated-scale asymmetric tilted frosted-glass cards (perspective-foreshortened
//! rectangles with polyline-sampled rounded corners, 2-step soft elevation shadows, 6px
//! machined glass slab bevels, and top-left specular rim highlights) painted natively via
//! `gpui::canvas`:
//! - Top Plane:    `L0 热缓存` (Indigo, scale 0.84) — header pill, token-budget bar, 4 proportional brief blocks
//! - Middle Plane: `L1 记忆索引` (Teal, scale 0.94) — stacked ratio top bar + 4×2 rounded category tiles
//! - Bottom Plane: `L2 原始归档` (Slate + Ochre, scale 1.04) — multi-Agent proportional bars + baseline rail
//!
//! Hovering either a canvas band or a right-hand tier selector card smoothly animates the
//! hovered plane upward (`-13px`, `+3.5%` scale) while softly settling non-hovered planes
//! (`+4px`, `0.44` opacity) via a `220ms` `ease_out_expo` transition.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::CacheDrillLevel;
use crate::theme::{
    ease_out_expo, is_dark_mode, pal, status_dot, FONT_CAPTION, FONT_MONO_META, MONO_FONT, SPACE_2,
    SPACE_4, SPACE_INLINE,
};

pub const STRATA_STAGE_H: f32 = 436.0;
pub const STRATA_STAGE_H_COMPACT: f32 = 350.0;

#[derive(Clone, Debug)]
pub struct StrataCanvasData {
    /// L0: up to 4 normalized token weights for project briefs (0.18..=1.0).
    pub l0_blocks: Vec<f32>,
    pub l0_budget_ratio: f32,
    pub l0_count: usize,
    pub l0_caption: String,
    /// L1: counts for [decision, pitfall, rule/other, native].
    pub l1_buckets: [usize; 4],
    pub l1_total: usize,
    /// L2: up to 6 (ratio 0.12..=1.0, palette color_idx).
    pub l2_columns: Vec<(f32, usize)>,
    pub l2_sessions: usize,
    pub l2_events: i64,
    pub hovered: Option<CacheDrillLevel>,
    pub prev_hovered: Option<CacheDrillLevel>,
    pub hover_gen: u64,
}

pub fn render_cache_strata_canvas(
    app: &MemoryRecallApp,
    data: StrataCanvasData,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let h = if compact {
        STRATA_STAGE_H_COMPACT
    } else {
        STRATA_STAGE_H
    };
    let dark = is_dark_mode();
    let hovered = data.hovered;
    let hover_gen = data.hover_gen;
    let l0_caption = data.l0_caption.clone();
    let l1_total = data.l1_total;
    let l2_sessions = data.l2_sessions;
    let l2_events = data.l2_events;
    let paint_data = Arc::new(data);
    let animate_live = !app.is_demo_mode && hover_gen > 0;

    let canvas_layer: AnyElement = if animate_live {
        div()
            .absolute()
            .inset_0()
            .with_animation(
                SharedString::from(format!("strata-hov-{hover_gen}")),
                Animation::new(Duration::from_millis(220)).with_easing(ease_out_expo),
                move |el, delta| {
                    let d = Arc::clone(&paint_data);
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_strata_planes(bounds, &d, delta, window);
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                },
            )
            .into_any_element()
    } else {
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, _cx| {
                paint_strata_planes(bounds, &paint_data, 1.0, window);
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    };

    let l1_caption = t!(
        "strata.l1_caption",
        count = format_compact_count(l1_total as i64)
    )
    .into_owned();
    let l2_caption = t!(
        "strata.l2_caption",
        sessions = l2_sessions,
        events = format_compact_count(l2_events)
    )
    .into_owned();

    let band_specs: [(&str, CacheDrillLevel, &str, String, u32, u32, u32); 3] = [
        (
            "strata-hit-l0",
            CacheDrillLevel::L0,
            "L0",
            l0_caption,
            pal().indigo,
            pal().indigo_wash,
            pal().indigo_border,
        ),
        (
            "strata-hit-l1",
            CacheDrillLevel::L1,
            "L1",
            l1_caption,
            pal().teal,
            pal().teal_soft,
            pal().teal_border,
        ),
        (
            "strata-hit-l2",
            CacheDrillLevel::L2,
            "L2",
            l2_caption,
            pal().ochre,
            pal().ochre_soft,
            pal().ochre_border,
        ),
    ];

    let mut hit_stack = v_flex().relative().size_full().p(px(SPACE_4));
    for (id, tier, badge, caption, accent, tint_bg, tint_border) in band_specs {
        let is_hov = hovered == Some(tier);
        let dimmed = hovered.is_some() && !is_hov;

        hit_stack = hit_stack.child(
            div()
                .id(id)
                .flex_1()
                .w_full()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .opacity(if dimmed { 0.52 } else { 1.0 })
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.set_cache_hover_tier(Some(tier), cx);
                    } else if this.cache_hover_tier == Some(tier) {
                        this.set_cache_hover_tier(None, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_cache_drill(tier, cx);
                }))
                // Left compact semantic tier badge (anchored to left leader hairline)
                .child(
                    h_flex()
                        .h(px(24.))
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .px(px(SPACE_2))
                        .rounded(px(7.))
                        .bg(rgb(if is_hov { tint_bg } else { pal().bg_card }))
                        .border_1()
                        .border_color(rgb(if is_hov {
                            tint_border
                        } else {
                            pal().border_soft
                        }))
                        .child(status_dot(accent))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if is_hov {
                                    accent
                                } else {
                                    pal().ink_focal
                                }))
                                .child(badge),
                        ),
                )
                // Right live KPI pill (anchored to right leader hairline)
                .child(
                    div()
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .px(px(SPACE_2))
                        .rounded(px(7.))
                        .bg(rgb(if is_hov { tint_bg } else { pal().bg_card }))
                        .border_1()
                        .border_color(rgb(if is_hov {
                            tint_border
                        } else {
                            pal().border_soft
                        }))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(if is_hov {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(rgb(if is_hov {
                            pal().ink_focal
                        } else {
                            pal().ink_2
                        }))
                        .child(caption),
                ),
        );
    }

    // Calm unified stage surface: NO heavy dark inner box border competing with the floating planes
    let stage_bg = Hsla {
        a: if dark { 0.03 } else { 0.025 },
        ..Hsla::from(rgb(pal().ink_focal))
    };
    let stage_border = Hsla {
        a: if dark { 0.08 } else { 0.06 },
        ..Hsla::from(rgb(pal().ink_focal))
    };

    div()
        .relative()
        .w_full()
        .h(px(h))
        .rounded(px(12.))
        .bg(stage_bg)
        .border_1()
        .border_color(stage_border)
        .overflow_hidden()
        .child(canvas_layer)
        .child(hit_stack)
}

// ---------------------------------------------------------------------------
// 2.5D Perspective-Tilted Rounded Card Geometry & Interpolation
// ---------------------------------------------------------------------------

/// 2D affine projection matrix mimicking CSS `rotateX(56deg) rotateZ(-20deg)` for a
/// horizontal card of aspect `1.0 : 0.62`.
#[derive(Clone, Copy)]
struct CardProj {
    cx: f32,
    cy: f32,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    aspect: f32,
}

impl CardProj {
    fn new(cx: f32, cy: f32, hw: f32) -> Self {
        let aspect = 0.62_f32;
        // rotateZ(-20deg) then foreshorten Y by cos(56deg)
        let cos_z = 0.9397_f32;
        let sin_z = -0.3420_f32;
        let cos_x = 0.5592_f32;
        let hh = hw * aspect;
        Self {
            cx,
            cy,
            ax: cos_z * hw,
            ay: sin_z * cos_x * hw,
            bx: -sin_z * hh,
            by: cos_z * cos_x * hh,
            aspect,
        }
    }

    #[inline]
    fn pt(&self, u: f32, v: f32) -> (f32, f32) {
        (
            self.cx + u * self.ax + v * self.bx,
            self.cy + u * self.ay + v * self.by,
        )
    }

    #[inline]
    fn pt_offset(&self, u: f32, v: f32, dy: f32) -> (f32, f32) {
        let (x, y) = self.pt(u, v);
        (x, y + dy)
    }

    /// Point on the left edge (`u = -1`) whose projected Y equals `self.cy`.
    fn left_anchor(&self) -> (f32, f32) {
        let v = (self.ay / self.by).clamp(-0.85, 0.85);
        self.pt(-1.0, v)
    }

    /// Point on the right edge (`u = +1`) whose projected Y equals `self.cy`.
    fn right_anchor(&self) -> (f32, f32) {
        let v = (-self.ay / self.by).clamp(-0.85, 0.85);
        self.pt(1.0, v)
    }
}

#[derive(Clone, Copy)]
struct PlanePose {
    lift_y: f32,
    scale_mul: f32,
    face_alpha: f32,
    shadow_off: f32,
    rim_alpha: f32,
    glaze_boost: f32,
}

impl PlanePose {
    fn target(tier: CacheDrillLevel, hovered: Option<CacheDrillLevel>) -> Self {
        match hovered {
            Some(h) if h == tier => Self {
                lift_y: -13.0,
                scale_mul: 1.035,
                face_alpha: 1.0,
                shadow_off: 19.0,
                rim_alpha: 0.95,
                glaze_boost: 1.0,
            },
            Some(_) => Self {
                lift_y: 4.0,
                scale_mul: 0.985,
                face_alpha: 0.44,
                shadow_off: 7.0,
                rim_alpha: 0.28,
                glaze_boost: 0.0,
            },
            None => Self {
                lift_y: 0.0,
                scale_mul: 1.0,
                face_alpha: 1.0,
                shadow_off: 10.5,
                rim_alpha: 0.56,
                glaze_boost: 0.35,
            },
        }
    }

    fn lerp(a: Self, b: Self, t: f32) -> Self {
        let mix = |x: f32, y: f32| x + (y - x) * t;
        Self {
            lift_y: mix(a.lift_y, b.lift_y),
            scale_mul: mix(a.scale_mul, b.scale_mul),
            face_alpha: mix(a.face_alpha, b.face_alpha),
            shadow_off: mix(a.shadow_off, b.shadow_off),
            rim_alpha: mix(a.rim_alpha, b.rim_alpha),
            glaze_boost: mix(a.glaze_boost, b.glaze_boost),
        }
    }
}

/// Sample a rounded rectangle `[u0, u1] x [v0, v1]` in card space using quarter-arc polylines.
fn rounded_rect_pts(
    proj: &CardProj,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    radius_u: f32,
    segs: usize,
    dy: f32,
) -> Vec<(f32, f32)> {
    let ru = radius_u.min((u1 - u0) * 0.48).max(0.0);
    let rv = (radius_u / proj.aspect).min((v1 - v0) * 0.48).max(0.0);
    let s = segs.max(2);
    let mut pts = Vec::with_capacity((s + 1) * 4);

    let corners = [
        // Top-Right: -PI/2 -> 0
        (u1 - ru, v0 + rv, -FRAC_PI_2, 0.0_f32),
        // Bottom-Right: 0 -> PI/2
        (u1 - ru, v1 - rv, 0.0_f32, FRAC_PI_2),
        // Bottom-Left: PI/2 -> PI
        (u0 + ru, v1 - rv, FRAC_PI_2, PI),
        // Top-Left: PI -> 3*PI/2
        (u0 + ru, v0 + rv, PI, 1.5 * PI),
    ];

    for (cu, cv, a0, a1) in corners {
        for i in 0..=s {
            let frac = i as f32 / s as f32;
            let ang = a0 + (a1 - a0) * frac;
            let u = cu + ru * ang.cos();
            let v = cv + rv * ang.sin();
            pts.push(proj.pt_offset(u, v, dy));
        }
    }
    pts
}

fn fill_polygon(window: &mut Window, pts: &[(f32, f32)], color: Hsla) {
    if pts.len() < 3 {
        return;
    }
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn stroke_polyline(window: &mut Window, pts: &[(f32, f32)], width: f32, closed: bool, color: Hsla) {
    if pts.len() < 2 {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    if closed {
        pb.close();
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_card_rounded(
    window: &mut Window,
    proj: &CardProj,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    radius_u: f32,
    color: Hsla,
) {
    let pts = rounded_rect_pts(proj, u0, v0, u1, v1, radius_u, 4, 0.0);
    fill_polygon(window, &pts, color);
}

fn paint_dot(window: &mut Window, x: f32, y: f32, r: f32, color: Hsla) {
    let segs = 10usize;
    let mut pb = PathBuilder::fill();
    for i in 0..segs {
        let ang = (i as f32 / segs as f32) * 2.0 * PI;
        let px_x = x + r * ang.cos();
        let px_y = y + r * ang.sin();
        if i == 0 {
            pb.move_to(point(px(px_x), px(px_y)));
        } else {
            pb.line_to(point(px(px_x), px(px_y)));
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

// ---------------------------------------------------------------------------
// Main Strata Scene Painter
// ---------------------------------------------------------------------------

fn paint_strata_planes(
    bounds: Bounds<Pixels>,
    data: &StrataCanvasData,
    delta: f32,
    window: &mut Window,
) {
    let p = pal();
    let dark = is_dark_mode();
    let ox = bounds.origin.x.as_f32();
    let oy = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32().max(260.0);
    let h = bounds.size.height.as_f32().max(240.0);

    // Slight left-bias keeps balanced visual breathing room between the compact left `L0/L1/L2`
    // badge and the wider right KPI readout pill.
    let cx = ox + w * 0.455;
    let hw_base = (w * 0.195).min(h * 0.23).clamp(64.0, 104.0);
    let thickness = 6.0_f32;

    // Band centers matching the 3 interactive hit bands (py=18px) so resting planes align
    // pixel-for-pixel with the badges and all 3 leader hairlines are razor-straight at rest.
    let pad_y = 18.0_f32;
    let inner_h = (h - pad_y * 2.0).max(180.0);
    let band_ys = [
        oy + pad_y + inner_h * (1.0 / 6.0),
        oy + pad_y + inner_h * 0.50,
        oy + pad_y + inner_h * (5.0 / 6.0),
    ];

    let base_ys = band_ys;
    let scales = [0.84_f32, 0.94_f32, 1.04_f32];
    let tiers = [CacheDrillLevel::L0, CacheDrillLevel::L1, CacheDrillLevel::L2];
    let accents = [p.indigo, p.teal, p.ochre];

    let poses = [
        PlanePose::lerp(
            PlanePose::target(tiers[0], data.prev_hovered),
            PlanePose::target(tiers[0], data.hovered),
            delta,
        ),
        PlanePose::lerp(
            PlanePose::target(tiers[1], data.prev_hovered),
            PlanePose::target(tiers[1], data.hovered),
            delta,
        ),
        PlanePose::lerp(
            PlanePose::target(tiers[2], data.prev_hovered),
            PlanePose::target(tiers[2], data.hovered),
            delta,
        ),
    ];

    let projs = [
        CardProj::new(cx, base_ys[0] + poses[0].lift_y, hw_base * scales[0] * poses[0].scale_mul),
        CardProj::new(cx, base_ys[1] + poses[1].lift_y, hw_base * scales[1] * poses[1].scale_mul),
        CardProj::new(cx, base_ys[2] + poses[2].lift_y, hw_base * scales[2] * poses[2].scale_mul),
    ];

    // 1. Subtle centered vertical distillation axis (ZERO 4-corner wireframe cage!)
    paint_center_axis(window, cx, projs[0].cy, projs[1].cy, projs[2].cy, dark);

    // 2. Delicate horizontal callout leader hairlines connecting each card's anchor edges to pills
    for i in 0..3 {
        let is_active = data.hovered == Some(tiers[i]);
        paint_callout_leaders(
            window,
            ox,
            w,
            band_ys[i],
            &projs[i],
            accents[i],
            poses[i].face_alpha,
            is_active,
            dark,
        );
    }

    // 3. Paint glass planes bottom-to-top (L2 -> L1 -> L0) so upper glass naturally layers above lower
    paint_glass_card(window, &projs[2], thickness, accents[2], &poses[2], dark);
    paint_l2_micro_ui(window, &projs[2], data, poses[2].face_alpha, dark);

    paint_glass_card(window, &projs[1], thickness, accents[1], &poses[1], dark);
    paint_l1_micro_ui(window, &projs[1], data, poses[1].face_alpha, dark);

    paint_glass_card(window, &projs[0], thickness, accents[0], &poses[0], dark);
    paint_l0_micro_ui(window, &projs[0], data, poses[0].face_alpha, dark);
}

fn paint_center_axis(
    window: &mut Window,
    cx: f32,
    y0: f32,
    y1: f32,
    y2: f32,
    dark: bool,
) {
    let axis_col = Hsla {
        a: if dark { 0.22 } else { 0.24 },
        ..Hsla::from(rgb(pal().border_strong))
    };
    stroke_polyline(window, &[(cx, y0), (cx, y2)], 1.0, false, axis_col);

    // Subtle upward distillation chevrons between L2->L1 and L1->L0
    let chev_col = Hsla {
        a: if dark { 0.34 } else { 0.36 },
        ..Hsla::from(rgb(pal().indigo))
    };
    for mid_y in [(y0 + y1) * 0.50, (y1 + y2) * 0.50] {
        stroke_polyline(
            window,
            &[(cx - 4.0, mid_y + 2.5), (cx, mid_y - 2.0), (cx + 4.0, mid_y + 2.5)],
            1.15,
            false,
            chev_col,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_callout_leaders(
    window: &mut Window,
    ox: f32,
    w: f32,
    band_y: f32,
    proj: &CardProj,
    accent_hex: u32,
    face_alpha: f32,
    is_active: bool,
    dark: bool,
) {
    let p = pal();
    let (lx, ly) = proj.left_anchor();
    let (rx, ry) = proj.right_anchor();

    let line_col = if is_active {
        Hsla {
            a: if dark { 0.72 } else { 0.65 },
            ..Hsla::from(rgb(accent_hex))
        }
    } else {
        Hsla {
            a: (if dark { 0.24 } else { 0.26 }) * face_alpha,
            ..Hsla::from(rgb(p.border_strong))
        }
    };
    let dot_col = Hsla {
        a: (if is_active { 0.95 } else { 0.65 }) * face_alpha,
        ..Hsla::from(rgb(accent_hex))
    };
    let stroke_w = if is_active { 1.35 } else { 1.0 };

    // Left leader hairline: runs from behind left badge (ox + 44) cleanly to left card anchor
    let left_start = ox + 44.0;
    let left_anchor_x = lx - 5.5;
    if left_anchor_x > left_start + 10.0 {
        let elbow_x = (left_anchor_x - 10.0).max(left_start + 6.0);
        stroke_polyline(
            window,
            &[(left_start, band_y), (elbow_x, band_y), (left_anchor_x, ly)],
            stroke_w,
            false,
            line_col,
        );
        paint_dot(window, left_anchor_x, ly, if is_active { 2.8 } else { 2.2 }, dot_col);
    }

    // Right leader hairline: runs from right card anchor cleanly behind right KPI pill
    let right_anchor_x = rx + 5.5;
    let right_end = ox + w - 48.0;
    if right_end > right_anchor_x + 10.0 {
        let elbow_x = (right_anchor_x + 10.0).min(right_end - 6.0);
        stroke_polyline(
            window,
            &[(right_anchor_x, ry), (elbow_x, band_y), (right_end, band_y)],
            stroke_w,
            false,
            line_col,
        );
        paint_dot(window, right_anchor_x, ry, if is_active { 2.8 } else { 2.2 }, dot_col);
    }
}

/// Paint a rounded architectural frosted-glass card with 2-step soft offset elevation shadow,
/// 6px machined front glass slab bevel, translucent top surface, and white top-left specular rim.
fn paint_glass_card(
    window: &mut Window,
    proj: &CardProj,
    thickness: f32,
    accent_hex: u32,
    pose: &PlanePose,
    dark: bool,
) {
    let p = pal();
    let accent = Hsla::from(rgb(accent_hex));
    let card_hsla = Hsla::from(rgb(p.bg_card));
    let shadow_base = Hsla::from(rgb(if dark { p.ink_inverse } else { p.ink_focal }));
    let radius_u = 0.14_f32;
    let corner_segs = 6usize;

    // 1. Two-step soft offset elevation shadow (ZERO harsh opaque black shapes)
    let sh_ambient_alpha = if dark {
        (0.16 + 0.11 * pose.glaze_boost) * pose.face_alpha
    } else {
        (0.038 + 0.042 * pose.glaze_boost) * pose.face_alpha
    };
    let sh_contact_alpha = if dark {
        (0.22 + 0.13 * pose.glaze_boost) * pose.face_alpha
    } else {
        (0.055 + 0.055 * pose.glaze_boost) * pose.face_alpha
    };

    let sh_wide = rounded_rect_pts(
        proj,
        -1.03,
        -1.03,
        1.03,
        1.03,
        radius_u * 1.15,
        corner_segs,
        pose.shadow_off + 6.5,
    );
    fill_polygon(
        window,
        &sh_wide,
        Hsla {
            a: sh_ambient_alpha,
            ..shadow_base
        },
    );

    let sh_tight = rounded_rect_pts(
        proj,
        -0.99,
        -0.99,
        0.99,
        0.99,
        radius_u,
        corner_segs,
        pose.shadow_off,
    );
    fill_polygon(
        window,
        &sh_tight,
        Hsla {
            a: sh_contact_alpha,
            ..shadow_base
        },
    );

    // 2. 6px Front Glass Slab Edge (mathematically tangent-perfect extrusion around TL -> BL -> BR)
    // Because the card is rotated by -20deg in-plane, the exact horizontal silhouette tangents
    // lie at `tan_ang = +20deg` (0.349 rad) on BR and `PI + 0.349` on TL.
    let ru = radius_u;
    let rv = radius_u / proj.aspect;
    let tan_ang = 0.349_f32;
    let mut left_front_top = Vec::with_capacity(corner_segs + 6);
    // Wrap from TL leftmost silhouette tangent (PI + tan_ang -> PI) down left edge into BL midpoint
    for i in 0..=3 {
        let frac = i as f32 / 3.0;
        let ang = (PI + tan_ang) - frac * tan_ang;
        let u = (-1.0 + ru) + ru * ang.cos();
        let v = (-1.0 + rv) + rv * ang.sin();
        left_front_top.push(proj.pt(u, v));
    }
    for i in 0..=(corner_segs / 2) {
        let frac = i as f32 / corner_segs as f32;
        let ang = PI - frac * FRAC_PI_2; // PI -> 3*PI/4
        let u = (-1.0 + ru) + ru * ang.cos();
        let v = (1.0 - rv) + rv * ang.sin();
        left_front_top.push(proj.pt(u, v));
    }
    let mut left_slab = Vec::with_capacity(left_front_top.len() * 2);
    left_slab.extend_from_slice(&left_front_top);
    for &(x, y) in left_front_top.iter().rev() {
        left_slab.push((x, y + thickness));
    }

    let mut right_front_top = Vec::with_capacity(corner_segs * 2 + 4);
    // Continue from BL midpoint (3*PI/4 -> PI/2) across bottom edge to BR rightmost tangent (tan_ang)
    for i in (corner_segs / 2)..=corner_segs {
        let frac = i as f32 / corner_segs as f32;
        let ang = PI - frac * FRAC_PI_2; // 3*PI/4 -> PI/2
        let u = (-1.0 + ru) + ru * ang.cos();
        let v = (1.0 - rv) + rv * ang.sin();
        right_front_top.push(proj.pt(u, v));
    }
    for i in 0..=corner_segs {
        let frac = i as f32 / corner_segs as f32;
        let ang = FRAC_PI_2 - frac * (FRAC_PI_2 - tan_ang); // PI/2 -> tan_ang
        let u = (1.0 - ru) + ru * ang.cos();
        let v = (1.0 - rv) + rv * ang.sin();
        right_front_top.push(proj.pt(u, v));
    }
    let mut right_slab = Vec::with_capacity(right_front_top.len() * 2);
    right_slab.extend_from_slice(&right_front_top);
    for &(x, y) in right_front_top.iter().rev() {
        right_slab.push((x, y + thickness));
    }

    // Frosted body backing for slab thickness so edges read solid yet luminous
    let slab_body_col = Hsla {
        a: (if dark { 0.72 } else { 0.76 }) * pose.face_alpha,
        ..Hsla::from(rgb(if dark { p.bg_well } else { p.bg_soft }))
    };
    fill_polygon(window, &left_slab, slab_body_col);
    fill_polygon(window, &right_slab, slab_body_col);

    // Directional accent glass bevel tint (left bevel slightly richer than right)
    fill_polygon(
        window,
        &left_slab,
        Hsla {
            a: (0.24 + 0.18 * pose.glaze_boost) * pose.face_alpha,
            ..accent
        },
    );
    fill_polygon(
        window,
        &right_slab,
        Hsla {
            a: (0.14 + 0.13 * pose.glaze_boost) * pose.face_alpha,
            ..accent
        },
    );

    // 3. Frosted Top Glass Face + Soft Accent Glaze
    let top_pts = rounded_rect_pts(proj, -1.0, -1.0, 1.0, 1.0, radius_u, corner_segs, 0.0);
    fill_polygon(
        window,
        &top_pts,
        Hsla {
            a: (if dark { 0.88 } else { 0.92 }) * pose.face_alpha,
            ..card_hsla
        },
    );
    fill_polygon(
        window,
        &top_pts,
        Hsla {
            a: (if dark {
                0.08 + 0.11 * pose.glaze_boost
            } else {
                0.04 + 0.075 * pose.glaze_boost
            }) * pose.face_alpha,
            ..accent
        },
    );

    // Subtle top-left inner glass sheen band
    let sheen_pts = rounded_rect_pts(proj, -0.96, -0.96, 0.96, -0.44, radius_u * 0.85, 4, 0.0);
    fill_polygon(
        window,
        &sheen_pts,
        Hsla {
            a: (if dark { 0.045 } else { 0.28 }) * pose.face_alpha,
            ..Hsla::from(rgb(p.pulse_core))
        },
    );

    // 4. White Top-Left Specular Rim Highlight (back-left & top-back edges catching ambient light)
    let mut spec_pts = Vec::with_capacity(corner_segs * 2 + 4);
    for i in 0..=corner_segs {
        let frac = i as f32 / corner_segs as f32;
        let ang = PI + frac * FRAC_PI_2; // PI -> 3*PI/2 (TL corner)
        let u = (-1.0 + ru) + ru * ang.cos();
        let v = (-1.0 + rv) + rv * ang.sin();
        spec_pts.push(proj.pt(u, v));
    }
    for i in 0..=(corner_segs / 2) {
        let frac = i as f32 / corner_segs as f32;
        let ang = -FRAC_PI_2 + frac * FRAC_PI_2; // -PI/2 -> -PI/4 (TR top half)
        let u = (1.0 - ru) + ru * ang.cos();
        let v = (-1.0 + rv) + rv * ang.sin();
        spec_pts.push(proj.pt(u, v));
    }
    stroke_polyline(
        window,
        &spec_pts,
        1.45,
        false,
        Hsla {
            a: (if dark {
                0.22 + 0.18 * pose.glaze_boost
            } else {
                0.78
            }) * pose.face_alpha,
            ..Hsla::from(rgb(p.pulse_core))
        },
    );

    // 5. Crisp Outer Glass Rim Stroke
    let rim_w = 1.15 + 0.75 * pose.glaze_boost;
    stroke_polyline(
        window,
        &top_pts,
        rim_w,
        true,
        Hsla {
            a: pose.rim_alpha,
            ..accent
        },
    );
}

// ---------------------------------------------------------------------------
// Per-Tier Micro-UI Geometry (Projected Cleanly on Each Tilted Surface)
// ---------------------------------------------------------------------------

/// L0 (Top, Indigo): rounded top-left accent header pill, clean horizontal token-budget bar,
/// and 4 clean proportional rounded brief blocks below it.
fn paint_l0_micro_ui(
    window: &mut Window,
    proj: &CardProj,
    data: &StrataCanvasData,
    alpha: f32,
    dark: bool,
) {
    let p = pal();
    let indigo = Hsla::from(rgb(p.indigo));
    let track_col = Hsla {
        a: (if dark { 0.24 } else { 0.14 }) * alpha,
        ..Hsla::from(rgb(p.border_strong))
    };

    // Top-left accent header pill + quiet right status pill
    fill_card_rounded(
        window,
        proj,
        -0.82,
        -0.78,
        -0.14,
        -0.54,
        0.06,
        Hsla {
            a: 0.82 * alpha,
            ..indigo
        },
    );
    fill_card_rounded(
        window,
        proj,
        0.46,
        -0.76,
        0.82,
        -0.56,
        0.05,
        Hsla {
            a: (if dark { 0.34 } else { 0.22 }) * alpha,
            ..indigo
        },
    );

    // Horizontal token-budget bar (green/indigo fill on soft track)
    fill_card_rounded(window, proj, -0.82, -0.36, 0.82, -0.14, 0.055, track_col);
    let ratio = data.l0_budget_ratio.clamp(0.06, 1.0);
    let bar_hex = if data.l0_budget_ratio > 0.90 {
        p.rose
    } else if data.l0_budget_ratio > 0.70 {
        if dark { p.ochre } else { p.ochre_border }
    } else if data.l0_budget_ratio <= 0.50 {
        p.ok_dot
    } else {
        p.indigo
    };
    let fill_u1 = -0.82 + 1.64 * ratio;
    fill_card_rounded(
        window,
        proj,
        -0.82,
        -0.36,
        fill_u1,
        -0.14,
        0.055,
        Hsla {
            a: 0.88 * alpha,
            ..Hsla::from(rgb(bar_hex))
        },
    );

    // 4 clean proportional rounded brief blocks below
    let mut weights = [0.76_f32, 0.58, 0.44, 0.30];
    let has_data = data.l0_count > 0 && !data.l0_blocks.is_empty();
    if has_data {
        for (i, slot) in weights.iter_mut().enumerate() {
            *slot = data
                .l0_blocks
                .get(i)
                .copied()
                .map(|w| w.clamp(0.22, 1.0))
                .unwrap_or(0.18);
        }
    }
    let gap = 0.08_f32;
    let total_u = 1.64_f32;
    let bw = (total_u - gap * 3.0) / 4.0;
    for (i, &wt) in weights.iter().enumerate() {
        let u0 = -0.82 + i as f32 * (bw + gap);
        let u1 = u0 + bw;
        let is_populated = has_data && i < data.l0_count;
        // Soft card slot container
        fill_card_rounded(
            window,
            proj,
            u0,
            0.06,
            u1,
            0.78,
            0.055,
            Hsla {
                a: (if dark { 0.18 } else { 0.10 }) * alpha,
                ..indigo
            },
        );
        // Proportional active brief fill rising cleanly inside slot
        let v_bot = 0.74;
        let v_top = v_bot - (0.18 + 0.46 * wt);
        fill_card_rounded(
            window,
            proj,
            u0 + 0.03,
            v_top,
            u1 - 0.03,
            v_bot,
            0.04,
            Hsla {
                a: (if is_populated { 0.72 } else { 0.24 }) * alpha,
                ..indigo
            },
        );
    }
}

/// L1 (Middle, Teal): clean top stacked indicator bar + crisp 4×2 rounded index tiles
/// colored by real category weights (`决策` Indigo / `避坑` Ochre / `规则` Teal / `原生` Sky).
fn paint_l1_micro_ui(
    window: &mut Window,
    proj: &CardProj,
    data: &StrataCanvasData,
    alpha: f32,
    dark: bool,
) {
    let p = pal();
    let cat_colors = [
        p.indigo,                                   // 决策
        if dark { p.ochre } else { p.ochre_border }, // 避坑
        p.teal,                                     // 规则
        p.bar_palette[2],                           // 原生 (Sky)
    ];

    // Top stacked indicator bar
    let track_col = Hsla {
        a: (if dark { 0.22 } else { 0.13 }) * alpha,
        ..Hsla::from(rgb(p.border_strong))
    };
    fill_card_rounded(window, proj, -0.82, -0.78, 0.82, -0.58, 0.05, track_col);

    let total_sum: usize = data.l1_buckets.iter().sum();
    if total_sum > 0 {
        let mut cursor = -0.82_f32;
        let span = 1.64_f32;
        for (bi, &cnt) in data.l1_buckets.iter().enumerate() {
            if cnt == 0 {
                continue;
            }
            let seg_w = (span * (cnt as f32 / total_sum as f32)).max(0.08);
            let next_u = (cursor + seg_w).min(0.82);
            if next_u > cursor + 0.02 {
                fill_card_rounded(
                    window,
                    proj,
                    cursor,
                    -0.78,
                    (next_u - 0.02).max(cursor + 0.03),
                    -0.58,
                    0.045,
                    Hsla {
                        a: 0.86 * alpha,
                        ..Hsla::from(rgb(cat_colors[bi]))
                    },
                );
            }
            cursor = next_u;
        }
    }

    // 4×2 rounded index tiles weighted by real category counts
    let cols = 4usize;
    let rows = 2usize;
    let total_cells = cols * rows;
    let denom = total_sum.max(1) as f32;
    let mut cell_colors: Vec<(u32, bool)> = Vec::with_capacity(total_cells);
    for (bi, &cnt) in data.l1_buckets.iter().enumerate() {
        let cells = if data.l1_total == 0 || cnt == 0 {
            0
        } else {
            ((cnt as f32 / denom) * total_cells as f32)
                .round()
                .max(1.0) as usize
        };
        for _ in 0..cells {
            if cell_colors.len() < total_cells {
                cell_colors.push((cat_colors[bi], true));
            }
        }
    }
    while cell_colors.len() < total_cells {
        cell_colors.push((p.border_strong, false));
    }

    let u_gap = 0.08_f32;
    let v_gap = 0.14_f32;
    let cell_w = (1.64 - u_gap * (cols - 1) as f32) / cols as f32;
    let cell_h = (1.16 - v_gap * (rows - 1) as f32) / rows as f32;

    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            let (col_hex, active) = cell_colors[idx];
            let u0 = -0.82 + c as f32 * (cell_w + u_gap);
            let u1 = u0 + cell_w;
            let v0 = -0.38 + r as f32 * (cell_h + v_gap);
            let v1 = v0 + cell_h;
            fill_card_rounded(
                window,
                proj,
                u0,
                v0,
                u1,
                v1,
                0.055,
                Hsla {
                    a: (if active {
                        if dark { 0.72 } else { 0.76 }
                    } else {
                        0.18
                    }) * alpha,
                    ..Hsla::from(rgb(col_hex))
                },
            );
        }
    }
}

/// L2 (Bottom, Slate + Ochre): proportional rounded multi-Agent bars (`bar_palette`)
/// plus a quiet bottom baseline rail.
fn paint_l2_micro_ui(
    window: &mut Window,
    proj: &CardProj,
    data: &StrataCanvasData,
    alpha: f32,
    dark: bool,
) {
    let p = pal();
    let cols = if data.l2_columns.is_empty() {
        vec![(0.45, 0), (0.34, 1), (0.26, 2), (0.20, 3), (0.16, 4)]
    } else {
        data.l2_columns.clone()
    };
    let n = cols.len().min(6);
    let span = 1.66_f32;
    let gap = 0.085_f32;
    let cw = (span - gap * (n.saturating_sub(1)) as f32) / n.max(1) as f32;
    let track_col = Hsla {
        a: (if dark { 0.18 } else { 0.10 }) * alpha,
        ..Hsla::from(rgb(p.border_strong))
    };

    for (i, &(ratio, cidx)) in cols.iter().take(n).enumerate() {
        let col_hex = p.bar_palette[cidx % p.bar_palette.len()];
        let u0 = -0.83 + i as f32 * (cw + gap);
        let u1 = u0 + cw;
        // Subtle column track
        fill_card_rounded(window, proj, u0, -0.74, u1, 0.48, 0.05, track_col);
        // Active proportional Agent column
        let v_bot = 0.48;
        let v_top = v_bot - (0.22 + 0.98 * ratio.clamp(0.10, 1.0));
        fill_card_rounded(
            window,
            proj,
            u0,
            v_top,
            u1,
            v_bot,
            0.05,
            Hsla {
                a: (if data.l2_sessions > 0 { 0.78 } else { 0.24 }) * alpha,
                ..Hsla::from(rgb(col_hex))
            },
        );
    }

    // Quiet bottom baseline rail (Slate + subtle Ochre active marker)
    fill_card_rounded(
        window,
        proj,
        -0.83,
        0.64,
        0.83,
        0.78,
        0.045,
        Hsla {
            a: (if dark { 0.28 } else { 0.18 }) * alpha,
            ..Hsla::from(rgb(p.border_strong))
        },
    );
    fill_card_rounded(
        window,
        proj,
        -0.83,
        0.64,
        -0.24,
        0.78,
        0.045,
        Hsla {
            a: 0.76 * alpha,
            ..Hsla::from(rgb(if dark { p.ochre } else { p.ochre_border }))
        },
    );
}

// ---------------------------------------------------------------------------
// Compact Tabular Formatting Helpers
// ---------------------------------------------------------------------------

pub(crate) fn format_compact_tok(tok: usize) -> String {
    if tok >= 1_000 {
        format!("~{:.1}k tok", tok as f64 / 1_000.0)
    } else {
        format!("~{tok} tok")
    }
}

fn format_compact_count(n: i64) -> String {
    if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        format_compact_count, format_compact_tok, rounded_rect_pts, CardProj, PlanePose,
    };
    use crate::state::CacheDrillLevel;

    #[test]
    fn card_projection_anchors_align_with_center_y_and_pyramid_scales() {
        let p0 = CardProj::new(260.0, 88.0, 100.0 * 0.84);
        let p1 = CardProj::new(260.0, 218.0, 100.0 * 0.94);
        let p2 = CardProj::new(260.0, 348.0, 100.0 * 1.04);

        let (l0x, l0y) = p0.left_anchor();
        let (r0x, r0y) = p0.right_anchor();
        assert!((l0y - 88.0).abs() < 0.01);
        assert!((r0y - 88.0).abs() < 0.01);
        assert!(l0x < 260.0 && r0x > 260.0);

        // Pyramid widths widen monotonically L0 < L1 < L2
        let w0 = p0.right_anchor().0 - p0.left_anchor().0;
        let w1 = p1.right_anchor().0 - p1.left_anchor().0;
        let w2 = p2.right_anchor().0 - p2.left_anchor().0;
        assert!(w0 < w1 && w1 < w2);

        // Rounded rect polyline stays strictly inside card bounding box
        let pts = rounded_rect_pts(&p1, -1.0, -1.0, 1.0, 1.0, 0.14, 6, 0.0);
        assert_eq!(pts.len(), 28);
        let min_y = pts.iter().map(|(_, y)| *y).fold(f32::INFINITY, f32::min);
        let max_y = pts.iter().map(|(_, y)| *y).fold(f32::NEG_INFINITY, f32::max);
        assert!(max_y - min_y < 110.0, "L1 vertical span should leave generous air gaps");
    }

    #[test]
    fn plane_pose_lerp_interpolates_hover_lift_and_dimming() {
        let rest = PlanePose::target(CacheDrillLevel::L0, None);
        let active = PlanePose::target(CacheDrillLevel::L0, Some(CacheDrillLevel::L0));
        let dimmed = PlanePose::target(CacheDrillLevel::L1, Some(CacheDrillLevel::L0));

        assert!((active.lift_y - (-13.0)).abs() < 0.01);
        assert!((active.scale_mul - 1.035).abs() < 0.001);
        assert!((dimmed.lift_y - 4.0).abs() < 0.01);
        assert!((dimmed.face_alpha - 0.44).abs() < 0.01);

        let mid = PlanePose::lerp(rest, active, 0.5);
        assert!((mid.lift_y - (-6.5)).abs() < 0.01);
        assert!((mid.scale_mul - 1.0175).abs() < 0.001);
    }

    #[test]
    fn compact_formatters_render_clean_tabular_labels() {
        assert_eq!(format_compact_tok(420), "~420 tok");
        assert_eq!(format_compact_tok(1_889), "~1.9k tok");
        assert_eq!(format_compact_count(850), "850");
        assert_eq!(format_compact_count(47_986), "48.0k");
    }
}
