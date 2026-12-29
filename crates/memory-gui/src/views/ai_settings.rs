//! DBX-inspired AI Model Provider & Organize Engine management card for Settings.
//!
//! Layout & interaction mirror DBX's AI Settings UX:
//! - Clean List <-> Edit drill-down (plus a dedicated JSON Import Preview & Confirm step)
//! - Provider-conditional form fields (no field spam)
//! - Collapsible Advanced group (Reasoning, Max Output Tokens, Proxy, Skip TLS)
//! - Inline `测试连接` latency/error status right beside the test button (race-guarded)
//! - `/models` discovery merged with manual model entry
//! - Masked API keys everywhere (never renders raw keys in profile rows)

use gpui_kit::assets::IconName;
use gpui_kit::base::Popover;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use memory_core::{
    mask_api_key, truncate_chars, AiApiStyle, AiAuthMethod, AiConfig, AiProvider, AiReasoningLevel,
    OrganizeEngine, MAGPIE_GATEWAY_IMPORT_ID,
};

use crate::app::MemoryRecallApp;
use crate::theme::{
    action_btn, card_surface, icon_action_btn, info_tip, label_with_tip, modal_shadow,
    notice_banner, pal, pill, spinner_action_btn, status_dot, tonal_well, BtnKind, PillTone,
    FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4, SPACE_CARD, SPACE_GROUP, SPACE_INLINE, SPACE_WELL,
};

fn engine_index(engine: OrganizeEngine) -> usize {
    match engine {
        OrganizeEngine::Auto => 0,
        OrganizeEngine::BuiltinApi => 1,
        OrganizeEngine::LocalCli => 2,
    }
}

fn engine_from_index(idx: usize) -> OrganizeEngine {
    match idx {
        1 => OrganizeEngine::BuiltinApi,
        2 => OrganizeEngine::LocalCli,
        _ => OrganizeEngine::Auto,
    }
}

fn api_style_label(style: AiApiStyle) -> &'static str {
    match style {
        AiApiStyle::Completions => "Completions",
        AiApiStyle::Responses => "Responses",
        AiApiStyle::AnthropicMessages => "Anthropic Messages",
    }
}

fn config_matches_existing(existing: &[memory_core::AiConfigItem], candidate: &AiConfig) -> bool {
    let ep = candidate
        .effective_endpoint()
        .trim()
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let model = candidate.model.trim().to_ascii_lowercase();
    existing.iter().any(|item| {
        item.config.provider == candidate.provider
            && item
                .config
                .effective_endpoint()
                .trim()
                .trim_end_matches('/')
                .to_ascii_lowercase()
                == ep
            && item.config.model.trim().to_ascii_lowercase() == model
    })
}

fn chip_btn(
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
        .border_color(rgb(if active {
            pal().indigo_border
        } else {
            pal().border
        }))
        .bg(rgb(if active {
            pal().indigo_wash
        } else {
            pal().bg_card
        }))
        .text_color(rgb(if active {
            pal().indigo_active
        } else {
            pal().ink_2
        }))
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
                s.bg(rgb(pal().bg_hover))
                    .border_color(rgb(pal().border_strong))
            }
        })
        .on_click(on_click)
        .child(label.into())
}

fn field_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal().ink_2))
        .child(text.into())
}

pub fn render_ai_models_card(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let cfg = &app.snapshot.config;

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .child(label_with_tip(
                    "ai-tip-engine",
                    t!("ai_settings.title"),
                    t!("ai_settings.tip_engine"),
                    FONT_CARD_TITLE,
                    FontWeight::SEMIBOLD,
                    pal().ink_focal,
                ))
                .child(pill(
                    t!("ai_settings.profiles_count", count = cfg.ai_configs.len()),
                    if cfg.ready_default_ai_config().is_some() {
                        PillTone::Ok
                    } else {
                        PillTone::Neutral
                    },
                )),
        );

    let body: AnyElement = if app.ai_editor_open {
        render_ai_editor_view(app, compact, cx).into_any_element()
    } else if app.ai_json_import_open {
        render_json_import_view(app, cx).into_any_element()
    } else {
        render_ai_list_view(app, cx).into_any_element()
    };

    card_surface()
        .gap(px(SPACE_WELL))
        .child(header)
        .child(body)
}

fn render_ai_list_view(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let cfg = &app.snapshot.config;
    let engine = cfg.organize_engine;
    let default_id = cfg.default_ai_config().map(|c| c.id.clone());

    let (engine_pill_label, engine_pill_tone) = match engine {
        OrganizeEngine::Auto => {
            if let Some(item) = cfg.ready_default_ai_config() {
                (
                    t!("ai_settings.engine_active_builtin", name = item.name).into_owned(),
                    PillTone::Ok,
                )
            } else {
                (
                    t!("ai_settings.engine_short_cli_fallback").into_owned(),
                    PillTone::Neutral,
                )
            }
        }
        OrganizeEngine::BuiltinApi => {
            if let Some(item) = cfg.ready_default_ai_config() {
                (
                    t!("ai_settings.engine_active_builtin", name = item.name).into_owned(),
                    PillTone::Ok,
                )
            } else {
                (t!("settings_ui.toc_ai_unready").into_owned(), PillTone::Ochre)
            }
        }
        OrganizeEngine::LocalCli => (
            t!("ai_settings.engine_cli_only").into_owned(),
            PillTone::Accent,
        ),
    };

    let has_configs = !cfg.ai_configs.is_empty();
    let app_entity = cx.entity().clone();
    let import_export_popover = Popover::new("ai-import-export-popover")
        .anchor(Anchor::TopRight)
        .offset(px(6.))
        .overlay_closable(true)
        .trigger_with(move |is_open, _window, _cx| {
            let p = pal();
            h_flex()
                .id("ai-import-export-trigger")
                .aria_label(t!("ai_settings.import_export"))
                .h(px(26.))
                .px(px(SPACE_2))
                .gap(px(SPACE_INLINE))
                .rounded(px(6.))
                .bg(rgb(if is_open { p.bg_hover } else { p.bg_card }))
                .border_1()
                .border_color(rgb(if is_open { p.border_strong } else { p.border }))
                .text_color(rgb(p.ink))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .items_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().border_strong)))
                .whitespace_nowrap()
                .flex_shrink_0()
                .child(t!("ai_settings.import_export"))
                .child(
                    Icon::new(IconName::ChevronDown)
                        .xsmall()
                        .text_color(rgb(p.ink_muted)),
                )
                .into_any_element()
        })
        .content(move |_state, _window, popover_cx| {
            let p = pal();
            let popover_entity = popover_cx.entity().clone();
            let menu_row = |id: &'static str,
                            icon: IconName,
                            label: SharedString,
                            action: Box<dyn Fn(&mut MemoryRecallApp, &mut Window, &mut Context<MemoryRecallApp>) + 'static>| {
                let app_ent = app_entity.clone();
                let pop_ent = popover_entity.clone();
                h_flex()
                    .id(id)
                    .w_full()
                    .h(px(30.))
                    .px(px(SPACE_2))
                    .gap(px(SPACE_2))
                    .rounded(px(6.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(FONT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(p.ink))
                    .hover(|s| s.bg(rgb(pal().bg_hover)))
                    .child(Icon::new(icon).xsmall().text_color(rgb(p.ink_muted)))
                    .child(label)
                    .on_click(move |_, window, cx| {
                        pop_ent.update(cx, |s, cx| s.dismiss(window, cx));
                        app_ent.update(cx, |this, cx| action(this, window, cx));
                    })
            };

            let mut menu = v_flex()
                .w(px(196.))
                .p(px(SPACE_1))
                .gap(px(SPACE_1))
                .rounded(px(8.))
                .bg(rgb(p.bg_card))
                .border_1()
                .border_color(rgb(p.border))
                .shadow(modal_shadow())
                .child(menu_row(
                    "ai-menu-cc-switch",
                    IconName::Download,
                    t!("ai_settings.import_cc_switch").into_owned().into(),
                    Box::new(|this, _w, cx| this.import_from_cc_switch(cx)),
                ))
                .child(menu_row(
                    "ai-menu-magpie",
                    IconName::Download,
                    t!("ai_settings.import_magpie").into_owned().into(),
                    Box::new(|this, _w, cx| this.import_from_magpie(cx)),
                ))
                .child(menu_row(
                    "ai-menu-json-import",
                    IconName::Upload,
                    t!("ai_settings.import_json").into_owned().into(),
                    Box::new(|this, w, cx| this.open_ai_json_import(w, cx)),
                ));

            if has_configs {
                menu = menu
                    .child(
                        div()
                            .w_full()
                            .h(px(1.))
                            .my(px(SPACE_1))
                            .bg(rgb(p.border_soft)),
                    )
                    .child(menu_row(
                        "ai-menu-export-json",
                        IconName::Copy,
                        t!("ai_settings.export_json").into_owned().into(),
                        Box::new(|this, _w, cx| this.export_ai_configs_json(cx)),
                    ));
            }
            menu
        });

    let right_actions = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(import_export_popover)
        .child(action_btn(
            "ai-add-profile",
            t!("ai_settings.add_profile"),
            BtnKind::Primary,
            Some(IconName::Plus),
            true,
            false,
            cx.listener(|this, _, window, cx| {
                this.open_ai_editor_new(window, cx);
            }),
        ));

    let toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(pill(engine_pill_label, engine_pill_tone))
        .child(right_actions);

    let mut col = v_flex().w_full().gap(px(SPACE_WELL)).child(toolbar);

    if cfg.ai_configs.is_empty() {
        col = col.child(
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .p(px(SPACE_CARD))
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
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(pal().ink))
                                        .child(t!("ai_settings.empty_title")),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .child(t!("ai_settings.empty_desc")),
                                ),
                        ),
                ),
        );
    } else {
        let mut rows = v_flex().w_full().gap(px(SPACE_GROUP));
        for item in &cfg.ai_configs {
            let is_def = default_id.as_deref() == Some(item.id.as_str());
            let is_ready = item.config.is_ready();
            let needs_key =
                item.config.provider.requires_api_key() && item.config.api_key.trim().is_empty();
            let testing_this = app.ai_testing_id.as_deref() == Some(item.id.as_str());
            let test_res = app.ai_test_results.get(&item.id);
            let masked_key = mask_api_key(&item.config.api_key);
            let model_display = if item.config.model.trim().is_empty() {
                t!("ai_settings.model_missing").into_owned()
            } else {
                item.config.model.trim().to_string()
            };

            let mut title_row = h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if is_def {
                            pal().indigo_active
                        } else {
                            pal().ink
                        }))
                        .truncate()
                        .child(item.name.clone()),
                );
            if is_def {
                title_row = title_row.child(pill(t!("ai_settings.badge_default"), PillTone::Ok));
            }
            if needs_key {
                title_row = title_row.child(pill(t!("ai_settings.badge_needs_key"), PillTone::Ochre));
            }
            if let Some(tr) = test_res {
                let badge = if tr.ok {
                    pill(t!("ai_settings.badge_connected_ms", ms = tr.latency_ms), PillTone::Ok)
                } else {
                    pill(
                        t!(
                            "ai_settings.badge_failed",
                            msg = truncate_chars(&tr.message, 28)
                        ),
                        PillTone::Rose,
                    )
                };
                title_row = title_row.child(badge);
            }

            let mut sub_parts = vec![
                item.config.provider.label().to_string(),
                model_display,
            ];
            if !masked_key.is_empty() {
                sub_parts.push(masked_key);
            }

            let id_def = item.id.clone();
            let id_test = item.id.clone();
            let id_edit = item.id.clone();
            let id_del = item.id.clone();

            let mut actions = h_flex().items_center().gap(px(4.)).flex_shrink_0();
            if !is_def {
                actions = actions.child(action_btn(
                    SharedString::from(format!("ai-def-{}", item.id)),
                    t!("ai_settings.set_default"),
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.set_default_ai_config(id_def.clone(), cx);
                    }),
                ));
            }
            actions = actions
                .child(spinner_action_btn(
                    SharedString::from(format!("ai-test-{}", item.id)),
                    if testing_this { t!("ai_settings.testing") } else { t!("ai_settings.test") },
                    BtnKind::Ghost,
                    Some(IconName::Activity),
                    true,
                    testing_this,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.test_ai_config_connection(Some(id_test.clone()), cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("ai-edit-{}", item.id)),
                    t!("ai_settings.edit"),
                    BtnKind::Ghost,
                    Some(IconName::Pencil),
                    true,
                    false,
                    cx.listener(move |this, _, window, cx| {
                        this.open_ai_editor_edit(id_edit.clone(), window, cx);
                    }),
                ))
                .child(action_btn(
                    SharedString::from(format!("ai-del-{}", item.id)),
                    t!("ai_settings.delete"),
                    BtnKind::Danger,
                    Some(IconName::Trash),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.delete_ai_config_item(id_del.clone(), cx);
                    }),
                ));

            rows = rows.child(
                h_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(9.))
                    .bg(rgb(if is_def {
                        pal().indigo_wash
                    } else {
                        pal().bg_soft
                    }))
                    .border_1()
                    .border_color(rgb(if is_def {
                        pal().indigo_border
                    } else {
                        pal().border_soft
                    }))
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
                            .child(status_dot(if is_ready {
                                pal().ok_dot
                            } else {
                                pal().ochre
                            }))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(SPACE_1))
                                    .child(title_row)
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_MONO_META))
                                            .text_color(rgb(pal().ink_muted))
                                            .truncate()
                                            .child(sub_parts.join(" · ")),
                                    ),
                            ),
                    )
                    .child(actions),
            );
        }
        col = col.child(rows);
    }

    let override_open = app.ai_engine_override_open;
    let override_badge = match engine {
        OrganizeEngine::Auto => pill(t!("ai_settings.engine_override_default"), PillTone::Neutral),
        OrganizeEngine::BuiltinApi => pill(t!("ai_settings.tab_builtin"), PillTone::Ochre),
        OrganizeEngine::LocalCli => pill(t!("ai_settings.tab_cli"), PillTone::Accent),
    };
    let override_trigger = div()
        .id("ai-engine-override-toggle")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_2))
        .px(px(SPACE_2))
        .py(px(SPACE_1))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.ai_engine_override_open = !this.ai_engine_override_open;
            cx.notify();
        }))
        .child(
            Icon::new(if override_open {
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
                .child(t!("ai_settings.engine_override_toggle")),
        )
        .child(override_badge);

    let override_content = h_flex()
        .w_full()
        .px(px(SPACE_3))
        .py(px(SPACE_2))
        .rounded(px(8.))
        .bg(rgb(pal().bg_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_2))
                .child(t!("ai_settings.engine_override_label")),
        )
        .child(
            TabBar::new("st-org-engine-tabs")
                .segmented()
                .selected_index(engine_index(engine))
                .flex_shrink_0()
                .child(Tab::new().label(t!("ai_settings.tab_auto")))
                .child(Tab::new().label(t!("ai_settings.tab_builtin")))
                .child(Tab::new().label(t!("ai_settings.tab_cli")))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.set_organize_engine(engine_from_index(*idx), cx);
                })),
        );

    col = col.child(
        div()
            .w_full()
            .pt(px(SPACE_2))
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .child(
                Collapsible::new()
                    .w_full()
                    .open(override_open)
                    .motion_id("ai-engine-override-collapse")
                    .child(override_trigger)
                    .content(override_content),
            ),
    );

    col
}

fn render_ai_editor_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let is_edit = app.ai_editing_id.is_some();
    let provider = app.ai_form_provider;
    let show_api_style = matches!(
        provider,
        AiProvider::Openai | AiProvider::OpenaiCompatible | AiProvider::Custom
    );
    let show_auth_method = matches!(
        provider,
        AiProvider::Claude | AiProvider::AnthropicCompatible
    ) || (provider == AiProvider::Custom
        && app.ai_form_api_style == AiApiStyle::AnthropicMessages);
    let show_skip_tls = matches!(
        provider,
        AiProvider::AnthropicCompatible
            | AiProvider::OpenaiCompatible
            | AiProvider::Custom
            | AiProvider::Ollama
    );
    let testing_form = app.ai_testing_id.as_deref() == Some("__form__");
    let form_test_res = app.ai_test_results.get("__form__");

    // Drill-down header: `<- 返回` on left + title on right
    let drill_header = h_flex()
        .w_full()
        .pb(px(SPACE_WELL))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .child(action_btn(
            "ai-editor-back",
            t!("ai_settings.back_to_list"),
            BtnKind::Ghost,
            Some(IconName::ArrowLeft),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.close_ai_editor(cx);
            }),
        ))
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_focal))
                .child(if is_edit {
                    t!("ai_settings.editor_title_edit")
                } else {
                    t!("ai_settings.editor_title_add")
                }),
        );

    // Provider preset chips
    let mut provider_chips = h_flex().w_full().items_center().gap(px(SPACE_2)).flex_wrap();
    for &p in AiProvider::all() {
        provider_chips = provider_chips.child(chip_btn(
            SharedString::from(format!("ai-prov-{}", p.as_str())),
            p.label(),
            provider == p,
            cx.listener(move |this, _, window, cx| {
                this.set_ai_form_provider(p, window, cx);
            }),
        ));
    }

    // Name + Model row
    let name_field = v_flex()
        .flex_1()
        .min_w(px(200.))
        .gap(px(4.))
        .child(field_label(t!("ai_settings.field_name")))
        .child(
            Input::new(&app.ai_form_name_input)
                .h(px(30.))
                .cleanable(true)
                .aria_label(t!("ai_settings.field_name")),
        );

    let model_field = v_flex()
        .flex_1()
        .min_w(px(240.))
        .gap(px(SPACE_1))
        .child(field_label(t!("ai_settings.field_model")))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&app.ai_form_model_input)
                            .h(px(30.))
                            .cleanable(true)
                            .aria_label(t!("ai_settings.field_model")),
                    ),
                )
                .child(spinner_action_btn(
                    "ai-form-fetch-models",
                    if app.ai_form_fetching_models {
                        t!("ai_settings.fetching")
                    } else {
                        t!("ai_settings.fetch_models")
                    },
                    BtnKind::Secondary,
                    Some(IconName::RefreshCw),
                    true,
                    app.ai_form_fetching_models,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.fetch_ai_config_models(cx);
                    }),
                )),
        );

    let row1 = if compact {
        v_flex().w_full().gap(px(SPACE_WELL)).child(name_field).child(model_field)
    } else {
        h_flex()
            .w_full()
            .items_start()
            .gap(px(SPACE_WELL))
            .child(name_field)
            .child(model_field)
    };

    // Endpoint + API Key row
    let endpoint_field = v_flex()
        .flex_1()
        .min_w(px(240.))
        .gap(px(4.))
        .child(field_label("Endpoint"))
        .child(
            Input::new(&app.ai_form_endpoint_input)
                .h(px(30.))
                .cleanable(true)
                .aria_label("Endpoint URL"),
        );

    let key_label: SharedString = if provider.requires_api_key() {
        "API Key / Auth Token".into()
    } else {
        t!("ai_settings.field_api_key_opt").into()
    };
    let key_field = v_flex()
        .flex_1()
        .min_w(px(240.))
        .gap(px(4.))
        .child(field_label(key_label))
        .child(
            Input::new(&app.ai_form_api_key_input)
                .h(px(30.))
                .mask_toggle()
                .cleanable(true)
                .aria_label("API Key"),
        );

    let row2 = if compact {
        v_flex().w_full().gap(px(SPACE_WELL)).child(endpoint_field).child(key_field)
    } else {
        h_flex()
            .w_full()
            .items_start()
            .gap(px(SPACE_WELL))
            .child(endpoint_field)
            .child(key_field)
    };

    let mut form = tonal_well()
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border))
        .p(px(SPACE_CARD))
        .gap(px(SPACE_WELL))
        .child(drill_header)
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_1))
                .child(field_label(t!("ai_settings.field_provider")))
                .child(provider_chips),
        )
        .child(row1);

    // Fetched /models picker chips
    if !app.ai_form_fetched_models.is_empty() {
        let mut model_chips = h_flex().w_full().items_center().gap(px(SPACE_2)).flex_wrap();
        for (idx, m) in app.ai_form_fetched_models.iter().take(16).enumerate() {
            let m_name = m.name.clone();
            let label = m
                .label
                .as_deref()
                .filter(|l| !l.is_empty() && *l != m.name)
                .map(|l| format!("{} ({})", m.name, truncate_chars(l, 16)))
                .unwrap_or_else(|| m.name.clone());
            model_chips = model_chips.child(chip_btn(
                SharedString::from(format!("ai-fetched-m-{idx}")),
                label,
                false,
                cx.listener(move |this, _, window, cx| {
                    this.set_ai_form_model_pick(m_name.clone(), window, cx);
                }),
            ));
        }
        form = form.child(
            v_flex()
                .w_full()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!(
                            "ai_settings.available_models_count",
                            count = app.ai_form_fetched_models.len()
                        )),
                )
                .child(model_chips),
        );
    }

    form = form.child(row2);

    // Provider-conditional API Style & Authentication controls
    if show_api_style || show_auth_method {
        let mut cond_row = h_flex().w_full().items_center().gap(px(16.)).flex_wrap();
        if show_api_style {
            let mut style_chips = h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .child(field_label(t!("ai_settings.field_api_style")))
                .child(chip_btn(
                    "ai-style-completions",
                    "/chat/completions",
                    app.ai_form_api_style == AiApiStyle::Completions,
                    cx.listener(|this, _, _, cx| {
                        this.set_ai_form_api_style(AiApiStyle::Completions, cx);
                    }),
                ))
                .child(chip_btn(
                    "ai-style-responses",
                    "/responses",
                    app.ai_form_api_style == AiApiStyle::Responses,
                    cx.listener(|this, _, _, cx| {
                        this.set_ai_form_api_style(AiApiStyle::Responses, cx);
                    }),
                ));
            if provider == AiProvider::Custom {
                style_chips = style_chips.child(chip_btn(
                    "ai-style-anthropic",
                    "/v1/messages",
                    app.ai_form_api_style == AiApiStyle::AnthropicMessages,
                    cx.listener(|this, _, _, cx| {
                        this.set_ai_form_api_style(AiApiStyle::AnthropicMessages, cx);
                    }),
                ));
            }
            cond_row = cond_row.child(style_chips);
        }
        if show_auth_method {
            cond_row = cond_row.child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(field_label(t!("ai_settings.field_auth_method")))
                    .child(chip_btn(
                        "ai-auth-apikey",
                        "x-api-key",
                        app.ai_form_auth_method == AiAuthMethod::ApiKey,
                        cx.listener(|this, _, _, cx| {
                            this.set_ai_form_auth_method(AiAuthMethod::ApiKey, cx);
                        }),
                    ))
                    .child(chip_btn(
                        "ai-auth-bearer",
                        "Bearer",
                        app.ai_form_auth_method == AiAuthMethod::Bearer,
                        cx.listener(|this, _, _, cx| {
                            this.set_ai_form_auth_method(AiAuthMethod::Bearer, cx);
                        }),
                    )),
            );
        }
        form = form.child(cond_row);
    }

    // Collapsible Advanced Settings (Reasoning, Max Output Tokens, Proxy, Skip TLS, Default)
    let adv_open = app.ai_form_advanced_open;
    let adv_trigger = div()
        .id("ai-form-adv-toggle")
        .w_full()
        .p(px(SPACE_1))
        .rounded(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_2))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.ai_form_advanced_open = !this.ai_form_advanced_open;
            cx.notify();
        }))
        .child(
            Icon::new(if adv_open {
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
                .child(t!("ai_settings.advanced_options")),
        );

    let mut proxy_ctrl = div().w(px(236.)).child(
        Input::new(&app.ai_form_proxy_input)
            .h(px(28.))
            .cleanable(true)
            .disabled(!app.ai_form_proxy_enabled)
            .aria_label(t!("ai_settings.aria_proxy_url")),
    );
    if !app.ai_form_proxy_enabled {
        proxy_ctrl = proxy_ctrl.opacity(0.6);
    }

    let mut adv_body = v_flex()
        .w_full()
        .pt(px(SPACE_2))
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(SPACE_4))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(field_label(t!("ai_settings.field_reasoning")))
                        .child(chip_btn(
                            "ai-reason-default",
                            t!("ai_settings.reason_default"),
                            app.ai_form_reasoning == AiReasoningLevel::Default,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::Default, cx);
                            }),
                        ))
                        .child(chip_btn(
                            "ai-reason-low",
                            t!("ai_settings.reason_low"),
                            app.ai_form_reasoning == AiReasoningLevel::Low,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::Low, cx);
                            }),
                        ))
                        .child(chip_btn(
                            "ai-reason-medium",
                            t!("ai_settings.reason_medium"),
                            app.ai_form_reasoning == AiReasoningLevel::Medium,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::Medium, cx);
                            }),
                        ))
                        .child(chip_btn(
                            "ai-reason-high",
                            t!("ai_settings.reason_high"),
                            app.ai_form_reasoning == AiReasoningLevel::High,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::High, cx);
                            }),
                        )),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .child(field_label("Max Output Tokens"))
                                .child(info_tip("ai-tip-max-tok", t!("ai_settings.tip_max_tokens"))),
                        )
                        .child(
                            div().w(px(108.)).child(
                                Input::new(&app.ai_form_max_tokens_input)
                                    .h(px(28.))
                                    .cleanable(true)
                                    .aria_label(t!("ai_settings.aria_max_tokens")),
                            ),
                        ),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    Checkbox::new("ai-form-proxy-chk")
                        .checked(app.ai_form_proxy_enabled)
                        .label(t!("ai_settings.enable_proxy").into_owned())
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.ai_form_proxy_enabled = *checked;
                            this.invalidate_ai_form_test_result();
                            cx.notify();
                        })),
                )
                .child(proxy_ctrl),
        );

    let mut flags_row = h_flex().w_full().items_center().gap(px(SPACE_4)).flex_wrap();
    if show_skip_tls {
        flags_row = flags_row.child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .child(
                    Checkbox::new("ai-form-skip-tls-chk")
                        .checked(app.ai_form_skip_tls_verify)
                        .label(t!("ai_settings.skip_tls_short").into_owned())
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.ai_form_skip_tls_verify = *checked;
                            this.invalidate_ai_form_test_result();
                            cx.notify();
                        })),
                )
                .child(info_tip("ai-tip-tls", t!("ai_settings.tip_skip_tls"))),
        );
    }
    flags_row = flags_row.child(
        Checkbox::new("ai-form-default-chk")
            .checked(app.ai_form_is_default)
            .label(t!("ai_settings.set_default_builtin").into_owned())
            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                this.ai_form_is_default = *checked;
                cx.notify();
            })),
    );
    adv_body = adv_body.child(flags_row);

    form = form.child(
        Collapsible::new()
            .w_full()
            .open(adv_open)
            .motion_id("ai-form-adv-collapse")
            .child(adv_trigger)
            .content(adv_body),
    );

    // Bottom action bar: Left `测试连接` + inline latency/error status; Right `取消` + `保存`
    let mut test_cluster = h_flex()
        .flex_1()
        .min_w(px(220.))
        .items_center()
        .gap(px(8.))
        .flex_wrap()
        .child(spinner_action_btn(
            "ai-form-test-conn",
            if testing_form { t!("ai_settings.testing_ellipsis") } else { t!("ai_settings.test_connection") },
            BtnKind::Secondary,
            Some(IconName::Activity),
            true,
            testing_form,
            false,
            cx.listener(|this, _, _, cx| {
                this.test_ai_config_connection(None, cx);
            }),
        ));

    if let Some(tr) = form_test_res {
        if tr.ok {
            test_cluster = test_cluster.child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .child(
                        Icon::new(IconName::CircleCheck)
                            .xsmall()
                            .text_color(rgb(pal().ok)),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ok))
                            .child(t!("ai_settings.connected_ms", ms = tr.latency_ms)),
                    ),
            );
        } else {
            let err_copy = tr.message.clone();
            test_cluster = test_cluster.child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .child(
                        Icon::new(IconName::CircleX)
                            .xsmall()
                            .text_color(rgb(pal().rose)),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().rose))
                            .child(truncate_chars(&tr.message, 46)),
                    )
                    .child(icon_action_btn(
                        "ai-form-copy-test-err",
                        t!("ai_settings.copy_error"),
                        IconName::Copy,
                        BtnKind::Ghost,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(err_copy.clone()));
                            this.show_toast(t!("ai_settings.toast_copied_error"), cx);
                        }),
                    )),
            );
        }
    }

    form.child(
        h_flex()
            .w_full()
            .pt(px(SPACE_WELL))
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .items_center()
            .justify_between()
            .gap(px(8.))
            .flex_wrap()
            .child(test_cluster)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(action_btn(
                        "ai-form-cancel",
                        t!("ai_settings.cancel"),
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.close_ai_editor(cx);
                        }),
                    ))
                    .child(action_btn(
                        "ai-form-save",
                        if is_edit { t!("ai_settings.save_changes") } else { t!("ai_settings.save") },
                        BtnKind::Primary,
                        Some(IconName::Check),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.save_ai_config_item(cx);
                        }),
                    )),
            ),
    )
}

fn render_json_import_view(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let parsed_count = app.ai_json_preview.len();
    let selected_count = app.ai_json_selected.len();
    let all_selected = parsed_count > 0 && selected_count == parsed_count;
    let is_json_mode = app.ai_import_source_label == "JSON";
    let source_label = app.ai_import_source_label.clone();

    let mut header_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .child(pill(source_label.clone(), PillTone::Accent))
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_focal))
                .child(if is_json_mode {
                    t!("ai_settings.import_title_json").into_owned()
                } else {
                    t!("ai_settings.import_title_from", source = source_label).into_owned()
                }),
        );
    if !is_json_mode {
        let is_cc = source_label == "cc-switch";
        header_right = header_right.child(action_btn(
            "ai-import-rescan",
            t!("ai_settings.rescan"),
            BtnKind::Ghost,
            Some(IconName::RefreshCw),
            true,
            app.ai_import_scanning,
            cx.listener(move |this, _, _, cx| {
                if is_cc {
                    this.import_from_cc_switch(cx);
                } else {
                    this.import_from_magpie(cx);
                }
            }),
        ));
    }

    let mut panel = tonal_well()
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border))
        .p(px(SPACE_CARD))
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .pb(px(SPACE_WELL))
                .border_b_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .child(action_btn(
                    "ai-import-back",
                    t!("ai_settings.back_to_list"),
                    BtnKind::Ghost,
                    Some(IconName::ArrowLeft),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.close_ai_json_import(cx);
                    }),
                ))
                .child(header_right),
        );

    if is_json_mode {
        panel = panel.child(
            v_flex()
                .w_full()
                .gap(px(SPACE_1))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("ai_settings.paste_json_hint")),
                )
                .child(Textarea::new(&app.ai_json_import_input).h(px(104.)))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_end()
                        .child(action_btn(
                            "ai-json-parse-preview",
                            t!("ai_settings.parse_preview"),
                            BtnKind::Secondary,
                            Some(IconName::Search),
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.parse_ai_json_import_preview(cx);
                            }),
                        )),
                ),
        );
    } else if app.ai_import_scanning {
        panel = panel.child(notice_banner(
            IconName::RefreshCw,
            PillTone::Accent,
            t!("ai_settings.scanning_readonly", source = source_label),
        ));
    } else if let Some(ref found_path) = app.ai_import_found_path {
        panel = panel.child(
            h_flex()
                .w_full()
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(7.))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().ink_2))
                        .flex_shrink_0()
                        .child(t!("ai_settings.source_file_readonly")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(found_path.clone()),
                ),
        );
    }

    if let Some(ref err) = app.ai_json_import_error {
        panel = panel.child(notice_banner(IconName::CircleX, PillTone::Rose, err.clone()));
    }

    if !app.ai_import_skipped.is_empty() {
        let skipped_summary = app
            .ai_import_skipped
            .iter()
            .take(3)
            .map(|s| format!("{}（{}）", s.name, s.reason))
            .collect::<Vec<_>>()
            .join(" · ");
        let extra = if app.ai_import_skipped.len() > 3 {
            t!("ai_settings.skipped_more", count = app.ai_import_skipped.len()).into_owned()
        } else {
            String::new()
        };
        panel = panel.child(notice_banner(
            IconName::Info,
            PillTone::Neutral,
            t!(
                "ai_settings.skipped_banner",
                summary = skipped_summary,
                extra = extra
            ),
        ));
    }

    if !app.ai_json_preview.is_empty() {
        let mut checklist = v_flex().w_full().gap(px(SPACE_2)).child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_2))
                        .child(t!(
                            "ai_settings.discovered_selected",
                            found = parsed_count,
                            selected = selected_count
                        )),
                )
                .child(action_btn(
                    "ai-json-toggle-all",
                    if all_selected { t!("ai_settings.deselect_all") } else { t!("ai_settings.select_all") },
                    BtnKind::Ghost,
                    None,
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.toggle_all_ai_json_preview(!all_selected, cx);
                    }),
                )),
        );

        for (idx, item) in app.ai_json_preview.iter().enumerate() {
            let checked = app.ai_json_selected.contains(&idx);
            let exists = config_matches_existing(&app.snapshot.config.ai_configs, &item.config);
            let needs_key =
                item.config.provider.requires_api_key() && item.config.api_key.trim().is_empty();
            let masked_key = mask_api_key(&item.config.api_key);
            let candidates = app
                .ai_import_available_models
                .get(&item.id)
                .cloned()
                .unwrap_or_default();

            let is_magpie_gw = item.id == MAGPIE_GATEWAY_IMPORT_ID;
            let mut badges = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
            if is_magpie_gw {
                badges = badges.child(pill(t!("ai_settings.badge_local_gateway_rec"), PillTone::Ok));
            }
            badges = badges
                .child(pill(item.config.provider.label(), PillTone::Accent))
                .child(pill(api_style_label(item.config.api_style), PillTone::Neutral));
            if exists {
                badges = badges.child(pill(t!("ai_settings.badge_imported"), PillTone::Ok));
            }
            if needs_key {
                badges = badges.child(pill(t!("ai_settings.badge_needs_key"), PillTone::Ochre));
            }

            let model_str = if item.config.model.trim().is_empty() {
                t!("ai_settings.model_missing").into_owned()
            } else {
                item.config.model.trim().to_string()
            };
            let meta_line = if masked_key.is_empty() {
                format!(
                    "{model_str} · {}",
                    truncate_chars(&item.config.effective_endpoint(), 44)
                )
            } else {
                format!(
                    "{model_str} · {masked_key} · {}",
                    truncate_chars(&item.config.effective_endpoint(), 36)
                )
            };

            let mut row_card = v_flex()
                .w_full()
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(if checked {
                    pal().indigo_border
                } else {
                    pal().border_soft
                }))
                .gap(px(SPACE_2))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(px(200.))
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(
                                    Checkbox::new(SharedString::from(format!("ai-imp-chk-{idx}")))
                                        .checked(checked)
                                        .on_change(cx.listener(move |this, val: &bool, _, cx| {
                                            if *val {
                                                this.ai_json_selected.insert(idx);
                                            } else {
                                                this.ai_json_selected.remove(&idx);
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .gap(px(SPACE_1))
                                        .child(
                                            div()
                                                .text_size(px(FONT_UI_SM))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(pal().ink))
                                                .truncate()
                                                .child(item.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_size(px(FONT_MONO_META))
                                                .text_color(rgb(pal().ink_muted))
                                                .truncate()
                                                .child(meta_line),
                                        ),
                                ),
                        )
                        .child(badges),
                );

            if is_magpie_gw {
                row_card = row_card.child(
                    div()
                        .pl(px(24.))
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("ai_settings.magpie_gateway_desc")),
                );
            }

            if candidates.len() > 1 {
                let chip_limit = if is_magpie_gw { 8 } else { 6 };
                let mut model_chips = h_flex()
                    .w_full()
                    .pl(px(24.))
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(t!("ai_settings.model_prefix")),
                    );
                for (m_idx, m_name) in candidates.iter().take(chip_limit).enumerate() {
                    let is_cur = item.config.model.trim() == m_name.trim();
                    let m_pick = m_name.clone();
                    model_chips = model_chips.child(chip_btn(
                        SharedString::from(format!("ai-imp-m-{idx}-{m_idx}")),
                        m_name.clone(),
                        is_cur,
                        cx.listener(move |this, _, _, cx| {
                            this.select_ai_import_item_model(idx, m_pick.clone(), cx);
                        }),
                    ));
                }
                row_card = row_card.child(model_chips);
            }

            checklist = checklist.child(row_card);
        }

        panel = panel.child(checklist);
    }

    panel.child(
        h_flex()
            .w_full()
            .pt(px(SPACE_WELL))
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(action_btn(
                "ai-import-cancel",
                t!("ai_settings.cancel"),
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.close_ai_json_import(cx);
                }),
            ))
            .child(action_btn(
                "ai-import-confirm",
                t!("ai_settings.import_selected", count = selected_count),
                BtnKind::Primary,
                Some(IconName::Check),
                true,
                selected_count == 0,
                cx.listener(|this, _, window, cx| {
                    this.confirm_ai_json_import(window, cx);
                }),
            )),
    )
}
