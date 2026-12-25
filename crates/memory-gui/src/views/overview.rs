//! View 0 (Default Home): Multi-Tier Cache Overview (`缓存总览`).
//!
//! Answers three questions above the fold:
//! 1. Is the L0/L1/L2 cache active, and in which coding agents?
//! 2. What real content lives in L0 (briefs), L1 (cards), and L2 (events)?
//! 3. How many real calls / hits have occurred across Hooks, MCP, and CLI?

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{
    truncate_chars, AgentCacheUsage, AgentConnectStatus, CacheEventRecord, MemoryRecord,
    TierHitStats,
};

use crate::app::MemoryRecallApp;
use crate::state::{
    cache_channel_label, cache_tier_label, format_relative_age, hit_rate_pct, is_curated_project,
    is_hidden_project, merge_projects_with_custom, overall_cache_readiness, short_date,
    short_hhmm, ActiveView, OverviewContentScope, OverviewStatsWindow, ProjectTab,
};
use crate::theme::{
    action_btn, agent_short_name, card_surface, memory_kind_label, memory_kind_tone, pill,
    spinner_action_btn, status_dot, tonal_well, BtnKind, PillTone, BG_HOVER, BG_SOFT, BG_WELL,
    BORDER, BORDER_SOFT, BORDER_STRONG, DOT_IDLE, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META,
    FONT_PAGE_TITLE, FONT_UI_SM, INDIGO, INDIGO_ACTIVE, INK, INK_2, INK_FOCAL, INK_MUTED,
    MONO_FONT, OK, OK_DOT, STAR_GOLD, TEAL,
};

const AGENT_ORDER: [&str; 6] = [
    "claude",
    "codex",
    "zcode",
    "opencode",
    "antigravity",
    "dsh",
];

pub fn render_overview_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let (_, now_epoch) = memory_core::now_iso_and_epoch();
    let telemetry = &app.snapshot.cache_telemetry;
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
    let active_l1_project: Vec<&MemoryRecord> = app
        .snapshot
        .active_memories
        .iter()
        .filter(|m| m.tier == "l1")
        .collect();
    let project_l0 = app
        .snapshot
        .active_memories
        .iter()
        .find(|m| m.tier == "l0");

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
    let detected_cnt = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected)
        .count();
    let wired_cnt = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected && (a.mcp_configured || a.hook_enabled || a.skill_installed))
        .count();

    let (win_calls, win_hits) = if is_7d {
        (telemetry.total_calls_7d, telemetry.total_hits_7d)
    } else {
        (telemetry.total_calls_all, telemetry.total_hits_all)
    };
    let summary_text = if win_calls > 0 {
        let rate = hit_rate_pct(win_hits, win_calls).unwrap_or(0);
        format!(
            "{}调用 {} 次 · 命中率 {}%",
            if is_7d { "近 7 天" } else { "累计" },
            win_calls,
            rate
        )
    } else {
        "等待首次 Agent 调用".to_string()
    };

    let primary_cta = if !has_connected {
        action_btn(
            "ov-cta-connect",
            "接入 Agent",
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
    } else if project_l0.is_none() && !app.active_project.is_empty() {
        action_btn(
            "ov-cta-gen-l0",
            "AI 生成简报",
            BtnKind::Primary,
            Some(IconName::Sparkles),
            true,
            false,
            cx.listener(|this, _, window, cx| {
                this.open_organize_modal(true, window, cx);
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

    let header = h_flex()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px(px(18.))
        .bg(rgb(BG_SOFT))
        .border_b_1()
        .border_color(rgb(BORDER))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(FONT_PAGE_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK_FOCAL))
                        .flex_shrink_0()
                        .child("缓存总览"),
                )
                .child(pill(
                    if has_connected {
                        format!("{ready_label} · 已接 {wired_cnt}/{detected_cnt}")
                    } else {
                        ready_label.to_string()
                    },
                    ready_tone,
                )),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .when(!compact, |el| {
                    el.child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(INK_MUTED))
                            .whitespace_nowrap()
                            .child(summary_text.clone()),
                    )
                })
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

    let agent_card = render_agent_matrix_card(app, detected_cnt, wired_cnt, now_epoch, is_7d, cx);
    let stats_card = render_stats_card(
        app,
        active_l0_all.len(),
        active_l0_all.iter().map(|m| m.token_estimate).sum(),
        active_l1_all.len(),
        active_l1_all.iter().filter(|m| m.auto_load).count(),
        is_7d,
        cx,
    );

    let band1 = if compact {
        v_flex()
            .w_full()
            .gap(px(14.))
            .child(agent_card)
            .child(stats_card)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(14.))
            .child(div().flex_basis(relative(0.57)).min_w_0().child(agent_card))
            .child(div().flex_basis(relative(0.43)).min_w_0().child(stats_card))
            .into_any_element()
    };

    let band2 = render_content_preview_card(
        app,
        compact,
        project_l0,
        &active_l0_all,
        &active_l1_project,
        &active_l1_all,
        cx,
    );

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
                        .max_w(px(1160.))
                        .mx_auto()
                        .p(px(if compact { 12. } else { 14. }))
                        .gap(px(12.))
                        .when(compact, |el| {
                            el.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_CAPTION))
                                    .text_color(rgb(INK_MUTED))
                                    .child(summary_text),
                            )
                        })
                        .child(band1)
                        .child(band2),
                ),
        )
}

fn render_agent_matrix_card(
    app: &MemoryRecallApp,
    detected_cnt: usize,
    wired_cnt: usize,
    now_epoch: i64,
    is_7d: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let usage_by_agent = &app.snapshot.cache_telemetry.by_agent;

    let mut rows = v_flex().w_full();
    for (idx, agent_id) in AGENT_ORDER.iter().enumerate() {
        let status = app
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == *agent_id);
        let usage = usage_by_agent.iter().find(|u| u.agent == *agent_id);
        rows = rows.child(render_agent_row(
            *agent_id,
            status,
            usage,
            idx > 0,
            now_epoch,
            is_7d,
            cx,
        ));
    }

    // Optional quiet footer row summarizing unattributed CLI / MCP / Hook traffic
    let (other_calls, other_hits) = usage_by_agent
        .iter()
        .filter(|u| !AGENT_ORDER.contains(&u.agent.as_str()))
        .fold((0i64, 0i64), |(c, h), u| {
            if is_7d {
                (c + u.calls_7d, h + u.hits_7d)
            } else {
                (c + u.calls_total, h + u.hits_total)
            }
        });

    let mut card = card_surface()
        .size_full()
        .p(px(12.))
        .gap(px(6.))
        .justify_between()
        .child(
            v_flex()
                .w_full()
                .gap(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_baseline()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(INK_FOCAL))
                                        .child("Agent 生效矩阵"),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(INK_MUTED))
                                        .child(format!("已安装 {detected_cnt}/6 · 已接入 {wired_cnt}")),
                                ),
                        )
                        .child(action_btn(
                            "ov-manage-connect",
                            "管理接入 →",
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
                .child(rows),
        );

    let legend = h_flex()
        .w_full()
        .pt(px(7.))
        .border_t_1()
        .border_color(rgb(BORDER_SOFT))
        .items_center()
        .justify_between()
        .gap(px(8.))
        .flex_wrap()
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(INK_MUTED))
        .child(
            h_flex()
                .items_center()
                .gap(px(10.))
                .child(h_flex().items_center().gap(px(4.)).child(status_dot(OK_DOT)).child("近期命中"))
                .child(h_flex().items_center().gap(px(4.)).child(status_dot(INDIGO)).child("已接待调"))
                .child(h_flex().items_center().gap(px(4.)).child(status_dot(STAR_GOLD)).child("待接入")),
        );

    if other_calls > 0 {
        let rate = hit_rate_pct(other_hits, other_calls).unwrap_or(0);
        card = card.child(
            legend.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .child(format!("其他 CLI {other_calls} 次 · {rate}%")),
            ),
        );
    } else {
        card = card.child(legend);
    }

    card
}

fn render_agent_row(
    agent_id: &'static str,
    status: Option<&AgentConnectStatus>,
    usage: Option<&AgentCacheUsage>,
    with_top_border: bool,
    now_epoch: i64,
    is_7d: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let detected = status.map(|s| s.detected).unwrap_or(false);
    let mcp = status.map(|s| s.mcp_configured).unwrap_or(false);
    let hook = status.map(|s| s.hook_enabled).unwrap_or(false);
    let hook_supported = status
        .map(|s| s.hook_supported)
        .unwrap_or_else(|| matches!(agent_id, "claude" | "codex" | "zcode"));
    let prompt_recall = status.map(|s| s.prompt_recall_enabled).unwrap_or(false);
    let skill = status.map(|s| s.skill_installed).unwrap_or(false);
    let wired = detected && (mcp || hook || skill);

    let (calls, hits) = match usage {
        Some(u) if is_7d => (u.calls_7d, u.hits_7d),
        Some(u) => (u.calls_total, u.hits_total),
        None => (0, 0),
    };
    let last_epoch = usage.map(|u| u.last_active_epoch).unwrap_or(0);

    let dot_color = if calls > 0 && hits > 0 {
        OK_DOT
    } else if wired {
        INDIGO
    } else if detected {
        STAR_GOLD
    } else {
        DOT_IDLE
    };

    let mut caps = h_flex().min_w_0().flex_1().items_center().gap(px(5.)).flex_wrap();
    if hook_supported {
        if hook {
            caps = caps.child(pill("L0 开场注入", PillTone::Teal));
            if prompt_recall {
                caps = caps.child(pill("L2 召回", PillTone::Accent));
            }
        } else if detected {
            caps = caps.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .child("未开 Hook"),
            );
        }
        if mcp {
            caps = caps.child(pill("MCP", PillTone::Ok));
        }
        if skill {
            caps = caps.child(pill("Skill", PillTone::Neutral));
        }
    } else {
        if mcp {
            caps = caps.child(pill("MCP (L0–L2)", PillTone::Ok));
        }
        if skill {
            caps = caps.child(pill("Skill", PillTone::Neutral));
        }
        if detected {
            caps = caps.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .child("按需检索"),
            );
        }
    }
    if !detected {
        caps = caps.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(INK_MUTED))
                .child("—"),
        );
    }

    let trailing: AnyElement = if calls > 0 {
        let rate = hit_rate_pct(hits, calls).unwrap_or(0);
        v_flex()
            .flex_shrink_0()
            .items_end()
            .gap(px(1.))
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if hits > 0 { OK } else { INK_2 }))
                    .whitespace_nowrap()
                    .child(format!("{calls} 次 · {rate}%")),
            )
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .whitespace_nowrap()
                    .child(format_relative_age(last_epoch, now_epoch)),
            )
            .into_any_element()
    } else if wired {
        div()
            .flex_shrink_0()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(INK_MUTED))
            .whitespace_nowrap()
            .child("已就绪 · 待调用")
            .into_any_element()
    } else if detected {
        let target_id = agent_id.to_string();
        action_btn(
            SharedString::from(format!("ov-go-connect-{agent_id}")),
            "去接入",
            BtnKind::Ghost,
            None,
            true,
            false,
            cx.listener(move |this, _, _, cx| {
                this.open_connect_agent(target_id.clone(), cx);
            }),
        )
        .into_any_element()
    } else {
        div()
            .flex_shrink_0()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(INK_MUTED))
            .whitespace_nowrap()
            .child("未检测")
            .into_any_element()
    };

    let mut row = h_flex()
        .w_full()
        .min_h(px(38.))
        .py(px(5.))
        .items_center()
        .gap(px(10.));
    if with_top_border {
        row = row.border_t_1().border_color(rgb(BORDER_SOFT));
    }

    row.child(
        h_flex()
            .w(px(112.))
            .flex_shrink_0()
            .items_center()
            .gap(px(7.))
            .child(status_dot(dot_color))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if detected { INK } else { INK_MUTED }))
                    .child(agent_short_name(agent_id)),
            ),
    )
    .child(caps)
    .child(trailing)
}

fn render_stats_card(
    app: &MemoryRecallApp,
    l0_cnt: usize,
    l0_tokens: i64,
    l1_cnt: usize,
    l1_auto_cnt: usize,
    is_7d: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let telemetry = &app.snapshot.cache_telemetry;
    let ov = &app.snapshot.overview;
    let win_idx = if is_7d { 0 } else { 1 };

    let find_tier = |key: &str| telemetry.tiers.iter().find(|t| t.tier == key);
    let l0_row = render_tier_stat_row(
        "L0 热缓存 · 0-Hop",
        format!(
            "{l0_cnt} 份简报 · ~{l0_tokens} tok{}",
            last_hit_suffix(find_tier("l0"))
        ),
        find_tier("l0"),
        is_7d,
        INDIGO,
        false,
    );
    let l1_row = render_tier_stat_row(
        "L1 索引卡 · 1-Hop",
        format!(
            "{l1_cnt} 条活跃（{l1_auto_cnt} 自动）· 待审 {}{}",
            ov.pending_memories,
            last_hit_suffix(find_tier("l1"))
        ),
        find_tier("l1"),
        is_7d,
        TEAL,
        true,
    );
    let l2_row = render_tier_stat_row(
        "L2 事件日志 · 全文",
        format!(
            "{} 会话 · {} 条事件{}",
            ov.total_sessions,
            ov.total_events,
            last_hit_suffix(find_tier("l2"))
        ),
        find_tier("l2"),
        is_7d,
        BORDER_STRONG,
        true,
    );

    let recent: Vec<&CacheEventRecord> = telemetry.recent_events.iter().take(5).collect();
    let mut recent_col = v_flex().w_full().gap(px(2.));
    if recent.is_empty() {
        recent_col = recent_col.child(
            tonal_well()
                .bg(rgb(BG_SOFT))
                .p(px(10.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(17.))
                        .text_color(rgb(INK_MUTED))
                        .child("尚无调用记录 — 在已接入的 Agent 中新开对话或发起检索后，真实命中会实时显示在这里。"),
                ),
        );
    } else {
        for (idx, ev) in recent.iter().enumerate() {
            let tier_color = match ev.tier.as_str() {
                "l0" => INDIGO_ACTIVE,
                "l1" => TEAL,
                _ => INK_2,
            };
            let mut r = h_flex()
                .w_full()
                .py(px(3.5))
                .items_center()
                .gap(px(7.))
                .text_size(px(FONT_CAPTION));
            if idx > 0 {
                r = r.border_t_1().border_color(rgb(BORDER_SOFT));
            }
            let proj_label = if ev.project.is_empty() {
                "全局".to_string()
            } else {
                ev.project.clone()
            };
            recent_col = recent_col.child(
                r.child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tier_color))
                        .flex_shrink_0()
                        .child(format!("[{}]", cache_tier_label(&ev.tier))),
                )
                .child(
                    div()
                        .text_color(rgb(INK))
                        .font_weight(FontWeight::MEDIUM)
                        .flex_shrink_0()
                        .child(agent_short_name(&ev.agent)),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INK_MUTED))
                        .flex_shrink_0()
                        .child(cache_channel_label(&ev.channel)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INK_MUTED))
                        .child(proj_label),
                )
                .child(status_dot(if ev.hit { OK_DOT } else { DOT_IDLE }))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INK_MUTED))
                        .flex_shrink_0()
                        .child(short_hhmm(&ev.created_at)),
                ),
            );
        }
    }

    card_surface()
        .size_full()
        .p(px(12.))
        .gap(px(7.))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK_FOCAL))
                        .child("调用与命中统计"),
                )
                .child(
                    TabBar::new("ov-stats-window-tabs")
                        .segmented()
                        .selected_index(win_idx)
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
                ),
        )
        .child(
            v_flex()
                .w_full()
                .child(l0_row)
                .child(l1_row)
                .child(l2_row),
        )
        .child(
            v_flex()
                .w_full()
                .pt(px(8.))
                .border_t_1()
                .border_color(rgb(BORDER_SOFT))
                .gap(px(5.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK_2))
                                .child("最近缓存调用"),
                        )
                        .child(action_btn(
                            "ov-open-mcp-log",
                            "完整日志 →",
                            BtnKind::Ghost,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.open_dev_mcp_log(cx);
                            }),
                        )),
                )
                .child(recent_col),
        )
}

fn last_hit_suffix(stats: Option<&TierHitStats>) -> String {
    match stats.and_then(|s| s.last_hit_at.as_deref()) {
        Some(ts) => format!(" · 最近命中 {}", short_hhmm(ts)),
        None => String::new(),
    }
}

fn render_tier_stat_row(
    label: &'static str,
    sub: String,
    stats: Option<&TierHitStats>,
    is_7d: bool,
    bar_color: u32,
    with_top_border: bool,
) -> impl IntoElement {
    let (calls, hits) = match stats {
        Some(s) if is_7d => (s.calls_7d, s.hits_7d),
        Some(s) => (s.calls_total, s.hits_total),
        None => (0, 0),
    };
    let ratio = if calls > 0 {
        (hits as f32 / calls as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let right_text = if calls > 0 {
        let pct = hit_rate_pct(hits, calls).unwrap_or(0);
        format!("{hits}/{calls} 命中 ({pct}%)")
    } else {
        "0 次调用".to_string()
    };

    let mut row = v_flex().w_full().py(px(5.)).gap(px(4.));
    if with_top_border {
        row = row.border_t_1().border_color(rgb(BORDER_SOFT));
    }

    row.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(INK))
                    .child(label),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(if calls > 0 { INK_2 } else { INK_MUTED }))
                    .whitespace_nowrap()
                    .child(right_text),
            ),
    )
    .child(
        div()
            .w_full()
            .h(px(4.))
            .rounded_full()
            .bg(rgb(BG_WELL))
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(if calls > 0 { ratio.max(0.03) } else { 0.0 }))
                    .rounded_full()
                    .bg(rgb(bar_color)),
            ),
    )
    .child(
        div()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(INK_MUTED))
            .truncate()
            .child(sub),
    )
}

fn render_content_preview_card(
    app: &MemoryRecallApp,
    compact: bool,
    project_l0: Option<&MemoryRecord>,
    active_l0_all: &[&MemoryRecord],
    active_l1_project: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let is_proj = app.overview_content_scope == OverviewContentScope::Project;
    let scope_idx = if is_proj { 0 } else { 1 };

    let all_merged = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let curated_chips: Vec<_> = all_merged
        .iter()
        .filter(|p| p.project != app.active_project && is_curated_project(p, &app.snapshot.config))
        .collect();
    let quick_chips: Vec<String> = if curated_chips.is_empty() {
        all_merged
            .iter()
            .filter(|p| p.project != app.active_project && !is_hidden_project(&p.project, &app.snapshot.config))
            .take(3)
            .map(|p| p.project.clone())
            .collect()
    } else {
        curated_chips
            .into_iter()
            .take(3)
            .map(|p| p.project.clone())
            .collect()
    };

    let mut left_controls = h_flex()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        .flex_wrap()
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK_FOCAL))
                .child("缓存内容预览"),
        )
        .child(
            TabBar::new("ov-content-scope-tabs")
                .segmented()
                .selected_index(scope_idx)
                .child(Tab::new().label("聚焦项目"))
                .child(Tab::new().label("全库汇总"))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.overview_content_scope = if *idx == 1 {
                        OverviewContentScope::All
                    } else {
                        OverviewContentScope::Project
                    };
                    cx.notify();
                })),
        );

    if is_proj {
        let proj_label = if all_merged.is_empty() || app.active_project.is_empty() {
            "暂无项目".to_string()
        } else {
            app.active_project.clone()
        };
        left_controls = left_controls.child(
            div()
                .id("ov-proj-picker-btn")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.))
                .h(px(28.))
                .px(px(9.))
                .rounded(px(7.))
                .bg(rgb(BG_SOFT))
                .border_1()
                .border_color(rgb(BORDER))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(BG_HOVER)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_project_picker(window, cx);
                }))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                        .max_w(px(170.))
                        .truncate()
                        .child(proj_label),
                )
                .child(Icon::new(IconName::ChevronDown).xsmall().text_color(rgb(INK_MUTED))),
        );
        if !compact {
            for chip_proj in quick_chips {
                let target = chip_proj.clone();
                left_controls = left_controls.child(
                    div()
                        .id(SharedString::from(format!("ov-chip-{chip_proj}")))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded_full()
                        .bg(rgb(BG_WELL))
                        .text_size(px(FONT_CAPTION))
                        .font_family(MONO_FONT)
                        .text_color(rgb(INK_2))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(BG_HOVER)).text_color(rgb(INK)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focus_overview_project(target.clone(), cx);
                        }))
                        .child(truncate_chars(&chip_proj, 18)),
                );
            }
        }
        if app.snapshot.active_project_static_synced {
            left_controls = left_controls.child(pill(
                "已同步 .ai-memory/（静态文件不计命中）",
                PillTone::Neutral,
            ));
        }
    }

    let right_controls = h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.))
        .child(action_btn(
            "ov-btn-organize",
            "AI 整理记忆",
            BtnKind::Ghost,
            Some(IconName::Sparkles),
            true,
            false,
            cx.listener(|this, _, window, cx| {
                this.open_organize_modal(true, window, cx);
            }),
        ))
        .child(action_btn(
            "ov-btn-open-project",
            "项目记忆 →",
            BtnKind::Ghost,
            None,
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.open_project(this.active_project.clone(), ProjectTab::Context, cx);
            }),
        ));

    let col_l0 = render_l0_column(app, is_proj, project_l0, active_l0_all, cx);
    let col_l1 = render_l1_column(app, is_proj, active_l1_project, active_l1_all, cx);
    let col_l2 = render_l2_column(app, is_proj, cx);

    let columns = if compact {
        v_flex()
            .w_full()
            .border_t_1()
            .border_color(rgb(BORDER_SOFT))
            .child(div().w_full().py(px(12.)).border_b_1().border_color(rgb(BORDER_SOFT)).child(col_l0))
            .child(div().w_full().py(px(12.)).border_b_1().border_color(rgb(BORDER_SOFT)).child(col_l1))
            .child(div().w_full().pt(px(12.)).child(col_l2))
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .border_t_1()
            .border_color(rgb(BORDER_SOFT))
            .pt(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr(px(14.))
                    .border_r_1()
                    .border_color(rgb(BORDER_SOFT))
                    .child(col_l0),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(14.))
                    .border_r_1()
                    .border_color(rgb(BORDER_SOFT))
                    .child(col_l1),
            )
            .child(div().flex_1().min_w_0().pl(px(14.)).child(col_l2))
            .into_any_element()
    };

    card_surface()
        .w_full()
        .p(px(12.))
        .gap(px(10.))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .child(left_controls)
                .child(right_controls),
        )
        .child(columns)
}

fn render_l0_column(
    app: &MemoryRecallApp,
    is_proj: bool,
    project_l0: Option<&MemoryRecord>,
    active_l0_all: &[&MemoryRecord],
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let badge_text = if is_proj {
        project_l0
            .map(|m| format!("~{} tok", m.token_estimate))
            .unwrap_or_else(|| "未生成".to_string())
    } else {
        format!("{} 份简报", active_l0_all.len())
    };

    let mut col = v_flex().w_full().min_w_0().gap(px(9.)).child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INDIGO_ACTIVE))
                    .child("L0 热缓存（开场直载）"),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(INK_MUTED))
                    .whitespace_nowrap()
                    .child(badge_text),
            ),
    );

    if is_proj {
        if let Some(l0) = project_l0 {
            let proj_id = app.active_project.clone();
            col = col
                .child(
                    tonal_well()
                        .bg(rgb(BG_SOFT))
                        .p(px(10.))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .line_height(px(19.))
                                .text_color(rgb(INK))
                                .child(truncate_chars(l0.body.trim(), 360)),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(INK_MUTED))
                                .child(format!("更新于 {}", short_date(&l0.updated_at))),
                        )
                        .child(action_btn(
                            "ov-edit-brief",
                            "编辑简报",
                            BtnKind::Ghost,
                            None,
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.open_project_brief_editor(proj_id.clone(), cx);
                            }),
                        )),
                );
        } else {
            col = col.child(
                tonal_well()
                    .bg(rgb(BG_SOFT))
                    .p(px(11.))
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .line_height(px(17.))
                            .text_color(rgb(INK_MUTED))
                            .child("当前项目尚未生成 L0 热简报，开场时暂无可直载的硬事实缓存。"),
                    )
                    .child(action_btn(
                        "ov-gen-l0-inline",
                        "AI 生成 L0",
                        BtnKind::Secondary,
                        Some(IconName::Sparkles),
                        true,
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.open_organize_modal(true, window, cx);
                        }),
                    )),
            );
        }
    } else if active_l0_all.is_empty() {
        col = col.child(
            tonal_well()
                .bg(rgb(BG_SOFT))
                .p(px(11.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(INK_MUTED))
                        .child("暂未生成任何项目的 L0 热简报。"),
                ),
        );
    } else {
        for (idx, l0) in active_l0_all.iter().take(4).enumerate() {
            let pid = l0.project.clone();
            let mut item = v_flex()
                .id(SharedString::from(format!("ov-l0-all-{idx}")))
                .w_full()
                .py(px(6.))
                .px(px(6.))
                .rounded(px(6.))
                .gap(px(2.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(BG_HOVER)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_project(pid.clone(), ProjectTab::Context, cx);
                }));
            if idx > 0 {
                item = item.border_t_1().border_color(rgb(BORDER_SOFT));
            }
            col = col.child(
                item.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK))
                                .truncate()
                                .child(l0.project.clone()),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(INK_MUTED))
                                .flex_shrink_0()
                                .child(format!("~{} tok", l0.token_estimate)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(16.))
                        .text_color(rgb(INK_2))
                        .child(truncate_chars(l0.body.trim(), 96)),
                ),
            );
        }
    }

    col
}

fn render_l1_column(
    app: &MemoryRecallApp,
    is_proj: bool,
    active_l1_project: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut cards: Vec<&MemoryRecord> = if is_proj {
        active_l1_project.to_vec()
    } else {
        active_l1_all.to_vec()
    };
    cards.sort_by(|a, b| {
        b.auto_load
            .cmp(&a.auto_load)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    let auto_cnt = cards.iter().filter(|c| c.auto_load).count();
    let max_items = if is_proj { 4 } else { 5 };

    let mut col = v_flex().w_full().min_w_0().gap(px(8.)).child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEAL))
                    .child("L1 索引卡（高频召回）"),
            )
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .whitespace_nowrap()
                    .child(format!("{} 条活跃 · {auto_cnt} 自动", cards.len())),
            ),
    );

    if cards.is_empty() {
        let native_hint = is_proj && !app.snapshot.project_native_memories.is_empty();
        col = col.child(
            tonal_well()
                .bg(rgb(BG_SOFT))
                .p(px(11.))
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(17.))
                        .text_color(rgb(INK_MUTED))
                        .child(if native_hint {
                            format!(
                                "暂无活跃 L1 卡片，但检测到 {} 条 Agent 原生记忆可供融合提炼。",
                                app.snapshot.project_native_memories.len()
                            )
                        } else {
                            "暂无活跃 L1 记忆卡。通过 AI 整理或手动「记一条」沉淀高频决策。".to_string()
                        }),
                )
                .child(action_btn(
                    "ov-gen-l1-inline",
                    "AI 提炼卡片",
                    BtnKind::Secondary,
                    Some(IconName::Sparkles),
                    true,
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.open_organize_modal(true, window, cx);
                    }),
                )),
        );
    } else {
        for (idx, card) in cards.iter().take(max_items).enumerate() {
            let pid = if card.project.is_empty() {
                app.active_project.clone()
            } else {
                card.project.clone()
            };
            let mut item = v_flex()
                .id(SharedString::from(format!("ov-l1-card-{idx}")))
                .w_full()
                .py(px(6.))
                .px(px(6.))
                .rounded(px(6.))
                .gap(px(3.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(BG_HOVER)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_project(pid.clone(), ProjectTab::Context, cx);
                }));
            if idx > 0 {
                item = item.border_t_1().border_color(rgb(BORDER_SOFT));
            }
            let mut top = h_flex()
                .w_full()
                .items_center()
                .gap(px(6.))
                .child(pill(memory_kind_label(&card.kind), memory_kind_tone(&card.kind)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(INK))
                        .child(card.title.clone()),
                );
            if card.auto_load {
                top = top.child(
                    div()
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INDIGO_ACTIVE))
                        .flex_shrink_0()
                        .child("自动"),
                );
            }
            let sub_text = if !is_proj && !card.project.is_empty() {
                format!("{} · {}", card.project, truncate_chars(card.summary.trim(), 52))
            } else {
                truncate_chars(card.summary.trim(), 68)
            };
            col = col.child(
                item.child(top).child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(INK_MUTED))
                                .child(sub_text),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(INK_MUTED))
                                .flex_shrink_0()
                                .child(format!("~{}", card.token_estimate)),
                        ),
                ),
            );
        }
    }

    col
}

fn render_l2_column(
    app: &MemoryRecallApp,
    is_proj: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let sessions: Vec<_> = if is_proj && !app.active_project.is_empty() {
        app.snapshot
            .sessions
            .iter()
            .filter(|s| s.project == app.active_project && !s.is_private)
            .take(5)
            .collect()
    } else {
        app.snapshot
            .sessions
            .iter()
            .filter(|s| !s.is_private)
            .take(5)
            .collect()
    };
    let count_text = if is_proj {
        let proj_stats = app
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == app.active_project);
        match proj_stats {
            Some(p) => format!("{} 会话 · {} 事件", p.session_count, p.event_count),
            None => "0 会话".to_string(),
        }
    } else {
        format!(
            "{} 会话 · {} 事件",
            app.snapshot.overview.total_sessions, app.snapshot.overview.total_events
        )
    };

    let mut col = v_flex().w_full().min_w_0().gap(px(8.)).child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK_2))
                    .child("L2 事件库（原文可检）"),
            )
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .whitespace_nowrap()
                    .child(count_text),
            ),
    );

    if sessions.is_empty() {
        col = col.child(
            tonal_well()
                .bg(rgb(BG_SOFT))
                .p(px(11.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(INK_MUTED))
                        .child("暂无可检索的公开对话记录。点击「立即同步」扫描本地来源。"),
                ),
        );
    } else {
        for (idx, sess) in sessions.iter().enumerate() {
            let sid = sess.session_id.clone();
            let mut item = v_flex()
                .id(SharedString::from(format!("ov-l2-sess-{idx}")))
                .w_full()
                .py(px(6.))
                .px(px(6.))
                .rounded(px(6.))
                .gap(px(2.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(BG_HOVER)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.jump_to_session_event(sid.clone(), None, cx);
                }));
            if idx > 0 {
                item = item.border_t_1().border_color(rgb(BORDER_SOFT));
            }
            col = col.child(
                item.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(6.))
                        .child(status_dot(OK_DOT))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(INK))
                                .child(sess.title.clone()),
                        ),
                )
                .child(
                    div()
                        .pl(px(13.))
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(INK_MUTED))
                        .truncate()
                        .child(format!(
                            "{} · {} 轮 · {}",
                            agent_short_name(&sess.source),
                            sess.turn_count,
                            short_date(&sess.last_ts)
                        )),
                ),
            );
        }
    }

    col.child(
        h_flex().w_full().justify_end().pt(px(2.)).child(action_btn(
            "ov-go-conversations",
            "前往全部对话检索 →",
            BtnKind::Ghost,
            None,
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.conv_starred_only = false;
                this.conv_source_filter = None;
                this.set_view(ActiveView::Conversations);
                this.refresh_sessions_async(cx);
                cx.notify();
            }),
        )),
    )
}
