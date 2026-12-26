//! Modal workbench for Headless CLI Agent Organization (`AI 整理记忆`).
//!
//! Three cohesive phases: Config (live scope & token prediction), Running (4-step progress
//! stepper + elapsed timer + cancel), and Result (actual tokens, brief adoption, cards & obsolete).

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use memory_core::{mask_api_key, OrganizeStage, OrganizeWriteMode};

use crate::app::MemoryRecallApp;
use crate::state::{
    effort_label_zh, format_elapsed_s, organize_step_index, OrganizeModalPhase,
};
use crate::theme::{
    action_btn, agent_short_name, code_well, ease_out_expo, memory_kind_label, memory_kind_tone,
    modal_shadow, mono_pill, notice_banner, pal, pill, pill_with_icon, tonal_well, BtnKind,
    PillTone, FONT_BODY, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT,
    SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6, SPACE_GROUP, SPACE_INLINE, SPACE_SECTION,
    SPACE_WELL,
};

pub fn render_organize_modal(
    app: &MemoryRecallApp,
    vp_h: f32,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let max_modal_h = (vp_h - 44.0).clamp(440.0, 790.0);
    let is_running = app.organize_phase == OrganizeModalPhase::Running;

    let header = h_flex()
        .w_full()
        .flex_shrink_0()
        .px(px(SPACE_6))
        .py(px(SPACE_4))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(
            h_flex()
                .min_w_0()
                .flex_1()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(26.))
                        .rounded(px(7.))
                        .bg(rgb(pal().indigo_soft))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(
                            Icon::new(IconName::Sparkles)
                                .small()
                                .text_color(rgb(pal().indigo_active)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("AI 整理记忆"),
                )
                .child(mono_pill(if app.active_project.is_empty() {
                    "未选择项目".to_string()
                } else {
                    app.active_project.clone()
                })),
        )
        .child(
            div()
                .id("org-close-x")
                .aria_label("关闭")
                .size(px(26.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if is_running {
                        this.cancel_organize(cx);
                    } else {
                        this.close_organize_modal(cx);
                    }
                }))
                .child(Icon::new(IconName::X).small().text_color(rgb(pal().ink_muted))),
        );

    let (body, footer): (AnyElement, AnyElement) = match app.organize_phase {
        OrganizeModalPhase::Config => (
            render_config_body(app, cx).into_any_element(),
            render_config_footer(app, cx).into_any_element(),
        ),
        OrganizeModalPhase::Running => (
            render_running_body(app, cx).into_any_element(),
            render_running_footer(app, cx).into_any_element(),
        ),
        OrganizeModalPhase::Result => (
            render_result_body(app, cx).into_any_element(),
            render_result_footer(app, cx).into_any_element(),
        ),
    };

    div()
        .id("organize-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(pal().bg_backdrop))
        .flex()
        .items_center()
        .justify_center()
        .p(px(SPACE_6))
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            if !is_running {
                this.close_organize_modal(cx);
            }
        }))
        .child(
            v_flex()
                .id("organize-panel")
                .occlude()
                .w(px(700.))
                .max_w_full()
                .max_h(px(max_modal_h))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border))
                .rounded(px(14.))
                .shadow(modal_shadow())
                .overflow_hidden()
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(header)
                .child(
                    v_flex()
                        .id("organize-body-scroll")
                        .flex_1()
                        .min_h_0()
                        .px(px(SPACE_6))
                        .py(px(SPACE_4))
                        .gap(px(SPACE_SECTION))
                        .overflow_y_scrollbar()
                        .child(body),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_shrink_0()
                        .px(px(SPACE_6))
                        .py(px(SPACE_3))
                        .bg(rgb(pal().bg_soft))
                        .border_t_1()
                        .border_color(rgb(pal().border_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .flex_wrap()
                        .child(footer),
                )
                .with_animation(
                    SharedString::from(format!("org-enter-{}", app.organize_open_gen)),
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_expo),
                    |el, delta| el.opacity(0.45 + 0.55 * delta),
                ),
        )
}

fn render_config_body(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let req = &app.organize_req;
    let use_builtin = app.organize_use_builtin;
    let ai_configs = &app.snapshot.config.ai_configs;
    let selected_ai = app
        .snapshot
        .config
        .resolve_ai_config(app.organize_ai_config_id.as_deref());
    let selected_agent = app
        .snapshot
        .cli_agents
        .iter()
        .find(|a| a.id == req.agent_id)
        .or_else(|| app.snapshot.cli_agents.first());

    let engine_row = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(section_label("整理引擎"))
        .child(
            TabBar::new("org-engine-tabs")
                .segmented()
                .selected_index(if use_builtin { 0 } else { 1 })
                .flex_shrink_0()
                .child(Tab::new().label(format!("内置模型 API ({})", ai_configs.len())))
                .child(Tab::new().label("本机 CLI Agent"))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.set_organize_use_builtin(*idx == 0, cx);
                })),
        );

    let engine_section: AnyElement = if use_builtin {
        if ai_configs.is_empty() {
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .gap(px(SPACE_GROUP))
                .child(
                    h_flex()
                        .w_full()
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
                                        .text_size(px(FONT_UI_SM))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal().ink))
                                        .child("尚未配置内置 AI 模型"),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .child("前往设置添加 OpenAI / Claude / Gemini / DeepSeek / Ollama 配置，或通过 JSON 批量导入。"),
                                ),
                        )
                        .child(action_btn(
                            "org-goto-ai-settings-empty",
                            "前往设置配置模型",
                            BtnKind::Primary,
                            Some(IconName::ArrowUpRight),
                            true,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.open_ai_settings_from_organize(window, cx);
                            }),
                        )),
                )
                .into_any_element()
        } else {
            let sel_id = selected_ai.map(|c| c.id.as_str()).unwrap_or("");
            let default_id = app.snapshot.config.default_ai_config().map(|c| c.id.as_str());
            let mut profiles_row = h_flex().w_full().gap(px(SPACE_2)).flex_wrap();
            for item in ai_configs {
                let active = item.id == sel_id;
                let ready = item.config.is_ready();
                let is_def = default_id == Some(item.id.as_str());
                let cid = item.id.clone();
                let masked = mask_api_key(&item.config.api_key);
                let dot_color = if ready { pal().ok_dot } else { pal().ochre };

                let mut sub = format!(
                    "{} · {}",
                    item.config.provider.label(),
                    if item.config.model.trim().is_empty() {
                        "未填模型"
                    } else {
                        item.config.model.trim()
                    }
                );
                if !masked.is_empty() {
                    sub.push_str(&format!(" · {masked}"));
                }

                let btn = div()
                    .id(SharedString::from(format!("org-ai-{}", item.id)))
                    .flex_1()
                    .min_w(px(196.))
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(rgb(if active {
                        pal().indigo
                    } else {
                        pal().border
                    }))
                    .bg(rgb(if active {
                        pal().indigo_wash
                    } else {
                        pal().bg_card
                    }))
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover))
                                .border_color(rgb(pal().border_strong))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_organize_ai_config(cid.clone(), cx);
                    }))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(SPACE_1))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(SPACE_2))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap(px(SPACE_2))
                                            .child(
                                                div()
                                                    .size(px(7.))
                                                    .rounded_full()
                                                    .bg(rgb(dot_color))
                                                    .flex_shrink_0(),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(FONT_UI_SM))
                                                    .font_weight(if active {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(rgb(if active {
                                                        pal().indigo_active
                                                    } else {
                                                        pal().ink
                                                    }))
                                                    .truncate()
                                                    .child(item.name.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(FONT_MONO_META))
                                            .text_color(rgb(if !ready {
                                                pal().ochre
                                            } else if is_def {
                                                pal().ok
                                            } else {
                                                pal().ink_muted
                                            }))
                                            .flex_shrink_0()
                                            .child(if !ready {
                                                "需补填"
                                            } else if is_def {
                                                "默认"
                                            } else {
                                                "就绪"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(pal().ink_muted))
                                    .truncate()
                                    .child(sub),
                            ),
                    );
                profiles_row = profiles_row.child(btn);
            }

            let mut col = v_flex()
                .w_full()
                .gap(px(8.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(section_label("选择内置模型配置（纯 Rust HTTP 直连）"))
                        .child(action_btn(
                            "org-manage-ai-models",
                            "管理模型配置",
                            BtnKind::Ghost,
                            Some(IconName::ArrowUpRight),
                            true,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.open_ai_settings_from_organize(window, cx);
                            }),
                        )),
                )
                .child(profiles_row);

            if let Some(sel) = selected_ai {
                if !sel.config.is_ready() {
                    col = col.child(notice_banner(
                        IconName::TriangleAlert,
                        PillTone::Ochre,
                        format!(
                            "「{}」缺少 API Key、模型或 Endpoint，请点击右上角「管理模型配置」补全后再运行。",
                            sel.name
                        ),
                    ));
                }
            }
            col.into_any_element()
        }
    } else {
        // Local CLI Agent selector pills + Model presets & Effort TabBar
        let mut agent_row = h_flex().w_full().gap(px(SPACE_2)).flex_wrap();
        for ag in &app.snapshot.cli_agents {
            let active = ag.id == req.agent_id;
            let aid = ag.id.clone();
            let avail = ag.available;
            let dot_color = if avail { pal().ok_dot } else { pal().dot_idle };

            let mut btn = div()
                .id(SharedString::from(format!("org-agent-{}", ag.id)))
                .flex_1()
                .min_w(px(138.))
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(9.))
                .border_1()
                .border_color(rgb(if active {
                    pal().indigo
                } else if avail {
                    pal().border
                } else {
                    pal().border_soft
                }))
                .bg(rgb(if active {
                    pal().indigo_wash
                } else if avail {
                    pal().bg_card
                } else {
                    pal().bg_well
                }))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .min_w_0()
                        .child(
                            div()
                                .size(px(7.))
                                .rounded_full()
                                .bg(rgb(dot_color))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(rgb(if !avail {
                                    pal().ink_muted
                                } else if active {
                                    pal().indigo_active
                                } else {
                                    pal().ink
                                }))
                                .truncate()
                                .child(ag.label.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(if avail && active {
                            pal().indigo_active
                        } else {
                            pal().ink_muted
                        }))
                        .flex_shrink_0()
                        .child(if avail { "就绪" } else { "未安装" }),
                );

            if avail {
                btn = btn
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover))
                                .border_color(rgb(pal().border_strong))
                        }
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_organize_agent(aid.clone(), window, cx);
                    }));
            } else {
                btn = btn.cursor_default();
            }
            agent_row = agent_row.child(btn);
        }

        let mut model_pills = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
        if let Some(ag) = selected_agent {
            let cur_model = req.model.as_deref().unwrap_or("default");
            for m in &ag.models {
                let m_clone = m.clone();
                let active = if m == "default" {
                    cur_model.is_empty() || cur_model == "default"
                } else {
                    cur_model == m.as_str()
                };
                let label = if m == "default" {
                    "默认".to_string()
                } else {
                    m.clone()
                };
                model_pills = model_pills.child(select_chip(
                    SharedString::from(format!("org-model-{m}")),
                    label,
                    active,
                    cx.listener(move |this, _, window, cx| {
                        this.set_organize_model(m_clone.clone(), window, cx);
                    }),
                ));
            }
        }

        let model_col = v_flex()
            .flex_1()
            .min_w(px(260.))
            .gap(px(SPACE_2))
            .child(section_label("模型预设与自定义名称"))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(model_pills)
                    .child(
                        div().w(px(148.)).flex_shrink_0().child(
                            Input::new(&app.organize_model_input)
                                .h(px(26.))
                                .cleanable(true)
                                .aria_label("自定义模型名称"),
                        ),
                    ),
            );

        let effort_col = if let Some(ag) = selected_agent {
            if ag.supports_effort && ag.efforts.len() > 1 {
                let cur_eff = req
                    .effort
                    .as_deref()
                    .unwrap_or(ag.default_effort.as_str());
                let sel_idx = ag.efforts.iter().position(|e| e == cur_eff).unwrap_or(0);
                let efforts_vec = ag.efforts.clone();
                let mut bar = TabBar::new("org-effort-tabs")
                    .segmented()
                    .selected_index(sel_idx);
                for e in &ag.efforts {
                    bar = bar.child(Tab::new().label(effort_label_zh(e)));
                }
                v_flex()
                    .flex_shrink_0()
                    .gap(px(SPACE_2))
                    .child(section_label("思考强度"))
                    .child(bar.on_click(cx.listener(move |this, idx: &usize, _, cx| {
                        if let Some(eff) = efforts_vec.get(*idx) {
                            this.set_organize_effort(Some(eff.clone()), cx);
                        }
                    })))
            } else {
                v_flex()
                    .flex_shrink_0()
                    .gap(px(SPACE_2))
                    .child(section_label("思考强度"))
                    .child(
                        div()
                            .h(px(28.))
                            .px(px(SPACE_3))
                            .rounded(px(7.))
                            .bg(rgb(pal().bg_well))
                            .flex()
                            .items_center()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child("该 CLI 不支持切换强度"),
                    )
            }
        } else {
            v_flex()
        };

        v_flex()
            .w_full()
            .gap(px(SPACE_WELL))
            .child(
                v_flex()
                    .gap(px(SPACE_GROUP))
                    .child(section_label("选择本地 CLI Agent（复用现有登录态）"))
                    .child(agent_row),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .justify_between()
                    .gap(px(SPACE_3))
                    .flex_wrap()
                    .child(model_col)
                    .child(effort_col),
            )
            .into_any_element()
    };

    // 3) Scope & Sources well
    let mut days_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    for (label, d_opt) in [
        ("近7天", Some(7u32)),
        ("近30天", Some(30)),
        ("近90天", Some(90)),
        ("全部", None),
    ] {
        let active = req.days == d_opt;
        days_row = days_row.child(select_chip(
            SharedString::from(format!("org-days-{label}")),
            label,
            active,
            cx.listener(move |this, _, _, cx| {
                this.set_organize_days(d_opt, cx);
            }),
        ));
    }

    let mut depth_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    for n in [10usize, 25, 50] {
        let active = req.max_sessions == n;
        depth_row = depth_row.child(select_chip(
            SharedString::from(format!("org-depth-{n}")),
            format!("{n} 会话"),
            active,
            cx.listener(move |this, _, _, cx| {
                this.set_organize_max_sessions(n, cx);
            }),
        ));
    }

    let mut cap_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    for (label, cap) in [("16k", 16_000usize), ("24k", 24_000), ("40k", 40_000)] {
        let active = req.token_cap == cap;
        cap_row = cap_row.child(select_chip(
            SharedString::from(format!("org-cap-{label}")),
            label,
            active,
            cx.listener(move |this, _, _, cx| {
                this.set_organize_token_cap(cap, cx);
            }),
        ));
    }

    // Source filter chips
    let all_src_active = req.sources.is_empty();
    let mut source_chips = h_flex().items_center().gap(px(SPACE_2)).flex_wrap().child(select_chip(
        "org-src-all",
        "全部来源",
        all_src_active,
        cx.listener(|this, _, _, cx| {
            this.clear_organize_sources(cx);
        }),
    ));
    let known_sources: Vec<String> = app
        .snapshot
        .sources
        .iter()
        .filter(|s| s.session_count > 0)
        .map(|s| s.source.clone())
        .collect();
    for src in known_sources {
        let active = req.sources.iter().any(|s| s == &src);
        let src_c = src.clone();
        source_chips = source_chips.child(select_chip(
            SharedString::from(format!("org-src-{src}")),
            agent_short_name(&src),
            active,
            cx.listener(move |this, _, _, cx| {
                this.toggle_organize_source(src_c.clone(), cx);
            }),
        ));
    }

    let proj_native_cnt = app.snapshot.project_native_memories.len();
    let global_native_cnt = app.snapshot.global_native_memories.len();

    let scope_well = tonal_well()
        .bg(rgb(pal().bg_soft))
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(section_label("时间范围"))
                        .child(days_row),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(section_label("深度"))
                        .child(depth_row)
                        .child(section_label("上限"))
                        .child(cap_row),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(section_label("来源筛选"))
                .child(source_chips),
        )
        .child(
            div()
                .w_full()
                .h(px(1.))
                .bg(rgb(pal().border_soft)),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_4))
                .flex_wrap()
                .child(
                    Checkbox::new("org-chk-native")
                        .checked(req.include_native_memories)
                        .label(format!(
                            "纳入各 Agent 原生记忆（本项目 {proj_native_cnt} 条 + 全局 {global_native_cnt} 条）"
                        ))
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            this.set_organize_flag("native", *v, cx);
                        })),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(12.))
                        .flex_wrap()
                        .child(
                            Checkbox::new("org-chk-l0")
                                .checked(req.generate_brief)
                                .label("项目简报 L0")
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.set_organize_flag("brief", *v, cx);
                                })),
                        )
                        .child(
                            Checkbox::new("org-chk-l1")
                                .checked(req.extract_memories)
                                .label("长期记忆卡 L1")
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.set_organize_flag("cards", *v, cx);
                                })),
                        )
                        .child(
                            Checkbox::new("org-chk-obs")
                                .checked(req.check_obsolete)
                                .label("检测过时记忆")
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.set_organize_flag("obsolete", *v, cx);
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_shrink_0()
                        .child(select_chip(
                            "org-mode-pending",
                            "进入待审队列（推荐）",
                            req.write_mode == OrganizeWriteMode::PendingReview,
                            cx.listener(|this, _, _, cx| {
                                this.set_organize_write_mode(OrganizeWriteMode::PendingReview, cx);
                            }),
                        ))
                        .child(select_chip(
                            "org-mode-direct",
                            "直接生效",
                            req.write_mode == OrganizeWriteMode::DirectApply,
                            cx.listener(|this, _, _, cx| {
                                this.set_organize_write_mode(OrganizeWriteMode::DirectApply, cx);
                            }),
                        )),
                ),
        );

    // 4) Live Token Prediction & Collapsible Digest Preview
    let preview_box = if let Some(ref prev) = app.organize_preview {
        let cap = prev.token_cap.max(1);
        let ratio = (prev.estimated_input_tokens as f32 / cap as f32).clamp(0.02, 1.0);
        let bar_color = if prev.will_truncate || ratio >= 0.85 {
            pal().ochre
        } else {
            pal().indigo
        };
        let total_native = prev.native_memory_count + prev.global_native_memory_count;

        let mut card = tonal_well()
            .bg(rgb(if prev.will_truncate {
                pal().ochre_soft
            } else {
                pal().indigo_wash
            }))
            .gap(px(SPACE_GROUP))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if prev.will_truncate {
                                pal().ochre
                            } else {
                                pal().indigo_active
                            }))
                            .child(format!(
                                "{} 会话 · {} 有效事件 · {} 原生记忆 · 预估输入 ~{} / 输出 ~{} tok",
                                prev.session_count,
                                prev.event_count,
                                total_native,
                                prev.estimated_input_tokens,
                                prev.estimated_output_tokens
                            )),
                    )
                    .child(if app.organize_preview_loading {
                        Spinner::new()
                            .xsmall()
                            .color(Hsla::from(rgb(pal().indigo_active)))
                            .into_any_element()
                    } else {
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(pal().ink_muted))
                            .child(format!("{}%", (ratio * 100.0).round() as u32))
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(if prev.will_truncate {
                        pal().ochre_subtle_border
                    } else {
                        pal().indigo_tint_strong
                    }))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(ratio))
                            .rounded_full()
                            .bg(rgb(bar_color)),
                    ),
            );

        if prev.will_truncate {
            card = card.child(notice_banner(
                IconName::TriangleAlert,
                PillTone::Ochre,
                format!(
                    "素材超出上限，将优先保留最新会话与原生记忆并截取至 {} tokens。",
                    prev.token_cap
                ),
            ));
        }

        let trigger = div()
            .id("org-digest-toggle")
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.organize_preview_open = !this.organize_preview_open;
                cx.notify();
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .child(
                        Icon::new(if app.organize_preview_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .xsmall()
                        .text_color(rgb(pal().ink_muted)),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_2))
                            .child("预览待整理素材（已自动脱敏）"),
                    ),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(if prev.excluded_noise_count > 0 {
                        format!("已过滤 {} 条噪音", prev.excluded_noise_count)
                    } else {
                        "无噪音剔除".to_string()
                    }),
            );

        let digest_well = code_well()
            .id("org-digest-scroll")
            .mt(px(SPACE_2))
            .max_h(px(160.))
            .overflow_y_scrollbar()
            .bg(rgb(pal().bg_card))
            .text_size(px(FONT_MONO_META))
            .child(if prev.digest_preview.trim().is_empty() {
                "当前筛选范围内暂无可整理的有效对话或原生记忆。".to_string()
            } else {
                prev.digest_preview.clone()
            });

        card.child(
            Collapsible::new()
                .w_full()
                .open(app.organize_preview_open)
                .motion_id("org-digest-collapse")
                .child(trigger)
                .content(digest_well),
        )
    } else {
        tonal_well()
            .bg(rgb(pal().bg_soft))
            .p(px(12.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Spinner::new().xsmall().color(Hsla::from(rgb(pal().indigo_active))))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child("正在计算待整理素材范围与 Token 预估…"),
                    ),
            )
    };

    let mut body = v_flex()
        .w_full()
        .gap(px(SPACE_SECTION))
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_GROUP))
                .child(engine_row)
                .child(engine_section),
        )
        .child(scope_well)
        .child(preview_box);

    if let Some(ref err) = app.organize_error {
        body = body.child(notice_banner(IconName::CircleX, PillTone::Rose, err.clone()));
    }

    body
}

fn render_config_footer(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let selected_avail = if app.organize_use_builtin {
        app.snapshot
            .config
            .resolve_ai_config(app.organize_ai_config_id.as_deref())
            .is_some_and(|c| c.config.is_ready())
    } else {
        app.snapshot
            .cli_agents
            .iter()
            .find(|a| a.id == app.organize_req.agent_id)
            .map(|a| a.available)
            .unwrap_or(false)
    };
    let has_content = app
        .organize_preview
        .as_ref()
        .map(|p| p.event_count > 0 || p.native_memory_count > 0 || p.global_native_memory_count > 0)
        .unwrap_or(true);
    let can_run = selected_avail && has_content && !app.active_project.is_empty();

    let left_note = if !selected_avail {
        if app.organize_use_builtin {
            "请先配置并补全一个可用的内置模型 API，或切换至本机 CLI Agent。".to_string()
        } else {
            "所选 Agent CLI 未在本机检测到，请切换已安装的 CLI 或使用内置模型 API。".to_string()
        }
    } else if !has_content {
        "当前范围无可用素材，请放宽时间范围或勾选原生记忆。".to_string()
    } else if app.organize_use_builtin {
        "仅发送脱敏摘要至所选模型 API，不执行本机命令或修改源码。".to_string()
    } else {
        "仅在只读沙箱中读取脱敏摘要，偏好已自动保存。".to_string()
    };

    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            div()
                .flex_1()
                .min_w(px(200.))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(if !selected_avail { pal().ochre } else { pal().ink_muted }))
                .child(left_note),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .child(action_btn(
                    "org-cancel",
                    "取消",
                    BtnKind::Secondary,
                    None,
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.close_organize_modal(cx);
                    }),
                ))
                .child(action_btn(
                    "org-start",
                    "开始 AI 整理",
                    BtnKind::Primary,
                    Some(IconName::Sparkles),
                    false,
                    !can_run,
                    cx.listener(|this, _, _, cx| {
                        this.start_organize(cx);
                    }),
                )),
        )
}

fn render_running_body(
    app: &MemoryRecallApp,
    _cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let prog = app.organize_progress.as_ref();
    let stage = prog.map(|p| p.stage).unwrap_or(OrganizeStage::Preparing);
    let active_idx = organize_step_index(stage);
    let pct = prog.map(|p| p.percent).unwrap_or(10).clamp(4, 100);
    let elapsed_ms = prog.map(|p| p.elapsed_ms).unwrap_or(0);
    let message = prog
        .map(|p| p.message.as_str())
        .unwrap_or("正在准备脱敏摘要与原生记忆…");

    let (agent_label, model_label, eff_label): (String, String, &'static str) =
        if app.organize_use_builtin {
            if let Some(item) = app
                .snapshot
                .config
                .resolve_ai_config(app.organize_ai_config_id.as_deref())
            {
                (
                    format!("内置 API · {}", item.name),
                    item.config.model.clone(),
                    item.config
                        .reasoning_level
                        .as_effort_str()
                        .map(effort_label_zh)
                        .unwrap_or("默认"),
                )
            } else {
                ("内置模型 API".to_string(), "默认模型".to_string(), "默认")
            }
        } else {
            let ag_lbl = app
                .snapshot
                .cli_agents
                .iter()
                .find(|a| a.id == app.organize_req.agent_id)
                .map(|a| a.label.clone())
                .unwrap_or_else(|| app.organize_req.agent_id.clone());
            let mod_lbl = app
                .organize_req
                .model
                .as_deref()
                .filter(|s| !s.is_empty() && *s != "default")
                .unwrap_or("默认模型")
                .to_string();
            let ef_lbl = app
                .organize_req
                .effort
                .as_deref()
                .map(effort_label_zh)
                .unwrap_or("中");
            (ag_lbl, mod_lbl, ef_lbl)
        };
    let est_in = app
        .organize_preview
        .as_ref()
        .map(|p| p.estimated_input_tokens)
        .unwrap_or(0);

    let steps = [
        ("准备素材", "扫描近期会话与原生记忆并脱敏"),
        ("调用 Agent 思考中", "只读沙箱执行结构化整理"),
        ("解析结构化记忆", "校验 JSON 与证据出处 ID"),
        ("写入与冲突检测", "区分新提议、冲突与过时记忆"),
    ];

    let mut stepper = v_flex().w_full().gap(px(8.));
    for (idx, (title, sub)) in steps.iter().enumerate() {
        let done = idx < active_idx || stage == OrganizeStage::Done;
        let current = idx == active_idx && !done;
        let row_bg = if current { pal().indigo_wash } else { pal().bg_soft };

        let marker: AnyElement = if done {
            div()
                .size(px(22.))
                .rounded_full()
                .bg(rgb(pal().ok_soft))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(Icon::new(IconName::Check).xsmall().text_color(rgb(pal().ok)))
                .into_any_element()
        } else if current {
            div()
                .size(px(22.))
                .rounded_full()
                .bg(rgb(pal().indigo_soft))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(Spinner::new().xsmall().color(Hsla::from(rgb(pal().indigo_active))))
                .into_any_element()
        } else {
            div()
                .size(px(22.))
                .rounded_full()
                .bg(rgb(pal().bg_well))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(rgb(pal().dot_idle)),
                )
                .into_any_element()
        };

        stepper = stepper.child(
            h_flex()
                .w_full()
                .p(px(SPACE_WELL))
                .rounded(px(9.))
                .bg(rgb(row_bg))
                .border_1()
                .border_color(rgb(if current { pal().indigo_border } else { pal().border_soft }))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_3))
                        .child(marker)
                        .child(
                            v_flex()
                                .gap(px(SPACE_1))
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(if current {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(rgb(if current {
                                            pal().indigo_active
                                        } else if done {
                                            pal().ink
                                        } else {
                                            pal().ink_muted
                                        }))
                                        .child(*title),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .child(*sub),
                                ),
                        ),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(if done {
                            pal().ok
                        } else if current {
                            pal().indigo_active
                        } else {
                            pal().ink_muted
                        }))
                        .child(if done {
                            "完成"
                        } else if current {
                            "进行中"
                        } else {
                            "等待"
                        }),
                ),
        );
    }

    v_flex()
        .w_full()
        .gap(px(SPACE_SECTION))
        .child(
            tonal_well()
                .bg(rgb(pal().indigo_wash))
                .gap(px(SPACE_GROUP))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Spinner::new()
                                        .small()
                                        .color(Hsla::from(rgb(pal().indigo_active))),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_UI_SM))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal().indigo_active))
                                        .child(message.to_string()),
                                ),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().indigo_active))
                                .child(format!("已用 {} · {pct}%", format_elapsed_s(elapsed_ms))),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .bg(rgb(pal().indigo_tint_strong))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct as f32 / 100.0))
                                .rounded_full()
                                .bg(rgb(pal().indigo)),
                        ),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(format!(
                            "{agent_label} · {model_label} · 强度{eff_label} · 预估输入 ~{est_in} tok"
                        )),
                ),
        )
        .child(stepper)
}

fn render_running_footer(
    _app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child("运行中可随时停止，未完成输出不会覆盖现有项目简报。"),
        )
        .child(action_btn(
            "org-stop",
            "停止取消",
            BtnKind::Danger,
            Some(IconName::X),
            false,
            false,
            cx.listener(|this, _, _, cx| {
                this.cancel_organize(cx);
            }),
        ))
}

fn render_result_body(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let Some(ref res) = app.organize_result else {
        return v_flex().child(
            div()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(pal().ink_muted))
                .child("暂无整理结果。"),
        );
    };

    let tok_line = match (res.actual_input_tokens, res.actual_output_tokens) {
        (Some(ain), Some(aout)) => format!(
            "实际输入 {ain} / 预估 {} tok · 输出 {aout} tok · 耗时 {}",
            res.estimated_input_tokens,
            format_elapsed_s(res.elapsed_ms)
        ),
        (Some(ain), None) => format!(
            "实际输入 {ain} / 预估 {} tok · 耗时 {}",
            res.estimated_input_tokens,
            format_elapsed_s(res.elapsed_ms)
        ),
        _ => format!(
            "预估输入 {} tok · 耗时 {}",
            res.estimated_input_tokens,
            format_elapsed_s(res.elapsed_ms)
        ),
    };

    let mut body = v_flex().w_full().gap(px(SPACE_SECTION)).child(
        tonal_well()
            .bg(rgb(pal().ok_soft))
            .gap(px(SPACE_1))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_INLINE))
                            .child(Icon::new(IconName::CircleCheck).small().text_color(rgb(pal().ok)))
                            .child(
                                div()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ok))
                                    .child(format!(
                                        "{} 整理完成（{} 张记忆卡）",
                                        if let Some(prov) = res.agent_id.strip_prefix("builtin:") {
                                            format!("内置 API ({prov})")
                                        } else {
                                            agent_short_name(&res.agent_id).to_string()
                                        },
                                        res.cards.len()
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(pal().ok))
                            .child(tok_line),
                    ),
            ),
    );

    if let Some(ref warn) = res.raw_warning {
        body = body.child(notice_banner(
            IconName::TriangleAlert,
            PillTone::Ochre,
            warn.clone(),
        ));
    }

    if let Some(ref brief) = res.proposed_brief {
        let brief_clone = brief.clone();
        body = body.child(
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .p(px(12.))
                .gap(px(8.))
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
                                .child("建议的项目简报（L0）"),
                        )
                        .child(if res.brief_applied {
                            pill_with_icon(IconName::Check, "已采纳为简报", PillTone::Ok)
                                .into_any_element()
                        } else {
                            action_btn(
                                "org-apply-brief",
                                "采纳为项目简报",
                                BtnKind::Primary,
                                Some(IconName::Check),
                                true,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.apply_proposed_brief(brief_clone.clone(), cx);
                                }),
                            )
                            .into_any_element()
                        }),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .line_height(px(20.))
                        .text_color(rgb(pal().ink_2))
                        .child(brief.clone()),
                ),
        );
    }

    if res.obsolete_marked_count > 0 || !res.obsolete_memory_ids.is_empty() {
        body = body.child(notice_banner(
            IconName::Clock,
            PillTone::Ochre,
            format!(
                "检测到 {} 条可能过时的旧记忆，已标记 {} 条待复核。",
                res.obsolete_memory_ids.len(),
                res.obsolete_marked_count
            ),
        ));
    }

    if !res.cards.is_empty() {
        let mut cards_col = v_flex().w_full().gap(px(SPACE_GROUP));
        cards_col = cards_col.child(section_label(format!("提取的长期记忆卡（{}）", res.cards.len())));
        for c in &res.cards {
            let (st_label, st_tone) = match c.status.as_str() {
                "active" => ("已生效", PillTone::Ok),
                "conflict" => ("冲突待裁决", PillTone::Rose),
                _ => ("待审", PillTone::Ochre),
            };
            cards_col = cards_col.child(
                tonal_well()
                    .bg(rgb(pal().bg_soft))
                    .gap(px(SPACE_1))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .flex_wrap()
                            .child(pill(memory_kind_label(&c.kind), memory_kind_tone(&c.kind)))
                            .child(pill(st_label, st_tone))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal().ink))
                                    .truncate()
                                    .child(c.title.clone()),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(pal().ink_muted))
                                    .child(format!("{} 证据", c.evidence_event_ids.len())),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .line_height(px(17.))
                            .text_color(rgb(pal().ink_2))
                            .child(c.content.clone()),
                    ),
            );
        }
        body = body.child(cards_col);
    }

    body
}

fn render_result_footer(
    _app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .child(action_btn(
            "org-res-done",
            "已自动生效 · 完成",
            BtnKind::Primary,
            Some(IconName::Check),
            false,
            false,
            cx.listener(|this, _, _, cx| {
                this.close_organize_modal(cx);
            }),
        ))
}

fn section_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal().ink_2))
        .flex_shrink_0()
        .child(text.into())
}

fn select_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(26.))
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
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().border_strong))
            }
        })
        .on_click(on_click)
        .child(label.into())
}
