//! Connect Agents — Mica Quiet Bus Dock workbench.
//!
//! Pairs the standard 56px pinned page header (`overview.rs` / `project.rs` / `settings.rs`)
//! with a single-page bus card (restrained top ambient wash, seamless flowing optical bus line,
//! horizontal cartridge rail sorted in Operate priority order) and a flat control deck that
//! morphs cleanly between an empty prompt, a single-cartridge console, and a linked batch
//! dispatch deck. Zero nested bordered cards, zero eyebrow/section-number kickers, zero
//! hardcoded off-palette hexes, and 100% real `AgentConnectStatus` + telemetry data.

use std::collections::BTreeSet;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{build_connect_guide, now_iso_and_epoch, AgentConnectStatus, ConnectScope};

use crate::app::MemoryRecallApp;
use crate::paths::{resolve_bundled_skill_path, resolve_connect_mrecall};
use crate::state::{
    agent_has_broken_wiring, build_batch_connect_plan_filtered, clamp_horizontal_scroll,
    count_wired_agents, find_agent_telemetry, format_relative_age, is_agent_wired,
    sort_connect_agents_for_bus, ConnectFilter,
};
use crate::theme::{
    action_btn, agent_aurora_color, agent_brand_icon, agent_chip_colors, agent_short_name,
    card_surface, code_well, empty_state_card, icon_action_btn, is_dark_mode, notice_banner, pal,
    pill, spinner_action_btn, BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META,
    FONT_PAGE_TITLE, FONT_SECTION_TITLE, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3,
    SPACE_CARD, SPACE_GROUP, SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION,
    SPACE_WELL,
};

fn solid_fg() -> u32 {
    if is_dark_mode() {
        0xf8fafc
    } else {
        pal().bg_card
    }
}

fn is_mcp_healthy(ag: &AgentConnectStatus) -> bool {
    ag.mcp_configured && ag.mcp_binary_valid
}

fn is_hook_healthy(ag: &AgentConnectStatus) -> bool {
    ag.hook_enabled && ag.hook_binary_valid && ag.hook_prereq_warning.is_none()
}

fn is_capture_only(ag: &AgentConnectStatus) -> bool {
    ag.detected && !ag.mcp_supported && !ag.skill_supported && !ag.hook_supported
}

fn matches_filter(ag: &AgentConnectStatus, filter: ConnectFilter) -> bool {
    match filter {
        ConnectFilter::All => true,
        ConnectFilter::Online => ag.detected,
        ConnectFilter::Pending => ag.detected && !is_agent_wired(ag),
        ConnectFilter::NotInstalled => !ag.detected,
    }
}

fn color_with_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut c = Hsla::from(rgb(hex));
    c.a = alpha.clamp(0.0, 1.0);
    c
}

// ---------------------------------------------------------------------------
// Canvas primitives: restrained horizon wash + seamless optical signal bus
// ---------------------------------------------------------------------------

fn fill_ellipse_path(window: &mut Window, cx: f32, cy: f32, rx: f32, ry: f32, color: Hsla) {
    if rx <= 0.5 || ry <= 0.5 || color.a <= 0.002 {
        return;
    }
    const SEGMENTS: usize = 28;
    let mut pb = PathBuilder::fill();
    for i in 0..SEGMENTS {
        let ang = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        let pt = point(px(cx + ang.cos() * rx), px(cy + ang.sin() * ry));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn paint_hub_ambient_glow(bounds: Bounds<Pixels>, glow_hex: u32, window: &mut Window) {
    let w = bounds.size.width.as_f32();
    let cx = bounds.origin.x.as_f32() + w * 0.5;
    let cy = bounds.origin.y.as_f32();
    let base_rx = (w * 0.34).min(240.0).max(80.0);
    let base_ry = 68.0;
    let scales = [1.0_f32, 0.78, 0.56, 0.36];
    let alphas: [f32; 4] = if is_dark_mode() {
        [0.012, 0.016, 0.024, 0.042]
    } else {
        [0.007, 0.010, 0.015, 0.024]
    };
    for (scale, alpha) in scales.into_iter().zip(alphas) {
        fill_ellipse_path(
            window,
            cx,
            cy,
            base_rx * scale,
            base_ry * scale,
            color_with_alpha(glow_hex, alpha),
        );
    }
}

fn paint_optical_bus(bounds: Bounds<Pixels>, glow_hex: u32, phase: f32, window: &mut Window) {
    let p = pal();
    let x0 = bounds.origin.x.as_f32();
    let x1 = x0 + bounds.size.width.as_f32();
    // Flush at the bottom pixel edge so vertical cartridge pins meet the bus line with 0px gap.
    let y = bounds.origin.y.as_f32() + bounds.size.height.as_f32() - 1.0;
    if x1 - x0 <= 4.0 {
        return;
    }
    let mut base_pb = PathBuilder::stroke(px(2.));
    base_pb.move_to(point(px(x0), px(y)));
    base_pb.line_to(point(px(x1), px(y)));
    if let Ok(path) = base_pb.build() {
        window.paint_path(path, Hsla::from(rgb(p.border_soft)));
    }

    let dash = 6.0_f32;
    let period = 12.0_f32;
    let shift = phase.rem_euclid(1.0) * period;
    let mut start = x0 - period + shift;
    let dash_color = color_with_alpha(glow_hex, if is_dark_mode() { 0.72 } else { 0.58 });
    let mut dash_pb = PathBuilder::stroke(px(2.));
    let mut has_seg = false;
    while start < x1 {
        let seg_a = start.max(x0);
        let seg_b = (start + dash).min(x1);
        if seg_b > seg_a + 0.25 {
            dash_pb.move_to(point(px(seg_a), px(y)));
            dash_pb.line_to(point(px(seg_b), px(y)));
            has_seg = true;
        }
        start += period;
    }
    if has_seg {
        if let Ok(path) = dash_pb.build() {
            window.paint_path(path, dash_color);
        }
    }
}

fn render_optical_bus_line(glow_hex: u32, animate: bool) -> AnyElement {
    let strip = div().w_full().h(px(4.)).px(px(34.)).relative();
    if animate {
        strip
            .child(
                div().w_full().h_full().with_animation(
                    SharedString::from("connect-optical-bus-live"),
                    Animation::new(Duration::from_millis(2200))
                        .repeat()
                        .with_easing(linear),
                    move |el, phase| {
                        el.child(
                            canvas(
                                |bounds, _, _| bounds,
                                move |bounds, _, window, _| {
                                    paint_optical_bus(bounds, glow_hex, phase, window);
                                },
                            )
                            .w_full()
                            .h_full(),
                        )
                    },
                ),
            )
            .into_any_element()
    } else {
        strip
            .child(
                canvas(
                    |bounds, _, _| bounds,
                    move |bounds, _, window, _| {
                        paint_optical_bus(bounds, glow_hex, 0.0, window);
                    },
                )
                .w_full()
                .h_full(),
            )
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Shared building blocks (DESIGN.md segmented troughs + borderless tonal wells)
// ---------------------------------------------------------------------------

fn filter_seg(
    id: &'static str,
    label: String,
    count: usize,
    active: bool,
    filter: ConnectFilter,
    accent_pending: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> Stateful<Div> {
    let p = pal();
    let label_color = if active {
        if accent_pending {
            p.ochre
        } else {
            p.ink_focal
        }
    } else {
        p.ink_muted
    };
    let count_color = if active {
        if accent_pending {
            p.ochre_meta
        } else {
            p.indigo_meta
        }
    } else {
        p.ink_disabled
    };
    div()
        .id(id)
        .h(px(24.))
        .px(px(SPACE_2))
        .rounded(px(6.))
        .flex()
        .items_center()
        .gap(px(SPACE_INLINE))
        .cursor_pointer()
        .bg(if active {
            rgb(p.bg_card).into()
        } else {
            gpui::transparent_black()
        })
        .border_1()
        .border_color(if active {
            rgb(p.border_soft).into()
        } else {
            gpui::transparent_black()
        })
        .when(!active, |el| el.hover(|s| s.bg(rgb(pal().bg_hover))))
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(label_color))
                .child(label),
        )
        .child(
            div()
                .text_size(px(FONT_MONO_META))
                .font_family(MONO_FONT)
                .text_color(rgb(count_color))
                .child(count.to_string()),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.connect_filter = filter;
            cx.notify();
        }))
}

fn segmented_track_option(
    id: &'static str,
    label: String,
    active: bool,
    disabled: bool,
    batch_tinted: bool,
    on_click: impl Fn(&mut MemoryRecallApp, &mut Context<MemoryRecallApp>) + 'static,
    cx: &mut Context<MemoryRecallApp>,
) -> Stateful<Div> {
    let p = pal();
    let active_border = if batch_tinted {
        p.indigo_border
    } else {
        p.border_soft
    };
    let fg = if disabled {
        p.ink_disabled
    } else if active {
        if batch_tinted {
            p.indigo_active
        } else {
            p.ink_focal
        }
    } else if batch_tinted {
        p.indigo_meta
    } else {
        p.ink_2
    };
    let el = div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(26.))
        .px(px(SPACE_2))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .bg(if active {
            rgb(p.bg_card).into()
        } else {
            gpui::transparent_black()
        })
        .border_1()
        .border_color(if active {
            rgb(active_border).into()
        } else {
            gpui::transparent_black()
        })
        .text_size(px(FONT_CAPTION))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(rgb(fg))
        .child(label);
    if disabled {
        el.cursor_default()
    } else {
        el.cursor_pointer()
            .when(!active, |s| s.hover(|hs| hs.bg(rgb(pal().bg_hover))))
            .on_click(cx.listener(move |this, _, _, cx| {
                on_click(this, cx);
                cx.notify();
            }))
    }
}

/// Borderless tonal well module for the control deck (no nested bordered cards, no eyebrow kickers).
fn deck_module(
    icon: IconName,
    title: AnyElement,
    right_meta: Option<AnyElement>,
    desc: String,
    body: AnyElement,
    batch_tinted: bool,
) -> AnyElement {
    let p = pal();
    let icon_color = if batch_tinted {
        p.indigo_active
    } else {
        p.indigo_meta
    };
    let desc_color = if batch_tinted {
        p.indigo_meta
    } else {
        p.ink_muted
    };
    v_flex()
        .flex_1()
        .min_w(px(216.))
        .justify_between()
        .gap(px(SPACE_WELL))
        .p(px(SPACE_CARD))
        .rounded(px(8.))
        .bg(rgb(if batch_tinted {
            p.indigo_wash
        } else {
            p.bg_soft
        }))
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_GROUP))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(Icon::new(icon).small().text_color(rgb(icon_color)).flex_shrink_0())
                                .child(title),
                        )
                        .when_some(right_meta, |el, r| el.child(r)),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(16.))
                        .text_color(rgb(desc_color))
                        .child(desc),
                ),
        )
        .child(body)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Rail selection helpers
// ---------------------------------------------------------------------------

fn sync_batch_selection_single(this: &mut MemoryRecallApp, cx: &mut Context<MemoryRecallApp>) {
    if this.connect_batch_selected.len() == 1 {
        let only = this
            .connect_batch_selected
            .iter()
            .next()
            .cloned()
            .unwrap_or_default();
        if !only.is_empty() {
            this.connect_agent_id = only;
            this.connect_scope = ConnectScope::FullArchive;
            this.connect_ping = None;
            this.connect_diff_open = false;
            this.connect_diff_batch = false;
            this.refresh_connect_preview(cx);
        }
    }
}

fn toggle_batch_select_from_ui(
    this: &mut MemoryRecallApp,
    agent: &str,
    seed_active_single: bool,
    cx: &mut Context<MemoryRecallApp>,
) {
    if !this.connect_batch_mode && seed_active_single && !this.connect_agent_id.is_empty() {
        let current = this.connect_agent_id.clone();
        if current != agent {
            this.connect_batch_selected.insert(current);
        }
    }
    this.connect_batch_mode = true;
    if this.connect_batch_selected.contains(agent) {
        this.connect_batch_selected.remove(agent);
    } else {
        this.connect_batch_selected.insert(agent.to_string());
    }
    this.connect_batch_diff = None;
    this.connect_batch_diff_loading = false;
    sync_batch_selection_single(this, cx);
    cx.notify();
}

// ---------------------------------------------------------------------------
// Rail cartridge (100% Mica Quiet palette tokens)
// ---------------------------------------------------------------------------

fn render_slot(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    is_single: bool,
    is_checked: bool,
    in_batch: bool,
    glow_hex: u32,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let pin_color = if is_checked && in_batch {
        p.indigo
    } else if is_single {
        glow_hex
    } else if !ag.detected {
        p.border_soft
    } else {
        p.border
    };
    v_flex()
        .w(px(114.))
        .flex_shrink_0()
        .items_center()
        .gap(px(0.))
        // Flush top meets the optical bus bottom edge; bottom meets the cartridge top border.
        .child(div().w(px(2.)).h(px(8.)).bg(rgb(pin_color)))
        .child(render_cartridge(app, ag, is_single, is_checked, in_batch, cx))
        .into_any_element()
}

fn render_cartridge(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    is_single: bool,
    is_checked: bool,
    in_batch: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let fg_solid = solid_fg();
    let aid = ag.agent.clone();
    let detected = ag.detected;
    let broken = agent_has_broken_wiring(ag);
    let wired_ok = is_agent_wired(ag);
    let capture_only = is_capture_only(ag);
    let is_writing = app.connect_writing_agents.contains(&ag.agent);
    let is_pinging = app.connect_pinging_agents.contains(&ag.agent);
    let multi_checked = is_checked && in_batch;
    let single_sel = is_single && !multi_checked;
    let hoverable = detected && !multi_checked && !single_sel;

    let (card_bg, card_border) = if multi_checked {
        (rgb(p.indigo), rgb(p.indigo))
    } else if single_sel {
        (rgb(p.bg_selected), rgb(p.indigo))
    } else if !detected {
        (rgb(p.bg_soft), rgb(p.border))
    } else if broken {
        (rgb(p.bg_card), rgb(p.ochre_border))
    } else {
        (rgb(p.bg_card), rgb(p.border_soft))
    };

    let name_color = if multi_checked {
        rgb(fg_solid)
    } else if single_sel {
        rgb(p.ink_focal)
    } else if !detected {
        rgb(p.ink_disabled)
    } else {
        rgb(p.ink)
    };

    // --- corner checkbox ---
    let cb_bg = if is_checked {
        if multi_checked {
            rgb(fg_solid)
        } else {
            rgb(p.indigo)
        }
    } else {
        rgb(p.bg_card)
    };
    let cb_border = if is_checked {
        if multi_checked {
            rgb(fg_solid)
        } else {
            rgb(p.indigo)
        }
    } else {
        rgb(p.border_strong)
    };
    let cb_fg = if multi_checked {
        rgb(p.indigo)
    } else {
        rgb(fg_solid)
    };
    let group_name = SharedString::from(format!("cn-card-{aid}"));
    let cb_aid = ag.agent.clone();
    let checkbox = div()
        .id(SharedString::from(format!("cn-check-{aid}")))
        .absolute()
        .top(px(SPACE_1))
        .left(px(SPACE_1))
        .size(px(16.))
        .rounded(px(4.))
        .border_1()
        .border_color(cb_border)
        .bg(cb_bg)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(!in_batch && !is_checked, |el| {
            el.opacity(0.0)
                .group_hover(group_name.clone(), |s| s.opacity(1.0))
        })
        .when(is_checked, |el| {
            el.child(Icon::new(IconName::Check).xsmall().text_color(cb_fg))
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            toggle_batch_select_from_ui(this, &cb_aid, true, cx);
        }));

    // --- top-right status dots ---
    let show_amber_dot = detected && ((ag.skill_supported && !ag.skill_installed) || broken);
    let dot_color = if is_writing || is_pinging {
        if multi_checked {
            fg_solid
        } else {
            p.indigo_active
        }
    } else if !detected {
        p.dot_idle
    } else if broken {
        p.ochre
    } else if capture_only {
        p.teal
    } else if is_hook_healthy(ag) || wired_ok {
        if multi_checked {
            fg_solid
        } else {
            p.ok_dot
        }
    } else {
        p.indigo_border
    };

    let status_dots = h_flex()
        .absolute()
        .top(px(SPACE_2))
        .right(px(SPACE_2))
        .items_center()
        .gap(px(SPACE_1))
        .when(show_amber_dot && !multi_checked, |el| {
            el.child(div().size(px(6.)).rounded_full().bg(rgb(p.ochre)))
        })
        .child(div().size(px(6.)).rounded_full().bg(rgb(dot_color)));

    // --- logo tile ---
    let (chip_bg, chip_fg, chip_border) = agent_chip_colors(&ag.agent);
    let logo = div()
        .size(px(32.))
        .rounded(px(8.))
        .border_1()
        .border_color(if multi_checked {
            rgb(fg_solid).opacity(0.24)
        } else if single_sel {
            rgb(p.indigo_border)
        } else {
            rgb(chip_border)
        })
        .bg(if multi_checked {
            rgb(fg_solid).opacity(0.16)
        } else if single_sel {
            rgb(p.bg_card)
        } else {
            rgb(chip_bg)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(agent_brand_icon(
            &ag.agent,
            18.,
            Hsla::from(rgb(if multi_checked { fg_solid } else { chip_fg })),
        ));

    // --- combined single-row status/latency + uppercase H badge ---
    let latency = app.connect_latency_ms.get(&ag.agent).copied();
    let (status_text, status_color) = if is_writing {
        (
            t!("connect.card_writing").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.9)
            } else {
                rgb(p.indigo_active).into()
            },
        )
    } else if is_pinging {
        (
            t!("connect.card_pinging").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.9)
            } else {
                rgb(p.indigo_active).into()
            },
        )
    } else if !detected {
        (
            t!("connect.not_installed").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.8)
            } else {
                rgb(p.ink_disabled).into()
            },
        )
    } else if let Some(ms) = latency {
        (
            format!("{ms}ms"),
            if multi_checked {
                rgb(fg_solid).opacity(0.9)
            } else if single_sel {
                rgb(p.indigo_active).into()
            } else {
                rgb(p.ink_muted).into()
            },
        )
    } else if broken {
        (
            t!("connect.status_broken").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.9)
            } else {
                rgb(p.ochre).into()
            },
        )
    } else if wired_ok {
        (
            t!("connect.status_connected").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.9)
            } else if single_sel {
                rgb(p.indigo_active).into()
            } else {
                rgb(p.ok).into()
            },
        )
    } else if capture_only {
        (
            t!("connect.local_capture_only").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.9)
            } else {
                rgb(p.teal).into()
            },
        )
    } else {
        (
            t!("connect.needs_setup").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.82)
            } else if single_sel {
                rgb(p.indigo_meta).into()
            } else {
                rgb(p.ink_muted).into()
            },
        )
    };

    let mut meta_row = h_flex()
        .w_full()
        .h(px(16.))
        .items_center()
        .justify_center()
        .gap(px(SPACE_INLINE))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(status_color)
                .child(status_text),
        );

    if detected && ag.hook_supported {
        let hooks_on = ag.hook_enabled;
        let (h_bg, h_fg, h_border) = if multi_checked {
            if hooks_on {
                (
                    rgb(fg_solid).opacity(0.24),
                    rgb(fg_solid).into(),
                    rgb(fg_solid).opacity(0.32),
                )
            } else {
                (
                    rgb(fg_solid).opacity(0.10),
                    rgb(fg_solid).opacity(0.72),
                    rgb(fg_solid).opacity(0.20),
                )
            }
        } else if hooks_on {
            (
                rgb(p.ok_soft).into(),
                rgb(p.ok_meta).into(),
                rgb(p.ok_border).into(),
            )
        } else {
            (
                rgb(p.bg_well).into(),
                rgb(p.ink_muted).into(),
                rgb(p.border_soft).into(),
            )
        };
        meta_row = meta_row.child(
            div()
                .h(px(16.))
                .px(px(SPACE_1))
                .flex_shrink_0()
                .rounded(px(4.))
                .border_1()
                .border_color(h_border)
                .bg(h_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FONT_MONO_META))
                .font_family(MONO_FONT)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(h_fg)
                .child("H"),
        );
    }

    let name = agent_short_name(&ag.agent);
    let click_aid = ag.agent.clone();
    div()
        .id(SharedString::from(format!("cn-card-{aid}")))
        .group(group_name)
        .relative()
        .w_full()
        .flex_shrink_0()
        .px(px(SPACE_2))
        .pt(px(SPACE_3))
        .pb(px(SPACE_2))
        .rounded(px(12.))
        .border_1()
        .border_color(card_border)
        .bg(card_bg)
        .cursor_pointer()
        .when(!detected && !multi_checked, |el| el.border_dashed())
        .when(hoverable, |el| {
            el.hover(|s| s.border_color(rgb(pal().indigo_border)))
        })
        .child(checkbox)
        .child(status_dots)
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap(px(SPACE_1))
                .child(logo)
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(name_color)
                        .child(name),
                )
                .child(meta_row),
        )
        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
            let mods = ev.modifiers();
            let cmd = mods.control || mods.platform || mods.shift;
            if this.connect_batch_mode || cmd {
                toggle_batch_select_from_ui(this, &click_aid, cmd, cx);
            } else {
                this.select_connect_agent(click_aid.clone(), cx);
            }
        }))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Top bus dock card (single compact toolbar row + seamless rail / capped grid)
// ---------------------------------------------------------------------------

fn render_bus_card(
    app: &MemoryRecallApp,
    agents: &[AgentConnectStatus],
    in_batch: bool,
    single_agent: Option<&AgentConnectStatus>,
    filtered: &[&AgentConnectStatus],
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let online_detected: Vec<String> = agents
        .iter()
        .filter(|a| a.detected)
        .map(|a| a.agent.clone())
        .collect();
    let hooks_off_agents: Vec<String> = agents
        .iter()
        .filter(|a| a.detected && a.hook_supported && !a.hook_enabled)
        .map(|a| a.agent.clone())
        .collect();
    let selected_count = app.connect_batch_selected.len();

    let glow = if in_batch && selected_count >= 2 {
        p.indigo
    } else if let Some(ag) = single_agent {
        agent_aurora_color(&ag.agent)
    } else {
        p.indigo_border
    };

    let all_count = agents.len();
    let not_installed_count = agents.iter().filter(|a| !a.detected).count();
    let pending_count = agents
        .iter()
        .filter(|a| a.detected && !is_agent_wired(a))
        .count();
    let online_count = agents.iter().filter(|a| a.detected).count();

    let filter_track = h_flex()
        .items_center()
        .gap(px(SPACE_1))
        .p(px(SPACE_1))
        .rounded(px(8.))
        .bg(rgb(p.tab_bar))
        .flex_wrap()
        .child(filter_seg(
            "cn-f-all",
            t!("connect.bus_filter_all").into_owned(),
            all_count,
            app.connect_filter == ConnectFilter::All,
            ConnectFilter::All,
            false,
            cx,
        ))
        .child(filter_seg(
            "cn-f-online",
            t!("connect.bus_filter_online").into_owned(),
            online_count,
            app.connect_filter == ConnectFilter::Online,
            ConnectFilter::Online,
            false,
            cx,
        ))
        .child(filter_seg(
            "cn-f-pending",
            t!("connect.bus_filter_pending").into_owned(),
            pending_count,
            app.connect_filter == ConnectFilter::Pending,
            ConnectFilter::Pending,
            true,
            cx,
        ))
        .child(filter_seg(
            "cn-f-notinstalled",
            t!("connect.bus_filter_not_installed").into_owned(),
            not_installed_count,
            app.connect_filter == ConnectFilter::NotInstalled,
            ConnectFilter::NotInstalled,
            false,
            cx,
        ));

    let batch_label = if selected_count > 0 {
        t!("connect.bus_batch_mode_n", count = selected_count).into_owned()
    } else {
        t!("connect.bus_batch_mode").into_owned()
    };
    let expand_label = if app.connect_rail_expanded {
        t!("connect.bus_collapse").into_owned()
    } else {
        t!("connect.bus_expand", count = filtered.len()).into_owned()
    };
    let select_hint = if cfg!(target_os = "macos") {
        t!("connect.bus_select_hint_mac").into_owned()
    } else {
        t!("connect.bus_select_hint").into_owned()
    };

    let toolbar_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_1))
                .flex_wrap()
                .child(action_btn(
                    "cn-q-online",
                    t!("connect.bus_quick_online", count = online_detected.len()).into_owned(),
                    BtnKind::Ghost,
                    None,
                    true,
                    online_detected.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        this.connect_batch_mode = true;
                        this.connect_batch_selected = online_detected.iter().cloned().collect();
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                        sync_batch_selection_single(this, cx);
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "cn-q-hooks-off",
                    t!("connect.bus_quick_hooks_off").into_owned(),
                    BtnKind::Ghost,
                    None,
                    true,
                    hooks_off_agents.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        this.connect_batch_mode = true;
                        this.connect_batch_selected = hooks_off_agents.iter().cloned().collect();
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                        sync_batch_selection_single(this, cx);
                        cx.notify();
                    }),
                ))
                .when(in_batch, |el| {
                    el.child(action_btn(
                        "cn-q-invert",
                        t!("connect.bus_quick_invert").into_owned(),
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            let ids: Vec<String> = this
                                .snapshot
                                .connect_agents
                                .iter()
                                .filter(|a| a.detected)
                                .map(|a| a.agent.clone())
                                .collect();
                            let mut next = BTreeSet::new();
                            for id in ids {
                                if !this.connect_batch_selected.contains(&id) {
                                    next.insert(id);
                                }
                            }
                            this.connect_batch_selected = next;
                            this.connect_batch_diff = None;
                            this.connect_batch_diff_loading = false;
                            sync_batch_selection_single(this, cx);
                            cx.notify();
                        }),
                    ))
                    .child(action_btn(
                        "cn-q-exit",
                        t!("connect.bus_quick_exit").into_owned(),
                        BtnKind::Danger,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.connect_batch_mode = false;
                            this.connect_batch_selected.clear();
                            this.connect_batch_scope = None;
                            this.connect_batch_diff = None;
                            this.connect_batch_diff_loading = false;
                            cx.notify();
                        }),
                    ))
                })
                .when(!in_batch && !compact, |el| {
                    el.child(
                        div()
                            .pl(px(SPACE_1))
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(p.ink_muted))
                            .child(select_hint),
                    )
                }),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .child(action_btn(
                    "cn-bus-batch-mode",
                    batch_label,
                    if app.connect_batch_mode || in_batch {
                        BtnKind::Primary
                    } else {
                        BtnKind::Secondary
                    },
                    Some(IconName::List),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        if this.connect_batch_mode || !this.connect_batch_selected.is_empty() {
                            this.connect_batch_mode = false;
                            this.connect_batch_selected.clear();
                            this.connect_batch_scope = None;
                            this.connect_batch_diff = None;
                            this.connect_batch_diff_loading = false;
                        } else {
                            this.connect_batch_mode = true;
                            if !this.connect_agent_id.is_empty() {
                                this.connect_batch_selected
                                    .insert(this.connect_agent_id.clone());
                            }
                        }
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "cn-bus-expand",
                    expand_label,
                    BtnKind::Secondary,
                    Some(if app.connect_rail_expanded {
                        IconName::Minimize2
                    } else {
                        IconName::Maximize2
                    }),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.connect_rail_expanded = !this.connect_rail_expanded;
                        cx.notify();
                    }),
                )),
        );

    let toolbar_row = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(filter_track)
        .child(toolbar_right);

    let cards_section: AnyElement = if filtered.is_empty() {
        empty_state_card(
            IconName::Plug,
            t!("connect.bus_filter_empty").into_owned(),
            t!("connect.empty_desc").into_owned(),
            None,
        )
        .into_any_element()
    } else if app.connect_rail_expanded {
        div()
            .id("cn-bus-grid-scroll")
            .w_full()
            .max_h(px(232.))
            .overflow_y_scrollbar()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_start()
                    .gap(px(SPACE_2))
                    .p(px(SPACE_1))
                    .children(filtered.iter().map(|ag| {
                        let checked = in_batch && app.connect_batch_selected.contains(&ag.agent);
                        let single = !in_batch
                            && single_agent.map(|s| s.agent == ag.agent).unwrap_or(false);
                        div().w(px(112.)).flex_shrink_0().child(render_cartridge(
                            app, ag, single, checked, in_batch, cx,
                        ))
                    })),
            )
            .into_any_element()
    } else {
        let cur_x = app.connect_rail_scroll_handle.offset().x.as_f32();
        let max_x = app.connect_rail_scroll_handle.max_offset().x.as_f32();
        let left_disabled = max_x <= 1.0 || cur_x >= -1.0;
        let right_disabled = max_x <= 1.0 || cur_x <= -max_x + 1.0;

        let left_btn = rail_arrow(
            "cn-rail-left",
            IconName::ChevronLeft,
            260.0,
            left_disabled,
            t!("connect.bus_scroll_left").into_owned(),
            cx,
        );
        let right_btn = rail_arrow(
            "cn-rail-right",
            IconName::ChevronRight,
            -260.0,
            right_disabled,
            t!("connect.bus_scroll_right").into_owned(),
            cx,
        );
        let track = div()
            .id("cn-bus-rail")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .overflow_y_hidden()
            .track_scroll(&app.connect_rail_scroll_handle)
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let (dx_raw, dy_raw) = match ev.delta {
                    ScrollDelta::Lines(pt) => (pt.x * 24.0, pt.y * 24.0),
                    ScrollDelta::Pixels(pt) => (pt.x.as_f32(), pt.y.as_f32()),
                };
                if dy_raw.abs() > dx_raw.abs() && dy_raw.abs() > 0.01 {
                    let handle = &this.connect_rail_scroll_handle;
                    let cur = handle.offset().x.as_f32();
                    let max = handle.max_offset().x.as_f32();
                    let next = clamp_horizontal_scroll(cur, dy_raw, max);
                    if (next - cur).abs() > 0.01 {
                        handle.set_offset(Point::new(px(next), px(0.)));
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
            .child(
                h_flex()
                    .items_start()
                    .gap(px(SPACE_2))
                    .pb(px(SPACE_1))
                    .children(filtered.iter().map(|ag| {
                        let checked = in_batch && app.connect_batch_selected.contains(&ag.agent);
                        let single = !in_batch
                            && single_agent.map(|s| s.agent == ag.agent).unwrap_or(false);
                        render_slot(app, ag, single, checked, in_batch, glow, cx)
                    })),
            );
        v_flex()
            .w_full()
            .gap(px(0.))
            .child(render_optical_bus_line(glow, !app.is_demo_mode))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(SPACE_1))
                    .child(left_btn)
                    .child(track)
                    .child(right_btn),
            )
            .into_any_element()
    };

    div()
        .relative()
        .w_full()
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(p.border_soft))
        .overflow_hidden()
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |bounds, _, window, _| {
                    paint_hub_ambient_glow(bounds, glow, window);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(72.)),
        )
        .child(
            v_flex()
                .relative()
                .w_full()
                .gap(px(SPACE_WELL))
                .p(px(SPACE_CARD))
                .child(toolbar_row)
                .child(cards_section),
        )
        .into_any_element()
}

fn rail_arrow(
    id: &'static str,
    icon: IconName,
    delta: f32,
    disabled: bool,
    aria_label: String,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    icon_action_btn(
        id,
        aria_label,
        icon,
        BtnKind::Secondary,
        disabled,
        cx.listener(move |this, _, _, cx| {
            let handle = &this.connect_rail_scroll_handle;
            let cur = handle.offset().x.as_f32();
            let max = handle.max_offset().x.as_f32();
            let next = clamp_horizontal_scroll(cur, delta, max);
            handle.set_offset(Point::new(px(next), px(0.)));
            cx.notify();
        }),
    )
    .into_any_element()
}

// ---------------------------------------------------------------------------
// Bottom deck: empty
// ---------------------------------------------------------------------------

fn render_batch_empty(
    app: &MemoryRecallApp,
    online_ids: &[String],
    online_count: usize,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let select_all_ids = online_ids.to_vec();
    let fallback_agent = app
        .snapshot
        .connect_agents
        .iter()
        .find(|a| a.agent == "claude" && a.detected)
        .or_else(|| app.snapshot.connect_agents.iter().find(|a| a.detected));

    let view_btn: Option<AnyElement> = fallback_agent.map(|ag| {
        let aid = ag.agent.clone();
        let name = ag.display_name.clone();
        action_btn(
            "cn-empty-view-first",
            t!("connect.deck_empty_view_agent", name = name.as_str()).into_owned(),
            BtnKind::Secondary,
            Some(IconName::SquareTerminal),
            true,
            false,
            cx.listener(move |this, _, _, cx| {
                this.connect_batch_mode = false;
                this.connect_batch_selected.clear();
                this.connect_batch_scope = None;
                this.select_connect_agent(aid.clone(), cx);
            }),
        )
        .into_any_element()
    });

    v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .gap(px(SPACE_GROUP))
        .p(px(SPACE_PAGE))
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_dashed()
        .border_color(rgb(p.border))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_2))
                .child(t!("connect.deck_diff_empty").into_owned()),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(p.ink_muted))
                .child(t!("connect.deck_diff_empty_desc").into_owned()),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .justify_center()
                .child(action_btn(
                    "cn-empty-select-all",
                    t!("connect.deck_empty_select_online", count = online_count).into_owned(),
                    BtnKind::Primary,
                    Some(IconName::Check),
                    true,
                    online_count == 0,
                    cx.listener(move |this, _, _, cx| {
                        this.connect_batch_mode = true;
                        this.connect_batch_selected = select_all_ids.iter().cloned().collect();
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                        sync_batch_selection_single(this, cx);
                        cx.notify();
                    }),
                ))
                .when_some(view_btn, |el, b| el.child(b)),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Bottom deck: single cartridge console
// ---------------------------------------------------------------------------

/// Ready-to-send prompt card placed under the single-agent deck: users can copy the
/// generated instructions into their own agent instead of writing config files by hand.
/// Purely presentational — nothing here mutates agent configuration on disk.
fn render_connect_guide_card(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let bin = resolve_connect_mrecall(&app.home, app.is_demo_mode);
    let skill_src = resolve_bundled_skill_path();
    let Ok(guide) = build_connect_guide(&app.home_paths, &ag.agent, &bin, skill_src.as_deref())
    else {
        return div().into_any_element();
    };

    let header_left = h_flex()
        .items_center()
        .gap(px(SPACE_3))
        .min_w(px(240.))
        .flex_1()
        .child(
            div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(p.indigo_border))
                .bg(rgb(p.indigo_soft))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::SquareTerminal)
                        .small()
                        .text_color(rgb(p.indigo)),
                ),
        )
        .child(
            v_flex()
                .min_w_0()
                .gap(px(SPACE_1))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_SECTION_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child(t!("connect.guide_title").into_owned()),
                        )
                        .child(pill(
                            t!("connect.guide_tag", name = guide.display_name.as_str())
                                .into_owned(),
                            PillTone::Accent,
                        )),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(16.))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            t!("connect.guide_desc", name = guide.display_name.as_str())
                                .into_owned(),
                        ),
                ),
        );

    let copy_all_text = guide.text.clone();
    let copy_mcp_text = guide.mcp_snippet.clone();
    let header_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .flex_shrink_0()
        .child(action_btn(
            "cn-guide-copy-mcp",
            t!("connect.guide_copy_mcp").into_owned(),
            BtnKind::Secondary,
            Some(IconName::Copy),
            true,
            copy_mcp_text.is_none(),
            cx.listener(move |this, _, _, cx| {
                if let Some(text) = copy_mcp_text.clone() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    this.show_toast(t!("connect.guide_copied_mcp").into_owned(), cx);
                }
            }),
        ))
        .child(action_btn(
            "cn-guide-copy-all",
            t!("connect.guide_copy_all").into_owned(),
            BtnKind::Primary,
            Some(IconName::Copy),
            true,
            false,
            cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_all_text.clone()));
                this.show_toast(t!("connect.guide_copied_all").into_owned(), cx);
            }),
        ));

    let guide_well = code_well()
        .id("cn-guide-text")
        .flex_1()
        .min_w(px(0.))
        .max_h(px(176.))
        .overflow_y_scrollbar()
        .child(guide.text.clone());

    let mut steps: Vec<String> = Vec::new();
    if ag.mcp_supported {
        steps.push(t!("connect.guide_step_mcp").into_owned());
    }
    if ag.skill_supported {
        steps.push(t!("connect.guide_step_skill").into_owned());
    }
    if ag.hook_supported {
        steps.push(t!("connect.guide_step_hooks").into_owned());
    }
    if steps.is_empty() {
        steps.push(t!("connect.guide_step_capture").into_owned());
    }
    steps.push(t!("connect.guide_step_verify").into_owned());

    let side_panel = v_flex()
        .w(px(232.))
        .flex_shrink_0()
        .gap(px(SPACE_GROUP))
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_2))
                .child(t!("connect.guide_side_title").into_owned()),
        )
        .children(steps.into_iter().enumerate().map(|(idx, step)| {
            h_flex()
                .w_full()
                .items_start()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .size(px(16.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(p.bg_well))
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(p.ink_muted))
                        .child(format!("{}", idx + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(16.))
                        .text_color(rgb(p.ink))
                        .child(step),
                )
        }))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .child(
                    Icon::new(IconName::ShieldCheck)
                        .xsmall()
                        .text_color(rgb(p.ok_dot)),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(16.))
                        .text_color(rgb(p.ink_muted))
                        .child(t!("connect.guide_safe_note").into_owned()),
                ),
        );

    card_surface()
        .w_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(header_left)
                .child(header_right),
        )
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(SPACE_3))
                .child(guide_well)
                .child(side_panel),
        )
        .into_any_element()
}

fn render_single_deck(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let is_trae = ag.agent == "trae_cn";
    let broken = agent_has_broken_wiring(ag);
    let wired_ok = is_agent_wired(ag);
    let mcp_supported = ag.mcp_supported;
    let mcp_connected = ag.mcp_configured;
    let mcp_healthy = is_mcp_healthy(ag);
    let skill_supported = ag.skill_supported;
    let skill_installed = ag.skill_installed;
    let hook_supported = ag.hook_supported;
    let hook_enabled = ag.hook_enabled;
    let hook_healthy = is_hook_healthy(ag);
    let is_writing = app.connect_writing_agents.contains(&ag.agent);

    let guide_card = render_connect_guide_card(app, ag, cx);

    if !ag.detected {
        return v_flex()
            .w_full()
            .gap(px(SPACE_SECTION))
            .child(card_surface().w_full().child(empty_state_card(
                IconName::Plug,
                t!("connect.agent_missing", name = ag.display_name.as_str()).into_owned(),
                ag.config_path.clone(),
                Some(
                    action_btn(
                        "cn-redetect",
                        t!("connect.redetect").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::RefreshCw),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.reload_snapshot(cx);
                            this.show_toast(t!("connect.refreshed_toast").into_owned(), cx);
                        }),
                    )
                    .into_any_element(),
                ),
            )))
            .child(guide_card)
            .into_any_element();
    }

    let preview_opt = app
        .connect_preview
        .as_ref()
        .filter(|pv| pv.agent == ag.agent && pv.scope == app.connect_scope);
    let manual_text: Option<String> = preview_opt.and_then(|pv| match &pv.preview {
        Ok(cfg) => Some(cfg.proposed_content.clone()),
        Err(_) => None,
    });
    let preview_error: Option<String> = preview_opt.and_then(|pv| match &pv.preview {
        Ok(_) => None,
        Err(err) => Some(err.clone()),
    });

    let status_label = if broken {
        t!("connect.status_broken").into_owned()
    } else if mcp_supported {
        if mcp_healthy {
            t!("connect.status_connected").into_owned()
        } else if wired_ok {
            t!("connect.status_partial").into_owned()
        } else {
            t!("connect.status_pending").into_owned()
        }
    } else if is_trae {
        if hook_healthy {
            t!("connect.status_hook_active").into_owned()
        } else {
            t!("connect.status_hook_pending").into_owned()
        }
    } else {
        t!("connect.local_capture_only").into_owned()
    };
    let status_tone = if broken {
        PillTone::Ochre
    } else if mcp_supported && mcp_healthy {
        PillTone::Ok
    } else if !mcp_supported && is_trae && hook_healthy {
        PillTone::Ok
    } else if is_capture_only(ag) {
        PillTone::Teal
    } else {
        PillTone::Neutral
    };

    // --- header ---
    let (chip_bg, chip_fg, chip_border) = agent_chip_colors(&ag.agent);
    let copy_path = ag.config_path.clone();
    let header_left = h_flex()
        .items_center()
        .gap(px(SPACE_3))
        .min_w(px(240.))
        .flex_1()
        .child(
            div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(chip_border))
                .bg(rgb(chip_bg))
                .flex()
                .items_center()
                .justify_center()
                .child(agent_brand_icon(&ag.agent, 20., Hsla::from(rgb(chip_fg)))),
        )
        .child(
            v_flex()
                .min_w_0()
                .gap(px(SPACE_1))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_SECTION_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child(ag.display_name.clone()),
                        )
                        .child(pill(status_label, status_tone)),
                )
                .child(
                    h_flex()
                        .id("cn-copy-path")
                        .cursor_pointer()
                        .min_w_0()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .text_color(rgb(p.ink_muted))
                        .hover(|s| s.text_color(rgb(pal().indigo_active)))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .child(copy_path.clone()),
                        )
                        .child(Icon::new(IconName::Copy).xsmall().flex_shrink_0())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_path.clone()));
                            this.show_toast(t!("connect.copied_path").into_owned(), cx);
                        })),
                ),
        );

    let test_aid = ag.agent.clone();
    let test_label = if app.connect_pinging {
        t!("connect.deck_single_testing").into_owned()
    } else if let Some(ms) = app.connect_latency_ms.get(&ag.agent) {
        t!("connect.deck_single_latency", ms = *ms).into_owned()
    } else {
        t!("connect.deck_single_test").into_owned()
    };
    let write_aid = ag.agent.clone();
    let write_label = if app.connect_applying {
        t!("connect.writing").into_owned()
    } else if mcp_connected {
        t!("connect.rewrite_cfg").into_owned()
    } else {
        t!("connect.write_cfg").into_owned()
    };
    let header_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .flex_shrink_0()
        .child(action_btn(
            "cn-deck-diff",
            t!("connect.deck_single_diff").into_owned(),
            BtnKind::Secondary,
            Some(IconName::GitCompare),
            true,
            !mcp_supported,
            cx.listener(|this, _, _, cx| {
                this.open_single_diff_modal(cx);
            }),
        ))
        .child(spinner_action_btn(
            "cn-deck-test",
            test_label,
            BtnKind::Secondary,
            Some(IconName::Activity),
            true,
            app.connect_pinging,
            !mcp_supported,
            cx.listener(move |this, _, _, cx| {
                this.connect_agent_id = test_aid.clone();
                this.test_mcp_connection(cx);
            }),
        ))
        .child(spinner_action_btn(
            "cn-deck-write",
            write_label,
            BtnKind::Primary,
            Some(if mcp_connected {
                IconName::Check
            } else {
                IconName::ShieldCheck
            }),
            true,
            app.connect_applying,
            app.connect_applying || !mcp_supported,
            cx.listener(move |this, _, _, cx| {
                this.connect_agent_all(write_aid.clone(), cx);
            }),
        ));

    // --- repair banner ---
    let repair_banner: Option<AnyElement> = if broken {
        let mut issues: Vec<String> = Vec::new();
        if ag.mcp_configured && !ag.mcp_binary_valid {
            issues.push(
                t!(
                    "connect.warn_mcp_missing",
                    path = ag.mcp_binary_path.as_deref().unwrap_or("mrecall")
                )
                .into_owned(),
            );
        }
        if ag.hook_enabled && !ag.hook_binary_valid {
            issues.push(
                t!(
                    "connect.warn_hook_missing",
                    path = ag.hook_binary_path.as_deref().unwrap_or("mrecall")
                )
                .into_owned(),
            );
        }
        if let Some(warn) = ag.hook_prereq_warning.as_deref() {
            let text = match warn {
                "codex_hooks_feature_disabled" => {
                    t!("connect.warn_codex_hooks_disabled").into_owned()
                }
                "hook_command_unquoted_backslash" => {
                    t!("connect.warn_hook_command_unquoted_backslash").into_owned()
                }
                _ => warn.to_string(),
            };
            issues.push(text);
        }
        let repair_aid = ag.agent.clone();
        Some(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    notice_banner(
                        IconName::TriangleAlert,
                        PillTone::Ochre,
                        issues.join(" · "),
                    )
                    .flex_1()
                    .min_w(px(200.)),
                )
                .child(spinner_action_btn(
                    "cn-deck-repair",
                    if app.connect_applying {
                        t!("connect.repairing").into_owned()
                    } else {
                        t!("connect.repair_btn").into_owned()
                    },
                    BtnKind::Ochre,
                    Some(IconName::RefreshCw),
                    true,
                    app.connect_applying,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.repair_agent_connection(repair_aid.clone(), cx);
                    }),
                ))
                .into_any_element(),
        )
    } else {
        None
    };

    // --- module 1: MCP channel ---
    let mcp_right: AnyElement = if !mcp_supported {
        pill(t!("connect.local_capture_only").into_owned(), PillTone::Teal).into_any_element()
    } else if mcp_healthy {
        pill(
            t!("connect.deck_mcp_channel_written").into_owned(),
            PillTone::Ok,
        )
        .into_any_element()
    } else if mcp_connected {
        pill(t!("connect.status_broken").into_owned(), PillTone::Ochre).into_any_element()
    } else {
        pill(
            t!("connect.deck_mcp_channel_unwritten").into_owned(),
            PillTone::Neutral,
        )
        .into_any_element()
    };

    let mcp_body: AnyElement = if !mcp_supported {
        div()
            .w_full()
            .px(px(SPACE_WELL))
            .py(px(SPACE_2))
            .rounded(px(8.))
            .bg(rgb(p.teal_soft))
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(p.teal))
            .child(if is_trae {
                t!("connect.mcp_trae_note").into_owned()
            } else {
                t!("connect.mcp_capture_note").into_owned()
            })
            .into_any_element()
    } else {
        let copy_text = manual_text.clone();
        h_flex()
            .w_full()
            .items_center()
            .gap(px(SPACE_2))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_1))
                    .p(px(SPACE_1))
                    .rounded(px(8.))
                    .bg(rgb(p.tab_bar))
                    .child(segmented_track_option(
                        "cn-scope-all",
                        t!("connect.scope_all").into_owned(),
                        true,
                        false,
                        false,
                        |this, cx| {
                            if this.connect_scope != ConnectScope::FullArchive {
                                this.connect_scope = ConnectScope::FullArchive;
                                this.refresh_connect_preview(cx);
                            }
                        },
                        cx,
                    )),
            )
            .child(icon_action_btn(
                "cn-copy-cfg",
                t!("connect.copy_cfg").into_owned(),
                IconName::Copy,
                BtnKind::Secondary,
                copy_text.is_none(),
                cx.listener(move |this, _, _, cx| {
                    if let Some(text) = copy_text.clone() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        this.show_toast(t!("connect.copied_cfg").into_owned(), cx);
                    }
                }),
            ))
            .into_any_element()
    };

    // --- module 2: CLI skill ---
    let skill_right: AnyElement = if !skill_supported {
        pill(t!("connect.unsupported").into_owned(), PillTone::Neutral).into_any_element()
    } else if skill_installed {
        pill(t!("connect.installed").into_owned(), PillTone::Ok).into_any_element()
    } else {
        pill(t!("connect.not_installed_skill").into_owned(), PillTone::Ochre).into_any_element()
    };

    let skill_title = h_flex()
        .min_w_0()
        .items_center()
        .gap(px(SPACE_1))
        .flex_wrap()
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .child(t!("connect.deck_skill_name_prefix").into_owned()),
        )
        .child(
            div()
                .px(px(SPACE_1))
                .py(px(1.))
                .rounded(px(5.))
                .bg(rgb(p.bg_well))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(p.ink_2))
                .child("memory-recall"),
        )
        .into_any_element();

    let skill_body: AnyElement = if skill_supported {
        let aid = ag.agent.clone();
        spinner_action_btn(
            "cn-skill-btn",
            if skill_installed {
                t!("connect.deck_skill_recheck").into_owned()
            } else {
                t!("connect.install").into_owned()
            },
            if skill_installed {
                BtnKind::Secondary
            } else {
                BtnKind::Primary
            },
            Some(if skill_installed {
                IconName::RefreshCw
            } else {
                IconName::Download
            }),
            false,
            is_writing && !app.connect_applying,
            is_writing,
            cx.listener(move |this, _, _, cx| this.install_agent_skill(aid.clone(), cx)),
        )
        .w_full()
        .into_any_element()
    } else {
        div()
            .w_full()
            .px(px(SPACE_WELL))
            .py(px(SPACE_2))
            .rounded(px(8.))
            .bg(rgb(p.bg_well))
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(p.ink_muted))
            .child(t!("connect.unsupported").into_owned())
            .into_any_element()
    };

    // --- module 3: session hooks + borderless real 7d telemetry strip ---
    let hooks_right: Option<AnyElement> = if hook_supported {
        let sw_aid = ag.agent.clone();
        Some(
            Switch::new("sw-cn-hooks")
                .checked(hook_enabled)
                .disabled(false)
                .color(Hsla::from(rgb(p.ok_switch)))
                .accessibility_label(t!("connect.session_hooks").into_owned())
                .on_change(cx.listener(move |this, val: &bool, _, cx| {
                    this.toggle_agent_hook(sw_aid.clone(), *val, cx);
                }))
                .into_any_element(),
        )
    } else {
        Some(pill(t!("connect.unsupported").into_owned(), PillTone::Neutral).into_any_element())
    };

    let (_, now_epoch) = now_iso_and_epoch();
    let telemetry = find_agent_telemetry(&app.snapshot.cache_telemetry.by_agent, &ag.agent);
    let (telemetry_val, telemetry_color) =
        if let Some(u) = telemetry.filter(|u| u.hits_7d > 0 || u.calls_7d > 0) {
            (
                t!(
                    "connect.deck_hooks_hits_val",
                    hits = u.hits_7d,
                    ago = format_relative_age(u.last_active_epoch, now_epoch)
                )
                .into_owned(),
                p.ink,
            )
        } else if !hook_supported {
            (t!("connect.unsupported").into_owned(), p.ink_muted)
        } else if hook_enabled && hook_healthy {
            (t!("connect.deck_hooks_ready_idle").into_owned(), p.ok)
        } else if hook_enabled {
            (t!("connect.status_broken").into_owned(), p.ochre)
        } else {
            (t!("connect.deck_hooks_pending").into_owned(), p.ink_muted)
        };

    let hooks_body: AnyElement = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .px(px(SPACE_WELL))
        .py(px(SPACE_2))
        .rounded(px(8.))
        .bg(rgb(p.bg_well))
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(p.ink_muted))
                .child(t!("connect.deck_hooks_hits_7d").into_owned()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(telemetry_color))
                .child(telemetry_val),
        )
        .into_any_element();

    let modules = h_flex()
        .w_full()
        .flex_wrap()
        .items_stretch()
        .gap(px(SPACE_3))
        .child(deck_module(
            IconName::Plug,
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .child(t!("connect.deck_mcp_title_full").into_owned())
                .into_any_element(),
            Some(mcp_right),
            t!("connect.deck_mcp_desc").into_owned(),
            mcp_body,
            false,
        ))
        .child(deck_module(
            IconName::SquareTerminal,
            skill_title,
            Some(skill_right),
            t!("connect.deck_skill_desc").into_owned(),
            skill_body,
            false,
        ))
        .child(deck_module(
            IconName::Activity,
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .child(if is_trae {
                    t!("connect.deck_hooks_capture_title").into_owned()
                } else {
                    t!("connect.deck_hooks_title").into_owned()
                })
                .into_any_element(),
            hooks_right,
            if is_trae {
                t!("connect.deck_hooks_capture_desc").into_owned()
            } else {
                t!("connect.deck_hooks_desc").into_owned()
            },
            hooks_body,
            false,
        ));

    let backup_note = h_flex()
        .items_center()
        .gap(px(SPACE_INLINE))
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(p.ink_muted))
        .child(
            Icon::new(IconName::ShieldCheck)
                .xsmall()
                .text_color(rgb(p.ok_dot)),
        )
        .child(t!("connect.deck_backup_note").into_owned());

    let mut deck = card_surface()
        .w_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(header_left)
                .child(header_right),
        )
        .when_some(repair_banner, |el, b| el.child(b))
        .child(modules)
        .child(backup_note);

    if let Some(ping) = &app.connect_ping {
        if !ping.ok {
            let msg = if let Some(err) = ping.error.as_deref() {
                t!("connect.ping_failed", error = err).into_owned()
            } else {
                t!("connect.ping_timeout").into_owned()
            };
            deck = deck.child(notice_banner(IconName::TriangleAlert, PillTone::Ochre, msg));
        }
    }
    if let Some(err) = preview_error {
        deck = deck.child(notice_banner(
            IconName::CircleX,
            PillTone::Rose,
            t!("connect.preview_failed", error = err).into_owned(),
        ));
    }
    v_flex()
        .w_full()
        .gap(px(SPACE_SECTION))
        .child(deck)
        .child(guide_card)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Bottom deck: linked batch console
// ---------------------------------------------------------------------------

fn render_batch_deck(
    app: &MemoryRecallApp,
    selected_agents: &[&AgentConnectStatus],
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let count = selected_agents.len();
    let detected = selected_agents.iter().filter(|a| a.detected).count();
    let mcp_applicable = selected_agents
        .iter()
        .filter(|a| a.detected && a.mcp_supported)
        .count();
    let skill_applicable = selected_agents
        .iter()
        .filter(|a| a.detected && a.skill_supported)
        .count();
    let skill_missing = selected_agents
        .iter()
        .filter(|a| a.detected && a.skill_supported && !a.skill_installed)
        .count();
    let skill_installed = skill_applicable.saturating_sub(skill_missing);
    let hook_applicable = selected_agents
        .iter()
        .filter(|a| a.detected && a.hook_supported)
        .count();
    let hooks_enabled = selected_agents
        .iter()
        .filter(|a| a.detected && a.hook_supported && a.hook_enabled)
        .count();
    let hooks_disabled = hook_applicable.saturating_sub(hooks_enabled);
    let hooks_unsupported = count.saturating_sub(hook_applicable);

    let global_count = mcp_applicable;
    let skip_count = count.saturating_sub(mcp_applicable);

    // --- avatars ---
    let mut avatars = h_flex().items_center();
    for (i, ag) in selected_agents.iter().take(5).enumerate() {
        let (bg, fg, _brd) = agent_chip_colors(&ag.agent);
        avatars = avatars.child(
            div()
                .size(px(30.))
                .flex_shrink_0()
                .rounded(px(8.))
                .bg(rgb(bg))
                .border_2()
                .border_color(rgb(p.indigo_wash))
                .when(i > 0, |el| el.ml(px(-8.)))
                .flex()
                .items_center()
                .justify_center()
                .child(agent_brand_icon(&ag.agent, 16., Hsla::from(rgb(fg)))),
        );
    }
    if count > 5 {
        avatars = avatars.child(
            div()
                .h(px(30.))
                .px(px(SPACE_2))
                .ml(px(-8.))
                .rounded(px(8.))
                .bg(rgb(p.indigo_soft))
                .border_2()
                .border_color(rgb(p.indigo_wash))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.indigo_active))
                .child(format!("+{}", count - 5)),
        );
    }

    let names = selected_agents
        .iter()
        .map(|a| a.display_name.clone())
        .collect::<Vec<_>>()
        .join(" · ");

    let header_left = h_flex()
        .items_center()
        .gap(px(SPACE_3))
        .min_w(px(240.))
        .flex_1()
        .child(avatars)
        .child(
            v_flex()
                .min_w_0()
                .gap(px(SPACE_1))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child(t!("connect.deck_batch_title").into_owned()),
                        )
                        .child(pill(
                            t!("connect.deck_batch_linked", count = count).into_owned(),
                            PillTone::Accent,
                        )),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.indigo_meta))
                        .child(names),
                ),
        );

    let header_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .flex_shrink_0()
        .child(spinner_action_btn(
            "cn-batch-diff",
            t!("connect.deck_batch_merge_diff", count = mcp_applicable).into_owned(),
            BtnKind::Secondary,
            Some(IconName::GitCompare),
            true,
            app.connect_batch_diff_loading,
            mcp_applicable == 0,
            cx.listener(|this, _, _, cx| this.open_batch_diff_modal(cx)),
        ))
        .child(spinner_action_btn(
            "cn-batch-ping",
            if app.connect_batch_pinging {
                t!("connect.deck_batch_pinging").into_owned()
            } else {
                t!("connect.deck_batch_ping", count = mcp_applicable).into_owned()
            },
            BtnKind::Secondary,
            Some(IconName::Zap),
            true,
            app.connect_batch_pinging,
            mcp_applicable == 0,
            cx.listener(|this, _, _, cx| this.test_batch_connections(true, cx)),
        ))
        .child(spinner_action_btn(
            "cn-batch-write",
            t!("connect.deck_batch_write", count = detected).into_owned(),
            BtnKind::Primary,
            Some(IconName::Check),
            true,
            app.connect_batch_running,
            detected == 0,
            cx.listener(|this, _, _, cx| this.open_batch_connect_modal(cx)),
        ));

    // --- module 1: batch MCP ---
    let batch_mcp_body = h_flex()
        .w_full()
        .items_center()
        .gap(px(SPACE_1))
        .flex_wrap()
        .child(pill(
            t!("connect.deck_batch_chip_global", count = global_count).into_owned(),
            PillTone::Accent,
        ))
        .when(skip_count > 0, |el| {
            el.child(pill(
                t!("connect.deck_batch_chip_skip", count = skip_count).into_owned(),
                PillTone::Neutral,
            ))
        })
        .into_any_element();

    // --- module 2: batch skill ---
    let batch_skill_body = v_flex()
        .w_full()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_1))
                .flex_wrap()
                .when(skill_missing > 0, |el| {
                    el.child(pill(
                        t!("connect.deck_batch_chip_missing", count = skill_missing).into_owned(),
                        PillTone::Ochre,
                    ))
                    .child(pill(
                        t!(
                            "connect.deck_batch_chip_installed",
                            count = skill_installed
                        )
                        .into_owned(),
                        PillTone::Accent,
                    ))
                })
                .when(skill_missing == 0 && skill_applicable > 0, |el| {
                    el.child(pill(
                        t!("connect.deck_batch_skill_all_ready").into_owned(),
                        PillTone::Ok,
                    ))
                }),
        )
        .child(
            spinner_action_btn(
                "cn-bskill-sync",
                if skill_missing > 0 {
                    t!("connect.deck_batch_skill_sync", count = skill_missing).into_owned()
                } else {
                    t!(
                        "connect.deck_batch_skill_reverify",
                        count = skill_applicable
                    )
                    .into_owned()
                },
                if skill_missing > 0 {
                    BtnKind::Ochre
                } else {
                    BtnKind::Secondary
                },
                Some(if skill_missing > 0 {
                    IconName::Download
                } else {
                    IconName::RefreshCw
                }),
                false,
                app.connect_batch_running,
                app.connect_batch_running || skill_applicable == 0,
                cx.listener(|this, _, _, cx| this.sync_batch_skills(cx)),
            )
            .w_full(),
        )
        .into_any_element();

    // --- module 3: batch hooks (pure palette button tokens) ---
    let all_hooks_on = hook_applicable > 0 && hooks_disabled == 0;
    let all_hooks_off = hook_applicable > 0 && hooks_enabled == 0;
    let batch_hooks_body = v_flex()
        .w_full()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_1))
                .flex_wrap()
                .child(pill(
                    t!("connect.deck_batch_chip_enabled", count = hooks_enabled).into_owned(),
                    if hooks_enabled > 0 {
                        PillTone::Ok
                    } else {
                        PillTone::Neutral
                    },
                ))
                .child(pill(
                    t!("connect.deck_batch_chip_disabled", count = hooks_disabled).into_owned(),
                    PillTone::Neutral,
                ))
                .when(hooks_unsupported > 0, |el| {
                    el.child(pill(
                        t!(
                            "connect.deck_batch_chip_unsupported",
                            count = hooks_unsupported
                        )
                        .into_owned(),
                        PillTone::Neutral,
                    ))
                }),
        )
        .child(
            h_flex()
                .w_full()
                .gap(px(SPACE_2))
                .child(
                    action_btn(
                        "cn-bhooks-on",
                        t!("connect.deck_batch_hooks_enable").into_owned(),
                        if all_hooks_on {
                            BtnKind::Ok
                        } else {
                            BtnKind::Secondary
                        },
                        None,
                        true,
                        app.connect_batch_running || hook_applicable == 0 || hooks_disabled == 0,
                        cx.listener(|this, _, _, cx| this.set_batch_hooks(true, cx)),
                    )
                    .flex_1(),
                )
                .child(
                    action_btn(
                        "cn-bhooks-off",
                        t!("connect.deck_batch_hooks_disable").into_owned(),
                        if all_hooks_off {
                            BtnKind::Danger
                        } else {
                            BtnKind::Secondary
                        },
                        None,
                        true,
                        app.connect_batch_running || hook_applicable == 0 || hooks_enabled == 0,
                        cx.listener(|this, _, _, cx| this.set_batch_hooks(false, cx)),
                    )
                    .flex_1(),
                ),
        )
        .into_any_element();

    let modules = h_flex()
        .w_full()
        .flex_wrap()
        .items_stretch()
        .gap(px(SPACE_3))
        .child(deck_module(
            IconName::Plug,
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .child(t!("connect.deck_batch_mcp_title").into_owned())
                .into_any_element(),
            Some(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(p.indigo_meta))
                    .child(
                        t!(
                            "connect.deck_batch_support",
                            supported = mcp_applicable,
                            total = count
                        )
                        .into_owned(),
                    )
                    .into_any_element(),
            ),
            t!("connect.deck_batch_mcp_desc").into_owned(),
            batch_mcp_body,
            true,
        ))
        .child(deck_module(
            IconName::SquareTerminal,
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .child(t!("connect.deck_batch_skill_title").into_owned())
                .into_any_element(),
            Some(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(p.indigo_meta))
                    .child(
                        t!(
                            "connect.deck_batch_skill_applicable",
                            count = skill_applicable
                        )
                        .into_owned(),
                    )
                    .into_any_element(),
            ),
            t!("connect.deck_batch_skill_desc").into_owned(),
            batch_skill_body,
            true,
        ))
        .child(deck_module(
            IconName::Activity,
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .child(t!("connect.deck_batch_hooks_title").into_owned())
                .into_any_element(),
            Some(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(p.indigo_meta))
                    .child(
                        t!(
                            "connect.deck_batch_support",
                            supported = hook_applicable,
                            total = count
                        )
                        .into_owned(),
                    )
                    .into_any_element(),
            ),
            t!("connect.deck_batch_hooks_desc").into_owned(),
            batch_hooks_body,
            true,
        ));

    v_flex()
        .w_full()
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(p.indigo_border))
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .px(px(SPACE_CARD))
                .py(px(SPACE_WELL))
                .rounded_t(px(11.))
                .bg(rgb(p.indigo_wash))
                .border_b_1()
                .border_color(rgb(p.indigo_border))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(header_left)
                .child(header_right),
        )
        .child(
            v_flex()
                .w_full()
                .p(px(SPACE_CARD))
                .gap(px(SPACE_WELL))
                .child(modules)
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            Icon::new(IconName::ShieldCheck)
                                .xsmall()
                                .text_color(rgb(p.ok_dot)),
                        )
                        .child(t!("connect.batch_backup_note").into_owned()),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Entry: pinned 56px header + scrollable Mica Quiet workspace
// ---------------------------------------------------------------------------

pub fn render_connect_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let page_pad = if compact {
        SPACE_PAGE_COMPACT
    } else {
        SPACE_PAGE
    };
    let agents = &app.snapshot.connect_agents;
    let (connected, detected) = count_wired_agents(agents);
    let all_connected = detected > 0 && connected == detected;

    let broken_agents: Vec<String> = agents
        .iter()
        .filter(|a| agent_has_broken_wiring(a))
        .map(|a| a.agent.clone())
        .collect();
    let broken_count = broken_agents.len();

    let skill_pending: Vec<String> = agents
        .iter()
        .filter(|a| a.detected && a.skill_supported && !a.skill_installed)
        .map(|a| a.agent.clone())
        .collect();
    let skill_update_count = skill_pending.len();

    let batch_plan_all = build_batch_connect_plan_filtered(agents, &BTreeSet::new(), None);
    let batch_pending = batch_plan_all.items.len();

    let broken_pill: Option<AnyElement> = if broken_count > 0 {
        let targets = broken_agents.clone();
        Some(
            div()
                .id("cn-hdr-broken-pill")
                .cursor_pointer()
                .child(pill(
                    t!("connect.hdr_broken_badge", count = broken_count).into_owned(),
                    PillTone::Ochre,
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.connect_batch_mode = true;
                    this.connect_batch_selected = targets.iter().cloned().collect();
                    this.connect_batch_diff = None;
                    this.connect_batch_diff_loading = false;
                    sync_batch_selection_single(this, cx);
                    cx.notify();
                }))
                .into_any_element(),
        )
    } else {
        None
    };

    let skill_pill: Option<AnyElement> = if skill_update_count > 0 {
        let pending = skill_pending.clone();
        Some(
            div()
                .id("cn-hdr-skill-pill")
                .cursor_pointer()
                .child(pill(
                    t!("connect.bus_skill_pill", count = skill_update_count).into_owned(),
                    PillTone::Ochre,
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.connect_batch_mode = true;
                    this.connect_batch_selected = pending.iter().cloned().collect();
                    this.connect_batch_diff = None;
                    this.connect_batch_diff_loading = false;
                    sync_batch_selection_single(this, cx);
                    cx.notify();
                }))
                .into_any_element(),
        )
    } else {
        None
    };

    let header = h_flex()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px(px(page_pad))
        .rounded_t(px(11.))
        .bg(rgb(p.bg_soft))
        .border_b_1()
        .border_color(rgb(p.border))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(FONT_PAGE_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.ink_focal))
                        .child(t!("connect.title").into_owned()),
                )
                .child(pill(
                    t!(
                        "connect.wired_badge",
                        connected = connected,
                        detected = detected
                    )
                    .into_owned(),
                    if all_connected {
                        PillTone::Ok
                    } else {
                        PillTone::Accent
                    },
                ))
                .when_some(broken_pill, |el, p| el.child(p))
                .when_some(skill_pill, |el, p| el.child(p)),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(SPACE_2))
                .child(spinner_action_btn(
                    "cn-hdr-ping-all",
                    t!("connect.bus_all_ping").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::Zap),
                    true,
                    app.connect_batch_pinging,
                    detected == 0,
                    cx.listener(|this, _, _, cx| this.test_batch_connections(false, cx)),
                ))
                .child(action_btn(
                    "cn-hdr-redetect",
                    t!("connect.redetect").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::RefreshCw),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.reload_snapshot(cx);
                        if this
                            .snapshot
                            .connect_agents
                            .iter()
                            .any(|a| a.agent == this.connect_agent_id && a.detected)
                        {
                            this.refresh_connect_preview(cx);
                        }
                        this.show_toast(t!("connect.refreshed_toast").into_owned(), cx);
                    }),
                ))
                .when(batch_pending > 0, |el| {
                    el.child(spinner_action_btn(
                        "cn-hdr-connect-all",
                        t!("connect.batch_btn", count = batch_pending).into_owned(),
                        BtnKind::Primary,
                        Some(IconName::Plug),
                        true,
                        app.connect_batch_running,
                        app.connect_batch_running,
                        cx.listener(|this, _, _, cx| {
                            this.connect_batch_selected.clear();
                            this.connect_batch_scope = None;
                            this.open_batch_connect_modal(cx);
                        }),
                    ))
                }),
        );

    let in_batch = app.connect_batch_mode || app.connect_batch_selected.len() >= 2;
    let selected_agents: Vec<&AgentConnectStatus> = agents
        .iter()
        .filter(|a| app.connect_batch_selected.contains(&a.agent))
        .collect();
    let single_agent: Option<&AgentConnectStatus> = agents
        .iter()
        .find(|a| a.agent == app.connect_agent_id);
    let effective_single: Option<&AgentConnectStatus> = if !in_batch {
        single_agent
    } else if selected_agents.len() == 1 {
        selected_agents.first().copied()
    } else {
        single_agent
    };

    let ordered = sort_connect_agents_for_bus(agents);
    let filtered: Vec<&AgentConnectStatus> = ordered
        .into_iter()
        .filter(|a| matches_filter(a, app.connect_filter))
        .collect();

    let online_detected: Vec<String> = agents
        .iter()
        .filter(|a| a.detected)
        .map(|a| a.agent.clone())
        .collect();

    let bus_card = render_bus_card(
        app,
        agents,
        in_batch,
        effective_single,
        &filtered,
        compact,
        cx,
    );

    let deck: AnyElement = if in_batch {
        if selected_agents.is_empty() {
            render_batch_empty(app, &online_detected, online_detected.len(), cx)
        } else if selected_agents.len() >= 2 {
            render_batch_deck(app, &selected_agents, cx)
        } else if let Some(ag) = selected_agents.first().copied() {
            render_single_deck(app, ag, cx)
        } else {
            render_batch_empty(app, &online_detected, online_detected.len(), cx)
        }
    } else if let Some(ag) = effective_single {
        render_single_deck(app, ag, cx)
    } else {
        render_batch_empty(app, &online_detected, online_detected.len(), cx)
    };

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .child(header)
        .child(
            v_flex()
                .id("connect-page-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .bg(rgb(p.bg_canvas))
                .child(
                    v_flex()
                        .w_full()
                        .p(px(page_pad))
                        .gap(px(SPACE_SECTION))
                        .child(bus_card)
                        .child(deck),
                ),
        )
        .into_any_element()
}
