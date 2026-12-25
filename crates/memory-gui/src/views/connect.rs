//! View 4: Agent Connect Center — 1-click MCP config diff/backup/apply, Skill install, Hooks.

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Disableable};
use gpui_kit::*;

use memory_core::ConnectScope;

use crate::app::MemoryRecallApp;
use crate::theme::{
    action_btn, card_surface, empty_state_card, notice_banner, pill, pill_with_icon, BtnKind,
    PillTone, BG_CARD, BG_HOVER, BG_LIST_COL, BG_SOFT, BG_WELL, BORDER, BORDER_SELECTED,
    DIFF_ADD_BG, DIFF_ADD_FG, DIFF_REM_BG, DIFF_REM_FG, FONT_CAPTION, FONT_CARD_TITLE,
    FONT_MONO_BODY, FONT_MONO_META, FONT_PAGE_TITLE, INK, INK_2, INK_DISABLED, INK_MUTED,
    MONO_FONT, OK_SWITCH,
};

pub fn render_connect_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let detected = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected)
        .count();
    let connected = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected && a.mcp_configured)
        .count();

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
                .min_w(px(220.))
                .child(
                    div()
                        .text_size(px(FONT_PAGE_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                        .child("Agent 接入中心"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(INK_MUTED))
                        .child("一次配置，让本机各 Coding Agent 自动共享项目记忆与跨会话回忆"),
                ),
        )
        .child(pill(
            format!("已接入 {connected} / {detected} 个已检测 Agent"),
            PillTone::Accent,
        ));

    let list_w = if compact { px(214.) } else { px(280.) };
    let mut agent_list = v_flex()
        .id("connect-list-scroll")
        .w(list_w)
        .min_w(px(212.))
        .h_full()
        .min_h_0()
        .flex_shrink_0()
        .bg(rgb(BG_LIST_COL))
        .border_r_1()
        .border_color(rgb(BORDER))
        .p(px(10.))
        .gap(px(7.))
        .overflow_y_scrollbar();

    for ag in &app.snapshot.connect_agents {
        let aid = ag.agent.clone();
        let active = app.connect_agent_id == ag.agent;
        let status_pill = if !ag.detected {
            pill("未检测", PillTone::Neutral)
        } else if ag.mcp_configured {
            pill("MCP 已连", PillTone::Ok)
        } else {
            pill("待接入", PillTone::Ochre)
        };

        let mut mini_pills = h_flex().gap(px(4.)).flex_wrap();
        mini_pills = mini_pills
            .child(pill(
                if ag.detected { "历史 ✓" } else { "历史 —" },
                if ag.detected {
                    PillTone::Ok
                } else {
                    PillTone::Neutral
                },
            ))
            .child(pill(
                if ag.mcp_configured { "MCP ✓" } else { "MCP —" },
                if ag.mcp_configured {
                    PillTone::Ok
                } else {
                    PillTone::Neutral
                },
            ))
            .child(pill(
                if ag.skill_installed {
                    "Skill ✓"
                } else {
                    "Skill —"
                },
                if ag.skill_installed {
                    PillTone::Ok
                } else {
                    PillTone::Neutral
                },
            ));
        if ag.hook_supported {
            mini_pills = mini_pills.child(pill(
                if ag.hook_enabled {
                    "Hooks ✓"
                } else {
                    "Hooks —"
                },
                if ag.hook_enabled {
                    PillTone::Ok
                } else {
                    PillTone::Neutral
                },
            ));
        }

        agent_list = agent_list.child(
            div()
                .id(SharedString::from(format!("cn-row-{aid}")))
                .w_full()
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
                .gap(px(6.))
                .cursor_pointer()
                .hover(move |s| {
                    if active {
                        s
                    } else {
                        s.bg(rgb(BG_HOVER))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.connect_agent_id = aid.clone();
                    this.connect_ping = None;
                    this.refresh_connect_preview(cx);
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK))
                                .child(ag.display_name.clone()),
                        )
                        .child(status_pill),
                )
                .child(mini_pills),
        );
    }

    let detail = render_connect_detail(app, cx);

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(header)
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(agent_list)
                .child(detail),
        )
}

fn render_connect_detail(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let Some(ag) = app
        .snapshot
        .connect_agents
        .iter()
        .find(|a| a.agent == app.connect_agent_id)
        .or_else(|| app.snapshot.connect_agents.first())
    else {
        return v_flex()
            .flex_1()
            .p(px(24.))
            .child(empty_state_card(
                IconName::Plug,
                "未发现任何 Agent 配置",
                "点击重新检测刷新本机安装状态。",
                None,
            ))
            .into_any_element();
    };

    if !ag.detected {
        return v_flex()
            .id("connect-detail-scroll")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p(px(18.))
            .overflow_y_scrollbar()
            .child(empty_state_card(
                IconName::Plug,
                format!("未检测到本机 {}", ag.display_name),
                format!(
                    "预期配置文件路径 {} 不存在。安装并产生至少一次对话后，点击下方重新检测即可一键接入。",
                    ag.config_path
                ),
                Some(
                    action_btn(
                        "cn-redetect",
                        "重新检测",
                        BtnKind::Secondary,
                        Some(IconName::RefreshCw),
                        false,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.reload_snapshot(cx);
                            this.show_toast("已重新检测本机 Agent 安装状态", cx);
                        }),
                    )
                    .into_any_element(),
                ),
            ))
            .into_any_element();
    }

    let agent_id = ag.agent.clone();
    let scope_idx = match app.connect_scope {
        ConnectScope::ProjectScoped => 0,
        ConnectScope::FullArchive => 1,
    };

    let mut diff_view = v_flex()
        .id("connect-diff-scroll")
        .w_full()
        .p(px(10.))
        .rounded(px(8.))
        .bg(rgb(BG_WELL))
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_BODY))
        .line_height(px(18.))
        .overflow_x_scrollbar();

    let preview_opt = app
        .connect_preview
        .as_ref()
        .filter(|p| p.agent == ag.agent && p.scope == app.connect_scope);
    let manual_text = match preview_opt {
        Some(p) => match &p.preview {
            Ok(cfg) => cfg.proposed_content.clone(),
            Err(_) => String::new(),
        },
        None => String::new(),
    };

    match preview_opt {
        Some(p) => match &p.preview {
            Ok(cfg) => {
                if cfg.unified_diff.trim().is_empty() {
                    diff_view = diff_view.child(
                        div()
                            .text_color(rgb(INK_MUTED))
                            .child("当前配置文件已包含相同配置（无新增差异）。"),
                    );
                } else {
                    for line in cfg.unified_diff.lines() {
                        let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
                            (Some(DIFF_ADD_BG), DIFF_ADD_FG)
                        } else if line.starts_with('-') && !line.starts_with("---") {
                            (Some(DIFF_REM_BG), DIFF_REM_FG)
                        } else {
                            (None, INK_2)
                        };
                        let mut line_el = div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(3.))
                            .text_color(rgb(fg))
                            .whitespace_nowrap()
                            .child(line.to_string());
                        if let Some(c) = bg {
                            line_el = line_el.bg(rgb(c));
                        }
                        diff_view = diff_view.child(line_el);
                    }
                }
            }
            Err(err) => {
                diff_view = diff_view.child(
                    div()
                        .text_color(rgb(DIFF_REM_FG))
                        .child(format!("无法生成配置预览：{err}")),
                );
            }
        },
        None => {
            diff_view = diff_view.child(
                div()
                    .text_color(rgb(INK_MUTED))
                    .child("正在读取现有配置并生成差异预览…"),
            );
        }
    }

    let aid_apply = agent_id.clone();
    let aid_skill = agent_id.clone();
    let aid_hook = agent_id.clone();
    let copy_cfg = manual_text.clone();
    let mcp_connected = ag.mcp_configured;
    let skill_installed = ag.skill_installed;
    let hook_supported = ag.hook_supported;
    let hook_enabled = ag.hook_enabled;

    let mut mcp_card = card_surface()
        .gap(px(10.))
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
                        .child("1. 配置 MCP 服务（首选）"),
                )
                .child(
                    TabBar::new("connect-scope-tabs")
                        .segmented()
                        .selected_index(scope_idx)
                        .child(Tab::new().label("项目级（推荐）"))
                        .child(Tab::new().label("全库跨项目"))
                        .on_click(cx.listener(|this, idx: &usize, _, cx| {
                            this.connect_scope = if *idx == 0 {
                                ConnectScope::ProjectScoped
                            } else {
                                ConnectScope::FullArchive
                            };
                            this.refresh_connect_preview(cx);
                            cx.notify();
                        })),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(INK_MUTED))
                .child("目标文件：")
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(INK_2))
                        .child(ag.config_path.clone()),
                ),
        )
        .child(diff_view)
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .child(action_btn(
                    "btn-cn-apply-mcp",
                    if mcp_connected {
                        "已接入（备份并重新写入）"
                    } else {
                        "备份并一键写入配置"
                    },
                    if mcp_connected {
                        BtnKind::Ok
                    } else {
                        BtnKind::Primary
                    },
                    Some(if mcp_connected {
                        IconName::Check
                    } else {
                        IconName::ShieldCheck
                    }),
                    false,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.apply_mcp_config(aid_apply.clone(), cx);
                    }),
                ))
                .child(action_btn(
                    "btn-cn-test-mcp",
                    "测试 MCP 连通性",
                    BtnKind::Secondary,
                    Some(IconName::Activity),
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.test_mcp_connection(cx);
                    }),
                ))
                .child(action_btn(
                    "btn-cn-copy-cfg",
                    "复制手动配置",
                    BtnKind::Ghost,
                    Some(IconName::Copy),
                    true,
                    copy_cfg.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_cfg.clone()));
                        this.show_toast("已复制完整配置片段到剪贴板", cx);
                    }),
                )),
        );

    if let Some(ref ping) = app.connect_ping {
        let banner = if ping.ok {
            notice_banner(
                IconName::CircleCheck,
                PillTone::Ok,
                format!(
                    "连通正常：{} {} 响应耗时 {}ms",
                    ping.server_name.as_deref().unwrap_or("memory-recall"),
                    ping.server_version.as_deref().unwrap_or(""),
                    ping.latency_ms
                ),
            )
        } else {
            notice_banner(
                IconName::TriangleAlert,
                PillTone::Ochre,
                format!(
                    "未检测到运行中的 mrecall MCP 可执行文件：{}。请先安装 `mrecall` 到 PATH 或使用「复制手动配置」。",
                    ping.error.as_deref().unwrap_or("连接超时")
                ),
            )
        };
        mcp_card = mcp_card.child(banner);
    }

    let skill_card = card_surface().child(
        h_flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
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
                            .text_color(rgb(INK))
                            .child("2. 安装 CLI Skill（memory-recall）"),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(INK_MUTED))
                            .child("安装后可在对话里用自然语言触发跨会话回忆、项目记忆沉淀与交接稿生成。"),
                    ),
            )
            .child(action_btn(
                "btn-cn-install-skill",
                if skill_installed {
                    "已安装 Skill（覆盖更新）"
                } else {
                    "安装 CLI Skill"
                },
                if skill_installed {
                    BtnKind::Ok
                } else {
                    BtnKind::Secondary
                },
                Some(if skill_installed {
                    IconName::Check
                } else {
                    IconName::Download
                }),
                false,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.install_agent_skill(aid_skill.clone(), cx);
                }),
            )),
    );

    let hooks_desc = if hook_supported {
        "开启后在会话开场自动装载项目记忆，重复开关不会覆盖你的其他自定义 Hooks。"
    } else {
        "该客户端暂未开放会话 Hooks 接口，请使用上方的 MCP 服务或 CLI Skill。"
    };
    let hooks_card = card_surface().child(
        h_flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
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
                            .text_color(rgb(if hook_supported { INK } else { INK_DISABLED }))
                            .child("3. 会话 Hooks（开场自动带入）"),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(INK_MUTED))
                            .child(hooks_desc),
                    ),
            )
            .child(
                Switch::new("sw-cn-hooks")
                    .checked(hook_enabled)
                    .disabled(!hook_supported)
                    .color(Hsla::from(rgb(OK_SWITCH)))
                    .accessibility_label("配置会话 Hooks")
                    .on_change(cx.listener(move |this, val: &bool, _, cx| {
                        this.toggle_agent_hook(aid_hook.clone(), *val, cx);
                    })),
            ),
    );

    v_flex()
        .id("connect-detail-scroll")
        .flex_1()
        .min_w_0()
        .min_h_0()
        .p(px(18.))
        .pb(px(24.))
        .gap(px(12.))
        .overflow_y_scrollbar()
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
                                .text_size(px(FONT_PAGE_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK))
                                .child(format!("接入 {}", ag.display_name)),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(INK_MUTED))
                                .child("所有自动修改在写入前都会先备份原配置至 ~/.memory-recall/backups/，安全可回滚。"),
                        ),
                )
                .child(if mcp_connected {
                    pill_with_icon(IconName::CircleCheck, "已可用", PillTone::Ok)
                } else {
                    pill_with_icon(IconName::Clock, "尚未连接", PillTone::Ochre)
                }),
        )
        .child(mcp_card)
        .child(skill_card)
        .child(hooks_card)
        .into_any_element()
}
