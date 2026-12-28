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
    effort_label_zh, format_elapsed_s, organize_card_counts, organize_result_awaits_review,
    organize_step_index, OrganizeModalPhase,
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
                        .child(t!("organize.title")),
                )
                .child(mono_pill(if app.active_project.is_empty() {
                    t!("organize.no_project").into_owned()
                } else {
                    app.active_project.clone()
                })),
        )
        .child(
            div()
                .id("org-close-x")
                .aria_label(t!("organize.close"))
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
        .child(section_label(t!("organize.engine_label")))
        .child(
            TabBar::new("org-engine-tabs")
                .segmented()
                .selected_index(if use_builtin { 0 } else { 1 })
                .flex_shrink_0()
                .child(Tab::new().label(t!("organize.tab_builtin_api", count = ai_configs.len())))
                .child(Tab::new().label(t!("organize.tab_local_cli")))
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
                                        .child(t!("organize.empty_builtin_title")),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .child(t!("organize.empty_builtin_desc")),
                                ),
                        )
                        .child(action_btn(
                            "org-goto-ai-settings-empty",
                            t!("organize.go_settings_models"),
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
                        t!("organize.model_missing").into_owned()
                    } else {
                        item.config.model.trim().to_string()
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
                                                t!("organize.status_needs_fill")
                                            } else if is_def {
                                                t!("organize.status_default")
                                            } else {
                                                t!("organize.status_ready")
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
                        .child(section_label(t!("organize.select_builtin_label")))
                        .child(action_btn(
                            "org-manage-ai-models",
                            t!("organize.manage_models"),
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
                        t!("organize.incomplete_config_warn", name = sel.name),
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
                        .child(if avail { t!("organize.status_ready") } else { t!("organize.status_not_installed") }),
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
                    t!("organize.model_default").into_owned()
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
            .child(section_label(t!("organize.model_presets_label")))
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
                                .aria_label(t!("organize.aria_custom_model")),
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
                    .child(section_label(t!("organize.effort_label")))
                    .child(bar.on_click(cx.listener(move |this, idx: &usize, _, cx| {
                        if let Some(eff) = efforts_vec.get(*idx) {
                            this.set_organize_effort(Some(eff.clone()), cx);
                        }
                    })))
            } else {
                v_flex()
                    .flex_shrink_0()
                    .gap(px(SPACE_2))
                    .child(section_label(t!("organize.effort_label")))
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
                            .child(t!("organize.effort_unsupported")),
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
                    .child(section_label(t!("organize.select_cli_label")))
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
    for (id_suffix, label, d_opt) in [
        ("7", t!("organize.days_7"), Some(7u32)),
        ("30", t!("organize.days_30"), Some(30)),
        ("90", t!("organize.days_90"), Some(90)),
        ("all", t!("organize.days_all"), None),
    ] {
        let active = req.days == d_opt;
        days_row = days_row.child(select_chip(
            SharedString::from(format!("org-days-{id_suffix}")),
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
            t!("organize.depth_sessions", count = n),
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
        t!("organize.all_sources"),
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
                        .child(section_label(t!("organize.time_range_label")))
                        .child(days_row),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(section_label(t!("organize.depth_label")))
                        .child(depth_row)
                        .child(section_label(t!("organize.cap_label")))
                        .child(cap_row),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(section_label(t!("organize.source_filter_label")))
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
                        .label(
                            t!("organize.include_native", proj = proj_native_cnt).into_owned(),
                        )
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
                                .label(t!("organize.chk_l0").into_owned())
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.set_organize_flag("brief", *v, cx);
                                })),
                        )
                        .child(
                            Checkbox::new("org-chk-l1")
                                .checked(req.extract_memories)
                                .label(t!("organize.chk_l1").into_owned())
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.set_organize_flag("cards", *v, cx);
                                })),
                        )
                        .child(
                            Checkbox::new("org-chk-obs")
                                .checked(req.check_obsolete)
                                .label(t!("organize.chk_obsolete").into_owned())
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
                            "org-mode-direct",
                            t!("organize.mode_direct"),
                            req.write_mode == OrganizeWriteMode::DirectApply,
                            cx.listener(|this, _, _, cx| {
                                this.set_organize_write_mode(OrganizeWriteMode::DirectApply, cx);
                            }),
                        ))
                        .child(select_chip(
                            "org-mode-pending",
                            t!("organize.mode_pending"),
                            req.write_mode == OrganizeWriteMode::PendingReview,
                            cx.listener(|this, _, _, cx| {
                                this.set_organize_write_mode(OrganizeWriteMode::PendingReview, cx);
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
        let total_native = prev.native_memory_count;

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
                            .child(t!(
                                "organize.preview_summary",
                                sessions = prev.session_count,
                                events = prev.event_count,
                                native = total_native,
                                est_in = prev.estimated_input_tokens,
                                est_out = prev.estimated_output_tokens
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
                t!("organize.truncate_warn", cap = prev.token_cap),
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
                            .child(t!("organize.preview_digest_toggle")),
                    ),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(if prev.excluded_noise_count > 0 {
                        t!("organize.noise_filtered", count = prev.excluded_noise_count)
                            .into_owned()
                    } else {
                        t!("organize.noise_none").into_owned()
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
                t!("organize.digest_empty").into_owned()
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
                            .child(t!("organize.preview_computing")),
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
        .map(|p| p.event_count > 0 || p.native_memory_count > 0)
        .unwrap_or(true);
    let can_run = selected_avail && has_content && !app.active_project.is_empty();

    let left_note = if !selected_avail {
        if app.organize_use_builtin {
            t!("organize.footer_need_builtin").into_owned()
        } else {
            t!("organize.footer_need_cli").into_owned()
        }
    } else if !has_content {
        t!("organize.footer_no_content").into_owned()
    } else if app.organize_use_builtin {
        t!("organize.footer_builtin_note").into_owned()
    } else {
        t!("organize.footer_cli_note").into_owned()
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
                    t!("organize.cancel"),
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
                    t!("organize.start"),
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
        .map(|p| p.message.clone())
        .unwrap_or_else(|| t!("organize.preparing_default_msg").into_owned());

    let (agent_label, model_label, eff_label): (String, String, String) =
        if app.organize_use_builtin {
            if let Some(item) = app
                .snapshot
                .config
                .resolve_ai_config(app.organize_ai_config_id.as_deref())
            {
                (
                    t!("organize.builtin_api_named", name = item.name).into_owned(),
                    item.config.model.clone(),
                    item.config
                        .reasoning_level
                        .as_effort_str()
                        .map(effort_label_zh)
                        .unwrap_or_else(|| t!("organize.model_default").into_owned()),
                )
            } else {
                (
                    t!("organize.builtin_api").into_owned(),
                    t!("organize.default_model").into_owned(),
                    t!("organize.model_default").into_owned(),
                )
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
                .map(str::to_string)
                .unwrap_or_else(|| t!("organize.default_model").into_owned());
            let ef_lbl = app
                .organize_req
                .effort
                .as_deref()
                .map(effort_label_zh)
                .unwrap_or_else(|| t!("effort.medium").into_owned());
            (ag_lbl, mod_lbl, ef_lbl)
        };
    let est_in = app
        .organize_preview
        .as_ref()
        .map(|p| p.estimated_input_tokens)
        .unwrap_or(0);

    let steps = [
        (t!("organize.step_prepare_title"), t!("organize.step_prepare_sub")),
        (t!("organize.step_agent_title"), t!("organize.step_agent_sub")),
        (t!("organize.step_parse_title"), t!("organize.step_parse_sub")),
        (t!("organize.step_write_title"), t!("organize.step_write_sub")),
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
                                        .child(title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .child(sub.clone()),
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
                            t!("organize.step_done")
                        } else if current {
                            t!("organize.step_running")
                        } else {
                            t!("organize.step_waiting")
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
                                .child(t!(
                                    "organize.elapsed_pct",
                                    elapsed = format_elapsed_s(elapsed_ms),
                                    pct = pct
                                )),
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
                        .child(t!(
                            "organize.running_meta",
                            agent = agent_label,
                            model = model_label,
                            effort = eff_label,
                            est_in = est_in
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
                .child(t!("organize.running_note")),
        )
        .child(action_btn(
            "org-stop",
            t!("organize.stop_cancel"),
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
                .child(t!("organize.result_empty")),
        );
    };

    let tok_line = match (res.actual_input_tokens, res.actual_output_tokens) {
        (Some(ain), Some(aout)) => t!(
            "organize.tok_actual_both",
            ain = ain,
            est = res.estimated_input_tokens,
            aout = aout,
            elapsed = format_elapsed_s(res.elapsed_ms)
        )
        .into_owned(),
        (Some(ain), None) => t!(
            "organize.tok_actual_in",
            ain = ain,
            est = res.estimated_input_tokens,
            elapsed = format_elapsed_s(res.elapsed_ms)
        )
        .into_owned(),
        _ => t!(
            "organize.tok_estimated",
            est = res.estimated_input_tokens,
            elapsed = format_elapsed_s(res.elapsed_ms)
        )
        .into_owned(),
    };

    let rolled_back = app.organize_modal_brief_rolled_back;
    let (active_cards, pending_cards, conflict_cards) = organize_card_counts(&res.cards);
    let brief_effective = res.brief_applied && !rolled_back;
    let brief_pending = res.proposed_brief.is_some() && !res.brief_applied && !rolled_back;
    let has_applied = brief_effective || active_cards > 0 || res.obsolete_marked_count > 0;

    let agent_label = if let Some(prov) = res.agent_id.strip_prefix("builtin:") {
        t!("organize.builtin_api_prov", prov = prov).into_owned()
    } else {
        agent_short_name(&res.agent_id)
    };
    let status_meta = format!("{agent_label} · {tok_line}");

    let mut parts: Vec<String> = Vec::new();
    let (banner_tone, banner_icon, status_title): (PillTone, IconName, String) = if rolled_back {
        parts.push(t!("organize.result_reverted").into_owned());
        if active_cards > 0 {
            parts.push(t!("organize.result_part_cards_kept", count = active_cards).into_owned());
        }
        (PillTone::Neutral, IconName::RefreshCw, parts.join(" · "))
    } else if has_applied {
        parts.push(t!("organize.result_state_applied").into_owned());
        if brief_effective {
            parts.push(t!("organize.result_part_brief_updated").into_owned());
        }
        if active_cards > 0 {
            parts.push(t!("organize.result_part_cards_added", count = active_cards).into_owned());
        }
        if res.obsolete_marked_count > 0 {
            parts.push(
                t!("organize.result_part_obsolete", count = res.obsolete_marked_count).into_owned(),
            );
        }
        if pending_cards > 0 {
            parts.push(t!("organize.result_part_cards_pending", count = pending_cards).into_owned());
        }
        if conflict_cards > 0 {
            parts.push(t!("organize.result_part_cards_conflict", count = conflict_cards).into_owned());
        }
        (PillTone::Ok, IconName::CircleCheck, parts.join(" · "))
    } else if organize_result_awaits_review(res, rolled_back) {
        parts.push(t!("organize.result_state_pending").into_owned());
        if pending_cards > 0 {
            parts.push(t!("organize.result_part_cards_pending", count = pending_cards).into_owned());
        }
        if conflict_cards > 0 {
            parts.push(t!("organize.result_part_cards_conflict", count = conflict_cards).into_owned());
        }
        if brief_pending {
            parts.push(t!("organize.result_part_brief_pending").into_owned());
        }
        (PillTone::Ochre, IconName::TriangleAlert, parts.join(" · "))
    } else {
        (
            PillTone::Neutral,
            IconName::Clock,
            t!("organize.result_state_noop").into_owned(),
        )
    };
    let (banner_bg, banner_fg, banner_border) = banner_tone.colors();

    let mut body = v_flex().w_full().gap(px(SPACE_SECTION)).child(
        v_flex()
            .bg(rgb(banner_bg))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(banner_border))
            .px(px(SPACE_3))
            .py(px(SPACE_2))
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
                            .child(Icon::new(banner_icon).small().text_color(rgb(banner_fg)))
                            .child(
                                div()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(banner_fg))
                                    .child(status_title),
                            ),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(banner_fg))
                            .child(status_meta),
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
                .p(px(SPACE_WELL))
                .gap(px(SPACE_GROUP))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_GROUP))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child(if brief_effective {
                                    t!("organize.brief_title")
                                } else {
                                    t!("organize.proposed_l0_title")
                                }),
                        )
                        .child(if rolled_back {
                            pill_with_icon(
                                IconName::RefreshCw,
                                t!("organize.brief_reverted"),
                                PillTone::Neutral,
                            )
                            .into_any_element()
                        } else if res.brief_applied {
                            pill_with_icon(IconName::Check, t!("organize.brief_applied"), PillTone::Ok)
                                .into_any_element()
                        } else {
                            action_btn(
                                "org-apply-brief",
                                t!("organize.apply_brief"),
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
            t!(
                "organize.obsolete_notice",
                found = res.obsolete_memory_ids.len(),
                marked = res.obsolete_marked_count
            ),
        ));
    }

    if !res.cards.is_empty() {
        let mut cards_col = v_flex().w_full().gap(px(SPACE_GROUP));
        cards_col = cards_col.child(section_label(t!(
            "organize.extracted_cards_title",
            count = res.cards.len()
        )));
        for c in &res.cards {
            let (st_label, st_tone) = match c.status.as_str() {
                "active" => (t!("organize.card_active"), PillTone::Ok),
                "conflict" => (t!("organize.card_conflict"), PillTone::Rose),
                _ => (t!("organize.card_pending"), PillTone::Ochre),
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
                                    .child(t!(
                                        "organize.card_evidence_count",
                                        count = c.evidence_event_ids.len()
                                    )),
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

fn result_done_btn(cx: &mut Context<MemoryRecallApp>, kind: BtnKind) -> impl IntoElement {
    action_btn(
        "org-res-done",
        t!("organize.footer_done"),
        kind,
        Some(IconName::Check),
        false,
        false,
        cx.listener(|this, _, _, cx| {
            this.close_organize_modal(cx);
        }),
    )
}

fn render_result_footer(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let Some(ref res) = app.organize_result else {
        return h_flex()
            .w_full()
            .items_center()
            .justify_end()
            .gap(px(SPACE_GROUP))
            .child(result_done_btn(cx, BtnKind::Primary));
    };

    let rolled_back = app.organize_modal_brief_rolled_back;
    let (_, pending_cards, conflict_cards) = organize_card_counts(&res.cards);
    let review_count = pending_cards + conflict_cards;
    let pending_mode = app.organize_req.write_mode == OrganizeWriteMode::PendingReview;
    let awaits_review = organize_result_awaits_review(res, rolled_back);

    if pending_mode && awaits_review {
        let mut right = h_flex()
            .items_center()
            .gap(px(SPACE_GROUP))
            .flex_wrap()
            .child(action_btn(
                "org-res-later",
                t!("organize.footer_later"),
                BtnKind::Ghost,
                None,
                false,
                false,
                cx.listener(|this, _, _, cx| {
                    this.close_organize_modal(cx);
                }),
            ));
        if review_count > 0 {
            right = right.child(action_btn(
                "org-res-review",
                t!("organize.footer_review", count = review_count),
                BtnKind::Secondary,
                Some(IconName::ChevronRight),
                false,
                false,
                cx.listener(|this, _, _, cx| {
                    this.open_project_review_from_organize(cx);
                }),
            ));
        }
        return h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(SPACE_GROUP))
            .flex_wrap()
            .child(action_btn(
                "org-pref-direct",
                t!("organize.footer_prefer_direct"),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.prefer_direct_organize_mode(cx);
                }),
            ))
            .child(right);
    }

    let can_undo = res.brief_applied
        && !rolled_back
        && !app.organize_modal_brief_manual
        && res.run_id.is_some();

    let mut left = h_flex().items_center().gap(px(SPACE_GROUP)).flex_wrap();
    if rolled_back {
        left = left.child(action_btn(
            "org-undo-brief",
            t!("organize.footer_reverted"),
            BtnKind::Ghost,
            None,
            true,
            true,
            cx.listener(|_, _, _, _| {}),
        ));
    } else if can_undo {
        let run_id = res.run_id.clone().unwrap_or_default();
        let project = app.active_project.clone();
        left = left.child(action_btn(
            "org-undo-brief",
            t!("organize.footer_undo_brief"),
            BtnKind::Ghost,
            Some(IconName::RefreshCw),
            true,
            false,
            cx.listener(move |this, _, _, cx| {
                this.rollback_organize_modal_brief(run_id.clone(), project.clone(), cx);
            }),
        ));
    }
    if review_count > 0 {
        left = left.child(action_btn(
            "org-res-review",
            t!("organize.footer_review", count = review_count),
            BtnKind::Secondary,
            Some(IconName::ChevronRight),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.open_project_review_from_organize(cx);
            }),
        ));
    }

    let brief_pending = res.proposed_brief.is_some() && !res.brief_applied && !rolled_back;
    let done_kind = if brief_pending {
        BtnKind::Secondary
    } else {
        BtnKind::Primary
    };

    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_GROUP))
        .child(left)
        .child(result_done_btn(cx, done_kind))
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
