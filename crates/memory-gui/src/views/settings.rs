//! View 5: Settings — Scheme 2 "目录锚点长卷" (Sticky Inner TOC + Continuous Scroll Canvas).
//!
//! Groups (8 anchors):
//! 1. 系统偏好 (Appearance & Tray, App Version & Updates)
//! 2. 智能引擎 (AI Models & Engine, Auto-Organize Memories)
//! 3. 记忆数据 (Local Sources & Sync, with folded custom import & watcher troubleshooting)
//! 4. 安全维护 (Capture & Privacy, Local Data & Backups, Uninstall)

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::Input;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{
    auto_mode_from_index, auto_mode_index, filter_settings_anchors, format_bytes,
    format_run_time, format_tokens_k, format_usage_label, organize_run_can_rollback,
    organize_run_detail_summary, organize_run_status, organize_run_summary,
    resolve_active_settings_anchor, step_value, uninstall_agent_artifact_tags,
    uninstall_has_removable, uninstall_summary_subtitle, usage_ratio, AutoOrganizePreset,
    SettingsAnchor, UpdateUiState,
};
use crate::theme::{
    action_btn, agent_brand_icon, agent_chip, agent_dot_color, agent_short_name, card_surface,
    empty_state_card, info_tip, label_with_tip, mono_pill, notice_banner, pal,
    parse_theme_preference, pill, pill_with_icon, spinner_action_btn, tonal_well, BtnKind,
    PillTone, ThemePreference, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_PAGE_TITLE,
    FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3, SPACE_6, SPACE_CARD, SPACE_GROUP,
    SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION, SPACE_WELL,
};
use crate::views::ai_settings::render_ai_models_card;
use memory_core::{
    parse_language_preference, AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeScope,
    LanguagePreference, OrganizeEngine, UpdateSource, CURRENT_APP_VERSION,
};

fn group_title(group_idx: usize) -> String {
    match group_idx {
        0 => t!("settings_ui.toc_group_system").into_owned(),
        1 => t!("settings_ui.toc_group_ai").into_owned(),
        2 => t!("settings_ui.toc_group_data").into_owned(),
        _ => t!("settings_ui.toc_group_safety").into_owned(),
    }
}

fn anchor_label(anchor: SettingsAnchor) -> String {
    match anchor {
        SettingsAnchor::Appearance => t!("settings_ui.toc_appearance").into_owned(),
        SettingsAnchor::Updates => t!("settings_ui.toc_updates").into_owned(),
        SettingsAnchor::AiModels => t!("settings_ui.toc_ai_models").into_owned(),
        SettingsAnchor::AutoOrganize => t!("settings_ui.toc_auto_organize").into_owned(),
        SettingsAnchor::Sources => t!("settings_ui.toc_sources").into_owned(),
        SettingsAnchor::Privacy => t!("settings_ui.toc_privacy").into_owned(),
        SettingsAnchor::Backup => t!("settings_ui.toc_backup").into_owned(),
        SettingsAnchor::Uninstall => t!("settings_ui.toc_uninstall").into_owned(),
    }
}

/// Build the visible Settings anchors matching `app.settings_search_query` in display order.
pub fn visible_settings_anchors(app: &MemoryRecallApp) -> Vec<SettingsAnchor> {
    let ai_names = app
        .snapshot
        .config
        .ai_configs
        .iter()
        .map(|c| format!("{} {}", c.name, c.config.model))
        .collect::<Vec<_>>()
        .join(" ");
    let source_names = app
        .snapshot
        .connect_agents
        .iter()
        .map(|a| format!("{} {}", a.agent, a.display_name))
        .collect::<Vec<_>>()
        .join(" ");
    let custom_names = app
        .snapshot
        .registered_sources
        .iter()
        .map(|s| format!("{} {}", s.name, s.path))
        .collect::<Vec<_>>()
        .join(" ");

    let entries: Vec<(SettingsAnchor, String)> = SettingsAnchor::ALL
        .into_iter()
        .map(|anchor| {
            let extra = match anchor {
                SettingsAnchor::Appearance => t!("settings_ui.kw_appearance").into_owned(),
                SettingsAnchor::Updates => t!("settings_ui.kw_updates").into_owned(),
                SettingsAnchor::AiModels => format!(
                    "{} {ai_names}",
                    t!("settings_ui.kw_ai_models")
                ),
                SettingsAnchor::AutoOrganize => t!("settings_ui.kw_auto_organize").into_owned(),
                SettingsAnchor::Sources => format!(
                    "{} {} {source_names} {custom_names}",
                    t!("settings_ui.kw_sources"),
                    t!("settings_ui.kw_custom_import")
                ),
                SettingsAnchor::Privacy => t!("settings_ui.kw_privacy").into_owned(),
                SettingsAnchor::Backup => t!("settings_ui.kw_backup").into_owned(),
                SettingsAnchor::Uninstall => t!("settings_ui.kw_uninstall").into_owned(),
            };
            let hay = format!(
                "{} {} {}",
                group_title(anchor.group_index()),
                anchor_label(anchor),
                extra
            );
            (anchor, hay)
        })
        .collect();

    filter_settings_anchors(&app.settings_search_query, &entries)
}

/// Optional right-hand live status micro-badge for each TOC item: `(text, is_warn, is_ok)`.
fn toc_badge(app: &MemoryRecallApp, anchor: SettingsAnchor) -> Option<(String, bool, bool)> {
    let cfg = &app.snapshot.config;
    match anchor {
        SettingsAnchor::Appearance => {
            let label = match parse_theme_preference(&cfg.ui.theme) {
                ThemePreference::System => t!("settings_ui.toc_theme_system").into_owned(),
                ThemePreference::Light => t!("settings_ui.toc_theme_light").into_owned(),
                ThemePreference::Dark => t!("settings_ui.toc_theme_dark").into_owned(),
            };
            Some((label, false, false))
        }
        SettingsAnchor::Updates => match &app.update_state {
            UpdateUiState::Available(_) | UpdateUiState::ReadyToInstall { .. } => {
                Some((t!("settings_ui.toc_update_new").into_owned(), true, false))
            }
            UpdateUiState::Error(_) => Some((t!("settings_ui.upd_error").into_owned(), true, false)),
            _ => Some((format!("v{CURRENT_APP_VERSION}"), false, false)),
        },
        SettingsAnchor::AiModels => {
            let def_ok_ms = cfg
                .ready_default_ai_config()
                .and_then(|c| app.ai_test_results.get(&c.id))
                .filter(|r| r.ok)
                .map(|r| r.latency_ms);
            if let Some(ms) = def_ok_ms {
                Some((format!("{ms}ms"), false, true))
            } else if cfg.organize_engine == OrganizeEngine::BuiltinApi
                && cfg.ready_default_ai_config().is_none()
            {
                Some((t!("settings_ui.toc_ai_unready").into_owned(), true, false))
            } else {
                Some((cfg.ai_configs.len().to_string(), false, false))
            }
        }
        SettingsAnchor::AutoOrganize => {
            let usage = &app.snapshot.daily_organize_usage;
            let paused = cfg
                .auto_organize
                .paused_reason
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());
            if cfg.auto_organize.mode == AutoOrganizeMode::Off {
                Some((t!("settings_ui.toc_auto_off").into_owned(), false, false))
            } else {
                let runs_full = usage.runs_limit > 0 && usage.runs_today >= usage.runs_limit;
                let toks_full =
                    usage.tokens_limit > 0 && usage.input_tokens_today >= usage.tokens_limit;
                let warn = paused || runs_full || toks_full;
                Some((
                    format!("{}/{}", usage.runs_today, usage.runs_limit),
                    warn,
                    false,
                ))
            }
        }
        SettingsAnchor::Sources => {
            let detected_cnt = app
                .snapshot
                .connect_agents
                .iter()
                .filter(|ag| {
                    ag.detected
                        || app
                            .snapshot
                            .sources
                            .iter()
                            .any(|s| s.source == ag.agent && s.session_count > 0)
                })
                .count();
            Some((detected_cnt.to_string(), false, false))
        }
        SettingsAnchor::Privacy => {
            if cfg.privacy_paused {
                Some((t!("settings_ui.toc_paused").into_owned(), true, false))
            } else {
                Some((t!("settings_ui.toc_protected").into_owned(), false, true))
            }
        }
        SettingsAnchor::Backup => Some((
            format_bytes(app.snapshot.overview.db_size_bytes),
            false,
            false,
        )),
        SettingsAnchor::Uninstall => None,
    }
}

pub fn render_settings_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let visible_anchors = visible_settings_anchors(app);
    let handle = &app.settings_scroll_handle;
    let active_anchor = resolve_active_settings_anchor(
        &visible_anchors,
        app.settings_active_anchor,
        app.settings_anchor_from_click,
        handle.top_item(),
        handle.offset().y.as_f32(),
        handle.max_offset().y.as_f32(),
    );

    let scroll_pad = if compact {
        SPACE_PAGE_COMPACT
    } else {
        SPACE_PAGE
    };

    // CRITICAL: Each visible anchor card is a direct child of `settings-scroll` so
    // `ScrollHandle::scroll_to_top_of_item(ix)` and `top_item()` map 1:1 to `visible_anchors[ix]`.
    let mut scroll_col = v_flex()
        .id("settings-scroll")
        .flex_1()
        .h_full()
        .min_h_0()
        .min_w_0()
        .overflow_y_scroll()
        .track_scroll(&app.settings_scroll_handle)
        .on_scroll(cx.listener(|this, _, _, cx| {
            let mut changed = false;
            if this.settings_anchor_from_click {
                this.settings_anchor_from_click = false;
                changed = true;
            }
            let visible = visible_settings_anchors(this);
            let handle = &this.settings_scroll_handle;
            let next = resolve_active_settings_anchor(
                &visible,
                this.settings_active_anchor,
                this.settings_anchor_from_click,
                handle.top_item(),
                handle.offset().y.as_f32(),
                handle.max_offset().y.as_f32(),
            );
            if let Some(next_anchor) = next {
                if next_anchor != this.settings_active_anchor {
                    this.settings_active_anchor = next_anchor;
                    changed = true;
                }
            }
            if changed {
                cx.notify();
            }
        }))
        .items_center()
        .px(px(scroll_pad))
        .py(px(scroll_pad))
        .gap(px(SPACE_SECTION));

    if visible_anchors.is_empty() {
        scroll_col = scroll_col.child(
            div()
                .w_full()
                .max_w(px(780.))
                .flex_shrink_0()
                .child(empty_state_card(
                    IconName::Search,
                    t!("settings_ui.search_empty_title").into_owned(),
                    t!("settings_ui.search_empty_desc").into_owned(),
                    Some(
                        action_btn(
                            "st-search-empty-clear",
                            t!("settings_ui.search_clear").into_owned(),
                            BtnKind::Secondary,
                            Some(IconName::X),
                            true,
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.clear_settings_search(window, cx);
                            }),
                        )
                        .into_any_element(),
                    ),
                )),
        );
    } else {
        let mut last_group: Option<usize> = None;
        for anchor in &visible_anchors {
            let g_idx = anchor.group_index();
            let show_eyebrow = last_group != Some(g_idx);
            last_group = Some(g_idx);

            let card_el = render_anchor_card(app, *anchor, compact, cx);
            let mut slot = v_flex()
                .w_full()
                .max_w(px(780.))
                .flex_shrink_0()
                .gap(px(SPACE_2));
            if show_eyebrow {
                slot = slot.child(
                    div()
                        .px(px(SPACE_1))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_muted))
                        .child(format!("0{} · {}", g_idx + 1, group_title(g_idx))),
                );
            }
            scroll_col = scroll_col.child(slot.child(card_el));
        }
    }

    if compact {
        let mut chips_row = h_flex().w_full().items_center().gap(px(SPACE_1)).flex_wrap();
        for anchor in &visible_anchors {
            let a = *anchor;
            let active = active_anchor == Some(a);
            chips_row = chips_row.child(
                div()
                    .id(SharedString::from(format!("st-chip-{}", a.id_str())))
                    .aria_label(anchor_label(a))
                    .h(px(24.))
                    .px(px(SPACE_2))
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_settings_anchor(a, cx);
                    }))
                    .child(anchor_label(a)),
            );
        }

        let compact_header = v_flex()
            .w_full()
            .flex_shrink_0()
            .rounded_t(px(11.))
            .bg(rgb(pal().bg_soft))
            .border_b_1()
            .border_color(rgb(pal().border))
            .px(px(SPACE_PAGE_COMPACT))
            .py(px(SPACE_WELL))
            .gap(px(SPACE_2))
            .child(
                h_flex()
                    .w_full()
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
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(pal().ink_focal))
                                    .child(t!("settings_ui.title").into_owned()),
                            )
                            .when(app.snapshot.config.privacy_paused, |el| {
                                el.child(pill(
                                    t!("settings_ui.toc_paused").into_owned(),
                                    PillTone::Ochre,
                                ))
                            }),
                    )
                    .child(
                        div().w(px(210.)).flex_shrink_0().child(
                            Input::new(&app.settings_search_input)
                                .h(px(28.))
                                .cleanable(true)
                                .aria_label(t!("settings_ui.search_placeholder").into_owned())
                                .prefix(
                                    Icon::new(IconName::Search)
                                        .xsmall()
                                        .text_color(rgb(pal().ink_muted)),
                                ),
                        ),
                    ),
            )
            .when(!visible_anchors.is_empty(), |el| el.child(chips_row));

        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(compact_header)
            .child(scroll_col)
            .into_any_element()
    } else {
        let mut toc_list = v_flex()
            .id("settings-toc-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(SPACE_WELL))
            .pb(px(SPACE_CARD))
            .gap(px(SPACE_SECTION));

        for g_idx in 0..4 {
            let group_items: Vec<SettingsAnchor> = visible_anchors
                .iter()
                .copied()
                .filter(|a| a.group_index() == g_idx)
                .collect();
            if group_items.is_empty() {
                continue;
            }
            let mut g_col = v_flex().w_full().gap(px(SPACE_1)).child(
                div()
                    .px(px(SPACE_2))
                    .pb(px(SPACE_1))
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink_muted))
                    .child(group_title(g_idx)),
            );

            for a in group_items {
                let active = active_anchor == Some(a);
                let badge = toc_badge(app, a);
                let mut row = div()
                    .id(SharedString::from(format!("st-toc-{}", a.id_str())))
                    .aria_label(anchor_label(a))
                    .w_full()
                    .h(px(30.))
                    .px(px(SPACE_2))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(if active {
                        rgb(pal().indigo_border).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .bg(if active {
                        rgb(pal().bg_card).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .text_color(rgb(if active {
                        pal().indigo_active
                    } else {
                        pal().ink_2
                    }))
                    .text_size(px(FONT_UI_SM))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover)).text_color(rgb(pal().ink))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_settings_anchor(a, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(anchor_label(a)),
                    );

                if let Some((text, is_warn, is_ok)) = badge {
                    let badge_el = if is_warn {
                        div()
                            .h(px(18.))
                            .px(px(6.))
                            .rounded_full()
                            .bg(rgb(pal().ochre_soft))
                            .border_1()
                            .border_color(rgb(pal().ochre_subtle_border))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ochre))
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .child(text)
                    } else {
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if is_ok {
                                pal().ok
                            } else {
                                pal().ink_muted
                            }))
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .child(text)
                    };
                    row = row.child(badge_el);
                }
                g_col = g_col.child(row);
            }
            toc_list = toc_list.child(g_col);
        }

        let toc_rail = v_flex()
            .w(px(216.))
            .h_full()
            .flex_shrink_0()
            .rounded_l(px(11.))
            .bg(rgb(pal().bg_soft))
            .border_r_1()
            .border_color(rgb(pal().border))
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .p(px(SPACE_CARD))
                    .pb(px(SPACE_WELL))
                    .gap(px(SPACE_WELL))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_2))
                            .child(
                                div()
                                    .text_size(px(FONT_PAGE_TITLE))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(pal().ink_focal))
                                    .child(t!("settings_ui.title").into_owned()),
                            )
                            .when(app.snapshot.config.privacy_paused, |el| {
                                el.child(pill(
                                    t!("settings_ui.toc_paused").into_owned(),
                                    PillTone::Ochre,
                                ))
                            }),
                    )
                    .child(
                        Input::new(&app.settings_search_input)
                            .h(px(28.))
                            .cleanable(true)
                            .aria_label(t!("settings_ui.search_placeholder").into_owned())
                            .prefix(
                                Icon::new(IconName::Search)
                                    .xsmall()
                                    .text_color(rgb(pal().ink_muted)),
                            ),
                    ),
            )
            .child(toc_list);

        h_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .items_stretch()
            .overflow_hidden()
            .child(toc_rail)
            .child(scroll_col)
            .into_any_element()
    }
}

fn render_anchor_card(
    app: &MemoryRecallApp,
    anchor: SettingsAnchor,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    match anchor {
        SettingsAnchor::Appearance => render_appearance_card(app, cx).into_any_element(),
        SettingsAnchor::Updates => render_updates_card(app, cx).into_any_element(),
        SettingsAnchor::AiModels => render_ai_models_card(app, compact, cx).into_any_element(),
        SettingsAnchor::AutoOrganize => {
            render_auto_organize_card(app, compact, cx).into_any_element()
        }
        SettingsAnchor::Sources => render_adapters_card(app, compact, cx).into_any_element(),
        SettingsAnchor::Privacy => render_privacy_card(app, cx).into_any_element(),
        SettingsAnchor::Backup => render_backup_card(app, cx).into_any_element(),
        SettingsAnchor::Uninstall => render_uninstall_section(app, cx).into_any_element(),
    }
}

fn render_appearance_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let pref = parse_theme_preference(&app.snapshot.config.ui.theme);
    let lang_pref = parse_language_preference(&app.snapshot.config.ui.language);
    let minimize_to_tray = app.snapshot.config.ui.minimize_to_tray;

    card_surface()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child(t!("settings_ui.appearance_title").into_owned()),
                )
                .child(
                    TabBar::new("st-theme-mode-tabs")
                        .segmented()
                        .selected_index(pref.index())
                        .flex_shrink_0()
                        .child(Tab::new().label(t!("settings_ui.theme_system").into_owned()))
                        .child(Tab::new().label(t!("settings_ui.theme_light").into_owned()))
                        .child(Tab::new().label(t!("settings_ui.theme_dark").into_owned()))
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
                .gap(px(SPACE_3))
                .pt(px(SPACE_WELL))
                .border_t_1()
                .border_color(rgb(pal().border_soft))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().ink))
                        .child(t!("settings.appearance.lang_label").into_owned()),
                )
                .child(
                    TabBar::new("st-language-mode-tabs")
                        .segmented()
                        .selected_index(lang_pref.index())
                        .flex_shrink_0()
                        .child(Tab::new().label(t!("settings.appearance.lang_system").into_owned()))
                        .child(Tab::new().label("简体中文"))
                        .child(Tab::new().label("English"))
                        .on_click(cx.listener(|this, idx: &usize, window, cx| {
                            this.set_language_preference(
                                LanguagePreference::from_index(*idx),
                                window,
                                cx,
                            );
                        })),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .pt(px(SPACE_WELL))
                .border_t_1()
                .border_color(rgb(pal().border_soft))
                .child(label_with_tip(
                    "st-tip-tray",
                    t!("settings_ui.minimize_to_tray").into_owned(),
                    t!("settings_ui.tip_tray").into_owned(),
                    FONT_UI_SM,
                    FontWeight::MEDIUM,
                    pal().ink,
                ))
                .child(
                    Switch::new("st-minimize-to-tray")
                        .checked(minimize_to_tray)
                        .color(Hsla::from(rgb(pal().ok_switch)))
                        .accessibility_label(t!("settings_ui.minimize_to_tray").into_owned())
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_minimize_to_tray(*checked, cx);
                        })),
                ),
        )
}

fn render_updates_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let auto_check = app.snapshot.config.ui.auto_check_updates;
    let is_checking = matches!(app.update_state, UpdateUiState::Checking);
    let badge_has_version = matches!(app.update_state, UpdateUiState::Idle);

    let (badge_label, badge_tone) = match &app.update_state {
        UpdateUiState::Idle => (format!("v{CURRENT_APP_VERSION}"), PillTone::Neutral),
        UpdateUiState::Checking => (t!("settings_ui.upd_checking").into_owned(), PillTone::Accent),
        UpdateUiState::UpToDate => (t!("settings_ui.upd_up_to_date").into_owned(), PillTone::Ok),
        UpdateUiState::Available(info) => (
            t!("settings_ui.upd_available", version = info.version.as_str()).into_owned(),
            PillTone::Ochre,
        ),
        UpdateUiState::Downloading { info, .. } => (
            t!("settings_ui.upd_downloading", version = info.version.as_str()).into_owned(),
            PillTone::Accent,
        ),
        UpdateUiState::Installing { info } => (
            t!("settings_ui.upd_installing", version = info.version.as_str()).into_owned(),
            PillTone::Accent,
        ),
        UpdateUiState::ReadyToInstall { info, .. } => (
            t!("settings_ui.upd_ready", version = info.version.as_str()).into_owned(),
            PillTone::Ok,
        ),
        UpdateUiState::Error(_) => (t!("settings_ui.upd_error").into_owned(), PillTone::Rose),
    };

    let mut card = card_surface()
        .gap(px(SPACE_WELL))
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
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child(t!("settings_ui.upd_title").into_owned()),
                        )
                        .when(!badge_has_version, |el| {
                            el.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(p.ink_muted))
                                    .child(format!("v{CURRENT_APP_VERSION}")),
                            )
                        })
                        .child(pill(badge_label, badge_tone)),
                )
                .child(spinner_action_btn(
                    "st-update-check",
                    if is_checking {
                        t!("settings_ui.upd_checking").into_owned()
                    } else {
                        t!("settings_ui.upd_check_btn").into_owned()
                    },
                    BtnKind::Secondary,
                    Some(IconName::RefreshCw),
                    true,
                    is_checking,
                    matches!(
                        app.update_state,
                        UpdateUiState::Downloading { .. } | UpdateUiState::Installing { .. }
                    ),
                    cx.listener(|this, _, _, cx| {
                        this.check_for_updates_action(false, cx);
                    }),
                )),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .pt(px(SPACE_WELL))
                .border_t_1()
                .border_color(rgb(p.border_soft))
                .child(label_with_tip(
                    "st-tip-upd-auto",
                    t!("settings_ui.upd_auto_check_short").into_owned(),
                    t!("settings_ui.tip_upd_auto").into_owned(),
                    FONT_UI_SM,
                    FontWeight::MEDIUM,
                    p.ink,
                ))
                .child(
                    Switch::new("st-auto-check-updates")
                        .checked(auto_check)
                        .color(Hsla::from(rgb(p.ok_switch)))
                        .accessibility_label(t!("settings_ui.upd_auto_check_short").into_owned())
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_auto_check_updates(*checked, cx);
                        })),
                ),
        );

    match &app.update_state {
        UpdateUiState::Available(info) => {
            let notes_preview = if info.notes.trim().is_empty() {
                t!("settings_ui.upd_no_notes").into_owned()
            } else {
                memory_core::truncate_chars(info.notes.trim(), 320)
            };
            let info_dl = info.clone();
            let skip_ver = info.version.clone();
            let url_open = info.html_url.clone();
            let has_asset = info.asset.is_some();
            card = card.child(
                v_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_soft))
                    .border_1()
                    .border_color(rgb(p.indigo_border))
                    .gap(px(SPACE_WELL))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(SPACE_GROUP))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(SPACE_2))
                                    .flex_wrap()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(SPACE_2))
                                            .child(
                                                div()
                                                    .text_size(px(FONT_UI_SM))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(p.ink_focal))
                                                    .child(
                                                        t!(
                                                            "settings_ui.upd_found_title",
                                                            title = info.title.as_str()
                                                        )
                                                        .into_owned(),
                                                    ),
                                            )
                                            .when(!info.source_label.is_empty(), |el| {
                                                el.child(pill(
                                                    info.source_label.clone(),
                                                    PillTone::Accent,
                                                ))
                                            }),
                                    )
                                    .when_some(info.asset.as_ref(), |el, asset| {
                                        el.child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_size(px(FONT_MONO_META))
                                                .text_color(rgb(p.ink_muted))
                                                .child(format!(
                                                    "{} · {}",
                                                    asset.name,
                                                    format_bytes(asset.size)
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .line_height(px(17.))
                                    .text_color(rgb(p.ink_2))
                                    .child(notes_preview),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_2))
                            .flex_wrap()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(SPACE_2))
                                    .child(action_btn(
                                        "st-update-download",
                                        if has_asset {
                                            t!("settings_ui.upd_install_now").into_owned()
                                        } else {
                                            t!("settings_ui.upd_no_asset").into_owned()
                                        },
                                        BtnKind::Primary,
                                        Some(IconName::Download),
                                        true,
                                        !has_asset,
                                        cx.listener(move |this, _, _, cx| {
                                            this.start_one_click_update(info_dl.clone(), cx);
                                        }),
                                    ))
                                    .child(action_btn(
                                        "st-update-details",
                                        t!("settings_ui.upd_details_btn").into_owned(),
                                        BtnKind::Ghost,
                                        Some(IconName::FileText),
                                        true,
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.open_update_modal(cx);
                                        }),
                                    ))
                                    .when(!url_open.is_empty(), |el| {
                                        el.child(action_btn(
                                            "st-update-open-gh",
                                            t!("settings_ui.upd_view_release").into_owned(),
                                            BtnKind::Ghost,
                                            Some(IconName::ExternalLink),
                                            true,
                                            false,
                                            cx.listener(move |this, _, _, cx| {
                                                this.open_external_url(url_open.clone(), cx);
                                            }),
                                        ))
                                    }),
                            )
                            .child(action_btn(
                                "st-update-skip",
                                t!("settings_ui.upd_skip_version").into_owned(),
                                BtnKind::Ghost,
                                None,
                                true,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.skip_update_version(skip_ver.clone(), cx);
                                }),
                            )),
                    ),
            );
        }
        UpdateUiState::Downloading { info, progress } => {
            let ratio = if progress.total_bytes > 0 {
                (progress.downloaded_bytes as f32 / progress.total_bytes as f32).clamp(0.03, 1.0)
            } else {
                0.25
            };
            let pct = if progress.total_bytes > 0 {
                format!(
                    "{}%",
                    ((progress.downloaded_bytes as f64 / progress.total_bytes as f64) * 100.0)
                        .round() as u32
                )
            } else {
                t!("settings_ui.upd_dl_in_progress").into_owned()
            };
            card = card.child(
                v_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_soft))
                    .gap(px(SPACE_GROUP))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(SPACE_GROUP))
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.ink))
                                    .child(
                                        t!(
                                            "settings_ui.upd_dl_progress",
                                            version = info.version.as_str(),
                                            done = format_bytes(progress.downloaded_bytes),
                                            total = format_bytes(progress.total_bytes),
                                            pct = pct.as_str()
                                        )
                                        .into_owned(),
                                    ),
                            )
                            .child(action_btn(
                                "st-update-cancel-dl",
                                t!("common.cancel").into_owned(),
                                BtnKind::Ghost,
                                None,
                                true,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.cancel_update_download(cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(p.bg_well))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(ratio))
                                    .rounded_full()
                                    .bg(rgb(p.indigo)),
                            ),
                    ),
            );
        }
        UpdateUiState::Installing { info } => {
            card = card.child(
                h_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.indigo_soft))
                    .border_1()
                    .border_color(rgb(p.indigo_border))
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .child(Spinner::new().small().color(Hsla::from(rgb(p.indigo_active))))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.indigo_active))
                            .child(
                                t!("settings_ui.upd_installing", version = info.version.as_str())
                                    .into_owned(),
                            ),
                    ),
            );
        }
        UpdateUiState::ReadyToInstall { info, staged } => {
            let staged_apply = staged.clone();
            let sha_note = if staged.sha256_verified {
                t!("settings_ui.upd_sha_ok")
            } else {
                t!("settings_ui.upd_dl_done")
            };
            card = card.child(
                h_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.ok_soft))
                    .border_1()
                    .border_color(rgb(p.ok_border))
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.ok))
                            .child(
                                t!(
                                    "settings_ui.upd_ready_line",
                                    version = info.version.as_str(),
                                    note = sha_note.as_ref()
                                )
                                .into_owned(),
                            ),
                    )
                    .child(action_btn(
                        "st-update-install",
                        t!("settings_ui.upd_install_restart").into_owned(),
                        BtnKind::Ok,
                        Some(IconName::Check),
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.apply_update_action(staged_apply.clone(), cx);
                        }),
                    )),
            );
        }
        UpdateUiState::Error(msg) => {
            card = card
                .child(notice_banner(
                    IconName::TriangleAlert,
                    PillTone::Rose,
                    msg.clone(),
                ))
                .child(
                    h_flex()
                        .w_full()
                        .px(px(SPACE_3))
                        .py(px(SPACE_2))
                        .rounded(px(8.))
                        .bg(rgb(p.bg_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(p.ink_2))
                                .child(t!("settings_ui.upd_switch_source_hint").into_owned()),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_2))
                                .flex_wrap()
                                .child(
                                    TabBar::new("st-update-source-tabs")
                                        .segmented()
                                        .selected_index(match app.snapshot.config.ui.update_source {
                                            UpdateSource::Auto => 0,
                                            UpdateSource::Cnb => 1,
                                            UpdateSource::Github => 2,
                                        })
                                        .flex_shrink_0()
                                        .child(
                                            Tab::new().label(
                                                t!("settings_ui.upd_source_auto").into_owned(),
                                            ),
                                        )
                                        .child(
                                            Tab::new().label(
                                                t!("settings_ui.upd_source_cnb").into_owned(),
                                            ),
                                        )
                                        .child(Tab::new().label("GitHub"))
                                        .on_click(cx.listener(|this, idx: &usize, _, cx| {
                                            let src = match *idx {
                                                1 => UpdateSource::Cnb,
                                                2 => UpdateSource::Github,
                                                _ => UpdateSource::Auto,
                                            };
                                            this.set_update_source(src, cx);
                                        })),
                                )
                                .child(action_btn(
                                    "st-update-retry-src",
                                    t!("common.retry").into_owned(),
                                    BtnKind::Secondary,
                                    Some(IconName::RefreshCw),
                                    true,
                                    false,
                                    cx.listener(|this, _, _, cx| {
                                        this.check_for_updates_action(false, cx);
                                    }),
                                )),
                        ),
                );
        }
        _ => {}
    }

    card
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
                s.bg(rgb(pal().bg_hover))
                    .border_color(rgb(pal().border_strong))
            }
        })
        .on_click(on_click)
        .child(label.into())
}

fn auto_row_label(text: impl Into<SharedString>) -> Div {
    div()
        .w(px(62.))
        .h(px(26.))
        .flex()
        .items_center()
        .flex_shrink_0()
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal().ink_2))
        .child(text.into())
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
        .hover(|s| {
            s.bg(rgb(pal().bg_hover))
                .border_color(rgb(pal().border_strong))
        })
        .on_click(on_click)
        .child(glyph)
}

#[allow(clippy::too_many_arguments)]
fn cfg_stepper(
    id: &'static str,
    label: impl Into<SharedString>,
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
        .px(px(SPACE_3))
        .rounded(px(8.))
        .bg(rgb(pal().bg_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_2))
                .child(label.into()),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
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
    let app_cfg = &app.snapshot.config;
    let cfg = &app_cfg.auto_organize;
    let engine = app_cfg.organize_engine;
    let mode = cfg.mode;
    let off = mode == AutoOrganizeMode::Off;
    let running = app.auto_cancel.is_some();
    let usage = &app.snapshot.daily_organize_usage;

    let resolved_builtin = app_cfg.ready_default_ai_config();

    let use_builtin_ui = match engine {
        OrganizeEngine::BuiltinApi => true,
        OrganizeEngine::LocalCli => false,
        OrganizeEngine::Auto => resolved_builtin.is_some(),
    };

    let cur_agent = cfg
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let preset_agent = app
        .snapshot
        .cli_agents
        .iter()
        .find(|a| Some(a.id.to_ascii_lowercase()) == cur_agent && a.available)
        .or_else(|| app.snapshot.cli_agents.iter().find(|a| a.available));

    let (routing_label, routing_tone) = if use_builtin_ui {
        if let Some(item) = resolved_builtin {
            (
                t!(
                    "settings_ui.auto_routing_builtin_ok",
                    name = item.name.as_str()
                )
                .into_owned(),
                PillTone::Ok,
            )
        } else {
            (
                t!("settings_ui.auto_routing_builtin_unready").into_owned(),
                PillTone::Ochre,
            )
        }
    } else if let Some(ag) = preset_agent {
        (
            t!(
                "settings_ui.auto_routing_cli_ok",
                agent = agent_short_name(&ag.id)
            )
            .into_owned(),
            PillTone::Accent,
        )
    } else {
        (
            t!("settings_ui.auto_routing_cli_missing").into_owned(),
            PillTone::Ochre,
        )
    };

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
                .flex_wrap()
                .child(label_with_tip(
                    "st-tip-auto",
                    t!("settings_ui.auto_title").into_owned(),
                    t!("settings_ui.tip_auto_organize").into_owned(),
                    FONT_CARD_TITLE,
                    FontWeight::SEMIBOLD,
                    pal().ink_focal,
                ))
                .child(pill(routing_label, routing_tone)),
        )
        .child(
            TabBar::new("st-auto-mode-tabs")
                .segmented()
                .selected_index(auto_mode_index(mode))
                .flex_shrink_0()
                .child(Tab::new().label(t!("settings_ui.auto_mode_auto_short").into_owned()))
                .child(Tab::new().label(t!("settings_ui.auto_mode_off").into_owned()))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    this.set_auto_organize_mode(auto_mode_from_index(*idx), cx);
                })),
        );

    let mut card = card_surface().gap(px(SPACE_SECTION)).child(header);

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
                .gap(px(SPACE_3))
                .child(
                    notice_banner(
                        IconName::TriangleAlert,
                        PillTone::Ochre,
                        t!(
                            "settings_ui.auto_paused",
                            reason = memory_core::truncate_chars(reason, 56)
                        )
                        .into_owned(),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(action_btn(
                    "st-auto-resume",
                    t!("settings_ui.auto_resume").into_owned(),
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

    let scope_idx = if cfg.scope == AutoOrganizeScope::PinnedOnly {
        1
    } else {
        0
    };
    let scope_control = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_2))
                        .child(t!("settings_ui.auto_scope_label").into_owned()),
                )
                .child(info_tip(
                    "st-tip-auto-scope",
                    t!("settings_ui.tip_auto_scope").into_owned(),
                )),
        )
        .child(
            TabBar::new("st-auto-scope-tabs")
                .segmented()
                .selected_index(scope_idx)
                .child(Tab::new().label(t!("settings_ui.auto_scope_curated").into_owned()))
                .child(Tab::new().label(t!("settings_ui.auto_scope_pinned").into_owned()))
                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                    let scope = if *idx == 1 {
                        AutoOrganizeScope::PinnedOnly
                    } else {
                        AutoOrganizeScope::Curated
                    };
                    this.save_auto_organize_config(|c| c.scope = scope, cx);
                })),
        );

    let mut controls = tonal_well().bg(rgb(pal().bg_soft)).gap(px(SPACE_WELL));

    if use_builtin_ui {
        if resolved_builtin.is_none() {
            controls = controls.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_3))
                    .flex_wrap()
                    .child(
                        notice_banner(
                            IconName::Info,
                            PillTone::Ochre,
                            t!("settings_ui.auto_no_builtin").into_owned(),
                        )
                        .flex_1()
                        .min_w(px(220.)),
                    )
                    .child(action_btn(
                        "st-auto-goto-ai",
                        t!("settings_ui.auto_goto_ai").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::Plus),
                        true,
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.jump_to_ai_models_card(window, cx);
                        }),
                    )),
            );
        }
        controls = controls.child(scope_control);
    } else {
        let mut agent_row = h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_2))
            .flex_wrap();
        agent_row = agent_row.child(auto_chip(
            "st-auto-agent-auto",
            t!("settings_ui.auto_agent_auto").into_owned(),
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

        let cur_model = cfg
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mut model_row = h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_2))
            .flex_wrap();
        model_row = model_row.child(auto_chip(
            "st-auto-model-default",
            t!("settings_ui.auto_model_default").into_owned(),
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
                    .aria_label(t!("settings_ui.auto_custom_model_aria").into_owned()),
            ),
        );

        let effort_idx = match cfg
            .effort
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("low") | Some("minimal") => 0,
            Some("high") | Some("xhigh") | Some("max") => 2,
            _ => 1,
        };

        let effort_scope_row = h_flex()
            .w_full()
            .items_center()
            .gap(px(SPACE_6))
            .flex_wrap()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(auto_row_label(
                        t!("settings_ui.auto_effort_label").into_owned(),
                    ))
                    .child(
                        TabBar::new("st-auto-effort-tabs")
                            .segmented()
                            .selected_index(effort_idx)
                            .child(Tab::new().label(t!("effort.low").into_owned()))
                            .child(Tab::new().label(t!("effort.medium").into_owned()))
                            .child(Tab::new().label(t!("effort.high").into_owned()))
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
            .child(scope_control);

        controls = controls
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(SPACE_2))
                    .child(auto_row_label(
                        t!("settings_ui.auto_bg_agent").into_owned(),
                    ))
                    .child(agent_row),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(SPACE_2))
                    .child(auto_row_label(
                        t!("settings_ui.auto_model_label").into_owned(),
                    ))
                    .child(model_row),
            )
            .child(effort_scope_row);
    }

    if off {
        controls = controls.opacity(0.55);
    }
    card = card.child(controls);

    // ---- Collapsible: thresholds & daily caps + quota-full highlight -------------------
    let adv_open = app.auto_advanced_open;
    let usage_label = format_usage_label(usage);
    let runs_full = usage.runs_limit > 0 && usage.runs_today >= usage.runs_limit;
    let toks_full = usage.tokens_limit > 0 && usage.input_tokens_today >= usage.tokens_limit;
    let quota_full = runs_full || toks_full;

    let toggle_btn = div()
        .id("st-auto-adv-toggle")
        .flex_1()
        .min_w_0()
        .h(px(28.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .rounded(px(6.))
        .cursor_pointer()
        .on_click(cx.listener(|this, _, _, cx| {
            this.auto_advanced_open = !this.auto_advanced_open;
            cx.notify();
        }))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .min_w_0()
                .child(
                    Icon::new(if adv_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall()
                    .text_color(rgb(pal().ink_muted)),
                )
                .child(label_with_tip(
                    "st-tip-auto-adv",
                    t!("settings_ui.auto_adv_toggle_v2").into_owned(),
                    t!("settings_ui.tip_auto_thresholds").into_owned(),
                    FONT_UI_SM,
                    FontWeight::MEDIUM,
                    pal().ink_2,
                ))
                .child(pill(
                    match AutoOrganizePreset::from_config(cfg) {
                        AutoOrganizePreset::Conservative => {
                            t!("settings_ui.auto_preset_conservative").into_owned()
                        }
                        AutoOrganizePreset::Balanced => {
                            t!("settings_ui.auto_preset_balanced").into_owned()
                        }
                        AutoOrganizePreset::Active => {
                            t!("settings_ui.auto_preset_active").into_owned()
                        }
                    },
                    PillTone::Neutral,
                ))
                .when(quota_full, |el| {
                    el.child(pill(
                        t!("settings_ui.auto_quota_full").into_owned(),
                        PillTone::Ochre,
                    ))
                }),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(if quota_full {
                    pal().ochre
                } else {
                    pal().ink_muted
                }))
                .font_weight(if quota_full {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .whitespace_nowrap()
                .child(usage_label.clone()),
        );

    let boost_btn = quota_full.then(|| {
        if runs_full {
            let disabled = cfg.max_runs_per_day >= 30;
            action_btn(
                "st-auto-boost-quota",
                t!("settings_ui.auto_boost_runs").into_owned(),
                BtnKind::Ochre,
                Some(IconName::Plus),
                true,
                disabled,
                cx.listener(|this, _, _, cx| {
                    this.save_auto_organize_config(
                        |c| c.max_runs_per_day = (c.max_runs_per_day + 2).min(30),
                        cx,
                    );
                }),
            )
        } else {
            let disabled = cfg.max_daily_input_tokens >= 400_000;
            action_btn(
                "st-auto-boost-quota",
                t!("settings_ui.auto_boost_tokens").into_owned(),
                BtnKind::Ochre,
                Some(IconName::Plus),
                true,
                disabled,
                cx.listener(|this, _, _, cx| {
                    this.save_auto_organize_config(
                        |c| c.max_daily_input_tokens = (c.max_daily_input_tokens + 20_000).min(400_000),
                        cx,
                    );
                }),
            )
        }
    });

    let adv_header_bar = h_flex()
        .w_full()
        .px(px(SPACE_3))
        .py(px(SPACE_2))
        .rounded(px(8.))
        .bg(rgb(if quota_full {
            pal().ochre_soft
        } else {
            pal().bg_soft
        }))
        .when(quota_full, |el| {
            el.border_1().border_color(rgb(pal().ochre_subtle_border))
        })
        .items_center()
        .gap(px(SPACE_2))
        .child(toggle_btn)
        .when_some(boost_btn, |el, btn| el.child(btn));

    let active_preset = AutoOrganizePreset::from_config(cfg);
    let preset_summary = t!(
        "settings_ui.auto_preset_summary",
        ev = cfg.min_new_events,
        ss = cfg.min_new_sessions,
        nm = cfg.min_new_native_memories,
        idle = cfg.idle_minutes,
        cd = cfg.cooldown_hours
    )
    .into_owned();
    let ratio = usage_ratio(usage);
    let adv_content = v_flex()
        .w_full()
        .pt(px(SPACE_2))
        .gap(px(SPACE_WELL))
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_2))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_2))
                                .child(t!("settings_ui.auto_preset_label").into_owned()),
                        )
                        .child(
                            TabBar::new("st-auto-preset-tabs")
                                .segmented()
                                .selected_index(active_preset.index())
                                .flex_shrink_0()
                                .child(
                                    Tab::new().label(
                                        t!("settings_ui.auto_preset_conservative").into_owned(),
                                    ),
                                )
                                .child(
                                    Tab::new().label(
                                        t!("settings_ui.auto_preset_balanced").into_owned(),
                                    ),
                                )
                                .child(
                                    Tab::new().label(
                                        t!("settings_ui.auto_preset_active").into_owned(),
                                    ),
                                )
                                .on_click(cx.listener(|this, idx: &usize, _, cx| {
                                    let preset = AutoOrganizePreset::from_index(*idx);
                                    this.save_auto_organize_config(|c| preset.apply(c), cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(SPACE_3))
                        .py(px(SPACE_2))
                        .rounded(px(6.))
                        .bg(rgb(pal().bg_soft))
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(preset_summary),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(cfg_stepper(
                    "st-auto-runs",
                    t!("settings_ui.auto_runs_label").into_owned(),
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
                    t!("settings_ui.auto_tok_label").into_owned(),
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
                .gap(px(SPACE_1))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_2))
                                .child(t!("settings_ui.auto_today_usage").into_owned()),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(if quota_full {
                                    pal().ochre
                                } else {
                                    pal().ink_2
                                }))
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
                                .bg(rgb(if quota_full {
                                    pal().ochre
                                } else {
                                    pal().indigo
                                })),
                        ),
                ),
        );

    card = card.child(
        Collapsible::new()
            .w_full()
            .open(adv_open)
            .motion_id("st-auto-adv-collapse")
            .child(adv_header_bar)
            .content(adv_content),
    );

    // ---- Recent runs ------------------------------------------------------------------
    let runs: Vec<_> = app.snapshot.recent_organize_runs.iter().take(5).collect();
    let mut runs_col = v_flex().w_full().gap(px(SPACE_GROUP));
    runs_col = runs_col.child(
        h_flex()
            .items_baseline()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink_2))
                    .child(t!("settings_ui.auto_recent_title").into_owned()),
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
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
                .bg(rgb(pal().bg_soft))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(t!("settings_ui.auto_recent_empty").into_owned()),
        );
    }
    for run in runs {
        let (status_label, status_tone) = organize_run_status(run);
        let rolled_back = app.rolled_back_runs.contains(&run.id);
        let can_rollback = organize_run_can_rollback(run) && !rolled_back;
        let is_retryable = matches!(run.status.as_str(), "failed" | "cancelled");
        let rid = run.id.clone();
        let proj = run.project.clone();
        let proj_retry = run.project.clone();
        let is_failure = matches!(run.status.as_str(), "failed" | "quota_paused");
        let summary = if is_failure {
            organize_run_detail_summary(run, 150)
        } else {
            organize_run_summary(run)
        };
        let trigger_prefix = if run.trigger == "auto" {
            String::new()
        } else {
            t!("settings_ui.auto_manual_prefix").into_owned()
        };

        let action_slot: AnyElement = if can_rollback {
            action_btn(
                SharedString::from(format!("st-auto-rb-{rid}")),
                t!("settings_ui.auto_undo_brief").into_owned(),
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.rollback_auto_run_brief(rid.clone(), proj.clone(), cx);
                }),
            )
            .into_any_element()
        } else if is_retryable {
            action_btn(
                SharedString::from(format!("st-auto-retry-{rid}")),
                t!("common.retry").into_owned(),
                BtnKind::Secondary,
                Some(IconName::RefreshCw),
                true,
                running,
                cx.listener(move |this, _, _, cx| {
                    this.retry_failed_organize_run(proj_retry.clone(), cx);
                }),
            )
            .into_any_element()
        } else if rolled_back {
            pill(t!("settings_ui.auto_undone").into_owned(), PillTone::Neutral).into_any_element()
        } else {
            div().into_any_element()
        };

        let summary_el = if is_failure {
            div()
                .min_w_0()
                .flex_1()
                .text_size(px(FONT_CAPTION))
                .line_height(px(16.))
                .text_color(rgb(if run.status == "failed" {
                    pal().rose
                } else {
                    pal().ink_2
                }))
                .child(format!("{trigger_prefix}{summary}"))
        } else {
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_2))
                .child(format!("{trigger_prefix}{summary}"))
        };

        runs_col = runs_col.child(
            h_flex()
                .w_full()
                .min_h(px(36.))
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
                .bg(rgb(pal().bg_soft))
                .items_center()
                .gap(px(SPACE_3))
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
                .child(summary_el)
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

    // ---- Footer: terse status + trial action ------------------------------------------
    let eligible_cnt = app
        .snapshot
        .auto_organize_candidates
        .iter()
        .filter(|c| c.eligible)
        .count();
    let status_text = if app.is_demo_mode {
        t!("settings_ui.auto_status_demo").into_owned()
    } else if running {
        t!("settings_ui.auto_status_running").into_owned()
    } else {
        match mode {
            AutoOrganizeMode::Off => t!("settings_ui.auto_status_off").into_owned(),
            AutoOrganizeMode::Remind => t!("settings_ui.auto_status_remind").into_owned(),
            AutoOrganizeMode::Auto if eligible_cnt > 0 => {
                t!("settings_ui.auto_status_eligible", count = eligible_cnt).into_owned()
            }
            AutoOrganizeMode::Auto => t!("settings_ui.auto_status_standby").into_owned(),
        }
    };
    card = card.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(SPACE_3))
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
                if running {
                    t!("settings_ui.auto_btn_running").into_owned()
                } else {
                    t!("settings_ui.auto_btn_trial").into_owned()
                },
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
    let mut detected_agents = Vec::new();
    let mut missing_agents = Vec::new();
    for ag in &app.snapshot.connect_agents {
        let sess_cnt = app
            .snapshot
            .sources
            .iter()
            .find(|s| s.source == ag.agent)
            .map(|s| s.session_count)
            .unwrap_or(0);
        if ag.detected || sess_cnt > 0 {
            detected_agents.push((ag, sess_cnt));
        } else {
            missing_agents.push(ag);
        }
    }
    detected_agents
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.display_name.cmp(&b.0.display_name)));

    let total_sessions: i64 = detected_agents.iter().map(|(_, s)| *s).sum();
    let max_events: i64 = detected_agents
        .iter()
        .map(|(ag, _)| {
            app.snapshot
                .sources
                .iter()
                .find(|s| s.source == ag.agent)
                .map(|s| s.event_count)
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(1)
        .max(1);
    let log_denom = ((max_events + 1) as f64).log10().max(1.0);

    let mut grid = v_flex().gap(px(SPACE_WELL));
    if detected_agents.is_empty() {
        grid = grid.child(
            div()
                .p(px(SPACE_2))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(t!("settings_ui.src_none_detected").into_owned()),
        );
    } else {
        let mut row = h_flex().w_full().gap(px(SPACE_WELL));
        for (idx, (ag, sess_cnt)) in detected_agents.iter().enumerate() {
            let stats = app.snapshot.sources.iter().find(|s| s.source == ag.agent);
            let ev_cnt = stats.map(|s| s.event_count).unwrap_or(0);
            let src_id = ag.agent.clone();
            let dot_hex = agent_dot_color(&ag.agent);
            let log_ratio = if ev_cnt > 0 {
                (((ev_cnt + 1) as f64).log10() / log_denom).clamp(0.06, 1.0) as f32
            } else {
                0.0
            };

            let cell = tonal_well()
                .flex_1()
                .min_w(px(180.))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .gap(px(SPACE_2))
                .child(
                    h_flex()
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
                                        .size(px(26.))
                                        .rounded(px(6.))
                                        .bg(rgb(pal().bg_card))
                                        .border_1()
                                        .border_color(rgb(pal().border_soft))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .child(agent_brand_icon(
                                            &ag.agent,
                                            15.0,
                                            Hsla::from(rgb(dot_hex)),
                                        )),
                                )
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .flex_1()
                                        .gap(px(SPACE_1))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(FONT_UI_SM))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(pal().ink))
                                                .child(ag.display_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .font_family(MONO_FONT)
                                                .text_size(px(FONT_MONO_META))
                                                .text_color(rgb(pal().ink_muted))
                                                .child(format!("{sess_cnt} / {ev_cnt}")),
                                        ),
                                ),
                        )
                        .child(spinner_action_btn(
                            SharedString::from(format!("st-rescan-{src_id}")),
                            if app.syncing_source.as_deref() == Some(src_id.as_str()) {
                                t!("settings_ui.src_scanning").into_owned()
                            } else {
                                t!("settings_ui.src_rescan").into_owned()
                            },
                            BtnKind::Secondary,
                            None,
                            true,
                            app.syncing_source.as_deref() == Some(src_id.as_str()),
                            app.is_syncing,
                            cx.listener(move |this, _, _, cx| {
                                this.rescan_single_source(src_id.clone(), cx);
                            }),
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(3.))
                        .rounded_full()
                        .bg(rgb(pal().bg_well))
                        .overflow_hidden()
                        .when(log_ratio > 0.0, |el| {
                            el.child(
                                div()
                                    .h_full()
                                    .w(relative(log_ratio))
                                    .rounded_full()
                                    .bg(rgb(dot_hex)),
                            )
                        }),
                );

            row = row.child(cell);
            if (idx + 1) % cols == 0 || idx + 1 == detected_agents.len() {
                grid = grid.child(row);
                row = h_flex().w_full().gap(px(SPACE_WELL));
            }
        }
    }

    let missing_section = (!missing_agents.is_empty()).then(|| {
        let missing_names = missing_agents
            .iter()
            .map(|a| a.display_name.as_str())
            .collect::<Vec<_>>()
            .join(" · ");
        let open = app.settings_missing_sources_open;
        let trigger = div()
            .id("st-missing-sources-toggle")
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(SPACE_INLINE))
            .px(px(SPACE_2))
            .py(px(SPACE_1))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(pal().bg_hover)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_missing_sources_open = !this.settings_missing_sources_open;
                cx.notify();
            }))
            .child(
                Icon::new(if open {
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
                    .text_color(rgb(pal().ink_muted))
                    .child(
                        t!("settings_ui.src_missing_toggle", count = missing_agents.len())
                            .into_owned(),
                    ),
            );
        Collapsible::new()
            .w_full()
            .open(open)
            .motion_id("st-missing-sources-collapse")
            .child(trigger)
            .content(
                div()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(8.))
                    .bg(rgb(pal().bg_soft))
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child(missing_names),
            )
    });

    card_surface()
        .gap(px(SPACE_WELL))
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
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(label_with_tip(
                            "st-tip-sources",
                            t!("settings_ui.src_local_title").into_owned(),
                            t!("settings_ui.tip_sources").into_owned(),
                            FONT_CARD_TITLE,
                            FontWeight::SEMIBOLD,
                            pal().ink_focal,
                        ))
                        .child(mono_pill(
                            t!(
                                "settings_ui.src_summary_meta",
                                count = detected_agents.len(),
                                sessions = total_sessions
                            )
                            .into_owned(),
                        )),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(if app.snapshot.config.privacy_paused {
                            pill(t!("settings_ui.toc_paused").into_owned(), PillTone::Ochre)
                        } else if app.snapshot.config.watch_enabled {
                            pill(
                                t!("settings_ui.src_watch_live").into_owned(),
                                PillTone::Ok,
                            )
                        } else {
                            pill(
                                t!("settings_ui.src_watch_off").into_owned(),
                                PillTone::Ochre,
                            )
                        })
                        .child(spinner_action_btn(
                            "st-sync-all",
                            if app.is_syncing {
                                t!("common.syncing").into_owned()
                            } else {
                                t!("settings_ui.sync_all").into_owned()
                            },
                            BtnKind::Primary,
                            Some(IconName::RefreshCw),
                            true,
                            app.is_syncing,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.run_sync_all(cx);
                            }),
                        )),
                ),
        )
        .child(grid)
        .when_some(missing_section, |el, sec| el.child(sec))
        .child(render_sources_folded_controls(app, cx))
}

fn render_sources_folded_controls(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let custom_open = app.settings_custom_sources_open;
    let watch_open = app.settings_watch_troubleshoot_open;
    let custom_cnt = app.snapshot.registered_sources.len();

    let mut existing = v_flex().gap(px(SPACE_2));
    for rs in &app.snapshot.registered_sources {
        let rid = rs.id.clone();
        existing = existing.child(
            h_flex()
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_1()
                        .items_center()
                        .gap(px(SPACE_2))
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
                        .gap(px(SPACE_2))
                        .flex_shrink_0()
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(
                                    t!("settings_ui.src_custom_events", count = rs.event_count)
                                        .into_owned(),
                                ),
                        )
                        .child(action_btn(
                            SharedString::from(format!("rs-del-{rid}")),
                            t!("settings_ui.src_remove").into_owned(),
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

    let custom_trigger = div()
        .id("st-custom-src-toggle")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .px(px(SPACE_2))
        .py(px(SPACE_1))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.settings_custom_sources_open = !this.settings_custom_sources_open;
            cx.notify();
        }))
        .child(
            Icon::new(if custom_open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall()
            .text_color(rgb(pal().ink_muted)),
        )
        .child(label_with_tip(
            "st-tip-custom-src",
            t!("settings_ui.src_custom_title").into_owned(),
            t!("settings_ui.tip_custom_source").into_owned(),
            FONT_CAPTION,
            FontWeight::MEDIUM,
            pal().ink_2,
        ))
        .when(custom_cnt > 0, |el| {
            el.child(mono_pill(custom_cnt.to_string()))
        });

    let custom_content = tonal_well()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    div().w(px(196.)).child(
                        Input::new(&app.custom_source_name_input)
                            .h(px(30.))
                            .aria_label(t!("settings_ui.src_custom_name_aria").into_owned()),
                    ),
                )
                .child(
                    div().flex_1().min_w(px(220.)).child(
                        Input::new(&app.custom_source_path_input)
                            .h(px(30.))
                            .cleanable(true)
                            .aria_label(t!("settings_ui.src_custom_path_aria").into_owned()),
                    ),
                )
                .child(action_btn(
                    "st-import-custom",
                    t!("settings_ui.src_custom_import_btn").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::Upload),
                    false,
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.import_custom_source(window, cx);
                    }),
                )),
        )
        .when(custom_cnt > 0, |el| el.child(existing));

    let watch_trigger = div()
        .id("st-watch-troubleshoot-toggle")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .px(px(SPACE_2))
        .py(px(SPACE_1))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.settings_watch_troubleshoot_open = !this.settings_watch_troubleshoot_open;
            cx.notify();
        }))
        .child(
            Icon::new(if watch_open {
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
                .text_color(rgb(pal().ink_muted))
                .child(t!("settings_ui.src_watch_troubleshoot").into_owned()),
        );

    let watch_content = h_flex()
        .w_full()
        .px(px(SPACE_3))
        .py(px(SPACE_2))
        .rounded(px(8.))
        .bg(rgb(pal().bg_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(label_with_tip(
            "st-tip-watch",
            t!("settings_ui.src_watch_label").into_owned(),
            t!("settings_ui.tip_watch").into_owned(),
            FONT_UI_SM,
            FontWeight::MEDIUM,
            pal().ink,
        ))
        .child(
            Switch::new("st-watch-switch")
                .checked(app.snapshot.config.watch_enabled)
                .color(Hsla::from(rgb(pal().ok_switch)))
                .accessibility_label(t!("settings_ui.src_watch_label").into_owned())
                .on_change(cx.listener(|this, val: &bool, _, cx| {
                    this.set_watch_enabled(*val, cx);
                })),
        );

    v_flex()
        .w_full()
        .pt(px(SPACE_WELL))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .gap(px(SPACE_2))
        .child(
            Collapsible::new()
                .w_full()
                .open(custom_open)
                .motion_id("st-custom-src-collapse")
                .child(custom_trigger)
                .content(custom_content),
        )
        .child(
            Collapsible::new()
                .w_full()
                .open(watch_open)
                .motion_id("st-watch-troubleshoot-collapse")
                .child(watch_trigger)
                .content(watch_content),
        )
}

fn render_privacy_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let paused = app.snapshot.config.privacy_paused;
    card_surface()
        .w_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(label_with_tip(
                    "st-tip-privacy",
                    t!("settings_ui.priv_title").into_owned(),
                    t!("settings_ui.tip_privacy").into_owned(),
                    FONT_CARD_TITLE,
                    FontWeight::SEMIBOLD,
                    pal().ink_focal,
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .child(pill_with_icon(
                            IconName::ShieldCheck,
                            t!("settings_ui.priv_redact_badge").into_owned(),
                            PillTone::Ok,
                        ))
                        .child(info_tip(
                            "st-tip-redact",
                            t!("settings_ui.tip_redact").into_owned(),
                        )),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .when(paused, |el| {
                    el.px(px(SPACE_3))
                        .py(px(SPACE_2))
                        .rounded(px(8.))
                        .bg(rgb(pal().ochre_soft))
                        .border_1()
                        .border_color(rgb(pal().ochre_subtle_border))
                })
                .child(label_with_tip(
                    "st-tip-pause",
                    t!("settings_ui.priv_pause_label").into_owned(),
                    t!("settings_ui.priv_pause_desc").into_owned(),
                    FONT_UI_SM,
                    FontWeight::MEDIUM,
                    pal().ink,
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .when(paused, |el| {
                            el.child(pill(
                                t!("settings_ui.toc_paused").into_owned(),
                                PillTone::Ochre,
                            ))
                        })
                        .child(
                            Switch::new("st-privacy-pause")
                                .checked(paused)
                                .color(Hsla::from(rgb(pal().ok_switch)))
                                .accessibility_label(
                                    t!("settings_ui.priv_pause_label").into_owned(),
                                )
                                .on_change(cx.listener(|this, val: &bool, _, cx| {
                                    this.set_privacy_paused(*val, cx);
                                })),
                        ),
                ),
        )
}

fn render_backup_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let db_path = app.home.db_path().to_string_lossy().into_owned();
    let db_size = format_bytes(app.snapshot.overview.db_size_bytes);

    card_surface()
        .w_full()
        .gap(px(SPACE_WELL))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child(t!("settings_ui.bak_title").into_owned()),
                )
                .child(mono_pill(db_size)),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
                .bg(rgb(pal().bg_well))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_2))
                        .child(db_path),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_1))
                        .flex_shrink_0()
                        .child(action_btn(
                            "st-bak-copy-path",
                            t!("settings_ui.bak_copy_path").into_owned(),
                            BtnKind::Ghost,
                            Some(IconName::Copy),
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.copy_db_path(cx);
                            }),
                        ))
                        .child(action_btn(
                            "st-bak-open-dir",
                            t!("settings_ui.bak_open_dir").into_owned(),
                            BtnKind::Ghost,
                            Some(IconName::FolderOpen),
                            true,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.open_local_data_dir(cx);
                            }),
                        )),
                ),
        )
        .child(
            h_flex()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(action_btn(
                    "st-backup-db",
                    t!("settings_ui.bak_create").into_owned(),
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
                    t!("settings_ui.bak_export_json").into_owned(),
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
        .p(px(SPACE_CARD))
        .when(open, |el| el.rounded_t(px(11.)))
        .when(!open, |el| el.rounded(px(11.)))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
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
                .gap(px(SPACE_1))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .child(t!("settings_ui.uninst_title").into_owned()),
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

    let mut agent_chips = h_flex().items_center().gap(px(SPACE_1)).flex_wrap();
    if let Some(p) = plan {
        for ag in &p.agents {
            agent_chips = agent_chips.child(agent_chip(&ag.agent));
        }
    }

    let mut agents_block = v_flex()
        .w_full()
        .border_b_1()
        .border_color(rgb(pal().border_soft));
    if agent_cnt > 0 {
        agents_block = agents_block.child(
            div()
                .id("uninst-agents-toggle")
                .w_full()
                .px(px(SPACE_CARD))
                .py(px(SPACE_WELL))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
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
                        .gap(px(SPACE_2))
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
                                .child(
                                    t!("settings_ui.uninst_agents_row", count = agent_cnt)
                                        .into_owned(),
                                ),
                        ),
                )
                .child(agent_chips),
        );

        if app.uninstall_agents_expanded {
            if let Some(p) = plan {
                let mut detail_rows = v_flex()
                    .w_full()
                    .px(px(SPACE_CARD))
                    .pl(px(36.))
                    .py(px(SPACE_WELL))
                    .bg(rgb(pal().bg_soft))
                    .border_t_1()
                    .border_color(rgb(pal().border_soft))
                    .gap(px(SPACE_GROUP));

                for ag in &p.agents {
                    let mut paths_col = v_flex().gap(px(SPACE_1));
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
                                    .gap(px(SPACE_2))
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
                            .gap(px(SPACE_1))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(SPACE_2))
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
                .px(px(SPACE_CARD))
                .py(px(SPACE_WELL))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(
                            Icon::new(IconName::Plug)
                                .small()
                                .text_color(rgb(pal().ink_muted)),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(pal().ink))
                                .child(t!("settings_ui.uninst_agents_empty").into_owned()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("settings_ui.uninst_not_detected").into_owned()),
                ),
        );
    }

    let cli_right: AnyElement = if cli_paths.is_empty() {
        div()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(pal().ink_muted))
            .flex_shrink_0()
            .child(t!("settings_ui.uninst_not_detected").into_owned())
            .into_any_element()
    } else {
        let mut col = v_flex().flex_1().min_w_0().items_end().gap(px(SPACE_1));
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
        .px(px(SPACE_CARD))
        .py(px(SPACE_WELL))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_shrink_0()
                .child(
                    Icon::new(IconName::Terminal)
                        .small()
                        .text_color(rgb(pal().ink_2)),
                )
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink))
                        .child(t!("settings_ui.uninst_cli_row").into_owned()),
                ),
        )
        .child(cli_right);

    let watch_row = h_flex()
        .w_full()
        .px(px(SPACE_CARD))
        .py(px(SPACE_WELL))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_shrink_0()
                .child(
                    Icon::new(IconName::Activity)
                        .small()
                        .text_color(rgb(pal().ink_2)),
                )
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(pal().ink))
                        .child(t!("settings_ui.uninst_watch_row").into_owned()),
                ),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(if watch_active {
                    pal().ink_2
                } else {
                    pal().ink_muted
                }))
                .flex_shrink_0()
                .child(if watch_active {
                    t!("settings_ui.uninst_watch_will_stop").into_owned()
                } else {
                    t!("settings_ui.uninst_watch_off").into_owned()
                }),
        );

    let purge_row = h_flex()
        .w_full()
        .px(px(SPACE_CARD))
        .py(px(SPACE_WELL))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            Checkbox::new("uninst-purge-chk")
                .checked(app.uninstall_purge_data)
                .label(t!("settings_ui.uninst_purge_label").into_owned())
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
                    t!("settings_ui.uninst_db_size", size = format_bytes(data_size)).into_owned()
                } else {
                    t!("settings_ui.uninst_keep_default").into_owned()
                }),
        );

    let reassurance_detail = if app.uninstall_purge_data {
        t!("settings_ui.uninst_warn_purge").into_owned()
    } else if watch_active {
        t!("settings_ui.uninst_warn_stop").into_owned()
    } else {
        t!("settings_ui.uninst_warn_keep").into_owned()
    };

    let footer_note: AnyElement = if app.uninstall_purge_data {
        div()
            .flex_1()
            .min_w(px(220.))
            .text_size(px(FONT_CAPTION))
            .line_height(px(16.))
            .text_color(rgb(pal().rose))
            .child(reassurance_detail)
            .into_any_element()
    } else {
        h_flex()
            .flex_1()
            .min_w(px(200.))
            .items_center()
            .gap(px(SPACE_INLINE))
            .child(label_with_tip(
                "st-tip-uninst",
                t!("settings_ui.uninst_keep_short").into_owned(),
                reassurance_detail,
                FONT_CAPTION,
                FontWeight::MEDIUM,
                pal().ink_muted,
            ))
            .into_any_element()
    };

    let footer = h_flex()
        .w_full()
        .px(px(SPACE_CARD))
        .py(px(SPACE_WELL))
        .rounded_b(px(11.))
        .bg(rgb(pal().bg_soft))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(footer_note)
        .child(spinner_action_btn(
            "uninst-cta",
            if app.is_uninstalling {
                t!("settings_ui.uninst_busy").into_owned()
            } else {
                t!("settings_ui.uninst_btn").into_owned()
            },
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
                .px(px(SPACE_CARD))
                .pt(px(SPACE_WELL))
                .child(notice_banner(
                    IconName::CircleCheck,
                    PillTone::Ok,
                    hint.clone(),
                )),
        );
    }
    content = content.child(footer);

    card_surface().p(px(0.)).overflow_hidden().w_full().child(
        Collapsible::new()
            .w_full()
            .open(open)
            .motion_id("uninstall-card-collapse")
            .child(trigger)
            .content(content),
    )
}
