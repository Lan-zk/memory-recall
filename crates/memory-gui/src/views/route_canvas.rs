//! Live Bidirectional Memory Flow Canvas (`实时记忆流转`) for `实时总览`.
//!
//! Calm Nordic Mica Quiet architectural diagram visualizing real-time traffic
//! between connected Coding Agents (top), the central Memory Recall `M` Gateway
//! Hub (center), and the 3 structured local cache chambers (`L0 热缓存` |
//! `L1 记忆索引` | `L2 会话归档`, bottom), with quiet right-to-left background
//! consolidation (`L2 → L1 → L0`).
//!
//! Zero hardcoded colors — every stroke, fill, and surface derives from `pal()`.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{truncate_chars, CacheEventRecord, HourlyCacheBucket, MemoryRecord};

use crate::app::MemoryRecallApp;
use crate::state::{
    cache_channel_label, cache_tier_label, short_hhmm, ActiveView, CacheDrillLevel,
};
use crate::theme::{
    action_btn, agent_short_name, brand_mark, card_surface, ease_out_expo, is_dark_mode, pal,
    pill, status_dot, BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, MONO_FONT,
};

const CANVAS_H: f32 = 282.0;
const CANVAS_H_COMPACT: f32 = 254.0;
const DEMO_PHASE: f32 = 0.58;

const TOP_AGENTS: [&str; 5] = ["claude", "codex", "antigravity", "opencode", "dsh"];

#[derive(Clone)]
struct AgentNode {
    id: &'static str,
    label: &'static str,
    detected: bool,
    wired: bool,
    session_id: String,
    calls_7d: i64,
    is_active: bool,
}

#[derive(Clone)]
struct L2SourceSlice {
    weight: f32,
    color: u32,
}

#[derive(Clone)]
struct ActiveSignal {
    agent_idx: usize,
    /// 0 = L0, 1 = L1, 2 = L2
    tier_idx: usize,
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
    l0_budget: i64,
    l0_ratio: f32,
    l1_decisions: usize,
    l1_pitfalls: usize,
    l1_rules_native: usize,
    l1_total: usize,
    l2_sessions: i64,
    l2_events: i64,
    l2_active_sources: usize,
    l2_slices: Vec<L2SourceSlice>,
    signal: Option<ActiveSignal>,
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
    let active_ev: Option<&CacheEventRecord> = app
        .route_focus_event_id
        .and_then(|fid| filtered_events.iter().copied().find(|e| e.id == fid))
        .or_else(|| {
            scrub_bucket
                .and_then(|(_, b)| b.latest_event_id)
                .and_then(|lid| filtered_events.iter().copied().find(|e| e.id == lid))
        })
        .or_else(|| filtered_events.first().copied());

    let model = build_flow_model(app, active_l0_all, active_l1_all, active_ev);
    let animate_live = app.route_replay_enabled && !app.is_demo_mode;
    let canvas_h = if compact { CANVAS_H_COMPACT } else { CANVAS_H };
    let layout = StageLayout::new(compact);

    let active_summary = match active_ev {
        Some(ev) => {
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
                format!("写入 {}", cache_tier_label(&ev.tier))
            } else if ev.hit {
                format!("{} 命中", cache_tier_label(&ev.tier))
            } else {
                format!("{} 未命中", cache_tier_label(&ev.tier))
            };
            format!("{}{ctx_part} {arrow} {tier_part}", agent_short_name(&ev.agent))
        }
        None => format!(
            "L0 {} 简报 · L1 {} 索引 · L2 {} 会话待命",
            model.l0_count,
            model.l1_total,
            format_int_commas(model.l2_sessions)
        ),
    };

    let status_badge = if let Some((_, b)) = scrub_bucket {
        pill(format!("回放 {}", b.hour_label), PillTone::Accent)
    } else if active_ev.is_some() {
        pill("实时监听", PillTone::Ok)
    } else {
        pill("待命监听", PillTone::Neutral)
    };

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .flex_wrap()
        .child(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .flex_shrink_0()
                        .child("实时记忆流转"),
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
                .gap(px(4.))
                .when(scrub_bucket.is_some(), |el| {
                    el.child(action_btn(
                        "rc-back-live-top",
                        "回到实时",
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
                    "打开记忆缓存",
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
                    active_ev.filter(|e| !e.session_id.is_empty()).cloned(),
                    |el, ev| {
                        el.child(action_btn(
                            "rc-open-session",
                            "查看会话",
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
                        "暂停动效"
                    } else {
                        "播放动效"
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

    // Base architectural canvas: curved bidirectional conduits, Hub budget ring, L2->L1->L0 consolidation conduits
    let base_model = model.clone();
    let static_canvas = canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _cx| {
            paint_gateway_architecture(bounds, &base_model, layout, window);
        },
    )
    .absolute()
    .inset_0();

    // Animated focal optical pulse + Hub concentric ripple + quiet L2->L1->L0 consolidation shimmer
    let anim_model = model.clone();
    let pulse_layer: AnyElement = if animate_live {
        div()
            .absolute()
            .inset_0()
            .with_animation(
                SharedString::from(format!(
                    "gateway-flow-pulse-{}-{}",
                    active_ev.map(|e| e.id).unwrap_or(0),
                    app.route_replay_enabled
                )),
                Animation::new(Duration::from_millis(2600))
                    .repeat()
                    .with_easing(linear),
                move |el, phase| {
                    let m = anim_model.clone();
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_gateway_pulses(bounds, &m, layout, phase, true, window);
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
                paint_gateway_pulses(bounds, &anim_model, layout, DEMO_PHASE, false, window);
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    };

    // Row 1 (Top): 5 restrained, crisp Coding Agent terminals
    let top_row = render_top_agents_row(&model, layout, compact, cx);

    // Row 2 (Center): Frosted architectural M Hub medallion + quiet live directional status pill
    let center_row = render_center_hub_row(&model, layout, compact);

    // Row 3 (Bottom): 3 Side-by-Side Structured Cache Chambers (L0 | L1 | L2)
    let bottom_row = render_bottom_chambers_row(&model, layout, compact, cx);

    let stage = div()
        .relative()
        .w_full()
        .h(px(canvas_h))
        .rounded(px(10.))
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .overflow_hidden()
        .child(static_canvas)
        .child(pulse_layer)
        .child(top_row)
        .child(center_row)
        .child(bottom_row);

    let scrubber = render_24h_scrubber(hourly, scrub_bucket, cx);
    let ticker = render_recent_ticker(&filtered_events, active_ev, scrub_bucket, cx);

    card_surface()
        .w_full()
        .p(px(14.))
        .gap(px(10.))
        .child(header)
        .child(stage)
        .child(scrubber)
        .child(ticker)
}

// ---------------------------------------------------------------------------
// Stage Sub-Rows (Row 1 Agents / Row 2 Center M Hub / Row 3 Cache Chambers)
// ---------------------------------------------------------------------------

fn render_top_agents_row(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let active_sig_color = model
        .signal
        .as_ref()
        .map(|s| if s.hit || s.is_write { s.color } else { p.dot_idle })
        .unwrap_or(p.indigo);

    let mut row = h_flex()
        .absolute()
        .top(px(layout.top_pad))
        .left(px(layout.pad_x))
        .right(px(layout.pad_x))
        .h(px(layout.agent_h))
        .items_center()
        .gap(px(layout.agent_gap));

    for (idx, ag) in model.agents.iter().enumerate() {
        let dot_col = if ag.is_active {
            active_sig_color
        } else if ag.wired {
            p.ok_dot
        } else if ag.detected {
            p.border_strong
        } else {
            p.dot_idle
        };

        let status_label = if ag.is_active {
            "活跃".to_string()
        } else if ag.wired {
            if ag.calls_7d > 0 {
                format!("{} 次", ag.calls_7d)
            } else {
                "已接入".to_string()
            }
        } else if ag.detected {
            "已检测".to_string()
        } else {
            "未安装".to_string()
        };

        let sid_jump = ag.session_id.clone();
        let can_jump = (ag.wired || ag.is_active) && !sid_jump.is_empty();

        row = row.child(
            div()
                .id(SharedString::from(format!("rc-agent-{idx}")))
                .flex_1()
                .min_w_0()
                .h_full()
                .px(px(if compact { 7. } else { 10. }))
                .rounded(px(8.))
                .bg(rgb(if ag.is_active {
                    p.indigo_wash
                } else {
                    p.bg_card
                }))
                .border_1()
                .border_color(rgb(if ag.is_active {
                    p.border_selected
                } else if ag.wired {
                    p.border
                } else {
                    p.border_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(5.))
                .when(can_jump, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(rgb(pal().bg_hover)))
                        .active(|s| s.bg(rgb(pal().bg_selected)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_session_event(sid_jump.clone(), None, cx);
                        }))
                })
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(5.))
                        .child(status_dot(dot_col))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(if ag.is_active || ag.wired {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(rgb(if ag.is_active || ag.wired {
                                    p.ink_focal
                                } else if ag.detected {
                                    p.ink_2
                                } else {
                                    p.ink_muted
                                }))
                                .child(ag.label),
                        ),
                )
                .when(!compact, |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(if ag.is_active {
                                p.indigo_active
                            } else if ag.wired {
                                p.ok
                            } else {
                                p.ink_muted
                            }))
                            .child(status_label),
                    )
                }),
        );
    }

    row
}

fn render_center_hub_row(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
) -> impl IntoElement {
    let p = pal();
    let medallion_d = layout.medallion_r * 2.0;
    let row_top = layout.hub_y - layout.medallion_r;

    let (dot_col, pill_fg, pill_bg, pill_border, pill_text) = match model.signal.as_ref() {
        Some(sig) if sig.is_write || sig.hit => (
            sig.color,
            p.ink_focal,
            p.bg_card,
            p.border_selected,
            sig.pill_text.clone(),
        ),
        Some(sig) => (
            p.dot_idle,
            p.ink_2,
            p.bg_card,
            p.border,
            sig.pill_text.clone(),
        ),
        None => (
            p.dot_idle,
            p.ink_muted,
            p.bg_card,
            p.border_soft,
            "本地网关待命".to_string(),
        ),
    };

    h_flex()
        .absolute()
        .top(px(row_top))
        .left(px(layout.pad_x))
        .right(px(layout.pad_x))
        .h(px(medallion_d))
        .items_center()
        // Left flex spacer balances right status pill so the M medallion sits at exact 50% X
        .child(div().flex_1().min_w_0())
        // Center frosted architectural medallion holding brand_mark(38.0)
        .child(
            div()
                .size(px(medallion_d))
                .rounded_full()
                .flex_shrink_0()
                .bg(rgb(p.bg_card))
                .border_1()
                .border_color(rgb(if model.signal.is_some() {
                    p.border_selected
                } else {
                    p.border
                }))
                .flex()
                .items_center()
                .justify_center()
                .child(brand_mark(38.0)),
        )
        // Right column: quiet directional status pill right next to the medallion
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(if compact { 20. } else { 24. }))
                .flex()
                .items_center()
                .justify_start()
                .child(
                    h_flex()
                        .max_w_full()
                        .items_center()
                        .gap(px(6.))
                        .px(px(9.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(rgb(pill_bg))
                        .border_1()
                        .border_color(rgb(pill_border))
                        .child(status_dot(dot_col))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(pill_fg))
                                .child(pill_text),
                        ),
                ),
        )
}

fn render_bottom_chambers_row(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let active_tier = model.signal.as_ref().map(|s| s.tier_idx);
    let pad_x = if compact { 9.0 } else { 11.0 };
    let pad_y = if compact { 8.0 } else { 10.0 };

    // --- Left Chamber: L0 热缓存 (Indigo) ---
    let l0_active = active_tier == Some(0);
    let l0_pct = (model.l0_ratio * 100.0).round() as u32;
    let l0_fill_ratio = if model.l0_count > 0 {
        model.l0_ratio.clamp(0.04, 1.0)
    } else {
        0.0
    };
    let l0_card = div()
        .id("rc-chamber-l0")
        .flex_1()
        .min_w_0()
        .h_full()
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(9.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(if l0_active { p.indigo } else { p.border_soft }))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().indigo_border)))
        .active(|s| s.bg(rgb(pal().indigo_wash)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.set_view(ActiveView::Project);
            this.set_cache_drill(CacheDrillLevel::L0, cx);
        }))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(5.))
                        .child(status_dot(p.indigo))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child("L0 热缓存"),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if l0_active { p.indigo_active } else { p.ink_2 }))
                        .child(format!("{} 简报", model.l0_count)),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(rgb(p.bg_well))
                .overflow_hidden()
                .when(l0_fill_ratio > 0.0, |el| {
                    el.child(
                        div()
                            .h_full()
                            .w(relative(l0_fill_ratio))
                            .rounded_full()
                            .bg(rgb(p.indigo)),
                    )
                }),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(p.ink_muted))
                .child(format!(
                    "~{} / {} tok ({l0_pct}%)",
                    format_int_commas(model.l0_tokens),
                    format_int_commas(model.l0_budget)
                )),
        );

    // --- Center Chamber: L1 记忆索引 (Teal) ---
    let l1_active = active_tier == Some(1);
    let l1_sum = (model.l1_decisions + model.l1_pitfalls + model.l1_rules_native).max(0);
    let mut l1_bar = h_flex()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(rgb(p.bg_well))
        .gap(px(2.))
        .overflow_hidden();
    if l1_sum > 0 {
        let segs = [
            (model.l1_decisions, p.indigo),
            (model.l1_pitfalls, p.ochre),
            (model.l1_rules_native, p.teal),
        ];
        for (cnt, col) in segs {
            if cnt > 0 {
                let frac = cnt as f32 / l1_sum as f32;
                l1_bar = l1_bar.child(
                    div()
                        .h_full()
                        .w(relative(frac))
                        .min_w(px(4.))
                        .rounded_full()
                        .bg(rgb(col)),
                );
            }
        }
    }
    let l1_meta = if compact {
        format!(
            "决策 {} · 避坑 {} · 规则 {}",
            model.l1_decisions, model.l1_pitfalls, model.l1_rules_native
        )
    } else {
        format!(
            "决策 {} · 避坑 {} · 规则与原生 {}",
            model.l1_decisions, model.l1_pitfalls, model.l1_rules_native
        )
    };
    let l1_card = div()
        .id("rc-chamber-l1")
        .flex_1()
        .min_w_0()
        .h_full()
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(9.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(if l1_active { p.teal } else { p.border_soft }))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().teal_border)))
        .active(|s| s.bg(rgb(pal().teal_soft)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.set_view(ActiveView::Project);
            this.set_cache_drill(CacheDrillLevel::L1, cx);
        }))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(5.))
                        .child(status_dot(p.teal))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child("L1 记忆索引"),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if l1_active { p.teal } else { p.ink_2 }))
                        .child(format!("{} 条", format_int_commas(model.l1_total as i64))),
                ),
        )
        .child(l1_bar)
        .child(
            div()
                .w_full()
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(p.ink_muted))
                .child(l1_meta),
        );

    // --- Right Chamber: L2 会话归档 (Ochre/Slate) ---
    let l2_active = active_tier == Some(2);
    let l2_weight_sum: f32 = model.l2_slices.iter().map(|s| s.weight).sum();
    let mut l2_bar = h_flex()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(rgb(p.bg_well))
        .gap(px(2.))
        .overflow_hidden();
    if l2_weight_sum > 0.0 {
        for slice in &model.l2_slices {
            if slice.weight > 0.0 {
                let frac = slice.weight / l2_weight_sum;
                l2_bar = l2_bar.child(
                    div()
                        .h_full()
                        .w(relative(frac))
                        .min_w(px(4.))
                        .rounded_full()
                        .bg(rgb(slice.color)),
                );
            }
        }
    }
    let l2_card = div()
        .id("rc-chamber-l2")
        .flex_1()
        .min_w_0()
        .h_full()
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(9.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(if l2_active { p.ochre } else { p.border_soft }))
        .cursor_pointer()
        .hover(|s| {
            s.bg(rgb(pal().bg_hover))
                .border_color(rgb(pal().ochre_border))
        })
        .active(|s| s.bg(rgb(pal().ochre_soft)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.set_view(ActiveView::Project);
            this.set_cache_drill(CacheDrillLevel::L2, cx);
        }))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(5.))
                        .child(status_dot(p.ochre))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child("L2 会话归档"),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if l2_active { p.ochre } else { p.ink_2 }))
                        .child(format!("{} 来源", model.l2_active_sources)),
                ),
        )
        .child(l2_bar)
        .child(
            div()
                .w_full()
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(p.ink_muted))
                .child(format!(
                    "{} 会话 · {} 事件",
                    format_int_commas(model.l2_sessions),
                    format_compact_count(model.l2_events)
                )),
        );

    h_flex()
        .absolute()
        .bottom(px(layout.bot_pad))
        .left(px(layout.pad_x))
        .right(px(layout.pad_x))
        .h(px(layout.chamber_h))
        .items_stretch()
        .gap(px(layout.chamber_gap))
        .child(l0_card)
        .child(l1_card)
        .child(l2_card)
}

// ---------------------------------------------------------------------------
// Data Model Builder
// ---------------------------------------------------------------------------

fn build_flow_model(
    app: &MemoryRecallApp,
    active_l0_all: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    active_ev: Option<&CacheEventRecord>,
) -> FlowModel {
    let p = pal();
    let active_agent_norm = active_ev
        .map(|e| normalize_agent_id(&e.agent))
        .unwrap_or("");

    let agents: Vec<AgentNode> = TOP_AGENTS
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
            let session_id = app
                .snapshot
                .sessions
                .iter()
                .find(|s| normalize_agent_id(&s.source) == id && !s.is_private)
                .map(|s| s.session_id.clone())
                .unwrap_or_default();
            AgentNode {
                id,
                label: short_agent_terminal_label(id),
                detected,
                wired,
                session_id,
                calls_7d,
                is_active: active_agent_norm == id,
            }
        })
        .collect();

    let l0_tokens: i64 = active_l0_all.iter().map(|m| m.token_estimate.max(0)).sum();
    let l0_budget = (app.snapshot.config.ui.context_token_budget.max(400)) as i64;
    let l0_ratio = (l0_tokens as f32 / l0_budget as f32).clamp(0.0, 1.0);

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

    // Top 5 L2 sources sorted by weight for the proportional micro-bar strip
    let mut sorted_sources: Vec<(&str, f32)> = app
        .snapshot
        .overview
        .sources
        .iter()
        .map(|s| (s.source.as_str(), s.event_count.max(s.session_count).max(0) as f32))
        .filter(|(_, w)| *w > 0.0)
        .collect();
    sorted_sources.sort_by(|a, b| b.1.total_cmp(&a.1));
    let l2_active_sources = sorted_sources.len();
    let l2_slices: Vec<L2SourceSlice> = sorted_sources
        .into_iter()
        .take(5)
        .enumerate()
        .map(|(idx, (_, weight))| L2SourceSlice {
            weight,
            color: p.bar_palette[idx % p.bar_palette.len()],
        })
        .collect();

    let signal = active_ev.map(|ev| {
        let norm_ag = normalize_agent_id(&ev.agent);
        let agent_idx = agents
            .iter()
            .position(|a| a.id == norm_ag)
            .unwrap_or(0);
        let tier_idx = match ev.tier.to_ascii_lowercase().as_str() {
            "l0" => 0,
            "l1" => 1,
            _ => 2,
        };
        let is_write = ev.operation == "write" || ev.operation == "sync";
        let color = match tier_idx {
            0 => p.indigo,
            1 => p.teal,
            _ => p.ochre,
        };
        let pill_text = if is_write {
            format!(
                "→ 写入 {} · +{}",
                cache_tier_label(&ev.tier),
                ev.items_returned.max(1)
            )
        } else if ev.hit {
            if ev.tokens_served > 0 {
                format!("← 召回命中 · {} tok", format_int_commas(ev.tokens_served))
            } else {
                format!(
                    "← {} 命中 · {} 条",
                    cache_tier_label(&ev.tier),
                    ev.items_returned.max(1)
                )
            }
        } else {
            format!("← {} 未命中", cache_tier_label(&ev.tier))
        };

        ActiveSignal {
            agent_idx,
            tier_idx,
            is_write,
            hit: ev.hit,
            color,
            pill_text,
        }
    });

    FlowModel {
        agents,
        l0_count: active_l0_all.len(),
        l0_tokens,
        l0_budget,
        l0_ratio,
        l1_decisions,
        l1_pitfalls,
        l1_rules_native,
        l1_total,
        l2_sessions: app.snapshot.overview.total_sessions,
        l2_events: app.snapshot.overview.total_events,
        l2_active_sources,
        l2_slices,
        signal,
    }
}

fn normalize_agent_id(agent: &str) -> &str {
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => "claude",
        "codex" | "codex-cli" => "codex",
        "antigravity" | "agy" | "orca" => "antigravity",
        "opencode" => "opencode",
        "dsh" => "dsh",
        _ => "",
    }
}

fn short_agent_terminal_label(agent: &str) -> &'static str {
    match agent {
        "claude" => "Claude",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "opencode" => "OpenCode",
        "dsh" => "DSH",
        _ => "Agent",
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

// ---------------------------------------------------------------------------
// Coordinated Stage Geometry & Vector GPU Painting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct StageLayout {
    pad_x: f32,
    top_pad: f32,
    bot_pad: f32,
    agent_h: f32,
    agent_gap: f32,
    hub_y: f32,
    medallion_r: f32,
    ring_r: f32,
    chamber_h: f32,
    chamber_gap: f32,
}

impl StageLayout {
    const fn new(compact: bool) -> Self {
        if compact {
            Self {
                pad_x: 12.0,
                top_pad: 8.0,
                bot_pad: 8.0,
                agent_h: 28.0,
                agent_gap: 6.0,
                hub_y: 101.0,
                medallion_r: 27.0,
                ring_r: 30.5,
                chamber_h: 80.0,
                chamber_gap: 22.0,
            }
        } else {
            Self {
                pad_x: 14.0,
                top_pad: 10.0,
                bot_pad: 10.0,
                agent_h: 32.0,
                agent_gap: 8.0,
                hub_y: 114.0,
                medallion_r: 29.0,
                ring_r: 33.0,
                chamber_h: 88.0,
                chamber_gap: 28.0,
            }
        }
    }
}

struct StageGeom {
    ox: f32,
    w: f32,
    cx: f32,
    agent_y: f32,
    hub_y: f32,
    ring_r: f32,
    chamber_y: f32,
    chamber_mid_y: f32,
    layout: StageLayout,
}

impl StageGeom {
    fn from_bounds(bounds: Bounds<Pixels>, layout: StageLayout) -> Self {
        let ox = bounds.origin.x.as_f32();
        let oy = bounds.origin.y.as_f32();
        let w = bounds.size.width.as_f32().max(260.0);
        let h = bounds.size.height.as_f32().max(220.0);
        let chamber_y = oy + h - layout.bot_pad - layout.chamber_h;
        Self {
            ox,
            w,
            cx: ox + w * 0.5,
            agent_y: oy + layout.top_pad + layout.agent_h,
            hub_y: oy + layout.hub_y,
            ring_r: layout.ring_r,
            chamber_y,
            chamber_mid_y: chamber_y + layout.chamber_h * 0.5,
            layout,
        }
    }

    fn agent_x(&self, idx: usize, count: usize) -> f32 {
        let n = count.max(1);
        let gap = self.layout.agent_gap;
        let pad = self.layout.pad_x;
        let card_w = ((self.w - pad * 2.0 - gap * (n - 1) as f32) / n as f32).max(20.0);
        self.ox + pad + card_w * 0.5 + idx as f32 * (card_w + gap)
    }

    fn chamber_w(&self) -> f32 {
        ((self.w - self.layout.pad_x * 2.0 - self.layout.chamber_gap * 2.0) / 3.0).max(40.0)
    }

    fn chamber_x(&self, tier_idx: usize) -> f32 {
        let cw = self.chamber_w();
        self.ox
            + self.layout.pad_x
            + cw * 0.5
            + tier_idx as f32 * (cw + self.layout.chamber_gap)
    }

    /// Horizontal consolidation gap `(right_start_x, left_end_x)` for `L2→L1` (gap 0) or `L1→L0` (gap 1).
    fn consolidation_gap(&self, gap_idx: usize) -> (f32, f32) {
        let cw = self.chamber_w();
        let g = self.layout.chamber_gap;
        let left_base = self.ox + self.layout.pad_x;
        match gap_idx {
            // L2 left edge -> L1 right edge
            0 => (left_base + cw * 2.0 + g * 2.0, left_base + cw * 2.0 + g),
            // L1 left edge -> L0 right edge
            _ => (left_base + cw + g, left_base + cw),
        }
    }

    fn hub_top_port(&self, agent_idx: usize) -> (f32, f32) {
        let angle = (agent_idx as f32 - 2.0) * 0.22;
        (
            self.cx + self.ring_r * angle.sin(),
            self.hub_y - self.ring_r * angle.cos(),
        )
    }

    fn hub_bot_port(&self, tier_idx: usize) -> (f32, f32) {
        let angle = (tier_idx as f32 - 1.0) * 0.36;
        (
            self.cx + self.ring_r * angle.sin(),
            self.hub_y + self.ring_r * angle.cos(),
        )
    }

    fn top_conduit(&self, agent_idx: usize, count: usize) -> CubicCurve {
        let p0 = (self.agent_x(agent_idx, count), self.agent_y);
        let p3 = self.hub_top_port(agent_idx);
        let dy = p3.1 - p0.1;
        CubicCurve {
            p0,
            c1: (p0.0, p0.1 + dy * 0.54),
            c2: (p3.0, p3.1 - dy * 0.46),
            p3,
        }
    }

    fn bot_conduit(&self, tier_idx: usize) -> CubicCurve {
        let p0 = self.hub_bot_port(tier_idx);
        let p3 = (self.chamber_x(tier_idx), self.chamber_y);
        let dy = p3.1 - p0.1;
        CubicCurve {
            p0,
            c1: (p0.0, p0.1 + dy * 0.46),
            c2: (p3.0, p3.1 - dy * 0.54),
            p3,
        }
    }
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
        let x = u2 * u * self.p0.0
            + 3.0 * u2 * t * self.c1.0
            + 3.0 * u * t2 * self.c2.0
            + t2 * t * self.p3.0;
        let y = u2 * u * self.p0.1
            + 3.0 * u2 * t * self.c1.1
            + 3.0 * u * t2 * self.c2.1
            + t2 * t * self.p3.1;
        (x, y)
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
    const START: f32 = 0.45;
    const END: f32 = 0.85;
    if phase >= START && phase <= END {
        Some(((phase - START) / (END - START)).clamp(0.0, 1.0))
    } else {
        None
    }
}

fn paint_cubic_stroke(window: &mut Window, curve: CubicCurve, width: f32, color: Hsla) {
    const SEGMENTS: usize = 24;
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

fn paint_anchor_dot(window: &mut Window, pos: (f32, f32), radius: f32, color: Hsla) {
    window.paint_quad(
        fill(
            Bounds::centered_at(
                point(px(pos.0), px(pos.1)),
                size(px(radius * 2.0), px(radius * 2.0)),
            ),
            color,
        )
        .corner_radii(px(radius)),
    );
}

fn paint_gateway_architecture(
    bounds: Bounds<Pixels>,
    model: &FlowModel,
    layout: StageLayout,
    window: &mut Window,
) {
    let g = StageGeom::from_bounds(bounds, layout);
    let p = pal();
    let dark = is_dark_mode();

    let active_agent_idx = model.signal.as_ref().map(|s| s.agent_idx);
    let active_tier_idx = model.signal.as_ref().map(|s| s.tier_idx);
    let active_color = model
        .signal
        .as_ref()
        .map(|s| if s.hit || s.is_write { s.color } else { p.dot_idle })
        .unwrap_or(p.indigo);

    // 1. Curved Bezier conduits: Top 5 Agents <-> Center M Hub
    let rest_stroke = Hsla {
        a: if dark { 0.34 } else { 0.46 },
        ..Hsla::from(rgb(p.border))
    };
    let wired_stroke = Hsla {
        a: if dark { 0.46 } else { 0.48 },
        ..Hsla::from(rgb(p.border_strong))
    };
    for (i, ag) in model.agents.iter().enumerate() {
        let curve = g.top_conduit(i, model.agents.len());
        let is_active = active_agent_idx == Some(i);
        let (width, col) = if is_active {
            (
                1.9,
                Hsla {
                    a: if dark { 0.86 } else { 0.78 },
                    ..Hsla::from(rgb(active_color))
                },
            )
        } else if ag.wired {
            (1.25, wired_stroke)
        } else {
            (1.0, rest_stroke)
        };
        paint_cubic_stroke(window, curve, width, col);
        if is_active {
            paint_anchor_dot(window, curve.p0, 2.5, col);
            paint_anchor_dot(window, curve.p3, 2.3, col);
        } else if ag.wired {
            paint_anchor_dot(window, curve.p3, 1.8, wired_stroke);
        }
    }

    // 2. Curved semantic Bezier conduits: Center M Hub <-> 3 Bottom Cache Chambers (L0 / L1 / L2)
    let tier_colors = [p.indigo, p.teal, p.ochre];
    for (tier_idx, &tier_hex) in tier_colors.iter().enumerate() {
        let curve = g.bot_conduit(tier_idx);
        let is_active = active_tier_idx == Some(tier_idx);
        let (width, col) = if is_active {
            (
                1.9,
                Hsla {
                    a: if dark { 0.88 } else { 0.80 },
                    ..Hsla::from(rgb(active_color))
                },
            )
        } else {
            (
                1.2,
                Hsla {
                    a: if dark { 0.30 } else { 0.28 },
                    ..Hsla::from(rgb(tier_hex))
                },
            )
        };
        paint_cubic_stroke(window, curve, width, col);
        if is_active {
            paint_anchor_dot(window, curve.p0, 2.3, col);
            paint_anchor_dot(window, curve.p3, 2.5, col);
        } else {
            paint_anchor_dot(window, curve.p0, 1.8, col);
        }
    }

    // 3. Center Hub architectural halo + thin L0 token-budget ring arc
    let indigo = Hsla::from(rgb(p.indigo));
    window.paint_quad(
        fill(
            Bounds::centered_at(
                point(px(g.cx), px(g.hub_y)),
                size(px(g.ring_r * 2.45), px(g.ring_r * 2.45)),
            ),
            Hsla {
                a: if dark { 0.10 } else { 0.06 },
                ..indigo
            },
        )
        .corner_radii(px(g.ring_r * 1.225)),
    );
    // Subtle full ring track
    window.paint_quad(
        outline(
            Bounds::centered_at(
                point(px(g.cx), px(g.hub_y)),
                size(px(g.ring_r * 2.0), px(g.ring_r * 2.0)),
            ),
            Hsla {
                a: if dark { 0.28 } else { 0.24 },
                ..Hsla::from(rgb(p.border_strong))
            },
            BorderStyle::Solid,
        )
        .corner_radii(px(g.ring_r))
        .border_widths(px(1.6)),
    );
    // Proportional L0 budget arc clockwise from 12 o'clock
    if model.l0_count > 0 || model.l0_ratio > 0.0 {
        let arc_steps = 36usize;
        let ratio = model.l0_ratio.clamp(0.05, 1.0);
        let fill_steps = (ratio * arc_steps as f32).round().max(2.0) as usize;
        let mut pb = PathBuilder::stroke(px(2.1));
        for s in 0..=fill_steps {
            let ang = -std::f32::consts::FRAC_PI_2
                + (s as f32 / arc_steps as f32) * std::f32::consts::TAU;
            let pt = point(
                px(g.cx + g.ring_r * ang.cos()),
                px(g.hub_y + g.ring_r * ang.sin()),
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
                    a: if dark { 0.88 } else { 0.82 },
                    ..indigo
                },
            );
        }
    }

    // 4. Horizontal consolidation conduits between Bottom Chambers (L2 -> L1 -> L0) + left chevrons
    let cons_col = Hsla {
        a: if dark { 0.44 } else { 0.50 },
        ..Hsla::from(rgb(p.border_strong))
    };
    let chev_col = Hsla {
        a: if dark { 0.62 } else { 0.65 },
        ..Hsla::from(rgb(p.ink_muted))
    };
    for gap_idx in 0..2 {
        let (x_right, x_left) = g.consolidation_gap(gap_idx);
        let y = g.chamber_mid_y;
        let mut line = PathBuilder::stroke(px(1.15));
        line.move_to(point(px(x_right - 2.0), px(y)));
        line.line_to(point(px(x_left + 2.0), px(y)));
        if let Ok(path) = line.build() {
            window.paint_path(path, cons_col);
        }
        // Crisp right-to-left vector chevron (`←`) centered in the gap
        let mid_x = (x_right + x_left) * 0.5;
        let mut chev = PathBuilder::stroke(px(1.3));
        chev.move_to(point(px(mid_x + 2.5), px(y - 3.2)));
        chev.line_to(point(px(mid_x - 1.5), px(y)));
        chev.line_to(point(px(mid_x + 2.5), px(y + 3.2)));
        if let Ok(path) = chev.build() {
            window.paint_path(path, chev_col);
        }
    }
}

fn paint_gateway_pulses(
    bounds: Bounds<Pixels>,
    model: &FlowModel,
    layout: StageLayout,
    phase: f32,
    animate_live: bool,
    window: &mut Window,
) {
    let g = StageGeom::from_bounds(bounds, layout);
    let p = pal();
    let t = phase.clamp(0.0, 1.0);

    // 1. Quiet background consolidation shimmer dot gliding right-to-left (L2 -> L1 -> L0)
    // Only shown when live animation is active to preserve calm stillness in paused/demo mode.
    if animate_live {
        let (gap_idx, local_t) = if t < 0.44 {
            (Some(0usize), t / 0.44)
        } else if (0.50..0.94).contains(&t) {
            (Some(1usize), (t - 0.50) / 0.44)
        } else {
            (None, 0.0)
        };
        if let Some(gi) = gap_idx {
            let (x_right, x_left) = g.consolidation_gap(gi);
            let eased = ease_in_out_cubic(local_t);
            let x = x_right - 2.0 + (x_left + 2.0 - (x_right - 2.0)) * eased;
            let y = g.chamber_mid_y;
            let fade = (local_t * std::f32::consts::PI).sin().max(0.0);
            let col = if gi == 0 { p.teal } else { p.indigo };
            paint_anchor_dot(
                window,
                (x, y),
                4.2,
                Hsla {
                    a: fade * 0.22,
                    ..Hsla::from(rgb(col))
                },
            );
            paint_anchor_dot(
                window,
                (x, y),
                2.0,
                Hsla {
                    a: fade * 0.72,
                    ..Hsla::from(rgb(col))
                },
            );
        }
    }

    // 2. Active bidirectional focal optical pulse & synced Center Hub concentric ripple
    if let Some(sig) = model.signal.as_ref() {
        let accent = Hsla::from(rgb(if sig.hit || sig.is_write {
            sig.color
        } else {
            p.dot_idle
        }));

        // Synced concentric ripple wave expanding from Center M Hub at phase ≈ 0.45..0.85
        if let Some(rt) = hub_ripple_progress(t) {
            let spread = ease_out_expo(rt);
            let r1 = g.ring_r + spread * 13.5;
            let a1 = (1.0 - rt).powi(2) * 0.44;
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
                .border_widths(px(1.6)),
            );
            if rt > 0.12 {
                let rt2 = ((rt - 0.12) / 0.88).clamp(0.0, 1.0);
                let r2 = g.ring_r + ease_out_expo(rt2) * 9.5;
                let a2 = (1.0 - rt2).powi(2) * 0.24;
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
                    .border_widths(px(1.1)),
                );
            }
        }

        // Two-leg path through the Center M Hub:
        // - Read/Hit (!is_write): Bottom Chamber -> Hub -> Top Agent
        // - Write/Sync (is_write): Top Agent -> Hub -> Bottom Chamber
        let top_c = g.top_conduit(sig.agent_idx, model.agents.len());
        let bot_c = g.bot_conduit(sig.tier_idx);
        let (leg1, leg2) = if sig.is_write {
            (top_c, bot_c)
        } else {
            (bot_c.reversed(), top_c.reversed())
        };

        let eval_journey = |u: f32| -> (f32, f32) {
            let u = u.clamp(0.0, 1.0);
            if u < 0.5 {
                leg1.eval(u * 2.0)
            } else {
                leg2.eval((u - 0.5) * 2.0)
            }
        };

        // Travel window: 0.06..0.90 with smooth cubic ease-in-out
        if (0.06..=0.92).contains(&t) {
            let raw_travel = ((t - 0.06) / 0.84).clamp(0.0, 1.0);
            let u_head = ease_in_out_cubic(raw_travel);
            let edge_fade = (raw_travel / 0.08).min(1.0) * ((1.0 - raw_travel) / 0.10).min(1.0);
            let hub_transit = ((u_head - 0.5).abs() / 0.055).clamp(0.0, 1.0);
            let head_fade = edge_fade * hub_transit;

            // Tapered optical trail
            const STEPS: usize = 10;
            for i in 0..STEPS {
                let s0 = (raw_travel - i as f32 * 0.016).max(0.0);
                let s1 = (raw_travel - (i + 1) as f32 * 0.016).max(0.0);
                if (s0 - s1).abs() < 1e-4 {
                    continue;
                }
                let u0 = ease_in_out_cubic(s0);
                let u1 = ease_in_out_cubic(s1);
                // Do not draw a straight line jumping across the opaque M medallion interior
                if (u0 < 0.5 && u1 > 0.5) || (u0 > 0.5 && u1 < 0.5) {
                    continue;
                }
                let seg_transit = ((u0 - 0.5).abs() / 0.045).clamp(0.0, 1.0)
                    * ((u1 - 0.5).abs() / 0.045).clamp(0.0, 1.0);
                let p0 = eval_journey(u0);
                let p1 = eval_journey(u1);
                let frac = 1.0 - i as f32 / STEPS as f32;
                let mut pb = PathBuilder::stroke(px(1.0 + frac * 2.3));
                pb.move_to(point(px(p0.0), px(p0.1)));
                pb.line_to(point(px(p1.0), px(p1.1)));
                if let Ok(path) = pb.build() {
                    window.paint_path(
                        path,
                        Hsla {
                            a: (0.08 + frac * 0.66) * edge_fade * seg_transit,
                            ..accent
                        },
                    );
                }
            }

            // Luminous optical pulse bead
            if head_fade > 0.02 {
                let head = eval_journey(u_head);
                paint_anchor_dot(
                    window,
                    head,
                    9.0,
                    Hsla {
                        a: 0.22 * head_fade,
                        ..accent
                    },
                );
                paint_anchor_dot(
                    window,
                    head,
                    4.3,
                    Hsla {
                        a: 0.96 * head_fade,
                        ..accent
                    },
                );
                paint_anchor_dot(
                    window,
                    head,
                    1.8,
                    Hsla {
                        a: 0.96 * head_fade,
                        ..Hsla::from(rgb(p.pulse_core))
                    },
                );
            }
        }
    } else if animate_live {
        // Idle state: calm architectural stillness with one gentle slow Hub halo breath
        let breath = (t * std::f32::consts::TAU).sin() * 0.5 + 0.5;
        let breath_r = g.ring_r + 1.5 + breath * 5.0;
        window.paint_quad(
            outline(
                Bounds::centered_at(
                    point(px(g.cx), px(g.hub_y)),
                    size(px(breath_r * 2.0), px(breath_r * 2.0)),
                ),
                Hsla {
                    a: (1.0 - breath) * 0.18,
                    ..Hsla::from(rgb(p.indigo))
                },
                BorderStyle::Solid,
            )
            .corner_radii(px(breath_r))
            .border_widths(px(1.2)),
        );
    }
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
    let max_activity = hourly
        .iter()
        .map(|b| b.read_calls + b.writes)
        .max()
        .unwrap_or(0)
        .max(1);

    let summary_text = if let Some((_, b)) = scrub_bucket {
        if b.read_calls == 0 && b.writes == 0 {
            format!("{} · 无读写事件", b.hour_label)
        } else {
            let ag = if b.top_agent.is_empty() {
                String::new()
            } else {
                format!(" · 主力 {}", agent_short_name(&b.top_agent))
            };
            format!(
                "{} · {} 读 / {} 命中 · {} 写{ag}",
                b.hour_label, b.read_calls, b.hits, b.writes
            )
        }
    } else {
        format!("近 24h 共 {total_24h_reads} 次读 · 点击时段回放")
    };

    let mut bars = h_flex().w_full().h(px(34.)).items_end().gap(px(3.));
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
            pal().indigo_border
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
                .px(px(1.))
                .pt(px(2.))
                .pb(px(1.))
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
        .child("现在");

    v_flex()
        .w_full()
        .gap(px(5.))
        .pt(px(6.))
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
                                .child("24h 命中时间轴"),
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
                        "回到实时",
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
        .pt(px(8.))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .gap(px(6.))
        .flex_wrap();

    if hop_items.is_empty() {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(if let Some((_, b)) = scrub_bucket {
                    format!(
                        "{} 时段暂无缓存流转记录 — 点击其他柱状条或「回到实时」。",
                        b.hour_label
                    )
                } else {
                    "接通任一 Agent 后，此处实时呈现 Agent 与三级缓存之间的读写同步轨迹。"
                        .to_string()
                }),
        );
    } else {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child(if let Some((_, b)) = scrub_bucket {
                    format!("{} 流转：", b.hour_label)
                } else {
                    "最近流转：".to_string()
                }),
        );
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
                    .px(px(8.))
                    .py(px(3.))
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
                    .gap(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.route_focus_event_id = Some(eid);
                        this.route_replay_enabled = true;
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
        ease_in_out_cubic, format_compact_count, format_int_commas, hub_ripple_progress,
        normalize_agent_id, CubicCurve,
    };

    #[test]
    fn number_and_compact_formatting() {
        assert_eq!(format_int_commas(0), "0");
        assert_eq!(format_int_commas(175), "175");
        assert_eq!(format_int_commas(1889), "1,889");
        assert_eq!(format_int_commas(4000), "4,000");
        assert_eq!(format_int_commas(1_234_567), "1,234,567");

        assert_eq!(format_compact_count(820), "820");
        assert_eq!(format_compact_count(47_910), "47.9k");
        assert_eq!(format_compact_count(120_400), "120k");
    }

    #[test]
    fn easing_and_hub_ripple_bounds() {
        assert!((ease_in_out_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert!((ease_in_out_cubic(1.0) - 1.0).abs() < 1e-6);

        assert!(hub_ripple_progress(0.40).is_none());
        assert!((hub_ripple_progress(0.45).unwrap() - 0.0).abs() < 1e-6);
        assert!((hub_ripple_progress(0.65).unwrap() - 0.5).abs() < 1e-6);
        assert!((hub_ripple_progress(0.85).unwrap() - 1.0).abs() < 1e-6);
        assert!(hub_ripple_progress(0.90).is_none());
    }

    #[test]
    fn agent_normalization_and_cubic_endpoints() {
        assert_eq!(normalize_agent_id("claude-code"), "claude");
        assert_eq!(normalize_agent_id("Codex-CLI"), "codex");
        assert_eq!(normalize_agent_id("agy"), "antigravity");
        assert_eq!(normalize_agent_id("dsh"), "dsh");
        assert_eq!(normalize_agent_id("unknown"), "");

        let c = CubicCurve {
            p0: (10.0, 20.0),
            c1: (10.0, 60.0),
            c2: (90.0, 60.0),
            p3: (90.0, 100.0),
        };
        assert_eq!(c.eval(0.0), (10.0, 20.0));
        assert_eq!(c.eval(1.0), (90.0, 100.0));
        let rev = c.reversed();
        assert_eq!(rev.eval(0.0), (90.0, 100.0));
        assert_eq!(rev.eval(1.0), (10.0, 20.0));
    }
}
