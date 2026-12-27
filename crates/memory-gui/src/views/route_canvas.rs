//! Live Bidirectional Memory Constellation Canvas (`实时记忆流转`) for `实时总览`.
//!
//! Combines calm Nordic Mica Quiet craft with spatial depth and real mouse inspection:
//! - Top curved arch of 5 Coding Agents (`Claude`, `Codex`, `AGY`, `OpenCode`, `DSH`),
//!   centered in equal-width columns so curved conduits meet every pill at exact 0.0px drift.
//! - Center Hub painted wholly inside the canvas at `(cx, hub_y)`: atmospheric halo,
//!   45° translucent rounded glass diamond, symmetrical outer ring with rotating glint,
//!   dual-wave ripple ring, and dead-center vector `paint_brand_mark_at(window, cx, hub_y, 34.0)`.
//! - Middle `L1 · 记忆索引` constellation of 12 data-driven shaded orbs across `20%..80%`
//!   mapped to real active L1 records (or native/category descriptors), anchored directly onto
//!   the tops of 12 specific L2 waveform bars via luminous root sockets.
//! - Bottom `L2 · 会话归档` 52-bar multi-source spectrum waveform using strictly integer-multiple
//!   temporal frequencies for seamless zero-flicker periodic looping.
//! - Hover previews any node's optical circuit (`Agent`, `Hub`, `L1 Orb`, `L2 Band`) and updates
//!   the reserved 36px Inspector Dock below the stage; clicking pins/unpins the focus without
//!   yanking the user away from `实时总览`.
//!
//! Zero hardcoded hex colors — every fill, glow, and stroke derives from `pal()`.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{truncate_chars, CacheEventRecord, HourlyCacheBucket, MemoryRecord};

use crate::app::MemoryRecallApp;
use crate::state::{
    cache_channel_label, cache_tier_label, short_hhmm, ActiveView, CacheDrillLevel,
    RouteCanvasTarget,
};
use crate::theme::{
    action_btn, agent_chip_colors, agent_dot_color, agent_short_name, card_surface, ease_out_expo,
    is_dark_mode, memory_kind_label, paint_brand_mark_at, pal, pill, status_dot, status_ring,
    BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4, SPACE_INLINE, SPACE_WELL,
};

const CANVAS_H: f32 = 336.0;
const CANVAS_H_COMPACT: f32 = 296.0;
const DEMO_PHASE: f32 = 0.56;
const L2_BAR_COUNT: usize = 52;
const L2_BAR_ANCHORS: [usize; 12] = [8, 11, 14, 17, 21, 24, 27, 30, 34, 37, 40, 43];
const LIVE_SIGNAL_WINDOW_SECS: i64 = 5 * 60;

fn is_event_live(event_epoch: i64, now_epoch: i64) -> bool {
    now_epoch.saturating_sub(event_epoch) <= LIVE_SIGNAL_WINDOW_SECS
}

const TOP_AGENTS: [&str; 5] = ["claude", "codex", "antigravity", "opencode", "dsh"];
const ALL_ROUTE_AGENTS: [&str; 15] = [
    "claude",
    "codex",
    "antigravity",
    "opencode",
    "dsh",
    "cursor",
    "gemini_cli",
    "workbuddy",
    "zcode",
    "trae_cn",
    "hermes",
    "pi",
    "omp",
    "qwen_work",
    "grok_bot",
];

#[derive(Clone)]
struct AgentNode {
    id: &'static str,
    label: String,
    accent: u32,
    detected: bool,
    wired: bool,
    session_id: String,
    sessions_count: i64,
    calls_7d: i64,
    writes_7d: i64,
    latest_session_title: String,
    is_active: bool,
}

#[derive(Clone)]
struct L1Orb {
    /// Normalized X inside stage width (strictly within `0.20..=0.80`).
    nx: f32,
    /// Offset relative to `layout.l1_y` in pixels (`-26.0..=26.0`).
    dy: f32,
    radius: f32,
    color: u32,
    /// Cluster index (`0`, `1`, `2`) used for subtle neighbor web links.
    cluster: usize,
    /// Exact L2 waveform bar index (`7..=44`) anchored beneath this orb.
    l2_bar_idx: usize,
    /// Deterministic float phase offset.
    phase_off: f32,
    /// Real memory metadata for the Focus Inspector Dock.
    title: String,
    kind_label: String,
    project: String,
    source_agent: String,
    agent_idx: Option<usize>,
}

#[derive(Clone, Copy)]
struct L2SourceSlice {
    color: u32,
    agent_idx: Option<usize>,
}

#[derive(Clone, Copy)]
struct L2BarGeom {
    cx: f32,
    top_y: f32,
    bar_w: f32,
    bar_h: f32,
    color: u32,
    highlighted: bool,
}

#[derive(Clone)]
struct ActiveSignal {
    agent_idx: Option<usize>,
    /// 0 = L0, 1 = L1, 2 = L2
    tier_idx: usize,
    orb_idx: usize,
    is_write: bool,
    hit: bool,
    color: u32,
    pill_text: String,
}

#[derive(Clone)]
struct FlowModel {
    agents: Vec<AgentNode>,
    l0_count: usize,
    l0_tokens: i64,
    l1_decisions: usize,
    l1_pitfalls: usize,
    l1_total: usize,
    l1_orbs: Vec<L1Orb>,
    l2_sessions: i64,
    l2_events: i64,
    l2_slices: Vec<L2SourceSlice>,
    signal: Option<ActiveSignal>,
    inspect: Option<RouteCanvasTarget>,
    pinned: Option<RouteCanvasTarget>,
}

fn format_event_summary(ev: &CacheEventRecord) -> String {
    let ctx_part = if !ev.session_title.is_empty() {
        format!(" · {}", truncate_chars(&ev.session_title, 18))
    } else if !ev.project.is_empty() {
        format!(" · {}", truncate_chars(&ev.project, 16))
    } else {
        String::new()
    };
    let is_write = ev.operation == "write" || ev.operation == "sync";
    let arrow = if is_write { "→" } else { "←" };
    let tier_part = if is_write {
        t!("route.write_tier", tier = cache_tier_label(&ev.tier)).into_owned()
    } else if ev.hit {
        t!("route.hit_tier", tier = cache_tier_label(&ev.tier)).into_owned()
    } else {
        t!("route.miss_tier", tier = cache_tier_label(&ev.tier)).into_owned()
    };
    format!("{}{ctx_part} {arrow} {tier_part}", agent_short_name(&ev.agent))
}

pub fn render_route_canvas(
    app: &MemoryRecallApp,
    compact: bool,
    active_l0_all: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let recent = &app.snapshot.cache_telemetry.recent_events;
    let hourly = &app.snapshot.cache_telemetry.hourly_24h;
    let scrub_bucket: Option<(usize, &HourlyCacheBucket)> = app
        .route_scrub_hour
        .and_then(|idx| hourly.get(idx).map(|b| (idx, b)));
    let filtered_events: Vec<&CacheEventRecord> = match scrub_bucket {
        Some((_, b)) => recent
            .iter()
            .filter(|e| e.created_epoch >= b.start_epoch && e.created_epoch < b.end_epoch)
            .collect(),
        None => recent.iter().collect(),
    };
    let now_epoch = memory_core::now_iso_and_epoch().1;
    let explicit_ev: Option<&CacheEventRecord> = app
        .route_focus_event_id
        .and_then(|fid| filtered_events.iter().copied().find(|e| e.id == fid));
    let latest_ev: Option<&CacheEventRecord> = filtered_events.first().copied();
    let is_replay = scrub_bucket.is_some() || explicit_ev.is_some();
    let active_ev: Option<&CacheEventRecord> = if scrub_bucket.is_some() {
        explicit_ev
            .or_else(|| {
                scrub_bucket
                    .and_then(|(_, b)| b.latest_event_id)
                    .and_then(|lid| filtered_events.iter().copied().find(|e| e.id == lid))
            })
            .or(latest_ev)
    } else if explicit_ev.is_some() {
        explicit_ev
    } else {
        latest_ev.filter(|e| is_event_live(e.created_epoch, now_epoch))
    };

    let model = build_flow_model(app, active_l0_all, active_l1_all, active_ev);
    let animate_live = app.route_replay_enabled && !app.is_demo_mode;
    let canvas_h = if compact { CANVAS_H_COMPACT } else { CANVAS_H };
    let layout = StageLayout::new(compact);

    let active_summary = match active_ev {
        Some(ev) => format_event_summary(ev),
        None => match latest_ev {
            Some(last) => t!(
                "route.last_event_summary",
                time = short_hhmm(&last.created_at),
                detail = format_event_summary(last)
            )
            .into_owned(),
            None => t!(
                "route.idle_summary",
                l0 = model.l0_count,
                l1 = model.l1_total,
                l2 = format_int_commas(model.l2_sessions)
            )
            .into_owned(),
        },
    };

    let status_badge = if let Some((_, b)) = scrub_bucket {
        pill(
            t!("route.badge_replay", hour = b.hour_label.as_str()).into_owned(),
            PillTone::Accent,
        )
    } else if let Some(ev) = explicit_ev {
        pill(
            t!("route.badge_replay", hour = short_hhmm(&ev.created_at)).into_owned(),
            PillTone::Accent,
        )
    } else if active_ev.is_some() {
        pill(t!("route.badge_live").into_owned(), PillTone::Ok)
    } else {
        pill(t!("route.badge_standby").into_owned(), PillTone::Neutral)
    };

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .flex_shrink_0()
                        .child(t!("route.title").into_owned()),
                )
                .child(status_badge)
                .when(!compact, |el| {
                    el.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(active_summary.clone()),
                    )
                }),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(SPACE_2))
                .when(is_replay, |el| {
                    el.child(action_btn(
                        "rc-back-live-top",
                        t!("route.back_live").into_owned(),
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_route_scrub_hour(None, cx);
                        }),
                    ))
                })
                .child(action_btn(
                    "rc-jump-cache",
                    t!("route.open_cache").into_owned(),
                    BtnKind::Ghost,
                    Some(IconName::Layers),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Project);
                        this.set_cache_drill(CacheDrillLevel::Overview, cx);
                    }),
                ))
                .when_some(
                    active_ev
                        .or(latest_ev)
                        .filter(|e| !e.session_id.is_empty())
                        .cloned(),
                    |el, ev| {
                        el.child(action_btn(
                            "rc-open-session",
                            t!("route.view_session").into_owned(),
                            BtnKind::Ghost,
                            Some(IconName::ArrowUpRight),
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.jump_to_session_event(ev.session_id.clone(), None, cx);
                            }),
                        ))
                    },
                )
                .child(action_btn(
                    "rc-toggle-anim",
                    if app.route_replay_enabled {
                        t!("route.pause_anim").into_owned()
                    } else {
                        t!("route.play_anim").into_owned()
                    },
                    BtnKind::Ghost,
                    Some(if app.route_replay_enabled {
                        IconName::CircleDot
                    } else {
                        IconName::Circle
                    }),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.route_replay_enabled = !this.route_replay_enabled;
                        cx.notify();
                    }),
                )),
        );

    // Constant animation ID guarantees hover, pin, scrub, and event changes NEVER reset `phase`.
    let stage_scene = if animate_live {
        let anim_model = model.clone();
        div()
            .absolute()
            .inset_0()
            .with_animation(
                SharedString::from("gateway-constellation-live"),
                Animation::new(Duration::from_millis(4200))
                    .repeat()
                    .with_easing(linear),
                move |el, phase| {
                    let m = anim_model.clone();
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_constellation_scene(bounds, &m, layout, phase, true, window);
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                },
            )
            .into_any_element()
    } else {
        let static_model = model.clone();
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, _cx| {
                paint_constellation_scene(bounds, &static_model, layout, DEMO_PHASE, false, window);
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    };

    let bg_clear_layer = div()
        .id("rc-stage-bg")
        .absolute()
        .inset_0()
        .on_click(cx.listener(|this, _, _, cx| {
            this.clear_route_pinned_target(cx);
        }));

    let l2_band_hit = div()
        .id("rc-l2-band")
        .absolute()
        .bottom(px(0.0))
        .left(px(140.0))
        .right(px(176.0))
        .h(px(52.0))
        .cursor_pointer()
        .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
            if *is_over {
                this.set_route_hover_target(Some(RouteCanvasTarget::L2Band), cx);
            } else if this.route_hover_target == Some(RouteCanvasTarget::L2Band) {
                this.set_route_hover_target(None, cx);
            }
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_route_pinned_target(RouteCanvasTarget::L2Band, cx);
        }));

    let orbs_hit_layer = render_l1_orbs_hit_overlay(&model, layout, cx);
    let hub_hit = div()
        .id("rc-hub-l0")
        .absolute()
        .top(px(layout.hub_y - 32.0))
        .left(relative(0.5))
        .ml(px(-32.0))
        .size(px(64.0))
        .rounded_full()
        .cursor_pointer()
        .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
            if *is_over {
                this.set_route_hover_target(Some(RouteCanvasTarget::Hub), cx);
            } else if this.route_hover_target == Some(RouteCanvasTarget::Hub) {
                this.set_route_hover_target(None, cx);
            }
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_route_pinned_target(RouteCanvasTarget::Hub, cx);
        }));

    let agents_overlay = render_arch_agents_overlay(&model, layout, compact, cx);
    let edge_pills = render_edge_tier_pills(&model, layout, compact, cx);

    let stage = div()
        .relative()
        .w_full()
        .h(px(canvas_h))
        .rounded(px(12.))
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .overflow_hidden()
        .child(stage_scene)
        .child(bg_clear_layer)
        .child(l2_band_hit)
        .child(orbs_hit_layer)
        .child(hub_hit)
        .child(agents_overlay)
        .child(edge_pills);

    let inspector_dock = render_stage_inspector_dock(&model, active_summary, compact, cx);
    let scrubber = render_24h_scrubber(hourly, scrub_bucket, cx);
    let ticker = render_recent_ticker(&filtered_events, active_ev, scrub_bucket, cx);

    card_surface()
        .w_full()
        .gap(px(SPACE_WELL))
        .child(header)
        .child(stage)
        .child(inspector_dock)
        .child(scrubber)
        .child(ticker)
}

// ---------------------------------------------------------------------------
// Interactive Overlays (Orbs Hit Layer + Arch Agents + Edge Tier Pills)
// ---------------------------------------------------------------------------

fn render_l1_orbs_hit_overlay(
    model: &FlowModel,
    layout: StageLayout,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut layer = div().absolute().inset_0();
    for (i, orb) in model.l1_orbs.iter().enumerate() {
        let target = RouteCanvasTarget::Orb(i);
        layer = layer.child(
            div()
                .id(SharedString::from(format!("rc-orb-{i}")))
                .absolute()
                .left(relative(orb.nx))
                .ml(px(-16.0))
                .top(px(layout.l1_y + orb.dy - 16.0))
                .size(px(32.0))
                .rounded_full()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.set_route_hover_target(Some(target), cx);
                    } else if this.route_hover_target == Some(target) {
                        this.set_route_hover_target(None, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_route_pinned_target(target, cx);
                })),
        );
    }
    layer
}

fn render_arch_agents_overlay(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let dark = is_dark_mode();
    let mut row = h_flex()
        .absolute()
        .top(px(layout.top_pad))
        .left(px(layout.pad_x))
        .right(px(layout.pad_x))
        .items_start();

    for (idx, ag) in model.agents.iter().enumerate() {
        let drop_y = layout.arch_drop_y(idx);
        let target = RouteCanvasTarget::Agent(idx);
        let is_inspect = model.inspect == Some(target);
        let is_pinned = model.pinned == Some(target);
        let is_focus = is_pinned || is_inspect || ag.is_active;
        let (chip_bg, chip_fg, _chip_brd) = agent_chip_colors(ag.id);

        let bg_col = if is_focus {
            Hsla::from(rgb(chip_bg))
        } else if ag.wired {
            Hsla::from(rgb(p.bg_card))
        } else {
            Hsla {
                a: if dark { 0.78 } else { 0.88 },
                ..Hsla::from(rgb(p.bg_soft))
            }
        };
        let border_col = if is_focus {
            Hsla::from(rgb(ag.accent))
        } else if ag.wired {
            Hsla::from(rgb(p.border))
        } else {
            Hsla::from(rgb(p.border_soft))
        };
        let indicator: AnyElement = if is_focus {
            div()
                .size(px(13.))
                .rounded_full()
                .bg(Hsla {
                    a: if dark { 0.24 } else { 0.16 },
                    ..Hsla::from(rgb(ag.accent))
                })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(status_dot(ag.accent).size(px(6.5)))
                .into_any_element()
        } else if ag.wired {
            status_dot(ag.accent).into_any_element()
        } else {
            status_ring(ag.accent).into_any_element()
        };
        let label_col = if is_focus {
            rgb(chip_fg)
        } else if ag.wired {
            rgb(p.ink)
        } else if ag.detected {
            rgb(p.ink_2)
        } else {
            rgb(p.ink_muted)
        };
        let count_col = if is_focus {
            Hsla {
                a: 0.78,
                ..Hsla::from(rgb(chip_fg))
            }
        } else {
            Hsla::from(rgb(p.ink_muted))
        };

        let pill_el = div()
            .id(SharedString::from(format!("rc-agent-{idx}")))
            .h(px(layout.agent_h))
            .px(px(if compact { SPACE_2 } else { SPACE_3 }))
            .rounded_full()
            .bg(bg_col)
            .border(px(if is_focus {
                if is_pinned { 2.0 } else { 1.5 }
            } else {
                1.0
            }))
            .border_color(border_col)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(SPACE_INLINE))
            .flex_shrink_0()
            .cursor_pointer()
            .when(!is_focus, |el| el.hover(|s| s.bg(rgb(pal().bg_hover))))
            .active(|s| s.bg(rgb(pal().bg_selected)))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over {
                    this.set_route_hover_target(Some(target), cx);
                } else if this.route_hover_target == Some(target) {
                    this.set_route_hover_target(None, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_route_pinned_target(target, cx);
            }))
            .child(indicator)
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .font_weight(if is_focus {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(label_col)
                    .whitespace_nowrap()
                    .child(ag.label.clone()),
            )
            .when(!compact && ag.calls_7d > 0, |el| {
                el.child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(count_col)
                        .whitespace_nowrap()
                        .child(format!("{}", ag.calls_7d)),
                )
            });

        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .pt(px(drop_y))
                .flex()
                .justify_center()
                .child(pill_el),
        );
    }

    row
}

fn render_edge_tier_pills(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let dark = is_dark_mode();
    let pill_bg = Hsla {
        a: if dark { 0.84 } else { 0.90 },
        ..Hsla::from(rgb(p.bg_card))
    };

    let active_tier = model.signal.as_ref().map(|s| s.tier_idx);
    let hover_l0 = matches!(model.inspect, Some(RouteCanvasTarget::Hub));
    let hover_l1 = matches!(model.inspect, Some(RouteCanvasTarget::Orb(_)));
    let hover_l2 = matches!(model.inspect, Some(RouteCanvasTarget::L2Band));

    let (l0_right_dot, l0_right_text, l0_right_brd, l0_right_fg) = match model.signal.as_ref() {
        Some(sig) if sig.is_write || sig.hit => (
            sig.color,
            sig.pill_text.clone(),
            Hsla::from(rgb(p.border_selected)),
            p.ink_focal,
        ),
        Some(sig) => (
            p.dot_idle,
            sig.pill_text.clone(),
            Hsla::from(rgb(p.border)),
            p.ink_2,
        ),
        None => (
            p.indigo,
            t!(
                "route.l0_readout",
                count = model.l0_count,
                tok = format_short_tok(model.l0_tokens)
            )
            .into_owned(),
            Hsla::from(rgb(p.border_soft)),
            p.ink_2,
        ),
    };

    let l1_right_text = if compact {
        t!(
            "route.l1_readout_compact",
            count = format_int_commas(model.l1_total as i64)
        )
        .into_owned()
    } else {
        t!(
            "route.l1_readout",
            count = format_int_commas(model.l1_total as i64),
            decisions = model.l1_decisions,
            pitfalls = model.l1_pitfalls
        )
        .into_owned()
    };
    let l2_right_text = t!(
        "route.l2_readout",
        sessions = format_int_commas(model.l2_sessions),
        events = format_compact_count(model.l2_events)
    )
    .into_owned();

    let l1_hover_orb = model
        .signal
        .as_ref()
        .map(|s| s.orb_idx)
        .unwrap_or(2)
        .min(model.l1_orbs.len().saturating_sub(1));

    let make_left_pill = |id: &'static str,
                          label: String,
                          accent: u32,
                          wash: u32,
                          is_active: bool,
                          tier: CacheDrillLevel,
                          preview_target: RouteCanvasTarget,
                          cx: &mut Context<MemoryRecallApp>| {
        let brd = if is_active {
            Hsla::from(rgb(accent))
        } else {
            Hsla {
                a: if dark { 0.56 } else { 0.50 },
                ..Hsla::from(rgb(accent))
            }
        };
        let bg = if is_active {
            Hsla {
                a: if dark { 0.90 } else { 0.94 },
                ..Hsla::from(rgb(wash))
            }
        } else {
            pill_bg
        };
        div()
            .id(id)
            .h(px(24.))
            .px(px(SPACE_2))
            .rounded_full()
            .bg(bg)
            .border_1()
            .border_color(brd)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(SPACE_INLINE))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(pal().bg_hover)))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over {
                    this.set_route_hover_target(Some(preview_target), cx);
                } else if this.route_hover_target == Some(preview_target) {
                    this.set_route_hover_target(None, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_view(ActiveView::Project);
                this.set_cache_drill(tier, cx);
            }))
            .child(status_dot(accent))
            .child(
                div()
                    .text_size(px(FONT_MONO_META))
                    .font_family(MONO_FONT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.ink_focal))
                    .whitespace_nowrap()
                    .child(label),
            )
    };

    let make_right_pill = |dot: u32, text: String, brd: Hsla, fg: u32| {
        h_flex()
            .h(px(24.))
            .px(px(SPACE_2))
            .rounded_full()
            .bg(pill_bg)
            .border_1()
            .border_color(brd)
            .items_center()
            .gap(px(SPACE_INLINE))
            .child(status_dot(dot))
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .whitespace_nowrap()
                    .child(text),
            )
    };

    let l0_label = if compact {
        t!("route.l0_pill_compact").into_owned()
    } else {
        t!("route.l0_pill").into_owned()
    };

    div()
        .absolute()
        .inset_0()
        // Left edge tier pills
        .child(
            div()
                .absolute()
                .left(px(SPACE_4))
                .top(px(layout.hub_y - 12.0))
                .child(make_left_pill(
                    "rc-pill-l0",
                    l0_label,
                    p.indigo,
                    p.indigo_wash,
                    active_tier == Some(0) || hover_l0,
                    CacheDrillLevel::L0,
                    RouteCanvasTarget::Hub,
                    cx,
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(SPACE_4))
                .top(px(layout.l1_y - 12.0))
                .child(make_left_pill(
                    "rc-pill-l1",
                    t!("route.l1_pill").into_owned(),
                    p.teal,
                    p.teal_soft,
                    active_tier == Some(1) || hover_l1,
                    CacheDrillLevel::L1,
                    RouteCanvasTarget::Orb(l1_hover_orb),
                    cx,
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(SPACE_4))
                .bottom(px(12.))
                .child(make_left_pill(
                    "rc-pill-l2",
                    t!("route.l2_pill").into_owned(),
                    p.ochre,
                    p.ochre_soft,
                    active_tier == Some(2) || hover_l2,
                    CacheDrillLevel::L2,
                    RouteCanvasTarget::L2Band,
                    cx,
                )),
        )
        // Right edge live readouts
        .child(
            div()
                .absolute()
                .right(px(SPACE_4))
                .top(px(layout.hub_y - 12.0))
                .child(make_right_pill(
                    l0_right_dot,
                    l0_right_text,
                    l0_right_brd,
                    l0_right_fg,
                )),
        )
        .child(
            div()
                .absolute()
                .right(px(SPACE_4))
                .top(px(layout.l1_y - 12.0))
                .child(make_right_pill(
                    p.teal,
                    l1_right_text,
                    Hsla::from(rgb(if active_tier == Some(1) || hover_l1 {
                        p.teal_border
                    } else {
                        p.border_soft
                    })),
                    p.ink_2,
                )),
        )
        .child(
            div()
                .absolute()
                .right(px(SPACE_4))
                .bottom(px(12.))
                .child(make_right_pill(
                    p.ochre,
                    l2_right_text,
                    Hsla::from(rgb(if active_tier == Some(2) || hover_l2 {
                        p.ochre_border
                    } else {
                        p.border_soft
                    })),
                    p.ink_2,
                )),
        )
}

// ---------------------------------------------------------------------------
// Reserved 36px Interactive Focus Inspector Dock (Zero Layout Shift)
// ---------------------------------------------------------------------------

fn render_stage_inspector_dock(
    model: &FlowModel,
    active_summary: String,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let is_pinned = model.pinned.is_some();

    let mut left = h_flex().min_w_0().flex_1().items_center().gap(px(SPACE_2));
    let mut right = h_flex().flex_shrink_0().items_center().gap(px(SPACE_2));

    match model.inspect {
        Some(RouteCanvasTarget::Agent(idx)) => {
            if let Some(ag) = model.agents.get(idx) {
                let status_text = if ag.wired {
                    t!("route.agent_wired").into_owned()
                } else if ag.detected {
                    t!("route.agent_detected").into_owned()
                } else {
                    t!("route.agent_missing").into_owned()
                };
                let status_tone = if ag.wired {
                    PillTone::Ok
                } else if ag.detected {
                    PillTone::Ochre
                } else {
                    PillTone::Neutral
                };
                let mut parts = vec![t!(
                    "route.agent_sessions",
                    count = format_int_commas(ag.sessions_count)
                )
                .into_owned()];
                if ag.calls_7d > 0 {
                    parts.push(t!("route.agent_reads_7d", count = ag.calls_7d).into_owned());
                }
                if ag.writes_7d > 0 {
                    parts.push(t!("route.agent_writes_7d", count = ag.writes_7d).into_owned());
                }
                if !compact && !ag.latest_session_title.is_empty() {
                    parts.push(
                        t!(
                            "route.agent_latest",
                            title = truncate_chars(&ag.latest_session_title, 20)
                        )
                        .into_owned(),
                    );
                }

                left = left
                    .child(status_dot(ag.accent))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink_focal))
                            .flex_shrink_0()
                            .child(ag.label.clone()),
                    )
                    .child(pill(status_text, status_tone))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(p.ink_muted))
                            .child(parts.join(" · ")),
                    );

                let ag_id = ag.id.to_string();
                let ag_sid = if ag.session_id.is_empty() {
                    None
                } else {
                    Some(ag.session_id.clone())
                };
                if ag.detected || ag.sessions_count > 0 {
                    right = right.child(action_btn(
                        "rc-dock-agent-sess",
                        t!("route.agent_view_sessions", agent = ag.label).into_owned(),
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.open_agent_conversations(ag_id.clone(), ag_sid.clone(), cx);
                        }),
                    ));
                }
                if !ag.wired {
                    right = right.child(action_btn(
                        "rc-dock-agent-connect",
                        t!("route.agent_configure").into_owned(),
                        if ag.detected || ag.sessions_count > 0 {
                            BtnKind::Ghost
                        } else {
                            BtnKind::Secondary
                        },
                        Some(IconName::Plug),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_view(ActiveView::Connect);
                            this.refresh_connect_preview(cx);
                            cx.notify();
                        }),
                    ));
                }
            }
        }
        Some(RouteCanvasTarget::Hub) => {
            left = left
                .child(status_dot(p.indigo))
                .child(pill(t!("route.l0_pill").into_owned(), PillTone::Accent))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            t!(
                                "route.dock_l0_meta",
                                count = model.l0_count,
                                tok = format_short_tok(model.l0_tokens)
                            )
                            .into_owned(),
                        ),
                );
            right = right.child(action_btn(
                "rc-dock-l0",
                t!("route.dock_l0_btn").into_owned(),
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L0, cx);
                }),
            ));
        }
        Some(RouteCanvasTarget::Orb(oi)) => {
            if let Some(orb) = model.l1_orbs.get(oi) {
                let mut meta_parts = Vec::new();
                if !orb.project.is_empty() {
                    meta_parts.push(orb.project.clone());
                }
                if !orb.source_agent.is_empty() {
                    meta_parts.push(agent_short_name(&orb.source_agent).to_string());
                }
                left = left
                    .child(status_dot(orb.color))
                    .child(pill(orb.kind_label.clone(), PillTone::Teal))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.ink_focal))
                            .child(truncate_chars(&orb.title, if compact { 24 } else { 42 })),
                    )
                    .when(!compact && !meta_parts.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(p.ink_muted))
                                .child(meta_parts.join(" · ")),
                        )
                    });
                right = right.child(action_btn(
                    "rc-dock-l1",
                    t!("route.dock_l1_btn").into_owned(),
                    BtnKind::Secondary,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Project);
                        this.cache_l1_cat = "all".to_string();
                        this.set_cache_drill(CacheDrillLevel::L1, cx);
                    }),
                ));
            }
        }
        Some(RouteCanvasTarget::L2Band) => {
            left = left
                .child(status_dot(p.ochre))
                .child(pill(t!("route.l2_pill").into_owned(), PillTone::Ochre))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            t!(
                                "route.dock_l2_meta",
                                sessions = format_int_commas(model.l2_sessions),
                                events = format_int_commas(model.l2_events)
                            )
                            .into_owned(),
                        ),
                );
            right = right.child(action_btn(
                "rc-dock-l2",
                t!("route.dock_l2_btn").into_owned(),
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L2, cx);
                }),
            ));
        }
        None => {
            left = left
                .child(status_dot(if model.signal.is_some() {
                    p.ok_dot
                } else {
                    p.dot_idle
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_2))
                        .child(active_summary),
                );
            right = right.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(p.ink_muted))
                    .whitespace_nowrap()
                    .child(t!("route.dock_hint").into_owned()),
            );
        }
    }

    if is_pinned {
        right = right.child(action_btn(
            "rc-dock-unpin",
            t!("route.dock_unpin").into_owned(),
            BtnKind::Ghost,
            None,
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.clear_route_pinned_target(cx);
            }),
        ));
    }

    h_flex()
        .w_full()
        .min_h(px(36.))
        .px(px(SPACE_3))
        .py(px(SPACE_1))
        .rounded(px(9.))
        .bg(rgb(if is_pinned { p.indigo_wash } else { p.bg_soft }))
        .border_1()
        .border_color(rgb(if is_pinned {
            p.indigo_border
        } else {
            p.border_soft
        }))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(left)
        .child(right)
}

// ---------------------------------------------------------------------------
// Data Model Builder
// ---------------------------------------------------------------------------

fn agent_accent_color(agent_id: &str, _dark: bool) -> u32 {
    agent_dot_color(agent_id)
}

fn agent_idx_from_str(agent: &str, selected: &[&'static str]) -> Option<usize> {
    let norm = normalize_agent_id(agent);
    selected.iter().position(|&id| id == norm)
}

fn select_top_agents(
    app: &MemoryRecallApp,
    active_external_agent: Option<&'static str>,
) -> Vec<&'static str> {
    let mut ranked: Vec<(&'static str, i64, bool, bool, i64, usize)> = ALL_ROUTE_AGENTS
        .iter()
        .enumerate()
        .map(|(rank, &id)| {
            let st = app
                .snapshot
                .connect_agents
                .iter()
                .find(|a| normalize_agent_id(&a.agent) == id);
            let detected = st.map(|s| s.detected).unwrap_or(false);
            let wired = detected
                && st
                    .map(|s| s.mcp_configured || s.hook_enabled || s.skill_installed)
                    .unwrap_or(false);
            let calls_7d = app
                .snapshot
                .cache_telemetry
                .by_agent
                .iter()
                .find(|u| normalize_agent_id(&u.agent) == id)
                .map(|u| u.calls_7d)
                .unwrap_or(0);
            let sessions_count = app
                .snapshot
                .sources
                .iter()
                .find(|s| normalize_agent_id(&s.source) == id)
                .map(|s| s.session_count)
                .unwrap_or(0);
            (id, calls_7d, wired, detected, sessions_count, rank)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| b.4.cmp(&a.4))
            .then_with(|| a.5.cmp(&b.5))
    });
    let mut picked: Vec<&'static str> = ranked.into_iter().take(5).map(|x| x.0).collect();
    if picked.len() < 5 {
        for &fb in &TOP_AGENTS {
            if !picked.contains(&fb) && picked.len() < 5 {
                picked.push(fb);
            }
        }
    }
    if let Some(id) = active_external_agent {
        if !picked.contains(&id) {
            if let Some(last) = picked.last_mut() {
                *last = id;
            }
        }
    }
    picked
}

fn resolve_signal_orb_idx(
    ev: &CacheEventRecord,
    l1_orbs: &[L1Orb],
    agent_idx: Option<usize>,
) -> usize {
    if l1_orbs.is_empty() {
        return 0;
    }
    let pick_slot = |matches: &[usize]| -> usize {
        matches[ev.id.unsigned_abs() as usize % matches.len()]
    };
    if !ev.project.is_empty() {
        if agent_idx.is_some() {
            let exact: Vec<usize> = l1_orbs
                .iter()
                .enumerate()
                .filter(|(_, orb)| {
                    orb.project.eq_ignore_ascii_case(&ev.project) && orb.agent_idx == agent_idx
                })
                .map(|(i, _)| i)
                .collect();
            if !exact.is_empty() {
                return pick_slot(&exact);
            }
        }
        let by_proj: Vec<usize> = l1_orbs
            .iter()
            .enumerate()
            .filter(|(_, orb)| orb.project.eq_ignore_ascii_case(&ev.project))
            .map(|(i, _)| i)
            .collect();
        if !by_proj.is_empty() {
            return pick_slot(&by_proj);
        }
    } else if agent_idx.is_some() {
        let by_agent: Vec<usize> = l1_orbs
            .iter()
            .enumerate()
            .filter(|(_, orb)| orb.agent_idx == agent_idx)
            .map(|(i, _)| i)
            .collect();
        if !by_agent.is_empty() {
            return pick_slot(&by_agent);
        }
    }
    (ev.id.unsigned_abs() as usize + agent_idx.unwrap_or(0) * 2) % l1_orbs.len()
}

fn build_l1_orbs(
    active_l1_all: &[&MemoryRecord],
    decisions: usize,
    pitfalls: usize,
    rules_native: usize,
    dark: bool,
    selected_agents: &[&'static str],
) -> Vec<L1Orb> {
    let p = pal();
    let total = (decisions + pitfalls + rules_native).max(1);
    let dec_slots = ((decisions as f32 / total as f32) * 12.0).round() as usize;
    let pit_slots = ((pitfalls as f32 / total as f32) * 12.0).round() as usize;
    let mut fallback_colors = Vec::with_capacity(12);
    for _ in 0..dec_slots.min(12) {
        fallback_colors.push(p.indigo);
    }
    for _ in 0..pit_slots.min(12 - fallback_colors.len()) {
        fallback_colors.push(if dark { p.ochre } else { p.ochre_border });
    }
    let rest_palette = [
        p.teal,
        p.indigo,
        if dark { p.ochre } else { p.ochre_border },
    ];
    let mut ri = 0usize;
    while fallback_colors.len() < 12 {
        fallback_colors.push(rest_palette[ri % rest_palette.len()]);
        ri += 1;
    }

    // Sort active L1 memories most-recent-first so clicking orbs surfaces fresh insights.
    let mut sorted_l1: Vec<&MemoryRecord> = active_l1_all.to_vec();
    sorted_l1.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    // 12 harmonious positions grouped into 3 spatial clusters (left / center / right),
    // strictly inside nx ∈ [0.20, 0.80], dy ∈ [-26.0, 26.0], anchored to exact L2 bar indices.
    const TEMPLATE: [(f32, f32, f32, usize); 12] = [
        // Cluster 0 (left)
        (0.22, -12.0, 7.6, 0),
        (0.26, 16.0, 6.8, 0),
        (0.31, -4.0, 8.6, 0),
        (0.35, 22.0, 5.6, 0),
        // Cluster 1 (center)
        (0.44, -20.0, 6.0, 1),
        (0.49, 12.0, 7.2, 1),
        (0.54, -8.0, 5.8, 1),
        (0.58, 20.0, 6.8, 1),
        // Cluster 2 (right)
        (0.66, -15.0, 7.4, 2),
        (0.71, 6.0, 6.0, 2),
        (0.75, 21.0, 7.8, 2),
        (0.79, -6.0, 6.8, 2),
    ];

    TEMPLATE
        .iter()
        .enumerate()
        .map(|(i, &(nx, dy, radius, cluster))| {
            let (title, kind_label, project, source_agent, agent_idx, color) =
                if let Some(rec) = sorted_l1.get(i) {
                    let c = match rec.kind.as_str() {
                        "decision" => p.indigo,
                        "pitfall" => {
                            if dark { p.ochre } else { p.ochre_border }
                        }
                        "rule" => p.teal,
                        _ => fallback_colors[i],
                    };
                    let src = rec.source_agent.clone().unwrap_or_default();
                    let a_idx = agent_idx_from_str(&src, selected_agents);
                    (
                        if rec.title.trim().is_empty() {
                            rec.summary.clone()
                        } else {
                            rec.title.clone()
                        },
                        memory_kind_label(&rec.kind),
                        rec.project.clone(),
                        src,
                        a_idx,
                        c,
                    )
                } else {
                    let (fb_title, fb_kind) = match i % 3 {
                        0 => (t!("route.fb_title_decision"), t!("route.fb_kind_decision")),
                        1 => (t!("route.fb_title_pitfall"), t!("route.fb_kind_pitfall")),
                        _ => (t!("route.fb_title_rule"), t!("route.fb_kind_rule")),
                    };
                    (
                        fb_title.into_owned(),
                        fb_kind.into_owned(),
                        String::new(),
                        String::new(),
                        None,
                        fallback_colors[i],
                    )
                };

            L1Orb {
                nx,
                dy,
                radius,
                color,
                cluster,
                l2_bar_idx: L2_BAR_ANCHORS[i],
                phase_off: (i as f32) * 0.73,
                title,
                kind_label,
                project,
                source_agent,
                agent_idx,
            }
        })
        .collect()
}

fn build_flow_model(
    app: &MemoryRecallApp,
    active_l0_all: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    active_ev: Option<&CacheEventRecord>,
) -> FlowModel {
    let p = pal();
    let dark = is_dark_mode();
    let active_agent_norm = active_ev
        .map(|e| normalize_agent_id(&e.agent))
        .unwrap_or("");
    let active_external_agent = ALL_ROUTE_AGENTS
        .iter()
        .copied()
        .find(|&id| id == active_agent_norm);

    let selected_agents = select_top_agents(app, active_external_agent);
    let agents: Vec<AgentNode> = selected_agents
        .iter()
        .map(|&id| {
            let st = app
                .snapshot
                .connect_agents
                .iter()
                .find(|a| normalize_agent_id(&a.agent) == id);
            let detected = st.map(|s| s.detected).unwrap_or(false);
            let wired = detected
                && st
                    .map(|s| s.mcp_configured || s.hook_enabled || s.skill_installed)
                    .unwrap_or(false);
            let calls_7d = app
                .snapshot
                .cache_telemetry
                .by_agent
                .iter()
                .find(|u| normalize_agent_id(&u.agent) == id)
                .map(|u| u.calls_7d)
                .unwrap_or(0);
            let writes_7d = app
                .snapshot
                .cache_telemetry
                .recent_events
                .iter()
                .filter(|e| {
                    normalize_agent_id(&e.agent) == id
                        && (e.operation == "write" || e.operation == "sync")
                })
                .count() as i64;
            let sessions_count = app
                .snapshot
                .sources
                .iter()
                .find(|s| normalize_agent_id(&s.source) == id)
                .map(|s| s.session_count)
                .unwrap_or(0);
            let latest_sess = app
                .snapshot
                .sessions
                .iter()
                .find(|s| normalize_agent_id(&s.source) == id && !s.is_private);
            let session_id = latest_sess
                .map(|s| s.session_id.clone())
                .unwrap_or_default();
            let latest_session_title = latest_sess.map(|s| s.title.clone()).unwrap_or_default();
            AgentNode {
                id,
                label: short_agent_terminal_label(id),
                accent: agent_accent_color(id, dark),
                detected,
                wired,
                session_id,
                sessions_count,
                calls_7d,
                writes_7d,
                latest_session_title,
                is_active: active_ev.is_some() && active_agent_norm == id,
            }
        })
        .collect();

    let l0_tokens: i64 = active_l0_all.iter().map(|m| m.token_estimate.max(0)).sum();

    let mut l1_decisions = 0usize;
    let mut l1_pitfalls = 0usize;
    let mut l1_rules = 0usize;
    for m in active_l1_all {
        match m.kind.as_str() {
            "decision" => l1_decisions += 1,
            "pitfall" => l1_pitfalls += 1,
            _ => l1_rules += 1,
        }
    }
    let l1_rules_native = l1_rules + app.snapshot.all_native_total;
    let l1_total = l1_decisions + l1_pitfalls + l1_rules_native;
    let l1_orbs = build_l1_orbs(
        active_l1_all,
        l1_decisions,
        l1_pitfalls,
        l1_rules_native,
        dark,
        &selected_agents,
    );

    let mut sorted_sources: Vec<(&str, f32)> = app
        .snapshot
        .overview
        .sources
        .iter()
        .map(|s| (s.source.as_str(), s.event_count.max(s.session_count).max(0) as f32))
        .filter(|(_, w)| *w > 0.0)
        .collect();
    sorted_sources.sort_by(|a, b| b.1.total_cmp(&a.1));
    let l2_slices: Vec<L2SourceSlice> = sorted_sources
        .into_iter()
        .take(5)
        .enumerate()
        .map(|(idx, (src, _weight))| {
            let norm = normalize_agent_id(src);
            let col = if norm.is_empty() {
                p.bar_palette[idx % p.bar_palette.len()]
            } else {
                agent_accent_color(norm, dark)
            };
            L2SourceSlice {
                color: col,
                agent_idx: agent_idx_from_str(src, &selected_agents),
            }
        })
        .collect();

    let signal = active_ev.map(|ev| {
        let norm_ag = normalize_agent_id(&ev.agent);
        let agent_idx = agents.iter().position(|a| a.id == norm_ag);
        let tier_idx = match ev.tier.to_ascii_lowercase().as_str() {
            "l0" => 0,
            "l1" => 1,
            _ => 2,
        };
        let is_write = ev.operation == "write" || ev.operation == "sync";
        let color = match tier_idx {
            0 => p.indigo,
            1 => p.teal,
            _ => {
                if dark {
                    p.ochre
                } else {
                    p.ochre_border
                }
            }
        };
        let orb_idx = resolve_signal_orb_idx(ev, &l1_orbs, agent_idx);
        let pill_text = if is_write {
            t!(
                "route.sig_write",
                tier = cache_tier_label(&ev.tier),
                count = ev.items_returned.max(1)
            )
            .into_owned()
        } else if ev.hit {
            if ev.tokens_served > 0 {
                t!("route.sig_hit_tok", tok = format_int_commas(ev.tokens_served)).into_owned()
            } else {
                t!(
                    "route.sig_hit_items",
                    tier = cache_tier_label(&ev.tier),
                    count = ev.items_returned.max(1)
                )
                .into_owned()
            }
        } else {
            t!("route.sig_miss", tier = cache_tier_label(&ev.tier)).into_owned()
        };

        ActiveSignal {
            agent_idx,
            tier_idx,
            orb_idx,
            is_write,
            hit: ev.hit,
            color,
            pill_text,
        }
    });

    let inspect = app.route_hover_target.or(app.route_pinned_target);

    FlowModel {
        agents,
        l0_count: active_l0_all.len(),
        l0_tokens,
        l1_decisions,
        l1_pitfalls,
        l1_total,
        l1_orbs,
        l2_sessions: app.snapshot.overview.total_sessions,
        l2_events: app.snapshot.overview.total_events,
        l2_slices,
        signal,
        inspect,
        pinned: app.route_pinned_target,
    }
}

/// Resolve L1 orbs belonging to Agent `agent_idx`; falls back to the 2 horizontally closest orbs.
fn resolve_agent_orbs(model: &FlowModel, agent_idx: usize) -> Vec<usize> {
    let matched: Vec<usize> = model
        .l1_orbs
        .iter()
        .enumerate()
        .filter(|(_, o)| o.agent_idx == Some(agent_idx))
        .map(|(i, _)| i)
        .collect();
    if !matched.is_empty() {
        return matched;
    }
    let target_nx = (agent_idx as f32 + 0.5) / 5.0;
    let mut ranked: Vec<(usize, f32)> = model
        .l1_orbs
        .iter()
        .enumerate()
        .map(|(i, o)| (i, (o.nx - target_nx).abs()))
        .collect();
    ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
    ranked.into_iter().take(2).map(|(i, _)| i).collect()
}

fn normalize_agent_id(agent: &str) -> &str {
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => "claude",
        "codex" | "codex-cli" | "codex_cli" => "codex",
        "antigravity" | "agy" | "orca" => "antigravity",
        "opencode" | "open-code" | "open_code" => "opencode",
        "dsh" | "deepseek_harness" | "deepseek-harness" => "dsh",
        "zcode" => "zcode",
        "cursor" => "cursor",
        "gemini_cli" | "gemini-cli" | "geminicli" => "gemini_cli",
        "workbuddy" | "work-buddy" | "work_buddy" => "workbuddy",
        "hermes" => "hermes",
        "pi" | "pi-cli" | "pi_cli" => "pi",
        "omp" | "oh-my-pi" | "oh_my_pi" => "omp",
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => "qwen_work",
        "trae_cn" | "trae-cn" | "trae" | "traecn" => "trae_cn",
        "grok_bot" | "grok-bot" | "grokbot" => "grok_bot",
        s if s == "builtin" || s.starts_with("builtin:") => "builtin",
        _ => "",
    }
}

fn short_agent_terminal_label(agent: &str) -> String {
    match agent {
        "claude" => "Claude".to_string(),
        "codex" => "Codex".to_string(),
        "antigravity" => "AGY".to_string(),
        "opencode" => "OpenCode".to_string(),
        "dsh" => "DSH".to_string(),
        "zcode" => "ZCode".to_string(),
        "cursor" => "Cursor".to_string(),
        "gemini_cli" => "Gemini".to_string(),
        "workbuddy" => "WorkBuddy".to_string(),
        "hermes" => "Hermes".to_string(),
        "pi" => "Pi".to_string(),
        "omp" => "omp".to_string(),
        "qwen_work" => t!("agent.qwen_work").into_owned(),
        "trae_cn" => "Trae".to_string(),
        "grok_bot" => "Grok".to_string(),
        "builtin" => t!("agent.builtin_ai_short").into_owned(),
        _ => "Agent".to_string(),
    }
}

fn format_int_commas(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_compact_count(n: i64) -> String {
    let n = n.max(0);
    if n < 1_000 {
        n.to_string()
    } else if n < 100_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else if n < 1_000_000 {
        format!("{}k", (n as f64 / 1_000.0).round() as i64)
    } else {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    }
}

fn format_short_tok(tok: i64) -> String {
    let tok = tok.max(0);
    if tok >= 1_000 {
        format!("~{:.1}k tok", tok as f64 / 1_000.0)
    } else {
        format!("~{tok} tok")
    }
}

// ---------------------------------------------------------------------------
// Single-Source Stage Geometry (0.0px drift across canvas & overlay pills)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct StageLayout {
    compact: bool,
    pad_x: f32,
    top_pad: f32,
    agent_h: f32,
    hub_y: f32,
    diamond_half: f32,
    ring_r: f32,
    l1_y: f32,
    l2_max_bar_h: f32,
}

impl StageLayout {
    const fn new(compact: bool) -> Self {
        if compact {
            Self {
                compact: true,
                pad_x: 12.0,
                top_pad: 12.0,
                agent_h: 24.0,
                hub_y: 106.0,
                diamond_half: 24.0,
                ring_r: 33.0,
                l1_y: 188.0,
                l2_max_bar_h: 44.0,
            }
        } else {
            Self {
                compact: false,
                pad_x: 16.0,
                top_pad: 14.0,
                agent_h: 26.0,
                hub_y: 122.0,
                diamond_half: 26.5,
                ring_r: 36.0,
                l1_y: 214.0,
                l2_max_bar_h: 52.0,
            }
        }
    }

    fn arch_drop_y(self, idx: usize) -> f32 {
        let drops: [f32; 5] = if self.compact {
            [18.0, 8.0, 0.0, 8.0, 18.0]
        } else {
            [26.0, 11.0, 0.0, 11.0, 26.0]
        };
        drops[idx.min(4)]
    }
}

struct StageGeom {
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    cx: f32,
    hub_y: f32,
    l1_y: f32,
    layout: StageLayout,
}

impl StageGeom {
    fn from_bounds(bounds: Bounds<Pixels>, layout: StageLayout) -> Self {
        let ox = bounds.origin.x.as_f32();
        let oy = bounds.origin.y.as_f32();
        let w = bounds.size.width.as_f32().max(300.0);
        let h = bounds.size.height.as_f32().max(240.0);
        Self {
            ox,
            oy,
            w,
            h,
            cx: ox + w * 0.5,
            hub_y: oy + layout.hub_y,
            l1_y: oy + layout.l1_y,
            layout,
        }
    }

    /// Exact horizontal center of Agent pill `idx` inside the 5 equal-width arch columns.
    fn agent_x(&self, idx: usize) -> f32 {
        let inner_w = (self.w - self.layout.pad_x * 2.0).max(100.0);
        let col_w = inner_w / 5.0;
        self.ox + self.layout.pad_x + col_w * (idx as f32 + 0.5)
    }

    /// Bottom center edge of Agent pill `idx`.
    fn agent_y(&self, idx: usize) -> f32 {
        self.oy + self.layout.top_pad + self.layout.arch_drop_y(idx) + self.layout.agent_h
    }

    /// Strictly periodic orb float offset (`phase = 0.0` equals `phase = 1.0`).
    fn orb_pos(&self, orb: &L1Orb, phase: f32, animate_live: bool) -> (f32, f32) {
        let float_y = if animate_live {
            (phase * TAU + orb.phase_off).sin() * 2.0
        } else {
            0.0
        };
        let float_x = if animate_live {
            (phase * TAU + orb.phase_off * 1.3 + FRAC_PI_2).cos() * 1.1
        } else {
            0.0
        };
        (
            self.ox + self.w * orb.nx + float_x,
            self.l1_y + orb.dy + float_y,
        )
    }

    fn agent_to_hub(&self, agent_idx: usize) -> CubicCurve {
        let p0 = (self.agent_x(agent_idx), self.agent_y(agent_idx));
        let p3 = (self.cx, self.hub_y);
        let mid_y = p0.1 + (p3.1 - p0.1) * 0.52;
        CubicCurve {
            p0,
            c1: (p0.0, mid_y),
            c2: (p3.0 + (p0.0 - p3.0) * 0.24, p3.1 - 30.0),
            p3,
        }
    }

    fn hub_to_orb(&self, orb_pos: (f32, f32)) -> CubicCurve {
        let p0 = (self.cx, self.hub_y);
        let dy = orb_pos.1 - p0.1;
        CubicCurve {
            p0,
            c1: (p0.0 + (orb_pos.0 - p0.0) * 0.28, p0.1 + dy * 0.34),
            c2: (orb_pos.0 - (orb_pos.0 - p0.0) * 0.14, orb_pos.1 - dy * 0.32),
            p3: orb_pos,
        }
    }

    /// Exact filament linking an L1 orb down to the luminous top socket of its anchored L2 bar.
    fn orb_to_l2(&self, orb_pos: (f32, f32), bar_top: (f32, f32)) -> CubicCurve {
        let dy = (bar_top.1 - orb_pos.1).max(12.0);
        CubicCurve {
            p0: orb_pos,
            c1: (orb_pos.0, orb_pos.1 + dy * 0.48),
            c2: (bar_top.0, bar_top.1 - dy * 0.42),
            p3: bar_top,
        }
    }
}

/// Strictly periodic L2 bar height using integer temporal multiples of `TAU`
/// (zero wrap jump between `phase = 1.0` and `phase = 0.0`).
fn l2_bar_height(idx: usize, max_h: f32, phase: f32, animate_live: bool, boost: f32) -> f32 {
    let motion = if animate_live { phase * TAU } else { 0.0 };
    let u = (idx as f32 + 0.5) / L2_BAR_COUNT as f32;
    let env = 0.62 + 0.38 * (PI * u).sin();
    let w1 = (idx as f32 * 0.24 + motion).sin();
    let w2 = (idx as f32 * 0.13 - motion).cos();
    let w3 = (idx as f32 * 0.40 + motion * 2.0).sin();
    (max_h * env * (0.56 + 0.20 * w1 + 0.14 * w2 + 0.06 * w3) + boost).clamp(16.0, max_h + 6.0)
}

#[derive(Clone, Copy)]
struct CubicCurve {
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p3: (f32, f32),
}

impl CubicCurve {
    fn eval(&self, t: f32) -> (f32, f32) {
        let t = t.clamp(0.0, 1.0);
        let u = 1.0 - t;
        let u2 = u * u;
        let t2 = t * t;
        (
            u2 * u * self.p0.0
                + 3.0 * u2 * t * self.c1.0
                + 3.0 * u * t2 * self.c2.0
                + t2 * t * self.p3.0,
            u2 * u * self.p0.1
                + 3.0 * u2 * t * self.c1.1
                + 3.0 * u * t2 * self.c2.1
                + t2 * t * self.p3.1,
        )
    }

    fn reversed(self) -> Self {
        Self {
            p0: self.p3,
            c1: self.c2,
            c2: self.c1,
            p3: self.p0,
        }
    }
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

fn hub_ripple_progress(phase: f32) -> Option<f32> {
    const START: f32 = 0.44;
    const END: f32 = 0.84;
    if phase >= START && phase <= END {
        Some(((phase - START) / (END - START)).clamp(0.0, 1.0))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// GPU Canvas Vector Scene Painter
// ---------------------------------------------------------------------------

fn paint_disc(window: &mut Window, x: f32, y: f32, r: f32, color: Hsla) {
    window.paint_quad(
        fill(
            Bounds::centered_at(point(px(x), px(y)), size(px(r * 2.0), px(r * 2.0))),
            color,
        )
        .corner_radii(px(r)),
    );
}

fn paint_cubic_stroke(window: &mut Window, curve: CubicCurve, width: f32, color: Hsla) {
    const SEGMENTS: usize = 22;
    let mut pb = PathBuilder::stroke(px(width));
    let start = curve.eval(0.0);
    pb.move_to(point(px(start.0), px(start.1)));
    for s in 1..=SEGMENTS {
        let pt = curve.eval(s as f32 / SEGMENTS as f32);
        pb.line_to(point(px(pt.0), px(pt.1)));
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Build a smooth rotated 45° rounded diamond polygon centered strictly at `(cx, cy)`.
fn rotated_diamond_pts(cx: f32, cy: f32, half: f32, corner_r: f32) -> Vec<(f32, f32)> {
    let r = corner_r.min(half * 0.42);
    let inner = half - r;
    let corners = [
        (inner, -inner, -FRAC_PI_2, 0.0_f32),
        (inner, inner, 0.0_f32, FRAC_PI_2),
        (-inner, inner, FRAC_PI_2, PI),
        (-inner, -inner, PI, 1.5 * PI),
    ];
    let inv_s = std::f32::consts::FRAC_1_SQRT_2;
    let mut pts = Vec::with_capacity(28);
    for (lu, lv, a0, a1) in corners {
        for i in 0..=6 {
            let ang = a0 + (a1 - a0) * (i as f32 / 6.0);
            let ux = lu + r * ang.cos();
            let uy = lv + r * ang.sin();
            let rx = (ux - uy) * inv_s;
            let ry = (ux + uy) * inv_s;
            pts.push((cx + rx, cy + ry));
        }
    }
    pts
}

fn fill_poly(window: &mut Window, pts: &[(f32, f32)], color: Hsla) {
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

fn stroke_poly(window: &mut Window, pts: &[(f32, f32)], width: f32, color: Hsla) {
    if pts.len() < 2 {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn compute_l2_bars(
    g: &StageGeom,
    model: &FlowModel,
    t: f32,
    animate_live: bool,
    dark: bool,
    focused_bars: &[bool; L2_BAR_COUNT],
) -> Vec<L2BarGeom> {
    let span_w = (g.w - 20.0).max(100.0);
    let slot_w = span_w / L2_BAR_COUNT as f32;
    let bar_w = (slot_w * 0.56).clamp(3.0, 9.0);
    let fallback = [
        agent_accent_color("claude", dark),
        agent_accent_color("codex", dark),
        agent_accent_color("antigravity", dark),
        agent_accent_color("opencode", dark),
        agent_accent_color("dsh", dark),
    ];

    let mut out = Vec::with_capacity(L2_BAR_COUNT);
    for i in 0..L2_BAR_COUNT {
        let col_hex = if model.l2_slices.is_empty() {
            fallback[i % fallback.len()]
        } else {
            model.l2_slices[i % model.l2_slices.len()].color
        };
        let highlighted = focused_bars[i];
        let boost = if highlighted { 6.0 } else { 0.0 };
        let bar_h = l2_bar_height(i, g.layout.l2_max_bar_h, t, animate_live, boost);
        let x_left = g.ox + 10.0 + i as f32 * slot_w + (slot_w - bar_w) * 0.5;
        let top_y = g.oy + g.h - bar_h + 2.0;
        out.push(L2BarGeom {
            cx: x_left + bar_w * 0.5,
            top_y,
            bar_w,
            bar_h,
            color: col_hex,
            highlighted,
        });
    }
    out
}

fn paint_constellation_scene(
    bounds: Bounds<Pixels>,
    model: &FlowModel,
    layout: StageLayout,
    phase: f32,
    animate_live: bool,
    window: &mut Window,
) {
    let g = StageGeom::from_bounds(bounds, layout);
    let p = pal();
    let dark = is_dark_mode();
    let t = phase.clamp(0.0, 1.0);

    let inspect = model.inspect;
    let active_sig = model.signal.as_ref();

    // Compute per-element focus masks from `inspect` (hover or pin) or fallback active signal
    let mut focus_orb = [false; 12];
    let mut focus_agent = [false; 5];
    let mut focus_bar = [false; L2_BAR_COUNT];
    let mut hub_boost = false;
    let mut dim_unfocused = false;
    let mut emphasize_all_l2 = false;
    let mut emphasize_all_hub_orbs = false;

    match inspect {
        Some(RouteCanvasTarget::Agent(ai)) => {
            dim_unfocused = true;
            hub_boost = true;
            if ai < 5 {
                focus_agent[ai] = true;
            }
            let orb_idxs = resolve_agent_orbs(model, ai);
            for oi in orb_idxs {
                if oi < focus_orb.len() {
                    focus_orb[oi] = true;
                }
                if let Some(orb) = model.l1_orbs.get(oi) {
                    if orb.l2_bar_idx < L2_BAR_COUNT {
                        focus_bar[orb.l2_bar_idx] = true;
                    }
                }
            }
            for i in 0..L2_BAR_COUNT {
                let slice_ag = if model.l2_slices.is_empty() {
                    Some(i % 5)
                } else {
                    model.l2_slices[i % model.l2_slices.len()].agent_idx
                };
                if slice_ag == Some(ai) {
                    focus_bar[i] = true;
                }
            }
        }
        Some(RouteCanvasTarget::Hub) => {
            hub_boost = true;
            emphasize_all_hub_orbs = true;
            for (i, ag) in model.agents.iter().enumerate() {
                if ag.wired || ag.is_active {
                    focus_agent[i] = true;
                }
            }
        }
        Some(RouteCanvasTarget::Orb(oi)) => {
            dim_unfocused = true;
            hub_boost = true;
            if oi < focus_orb.len() {
                focus_orb[oi] = true;
            }
            if let Some(orb) = model.l1_orbs.get(oi) {
                if orb.l2_bar_idx < L2_BAR_COUNT {
                    focus_bar[orb.l2_bar_idx] = true;
                }
                if let Some(ai) = orb.agent_idx {
                    if ai < 5 {
                        focus_agent[ai] = true;
                    }
                }
            }
        }
        Some(RouteCanvasTarget::L2Band) => {
            emphasize_all_l2 = true;
            for slot in &mut focus_bar {
                *slot = true;
            }
            for orb in &model.l1_orbs {
                if orb.l2_bar_idx < L2_BAR_COUNT {
                    focus_bar[orb.l2_bar_idx] = true;
                }
            }
        }
        None => {
            if let Some(sig) = active_sig {
                if let Some(ai) = sig.agent_idx {
                    if ai < 5 {
                        focus_agent[ai] = true;
                    }
                } else if sig.tier_idx == 0 {
                    hub_boost = true;
                }
                if sig.agent_idx.is_none() || matches!(sig.tier_idx, 1 | 2) {
                    if sig.orb_idx < focus_orb.len() {
                        focus_orb[sig.orb_idx] = true;
                    }
                }
                if sig.agent_idx.is_none() || sig.tier_idx == 2 {
                    if let Some(orb) = model.l1_orbs.get(sig.orb_idx) {
                        if orb.l2_bar_idx < L2_BAR_COUNT {
                            focus_bar[orb.l2_bar_idx] = true;
                        }
                    }
                }
            }
        }
    }

    // 1. Silky multi-step atmospheric mist centered on Hub + soft L1 washes
    let indigo = Hsla::from(rgb(p.indigo));
    let teal = Hsla::from(rgb(p.teal));
    let sky = Hsla::from(rgb(p.bar_palette[2]));
    let mist_scale = if dark { 0.62 } else { 0.36 };
    for (r, a) in [(152.0, 0.018), (122.0, 0.028), (94.0, 0.042), (66.0, 0.058)] {
        paint_disc(
            window,
            g.cx,
            g.hub_y,
            r,
            Hsla {
                a: a * mist_scale * if hub_boost { 1.35 } else { 1.0 },
                ..indigo
            },
        );
    }
    for (r, a) in [(108.0, 0.014), (78.0, 0.020), (50.0, 0.026)] {
        paint_disc(
            window,
            g.ox + g.w * 0.30,
            g.l1_y + 10.0,
            r,
            Hsla {
                a: a * mist_scale,
                ..teal
            },
        );
    }
    for (r, a) in [(104.0, 0.014), (74.0, 0.020), (48.0, 0.026)] {
        paint_disc(
            window,
            g.ox + g.w * 0.72,
            g.l1_y + 6.0,
            r,
            Hsla {
                a: a * mist_scale,
                ..sky
            },
        );
    }

    let motion_active = animate_live && model.signal.is_some();

    // 2. Compute L2 bars ONCE per frame so filaments & comets anchor onto exact bar tops
    let l2_bars = compute_l2_bars(&g, model, t, motion_active, dark, &focus_bar);
    paint_l2_spectrum(&g, model, &l2_bars, emphasize_all_l2, dim_unfocused, dark, window);

    // 3. Precompute L1 orb positions
    let orb_positions: Vec<(f32, f32)> = model
        .l1_orbs
        .iter()
        .map(|o| g.orb_pos(o, t, motion_active))
        .collect();

    // 4. Filaments: exact L2 bar top -> L1 orbs, subtle neighbor web, and L1 orbs -> Center Hub
    for (i, orb) in model.l1_orbs.iter().enumerate() {
        let pos = orb_positions[i];
        let bar = l2_bars[orb.l2_bar_idx.min(l2_bars.len() - 1)];
        let bar_top = (bar.cx, bar.top_y);
        let is_focus_l2_leg = focus_orb.get(i).copied().unwrap_or(false) || emphasize_all_l2;
        let is_focus_hub_leg = focus_orb.get(i).copied().unwrap_or(false) || emphasize_all_hub_orbs;
        let dim_l2 = if dim_unfocused && !is_focus_l2_leg {
            0.35
        } else if emphasize_all_hub_orbs && !focus_orb.get(i).copied().unwrap_or(false) {
            0.65
        } else {
            1.0
        };
        let dim_hub = if dim_unfocused && !is_focus_hub_leg {
            0.35
        } else if emphasize_all_l2 {
            0.55
        } else {
            1.0
        };

        let l2_curve = g.orb_to_l2(pos, bar_top);
        let l2_hsla = Hsla::from(rgb(orb.color));
        if is_focus_l2_leg {
            paint_cubic_stroke(
                window,
                l2_curve,
                5.2,
                Hsla {
                    a: if dark { 0.16 } else { 0.10 },
                    ..l2_hsla
                },
            );
        }
        let l2_col = Hsla {
            a: (if is_focus_l2_leg {
                if dark { 0.80 } else { 0.72 }
            } else if dark {
                0.28
            } else {
                0.26
            }) * dim_l2,
            ..l2_hsla
        };
        paint_cubic_stroke(
            window,
            l2_curve,
            if is_focus_l2_leg { 1.9 } else { 1.05 },
            l2_col,
        );

        // Luminous 2-layer root socket seated cleanly at `(bar.cx, bar.top_y)`
        let sock_r = if is_focus_l2_leg { 6.0 } else { 4.2 };
        paint_disc(
            window,
            bar.cx,
            bar.top_y,
            sock_r,
            Hsla {
                a: (if is_focus_l2_leg { 0.34 } else { 0.18 }) * dim_l2,
                ..l2_hsla
            },
        );
        paint_disc(
            window,
            bar.cx,
            bar.top_y,
            if is_focus_l2_leg { 2.8 } else { 2.2 },
            Hsla {
                a: (if is_focus_l2_leg { 0.96 } else { 0.78 }) * dim_l2,
                ..Hsla::from(rgb(if is_focus_l2_leg { p.pulse_core } else { orb.color }))
            },
        );

        let hub_curve = g.hub_to_orb(pos);
        if is_focus_hub_leg && !emphasize_all_hub_orbs {
            paint_cubic_stroke(
                window,
                hub_curve,
                5.2,
                Hsla {
                    a: if dark { 0.15 } else { 0.10 },
                    ..indigo
                },
            );
        }
        let hub_col = Hsla {
            a: (if is_focus_hub_leg {
                if emphasize_all_hub_orbs {
                    if dark { 0.56 } else { 0.48 }
                } else if dark {
                    0.82
                } else {
                    0.74
                }
            } else if dark {
                0.22
            } else {
                0.22
            }) * dim_hub,
            ..indigo
        };
        paint_cubic_stroke(
            window,
            hub_curve,
            if is_focus_hub_leg {
                if emphasize_all_hub_orbs { 1.35 } else { 1.95 }
            } else {
                1.0
            },
            hub_col,
        );
    }

    // Subtle intra-cluster neighbor constellation links
    let web_dim = if dim_unfocused || emphasize_all_l2 { 0.45 } else { 1.0 };
    for i in 0..model.l1_orbs.len() {
        for j in (i + 1)..model.l1_orbs.len() {
            if model.l1_orbs[i].cluster != model.l1_orbs[j].cluster || j - i > 2 {
                continue;
            }
            let p0 = orb_positions[i];
            let p1 = orb_positions[j];
            let mut pb = PathBuilder::stroke(px(0.85));
            pb.move_to(point(px(p0.0), px(p0.1)));
            pb.line_to(point(px(p1.0), px(p1.1)));
            if let Ok(path) = pb.build() {
                window.paint_path(
                    path,
                    Hsla {
                        a: (if dark { 0.16 } else { 0.18 }) * web_dim,
                        ..Hsla::from(rgb(model.l1_orbs[i].color))
                    },
                );
            }
        }
    }

    // 5. Top Curved Splines: Center Hub <-> 5 Arch Agents + optical bloom + pin-port dots
    for (i, ag) in model.agents.iter().enumerate() {
        let curve = g.agent_to_hub(i);
        let is_focus = focus_agent.get(i).copied().unwrap_or(false);
        let ag_hsla = Hsla::from(rgb(ag.accent));
        let dim = if dim_unfocused && !is_focus {
            0.35
        } else if emphasize_all_l2 {
            0.50
        } else {
            1.0
        };
        if is_focus {
            paint_cubic_stroke(
                window,
                curve,
                5.4,
                Hsla {
                    a: if dark { 0.18 } else { 0.11 },
                    ..ag_hsla
                },
            );
        }
        let (width, alpha) = if is_focus {
            (2.1, if dark { 0.94 } else { 0.86 })
        } else if ag.wired {
            (1.4, if dark { 0.54 } else { 0.48 })
        } else {
            (1.0, if dark { 0.22 } else { 0.28 })
        };
        let col = if is_focus || ag.wired {
            Hsla {
                a: alpha * dim,
                ..ag_hsla
            }
        } else {
            Hsla {
                a: alpha * dim,
                ..Hsla::from(rgb(p.border_strong))
            }
        };
        paint_cubic_stroke(window, curve, width, col);

        if is_focus || ag.wired {
            paint_disc(
                window,
                g.agent_x(i),
                g.agent_y(i),
                if is_focus { 3.8 } else { 3.2 },
                Hsla {
                    a: dim,
                    ..Hsla::from(rgb(p.bg_card))
                },
            );
            paint_disc(
                window,
                g.agent_x(i),
                g.agent_y(i),
                if is_focus { 2.3 } else { 1.9 },
                Hsla {
                    a: (if is_focus { 0.98 } else { 0.82 }) * dim,
                    ..ag_hsla
                },
            );
        }
    }

    // 6. Luminous L1 Constellation Orbs (4-step feathered glow + breathing ring on focus)
    let orb_glow_scale = if dark { 1.0 } else { 0.62 };
    for (i, orb) in model.l1_orbs.iter().enumerate() {
        let (ox, oy) = orb_positions[i];
        let is_focus = focus_orb.get(i).copied().unwrap_or(false);
        let dim = if dim_unfocused && !is_focus { 0.42 } else { 1.0 };
        let r = if is_focus { orb.radius + 1.5 } else { orb.radius };
        let orb_hsla = Hsla::from(rgb(orb.color));

        if is_focus {
            for (mul, a) in [(3.5, 0.06), (2.45, 0.11), (1.8, 0.18), (1.3, 0.30)] {
                paint_disc(
                    window,
                    ox,
                    oy,
                    r * mul,
                    Hsla {
                        a: a * orb_glow_scale,
                        ..orb_hsla
                    },
                );
            }
            if animate_live {
                let pr = (t * 2.0) % 1.0;
                let ring_r = r * (1.85 + 0.7 * ease_out_expo(pr));
                let ring_a = (1.0 - pr).powi(2) * if dark { 0.45 } else { 0.30 };
                window.paint_quad(
                    outline(
                        Bounds::centered_at(
                            point(px(ox), px(oy)),
                            size(px(ring_r * 2.0), px(ring_r * 2.0)),
                        ),
                        Hsla {
                            a: ring_a,
                            ..orb_hsla
                        },
                        BorderStyle::Solid,
                    )
                    .corner_radii(px(ring_r))
                    .border_widths(px(1.25)),
                );
            } else {
                let ring_r = r * 1.9;
                window.paint_quad(
                    outline(
                        Bounds::centered_at(
                            point(px(ox), px(oy)),
                            size(px(ring_r * 2.0), px(ring_r * 2.0)),
                        ),
                        Hsla {
                            a: if dark { 0.50 } else { 0.38 },
                            ..orb_hsla
                        },
                        BorderStyle::Solid,
                    )
                    .corner_radii(px(ring_r))
                    .border_widths(px(1.3)),
                );
            }
        } else {
            paint_disc(
                window,
                ox,
                oy,
                r * 1.55,
                Hsla {
                    a: 0.08 * orb_glow_scale * dim,
                    ..orb_hsla
                },
            );
        }
        paint_disc(
            window,
            ox,
            oy,
            r,
            Hsla {
                a: (if is_focus {
                    if dark { 0.96 } else { 0.92 }
                } else if dark {
                    0.72
                } else {
                    0.66
                }) * dim,
                ..orb_hsla
            },
        );
        window.paint_quad(
            outline(
                Bounds::centered_at(point(px(ox), px(oy)), size(px(r * 2.0), px(r * 2.0))),
                Hsla {
                    a: (if is_focus { 0.95 } else { 0.55 }) * dim,
                    ..Hsla::from(rgb(p.pulse_core))
                },
                BorderStyle::Solid,
            )
            .corner_radii(px(r))
            .border_widths(px(if is_focus { 1.45 } else { 0.9 })),
        );
        paint_disc(
            window,
            ox - r * 0.30,
            oy - r * 0.30,
            (r * 0.26).max(1.3),
            Hsla {
                a: (if dark { 0.72 } else { 0.82 }) * dim,
                ..Hsla::from(rgb(p.pulse_core))
            },
        );
    }

    // 8. Center Hub — painted wholly in canvas at exact (g.cx, g.hub_y)
    paint_center_hub(&g, model, t, animate_live, hub_boost, dark, window);

    // 9. Active Bidirectional Optical Comet Pulse (only muted slightly when inspecting another target)
    paint_active_signal_pulse(&g, model, &orb_positions, &l2_bars, t, animate_live, window);

    // Re-stamp crisp M mark on top of passing comet segments so the logo stays razor-sharp
    paint_brand_mark_at(window, g.cx, g.hub_y, 34.0);
}

fn paint_l2_spectrum(
    g: &StageGeom,
    model: &FlowModel,
    bars: &[L2BarGeom],
    emphasize_all: bool,
    dim_unfocused: bool,
    dark: bool,
    window: &mut Window,
) {
    let p = pal();

    // Soft continuous horizon wave glow strip unifying all 52 bars into one calm band
    let glow_h = g.layout.l2_max_bar_h * 0.72;
    let glow_base_a = if emphasize_all { 0.08 } else if dark { 0.03 } else { 0.025 };
    window.paint_quad(
        fill(
            Bounds::new(
                point(px(g.ox + 8.0), px(g.oy + g.h - glow_h)),
                size(px((g.w - 16.0).max(40.0)), px(glow_h)),
            ),
            Hsla {
                a: glow_base_a,
                ..Hsla::from(rgb(p.ochre))
            },
        )
        .corner_radii(Corners {
            top_left: px(18.0),
            top_right: px(18.0),
            bottom_left: px(0.0),
            bottom_right: px(0.0),
        }),
    );

    let muted_bar = Hsla::from(rgb(if dark { 0x38414e } else { 0xc3ceda }));
    for bar in bars {
        let x_left = bar.cx - bar.bar_w * 0.5;
        let is_lit = bar.highlighted || emphasize_all;
        let dim = if dim_unfocused && !bar.highlighted {
            0.46
        } else {
            1.0
        };
        let bar_alpha = (if model.l2_sessions > 0 {
            if is_lit {
                if dark { 0.78 } else { 0.68 }
            } else if dark {
                0.50
            } else {
                0.56
            }
        } else if dark {
            0.22
        } else {
            0.20
        }) * dim;
        let bar_hsla = if is_lit {
            Hsla::from(rgb(bar.color))
        } else {
            muted_bar
        };
        window.paint_quad(
            fill(
                Bounds::new(point(px(x_left), px(bar.top_y)), size(px(bar.bar_w), px(bar.bar_h))),
                Hsla {
                    a: bar_alpha,
                    ..bar_hsla
                },
            )
            .corner_radii(Corners {
                top_left: px(bar.bar_w * 0.5),
                top_right: px(bar.bar_w * 0.5),
                bottom_left: px(0.0),
                bottom_right: px(0.0),
            }),
        );
        // Subtle vertical luminous core on highlighted bars
        if is_lit && bar.bar_w >= 3.0 {
            let core_w = (bar.bar_w * 0.36).max(1.2);
            window.paint_quad(fill(
                Bounds::new(
                    point(px(bar.cx - core_w * 0.5), px(bar.top_y + 2.0)),
                    size(px(core_w), px((bar.bar_h - 4.0).max(2.0))),
                ),
                Hsla {
                    a: if dark { 0.24 } else { 0.20 },
                    ..Hsla::from(rgb(p.pulse_core))
                },
            ));
        }
        // Subtle brighter luminous cap strip across the top of each bar
        let cap_h = 2.5_f32.min(bar.bar_h);
        window.paint_quad(
            fill(
                Bounds::new(point(px(x_left), px(bar.top_y)), size(px(bar.bar_w), px(cap_h))),
                Hsla {
                    a: (if model.l2_sessions > 0 {
                        if is_lit { 0.95 } else { 0.78 }
                    } else {
                        0.32
                    }) * dim,
                    ..bar_hsla
                },
            )
            .corner_radii(Corners {
                top_left: px(bar.bar_w * 0.5),
                top_right: px(bar.bar_w * 0.5),
                bottom_left: px(0.0),
                bottom_right: px(0.0),
            }),
        );
    }

    // Quiet baseline horizon hairline
    window.paint_quad(fill(
        Bounds::new(
            point(px(g.ox), px(g.oy + g.h - 1.0)),
            size(px(g.w), px(1.0)),
        ),
        Hsla {
            a: if dark { 0.24 } else { 0.18 },
            ..Hsla::from(rgb(p.border_strong))
        },
    ));
}

fn paint_center_hub(
    g: &StageGeom,
    model: &FlowModel,
    t: f32,
    animate_live: bool,
    hub_boost: bool,
    dark: bool,
    window: &mut Window,
) {
    let p = pal();
    let indigo = Hsla::from(rgb(p.indigo));
    let ring_r = g.layout.ring_r;
    let breath = if animate_live {
        (t * TAU).sin() * 0.5 + 0.5
    } else {
        0.35
    };

    if let Some(sig) = model.signal.as_ref() {
        let accent = Hsla::from(rgb(if sig.hit || sig.is_write {
            sig.color
        } else {
            p.dot_idle
        }));
        if let Some(rt) = hub_ripple_progress(t) {
            let r1 = ring_r + ease_out_expo(rt) * 20.0;
            let a1 = (1.0 - rt).powi(2) * 0.46;
            window.paint_quad(
                outline(
                    Bounds::centered_at(
                        point(px(g.cx), px(g.hub_y)),
                        size(px(r1 * 2.0), px(r1 * 2.0)),
                    ),
                    Hsla { a: a1, ..accent },
                    BorderStyle::Solid,
                )
                .corner_radii(px(r1))
                .border_widths(px(1.5)),
            );
            if rt > 0.14 {
                let rt2 = ((rt - 0.14) / 0.86).clamp(0.0, 1.0);
                let r2 = ring_r + ease_out_expo(rt2) * 12.0;
                let a2 = (1.0 - rt2).powi(2) * 0.28;
                window.paint_quad(
                    outline(
                        Bounds::centered_at(
                            point(px(g.cx), px(g.hub_y)),
                            size(px(r2 * 2.0), px(r2 * 2.0)),
                        ),
                        Hsla { a: a2, ..accent },
                        BorderStyle::Solid,
                    )
                    .corner_radii(px(r2))
                    .border_widths(px(1.15)),
                );
            }
        }
    } else if animate_live {
        let br = ring_r + 2.0 + breath * 5.0;
        window.paint_quad(
            outline(
                Bounds::centered_at(
                    point(px(g.cx), px(g.hub_y)),
                    size(px(br * 2.0), px(br * 2.0)),
                ),
                Hsla {
                    a: (1.0 - breath) * 0.22,
                    ..indigo
                },
                BorderStyle::Solid,
            )
            .corner_radii(px(br))
            .border_widths(px(1.2)),
        );
    }

    // Complete symmetrical hairline outer ring + 4 cardinal tick notches
    let ring_col = if hub_boost {
        Hsla {
            a: if dark { 0.62 } else { 0.54 },
            ..indigo
        }
    } else {
        Hsla {
            a: if dark { 0.28 } else { 0.22 },
            ..Hsla::from(rgb(p.border_strong))
        }
    };
    window.paint_quad(
        outline(
            Bounds::centered_at(
                point(px(g.cx), px(g.hub_y)),
                size(px(ring_r * 2.0), px(ring_r * 2.0)),
            ),
            ring_col,
            BorderStyle::Solid,
        )
        .corner_radii(px(ring_r))
        .border_widths(px(if hub_boost { 1.65 } else { 1.3 })),
    );
    let tick_col = Hsla {
        a: if hub_boost {
            if dark { 0.78 } else { 0.68 }
        } else if dark {
            0.48
        } else {
            0.42
        },
        ..indigo
    };
    for k in 0..4 {
        let ang = (k as f32) * FRAC_PI_2;
        let p0 = point(
            px(g.cx + (ring_r - 1.5) * ang.cos()),
            px(g.hub_y + (ring_r - 1.5) * ang.sin()),
        );
        let p1 = point(
            px(g.cx + (ring_r + 2.0) * ang.cos()),
            px(g.hub_y + (ring_r + 2.0) * ang.sin()),
        );
        let mut pb = PathBuilder::stroke(px(1.2));
        pb.move_to(p0);
        pb.line_to(p1);
        if let Ok(path) = pb.build() {
            window.paint_path(path, tick_col);
        }
    }

    if animate_live {
        let start_ang = -FRAC_PI_2 + t * TAU;
        let span_rad = 26.0_f32.to_radians();
        let steps = 10usize;
        let mut pb = PathBuilder::stroke(px(2.0));
        for s in 0..=steps {
            let ang = start_ang + (s as f32 / steps as f32) * span_rad;
            let pt = point(
                px(g.cx + ring_r * ang.cos()),
                px(g.hub_y + ring_r * ang.sin()),
            );
            if s == 0 {
                pb.move_to(pt);
            } else {
                pb.line_to(pt);
            }
        }
        if let Ok(path) = pb.build() {
            window.paint_path(
                path,
                Hsla {
                    a: if dark { 0.78 } else { 0.64 },
                    ..Hsla::from(rgb(if dark { p.indigo_active } else { p.indigo }))
                },
            );
        }
    }

    // 45° translucent frosted glass rounded diamond centered strictly at (g.cx, g.hub_y)
    let diamond = rotated_diamond_pts(g.cx, g.hub_y, g.layout.diamond_half, 7.0);
    fill_poly(
        window,
        &diamond,
        Hsla {
            a: if hub_boost {
                if dark { 0.34 } else { 0.22 }
            } else if dark {
                0.24
            } else {
                0.14
            },
            ..indigo
        },
    );
    stroke_poly(
        window,
        &diamond,
        if hub_boost { 1.85 } else { 1.5 },
        Hsla {
            a: if hub_boost { 0.94 } else if dark { 0.82 } else { 0.68 },
            ..Hsla::from(rgb(if dark { p.indigo_active } else { p.indigo }))
        },
    );
}

/// Evaluate exact bidirectional travel path for the active signal.
fn eval_signal_point(
    g: &StageGeom,
    sig: &ActiveSignal,
    orb_pos: (f32, f32),
    l2_anchor: (f32, f32),
    u: f32,
) -> (f32, f32) {
    let u = u.clamp(0.0, 1.0);
    let hub_orb = g.hub_to_orb(orb_pos);
    let orb_l2 = g.orb_to_l2(orb_pos, l2_anchor);

    let Some(agent_idx) = sig.agent_idx else {
        return match (sig.is_write, sig.tier_idx) {
            // Internal Write -> L0 brief: L2 -> L1 orb -> Center Hub
            (true, 0) => {
                if u < 0.5 {
                    orb_l2.reversed().eval(u * 2.0)
                } else {
                    hub_orb.reversed().eval((u - 0.5) * 2.0)
                }
            }
            // Internal Write -> L1 cards: L2 -> L1 orb
            (true, 1) => orb_l2.reversed().eval(u),
            // Internal Write -> L2: Center Hub -> L1 orb -> L2
            (true, _) => {
                if u < 0.5 {
                    hub_orb.eval(u * 2.0)
                } else {
                    orb_l2.eval((u - 0.5) * 2.0)
                }
            }
            // Internal Read <- L0/L1: L1 orb -> Center Hub
            (false, 0) | (false, 1) => hub_orb.reversed().eval(u),
            // Internal Read <- L2: L2 -> L1 orb -> Center Hub
            (false, _) => {
                if u < 0.5 {
                    orb_l2.reversed().eval(u * 2.0)
                } else {
                    hub_orb.reversed().eval((u - 0.5) * 2.0)
                }
            }
        };
    };

    let top_down = g.agent_to_hub(agent_idx);
    match (sig.is_write, sig.tier_idx) {
        // Write -> L0: Agent -> Hub
        (true, 0) => top_down.eval(u),
        // Read <- L0: Hub -> Agent
        (false, 0) => top_down.reversed().eval(u),
        // Write -> L1: Agent -> Hub -> Orb
        (true, 1) => {
            if u < 0.5 {
                top_down.eval(u * 2.0)
            } else {
                hub_orb.eval((u - 0.5) * 2.0)
            }
        }
        // Read <- L1: Orb -> Hub -> Agent
        (false, 1) => {
            if u < 0.5 {
                hub_orb.reversed().eval(u * 2.0)
            } else {
                top_down.reversed().eval((u - 0.5) * 2.0)
            }
        }
        // Write -> L2: Agent -> Hub -> Orb -> L2 bar top socket
        (true, _) => {
            if u < 0.34 {
                top_down.eval(u / 0.34)
            } else if u < 0.67 {
                hub_orb.eval((u - 0.34) / 0.33)
            } else {
                orb_l2.eval((u - 0.67) / 0.33)
            }
        }
        // Read <- L2: L2 bar top socket -> Orb -> Hub -> Agent
        (false, _) => {
            if u < 0.33 {
                orb_l2.reversed().eval(u / 0.33)
            } else if u < 0.66 {
                hub_orb.reversed().eval((u - 0.33) / 0.33)
            } else {
                top_down.reversed().eval((u - 0.66) / 0.34)
            }
        }
    }
}

fn paint_active_signal_pulse(
    g: &StageGeom,
    model: &FlowModel,
    orb_positions: &[(f32, f32)],
    l2_bars: &[L2BarGeom],
    t: f32,
    animate_live: bool,
    window: &mut Window,
) {
    let Some(sig) = model.signal.as_ref() else {
        return;
    };
    let Some(orb) = model.l1_orbs.get(sig.orb_idx) else {
        return;
    };
    let orb_pos = orb_positions[sig.orb_idx];
    let bar = l2_bars[orb.l2_bar_idx.min(l2_bars.len() - 1)];
    let l2_anchor = (bar.cx, bar.top_y);
    let p = pal();

    let raw_travel = if animate_live {
        if !(0.06..=0.92).contains(&t) {
            return;
        }
        ((t - 0.06) / 0.86).clamp(0.0, 1.0)
    } else {
        0.58
    };
    let u_head = ease_in_out_cubic(raw_travel);
    let edge_fade = if animate_live {
        (raw_travel / 0.08).min(1.0) * ((1.0 - raw_travel) / 0.10).min(1.0)
    } else {
        1.0
    };

    let leg_color = |u: f32| -> u32 {
        if !(sig.hit || sig.is_write) {
            return p.dot_idle;
        }
        match sig.agent_idx {
            Some(ai) => {
                let ag_hex = model
                    .agents
                    .get(ai)
                    .map(|a| a.accent)
                    .unwrap_or(sig.color);
                let on_agent_leg = match (sig.is_write, sig.tier_idx) {
                    (_, 0) => true,
                    (true, 1) => u < 0.5,
                    (false, 1) => u >= 0.5,
                    (true, _) => u < 0.34,
                    (false, _) => u >= 0.66,
                };
                if on_agent_leg { ag_hex } else { sig.color }
            }
            None => {
                if sig.is_write && sig.tier_idx == 0 && u < 0.5 {
                    p.teal
                } else {
                    sig.color
                }
            }
        }
    };

    const STEPS: usize = 11;
    for i in 0..STEPS {
        let s0 = (raw_travel - i as f32 * 0.015).max(0.0);
        let s1 = (raw_travel - (i + 1) as f32 * 0.015).max(0.0);
        if (s0 - s1).abs() < 1e-4 {
            continue;
        }
        let u0 = ease_in_out_cubic(s0);
        let u1 = ease_in_out_cubic(s1);
        let p0 = eval_signal_point(g, sig, orb_pos, l2_anchor, u0);
        let p1 = eval_signal_point(g, sig, orb_pos, l2_anchor, u1);
        let seg_col = Hsla::from(rgb(leg_color(u0)));
        let frac = 1.0 - i as f32 / STEPS as f32;
        let mut pb = PathBuilder::stroke(px(1.2 + frac * 2.4));
        pb.move_to(point(px(p0.0), px(p0.1)));
        pb.line_to(point(px(p1.0), px(p1.1)));
        if let Ok(path) = pb.build() {
            window.paint_path(
                path,
                Hsla {
                    a: (0.10 + frac * 0.68) * edge_fade,
                    ..seg_col
                },
            );
        }
    }

    let head = eval_signal_point(g, sig, orb_pos, l2_anchor, u_head);
    let accent = Hsla::from(rgb(leg_color(u_head)));
    paint_disc(
        window,
        head.0,
        head.1,
        10.0,
        Hsla {
            a: 0.24 * edge_fade,
            ..accent
        },
    );
    paint_disc(
        window,
        head.0,
        head.1,
        4.4,
        Hsla {
            a: 0.96 * edge_fade,
            ..accent
        },
    );
    paint_disc(
        window,
        head.0,
        head.1,
        1.9,
        Hsla {
            a: 0.98 * edge_fade,
            ..Hsla::from(rgb(p.pulse_core))
        },
    );
}

// ---------------------------------------------------------------------------
// 24h Hit Timeline Scrubber & Clickable Recent-Flow Ticker
// ---------------------------------------------------------------------------

fn render_24h_scrubber(
    hourly: &[HourlyCacheBucket],
    scrub_bucket: Option<(usize, &HourlyCacheBucket)>,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let total_24h_reads: i64 = hourly.iter().map(|b| b.read_calls).sum();
    let total_24h_writes: i64 = hourly.iter().map(|b| b.writes).sum();
    let max_activity = hourly
        .iter()
        .map(|b| b.read_calls + b.writes)
        .max()
        .unwrap_or(0)
        .max(1);

    let summary_text = if let Some((_, b)) = scrub_bucket {
        if b.read_calls == 0 && b.writes == 0 {
            t!("route.timeline_bucket_empty", hour = b.hour_label.as_str()).into_owned()
        } else {
            let ag = if b.top_agent.is_empty() {
                String::new()
            } else {
                t!(
                    "route.timeline_bucket_agent",
                    agent = agent_short_name(&b.top_agent)
                )
                .into_owned()
            };
            t!(
                "route.timeline_bucket_summary",
                hour = b.hour_label.as_str(),
                reads = b.read_calls,
                hits = b.hits,
                writes = b.writes,
                agent = ag.as_str()
            )
            .into_owned()
        }
    } else {
        t!(
            "route.timeline_summary_all",
            reads = total_24h_reads,
            writes = total_24h_writes
        )
        .into_owned()
    };

    let mut bars = h_flex().w_full().h(px(34.)).items_end().gap(px(SPACE_1));
    for (idx, b) in hourly.iter().enumerate() {
        let activity = b.read_calls + b.writes;
        let is_active = scrub_bucket.map(|(si, _)| si == idx).unwrap_or(false);
        let bar_h = if activity <= 0 {
            3.0
        } else {
            6.0 + ((activity as f32 / max_activity as f32) * 24.0).round()
        };
        let bar_col = if activity <= 0 {
            pal().border
        } else if b.read_calls == 0 && b.writes > 0 {
            pal().ochre
        } else {
            match b.top_tier.as_str() {
                "l0" => pal().indigo,
                "l1" => pal().teal,
                _ => pal().ochre,
            }
        };

        bars = bars.child(
            div()
                .id(SharedString::from(format!("rc-hr-{idx}")))
                .flex_1()
                .min_w_0()
                .h_full()
                .py(px(SPACE_1))
                .rounded(px(4.))
                .bg(if is_active {
                    rgb(pal().indigo_wash).into()
                } else {
                    gpui::transparent_black()
                })
                .border_1()
                .border_color(if is_active {
                    rgb(pal().indigo_border).into()
                } else {
                    gpui::transparent_black()
                })
                .flex()
                .items_end()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = if this.route_scrub_hour == Some(idx) {
                        None
                    } else {
                        Some(idx)
                    };
                    this.set_route_scrub_hour(next, cx);
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(bar_h))
                        .rounded(px(2.))
                        .bg(rgb(bar_col)),
                ),
        );
    }

    let axis = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_META))
        .text_color(rgb(pal().ink_muted))
        .child("-24h")
        .child("-18h")
        .child("-12h")
        .child("-6h")
        .child(t!("route.timeline_now").into_owned());

    v_flex()
        .w_full()
        .gap(px(SPACE_2))
        .pt(px(SPACE_3))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_2))
                                .child(t!("route.timeline_title").into_owned()),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(if scrub_bucket.is_some() {
                                    pal().indigo_active
                                } else {
                                    pal().ink_muted
                                }))
                                .child(summary_text),
                        ),
                )
                .when(scrub_bucket.is_some(), |el| {
                    el.child(action_btn(
                        "rc-back-live-bar",
                        t!("route.back_live").into_owned(),
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_route_scrub_hour(None, cx);
                        }),
                    ))
                }),
        )
        .child(bars)
        .child(axis)
}

fn render_recent_ticker(
    filtered_events: &[&CacheEventRecord],
    active_ev: Option<&CacheEventRecord>,
    scrub_bucket: Option<(usize, &HourlyCacheBucket)>,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let hop_items: Vec<CacheEventRecord> = filtered_events
        .iter()
        .take(4)
        .map(|e| (*e).clone())
        .collect();
    let active_id = active_ev.map(|e| e.id);

    let mut ticker = h_flex()
        .w_full()
        .pt(px(SPACE_3))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap();

    if hop_items.is_empty() {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(if let Some((_, b)) = scrub_bucket {
                    t!("route.ticker_empty_bucket", hour = b.hour_label.as_str()).into_owned()
                } else {
                    t!("route.ticker_empty_live").into_owned()
                }),
        );
    } else {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child(if let Some((_, b)) = scrub_bucket {
                    t!("route.ticker_label_bucket", hour = b.hour_label.as_str()).into_owned()
                } else {
                    t!("route.ticker_label_recent").into_owned()
                }),
        );
        let in_scrub = scrub_bucket.is_some();
        for ev in hop_items {
            let selected = active_id == Some(ev.id);
            let is_w = ev.operation == "write" || ev.operation == "sync";
            let arrow = if is_w { "→" } else { "←" };
            let label = format!(
                "{} {} {} {} · {}",
                agent_short_name(&ev.agent),
                arrow,
                cache_tier_label(&ev.tier),
                cache_channel_label(&ev.channel),
                short_hhmm(&ev.created_at)
            );
            let eid = ev.id;
            ticker = ticker.child(
                div()
                    .id(SharedString::from(format!("rc-hop-{eid}")))
                    .h(px(24.))
                    .px(px(SPACE_2))
                    .rounded_full()
                    .bg(rgb(if selected {
                        pal().indigo_soft
                    } else {
                        pal().bg_well
                    }))
                    .border_1()
                    .border_color(rgb(if selected {
                        pal().indigo_border
                    } else {
                        pal().border_soft
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !in_scrub && this.route_focus_event_id == Some(eid) {
                            this.route_focus_event_id = None;
                        } else {
                            this.route_focus_event_id = Some(eid);
                            this.route_replay_enabled = true;
                        }
                        cx.notify();
                    }))
                    .child(status_dot(if is_w {
                        pal().indigo
                    } else if ev.hit {
                        pal().ok_dot
                    } else {
                        pal().dot_idle
                    }))
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(if selected {
                                pal().indigo_active
                            } else {
                                pal().ink_2
                            }))
                            .whitespace_nowrap()
                            .child(label),
                    ),
            );
        }
    }

    ticker
}

#[cfg(test)]
mod tests {
    use super::{
        build_l1_orbs, ease_in_out_cubic, eval_signal_point, format_compact_count,
        format_int_commas, hub_ripple_progress, is_event_live, l2_bar_height, normalize_agent_id,
        resolve_signal_orb_idx, ActiveSignal, CubicCurve, StageGeom, StageLayout, L2_BAR_COUNT,
        LIVE_SIGNAL_WINDOW_SECS, TOP_AGENTS,
    };
    use gpui_kit::{point, px, size, Bounds};
    use memory_core::CacheEventRecord;

    #[test]
    fn stage_geom_symmetry_and_arch_monotonicity() {
        let layout = StageLayout::new(false);
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(1000.0), px(336.0)));
        let g = StageGeom::from_bounds(bounds, layout);

        assert!((g.agent_x(2) - g.cx).abs() < 1e-4);
        assert!((g.agent_x(0) + g.agent_x(4) - 2.0 * g.cx).abs() < 1e-3);
        assert!((g.agent_x(1) + g.agent_x(3) - 2.0 * g.cx).abs() < 1e-3);

        assert!(layout.arch_drop_y(0) > layout.arch_drop_y(1));
        assert!(layout.arch_drop_y(1) > layout.arch_drop_y(2));
        assert_eq!(layout.arch_drop_y(0), layout.arch_drop_y(4));
        assert_eq!(layout.arch_drop_y(1), layout.arch_drop_y(3));
    }

    #[test]
    fn l1_orbs_stay_inside_safe_center_band() {
        let orbs = build_l1_orbs(&[], 4, 4, 4, true, &TOP_AGENTS);
        assert_eq!(orbs.len(), 12);
        for orb in &orbs {
            assert!(
                (0.20..=0.80).contains(&orb.nx),
                "orb nx {} outside safe center band",
                orb.nx
            );
            assert!(
                (-26.0..=26.0).contains(&orb.dy),
                "orb dy {} outside vertical band",
                orb.dy
            );
            assert!(
                (7..=44).contains(&orb.l2_bar_idx),
                "orb l2_bar_idx {} outside safe bar band",
                orb.l2_bar_idx
            );
        }
    }

    #[test]
    fn bidirectional_signal_endpoints_match_read_and_write() {
        let layout = StageLayout::new(false);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(900.0), px(336.0)));
        let g = StageGeom::from_bounds(bounds, layout);
        let orbs = build_l1_orbs(&[], 4, 4, 4, false, &TOP_AGENTS);
        let orb = &orbs[1];
        let orb_pos = g.orb_pos(orb, 0.0, false);
        let l2_anchor = (312.0, 298.0);

        let write_sig = ActiveSignal {
            agent_idx: Some(0),
            tier_idx: 1,
            orb_idx: 1,
            is_write: true,
            hit: false,
            color: 0,
            pill_text: String::new(),
        };
        let ws = eval_signal_point(&g, &write_sig, orb_pos, l2_anchor, 0.0);
        let we = eval_signal_point(&g, &write_sig, orb_pos, l2_anchor, 1.0);
        assert!((ws.0 - g.agent_x(0)).abs() < 1e-3 && (ws.1 - g.agent_y(0)).abs() < 1e-3);
        assert!((we.0 - orb_pos.0).abs() < 1e-3 && (we.1 - orb_pos.1).abs() < 1e-3);

        let read_l2_sig = ActiveSignal {
            tier_idx: 2,
            is_write: false,
            hit: true,
            ..write_sig.clone()
        };
        let rs = eval_signal_point(&g, &read_l2_sig, orb_pos, l2_anchor, 0.0);
        let re = eval_signal_point(&g, &read_l2_sig, orb_pos, l2_anchor, 1.0);
        assert!((rs.0 - l2_anchor.0).abs() < 1e-3 && (rs.1 - l2_anchor.1).abs() < 1e-3);
        assert!((re.0 - g.agent_x(0)).abs() < 1e-3 && (re.1 - g.agent_y(0)).abs() < 1e-3);

        // Internal Built-in AI (`agent_idx: None`) routes L2 -> L1 orb / Hub, never to a top agent.
        let internal_l1_write = ActiveSignal {
            agent_idx: None,
            tier_idx: 1,
            is_write: true,
            hit: true,
            ..write_sig.clone()
        };
        let il1s = eval_signal_point(&g, &internal_l1_write, orb_pos, l2_anchor, 0.0);
        let il1e = eval_signal_point(&g, &internal_l1_write, orb_pos, l2_anchor, 1.0);
        assert!((il1s.0 - l2_anchor.0).abs() < 1e-3 && (il1s.1 - l2_anchor.1).abs() < 1e-3);
        assert!((il1e.0 - orb_pos.0).abs() < 1e-3 && (il1e.1 - orb_pos.1).abs() < 1e-3);

        let internal_l0_write = ActiveSignal {
            agent_idx: None,
            tier_idx: 0,
            is_write: true,
            hit: true,
            ..write_sig
        };
        let il0s = eval_signal_point(&g, &internal_l0_write, orb_pos, l2_anchor, 0.0);
        let il0m = eval_signal_point(&g, &internal_l0_write, orb_pos, l2_anchor, 0.5);
        let il0e = eval_signal_point(&g, &internal_l0_write, orb_pos, l2_anchor, 1.0);
        assert!((il0s.0 - l2_anchor.0).abs() < 1e-3 && (il0s.1 - l2_anchor.1).abs() < 1e-3);
        assert!((il0m.0 - orb_pos.0).abs() < 1e-3 && (il0m.1 - orb_pos.1).abs() < 1e-3);
        assert!((il0e.0 - g.cx).abs() < 1e-3 && (il0e.1 - g.hub_y).abs() < 1e-3);
    }

    #[test]
    fn resolve_signal_orb_matches_project_and_live_window() {
        let mut orbs = build_l1_orbs(&[], 4, 4, 4, false, &TOP_AGENTS);
        for (i, orb) in orbs.iter_mut().enumerate() {
            orb.project = if i == 7 { "ardea".into() } else { "other".into() };
        }
        let ev = CacheEventRecord {
            id: 42,
            tier: "l1".into(),
            channel: "builtin-api".into(),
            agent: "builtin:openai-compatible".into(),
            project: "ardea".into(),
            session_id: "s1".into(),
            session_title: String::new(),
            operation: "write".into(),
            action: "organize:cards".into(),
            hit: true,
            items_returned: 2,
            tokens_served: 0,
            latency_ms: 100,
            detail: String::new(),
            created_at: String::new(),
            created_epoch: 1_000,
        };
        assert_eq!(resolve_signal_orb_idx(&ev, &orbs, None), 7);

        let now = 2_000;
        assert!(is_event_live(now - LIVE_SIGNAL_WINDOW_SECS, now));
        assert!(is_event_live(now - 60, now));
        assert!(!is_event_live(now - LIVE_SIGNAL_WINDOW_SECS - 1, now));
    }

    #[test]
    fn periodic_loop_continuity_zero_seam() {
        let layout = StageLayout::new(false);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(1024.0), px(336.0)));
        let g = StageGeom::from_bounds(bounds, layout);
        let orbs = build_l1_orbs(&[], 4, 4, 4, true, &TOP_AGENTS);

        for orb in &orbs {
            let p0 = g.orb_pos(orb, 0.0, true);
            let p1 = g.orb_pos(orb, 1.0, true);
            assert!(
                (p0.0 - p1.0).abs() < 1e-4 && (p0.1 - p1.1).abs() < 1e-4,
                "orb wrap discontinuity: {p0:?} vs {p1:?}"
            );
            let bar_top = (320.0, 294.0);
            let end = g.orb_to_l2(p0, bar_top).eval(1.0);
            assert!((end.0 - bar_top.0).abs() < 1e-4 && (end.1 - bar_top.1).abs() < 1e-4);
        }

        for idx in 0..L2_BAR_COUNT {
            let h0 = l2_bar_height(idx, layout.l2_max_bar_h, 0.0, true, 0.0);
            let h1 = l2_bar_height(idx, layout.l2_max_bar_h, 1.0, true, 0.0);
            assert!(
                (h0 - h1).abs() < 1e-4,
                "L2 bar {idx} wrap discontinuity: {h0} vs {h1}"
            );
        }
    }

    #[test]
    fn formatting_and_easing_helpers() {
        assert_eq!(format_int_commas(1889), "1,889");
        assert_eq!(format_compact_count(47_910), "47.9k");
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert!(hub_ripple_progress(0.40).is_none());
        assert!((hub_ripple_progress(0.64).unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(normalize_agent_id("agy"), "antigravity");
        assert_eq!(normalize_agent_id("builtin:openai"), "builtin");
        assert_eq!(normalize_agent_id("builtin"), "builtin");

        let c = CubicCurve {
            p0: (0.0, 0.0),
            c1: (0.0, 50.0),
            c2: (100.0, 50.0),
            p3: (100.0, 100.0),
        };
        assert_eq!(c.reversed().eval(0.0), (100.0, 100.0));
        assert_eq!(c.reversed().eval(1.0), (0.0, 0.0));
    }
}
