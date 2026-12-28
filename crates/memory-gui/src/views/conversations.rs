//! View 1: All Conversations & Starred — dismissible 3-step onboarding strip,
//! master-detail live FTS5 search list, and readable conversation viewer.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;
use memory_core::{is_synthetic_user_text, EventRecord, SessionRecord};

use crate::app::MemoryRecallApp;
use crate::state::{
    event_tool_display_text, handoff_state_badge, is_tool_or_empty_event, short_date, short_hhmm,
    ProjectTab,
};
use crate::theme::{
    action_btn, agent_chip_colors, agent_short_name, empty_state_card, ghost_btn, pal, pill,
    pill_with_icon, BtnKind, PillTone, FONT_BODY, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META,
    FONT_SECTION_TITLE, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_CARD,
    SPACE_GROUP, SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION, SPACE_WELL,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TurnCardTone {
    User,
    Assistant,
    Tool,
    Notice,
}

struct ReaderTurn<'a> {
    head: Vec<&'a EventRecord>,
    steps: Vec<&'a EventRecord>,
    final_msg: Option<&'a EventRecord>,
}

fn event_is_synthetic(ev: &EventRecord) -> bool {
    !is_tool_or_empty_event(ev) && ev.role == "user" && is_synthetic_user_text(&ev.content)
}

fn group_reader_turns(events: &[EventRecord]) -> Vec<ReaderTurn<'_>> {
    let mut turns: Vec<ReaderTurn> = Vec::new();
    for ev in events {
        let is_tool = is_tool_or_empty_event(ev);
        let is_synth = !is_tool && event_is_synthetic(ev);
        let asks = !is_tool && !is_synth && ev.role == "user";
        if asks {
            let needs_new = turns.last().map(|t| !t.steps.is_empty()).unwrap_or(true);
            if needs_new {
                turns.push(ReaderTurn { head: Vec::new(), steps: Vec::new(), final_msg: None });
            }
            if let Some(t) = turns.last_mut() {
                t.head.push(ev);
            }
        } else {
            if turns.is_empty() {
                turns.push(ReaderTurn { head: Vec::new(), steps: Vec::new(), final_msg: None });
            }
            if let Some(t) = turns.last_mut() {
                t.steps.push(ev);
            }
        }
    }
    // The last assistant text of a turn is its reply; everything else is a folded step.
    for turn in &mut turns {
        if let Some(idx) = turn
            .steps
            .iter()
            .rposition(|e| e.role == "assistant" && !is_tool_or_empty_event(e))
        {
            turn.final_msg = Some(turn.steps.remove(idx));
        }
    }
    turns
}

fn grouped_event_card(
    app: &MemoryRecallApp,
    sess: &SessionRecord,
    ev: &EventRecord,
    display_text: String,
    meta_label: String,
    tone: TurnCardTone,
    allow_remember: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let is_hl = app.highlight_event_id == Some(ev.id);
    let (card_bg, card_brd, meta_color) = if is_hl {
        (pal().ochre_soft, pal().ochre_border, pal().ochre_meta)
    } else {
        match tone {
            TurnCardTone::User => (pal().indigo_wash, pal().indigo_border, pal().indigo_meta),
            TurnCardTone::Assistant => (pal().bg_card, pal().border_soft, pal().ink_muted),
            TurnCardTone::Tool | TurnCardTone::Notice => {
                (pal().bg_well, pal().border_soft, pal().ink_muted)
            }
        }
    };
    let linked_mem = app
        .snapshot
        .all_memories
        .iter()
        .find(|m| m.status == "active" && m.source_event_id == Some(ev.id));
    let right_action: AnyElement = if let Some(mem) = linked_mem {
        let proj = if mem.project.is_empty() {
            sess.project.clone()
        } else {
            mem.project.clone()
        };
        let kind_lbl = crate::theme::memory_kind_label(&mem.kind);
        action_btn(
            SharedString::from(format!("msg-jump-{}", ev.id)),
            t!("conversations.remembered_kind", kind = kind_lbl.as_str()).into_owned(),
            BtnKind::Teal,
            Some(IconName::ArrowUpRight),
            true,
            false,
            cx.listener(move |this, _, _, cx| {
                this.open_project(proj.clone(), ProjectTab::Context, cx);
            }),
        )
        .into_any_element()
    } else if allow_remember {
        let ev_id = ev.id;
        let quote = display_text.clone();
        let proj = sess.project.clone();
        let agent = sess.source.clone();
        let sid = sess.session_id.clone();
        action_btn(
            SharedString::from(format!("msg-group-remember-{}", ev.id)),
            t!("conversations.remember_btn").into_owned(),
            BtnKind::Ghost,
            Some(IconName::BookmarkCheck),
            true,
            false,
            cx.listener(move |this, _, window, cx| {
                this.open_remember_dialog(
                    sid.clone(),
                    ev_id,
                    agent.clone(),
                    proj.clone(),
                    quote.clone(),
                    window,
                    cx,
                );
            }),
        )
        .into_any_element()
    } else {
        div().into_any_element()
    };
    let muted_body = matches!(tone, TurnCardTone::Tool | TurnCardTone::Notice);
    let mut body_el = div()
        .min_w_0()
        .text_color(rgb(if muted_body { pal().ink_2 } else { pal().ink }))
        .child(display_text);
    if tone == TurnCardTone::Tool {
        body_el = body_el
            .font_family(MONO_FONT)
            .text_size(px(FONT_UI_SM))
            .line_height(px(17.));
    } else if tone == TurnCardTone::Notice {
        body_el = body_el.text_size(px(FONT_UI_SM)).line_height(px(18.));
    } else {
        body_el = body_el.text_size(px(FONT_BODY)).line_height(px(21.));
    }
    v_flex()
        .id(SharedString::from(format!("msg-card-{}", ev.id)))
        .w_full()
        .px(px(if muted_body { SPACE_WELL } else { SPACE_CARD }))
        .py(px(if muted_body { SPACE_2 } else { SPACE_CARD }))
        .rounded(px(if muted_body { 8. } else { 10. }))
        .bg(rgb(card_bg))
        .border_1()
        .border_color(rgb(card_brd))
        .gap(px(if muted_body { SPACE_1 } else { SPACE_GROUP }))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(meta_color))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(meta_label),
                        ),
                )
                .child(right_action),
        )
        .child(body_el)
        .into_any_element()
}

pub fn render_conversations_view(
    app: &MemoryRecallApp,
    compact: bool,
    _short: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let list_width = if compact { px(222.) } else { px(296.) };

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .rounded(px(11.))
                .bg(rgb(pal().bg_soft))
                .child(render_session_list_col(app, list_width, cx))
                .child(render_reader_col(app, compact, cx)),
        )
}

fn render_session_list_col(
    app: &MemoryRecallApp,
    width: Pixels,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let has_filters = app.conv_starred_only
        || app.conv_source_filter.is_some()
        || app.conv_project_filter.is_some()
        || !app.conv_search_query.trim().is_empty();

    let mut list_body = v_flex()
        .id("conv-list-scroll")
        .flex_1()
        .min_h_0()
        .p(px(SPACE_2))
        .gap(px(SPACE_1))
        .overflow_y_scrollbar();

    if app.snapshot.sessions.is_empty() {
        let empty = if has_filters {
            empty_state_card(
                IconName::Search,
                t!("conversations.empty_filtered_title").into_owned(),
                t!("conversations.empty_filtered_desc").into_owned(),
                Some(
                    action_btn(
                        "conv-empty-clear",
                        t!("conversations.clear_filters").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::X),
                        true,
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.clear_conv_filters(window, cx);
                        }),
                    )
                    .into_any_element(),
                ),
            )
        } else {
            empty_state_card(
                IconName::Inbox,
                t!("conversations.empty_all_title").into_owned(),
                t!("conversations.empty_all_desc").into_owned(),
                Some(
                    action_btn(
                        "conv-empty-rescan",
                        t!("conversations.rescan").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::RefreshCw),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.run_sync_all(cx);
                        }),
                    )
                    .into_any_element(),
                ),
            )
        };
        list_body = list_body.child(empty);
    } else {
        for sess in &app.snapshot.sessions {
            let sid = sess.session_id.clone();
            let active = app.active_session_id.as_deref() == Some(sess.session_id.as_str());

            // Clean 2-line session item (NO pill clutter):
            // Line 1: Title (L2 Semibold) + quiet star icon if starred
            // Line 2: Agent · Date · Project (L3 quiet slate plain text)
            let mut title_line = h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .line_height(px(18.))
                        .text_color(rgb(if active { pal().ink_focal } else { pal().ink }))
                        .truncate()
                        .child(sess.title.clone()),
                );
            if let Some((lbl, tone)) = handoff_state_badge(&sess.handoff_state) {
                title_line = title_line.child(pill(lbl, tone).h(px(18.)).px(px(SPACE_2)));
            }
            if sess.is_starred {
                title_line = title_line.child(
                    Icon::new(IconName::Star)
                        .xsmall()
                        .text_color(rgb(pal().star_gold))
                        .flex_shrink_0(),
                );
            }

            let mut meta_line = h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .min_w_0()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(format!(
                            "{} · {} · {}",
                            agent_short_name(&sess.source),
                            short_date(&sess.last_ts),
                            sess.project
                        )),
                );
            if sess.is_private {
                meta_line = meta_line.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().rose))
                        .child(t!("conversations.private_dot").into_owned()),
                );
            }

            list_body = list_body.child(
                div()
                    .id(SharedString::from(format!("thread-{}", sess.session_id)))
                    .w_full()
                    .min_w_0()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(if active {
                        rgb(pal().border_selected).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .bg(if active {
                        rgb(pal().bg_card).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_1))
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_session(sid.clone(), None, cx);
                    }))
                    .child(title_line)
                    .child(meta_line),
            );
        }
    }

    let mut head = v_flex()
        .p(px(SPACE_WELL))
        .gap(px(SPACE_GROUP))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .child(
            Input::new(&app.conv_search_input)
                .h(px(32.))
                .cleanable(true)
                .aria_label(t!("conversations.search_aria").into_owned())
                .prefix(Icon::new(IconName::Search).small().text_color(rgb(pal().ink_muted))),
        );

    let starred_cnt = app.snapshot.starred_count;
    let handoff_first = app.conv_handoff_first;
    let include_subagents = app.conv_include_subagents;
    let mut filter_row = h_flex()
        .items_center()
        .gap(px(SPACE_INLINE))
        .flex_wrap()
        .child(
            div()
                .id("conv-toggle-starred")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .bg(rgb(if app.conv_starred_only {
                    pal().indigo_soft
                } else {
                    pal().bg_well
                }))
                .border_1()
                .border_color(rgb(if app.conv_starred_only {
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
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_starred_only = !this.conv_starred_only;
                    this.refresh_sessions_async(cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(IconName::Star)
                        .xsmall()
                        .text_color(rgb(if app.conv_starred_only {
                            pal().indigo_active
                        } else {
                            pal().star_gold
                        })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if app.conv_starred_only {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .child(t!("conversations.starred_count", count = starred_cnt).into_owned()),
                ),
        )
        .child(
            div()
                .id("conv-toggle-handoff-first")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .bg(rgb(if handoff_first {
                    pal().indigo_soft
                } else {
                    pal().bg_well
                }))
                .border_1()
                .border_color(rgb(if handoff_first {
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
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_handoff_first = !this.conv_handoff_first;
                    this.refresh_sessions_async(cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(if handoff_first {
                        IconName::ArrowRightLeft
                    } else {
                        IconName::Clock
                    })
                    .xsmall()
                    .text_color(rgb(if handoff_first {
                        pal().indigo_active
                    } else {
                        pal().ink_muted
                    })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if handoff_first {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .child(if handoff_first {
                            t!("conversations.handoff_first").into_owned()
                        } else {
                            t!("conversations.sort_by_time").into_owned()
                        }),
                ),
        )
        .child(
            div()
                .id("conv-toggle-subagents")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .bg(rgb(if include_subagents {
                    pal().indigo_soft
                } else {
                    pal().bg_well
                }))
                .border_1()
                .border_color(rgb(if include_subagents {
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
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_include_subagents = !this.conv_include_subagents;
                    this.refresh_sessions_async(cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(IconName::Layers)
                        .xsmall()
                        .text_color(rgb(if include_subagents {
                            pal().indigo_active
                        } else {
                            pal().ink_muted
                        })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if include_subagents {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .child(t!("conversations.include_subagents").into_owned()),
                ),
        );
    if let Some(ref src) = app.conv_source_filter {
        let (chip_bg, chip_fg, chip_brd) = agent_chip_colors(src);
        filter_row = filter_row.child(
            div()
                .id("conv-chip-clear-source")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .bg(rgb(chip_bg))
                .border_1()
                .border_color(rgb(chip_brd))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .cursor_pointer()
                .hover(|s| s.opacity(0.88))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_source_filter = None;
                    this.reload_snapshot(cx);
                }))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(chip_fg))
                        .child(agent_short_name(src)),
                )
                .child(
                    Icon::new(IconName::X)
                        .xsmall()
                        .text_color(rgb(chip_fg)),
                ),
        );
    }
    if let Some(ref proj) = app.conv_project_filter {
        filter_row = filter_row.child(
            div()
                .id("conv-chip-clear-project")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .bg(rgb(pal().indigo_soft))
                .border_1()
                .border_color(rgb(pal().indigo_border))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .max_w(px(176.))
                .cursor_pointer()
                .hover(|s| s.opacity(0.88))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_project_filter = None;
                    this.reload_snapshot(cx);
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().indigo_active))
                        .child(crate::state::display_project_label(
                            proj,
                            &app.snapshot.orca_bot_names,
                        )),
                )
                .child(
                    Icon::new(IconName::X)
                        .xsmall()
                        .text_color(rgb(pal().indigo_active))
                        .flex_shrink_0(),
                ),
        );
    }
    if app.conv_starred_only
        || app.conv_source_filter.is_some()
        || app.conv_project_filter.is_some()
    {
        filter_row = filter_row.child(ghost_btn(
            "conv-clear-chips",
            t!("conversations.clear").into_owned(),
            Some(IconName::X),
            true,
            cx.listener(|this, _, window, cx| {
                this.clear_conv_filters(window, cx);
            }),
        ));
    }
    head = head.child(filter_row);

    v_flex()
        .w(width)
        .min_w(px(216.))
        .h_full()
        .min_h_0()
        .flex_shrink_0()
        .rounded_l(px(11.))
        .bg(rgb(pal().bg_list_col))
        .border_r_1()
        .border_color(rgb(pal().border))
        .child(head)
        .child(list_body)
}

fn render_reader_col(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let page_px = if compact {
        SPACE_PAGE_COMPACT
    } else {
        SPACE_PAGE
    };
    let Some(detail) = app.snapshot.active_detail.as_ref() else {
        return v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_r(px(11.))
            .bg(rgb(pal().bg_card))
            .p(px(24.))
            .items_center()
            .justify_center()
            .child(empty_state_card(
                IconName::MessageSquare,
                t!("conversations.pick_title").into_owned(),
                t!("conversations.pick_desc").into_owned(),
                None,
            ))
            .into_any_element();
    };

    let sess = &detail.session;
    let sid_star = sess.session_id.clone();
    let sid_priv = sess.session_id.clone();
    let is_starred = sess.is_starred;
    let is_private = sess.is_private;
    let in_q = app.in_thread_query.trim().to_lowercase();

    // Clean focal title (NO eyebrow/kicker pill above heading!) + quiet plain metadata line below
    let mut title_row = h_flex().items_center().gap(px(8.)).flex_wrap().child(
        div()
            .min_w_0()
            .text_size(px(FONT_SECTION_TITLE))
            .font_weight(FontWeight::BOLD)
            .line_height(px(24.))
            .text_color(rgb(pal().ink_focal))
            .child(sess.title.clone()),
    );
    if is_private {
        title_row = title_row.child(pill_with_icon(
            IconName::Lock,
            t!("conversations.private_label").into_owned(),
            PillTone::Rose,
        ));
    }

    let path_label = if sess.project_path.is_empty() {
        sess.project.clone()
    } else {
        sess.project_path.clone()
    };

    let header = h_flex()
        .w_full()
        .px(px(page_px))
        .py(px(SPACE_4))
        .rounded_tr(px(11.))
        .bg(rgb(pal().bg_soft))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_start()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            v_flex()
                .flex_1()
                .min_w(px(220.))
                .gap(px(SPACE_GROUP))
                .child(title_row)
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(
                            div()
                                .flex_shrink_0()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(pal().ink_2))
                                .child(agent_short_name(&sess.source)),
                        )
                        .child("·")
                        .child(
                            div()
                                .min_w_0()
                                .flex_shrink_1()
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .child(path_label),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .child(format!(
                                    "· {} {}",
                                    short_date(&sess.last_ts),
                                    short_hhmm(&sess.last_ts)
                                )),
                        ),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .flex_shrink_0()
                .child(action_btn(
                    "rd-star",
                    if is_starred {
                        t!("conversations.starred").into_owned()
                    } else {
                        t!("conversations.star").into_owned()
                    },
                    if is_starred {
                        BtnKind::Ochre
                    } else {
                        BtnKind::Ghost
                    },
                    Some(IconName::Star),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.toggle_session_star(sid_star.clone(), !is_starred, cx);
                    }),
                ))
                .child(action_btn(
                    "rd-private",
                    if is_private {
                        t!("conversations.unprivate_label").into_owned()
                    } else {
                        t!("conversations.private_label").into_owned()
                    },
                    if is_private {
                        BtnKind::Danger
                    } else {
                        BtnKind::Ghost
                    },
                    Some(if is_private {
                        IconName::LockOpen
                    } else {
                        IconName::Lock
                    }),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.toggle_session_private(sid_priv.clone(), !is_private, cx);
                    }),
                ))
                .child(action_btn(
                    "rd-transfer",
                    t!("conversations.continue_in_agent").into_owned(),
                    BtnKind::Primary,
                    Some(IconName::ArrowRightLeft),
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.open_transfer_for_active(cx);
                    }),
                )),
        );

    let hidden_tool_cnt = detail
        .events
        .iter()
        .filter(|ev| is_tool_or_empty_event(ev) && event_tool_display_text(ev).is_some())
        .count();
    let hidden_synth_cnt = detail
        .events
        .iter()
        .filter(|ev| {
            !is_tool_or_empty_event(ev)
                && ev.role == "user"
                && is_synthetic_user_text(&ev.content)
        })
        .count();
    let hidden_noise_cnt = hidden_tool_cnt + hidden_synth_cnt;

    let mut toolbar = h_flex()
        .w_full()
        .px(px(page_px))
        .py(px(SPACE_2))
        .gap(px(SPACE_3))
        .bg(rgb(pal().bg_card))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .flex_wrap()
        .child(
            div().w(px(216.)).child(
                Input::new(&app.in_thread_search_input)
                    .h(px(26.))
                    .cleanable(true)
                    .aria_label(t!("conversations.find_in_thread_aria").into_owned())
                    .prefix(Icon::new(IconName::Search).xsmall().text_color(rgb(pal().ink_muted))),
            ),
        );

    if hidden_noise_cnt > 0 {
        let showing = app.show_tool_calls;
        let toggle_label = if showing {
            t!("conversations.hide_tools", count = hidden_noise_cnt).into_owned()
        } else {
            t!("conversations.hidden_tools", count = hidden_noise_cnt).into_owned()
        };
        toolbar = toolbar.child(
            div()
                .id("rd-toggle-tools")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .border_1()
                .border_color(rgb(if showing { pal().indigo_border } else { pal().border_soft }))
                .bg(rgb(if showing { pal().indigo_soft } else { pal().bg_well }))
                .text_color(rgb(if showing { pal().indigo_active } else { pal().ink_muted }))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(rgb(if showing { pal().indigo_wash } else { pal().bg_hover }))
                        .text_color(rgb(if showing { pal().indigo_active } else { pal().ink }))
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_tool_calls = !this.show_tool_calls;
                    cx.notify();
                }))
                .child(
                    Icon::new(if showing { IconName::Wrench } else { IconName::EyeOff })
                        .xsmall()
                        .text_color(rgb(if showing { pal().indigo_active } else { pal().ink_muted })),
                )
                .child(toggle_label),
        );
    }

    let mut feed = v_flex().max_w(px(760.)).w_full().gap(px(SPACE_SECTION));
    let mut visible_count = 0usize;
    let mut turn_num = 0usize;

    let total_events = detail.session.event_count.max(0) as usize;
    let loaded_events = detail.events.len();
    let has_more_events = total_events > loaded_events;

    if in_q.is_empty() {
        let turns = group_reader_turns(&detail.events);
        for (turn_idx, turn) in turns.iter().enumerate() {
            for ev in &turn.head {
                let who = t!("conversations.role_me").into_owned();
                let meta = t!(
                    "conversations.turn_meta",
                    who = who.as_str(),
                    num = turn_idx + 1
                )
                .into_owned();
                feed = feed.child(grouped_event_card(
                    app,
                    sess,
                    ev,
                    ev.content.clone(),
                    meta,
                    TurnCardTone::User,
                    true,
                    cx,
                ));
                visible_count += 1;
            }
            let key = format!("{}#{}", sess.session_id, turn_idx);
            let focus_in_steps = app
                .highlight_event_id
                .map(|id| turn.steps.iter().any(|e| e.id == id))
                .unwrap_or(false);
            let open = app.show_tool_calls || app.open_turns.contains(&key) || focus_in_steps;
            if !turn.steps.is_empty() {
                let key_click = key.clone();
                let label = format!(
                    "{} {}",
                    if open { "▾" } else { "▸" },
                    t!("conversations.steps_count", count = turn.steps.len())
                );
                feed = feed.child(
                    div()
                        .id(SharedString::from(format!("turn-fold-{}", turn_idx)))
                        .cursor_pointer()
                        .px(px(SPACE_2))
                        .py(px(SPACE_1))
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink_muted))
                        .hover(move |s| s.text_color(rgb(pal().ink)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.open_turns.contains(&key_click) {
                                this.open_turns.remove(&key_click);
                            } else {
                                this.open_turns.insert(key_click.clone());
                            }
                            cx.notify();
                        }))
                        .child(label),
                );
                if open {
                    for ev in &turn.steps {
                        if is_tool_or_empty_event(ev) {
                            if let Some(txt) = event_tool_display_text(ev) {
                                let meta = t!("conversations.role_tool").into_owned();
                                feed = feed.child(grouped_event_card(
                                    app,
                                    sess,
                                    ev,
                                    txt,
                                    meta,
                                    TurnCardTone::Tool,
                                    false,
                                    cx,
                                ));
                                visible_count += 1;
                            }
                        } else if event_is_synthetic(ev) {
                            let meta = t!("conversations.role_system_note").into_owned();
                            feed = feed.child(grouped_event_card(
                                app,
                                sess,
                                ev,
                                ev.content.clone(),
                                meta,
                                TurnCardTone::Notice,
                                false,
                                cx,
                            ));
                            visible_count += 1;
                        } else {
                            let who = agent_short_name(&sess.source);
                            feed = feed.child(grouped_event_card(
                                app,
                                sess,
                                ev,
                                ev.content.clone(),
                                who.to_string(),
                                TurnCardTone::Assistant,
                                false,
                                cx,
                            ));
                            visible_count += 1;
                        }
                    }
                }
            }
            if let Some(ev) = turn.final_msg {
                let who = agent_short_name(&sess.source);
                feed = feed.child(grouped_event_card(
                    app,
                    sess,
                    ev,
                    ev.content.clone(),
                    who.to_string(),
                    TurnCardTone::Assistant,
                    true,
                    cx,
                ));
                visible_count += 1;
            }
        }
    } else {
    for ev in &detail.events {
        let is_tool_or_empty = is_tool_or_empty_event(ev);
        let is_synth = !is_tool_or_empty
            && ev.role == "user"
            && is_synthetic_user_text(&ev.content);
        if is_synth && !app.show_tool_calls {
            continue;
        }
        let display_text = if is_tool_or_empty {
            if !app.show_tool_calls {
                continue;
            }
            let Some(txt) = event_tool_display_text(ev) else {
                continue;
            };
            txt
        } else {
            ev.content.clone()
        };
        if !in_q.is_empty() && !display_text.to_lowercase().contains(&in_q) {
            continue;
        }
        visible_count += 1;
        if !is_tool_or_empty && !is_synth {
            turn_num += 1;
        }

        let is_user = !is_tool_or_empty && !is_synth && ev.role == "user";
        let is_hl = app.highlight_event_id == Some(ev.id);
        let (card_bg, card_brd, meta_color) = if is_hl {
            (pal().ochre_soft, pal().ochre_border, pal().ochre_meta)
        } else if is_user {
            (pal().indigo_wash, pal().indigo_border, pal().indigo_meta)
        } else if is_tool_or_empty || is_synth {
            (pal().bg_well, pal().border_soft, pal().ink_muted)
        } else {
            (pal().bg_card, pal().border_soft, pal().ink_muted)
        };

        let who = if is_user {
            t!("conversations.role_me").into_owned()
        } else if is_tool_or_empty {
            t!("conversations.role_tool").into_owned()
        } else if is_synth {
            t!("conversations.role_system_note").into_owned()
        } else {
            agent_short_name(&sess.source)
        };

        let linked_mem = app.snapshot.all_memories.iter().find(|m| {
            m.status == "active" && m.source_event_id == Some(ev.id)
        });

        let right_action: AnyElement = if let Some(mem) = linked_mem {
            let proj = if mem.project.is_empty() {
                sess.project.clone()
            } else {
                mem.project.clone()
            };
            let kind_lbl = crate::theme::memory_kind_label(&mem.kind);
            action_btn(
                SharedString::from(format!("msg-jump-{}", ev.id)),
                t!("conversations.remembered_kind", kind = kind_lbl.as_str()).into_owned(),
                BtnKind::Teal,
                Some(IconName::ArrowUpRight),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_project(proj.clone(), ProjectTab::Context, cx);
                }),
            )
            .into_any_element()
        } else if !is_tool_or_empty && !is_synth {
            let ev_id = ev.id;
            let quote = display_text.clone();
            let proj = sess.project.clone();
            let agent = sess.source.clone();
            let sid = sess.session_id.clone();
            action_btn(
                SharedString::from(format!("msg-remember-{}", ev.id)),
                t!("conversations.remember_btn").into_owned(),
                BtnKind::Ghost,
                Some(IconName::BookmarkCheck),
                true,
                false,
                cx.listener(move |this, _, window, cx| {
                    this.open_remember_dialog(
                        sid.clone(),
                        ev_id,
                        agent.clone(),
                        proj.clone(),
                        quote.clone(),
                        window,
                        cx,
                    );
                }),
            )
            .into_any_element()
        } else {
            div().into_any_element()
        };

        let meta_label = if is_tool_or_empty {
            t!("conversations.role_tool").into_owned()
        } else if is_synth {
            t!("conversations.role_system_note").into_owned()
        } else {
            t!(
                "conversations.turn_meta",
                who = who.as_str(),
                num = turn_num
            )
            .into_owned()
        };

        let mut meta_left = h_flex()
            .items_center()
            .gap(px(SPACE_2))
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(meta_color));
        if is_tool_or_empty {
            meta_left = meta_left.child(Icon::new(IconName::Wrench).xsmall().text_color(rgb(pal().ink_muted)));
        }
        meta_left = meta_left.child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(meta_label),
        );
        if is_hl {
            meta_left = meta_left.child(pill_with_icon(
                IconName::BookmarkCheck,
                t!("conversations.citation_badge").into_owned(),
                PillTone::Ochre,
            ));
        }

        let mut body_el = div()
            .min_w_0()
            .text_color(rgb(if is_tool_or_empty || is_synth { pal().ink_2 } else { pal().ink }))
            .child(display_text);
        if is_tool_or_empty {
            body_el = body_el
                .font_family(MONO_FONT)
                .text_size(px(FONT_UI_SM))
                .line_height(px(17.));
        } else if is_synth {
            body_el = body_el.text_size(px(FONT_UI_SM)).line_height(px(18.));
        } else {
            body_el = body_el.text_size(px(FONT_BODY)).line_height(px(21.));
        }

        feed = feed.child(
            v_flex()
                .id(SharedString::from(format!("msg-card-{}", ev.id)))
                .w_full()
                .px(px(if is_tool_or_empty { SPACE_WELL } else { SPACE_CARD }))
                .py(px(if is_tool_or_empty { SPACE_2 } else { SPACE_CARD }))
                .rounded(px(if is_tool_or_empty { 8. } else { 10. }))
                .bg(rgb(card_bg))
                .border_1()
                .border_color(rgb(card_brd))
                .gap(px(if is_tool_or_empty { SPACE_1 } else { SPACE_GROUP }))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(meta_left)
                        .child(right_action),
                )
                .child(body_el),
        );
    }
    }

    if has_more_events {
        let label = t!(
            "conversations.load_more",
            shown = loaded_events,
            total = total_events
        )
        .into_owned();
        feed = feed.child(
            div()
                .id("load-more-events")
                .w_full()
                .flex()
                .justify_center()
                .cursor_pointer()
                .px(px(SPACE_2))
                .py(px(SPACE_2))
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(pal().indigo_active))
                .hover(move |s| s.text_color(rgb(pal().ink)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.load_more_events(cx);
                }))
                .child(label),
        );
    }

    if visible_count == 0 {
        let msg = if !in_q.is_empty() {
            t!(
                "conversations.no_match_query",
                query = app.in_thread_query.trim()
            )
            .into_owned()
        } else {
            t!("conversations.no_match_filter").into_owned()
        };
        feed = feed.child(empty_state_card(
            IconName::Search,
            t!("conversations.no_match_title").into_owned(),
            msg,
            if !in_q.is_empty() {
                Some(
                    action_btn(
                        "rd-clear-in-q",
                        t!("conversations.clear_find").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::X),
                        true,
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.in_thread_query.clear();
                            this.in_thread_search_input.update(cx, |s, cx| {
                                s.set_value("", window, cx);
                            });
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                )
            } else {
                None
            },
        ));
    }

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .min_h_0()
        .rounded_r(px(11.))
        .bg(rgb(pal().bg_card))
        .child(header)
        .child(toolbar)
        .child(
            v_flex()
                .id("reader-scroll")
                .flex_1()
                .min_h_0()
                .px(px(page_px))
                .py(px(SPACE_4))
                .overflow_y_scrollbar()
                .child(feed),
        )
        .into_any_element()
}
