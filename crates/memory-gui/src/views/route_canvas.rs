//! Live Optical Relay Route Canvas for `实时总览`.
//!
//! Visualizes real-time traffic between coding agents (+ their active sessions),
//! the local Memory Recall gateway hub, and the L0 / L1 / L2 cache tiers using
//! GPU-painted Bezier tracks and a directional fiber-optic data pulse.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{truncate_chars, CacheEventRecord, HourlyCacheBucket, MemoryRecord};

use crate::app::MemoryRecallApp;
use crate::state::{cache_channel_label, cache_tier_label, short_hhmm};
use crate::theme::{
    action_btn, agent_short_name, brand_mark, card_surface, pal, pill, status_dot, BtnKind,
    PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT,
};

const CANVAS_H: f32 = 242.0;
const AGENT_BOX_W: f32 = 186.0;
const TIER_BOX_W: f32 = 148.0;
const NODE_PAD_X: f32 = 12.0;
const HUB_RADIUS: f32 = 24.0;
const DEMO_FLIGHT_T: f32 = 0.62;

#[derive(Clone)]
struct ActiveFlight {
    agent_idx: usize,
    tier_idx: usize,
    is_write: bool,
    hit: bool,
    color_hex: u32,
    badge_text: String,
    agent_count: usize,
    tier_count: usize,
}

#[derive(Clone)]
struct AgentSlot {
    agent_id: String,
    session_id: String,
    session_title: String,
    detected: bool,
    wired: bool,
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

    let agents = build_agent_slots(app, active_ev);
    let tier_counts = [
        (
            "l0",
            "L0 热缓存",
            format!(
                "{} 简报 · ~{} tok",
                active_l0_all.len(),
                active_l0_all.iter().map(|m| m.token_estimate).sum::<i64>()
            ),
            pal().indigo,
            pal().indigo_soft,
            pal().indigo_border,
        ),
        (
            "l1",
            "L1 索引卡",
            format!("{} 条生效", active_l1_all.len()),
            pal().teal,
            pal().teal_soft,
            pal().teal_border,
        ),
        (
            "l2",
            "L2 事件库",
            format!("{} 段会话", app.snapshot.overview.total_sessions),
            pal().ink_2,
            pal().bg_well,
            pal().border,
        ),
    ];

    let active_flight: Option<ActiveFlight> = active_ev.map(|ev| {
        let agent_idx = agents
            .iter()
            .position(|a| a.agent_id == ev.agent)
            .unwrap_or(0);
        let tier_idx = match ev.tier.as_str() {
            "l0" => 0,
            "l1" => 1,
            _ => 2,
        };
        let is_write = ev.operation == "write" || ev.operation == "sync";
        let color_hex = match tier_idx {
            0 => pal().indigo,
            1 => pal().teal,
            _ => pal().ink_2,
        };
        let badge_text = if is_write {
            if ev.items_returned > 0 {
                format!("写入 {} · +{}", cache_tier_label(&ev.tier), ev.items_returned)
            } else {
                format!("写入 {}", cache_tier_label(&ev.tier))
            }
        } else if ev.hit {
            if ev.tokens_served > 0 {
                format!("{} 命中 · {} tok", cache_tier_label(&ev.tier), ev.tokens_served)
            } else {
                format!("{} 命中 · {} 条", cache_tier_label(&ev.tier), ev.items_returned.max(1))
            }
        } else {
            format!("{} 未命中", cache_tier_label(&ev.tier))
        };
        ActiveFlight {
            agent_idx,
            tier_idx,
            is_write,
            hit: ev.hit,
            color_hex,
            badge_text,
            agent_count: agents.len(),
            tier_count: 3,
        }
    });

    let active_summary = match active_ev {
        Some(ev) => {
            let sess = if !ev.session_title.is_empty() {
                format!(" · {}", truncate_chars(&ev.session_title, 18))
            } else if !ev.project.is_empty() {
                format!(" · {}", truncate_chars(&ev.project, 16))
            } else {
                String::new()
            };
            let arrow = if ev.operation == "write" || ev.operation == "sync" {
                "→"
            } else {
                "←"
            };
            let tier_part = if ev.operation == "write" || ev.operation == "sync" {
                format!("写入 {}", cache_tier_label(&ev.tier))
            } else if ev.hit {
                format!("{} 命中", cache_tier_label(&ev.tier))
            } else {
                format!("{} 未命中", cache_tier_label(&ev.tier))
            };
            format!("{}{sess} {arrow} {tier_part}", agent_short_name(&ev.agent))
        }
        None => "等待首次 Agent 读取或写入".to_string(),
    };

    let animate_live = app.route_replay_enabled && !app.is_demo_mode && active_flight.is_some();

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
                        .child("实时记忆路由"),
                )
                .child(pill(
                    if let Some((_, b)) = scrub_bucket {
                        format!("回放 {}", b.hour_label)
                    } else if active_ev.is_some() {
                        "实时流转".to_string()
                    } else {
                        "待机监听".to_string()
                    },
                    if scrub_bucket.is_some() {
                        PillTone::Accent
                    } else if active_ev.is_some() {
                        PillTone::Ok
                    } else {
                        PillTone::Neutral
                    },
                ))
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

    let agent_box_w = if compact { 142.0 } else { AGENT_BOX_W };
    let tier_box_w = if compact { 118.0 } else { TIER_BOX_W };
    let agent_count = agents.len();
    let base_flight_for_tracks = active_flight.clone();

    let tracks_canvas = canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _cx| {
            paint_route_tracks(
                bounds,
                agent_box_w,
                tier_box_w,
                agent_count,
                3,
                base_flight_for_tracks.as_ref(),
                window,
            );
        },
    )
    .absolute()
    .inset_0();

    let pulse_layer: AnyElement = if let Some(flight) = active_flight.clone() {
        let flight_static = flight.clone();
        if animate_live {
            div()
                .absolute()
                .inset_0()
                .with_animation(
                    SharedString::from(format!(
                        "route-pulse-{}-{}",
                        active_ev.map(|e| e.id).unwrap_or(0),
                        app.route_replay_enabled
                    )),
                    Animation::new(Duration::from_millis(2200))
                        .repeat()
                        .with_easing(ease_in_out),
                    move |el, delta| {
                        let f = flight_static.clone();
                        el.child(
                            canvas(
                                |bounds, _, _| bounds,
                                move |bounds, _, window, _cx| {
                                    paint_route_pulse(
                                        bounds,
                                        agent_box_w,
                                        tier_box_w,
                                        &f,
                                        delta,
                                        window,
                                    );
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
                    paint_route_pulse(
                        bounds,
                        agent_box_w,
                        tier_box_w,
                        &flight_static,
                        DEMO_FLIGHT_T,
                        window,
                    );
                },
            )
            .absolute()
            .inset_0()
            .into_any_element()
        }
    } else {
        div().into_any_element()
    };

    // Left column: Agent + latest session nodes
    let mut left_col = v_flex()
        .w(px(agent_box_w))
        .h_full()
        .justify_between()
        .gap(px(5.))
        .flex_shrink_0();
    for (idx, slot) in agents.iter().enumerate() {
        let is_active = active_flight
            .as_ref()
            .map(|f| f.agent_idx == idx)
            .unwrap_or(false);
        let dot_col = if is_active {
            pal().ok_dot
        } else if slot.wired {
            pal().indigo
        } else if slot.detected {
            pal().border_strong
        } else {
            pal().dot_idle
        };
        let sub_text = if !slot.session_title.is_empty() {
            truncate_chars(&slot.session_title, if compact { 10 } else { 15 })
        } else if slot.wired {
            "已接入 · 待调用".to_string()
        } else if slot.detected {
            "未接入".to_string()
        } else {
            "未检测".to_string()
        };
        let sid_jump = slot.session_id.clone();
        let node = div()
            .id(SharedString::from(format!("rc-agent-{idx}")))
            .w_full()
            .px(px(9.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(rgb(if is_active { pal().indigo_wash } else { pal().bg_card }))
            .border_1()
            .border_color(rgb(if is_active {
                pal().border_selected
            } else {
                pal().border_soft
            }))
            .flex()
            .flex_col()
            .gap(px(1.))
            .when(!sid_jump.is_empty(), |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.jump_to_session_event(sid_jump.clone(), None, cx);
                    }))
            })
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(6.))
                    .child(status_dot(dot_col))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(if is_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(if slot.detected || slot.wired {
                                pal().ink_focal
                            } else {
                                pal().ink_muted
                            }))
                            .child(agent_short_name(&slot.agent_id)),
                    ),
            )
            .child(
                div()
                    .pl(px(13.))
                    .truncate()
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(sub_text),
            );
        left_col = left_col.child(node);
    }

    // Center hub: Memory Recall Gateway tower
    let hub_label = active_flight
        .as_ref()
        .map(|f| f.badge_text.clone())
        .unwrap_or_else(|| "记忆网关".to_string());
    let hub_badge_color = active_flight
        .as_ref()
        .map(|f| f.color_hex)
        .unwrap_or(pal().ink_muted);
    let hub_col = v_flex()
        .flex_1()
        .h_full()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .child(
            div()
                .size(px(HUB_RADIUS * 2.0))
                .rounded_full()
                .bg(rgb(if active_flight.is_some() {
                    pal().indigo_soft
                } else {
                    pal().bg_well
                }))
                .border_1()
                .border_color(rgb(if active_flight.is_some() {
                    pal().indigo_border
                } else {
                    pal().border
                }))
                .flex()
                .items_center()
                .justify_center()
                .child(brand_mark(28.)),
        )
        .child(
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded_full()
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(if active_flight.is_some() {
                    pal().border_selected
                } else {
                    pal().border_soft
                }))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(hub_badge_color))
                .whitespace_nowrap()
                .child(hub_label),
        );

    // Right column: L0 / L1 / L2 tier nodes
    let mut right_col = v_flex()
        .w(px(tier_box_w))
        .h_full()
        .justify_around()
        .flex_shrink_0();
    for (idx, (_key, label, sub, fg, tint_bg, tint_brd)) in tier_counts.iter().enumerate() {
        let is_active = active_flight
            .as_ref()
            .map(|f| f.tier_idx == idx)
            .unwrap_or(false);
        right_col = right_col.child(
            v_flex()
                .w_full()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(rgb(if is_active { *tint_bg } else { pal().bg_card }))
                .border_1()
                .border_color(rgb(if is_active { *tint_brd } else { pal().border_soft }))
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if is_active { *fg } else { pal().ink }))
                        .child(*label),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .truncate()
                        .child(sub.clone()),
                ),
        );
    }

    let stage = div()
        .relative()
        .w_full()
        .h(px(CANVAS_H))
        .rounded(px(10.))
        .bg(rgb(pal().bg_soft))
        .overflow_hidden()
        .child(tracks_canvas)
        .child(pulse_layer)
        .child(
            h_flex()
                .relative()
                .size_full()
                .px(px(NODE_PAD_X))
                .py(px(8.))
                .items_center()
                .justify_between()
                .child(left_col)
                .child(hub_col)
                .child(right_col),
        );

    // Clickable live-hop ticker strip (select any recent flight to inspect & animate)
    let hop_items: Vec<CacheEventRecord> = filtered_events.iter().take(4).map(|e| (*e).clone()).collect();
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
                    format!("{} 时段暂无缓存流转记录 — 点击其他柱状条或「回到实时」。", b.hour_label)
                } else {
                    "接通任一 Agent 后，这里会实时展示「Agent / 会话 ↔ L0 / L1 / L2」的缓存流转轨迹。".to_string()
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
                    .bg(rgb(if selected { pal().indigo_soft } else { pal().bg_well }))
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
                            .text_color(rgb(if selected { pal().indigo_active } else { pal().ink_2 }))
                            .whitespace_nowrap()
                            .child(label),
                    ),
            );
        }
    }

    let scrubber = render_24h_scrubber(app, hourly, scrub_bucket, cx);

    card_surface()
        .w_full()
        .p(px(14.))
        .gap(px(10.))
        .child(header)
        .child(stage)
        .child(scrubber)
        .child(ticker)
}

fn render_24h_scrubber(
    _app: &MemoryRecallApp,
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

    let mut bars = h_flex().w_full().h(px(36.)).items_end().gap(px(3.));
    for (idx, b) in hourly.iter().enumerate() {
        let activity = b.read_calls + b.writes;
        let is_active = scrub_bucket.map(|(si, _)| si == idx).unwrap_or(false);
        let bar_h = if activity <= 0 {
            3.0
        } else {
            6.0 + ((activity as f32 / max_activity as f32) * 26.0).round()
        };
        let bar_col = if activity <= 0 {
            pal().border
        } else if b.read_calls == 0 && b.writes > 0 {
            pal().indigo_border
        } else {
            match b.top_tier.as_str() {
                "l0" => pal().indigo,
                "l1" => pal().teal,
                _ => pal().ink_2,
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

fn build_agent_slots(app: &MemoryRecallApp, active_ev: Option<&CacheEventRecord>) -> Vec<AgentSlot> {
    let preferred = ["claude", "codex", "opencode", "zcode", "antigravity", "dsh"];
    let mut chosen: Vec<String> = Vec::new();

    if let Some(ev) = active_ev {
        if preferred.contains(&ev.agent.as_str()) {
            chosen.push(ev.agent.clone());
        }
    }
    for u in &app.snapshot.cache_telemetry.by_agent {
        if preferred.contains(&u.agent.as_str()) && !chosen.contains(&u.agent) && chosen.len() < 4 {
            chosen.push(u.agent.clone());
        }
    }
    for a in &app.snapshot.connect_agents {
        if a.detected && (a.mcp_configured || a.hook_enabled || a.skill_installed) && !chosen.contains(&a.agent) && chosen.len() < 4 {
            chosen.push(a.agent.clone());
        }
    }
    for id in preferred {
        if !chosen.contains(&id.to_string()) && chosen.len() < 4 {
            chosen.push(id.to_string());
        }
    }

    chosen
        .into_iter()
        .map(|agent_id| {
            let st = app
                .snapshot
                .connect_agents
                .iter()
                .find(|a| a.agent == agent_id);
            let detected = st.map(|s| s.detected).unwrap_or(false);
            let wired = detected
                && st
                    .map(|s| s.mcp_configured || s.hook_enabled || s.skill_installed)
                    .unwrap_or(false);
            let ev_match = app
                .snapshot
                .cache_telemetry
                .recent_events
                .iter()
                .find(|e| e.agent == agent_id && !e.session_title.is_empty());
            let sess_match = app
                .snapshot
                .sessions
                .iter()
                .find(|s| s.source == agent_id && !s.is_private);
            let (session_id, session_title) = if let Some(e) = ev_match {
                (e.session_id.clone(), e.session_title.clone())
            } else if let Some(s) = sess_match {
                (s.session_id.clone(), s.title.clone())
            } else {
                (String::new(), String::new())
            };
            AgentSlot {
                agent_id,
                session_id,
                session_title,
                detected,
                wired,
            }
        })
        .collect()
}

fn slot_y(bounds: Bounds<Pixels>, idx: usize, count: usize) -> f32 {
    let top = bounds.origin.y.as_f32() + 8.0;
    let h = (bounds.size.height.as_f32() - 16.0).max(40.0);
    let step = h / count.max(1) as f32;
    top + step * (idx as f32 + 0.5)
}

fn bezier_point(p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    (
        uuu * p0.0 + 3.0 * uu * t * c1.0 + 3.0 * u * tt * c2.0 + ttt * p3.0,
        uuu * p0.1 + 3.0 * uu * t * c1.1 + 3.0 * u * tt * c2.1 + ttt * p3.1,
    )
}

fn bezier_tangent(p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let dx = 3.0 * u * u * (c1.0 - p0.0)
        + 6.0 * u * t * (c2.0 - c1.0)
        + 3.0 * t * t * (p3.0 - c2.0);
    let dy = 3.0 * u * u * (c1.1 - p0.1)
        + 6.0 * u * t * (c2.1 - c1.1)
        + 3.0 * t * t * (p3.1 - c2.1);
    (dx, dy)
}

fn paint_route_tracks(
    bounds: Bounds<Pixels>,
    agent_box_w: f32,
    tier_box_w: f32,
    agent_count: usize,
    tier_count: usize,
    active: Option<&ActiveFlight>,
    window: &mut Window,
) {
    let left_x = bounds.origin.x.as_f32() + NODE_PAD_X + agent_box_w;
    let right_x = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - NODE_PAD_X - tier_box_w;
    let hub_x = (left_x + right_x) * 0.5;
    let hub_y = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5 - 10.0;

    let muted_stroke: Hsla = rgb(pal().border).into();
    let muted_alpha = Hsla {
        a: 0.72,
        ..muted_stroke
    };

    // Resting tracks: left agents <-> hub
    for i in 0..agent_count {
        let ay = slot_y(bounds, i, agent_count);
        let mid_x = (left_x + hub_x) * 0.5;
        let mut pb = PathBuilder::stroke(px(1.25));
        pb.move_to(point(px(left_x), px(ay)));
        pb.cubic_bezier_to(
            point(px(hub_x - HUB_RADIUS), px(hub_y)),
            point(px(mid_x), px(ay)),
            point(px(mid_x), px(hub_y)),
        );
        if let Ok(path) = pb.build() {
            window.paint_path(path, muted_alpha);
        }
    }

    // Resting tracks: hub <-> right tiers
    for j in 0..tier_count {
        let ty = slot_y(bounds, j, tier_count);
        let mid_x = (hub_x + right_x) * 0.5;
        let mut pb = PathBuilder::stroke(px(1.25));
        pb.move_to(point(px(hub_x + HUB_RADIUS), px(hub_y)));
        pb.cubic_bezier_to(
            point(px(right_x), px(ty)),
            point(px(mid_x), px(hub_y)),
            point(px(mid_x), px(ty)),
        );
        if let Ok(path) = pb.build() {
            window.paint_path(path, muted_alpha);
        }
    }

    // Highlighted active route
    if let Some(f) = active {
        let ay = slot_y(bounds, f.agent_idx, f.agent_count);
        let ty = slot_y(bounds, f.tier_idx, f.tier_count);
        let accent: Hsla = rgb(if f.hit || f.is_write {
            f.color_hex
        } else {
            pal().dot_idle
        })
        .into();

        let mid_lx = (left_x + hub_x) * 0.5;
        let mut pb1 = PathBuilder::stroke(px(2.4));
        pb1.move_to(point(px(left_x), px(ay)));
        pb1.cubic_bezier_to(
            point(px(hub_x - HUB_RADIUS), px(hub_y)),
            point(px(mid_lx), px(ay)),
            point(px(mid_lx), px(hub_y)),
        );
        if let Ok(path) = pb1.build() {
            window.paint_path(path, accent);
        }

        let mid_rx = (hub_x + right_x) * 0.5;
        let mut pb2 = PathBuilder::stroke(px(2.4));
        pb2.move_to(point(px(hub_x + HUB_RADIUS), px(hub_y)));
        pb2.cubic_bezier_to(
            point(px(right_x), px(ty)),
            point(px(mid_rx), px(hub_y)),
            point(px(mid_rx), px(ty)),
        );
        if let Ok(path) = pb2.build() {
            window.paint_path(path, accent);
        }
    }
}

fn route_pos_and_tangent(
    left_x: f32,
    right_x: f32,
    hub_x: f32,
    hub_y: f32,
    ay: f32,
    ty: f32,
    is_write: bool,
    raw_t: f32,
) -> ((f32, f32), (f32, f32)) {
    // Direction: reads travel Right (Cache) -> Hub -> Left (Agent); writes travel Left -> Hub -> Right.
    let t = raw_t.clamp(0.0, 1.0);
    let seg_t = if t < 0.5 { t * 2.0 } else { (t - 0.5) * 2.0 };
    if is_write {
        if t < 0.5 {
            let p0 = (left_x, ay);
            let p3 = (hub_x, hub_y);
            let mx = (p0.0 + p3.0) * 0.5;
            (
                bezier_point(p0, (mx, ay), (mx, hub_y), p3, seg_t),
                bezier_tangent(p0, (mx, ay), (mx, hub_y), p3, seg_t),
            )
        } else {
            let p0 = (hub_x, hub_y);
            let p3 = (right_x, ty);
            let mx = (p0.0 + p3.0) * 0.5;
            (
                bezier_point(p0, (mx, hub_y), (mx, ty), p3, seg_t),
                bezier_tangent(p0, (mx, hub_y), (mx, ty), p3, seg_t),
            )
        }
    } else if t < 0.5 {
        let p0 = (right_x, ty);
        let p3 = (hub_x, hub_y);
        let mx = (p0.0 + p3.0) * 0.5;
        (
            bezier_point(p0, (mx, ty), (mx, hub_y), p3, seg_t),
            bezier_tangent(p0, (mx, ty), (mx, hub_y), p3, seg_t),
        )
    } else {
        let p0 = (hub_x, hub_y);
        let p3 = (left_x, ay);
        let mx = (p0.0 + p3.0) * 0.5;
        (
            bezier_point(p0, (mx, hub_y), (mx, ay), p3, seg_t),
            bezier_tangent(p0, (mx, hub_y), (mx, ay), p3, seg_t),
        )
    }
}

fn paint_route_pulse(
    bounds: Bounds<Pixels>,
    agent_box_w: f32,
    tier_box_w: f32,
    f: &ActiveFlight,
    raw_t: f32,
    window: &mut Window,
) {
    let left_x = bounds.origin.x.as_f32() + NODE_PAD_X + agent_box_w;
    let right_x = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - NODE_PAD_X - tier_box_w;
    let hub_x = (left_x + right_x) * 0.5;
    let hub_y = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5 - 10.0;
    let ay = slot_y(bounds, f.agent_idx, f.agent_count);
    let ty = slot_y(bounds, f.tier_idx, f.tier_count);

    let t = raw_t.clamp(0.0, 1.0);
    let accent: Hsla = rgb(if f.hit || f.is_write {
        f.color_hex
    } else {
        pal().dot_idle
    })
    .into();

    // 1. Center hub relay ripple when the packet passes through the gateway
    let dist_hub = (t - 0.5).abs();
    if dist_hub < 0.16 {
        let progress = dist_hub / 0.16;
        let radius = HUB_RADIUS + 4.0 + progress * 14.0;
        let ring_col = Hsla {
            a: (1.0 - progress) * 0.38,
            ..accent
        };
        window.paint_quad(
            outline(
                Bounds::centered_at(
                    point(px(hub_x), px(hub_y)),
                    size(px(radius * 2.0), px(radius * 2.0)),
                ),
                ring_col,
                BorderStyle::Solid,
            )
            .corner_radii(px(radius))
            .border_widths(px(1.6)),
        );
    }

    // 2. Tapered fiber-optic comet trail (10 smooth segments behind packet head)
    const TRAIL_STEPS: usize = 10;
    const STEP_DT: f32 = 0.015;
    for i in 0..TRAIL_STEPS {
        let t0 = (t - (i as f32) * STEP_DT).max(0.0);
        let t1 = (t - ((i + 1) as f32) * STEP_DT).max(0.0);
        if (t0 - t1).abs() < 1e-4 {
            continue;
        }
        let (p0, _) = route_pos_and_tangent(left_x, right_x, hub_x, hub_y, ay, ty, f.is_write, t0);
        let (p1, _) = route_pos_and_tangent(left_x, right_x, hub_x, hub_y, ay, ty, f.is_write, t1);
        let frac = 1.0 - (i as f32 / TRAIL_STEPS as f32);
        let width = 0.9 + frac * 2.5;
        let seg_col = Hsla {
            a: 0.05 + frac * 0.57,
            ..accent
        };
        let mut pb = PathBuilder::stroke(px(width));
        pb.move_to(point(px(p0.0), px(p0.1)));
        pb.line_to(point(px(p1.0), px(p1.1)));
        if let Ok(path) = pb.build() {
            window.paint_path(path, seg_col);
        }
    }

    // 3. Subtle secondary harmonic bead for continuous rhythmic motion
    if t > 0.35 {
        let (sp, _) =
            route_pos_and_tangent(left_x, right_x, hub_x, hub_y, ay, ty, f.is_write, t - 0.35);
        window.paint_quad(
            fill(
                Bounds::centered_at(point(px(sp.0), px(sp.1)), size(px(6.0), px(6.0))),
                Hsla { a: 0.42, ..accent },
            )
            .corner_radii(px(3.0)),
        );
    }

    // 4. Directional folded-chevron optical packet head aligned to curve tangent
    let (pos, tan) = route_pos_and_tangent(left_x, right_x, hub_x, hub_y, ay, ty, f.is_write, t);
    window.paint_quad(
        fill(
            Bounds::centered_at(point(px(pos.0), px(pos.1)), size(px(26.0), px(26.0))),
            Hsla { a: 0.20, ..accent },
        )
        .corner_radii(px(13.0)),
    );

    let angle = tan.1.atan2(tan.0);
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let xf = |lx: f32, ly: f32| -> Point<Pixels> {
        let rx = lx * cos_a - ly * sin_a;
        let ry = lx * sin_a + ly * cos_a;
        point(px(pos.0 + rx), px(pos.1 + ry))
    };

    let mut head = PathBuilder::fill();
    head.move_to(xf(9.5, 0.0));
    head.line_to(xf(-5.0, -5.8));
    head.line_to(xf(-1.8, 0.0));
    head.line_to(xf(-5.0, 5.8));
    head.close();
    if let Ok(path) = head.build() {
        window.paint_path(path, accent);
    }

    let mut core = PathBuilder::fill();
    core.move_to(xf(4.8, 0.0));
    core.line_to(xf(-1.4, -2.2));
    core.line_to(xf(-0.2, 0.0));
    core.line_to(xf(-1.4, 2.2));
    core.close();
    if let Ok(path) = core.build() {
        window.paint_path(path, Hsla::from(rgb(pal().pulse_core)));
    }
}
