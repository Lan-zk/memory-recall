//! View 5: Data, Sync, Privacy Settings & Collapsed-by-Default Developer Inspector.
//!
//! Product language rule: NO L0/L1/L2, FTS5, WAL, SQL, or MCP trace jargon appears
//! anywhere outside the collapsed `开发者透视（高级 · 底层引擎）` panel.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{
    auto_mode_from_index, auto_mode_index, format_bytes, format_run_time, format_sql_meta,
    format_tokens_k, format_usage_label, humanize_sql_error, organize_run_can_rollback,
    organize_run_status, organize_run_summary, short_hhmmss, step_value,
    uninstall_agent_artifact_tags, uninstall_has_removable, uninstall_summary_subtitle,
    usage_ratio, ActiveView, DevTab, ProjectTab,
};
use crate::theme::{
    action_btn, agent_chip, agent_short_name, card_surface, notice_banner, pal,
    parse_theme_preference, pill, spinner_action_btn, status_dot, tonal_well, BtnKind, PillTone,
    ThemePreference, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_BODY, FONT_MONO_META,
    FONT_PAGE_TITLE, FONT_UI_SM, MONO_FONT,
};
use crate::views::ai_settings::render_ai_models_card;
use memory_core::{AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeScope};

pub fn render_settings_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let header = h_flex()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px(px(18.))
        .bg(rgb(pal().bg_soft))
        .border_b_1()
        .border_color(rgb(pal().border))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(FONT_PAGE_TITLE))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal().ink_focal))
                .child("设置"),
        )
        .child(spinner_action_btn(
            "st-sync-all",
            if app.is_syncing {
                "同步中…"
            } else {
                "增量同步全部"
            },
            BtnKind::Primary,
            Some(IconName::RefreshCw),
            false,
            app.is_syncing,
            false,
            cx.listener(|this, _, _, cx| {
                this.run_sync_all(cx);
            }),
        ));

    let appearance_card = render_appearance_card(app, cx);
    let ai_models_card = render_ai_models_card(app, compact, cx);
    let adapters_card = render_adapters_card(app, compact, cx);
    let custom_import_card = render_custom_source_card(app, cx);
    let privacy_card = render_privacy_card(app, cx);
    let backup_card = render_backup_card(app, cx);
    let split_row = if compact {
        v_flex().w_full().gap(px(10.)).child(privacy_card).child(backup_card)
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(10.))
            .child(privacy_card)
            .child(backup_card)
    };
    let auto_card = render_auto_organize_card(app, compact, cx);
    let uninstall_section = render_uninstall_section(app, cx);
    let dev_card = render_dev_inspector_card(app, compact, cx);

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(header)
        .child(
            v_flex()
                .id("settings-scroll")
                .flex_1()
                .min_h_0()
                .px(px(18.))
                .py(px(14.))
                .pb(px(32.))
                .gap(px(14.))
                .overflow_y_scroll()
                .track_scroll(&app.settings_scroll_handle)
                // NOTE: child order matters — `AI_CARD_SCROLL_IX` (= 1) targets `ai_models_card`,
                // `AUTO_CARD_SCROLL_IX` (= 5) targets `auto_card`.
                .child(appearance_card)
                .child(ai_models_card)
                .child(adapters_card)
                .child(custom_import_card)
                .child(split_row)
                .child(auto_card)
                .child(uninstall_section)
                .child(dev_card),
        )
}

fn render_appearance_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let pref = parse_theme_preference(&app.snapshot.config.ui.theme);
    let minimize_to_tray = app.snapshot.config.ui.minimize_to_tray;

    card_surface()
        .p(px(12.))
        .gap(px(10.))
        .child(
            h_flex()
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
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_focal))
                                .child("外观与托盘"),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child("云母静室外框透出系统原生磨砂，主工作区保持实底清晰阅读"),
                        ),
                )
                .child(
                    TabBar::new("st-theme-mode-tabs")
                        .segmented()
                        .selected_index(pref.index())
                        .flex_shrink_0()
                        .child(Tab::new().label("跟随系统"))
                        .child(Tab::new().label("浅色"))
                        .child(Tab::new().label("深色"))
                        .on_click(cx.listener(|this, idx: &usize, window, cx| {
                            this.set_theme_preference(ThemePreference::from_index(*idx), window, cx);
                        })),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .pt(px(8.))
                .border_t_1()
                .border_color(rgb(pal().border_soft))
                .child(
                    v_flex()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(pal().ink))
                                .child("关闭主窗口时驻留菜单栏 / 系统托盘"),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child("左键托盘图标随时打开实时微胶囊，右键查看菜单或退出"),
                        ),
                )
                .child(
                    Switch::new("st-minimize-to-tray")
                        .checked(minimize_to_tray)
                        .color(Hsla::from(rgb(pal().ok_switch)))
                        .accessibility_label("关闭主窗口时驻留托盘")
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_minimize_to_tray(*checked, cx);
                        })),
                ),
        )
}

fn auto_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let el = div()
        .id(id.into())
        .h(px(26.))
        .px(px(10.))
        .rounded_full()
        .border_1()
        .border_color(rgb(if active { pal().indigo_border } else { pal().border }))
        .bg(rgb(if active {
            pal().indigo_wash
        } else if disabled {
            pal().bg_well
        } else {
            pal().bg_card
        }))
        .text_color(rgb(if disabled {
            pal().ink_disabled
        } else if active {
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
        .flex_shrink_0();
    if disabled {
        return el.cursor_default().child(label.into());
    }
    el.cursor_pointer()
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

fn auto_row_label(text: &'static str) -> Div {
    div()
        .w(px(62.))
        .flex_shrink_0()
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal().ink_2))
        .child(text)
}

fn step_btn(
    id: SharedString,
    glyph: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(22.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(pal().border))
        .bg(rgb(pal().bg_card))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(px(14.))
        .text_color(rgb(pal().ink_2))
        .hover(|s| s.bg(rgb(pal().bg_hover)).border_color(rgb(pal().border_strong)))
        .on_click(on_click)
        .child(glyph)
}

#[allow(clippy::too_many_arguments)]
fn cfg_stepper(
    id: &'static str,
    label: &'static str,
    value_text: String,
    cur: usize,
    min: usize,
    max: usize,
    step: i64,
    set: fn(&mut AutoOrganizeConfig, usize),
    cx: &mut Context<MemoryRecallApp>,
) -> Div {
    h_flex()
        .w(px(214.))
        .h(px(32.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(rgb(pal().bg_soft))
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_2))
                .child(label),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .flex_shrink_0()
                .child(step_btn(
                    SharedString::from(format!("{id}-dec")),
                    "−",
                    cx.listener(move |this, _, _, cx| {
                        let v = step_value(cur, -step, min, max);
                        this.save_auto_organize_config(|c| set(c, v), cx);
                    }),
                ))
                .child(
                    div()
                        .min_w(px(40.))
                        .text_center()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child(value_text),
                )
                .child(step_btn(
                    SharedString::from(format!("{id}-inc")),
                    "+",
                    cx.listener(move |this, _, _, cx| {
                        let v = step_value(cur, step, min, max);
                        this.save_auto_organize_config(|c| set(c, v), cx);
                    }),
                )),
        )
}

fn render_auto_organize_card(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let cfg = &app.snapshot.config.auto_organize;
    let mode = cfg.mode;
    let off = mode == AutoOrganizeMode::Off;
    let running = app.auto_cancel.is_some();
    let usage = &app.snapshot.daily_organize_usage;

    // ---- Header: title + 3-way mode segmented control --------------------------------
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
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("自动整理记忆"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("新对话积累后，按上方所选整理引擎（内置 API 或本机 CLI）在后台增量更新简报与记忆"),
                ),
        )
        .child(
            TabBar::new("st-auto-mode-tabs")
                .segmented()
                .selected_index(auto_mode_index(mode))
                .flex_shrink_0()
                .child(Tab::new().label("自动整理并生效"))
                .child(Tab::new().label("仅提醒"))
                .child(Tab::new().label("关闭"))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.set_auto_organize_mode(auto_mode_from_index(*idx), cx);
                })),
        );

    let mut card = card_surface().p(px(12.)).gap(px(9.)).child(header);

    // ---- Quota / auth pause banner ----------------------------------------------------
    if let Some(reason) = cfg
        .paused_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        card = card.child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(10.))
                .child(
                    notice_banner(
                        IconName::TriangleAlert,
                        PillTone::Ochre,
                        format!(
                            "已暂停自动整理：{}",
                            memory_core::truncate_chars(reason, 56)
                        ),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(action_btn(
                    "st-auto-resume",
                    "恢复自动整理",
                    BtnKind::Ochre,
                    None,
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.resume_auto_organize(cx);
                    }),
                )),
        );
    }

    // ---- Compact controls (auto-saved) ------------------------------------------------
    let cur_agent = cfg
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let mut agent_row = h_flex().flex_1().min_w_0().items_center().gap(px(6.)).flex_wrap();
    agent_row = agent_row.child(auto_chip(
        "st-auto-agent-auto",
        "自动选可用",
        cur_agent.is_none(),
        false,
        cx.listener(|this, _, _, cx| {
            this.save_auto_organize_config(|c| c.agent_id = None, cx);
        }),
    ));
    for id in ["claude", "codex", "opencode", "dsh"] {
        let available = app
            .snapshot
            .cli_agents
            .iter()
            .any(|a| a.id.eq_ignore_ascii_case(id) && a.available);
        agent_row = agent_row.child(auto_chip(
            SharedString::from(format!("st-auto-agent-{id}")),
            agent_short_name(id),
            cur_agent.as_deref() == Some(id),
            !available,
            cx.listener(move |this, _, _, cx| {
                this.save_auto_organize_config(|c| c.agent_id = Some(id.to_string()), cx);
            }),
        ));
    }

    let preset_agent = app
        .snapshot
        .cli_agents
        .iter()
        .find(|a| Some(a.id.to_ascii_lowercase()) == cur_agent && a.available)
        .or_else(|| app.snapshot.cli_agents.iter().find(|a| a.available));
    let cur_model = cfg.model.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let mut model_row = h_flex().flex_1().min_w_0().items_center().gap(px(6.)).flex_wrap();
    model_row = model_row.child(auto_chip(
        "st-auto-model-default",
        "默认高质量",
        cur_model.is_none(),
        false,
        cx.listener(|this, _, window, cx| {
            this.set_auto_model(None, window, cx);
        }),
    ));
    if let Some(ag) = preset_agent {
        for m in ag.models.iter().filter(|m| m.as_str() != "default").take(3) {
            let m_set = m.clone();
            model_row = model_row.child(auto_chip(
                SharedString::from(format!("st-auto-model-{m}")),
                m.clone(),
                cur_model == Some(m.as_str()),
                false,
                cx.listener(move |this, _, window, cx| {
                    this.set_auto_model(Some(m_set.clone()), window, cx);
                }),
            ));
        }
    }
    model_row = model_row.child(
        div().w(px(150.)).flex_shrink_0().child(
            Input::new(&app.auto_model_input)
                .h(px(26.))
                .cleanable(true)
                .aria_label("自定义模型名称"),
        ),
    );

    let effort_idx = match cfg.effort.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("low") | Some("minimal") => 0,
        Some("high") | Some("xhigh") | Some("max") => 2,
        _ => 1,
    };
    let scope_idx = if cfg.scope == AutoOrganizeScope::PinnedOnly { 1 } else { 0 };

    let effort_scope_row = h_flex()
        .w_full()
        .items_center()
        .gap(px(22.))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .child(auto_row_label("思考强度"))
                .child(
                    TabBar::new("st-auto-effort-tabs")
                        .segmented()
                        .selected_index(effort_idx)
                        .child(Tab::new().label("低"))
                        .child(Tab::new().label("中"))
                        .child(Tab::new().label("高"))
                        .on_click(cx.listener(|this, idx: &usize, _, cx| {
                            let e = match *idx {
                                0 => "low",
                                2 => "high",
                                _ => "medium",
                            };
                            this.save_auto_organize_config(|c| c.effort = Some(e.to_string()), cx);
                        })),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .child(auto_row_label("范围"))
                .child(
                    TabBar::new("st-auto-scope-tabs")
                        .segmented()
                        .selected_index(scope_idx)
                        .child(Tab::new().label("常用项目"))
                        .child(Tab::new().label("仅置顶项目"))
                        .on_click(cx.listener(|this, idx: &usize, _, cx| {
                            let scope = if *idx == 1 {
                                AutoOrganizeScope::PinnedOnly
                            } else {
                                AutoOrganizeScope::Curated
                            };
                            this.save_auto_organize_config(|c| c.scope = scope, cx);
                        })),
                ),
        );

    let mut controls = tonal_well()
        .bg(rgb(pal().bg_soft))
        .p(px(11.))
        .gap(px(9.))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(8.))
                .child(auto_row_label("后台 Agent").mt(px(5.)))
                .child(agent_row),
        )
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(8.))
                .child(auto_row_label("模型").mt(px(5.)))
                .child(model_row),
        )
        .child(effort_scope_row);
    if off {
        controls = controls.opacity(0.55);
    }
    card = card.child(controls);

    // ---- Collapsible: thresholds & daily caps + today's usage meter -------------------
    let adv_open = app.auto_advanced_open;
    let usage_label = format_usage_label(usage);
    let adv_trigger = div()
        .id("st-auto-adv-toggle")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .px(px(4.))
        .py(px(5.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.auto_advanced_open = !this.auto_advanced_open;
            cx.notify();
        }))
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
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
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().ink_2))
                        .child("触发阈值与每日上限"),
                ),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .whitespace_nowrap()
                .child(usage_label.clone()),
        );

    let ratio = usage_ratio(usage);
    let adv_content = v_flex()
        .w_full()
        .pt(px(6.))
        .gap(px(9.))
        .child(
            h_flex()
                .w_full()
                .gap(px(8.))
                .flex_wrap()
                .child(cfg_stepper(
                    "st-auto-ev",
                    "新对话条数 ≥",
                    cfg.min_new_events.to_string(),
                    cfg.min_new_events,
                    1,
                    80,
                    2,
                    |c, v| c.min_new_events = v,
                    cx,
                ))
                .child(cfg_stepper(
                    "st-auto-ss",
                    "会话数 ≥",
                    cfg.min_new_sessions.to_string(),
                    cfg.min_new_sessions,
                    1,
                    10,
                    1,
                    |c, v| c.min_new_sessions = v,
                    cx,
                ))
                .child(cfg_stepper(
                    "st-auto-nm",
                    "原生记忆 ≥",
                    cfg.min_new_native_memories.to_string(),
                    cfg.min_new_native_memories,
                    1,
                    10,
                    1,
                    |c, v| c.min_new_native_memories = v,
                    cx,
                ))
                .child(cfg_stepper(
                    "st-auto-idle",
                    "空闲（分钟）",
                    cfg.idle_minutes.to_string(),
                    cfg.idle_minutes as usize,
                    1,
                    240,
                    5,
                    |c, v| c.idle_minutes = v as u64,
                    cx,
                ))
                .child(cfg_stepper(
                    "st-auto-cd",
                    "冷却（小时）",
                    cfg.cooldown_hours.to_string(),
                    cfg.cooldown_hours as usize,
                    1,
                    72,
                    1,
                    |c, v| c.cooldown_hours = v as u64,
                    cx,
                ))
                .child(cfg_stepper(
                    "st-auto-runs",
                    "每日次数",
                    cfg.max_runs_per_day.to_string(),
                    cfg.max_runs_per_day,
                    1,
                    30,
                    1,
                    |c, v| c.max_runs_per_day = v,
                    cx,
                ))
                .child(cfg_stepper(
                    "st-auto-tok",
                    "每日 token",
                    format_tokens_k(cfg.max_daily_input_tokens as i64),
                    cfg.max_daily_input_tokens,
                    10_000,
                    400_000,
                    10_000,
                    |c, v| c.max_daily_input_tokens = v,
                    cx,
                )),
        )
        .child(
            v_flex()
                .gap(px(5.))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_2))
                                .child("今日用量"),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_2))
                                .child(usage_label),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(pal().bg_well))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(ratio.max(0.02)))
                                .rounded_full()
                                .bg(rgb(pal().indigo)),
                        ),
                ),
        );

    card = card.child(
        Collapsible::new()
            .w_full()
            .open(adv_open)
            .motion_id("st-auto-adv-collapse")
            .child(adv_trigger)
            .content(adv_content),
    );

    // ---- Recent runs ------------------------------------------------------------------
    let runs: Vec<_> = app.snapshot.recent_organize_runs.iter().take(5).collect();
    let mut runs_col = v_flex().w_full().gap(px(4.));
    runs_col = runs_col.child(
        h_flex()
            .items_baseline()
            .gap(px(7.))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink_2))
                    .child("最近自动整理记录"),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(runs.len().to_string()),
            ),
    );
    if runs.is_empty() {
        runs_col = runs_col.child(
            div()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(rgb(pal().bg_soft))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child("暂无整理记录。满足阈值后将在后台自动运行，结果会出现在这里。"),
        );
    }
    for run in runs {
        let (status_label, status_tone) = organize_run_status(run);
        let rolled_back = app.rolled_back_runs.contains(&run.id);
        let can_rollback = organize_run_can_rollback(run) && !rolled_back;
        let rid = run.id.clone();
        let proj = run.project.clone();
        let summary = organize_run_summary(run);
        let trigger_prefix = if run.trigger == "auto" { "" } else { "手动 · " };

        let action_slot: AnyElement = if can_rollback {
            action_btn(
                SharedString::from(format!("st-auto-rb-{rid}")),
                "撤回简报",
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.rollback_auto_run_brief(rid.clone(), proj.clone(), cx);
                }),
            )
            .into_any_element()
        } else if rolled_back {
            pill("已撤回", PillTone::Neutral).into_any_element()
        } else {
            div().into_any_element()
        };

        runs_col = runs_col.child(
            h_flex()
                .w_full()
                .h(px(34.))
                .px(px(10.))
                .rounded(px(8.))
                .bg(rgb(pal().bg_soft))
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(78.))
                        .flex_shrink_0()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(format_run_time(&run.created_at)),
                )
                .child(
                    div()
                        .w(px(if compact { 104. } else { 132. }))
                        .flex_shrink_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child(run.project.clone()),
                )
                .child(
                    div()
                        .w(px(62.))
                        .flex_shrink_0()
                        .child(pill(status_label, status_tone)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_2))
                        .child(format!("{trigger_prefix}{summary}")),
                )
                .child(
                    div()
                        .w(px(64.))
                        .flex_shrink_0()
                        .text_right()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(format!("{} tok", format_tokens_k(run.input_tokens))),
                )
                .child(
                    h_flex()
                        .w(px(76.))
                        .flex_shrink_0()
                        .justify_end()
                        .child(action_slot),
                ),
        );
    }
    card = card.child(runs_col);

    // ---- Footer: calm status + trial action ------------------------------------------
    let eligible_cnt = app
        .snapshot
        .auto_organize_candidates
        .iter()
        .filter(|c| c.eligible)
        .count();
    let status_text = if app.is_demo_mode {
        "演示数据 · 不会调用真实 CLI Agent".to_string()
    } else if running {
        "整理进行中，可在底部状态栏取消".to_string()
    } else {
        match mode {
            AutoOrganizeMode::Off => "已关闭 · 不会在后台调用 CLI Agent".to_string(),
            AutoOrganizeMode::Remind => "仅提醒 · 达到阈值时在项目页提示，不消耗 token".to_string(),
            AutoOrganizeMode::Auto if eligible_cnt > 0 => {
                format!("待命 · {eligible_cnt} 个项目已满足条件")
            }
            AutoOrganizeMode::Auto => "待命 · 每 5 分钟检查一次".to_string(),
        }
    };
    card = card.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .flex_wrap()
            .child(
                div()
                    .min_w_0()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child(status_text),
            )
            .child(spinner_action_btn(
                "st-auto-trial",
                if running { "整理中…" } else { "立即检查并试跑一次" },
                BtnKind::Secondary,
                Some(IconName::Sparkles),
                true,
                running,
                false,
                cx.listener(|this, _, _, cx| {
                    this.spawn_auto_organize_tick(true, cx);
                }),
            )),
    );

    card
}

fn render_adapters_card(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let cols = if compact { 2 } else { 3 };
    let mut grid = v_flex().gap(px(8.));
    let mut row = h_flex().w_full().gap(px(8.));

    for (idx, ag) in app.snapshot.connect_agents.iter().enumerate() {
        let stats = app.snapshot.sources.iter().find(|s| s.source == ag.agent);
        let sess_cnt = stats.map(|s| s.session_count).unwrap_or(0);
        let ev_cnt = stats.map(|s| s.event_count).unwrap_or(0);
        let has_data = ag.detected || sess_cnt > 0;
        let src_id = ag.agent.clone();

        // Borderless tonal well inside card (NO nested bordered cards!)
        let cell = tonal_well()
            .flex_1()
            .min_w(px(180.))
            .p(px(8.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap(px(3.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(status_dot(if has_data { pal().ok_dot } else { pal().dot_idle }))
                                    .child(
                                        div()
                                            .text_size(px(FONT_UI_SM))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal().ink))
                                            .child(ag.display_name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(pal().ink_muted))
                                    .child(if has_data {
                                        format!("{sess_cnt} 会话 / {ev_cnt} 条")
                                    } else {
                                        "本机未安装".to_string()
                                    }),
                            ),
                    )
                    .child(spinner_action_btn(
                        SharedString::from(format!("st-rescan-{src_id}")),
                        if app.syncing_source.as_deref() == Some(src_id.as_str()) {
                            "扫描中…"
                        } else {
                            "重扫"
                        },
                        BtnKind::Secondary,
                        None,
                        true,
                        app.syncing_source.as_deref() == Some(src_id.as_str()),
                        !has_data || app.is_syncing,
                        cx.listener(move |this, _, _, cx| {
                            this.rescan_single_source(src_id.clone(), cx);
                        }),
                    )),
            );

        row = row.child(cell);
        if (idx + 1) % cols == 0 || idx + 1 == app.snapshot.connect_agents.len() {
            grid = grid.child(row);
            row = h_flex().w_full().gap(px(8.));
        }
    }

    card_surface()
        .p(px(11.))
        .gap(px(8.))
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
                        .text_color(rgb(pal().ink))
                        .child("本地来源"),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            Switch::new("st-watch-switch")
                                .checked(app.snapshot.config.watch_enabled)
                                .color(Hsla::from(rgb(pal().ok_switch)))
                                .accessibility_label("文件监听")
                                .on_change(cx.listener(|this, val: &bool, _, cx| {
                                    this.set_watch_enabled(*val, cx);
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(pal().ink_2))
                                .child("文件监听"),
                        ),
                ),
        )
        .child(grid)
}

fn render_custom_source_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut existing = v_flex().gap(px(6.));
    for rs in &app.snapshot.registered_sources {
        let rid = rs.id.clone();
        existing = existing.child(
            h_flex()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(rgb(pal().bg_soft))
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_1()
                        .items_center()
                        .gap(px(8.))
                        .child(pill(rs.name.clone(), PillTone::Accent))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(rs.path.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_shrink_0()
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(format!("{} 条", rs.event_count)),
                        )
                        .child(action_btn(
                            SharedString::from(format!("rs-del-{rid}")),
                            "移除",
                            BtnKind::Ghost,
                            Some(IconName::Trash),
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.remove_custom_source(rid.clone(), cx);
                            }),
                        )),
                ),
        );
    }

    card_surface()
        .p(px(11.))
        .gap(px(7.))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink))
                .child("导入自定义对话来源"),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    div().w(px(196.)).child(
                        Input::new(&app.custom_source_name_input)
                            .h(px(30.))
                            .aria_label("来源名称"),
                    ),
                )
                .child(
                    div().flex_1().min_w(px(220.)).child(
                        Input::new(&app.custom_source_path_input)
                            .h(px(30.))
                            .cleanable(true)
                            .aria_label("文件或目录路径"),
                    ),
                )
                .child(action_btn(
                    "st-import-custom",
                    "登记并导入",
                    BtnKind::Secondary,
                    Some(IconName::Upload),
                    false,
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.import_custom_source(window, cx);
                    }),
                )),
        )
        .child(existing)
}

fn render_privacy_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    card_surface()
        .flex_1()
        .min_w(px(260.))
        .p(px(11.))
        .gap(px(7.))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink))
                .child("隐私、脱敏与引导"),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink_2))
                        .child("暂停采集"),
                )
                .child(
                    Switch::new("st-privacy-pause")
                        .checked(app.snapshot.config.privacy_paused)
                        .color(Hsla::from(rgb(pal().ok_switch)))
                        .accessibility_label("暂停采集")
                        .on_change(cx.listener(|this, val: &bool, _, cx| {
                            this.set_privacy_paused(*val, cx);
                        })),
                ),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .line_height(px(16.))
                .text_color(rgb(pal().ink_muted))
                .child("自动脱敏：Bearer · sk- · ghp_ · api_key · password · PEM"),
        )
        .child(
            h_flex().child(action_btn(
                "st-restore-onb",
                "重新显示引导条",
                BtnKind::Secondary,
                Some(IconName::Info),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.show_onboarding = true;
                    this.set_view(ActiveView::Conversations);
                    cx.notify();
                }),
            )),
        )
}

fn render_backup_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let db_path = app.home.db_path().to_string_lossy().into_owned();
    let db_size = format_bytes(app.snapshot.overview.db_size_bytes);

    card_surface()
        .flex_1()
        .min_w(px(260.))
        .p(px(11.))
        .gap(px(7.))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink))
                .child("备份与数据边界"),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .line_height(px(17.))
                .text_color(rgb(pal().ink_muted))
                .child(format!("本地存储 · {db_size}")),
        )
        .child(
            div()
                .px(px(9.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(rgb(pal().bg_well))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_2))
                .truncate()
                .child(db_path),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .flex_wrap()
                .child(action_btn(
                    "st-backup-db",
                    "创建快照备份",
                    BtnKind::Secondary,
                    Some(IconName::ShieldCheck),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.create_db_backup(cx);
                    }),
                ))
                .child(action_btn(
                    "st-export-json",
                    "导出 JSON 快照",
                    BtnKind::Secondary,
                    Some(IconName::Download),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.export_json_snapshot(cx);
                    }),
                )),
        )
}

fn render_uninstall_section(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let plan = app.snapshot.uninstall_plan.as_ref();
    let open = app.uninstall_card_open;
    let subtitle = uninstall_summary_subtitle(plan);
    let agent_cnt = plan.map(|p| p.agents.len()).unwrap_or(0);
    let watch_active = plan.map(|p| p.watch_active).unwrap_or(false);
    let cli_paths: &[String] = plan.map(|p| p.cli_paths.as_slice()).unwrap_or(&[]);
    let data_size = plan.map(|p| p.data_size_bytes).unwrap_or(0);
    let has_removable = uninstall_has_removable(plan, app.uninstall_purge_data);

    let trigger = div()
        .id("st-uninstall-toggle")
        .w_full()
        .px(px(14.))
        .py(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.uninstall_card_open = !this.uninstall_card_open;
            if this.uninstall_card_open {
                this.request_settings_scroll_bottom();
            }
            cx.notify();
        }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child("卸载 Memory Recall"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(subtitle),
                ),
        )
        .child(
            Icon::new(if open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .small()
            .text_color(rgb(pal().ink_muted))
            .flex_shrink_0(),
        );

    // Row 1: Agent integrations (clickable to expand exact MCP/Skill/Hook paths)
    let mut agent_chips = h_flex().items_center().gap(px(5.)).flex_wrap();
    if let Some(p) = plan {
        for ag in &p.agents {
            agent_chips = agent_chips.child(agent_chip(&ag.agent));
        }
    }

    let mut agents_block = v_flex().w_full().border_b_1().border_color(rgb(pal().border_soft));
    if agent_cnt > 0 {
        agents_block = agents_block.child(
            div()
                .id("uninst-agents-toggle")
                .w_full()
                .px(px(14.))
                .py(px(10.))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_soft)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.uninstall_agents_expanded = !this.uninstall_agents_expanded;
                    if this.uninstall_agents_expanded {
                        this.request_settings_scroll_bottom();
                    }
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(7.))
                        .flex_shrink_0()
                        .child(
                            Icon::new(if app.uninstall_agents_expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(pal().ink))
                                .child(format!("{agent_cnt} 个 Agent 的接入项")),
                        ),
                )
                .child(agent_chips),
        );

        if app.uninstall_agents_expanded {
            if let Some(p) = plan {
                let mut detail_rows = v_flex()
                    .w_full()
                    .px(px(14.))
                    .pl(px(34.))
                    .py(px(9.))
                    .bg(rgb(pal().bg_soft))
                    .border_t_1()
                    .border_color(rgb(pal().border_soft))
                    .gap(px(8.));

                for ag in &p.agents {
                    let mut paths_col = v_flex().gap(px(3.));
                    for (kind, path_opt) in [
                        ("MCP", ag.mcp_config_path.as_deref()),
                        ("Skill", ag.skill_path.as_deref()),
                        ("Hooks", ag.hook_config_path.as_deref()),
                    ] {
                        if let Some(path) = path_opt {
                            paths_col = paths_col.child(
                                h_flex()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .w(px(38.))
                                            .flex_shrink_0()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_MONO_META))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(pal().ink_muted))
                                            .child(kind),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_MONO_META))
                                            .text_color(rgb(pal().ink_2))
                                            .child(path.to_string()),
                                    ),
                            );
                        }
                    }

                    detail_rows = detail_rows.child(
                        v_flex()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(FONT_CAPTION))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal().ink))
                                            .child(ag.display_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_size(px(FONT_MONO_META))
                                            .text_color(rgb(pal().ink_muted))
                                            .child(uninstall_agent_artifact_tags(ag)),
                                    ),
                            )
                            .child(paths_col),
                    );
                }

                agents_block = agents_block.child(detail_rows);
            }
        }
    } else {
        agents_block = agents_block.child(
            h_flex()
                .w_full()
                .px(px(14.))
                .py(px(10.))
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(Icon::new(IconName::Plug).small().text_color(rgb(pal().ink_muted)))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(pal().ink))
                                .child("Agent 接入项（MCP / Skill / Hooks）"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("未检测到"),
                ),
        );
    }

    // Row 2: CLI entrypoint in PATH
    let cli_right: AnyElement = if cli_paths.is_empty() {
        div()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(pal().ink_muted))
            .flex_shrink_0()
            .child("未检测到")
            .into_any_element()
    } else {
        let mut col = v_flex().flex_1().min_w_0().items_end().gap(px(2.));
        for p in cli_paths {
            col = col.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_right()
                    .truncate()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_2))
                    .child(p.clone()),
            );
        }
        col.into_any_element()
    };
    let cli_row = h_flex()
        .w_full()
        .px(px(14.))
        .py(px(10.))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_shrink_0()
                .child(Icon::new(IconName::Terminal).small().text_color(rgb(pal().ink_2)))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink))
                        .child("PATH 中的 mrecall 命令行工具"),
                ),
        )
        .child(cli_right);

    // Row 3: Background watch status
    let watch_row = h_flex()
        .w_full()
        .px(px(14.))
        .py(px(10.))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_shrink_0()
                .child(Icon::new(IconName::Activity).small().text_color(rgb(pal().ink_2)))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink))
                        .child("后台实时监听（Watch）"),
                ),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(if watch_active { pal().ink_2 } else { pal().ink_muted }))
                .flex_shrink_0()
                .child(if watch_active {
                    "实时监听将会停止"
                } else {
                    "未开启"
                }),
        );

    // Checkbox row (unchecked by default)
    let purge_row = h_flex()
        .w_full()
        .px(px(14.))
        .py(px(10.))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(10.))
        .flex_wrap()
        .child(
            Checkbox::new("uninst-purge-chk")
                .checked(app.uninstall_purge_data)
                .label("同时删除本地数据目录（~/.memory-recall）")
                .on_change(cx.listener(|this, val: &bool, _, cx| {
                    this.uninstall_purge_data = *val;
                    cx.notify();
                })),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(if app.uninstall_purge_data {
                    pal().rose
                } else {
                    pal().ink_muted
                }))
                .child(if data_size > 0 {
                    format!("数据库 {}", format_bytes(data_size))
                } else {
                    "默认保留".to_string()
                }),
        );

    let reassurance = if app.uninstall_purge_data {
        "将永久删除本地数据库、配置与备份（无法撤销）。各 Agent 原始历史不受影响。"
    } else if watch_active {
        "本地数据库、备份与各 Agent 原始历史默认保留。实时监听将会停止。"
    } else {
        "本地数据库、备份与各 Agent 原始历史默认保留。"
    };

    let footer = h_flex()
        .w_full()
        .px(px(14.))
        .py(px(11.))
        .bg(rgb(pal().bg_soft))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .flex_wrap()
        .child(
            div()
                .flex_1()
                .min_w(px(220.))
                .text_size(px(FONT_CAPTION))
                .line_height(px(16.))
                .text_color(rgb(if app.uninstall_purge_data {
                    pal().rose
                } else {
                    pal().ink_muted
                }))
                .child(reassurance),
        )
        .child(spinner_action_btn(
            "uninst-cta",
            if app.is_uninstalling { "卸载中…" } else { "卸载" },
            BtnKind::DangerSolid,
            Some(IconName::Trash),
            false,
            app.is_uninstalling,
            !has_removable,
            cx.listener(|this, _, window, cx| {
                this.open_uninstall_confirm_dialog(window, cx);
            }),
        ));

    let mut content = v_flex()
        .w_full()
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .child(agents_block)
        .child(cli_row)
        .child(watch_row)
        .child(purge_row);

    if let Some(ref hint) = app.uninstall_completed_hint {
        content = content.child(
            div()
                .px(px(14.))
                .pt(px(10.))
                .child(notice_banner(IconName::CircleCheck, PillTone::Ok, hint.clone())),
        );
    }
    content = content.child(footer);

    v_flex()
        .w_full()
        .pt(px(6.))
        .gap(px(8.))
        .child(
            div()
                .px(px(2.))
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_focal))
                .child("卸载"),
        )
        .child(
            card_surface().p(px(0.)).overflow_hidden().w_full().child(
                Collapsible::new()
                    .w_full()
                    .open(open)
                    .motion_id("uninstall-card-collapse")
                    .child(trigger)
                    .content(content),
            ),
        )
}

fn render_dev_inspector_card(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let open = app.dev_inspector_open;
    let tab_idx = match app.dev_tab {
        DevTab::Tiers => 0,
        DevTab::Sql => 1,
        DevTab::Mcp => 2,
    };

    let trigger = div()
        .id("st-dev-toggle")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .cursor_pointer()
        .rounded(px(8.))
        .p(px(4.))
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.dev_inspector_open = !this.dev_inspector_open;
            if this.dev_inspector_open {
                if this.sql_result.is_none() && this.sql_error.is_none() {
                    this.run_readonly_sql(cx);
                }
                this.request_settings_scroll_bottom();
            }
            cx.notify();
        }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink))
                        .child("开发者透视（高级 · 底层引擎）"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child("L0/L1/L2 指标 · 只读 SQL · MCP 日志"),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .flex_shrink_0()
                .child(pill(if open { "收起" } else { "展开" }, PillTone::Neutral))
                .child(
                    Icon::new(if open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .small()
                    .text_color(rgb(pal().ink_muted)),
                ),
        );

    let panel_body = match app.dev_tab {
        DevTab::Tiers => render_dev_tiers(app, compact, cx).into_any_element(),
        DevTab::Sql => render_dev_sql(app, cx).into_any_element(),
        DevTab::Mcp => render_dev_mcp(app, cx).into_any_element(),
    };

    let content = v_flex()
        .w_full()
        .min_w_0()
        .pt(px(9.))
        .mt(px(6.))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .gap(px(9.))
        .child(
            h_flex().w_full().child(
                TabBar::new("dev-inspector-tabs")
                    .segmented()
                    .selected_index(tab_idx)
                    .child(Tab::new().label("三层引擎（L0 / L1 / L2）"))
                    .child(Tab::new().label("只读 SQL 控制台"))
                    .child(Tab::new().label("MCP 实时调用"))
                    .on_click(cx.listener(|this, idx: &usize, _, cx| {
                        this.dev_tab = match *idx {
                            0 => DevTab::Tiers,
                            1 => {
                                if this.sql_result.is_none() && this.sql_error.is_none() {
                                    this.run_readonly_sql(cx);
                                }
                                DevTab::Sql
                            }
                            _ => {
                                this.reload_snapshot(cx);
                                DevTab::Mcp
                            }
                        };
                        cx.notify();
                    })),
            ),
        )
        .child(div().w_full().min_w_0().child(panel_body));

    card_surface().p(px(11.)).w_full().child(
        Collapsible::new()
            .w_full()
            .open(open)
            .motion_id("dev-inspector-collapse")
            .child(trigger)
            .content(content),
    )
}

fn render_dev_tiers(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let l0_cnt = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l0")
        .count();
    let l1_cnt = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l1")
        .count();
    let ov = &app.snapshot.overview;

    let tier_well = |icon: IconName,
                     title: &'static str,
                     metric: String,
                     sub: String,
                     footer: Option<AnyElement>| {
        let mut w = tonal_well()
            .flex_1()
            .min_w(px(180.))
            .bg(rgb(pal().bg_well))
            .gap(px(6.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(Icon::new(icon).xsmall().text_color(rgb(pal().ink_2)))
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink))
                            .child(title),
                    ),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink))
                    .child(metric),
            )
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child(sub),
            );
        if let Some(f) = footer {
            w = w.child(div().mt(px(4.)).child(f));
        }
        w
    };

    let c1 = tier_well(
        IconName::Layers,
        "L0 热缓存（0-Hop）",
        format!("{l0_cnt} 份项目简报"),
        "开场直接装载，低 Token 占用".to_string(),
        Some(
            h_flex()
                .child(action_btn(
                    "dv-l0-go",
                    "前往项目记忆",
                    BtnKind::Ghost,
                    Some(IconName::ArrowUpRight),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.open_project(this.active_project.clone(), ProjectTab::Context, cx);
                    }),
                ))
                .into_any_element(),
        ),
    );
    let c2 = tier_well(
        IconName::BookOpen,
        "L1 高气味索引（1-Hop）",
        format!("{l1_cnt} 条卡片 / {} 主会话", ov.total_sessions),
        format!(
            "待审 {} · 冲突 {} · 交接 {}",
            ov.pending_memories, ov.conflict_memories, ov.total_handoffs
        ),
        Some(
            h_flex()
                .child(spinner_action_btn(
                    "dv-l1-distill",
                    if app.is_distilling {
                        "提炼中…"
                    } else {
                        "从当前项目提炼"
                    },
                    BtnKind::Secondary,
                    Some(IconName::Sparkles),
                    true,
                    app.is_distilling,
                    app.active_project.is_empty(),
                    cx.listener(|this, _, _, cx| {
                        this.distill_active_project(cx);
                    }),
                ))
                .into_any_element(),
        ),
    );
    let c3 = tier_well(
        IconName::Database,
        "L2 不可变事件日志",
        format!("{} 条事件", ov.total_events),
        format!(
            "SQLite WAL + FTS5 Bigram · {} 表 · {}",
            app.snapshot.schema_tables.len(),
            format_bytes(ov.db_size_bytes)
        ),
        None,
    );

    let grid = if compact {
        v_flex().w_full().gap(px(8.)).child(c1).child(c2).child(c3)
    } else {
        h_flex().w_full().items_stretch().gap(px(10.)).child(c1).child(c2).child(c3)
    };

    v_flex().w_full().pb(px(12.)).gap(px(8.)).child(grid).child(
        div()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(pal().ink_muted))
            .child("来源：自动提炼 · 对话「记住」· MCP 沉淀"),
    )
}

fn render_dev_sql(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut wrap = v_flex().w_full().min_w_0().gap(px(8.)).child(
        h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .flex_wrap()
            .child(
                div().flex_1().min_w(px(260.)).child(
                    Input::new(&app.sql_query_input)
                        .h(px(30.))
                        .aria_label("只读 SQL 查询"),
                ),
            )
            .child(action_btn(
                "dv-sql-run",
                "运行",
                BtnKind::Primary,
                Some(IconName::Database),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.run_readonly_sql(cx);
                }),
            ))
            .child(action_btn(
                "dv-sql-test-del",
                "测试 DELETE 拦截",
                BtnKind::Secondary,
                Some(IconName::ShieldCheck),
                true,
                false,
                cx.listener(|this, _, window, cx| {
                    this.test_sql_write_rejection(window, cx);
                }),
            )),
    );

    if let Some(ref err) = app.sql_error {
        wrap = wrap
            .child(notice_banner(
                IconName::CircleX,
                PillTone::Rose,
                humanize_sql_error(err),
            ))
            .child(
                h_flex().child(action_btn(
                    "dv-sql-restore",
                    "恢复安全示例查询",
                    BtnKind::Secondary,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.restore_sample_sql(window, cx);
                    }),
                )),
            );
    }

    if let Some(ref res) = app.sql_result {
        let mut table = v_flex()
            .id("sql-result-scroll")
            .w_full()
            .rounded(px(8.))
            .bg(rgb(pal().bg_card))
            .border_1()
            .border_color(rgb(pal().border))
            .overflow_x_scrollbar();

        // Header row
        let mut head = h_flex()
            .w_full()
            .bg(rgb(pal().bg_well))
            .border_b_1()
            .border_color(rgb(pal().border))
            .px(px(10.))
            .py(px(6.))
            .gap(px(12.));
        for col in &res.columns {
            head = head.child(
                div()
                    .flex_1()
                    .min_w(px(96.))
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink_2))
                    .child(col.clone()),
            );
        }
        table = table.child(head);

        for (r_idx, r) in res.rows.iter().enumerate() {
            let mut tr = h_flex()
                .w_full()
                .bg(rgb(if r_idx % 2 == 1 { pal().bg_soft } else { pal().bg_card }))
                .border_b_1()
                .border_color(rgb(pal().border_soft))
                .px(px(10.))
                .py(px(5.))
                .gap(px(12.));
            for val in r {
                tr = tr.child(
                    div()
                        .flex_1()
                        .min_w(px(96.))
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_BODY))
                        .text_color(rgb(pal().ink))
                        .child(val.clone()),
                );
            }
            table = table.child(tr);
        }

        wrap = wrap
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(format_sql_meta(res)),
            )
            .child(table);
    }

    wrap
}

fn render_dev_mcp(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut wrap = v_flex().gap(px(8.)).child(
        h_flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child("最近 MCP 工具调用记录（来自本地 SQLite）"),
            )
            .child(action_btn(
                "dv-mcp-refresh",
                "刷新",
                BtnKind::Secondary,
                Some(IconName::RefreshCw),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.reload_snapshot(cx);
                }),
            )),
    );

    if app.snapshot.mcp_traces.is_empty() {
        wrap = wrap.child(
            tonal_well()
                .bg(rgb(pal().bg_soft))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink_muted))
                        .child("暂无 MCP 调用记录。接入 Agent 并在会话中调用 memory_* 工具后将在此实时显示。"),
                ),
        );
        return wrap;
    }

    let mut table = v_flex()
        .id("mcp-traces-scroll")
        .w_full()
        .rounded(px(8.))
        .bg(rgb(pal().bg_card))
        .border_1()
        .border_color(rgb(pal().border))
        .overflow_x_scrollbar()
        .child(
            h_flex()
                .w_full()
                .bg(rgb(pal().bg_well))
                .border_b_1()
                .border_color(rgb(pal().border))
                .px(px(10.))
                .py(px(6.))
                .gap(px(10.))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_2))
                .child(div().w(px(68.)).flex_shrink_0().child("时间"))
                .child(div().w(px(110.)).flex_shrink_0().child("项目"))
                .child(div().w(px(148.)).flex_shrink_0().child("Tool"))
                .child(div().flex_1().min_w(px(160.)).child("参数 / 结果摘要"))
                .child(div().w(px(58.)).flex_shrink_0().child("耗时")),
        );

    for (idx, tr) in app.snapshot.mcp_traces.iter().take(20).enumerate() {
        table = table.child(
            h_flex()
                .w_full()
                .bg(rgb(if idx % 2 == 1 { pal().bg_soft } else { pal().bg_card }))
                .border_b_1()
                .border_color(rgb(pal().border_soft))
                .px(px(10.))
                .py(px(5.))
                .gap(px(10.))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(if tr.is_error { pal().rose } else { pal().ink }))
                .child(
                    div()
                        .w(px(68.))
                        .flex_shrink_0()
                        .text_color(rgb(pal().ink_muted))
                        .child(short_hhmmss(&tr.created_at)),
                )
                .child(
                    div()
                        .w(px(110.))
                        .flex_shrink_0()
                        .truncate()
                        .child(tr.project.clone().unwrap_or_else(|| "—".into())),
                )
                .child(
                    div()
                        .w(px(148.))
                        .flex_shrink_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr.tool_name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .truncate()
                        .text_color(rgb(if tr.is_error { pal().rose } else { pal().ink_2 }))
                        .child(format!("{} → {}", tr.args_json, tr.result_summary)),
                )
                .child(
                    div()
                        .w(px(58.))
                        .flex_shrink_0()
                        .text_color(rgb(pal().ink_muted))
                        .child(format!("{}ms", tr.duration_ms)),
                ),
        );
    }

    wrap.child(table)
}
