//! View 0 (Default Home): Autonomous Gateway Live Overview (`实时总览`).
//!
//! Answers what a coding-agent user cares about in 3 seconds:
//! 1. Live optical route graph showing which Agent + session is reading/writing which cache tier.
//! 2. 4 native GPU charts: 7d trend AreaChart, per-Agent BarChart, L0/L1/L2 Donut, L2→L1→L0→Agent Sankey.
//! 3. Compact readiness matrix + recent autonomous updates with 1-click rollback.

use std::collections::BTreeMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::chart::{AreaChart, BarChart, PieChart, SankeyChart};
use gpui_kit::component::plot::shape::{BarAlignment, SankeyLink, SankeyValueScale};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use memory_core::{AutoOrganizeMode, MemoryRecord, TierHitStats};

use crate::app::MemoryRecallApp;
use crate::state::{
    count_wired_agents, format_relative_age, hit_rate_pct, organize_run_can_rollback,
    organize_run_summary, overall_cache_readiness, ActiveView, OverviewStatsWindow, ProjectTab,
};
use crate::theme::{
    action_btn, agent_short_name, card_surface, pal, pill, spinner_action_btn, status_dot,
    tonal_well, BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_PAGE_TITLE,
    FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_INLINE, SPACE_PAGE,
    SPACE_PAGE_COMPACT, SPACE_SECTION, SPACE_WELL,
};
use crate::views::route_canvas;

const ALL_OVERVIEW_AGENTS: [&str; 15] = [
    "claude",
    "codex",
    "zcode",
    "opencode",
    "antigravity",
    "dsh",
    "cursor",
    "gemini_cli",
    "workbuddy",
    "trae_cn",
    "hermes",
    "pi",
    "omp",
    "qwen_work",
    "grok_bot",
];

#[derive(Clone)]
struct DailyRow {
    day: SharedString,
    calls: f64,
    hits: f64,
}

#[derive(Clone)]
struct AgentBarRow {
    label: SharedString,
    calls: i64,
    hit_pct: u32,
    l0: i64,
    l1: i64,
    l2: i64,
    color: u32,
}

#[derive(Clone)]
struct TierSlice {
    label: SharedString,
    value: f32,
    hits: i64,
    calls: i64,
    inv: String,
    color: u32,
}

#[derive(Clone)]
struct FlowNode {
    label: SharedString,
    color: u32,
}

pub fn render_overview_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let (_, now_epoch) = memory_core::now_iso_and_epoch();
    let is_7d = app.overview_stats_window == OverviewStatsWindow::Days7;

    let active_l0_all: Vec<&MemoryRecord> = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l0")
        .collect();
    let active_l1_all: Vec<&MemoryRecord> = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l1")
        .collect();

    let (ready_label, has_connected, has_populated) = overall_cache_readiness(
        &app.snapshot.connect_agents,
        active_l0_all.len(),
        active_l1_all.len(),
    );
    let ready_tone = if has_connected && has_populated {
        PillTone::Ok
    } else if has_connected {
        PillTone::Accent
    } else {
        PillTone::Ochre
    };
    let (wired_cnt, detected_cnt) = count_wired_agents(&app.snapshot.connect_agents);

    let primary_cta = if !has_connected {
        action_btn(
            "ov-cta-connect",
            "连接 Agent",
            BtnKind::Primary,
            Some(IconName::Plug),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.set_view(ActiveView::Connect);
                this.refresh_connect_preview(cx);
                cx.notify();
            }),
        )
    } else {
        spinner_action_btn(
            "ov-cta-sync",
            if app.is_syncing { "同步中…" } else { "立即同步" },
            BtnKind::Primary,
            Some(IconName::RefreshCw),
            true,
            app.is_syncing,
            false,
            cx.listener(|this, _, _, cx| {
                this.run_sync_all(cx);
            }),
        )
    };

    let page_pad = if compact { SPACE_PAGE_COMPACT } else { SPACE_PAGE };
    let header = h_flex()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px(px(page_pad))
        .rounded_t(px(11.))
        .bg(rgb(pal().bg_soft))
        .border_b_1()
        .border_color(rgb(pal().border))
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
                        .text_size(px(FONT_PAGE_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .flex_shrink_0()
                        .child("实时总览"),
                )
                .child(pill(
                    if has_connected {
                        format!("{ready_label} · 已接 {wired_cnt}/{detected_cnt}")
                    } else {
                        "待连接 Agent".to_string()
                    },
                    ready_tone,
                )),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    TabBar::new("ov-stats-window-tabs")
                        .segmented()
                        .selected_index(if is_7d { 0 } else { 1 })
                        .child(Tab::new().label("近 7 天"))
                        .child(Tab::new().label("全部"))
                        .on_click(cx.listener(|this, idx: &usize, _, cx| {
                            this.overview_stats_window = if *idx == 1 {
                                OverviewStatsWindow::AllTime
                            } else {
                                OverviewStatsWindow::Days7
                            };
                            cx.notify();
                        })),
                )
                .child(action_btn(
                    "ov-btn-refresh",
                    "刷新",
                    BtnKind::Ghost,
                    Some(IconName::RefreshCw),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.reload_snapshot(cx);
                    }),
                ))
                .child(primary_cta),
        );

    let hero = route_canvas::render_route_canvas(app, compact, &active_l0_all, &active_l1_all, cx);

    let total_writes = if is_7d {
        app.snapshot.cache_telemetry.total_writes_7d
    } else {
        app.snapshot.cache_telemetry.total_writes_all
    };
    let trend_card = render_trend_area_card(app, is_7d);
    let agent_bar_card = render_agent_bar_card(app, is_7d, wired_cnt, total_writes);
    let tier_donut_card = render_tier_donut_card(
        app,
        is_7d,
        active_l0_all.len(),
        active_l1_all.len(),
        wired_cnt,
        total_writes,
    );
    let sankey_card = render_flow_sankey_card(
        app,
        active_l0_all.len(),
        active_l1_all.len(),
        wired_cnt,
        total_writes,
    );

    let charts_row_1 = if compact {
        v_flex()
            .w_full()
            .gap(px(SPACE_SECTION))
            .child(trend_card)
            .child(agent_bar_card)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(SPACE_SECTION))
            .child(div().flex_1().min_w_0().child(trend_card))
            .child(div().flex_1().min_w_0().child(agent_bar_card))
            .into_any_element()
    };

    let charts_row_2 = if compact {
        v_flex()
            .w_full()
            .gap(px(SPACE_SECTION))
            .child(tier_donut_card)
            .child(sankey_card)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(SPACE_SECTION))
            .child(div().flex_1().min_w_0().child(tier_donut_card))
            .child(div().flex_1().min_w_0().child(sankey_card))
            .into_any_element()
    };

    let readiness_card = render_compact_agent_matrix(app, detected_cnt, wired_cnt, cx);
    let auto_card = render_auto_engine_strip(app, now_epoch, cx);
    let bottom_row = if compact {
        v_flex()
            .w_full()
            .gap(px(SPACE_SECTION))
            .child(readiness_card)
            .child(auto_card)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(SPACE_SECTION))
            .child(div().flex_basis(relative(0.50)).min_w_0().child(readiness_card))
            .child(div().flex_basis(relative(0.50)).min_w_0().child(auto_card))
            .into_any_element()
    };

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(header)
        .child(
            div()
                .id("overview-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(1180.))
                        .mx_auto()
                        .p(px(page_pad))
                        .gap(px(SPACE_SECTION))
                        .child(hero)
                        .child(charts_row_1)
                        .child(charts_row_2)
                        .child(bottom_row),
                ),
        )
}

fn render_trend_area_card(app: &MemoryRecallApp, is_7d: bool) -> impl IntoElement {
    let t = &app.snapshot.cache_telemetry;
    let (total_calls, total_hits, total_writes) = if is_7d {
        (t.total_calls_7d, t.total_hits_7d, t.total_writes_7d)
    } else {
        (t.total_calls_all, t.total_hits_all, t.total_writes_all)
    };
    let rate = hit_rate_pct(total_hits, total_calls).unwrap_or(0);
    let rows: Vec<DailyRow> = t
        .daily_7d
        .iter()
        .map(|p| DailyRow {
            day: SharedString::from(p.day.clone()),
            calls: p.calls as f64,
            hits: p.hits as f64,
        })
        .collect();
    let max_val = rows.iter().fold(0.0_f64, |acc, r| acc.max(r.calls).max(r.hits));

    let mut chart = AreaChart::new(rows)
        .id("ov-trend-area")
        .accessibility_label("近 7 天调用与命中趋势")
        .x(|d: &DailyRow| d.day.clone())
        .y(|d: &DailyRow| d.calls)
        .stroke(Hsla::from(rgb(pal().indigo)))
        .fill(rgba(pal().area_fill_1_rgba))
        .name("调用")
        .natural()
        .y(|d: &DailyRow| d.hits)
        .stroke(Hsla::from(rgb(pal().teal)))
        .fill(rgba(pal().area_fill_2_rgba))
        .name("命中")
        .natural()
        .x_axis(true)
        .y_axis(true)
        .y_tick_count(4)
        .grid(true)
        .appear(!app.is_demo_mode)
        .tooltip_value(|_d, _i, v| SharedString::from(format!("{} 次", v.round() as i64)));

    if max_val <= 0.0 {
        chart = chart.y_domain(0.0, 5.0);
    }

    card_surface()
        .size_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("近 7 天调用与命中趋势"),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_shrink_0()
                        .text_size(px(FONT_MONO_META))
                        .font_family(MONO_FONT)
                        .text_color(rgb(pal().ink_muted))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .child(status_dot(pal().indigo))
                                .child(format!("调用 {total_calls}")),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .child(status_dot(pal().teal))
                                .child(if total_calls > 0 {
                                    format!("命中 {total_hits} ({rate}%)")
                                } else {
                                    "命中 0".to_string()
                                }),
                        )
                        .children((total_calls == 0 && total_writes > 0).then(|| {
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .child(status_dot(pal().ochre))
                                .child(format!("写入 {total_writes}"))
                        })),
                ),
        )
        .child(div().w_full().h(px(158.)).child(chart))
}

fn render_agent_bar_card(
    app: &MemoryRecallApp,
    is_7d: bool,
    wired_cnt: usize,
    total_writes: i64,
) -> impl IntoElement {
    let palette = pal().bar_palette;
    let bars: Vec<AgentBarRow> = app
        .snapshot
        .cache_telemetry
        .by_agent
        .iter()
        .filter_map(|u| {
            let (calls, hits) = if is_7d {
                (u.calls_7d, u.hits_7d)
            } else {
                (u.calls_total, u.hits_total)
            };
            if calls <= 0 {
                return None;
            }
            let idx = ALL_OVERVIEW_AGENTS
                .iter()
                .position(|a| *a == u.agent.as_str())
                .unwrap_or(5);
            Some(AgentBarRow {
                label: SharedString::from(agent_short_name(&u.agent)),
                calls,
                hit_pct: hit_rate_pct(hits, calls).unwrap_or(0),
                l0: u.l0_hits_7d,
                l1: u.l1_hits_7d,
                l2: u.l2_hits_7d,
                color: palette[idx],
            })
        })
        .take(6)
        .collect();

    let body: AnyElement = if bars.is_empty() {
        let empty_msg = if wired_cnt > 0 && total_writes > 0 {
            format!("已接入 {wired_cnt} 个 Agent（已有 {total_writes} 次写入），暂未收到读取召回 — 重启或新开 Agent 会话触发开场 Hook / MCP 检索后自动统计。")
        } else if wired_cnt > 0 {
            format!("已接入 {wired_cnt} 个 Agent，暂未收到读取召回 — 重启或新开 Agent 会话后自动统计。")
        } else {
            "暂无 Agent 调用数据 — 接入后将自动按来源对比。".to_string()
        };
        tonal_well()
            .bg(rgb(pal().bg_soft))
            .w_full()
            .h(px(176.))
            .px(px(SPACE_4))
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .text_center()
                    .child(empty_msg),
            )
            .into_any_element()
    } else {
        let chart = BarChart::new(bars)
            .id("ov-agent-bar")
            .accessibility_label("各 Agent 调用与命中对比")
            .alignment(BarAlignment::Left)
            .band(|d: &AgentBarRow| d.label.clone())
            .value(|d: &AgentBarRow| d.calls as f64)
            .fill(|d, _, _, _| Hsla::from(rgb(d.color)))
            .label(|d: &AgentBarRow| format!("{} 次 · {}%", d.calls, d.hit_pct))
            .corner_radii(Corners::all(px(4.)))
            .grid(false)
            .value_axis(false)
            .label_axis(true)
            .padding_inner(0.38)
            .appear(!app.is_demo_mode)
            .tooltip_value(|d, v| {
                SharedString::from(format!(
                    "{} 次（命中 {}%）· L0:{} L1:{} L2:{}",
                    v.round() as i64,
                    d.hit_pct,
                    d.l0,
                    d.l1,
                    d.l2
                ))
            });
        div().w_full().h(px(158.)).child(chart).into_any_element()
    };

    card_surface()
        .size_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("各 Agent 调用与命中对比"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(if is_7d { "近 7 天" } else { "全部累计" }),
                ),
        )
        .child(body)
}

fn render_tier_donut_card(
    app: &MemoryRecallApp,
    is_7d: bool,
    l0_cnt: usize,
    l1_cnt: usize,
    wired_cnt: usize,
    total_writes: i64,
) -> impl IntoElement {
    let find = |k: &str| -> Option<&TierHitStats> {
        app.snapshot.cache_telemetry.tiers.iter().find(|t| t.tier == k)
    };
    let get = |k: &str| -> (i64, i64) {
        match find(k) {
            Some(s) if is_7d => (s.hits_7d, s.calls_7d),
            Some(s) => (s.hits_total, s.calls_total),
            None => (0, 0),
        }
    };
    let (l0_h, l0_c) = get("l0");
    let (l1_h, l1_c) = get("l1");
    let (l2_h, l2_c) = get("l2");
    let total_hits = l0_h + l1_h + l2_h;

    let slices = vec![
        TierSlice {
            label: "L0 热缓存".into(),
            value: l0_h as f32,
            hits: l0_h,
            calls: l0_c,
            inv: format!("{l0_cnt} 简报"),
            color: pal().indigo,
        },
        TierSlice {
            label: "L1 索引卡".into(),
            value: l1_h as f32,
            hits: l1_h,
            calls: l1_c,
            inv: format!("{l1_cnt} 条"),
            color: pal().teal,
        },
        TierSlice {
            label: "L2 事件库".into(),
            value: l2_h as f32,
            hits: l2_h,
            calls: l2_c,
            inv: format!("{} 会话", app.snapshot.overview.total_sessions),
            color: pal().border_strong,
        },
    ];

    let body: AnyElement = if total_hits <= 0 {
        let empty_msg = if wired_cnt > 0 && total_writes > 0 {
            format!("已接入 {wired_cnt} 个 Agent（已有 {total_writes} 次写入），暂未收到读取召回 — 重启或新开 Agent 会话触发开场 Hook / MCP 检索后自动统计。")
        } else if wired_cnt > 0 {
            format!("已接入 {wired_cnt} 个 Agent，暂未收到读取召回 — 重启或新开 Agent 会话后自动统计。")
        } else {
            "暂无命中分布 — 产生缓存读取后自动绘出占比。".to_string()
        };
        tonal_well()
            .bg(rgb(pal().bg_soft))
            .w_full()
            .h(px(172.))
            .px(px(SPACE_4))
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .text_center()
                    .child(empty_msg),
            )
            .into_any_element()
    } else {
        let active_slices: Vec<TierSlice> = slices.iter().filter(|s| s.value > 0.0).cloned().collect();
        let donut = PieChart::new(active_slices)
            .id("ov-tier-donut")
            .accessibility_label("L0 L1 L2 缓存层级命中占比")
            .inner_radius_ratio(0.58)
            .pad_angle(0.03)
            .value(|d: &TierSlice| d.value)
            .color(|d: &TierSlice| Hsla::from(rgb(d.color)))
            .tooltip_name(|d: &TierSlice| d.label.clone())
            .tooltip_value(|d, _, share| {
                SharedString::from(format!("{} 命中（{:.0}%）", d.hits, share))
            })
            .appear(!app.is_demo_mode);

        let mut legend = v_flex().flex_1().min_w_0().justify_center().gap(px(SPACE_3));
        for s in &slices {
            let pct = hit_rate_pct(s.hits, s.calls)
                .map(|p| format!("{p}%"))
                .unwrap_or_else(|| "—".to_string());
            let share = if total_hits > 0 {
                format!("{}%", ((s.hits as f64 / total_hits as f64) * 100.0).round() as u32)
            } else {
                "0%".to_string()
            };
            legend = legend.child(
                v_flex()
                    .gap(px(SPACE_1))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_INLINE))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(SPACE_INLINE))
                                    .child(status_dot(s.color))
                                    .child(
                                        div()
                                            .text_size(px(FONT_UI_SM))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(pal().ink))
                                            .child(s.label.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ink_2))
                                    .child(share),
                            ),
                    )
                    .child(
                        div()
                            .pl(px(SPACE_3))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(pal().ink_muted))
                            .child(format!("{} · 命中率 {pct}", s.inv)),
                    ),
            );
        }

        h_flex()
            .w_full()
            .h(px(172.))
            .items_center()
            .gap(px(SPACE_4))
            .child(div().w(px(170.)).h(px(170.)).flex_shrink_0().child(donut))
            .child(legend)
            .into_any_element()
    };

    card_surface()
        .size_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("L0 / L1 / L2 缓存层级占比"),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(format!("共 {total_hits} 次命中")),
                ),
        )
        .child(body)
}

fn render_flow_sankey_card(
    app: &MemoryRecallApp,
    l0_cnt: usize,
    l1_cnt: usize,
    wired_cnt: usize,
    total_writes: i64,
) -> impl IntoElement {
    let flows = &app.snapshot.cache_telemetry.tier_agent_flows;
    let body: AnyElement = if flows.is_empty() {
        let empty_msg = if wired_cnt > 0 && total_writes > 0 {
            format!("已接入 {wired_cnt} 个 Agent（已有 {total_writes} 次写入），暂未收到读取召回 — 重启或新开 Agent 会话触发开场 Hook / MCP 检索后自动统计。")
        } else if wired_cnt > 0 {
            format!("已接入 {wired_cnt} 个 Agent，暂未收到读取召回 — 重启或新开 Agent 会话后自动统计。")
        } else {
            "暂无流向数据 — 产生跨层级读写后绘出完整路径。".to_string()
        };
        tonal_well()
            .bg(rgb(pal().bg_soft))
            .w_full()
            .h(px(172.))
            .px(px(SPACE_4))
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .text_center()
                    .child(empty_msg),
            )
            .into_any_element()
    } else {
        let mut nodes = vec![
            FlowNode {
                label: "L2 原文".into(),
                color: pal().border_strong,
            },
            FlowNode {
                label: "L1 索引".into(),
                color: pal().teal,
            },
            FlowNode {
                label: "L0 热缓存".into(),
                color: pal().indigo,
            },
        ];
        let mut agent_idx: BTreeMap<String, usize> = BTreeMap::new();
        let palette = pal().bar_palette;
        for e in flows.iter().take(12) {
            if !agent_idx.contains_key(&e.agent) {
                let idx = nodes.len();
                let color_i = (idx - 3) % palette.len();
                agent_idx.insert(e.agent.clone(), idx);
                nodes.push(FlowNode {
                    label: SharedString::from(agent_short_name(&e.agent)),
                    color: palette[color_i],
                });
            }
        }

        let l1_out: f64 = flows
            .iter()
            .filter(|e| e.tier == "l1")
            .map(|e| e.count as f64)
            .sum();
        let l0_out: f64 = flows
            .iter()
            .filter(|e| e.tier == "l0")
            .map(|e| e.count as f64)
            .sum();

        let mut links: Vec<SankeyLink> = Vec::new();
        if l1_out > 0.0 || l1_cnt > 0 {
            let v = (l1_out + l0_out).max(l1_cnt as f64).max(1.0);
            links.push(SankeyLink::new(0, 1, v));
        }
        if l0_out > 0.0 || l0_cnt > 0 {
            let src = if l1_out > 0.0 || l1_cnt > 0 { 1 } else { 0 };
            links.push(SankeyLink::new(src, 2, l0_out.max(l0_cnt as f64).max(1.0)));
        }
        for e in flows.iter().take(12) {
            if e.count <= 0 {
                continue;
            }
            let src = match e.tier.as_str() {
                "l0" => 2,
                "l1" => 1,
                _ => 0,
            };
            if let Some(&dst) = agent_idx.get(&e.agent) {
                links.push(SankeyLink::new(src, dst, e.count as f64));
            }
        }

        let chart = SankeyChart::new(nodes, links)
            .id("ov-flow-sankey")
            .accessibility_label("记忆从 L2 到 L1 到 L0 再到各 Agent 的流向")
            .value_scale(SankeyValueScale::Sqrt)
            .node_width(10.0)
            .node_padding(12.0)
            .node_corner_radius(px(3.))
            .link_opacity(0.32)
            .min_link_width(2.0)
            .node_color(|n: &FlowNode| Hsla::from(rgb(n.color)))
            .node_label(|n: &FlowNode| n.label.clone())
            .tooltip_name(|n: &FlowNode| n.label.clone())
            .tooltip_value(|_n, v| SharedString::from(format!("{:.0}", v)))
            .appear(!app.is_demo_mode);

        div().w_full().h(px(172.)).px(px(SPACE_2)).child(chart).into_any_element()
    };

    card_surface()
        .size_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("记忆流向（L2 → L1 → L0 → Agent）"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("开方缩放"),
                ),
        )
        .child(body)
}

fn render_compact_agent_matrix(
    app: &MemoryRecallApp,
    detected_cnt: usize,
    wired_cnt: usize,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut display_agents: Vec<&str> = ALL_OVERVIEW_AGENTS
        .iter()
        .copied()
        .filter(|id| {
            app.snapshot
                .connect_agents
                .iter()
                .any(|a| a.agent == *id && a.detected)
                || app
                    .snapshot
                    .sources
                    .iter()
                    .any(|s| s.source == *id && s.session_count > 0)
        })
        .collect();
    if display_agents.is_empty() {
        display_agents.extend_from_slice(&ALL_OVERVIEW_AGENTS[..6]);
    }
    let mut rows = v_flex().w_full();
    for (idx, agent_id) in display_agents.iter().enumerate() {
        let st = app.snapshot.connect_agents.iter().find(|a| a.agent == *agent_id);
        let detected = st.map(|s| s.detected).unwrap_or(false);
        let mcp_supported = st.map(|s| s.mcp_supported).unwrap_or(true);
        let hook_supported = st.map(|s| s.hook_supported).unwrap_or(false);
        let capture_only = detected && !mcp_supported && !hook_supported;
        let mcp = st.map(|s| s.mcp_configured).unwrap_or(false);
        let hook = st.map(|s| s.hook_enabled).unwrap_or(false);
        let skill = st.map(|s| s.skill_installed).unwrap_or(false);
        let wired = detected && (mcp || hook || skill);
        let dot_col = if wired {
            pal().ok_dot
        } else if capture_only {
            pal().teal
        } else if detected {
            pal().star_gold
        } else {
            pal().dot_idle
        };

        let mut tags = h_flex().flex_1().min_w_0().items_center().gap(px(4.)).flex_wrap();
        if hook {
            tags = tags.child(pill(
                if *agent_id == "trae_cn" { "Hook 采集" } else { "L0 注入" },
                PillTone::Teal,
            ));
        }
        if mcp {
            tags = tags.child(pill("MCP", PillTone::Ok));
        }
        if skill {
            tags = tags.child(pill("Skill", PillTone::Neutral));
        }
        if capture_only {
            tags = tags.child(pill("仅采集", PillTone::Neutral));
        } else if !wired && detected {
            tags = tags.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child("未接入"),
            );
        } else if !detected {
            tags = tags.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child("未检测"),
            );
        }

        let trailing: AnyElement = if wired {
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child("已生效")
                .into_any_element()
        } else if capture_only {
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child("采集就绪")
                .into_any_element()
        } else if detected {
            let target = (*agent_id).to_string();
            action_btn(
                SharedString::from(format!("ov-m-conn-{agent_id}")),
                "去连接",
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_connect_agent(target.clone(), cx);
                }),
            )
            .into_any_element()
        } else {
            div().into_any_element()
        };

        let mut r = h_flex()
            .w_full()
            .min_h(px(34.))
            .py(px(SPACE_1))
            .items_center()
            .gap(px(SPACE_2));
        if idx > 0 {
            r = r.border_t_1().border_color(rgb(pal().border_soft));
        }
        rows = rows.child(
            r.child(
                h_flex()
                    .w(px(106.))
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(status_dot(dot_col))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if detected { pal().ink } else { pal().ink_muted }))
                            .child(agent_short_name(agent_id)),
                    ),
            )
            .child(tags)
            .child(trailing),
        );
    }

    card_surface()
        .size_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_baseline()
                        .gap(px(SPACE_2))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child("Agent 生效通路"),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(format!("已接 {wired_cnt}/{detected_cnt}")),
                        ),
                )
                .child(action_btn(
                    "ov-go-connect",
                    "管理连接 →",
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Connect);
                        this.refresh_connect_preview(cx);
                        cx.notify();
                    }),
                )),
        )
        .child(rows)
}

fn render_auto_engine_strip(
    app: &MemoryRecallApp,
    now_epoch: i64,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mode_label = match app.snapshot.config.auto_organize.mode {
        AutoOrganizeMode::Auto => ("后台自动整理：开启", PillTone::Ok),
        AutoOrganizeMode::Remind => ("后台整理：仅提醒", PillTone::Accent),
        AutoOrganizeMode::Off => ("后台整理：关闭", PillTone::Neutral),
    };
    let runs: Vec<_> = app.snapshot.recent_organize_runs.iter().take(3).collect();

    let mut list = v_flex().w_full().gap(px(0.));
    if runs.is_empty() {
        list = list.child(
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(17.))
                        .text_color(rgb(pal().ink_muted))
                        .child("暂无自动更新记录。达到增量阈值后，后台会自动提炼并淘汰过时记忆。"),
                ),
        );
    } else {
        for (idx, run) in runs.iter().enumerate() {
            let rolled = app.rolled_back_runs.contains(&run.id);
            let can_rb = organize_run_can_rollback(run) && !rolled;
            let rid = run.id.clone();
            let proj = run.project.clone();
            let proj_go = run.project.clone();

            let mut r = h_flex()
                .w_full()
                .py(px(SPACE_2))
                .items_center()
                .justify_between()
                .gap(px(SPACE_2));
            if idx > 0 {
                r = r.border_t_1().border_color(rgb(pal().border_soft));
            }
            list = list.child(
                r.child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap(px(SPACE_1))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_size(px(FONT_MONO_META))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal().ink))
                                        .truncate()
                                        .child(run.project.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .flex_shrink_0()
                                        .child(format_relative_age(run.created_epoch, now_epoch)),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_2))
                                .child(organize_run_summary(run)),
                        ),
                )
                .child(if can_rb {
                    action_btn(
                        SharedString::from(format!("ov-rb-{rid}")),
                        "撤回简报",
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.rollback_auto_run_brief(rid.clone(), proj.clone(), cx);
                        }),
                    )
                } else {
                    action_btn(
                        SharedString::from(format!("ov-run-open-{rid}")),
                        "查看",
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.open_project(proj_go.clone(), ProjectTab::Context, cx);
                        }),
                    )
                }),
            );
        }
    }

    card_surface()
        .size_full()
        .gap(px(SPACE_WELL))
        .justify_between()
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_WELL))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child("后台自治动态"),
                        )
                        .child(pill(mode_label.0, mode_label.1)),
                )
                .child(list),
        )
        .child(
            h_flex()
                .w_full()
                .pt(px(SPACE_WELL))
                .border_t_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .justify_between()
                .child(action_btn(
                    "ov-open-auto-settings",
                    "调整策略 →",
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Settings);
                        this.request_settings_scroll_auto();
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "ov-open-cache-inspect",
                    "抽检记忆缓存 →",
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.open_project(this.active_project.clone(), ProjectTab::Context, cx);
                    }),
                )),
        )
}
