//! Floating overlays: Command Palette (`⌘K` / `Ctrl+K`), Toast notification bar, and Remember dialog helper.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{is_noise_project_path, ConnectScope, UninstallPlan, CURRENT_APP_VERSION};

use crate::app::MemoryRecallApp;
use crate::state::{
    build_batch_connect_plan_filtered, build_palette_items, count_curated_projects,
    count_hidden_projects, filter_projects_for_tab, format_bytes, is_hidden_project,
    is_pinned_project, merge_projects_with_custom, PaletteAction, ProjectPickerTab, ToastTone,
    UpdateUiState,
};
use crate::theme::{
    action_btn, code_well, ease_out_expo, modal_shadow, notice_banner, pal, pill,
    spinner_action_btn, status_dot, toast_shadow, tonal_well, BtnKind, PillTone, FONT_CAPTION,
    FONT_CARD_TITLE, FONT_MONO_BODY, FONT_MONO_META, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4, SPACE_6, SPACE_GROUP, SPACE_INLINE, SPACE_SECTION, SPACE_WELL,
};

pub fn render_command_palette(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let items = build_palette_items(&app.palette_query, &app.snapshot.sessions);
    let selected = if items.is_empty() {
        0
    } else {
        app.palette_selected.min(items.len() - 1)
    };

    let mut list = v_flex()
        .id("palette-list-scroll")
        .w_full()
        .max_h(px(360.))
        .overflow_y_scroll()
        .track_scroll(&app.palette_scroll_handle)
        .vertical_scrollbar(&app.palette_scroll_handle)
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .p(px(SPACE_2))
        .gap(px(SPACE_1));

    if items.is_empty() {
        list = list.child(
            div()
                .py(px(SPACE_6))
                .text_center()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(pal().ink_muted))
                .child(t!("overlays.palette_empty").into_owned()),
        );
    } else {
        let mut last_group = "";
        for (idx, item) in items.iter().enumerate() {
            if item.group.as_str() != last_group {
                last_group = item.group.as_str();
                list = list.child(
                    div()
                        .px(px(SPACE_3))
                        .pt(px(if idx == 0 { SPACE_1 } else { SPACE_3 }))
                        .pb(px(SPACE_1))
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_muted))
                        .child(item.group.clone()),
                );
            }
            let is_sel = idx == selected;
            let action = item.action.clone();
            let icon = match action {
                PaletteAction::SwitchView(_) => IconName::Plug,
                PaletteAction::OpenTransfer => IconName::ArrowRightLeft,
                PaletteAction::OpenProjectTab(_) => IconName::BookOpen,
                PaletteAction::RunSync => IconName::RefreshCw,
                PaletteAction::OpenSession(_) => IconName::MessageSquare,
            };

            list = list.child(
                div()
                    .id(SharedString::from(format!("pal-item-{idx}")))
                    .w_full()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(8.))
                    .bg(if is_sel {
                        rgb(pal().bg_selected).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(SPACE_3))
                    .cursor_pointer()
                    .hover(move |s| {
                        if is_sel {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_palette_action(action.clone(), cx);
                    }))
                    .child(
                        Icon::new(icon)
                            .small()
                            .text_color(rgb(if is_sel { pal().indigo_active } else { pal().ink_muted }))
                            .flex_shrink_0(),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(pal().ink))
                                    .truncate()
                                    .child(item.label.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .text_color(rgb(if is_sel { pal().ink_2 } else { pal().ink_muted }))
                                    .truncate()
                                    .child(item.subtitle.clone()),
                            ),
                    ),
            );
        }
    }

    div()
        .id("palette-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(rgba(pal().bg_backdrop))
        .flex()
        .items_start()
        .justify_center()
        .pt(px(80.))
        .px(px(SPACE_6))
        .on_click(cx.listener(|this, _, _, cx| {
            this.palette_open = false;
            cx.notify();
        }))
        .child(
            v_flex()
                .id("palette-panel")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .w(px(560.))
                .max_w_full()
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border))
                .rounded(px(12.))
                .shadow(modal_shadow())
                .overflow_hidden()
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex()
                        .p(px(SPACE_3))
                        .gap(px(SPACE_2))
                        .border_b_1()
                        .border_color(rgb(pal().border_soft))
                        .items_center()
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&app.palette_input)
                                    .h(px(34.))
                                    .cleanable(true)
                                    .aria_label(t!("overlays.palette_search_aria").into_owned())
                                    .prefix(
                                        Icon::new(IconName::Search)
                                            .small()
                                            .text_color(rgb(pal().ink_muted)),
                                    ),
                            ),
                        )
                        .child(
                            div()
                                .h(px(20.))
                                .flex()
                                .items_center()
                                .px(px(SPACE_2))
                                .rounded(px(5.))
                                .bg(rgb(pal().bg_well))
                                .border_1()
                                .border_color(rgb(pal().border))
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child("Esc"),
                        ),
                )
                .child(list)
                .child(
                    h_flex()
                        .px(px(SPACE_4))
                        .py(px(SPACE_2))
                        .bg(rgb(pal().bg_soft))
                        .border_t_1()
                        .border_color(rgb(pal().border_soft))
                        .items_center()
                        .justify_between()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("overlays.palette_hint").into_owned())
                        .child(t!("overlays.palette_results", count = items.len()).into_owned()),
                )
                .with_animation(
                    SharedString::from(format!("pal-enter-{}", app.palette_open_gen)),
                    Animation::new(Duration::from_millis(130)).with_easing(ease_out_expo),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
}

pub fn render_project_picker(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let all_merged = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let curated_cnt = count_curated_projects(&all_merged, &app.snapshot.config);
    let hidden_cnt = count_hidden_projects(&all_merged, &app.snapshot.config);
    let filtered = filter_projects_for_tab(
        &all_merged,
        &app.snapshot.config,
        app.project_picker_tab,
        &app.project_picker_query,
    );
    let selected = if filtered.is_empty() {
        0
    } else {
        app.project_picker_selected.min(filtered.len() - 1)
    };
    let tab_idx = match app.project_picker_tab {
        ProjectPickerTab::Curated => 0,
        ProjectPickerTab::All => 1,
        ProjectPickerTab::Hidden => 2,
    };

    let mut list = v_flex()
        .id("project-picker-list-scroll")
        .w_full()
        .max_h(px(360.))
        .overflow_y_scroll()
        .track_scroll(&app.project_picker_scroll_handle)
        .vertical_scrollbar(&app.project_picker_scroll_handle)
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .p(px(SPACE_2))
        .gap(px(SPACE_1));

    if filtered.is_empty() {
        let empty_msg = match app.project_picker_tab {
            ProjectPickerTab::Hidden => t!("overlays.picker_empty_hidden").into_owned(),
            _ => t!("overlays.picker_empty").into_owned(),
        };
        list = list.child(
            div()
                .py(px(SPACE_6))
                .text_center()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(pal().ink_muted))
                .child(empty_msg),
        );
    } else {
        for (idx, proj) in filtered.iter().enumerate() {
            let is_sel = idx == selected;
            let is_cur = if matches!(
                app.active_view,
                crate::state::ActiveView::Conversations | crate::state::ActiveView::Transfer
            ) {
                app.conv_project_filter.as_deref() == Some(proj.project.as_str())
            } else {
                proj.project == app.active_project
            };
            let is_pinned = is_pinned_project(&proj.project, &app.snapshot.config);
            let is_hidden = is_hidden_project(&proj.project, &app.snapshot.config);
            let is_orca_bot = memory_core::is_orca_bot_project(&proj.project, &proj.project_path);
            let is_noise = is_noise_project_path(&proj.project_path);
            let display_label =
                crate::state::display_project_label(&proj.project, &app.snapshot.orca_bot_names);
            let pid = proj.project.clone();
            let pid_pin = pid.clone();
            let pid_hide = pid.clone();
            let pending = (proj.pending_count + proj.conflict_count) as usize;
            let path_sub = if proj.project_path.is_empty() {
                t!("overlays.picker_manual_path").into_owned()
            } else {
                proj.project_path.clone()
            };

            let mut title_line = h_flex().items_center().gap(px(SPACE_2)).child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_UI_SM))
                    .font_weight(if is_cur || is_sel {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(rgb(pal().ink))
                    .truncate()
                    .child(if is_orca_bot {
                        display_label
                    } else {
                        proj.project.clone()
                    }),
            );
            if is_orca_bot {
                title_line = title_line.child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(crate::theme::agent_dot_color("orca_bot")))
                        .flex_shrink_0()
                        .child(t!("overlays.picker_orca_bot").into_owned()),
                );
            } else if is_noise {
                title_line = title_line.child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .flex_shrink_0()
                        .child(t!("overlays.picker_bot_temp").into_owned()),
                );
            }
            if is_hidden && app.project_picker_tab != ProjectPickerTab::Hidden {
                title_line = title_line.child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .flex_shrink_0()
                        .child(t!("overlays.picker_hidden_dot").into_owned()),
                );
            }

            let mut trailing = h_flex().items_center().gap(px(SPACE_2)).flex_shrink_0();
            if pending > 0 {
                trailing = trailing.child(pill(
                    t!("overlays.picker_pending", count = pending).into_owned(),
                    PillTone::Ochre,
                ));
            }
            trailing = trailing.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(t!("overlays.picker_sessions", count = proj.session_count).into_owned()),
            );

            let pin_btn = div()
                .id(SharedString::from(format!("pp-pin-{pid}")))
                .aria_label(if is_pinned {
                    t!("overlays.picker_unpin").into_owned()
                } else {
                    t!("overlays.picker_pin").into_owned()
                })
                .size(px(24.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_well)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_pin_project(pid_pin.clone(), cx);
                }))
                .child(
                    Icon::new(IconName::Star)
                        .xsmall()
                        .text_color(rgb(if is_pinned { pal().star_gold } else { pal().switch_off })),
                );

            let hide_btn = div()
                .id(SharedString::from(format!("pp-hide-{pid}")))
                .aria_label(if is_hidden {
                    t!("overlays.picker_show").into_owned()
                } else {
                    t!("overlays.picker_hide").into_owned()
                })
                .size(px(24.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_well)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_hide_project(pid_hide.clone(), cx);
                }))
                .child(
                    Icon::new(if is_hidden {
                        IconName::Check
                    } else {
                        IconName::EyeOff
                    })
                    .xsmall()
                    .text_color(rgb(if is_hidden { pal().ok_dot } else { pal().switch_off })),
                );

            trailing = trailing.child(pin_btn).child(hide_btn);
            if is_cur {
                trailing = trailing.child(
                    Icon::new(IconName::Check)
                        .small()
                        .text_color(rgb(pal().indigo_active)),
                );
            }

            list = list.child(
                div()
                    .id(SharedString::from(format!("pp-item-{pid}")))
                    .w_full()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(8.))
                    .bg(if is_sel {
                        rgb(pal().bg_selected).into()
                    } else if is_cur {
                        rgb(pal().bg_soft).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(SPACE_2))
                    .cursor_pointer()
                    .hover(move |s| {
                        if is_sel {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.active_view == crate::state::ActiveView::Overview {
                            this.focus_overview_project(pid.clone(), cx);
                        } else if matches!(
                            this.active_view,
                            crate::state::ActiveView::Conversations
                                | crate::state::ActiveView::Transfer
                        ) {
                            this.select_conv_project_filter(pid.clone(), cx);
                        } else {
                            this.open_project(pid.clone(), this.project_tab, cx);
                        }
                    }))
                    .child(status_dot(if is_cur { pal().indigo } else { pal().switch_off }))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .child(title_line)
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_CAPTION))
                                    .text_color(rgb(if is_sel { pal().ink_2 } else { pal().ink_muted }))
                                    .truncate()
                                    .child(path_sub),
                            ),
                    )
                    .child(trailing),
            );
        }
    }

    div()
        .id("project-picker-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(rgba(pal().bg_backdrop))
        .flex()
        .items_start()
        .justify_center()
        .pt(px(64.))
        .px(px(SPACE_6))
        .on_click(cx.listener(|this, _, _, cx| {
            this.project_picker_open = false;
            cx.notify();
        }))
        .child(
            v_flex()
                .id("project-picker-panel")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .w(px(620.))
                .max_w_full()
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border))
                .rounded(px(12.))
                .shadow(modal_shadow())
                .overflow_hidden()
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    v_flex()
                        .p(px(SPACE_4))
                        .pb(px(SPACE_3))
                        .gap(px(SPACE_3))
                        .border_b_1()
                        .border_color(rgb(pal().border_soft))
                        .child(
                            h_flex()
                                .gap(px(SPACE_2))
                                .items_center()
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&app.project_picker_input)
                                            .h(px(34.))
                                            .cleanable(true)
                                            .aria_label(t!("overlays.picker_filter_aria").into_owned())
                                            .prefix(
                                                Icon::new(IconName::Search)
                                                    .small()
                                                    .text_color(rgb(pal().ink_muted)),
                                            ),
                                    ),
                                )
                                .child(
                                    div()
                                        .h(px(20.))
                                        .flex()
                                        .items_center()
                                        .px(px(SPACE_2))
                                        .rounded(px(5.))
                                        .bg(rgb(pal().bg_well))
                                        .border_1()
                                        .border_color(rgb(pal().border))
                                        .font_family(MONO_FONT)
                                        .text_size(px(FONT_MONO_META))
                                        .text_color(rgb(pal().ink_muted))
                                        .child("Esc"),
                                ),
                        )
                        .child(
                            h_flex().items_center().justify_between().child(
                                TabBar::new("project-picker-tabs")
                                    .segmented()
                                    .selected_index(tab_idx)
                                    .child(Tab::new().label(
                                        t!("overlays.picker_tab_curated", count = curated_cnt).into_owned(),
                                    ))
                                    .child(Tab::new().label(
                                        t!("overlays.picker_tab_all", count = all_merged.len()).into_owned(),
                                    ))
                                    .child(Tab::new().label(
                                        t!("overlays.picker_tab_hidden", count = hidden_cnt).into_owned(),
                                    ))
                                    .on_click(cx.listener(|this, idx: &usize, _, cx| {
                                        this.project_picker_tab = match *idx {
                                            0 => ProjectPickerTab::Curated,
                                            1 => ProjectPickerTab::All,
                                            _ => ProjectPickerTab::Hidden,
                                        };
                                        this.project_picker_selected = 0;
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .child(list)
                .child(
                    v_flex()
                        .px(px(SPACE_4))
                        .py(px(SPACE_3))
                        .gap(px(SPACE_2))
                        .bg(rgb(pal().bg_soft))
                        .border_t_1()
                        .border_color(rgb(pal().border_soft))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(FONT_CAPTION))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(pal().ink_2))
                                        .flex_shrink_0()
                                        .child(t!("overlays.picker_add_manual").into_owned()),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&app.add_project_path_input)
                                            .h(px(28.))
                                            .cleanable(true)
                                            .aria_label(t!("overlays.picker_path_aria").into_owned()),
                                    ),
                                )
                                .child(action_btn(
                                    "pp-add-custom",
                                    t!("overlays.picker_add_btn").into_owned(),
                                    BtnKind::Secondary,
                                    Some(IconName::Plus),
                                    true,
                                    false,
                                    cx.listener(|this, _, window, cx| {
                                        this.add_custom_project(window, cx);
                                    }),
                                )),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(t!("overlays.picker_hint").into_owned())
                                .child(
                                    t!(
                                        "overlays.picker_count",
                                        shown = filtered.len(),
                                        total = all_merged.len()
                                    )
                                    .into_owned(),
                                ),
                        ),
                )
                .with_animation(
                    SharedString::from(format!("pp-enter-{}", app.project_picker_gen)),
                    Animation::new(Duration::from_millis(130)).with_easing(ease_out_expo),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
}

pub fn render_toast(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> Option<impl IntoElement> {
    let toast = app.toast.as_ref()?;
    let (icon, icon_color) = match toast.tone {
        ToastTone::Ok => (IconName::CircleCheck, pal().ok_dot),
        ToastTone::Warn => (IconName::TriangleAlert, pal().star_gold),
        ToastTone::Error => (IconName::CircleX, pal().rose_border),
        ToastTone::Info => (IconName::Info, 0x93c5fd),
    };

    let mut pill_bar = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .px(px(SPACE_4))
        .py(px(SPACE_2))
        .rounded_full()
        .bg(rgb(pal().ink))
        .text_color(rgb(pal().ink_inverse))
        .text_size(px(FONT_UI_SM))
        .shadow(toast_shadow())
        .child(Icon::new(icon).small().text_color(rgb(icon_color)).flex_shrink_0())
        .child(toast.text.clone());

    if let (Some(id), Some(prev_status)) = (
        toast.undo_archive_id.clone(),
        toast.undo_prev_status.clone(),
    ) {
        pill_bar = pill_bar.child(
            div()
                .id("toast-undo")
                .h(px(20.))
                .flex()
                .items_center()
                .ml(px(SPACE_1))
                .px(px(SPACE_2))
                .rounded_full()
                .bg(rgb(pal().toast_undo_bg))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().toast_undo_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.undo_archive_memory(id.clone(), prev_status.clone(), cx);
                }))
                .child(t!("overlays.toast_undo").into_owned()),
        );
    }

    Some(
        div()
            .absolute()
            .bottom(px(40.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(pill_bar.with_animation(
                SharedString::from(format!("toast-enter-{}", toast.generation)),
                Animation::new(Duration::from_millis(130)).with_easing(ease_out_expo),
                |el, delta| el.opacity(0.3 + 0.7 * delta),
            )),
    )
}

/// Open the "记住这条" modal with states & one-shot focus guard created OUTSIDE `open_dialog`
/// (per `gpui-kit` 1.1.0 spec rule 8.2.3).
pub fn open_remember_modal(
    app_entity: Entity<MemoryRecallApp>,
    session_id: String,
    event_id: i64,
    source_agent: String,
    default_project: String,
    quote: String,
    window: &mut Window,
    cx: &mut App,
) {
    let suggested_title = if quote.trim().is_empty() {
        String::new()
    } else {
        memory_core::truncate_chars(quote.lines().next().unwrap_or(&quote).trim(), 32)
    };
    let title_state: Entity<InputState> = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(t!("overlays.rem_title_ph").into_owned())
            .default_value(suggested_title)
    });
    let body_state: Entity<TextareaState> = cx.new(|cx| {
        TextareaState::new(window, cx)
            .placeholder(t!("overlays.rem_body_ph").into_owned())
            .default_value(quote.clone())
    });
    let selected_kind: Rc<Cell<&'static str>> = Rc::new(Cell::new("decision"));
    let selected_scope_global: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let focused_once: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let error_text: Rc<std::cell::RefCell<Option<String>>> = Rc::new(std::cell::RefCell::new(None));

    let kind_options = [
        ("decision", t!("memory_kind.decision").into_owned()),
        ("pitfall", t!("memory_kind.pitfall").into_owned()),
        ("rule", t!("memory_kind.rule").into_owned()),
        ("verify", t!("memory_kind.verify").into_owned()),
    ];

    window.open_dialog(cx, move |dialog: Dialog, window, cx| {
        if !focused_once.get() {
            focused_once.set(true);
            title_state.update(cx, |s, cx| {
                s.focus(window, cx);
            });
        }

        let mut kind_row = h_flex().gap(px(SPACE_2)).flex_wrap();
        for (k, lbl) in &kind_options {
            let active = selected_kind.get() == *k;
            let sk = selected_kind.clone();
            let k_val = *k;
            kind_row = kind_row.child(
                div()
                    .id(SharedString::from(format!("rem-kind-{k}")))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .px(px(SPACE_3))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if active { pal().indigo_border } else { pal().border }))
                    .bg(rgb(if active { pal().indigo_wash } else { pal().bg_card }))
                    .text_color(rgb(if active { pal().indigo_active } else { pal().ink_2 }))
                    .text_size(px(FONT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .on_click(move |_, _, _| {
                        sk.set(k_val);
                    })
                    .child(lbl.clone()),
            );
        }

        let is_global = selected_scope_global.get();
        let sg_proj = selected_scope_global.clone();
        let sg_glob = selected_scope_global.clone();
        let scope_row = h_flex()
            .gap(px(SPACE_2))
            .child(
                div()
                    .id("rem-scope-proj")
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .px(px(SPACE_3))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if !is_global { pal().indigo_border } else { pal().border }))
                    .bg(rgb(if !is_global { pal().indigo_wash } else { pal().bg_card }))
                    .text_color(rgb(if !is_global { pal().indigo_active } else { pal().ink_2 }))
                    .text_size(px(FONT_CAPTION))
                    .cursor_pointer()
                    .on_click(move |_, _, _| {
                        sg_proj.set(false);
                    })
                    .child(t!("overlays.rem_scope_proj", project = default_project.as_str()).into_owned()),
            )
            .child(
                div()
                    .id("rem-scope-global")
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .px(px(SPACE_3))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if is_global { pal().indigo_border } else { pal().border }))
                    .bg(rgb(if is_global { pal().indigo_wash } else { pal().bg_card }))
                    .text_color(rgb(if is_global { pal().indigo_active } else { pal().ink_2 }))
                    .text_size(px(FONT_CAPTION))
                    .cursor_pointer()
                    .on_click(move |_, _, _| {
                        sg_glob.set(true);
                    })
                    .child(t!("overlays.rem_scope_global").into_owned()),
            );

        let prov = if !session_id.is_empty() && event_id > 0 {
            t!(
                "overlays.rem_prov_event",
                agent = source_agent.as_str(),
                session = session_id.as_str(),
                event = event_id
            )
            .into_owned()
        } else {
            t!("overlays.rem_prov_manual", project = default_project.as_str()).into_owned()
        };

        let mut body = v_flex()
            .gap(px(SPACE_WELL))
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_2))
                            .child(t!("overlays.rem_kind_label").into_owned()),
                    )
                    .child(kind_row),
            )
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_2))
                            .child(t!("overlays.rem_scope_label").into_owned()),
                    )
                    .child(scope_row),
            )
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_2))
                            .child(t!("overlays.rem_title_label").into_owned()),
                    )
                    .child(Input::new(&title_state).h(px(32.))),
            )
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_2))
                            .child(t!("overlays.rem_body_label").into_owned()),
                    )
                    .child(Textarea::new(&body_state).h(px(104.))),
            )
            .child(pill(prov, PillTone::Neutral).font_family(MONO_FONT));

        if let Some(ref msg) = *error_text.borrow() {
            body = body.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().rose))
                    .child(msg.clone()),
            );
        }

        let app_save = app_entity.clone();
        let t_save = title_state.clone();
        let b_save = body_state.clone();
        let k_save = selected_kind.clone();
        let s_save = selected_scope_global.clone();
        let e_save = error_text.clone();
        let sid_save = session_id.clone();
        let proj_save = default_project.clone();
        let agent_save = source_agent.clone();

        dialog
            .w(px(540.))
            .bg(rgb(pal().bg_card))
            .title(
                div()
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink))
                    .child(t!("overlays.rem_dialog_title").into_owned()),
            )
            .child(body)
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(action_btn(
                        "rem-cancel",
                        t!("common.cancel").into_owned(),
                        BtnKind::Secondary,
                        None,
                        false,
                        false,
                        |_, window, cx| {
                            window.close_dialog(cx);
                        },
                    ))
                    .child(action_btn(
                        "rem-confirm",
                        t!("overlays.rem_confirm_btn").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::BookmarkCheck),
                        false,
                        false,
                        move |_, window, cx| {
                            let title = t_save.read(cx).value().to_string();
                            let body = b_save.read(cx).value().to_string();
                            if title.trim().is_empty() {
                                *e_save.borrow_mut() =
                                    Some(t!("overlays.rem_title_required").into_owned());
                                return;
                            }
                            let scope = if s_save.get() { "global" } else { "project" };
                            let kind = k_save.get().to_string();
                            let sid_opt = if sid_save.is_empty() {
                                None
                            } else {
                                Some(sid_save.clone())
                            };
                            let eid_opt = if event_id > 0 { Some(event_id) } else { None };
                            app_save.update(cx, |this, cx| {
                                this.save_remembered_memory(
                                    scope.to_string(),
                                    proj_save.clone(),
                                    kind.clone(),
                                    title.clone(),
                                    body.clone(),
                                    sid_opt.clone(),
                                    eid_opt,
                                    Some(agent_save.clone()),
                                    cx,
                                );
                            });
                            window.close_dialog(cx);
                        },
                    )),
            )
    });
}

pub fn open_text_preview_modal(
    title: String,
    subtitle: String,
    content: String,
    window: &mut Window,
    cx: &mut App,
) {
    let copy_val = content.clone();
    window.open_dialog(cx, move |dialog: Dialog, _, _| {
        let copy_inner = copy_val.clone();
        dialog
            .w(px(580.))
            .bg(rgb(pal().bg_card))
            .title(
                div()
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink))
                    .child(title.clone()),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(subtitle.clone()),
                    )
                    .child(
                        code_well()
                            .id("preview-dialog-well")
                            .max_h(px(380.))
                            .overflow_y_scrollbar()
                            .child(content.clone()),
                    ),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(action_btn(
                        "prev-copy",
                        t!("overlays.preview_copy").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::Copy),
                        true,
                        false,
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_inner.clone()));
                        },
                    ))
                    .child(action_btn(
                        "prev-close",
                        t!("common.close").into_owned(),
                        BtnKind::Primary,
                        None,
                        true,
                        false,
                        |_, window, cx| {
                            window.close_dialog(cx);
                        },
                    )),
            )
    });
}

/// Confirmation modal for Clean Uninstall naming exact items to be removed.
pub fn open_uninstall_confirm_modal(
    app_entity: Entity<MemoryRecallApp>,
    plan: Option<UninstallPlan>,
    purge_data: bool,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog: Dialog, _, _| {
        let mut items = v_flex().gap(px(SPACE_2));
        if let Some(ref p) = plan {
            for ag in &p.agents {
                let mut parts = Vec::new();
                if ag.mcp_config_path.is_some() {
                    parts.push("MCP");
                }
                if ag.skill_path.is_some() {
                    parts.push("Skill");
                }
                if ag.hook_config_path.is_some() {
                    parts.push("Hooks");
                }
                items = items.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .text_size(px(FONT_UI_SM))
                        .child(
                            div()
                                .text_color(rgb(pal().ink))
                                .font_weight(FontWeight::MEDIUM)
                                .child(ag.display_name.clone()),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(parts.join(" · ")),
                        ),
                );
            }
            for cli in &p.cli_paths {
                items = items.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .text_size(px(FONT_UI_SM))
                        .child(
                            div()
                                .text_color(rgb(pal().ink))
                                .child(t!("overlays.uninst_cli_label").into_owned()),
                        )
                        .child(
                            div()
                                .max_w(px(260.))
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().ink_muted))
                                .child(cli.clone()),
                        ),
                );
            }
            if p.watch_active {
                items = items.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .text_size(px(FONT_UI_SM))
                        .child(
                            div()
                                .text_color(rgb(pal().ink))
                                .child(t!("overlays.uninst_watch_label").into_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child(t!("overlays.uninst_watch_stop").into_owned()),
                        ),
                );
            }
            if purge_data {
                items = items.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .pt(px(SPACE_2))
                        .border_t_1()
                        .border_color(rgb(pal().border_soft))
                        .text_size(px(FONT_UI_SM))
                        .child(
                            div()
                                .text_color(rgb(pal().rose))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t!("overlays.uninst_data_purge").into_owned()),
                        )
                        .child(
                            div()
                                .max_w(px(240.))
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(pal().rose))
                                .child(format!(
                                    "{} ({})",
                                    p.data_dir,
                                    format_bytes(p.data_size_bytes)
                                )),
                        ),
                );
            }
        }

        let summary_banner = if purge_data {
            notice_banner(
                IconName::TriangleAlert,
                PillTone::Rose,
                t!("overlays.uninst_banner_purge").into_owned(),
            )
        } else {
            notice_banner(
                IconName::Info,
                PillTone::Neutral,
                t!("overlays.uninst_banner_keep").into_owned(),
            )
        };

        let app_confirm = app_entity.clone();
        dialog
            .w(px(520.))
            .bg(rgb(pal().bg_card))
            .title(
                div()
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(pal().ink))
                    .child(t!("overlays.uninst_dialog_title").into_owned()),
            )
            .child(
                v_flex()
                    .gap(px(SPACE_SECTION))
                    .child(summary_banner)
                    .child(
                        v_flex()
                            .gap(px(SPACE_GROUP))
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(pal().ink_2))
                                    .child(t!("overlays.uninst_items_heading").into_owned()),
                            )
                            .child(tonal_well().bg(rgb(pal().bg_soft)).child(items)),
                    ),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(action_btn(
                        "uninst-dlg-cancel",
                        t!("common.cancel").into_owned(),
                        BtnKind::Secondary,
                        None,
                        false,
                        false,
                        |_, window, cx| {
                            window.close_dialog(cx);
                        },
                    ))
                    .child(action_btn(
                        "uninst-dlg-confirm",
                        if purge_data {
                            t!("overlays.uninst_confirm_purge").into_owned()
                        } else {
                            t!("overlays.uninst_confirm_keep").into_owned()
                        },
                        BtnKind::DangerSolid,
                        Some(IconName::Trash),
                        false,
                        false,
                        move |_, window, cx| {
                            app_confirm.update(cx, |this, cx| {
                                this.run_clean_uninstall(cx);
                            });
                            window.close_dialog(cx);
                        },
                    )),
            )
    });
}

/// Reactive floating update modal showing release notes, live download progress,
/// and one-click Download -> Verify -> Install & Relaunch flow.
pub fn render_update_modal(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let is_installing = matches!(app.update_state, UpdateUiState::Installing { .. });
    let info_opt = match &app.update_state {
        UpdateUiState::Available(info)
        | UpdateUiState::Downloading { info, .. }
        | UpdateUiState::Installing { info }
        | UpdateUiState::ReadyToInstall { info, .. } => Some(info.clone()),
        UpdateUiState::Error(_) => app.last_update_info.clone(),
        _ => None,
    };

    let heading = match &app.update_state {
        UpdateUiState::Downloading { .. } => t!("overlays.upd_modal_title_dl").into_owned(),
        UpdateUiState::Installing { .. } => t!("overlays.upd_modal_title_installing").into_owned(),
        UpdateUiState::ReadyToInstall { .. } => t!("overlays.upd_modal_title_ready").into_owned(),
        UpdateUiState::Error(_) => t!("overlays.upd_modal_title_error").into_owned(),
        _ => t!("overlays.upd_modal_title").into_owned(),
    };

    let mut body = v_flex().gap(px(SPACE_SECTION));

    if let Some(ref info) = info_opt {
        let mut meta_row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .flex_wrap()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .flex_wrap()
                    .child(
                        pill(
                            format!("v{CURRENT_APP_VERSION} → v{}", info.version),
                            PillTone::Accent,
                        )
                        .font_family(MONO_FONT),
                    )
                    .when(!info.source_label.is_empty(), |el| {
                        el.child(pill(info.source_label.clone(), PillTone::Neutral))
                    }),
            );
        if let Some(ref asset) = info.asset {
            meta_row = meta_row.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(p.ink_muted))
                    .child(format!("{} · {}", asset.name, format_bytes(asset.size))),
            );
        }
        body = body.child(meta_row);

        let notes_text = if info.notes.trim().is_empty() {
            t!("settings_ui.upd_no_notes").into_owned()
        } else {
            info.notes.trim().to_string()
        };
        body = body.child(
            v_flex()
                .gap(px(SPACE_GROUP))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.ink_2))
                        .child(t!("overlays.upd_modal_notes_heading").into_owned()),
                )
                .child(
                    div()
                        .id("upd-modal-notes-scroll")
                        .w_full()
                        .max_h(px(260.))
                        .p(px(SPACE_WELL))
                        .rounded(px(8.))
                        .bg(rgb(p.bg_soft))
                        .border_1()
                        .border_color(rgb(p.border_soft))
                        .overflow_y_scrollbar()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .text_size(px(FONT_UI_SM))
                        .line_height(px(19.))
                        .text_color(rgb(p.ink_2))
                        .child(notes_text),
                ),
        );
    }

    match &app.update_state {
        UpdateUiState::Available(info) => {
            if info.asset.is_some() {
                body = body.child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            Icon::new(IconName::ShieldCheck)
                                .xsmall()
                                .text_color(rgb(p.ok_dot)),
                        )
                        .child(t!("overlays.upd_modal_auto_note").into_owned()),
                );
            } else {
                body = body.child(notice_banner(
                    IconName::TriangleAlert,
                    PillTone::Ochre,
                    t!("settings_ui.upd_no_asset").into_owned(),
                ));
            }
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
            body = body.child(
                v_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.indigo_soft))
                    .border_1()
                    .border_color(rgb(p.indigo_border))
                    .gap(px(SPACE_GROUP))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.indigo_active))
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
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(p.bg_card))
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
        UpdateUiState::Installing { .. } => {
            body = body.child(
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
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.indigo_active))
                            .child(t!("overlays.upd_modal_installing_note").into_owned()),
                    ),
            );
        }
        UpdateUiState::ReadyToInstall { info, staged } => {
            let note = if staged.sha256_verified {
                t!("settings_ui.upd_sha_ok")
            } else {
                t!("settings_ui.upd_dl_done")
            };
            body = body.child(notice_banner(
                IconName::CircleCheck,
                PillTone::Ok,
                t!(
                    "settings_ui.upd_ready_line",
                    version = info.version.as_str(),
                    note = note.as_ref()
                )
                .into_owned(),
            ));
        }
        UpdateUiState::Error(msg) => {
            body = body.child(notice_banner(
                IconName::TriangleAlert,
                PillTone::Rose,
                msg.clone(),
            ));
        }
        _ => {}
    }

    let mut footer_left = h_flex().items_center().gap(px(SPACE_GROUP));
    if let Some(ref info) = info_opt {
        if matches!(app.update_state, UpdateUiState::Available(_)) {
            let skip_ver = info.version.clone();
            footer_left = footer_left.child(action_btn(
                "upd-modal-skip",
                t!("settings_ui.upd_skip_version").into_owned(),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.update_modal_open = false;
                    this.skip_update_version(skip_ver.clone(), cx);
                }),
            ));
        }
        if !info.html_url.is_empty() {
            let url_open = info.html_url.clone();
            footer_left = footer_left.child(action_btn(
                "upd-modal-open-release",
                t!("settings_ui.upd_view_release").into_owned(),
                BtnKind::Ghost,
                Some(IconName::ExternalLink),
                true,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.open_external_url(url_open.clone(), cx);
                }),
            ));
        }
    }

    let mut footer_right = h_flex().items_center().gap(px(SPACE_2));
    match &app.update_state {
        UpdateUiState::Available(info) => {
            let info_go = info.clone();
            let has_asset = info.asset.is_some();
            footer_right = footer_right
                .child(action_btn(
                    "upd-modal-later",
                    t!("overlays.upd_modal_later").into_owned(),
                    BtnKind::Secondary,
                    None,
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.update_modal_open = false;
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "upd-modal-now",
                    if has_asset {
                        t!("settings_ui.upd_install_now").into_owned()
                    } else {
                        t!("settings_ui.upd_no_asset").into_owned()
                    },
                    BtnKind::Primary,
                    Some(IconName::Download),
                    false,
                    !has_asset,
                    cx.listener(move |this, _, _, cx| {
                        this.start_one_click_update(info_go.clone(), cx);
                    }),
                ));
        }
        UpdateUiState::Downloading { .. } => {
            footer_right = footer_right
                .child(action_btn(
                    "upd-modal-cancel-dl",
                    t!("common.cancel").into_owned(),
                    BtnKind::Secondary,
                    None,
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.cancel_update_download(cx);
                    }),
                ))
                .child(action_btn(
                    "upd-modal-bg",
                    t!("overlays.upd_modal_later").into_owned(),
                    BtnKind::Ghost,
                    None,
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.update_modal_open = false;
                        cx.notify();
                    }),
                ));
        }
        UpdateUiState::Installing { info } => {
            footer_right = footer_right.child(spinner_action_btn(
                "upd-modal-installing-btn",
                t!("settings_ui.upd_installing", version = info.version.as_str()).into_owned(),
                BtnKind::Primary,
                None,
                false,
                true,
                true,
                |_, _, _| {},
            ));
        }
        UpdateUiState::ReadyToInstall { staged, .. } => {
            let staged_apply = staged.clone();
            footer_right = footer_right
                .child(action_btn(
                    "upd-modal-later-ready",
                    t!("overlays.upd_modal_later").into_owned(),
                    BtnKind::Secondary,
                    None,
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.update_modal_open = false;
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "upd-modal-install-ready",
                    t!("settings_ui.upd_install_restart").into_owned(),
                    BtnKind::Ok,
                    Some(IconName::Check),
                    false,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.apply_update_action(staged_apply.clone(), cx);
                    }),
                ));
        }
        UpdateUiState::Error(_) => {
            footer_right = footer_right.child(action_btn(
                "upd-modal-close-err",
                t!("common.close").into_owned(),
                BtnKind::Secondary,
                None,
                false,
                false,
                cx.listener(|this, _, _, cx| {
                    this.update_modal_open = false;
                    cx.notify();
                }),
            ));
            if let Some(info_retry) = info_opt.clone() {
                if info_retry.asset.is_some() {
                    footer_right = footer_right.child(action_btn(
                        "upd-modal-retry",
                        t!("overlays.upd_modal_retry").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::RefreshCw),
                        false,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.start_one_click_update(info_retry.clone(), cx);
                        }),
                    ));
                }
            }
        }
        _ => {
            footer_right = footer_right.child(action_btn(
                "upd-modal-close",
                t!("common.close").into_owned(),
                BtnKind::Primary,
                None,
                false,
                false,
                cx.listener(|this, _, _, cx| {
                    this.update_modal_open = false;
                    cx.notify();
                }),
            ));
        }
    }

    div()
        .id("update-modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(rgba(p.bg_backdrop))
        .flex()
        .items_center()
        .justify_center()
        .p(px(SPACE_6))
        .on_click(cx.listener(move |this, _, _, cx| {
            if !is_installing {
                this.update_modal_open = false;
                cx.notify();
            }
        }))
        .child(
            v_flex()
                .id("update-modal-panel")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .w(px(540.))
                .max_w_full()
                .bg(rgb(p.bg_card))
                .border_1()
                .border_color(rgb(p.border))
                .rounded(px(12.))
                .shadow(modal_shadow())
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .px(px(SPACE_6))
                        .py(px(SPACE_4))
                        .rounded_t(px(11.))
                        .border_b_1()
                        .border_color(rgb(p.border_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .child(
                                    Icon::new(IconName::Download)
                                        .small()
                                        .text_color(rgb(p.indigo_active)),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.ink_focal))
                                        .child(heading),
                                ),
                        )
                        .when(!is_installing, |el| {
                            el.child(
                                div()
                                    .id("upd-modal-x")
                                    .size(px(26.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(p.bg_hover)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_modal_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(IconName::X)
                                            .small()
                                            .text_color(rgb(p.ink_muted)),
                                    ),
                            )
                        }),
                )
                .child(div().px(px(SPACE_6)).py(px(SPACE_4)).child(body))
                .child(
                    h_flex()
                        .px(px(SPACE_6))
                        .py(px(SPACE_3))
                        .bg(rgb(p.bg_soft))
                        .border_t_1()
                        .border_color(rgb(p.border_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(footer_left)
                        .child(footer_right),
                )
                .with_animation(
                    SharedString::from(format!("upd-enter-{}", app.update_modal_gen)),
                    Animation::new(Duration::from_millis(130)).with_easing(ease_out_expo),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
}

/// Confirmation modal for one-click batch Agent connect showing exact agents and capabilities.
pub fn render_batch_connect_modal(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let plan = build_batch_connect_plan_filtered(
        &app.snapshot.connect_agents,
        &app.connect_batch_selected,
        app.connect_batch_scope,
    );
    let running = app.connect_batch_running;
    let count = plan.items.len();

    let mut list = v_flex()
        .id("batch-connect-list-scroll")
        .w_full()
        .max_h(px(280.))
        .overflow_y_scrollbar()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .gap(px(SPACE_2));

    for item in &plan.items {
        let mut caps = h_flex().items_center().gap(px(SPACE_GROUP)).flex_wrap();
        if item.do_mcp {
            let (lbl, tone) = if item.repair_mcp {
                (t!("connect.batch_cap_mcp_repair").into_owned(), PillTone::Ochre)
            } else if item.target_scope == ConnectScope::ProjectScoped {
                (
                    t!("connect.batch_cap_mcp_project").into_owned(),
                    PillTone::Accent,
                )
            } else {
                (t!("connect.batch_cap_mcp_all").into_owned(), PillTone::Accent)
            };
            caps = caps.child(pill(lbl, tone));
        }
        if item.do_skill {
            caps = caps.child(pill(
                t!("connect.batch_cap_skill").into_owned(),
                PillTone::Teal,
            ));
        }
        if item.do_hooks {
            let (lbl, tone) = if item.repair_hooks {
                (
                    t!("connect.batch_cap_hooks_repair").into_owned(),
                    PillTone::Ochre,
                )
            } else if item.is_trae_capture_hook {
                (
                    t!("connect.batch_cap_capture_hooks").into_owned(),
                    PillTone::Ok,
                )
            } else {
                (t!("connect.batch_cap_hooks").into_owned(), PillTone::Ok)
            };
            caps = caps.child(pill(lbl, tone));
        }

        let has_repair = item.repair_mcp || item.repair_hooks;
        list = list.child(
            h_flex()
                .w_full()
                .px(px(SPACE_3))
                .py(px(SPACE_2))
                .rounded(px(8.))
                .bg(rgb(p.bg_soft))
                .border_1()
                .border_color(rgb(p.border_soft))
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .child(status_dot(if has_repair {
                            p.ochre
                        } else {
                            p.indigo
                        }))
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink))
                                .child(item.display_name.clone()),
                        ),
                )
                .child(caps),
        );
    }

    let list_group = v_flex()
        .w_full()
        .gap(px(SPACE_GROUP))
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(p.ink_2))
                .child(t!("connect.batch_modal_subtitle", count = count).into_owned()),
        )
        .child(list);

    let list_sep = if memory_core::current_app_locale().is_zh() {
        "、"
    } else {
        ", "
    };
    let mut footnote_group = v_flex().w_full().gap(px(SPACE_GROUP));
    if !plan.already_ready.is_empty() || !plan.skipped_capture_only.is_empty() {
        let mut notes = v_flex().gap(px(SPACE_INLINE));
        if !plan.already_ready.is_empty() {
            notes = notes.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(p.ink_muted))
                    .child(
                        t!(
                            "connect.batch_already_ready",
                            names = plan.already_ready.join(list_sep)
                        )
                        .into_owned(),
                    ),
            );
        }
        if !plan.skipped_capture_only.is_empty() {
            notes = notes.child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(p.ink_muted))
                    .child(
                        t!(
                            "connect.batch_skipped_capture",
                            names = plan.skipped_capture_only.join(list_sep)
                        )
                        .into_owned(),
                    ),
            );
        }
        footnote_group = footnote_group.child(notes);
    }

    footnote_group = footnote_group.child(
        h_flex()
            .items_center()
            .gap(px(SPACE_INLINE))
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(p.ink_muted))
            .child(
                Icon::new(IconName::ShieldCheck)
                    .xsmall()
                    .text_color(rgb(p.ok_dot)),
            )
            .child(t!("connect.batch_backup_note").into_owned()),
    );

    let body = v_flex()
        .gap(px(SPACE_SECTION))
        .child(list_group)
        .child(footnote_group);

    div()
        .id("batch-connect-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(rgba(p.bg_backdrop))
        .flex()
        .items_center()
        .justify_center()
        .p(px(SPACE_6))
        .on_click(cx.listener(move |this, _, _, cx| {
            if !running {
                this.connect_batch_open = false;
                cx.notify();
            }
        }))
        .child(
            v_flex()
                .id("batch-connect-panel")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .w(px(560.))
                .max_w_full()
                .bg(rgb(p.bg_card))
                .border_1()
                .border_color(rgb(p.border))
                .rounded(px(12.))
                .shadow(modal_shadow())
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .px(px(SPACE_6))
                        .py(px(SPACE_4))
                        .rounded_t(px(11.))
                        .border_b_1()
                        .border_color(rgb(p.border_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .child(
                                    Icon::new(IconName::Plug)
                                        .small()
                                        .text_color(rgb(p.indigo_active)),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_CARD_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.ink_focal))
                                        .child(t!("connect.batch_modal_title").into_owned()),
                                ),
                        )
                        .when(!running, |el| {
                            el.child(
                                div()
                                    .id("batch-connect-x")
                                    .size(px(26.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(p.bg_hover)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.connect_batch_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(IconName::X)
                                            .small()
                                            .text_color(rgb(p.ink_muted)),
                                    ),
                            )
                        }),
                )
                .child(div().px(px(SPACE_6)).py(px(SPACE_4)).child(body))
                .child(
                    h_flex()
                        .px(px(SPACE_6))
                        .py(px(SPACE_3))
                        .rounded_b(px(11.))
                        .bg(rgb(p.bg_soft))
                        .border_t_1()
                        .border_color(rgb(p.border_soft))
                        .items_center()
                        .justify_end()
                        .gap(px(SPACE_2))
                        .child(action_btn(
                            "batch-connect-cancel",
                            t!("common.cancel").into_owned(),
                            BtnKind::Secondary,
                            None,
                            false,
                            running,
                            cx.listener(|this, _, _, cx| {
                                this.connect_batch_open = false;
                                cx.notify();
                            }),
                        ))
                        .child(spinner_action_btn(
                            "batch-connect-confirm",
                            if running {
                                t!("connect.batch_running").into_owned()
                            } else {
                                t!("connect.batch_confirm", count = count).into_owned()
                            },
                            BtnKind::Primary,
                            Some(IconName::ShieldCheck),
                            false,
                            running,
                            running || count == 0,
                            cx.listener(|this, _, _, cx| {
                                this.run_batch_connect(cx);
                            }),
                        )),
                )
                .with_animation(
                    SharedString::from(format!("batch-cn-enter-{}", app.connect_batch_gen)),
                    Animation::new(Duration::from_millis(130)).with_easing(ease_out_expo),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
}

fn render_diff_modal_lines(diff: &str) -> AnyElement {
    let p = pal();
    let mut lines = v_flex().w_full().gap(px(1.));
    let mut seen_header = false;
    for raw in diff.lines() {
        let line = raw.trim_end_matches('\r');
        if line.starts_with("### ") {
            let mut hdr = div()
                .w_full()
                .px(px(SPACE_2))
                .py(px(SPACE_1))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_focal))
                .whitespace_nowrap()
                .child(line.trim_start_matches("### ").to_string());
            if seen_header {
                hdr = hdr
                    .mt(px(SPACE_2))
                    .pt(px(SPACE_2))
                    .border_t_1()
                    .border_color(rgb(p.border_soft));
            }
            seen_header = true;
            lines = lines.child(hdr);
            continue;
        }
        let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
            (Some(p.diff_add_bg), p.diff_add_fg)
        } else if line.starts_with('-') && !line.starts_with("---") {
            (Some(p.diff_rem_bg), p.diff_rem_fg)
        } else {
            (None, p.ink_2)
        };
        let mut row = div()
            .w_full()
            .px(px(SPACE_2))
            .py(px(1.))
            .rounded(px(3.))
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_BODY))
            .text_color(rgb(fg))
            .whitespace_nowrap()
            .child(line.to_string());
        if let Some(bg) = bg {
            row = row.bg(rgb(bg));
        }
        lines = lines.child(row);
    }
    div()
        .id("connect-diff-lines-scroll")
        .w_full()
        .max_h(px(360.))
        .overflow_y_scrollbar()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .p(px(SPACE_WELL))
        .rounded(px(8.))
        .bg(rgb(p.bg_well))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(div().w_full().overflow_x_scrollbar().child(lines))
        .into_any_element()
}

fn render_diff_modal_skeleton() -> AnyElement {
    use gpui_kit::component::skeleton::Skeleton;
    let p = pal();
    v_flex()
        .id("connect-diff-skeleton")
        .w_full()
        .gap(px(SPACE_2))
        .p(px(SPACE_WELL))
        .rounded(px(8.))
        .bg(rgb(p.bg_well))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(Skeleton::new().h(px(12.)).w(relative(0.45)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.76)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.38)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.64)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.52)).rounded(px(4.)))
        .into_any_element()
}

/// Centered Config Diff modal supporting both single-agent preview and batch merged diff.
pub fn render_connect_diff_modal(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let is_batch = app.connect_diff_batch;
    let busy = app.connect_applying || app.connect_batch_running;

    let selected_mcp: Vec<&memory_core::AgentConnectStatus> = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| {
            a.detected && a.mcp_supported && app.connect_batch_selected.contains(&a.agent)
        })
        .collect();
    let single_agent = app
        .snapshot
        .connect_agents
        .iter()
        .find(|a| a.agent == app.connect_agent_id);

    let effective_scope = if is_batch {
        app.connect_batch_scope.unwrap_or(ConnectScope::FullArchive)
    } else {
        app.connect_scope
    };
    let scope_label = if effective_scope == ConnectScope::ProjectScoped {
        t!("connect.scope_project").into_owned()
    } else {
        t!("connect.scope_all").into_owned()
    };

    let (title, subtitle, copy_path_opt): (String, String, Option<String>) = if is_batch {
        let names = selected_mcp
            .iter()
            .map(|a| a.display_name.clone())
            .collect::<Vec<_>>()
            .join(" · ");
        (
            t!("connect.diff_modal_batch_title", count = selected_mcp.len()).into_owned(),
            names,
            None,
        )
    } else if let Some(ag) = single_agent {
        (
            t!("connect.diff_modal_single_title", name = ag.display_name.as_str()).into_owned(),
            ag.config_path.clone(),
            Some(ag.config_path.clone()),
        )
    } else {
        (t!("connect.deck_single_diff").into_owned(), String::new(), None)
    };

    let body: AnyElement = if is_batch {
        if app.connect_batch_diff_loading {
            render_diff_modal_skeleton()
        } else if let Some(res) = &app.connect_batch_diff {
            match res {
                Ok(text) if text.trim().is_empty() => v_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_well))
                    .border_1()
                    .border_color(rgb(p.border_soft))
                    .text_size(px(FONT_UI_SM))
                    .text_color(rgb(p.ink_muted))
                    .child(t!("connect.diff_none").into_owned())
                    .into_any_element(),
                Ok(text) => render_diff_modal_lines(text),
                Err(err) => notice_banner(
                    IconName::CircleX,
                    PillTone::Rose,
                    t!("connect.preview_failed", error = err.as_str()).into_owned(),
                )
                .into_any_element(),
            }
        } else {
            render_diff_modal_skeleton()
        }
    } else if let Some(ag) = single_agent {
        let preview_opt = app
            .connect_preview
            .as_ref()
            .filter(|pv| pv.agent == ag.agent && pv.scope == app.connect_scope);
        match preview_opt {
            None => render_diff_modal_skeleton(),
            Some(pv) => match &pv.preview {
                Ok(cfg) if cfg.unified_diff.trim().is_empty() => v_flex()
                    .w_full()
                    .p(px(SPACE_WELL))
                    .rounded(px(8.))
                    .bg(rgb(p.bg_well))
                    .border_1()
                    .border_color(rgb(p.border_soft))
                    .text_size(px(FONT_UI_SM))
                    .text_color(rgb(p.ink_muted))
                    .child(t!("connect.diff_none").into_owned())
                    .into_any_element(),
                Ok(cfg) => render_diff_modal_lines(&cfg.unified_diff),
                Err(err) => notice_banner(
                    IconName::CircleX,
                    PillTone::Rose,
                    t!("connect.preview_failed", error = err.as_str()).into_owned(),
                )
                .into_any_element(),
            },
        }
    } else {
        notice_banner(
            IconName::Info,
            PillTone::Neutral,
            t!("connect.deck_diff_empty").into_owned(),
        )
        .into_any_element()
    };

    let apply_btn: AnyElement = if is_batch {
        let batch_cnt = selected_mcp.len();
        spinner_action_btn(
            "connect-diff-apply-batch",
            t!("connect.diff_apply_batch_btn", count = batch_cnt).into_owned(),
            BtnKind::Primary,
            Some(IconName::ShieldCheck),
            false,
            app.connect_batch_running,
            busy || batch_cnt == 0,
            cx.listener(|this, _, _, cx| {
                this.connect_diff_open = false;
                this.connect_diff_batch = false;
                this.open_batch_connect_modal(cx);
            }),
        )
        .into_any_element()
    } else {
        let aid = single_agent.map(|a| a.agent.clone()).unwrap_or_default();
        let can_apply = single_agent.is_some_and(|a| a.detected && a.mcp_supported);
        spinner_action_btn(
            "connect-diff-apply-single",
            if app.connect_applying {
                t!("connect.writing").into_owned()
            } else {
                t!("connect.diff_apply_btn").into_owned()
            },
            BtnKind::Primary,
            Some(IconName::ShieldCheck),
            false,
            app.connect_applying,
            busy || !can_apply,
            cx.listener(move |this, _, _, cx| {
                if !aid.is_empty() {
                    this.apply_mcp_config(aid.clone(), cx);
                }
            }),
        )
        .into_any_element()
    };

    let subtitle_el: AnyElement = if let Some(path) = copy_path_opt {
        div()
            .id("connect-diff-path-copy")
            .cursor_pointer()
            .min_w_0()
            .truncate()
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_META))
            .text_color(rgb(p.ink_muted))
            .hover(|s| s.text_color(rgb(pal().indigo_active)))
            .child(subtitle)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                this.show_toast(t!("connect.copied_path").into_owned(), cx);
            }))
            .into_any_element()
    } else {
        div()
            .min_w_0()
            .truncate()
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_META))
            .text_color(rgb(p.ink_muted))
            .child(subtitle)
            .into_any_element()
    };

    div()
        .id("connect-diff-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(rgba(p.bg_backdrop))
        .flex()
        .items_center()
        .justify_center()
        .p(px(SPACE_6))
        .on_click(cx.listener(move |this, _, _, cx| {
            if !busy {
                this.connect_diff_open = false;
                this.connect_diff_batch = false;
                cx.notify();
            }
        }))
        .child(
            v_flex()
                .id("connect-diff-panel")
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .w(px(640.))
                .max_w_full()
                .bg(rgb(p.bg_card))
                .border_1()
                .border_color(rgb(p.border))
                .rounded(px(12.))
                .shadow(modal_shadow())
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .px(px(SPACE_6))
                        .py(px(SPACE_4))
                        .rounded_t(px(11.))
                        .bg(rgb(p.bg_soft))
                        .border_b_1()
                        .border_color(rgb(p.border_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .gap(px(SPACE_INLINE))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(px(SPACE_2))
                                        .flex_wrap()
                                        .child(
                                            Icon::new(IconName::GitCompare)
                                                .small()
                                                .text_color(rgb(p.indigo_active)),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FONT_CARD_TITLE))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(p.ink_focal))
                                                .child(title),
                                        )
                                        .child(pill(scope_label, PillTone::Accent)),
                                )
                                .child(subtitle_el),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_1))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .id("connect-diff-refresh")
                                        .aria_label(
                                            t!("connect.deck_batch_diff_refresh").into_owned(),
                                        )
                                        .size(px(26.))
                                        .rounded(px(6.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(p.bg_hover)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if is_batch {
                                                this.refresh_batch_diff(cx);
                                            } else {
                                                this.refresh_connect_preview(cx);
                                            }
                                        }))
                                        .child(
                                            Icon::new(IconName::RefreshCw)
                                                .small()
                                                .text_color(rgb(p.ink_muted)),
                                        ),
                                )
                                .when(!busy, |el| {
                                    el.child(
                                        div()
                                            .id("connect-diff-x")
                                            .size(px(26.))
                                            .rounded(px(6.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.connect_diff_open = false;
                                                this.connect_diff_batch = false;
                                                cx.notify();
                                            }))
                                            .child(
                                                Icon::new(IconName::X)
                                                    .small()
                                                    .text_color(rgb(p.ink_muted)),
                                            ),
                                    )
                                }),
                        ),
                )
                .child(div().px(px(SPACE_6)).py(px(SPACE_4)).child(body))
                .child(
                    h_flex()
                        .px(px(SPACE_6))
                        .py(px(SPACE_3))
                        .rounded_b(px(11.))
                        .bg(rgb(p.bg_soft))
                        .border_t_1()
                        .border_color(rgb(p.border_soft))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_3))
                        .flex_wrap()
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_INLINE))
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(p.ink_muted))
                                .child(
                                    Icon::new(IconName::ShieldCheck)
                                        .xsmall()
                                        .text_color(rgb(p.ok_dot)),
                                )
                                .child(t!("connect.deck_backup_note").into_owned()),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(action_btn(
                                    "connect-diff-close",
                                    t!("common.close").into_owned(),
                                    BtnKind::Secondary,
                                    None,
                                    false,
                                    busy,
                                    cx.listener(|this, _, _, cx| {
                                        this.connect_diff_open = false;
                                        this.connect_diff_batch = false;
                                        cx.notify();
                                    }),
                                ))
                                .child(apply_btn),
                        ),
                )
                .with_animation(
                    SharedString::from(format!("connect-diff-enter-{}", app.connect_diff_gen)),
                    Animation::new(Duration::from_millis(130)).with_easing(ease_out_expo),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
}
