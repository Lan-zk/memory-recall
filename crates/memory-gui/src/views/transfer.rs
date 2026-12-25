//! View 2: Transfer & Continue — Native Session Migration & Selective Handoff Draft.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{compose_selective_draft, ActiveView, TransferMode};
use crate::theme::{
    action_btn, agent_short_name, card_surface, code_well, empty_state_card, ghost_btn,
    notice_banner, pill, pill_with_icon, tonal_well, BtnKind, PillTone, BG_CARD, BG_HOVER,
    BG_SOFT, BG_WELL, BORDER, BORDER_FOCUS, BORDER_SOFT, FONT_BODY, FONT_CAPTION, FONT_CARD_TITLE,
    FONT_MONO_BODY, FONT_MONO_META, FONT_PAGE_TITLE, FONT_UI_SM, INDIGO_BORDER, INDIGO_META,
    INDIGO_WASH, INK, INK_2, INK_DISABLED, INK_MUTED, MONO_FONT, OK, OK_BORDER, OK_META, OK_SOFT,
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
            h_flex()
                .flex_1()
                .min_w(px(240.))
                .items_center()
                .gap(px(10.))
                .child(ghost_btn(
                    "tr-back",
                    "返回阅读",
                    Some(IconName::ArrowLeft),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.active_view = ActiveView::Conversations;
                        cx.notify();
                    }),
                ))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(FONT_PAGE_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK))
                                .truncate()
                                .child(format!("带到其他 Agent 继续 · {}", sess.title)),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(INK_MUTED))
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
                .child(Tab::new().label("导入原生会话"))
                .child(Tab::new().label("精选续聊交接稿"))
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
                .px(px(18.))
                .py(px(14.))
                .pb(px(24.))
                .gap(px(12.))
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
    let text_events: Vec<_> = detail
        .events
        .iter()
        .filter(|e| matches!(e.role.as_str(), "user" | "assistant" | "summary"))
        .collect();

    let agents_meta = [
        ("codex", "Codex CLI", "原生历史导入 · 支持 resume", "native"),
        ("claude", "Claude Code", "原生历史导入 · 支持 --resume", "native"),
        ("opencode", "OpenCode", "本地数据库备份后导入", "native"),
        ("dsh", "DeepSeek Harness", "本地压缩归档导入", "native"),
        ("antigravity", "Antigravity", "便携转写导入（实验性）", "experimental"),
        ("zcode", "ZCode", "未检测到本地应用", "unavailable"),
    ];

    let cols = if compact { 2 } else { 3 };
    let mut grid = div().w_full().flex().flex_col().gap(px(9.));
    let mut row = h_flex().w_full().gap(px(9.));
    for (idx, (id, label, desc, support)) in agents_meta.iter().enumerate() {
        let detected = app
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == *id)
            .map(|a| a.detected)
            .unwrap_or(*support != "unavailable");
        let disabled = !detected;
        let selected = app.transfer_target_agent == *id;
        let target_id = (*id).to_string();

        let mut card_top = h_flex().items_center().justify_between().gap(px(6.)).child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if disabled { INK_DISABLED } else { INK }))
                .child(*label),
        );
        if *support == "experimental" {
            card_top = card_top.child(pill("实验", PillTone::Ochre));
        } else if disabled {
            card_top = card_top.child(pill("未检测", PillTone::Neutral));
        }

        let card = div()
            .id(SharedString::from(format!("tr-dest-{id}")))
            .flex_1()
            .min_w(px(160.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(if selected {
                BORDER_FOCUS
            } else if disabled {
                BORDER_SOFT
            } else {
                BORDER
            }))
            .bg(rgb(if selected {
                INDIGO_WASH
            } else if disabled {
                BG_WELL
            } else {
                BG_CARD
            }))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(card_top)
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(if selected {
                        INDIGO_META
                    } else if disabled {
                        INK_DISABLED
                    } else {
                        INK_MUTED
                    }))
                    .child(if disabled {
                        "未检测到本地安装，请先安装或改用交接稿"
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
                        s.bg(rgb(BG_SOFT)).border_color(rgb(INDIGO_BORDER))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.transfer_target_agent = target_id.clone();
                    this.transfer_receipt = None;
                    cx.notify();
                }))
        };

        row = row.child(card);
        if (idx + 1) % cols == 0 || idx + 1 == agents_meta.len() {
            grid = grid.child(row);
            row = h_flex().w_full().gap(px(9.));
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

    let target_bar = card_surface().child(
        h_flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .flex_wrap()
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(220.))
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(INK))
                            .flex_shrink_0()
                            .child("目标项目目录"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(rgb(BG_WELL))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(INK_2))
                            .truncate()
                            .child(target_dir),
                    ),
            )
            .child(action_btn(
                "btn-do-native-import",
                if app.is_migrating {
                    format!("正在迁移到 {target_label}…")
                } else {
                    format!("执行原生迁移至 {target_label}")
                },
                BtnKind::Primary,
                Some(IconName::ArrowRightLeft),
                false,
                app.is_migrating || text_events.is_empty(),
                cx.listener(|this, _, _, cx| {
                    this.execute_native_migration(cx);
                }),
            )),
    );

    let mut content = v_flex()
        .gap(px(12.))
        .child(grid)
        .child(target_bar)
        .child(notice_banner(
            IconName::ShieldCheck,
            PillTone::Accent,
            "安全承诺：迁移前会自动脱敏密钥（Bearer / sk- / api_key / 密码），若目标文件已存在则先备份至 ~/.memory-recall/backups/；重复执行自动复用已有会话。",
        ));

    if let Some(ref receipt) = app.transfer_receipt {
        let cmd_copy = receipt.resume_command.clone();
        let backup_desc = receipt
            .backup_path
            .as_deref()
            .unwrap_or("（目标为新文件，无需覆盖备份）");
        let mut r_box = v_flex()
            .p(px(14.))
            .rounded(px(12.))
            .bg(rgb(OK_SOFT))
            .border_1()
            .border_color(rgb(OK_BORDER))
            .gap(px(8.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(Icon::new(IconName::CircleCheck).small().text_color(rgb(OK)))
                    .child(
                        div()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(OK))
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
                    .text_color(rgb(OK_META))
                    .child(format!(
                        "写入 {} 条脱敏正文 · 已脱敏 {} 处敏感信息 · 备份：{backup_desc}",
                        receipt.events_written, receipt.secrets_redacted
                    )),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(OK_META))
                    .child(format!("目标路径：{}", receipt.target_path)),
            );

        if !receipt.warnings.is_empty() {
            r_box = r_box.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(OK_META))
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
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .bg(rgb(BG_CARD))
                            .border_1()
                            .border_color(rgb(OK_BORDER))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_BODY))
                            .text_color(rgb(INK))
                            .child(receipt.resume_command.clone()),
                    )
                    .child(action_btn(
                        "btn-copy-resume",
                        "复制恢复命令",
                        BtnKind::Ok,
                        Some(IconName::Copy),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                            this.show_toast("已复制恢复命令到剪贴板", cx);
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
                .bg(rgb(if is_user { INDIGO_WASH } else { BG_SOFT }))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if is_user { INDIGO_META } else { INK_MUTED }))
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
                        .text_color(rgb(INK))
                        .child(memory_core::redact_secrets(&ev.content)),
                ),
        );
    }

    content.child(
        card_surface()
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
                            .text_color(rgb(INK))
                            .child(format!("核对将写入的正文（{} 条）", text_events.len())),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(INK_MUTED))
                            .child("仅迁移用户与助手正文，不含工具调用与附件；敏感凭据已预览掩码。"),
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
        .filter(|e| matches!(e.role.as_str(), "user" | "assistant" | "summary"))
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

    let mut checklist = v_flex().gap(px(7.));
    for (idx, ev) in text_events.iter().enumerate() {
        let ev_id = ev.id;
        let checked = app.transfer_picked_events.contains(&ev_id);
        let who = if ev.role == "user" { "我" } else { "助手" };
        checklist = checklist.child(
            div()
                .id(SharedString::from(format!("draft-ev-{ev_id}")))
                .p(px(10.))
                .rounded(px(8.))
                .bg(rgb(if checked { INDIGO_WASH } else { BG_SOFT }))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(if checked { 0xe0e7ff } else { BG_HOVER })))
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
                                .text_color(rgb(if checked { INDIGO_META } else { INK_2 }))
                                .child(memory_core::truncate_chars(&ev.content, 200)),
                        ),
                ),
        );
    }

    let left = card_surface()
        .flex_1()
        .min_w(px(260.))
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
                        .child(format!("勾选要带走的轮次（{picked_count}/{}）", text_events.len())),
                )
                .child(
                    h_flex()
                        .gap(px(6.))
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
                        .text_color(rgb(INK_2))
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
                .gap(px(14.))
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
                        this.onboarding_transferred = true;
                        this.show_toast("已复制精选续聊交接稿（已自动脱敏）", cx);
                        cx.notify();
                    }),
                )),
        );

    if compact {
        v_flex().w_full().gap(px(14.)).child(left).child(right)
    } else {
        h_flex().w_full().items_start().gap(px(14.)).child(left).child(right)
    }
}
