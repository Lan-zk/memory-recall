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
    auto_run_strip_text, compute_all_projects_l0_summary, compute_single_project_l0_tokens,
    format_native_agent_breakdown, l0_all_projects_health, l0_budget_health,
    merge_projects_with_custom, native_kind_label, native_kind_tone, organize_run_can_rollback,
    pick_ambient_auto_run, pick_ambient_auto_run_any, remind_pending_all, remind_pending_for,
    short_date, short_hhmm, short_origin_path, ActiveView, AllProjectsL0Summary, CacheDrillLevel,
    CacheL0Filter, CacheScope, ProjectTab, ReviewScope,
};
use crate::theme::{
    action_btn, agent_chip, agent_short_name, card_surface, code_well,
    display_memory_source_agent, ease_out_expo,
    empty_state_card, is_dark_mode, memory_kind_label, memory_kind_tone, mono_pill, pal, pill,
    pill_with_icon, spinner_action_btn, status_dot, tonal_well, BtnKind, PillTone, FONT_BODY,
    FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_CARD, SPACE_GROUP, SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION,
    SPACE_WELL,
};
use crate::views::cache_strata_canvas::{
    format_compact_tok, render_cache_strata_canvas, StrataCanvasData, STRATA_STAGE_H,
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
                .child(t!("project.all_projects_count", count = total_projects).into_owned()),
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
                    t!("project.pick_single_project").into_owned()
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

    let right_actions = if is_all_scope {
        let gp_count = app.snapshot.global_prefs.len();
        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(SPACE_2))
            .child(action_btn(
                "cache-hdr-handoff",
                t!("project.handoff_records").into_owned(),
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
                "cache-hdr-global-prefs",
                t!("project.global_prefs_hdr_btn", count = gp_count).into_owned(),
                BtnKind::Secondary,
                Some(IconName::Sparkles),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.project_tab = ProjectTab::Context;
                    this.cache_scope = CacheScope::AllProjects;
                    this.set_cache_drill(CacheDrillLevel::L0, cx);
                }),
            ))
            .child(action_btn(
                "cache-hdr-remember",
                t!("project.remember_one").into_owned(),
                BtnKind::Primary,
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
    } else {
        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(SPACE_2))
            .child(action_btn(
                "cache-hdr-handoff",
                t!("project.handoff_records").into_owned(),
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
                t!("project.remember_one").into_owned(),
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
                t!("project.ai_organize").into_owned(),
                BtnKind::Primary,
                Some(IconName::Sparkles),
                true,
                app.active_project.is_empty(),
                cx.listener(|this, _, window, cx| {
                    this.open_organize_modal(false, window, cx);
                }),
            ))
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
        .child(left_group)
        .child(right_actions);

    let body = match app.project_tab {
        ProjectTab::Handoff => render_handoff_tab(app, compact, cx).into_any_element(),
        ProjectTab::Review => render_review_tab(app, compact, cx).into_any_element(),
        ProjectTab::Context => match app.cache_drill {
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
    let is_all = app.cache_scope == CacheScope::AllProjects;
    let run = if is_all {
        pick_ambient_auto_run_any(
            &app.snapshot.recent_organize_runs,
            &app.dismissed_auto_runs,
            now_epoch,
        )
    } else {
        pick_ambient_auto_run(
            &app.snapshot.recent_organize_runs,
            &app.active_project,
            &app.dismissed_auto_runs,
            now_epoch,
        )
    }
    .filter(|r| !app.rolled_back_runs.contains(&r.id))
    .cloned()?;

    let strip = auto_run_strip_text(&run);
    let text = if is_all && !run.project.is_empty() {
        format!("{} · {strip}", run.project)
    } else {
        strip
    };
    let can_rollback = organize_run_can_rollback(&run);
    let rid_rb = run.id.clone();
    let proj_rb = run.project.clone();
    let rid_dismiss = run.id.clone();

    let mut actions = h_flex().items_center().gap(px(SPACE_GROUP)).flex_shrink_0();
    if can_rollback {
        actions = actions.child(action_btn(
            "pj-auto-rollback",
            t!("project.undo_brief").into_owned(),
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
        t!("project.got_it").into_owned(),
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
                    .gap(px(SPACE_INLINE))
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
    let is_all_scope = app.cache_scope == CacheScope::AllProjects;
    let merged_projects = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let all_l0 = compute_all_projects_l0_summary(
        &merged_projects,
        &app.snapshot.all_memories,
        &app.snapshot.global_prefs,
        budget,
    );
    let (s_brief_tok, s_auto_l1_cnt, s_auto_l1_tok, s_global_tok) = compute_single_project_l0_tokens(
        &app.snapshot.active_memories,
        &app.snapshot.global_prefs,
        app.receive_shared_prefs,
    );
    let single_total_tok = s_brief_tok + s_auto_l1_tok + s_global_tok;

    let (l0_budget_ratio, l0_canvas_count, l0_blocks, l0_caption) = if is_all_scope {
        let ratio = (all_l0.max_project_tokens as f32 / budget as f32).clamp(0.0, 1.0);
        let peak = all_l0.max_project_tokens.max(1) as f32;
        let blocks: Vec<f32> = all_l0
            .rows
            .iter()
            .filter(|r| r.total_tokens > 0)
            .take(4)
            .map(|r| (r.total_tokens as f32 / peak).clamp(0.18, 1.0))
            .collect();
        let caption = t!(
            "strata.l0_caption_all",
            built = all_l0.built_count,
            total = all_l0.total_projects,
            max_tok = format_compact_tok(all_l0.max_project_tokens)
        )
        .into_owned();
        (ratio, all_l0.built_count, blocks, caption)
    } else {
        let ratio = (single_total_tok as f32 / budget as f32).clamp(0.0, 1.0);
        let mut weights: Vec<usize> = Vec::new();
        if s_brief_tok > 0 {
            weights.push(s_brief_tok);
        }
        for m in l1_recs.iter().filter(|m| m.auto_load) {
            weights.push(m.token_estimate.max(20) as usize);
        }
        let max_w = weights.iter().copied().max().unwrap_or(1).max(1) as f32;
        let blocks: Vec<f32> = weights
            .into_iter()
            .take(4)
            .map(|w| (w as f32 / max_w).clamp(0.18, 1.0))
            .collect();
        let caption = if !l0_recs.is_empty() {
            t!(
                "strata.l0_caption_single",
                tok = format_compact_tok(single_total_tok)
            )
            .into_owned()
        } else if single_total_tok > 0 {
            t!(
                "strata.l0_caption_single_nobrief",
                tok = format_compact_tok(single_total_tok)
            )
            .into_owned()
        } else {
            t!("strata.l0_caption_empty").into_owned()
        };
        let count = l0_recs.len().max(usize::from(single_total_tok > 0));
        let _ = s_auto_l1_cnt;
        (ratio, count, blocks, caption)
    };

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
        l0_count: l0_canvas_count,
        l0_caption,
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

    let (l0_role, l0_headline, l0_visual, l0_foot_left, l0_enter_label) = if is_all_scope {
        let foot = if all_l0.max_project_tokens > 0 {
            t!(
                "project.tier_l0_foot_all",
                used = format_commas(all_l0.max_project_tokens as i64),
                budget = format_commas(budget as i64),
                project = all_l0.max_project_name.as_deref().unwrap_or("")
            )
            .into_owned()
        } else {
            t!(
                "project.tier_l0_foot_all_empty",
                budget = format_commas(budget as i64)
            )
            .into_owned()
        };
        (
            t!("project.tier_l0_sub_all").into_owned(),
            t!(
                "project.tier_l0_headline_all",
                built = all_l0.built_count,
                total = all_l0.total_projects
            )
            .into_owned(),
            render_l0_all_health_badge(&all_l0).into_any_element(),
            foot,
            t!("project.tier_l0_enter_list").into_owned(),
        )
    } else {
        (
            t!("project.tier_l0_sub").into_owned(),
            t!("project.tier_l0_headline", count = l0_recs.len()).into_owned(),
            render_l0_health_badge(single_total_tok, budget).into_any_element(),
            t!(
                "project.tier_l0_foot_left",
                used = format_commas(single_total_tok as i64),
                budget = format_commas(budget as i64)
            )
            .into_owned(),
            t!("project.enter_tier").into_owned(),
        )
    };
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
        l0_role,
        l0_headline,
        l0_visual,
        l0_foot_left,
        t!("project.tier_hits_7d", count = l0_hits).into_owned(),
        l0_enter_label,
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
        t!("project.tier_l1_sub").into_owned(),
        t!("project.tier_l1_headline", count = l1_total).into_owned(),
        l1_visual,
        t!(
            "project.tier_l1_foot_left",
            dec = dec_cnt,
            pit = pit_cnt,
            rule = rule_cnt,
            native = native_cnt
        )
        .into_owned(),
        t!("project.tier_hits_7d", count = l1_hits).into_owned(),
        t!("project.enter_tier").into_owned(),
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
        t!("project.tier_l2_sub").into_owned(),
        t!("project.tier_l2_headline", count = l2_sessions).into_owned(),
        l2_visual,
        t!("project.tier_l2_foot_left", count = format_commas(l2_events)).into_owned(),
        t!("project.tier_hits_7d", count = l2_hits).into_owned(),
        t!("project.enter_tier").into_owned(),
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
        t!(
            "project.funnel_l1_ratio",
            count = format_commas(l1_total as i64),
            ratio = r
        )
        .into_owned()
    } else {
        t!("project.funnel_l1", count = format_commas(l1_total as i64)).into_owned()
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
                            t!("project.funnel_l2", count = format_commas(l2_events)).into_owned(),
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
                            if is_all_scope {
                                t!(
                                    "project.funnel_l0_all",
                                    built = all_l0.built_count,
                                    total = all_l0.total_projects
                                )
                                .into_owned()
                            } else {
                                t!(
                                    "project.funnel_l0",
                                    count = l0_recs.len(),
                                    tok = format_short_tok(single_total_tok)
                                )
                                .into_owned()
                            },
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
                                    .aria_label(t!("project.search_aria").into_owned())
                                    .prefix(
                                        Icon::new(IconName::Search)
                                            .xsmall()
                                            .text_color(rgb(palette.ink_muted)),
                                    ),
                            ),
                        )
                        .child(action_btn(
                            "cache-quick-search-l1",
                            t!("project.search_l1").into_owned(),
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
                            t!("project.search_l2").into_owned(),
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

    let remind_pill = if is_all_scope {
        remind_pending_all(&app.snapshot.auto_organize_candidates, &app.snapshot.config).map(
            |(projects, events)| {
                pill(
                    t!(
                        "project.remind_pending_all",
                        projects = projects,
                        events = events
                    )
                    .into_owned(),
                    PillTone::Accent,
                )
            },
        )
    } else {
        remind_pending_for(
            &app.snapshot.auto_organize_candidates,
            &app.snapshot.config,
            &app.active_project,
        )
        .map(|c| {
            pill(
                t!("project.remind_pending", count = c.new_events).into_owned(),
                PillTone::Accent,
            )
        })
    };

    let scope_note = match app.cache_scope {
        CacheScope::AllProjects => t!(
            "project.scope_all_note",
            count = all_l0.total_projects
        )
        .into_owned(),
        CacheScope::SingleProject => t!(
            "project.scope_single_note",
            project = app.active_project.as_str()
        )
        .into_owned(),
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
            &all_l0,
            single_total_tok,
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
    all_l0: &AllProjectsL0Summary,
    single_total_tok: usize,
    budget: usize,
    l1_total: usize,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let (l0_short_health, _, _) = l0_budget_health(single_total_tok, budget);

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
                                        .child(t!("project.deck_l0_title").into_owned()),
                                )
                                .child(mono_pill(format!(
                                    "{} · {l0_short_health}",
                                    format_short_tok(single_total_tok)
                                ))),
                        )
                        .child(action_btn(
                            "deck-l0-open",
                            t!("project.deck_l0_open").into_owned(),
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
                        .child(t!("project.deck_l0_hint").into_owned()),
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
                                .child(t!("project.deck_l0_empty").into_owned()),
                        )
                        .child(action_btn(
                            "deck-l0-gen",
                            t!("project.deck_l0_gen").into_owned(),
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
            let mut list = v_flex().w_full().flex_1().gap(px(SPACE_2));
            if all_l0.rows.is_empty() {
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
                                .child(t!("project.deck_proj_empty").into_owned()),
                        ),
                );
            } else {
                for (idx, row) in all_l0.rows.iter().take(5).enumerate() {
                    let pid = row.project.clone();
                    let l0_badge = if row.has_brief {
                        let (_, _, tone) = l0_budget_health(row.total_tokens, budget);
                        pill(format_short_tok(row.total_tokens), tone)
                    } else if row.auto_l1_count > 0 {
                        pill(format!("L1·{}", row.auto_l1_count), PillTone::Teal)
                    } else {
                        pill(t!("project.deck_proj_unbuilt").into_owned(), PillTone::Neutral)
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
                            }))
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .items_center()
                                    .gap(px(SPACE_GROUP))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_UI_SM))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(p.ink_focal))
                                            .child(row.project.clone()),
                                    )
                                    .child(l0_badge),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(p.ink_muted))
                                    .child(
                                        t!(
                                            "project.deck_proj_meta",
                                            l1 = row.l1_total_count,
                                            sessions = row.session_count
                                        )
                                        .into_owned(),
                                    ),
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
                                        .child(t!("project.deck_proj_title").into_owned()),
                                ),
                        )
                        .child(action_btn(
                            "deck-proj-manage",
                            t!("project.deck_proj_manage").into_owned(),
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
            let right_tag: AnyElement =
                if let Some(src) = display_memory_source_agent(m.source_agent.as_deref()) {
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
    } else if !match app.cache_scope {
        CacheScope::AllProjects => &app.snapshot.all_native_memories,
        CacheScope::SingleProject => &app.snapshot.project_native_memories,
    }
    .is_empty()
    {
        let native_src = match app.cache_scope {
            CacheScope::AllProjects => &app.snapshot.all_native_memories,
            CacheScope::SingleProject => &app.snapshot.project_native_memories,
        };
        for (idx, n) in native_src.iter().take(4).enumerate() {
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
        let empty_cta = if app.cache_scope == CacheScope::AllProjects {
            action_btn(
                "deck-l1-pick-project",
                t!("project.native_pick_project_fuse").into_owned(),
                BtnKind::Secondary,
                Some(IconName::FolderOpen),
                true,
                false,
                cx.listener(|this, _, window, cx| {
                    this.open_project_picker(window, cx);
                }),
            )
        } else {
            action_btn(
                "deck-l1-organize",
                t!("project.deck_l1_gen").into_owned(),
                BtnKind::Secondary,
                Some(IconName::Sparkles),
                true,
                app.active_project.is_empty(),
                cx.listener(|this, _, window, cx| {
                    this.open_organize_modal(false, window, cx);
                }),
            )
        };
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
                        .child(t!("project.deck_l1_empty").into_owned()),
                )
                .child(empty_cta),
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
                                .child(t!("project.deck_l1_title").into_owned()),
                        )
                        .child(mono_pill(t!("project.deck_l1_total", count = l1_total).into_owned())),
                )
                .child(action_btn(
                    "deck-l1-open",
                    t!("project.deck_l1_open").into_owned(),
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

fn render_l0_all_health_badge(summary: &AllProjectsL0Summary) -> impl IntoElement {
    let (label, tone) = l0_all_projects_health(summary);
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
    role: String,
    primary_metric: String,
    visual_bar: AnyElement,
    breakdown_line: String,
    hits_badge: String,
    enter_label: String,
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
                        .child(enter_label),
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
                    t!("project.back_overview").into_owned(),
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
                        .child(Tab::new().label(t!("project.tab_l0").into_owned()))
                        .child(Tab::new().label(t!("project.tab_l1").into_owned()))
                        .child(Tab::new().label(t!("project.tab_l2").into_owned()))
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
// L0 Drill-Down View: All-Projects Roster OR Single-Project Brief Editor
// ---------------------------------------------------------------------------

fn render_l0_drill_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    match app.cache_scope {
        CacheScope::AllProjects => render_l0_all_projects_view(app, compact, cx).into_any_element(),
        CacheScope::SingleProject => {
            render_l0_single_project_view(app, compact, cx).into_any_element()
        }
    }
}

fn render_l0_all_projects_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let budget = app.snapshot.config.ui.context_token_budget.max(400);
    let merged_projects = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let summary = compute_all_projects_l0_summary(
        &merged_projects,
        &app.snapshot.all_memories,
        &app.snapshot.global_prefs,
        budget,
    );

    let breadcrumb = render_drill_breadcrumb(
        app,
        t!(
            "project.l0_all_summary",
            built = summary.built_count,
            total = summary.total_projects,
            over = summary.over_budget_count
        )
        .into_owned(),
        cx,
    );

    let attention_count = summary.heavy_count + summary.over_budget_count;
    let unbuilt_count = summary.total_projects.saturating_sub(summary.built_count);
    let filter = app.cache_l0_filter;
    let q = app.cache_search_query.trim().to_ascii_lowercase();

    let filtered: Vec<_> = summary
        .rows
        .iter()
        .filter(|row| {
            let tab_ok = match filter {
                CacheL0Filter::Built => row.has_brief,
                CacheL0Filter::HeavyOrOver => {
                    let (_, _, tone) = l0_budget_health(row.total_tokens, budget);
                    matches!(tone, PillTone::Ochre | PillTone::Rose)
                }
                CacheL0Filter::Unbuilt => !row.has_brief,
                CacheL0Filter::All => true,
            };
            if !tab_ok {
                return false;
            }
            if q.is_empty() {
                true
            } else {
                row.project.to_ascii_lowercase().contains(&q)
            }
        })
        .collect();

    let filter_specs: [(CacheL0Filter, &'static str, String); 4] = [
        (
            CacheL0Filter::Built,
            "l0-flt-built",
            t!("project.l0_filter_built", count = summary.built_count).into_owned(),
        ),
        (
            CacheL0Filter::HeavyOrOver,
            "l0-flt-attn",
            t!("project.l0_filter_attention", count = attention_count).into_owned(),
        ),
        (
            CacheL0Filter::Unbuilt,
            "l0-flt-unbuilt",
            t!("project.l0_filter_unbuilt", count = unbuilt_count).into_owned(),
        ),
        (
            CacheL0Filter::All,
            "l0-flt-all",
            t!("project.l0_filter_all", count = summary.total_projects).into_owned(),
        ),
    ];

    let mut filter_pills = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    for (f_val, f_id, f_lbl) in filter_specs {
        let active = filter == f_val;
        filter_pills = filter_pills.child(native_filter_pill(
            f_id,
            f_lbl,
            active,
            cx.listener(move |this, _, _, cx| {
                this.cache_l0_filter = f_val;
                cx.notify();
            }),
        ));
    }

    let dark = is_dark_mode();
    let ochre_vis = if dark { pal().ochre } else { pal().ochre_border };
    let meter_track_col = Hsla {
        a: if dark { 0.11 } else { 0.08 },
        ..Hsla::from(rgb(pal().ink_focal))
    };

    let legend_row = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_1))
                        .child(status_dot(pal().indigo))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(t!("project.l0_legend_brief").into_owned()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_1))
                        .child(status_dot(pal().teal))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(t!("project.l0_legend_auto_l1").into_owned()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_1))
                        .child(status_dot(ochre_vis))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(t!("project.l0_legend_global").into_owned()),
                        ),
                ),
        )
        .child(
            div().w(px(if compact { 188. } else { 236. })).child(
                Input::new(&app.cache_search_input)
                    .h(px(28.))
                    .cleanable(true)
                    .aria_label(t!("project.l0_roster_search_aria").into_owned())
                    .prefix(
                        Icon::new(IconName::Search)
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                    ),
            ),
        );

    let mut rows_col = v_flex().w_full().gap(px(SPACE_2));
    if filtered.is_empty() {
        rows_col = rows_col.child(empty_state_card(
            IconName::Layers,
            t!("project.l0_roster_empty_title").into_owned(),
            t!("project.l0_roster_empty_desc").into_owned(),
            Some(
                action_btn(
                    "l0-roster-reset-all",
                    t!("project.l0_roster_show_all").into_owned(),
                    BtnKind::Secondary,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.cache_l0_filter = CacheL0Filter::All;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            ),
        ));
    } else {
        for (idx, row) in filtered.iter().take(80).enumerate() {
            let pid_row = row.project.clone();
            let pid_btn = row.project.clone();
            let pct = ((row.total_tokens as f64 / budget.max(1) as f64) * 100.0).round() as u32;
            let has_any_tok = row.total_tokens > 0;
            let breakdown = if row.has_brief || row.auto_l1_count > 0 {
                if row.global_tokens > 0 {
                    t!(
                        "project.l0_row_breakdown",
                        brief = row.brief_tokens,
                        cards = row.auto_l1_count,
                        card_tok = row.auto_l1_tokens,
                        global_tok = row.global_tokens
                    )
                    .into_owned()
                } else {
                    t!(
                        "project.l0_row_breakdown_noglobal",
                        brief = row.brief_tokens,
                        cards = row.auto_l1_count,
                        card_tok = row.auto_l1_tokens
                    )
                    .into_owned()
                }
            } else {
                t!(
                    "project.l0_row_unbuilt_meta",
                    l1 = row.l1_total_count,
                    sessions = row.session_count
                )
                .into_owned()
            };

            let b_ratio = (row.brief_tokens as f32 / budget as f32).clamp(0.0, 1.0);
            let c_ratio = (row.auto_l1_tokens as f32 / budget as f32).clamp(0.0, 1.0 - b_ratio);
            let g_ratio =
                (row.global_tokens as f32 / budget as f32).clamp(0.0, 1.0 - b_ratio - c_ratio);

            let status_badge = if row.has_brief {
                let (short, _, tone) = l0_budget_health(row.total_tokens, budget);
                pill(format!("{short} {pct}%"), tone)
            } else if row.auto_l1_count > 0 {
                pill(
                    t!("project.l0_row_no_brief_cards", pct = pct).into_owned(),
                    PillTone::Teal,
                )
            } else {
                pill(t!("project.deck_proj_unbuilt").into_owned(), PillTone::Neutral)
            };

            let mut meter_bar = h_flex()
                .w(px(if compact { 112. } else { 148. }))
                .h(px(7.))
                .rounded_full()
                .bg(meter_track_col)
                .overflow_hidden();
            if has_any_tok {
                if b_ratio > 0.0 {
                    meter_bar = meter_bar.child(div().h_full().w(relative(b_ratio)).bg(rgb(pal().indigo)));
                }
                if c_ratio > 0.0 {
                    meter_bar = meter_bar.child(div().h_full().w(relative(c_ratio)).bg(rgb(pal().teal)));
                }
                if g_ratio > 0.0 {
                    meter_bar = meter_bar.child(div().h_full().w(relative(g_ratio)).bg(rgb(ochre_vis)));
                }
            }

            rows_col = rows_col.child(
                div()
                    .id(SharedString::from(format!("l0-roster-row-{idx}")))
                    .w_full()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(8.))
                    .bg(rgb(pal().bg_soft))
                    .border_1()
                    .border_color(rgb(pal().border_soft))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_3))
                    .flex_wrap()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_project_at_tier(pid_row.clone(), CacheDrillLevel::L0, cx);
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(180.))
                            .gap(px(SPACE_1))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(SPACE_2))
                                    .flex_wrap()
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_UI_SM))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal().ink_focal))
                                            .truncate()
                                            .child(row.project.clone()),
                                    )
                                    .when_some(
                                        display_memory_source_agent(row.brief_source_agent.as_deref()),
                                        |el, ag| el.child(agent_chip(ag)),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(pal().ink_muted))
                                    .truncate()
                                    .child(breakdown),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(SPACE_3))
                            .flex_wrap()
                            .child(
                                v_flex()
                                    .items_end()
                                    .gap(px(SPACE_1))
                                    .child(meter_bar)
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_MONO_META))
                                            .text_color(rgb(pal().ink_muted))
                                            .child(format!(
                                                "~{} / {} tok ({pct}%)",
                                                format_commas(row.total_tokens as i64),
                                                format_commas(budget as i64)
                                            )),
                                    ),
                            )
                            .child(status_badge)
                            .child(action_btn(
                                SharedString::from(format!("l0-roster-btn-{idx}")),
                                if row.has_brief {
                                    t!("project.l0_row_edit").into_owned()
                                } else {
                                    t!("project.l0_row_build").into_owned()
                                },
                                if row.has_brief {
                                    BtnKind::Secondary
                                } else {
                                    BtnKind::Ghost
                                },
                                None,
                                true,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_project_at_tier(
                                        pid_btn.clone(),
                                        CacheDrillLevel::L0,
                                        cx,
                                    );
                                }),
                            )),
                    ),
            );
        }
    }

    let roster_card = card_surface()
        .gap(px(SPACE_WELL))
        .child(
            v_flex()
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
                                .flex_wrap()
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal().ink_focal))
                                        .child(t!("project.l0_roster_title").into_owned()),
                                )
                                .child(mono_pill(
                                    t!(
                                        "project.l0_cap_badge",
                                        budget = format_commas(budget as i64)
                                    )
                                    .into_owned(),
                                )),
                        )
                        .child(filter_pills),
                )
                .child(legend_row),
        )
        .child(rows_col)
        .when(filtered.len() > 80, |el| {
            el.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(
                        t!(
                            "project.l0_roster_truncated",
                            shown = 80,
                            total = filtered.len()
                        )
                        .into_owned(),
                    ),
            )
        });

    v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(breadcrumb)
        .child(render_globals_card(app, false, cx))
        .child(roster_card)
}

fn render_l0_single_project_view(
    app: &MemoryRecallApp,
    _compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let budget = app.snapshot.config.ui.context_token_budget.max(400);
    let brief_record = app
        .snapshot
        .active_memories
        .iter()
        .find(|m| m.status == "active" && m.tier == "l0");
    let brief_body = brief_record
        .map(|m| m.body.trim())
        .filter(|s| !s.is_empty());
    let (brief_tok, loaded_cards_cnt, card_tok, global_tok) = compute_single_project_l0_tokens(
        &app.snapshot.active_memories,
        &app.snapshot.global_prefs,
        app.receive_shared_prefs,
    );
    let total_tok = brief_tok + card_tok + global_tok;
    let meter_fill_ratio = if total_tok == 0 {
        0.0
    } else {
        (total_tok as f32 / budget as f32).clamp(0.04, 1.0)
    };
    let (l0_short_health, _, health_tone) = l0_budget_health(total_tok, budget);
    let (quota_bar_color, quota_text_color) = match health_tone {
        PillTone::Rose => (pal().rose, pal().rose),
        PillTone::Ochre => (pal().ochre, pal().ochre),
        _ => (pal().indigo, pal().ink_2),
    };
    let meter_track_col = Hsla {
        a: if is_dark_mode() { 0.11 } else { 0.08 },
        ..Hsla::from(rgb(pal().ink_focal))
    };
    let meter_border_col = Hsla {
        a: if is_dark_mode() { 0.15 } else { 0.12 },
        ..Hsla::from(rgb(pal().ink_focal))
    };

    let breadcrumb = render_drill_breadcrumb(
        app,
        t!(
            "project.l0_summary",
            project = if app.active_project.is_empty() {
                t!("project.unselected").into_owned()
            } else {
                app.active_project.clone()
            },
            used = total_tok,
            budget = budget,
            health = l0_short_health.as_str()
        )
        .into_owned(),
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
                                .child(t!("project.l0_footprint_title").into_owned()),
                        )
                        .child(mono_pill(format!("~{total_tok} / {budget} tok · {l0_short_health}"))),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(action_btn(
                            "l0-preview-ctx",
                            t!("project.l0_preview_ctx").into_owned(),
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
                            t!("project.l0_sync_md").into_owned(),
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
                .child(
                    t!(
                        "project.l0_meter_hint",
                        budget = budget,
                        brief = brief_tok,
                        cards = loaded_cards_cnt,
                        card_tok = card_tok,
                        global_tok = global_tok
                    )
                    .into_owned(),
                ),
        );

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
                            .child(t!("project.l0_edit_title").into_owned()),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(action_btn(
                                "pj-cancel-brief",
                                t!("common.cancel").into_owned(),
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
                                t!("common.save").into_owned(),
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
                    .child(t!("project.l0_edit_hint").into_owned()),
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
        let brief_meta = if let Some(src) =
            display_memory_source_agent(brief_record.and_then(|m| m.source_agent.as_deref()))
        {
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
                                    .child(t!("project.l0_brief_title").into_owned()),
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
                                    t!("project.l0_generating").into_owned()
                                } else {
                                    t!("project.l0_copy_prompt").into_owned()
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
                                t!("project.l0_clear").into_owned(),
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
                                t!("project.l0_edit").into_owned(),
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
                                t!("project.l0_ai_refresh").into_owned(),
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
                                    .child(t!("project.l0_brief_title").into_owned()),
                            )
                            .child(
                                div()
                                    .text_size(px(FONT_UI_SM))
                                    .text_color(rgb(pal().ink_muted))
                                    .child(t!("project.l0_brief_empty_hint").into_owned()),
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
                                    t!("project.l0_generating").into_owned()
                                } else {
                                    t!("project.l0_copy_prompt").into_owned()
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
                                t!("project.l0_write_manual").into_owned(),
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
                                t!("project.l0_ai_gen").into_owned(),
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

    v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(breadcrumb)
        .child(meter_card)
        .child(brief_card)
        .child(render_globals_card(app, true, cx))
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

    let native_cnt = match app.cache_scope {
        CacheScope::AllProjects => app.snapshot.all_native_memories.len(),
        CacheScope::SingleProject => app.snapshot.project_native_memories.len(),
    };
    let breadcrumb = render_drill_breadcrumb(
        app,
        t!(
            "project.l1_summary",
            total = all_l1.len(),
            shown = filtered.len(),
            native = native_cnt
        )
        .into_owned(),
        cx,
    );

    let cats: [(&str, String); 6] = [
        ("all", t!("common.all").into_owned()),
        ("decision", t!("memory_kind.decision").into_owned()),
        ("pitfall", t!("memory_kind.pitfall").into_owned()),
        ("rule", t!("memory_kind.rule").into_owned()),
        ("native", t!("project.l1_cat_native").into_owned()),
        ("handoff", t!("project.handoff_records").into_owned()),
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
                    .aria_label(t!("project.l1_search_aria").into_owned())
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
                t!("project.l1_empty_title").into_owned(),
                t!("project.l1_empty_desc").into_owned(),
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
                if let Some(ag) = display_memory_source_agent(rec.source_agent.as_deref()) {
                    meta_row = meta_row.child(agent_chip(ag));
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
                            .label(t!("project.l1_autoload").into_owned())
                            .on_click(cx.listener(move |this, val: &bool, _, cx| {
                                this.toggle_memory_autoload(rec_for_toggle.clone(), *val, cx);
                            })),
                    )
                    .child(action_btn(
                        SharedString::from(format!("l1-trace-{mid}")),
                        t!("project.l1_trace_l2").into_owned(),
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
                        t!("project.l1_archive").into_owned(),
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
                            .child(t!("project.l1_expand").into_owned()),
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

    let total_sessions_all = app.snapshot.overview.total_sessions.max(0) as usize;
    let shown_sessions = sessions.len().min(60);
    let summary_text = if app.cache_scope == CacheScope::AllProjects
        && q.is_empty()
        && ag_filter == "all"
        && total_sessions_all > sessions.len()
    {
        t!(
            "project.l2_summary_all_capped",
            total = format_commas(total_sessions_all as i64),
            shown = shown_sessions,
            loaded = sessions.len()
        )
        .into_owned()
    } else if sessions.len() > 60 {
        t!(
            "project.l2_summary_shown_cap",
            count = sessions.len(),
            shown = 60
        )
        .into_owned()
    } else {
        t!("project.l2_summary", count = sessions.len()).into_owned()
    };
    let breadcrumb = render_drill_breadcrumb(app, summary_text, cx);

    let agents: [(&str, String); 7] = [
        ("all", t!("common.all").into_owned()),
        ("claude", "Claude".to_string()),
        ("codex", "Codex".to_string()),
        ("dsh", "DSH".to_string()),
        ("antigravity", "Antigravity".to_string()),
        ("opencode", "OpenCode".to_string()),
        ("zcode", "ZCode".to_string()),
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
                    .aria_label(t!("project.l2_search_aria").into_owned())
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
            .cache_trace_result
            .as_ref()
            .filter(|(_, ev)| ev.id == ev_id)
            .or_else(|| {
                app.snapshot
                    .project_events
                    .iter()
                    .find(|(_, ev)| ev.id == ev_id)
            });
        let (desc, jump_sid) = if let Some((sess, ev)) = matched {
            (
                t!(
                    "project.l2_trace_hit",
                    id = ev_id,
                    title = sess.title.as_str(),
                    snippet = truncate_chars(&ev.content, 110)
                )
                .into_owned(),
                Some(sess.session_id.clone()),
            )
        } else {
            (
                t!("project.l2_trace_loading", id = ev_id).into_owned(),
                None,
            )
        };
        let mut trace_actions = h_flex().items_center().gap(px(SPACE_GROUP)).flex_shrink_0();
        if let Some(sid) = jump_sid {
            trace_actions = trace_actions.child(action_btn(
                "l2-trace-jump",
                t!("project.l2_trace_jump").into_owned(),
                BtnKind::Secondary,
                Some(IconName::ArrowUpRight),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.jump_to_session_event(sid.clone(), Some(ev_id), cx);
                }),
            ));
        }
        trace_actions = trace_actions.child(action_btn(
            "l2-clear-trace",
            t!("project.l2_clear_trace").into_owned(),
            BtnKind::Ghost,
            None,
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.cache_trace_event_id = None;
                this.cache_trace_result = None;
                cx.notify();
            }),
        ));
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
            .flex_wrap()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ochre_meta))
                    .child(desc),
            )
            .child(trace_actions)
            .into_any_element()
    });

    let mut list = v_flex().w_full().gap(px(SPACE_SECTION));
    if sessions.is_empty() {
        list = list.child(empty_state_card(
            IconName::Database,
            t!("project.l2_empty_title").into_owned(),
            t!("project.l2_empty_desc").into_owned(),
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
                                            .child(
                                                t!(
                                                    "project.l2_sess_meta",
                                                    turns = s.turn_count,
                                                    events = s.event_count
                                                )
                                                .into_owned(),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(SPACE_2))
                                    .flex_shrink_0()
                                    .child(action_btn(
                                        SharedString::from(format!("l2-open-{idx}")),
                                        t!("project.l2_view_raw").into_owned(),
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
                                        t!("project.l2_promote").into_owned(),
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
                                        t!("project.l2_handoff").into_owned(),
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
                                t!("project.l2_untitled").into_owned()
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

    let show_more_strip = sessions.len() > 60
        || (app.cache_scope == CacheScope::AllProjects && total_sessions_all > shown_sessions);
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
    root = root.child(list);
    if show_more_strip {
        let total_display = if app.cache_scope == CacheScope::AllProjects {
            total_sessions_all.max(sessions.len())
        } else {
            sessions.len()
        };
        root = root.child(
            h_flex()
                .w_full()
                .px(px(SPACE_CARD))
                .py(px(SPACE_WELL))
                .rounded(px(12.))
                .bg(rgb(pal().bg_soft))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink_2))
                        .child(
                            t!(
                                "project.l2_more_in_conv",
                                shown = shown_sessions,
                                total = format_commas(total_display as i64)
                            )
                            .into_owned(),
                        ),
                )
                .child(action_btn(
                    "l2-open-conversations",
                    t!("project.l2_more_in_conv_btn").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::ArrowUpRight),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Conversations);
                        cx.notify();
                    }),
                )),
        );
    }
    root
}

fn render_native_memories_section(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let is_all = app.cache_scope == CacheScope::AllProjects;
    let all_native = if is_all {
        &app.snapshot.all_native_memories
    } else {
        &app.snapshot.project_native_memories
    };
    let total_cnt = all_native.len();

    let mut agents_present: Vec<String> = all_native
        .iter()
        .map(|n| n.source_agent.clone())
        .collect();
    agents_present.sort();
    agents_present.dedup();

    let q = app.cache_search_query.trim().to_ascii_lowercase();
    let filtered: Vec<_> = all_native
        .iter()
        .filter(|n| {
            let ag_ok = match app.native_agent_filter.as_deref() {
                Some(f) => n.source_agent == f,
                None => true,
            };
            if !ag_ok {
                return false;
            }
            if q.is_empty() {
                true
            } else {
                n.title.to_ascii_lowercase().contains(&q)
                    || n.summary.to_ascii_lowercase().contains(&q)
                    || n.body.to_ascii_lowercase().contains(&q)
                    || n.project.to_ascii_lowercase().contains(&q)
                    || n.source_agent.to_ascii_lowercase().contains(&q)
            }
        })
        .collect();

    let header_title = if is_all {
        t!("project.native_title_all", count = total_cnt).into_owned()
    } else {
        t!("project.native_title", count = total_cnt).into_owned()
    };
    let header_cta = if is_all {
        action_btn(
            "pj-native-fuse-pick",
            t!("project.native_pick_project_fuse").into_owned(),
            BtnKind::Secondary,
            Some(IconName::FolderOpen),
            true,
            false,
            cx.listener(|this, _, window, cx| {
                this.open_project_picker(window, cx);
            }),
        )
    } else {
        action_btn(
            "pj-native-fuse",
            t!("project.native_fuse").into_owned(),
            BtnKind::Secondary,
            Some(IconName::Sparkles),
            true,
            app.active_project.is_empty(),
            cx.listener(|this, _, window, cx| {
                this.open_organize_modal(true, window, cx);
            }),
        )
    };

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
                        .child(header_title),
                ),
        )
        .child(h_flex().items_center().gap(px(SPACE_2)).child(header_cta));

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
                        .child(
                            t!(
                                "project.native_empty_elsewhere",
                                total = all_total,
                                breakdown = breakdown.as_str()
                            )
                            .into_owned(),
                        ),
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
                        t!("project.native_view_global", count = global_cnt).into_owned(),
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
                        .child(t!("project.native_empty_none").into_owned()),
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
            t!("common.all").into_owned(),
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

        let is_global_native = nm.scope == "global";
        let scope_chip: Option<AnyElement> = if is_all {
            if is_global_native {
                Some(
                    pill(
                        t!("project.native_scope_global").into_owned(),
                        PillTone::Teal,
                    )
                    .into_any_element(),
                )
            } else if !nm.project.is_empty() {
                let proj_id = nm.project.clone();
                let proj_label = nm.project.clone();
                Some(
                    div()
                        .id(SharedString::from(format!("nm-proj-{nid}")))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_project_at_tier(proj_id.clone(), CacheDrillLevel::L1, cx);
                        }))
                        .child(mono_pill(proj_label))
                        .into_any_element(),
                )
            } else {
                None
            }
        } else {
            None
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
                    .when_some(scope_chip, |el, ch| el.child(ch))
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
            pill_with_icon(
                IconName::Check,
                t!("project.native_adopted").into_owned(),
                PillTone::Ok,
            )
            .into_any_element()
        } else {
            let adopt_label = if is_global_native {
                t!("project.native_adopt_global").into_owned()
            } else {
                t!("project.native_adopt_shared").into_owned()
            };
            action_btn(
                SharedString::from(format!("nm-adopt-{nid_adopt}")),
                adopt_label,
                BtnKind::Secondary,
                Some(IconName::Plus),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.adopt_native_memory_action(nid_adopt.clone(), true, is_global_native, cx);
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
                        t!("project.native_dismiss").into_owned(),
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
    show_receive_toggle: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let pref_tok: usize = app
        .snapshot
        .global_prefs
        .iter()
        .filter(|m| m.status == "active" && m.auto_load)
        .map(|m| m.token_estimate.max(0) as usize)
        .sum();
    let mut pref_pills = h_flex().gap(px(SPACE_2)).flex_wrap();
    if app.snapshot.global_prefs.is_empty() {
        pref_pills = pref_pills.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(t!("project.global_prefs_empty").into_owned()),
        );
    } else {
        let active_tone = !show_receive_toggle || app.receive_shared_prefs;
        for g in &app.snapshot.global_prefs {
            pref_pills = pref_pills.child(pill(
                g.title.clone(),
                if active_tone {
                    PillTone::Teal
                } else {
                    PillTone::Neutral
                },
            ));
        }
    }

    let global_native = &app.snapshot.global_native_memories;
    let gn_cnt = global_native.len();

    let header_right: AnyElement = if show_receive_toggle {
        Checkbox::new("pj-recv-prefs")
            .checked(app.receive_shared_prefs)
            .label(t!("project.global_prefs_receive").into_owned())
            .on_change(cx.listener(|this, val: &bool, _, cx| {
                this.receive_shared_prefs = *val;
                cx.notify();
            }))
            .into_any_element()
    } else {
        mono_pill(
            t!(
                "project.global_prefs_meta",
                count = app.snapshot.global_prefs.len(),
                tok = pref_tok
            )
            .into_owned(),
        )
        .into_any_element()
    };

    let mut card = card_surface()
        .gap(px(SPACE_WELL))
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_GROUP))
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
                                .child(t!("project.global_prefs_title").into_owned()),
                        )
                        .child(header_right),
                )
                .when(!show_receive_toggle, |el| {
                    el.child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(t!("project.global_prefs_all_hint").into_owned()),
                    )
                }),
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
                            .child(t!("project.global_native_title", count = gn_cnt).into_owned()),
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
                    pill_with_icon(
                        IconName::Check,
                        t!("project.native_adopted").into_owned(),
                        PillTone::Ok,
                    )
                    .into_any_element()
                } else {
                    action_btn(
                        SharedString::from(format!("gn-adopt-{gid_adopt}")),
                        t!("project.native_adopt_global").into_owned(),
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
                                    t!("project.native_dismiss").into_owned(),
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
                            t!("project.back_overview").into_owned(),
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
                                .child(t!("project.handoff_records").into_owned()),
                        )
                        .child(mono_pill(
                            t!("project.handoff_count", count = scoped_handoffs.len()).into_owned(),
                        )),
                )
                .child(action_btn(
                    "handoff-new-from-conv",
                    t!("project.handoff_start_new").into_owned(),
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
                .child(t!("project.handoff_subtitle").into_owned()),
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
            t!("project.handoff_empty_title").into_owned(),
            t!("project.handoff_empty_desc").into_owned(),
            Some(
                action_btn(
                    "handoff-empty-go",
                    t!("project.handoff_empty_go").into_owned(),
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
            pill(t!("project.handoff_mode_native").into_owned(), PillTone::Ok)
        } else {
            pill(t!("project.handoff_mode_draft").into_owned(), PillTone::Accent)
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
                t!("project.handoff_auto_next").into_owned(),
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
                        .child(t!("project.handoff_backup_path", path = bak).into_owned()),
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
                    t!("project.handoff_open_terminal").into_owned(),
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
                    t!("project.handoff_copy_cmd").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::Copy),
                    true,
                    !has_cmd,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                        this.show_toast(t!("project.handoff_copied_cmd").into_owned(), cx);
                    }),
                ));
            if let Some(src_sid) = h.source_session_ids.first().cloned() {
                footer_left = footer_left.child(action_btn(
                    SharedString::from(format!("hf-src-{idx}")),
                    t!("project.handoff_view_source").into_owned(),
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
                    t!("project.handoff_copy_draft").into_owned(),
                    BtnKind::Primary,
                    Some(IconName::Copy),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(md_copy.clone()));
                        this.show_toast(t!("project.handoff_copied_draft").into_owned(), cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("hf-auto-{idx}")),
                    if h.is_active_next {
                        t!("project.handoff_unset_auto").into_owned()
                    } else {
                        t!("project.handoff_set_auto").into_owned()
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
                        t!("common.delete").into_owned(),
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
            .child(t!("project.review_cur_proj", count = cur_proj_cnt).into_owned()),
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
            .child(t!("project.review_all_proj", count = all_items.len()).into_owned()),
    );

    let mut wrap = v_flex()
        .w_full()
        .max_w(px(1180.))
        .mx_auto()
        .gap(px(SPACE_SECTION))
        .child(
            v_flex()
                .gap(px(SPACE_GROUP))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_GROUP))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_2))
                                .child(t!("project.review_title")),
                        )
                        .child(action_btn(
                            "rv-back-cache",
                            t!("project.review_back"),
                            BtnKind::Ghost,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.project_tab = ProjectTab::Context;
                                cx.notify();
                            }),
                        )),
                )
                .child(scope_bar),
        );

    if filtered.is_empty() {
        wrap = wrap.child(empty_state_card(
            IconName::CircleCheck,
            t!("project.review_empty_title").into_owned(),
            if app.review_scope == ReviewScope::CurrentProject && all_items.len() > cur_proj_cnt {
                t!("project.review_empty_cur").into_owned()
            } else {
                t!("project.review_empty_all").into_owned()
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
            pill_with_icon(
                IconName::TriangleAlert,
                t!("project.review_badge_conflict").into_owned(),
                PillTone::Rose,
            )
        } else if is_stale {
            pill_with_icon(
                IconName::Clock,
                t!("project.review_badge_stale").into_owned(),
                PillTone::Ochre,
            )
        } else {
            pill_with_icon(
                IconName::Inbox,
                t!("project.review_badge_pending").into_owned(),
                PillTone::Ochre,
            )
        };

        let review_source_chip = match item.source_agent.as_deref() {
            None => Some(agent_chip("manual")),
            Some(raw) => display_memory_source_agent(Some(raw)).map(agent_chip),
        };
        let mut card = card_surface()
            .gap(px(SPACE_WELL))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(badge)
                    .when_some(review_source_chip, |el, chip| el.child(chip))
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
                        .child(t!("project.review_old_mem", title = old.title.as_str()).into_owned()),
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
                        .child(t!("project.review_new_mem", title = item.title.as_str()).into_owned()),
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
                    t!("project.review_replace").into_owned(),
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
                    t!("project.review_merge").into_owned(),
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
                    t!("project.review_keep_old").into_owned(),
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
                        t!("project.review_renew").into_owned()
                    } else {
                        t!("project.review_approve").into_owned()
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
                    t!("project.native_dismiss").into_owned(),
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
                t!("project.review_check_source").into_owned(),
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
