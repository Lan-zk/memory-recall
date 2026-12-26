//! View 2: Transfer & Continue — Native Session Migration & Selective Handoff Draft.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{compose_selective_draft, is_text_turn, ActiveView, TransferMode};
use crate::theme::{
    action_btn, agent_short_name, card_surface, code_well, empty_state_card, ghost_btn,
    notice_banner, pal, pill, pill_with_icon, spinner_action_btn, tonal_well, BtnKind, PillTone,
    FONT_BODY, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_BODY, FONT_MONO_META, FONT_PAGE_TITLE,
    FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_CARD, SPACE_GROUP,
    SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION, SPACE_WELL,
};

pub fn render_transfer_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let Some(detail) = app.snapshot.active_detail.as_ref() else {
        return v_flex()
            .size_full()
            .p(px(24.))
            .child(empty_state_card(
                IconName::ArrowRightLeft,
                t!("transfer.empty_title").into_owned(),
                t!("transfer.empty_desc").into_owned(),
                Some(
                    action_btn(
                        "tr-back-empty",
                        t!("transfer.back_all").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::ArrowLeft),
                        false,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.active_view = ActiveView::Conversations;
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ),
            ))
            .into_any_element();
    };

    let sess = &detail.session;
    let selected_tab = match app.transfer_mode {
        TransferMode::Native => 0,
        TransferMode::Draft => 1,
    };

    let page_pad = if compact { SPACE_PAGE_COMPACT } else { SPACE_PAGE };
    let header = h_flex()
        .w_full()
        .px(px(page_pad))
        .py(px(SPACE_3))
        .rounded_t(px(11.))
        .bg(rgb(pal().bg_soft))
        .border_b_1()
        .border_color(rgb(pal().border))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .flex_1()
                .min_w(px(240.))
                .items_center()
                .gap(px(SPACE_3))
                .child(ghost_btn(
                    "tr-back",
                    t!("transfer.back_read").into_owned(),
                    Some(IconName::ArrowLeft),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Conversations);
                        cx.notify();
                    }),
                ))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap(px(SPACE_1))
                        .child(
                            div()
                                .text_size(px(FONT_PAGE_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink))
                                .truncate()
                                .child(t!("transfer.header_title", title = sess.title.as_str()).into_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .truncate()
                                .child(
                                    t!(
                                        "transfer.header_meta",
                                        agent = agent_short_name(&sess.source),
                                        project = sess.project.as_str()
                                    )
                                    .into_owned(),
                                ),
                        ),
                ),
        )
        .child(
            TabBar::new("transfer-mode-tabs")
                .segmented()
                .selected_index(selected_tab)
                .child(Tab::new().label(t!("transfer.tab_native").into_owned()))
                .child(Tab::new().label(t!("transfer.tab_draft").into_owned()))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.transfer_mode = if *idx == 0 {
                        TransferMode::Native
                    } else {
                        TransferMode::Draft
                    };
                    cx.notify();
                })),
        );

    let body = match app.transfer_mode {
        TransferMode::Native => render_native_mode(app, detail, compact, cx).into_any_element(),
        TransferMode::Draft => render_draft_mode(app, detail, compact, cx).into_any_element(),
    };

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(header)
        .child(
            v_flex()
                .id("transfer-scroll")
                .flex_1()
                .min_h_0()
                .p(px(page_pad))
                .gap(px(SPACE_SECTION))
                .overflow_y_scrollbar()
                .child(body),
        )
        .into_any_element()
}

fn render_native_mode(
    app: &MemoryRecallApp,
    detail: &memory_core::SessionDetail,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let text_events: Vec<_> = detail.events.iter().filter(|e| is_text_turn(e)).collect();

    let mut agents_meta: Vec<(&str, String, String, &str)> = vec![
        ("codex", "Codex CLI".into(), t!("transfer.desc_codex").into_owned(), "native"),
        ("claude", "Claude Code".into(), t!("transfer.desc_claude").into_owned(), "native"),
        ("opencode", "OpenCode".into(), t!("transfer.desc_opencode").into_owned(), "native"),
        ("dsh", "DeepSeek Harness".into(), t!("transfer.desc_dsh").into_owned(), "native"),
        ("cursor", "Cursor".into(), t!("transfer.desc_cursor").into_owned(), "native"),
        ("gemini_cli", "Gemini CLI".into(), t!("transfer.desc_gemini").into_owned(), "native"),
        ("workbuddy", "WorkBuddy".into(), t!("transfer.desc_workbuddy").into_owned(), "native"),
        ("hermes", "Hermes".into(), t!("transfer.desc_hermes").into_owned(), "native"),
        ("pi", "Pi CLI".into(), t!("transfer.desc_pi").into_owned(), "native"),
        ("omp", "oh-my-pi".into(), t!("transfer.desc_omp").into_owned(), "native"),
        ("qwen_work", t!("agent.qwen_work").into_owned(), t!("transfer.desc_qwen").into_owned(), "native"),
        ("antigravity", "Antigravity".into(), t!("transfer.desc_agy").into_owned(), "experimental"),
        ("zcode", "ZCode".into(), t!("transfer.desc_zcode").into_owned(), "experimental"),
        ("trae_cn", "Trae CN".into(), t!("transfer.desc_draft_only").into_owned(), "draft"),
        ("grok_bot", "Grok Bot".into(), t!("transfer.desc_draft_only").into_owned(), "draft"),
    ];
    agents_meta.sort_by_key(|(id, _, _, support)| {
        let detected = app
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == *id)
            .map(|a| a.detected)
            .unwrap_or(false);
        if detected && *support == "native" {
            0
        } else if detected && *support == "experimental" {
            1
        } else if *support == "draft" && detected {
            2
        } else if detected {
            3
        } else {
            4
        }
    });

    let cols = if compact { 2 } else { 3 };
    let mut grid = div().w_full().flex().flex_col().gap(px(SPACE_WELL));
    let mut row = h_flex().w_full().gap(px(SPACE_WELL));
    for (idx, (id, label, desc, support)) in agents_meta.iter().enumerate() {
        let detected = app
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == *id)
            .map(|a| a.detected)
            .unwrap_or(false);
        let is_draft_only = *support == "draft";
        let disabled = !is_draft_only && !detected;
        let selected = !is_draft_only && app.transfer_target_agent == *id;
        let target_id = (*id).to_string();

        let mut card_top = h_flex().items_center().justify_between().gap(px(SPACE_2)).child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if disabled { pal().ink_disabled } else { pal().ink }))
                .child(label.clone()),
        );
        if *support == "experimental" {
            card_top = card_top.child(pill(t!("transfer.badge_experimental").into_owned(), PillTone::Ochre));
        } else if is_draft_only {
            card_top = card_top.child(pill(t!("transfer.badge_draft").into_owned(), PillTone::Neutral));
        } else if disabled {
            card_top = card_top.child(pill(t!("transfer.badge_missing").into_owned(), PillTone::Neutral));
        }

        let card = div()
            .id(SharedString::from(format!("tr-dest-{id}")))
            .flex_1()
            .min_w(px(160.))
            .p(px(SPACE_WELL))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(if selected {
                pal().border_focus
            } else if disabled {
                pal().border_soft
            } else {
                pal().border
            }))
            .bg(rgb(if selected {
                pal().indigo_wash
            } else if disabled {
                pal().bg_well
            } else {
                pal().bg_card
            }))
            .flex()
            .flex_col()
            .gap(px(SPACE_GROUP))
            .child(card_top)
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(if selected {
                        pal().indigo_meta
                    } else if disabled {
                        pal().ink_disabled
                    } else {
                        pal().ink_muted
                    }))
                    .child(if disabled {
                        t!("transfer.not_installed").into_owned()
                    } else {
                        desc.clone()
                    }),
            );

        let card = if disabled {
            card.cursor_default()
        } else {
            card.cursor_pointer()
                .hover(move |s| {
                    if selected {
                        s
                    } else {
                        s.bg(rgb(pal().bg_soft)).border_color(rgb(pal().indigo_border))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.transfer_target_agent = target_id.clone();
                    this.transfer_receipt = None;
                    if is_draft_only {
                        this.transfer_mode = TransferMode::Draft;
                    }
                    cx.notify();
                }))
        };

        row = row.child(card);
        if (idx + 1) % cols == 0 || idx + 1 == agents_meta.len() {
            grid = grid.child(row);
            row = h_flex().w_full().gap(px(SPACE_WELL));
        }
    }

    let target_label = agent_short_name(&app.transfer_target_agent);
    let target_dir = if !app.transfer_target_dir.is_empty() {
        app.transfer_target_dir.clone()
    } else if !detail.session.project_path.is_empty() {
        detail.session.project_path.clone()
    } else {
        detail.session.project.clone()
    };

    let target_bar = card_surface()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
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
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink))
                                .flex_shrink_0()
                                .child(t!("transfer.target_dir").into_owned()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(SPACE_3))
                                .py(px(SPACE_2))
                                .rounded(px(8.))
                                .bg(rgb(pal().bg_well))
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_2))
                                .truncate()
                                .child(target_dir),
                        ),
                )
                .child(spinner_action_btn(
                    "btn-do-native-import",
                    if app.is_migrating {
                        t!("transfer.creating_native", agent = target_label.as_str()).into_owned()
                    } else {
                        t!("transfer.create_native", agent = target_label.as_str()).into_owned()
                    },
                    BtnKind::Primary,
                    Some(IconName::ArrowRightLeft),
                    false,
                    app.is_migrating,
                    text_events.is_empty(),
                    cx.listener(|this, _, _, cx| {
                        this.execute_native_migration(cx);
                    }),
                )),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    Checkbox::new("tr-include-l0-brief")
                        .checked(app.transfer_include_l0_brief)
                        .label(t!("transfer.include_l0_label").into_owned())
                        .on_change(cx.listener(|this, val: &bool, _, cx| {
                            this.transfer_include_l0_brief = *val;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("transfer.include_l0_hint").into_owned()),
                ),
        );

    let mut content = v_flex()
        .gap(px(SPACE_SECTION))
        .child(grid)
        .child(target_bar)
        .child(notice_banner(
            IconName::ShieldCheck,
            PillTone::Accent,
            t!("transfer.safety_banner").into_owned(),
        ));

    if let Some(ref receipt) = app.transfer_receipt {
        let cmd_copy = receipt.resume_command.clone();
        let backup_desc = receipt
            .backup_path
            .as_deref()
            .map(str::to_string)
            .unwrap_or_else(|| t!("transfer.backup_new_file").into_owned());
        let mut r_box = v_flex()
            .p(px(SPACE_CARD))
            .rounded(px(12.))
            .bg(rgb(pal().ok_soft))
            .border_1()
            .border_color(rgb(pal().ok_border))
            .gap(px(SPACE_GROUP))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .child(Icon::new(IconName::CircleCheck).small().text_color(rgb(pal().ok)))
                    .child(
                        div()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ok))
                            .child(if receipt.reused {
                                t!(
                                    "transfer.reused_title",
                                    agent = agent_short_name(&receipt.target_agent)
                                )
                                .into_owned()
                            } else {
                                t!(
                                    "transfer.migrated_title",
                                    agent = agent_short_name(&receipt.target_agent)
                                )
                                .into_owned()
                            }),
                    ),
            )
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .text_color(rgb(pal().ok_meta))
                    .child(
                        t!(
                            "transfer.receipt_stats",
                            written = receipt.events_written,
                            redacted = receipt.secrets_redacted,
                            backup = backup_desc.as_str()
                        )
                        .into_owned(),
                    ),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ok_meta))
                    .child(t!("transfer.receipt_path", path = receipt.target_path.as_str()).into_owned()),
            );

        if !receipt.warnings.is_empty() {
            r_box = r_box.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ok_meta))
                    .child(receipt.warnings.join(" · ")),
            );
        }
        if !receipt.resume_command.is_empty() {
            r_box = r_box.child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        div()
                            .px(px(SPACE_3))
                            .py(px(SPACE_1))
                            .rounded(px(6.))
                            .bg(rgb(pal().bg_card))
                            .border_1()
                            .border_color(rgb(pal().ok_border))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_BODY))
                            .text_color(rgb(pal().ink))
                            .child(receipt.resume_command.clone()),
                    )
                    .child(action_btn(
                        "btn-launch-terminal",
                        t!("transfer.launch_terminal").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::Terminal),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.launch_transfer_in_terminal(cx);
                        }),
                    ))
                    .child(action_btn(
                        "btn-copy-resume",
                        t!("transfer.copy_resume_cmd").into_owned(),
                        BtnKind::Ok,
                        Some(IconName::Copy),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                            this.show_toast(t!("transfer.copied_resume_cmd").into_owned(), cx);
                        }),
                    )),
            );
        }
        content = content.child(r_box);
    }

    // Flat verification list (NO nested bordered cards inside outer card!)
    let mut verify_rows = v_flex().gap(px(8.));
    for (idx, ev) in text_events.iter().enumerate() {
        let is_user = ev.role == "user";
        verify_rows = verify_rows.child(
            tonal_well()
                .bg(rgb(if is_user { pal().indigo_wash } else { pal().bg_soft }))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if is_user { pal().indigo_meta } else { pal().ink_muted }))
                        .child(format!(
                            "{} · {}",
                            idx + 1,
                            if is_user {
                                t!("draft.role_user").into_owned()
                            } else {
                                t!("transfer.role_assistant").into_owned()
                            }
                        )),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(pal().ink))
                        .child(memory_core::redact_secrets(&ev.content)),
                ),
        );
    }

    content.child(
        card_surface()
            .gap(px(SPACE_WELL))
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
                            .text_color(rgb(pal().ink))
                            .child(t!("transfer.verify_title", count = text_events.len()).into_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(t!("transfer.verify_hint").into_owned()),
                    ),
            )
            .child(verify_rows),
    )
}

fn render_draft_mode(
    app: &MemoryRecallApp,
    detail: &memory_core::SessionDetail,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let text_events: Vec<_> = detail
        .events
        .iter()
        .filter(|e| is_text_turn(e))
        .cloned()
        .collect();
    let all_ids: Vec<i64> = text_events.iter().map(|e| e.id).collect();
    let picked_count = text_events
        .iter()
        .filter(|e| app.transfer_picked_events.contains(&e.id))
        .count();

    let draft_md = compose_selective_draft(
        &detail.session,
        &text_events,
        &app.transfer_picked_events,
        &app.snapshot.active_memories,
        app.transfer_include_memories,
        app.transfer_include_citations,
        app.transfer_include_path,
        &app.transfer_next_question,
    );
    let tokens = memory_core::estimate_tokens(&draft_md);

    let mut checklist = v_flex().gap(px(SPACE_2));
    for (idx, ev) in text_events.iter().enumerate() {
        let ev_id = ev.id;
        let checked = app.transfer_picked_events.contains(&ev_id);
        let who = if ev.role == "user" {
            t!("draft.role_user")
        } else {
            t!("transfer.role_assistant")
        };
        checklist = checklist.child(
            div()
                .id(SharedString::from(format!("draft-ev-{ev_id}")))
                .p(px(SPACE_WELL))
                .rounded(px(8.))
                .bg(rgb(if checked { pal().indigo_wash } else { pal().bg_soft }))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(if checked { pal().indigo_soft } else { pal().bg_hover })))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.transfer_picked_events.remove(&ev_id) {
                        this.transfer_picked_events.insert(ev_id);
                    }
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(
                            Checkbox::new(SharedString::from(format!("draft-chk-{ev_id}")))
                                .checked(checked)
                                .label(
                                    t!(
                                        "transfer.turn_checkbox",
                                        who = who.as_ref(),
                                        num = idx + 1
                                    )
                                    .into_owned(),
                                )
                                .on_change(cx.listener(move |this, val: &bool, _, cx| {
                                    if *val {
                                        this.transfer_picked_events.insert(ev_id);
                                    } else {
                                        this.transfer_picked_events.remove(&ev_id);
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .line_height(px(18.))
                                .text_color(rgb(if checked { pal().indigo_meta } else { pal().ink_2 }))
                                .child(memory_core::truncate_chars(&ev.content, 200)),
                        ),
                ),
        );
    }

    let left = card_surface()
        .flex_1()
        .min_w(px(260.))
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child(
                            t!(
                                "transfer.draft_pick_title",
                                picked = picked_count,
                                total = text_events.len()
                            )
                            .into_owned(),
                        ),
                )
                .child(
                    h_flex()
                        .gap(px(SPACE_2))
                        .child(action_btn(
                            "dr-all",
                            t!("transfer.select_all").into_owned(),
                            BtnKind::Secondary,
                            None,
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.transfer_picked_events = all_ids.iter().copied().collect();
                                cx.notify();
                            }),
                        ))
                        .child(action_btn(
                            "dr-clear",
                            t!("conversations.clear").into_owned(),
                            BtnKind::Ghost,
                            None,
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.transfer_picked_events.clear();
                                cx.notify();
                            }),
                        )),
                ),
        )
        .child(checklist);

    let draft_copy = draft_md.clone();
    let draft_save = draft_md.clone();
    let draft_export = draft_md.clone();
    let right = card_surface()
        .flex_1()
        .min_w(px(280.))
        .gap(px(SPACE_WELL))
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
                        .child(t!("transfer.draft_preview_title").into_owned()),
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
                        .child(t!("transfer.next_question_label").into_owned()),
                )
                .child(
                    Input::new(&app.transfer_next_q_input)
                        .h(px(32.))
                        .cleanable(true)
                        .aria_label(t!("transfer.next_question_aria").into_owned()),
                ),
        )
        .child(
            h_flex()
                .gap(px(SPACE_4))
                .flex_wrap()
                .child(
                    Checkbox::new("dr-inc-mem")
                        .checked(app.transfer_include_memories)
                        .label(t!("transfer.inc_memories").into_owned())
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.transfer_include_memories = *v;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("dr-inc-cite")
                        .checked(app.transfer_include_citations)
                        .label(t!("transfer.inc_citations").into_owned())
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.transfer_include_citations = *v;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("dr-inc-path")
                        .checked(app.transfer_include_path)
                        .label(t!("transfer.inc_path").into_owned())
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.transfer_include_path = *v;
                            cx.notify();
                        })),
                ),
        )
        .child(
            code_well()
                .id("draft-preview-well")
                .min_h(px(260.))
                .max_h(px(460.))
                .line_height(px(17.))
                .overflow_y_scrollbar()
                .child(draft_md),
        )
        .child(
            h_flex()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .flex_wrap()
                .child(action_btn(
                    "dr-export-md",
                    t!("transfer.export_handoff_md").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::Download),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.save_handoff_draft(draft_export.clone(), false, true, cx);
                    }),
                ))
                .child(action_btn(
                    "dr-set-active",
                    t!("transfer.set_auto_next").into_owned(),
                    BtnKind::Ochre,
                    Some(IconName::BookmarkCheck),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.save_handoff_draft(draft_save.clone(), true, false, cx);
                    }),
                ))
                .child(action_btn(
                    "dr-copy",
                    t!("transfer.copy_draft_btn").into_owned(),
                    BtnKind::Primary,
                    Some(IconName::Copy),
                    false,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(draft_copy.clone()));
                        this.show_toast(t!("transfer.copied_draft_toast").into_owned(), cx);
                        cx.notify();
                    }),
                )),
        );

    if compact {
        v_flex().w_full().gap(px(SPACE_SECTION)).child(left).child(right)
    } else {
        h_flex().w_full().items_start().gap(px(SPACE_SECTION)).child(left).child(right)
    }
}
