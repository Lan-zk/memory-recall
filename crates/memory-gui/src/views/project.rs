//! View 3: Project Context, Dual-Pane Relay Workbench, and Review/Conflict Queue.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use memory_core::ConflictResolution;

use crate::app::MemoryRecallApp;
use crate::state::{
    auto_run_strip_text, compose_relay_draft, format_native_agent_breakdown,
    merge_projects_with_custom, native_kind_label, native_kind_tone, next_relay_kind,
    organize_run_can_rollback, pick_ambient_auto_run, relay_kind_label, remind_pending_for,
    short_origin_path, ProjectTab, ReviewScope,
};
use crate::theme::{
    action_btn, agent_chip, agent_short_name, card_surface, code_well, empty_state_card,
    is_dark_mode, memory_kind_label, memory_kind_tone, mono_pill, pal, pill, pill_with_icon,
    spinner_action_btn, status_dot, tonal_well, BtnKind, PillTone, FONT_BODY, FONT_CAPTION,
    FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT,
};

pub fn render_project_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let all_merged = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let active_proj = all_merged.iter().find(|p| p.project == app.active_project);
    let proj_path = active_proj
        .map(|p| p.project_path.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let agents_line = if let Some(p) = active_proj {
        let mut names: Vec<&'static str> = p.sources.iter().map(|s| agent_short_name(s)).collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            format!("{} 会话", p.session_count)
        } else {
            format!("{} · {} 会话", names.join(" · "), p.session_count)
        }
    } else {
        String::new()
    };

    let review_all_cnt = app.snapshot.review_memories.len();
    let total_projects = all_merged.len();
    let tab_idx = match app.project_tab {
        ProjectTab::Context | ProjectTab::Review => 0,
        ProjectTab::Handoff => 1,
    };

    let trigger = div()
        .id("btn-project-picker")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(7.))
        .h(px(32.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(rgb(pal().bg_card))
        .border_1()
        .border_color(rgb(pal().border))
        .cursor_pointer()
        .flex_shrink_0()
        .hover(|s| s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().border_strong)))
        .on_click(cx.listener(|this, _, window, cx| {
            this.open_project_picker(window, cx);
        }))
        .child(
            Icon::new(IconName::BookOpen)
                .small()
                .text_color(rgb(pal().indigo_active))
                .flex_shrink_0(),
        )
        .child(
            div()
                .max_w(px(if compact { 150. } else { 220. }))
                .truncate()
                .font_family(MONO_FONT)
                .text_size(px(FONT_UI_SM))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal().ink_focal))
                .child(if app.active_project.is_empty() {
                    "选择项目".to_string()
                } else {
                    app.active_project.clone()
                }),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child(format!("{total_projects}")),
        )
        .child(
            Icon::new(IconName::ChevronDown)
                .xsmall()
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0(),
        );

    let mut left_group = h_flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        .child(trigger);

    if !proj_path.is_empty() && !compact {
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

    let _ = review_all_cnt;
    let header = h_flex()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px(px(18.))
        .bg(rgb(pal().bg_soft))
        .border_b_1()
        .border_color(rgb(pal().border))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(left_group)
        .child(
            TabBar::new("project-sub-tabs")
                .segmented()
                .selected_index(tab_idx)
                .flex_shrink_0()
                .child(Tab::new().label("热缓存与记忆"))
                .child(Tab::new().label("交接记录"))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.project_tab = if *idx == 1 {
                        ProjectTab::Handoff
                    } else {
                        ProjectTab::Context
                    };
                    cx.notify();
                })),
        );

    let _ = &agents_line;
    let body = match app.project_tab {
        ProjectTab::Context | ProjectTab::Review => {
            render_context_tab(app, compact, &agents_line, cx).into_any_element()
        }
        ProjectTab::Handoff => render_handoff_tab(app, compact, cx).into_any_element(),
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
                .px(px(18.))
                .py(px(14.))
                .pb(px(24.))
                .gap(px(12.))
                .overflow_y_scrollbar()
                .child(body),
        )
}

fn render_context_tab(
    app: &MemoryRecallApp,
    compact: bool,
    agents_line: &str,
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
    let loaded_cnt = loaded_cards.len()
        + if app.receive_shared_prefs {
            app.snapshot
                .global_prefs
                .iter()
                .filter(|m| m.auto_load)
                .count()
        } else {
            0
        };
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
        (pal().ok_dot, pal().ink_2)
    };
    let (meter_track_rgba, meter_border_rgba) = if is_dark_mode() {
        (0xffffff1a, 0xffffff24)
    } else {
        (0x0f172a14, 0x0f172a1f)
    };

    // Compact 1-line auto-load status strip (ONE primary CTA: `+ 记一条` when cards exist,
    // or `自动提炼记忆` inside the empty state when none exist).
    let has_cards = !own_cards.is_empty();

    // Calm ambient indicators for the embedded background organizer.
    let remind_pill: Option<AnyElement> = remind_pending_for(
        &app.snapshot.auto_organize_candidates,
        &app.snapshot.config,
        &app.active_project,
    )
    .map(|c| {
        pill(format!("有 {} 条新对话待整理", c.new_events), PillTone::Accent).into_any_element()
    });

    let now_epoch = memory_core::now_iso_and_epoch().1;
    let ambient_run = pick_ambient_auto_run(
        &app.snapshot.recent_organize_runs,
        &app.active_project,
        &app.dismissed_auto_runs,
        now_epoch,
    )
    .filter(|r| !app.rolled_back_runs.contains(&r.id))
    .cloned();
    let ambient_strip: Option<AnyElement> = ambient_run.map(|run| {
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
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(12.))
            .py(px(5.))
            .rounded(px(10.))
            .bg(rgb(pal().bg_soft))
            .border_1()
            .border_color(rgb(pal().border_soft))
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        Icon::new(IconName::Sparkles)
                            .xsmall()
                            .text_color(rgb(pal().indigo_active))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_UI_SM))
                            .text_color(rgb(pal().ink_2))
                            .child(text),
                    ),
            )
            .child(actions)
            .into_any_element()
    });
    let mut summary_left = h_flex()
        .items_center()
        .gap(px(8.))
        .child(
            Icon::new(IconName::BookOpen)
                .small()
                .text_color(rgb(pal().indigo_active)),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().indigo_active))
                .child(format!("自动装载 {loaded_cnt} 条记忆")),
        );
    if !agents_line.is_empty() {
        summary_left = summary_left
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().indigo_meta))
                    .child("·"),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().indigo_meta))
                    .child(agents_line.to_string()),
            );
    }

    let quota_row = h_flex()
        .w_full()
        .pt(px(7.))
        .border_t_1()
        .border_color(rgb(pal().indigo_border))
        .items_center()
        .justify_between()
        .gap(px(10.))
        .flex_wrap()
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().indigo_meta))
                .child("新会话开场自动注入的上下文配额"),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_shrink_0()
                .child(status_dot(quota_bar_color))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(quota_text_color))
                        .whitespace_nowrap()
                        .child(format!("开场注入预算 {total_tok} / {budget} tok ({usage_pct}%)")),
                )
                .child(
                    div()
                        .w(px(110.))
                        .h(px(6.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgba(meter_track_rgba))
                        .border_1()
                        .border_color(rgba(meter_border_rgba))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(meter_fill_ratio))
                                .rounded_full()
                                .bg(rgb(quota_bar_color)),
                        ),
                ),
        );

    let summary_bar = v_flex()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(rgb(pal().indigo_wash))
        .border_1()
        .border_color(rgb(pal().indigo_border))
        .gap(px(8.))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .child(summary_left)
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_wrap()
                        .child(action_btn(
                            "pj-preview-open",
                            "预览",
                            BtnKind::Ghost,
                            Some(IconName::FileText),
                            true,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.open_context_preview_dialog(window, cx);
                            }),
                        ))
                        .child(action_btn(
                            "pj-sync-md",
                            "导出",
                            BtnKind::Ghost,
                            Some(IconName::Download),
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.sync_project_markdown_action(cx);
                            }),
                        ))
                        .child(action_btn(
                            "pj-add-mem",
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
                        .children(remind_pill)
                        .child(action_btn(
                            "pj-ai-organize",
                            "AI 整理记忆",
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
        .child(quota_row);

    // Project Brief: Read mode by default (zero clipping!), generous 180px edit mode on demand.
    let brief_card = if app.brief_editing {
        card_surface()
            .p(px(14.))
            .gap(px(10.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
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
                            .gap(px(6.))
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
        let mut lines_col = v_flex().w_full().gap(px(5.));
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
            .p(px(14.))
            .gap(px(10.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(FONT_CARD_TITLE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ink_focal))
                                    .child("项目简报"),
                            )
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .text_color(rgb(pal().ink_muted))
                                    .child("高频硬事实 · 开场直载"),
                            )
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .text_color(rgb(pal().ink_muted))
                                    .child("·"),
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
                            .gap(px(4.))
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
                                "AI 更新",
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
                    .max_h(px(280.))
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(pal().bg_soft))
                    .overflow_y_scrollbar()
                    .child(lines_col),
            )
    } else {
        card_surface()
            .p(px(14.))
            .gap(px(10.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .flex_wrap()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(220.))
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(FONT_CARD_TITLE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ink_focal))
                                    .child("项目简报"),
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
                            .gap(px(6.))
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
    };

    // Zero-approval scannable memory list: single-line summary rows, expand full text on click.
    let legacy_pending_cnt = app
        .snapshot
        .review_memories
        .iter()
        .filter(|m| {
            (app.active_project.is_empty() || m.project == app.active_project)
                && matches!(m.status.as_str(), "pending" | "conflict")
        })
        .count();
    let legacy_strip: Option<AnyElement> = (legacy_pending_cnt > 0).then(|| {
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(10.))
            .bg(rgb(pal().bg_soft))
            .border_1()
            .border_color(rgb(pal().border_soft))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .text_color(rgb(pal().ink_2))
                    .child(format!("发现 {legacy_pending_cnt} 条旧版待确认记忆（新版已默认全自动生效）")),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(action_btn(
                        "pj-legacy-dismiss",
                        "全部忽略",
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.bulk_resolve_legacy_pending_action(false, cx);
                        }),
                    ))
                    .child(action_btn(
                        "pj-legacy-apply",
                        "一键全部生效",
                        BtnKind::Secondary,
                        Some(IconName::Check),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.bulk_resolve_legacy_pending_action(true, cx);
                        }),
                    )),
            )
            .into_any_element()
    });

    let mut mem_section = v_flex().gap(px(8.)).child(
        h_flex()
            .mt(px(2.))
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                h_flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(pal().ink_focal))
                            .child("已生效记忆"),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(format!("{} 条 · 点击展开详情", own_cards.len())),
                    ),
            ),
    );

    if own_cards.is_empty() {
        mem_section = mem_section.child(empty_state_card(
            IconName::BookmarkCheck,
            "暂无已生效记忆",
            "后台会自动从新对话提炼硬事实；也可点击上方「AI 整理记忆」立即跑一次。",
            Some(
                action_btn(
                    "pj-empty-ai-org",
                    "AI 整理记忆",
                    BtnKind::Primary,
                    Some(IconName::Sparkles),
                    false,
                    app.active_project.is_empty(),
                    cx.listener(|this, _, window, cx| {
                        this.open_organize_modal(false, window, cx);
                    }),
                )
                .into_any_element(),
            ),
        ));
    } else {
        let mut rows_col = v_flex().w_full();
        for (idx, mem) in own_cards.iter().enumerate() {
            let mid = mem.id.clone();
            let mid_toggle = mid.clone();
            let mid_remove = mid.clone();
            let auto_load = mem.auto_load;
            let mem_clone = (*mem).clone();
            let src_agent = mem.source_agent.as_deref().unwrap_or("manual");
            let jump_sid = mem.source_session_id.clone();
            let jump_eid = mem.source_event_id;
            let expanded = app.expanded_memory_ids.contains(&mem.id);
            let snippet = memory_core::truncate_chars(&mem.summary, if compact { 32 } else { 58 });

            let mut item = v_flex().w_full();
            if idx > 0 {
                item = item.border_t_1().border_color(rgb(pal().border_soft));
            }
            let summary_row = div()
                .id(SharedString::from(format!("pj-row-{mid}")))
                .w_full()
                .px(px(12.))
                .py(px(9.))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_soft)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_memory_expanded(mid_toggle.clone(), cx);
                }))
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_1()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Icon::new(if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .xsmall()
                            .text_color(rgb(pal().ink_muted))
                            .flex_shrink_0(),
                        )
                        .child(pill(memory_kind_label(&mem.kind), memory_kind_tone(&mem.kind)))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .flex_shrink_0()
                                .max_w(px(if compact { 180. } else { 260. }))
                                .truncate()
                                .child(mem.title.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(snippet),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(format!(
                                    "{} · ~{}",
                                    agent_short_name(src_agent),
                                    mem.token_estimate.max(1)
                                )),
                        )
                        .child(
                            Switch::new(SharedString::from(format!("pj-sw-{mid}")))
                                .checked(auto_load)
                                .color(Hsla::from(rgb(pal().ok_switch)))
                                .accessibility_label("自动装载")
                                .on_change(cx.listener(move |this, val: &bool, _, cx| {
                                    this.toggle_memory_autoload(mem_clone.clone(), *val, cx);
                                })),
                        ),
                );

            item = item.child(summary_row);
            if expanded {
                let jump_btn: AnyElement = if let Some(sid) = jump_sid {
                    let lbl = if let Some(eid) = jump_eid {
                        format!("出处 第 {eid} 条")
                    } else {
                        "查看原话".to_string()
                    };
                    action_btn(
                        SharedString::from(format!("pj-jump-{mid}")),
                        lbl,
                        BtnKind::Ghost,
                        Some(IconName::ArrowUpRight),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.jump_to_session_event(sid.clone(), jump_eid, cx);
                        }),
                    )
                    .into_any_element()
                } else {
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("手动添加")
                        .into_any_element()
                };
                item = item.child(
                    v_flex()
                        .w_full()
                        .bg(rgb(pal().bg_soft))
                        .px(px(34.))
                        .py(px(10.))
                        .gap(px(8.))
                        .border_t_1()
                        .border_color(rgb(pal().border_soft))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .line_height(px(19.))
                                .text_color(rgb(pal().ink_2))
                                .child(mem.body.clone()),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(jump_btn)
                                .child(action_btn(
                                    SharedString::from(format!("pj-remove-{mid_remove}")),
                                    "移出",
                                    BtnKind::Ghost,
                                    Some(IconName::Trash),
                                    true,
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.archive_memory_with_undo(
                                            mid_remove.clone(),
                                            "active".to_string(),
                                            cx,
                                        );
                                    }),
                                )),
                        ),
                );
            }
            rows_col = rows_col.child(item);
        }
        mem_section = mem_section.child(card_surface().p(px(0.)).overflow_hidden().child(rows_col));
    }

    let native_section = render_native_memories_section(app, compact, cx);
    let globals_card = render_globals_card(app, cx);

    let _ = has_cards;
    v_flex()
        .gap(px(12.))
        .children(ambient_strip)
        .children(legacy_strip)
        .child(summary_bar)
        .child(brief_card)
        .child(mem_section)
        .child(native_section)
        .child(globals_card)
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
        .gap(px(10.))
        .flex_wrap()
        .child(
            div()
                .id("pj-native-toggle")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.))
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
                .gap(px(6.))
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

    let mut wrap = v_flex().w_full().gap(px(9.)).child(header);
    if !app.native_section_open {
        return wrap;
    }

    if total_cnt == 0 {
        let all_total = app.snapshot.all_native_total;
        let global_cnt = app.snapshot.global_native_memories.len();
        let body: AnyElement = if all_total > 0 {
            let breakdown = format_native_agent_breakdown(&app.snapshot.all_native_by_agent);
            let mut box_el = tonal_well().bg(rgb(pal().bg_soft)).p(px(14.)).gap(px(9.)).child(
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
                let mut actions_row = h_flex().items_center().gap(px(6.)).flex_wrap();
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
                .p(px(14.))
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
    let mut filter_bar = h_flex().items_center().gap(px(6.)).flex_wrap().child(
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
    let mut grid = v_flex().gap(px(10.));
    let mut row = h_flex().w_full().items_stretch().gap(px(10.));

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
            .gap(px(6.))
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
                    .gap(px(6.))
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
            .p(px(12.))
            .gap(px(8.))
            .child(card_top)
            .child(
                h_flex()
                    .pt(px(8.))
                    .mt(px(2.))
                    .border_t_1()
                    .border_color(rgb(pal().border_soft))
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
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
            row = h_flex().w_full().items_stretch().gap(px(10.));
        }
    }

    wrap.child(grid)
}

fn render_globals_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut pref_pills = h_flex().gap(px(6.)).flex_wrap();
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
        .gap(px(8.))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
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
        let mut chips = h_flex().items_center().gap(px(4.)).flex_wrap();
        for ag in agent_tags {
            chips = chips.child(agent_chip(&ag));
        }

        let strip_header = div()
            .id("pj-global-native-toggle")
            .w_full()
            .pt(px(8.))
            .mt(px(2.))
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .flex_wrap()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.global_native_strip_open = !this.global_native_strip_open;
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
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
            let mut list = v_flex().w_full().gap(px(6.)).pt(px(4.));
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
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(pal().bg_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(px(220.))
                                .items_center()
                                .gap(px(8.))
                                .child(agent_chip(&gn.source_agent))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(1.))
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
        .px(px(10.))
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
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let items = &app.snapshot.project_events;
    let picked_cnt = items
        .iter()
        .filter(|(_, ev)| app.relay_picked_ids.contains(&ev.id))
        .count();

    let draft_text = compose_relay_draft(
        &app.active_project,
        &app.relay_goal,
        items,
        &app.relay_picked_ids,
        &app.relay_kinds,
        app.relay_include_citations,
    );
    let tokens = memory_core::estimate_tokens(&draft_text);

    let mut list = v_flex().gap(px(7.));
    if items.is_empty() {
        list = list.child(empty_state_card(
            IconName::Inbox,
            "当前项目暂无可接力动态",
            "完成至少一次非私密对话后，此处会汇集各 Agent 的最近结论供你挑选。",
            None,
        ));
    } else {
        for (sess, ev) in items.iter().take(24) {
            let ev_id = ev.id;
            let picked = app.relay_picked_ids.contains(&ev_id);
            let kind = app
                .relay_kinds
                .get(&ev_id)
                .map(String::as_str)
                .unwrap_or("decision");
            let next_kind = next_relay_kind(kind);

            list = list.child(
                v_flex()
                    .id(SharedString::from(format!("relay-item-{ev_id}")))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(if picked { pal().indigo_wash } else { pal().bg_soft }))
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.))
                            .flex_wrap()
                            .child(
                                Checkbox::new(SharedString::from(format!("rl-chk-{ev_id}")))
                                    .checked(picked)
                                    .on_change(cx.listener(move |this, val: &bool, _, cx| {
                                        if *val {
                                            this.relay_picked_ids.insert(ev_id);
                                        } else {
                                            this.relay_picked_ids.remove(&ev_id);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(agent_chip(&sess.source))
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(if picked { pal().indigo_meta } else { pal().ink_muted }))
                                    .child(format!(
                                        "{} · 第 {ev_id} 条",
                                        crate::state::short_date(&ev.ts)
                                    )),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("rl-kind-{ev_id}")))
                                    .ml_auto()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(rgb(pal().bg_card))
                                    .border_1()
                                    .border_color(rgb(pal().border))
                                    .text_size(px(FONT_CAPTION))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(pal().ink_2))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.relay_kinds.insert(ev_id, next_kind.to_string());
                                        this.relay_picked_ids.insert(ev_id);
                                        cx.notify();
                                    }))
                                    .child(relay_kind_label(kind)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .line_height(px(18.))
                            .text_color(rgb(if picked { pal().indigo_meta } else { pal().ink_2 }))
                            .child(memory_core::truncate_chars(&ev.content, 200)),
                    ),
            );
        }
    }

    let left = card_surface()
        .flex_1()
        .min_w(px(260.))
        .gap(px(10.))
        .child(
            h_flex()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink))
                                .child("项目跨 Agent 动态"),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child("勾选并点击标签切换分类"),
                        ),
                )
                .child(pill(format!("已选 {picked_cnt}/{}", items.len()), PillTone::Accent)),
        )
        .child(list);

    let draft_copy = draft_text.clone();
    let draft_save = draft_text.clone();
    let right = card_surface()
        .flex_1()
        .min_w(px(280.))
        .gap(px(10.))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child(format!("实时交接稿（{}）", app.active_project)),
                )
                .child(pill_with_icon(
                    IconName::FileText,
                    format!("~{tokens} tokens"),
                    PillTone::Neutral,
                )),
        )
        .child(
            v_flex()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().ink_2))
                        .child("下一步要让新 Agent 完成什么？"),
                )
                .child(
                    Input::new(&app.relay_goal_input)
                        .h(px(32.))
                        .cleanable(true)
                        .aria_label("接力目标"),
                ),
        )
        .child(
            code_well()
                .id("relay-draft-well")
                .min_h(px(240.))
                .max_h(px(420.))
                .overflow_y_scrollbar()
                .child(draft_text),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    Checkbox::new("rl-inc-cite")
                        .checked(app.relay_include_citations)
                        .label("附来源出处")
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.relay_include_citations = *v;
                            cx.notify();
                        })),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(action_btn(
                            "rl-set-active",
                            "设为下次启动自动注入",
                            BtnKind::Ochre,
                            Some(IconName::BookmarkCheck),
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.save_handoff_draft(draft_save.clone(), true, false, cx);
                            }),
                        ))
                        .child(action_btn(
                            "rl-copy",
                            "复制交接稿",
                            BtnKind::Primary,
                            Some(IconName::Copy),
                            false,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(draft_copy.clone()));
                                this.show_toast("已复制项目接力交接稿", cx);
                            }),
                        )),
                ),
        );

    if compact {
        v_flex().w_full().gap(px(14.)).child(left).child(right)
    } else {
        h_flex().w_full().items_start().gap(px(14.)).child(left).child(right)
    }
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

    let scope_bar = h_flex().items_center().gap(px(7.)).flex_wrap().child(
        div()
            .id("rv-scope-cur")
            .px(px(10.))
            .py(px(4.))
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
            .px(px(10.))
            .py(px(4.))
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

    let mut wrap = v_flex().gap(px(10.)).child(scope_bar);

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
            .gap(px(10.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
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
                v_flex().gap(px(8.)).child(old_box).child(new_box)
            } else {
                h_flex().items_stretch().gap(px(10.)).child(old_box).child(new_box)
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

        let mut actions = h_flex().items_center().gap(px(7.)).flex_wrap();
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
