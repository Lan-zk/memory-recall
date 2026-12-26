//! View 3: 「记忆缓存」 (方案 D — 2.5D Isometric Strata Landing + L0 / L1 / L2 Drill-Down)
//! and Cross-Agent Handoff History (`交接记录`).

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{truncate_chars, ConflictResolution, MemoryRecord};

use crate::app::MemoryRecallApp;
use crate::state::{
    auto_run_strip_text, format_native_agent_breakdown, l0_budget_health,
    merge_projects_with_custom, native_kind_label, native_kind_tone, organize_run_can_rollback,
    pick_ambient_auto_run, remind_pending_for, short_date, short_hhmm, short_origin_path,
    ActiveView, CacheDrillLevel, CacheScope, ProjectTab, ReviewScope,
};
use crate::theme::{
    action_btn, agent_chip, agent_short_name, card_surface, code_well, ease_out_expo,
    empty_state_card, is_dark_mode, memory_kind_label, memory_kind_tone, mono_pill, pal, pill,
    pill_with_icon, spinner_action_btn, status_dot, tonal_well, BtnKind, PillTone, FONT_BODY,
    FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_CARD, SPACE_GROUP, SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION,
    SPACE_WELL,
};
use crate::views::cache_strata_canvas::{
    render_cache_strata_canvas, StrataCanvasData, STRATA_STAGE_H,
};

pub fn render_project_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let all_merged = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let total_projects = all_merged.len();
    let active_proj = all_merged.iter().find(|p| p.project == app.active_project);
    let proj_path = active_proj
        .map(|p| p.project_path.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let is_all_scope = app.cache_scope == CacheScope::AllProjects;
    let is_handoff = app.project_tab == ProjectTab::Handoff;

    // Clean unified segmented scope control (`全部项目 (N)` | `{active_project} ▾`).
    // Clicking the single-project pill switches into SingleProject; clicking it when already
    // active (or when no project is selected) opens the Project Picker cleanly.
    let all_active = is_all_scope && !is_handoff;
    let single_active = !is_all_scope && !is_handoff;

    let all_scope_seg = div()
        .id("cache-scope-all")
        .h(px(24.))
        .px(px(SPACE_3))
        .rounded(px(7.))
        .bg(if all_active {
            rgb(pal().bg_card).into()
        } else {
            gpui::transparent_black()
        })
        .border_1()
        .border_color(if all_active {
            rgb(pal().border).into()
        } else {
            gpui::transparent_black()
        })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .cursor_pointer()
        .flex_shrink_0()
        .hover(move |s| {
            if all_active {
                s
            } else {
                s.bg(rgb(pal().bg_hover))
            }
        })
        .on_click(cx.listener(|this, _, _, cx| {
            this.project_tab = ProjectTab::Context;
            this.cache_scope = CacheScope::AllProjects;
            cx.notify();
        }))
        .child(
            Icon::new(IconName::Layers)
                .xsmall()
                .text_color(rgb(if all_active {
                    pal().indigo_active
                } else {
                    pal().ink_muted
                })),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .font_weight(if all_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if all_active {
                    pal().ink_focal
                } else {
                    pal().ink_muted
                }))
                .child(format!("全部项目 ({total_projects})")),
        );

    let single_proj_seg = div()
        .id("btn-project-picker")
        .h(px(24.))
        .px(px(SPACE_3))
        .rounded(px(7.))
        .bg(if single_active {
            rgb(pal().bg_card).into()
        } else {
            gpui::transparent_black()
        })
        .border_1()
        .border_color(if single_active {
            rgb(pal().border).into()
        } else {
            gpui::transparent_black()
        })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .cursor_pointer()
        .flex_shrink_0()
        .hover(move |s| {
            if single_active {
                s.border_color(rgb(pal().border_strong))
            } else {
                s.bg(rgb(pal().bg_hover))
            }
        })
        .on_click(cx.listener(|this, _, window, cx| {
            if this.cache_scope == CacheScope::SingleProject
                && this.project_tab != ProjectTab::Handoff
                || this.active_project.is_empty()
            {
                this.open_project_picker(window, cx);
            } else {
                this.project_tab = ProjectTab::Context;
                this.cache_scope = CacheScope::SingleProject;
                cx.notify();
            }
        }))
        .child(
            Icon::new(IconName::BookOpen)
                .xsmall()
                .text_color(rgb(if single_active {
                    pal().indigo_active
                } else {
                    pal().ink_muted
                }))
                .flex_shrink_0(),
        )
        .child(
            div()
                .max_w(px(if compact { 120. } else { 180. }))
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_UI_SM))
                .font_weight(if single_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if single_active {
                    pal().ink_focal
                } else {
                    pal().ink_2
                }))
                .child(if app.active_project.is_empty() {
                    "选择单项目".to_string()
                } else {
                    app.active_project.clone()
                }),
        )
        .child(
            Icon::new(IconName::ChevronDown)
                .xsmall()
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0(),
        );

    let scope_segment = h_flex()
        .p(px(SPACE_1))
        .rounded(px(9.))
        .bg(rgb(pal().bg_well))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .gap(px(SPACE_1))
        .flex_shrink_0()
        .child(all_scope_seg)
        .child(single_proj_seg);

    let mut left_group = h_flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(SPACE_3))
        .child(scope_segment);

    if !is_all_scope && !proj_path.is_empty() && !compact {
        left_group = left_group.child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .child(proj_path.to_string()),
        );
    }

    let right_actions = h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(SPACE_2))
        .child(action_btn(
            "cache-hdr-handoff",
            "交接记录",
            if is_handoff {
                BtnKind::Secondary
            } else {
                BtnKind::Ghost
            },
            Some(IconName::ArrowRightLeft),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.project_tab = if this.project_tab == ProjectTab::Handoff {
                    ProjectTab::Context
                } else {
                    ProjectTab::Handoff
                };
                cx.notify();
            }),
        ))
        .child(action_btn(
            "cache-hdr-remember",
            "记一条",
            BtnKind::Secondary,
            Some(IconName::Plus),
            true,
            false,
            cx.listener(|this, _, window, cx| {
                let proj = this.active_project.clone();
                this.open_remember_dialog(
                    String::new(),
                    0,
                    "manual".to_string(),
                    proj,
                    String::new(),
                    window,
                    cx,
                );
            }),
        ))
        .child(action_btn(
            "cache-hdr-organize",
            "AI 整理",
            BtnKind::Primary,
            Some(IconName::Sparkles),
            true,
            app.active_project.is_empty(),
            cx.listener(|this, _, window, cx| {
                this.open_organize_modal(false, window, cx);
            }),
        ));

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
        .child(left_group)
        .child(right_actions);

    let body = match app.project_tab {
        ProjectTab::Handoff => render_handoff_tab(app, compact, cx).into_any_element(),
        ProjectTab::Context | ProjectTab::Review => match app.cache_drill {
            CacheDrillLevel::Overview => {
                render_strata_landing(app, compact, cx).into_any_element()
            }
            CacheDrillLevel::L0 => render_l0_drill_view(app, compact, cx).into_any_element(),
            CacheDrillLevel::L1 => render_l1_drill_view(app, compact, cx).into_any_element(),
            CacheDrillLevel::L2 => render_l2_drill_view(app, compact, cx).into_any_element(),
        },
    };

    // Fast 170ms ease_out_expo drill-down entrance animation (disabled in --demo mode for crisp snapshots)
    let animated_body: AnyElement = if !app.is_demo_mode && app.cache_drill_gen > 0 {
        div()
            .w_full()
            .child(body)
            .with_animation(
                SharedString::from(format!("cache-drill-enter-{}", app.cache_drill_gen)),
                Animation::new(Duration::from_millis(170)).with_easing(ease_out_expo),
                |el, delta| el.opacity(0.64 + 0.36 * delta).mt(px((1.0 - delta) * 8.0)),
            )
            .into_any_element()
    } else {
        div().w_full().child(body).into_any_element()
    };

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(header)
        .child(
            v_flex()
                .id("project-scroll")
                .flex_1()
                .min_h_0()
                .p(px(page_pad))
                .overflow_y_scrollbar()
                .child(animated_body),
        )
}

// ---------------------------------------------------------------------------
// Scoped helpers
// ---------------------------------------------------------------------------

fn scoped_memories<'a>(app: &'a MemoryRecallApp, tier: &str) -> Vec<&'a MemoryRecord> {
    match app.cache_scope {
        CacheScope::AllProjects => app
            .snapshot
            .all_memories
            .iter()
            .filter(|m| m.status == "active" && m.tier == tier)
            .collect(),
        CacheScope::SingleProject => app
            .snapshot
            .active_memories
            .iter()
            .filter(|m| m.status == "active" && m.tier == tier)
            .collect(),
    }
}

fn tier_hits_7d(app: &MemoryRecallApp, tier: &str) -> i64 {
    app.snapshot
        .cache_telemetry
        .tiers
        .iter()
        .find(|t| t.tier == tier)
        .map(|t| t.hits_7d)
        .unwrap_or(0)
}

fn render_ambient_auto_banner(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> Option<AnyElement> {
    let now_epoch = memory_core::now_iso_and_epoch().1;
    let run = pick_ambient_auto_run(
        &app.snapshot.recent_organize_runs,
        &app.active_project,
        &app.dismissed_auto_runs,
        now_epoch,
    )
    .filter(|r| !app.rolled_back_runs.contains(&r.id))
    .cloned()?;

    let text = auto_run_strip_text(&run);
    let can_rollback = organize_run_can_rollback(&run);
    let rid_rb = run.id.clone();
    let proj_rb = run.project.clone();
    let rid_dismiss = run.id.clone();

    let mut actions = h_flex().items_center().gap(px(4.)).flex_shrink_0();
    if can_rollback {
        actions = actions.child(action_btn(
            "pj-auto-rollback",
            "撤回简报",
            BtnKind::Secondary,
            None,
            true,
            false,
            cx.listener(move |this, _, _, cx| {
                this.rollback_auto_run_brief(rid_rb.clone(), proj_rb.clone(), cx);
            }),
        ));
    }
    actions = actions.child(action_btn(
        "pj-auto-dismiss",
        "知道了",
        BtnKind::Ghost,
        None,
        true,
        false,
        cx.listener(move |this, _, _, cx| {
            this.dismiss_auto_run_strip(rid_dismiss.clone(), cx);
        }),
    ));

    Some(
        h_flex()
            .w_full()
            .px(px(SPACE_3))
            .py(px(SPACE_2))
            .rounded(px(9.))
            .bg(rgb(pal().indigo_wash))
            .border_1()
            .border_color(rgb(pal().indigo_border))
            .items_center()
            .justify_between()
            .gap(px(SPACE_3))
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(status_dot(pal().indigo))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().indigo_active))
                            .child(text),
                    ),
            )
            .child(actions)
            .into_any_element(),
    )
}

// ---------------------------------------------------------------------------
// 方案 D Landing State: 2.5D Isometric Strata + 3 Interactive Tier Metric Cards
// ---------------------------------------------------------------------------

fn render_strata_landing(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let budget = app.snapshot.config.ui.context_token_budget.max(400);
    let l0_recs = scoped_memories(app, "l0");
    let l1_recs = scoped_memories(app, "l1");
    let l0_tokens: usize = l0_recs
        .iter()
        .map(|m| m.token_estimate.max(0) as usize)
        .sum();
    let l0_budget_ratio = (l0_tokens as f32 / budget as f32).clamp(0.0, 1.0);

    let max_l0_tok = l0_recs
        .iter()
        .map(|m| m.token_estimate.max(20) as f32)
        .fold(1.0_f32, f32::max);
    let l0_blocks: Vec<f32> = l0_recs
        .iter()
        .take(6)
        .map(|m| (m.token_estimate.max(20) as f32 / max_l0_tok).clamp(0.18, 1.0))
        .collect();

    let mut dec_cnt = 0usize;
    let mut pit_cnt = 0usize;
    let mut rule_cnt = 0usize;
    for m in &l1_recs {
        match m.kind.as_str() {
            "decision" => dec_cnt += 1,
            "pitfall" => pit_cnt += 1,
            _ => rule_cnt += 1,
        }
    }
    let native_cnt = match app.cache_scope {
        CacheScope::AllProjects => app.snapshot.all_native_total,
        CacheScope::SingleProject => app.snapshot.project_native_memories.len(),
    };
    let l1_total = l1_recs.len() + native_cnt;

    let scoped_sessions: Vec<_> = match app.cache_scope {
        CacheScope::AllProjects => app
            .snapshot
            .sessions
            .iter()
            .filter(|s| !s.is_private)
            .collect(),
        CacheScope::SingleProject => app
            .snapshot
            .sessions
            .iter()
            .filter(|s| !s.is_private && s.project == app.active_project)
            .collect(),
    };
    let l2_sessions = match app.cache_scope {
        CacheScope::AllProjects => app.snapshot.overview.total_sessions.max(0) as usize,
        CacheScope::SingleProject => scoped_sessions.len(),
    };
    let l2_events: i64 = match app.cache_scope {
        CacheScope::AllProjects => app.snapshot.overview.total_events.max(0),
        CacheScope::SingleProject => scoped_sessions.iter().map(|s| s.event_count.max(0)).sum(),
    };

    // Per-Agent proportional columns & bar segments for L2 plane and right card
    let mut l2_columns: Vec<(f32, usize)> = Vec::new();
    let mut l2_bar_segments: Vec<(f32, u32)> = Vec::new();
    let palette = pal();
    if app.cache_scope == CacheScope::AllProjects && !app.snapshot.overview.sources.is_empty() {
        let max_v = app
            .snapshot
            .overview
            .sources
            .iter()
            .map(|s| s.event_count.max(s.session_count))
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        for (i, src) in app.snapshot.overview.sources.iter().take(6).enumerate() {
            let v = src.event_count.max(src.session_count).max(0) as f32;
            l2_columns.push(((v / max_v).clamp(0.12, 1.0), i));
            if v > 0.0 {
                l2_bar_segments.push((v, palette.bar_palette[i % palette.bar_palette.len()]));
            }
        }
    } else {
        let mut by_ag: std::collections::BTreeMap<&str, i64> = std::collections::BTreeMap::new();
        for s in &scoped_sessions {
            *by_ag.entry(s.source.as_str()).or_insert(0) += s.event_count.max(1);
        }
        let max_v = by_ag.values().copied().max().unwrap_or(1).max(1) as f32;
        for (i, (_, cnt)) in by_ag.into_iter().take(6).enumerate() {
            let v = cnt.max(0) as f32;
            l2_columns.push(((v / max_v).clamp(0.12, 1.0), i));
            if v > 0.0 {
                l2_bar_segments.push((v, palette.bar_palette[i % palette.bar_palette.len()]));
            }
        }
    }

    let canvas_data = StrataCanvasData {
        l0_blocks,
        l0_budget_ratio,
        l0_count: l0_recs.len(),
        l0_tokens,
        l1_buckets: [dec_cnt, pit_cnt, rule_cnt, native_cnt],
        l1_total,
        l2_columns,
        l2_sessions,
        l2_events,
        hovered: app.cache_hover_tier,
        prev_hovered: app.cache_prev_hover_tier,
        hover_gen: app.cache_hover_gen,
    };

    let left_canvas = render_cache_strata_canvas(app, canvas_data, compact, cx);

    let l0_hits = tier_hits_7d(app, "l0");
    let l1_hits = tier_hits_7d(app, "l1");
    let l2_hits = tier_hits_7d(app, "l2");

    let dark = is_dark_mode();
    let ochre_vis = if dark { palette.ochre } else { palette.ochre_border };
    let sky_vis = palette.bar_palette[2];

    let l0_visual = render_l0_health_badge(l0_tokens, budget).into_any_element();
    let l1_visual = render_inline_stacked_bar(
        &[
            (dec_cnt as f32, palette.indigo),
            (pit_cnt as f32, ochre_vis),
            (rule_cnt as f32, palette.teal),
            (native_cnt as f32, sky_vis),
        ],
        dark,
    )
    .into_any_element();
    let l2_visual = render_inline_stacked_bar(&l2_bar_segments, dark).into_any_element();

    let card_l0 = render_tier_metric_card(
        "strata-card-l0",
        CacheDrillLevel::L0,
        "L0",
        "热缓存 · 开场直载",
        format!("{} 份简报", l0_recs.len()),
        l0_visual,
        format!(
            "开场占用 ~{} / {} tok",
            format_commas(l0_tokens as i64),
            format_commas(budget as i64)
        ),
        format!("7d {l0_hits} 命中"),
        palette.indigo,
        palette.indigo_wash,
        palette.indigo_border,
        app.cache_hover_tier == Some(CacheDrillLevel::L0),
        compact,
        cx,
    );
    let card_l1 = render_tier_metric_card(
        "strata-card-l1",
        CacheDrillLevel::L1,
        "L1",
        "记忆索引 · 按需召回",
        format!("{l1_total} 条记忆"),
        l1_visual,
        format!("决策 {dec_cnt} · 避坑 {pit_cnt} · 规则 {rule_cnt} · 原生 {native_cnt}"),
        format!("7d {l1_hits} 命中"),
        palette.teal,
        palette.teal_soft,
        palette.teal_border,
        app.cache_hover_tier == Some(CacheDrillLevel::L1),
        compact,
        cx,
    );
    let card_l2 = render_tier_metric_card(
        "strata-card-l2",
        CacheDrillLevel::L2,
        "L2",
        "会话归档 · 不可变事件",
        format!("{l2_sessions} 段会话"),
        l2_visual,
        format!("{} 条事件 · SQLite FTS5", format_commas(l2_events)),
        format!("7d {l2_hits} 命中"),
        palette.ochre,
        palette.ochre_soft,
        palette.ochre_border,
        app.cache_hover_tier == Some(CacheDrillLevel::L2),
        compact,
        cx,
    );

    let mut right_cards = v_flex()
        .w_full()
        .gap(px(SPACE_SECTION))
        .child(card_l0)
        .child(card_l1)
        .child(card_l2);
    if !compact {
        right_cards = right_cards.h(px(STRATA_STAGE_H));
    }

    let stage_row = if compact {
        v_flex()
            .w_full()
            .gap(px(SPACE_SECTION))
            .child(left_canvas)
            .child(right_cards)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(SPACE_SECTION))
            .child(div().flex_basis(relative(0.54)).min_w_0().child(left_canvas))
            .child(div().flex_basis(relative(0.46)).min_w_0().child(right_cards))
            .into_any_element()
    };

    // Bottom Compression Funnel & Cross-Tier Quick Search Bar
    let compression_ratio = if l1_total > 0 && l2_events > l1_total as i64 {
        Some(((l2_events as f64) / (l1_total as f64)).round() as i64)
    } else {
        None
    };
    let l1_funnel_label = if let Some(r) = compression_ratio {
        format!("L1 {} 记忆 ({r}:1)", format_commas(l1_total as i64))
    } else {
        format!("L1 {} 记忆", format_commas(l1_total as i64))
    };
    let funnel_search_bar = card_surface()
        .w_full()
        .px(px(SPACE_CARD))
        .py(px(SPACE_3))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(render_funnel_pill(
                            "funnel-jump-l2",
                            palette.ochre,
                            format!("L2 {} 事件", format_commas(l2_events)),
                            CacheDrillLevel::L2,
                            cx,
                        ))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(palette.ink_disabled))
                                .child("→"),
                        )
                        .child(render_funnel_pill(
                            "funnel-jump-l1",
                            palette.teal,
                            l1_funnel_label,
                            CacheDrillLevel::L1,
                            cx,
                        ))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(palette.ink_disabled))
                                .child("→"),
                        )
                        .child(render_funnel_pill(
                            "funnel-jump-l0",
                            palette.indigo,
                            format!("L0 {} 简报 ({})", l0_recs.len(), format_short_tok(l0_tokens)),
                            CacheDrillLevel::L0,
                            cx,
                        )),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_shrink_0()
                        .child(
                            div().w(px(if compact { 188. } else { 236. })).child(
                                Input::new(&app.cache_search_input)
                                    .h(px(28.))
                                    .cleanable(true)
                                    .aria_label("跨层检索记忆或原始对话...")
                                    .prefix(
                                        Icon::new(IconName::Search)
                                            .xsmall()
                                            .text_color(rgb(palette.ink_muted)),
                                    ),
                            ),
                        )
                        .child(action_btn(
                            "cache-quick-search-l1",
                            "搜 L1",
                            BtnKind::Teal,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.cache_l1_cat = "all".to_string();
                                this.set_cache_drill(CacheDrillLevel::L1, cx);
                            }),
                        ))
                        .child(action_btn(
                            "cache-quick-search-l2",
                            "搜 L2",
                            BtnKind::Ochre,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.cache_l2_agent = "all".to_string();
                                this.set_cache_drill(CacheDrillLevel::L2, cx);
                            }),
                        )),
                ),
        );

    let remind_pill = remind_pending_for(
        &app.snapshot.auto_organize_candidates,
        &app.snapshot.config,
        &app.active_project,
    )
    .map(|c| pill(format!("有 {} 条新对话待整理", c.new_events), PillTone::Accent));

    let scope_note = match app.cache_scope {
        CacheScope::AllProjects => format!(
            "全景架构 · 覆盖 {} 个本地项目 · 悬停联动高亮，点击任意层级下钻管理",
            app.snapshot.projects.len()
        ),
        CacheScope::SingleProject => format!(
            "单项目档案 · {} · 悬停联动高亮，点击任意层级下钻管理",
            app.active_project
        ),
    };

    let mut root = v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION));
    if let Some(strip) = render_ambient_auto_banner(app, cx) {
        root = root.child(strip);
    }
    let stage_group = v_flex()
        .w_full()
        .gap(px(SPACE_GROUP))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(scope_note),
                )
                .when_some(remind_pill, |el, p_el| el.child(p_el)),
        )
        .child(stage_row);
    root = root
        .child(stage_group)
        .child(funnel_search_bar)
        .child(render_cache_snapshot_deck(
            app,
            &l0_recs,
            &l1_recs,
            l0_tokens,
            budget,
            l1_total,
            compact,
            cx,
        ));
    root
}

#[allow(clippy::too_many_arguments)]
fn render_cache_snapshot_deck(
    app: &MemoryRecallApp,
    l0_recs: &[&MemoryRecord],
    l1_recs: &[&MemoryRecord],
    l0_tokens: usize,
    budget: usize,
    l1_total: usize,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let (l0_short_health, _, _) = l0_budget_health(l0_tokens, budget);

    // --- Left Card: L0 开场直载预览 (SingleProject) OR 项目缓存覆盖排行 (AllProjects) ---
    let left_card: Div = match app.cache_scope {
        CacheScope::SingleProject => {
            let brief_lines: Vec<String> = l0_recs
                .first()
                .map(|m| {
                    m.body
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .take(5)
                        .map(|s| truncate_chars(s, 96))
                        .collect()
                })
                .unwrap_or_default();

            let mut card = card_surface()
                .flex_1()
                .min_w_0()
                .gap(px(SPACE_WELL))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(status_dot(p.indigo))
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.ink_focal))
                                        .child("L0 开场直载预览"),
                                )
                                .child(mono_pill(format!(
                                    "{} · {l0_short_health}",
                                    format_short_tok(l0_tokens)
                                ))),
                        )
                        .child(action_btn(
                            "deck-l0-open",
                            "完整查看 / 编辑 →",
                            BtnKind::Ghost,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.set_cache_drill(CacheDrillLevel::L0, cx);
                            }),
                        )),
                );

            if !brief_lines.is_empty() {
                let mut body = v_flex()
                    .w_full()
                    .flex_1()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_soft))
                    .gap(px(SPACE_1));
                for line in brief_lines {
                    body = body.child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FONT_UI_SM))
                            .line_height(px(18.))
                            .text_color(rgb(p.ink_2))
                            .child(line),
                    );
                }
                card = card.child(body).child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child("每次新开 Agent 会话自动注入 · 含 0-hop 硬事实与构建红线"),
                );
            } else {
                card = card.child(
                    v_flex()
                        .w_full()
                        .flex_1()
                        .p(px(SPACE_WELL))
                        .rounded(px(8.))
                        .bg(rgb(p.bg_soft))
                        .items_start()
                        .justify_center()
                        .gap(px(SPACE_GROUP))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(p.ink_muted))
                                .child("当前项目尚未生成 L0 简报，开场暂不自动注入项目背景。"),
                        )
                        .child(action_btn(
                            "deck-l0-gen",
                            "AI 生成项目简报",
                            BtnKind::Secondary,
                            Some(IconName::Sparkles),
                            true,
                            app.active_project.is_empty(),
                            cx.listener(|this, _, window, cx| {
                                this.open_organize_modal(false, window, cx);
                            }),
                        )),
                );
            }
            card
        }
        CacheScope::AllProjects => {
            let mut l0_tok_by_proj: std::collections::BTreeMap<&str, usize> =
                std::collections::BTreeMap::new();
            let mut l1_cnt_by_proj: std::collections::BTreeMap<&str, usize> =
                std::collections::BTreeMap::new();
            for m in &app.snapshot.all_memories {
                if m.status != "active" || m.project.is_empty() {
                    continue;
                }
                if m.tier == "l0" {
                    *l0_tok_by_proj.entry(m.project.as_str()).or_insert(0) +=
                        m.token_estimate.max(0) as usize;
                } else if m.tier == "l1" {
                    *l1_cnt_by_proj.entry(m.project.as_str()).or_insert(0) += 1;
                }
            }
            let merged = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
            let mut ranked: Vec<(String, usize, usize, i64)> = merged
                .into_iter()
                .map(|proj| {
                    let l0_t = l0_tok_by_proj
                        .get(proj.project.as_str())
                        .copied()
                        .unwrap_or(0);
                    let l1_c = l1_cnt_by_proj
                        .get(proj.project.as_str())
                        .copied()
                        .unwrap_or(0);
                    (proj.project, l0_t, l1_c, proj.session_count.max(0))
                })
                .collect();
            ranked.sort_by(|a, b| {
                (b.1 > 0)
                    .cmp(&(a.1 > 0))
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| b.3.cmp(&a.3))
                    .then_with(|| a.0.cmp(&b.0))
            });

            let mut list = v_flex().w_full().flex_1().gap(px(SPACE_2));
            if ranked.is_empty() {
                list = list.child(
                    v_flex()
                        .w_full()
                        .p(px(SPACE_WELL))
                        .rounded(px(8.))
                        .bg(rgb(p.bg_soft))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(p.ink_muted))
                                .child("同步任一 Agent 会话后，将在此展示各项目缓存覆盖情况。"),
                        ),
                );
            } else {
                for (idx, (pname, l0_t, l1_c, sess_cnt)) in
                    ranked.into_iter().take(5).enumerate()
                {
                    let pid = pname.clone();
                    let l0_badge = if l0_t > 0 {
                        pill(format_short_tok(l0_t), PillTone::Accent)
                    } else {
                        pill("未生成", PillTone::Neutral)
                    };
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("deck-proj-row-{idx}")))
                            .w_full()
                            .px(px(SPACE_3))
                            .py(px(SPACE_2))
                            .rounded(px(8.))
                            .bg(rgb(p.bg_soft))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_2))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(pal().bg_hover)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_project(pid.clone(), ProjectTab::Context, cx);
                                this.cache_scope = CacheScope::SingleProject;
                                cx.notify();
                            }))
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_UI_SM))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(p.ink_focal))
                                            .child(pname),
                                    )
                                    .child(l0_badge),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(p.ink_muted))
                                    .child(format!("L1 {l1_c} · {sess_cnt} 会话")),
                            ),
                    );
                }
            }

            card_surface()
                .flex_1()
                .min_w_0()
                .gap(px(SPACE_WELL))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(status_dot(p.indigo))
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.ink_focal))
                                        .child("项目缓存覆盖排行"),
                                ),
                        )
                        .child(action_btn(
                            "deck-proj-manage",
                            "管理项目 →",
                            BtnKind::Ghost,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.open_project_picker(window, cx);
                            }),
                        )),
                )
                .child(list)
        }
    };

    // --- Right Card: 最新沉淀记忆 (top 4 L1 cards sorted by updated_at desc) ---
    let mut sorted_l1: Vec<&MemoryRecord> = l1_recs.to_vec();
    sorted_l1.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    let mut l1_list = v_flex().w_full().flex_1().gap(px(SPACE_2));
    if !sorted_l1.is_empty() {
        for (idx, m) in sorted_l1.into_iter().take(4).enumerate() {
            let right_tag: AnyElement = if let Some(ref src) = m
                .source_agent
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                agent_chip(src).into_any_element()
            } else if app.cache_scope == CacheScope::AllProjects && !m.project.is_empty() {
                mono_pill(m.project.clone()).into_any_element()
            } else {
                div().into_any_element()
            };

            l1_list = l1_list.child(
                div()
                    .id(SharedString::from(format!("deck-l1-row-{idx}")))
                    .w_full()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_soft))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cache_l1_cat = "all".to_string();
                        this.set_cache_drill(CacheDrillLevel::L1, cx);
                    }))
                    .child(
                        h_flex()
                            .min_w_0()
                            .flex_1()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(pill(memory_kind_label(&m.kind), memory_kind_tone(&m.kind)))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.ink_focal))
                                    .child(m.title.clone()),
                            ),
                    )
                    .child(right_tag),
            );
        }
    } else if app.cache_scope == CacheScope::SingleProject
        && !app.snapshot.project_native_memories.is_empty()
    {
        for (idx, n) in app
            .snapshot
            .project_native_memories
            .iter()
            .take(4)
            .enumerate()
        {
            l1_list = l1_list.child(
                div()
                    .id(SharedString::from(format!("deck-l1-native-{idx}")))
                    .w_full()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_soft))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cache_l1_cat = "native".to_string();
                        this.set_cache_drill(CacheDrillLevel::L1, cx);
                    }))
                    .child(
                        h_flex()
                            .min_w_0()
                            .flex_1()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(pill(native_kind_label(&n.kind), native_kind_tone(&n.kind)))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.ink_focal))
                                    .child(n.title.clone()),
                            ),
                    )
                    .child(agent_chip(&n.source_agent)),
            );
        }
    } else {
        l1_list = l1_list.child(
            v_flex()
                .w_full()
                .flex_1()
                .p(px(SPACE_WELL))
                .rounded(px(8.))
                .bg(rgb(p.bg_soft))
                .items_start()
                .justify_center()
                .gap(px(SPACE_GROUP))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(p.ink_muted))
                        .child("暂无已沉淀的 L1 记忆卡片，可通过 AI 整理快速提炼决策与避坑经验。"),
                )
                .child(action_btn(
                    "deck-l1-organize",
                    "AI 整理记忆",
                    BtnKind::Secondary,
                    Some(IconName::Sparkles),
                    true,
                    app.active_project.is_empty(),
                    cx.listener(|this, _, window, cx| {
                        this.open_organize_modal(false, window, cx);
                    }),
                )),
        );
    }

    let right_card = card_surface()
        .flex_1()
        .min_w_0()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(status_dot(p.teal))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child("最新沉淀记忆"),
                        )
                        .child(mono_pill(format!("共 {l1_total} 条"))),
                )
                .child(action_btn(
                    "deck-l1-open",
                    "进入 L1 →",
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.cache_l1_cat = "all".to_string();
                        this.set_cache_drill(CacheDrillLevel::L1, cx);
                    }),
                )),
        )
        .child(l1_list);

    if compact {
        v_flex()
            .w_full()
            .gap(px(SPACE_SECTION))
            .child(left_card)
            .child(right_card)
            .into_any_element()
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(SPACE_SECTION))
            .child(left_card)
            .child(right_card)
            .into_any_element()
    }
}

fn render_funnel_pill(
    id: &'static str,
    dot_color: u32,
    label: String,
    tier: CacheDrillLevel,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(24.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .px(px(SPACE_2))
        .rounded(px(7.))
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().border)))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_cache_drill(tier, cx);
        }))
        .child(status_dot(dot_color))
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(pal().ink_2))
                .child(label),
        )
}

fn render_l0_health_badge(tokens: usize, budget: usize) -> impl IntoElement {
    let (_short, full, tone) = l0_budget_health(tokens, budget);
    let (bg, fg, brd) = tone.colors();
    let dot_col = match tone {
        PillTone::Ok => pal().ok_dot,
        PillTone::Ochre => {
            if is_dark_mode() {
                pal().ochre
            } else {
                pal().ochre_border
            }
        }
        PillTone::Rose => pal().rose,
        _ => pal().dot_idle,
    };
    h_flex()
        .h(px(24.))
        .items_center()
        .gap(px(SPACE_INLINE))
        .px(px(SPACE_2))
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .flex_shrink_0()
        .child(status_dot(dot_col))
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(fg))
                .whitespace_nowrap()
                .child(full),
        )
}

fn render_inline_stacked_bar(segments: &[(f32, u32)], dark: bool) -> impl IntoElement {
    let track_col = Hsla {
        a: if dark { 0.12 } else { 0.08 },
        ..Hsla::from(rgb(pal().ink_focal))
    };
    let active: Vec<(f32, u32)> = segments
        .iter()
        .copied()
        .filter(|(w, _)| *w > 0.0)
        .collect();
    let mut bar = h_flex()
        .w(px(144.))
        .h(px(7.))
        .rounded_full()
        .bg(track_col)
        .overflow_hidden()
        .gap(px(0.))
        .flex_shrink_0();

    if !active.is_empty() {
        let sum: f32 = active.iter().map(|(w, _)| *w).sum::<f32>().max(1.0);
        let raw_shares: Vec<f32> = active.iter().map(|(w, _)| (w / sum).max(0.06)).collect();
        let norm: f32 = raw_shares.iter().sum::<f32>().max(1.0);
        for ((_, col), share) in active.iter().zip(raw_shares.iter()) {
            bar = bar.child(div().h_full().w(relative(*share / norm)).bg(rgb(*col)));
        }
    }
    bar
}

fn format_commas(n: i64) -> String {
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

fn format_short_tok(tok: usize) -> String {
    if tok >= 1_000 {
        format!("~{:.1}k tok", tok as f64 / 1_000.0)
    } else {
        format!("~{tok} tok")
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tier_metric_card(
    id: &'static str,
    tier: CacheDrillLevel,
    badge: &'static str,
    role: &'static str,
    primary_metric: String,
    visual_bar: AnyElement,
    breakdown_line: String,
    hits_badge: String,
    accent: u32,
    tint_bg: u32,
    tint_border: u32,
    is_hovered: bool,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut card = div()
        .id(id)
        .w_full()
        .p(px(SPACE_CARD))
        .rounded(px(12.))
        .bg(rgb(if is_hovered { tint_bg } else { pal().bg_card }))
        .border_1()
        .border_color(rgb(if is_hovered {
            tint_border
        } else {
            pal().border_soft
        }))
        .cursor_pointer()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(SPACE_GROUP))
        .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
            if *is_over {
                this.set_cache_hover_tier(Some(tier), cx);
            } else if this.cache_hover_tier == Some(tier) {
                this.set_cache_hover_tier(None, cx);
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_cache_drill(tier, cx);
        }));

    if compact {
        card = card.min_h(px(116.));
    } else {
        card = card.flex_1();
    }

    card
        // Top row: crisp semantic tier badge + concise role + quiet 7d hits mono badge
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    h_flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(
                            h_flex()
                                .h(px(22.))
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .px(px(SPACE_2))
                                .rounded(px(6.))
                                .bg(rgb(tint_bg))
                                .border_1()
                                .border_color(rgb(tint_border))
                                .child(status_dot(accent))
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_size(px(FONT_MONO_META))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(accent))
                                        .child(badge),
                                ),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if is_hovered {
                                    accent
                                } else {
                                    pal().ink_focal
                                }))
                                .child(role),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .px(px(SPACE_2))
                        .rounded_full()
                        .bg(rgb(pal().bg_well))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(hits_badge),
                ),
        )
        // Focal middle row: bold tabular KPI + real inline proportional visual bar
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(19.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child(primary_metric),
                )
                .child(visual_bar),
        )
        // Bottom meta row: single clean breakdown line + subtle `进入层级 →` affordance
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .pt(px(SPACE_GROUP))
                .border_t_1()
                .border_color(rgb(if is_hovered {
                    tint_border
                } else {
                    pal().border_soft
                }))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(breakdown_line),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(if is_hovered {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(rgb(if is_hovered {
                            accent
                        } else {
                            pal().ink_muted
                        }))
                        .child("进入层级 →"),
                ),
        )
}

// ---------------------------------------------------------------------------
// Shared Drill-Down Breadcrumb Strip
// ---------------------------------------------------------------------------

fn render_drill_breadcrumb(
    app: &MemoryRecallApp,
    summary: String,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let seg_idx = match app.cache_drill {
        CacheDrillLevel::L0 => 0,
        CacheDrillLevel::L1 => 1,
        CacheDrillLevel::L2 => 2,
        CacheDrillLevel::Overview => 0,
    };
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .child(action_btn(
                    "cache-back-overview",
                    "← 返回三层全景",
                    BtnKind::Secondary,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_cache_drill(CacheDrillLevel::Overview, cx);
                    }),
                ))
                .child(
                    TabBar::new("cache-tier-switcher")
                        .segmented()
                        .selected_index(seg_idx)
                        .child(Tab::new().label("L0 热缓存"))
                        .child(Tab::new().label("L1 记忆索引"))
                        .child(Tab::new().label("L2 原始归档"))
                        .on_click(cx.listener(|this, idx: &usize, _, cx| {
                            let next = match *idx {
                                0 => CacheDrillLevel::L0,
                                1 => CacheDrillLevel::L1,
                                _ => CacheDrillLevel::L2,
                            };
                            this.set_cache_drill(next, cx);
                        })),
                ),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .child(summary),
        )
}

// ---------------------------------------------------------------------------
// L0 Drill-Down View: Budget Meter + Project Selector Chips + Full Brief + Globals
// ---------------------------------------------------------------------------

fn render_l0_drill_view(
    app: &MemoryRecallApp,
    _compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let budget = app.snapshot.config.ui.context_token_budget.max(400);
    let own_cards: Vec<_> = app
        .snapshot
        .active_memories
        .iter()
        .filter(|m| m.tier == "l1")
        .collect();
    let brief_record = app.snapshot.active_memories.iter().find(|m| m.tier == "l0");
    let brief_body = brief_record
        .map(|m| m.body.trim())
        .filter(|s| !s.is_empty());
    let brief_tok = brief_record
        .map(|m| m.token_estimate.max(0) as usize)
        .unwrap_or(0);
    let loaded_cards: Vec<_> = own_cards.iter().filter(|m| m.auto_load).collect();
    let global_tok: usize = if app.receive_shared_prefs {
        app.snapshot
            .global_prefs
            .iter()
            .filter(|m| m.auto_load)
            .map(|m| m.token_estimate.max(0) as usize)
            .sum()
    } else {
        0
    };
    let card_tok: usize = loaded_cards
        .iter()
        .map(|m| m.token_estimate.max(0) as usize)
        .sum();
    let total_tok = brief_tok + card_tok + global_tok;
    let usage_pct = ((total_tok as f32 / budget as f32) * 100.0).round() as u32;
    let meter_fill_ratio = if total_tok == 0 {
        0.0
    } else {
        (total_tok as f32 / budget as f32).clamp(0.04, 1.0)
    };
    let (quota_bar_color, quota_text_color) = if usage_pct > 85 {
        (pal().rose, pal().rose)
    } else if usage_pct >= 65 {
        (pal().ochre, pal().ochre)
    } else {
        (pal().indigo, pal().ink_2)
    };
    let meter_track_col = Hsla {
        a: if is_dark_mode() { 0.11 } else { 0.08 },
        ..Hsla::from(rgb(pal().ink_focal))
    };
    let meter_border_col = Hsla {
        a: if is_dark_mode() { 0.15 } else { 0.12 },
        ..Hsla::from(rgb(pal().ink_focal))
    };

    let all_l0_projects: Vec<String> = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l0" && !m.project.is_empty())
        .map(|m| m.project.clone())
        .collect();

    let (l0_short_health, _, _) = l0_budget_health(total_tok, budget);
    let breadcrumb = render_drill_breadcrumb(
        app,
        format!(
            "当前项目：{} · 开场占用 ~{total_tok} / {budget} tok · {l0_short_health}",
            if app.active_project.is_empty() {
                "未选择"
            } else {
                app.active_project.as_str()
            }
        ),
        cx,
    );

    // Context Footprint Guard Card
    let meter_card = card_surface()
        .gap(px(SPACE_GROUP))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child("开场上下文占用"),
                        )
                        .child(mono_pill(format!("~{total_tok} / {budget} tok · {l0_short_health}"))),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(action_btn(
                            "l0-preview-ctx",
                            "预览注入上下文",
                            BtnKind::Ghost,
                            Some(IconName::Eye),
                            true,
                            app.active_project.is_empty(),
                            cx.listener(|this, _, window, cx| {
                                this.open_context_preview_dialog(window, cx);
                            }),
                        ))
                        .child(action_btn(
                            "l0-sync-md",
                            "同步 .ai-memory/",
                            BtnKind::Secondary,
                            Some(IconName::FolderOpen),
                            true,
                            app.active_project.is_empty(),
                            cx.listener(|this, _, _, cx| {
                                this.sync_project_markdown_action(cx);
                            }),
                        )),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(7.))
                .rounded_full()
                .bg(meter_track_col)
                .border_1()
                .border_color(meter_border_col)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(meter_fill_ratio))
                        .rounded_full()
                        .bg(rgb(quota_bar_color)),
                ),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(quota_text_color))
                .child(format!(
                    "开场占用越轻越省上下文 · 上限 {budget} tok（简报 ~{brief_tok} · 自载卡片 {} 条 ~{card_tok} · 全局偏好 ~{global_tok}）",
                    loaded_cards.len()
                )),
        );

    // Quick project L0 selector chips when viewing AllProjects
    let project_chips: Option<AnyElement> =
        if app.cache_scope == CacheScope::AllProjects && !all_l0_projects.is_empty() {
            let mut row = h_flex().w_full().items_center().gap(px(SPACE_2)).flex_wrap();
            row = row.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child("快速切换已建 L0 简报项目："),
            );
            for (idx, pname) in all_l0_projects.iter().take(12).enumerate() {
                let is_cur = pname == &app.active_project;
                let pid = pname.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!("l0-proj-chip-{idx}")))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .px(px(SPACE_3))
                        .rounded_full()
                        .bg(rgb(if is_cur {
                            pal().indigo_soft
                        } else {
                            pal().bg_card
                        }))
                        .border_1()
                        .border_color(rgb(if is_cur {
                            pal().indigo_border
                        } else {
                            pal().border_soft
                        }))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(if is_cur {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(pal().bg_hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_project(pid.clone(), ProjectTab::Context, cx);
                            this.cache_drill = CacheDrillLevel::L0;
                            cx.notify();
                        }))
                        .child(pname.clone()),
                );
            }
            Some(row.into_any_element())
        } else {
            None
        };

    // Full Project Brief Card (Read / Edit / Empty)
    let brief_card = if app.brief_editing {
        card_surface()
            .gap(px(SPACE_WELL))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink_focal))
                            .child("编辑项目简报"),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(action_btn(
                                "pj-cancel-brief",
                                "取消",
                                BtnKind::Ghost,
                                None,
                                true,
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.cancel_edit_project_brief(window, cx);
                                }),
                            ))
                            .child(action_btn(
                                "pj-save-brief",
                                "保存",
                                BtnKind::Primary,
                                Some(IconName::Check),
                                true,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.save_project_brief(cx);
                                }),
                            )),
                    ),
            )
            .child(Textarea::new(&app.project_brief_input).h(px(180.)))
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child("支持多行要点（技术栈、构建命令与当前推进），保存时自动脱敏常见密钥。"),
            )
    } else if let Some(text) = brief_body {
        let mut lines_col = v_flex().w_full().gap(px(SPACE_1));
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                lines_col = lines_col.child(
                    div()
                        .w_full()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(pal().ink_2))
                        .child(trimmed.to_string()),
                );
            }
        }
        let brief_meta = if let Some(src) = brief_record.and_then(|m| m.source_agent.as_deref()) {
            format!("{} · ~{} tok", agent_short_name(src), brief_tok.max(1))
        } else {
            format!("~{} tok", brief_tok.max(1))
        };
        card_surface()
            .gap(px(SPACE_WELL))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(SPACE_2))
                            .child(
                                div()
                                    .text_size(px(FONT_CARD_TITLE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ink_focal))
                                    .child("项目简报 (L0)"),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(pal().ink_muted))
                                    .child(brief_meta),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_1))
                            .flex_wrap()
                            .child(spinner_action_btn(
                                "pj-brief-agent-update",
                                if app.is_copying_prompt {
                                    "生成中…"
                                } else {
                                    "复制 Prompt"
                                },
                                BtnKind::Ghost,
                                Some(IconName::Copy),
                                true,
                                app.is_copying_prompt,
                                app.active_project.is_empty(),
                                cx.listener(|this, _, _, cx| {
                                    this.copy_agent_summary_prompt(cx);
                                }),
                            ))
                            .child(action_btn(
                                "pj-clear-brief",
                                "清空",
                                BtnKind::Ghost,
                                Some(IconName::Trash),
                                true,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.clear_project_brief(cx);
                                }),
                            ))
                            .child(action_btn(
                                "pj-edit-brief",
                                "编辑",
                                BtnKind::Secondary,
                                Some(IconName::Pencil),
                                true,
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.start_edit_project_brief(window, cx);
                                }),
                            ))
                            .child(action_btn(
                                "pj-brief-ai-update",
                                "AI 刷新",
                                BtnKind::Secondary,
                                Some(IconName::Sparkles),
                                true,
                                app.active_project.is_empty(),
                                cx.listener(|this, _, window, cx| {
                                    this.open_organize_modal(false, window, cx);
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .id("pj-brief-read")
                    .w_full()
                    .min_h(px(88.))
                    .max_h(px(300.))
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(pal().bg_soft))
                    .overflow_y_scrollbar()
                    .child(lines_col),
            )
    } else {
        card_surface()
            .gap(px(SPACE_WELL))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_3))
                    .flex_wrap()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(220.))
                            .gap(px(SPACE_1))
                            .child(
                                div()
                                    .text_size(px(FONT_CARD_TITLE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ink_focal))
                                    .child("项目简报 (L0)"),
                            )
                            .child(
                                div()
                                    .text_size(px(FONT_UI_SM))
                                    .text_color(rgb(pal().ink_muted))
                                    .child("高频硬事实 · 开场直载（构建前提、联调入口与项目红线）。"),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .flex_wrap()
                            .child(spinner_action_btn(
                                "pj-brief-copy-prompt",
                                if app.is_copying_prompt {
                                    "生成中…"
                                } else {
                                    "复制 Prompt"
                                },
                                BtnKind::Ghost,
                                Some(IconName::Copy),
                                true,
                                app.is_copying_prompt,
                                app.active_project.is_empty(),
                                cx.listener(|this, _, _, cx| {
                                    this.copy_agent_summary_prompt(cx);
                                }),
                            ))
                            .child(action_btn(
                                "pj-brief-write",
                                "手动编写",
                                BtnKind::Secondary,
                                Some(IconName::Pencil),
                                true,
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.start_edit_project_brief(window, cx);
                                }),
                            ))
                            .child(action_btn(
                                "pj-brief-gen",
                                "AI 生成简报",
                                BtnKind::Primary,
                                Some(IconName::Sparkles),
                                true,
                                app.active_project.is_empty(),
                                cx.listener(|this, _, window, cx| {
                                    this.open_organize_modal(false, window, cx);
                                }),
                            )),
                    ),
            )
    };

    let mut col = v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(breadcrumb)
        .child(meter_card);
    if let Some(chips) = project_chips {
        col = col.child(chips);
    }
    col.child(brief_card).child(render_globals_card(app, cx))
}

// ---------------------------------------------------------------------------
// L1 Drill-Down View: Category Filter Pills + Live Search + Memory Cards + Native Memories
// ---------------------------------------------------------------------------

fn render_l1_drill_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let all_l1 = scoped_memories(app, "l1");
    let q = app.cache_search_query.trim().to_ascii_lowercase();
    let cat = app.cache_l1_cat.as_str();

    let filtered: Vec<&MemoryRecord> = all_l1
        .iter()
        .copied()
        .filter(|m| {
            let cat_ok = match cat {
                "all" => true,
                "decision" => m.kind == "decision",
                "pitfall" => m.kind == "pitfall",
                "rule" => m.kind == "rule" || m.kind == "verify" || m.kind == "preference",
                "handoff" => m.kind == "handoff",
                "native" => false,
                _ => true,
            };
            if !cat_ok {
                return false;
            }
            if q.is_empty() {
                true
            } else {
                m.title.to_ascii_lowercase().contains(&q)
                    || m.summary.to_ascii_lowercase().contains(&q)
                    || m.body.to_ascii_lowercase().contains(&q)
                    || m.project.to_ascii_lowercase().contains(&q)
            }
        })
        .collect();

    let breadcrumb = render_drill_breadcrumb(
        app,
        format!(
            "L1 索引 {} 条（显示 {}）· 原生记忆 {} 条",
            all_l1.len(),
            filtered.len(),
            app.snapshot.project_native_memories.len()
        ),
        cx,
    );

    let cats: [(&str, &str); 6] = [
        ("all", "全部"),
        ("decision", "已决定"),
        ("pitfall", "避坑"),
        ("rule", "经验规则"),
        ("native", "原生记忆"),
        ("handoff", "交接记录"),
    ];
    let mut cat_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    for (key, label) in cats {
        let active = cat == key;
        let k_owned = key.to_string();
        cat_row = cat_row.child(
            div()
                .id(SharedString::from(format!("l1-cat-{key}")))
                .h(px(24.))
                .flex()
                .items_center()
                .px(px(SPACE_3))
                .rounded_full()
                .bg(rgb(if active {
                    pal().teal_soft
                } else {
                    pal().bg_card
                }))
                .border_1()
                .border_color(rgb(if active {
                    pal().teal_border
                } else {
                    pal().border_soft
                }))
                .text_size(px(FONT_CAPTION))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if active { pal().teal } else { pal().ink_2 }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cache_l1_cat = k_owned.clone();
                    cx.notify();
                }))
                .child(label),
        );
    }

    let filter_bar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(cat_row)
        .child(
            div().w(px(if compact { 200. } else { 260. })).child(
                Input::new(&app.cache_search_input)
                    .h(px(30.))
                    .cleanable(true)
                    .aria_label("搜索 L1 记忆标题或内容")
                    .prefix(
                        Icon::new(IconName::Search)
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                    ),
            ),
        );

    let mut cards_list = v_flex().w_full().gap(px(SPACE_SECTION));
    if cat != "native" {
        if filtered.is_empty() {
            cards_list = cards_list.child(empty_state_card(
                IconName::Sparkles,
                "当前筛选下暂无 L1 记忆卡片",
                "点右上角「+ 记一条」手动沉淀，或点「AI 整理」从最近会话自动提炼决策与避坑。",
                None,
            ));
        } else {
            for rec in filtered.iter().take(80) {
                let mid = rec.id.clone();
                let rec_for_toggle = (*rec).clone();
                let mid_arch = rec.id.clone();
                let status_arch = rec.status.clone();
                let mid_exp = rec.id.clone();
                let is_exp = app.expanded_memory_ids.contains(&rec.id);
                let src_ev_id = rec.source_event_id;
                let src_agent = rec.source_agent.clone();
                let preview = if !rec.summary.trim().is_empty() {
                    rec.summary.trim().to_string()
                } else {
                    truncate_chars(rec.body.trim(), 160)
                };

                let mut meta_row = h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(pill(memory_kind_label(&rec.kind), memory_kind_tone(&rec.kind)));
                if app.cache_scope == CacheScope::AllProjects && !rec.project.is_empty() {
                    meta_row = meta_row.child(mono_pill(rec.project.clone()));
                }
                if let Some(ref ag) = rec.source_agent {
                    if !ag.is_empty() {
                        meta_row = meta_row.child(agent_chip(ag));
                    }
                }
                meta_row = meta_row.child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(format!("~{} tok", rec.token_estimate.max(1))),
                );

                let actions = h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_shrink_0()
                    .child(
                        Switch::new(SharedString::from(format!("l1-auto-{mid}")))
                            .checked(rec.auto_load)
                            .label("开场自载")
                            .on_click(cx.listener(move |this, val: &bool, _, cx| {
                                this.toggle_memory_autoload(rec_for_toggle.clone(), *val, cx);
                            })),
                    )
                    .child(action_btn(
                        SharedString::from(format!("l1-trace-{mid}")),
                        "溯源 L2 原文 ↗",
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.trace_memory_to_l2(src_ev_id, src_agent.clone(), cx);
                        }),
                    ))
                    .child(action_btn(
                        SharedString::from(format!("l1-arch-{mid}")),
                        "归档",
                        BtnKind::Ghost,
                        Some(IconName::Trash),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.archive_memory_with_undo(mid_arch.clone(), status_arch.clone(), cx);
                        }),
                    ));

                let mut card = card_surface()
                    .gap(px(SPACE_GROUP))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .flex_wrap()
                            .child(meta_row)
                            .child(actions),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("l1-title-{mid}")))
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink_focal))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_memory_expanded(mid_exp.clone(), cx);
                            }))
                            .child(rec.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_BODY))
                            .line_height(px(19.))
                            .text_color(rgb(pal().ink_2))
                            .child(if is_exp {
                                rec.body.clone()
                            } else {
                                preview
                            }),
                    );

                if !is_exp && rec.body.len() > 160 {
                    let mid_more = rec.id.clone();
                    card = card.child(
                        div()
                            .id(SharedString::from(format!("l1-more-{mid}")))
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().indigo_active))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_memory_expanded(mid_more.clone(), cx);
                            }))
                            .child("展开全文"),
                    );
                }

                cards_list = cards_list.child(card);
            }
        }
    }

    let mut root = v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(breadcrumb)
        .child(filter_bar);

    if cat != "native" {
        root = root.child(cards_list);
    }
    root.child(render_native_memories_section(app, compact, cx))
}

// ---------------------------------------------------------------------------
// L2 Drill-Down View: FTS5 Search + Agent Filter Chips + Archived Sessions / Events
// ---------------------------------------------------------------------------

fn render_l2_drill_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let q = app.cache_search_query.trim().to_ascii_lowercase();
    let ag_filter = app.cache_l2_agent.as_str();

    let sessions: Vec<_> = app
        .snapshot
        .sessions
        .iter()
        .filter(|s| {
            if s.is_private {
                return false;
            }
            if app.cache_scope == CacheScope::SingleProject
                && !app.active_project.is_empty()
                && s.project != app.active_project
            {
                return false;
            }
            if ag_filter != "all" && s.source != ag_filter {
                return false;
            }
            if q.is_empty() {
                true
            } else {
                s.title.to_ascii_lowercase().contains(&q)
                    || s.summary.to_ascii_lowercase().contains(&q)
                    || s.project.to_ascii_lowercase().contains(&q)
                    || s.source.to_ascii_lowercase().contains(&q)
            }
        })
        .collect();

    let breadcrumb = render_drill_breadcrumb(
        app,
        format!("L2 原始归档 · 匹配 {} 段会话", sessions.len()),
        cx,
    );

    let agents: [(&str, &str); 7] = [
        ("all", "全部"),
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("dsh", "DSH"),
        ("antigravity", "Antigravity"),
        ("opencode", "OpenCode"),
        ("zcode", "ZCode"),
    ];
    let mut ag_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    for (key, label) in agents {
        let active = ag_filter == key;
        let k_owned = key.to_string();
        ag_row = ag_row.child(
            div()
                .id(SharedString::from(format!("l2-ag-{key}")))
                .h(px(24.))
                .flex()
                .items_center()
                .px(px(SPACE_3))
                .rounded_full()
                .bg(rgb(if active {
                    pal().ochre_soft
                } else {
                    pal().bg_card
                }))
                .border_1()
                .border_color(rgb(if active {
                    pal().ochre_border
                } else {
                    pal().border_soft
                }))
                .text_size(px(FONT_CAPTION))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if active { pal().ochre } else { pal().ink_2 }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cache_l2_agent = k_owned.clone();
                    cx.notify();
                }))
                .child(label),
        );
    }

    let filter_bar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(ag_row)
        .child(
            div().w(px(if compact { 200. } else { 280. })).child(
                Input::new(&app.cache_search_input)
                    .h(px(30.))
                    .cleanable(true)
                    .aria_label("FTS5 搜索会话标题、摘要或项目")
                    .prefix(
                        Icon::new(IconName::Search)
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                    ),
            ),
        );

    // Optional traced L2 event banner when user clicked `溯源 L2 原文 ↗` from L1
    let trace_banner: Option<AnyElement> = app.cache_trace_event_id.map(|ev_id| {
        let matched = app
            .snapshot
            .project_events
            .iter()
            .find(|(_, ev)| ev.id == ev_id);
        let desc = if let Some((sess, ev)) = matched {
            format!(
                "溯源命中事件 #{ev_id} · {} · {}",
                sess.title,
                truncate_chars(&ev.content, 110)
            )
        } else {
            format!("正在溯源原始事件 #{ev_id}（可按 Agent 或关键词进一步定位）")
        };
        h_flex()
            .w_full()
            .px(px(SPACE_3))
            .py(px(SPACE_2))
            .rounded(px(9.))
            .bg(rgb(pal().ochre_soft))
            .border_1()
            .border_color(rgb(pal().ochre_border))
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ochre_meta))
                    .child(desc),
            )
            .child(action_btn(
                "l2-clear-trace",
                "清除溯源",
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.cache_trace_event_id = None;
                    cx.notify();
                }),
            ))
            .into_any_element()
    });

    let mut list = v_flex().w_full().gap(px(SPACE_SECTION));
    if sessions.is_empty() {
        list = list.child(empty_state_card(
            IconName::Database,
            "暂无匹配的 L2 原始归档会话",
            "调整 Agent 筛选或搜索关键词，或回「实时总览」执行一次立即同步。",
            None,
        ));
    } else {
        for (idx, s) in sessions.iter().take(60).enumerate() {
            let sid_open = s.session_id.clone();
            let sid_rem = s.session_id.clone();
            let sid_xfer = s.session_id.clone();
            let src_rem = s.source.clone();
            let proj_rem = s.project.clone();
            let quote_rem = if !s.summary.trim().is_empty() {
                s.summary.clone()
            } else {
                s.title.clone()
            };

            list = list.child(
                card_surface()
                    .gap(px(SPACE_GROUP))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_2))
                            .flex_wrap()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .items_center()
                                    .gap(px(SPACE_2))
                                    .child(agent_chip(&s.source))
                                    .when(!s.project.is_empty(), |el| {
                                        el.child(mono_pill(s.project.clone()))
                                    })
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_MONO_META))
                                            .text_color(rgb(pal().ink_muted))
                                            .child(format!(
                                                "{} 轮 · {} 事件",
                                                s.turn_count, s.event_count
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(SPACE_2))
                                    .flex_shrink_0()
                                    .child(action_btn(
                                        SharedString::from(format!("l2-open-{idx}")),
                                        "查看原文",
                                        BtnKind::Ghost,
                                        Some(IconName::ArrowUpRight),
                                        true,
                                        false,
                                        cx.listener(move |this, _, _, cx| {
                                            this.jump_to_session_event(sid_open.clone(), None, cx);
                                        }),
                                    ))
                                    .child(action_btn(
                                        SharedString::from(format!("l2-promote-{idx}")),
                                        "升格到 L1",
                                        BtnKind::Secondary,
                                        Some(IconName::Sparkles),
                                        true,
                                        false,
                                        cx.listener(move |this, _, window, cx| {
                                            this.open_remember_dialog(
                                                sid_rem.clone(),
                                                0,
                                                src_rem.clone(),
                                                proj_rem.clone(),
                                                quote_rem.clone(),
                                                window,
                                                cx,
                                            );
                                        }),
                                    ))
                                    .child(action_btn(
                                        SharedString::from(format!("l2-handoff-{idx}")),
                                        "交接续聊",
                                        BtnKind::Primary,
                                        Some(IconName::ArrowRightLeft),
                                        true,
                                        false,
                                        cx.listener(move |this, _, _, cx| {
                                            this.open_transfer_for_session(sid_xfer.clone(), cx);
                                        }),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink_focal))
                            .child(if s.title.trim().is_empty() {
                                "（无标题会话）".to_string()
                            } else {
                                s.title.clone()
                            }),
                    )
                    .when(!s.summary.trim().is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(truncate_chars(s.summary.trim(), 160)),
                        )
                    }),
            );
        }
    }

    let mut root = v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(breadcrumb)
        .child(filter_bar);
    if let Some(tb) = trace_banner {
        root = root.child(tb);
    }
    root.child(list)
}

fn render_native_memories_section(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let all_native = &app.snapshot.project_native_memories;
    let total_cnt = all_native.len();

    let mut agents_present: Vec<String> = all_native
        .iter()
        .map(|n| n.source_agent.clone())
        .collect();
    agents_present.sort();
    agents_present.dedup();

    let filtered: Vec<_> = all_native
        .iter()
        .filter(|n| match app.native_agent_filter.as_deref() {
            Some(f) => n.source_agent == f,
            None => true,
        })
        .collect();

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            div()
                .id("pj-native-toggle")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_2))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.native_section_open = !this.native_section_open;
                    cx.notify();
                }))
                .child(
                    Icon::new(if app.native_section_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .small()
                    .text_color(rgb(pal().ink_muted)),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child(format!("各 Agent 原生记忆 ({total_cnt})")),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .child(action_btn(
                    "pj-native-fuse",
                    "AI 融合整合",
                    BtnKind::Secondary,
                    Some(IconName::Sparkles),
                    true,
                    app.active_project.is_empty(),
                    cx.listener(|this, _, window, cx| {
                        this.open_organize_modal(true, window, cx);
                    }),
                )),
        );

    let mut wrap = v_flex().w_full().gap(px(SPACE_WELL)).child(header);
    if !app.native_section_open {
        return wrap;
    }

    if total_cnt == 0 {
        let all_total = app.snapshot.all_native_total;
        let global_cnt = app.snapshot.global_native_memories.len();
        let body: AnyElement = if all_total > 0 {
            let breakdown = format_native_agent_breakdown(&app.snapshot.all_native_by_agent);
            let mut box_el = tonal_well()
                .bg(rgb(pal().bg_soft))
                .p(px(SPACE_CARD))
                .gap(px(SPACE_GROUP))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink_2))
                        .child(format!(
                            "当前项目暂无原生记忆；全库已发现 {all_total} 条（{breakdown}）"
                        )),
                );
            let top_projects: Vec<_> = app
                .snapshot
                .native_projects_top
                .iter()
                .filter(|(p, _)| p != &app.active_project)
                .take(4)
                .cloned()
                .collect();
            if !top_projects.is_empty() || global_cnt > 0 {
                let mut actions_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
                for (proj_name, cnt) in top_projects {
                    let pid = proj_name.clone();
                    actions_row = actions_row.child(action_btn(
                        SharedString::from(format!("nm-jump-{pid}")),
                        format!("{proj_name} ({cnt})"),
                        BtnKind::Secondary,
                        Some(IconName::ArrowUpRight),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.open_project(pid.clone(), ProjectTab::Context, cx);
                        }),
                    ));
                }
                if global_cnt > 0 {
                    actions_row = actions_row.child(action_btn(
                        "nm-expand-global",
                        format!("查看全局记忆与指令 ({global_cnt})"),
                        BtnKind::Ghost,
                        Some(IconName::ChevronDown),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.global_native_strip_open = true;
                            cx.notify();
                        }),
                    ));
                }
                box_el = box_el.child(actions_row);
            }
            box_el.into_any_element()
        } else {
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .p(px(SPACE_CARD))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink_muted))
                        .child("暂未在本项目发现 Claude Code / ZCode / Codex 等 Agent 的原生记忆文件。"),
                )
                .into_any_element()
        };
        wrap = wrap.child(body);
        return wrap;
    }

    // Agent filter pills
    let all_active = app.native_agent_filter.is_none();
    let mut filter_bar = h_flex().items_center().gap(px(SPACE_2)).flex_wrap().child(
        native_filter_pill(
            "nm-flt-all",
            "全部",
            all_active,
            cx.listener(|this, _, _, cx| {
                this.native_agent_filter = None;
                cx.notify();
            }),
        ),
    );
    for ag in agents_present {
        let active = app.native_agent_filter.as_deref() == Some(ag.as_str());
        let ag_c = ag.clone();
        filter_bar = filter_bar.child(native_filter_pill(
            SharedString::from(format!("nm-flt-{ag}")),
            agent_short_name(&ag),
            active,
            cx.listener(move |this, _, _, cx| {
                this.native_agent_filter = Some(ag_c.clone());
                cx.notify();
            }),
        ));
    }
    wrap = wrap.child(filter_bar);

    let cols = if compact { 2 } else { 3 };
    let mut grid = v_flex().gap(px(SPACE_SECTION));
    let mut row = h_flex().w_full().items_stretch().gap(px(SPACE_SECTION));

    for (idx, nm) in filtered.iter().enumerate() {
        let nid = nm.id.clone();
        let nid_expand = nid.clone();
        let nid_adopt = nid.clone();
        let nid_dismiss = nid.clone();
        let is_expanded = app.expanded_native_ids.contains(&nid);
        let is_adopted = nm.adopted_memory_id.is_some();

        let body_text = if is_expanded {
            nm.body.clone()
        } else {
            memory_core::truncate_chars(&nm.summary, 84)
        };

        let mut card_top = v_flex()
            .id(SharedString::from(format!("nm-body-{nid_expand}")))
            .flex_1()
            .gap(px(SPACE_GROUP))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded_native_ids.remove(&nid_expand) {
                    this.expanded_native_ids.insert(nid_expand.clone());
                }
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(agent_chip(&nm.source_agent))
                    .child(pill(native_kind_label(&nm.kind), native_kind_tone(&nm.kind)))
                    .child(
                        div()
                            .ml_auto()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(pal().ink_muted))
                            .child(format!("~{} tok", nm.token_estimate.max(1))),
                    ),
            )
            .child(
                div()
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(18.))
                    .text_color(rgb(pal().ink))
                    .child(nm.title.clone()),
            )
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .line_height(px(18.))
                    .text_color(rgb(pal().ink_2))
                    .child(body_text),
            );

        if is_expanded {
            card_top = card_top.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .truncate()
                    .child(short_origin_path(&nm.origin_path)),
            );
        }

        let left_action: AnyElement = if is_adopted {
            pill_with_icon(IconName::Check, "已整合", PillTone::Ok).into_any_element()
        } else {
            action_btn(
                SharedString::from(format!("nm-adopt-{nid_adopt}")),
                "采纳为共享记忆",
                BtnKind::Secondary,
                Some(IconName::Plus),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.adopt_native_memory_action(nid_adopt.clone(), true, false, cx);
                }),
            )
            .into_any_element()
        };

        let card = card_surface()
            .flex_1()
            .min_w(px(230.))
            .gap(px(SPACE_GROUP))
            .child(card_top)
            .child(
                h_flex()
                    .pt(px(SPACE_GROUP))
                    .border_t_1()
                    .border_color(rgb(pal().border_soft))
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .child(left_action)
                    .child(action_btn(
                        SharedString::from(format!("nm-dismiss-{nid_dismiss}")),
                        "忽略",
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_native_memory_action(nid_dismiss.clone(), cx);
                        }),
                    )),
            );

        row = row.child(card);
        if (idx + 1) % cols == 0 || idx + 1 == filtered.len() {
            grid = grid.child(row);
            row = h_flex().w_full().items_stretch().gap(px(SPACE_SECTION));
        }
    }

    wrap.child(grid)
}

fn render_globals_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut pref_pills = h_flex().gap(px(SPACE_2)).flex_wrap();
    if app.snapshot.global_prefs.is_empty() {
        pref_pills = pref_pills.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child("暂无全局个人偏好"),
        );
    } else {
        for g in &app.snapshot.global_prefs {
            pref_pills = pref_pills.child(pill(
                g.title.clone(),
                if app.receive_shared_prefs {
                    PillTone::Teal
                } else {
                    PillTone::Neutral
                },
            ));
        }
    }

    let global_native = &app.snapshot.global_native_memories;
    let gn_cnt = global_native.len();

    let mut card = card_surface()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child("全局共享个人偏好"),
                )
                .child(
                    Checkbox::new("pj-recv-prefs")
                        .checked(app.receive_shared_prefs)
                        .label("本项目接收共享个人偏好")
                        .on_change(cx.listener(|this, val: &bool, _, cx| {
                            this.receive_shared_prefs = *val;
                            cx.notify();
                        })),
                ),
        )
        .child(pref_pills);

    if gn_cnt > 0 {
        let mut agent_tags: Vec<String> = global_native
            .iter()
            .map(|n| n.source_agent.clone())
            .collect();
        agent_tags.sort();
        agent_tags.dedup();
        let mut chips = h_flex().items_center().gap(px(SPACE_1)).flex_wrap();
        for ag in agent_tags {
            chips = chips.child(agent_chip(&ag));
        }

        let strip_header = div()
            .id("pj-global-native-toggle")
            .w_full()
            .pt(px(SPACE_WELL))
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .flex_wrap()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.global_native_strip_open = !this.global_native_strip_open;
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(
                        Icon::new(if app.global_native_strip_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .xsmall()
                        .text_color(rgb(pal().ink_muted)),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_2))
                            .child(format!("各 Agent 全局记忆与指令 ({gn_cnt})")),
                    ),
            )
            .child(chips);

        card = card.child(strip_header);

        if app.global_native_strip_open {
            let mut list = v_flex().w_full().gap(px(SPACE_2));
            for gn in global_native {
                let gid = gn.id.clone();
                let gid_adopt = gid.clone();
                let gid_dismiss = gid.clone();
                let adopted = gn.adopted_memory_id.is_some();

                let right_el: AnyElement = if adopted {
                    pill_with_icon(IconName::Check, "已整合", PillTone::Ok).into_any_element()
                } else {
                    action_btn(
                        SharedString::from(format!("gn-adopt-{gid_adopt}")),
                        "采纳为全局偏好",
                        BtnKind::Secondary,
                        Some(IconName::Plus),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.adopt_native_memory_action(gid_adopt.clone(), true, true, cx);
                        }),
                    )
                    .into_any_element()
                };

                list = list.child(
                    h_flex()
                        .w_full()
                        .px(px(SPACE_3))
                        .py(px(SPACE_2))
                        .rounded(px(8.))
                        .bg(rgb(pal().bg_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(px(220.))
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(agent_chip(&gn.source_agent))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(SPACE_1))
                                        .child(
                                            div()
                                                .text_size(px(FONT_UI_SM))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(pal().ink))
                                                .truncate()
                                                .child(gn.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FONT_CAPTION))
                                                .text_color(rgb(pal().ink_muted))
                                                .truncate()
                                                .child(gn.summary.clone()),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(4.))
                                .flex_shrink_0()
                                .child(right_el)
                                .child(action_btn(
                                    SharedString::from(format!("gn-dismiss-{gid_dismiss}")),
                                    "忽略",
                                    BtnKind::Ghost,
                                    None,
                                    true,
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.dismiss_native_memory_action(gid_dismiss.clone(), cx);
                                    }),
                                )),
                        ),
                );
            }
            card = card.child(list);
        }
    }

    card
}

fn native_filter_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(24.))
        .px(px(SPACE_3))
        .rounded_full()
        .border_1()
        .border_color(rgb(if active { pal().indigo_border } else { pal().border }))
        .bg(rgb(if active { pal().indigo_wash } else { pal().bg_card }))
        .text_color(rgb(if active { pal().indigo_active } else { pal().ink_2 }))
        .text_size(px(FONT_CAPTION))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(rgb(pal().bg_hover))
            }
        })
        .on_click(on_click)
        .child(label.into())
}

fn render_handoff_tab(
    app: &MemoryRecallApp,
    _compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let is_all = app.cache_scope == CacheScope::AllProjects;
    let scoped_handoffs: Vec<_> = app
        .snapshot
        .handoffs
        .iter()
        .filter(|h| is_all || h.project == app.active_project)
        .collect();

    let header = v_flex()
        .w_full()
        .gap(px(SPACE_GROUP))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(action_btn(
                            "handoff-back-overview",
                            "← 返回三层全景",
                            BtnKind::Secondary,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.project_tab = ProjectTab::Context;
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child("交接记录"),
                        )
                        .child(mono_pill(format!("{} 条", scoped_handoffs.len()))),
                )
                .child(action_btn(
                    "handoff-new-from-conv",
                    "发起新交接 →",
                    BtnKind::Primary,
                    Some(IconName::ArrowRightLeft),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.conv_handoff_first = true;
                        this.set_view(ActiveView::Conversations);
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(p.ink_muted))
                .child("自动归档每次跨 Agent 原生会话迁移与交接提示词，支持一键拉起终端继续或复制复用；要发起新的交接，请从「会话与交接」选择任意会话。"),
        );

    let mut root = v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(header);

    if scoped_handoffs.is_empty() {
        root = root.child(empty_state_card(
            IconName::ArrowRightLeft,
            "暂无跨 Agent 交接记录",
            "在「会话与交接」选中任意对话并点击「带到其他 Agent 继续」，无论是原生创建目标会话还是生成交接提示词，都会自动记录在这里方便随时复用。",
            Some(
                action_btn(
                    "handoff-empty-go",
                    "前往会话与交接",
                    BtnKind::Primary,
                    Some(IconName::ArrowRightLeft),
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.conv_handoff_first = true;
                        this.set_view(ActiveView::Conversations);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            ),
        ));
        return root;
    }

    let mut list = v_flex().w_full().gap(px(SPACE_SECTION));
    for (idx, h) in scoped_handoffs.into_iter().enumerate() {
        let is_native = h.mode == "native_migration";
        let mode_pill = if is_native {
            pill("原生会话迁移", PillTone::Ok)
        } else {
            pill("交接提示词", PillTone::Accent)
        };
        let ts_label = format!("{} {}", short_date(&h.created_at), short_hhmm(&h.created_at));

        let mut top_left = h_flex()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_2))
            .flex_wrap()
            .child(mode_pill);
        if h.is_active_next {
            top_left = top_left.child(pill_with_icon(
                IconName::BookmarkCheck,
                "下次启动自动注入",
                PillTone::Ochre,
            ));
        }
        top_left = top_left.child(agent_chip(&h.target_agent));
        if is_all && !h.project.is_empty() {
            top_left = top_left.child(mono_pill(h.project.clone()));
        }

        let body_el: AnyElement = if is_native && !h.resume_command.trim().is_empty() {
            let mut box_el = v_flex()
                .w_full()
                .gap(px(SPACE_1))
                .child(code_well().child(h.resume_command.clone()));
            if let Some(ref bak) = h.backup_path.as_deref().filter(|s| !s.trim().is_empty()) {
                box_el = box_el.child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .truncate()
                        .child(format!("覆盖前已备份至 {bak}")),
                );
            }
            box_el.into_any_element()
        } else {
            let preview_lines: Vec<String> = h
                .content_md
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(4)
                .map(|s| truncate_chars(s, 140))
                .collect();
            let mut preview = v_flex()
                .w_full()
                .p(px(SPACE_WELL))
                .rounded(px(8.))
                .bg(rgb(p.bg_soft))
                .gap(px(SPACE_1));
            for line in preview_lines {
                preview = preview.child(
                    div()
                        .w_full()
                        .text_size(px(FONT_UI_SM))
                        .line_height(px(18.))
                        .text_color(rgb(p.ink_2))
                        .child(line),
                );
            }
            preview.into_any_element()
        };

        let hid_del = h.id.clone();
        let mut footer_left = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
        if is_native {
            let cmd_launch = h.resume_command.clone();
            let proj_launch = h.project.clone();
            let cmd_copy = h.resume_command.clone();
            let has_cmd = !cmd_launch.trim().is_empty();
            footer_left = footer_left
                .child(action_btn(
                    SharedString::from(format!("hf-launch-{idx}")),
                    "在终端中打开继续",
                    BtnKind::Primary,
                    Some(IconName::ArrowUpRight),
                    true,
                    !has_cmd,
                    cx.listener(move |this, _, _, cx| {
                        this.launch_handoff_command(cmd_launch.clone(), proj_launch.clone(), cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("hf-copy-cmd-{idx}")),
                    "复制恢复命令",
                    BtnKind::Secondary,
                    Some(IconName::Copy),
                    true,
                    !has_cmd,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                        this.show_toast("已复制恢复命令", cx);
                    }),
                ));
            if let Some(src_sid) = h.source_session_ids.first().cloned() {
                footer_left = footer_left.child(action_btn(
                    SharedString::from(format!("hf-src-{idx}")),
                    "查看原会话",
                    BtnKind::Ghost,
                    Some(IconName::ExternalLink),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.jump_to_session_event(src_sid.clone(), None, cx);
                    }),
                ));
            }
        } else {
            let md_copy = h.content_md.clone();
            let hid_toggle = h.id.clone();
            let next_active = !h.is_active_next;
            footer_left = footer_left
                .child(action_btn(
                    SharedString::from(format!("hf-copy-md-{idx}")),
                    "复制交接稿",
                    BtnKind::Primary,
                    Some(IconName::Copy),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(md_copy.clone()));
                        this.show_toast("已复制交接稿", cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("hf-auto-{idx}")),
                    if h.is_active_next {
                        "取消自动注入"
                    } else {
                        "设为下次启动自动注入"
                    },
                    if h.is_active_next {
                        BtnKind::Secondary
                    } else {
                        BtnKind::Ochre
                    },
                    Some(IconName::BookmarkCheck),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.toggle_handoff_active_next(hid_toggle.clone(), next_active, cx);
                    }),
                ));
        }

        let card = card_surface()
            .id(SharedString::from(format!("handoff-card-{idx}")))
            .w_full()
            .gap(px(SPACE_WELL))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(top_left)
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(p.ink_muted))
                            .child(ts_label),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.ink_focal))
                    .child(h.title.clone()),
            )
            .child(body_el)
            .child(
                h_flex()
                    .w_full()
                    .pt(px(SPACE_WELL))
                    .border_t_1()
                    .border_color(rgb(p.border_soft))
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(footer_left)
                    .child(action_btn(
                        SharedString::from(format!("hf-del-{idx}")),
                        "删除",
                        BtnKind::Ghost,
                        Some(IconName::Trash),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.delete_handoff_action(hid_del.clone(), cx);
                        }),
                    )),
            );

        list = list.child(card);
    }

    root.child(list)
}

#[allow(dead_code)]
fn render_review_tab(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let all_items = &app.snapshot.review_memories;
    let cur_proj_cnt = all_items
        .iter()
        .filter(|m| m.project == app.active_project)
        .count();
    let filtered: Vec<_> = match app.review_scope {
        ReviewScope::CurrentProject => all_items
            .iter()
            .filter(|m| m.project == app.active_project)
            .collect(),
        ReviewScope::AllProjects => all_items.iter().collect(),
    };

    let scope_bar = h_flex().items_center().gap(px(SPACE_2)).flex_wrap().child(
        div()
            .id("rv-scope-cur")
            .h(px(24.))
            .flex()
            .items_center()
            .px(px(SPACE_3))
            .rounded_full()
            .border_1()
            .border_color(rgb(if app.review_scope == ReviewScope::CurrentProject {
                pal().indigo_border
            } else {
                pal().border
            }))
            .bg(rgb(if app.review_scope == ReviewScope::CurrentProject {
                pal().indigo_wash
            } else {
                pal().bg_card
            }))
            .text_color(rgb(if app.review_scope == ReviewScope::CurrentProject {
                pal().indigo_active
            } else {
                pal().ink_2
            }))
            .text_size(px(FONT_CAPTION))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.review_scope = ReviewScope::CurrentProject;
                cx.notify();
            }))
            .child(format!("当前项目（{cur_proj_cnt}）")),
    )
    .child(
        div()
            .id("rv-scope-all")
            .h(px(24.))
            .flex()
            .items_center()
            .px(px(SPACE_3))
            .rounded_full()
            .border_1()
            .border_color(rgb(if app.review_scope == ReviewScope::AllProjects {
                pal().indigo_border
            } else {
                pal().border
            }))
            .bg(rgb(if app.review_scope == ReviewScope::AllProjects {
                pal().indigo_wash
            } else {
                pal().bg_card
            }))
            .text_color(rgb(if app.review_scope == ReviewScope::AllProjects {
                pal().indigo_active
            } else {
                pal().ink_2
            }))
            .text_size(px(FONT_CAPTION))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.review_scope = ReviewScope::AllProjects;
                cx.notify();
            }))
            .child(format!("全部项目（{}）", all_items.len())),
    );

    let mut wrap = v_flex().gap(px(SPACE_SECTION)).child(scope_bar);

    if filtered.is_empty() {
        wrap = wrap.child(empty_state_card(
            IconName::CircleCheck,
            "所有待审提议与冲突已处理完毕",
            if app.review_scope == ReviewScope::CurrentProject && all_items.len() > cur_proj_cnt {
                "当前项目已清空，点击上方「全部项目」查看其他项目的待审项。"
            } else {
                "新的 Agent 记忆提议或冲突结论出现时会汇总在此处。"
            },
            None,
        ));
        return wrap;
    }

    for item in filtered {
        let mid = item.id.clone();
        let prev_status = item.status.clone();
        let is_conflict = item.status == "conflict";
        let is_stale = item.status == "stale";
        let old_mem = item
            .conflict_with_id
            .as_deref()
            .and_then(|oid| app.snapshot.all_memories.iter().find(|m| m.id == oid));

        let badge = if is_conflict {
            pill_with_icon(IconName::TriangleAlert, "冲突待裁决", PillTone::Rose)
        } else if is_stale {
            pill_with_icon(IconName::Clock, "过期待复核", PillTone::Ochre)
        } else {
            pill_with_icon(IconName::Inbox, "Agent 新提议", PillTone::Ochre)
        };

        let mut card = card_surface()
            .gap(px(SPACE_WELL))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(badge)
                    .child(agent_chip(item.source_agent.as_deref().unwrap_or("manual")))
                    .child(mono_pill(item.project.clone()))
                    .child(
                        div()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink))
                            .child(item.title.clone()),
                    ),
            );

        if let Some(old) = old_mem {
            let old_box = tonal_well()
                .flex_1()
                .min_w(px(220.))
                .bg(rgb(pal().bg_well))
                .border_1()
                .border_color(rgb(pal().border))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_muted))
                        .child(format!("旧记忆：{}", old.title)),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(pal().ink_2))
                        .child(old.body.clone()),
                );
            let new_box = tonal_well()
                .flex_1()
                .min_w(px(220.))
                .bg(rgb(pal().diff_add_bg))
                .border_1()
                .border_color(rgb(pal().ok_border))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().diff_add_fg))
                        .child(format!("新结论：{}", item.title)),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(pal().ink))
                        .child(item.body.clone()),
                );
            let diff_row = if compact {
                v_flex().gap(px(SPACE_GROUP)).child(old_box).child(new_box)
            } else {
                h_flex().items_stretch().gap(px(SPACE_WELL)).child(old_box).child(new_box)
            };
            card = card.child(diff_row);
        } else {
            card = card.child(
                div()
                    .text_size(px(FONT_BODY))
                    .line_height(px(20.))
                    .text_color(rgb(pal().ink_2))
                    .child(item.body.clone()),
            );
        }

        let mut actions = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
        if is_conflict && old_mem.is_some() {
            let m_rep = mid.clone();
            let m_keep = mid.clone();
            let m_merge = mid.clone();
            actions = actions
                .child(action_btn(
                    SharedString::from(format!("rv-rep-{mid}")),
                    "采纳新结论并替代旧记忆",
                    BtnKind::Ok,
                    Some(IconName::Check),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.resolve_conflict_action(m_rep.clone(), ConflictResolution::Replace, cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("rv-merge-{mid}")),
                    "合并保留两者",
                    BtnKind::Secondary,
                    Some(IconName::Layers),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.resolve_conflict_action(m_merge.clone(), ConflictResolution::Merge, cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("rv-keep-{mid}")),
                    "保留旧记忆",
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.resolve_conflict_action(
                            m_keep.clone(),
                            ConflictResolution::KeepExisting,
                            cx,
                        );
                    }),
                ));
        } else {
            let m_ok = mid.clone();
            let m_drop = mid.clone();
            actions = actions
                .child(action_btn(
                    SharedString::from(format!("rv-ok-{mid}")),
                    if is_stale {
                        "确认仍有效（续期）"
                    } else {
                        "确认记住"
                    },
                    BtnKind::Ok,
                    Some(IconName::Check),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.approve_memory_action(m_ok.clone(), cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("rv-drop-{mid}")),
                    "忽略",
                    BtnKind::Ghost,
                    Some(IconName::Trash),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.archive_memory_with_undo(m_drop.clone(), prev_status.clone(), cx);
                    }),
                ));
        }

        if let Some(sid) = item.source_session_id.clone() {
            let eid = item.source_event_id;
            actions = actions.child(action_btn(
                SharedString::from(format!("rv-jump-{mid}")),
                "核对原话出处",
                BtnKind::Secondary,
                Some(IconName::ArrowUpRight),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.jump_to_session_event(sid.clone(), eid, cx);
                }),
            ));
        }

        wrap = wrap.child(card.child(actions));
    }

    wrap
}
