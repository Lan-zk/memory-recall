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
use crate::state::{compose_relay_draft, next_relay_kind, relay_kind_label, ProjectTab, ReviewScope};
use crate::theme::{
    action_btn, agent_chip, card_surface, code_well, empty_state_card, memory_kind_label,
    memory_kind_tone, mono_pill, pill, pill_with_icon, tonal_well, BtnKind, PillTone, BG_CARD,
    BG_HOVER, BG_SOFT, BG_WELL, BORDER, BORDER_SOFT, DIFF_ADD_BG, DIFF_ADD_FG, FONT_BODY,
    FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_PAGE_TITLE, FONT_UI_SM,
    INDIGO, INDIGO_ACTIVE, INDIGO_BORDER, INDIGO_META, INDIGO_WASH, INK, INK_2, INK_MUTED,
    MONO_FONT, OK_BORDER, OK_SWITCH,
};

pub fn render_project_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let active_proj = app
        .snapshot
        .projects
        .iter()
        .find(|p| p.project == app.active_project);
    let proj_path = active_proj
        .map(|p| p.project_path.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("（暂无本地路径）");

    let review_all_cnt = app.snapshot.review_memories.len();
    let tab_idx = match app.project_tab {
        ProjectTab::Context => 0,
        ProjectTab::Handoff => 1,
        ProjectTab::Review => 2,
    };

    let mut proj_switcher = h_flex().items_center().gap(px(5.)).flex_wrap();
    for p in &app.snapshot.projects {
        let pid = p.project.clone();
        let selected = p.project == app.active_project;
        proj_switcher = proj_switcher.child(
            div()
                .id(SharedString::from(format!("proj-chip-{pid}")))
                .px(px(9.))
                .py(px(3.))
                .rounded_full()
                .border_1()
                .border_color(rgb(if selected { INDIGO_BORDER } else { BORDER }))
                .bg(rgb(if selected { INDIGO_WASH } else { BG_CARD }))
                .text_color(rgb(if selected { INDIGO_ACTIVE } else { INK_2 }))
                .font_family(MONO_FONT)
                .text_size(px(FONT_CAPTION))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .cursor_pointer()
                .hover(move |s| {
                    if selected {
                        s
                    } else {
                        s.bg(rgb(BG_HOVER))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_project(pid.clone(), this.project_tab, cx);
                }))
                .child(p.project.clone()),
        );
    }

    let header = h_flex()
        .w_full()
        .px(px(18.))
        .py(px(12.))
        .bg(rgb(BG_SOFT))
        .border_b_1()
        .border_color(rgb(BORDER))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .flex_wrap()
        .child(
            v_flex()
                .flex_1()
                .min_w(px(240.))
                .gap(px(5.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_PAGE_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK))
                                .child("项目记忆与接力"),
                        )
                        .child(proj_switcher),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INK_MUTED))
                        .child(proj_path.to_string()),
                ),
        )
        .child(
            TabBar::new("project-sub-tabs")
                .segmented()
                .selected_index(tab_idx)
                .child(Tab::new().label("项目上下文"))
                .child(Tab::new().label("项目接力台"))
                .child(Tab::new().label(format!("待审提议与冲突 ({review_all_cnt})")))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.project_tab = match *idx {
                        0 => ProjectTab::Context,
                        1 => ProjectTab::Handoff,
                        _ => ProjectTab::Review,
                    };
                    cx.notify();
                })),
        );

    let body = match app.project_tab {
        ProjectTab::Context => render_context_tab(app, compact, cx).into_any_element(),
        ProjectTab::Handoff => render_handoff_tab(app, compact, cx).into_any_element(),
        ProjectTab::Review => render_review_tab(app, compact, cx).into_any_element(),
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
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let budget = app.snapshot.config.ui.context_token_budget.max(400);
    let own_cards: Vec<_> = app
        .snapshot
        .active_memories
        .iter()
        .filter(|m| m.tier == "l1")
        .collect();
    let brief_tok = app
        .snapshot
        .active_memories
        .iter()
        .find(|m| m.tier == "l0")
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
    let pct = ((total_tok as f32 / budget as f32).clamp(0.02, 1.0) * 100.0).round();

    // Auto-load summary strip with token meter
    let summary_bar = v_flex()
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgb(INDIGO_WASH))
        .border_1()
        .border_color(rgb(INDIGO_BORDER))
        .gap(px(8.))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            Icon::new(IconName::BookOpen)
                                .small()
                                .text_color(rgb(INDIGO_ACTIVE)),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(INDIGO_ACTIVE))
                                .child(format!(
                                    "新开已接入的 Coding Agent 会话时，将自动装载 {loaded_cnt} 条记忆（约 {total_tok} / {budget} tokens）。"
                                )),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_wrap()
                        .child(action_btn(
                            "pj-preview-open",
                            "预览开场文本",
                            BtnKind::Secondary,
                            Some(IconName::FileText),
                            true,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.open_context_preview_dialog(window, cx);
                            }),
                        ))
                        .child(action_btn(
                            "pj-sync-md",
                            "同步 .ai-memory/",
                            BtnKind::Secondary,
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
                        )),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .h(px(6.))
                        .rounded_full()
                        .bg(rgb(0xdbe3ff))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct / 100.0))
                                .rounded_full()
                                .bg(rgb(INDIGO)),
                        ),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INDIGO_META))
                        .flex_shrink_0()
                        .child(format!("{pct:.0}% 预算")),
                ),
        );

    // Project brief editor card
    let brief_card = card_surface()
        .gap(px(8.))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                        .child("项目当前简报"),
                )
                .child(action_btn(
                    "pj-save-brief",
                    "保存简报",
                    BtnKind::Secondary,
                    Some(IconName::Check),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.save_project_brief(cx);
                    }),
                )),
        )
        .child(Textarea::new(&app.project_brief_input).h(px(72.)));

    // Confirmed memory cards grid
    let cols = if compact { 2 } else { 3 };
    let mut mem_section = v_flex().gap(px(8.)).child(
        div()
            .mt(px(4.))
            .text_size(px(FONT_CARD_TITLE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(INK))
            .child(format!("本项目已确认记忆（{}）", own_cards.len())),
    );

    if own_cards.is_empty() {
        mem_section = mem_section.child(empty_state_card(
            IconName::BookmarkCheck,
            "暂无已确认记忆",
            "在对话阅读器中点击某条消息的「记住」，或点击上方「记一条」沉淀项目规则与避坑经验。",
            None,
        ));
    } else {
        let mut grid = v_flex().gap(px(10.));
        let mut row = h_flex().w_full().items_stretch().gap(px(10.));
        for (idx, mem) in own_cards.iter().enumerate() {
            let mid = mem.id.clone();
            let auto_load = mem.auto_load;
            let mem_clone = (*mem).clone();
            let src_agent = mem.source_agent.as_deref().unwrap_or("manual");
            let jump_sid = mem.source_session_id.clone();
            let jump_eid = mem.source_event_id;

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
                    .text_color(rgb(INK_MUTED))
                    .child("手动添加")
                    .into_any_element()
            };

            let card = card_surface()
                .flex_1()
                .min_w(px(230.))
                .gap(px(7.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_wrap()
                        .child(pill(memory_kind_label(&mem.kind), memory_kind_tone(&mem.kind)))
                        .child(agent_chip(src_agent))
                        .child(
                            div()
                                .ml_auto()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(INK_MUTED))
                                .child(format!("~{} tok", mem.token_estimate.max(1))),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(18.))
                        .text_color(rgb(INK))
                        .child(mem.title.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(FONT_UI_SM))
                        .line_height(px(18.))
                        .text_color(rgb(INK_2))
                        .child(mem.body.clone()),
                )
                .child(
                    h_flex()
                        .pt(px(8.))
                        .mt(px(4.))
                        .border_t_1()
                        .border_color(rgb(BORDER_SOFT))
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    Switch::new(SharedString::from(format!("pj-sw-{mid}")))
                                        .checked(auto_load)
                                        .color(Hsla::from(rgb(OK_SWITCH)))
                                        .accessibility_label("自动装载")
                                        .on_change(cx.listener(move |this, val: &bool, _, cx| {
                                            this.toggle_memory_autoload(mem_clone.clone(), *val, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(INK_MUTED))
                                        .child("自动装载"),
                                ),
                        )
                        .child(jump_btn),
                );

            row = row.child(card);
            if (idx + 1) % cols == 0 || idx + 1 == own_cards.len() {
                grid = grid.child(row);
                row = h_flex().w_full().items_stretch().gap(px(10.));
            }
        }
        mem_section = mem_section.child(grid);
    }

    // Global shared personal preferences card
    let mut pref_pills = h_flex().gap(px(6.)).flex_wrap();
    if app.snapshot.global_prefs.is_empty() {
        pref_pills = pref_pills.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(INK_MUTED))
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

    let globals_card = card_surface()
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
                        .text_color(rgb(INK))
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

    v_flex()
        .gap(px(12.))
        .child(summary_bar)
        .child(brief_card)
        .child(mem_section)
        .child(globals_card)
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
                    .bg(rgb(if picked { INDIGO_WASH } else { BG_SOFT }))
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
                                    .text_color(rgb(if picked { INDIGO_META } else { INK_MUTED }))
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
                                    .bg(rgb(BG_CARD))
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .text_size(px(FONT_CAPTION))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(INK_2))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(BG_HOVER)))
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
                            .text_color(rgb(if picked { INDIGO_META } else { INK_2 }))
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
                                .text_color(rgb(INK))
                                .child("项目跨 Agent 动态"),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(INK_MUTED))
                                .child("勾选拼入交接稿，点击右侧标签切换分类"),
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
                        .text_color(rgb(INK))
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
                        .text_color(rgb(INK_2))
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
                INDIGO_BORDER
            } else {
                BORDER
            }))
            .bg(rgb(if app.review_scope == ReviewScope::CurrentProject {
                INDIGO_WASH
            } else {
                BG_CARD
            }))
            .text_color(rgb(if app.review_scope == ReviewScope::CurrentProject {
                INDIGO_ACTIVE
            } else {
                INK_2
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
                INDIGO_BORDER
            } else {
                BORDER
            }))
            .bg(rgb(if app.review_scope == ReviewScope::AllProjects {
                INDIGO_WASH
            } else {
                BG_CARD
            }))
            .text_color(rgb(if app.review_scope == ReviewScope::AllProjects {
                INDIGO_ACTIVE
            } else {
                INK_2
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
                            .text_color(rgb(INK))
                            .child(item.title.clone()),
                    ),
            );

        if let Some(old) = old_mem {
            let old_box = tonal_well()
                .flex_1()
                .min_w(px(220.))
                .bg(rgb(BG_WELL))
                .border_1()
                .border_color(rgb(BORDER))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK_MUTED))
                        .child(format!("旧记忆：{}", old.title)),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(INK_2))
                        .child(old.body.clone()),
                );
            let new_box = tonal_well()
                .flex_1()
                .min_w(px(220.))
                .bg(rgb(DIFF_ADD_BG))
                .border_1()
                .border_color(rgb(OK_BORDER))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(DIFF_ADD_FG))
                        .child(format!("新结论：{}", item.title)),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(INK))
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
                    .text_color(rgb(INK_2))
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
