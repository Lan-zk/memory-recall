//! View 4: Agent Connect Center — action-first, single Capability Matrix card.
//!
//! Crafted in `/impeccable` Operate mode: zero numbered doc headings, zero explanatory
//! paragraphs, zero 4-pill clutter per agent row, inline diff disclosed on demand.

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::ConnectScope;

use crate::app::MemoryRecallApp;
use crate::state::{agent_has_broken_wiring, build_batch_connect_plan, is_agent_wired};
use crate::theme::{
    action_btn, card_surface, empty_state_card, icon_action_btn, notice_banner, pal, pill,
    pill_with_icon, spinner_action_btn, status_dot, BtnKind, PillTone, FONT_CAPTION,
    FONT_CARD_TITLE, FONT_MONO_BODY, FONT_MONO_META, FONT_PAGE_TITLE, FONT_UI_SM, MONO_FONT,
    SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_CARD, SPACE_GROUP, SPACE_INLINE, SPACE_PAGE,
    SPACE_PAGE_COMPACT, SPACE_SECTION, SPACE_WELL,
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
        .filter(|a| is_agent_wired(a))
        .count();
    let all_connected = detected > 0 && connected == detected;
    let batch_plan = build_batch_connect_plan(&app.snapshot.connect_agents);
    let batch_pending = batch_plan.items.len();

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
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_PAGE_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child(t!("connect.title").into_owned()),
                )
                .child(pill(
                    t!(
                        "connect.wired_badge",
                        connected = connected,
                        detected = detected
                    )
                    .into_owned(),
                    if all_connected {
                        PillTone::Ok
                    } else {
                        PillTone::Accent
                    },
                )),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_shrink_0()
                .child(action_btn(
                    "cn-hdr-redetect",
                    t!("connect.redetect").into_owned(),
                    BtnKind::Ghost,
                    Some(IconName::RefreshCw),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.reload_snapshot(cx);
                        this.refresh_connect_preview(cx);
                        this.show_toast(t!("connect.refreshed_toast").into_owned(), cx);
                    }),
                ))
                .child(spinner_action_btn(
                    "cn-hdr-batch",
                    if app.connect_batch_running {
                        t!("connect.batch_running").into_owned()
                    } else if batch_pending > 0 {
                        t!("connect.batch_btn", count = batch_pending).into_owned()
                    } else {
                        t!("connect.batch_all_done").into_owned()
                    },
                    if batch_pending > 0 {
                        BtnKind::Primary
                    } else {
                        BtnKind::Secondary
                    },
                    Some(if batch_pending > 0 {
                        IconName::ShieldCheck
                    } else {
                        IconName::Check
                    }),
                    true,
                    app.connect_batch_running,
                    app.connect_batch_running || batch_pending == 0,
                    cx.listener(|this, _, _, cx| {
                        this.open_batch_connect_modal(cx);
                    }),
                )),
        );

    let list_w = if compact { px(196.) } else { px(224.) };
    let mut agent_list = v_flex()
        .id("connect-list-scroll")
        .w(list_w)
        .min_w(px(188.))
        .h_full()
        .min_h_0()
        .flex_shrink_0()
        .bg(rgb(pal().bg_list_col))
        .border_r_1()
        .border_color(rgb(pal().border))
        .p(px(SPACE_2))
        .gap(px(SPACE_1))
        .overflow_y_scrollbar();

    let mut sorted_agents: Vec<&memory_core::AgentConnectStatus> =
        app.snapshot.connect_agents.iter().collect();
    sorted_agents.sort_by_key(|a| {
        if a.detected && (a.mcp_supported || a.hook_supported) {
            0
        } else if a.detected {
            1
        } else {
            2
        }
    });

    for ag in sorted_agents {
        let aid = ag.agent.clone();
        let active = app.connect_agent_id == ag.agent;
        let is_capture_only = !ag.mcp_supported && !ag.hook_supported;
        let broken = agent_has_broken_wiring(ag);
        let wired_ok = is_agent_wired(ag);
        let mcp_ok = ag.mcp_configured && ag.mcp_binary_valid;
        let hook_ok = ag.hook_supported
            && ag.hook_enabled
            && ag.hook_binary_valid
            && ag.hook_prereq_warning.is_none();
        let dot_color = if !ag.detected {
            pal().dot_idle
        } else if broken {
            pal().ochre
        } else if wired_ok {
            pal().ok_dot
        } else if is_capture_only {
            pal().teal
        } else {
            pal().star_gold
        };

        let summary = if !ag.detected {
            t!("connect.not_installed").into_owned()
        } else if broken {
            t!("connect.status_broken").into_owned()
        } else if is_capture_only {
            t!("connect.local_capture_only").into_owned()
        } else {
            let mut caps = Vec::new();
            if mcp_ok {
                caps.push("MCP".to_string());
            }
            if ag.skill_installed {
                caps.push("Skill".to_string());
            }
            if hook_ok {
                caps.push(if ag.agent == "trae_cn" {
                    t!("connect.capture_hook_short").into_owned()
                } else {
                    "Hooks".to_string()
                });
            }
            if caps.is_empty() {
                t!("connect.needs_setup").into_owned()
            } else {
                caps.join(" · ")
            }
        };

        agent_list = agent_list.child(
            div()
                .id(SharedString::from(format!("cn-row-{aid}")))
                .w_full()
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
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
                    this.connect_agent_id = aid.clone();
                    this.connect_ping = None;
                    this.refresh_connect_preview(cx);
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(status_dot(dot_color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(rgb(if !ag.detected {
                                    pal().ink_disabled
                                } else {
                                    pal().ink
                                }))
                                .child(ag.display_name.clone()),
                        )
                        .when(active, |el| {
                            el.child(
                                Icon::new(IconName::ChevronRight)
                                    .xsmall()
                                    .text_color(rgb(pal().indigo_active)),
                            )
                        }),
                )
                .child(
                    div()
                        .pl(px(SPACE_4))
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(if !ag.detected {
                            pal().ink_disabled
                        } else {
                            pal().ink_muted
                        }))
                        .child(summary),
                ),
        );
    }

    let detail = render_connect_detail(app, compact, cx);

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .bg(rgb(pal().bg_canvas))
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
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let page_pad = if compact { SPACE_PAGE_COMPACT } else { SPACE_PAGE };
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
                t!("connect.empty_title").into_owned(),
                t!("connect.empty_desc").into_owned(),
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
            .p(px(24.))
            .overflow_y_scrollbar()
            .child(empty_state_card(
                IconName::Plug,
                t!("connect.agent_missing", name = ag.display_name.as_str()).into_owned(),
                ag.config_path.clone(),
                Some(
                    action_btn(
                        "cn-redetect",
                        t!("connect.redetect").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::RefreshCw),
                        false,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.reload_snapshot(cx);
                            this.show_toast(t!("connect.refreshed_toast").into_owned(), cx);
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

    let preview_opt = app
        .connect_preview
        .as_ref()
        .filter(|p| p.agent == ag.agent && p.scope == app.connect_scope);
    let manual_text = preview_opt
        .and_then(|p| p.preview.as_ref().ok())
        .map(|cfg| cfg.proposed_content.clone())
        .unwrap_or_default();
    let preview_error = preview_opt.and_then(|p| p.preview.as_ref().err()).cloned();

    let aid_apply = agent_id.clone();
    let aid_skill = agent_id.clone();
    let aid_hook = agent_id.clone();
    let aid_repair = agent_id.clone();
    let copy_cfg = manual_text.clone();
    let mcp_supported = ag.mcp_supported;
    let mcp_connected = ag.mcp_configured;
    let mcp_healthy = ag.mcp_configured && ag.mcp_binary_valid;
    let skill_supported = ag.skill_supported;
    let skill_installed = ag.skill_installed;
    let hook_supported = ag.hook_supported;
    let hook_enabled = ag.hook_enabled;
    let hook_healthy =
        ag.hook_enabled && ag.hook_binary_valid && ag.hook_prereq_warning.is_none();
    let broken = agent_has_broken_wiring(ag);
    let wired_ok = is_agent_wired(ag);
    let is_trae = ag.agent == "trae_cn";

    let repair_banner = if broken {
        let mut issues = Vec::new();
        if ag.mcp_configured && !ag.mcp_binary_valid {
            issues.push(
                t!(
                    "connect.warn_mcp_missing",
                    path = ag.mcp_binary_path.as_deref().unwrap_or("mrecall")
                )
                .into_owned(),
            );
        }
        if ag.hook_enabled && !ag.hook_binary_valid {
            issues.push(
                t!(
                    "connect.warn_hook_missing",
                    path = ag.hook_binary_path.as_deref().unwrap_or("mrecall")
                )
                .into_owned(),
            );
        }
        if let Some(ref warn) = ag.hook_prereq_warning {
            if warn == "codex_hooks_feature_disabled" {
                issues.push(t!("connect.warn_codex_hooks_disabled").into_owned());
            } else {
                issues.push(warn.clone());
            }
        }
        let msg = issues.join(" · ");
        Some(
            notice_banner(IconName::TriangleAlert, PillTone::Ochre, msg)
                .items_center()
                .child(spinner_action_btn(
                    "btn-cn-repair",
                    if app.connect_applying {
                        t!("connect.repairing").into_owned()
                    } else {
                        t!("connect.repair_btn").into_owned()
                    },
                    BtnKind::Ochre,
                    Some(IconName::RefreshCw),
                    true,
                    app.connect_applying,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.repair_agent_connection(aid_repair.clone(), cx);
                    }),
                )),
        )
    } else {
        None
    };

    let ping_ok_pill = app.connect_ping.as_ref().filter(|p| p.ok).map(|p| {
        pill_with_icon(
            IconName::CircleCheck,
            format!("{}ms", p.latency_ms),
            PillTone::Ok,
        )
    });

    let status_label = if broken {
        t!("connect.status_broken")
    } else if mcp_supported {
        if mcp_healthy {
            t!("connect.status_connected")
        } else if wired_ok {
            t!("connect.status_partial")
        } else {
            t!("connect.status_pending")
        }
    } else if is_trae {
        if hook_healthy {
            t!("connect.status_hook_active")
        } else {
            t!("connect.status_hook_pending")
        }
    } else {
        t!("connect.local_capture_only")
    }
    .into_owned();
    let status_dot_col = if broken {
        pal().ochre
    } else if mcp_supported {
        if mcp_healthy || wired_ok {
            pal().ok_dot
        } else {
            pal().star_gold
        }
    } else if is_trae {
        if hook_healthy { pal().ok_dot } else { pal().star_gold }
    } else {
        pal().teal
    };

    // Action-first top bar
    let mut top_bar = h_flex()
        .w_full()
        .items_start()
        .justify_between()
        .gap(px(SPACE_4))
        .flex_wrap()
        .child(
            v_flex()
                .flex_1()
                .min_w(px(220.))
                .gap(px(SPACE_GROUP))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_PAGE_TITLE))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child(ag.display_name.clone()),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(if broken {
                                    pal().ochre
                                } else if !broken && wired_ok {
                                    pal().ok
                                } else {
                                    pal().ink_muted
                                }))
                                .child(status_dot(status_dot_col))
                                .child(status_label),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(ag.config_path.clone()),
                ),
        );
    if mcp_supported {
        top_bar = top_bar.child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .flex_shrink_0()
                .child(spinner_action_btn(
                    "btn-cn-apply-mcp",
                    if app.connect_applying {
                        t!("connect.writing").into_owned()
                    } else if mcp_connected {
                        t!("connect.rewrite_cfg").into_owned()
                    } else {
                        t!("connect.write_cfg").into_owned()
                    },
                    BtnKind::Primary,
                    Some(if mcp_connected {
                        IconName::Check
                    } else {
                        IconName::ShieldCheck
                    }),
                    false,
                    app.connect_applying,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.apply_mcp_config(aid_apply.clone(), cx);
                    }),
                ))
                .child(spinner_action_btn(
                    "btn-cn-test-mcp",
                    if app.connect_pinging {
                        t!("connect.testing").into_owned()
                    } else {
                        t!("connect.test_conn").into_owned()
                    },
                    BtnKind::Secondary,
                    Some(IconName::Activity),
                    false,
                    app.connect_pinging,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.test_mcp_connection(cx);
                    }),
                ))
                .when_some(ping_ok_pill, |el, p| el.child(p))
                .child(icon_action_btn(
                    "btn-cn-copy-cfg",
                    t!("connect.copy_cfg").into_owned(),
                    IconName::Copy,
                    BtnKind::Secondary,
                    copy_cfg.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_cfg.clone()));
                        this.show_toast(t!("connect.copied_cfg").into_owned(), cx);
                    }),
                )),
        );
    }

    // Optional inline diff panel inside MCP row
    let diff_panel = if app.connect_diff_open {
        let mut diff_view = v_flex()
            .id("connect-diff-scroll")
            .w_full()
            .p(px(SPACE_WELL))
            .rounded(px(8.))
            .bg(rgb(pal().bg_well))
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_BODY))
            .line_height(px(18.))
            .overflow_x_scrollbar();

        match preview_opt {
            Some(p) => match &p.preview {
                Ok(cfg) => {
                    if cfg.unified_diff.trim().is_empty() {
                        diff_view = diff_view.child(
                            div()
                                .text_color(rgb(pal().ink_muted))
                                .child(t!("connect.diff_none").into_owned()),
                        );
                    } else {
                        for line in cfg.unified_diff.lines() {
                            let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
                                (Some(pal().diff_add_bg), pal().diff_add_fg)
                            } else if line.starts_with('-') && !line.starts_with("---") {
                                (Some(pal().diff_rem_bg), pal().diff_rem_fg)
                            } else {
                                (None, pal().ink_2)
                            };
                            let mut line_el = div()
                                .px(px(SPACE_2))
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
                            .text_color(rgb(pal().diff_rem_fg))
                            .child(t!("connect.diff_error", error = err.as_str()).into_owned()),
                    );
                }
            },
            None => {
                // Shimmer skeleton while diff preview loads
                diff_view = diff_view
                    .gap(px(8.))
                    .child(Skeleton::new().h(px(12.)).w(relative(0.45)).rounded(px(4.)))
                    .child(Skeleton::new().h(px(12.)).w(relative(0.82)).rounded(px(4.)))
                    .child(Skeleton::new().h(px(12.)).w(relative(0.68)).rounded(px(4.)))
                    .child(Skeleton::new().h(px(12.)).w(relative(0.55)).rounded(px(4.)));
            }
        }
        Some(div().pt(px(SPACE_3)).child(diff_view))
    } else {
        None
    };

    // Single clean Capability Matrix Card with hairline separators
    let matrix_card = card_surface()
        .p(px(0.))
        .overflow_hidden()
        // Row 1: MCP 服务
        .child(
            v_flex()
                .w_full()
                .p(px(SPACE_CARD))
                .border_b_1()
                .border_color(rgb(pal().border_soft))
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
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal().ink))
                                        .child(t!("connect.mcp_title").into_owned()),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(if mcp_supported && mcp_connected && !ag.mcp_binary_valid {
                                            pal().ochre
                                        } else if mcp_supported && mcp_healthy {
                                            pal().ok
                                        } else {
                                            pal().ink_muted
                                        }))
                                        .child(if !mcp_supported {
                                            if is_trae {
                                                t!("connect.mcp_trae_note").into_owned()
                                            } else {
                                                t!("connect.mcp_capture_note").into_owned()
                                            }
                                        } else if mcp_connected && !ag.mcp_binary_valid {
                                            t!("connect.status_broken").into_owned()
                                        } else if mcp_healthy {
                                            t!("connect.mcp_written").into_owned()
                                        } else {
                                            t!("connect.mcp_unconfigured").into_owned()
                                        }),
                                ),
                        )
                        .when(mcp_supported, |el| {
                            el.child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .flex_wrap()
                                    .child(
                                        TabBar::new("connect-scope-tabs")
                                            .segmented()
                                            .selected_index(scope_idx)
                                            .child(Tab::new().label(t!("connect.scope_project").into_owned()))
                                            .child(Tab::new().label(t!("connect.scope_all").into_owned()))
                                            .on_click(cx.listener(|this, idx: &usize, _, cx| {
                                                this.connect_scope = if *idx == 0 {
                                                    ConnectScope::ProjectScoped
                                                } else {
                                                    ConnectScope::FullArchive
                                                };
                                                this.refresh_connect_preview(cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(action_btn(
                                        "btn-cn-toggle-diff",
                                        if app.connect_diff_open {
                                            t!("connect.hide_diff").into_owned()
                                        } else {
                                            t!("connect.show_diff").into_owned()
                                        },
                                        BtnKind::Ghost,
                                        Some(if app.connect_diff_open {
                                            IconName::ChevronUp
                                        } else {
                                            IconName::Code
                                        }),
                                        true,
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.connect_diff_open = !this.connect_diff_open;
                                            if this.connect_diff_open && this.connect_preview.is_none()
                                            {
                                                this.refresh_connect_preview(cx);
                                            }
                                            cx.notify();
                                        }),
                                    )),
                            )
                        }),
                )
                .when_some(mcp_supported.then_some(diff_panel).flatten(), |el, panel| {
                    el.child(panel)
                }),
        )
        // Row 2: CLI Skill
        .child(
            h_flex()
                .w_full()
                .p(px(SPACE_CARD))
                .border_b_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if skill_supported {
                                    pal().ink
                                } else {
                                    pal().ink_disabled
                                }))
                                .child("CLI Skill"),
                        )
                        .when(skill_supported, |el| {
                            el.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(pal().ink_muted))
                                    .child("memory-recall"),
                            )
                        }),
                )
                .child(if skill_supported {
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_3))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(if skill_installed { pal().ok } else { pal().ink_muted }))
                                .child(if skill_installed {
                                    t!("connect.installed").into_owned()
                                } else {
                                    t!("connect.not_installed_skill").into_owned()
                                }),
                        )
                        .child(action_btn(
                            "btn-cn-install-skill",
                            if skill_installed {
                                t!("connect.update").into_owned()
                            } else {
                                t!("connect.install").into_owned()
                            },
                            BtnKind::Secondary,
                            Some(if skill_installed {
                                IconName::RefreshCw
                            } else {
                                IconName::Download
                            }),
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.install_agent_skill(aid_skill.clone(), cx);
                            }),
                        ))
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("connect.unsupported").into_owned())
                        .into_any_element()
                }),
        )
        // Row 3: 会话 Hooks
        .child(
            h_flex()
                .w_full()
                .p(px(SPACE_CARD))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if hook_supported { pal().ink } else { pal().ink_disabled }))
                        .child(if is_trae {
                            t!("connect.capture_hooks").into_owned()
                        } else {
                            t!("connect.session_hooks").into_owned()
                        }),
                )
                .child(if hook_supported {
                    Switch::new("sw-cn-hooks")
                        .checked(hook_enabled)
                        .disabled(false)
                        .color(Hsla::from(rgb(pal().ok_switch)))
                        .accessibility_label(t!("connect.session_hooks").into_owned())
                        .on_change(cx.listener(move |this, val: &bool, _, cx| {
                            this.toggle_agent_hook(aid_hook.clone(), *val, cx);
                        }))
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("connect.unsupported").into_owned())
                        .into_any_element()
                }),
        );

    let mut content = v_flex()
        .id("connect-detail-scroll")
        .flex_1()
        .min_w_0()
        .min_h_0()
        .p(px(page_pad))
        .gap(px(SPACE_SECTION))
        .overflow_y_scrollbar()
        .child(top_bar)
        .when_some(repair_banner, |el, b| el.child(b))
        .child(matrix_card)
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(
                    Icon::new(IconName::ShieldCheck)
                        .xsmall()
                        .text_color(rgb(pal().ink_muted)),
                )
                .child(t!("connect.backup_note").into_owned()),
        );

    if let Some(ref ping) = app.connect_ping {
        if !ping.ok {
            let err_text = ping
                .error
                .as_deref()
                .map(str::to_string)
                .unwrap_or_else(|| t!("connect.ping_timeout").into_owned());
            content = content.child(notice_banner(
                IconName::TriangleAlert,
                PillTone::Ochre,
                t!("connect.ping_failed", error = err_text.as_str()).into_owned(),
            ));
        }
    }
    if let Some(err) = preview_error {
        content = content.child(notice_banner(
            IconName::CircleX,
            PillTone::Rose,
            t!("connect.preview_failed", error = err.as_str()).into_owned(),
        ));
    }

    content.into_any_element()
}
