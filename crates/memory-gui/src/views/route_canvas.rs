//! Neural Distillation Graph (`神经能量蒸馏图`) for `实时总览`.
//!
//! Calm Nordic Mica Quiet architectural canvas visualizing how raw multi-agent
//! conversation strata (`L2 · 多源事件海`) distill upward through semantic
//! memory synapses (`L1 · 记忆突触群`) and the opening hot condenser
//! (`L0 · 开场热核`) into connected coding agents along the top arc.
//!
//! Zero hardcoded colors — every stroke, fill, and glow derives from `pal()`.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{truncate_chars, CacheEventRecord, HourlyCacheBucket, MemoryRecord};

use crate::app::MemoryRecallApp;
use crate::state::{cache_channel_label, cache_tier_label, short_hhmm, ActiveView, CacheDrillLevel};
use crate::theme::{
    action_btn, agent_short_name, card_surface, is_dark_mode, pal, pill, status_dot, BtnKind,
    PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, MONO_FONT,
};

const CANVAS_H: f32 = 344.0;
const CANVAS_H_COMPACT: f32 = 310.0;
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
struct SynapseCluster {
    label: &'static str,
    count: usize,
    color: u32,
    is_active: bool,
    /// Up to 5 normalized node weights (0.25..=1.0) representing real L1 memories in this cluster.
    node_weights: Vec<f32>,
}

#[derive(Clone)]
struct StrataBar {
    label: &'static str,
    sessions: i64,
    ratio: f32,
    color: u32,
    is_active: bool,
}

#[derive(Clone)]
struct ActiveSignal {
    agent_idx: usize,
    /// 0 = L0, 1 = L1, 2 = L2
    tier_idx: usize,
    cluster_idx: usize,
    is_write: bool,
    hit: bool,
    color: u32,
    badge: String,
}

#[derive(Clone)]
struct GraphModel {
    agents: Vec<AgentNode>,
    l0_count: usize,
    l0_tokens: i64,
    l0_ratio: f32,
    clusters: Vec<SynapseCluster>,
    l1_total: usize,
    strata: Vec<StrataBar>,
    l2_sessions: i64,
    l2_events: i64,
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

    let model = build_graph_model(app, active_l0_all, active_l1_all, active_ev);
    let animate_live = app.route_replay_enabled && !app.is_demo_mode;
    let canvas_h = if compact { CANVAS_H_COMPACT } else { CANVAS_H };

    let active_summary = match active_ev {
        Some(ev) => {
            let ctx_part = if !ev.session_title.is_empty() {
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
            format!("{}{ctx_part} {arrow} {tier_part}", agent_short_name(&ev.agent))
        }
        None => format!(
            "L0 {} 简报 · L1 {} 突触 · L2 {} 会话待命",
            model.l0_count, model.l1_total, model.l2_sessions
        ),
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
                        .child("神经能量蒸馏图"),
                )
                .child(pill(
                    if let Some((_, b)) = scrub_bucket {
                        format!("回放 {}", b.hour_label)
                    } else if active_ev.is_some() {
                        "实时蒸馏".to_string()
                    } else {
                        "静默监听".to_string()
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

    // Base architectural canvas (filaments, L0 octahedron prism, L1 synapse nodes, L2 spectrum)
    let base_model = model.clone();
    let static_canvas = canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _cx| {
            paint_neural_architecture(bounds, &base_model, window);
        },
    )
    .absolute()
    .inset_0();

    // Animated pulse & ambient rising distillation sparks layer
    let anim_model = model.clone();
    let pulse_layer: AnyElement = if animate_live {
        div()
            .absolute()
            .inset_0()
            .with_animation(
                SharedString::from(format!(
                    "neural-pulse-{}-{}",
                    active_ev.map(|e| e.id).unwrap_or(0),
                    app.route_replay_enabled
                )),
                Animation::new(Duration::from_millis(2800))
                    .repeat()
                    .with_easing(linear),
                move |el, phase| {
                    let m = anim_model.clone();
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_neural_pulses(bounds, &m, phase, window);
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
                paint_neural_pulses(bounds, &anim_model, DEMO_PHASE, window);
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    };

    // Interactive Top Arc Agent chips
    let mut top_arc = h_flex()
        .w_full()
        .px(px(14.))
        .pt(px(10.))
        .items_center()
        .justify_between()
        .gap(px(6.));
    for (idx, ag) in model.agents.iter().enumerate() {
        let dot_col = if ag.is_active {
            pal().ok_dot
        } else if ag.wired {
            pal().ok_dot
        } else if ag.detected {
            pal().border_strong
        } else {
            pal().dot_idle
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
        top_arc = top_arc.child(
            div()
                .id(SharedString::from(format!("nd-agent-{idx}")))
                .flex_1()
                .min_w_0()
                .px(px(if compact { 6. } else { 9. }))
                .py(px(5.))
                .rounded(px(8.))
                .bg(rgb(if ag.is_active {
                    pal().indigo_wash
                } else {
                    pal().bg_card
                }))
                .border_1()
                .border_color(rgb(if ag.is_active {
                    pal().border_selected
                } else if ag.wired {
                    pal().border
                } else {
                    pal().border_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(5.))
                .when(!sid_jump.is_empty(), |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(rgb(pal().bg_hover)))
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
                                .text_color(rgb(if ag.wired || ag.detected {
                                    pal().ink_focal
                                } else {
                                    pal().ink_muted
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
                                pal().indigo_active
                            } else if ag.wired {
                                pal().ok
                            } else {
                                pal().ink_muted
                            }))
                            .child(status_label),
                    )
                }),
        );
    }

    // Center L0 Condenser readout pill (clickable -> drill straight to L0 in 记忆缓存)
    let l0_pct = (model.l0_ratio * 100.0).round() as u32;
    let l0_overlay = h_flex()
        .w_full()
        .px(px(14.))
        .items_center()
        .justify_between()
        .child(
            div()
                .id("nd-tier-l0-tag")
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(rgb(pal().indigo_wash))
                .border_1()
                .border_color(rgb(pal().indigo_border))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().indigo_soft)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L0, cx);
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(status_dot(pal().indigo))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().indigo_active))
                                .child("L0 · 开场热核"),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().indigo_meta))
                                .child(format!(
                                    "{} 简报 · ~{} tok ({l0_pct}%)",
                                    model.l0_count, model.l0_tokens
                                )),
                        ),
                ),
        )
        .when_some(model.signal.as_ref(), |el, sig| {
            el.child(
                div()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded_full()
                    .bg(rgb(pal().bg_card))
                    .border_1()
                    .border_color(rgb(pal().border_selected))
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(sig.color))
                    .child(sig.badge.clone()),
            )
        });

    // Middle Band L1 cluster labels (clickable -> drill to L1).
    // Give the row extra top margin so pills sit cleanly in the band *below*
    // the painted L1 synapse dots (l1_y) instead of overlapping them!
    let mut l1_overlay = h_flex()
        .w_full()
        .px(px(14.))
        .pt(px(34.))
        .items_center()
        .justify_around()
        .gap(px(8.));
    for (ci, cl) in model.clusters.iter().enumerate() {
        let cat_filter = match ci {
            0 => "decision",
            1 => "pitfall",
            _ => "rule",
        };
        l1_overlay = l1_overlay.child(
            div()
                .id(SharedString::from(format!("nd-l1-cluster-{ci}")))
                .px(px(8.))
                .py(px(2.5))
                .rounded(px(6.))
                .bg(rgb(if cl.is_active {
                    pal().teal_soft
                } else {
                    pal().bg_card
                }))
                .border_1()
                .border_color(rgb(if cl.is_active {
                    pal().teal_border
                } else {
                    pal().border_soft
                }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cache_l1_cat = cat_filter.to_string();
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L1, cx);
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(5.))
                        .child(status_dot(cl.color))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(pal().ink))
                                .child(cl.label),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(format!("{}", cl.count)),
                        ),
                ),
        );
    }

    // Bottom Strata L2 label bar (clickable -> drill to L2)
    let mut l2_legend = h_flex()
        .items_center()
        .gap(px(10.))
        .flex_wrap();
    for bar in model.strata.iter().take(5) {
        l2_legend = l2_legend.child(
            h_flex()
                .items_center()
                .gap(px(4.))
                .child(status_dot(bar.color))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(if bar.is_active {
                            pal().ink_focal
                        } else {
                            pal().ink_muted
                        }))
                        .child(format!("{} {}", bar.label, bar.sessions)),
                ),
        );
    }

    let l2_overlay = h_flex()
        .w_full()
        .px(px(14.))
        .pb(px(9.))
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .id("nd-tier-l2-tag")
                .px(px(8.))
                .py(px(2.5))
                .rounded(px(6.))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L2, cx);
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(status_dot(pal().ochre))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_2))
                                .child("L2 · 多源事件海"),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(format!(
                                    "{} 会话 · {} 事件",
                                    model.l2_sessions, model.l2_events
                                )),
                        ),
                ),
        )
        .when(!compact, |el| el.child(l2_legend));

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
        .child(
            v_flex()
                .relative()
                .size_full()
                .justify_between()
                .child(top_arc)
                .child(l0_overlay)
                .child(l1_overlay)
                .child(l2_overlay),
        );

    // Clickable live-hop ticker strip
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
                    format!(
                        "{} 时段暂无缓存蒸馏记录 — 点击其他柱状条或「回到实时」。",
                        b.hour_label
                    )
                } else {
                    "接通任一 Agent 后，此处实时呈现 L2 → L1 → L0 → Agent 的蒸馏脉冲轨迹。".to_string()
                }),
        );
    } else {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child(if let Some((_, b)) = scrub_bucket {
                    format!("{} 蒸馏：", b.hour_label)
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

    let scrubber = render_24h_scrubber(hourly, scrub_bucket, cx);

    card_surface()
        .w_full()
        .p(px(14.))
        .gap(px(10.))
        .child(header)
        .child(stage)
        .child(scrubber)
        .child(ticker)
}

fn build_graph_model(
    app: &MemoryRecallApp,
    active_l0_all: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    active_ev: Option<&CacheEventRecord>,
) -> GraphModel {
    let p = pal();
    let active_agent_id = active_ev.map(|e| e.agent.as_str()).unwrap_or("");

    let agents: Vec<AgentNode> = TOP_AGENTS
        .iter()
        .map(|&id| {
            let st = app.snapshot.connect_agents.iter().find(|a| a.agent == id);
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
                .find(|u| u.agent == id)
                .map(|u| u.calls_7d)
                .unwrap_or(0);
            let session_id = app
                .snapshot
                .sessions
                .iter()
                .find(|s| s.source == id && !s.is_private)
                .map(|s| s.session_id.clone())
                .unwrap_or_default();
            AgentNode {
                id,
                label: short_arc_agent_label(id),
                detected,
                wired,
                session_id,
                calls_7d,
                is_active: active_agent_id == id,
            }
        })
        .collect();

    let l0_tokens: i64 = active_l0_all.iter().map(|m| m.token_estimate.max(0)).sum();
    let l0_budget = app.snapshot.config.ui.context_token_budget.max(400);
    let l0_ratio = (l0_tokens as f32 / l0_budget as f32).clamp(0.0, 1.0);

    // Bucket L1 into 3 semantic clusters: 决策 / 避坑 / 规则与原生
    let mut decisions: Vec<&MemoryRecord> = Vec::new();
    let mut pitfalls: Vec<&MemoryRecord> = Vec::new();
    let mut rules: Vec<&MemoryRecord> = Vec::new();
    for m in active_l1_all {
        match m.kind.as_str() {
            "decision" => decisions.push(*m),
            "pitfall" => pitfalls.push(*m),
            _ => rules.push(*m),
        }
    }
    let native_cnt = app.snapshot.all_native_total;
    let active_tier_idx = active_ev.map(|ev| match ev.tier.as_str() {
        "l0" => 0,
        "l1" => 1,
        _ => 2,
    });

    let build_weights = |recs: &[&MemoryRecord], bonus: usize| -> Vec<f32> {
        let max_tok = recs
            .iter()
            .map(|r| r.token_estimate.max(20))
            .max()
            .unwrap_or(100) as f32;
        let mut w: Vec<f32> = recs
            .iter()
            .take(5)
            .map(|r| (0.35 + 0.65 * (r.token_estimate.max(20) as f32 / max_tok)).clamp(0.35, 1.0))
            .collect();
        if w.is_empty() && bonus > 0 {
            for _ in 0..bonus.min(4) {
                w.push(0.55);
            }
        }
        if w.is_empty() {
            w.push(0.32);
            w.push(0.28);
        }
        w
    };

    let clusters = vec![
        SynapseCluster {
            label: "决策",
            count: decisions.len(),
            color: p.indigo,
            is_active: active_tier_idx == Some(1) && !decisions.is_empty(),
            node_weights: build_weights(&decisions, 0),
        },
        SynapseCluster {
            label: "避坑",
            count: pitfalls.len(),
            color: p.teal,
            is_active: active_tier_idx == Some(1) && decisions.is_empty() && !pitfalls.is_empty(),
            node_weights: build_weights(&pitfalls, 0),
        },
        SynapseCluster {
            label: "规则与原生",
            count: rules.len() + native_cnt,
            color: p.ochre,
            is_active: active_tier_idx == Some(1) && decisions.is_empty() && pitfalls.is_empty(),
            node_weights: build_weights(&rules, native_cnt),
        },
    ];

    // L2 multi-source spectrum bars
    let mut strata: Vec<StrataBar> = Vec::new();
    let max_ev = app
        .snapshot
        .overview
        .sources
        .iter()
        .map(|s| s.event_count.max(s.session_count))
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    for (idx, src) in app.snapshot.overview.sources.iter().enumerate() {
        let weight = src.event_count.max(src.session_count).max(0) as f32;
        strata.push(StrataBar {
            label: short_arc_agent_label(&src.source),
            sessions: src.session_count,
            ratio: (weight / max_ev).clamp(0.08, 1.0),
            color: p.bar_palette[idx % p.bar_palette.len()],
            is_active: active_agent_id == src.source,
        });
    }
    if strata.is_empty() {
        for (idx, &id) in TOP_AGENTS.iter().enumerate() {
            strata.push(StrataBar {
                label: short_arc_agent_label(id),
                sessions: 0,
                ratio: 0.14,
                color: p.bar_palette[idx % p.bar_palette.len()],
                is_active: false,
            });
        }
    }

    let signal = active_ev.map(|ev| {
        let agent_idx = agents
            .iter()
            .position(|a| a.id == ev.agent)
            .unwrap_or(0);
        let tier_idx = match ev.tier.as_str() {
            "l0" => 0,
            "l1" => 1,
            _ => 2,
        };
        let cluster_idx = if !decisions.is_empty() {
            0
        } else if !pitfalls.is_empty() {
            1
        } else {
            2
        };
        let is_write = ev.operation == "write" || ev.operation == "sync";
        let color = match tier_idx {
            0 => p.indigo,
            1 => p.teal,
            _ => p.ochre,
        };
        let badge = if is_write {
            format!("写入 {} · +{}", cache_tier_label(&ev.tier), ev.items_returned.max(1))
        } else if ev.hit {
            if ev.tokens_served > 0 {
                format!("{} 命中 · {} tok", cache_tier_label(&ev.tier), ev.tokens_served)
            } else {
                format!(
                    "{} 命中 · {} 条",
                    cache_tier_label(&ev.tier),
                    ev.items_returned.max(1)
                )
            }
        } else {
            format!("{} 未命中", cache_tier_label(&ev.tier))
        };
        ActiveSignal {
            agent_idx,
            tier_idx,
            cluster_idx,
            is_write,
            hit: ev.hit,
            color,
            badge,
        }
    });

    GraphModel {
        agents,
        l0_count: active_l0_all.len(),
        l0_tokens,
        l0_ratio,
        clusters,
        l1_total: active_l1_all.len() + native_cnt,
        strata,
        l2_sessions: app.snapshot.overview.total_sessions,
        l2_events: app.snapshot.overview.total_events,
        signal,
    }
}

fn short_arc_agent_label(agent: &str) -> &'static str {
    match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => "Claude",
        "codex" | "codex-cli" => "Codex",
        "antigravity" | "agy" | "orca" => "Antigravity",
        "opencode" => "OpenCode",
        "dsh" => "DSH",
        "zcode" => "ZCode",
        _ => "Agent",
    }
}

// ---------------------------------------------------------------------------
// Geometry & GPU Painting
// ---------------------------------------------------------------------------

struct StageGeom {
    w: f32,
    ox: f32,
    cx: f32,
    agent_y: f32,
    l0_y: f32,
    l1_y: f32,
    l2_top_y: f32,
    l2_base_y: f32,
}

impl StageGeom {
    fn from_bounds(bounds: Bounds<Pixels>) -> Self {
        let ox = bounds.origin.x.as_f32();
        let oy = bounds.origin.y.as_f32();
        let w = bounds.size.width.as_f32().max(260.0);
        let h = bounds.size.height.as_f32().max(240.0);
        Self {
            w,
            ox,
            cx: ox + w * 0.5,
            agent_y: oy + 42.0,
            l0_y: oy + h * 0.33,
            l1_y: oy + h * 0.56,
            l2_top_y: oy + h * 0.80,
            l2_base_y: oy + h - 38.0,
        }
    }

    fn agent_x(&self, idx: usize, count: usize) -> f32 {
        let pad = 42.0;
        let usable = (self.w - pad * 2.0).max(120.0);
        if count <= 1 {
            self.cx
        } else {
            self.ox + pad + usable * (idx as f32 / (count - 1) as f32)
        }
    }

    fn cluster_x(&self, idx: usize) -> f32 {
        let spread = (self.w * 0.28).min(240.0);
        match idx {
            0 => self.cx - spread,
            1 => self.cx,
            _ => self.cx + spread,
        }
    }
}

fn quad_bezier(p0: (f32, f32), c: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p2.0,
        u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p2.1,
    )
}

fn paint_quad_curve(
    window: &mut Window,
    p0: (f32, f32),
    ctrl: (f32, f32),
    p2: (f32, f32),
    width: f32,
    color: Hsla,
) {
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(p0.0), px(p0.1)));
    pb.curve_to(point(px(p2.0), px(p2.1)), point(px(ctrl.0), px(ctrl.1)));
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn paint_neural_architecture(bounds: Bounds<Pixels>, model: &GraphModel, window: &mut Window) {
    let g = StageGeom::from_bounds(bounds);
    let p = pal();
    let dark = is_dark_mode();

    // 1. Subtle architectural horizontal strata hairlines
    let grid_col = Hsla {
        a: if dark { 0.16 } else { 0.34 },
        ..Hsla::from(rgb(p.border_soft))
    };
    for y in [g.l0_y, g.l1_y, g.l2_top_y] {
        let mut pb = PathBuilder::stroke(px(1.0));
        pb.move_to(point(px(g.ox + 16.0), px(y)));
        pb.line_to(point(px(g.ox + g.w - 16.0), px(y)));
        if let Ok(path) = pb.build() {
            window.paint_path(path, grid_col);
        }
    }

    // 2. Curved fiber-optic arcs: Top Agents <-> L0 Condenser
    let rest_arc = Hsla {
        a: if dark { 0.42 } else { 0.56 },
        ..Hsla::from(rgb(p.border))
    };
    let wired_arc = Hsla {
        a: if dark { 0.48 } else { 0.42 },
        ..Hsla::from(rgb(p.indigo))
    };
    for (i, ag) in model.agents.iter().enumerate() {
        let ax = g.agent_x(i, model.agents.len());
        let p0 = (ax, g.agent_y);
        let p2 = (g.cx, g.l0_y - 26.0);
        let ctrl = ((ax + g.cx) * 0.5, g.agent_y + (g.l0_y - g.agent_y) * 0.58);
        let col = if ag.is_active {
            Hsla {
                a: 0.90,
                ..Hsla::from(rgb(p.indigo))
            }
        } else if ag.wired {
            wired_arc
        } else {
            rest_arc
        };
        let width = if ag.is_active { 2.2 } else if ag.wired { 1.4 } else { 1.0 };
        paint_quad_curve(window, p0, ctrl, p2, width, col);
    }

    // 3. Neural filaments: L1 Clusters <-> L0 Condenser & L2 Strata <-> L1 Clusters
    for (ci, cl) in model.clusters.iter().enumerate() {
        let clx = g.cluster_x(ci);
        let cl_col = Hsla::from(rgb(cl.color));

        // L1 -> L0
        let ctrl_up = ((clx + g.cx) * 0.5, (g.l1_y + g.l0_y) * 0.5);
        let up_alpha = if cl.is_active { 0.85 } else { 0.34 };
        paint_quad_curve(
            window,
            (clx, g.l1_y - 12.0),
            ctrl_up,
            (g.cx, g.l0_y + 26.0),
            if cl.is_active { 2.0 } else { 1.25 },
            Hsla { a: up_alpha, ..cl_col },
        );

        // L2 -> L1 (fan out 3 delicate filaments per cluster)
        for fan in -1..=1 {
            let sx = clx + (fan as f32) * 34.0;
            let ctrl_dn = ((sx + clx) * 0.5, (g.l2_top_y + g.l1_y) * 0.52);
            paint_quad_curve(
                window,
                (sx, g.l2_top_y),
                ctrl_dn,
                (clx, g.l1_y + 12.0),
                1.0,
                Hsla {
                    a: if dark { 0.24 } else { 0.28 },
                    ..cl_col
                },
            );
        }

        // L1 Synapse node cluster (real proportional nodes)
        let n_nodes = cl.node_weights.len();
        let spacing = 16.0;
        let start_x = clx - ((n_nodes.saturating_sub(1)) as f32 * spacing) * 0.5;
        for (ni, &w) in cl.node_weights.iter().enumerate() {
            let nx = start_x + ni as f32 * spacing;
            let ny = g.l1_y + if ni % 2 == 0 { -3.5 } else { 3.5 };
            let r = 3.5 + w * 4.5;
            // Soft architectural halo
            window.paint_quad(
                fill(
                    Bounds::centered_at(point(px(nx), px(ny)), size(px(r * 3.0), px(r * 3.0))),
                    Hsla {
                        a: if cl.is_active { 0.22 } else { 0.11 },
                        ..cl_col
                    },
                )
                .corner_radii(px(r * 1.5)),
            );
            // Node core
            window.paint_quad(
                fill(
                    Bounds::centered_at(point(px(nx), px(ny)), size(px(r * 2.0), px(r * 2.0))),
                    Hsla {
                        a: if cl.count > 0 { 0.88 } else { 0.35 },
                        ..cl_col
                    },
                )
                .corner_radii(px(r)),
            );
            // Inner specular dot
            window.paint_quad(
                fill(
                    Bounds::centered_at(point(px(nx), px(ny)), size(px(2.4), px(2.4))),
                    Hsla {
                        a: 0.85,
                        ..Hsla::from(rgb(p.pulse_core))
                    },
                )
                .corner_radii(px(1.2)),
            );
        }
    }

    // 4. Upper-Center: L0 · 开场热核 (translucent octahedron / diamond condenser + token budget ring)
    let indigo = Hsla::from(rgb(p.indigo));
    let ring_r = 30.0;
    // Outer soft aura
    window.paint_quad(
        fill(
            Bounds::centered_at(
                point(px(g.cx), px(g.l0_y)),
                size(px(ring_r * 2.7), px(ring_r * 2.7)),
            ),
            Hsla {
                a: if dark { 0.14 } else { 0.09 },
                ..indigo
            },
        )
        .corner_radii(px(ring_r * 1.35)),
    );
    // Budget ring track
    window.paint_quad(
        outline(
            Bounds::centered_at(
                point(px(g.cx), px(g.l0_y)),
                size(px(ring_r * 2.0), px(ring_r * 2.0)),
            ),
            Hsla {
                a: if dark { 0.26 } else { 0.22 },
                ..Hsla::from(rgb(p.border_strong))
            },
            BorderStyle::Solid,
        )
        .corner_radii(px(ring_r))
        .border_widths(px(2.0)),
    );
    // Token budget arc (proportional to l0_ratio)
    let arc_steps = 28usize;
    let fill_steps = ((model.l0_ratio.max(0.06)) * arc_steps as f32).round() as usize;
    if fill_steps > 0 {
        let mut pb = PathBuilder::stroke(px(2.6));
        for s in 0..=fill_steps {
            let ang = -std::f32::consts::FRAC_PI_2
                + (s as f32 / arc_steps as f32) * std::f32::consts::TAU;
            let px_pt = point(px(g.cx + ring_r * ang.cos()), px(g.l0_y + ring_r * ang.sin()));
            if s == 0 {
                pb.move_to(px_pt);
            } else {
                pb.line_to(px_pt);
            }
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, Hsla { a: 0.92, ..indigo });
        }
    }

    // Translucent diamond / octahedron condenser
    let rx = 18.0;
    let ry = 21.0;
    let mut diamond = PathBuilder::fill();
    diamond.move_to(point(px(g.cx), px(g.l0_y - ry)));
    diamond.line_to(point(px(g.cx + rx), px(g.l0_y)));
    diamond.line_to(point(px(g.cx), px(g.l0_y + ry)));
    diamond.line_to(point(px(g.cx - rx), px(g.l0_y)));
    diamond.close();
    if let Ok(path) = diamond.build() {
        window.paint_path(
            path,
            Hsla {
                a: if dark { 0.34 } else { 0.20 },
                ..indigo
            },
        );
    }
    // Upper facet highlight
    let mut facet = PathBuilder::fill();
    facet.move_to(point(px(g.cx), px(g.l0_y - ry)));
    facet.line_to(point(px(g.cx + rx * 0.55), px(g.l0_y - 2.0)));
    facet.line_to(point(px(g.cx), px(g.l0_y + 4.0)));
    facet.line_to(point(px(g.cx - rx * 0.55), px(g.l0_y - 2.0)));
    facet.close();
    if let Ok(path) = facet.build() {
        window.paint_path(
            path,
            Hsla {
                a: if dark { 0.42 } else { 0.32 },
                ..Hsla::from(rgb(p.pulse_core))
            },
        );
    }
    // Crisp prism outline
    let mut prism_edge = PathBuilder::stroke(px(1.5));
    prism_edge.move_to(point(px(g.cx), px(g.l0_y - ry)));
    prism_edge.line_to(point(px(g.cx + rx), px(g.l0_y)));
    prism_edge.line_to(point(px(g.cx), px(g.l0_y + ry)));
    prism_edge.line_to(point(px(g.cx - rx), px(g.l0_y)));
    prism_edge.close();
    if let Ok(path) = prism_edge.build() {
        window.paint_path(path, Hsla { a: 0.92, ..indigo });
    }

    // 5. Bottom Strata: L2 · 多源事件海 proportional spectrum bars
    let bar_count = model.strata.len().max(1);
    let pad_x = 24.0;
    let total_w = (g.w - pad_x * 2.0).max(120.0);
    let gap = 8.0;
    let bar_w = ((total_w - gap * (bar_count.saturating_sub(1)) as f32) / bar_count as f32).max(14.0);
    let max_bar_h = (g.l2_base_y - g.l2_top_y).max(16.0);

    for (idx, bar) in model.strata.iter().enumerate() {
        let bx = g.ox + pad_x + idx as f32 * (bar_w + gap);
        let bh = (bar.ratio * max_bar_h).max(4.0);
        let by = g.l2_base_y - bh;
        let col = Hsla::from(rgb(bar.color));
        // Subtle track
        window.paint_quad(
            fill(
                Bounds::new(
                    point(px(bx), px(g.l2_top_y)),
                    size(px(bar_w), px(max_bar_h)),
                ),
                Hsla {
                    a: if dark { 0.08 } else { 0.06 },
                    ..col
                },
            )
            .corner_radii(px(4.0)),
        );
        // Proportional event bar
        window.paint_quad(
            fill(
                Bounds::new(point(px(bx), px(by)), size(px(bar_w), px(bh))),
                Hsla {
                    a: if bar.is_active { 0.88 } else { 0.56 },
                    ..col
                },
            )
            .corner_radii(px(4.0)),
        );
        // Top highlight cap
        window.paint_quad(
            fill(
                Bounds::new(point(px(bx), px(by)), size(px(bar_w), px(2.0))),
                Hsla { a: 0.92, ..col },
            )
            .corner_radii(px(1.0)),
        );
    }
}

fn paint_neural_pulses(
    bounds: Bounds<Pixels>,
    model: &GraphModel,
    phase: f32,
    window: &mut Window,
) {
    let g = StageGeom::from_bounds(bounds);
    let p = pal();
    let t = phase.clamp(0.0, 1.0);

    // 1. Subtle ambient rising distillation sparks from L2 -> L1
    for i in 0..5usize {
        let st = (t + i as f32 * 0.2) % 1.0;
        let ci = i % model.clusters.len().max(1);
        let clx = g.cluster_x(ci);
        let sx = clx + ((i as f32) - 2.0) * 14.0;
        let ctrl = ((sx + clx) * 0.5, (g.l2_top_y + g.l1_y) * 0.5);
        let pos = quad_bezier((sx, g.l2_top_y), ctrl, (clx, g.l1_y), st);
        let alpha = (st * std::f32::consts::PI).sin().max(0.0) * 0.45;
        let col = Hsla {
            a: alpha,
            ..Hsla::from(rgb(model.clusters[ci].color))
        };
        window.paint_quad(
            fill(
                Bounds::centered_at(point(px(pos.0), px(pos.1)), size(px(4.5), px(4.5))),
                col,
            )
            .corner_radii(px(2.25)),
        );
    }

    // 2. Soft L0 condenser breathing ring
    let breath = (t * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    let breath_r = 31.0 + breath * 8.0;
    window.paint_quad(
        outline(
            Bounds::centered_at(
                point(px(g.cx), px(g.l0_y)),
                size(px(breath_r * 2.0), px(breath_r * 2.0)),
            ),
            Hsla {
                a: (1.0 - breath) * 0.28,
                ..Hsla::from(rgb(p.indigo))
            },
            BorderStyle::Solid,
        )
        .corner_radii(px(breath_r))
        .border_widths(px(1.4)),
    );

    // 3. Active signal directional light pulse along L2 -> L1 -> L0 -> Agent (or reverse on write)
    if let Some(sig) = model.signal.as_ref() {
        let accent = Hsla::from(rgb(if sig.hit || sig.is_write {
            sig.color
        } else {
            p.dot_idle
        }));
        let ax = g.agent_x(sig.agent_idx, model.agents.len());
        let clx = g.cluster_x(sig.cluster_idx.min(2));

        let eval_pos = |raw_u: f32| -> (f32, f32) {
            let u = if sig.is_write {
                1.0 - raw_u.clamp(0.0, 1.0)
            } else {
                raw_u.clamp(0.0, 1.0)
            };
            match sig.tier_idx {
                // L0 <-> Agent
                0 => {
                    let p0 = (g.cx, g.l0_y - 24.0);
                    let p2 = (ax, g.agent_y);
                    let c = ((ax + g.cx) * 0.5, g.agent_y + (g.l0_y - g.agent_y) * 0.58);
                    quad_bezier(p0, c, p2, u)
                }
                // L1 -> L0 -> Agent
                1 => {
                    if u < 0.5 {
                        let s = u * 2.0;
                        let p0 = (clx, g.l1_y);
                        let p2 = (g.cx, g.l0_y);
                        let c = ((clx + g.cx) * 0.5, (g.l1_y + g.l0_y) * 0.5);
                        quad_bezier(p0, c, p2, s)
                    } else {
                        let s = (u - 0.5) * 2.0;
                        let p0 = (g.cx, g.l0_y - 24.0);
                        let p2 = (ax, g.agent_y);
                        let c = ((ax + g.cx) * 0.5, g.agent_y + (g.l0_y - g.agent_y) * 0.58);
                        quad_bezier(p0, c, p2, s)
                    }
                }
                // L2 -> L1 -> L0 -> Agent
                _ => {
                    if u < 0.33 {
                        let s = u / 0.33;
                        let p0 = (clx, g.l2_top_y);
                        let p2 = (clx, g.l1_y);
                        let c = (clx + 12.0, (g.l2_top_y + g.l1_y) * 0.5);
                        quad_bezier(p0, c, p2, s)
                    } else if u < 0.66 {
                        let s = (u - 0.33) / 0.33;
                        let p0 = (clx, g.l1_y);
                        let p2 = (g.cx, g.l0_y);
                        let c = ((clx + g.cx) * 0.5, (g.l1_y + g.l0_y) * 0.5);
                        quad_bezier(p0, c, p2, s)
                    } else {
                        let s = (u - 0.66) / 0.34;
                        let p0 = (g.cx, g.l0_y - 24.0);
                        let p2 = (ax, g.agent_y);
                        let c = ((ax + g.cx) * 0.5, g.agent_y + (g.l0_y - g.agent_y) * 0.58);
                        quad_bezier(p0, c, p2, s)
                    }
                }
            }
        };

        // Tapered optical trail
        const STEPS: usize = 9;
        for i in 0..STEPS {
            let u0 = (t - i as f32 * 0.018).max(0.0);
            let u1 = (t - (i + 1) as f32 * 0.018).max(0.0);
            if (u0 - u1).abs() < 1e-4 {
                continue;
            }
            let p0 = eval_pos(u0);
            let p1 = eval_pos(u1);
            let frac = 1.0 - i as f32 / STEPS as f32;
            let mut pb = PathBuilder::stroke(px(1.0 + frac * 2.4));
            pb.move_to(point(px(p0.0), px(p0.1)));
            pb.line_to(point(px(p1.0), px(p1.1)));
            if let Ok(path) = pb.build() {
                window.paint_path(
                    path,
                    Hsla {
                        a: 0.08 + frac * 0.68,
                        ..accent
                    },
                );
            }
        }

        // Luminous pulse bead
        let head = eval_pos(t);
        window.paint_quad(
            fill(
                Bounds::centered_at(point(px(head.0), px(head.1)), size(px(20.0), px(20.0))),
                Hsla { a: 0.22, ..accent },
            )
            .corner_radii(px(10.0)),
        );
        window.paint_quad(
            fill(
                Bounds::centered_at(point(px(head.0), px(head.1)), size(px(9.0), px(9.0))),
                accent,
            )
            .corner_radii(px(4.5)),
        );
        window.paint_quad(
            fill(
                Bounds::centered_at(point(px(head.0), px(head.1)), size(px(3.8), px(3.8))),
                Hsla::from(rgb(p.pulse_core)),
            )
            .corner_radii(px(1.9)),
        );
    }
}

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
