//! View 1: All Conversations & Starred — dismissible 3-step onboarding strip,
//! master-detail live FTS5 search list, and readable conversation viewer.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{short_date, short_hhmm, ActiveView, ProjectTab};
use crate::theme::{
    action_btn, agent_chip, agent_short_name, empty_state_card, ghost_btn, pill, pill_with_icon,
    BtnKind, PillTone, BG_CARD, BG_HOVER, BG_LIST_COL, BG_SOFT, BG_WELL, BORDER, BORDER_SELECTED,
    BORDER_SOFT, FONT_BODY, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_SECTION_TITLE,
    FONT_UI_SM, INDIGO_ACTIVE, INDIGO_BORDER, INDIGO_META, INDIGO_WASH, INK, INK_2, INK_MUTED,
    MONO_FONT, OCHRE_BORDER, OCHRE_META, OCHRE_SOFT, OK, OK_BORDER, OK_SOFT, STAR_GOLD,
};

pub fn render_conversations_view(
    app: &MemoryRecallApp,
    compact: bool,
    short: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut root = v_flex().size_full().min_h_0().min_w_0().overflow_hidden();

    if app.show_onboarding {
        root = root.child(render_onboarding_bar(app, short, cx));
    }

    let list_width = if compact { px(222.) } else { px(304.) };

    root.child(
        h_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .mt(if app.show_onboarding { px(10.) } else { px(0.) })
            .border_t_1()
            .border_color(rgb(BORDER))
            .bg(rgb(BG_SOFT))
            .child(render_session_list_col(app, list_width, cx))
            .child(render_reader_col(app, cx)),
    )
}

fn render_onboarding_bar(
    app: &MemoryRecallApp,
    short: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let detected = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected)
        .count();
    let total_sessions = app.snapshot.overview.total_sessions;
    let connected = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected && a.mcp_configured)
        .count();
    let step1_done = detected > 0 || total_sessions > 0;
    let step2_done = connected > 0;
    let step3_done = app.onboarding_transferred || !app.snapshot.handoffs.is_empty();

    let pad_y = if short { px(8.) } else { px(10.) };
    let gap = if short { px(6.) } else { px(8.) };

    let step_chip = |id: &'static str,
                     done: bool,
                     label: String,
                     on_click: Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>| {
        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if done { OK_BORDER } else { BORDER }))
            .bg(rgb(if done { OK_SOFT } else { BG_CARD }))
            .text_color(rgb(if done { OK } else { INK_2 }))
            .text_size(px(FONT_UI_SM))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(move |s| {
                s.bg(rgb(if done { 0xa7f3d0 } else { BG_HOVER }))
                    .border_color(rgb(if done { OK } else { INDIGO_BORDER }))
            })
            .on_click(move |ev, w, cx| on_click(ev, w, cx))
            .child(
                Icon::new(if done {
                    IconName::CircleCheck
                } else {
                    IconName::Info
                })
                .xsmall()
                .text_color(rgb(if done { OK } else { INDIGO_META }))
                .flex_shrink_0(),
            )
            .child(div().whitespace_nowrap().child(label))
    };

    v_flex()
        .mx(px(12.))
        .mt(px(10.))
        .px(px(12.))
        .py(pad_y)
        .rounded(px(12.))
        .bg(rgb(INDIGO_WASH))
        .border_1()
        .border_color(rgb(INDIGO_BORDER))
        .gap(gap)
        .flex_shrink_0()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INDIGO_ACTIVE))
                        .child("欢迎使用 Memory Recall — 3 步让你的 Coding Agent 用上共享记忆"),
                )
                .child(ghost_btn(
                    "btn-dismiss-onb",
                    "收起引导",
                    Some(IconName::X),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.show_onboarding = false;
                        this.show_toast("已收起引导，可在「数据与设置」重新打开", cx);
                        cx.notify();
                    }),
                )),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(px(7.))
                .child(step_chip(
                    "onb-step-1",
                    step1_done,
                    format!("1. 已扫描 {detected} 家本地历史（{total_sessions} 段对话）"),
                    Box::new(cx.listener(|this, _, _, cx| {
                        this.active_view = ActiveView::Settings;
                        cx.notify();
                    })),
                ))
                .child(step_chip(
                    "onb-step-2",
                    step2_done,
                    "2. 一键接入 Coding Agent（MCP / Skill / Hooks）".to_string(),
                    Box::new(cx.listener(|this, _, _, cx| {
                        this.active_view = ActiveView::Connect;
                        this.refresh_connect_preview(cx);
                        cx.notify();
                    })),
                ))
                .child(step_chip(
                    "onb-step-3",
                    step3_done,
                    "3. 把对话带到其他 Agent 继续".to_string(),
                    Box::new(cx.listener(|this, _, _, cx| {
                        this.open_transfer_for_active(cx);
                    })),
                )),
        )
}

fn render_session_list_col(
    app: &MemoryRecallApp,
    width: Pixels,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let has_filters = app.conv_starred_only
        || app.conv_source_filter.is_some()
        || !app.conv_search_query.trim().is_empty();

    let mut list_body = v_flex()
        .id("conv-list-scroll")
        .flex_1()
        .min_h_0()
        .p(px(8.))
        .gap(px(6.))
        .overflow_y_scrollbar();

    if app.snapshot.sessions.is_empty() {
        let empty = if has_filters {
            empty_state_card(
                IconName::Search,
                "没有匹配的对话",
                "请尝试调整搜索词，或清空当前来源与收藏筛选。",
                Some(
                    action_btn(
                        "conv-empty-clear",
                        "清空搜索与筛选",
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
                "暂未发现本地对话历史",
                "点击下方重新扫描本机目录，或在「数据与设置」中导入自定义对话文件。",
                Some(
                    action_btn(
                        "conv-empty-rescan",
                        "重新扫描",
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
            let mut meta_row = h_flex()
                .items_center()
                .gap(px(5.))
                .flex_wrap()
                .child(agent_chip(&sess.source));
            if sess.is_private {
                meta_row = meta_row.child(pill("私密", PillTone::Rose));
            }
            if sess.is_starred {
                meta_row = meta_row.child(
                    Icon::new(IconName::Star)
                        .xsmall()
                        .text_color(rgb(STAR_GOLD))
                        .flex_shrink_0(),
                );
            }
            meta_row = meta_row.child(
                div()
                    .ml_auto()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .flex_shrink_0()
                    .child(short_date(&sess.last_ts)),
            );

            let snippet = if sess.summary.trim().is_empty() {
                format!("{} 条消息", sess.turn_count)
            } else {
                sess.summary.clone()
            };

            list_body = list_body.child(
                div()
                    .id(SharedString::from(format!("thread-{}", sess.session_id)))
                    .w_full()
                    .min_w_0()
                    .p(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if active {
                        rgb(BORDER_SELECTED).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .bg(if active {
                        rgb(BG_CARD).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(BG_HOVER))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_session(sid.clone(), None, cx);
                    }))
                    .child(meta_row)
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(18.))
                            .text_color(rgb(INK))
                            .truncate()
                            .child(sess.title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(FONT_CAPTION))
                            .line_height(px(15.))
                            .text_color(rgb(INK_MUTED))
                            .truncate()
                            .child(snippet),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(INK_MUTED))
                            .truncate()
                            .child(sess.project.clone()),
                    ),
            );
        }
    }

    let mut head = v_flex()
        .p(px(10.))
        .gap(px(7.))
        .border_b_1()
        .border_color(rgb(BORDER_SOFT))
        .child(
            Input::new(&app.conv_search_input)
                .h(px(32.))
                .cleanable(true)
                .aria_label("搜索对话")
                .prefix(Icon::new(IconName::Search).small().text_color(rgb(INK_MUTED))),
        );

    if app.conv_starred_only || app.conv_source_filter.is_some() {
        let mut chips = h_flex().items_center().gap(px(6.)).flex_wrap();
        if app.conv_starred_only {
            chips = chips.child(pill("仅收藏", PillTone::Accent));
        }
        if let Some(ref src) = app.conv_source_filter {
            chips = chips.child(pill(agent_short_name(src), PillTone::Accent));
        }
        chips = chips.child(ghost_btn(
            "conv-clear-chips",
            "清空筛选",
            Some(IconName::X),
            true,
            cx.listener(|this, _, window, cx| {
                this.clear_conv_filters(window, cx);
            }),
        ));
        head = head.child(chips);
    }

    v_flex()
        .w(width)
        .min_w(px(216.))
        .h_full()
        .min_h_0()
        .flex_shrink_0()
        .bg(rgb(BG_LIST_COL))
        .border_r_1()
        .border_color(rgb(BORDER))
        .child(head)
        .child(list_body)
}

fn render_reader_col(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let Some(detail) = app.snapshot.active_detail.as_ref() else {
        return v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(rgb(BG_CARD))
            .p(px(24.))
            .items_center()
            .justify_center()
            .child(empty_state_card(
                IconName::MessageSquare,
                "选择一段对话开始阅读",
                "左侧列表按最近更新排序，支持中英文关键词检索与来源筛选。",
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

    let mut title_row = h_flex()
        .items_center()
        .gap(px(7.))
        .flex_wrap()
        .child(agent_chip(&sess.source))
        .child(
            div()
                .min_w_0()
                .text_size(px(FONT_SECTION_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(px(21.))
                .text_color(rgb(INK))
                .child(sess.title.clone()),
        );
    if is_private {
        title_row = title_row.child(pill_with_icon(
            IconName::Lock,
            "私密 · 不跨 Agent 共享",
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
        .px(px(16.))
        .py(px(12.))
        .bg(rgb(BG_SOFT))
        .border_b_1()
        .border_color(rgb(BORDER_SOFT))
        .items_start()
        .justify_between()
        .gap(px(12.))
        .flex_wrap()
        .child(
            v_flex()
                .flex_1()
                .min_w(px(220.))
                .gap(px(4.))
                .child(title_row)
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(4.))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INK_MUTED))
                        .child(div().min_w_0().flex_shrink(1.0).truncate().child(path_label))
                        .child(
                            div()
                                .flex_shrink_0()
                                .whitespace_nowrap()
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
                .gap(px(6.))
                .flex_wrap()
                .flex_shrink_0()
                .child(action_btn(
                    "rd-star",
                    if is_starred { "已收藏" } else { "收藏" },
                    if is_starred {
                        BtnKind::Ochre
                    } else {
                        BtnKind::Secondary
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
                    if is_private { "取消私密" } else { "设为私密" },
                    if is_private {
                        BtnKind::Danger
                    } else {
                        BtnKind::Secondary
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
                    "带到其他 Agent 继续",
                    BtnKind::Primary,
                    Some(IconName::ArrowRightLeft),
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.open_transfer_for_active(cx);
                    }),
                )),
        );

    let toolbar = h_flex()
        .w_full()
        .px(px(16.))
        .py(px(7.))
        .gap(px(12.))
        .bg(rgb(BG_CARD))
        .border_b_1()
        .border_color(rgb(BORDER_SOFT))
        .items_center()
        .flex_wrap()
        .child(
            div().w(px(216.)).child(
                Input::new(&app.in_thread_search_input)
                    .h(px(26.))
                    .cleanable(true)
                    .aria_label("在当前对话内查找")
                    .prefix(Icon::new(IconName::Search).xsmall().text_color(rgb(INK_MUTED))),
            ),
        )
        .child(
            Checkbox::new("rd-show-tools")
                .checked(app.show_tool_calls)
                .label("显示工具调用")
                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                    this.show_tool_calls = *checked;
                    cx.notify();
                })),
        );

    let mut feed = v_flex().max_w(px(760.)).w_full().gap(px(10.));
    let mut visible_count = 0usize;

    for (idx, ev) in detail.events.iter().enumerate() {
        let is_tool = ev.role == "tool";
        if is_tool && !app.show_tool_calls {
            continue;
        }
        if !in_q.is_empty() && !ev.content.to_lowercase().contains(&in_q) {
            continue;
        }
        visible_count += 1;

        let is_user = ev.role == "user";
        let is_hl = app.highlight_event_id == Some(ev.id);
        let (card_bg, card_brd, meta_color) = if is_hl {
            (OCHRE_SOFT, OCHRE_BORDER, OCHRE_META)
        } else if is_user {
            (INDIGO_WASH, INDIGO_BORDER, INDIGO_META)
        } else if is_tool {
            (BG_WELL, BORDER, INK_MUTED)
        } else {
            (BG_SOFT, BORDER_SOFT, INK_MUTED)
        };

        let who = if is_user {
            "我"
        } else if is_tool {
            "工具记录"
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
                format!("已记住 · {kind_lbl}"),
                BtnKind::Teal,
                Some(IconName::ArrowUpRight),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_project(proj.clone(), ProjectTab::Context, cx);
                }),
            )
            .into_any_element()
        } else if !is_tool {
            let ev_id = ev.id;
            let quote = ev.content.clone();
            let proj = sess.project.clone();
            let agent = sess.source.clone();
            let sid = sess.session_id.clone();
            action_btn(
                SharedString::from(format!("msg-remember-{}", ev.id)),
                "记住",
                BtnKind::Secondary,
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

        let mut meta_left = h_flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(meta_color))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{who} · 第 {} 条", idx + 1)),
            );
        if is_hl {
            meta_left = meta_left.child(pill_with_icon(
                IconName::BookmarkCheck,
                "引用来源",
                PillTone::Ochre,
            ));
        }

        let mut body_el = div()
            .min_w_0()
            .text_color(rgb(if is_tool { INK_2 } else { INK }))
            .child(ev.content.clone());
        if is_tool {
            body_el = body_el
                .font_family(MONO_FONT)
                .text_size(px(FONT_UI_SM))
                .line_height(px(18.));
        } else {
            body_el = body_el.text_size(px(FONT_BODY)).line_height(px(21.));
        }

        feed = feed.child(
            v_flex()
                .id(SharedString::from(format!("msg-card-{}", ev.id)))
                .w_full()
                .p(px(12.))
                .rounded(px(10.))
                .bg(rgb(card_bg))
                .border_1()
                .border_color(rgb(card_brd))
                .gap(px(6.))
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

    if visible_count == 0 {
        let msg = if !in_q.is_empty() {
            format!("当前对话内没有包含「{}」的消息。", app.in_thread_query.trim())
        } else {
            "当前筛选下没有可显示的消息。".to_string()
        };
        feed = feed.child(empty_state_card(
            IconName::Search,
            "无匹配消息",
            msg,
            if !in_q.is_empty() {
                Some(
                    action_btn(
                        "rd-clear-in-q",
                        "清除查找",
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
        .bg(rgb(BG_CARD))
        .child(header)
        .child(toolbar)
        .child(
            v_flex()
                .id("reader-scroll")
                .flex_1()
                .min_h_0()
                .px(px(20.))
                .py(px(14.))
                .overflow_y_scrollbar()
                .child(feed),
        )
        .into_any_element()
}
