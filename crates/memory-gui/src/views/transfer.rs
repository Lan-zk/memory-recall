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
                "尚未选择要继续的对话",
                "请先返回全部对话并选中一段会话。",
                Some(
                    action_btn(
                        "tr-back-empty",
                        "返回全部对话",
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
                    "返回阅读",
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
                                .child(format!("带到其他 Agent 继续 · {}", sess.title)),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .truncate()
                                .child(format!(
                                    "来源：{} · 原项目 {}",
                                    agent_short_name(&sess.source),
                                    sess.project
                                )),
                        ),
                ),
        )
        .child(
            TabBar::new("transfer-mode-tabs")
                .segmented()
                .selected_index(selected_tab)
                .child(Tab::new().label("原生创建目标会话（推荐）"))
                .child(Tab::new().label("生成交接提示词"))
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

    let mut agents_meta: Vec<(&str, &str, &str, &str)> = vec![
        ("codex", "Codex CLI", "原生历史导入 · 支持 resume", "native"),
        ("claude", "Claude Code", "原生历史导入 · 支持 --resume", "native"),
        ("opencode", "OpenCode", "本地数据库备份后导入", "native"),
        ("dsh", "DeepSeek Harness", "本地压缩归档导入", "native"),
        ("cursor", "Cursor", "Composer SQLite 回写（需工作区库）", "native"),
        ("gemini_cli", "Gemini CLI", "原生会话 JSON · 支持 --resume", "native"),
        ("workbuddy", "WorkBuddy", "项目 JSONL 与索引回写", "native"),
        ("hermes", "Hermes", "只读备份后写入 state.db", "native"),
        ("pi", "Pi CLI", "原生分支 JSONL · 支持 --session", "native"),
        ("omp", "oh-my-pi", "带标题槽 JSONL · 支持 --session", "native"),
        ("qwen_work", "千问办公", "本地会话库或 JSONL 回写", "native"),
        ("antigravity", "Antigravity", "便携转写导入（实验性）", "experimental"),
        ("zcode", "ZCode", "本地 JSONL 导入（实验性）", "experimental"),
        ("trae_cn", "Trae CN", "点击切到交接提示词草稿", "draft"),
        ("grok_bot", "Grok Bot", "点击切到交接提示词草稿", "draft"),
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
                .child(*label),
        );
        if *support == "experimental" {
            card_top = card_top.child(pill("实验", PillTone::Ochre));
        } else if is_draft_only {
            card_top = card_top.child(pill("交接草稿", PillTone::Neutral));
        } else if disabled {
            card_top = card_top.child(pill("未检测", PillTone::Neutral));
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
                        "未安装"
                    } else {
                        *desc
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
                                .child("目标项目目录"),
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
                        format!("创建 {target_label} 原生会话…")
                    } else {
                        format!("创建 {target_label} 原生会话")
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
                        .label("附带项目 L0 简报作为开场上下文")
                        .on_change(cx.listener(|this, val: &bool, _, cx| {
                            this.transfer_include_l0_brief = *val;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("在目标会话首轮注入脱敏后的项目 L0 简报，续聊直接掌握全局"),
                ),
        );

    let mut content = v_flex()
        .gap(px(SPACE_SECTION))
        .child(grid)
        .child(target_bar)
        .child(notice_banner(
            IconName::ShieldCheck,
            PillTone::Accent,
            "自动脱敏密钥 · 覆盖前备份至 backups/",
        ));

    if let Some(ref receipt) = app.transfer_receipt {
        let cmd_copy = receipt.resume_command.clone();
        let backup_desc = receipt
            .backup_path
            .as_deref()
            .unwrap_or("（目标为新文件，无需覆盖备份）");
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
                                format!(
                                    "已复用既有原生会话（{}）",
                                    agent_short_name(&receipt.target_agent)
                                )
                            } else {
                                format!(
                                    "已完成原生会话迁移（{}）",
                                    agent_short_name(&receipt.target_agent)
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .text_color(rgb(pal().ok_meta))
                    .child(format!(
                        "写入 {} 条脱敏正文 · 已脱敏 {} 处敏感信息 · 备份：{backup_desc}",
                        receipt.events_written, receipt.secrets_redacted
                    )),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ok_meta))
                    .child(format!("目标路径：{}", receipt.target_path)),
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
                        "在终端中立即打开继续",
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
                        "复制续聊命令",
                        BtnKind::Ok,
                        Some(IconName::Copy),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                            this.show_toast("已复制续聊命令到剪贴板", cx);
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
                            if is_user { "我" } else { "助手" }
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
                            .child(format!("核对将写入的正文（{} 条）", text_events.len())),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child("仅含用户与助手文本"),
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
        let who = if ev.role == "user" { "我" } else { "助手" };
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
                                .label(format!("{who} · 第 {} 条", idx + 1))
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
                        .child(format!("勾选要带走的轮次（{picked_count}/{}）", text_events.len())),
                )
                .child(
                    h_flex()
                        .gap(px(SPACE_2))
                        .child(action_btn(
                            "dr-all",
                            "全选",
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
                            "清空",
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
                        .child("精选续聊交接稿预览"),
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
                        .child("补充我的下一句问题（可选）"),
                )
                .child(
                    Input::new(&app.transfer_next_q_input)
                        .h(px(32.))
                        .cleanable(true)
                        .aria_label("补充下一句问题"),
                ),
        )
        .child(
            h_flex()
                .gap(px(SPACE_4))
                .flex_wrap()
                .child(
                    Checkbox::new("dr-inc-mem")
                        .checked(app.transfer_include_memories)
                        .label("附带项目记忆")
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.transfer_include_memories = *v;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("dr-inc-cite")
                        .checked(app.transfer_include_citations)
                        .label("附来源出处")
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.transfer_include_citations = *v;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("dr-inc-path")
                        .checked(app.transfer_include_path)
                        .label("附项目路径")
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
                    "导出 .ai-memory/HANDOFF.md",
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
                    "设为下次启动自动装载",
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
                    "复制续聊稿",
                    BtnKind::Primary,
                    Some(IconName::Copy),
                    false,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(draft_copy.clone()));
                        this.show_toast("已复制精选续聊交接稿（已自动脱敏）", cx);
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
