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
    action_btn, card_surface, icon_action_btn, notice_banner, pal, pill, spinner_action_btn,
    status_dot, tonal_well, BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META,
    FONT_UI_SM, MONO_FONT,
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
        .h(px(25.))
        .px(px(9.))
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
    let engine = cfg.organize_engine;

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .flex_wrap()
        .child(
            v_flex()
                .min_w_0()
                .gap(px(2.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child("AI 模型与整理引擎"),
                        )
                        .child(pill(
                            format!("{} 个配置", cfg.ai_configs.len()),
                            if cfg.ready_default_ai_config().is_some() {
                                PillTone::Ok
                            } else {
                                PillTone::Neutral
                            },
                        )),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("内置纯 Rust HTTP 模型引擎，支持多提供商配置、连通测试、拉取模型与 JSON 导入导出"),
                ),
        )
        .child(
            TabBar::new("st-org-engine-tabs")
                .segmented()
                .selected_index(engine_index(engine))
                .flex_shrink_0()
                .child(Tab::new().label("自动（优先内置）"))
                .child(Tab::new().label("内置 API"))
                .child(Tab::new().label("本机 CLI"))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.set_organize_engine(engine_from_index(*idx), cx);
                })),
        );

    let body: AnyElement = if app.ai_editor_open {
        render_ai_editor_view(app, compact, cx).into_any_element()
    } else if app.ai_json_import_open {
        render_json_import_view(app, cx).into_any_element()
    } else {
        render_ai_list_view(app, cx).into_any_element()
    };

    card_surface()
        .p(px(12.))
        .gap(px(10.))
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

    let engine_hint = match engine {
        OrganizeEngine::Auto => {
            if let Some(item) = cfg.ready_default_ai_config() {
                format!("当前生效：内置 API · {}", item.name)
            } else {
                "当前生效：无就绪内置模型，自动回退本机 CLI".to_string()
            }
        }
        OrganizeEngine::BuiltinApi => "仅使用下方配置的内置模型 API".to_string(),
        OrganizeEngine::LocalCli => "仅使用本机已安装的 CLI Agent".to_string(),
    };

    let mut right_actions = h_flex().items_center().gap(px(6.)).flex_wrap();
    if !cfg.ai_configs.is_empty() {
        right_actions = right_actions.child(action_btn(
            "ai-export-json",
            "导出 JSON",
            BtnKind::Ghost,
            Some(IconName::Copy),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.export_ai_configs_json(cx);
            }),
        ));
    }
    right_actions = right_actions
        .child(action_btn(
            "ai-import-cc-switch",
            "从 cc-switch 导入",
            BtnKind::Secondary,
            Some(IconName::Download),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.import_from_cc_switch(cx);
            }),
        ))
        .child(action_btn(
            "ai-import-magpie",
            "从 Magpie 导入",
            BtnKind::Secondary,
            Some(IconName::Download),
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.import_from_magpie(cx);
            }),
        ))
        .child(action_btn(
            "ai-open-json-import",
            "导入 JSON",
            BtnKind::Secondary,
            Some(IconName::Upload),
            true,
            false,
            cx.listener(|this, _, window, cx| {
                this.open_ai_json_import(window, cx);
            }),
        ))
        .child(action_btn(
            "ai-add-profile",
            "添加配置",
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
        .gap(px(8.))
        .flex_wrap()
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(engine_hint),
        )
        .child(right_actions);

    let mut col = v_flex().w_full().gap(px(8.)).child(toolbar);

    if cfg.ai_configs.is_empty() {
        col = col.child(
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .p(px(14.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .flex_wrap()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(220.))
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(FONT_UI_SM))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(pal().ink))
                                        .child("尚未配置内置 AI 模型"),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .text_color(rgb(pal().ink_muted))
                                        .child("支持 OpenAI、Claude、Gemini、DeepSeek、Kimi、Qwen、Zhipu、MiniMax、Ollama 与兼容网关。"),
                                ),
                        ),
                ),
        );
    } else {
        let mut rows = v_flex().w_full().gap(px(6.));
        for item in &cfg.ai_configs {
            let is_def = default_id.as_deref() == Some(item.id.as_str());
            let is_ready = item.config.is_ready();
            let needs_key =
                item.config.provider.requires_api_key() && item.config.api_key.trim().is_empty();
            let testing_this = app.ai_testing_id.as_deref() == Some(item.id.as_str());
            let test_res = app.ai_test_results.get(&item.id);
            let masked_key = mask_api_key(&item.config.api_key);
            let model_display = if item.config.model.trim().is_empty() {
                "未填模型"
            } else {
                item.config.model.trim()
            };

            let mut title_row = h_flex()
                .items_center()
                .gap(px(6.))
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
                title_row = title_row.child(pill("默认", PillTone::Ok));
            }
            if needs_key {
                title_row = title_row.child(pill("需补填 Key", PillTone::Ochre));
            }
            if let Some(tr) = test_res {
                let badge = if tr.ok {
                    pill(format!("连通 {}ms", tr.latency_ms), PillTone::Ok)
                } else {
                    pill(
                        format!("失败 · {}", truncate_chars(&tr.message, 28)),
                        PillTone::Rose,
                    )
                };
                title_row = title_row.child(badge);
            }

            let mut sub_parts = vec![
                item.config.provider.label().to_string(),
                model_display.to_string(),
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
                    "设为默认",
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
                    if testing_this { "测试中" } else { "测试" },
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
                    "编辑",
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
                    "删除",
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
                    .px(px(11.))
                    .py(px(8.))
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
                    .gap(px(10.))
                    .flex_wrap()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(220.))
                            .items_center()
                            .gap(px(9.))
                            .child(status_dot(if is_ready {
                                pal().ok_dot
                            } else {
                                pal().ochre
                            }))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.))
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
        .pb(px(6.))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .child(action_btn(
            "ai-editor-back",
            "返回列表",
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
                    "编辑 AI 模型配置"
                } else {
                    "添加 AI 模型配置"
                }),
        );

    // Provider preset chips
    let mut provider_chips = h_flex().w_full().items_center().gap(px(5.)).flex_wrap();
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
        .child(field_label("配置名称"))
        .child(
            Input::new(&app.ai_form_name_input)
                .h(px(30.))
                .cleanable(true)
                .aria_label("配置名称"),
        );

    let model_field = v_flex()
        .flex_1()
        .min_w(px(240.))
        .gap(px(4.))
        .child(field_label("默认模型"))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(6.))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&app.ai_form_model_input)
                            .h(px(30.))
                            .cleanable(true)
                            .aria_label("默认模型"),
                    ),
                )
                .child(spinner_action_btn(
                    "ai-form-fetch-models",
                    if app.ai_form_fetching_models {
                        "拉取中"
                    } else {
                        "拉取模型"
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
        v_flex().w_full().gap(px(8.)).child(name_field).child(model_field)
    } else {
        h_flex()
            .w_full()
            .items_start()
            .gap(px(10.))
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

    let key_label = if provider.requires_api_key() {
        "API Key / Auth Token"
    } else {
        "API Key（可选，Ollama / 免鉴权网关可留空）"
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
        v_flex().w_full().gap(px(8.)).child(endpoint_field).child(key_field)
    } else {
        h_flex()
            .w_full()
            .items_start()
            .gap(px(10.))
            .child(endpoint_field)
            .child(key_field)
    };

    let mut form = tonal_well()
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border))
        .p(px(12.))
        .gap(px(10.))
        .child(drill_header)
        .child(
            v_flex()
                .w_full()
                .gap(px(5.))
                .child(field_label("提供商"))
                .child(provider_chips),
        )
        .child(row1);

    // Fetched /models picker chips
    if !app.ai_form_fetched_models.is_empty() {
        let mut model_chips = h_flex().w_full().items_center().gap(px(5.)).flex_wrap();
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
                        .child(format!(
                            "已发现 {} 个可用模型（点击快速填入，也可手动输入任意模型 ID）",
                            app.ai_form_fetched_models.len()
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
                .gap(px(5.))
                .child(field_label("API 风格"))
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
                    .gap(px(5.))
                    .child(field_label("鉴权方式"))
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
        .px(px(4.))
        .py(px(4.))
        .rounded(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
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
                .child("高级选项（推理强度 · 输出上限 · 代理 · TLS）"),
        );

    let mut proxy_ctrl = div().w(px(236.)).child(
        Input::new(&app.ai_form_proxy_input)
            .h(px(28.))
            .cleanable(true)
            .disabled(!app.ai_form_proxy_enabled)
            .aria_label("代理 URL"),
    );
    if !app.ai_form_proxy_enabled {
        proxy_ctrl = proxy_ctrl.opacity(0.6);
    }

    let mut adv_body = v_flex()
        .w_full()
        .pt(px(6.))
        .gap(px(9.))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(16.))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(5.))
                        .child(field_label("推理强度"))
                        .child(chip_btn(
                            "ai-reason-default",
                            "默认",
                            app.ai_form_reasoning == AiReasoningLevel::Default,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::Default, cx);
                            }),
                        ))
                        .child(chip_btn(
                            "ai-reason-low",
                            "低",
                            app.ai_form_reasoning == AiReasoningLevel::Low,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::Low, cx);
                            }),
                        ))
                        .child(chip_btn(
                            "ai-reason-medium",
                            "中",
                            app.ai_form_reasoning == AiReasoningLevel::Medium,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::Medium, cx);
                            }),
                        ))
                        .child(chip_btn(
                            "ai-reason-high",
                            "高",
                            app.ai_form_reasoning == AiReasoningLevel::High,
                            cx.listener(|this, _, _, cx| {
                                this.set_ai_form_reasoning(AiReasoningLevel::High, cx);
                            }),
                        )),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(field_label("Max Output Tokens"))
                        .child(
                            div().w(px(108.)).child(
                                Input::new(&app.ai_form_max_tokens_input)
                                    .h(px(28.))
                                    .cleanable(true)
                                    .aria_label("最大输出 Token"),
                            ),
                        ),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(10.))
                .flex_wrap()
                .child(
                    Checkbox::new("ai-form-proxy-chk")
                        .checked(app.ai_form_proxy_enabled)
                        .label("启用代理")
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.ai_form_proxy_enabled = *checked;
                            this.invalidate_ai_form_test_result();
                            cx.notify();
                        })),
                )
                .child(proxy_ctrl),
        );

    let mut flags_row = h_flex().w_full().items_center().gap(px(14.)).flex_wrap();
    if show_skip_tls {
        flags_row = flags_row.child(
            Checkbox::new("ai-form-skip-tls-chk")
                .checked(app.ai_form_skip_tls_verify)
                .label("跳过 TLS 证书校验（仅自签网关）")
                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                    this.ai_form_skip_tls_verify = *checked;
                    this.invalidate_ai_form_test_result();
                    cx.notify();
                })),
        );
    }
    flags_row = flags_row.child(
        Checkbox::new("ai-form-default-chk")
            .checked(app.ai_form_is_default)
            .label("设为默认内置模型")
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
            if testing_form { "测试中…" } else { "测试连接" },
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
                    .gap(px(5.))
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
                            .child(format!("连接成功 · {}ms", tr.latency_ms)),
                    ),
            );
        } else {
            let err_copy = tr.message.clone();
            test_cluster = test_cluster.child(
                h_flex()
                    .items_center()
                    .gap(px(5.))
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
                        "复制错误信息",
                        IconName::Copy,
                        BtnKind::Ghost,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(err_copy.clone()));
                            this.show_toast("已复制脱敏后的错误信息", cx);
                        }),
                    )),
            );
        }
    }

    form.child(
        h_flex()
            .w_full()
            .pt(px(8.))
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
                        "取消",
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
                        if is_edit { "保存修改" } else { "保存" },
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
        .gap(px(6.))
        .child(pill(source_label.clone(), PillTone::Accent))
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_focal))
                .child(if is_json_mode {
                    "导入 AI 模型配置（JSON）".to_string()
                } else {
                    format!("从 {source_label} 导入 AI 模型配置")
                }),
        );
    if !is_json_mode {
        let is_cc = source_label == "cc-switch";
        header_right = header_right.child(action_btn(
            "ai-import-rescan",
            "重新扫描",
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
        .p(px(12.))
        .gap(px(10.))
        .child(
            h_flex()
                .w_full()
                .pb(px(6.))
                .border_b_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .child(action_btn(
                    "ai-import-back",
                    "返回列表",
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
                .gap(px(5.))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("粘贴单条配置、配置数组或 { \"configs\": [...] } / { \"aiConfigs\": [...] }，先解析预览再勾选确认导入（自动过滤 CLI-only 项）。"),
                )
                .child(Textarea::new(&app.ai_json_import_input).h(px(104.)))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_end()
                        .child(action_btn(
                            "ai-json-parse-preview",
                            "解析预览",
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
            format!("正在以只读模式扫描本机 {source_label} 配置…"),
        ));
    } else if let Some(ref found_path) = app.ai_import_found_path {
        panel = panel.child(
            h_flex()
                .w_full()
                .px(px(9.))
                .py(px(6.))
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
                        .child("来源文件（只读）"),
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
            format!(" 等共 {} 项", app.ai_import_skipped.len())
        } else {
            String::new()
        };
        panel = panel.child(notice_banner(
            IconName::Info,
            PillTone::Neutral,
            format!("已跳过不可用项：{skipped_summary}{extra}"),
        ));
    }

    if !app.ai_json_preview.is_empty() {
        let mut checklist = v_flex().w_full().gap(px(6.)).child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_2))
                        .child(format!(
                            "已发现 {parsed_count} 项 · 已选 {selected_count} 项"
                        )),
                )
                .child(action_btn(
                    "ai-json-toggle-all",
                    if all_selected { "取消全选" } else { "全选" },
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
            let mut badges = h_flex().items_center().gap(px(5.)).flex_wrap();
            if is_magpie_gw {
                badges = badges.child(pill("本地网关 · 推荐", PillTone::Ok));
            }
            badges = badges
                .child(pill(item.config.provider.label(), PillTone::Accent))
                .child(pill(api_style_label(item.config.api_style), PillTone::Neutral));
            if exists {
                badges = badges.child(pill("已导入", PillTone::Ok));
            }
            if needs_key {
                badges = badges.child(pill("需补填 Key", PillTone::Ochre));
            }

            let model_str = if item.config.model.trim().is_empty() {
                "未填模型"
            } else {
                item.config.model.trim()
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
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(if checked {
                    pal().indigo_border
                } else {
                    pal().border_soft
                }))
                .gap(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(px(200.))
                                .items_center()
                                .gap(px(8.))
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
                                        .gap(px(2.))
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
                        .child("直连 Magpie 统一网关，自动复用多源路由与免费/OAuth 模型；导入后可在编辑页点「拉取模型」获取全部路由模型。"),
                );
            }

            if candidates.len() > 1 {
                let chip_limit = if is_magpie_gw { 8 } else { 6 };
                let mut model_chips = h_flex()
                    .w_full()
                    .pl(px(24.))
                    .items_center()
                    .gap(px(5.))
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child("模型："),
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
            .pt(px(6.))
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(action_btn(
                "ai-import-cancel",
                "取消",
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
                format!("导入所选 ({selected_count})"),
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
