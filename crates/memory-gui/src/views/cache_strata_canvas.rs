//! 2.5D Isometric Architectural Strata Canvas (`三层记忆缓存全景`) for `记忆缓存` (方案 D).
//!
//! Renders 3 stacked frosted-glass isometric planes (Xcode View Hierarchy / Apple
//! architectural craft) painted natively via `gpui::canvas`:
//! - Top Plane:    `L0 热缓存` (Indigo) — proportional project brief token blocks + budget bar
//! - Middle Plane: `L1 记忆索引` (Teal) — proportional category tile grid (decision/pitfall/rule/native)
//! - Bottom Plane: `L2 原始归档` (Slate + Ochre) — proportional per-Agent event columns
//!
//! Hovering a plane smoothly elevates & highlights it (synced with `app.cache_hover_tier`
//! and the right-hand tier metric cards); clicking any plane drills straight into that tier.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::CacheDrillLevel;
use crate::theme::{
    is_dark_mode, pal, status_dot, FONT_CAPTION, FONT_MONO_META, MONO_FONT,
};

const CANVAS_H: f32 = 380.0;
const CANVAS_H_COMPACT: f32 = 320.0;

#[derive(Clone, Debug)]
pub struct StrataCanvasData {
    /// L0: up to 6 normalized token weights for project briefs (0.15..=1.0).
    pub l0_blocks: Vec<f32>,
    pub l0_budget_ratio: f32,
    pub l0_count: usize,
    pub l0_tokens: usize,
    /// L1: counts for [decision, pitfall, rule/other, native].
    pub l1_buckets: [usize; 4],
    pub l1_total: usize,
    /// L2: up to 6 (agent_label, ratio 0.12..=1.0, color_idx).
    pub l2_columns: Vec<(f32, usize)>,
    pub l2_sessions: usize,
    pub l2_events: i64,
    pub hovered: Option<CacheDrillLevel>,
}

pub fn render_cache_strata_canvas(
    _app: &MemoryRecallApp,
    data: StrataCanvasData,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let h = if compact { CANVAS_H_COMPACT } else { CANVAS_H };
    let hovered = data.hovered;
    let paint_data = data.clone();

    let bg_canvas = canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _cx| {
            paint_strata_planes(bounds, &paint_data, window);
        },
    )
    .absolute()
    .inset_0();

    // Three transparent interactive hit bands aligned vertically with the three 2.5D planes
    let band_specs: [(&str, CacheDrillLevel, &str, String, u32); 3] = [
        (
            "strata-hit-l0",
            CacheDrillLevel::L0,
            "L0",
            format!("{} 简报 · ~{} tok", data.l0_count, data.l0_tokens),
            pal().indigo,
        ),
        (
            "strata-hit-l1",
            CacheDrillLevel::L1,
            "L1",
            format!("{} 条索引与原生", data.l1_total),
            pal().teal,
        ),
        (
            "strata-hit-l2",
            CacheDrillLevel::L2,
            "L2",
            format!("{} 会话 · {} 事件", data.l2_sessions, data.l2_events),
            pal().ochre,
        ),
    ];

    let mut hit_stack = v_flex().relative().size_full().py(px(14.)).px(px(14.));
    for (id, tier, badge, caption, accent) in band_specs {
        let is_hov = hovered == Some(tier);
        hit_stack = hit_stack.child(
            div()
                .id(id)
                .flex_1()
                .w_full()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        if this.cache_hover_tier != Some(tier) {
                            this.cache_hover_tier = Some(tier);
                            cx.notify();
                        }
                    } else if this.cache_hover_tier == Some(tier) {
                        this.cache_hover_tier = None;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_cache_drill(tier, cx);
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .bg(rgb(if is_hov {
                            pal().bg_card
                        } else {
                            pal().bg_soft
                        }))
                        .border_1()
                        .border_color(rgb(if is_hov { accent } else { pal().border_soft }))
                        .child(status_dot(accent))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if is_hov { accent } else { pal().ink_focal }))
                                .child(badge),
                        ),
                )
                .child(
                    div()
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .bg(rgb(pal().bg_card))
                        .border_1()
                        .border_color(rgb(if is_hov {
                            accent
                        } else {
                            pal().border_soft
                        }))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(if is_hov { pal().ink_focal } else { pal().ink_muted }))
                        .child(caption),
                ),
        );
    }

    div()
        .relative()
        .w_full()
        .h(px(h))
        .rounded(px(12.))
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .overflow_hidden()
        .child(bg_canvas)
        .child(hit_stack)
}

// ---------------------------------------------------------------------------
// 2.5D Isometric Projection & Painting
// ---------------------------------------------------------------------------

/// Map normalized plane coordinates `(u, v)` in `[-1.0..=1.0]` onto an isometric diamond
/// centered at `(cx, cy)` with horizontal half-span `rx` and vertical half-span `ry`.
#[inline]
fn iso_pt(cx: f32, cy: f32, rx: f32, ry: f32, u: f32, v: f32) -> (f32, f32) {
    (
        cx + (u - v) * 0.5 * rx,
        cy + (u + v) * 0.5 * ry,
    )
}

fn fill_iso_quad(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    color: Hsla,
) {
    let p0 = iso_pt(cx, cy, rx, ry, u0, v0);
    let p1 = iso_pt(cx, cy, rx, ry, u1, v0);
    let p2 = iso_pt(cx, cy, rx, ry, u1, v1);
    let p3 = iso_pt(cx, cy, rx, ry, u0, v1);
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(p0.0), px(p0.1)));
    pb.line_to(point(px(p1.0), px(p1.1)));
    pb.line_to(point(px(p2.0), px(p2.1)));
    pb.line_to(point(px(p3.0), px(p3.1)));
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn paint_strata_planes(bounds: Bounds<Pixels>, data: &StrataCanvasData, window: &mut Window) {
    let p = pal();
    let dark = is_dark_mode();
    let ox = bounds.origin.x.as_f32();
    let oy = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32().max(260.0);
    let h = bounds.size.height.as_f32().max(260.0);
    let cx = ox + w * 0.50;
    let rx = (w * 0.34).clamp(112.0, 210.0);
    let ry = (rx * 0.42).clamp(44.0, 78.0);
    let thickness = 9.0;

    let base_ys = [
        oy + h * 0.24, // L0 top
        oy + h * 0.51, // L1 mid
        oy + h * 0.78, // L2 bottom
    ];
    let lift = |tier: CacheDrillLevel| -> f32 {
        if data.hovered == Some(tier) {
            -7.0
        } else {
            0.0
        }
    };
    let y0 = base_ys[0] + lift(CacheDrillLevel::L0);
    let y1 = base_ys[1] + lift(CacheDrillLevel::L1);
    let y2 = base_ys[2] + lift(CacheDrillLevel::L2);

    // 1. Vertical architectural guide hairlines connecting corners across all 3 planes
    let guide_col = Hsla {
        a: if dark { 0.24 } else { 0.32 },
        ..Hsla::from(rgb(p.border_strong))
    };
    for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let top_p = iso_pt(cx, y0, rx, ry, u, v);
        let bot_p = iso_pt(cx, y2 + thickness, rx, ry, u, v);
        let mut pb = PathBuilder::stroke(px(1.0));
        pb.move_to(point(px(top_p.0), px(top_p.1)));
        pb.line_to(point(px(bot_p.0), px(bot_p.1)));
        if let Ok(path) = pb.build() {
            window.paint_path(path, guide_col);
        }
    }

    // Paint bottom-to-top so upper glass planes naturally overlap lower ones!
    paint_glass_slab(
        window,
        cx,
        y2,
        rx,
        ry,
        thickness,
        p.ochre,
        data.hovered == Some(CacheDrillLevel::L2),
        dark,
    );
    paint_l2_geometry(window, cx, y2, rx, ry, data, dark);

    paint_glass_slab(
        window,
        cx,
        y1,
        rx,
        ry,
        thickness,
        p.teal,
        data.hovered == Some(CacheDrillLevel::L1),
        dark,
    );
    paint_l1_geometry(window, cx, y1, rx, ry, data, dark);

    paint_glass_slab(
        window,
        cx,
        y0,
        rx,
        ry,
        thickness,
        p.indigo,
        data.hovered == Some(CacheDrillLevel::L0),
        dark,
    );
    paint_l0_geometry(window, cx, y0, rx, ry, data, dark);
}

#[allow(clippy::too_many_arguments)]
fn paint_glass_slab(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    thickness: f32,
    accent_hex: u32,
    is_hovered: bool,
    dark: bool,
) {
    let p = pal();
    let accent = Hsla::from(rgb(accent_hex));
    let card_hsla = Hsla::from(rgb(p.bg_card));

    let n = iso_pt(cx, cy, rx, ry, -1.0, -1.0);
    let e = iso_pt(cx, cy, rx, ry, 1.0, -1.0);
    let s = iso_pt(cx, cy, rx, ry, 1.0, 1.0);
    let w = iso_pt(cx, cy, rx, ry, -1.0, 1.0);

    // Soft depth shadow beneath slab
    let sh_off = if is_hovered { 16.0 } else { 11.0 };
    let mut shadow = PathBuilder::fill();
    shadow.move_to(point(px(n.0), px(n.1 + sh_off)));
    shadow.line_to(point(px(e.0), px(e.1 + sh_off)));
    shadow.line_to(point(px(s.0), px(s.1 + sh_off)));
    shadow.line_to(point(px(w.0), px(w.1 + sh_off)));
    shadow.close();
    if let Ok(path) = shadow.build() {
        window.paint_path(
            path,
            Hsla {
                a: if dark {
                    if is_hovered { 0.34 } else { 0.24 }
                } else if is_hovered {
                    0.12
                } else {
                    0.07
                },
                ..Hsla::from(rgb(p.ink_focal))
            },
        );
    }

    // Left bevel edge (W -> S)
    let mut left_bevel = PathBuilder::fill();
    left_bevel.move_to(point(px(w.0), px(w.1)));
    left_bevel.line_to(point(px(s.0), px(s.1)));
    left_bevel.line_to(point(px(s.0), px(s.1 + thickness)));
    left_bevel.line_to(point(px(w.0), px(w.1 + thickness)));
    left_bevel.close();
    if let Ok(path) = left_bevel.build() {
        window.paint_path(
            path,
            Hsla {
                a: if is_hovered { 0.42 } else { 0.26 },
                ..accent
            },
        );
    }

    // Right bevel edge (S -> E)
    let mut right_bevel = PathBuilder::fill();
    right_bevel.move_to(point(px(s.0), px(s.1)));
    right_bevel.line_to(point(px(e.0), px(e.1)));
    right_bevel.line_to(point(px(e.0), px(e.1 + thickness)));
    right_bevel.line_to(point(px(s.0), px(s.1 + thickness)));
    right_bevel.close();
    if let Ok(path) = right_bevel.build() {
        window.paint_path(
            path,
            Hsla {
                a: if is_hovered { 0.28 } else { 0.16 },
                ..accent
            },
        );
    }

    // Frosted top glass face (base card layer + translucent accent glaze)
    let mut face = PathBuilder::fill();
    face.move_to(point(px(n.0), px(n.1)));
    face.line_to(point(px(e.0), px(e.1)));
    face.line_to(point(px(s.0), px(s.1)));
    face.line_to(point(px(w.0), px(w.1)));
    face.close();
    if let Ok(path) = face.build() {
        window.paint_path(
            path,
            Hsla {
                a: if dark { 0.86 } else { 0.90 },
                ..card_hsla
            },
        );
    }

    let mut glaze = PathBuilder::fill();
    glaze.move_to(point(px(n.0), px(n.1)));
    glaze.line_to(point(px(e.0), px(e.1)));
    glaze.line_to(point(px(s.0), px(s.1)));
    glaze.line_to(point(px(w.0), px(w.1)));
    glaze.close();
    if let Ok(path) = glaze.build() {
        window.paint_path(
            path,
            Hsla {
                a: if is_hovered {
                    if dark { 0.22 } else { 0.14 }
                } else if dark {
                    0.11
                } else {
                    0.07
                },
                ..accent
            },
        );
    }

    // Crisp specular rim
    let mut rim = PathBuilder::stroke(px(if is_hovered { 1.8 } else { 1.15 }));
    rim.move_to(point(px(n.0), px(n.1)));
    rim.line_to(point(px(e.0), px(e.1)));
    rim.line_to(point(px(s.0), px(s.1)));
    rim.line_to(point(px(w.0), px(w.1)));
    rim.close();
    if let Ok(path) = rim.build() {
        window.paint_path(
            path,
            Hsla {
                a: if is_hovered { 0.92 } else { 0.52 },
                ..accent
            },
        );
    }
}

/// L0 Plane geometry: proportional project brief token blocks + budget meter strip.
fn paint_l0_geometry(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    data: &StrataCanvasData,
    dark: bool,
) {
    let p = pal();
    let indigo = Hsla::from(rgb(p.indigo));

    // Token budget track along front edge (v in [0.52..0.74])
    fill_iso_quad(
        window,
        cx,
        cy,
        rx,
        ry,
        -0.78,
        0.52,
        0.78,
        0.74,
        Hsla {
            a: if dark { 0.20 } else { 0.14 },
            ..Hsla::from(rgb(p.border_strong))
        },
    );
    let fill_u1 = -0.78 + 1.56 * data.l0_budget_ratio.clamp(0.05, 1.0);
    fill_iso_quad(
        window,
        cx,
        cy,
        rx,
        ry,
        -0.78,
        0.52,
        fill_u1,
        0.74,
        Hsla { a: 0.85, ..indigo },
    );

    // Project brief blocks in upper band (v in [-0.66..0.32])
    let blocks = if data.l0_blocks.is_empty() {
        vec![0.35, 0.25]
    } else {
        data.l0_blocks.clone()
    };
    let n = blocks.len().min(6);
    let span = 1.56;
    let gap = 0.08;
    let bw = (span - gap * (n.saturating_sub(1)) as f32) / n.max(1) as f32;
    for (i, &w_ratio) in blocks.iter().take(n).enumerate() {
        let u0 = -0.78 + i as f32 * (bw + gap);
        let u1 = u0 + bw;
        let v1 = 0.30;
        let v0 = v1 - (0.32 + 0.62 * w_ratio.clamp(0.15, 1.0));
        fill_iso_quad(
            window,
            cx,
            cy,
            rx,
            ry,
            u0,
            v0,
            u1,
            v1,
            Hsla {
                a: if data.l0_count > 0 { 0.64 } else { 0.22 },
                ..indigo
            },
        );
    }
}

/// L1 Plane geometry: proportional category tile grid (4x3 cells shaded by kind counts).
fn paint_l1_geometry(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    data: &StrataCanvasData,
    _dark: bool,
) {
    let p = pal();
    let colors = [p.indigo, p.teal, p.ochre, p.ok_dot];
    let total = data.l1_buckets.iter().sum::<usize>().max(1);
    let cols = 4usize;
    let rows = 3usize;
    let total_cells = cols * rows;

    // Assign each cell a bucket color proportionally
    let mut cell_colors: Vec<(u32, bool)> = Vec::with_capacity(total_cells);
    for (bi, &cnt) in data.l1_buckets.iter().enumerate() {
        let cells = if data.l1_total == 0 {
            0
        } else if cnt > 0 {
            ((cnt as f32 / total as f32) * total_cells as f32)
                .round()
                .max(1.0) as usize
        } else {
            0
        };
        for _ in 0..cells {
            if cell_colors.len() < total_cells {
                cell_colors.push((colors[bi % colors.len()], true));
            }
        }
    }
    while cell_colors.len() < total_cells {
        cell_colors.push((p.border, false));
    }

    let u_step = 1.56 / cols as f32;
    let v_step = 1.44 / rows as f32;
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            let (col_hex, active) = cell_colors[idx];
            let u0 = -0.78 + c as f32 * u_step + 0.04;
            let u1 = u0 + u_step - 0.08;
            let v0 = -0.72 + r as f32 * v_step + 0.04;
            let v1 = v0 + v_step - 0.08;
            fill_iso_quad(
                window,
                cx,
                cy,
                rx,
                ry,
                u0,
                v0,
                u1,
                v1,
                Hsla {
                    a: if active { 0.68 } else { 0.22 },
                    ..Hsla::from(rgb(col_hex))
                },
            );
        }
    }
}

/// L2 Plane geometry: proportional per-Agent event columns across the slab.
fn paint_l2_geometry(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    data: &StrataCanvasData,
    _dark: bool,
) {
    let p = pal();
    let cols = if data.l2_columns.is_empty() {
        vec![(0.28, 0), (0.22, 1), (0.18, 2), (0.14, 3)]
    } else {
        data.l2_columns.clone()
    };
    let n = cols.len().min(6);
    let span = 1.56;
    let gap = 0.08;
    let cw = (span - gap * (n.saturating_sub(1)) as f32) / n.max(1) as f32;
    for (i, &(ratio, cidx)) in cols.iter().take(n).enumerate() {
        let col_hex = p.bar_palette[cidx % p.bar_palette.len()];
        let u0 = -0.78 + i as f32 * (cw + gap);
        let u1 = u0 + cw;
        let v1 = 0.72;
        let v0 = v1 - (0.20 + 1.24 * ratio.clamp(0.10, 1.0));
        fill_iso_quad(
            window,
            cx,
            cy,
            rx,
            ry,
            u0,
            v0,
            u1,
            v1,
            Hsla {
                a: if data.l2_sessions > 0 { 0.72 } else { 0.24 },
                ..Hsla::from(rgb(col_hex))
            },
        );
    }
}
