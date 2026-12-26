//! Floating overlays: Command Palette (`⌘K` / `Ctrl+K`), Toast notification bar, and Remember dialog helper.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable, WindowExt};
use gpui_kit::*;

use memory_core::{is_noise_project_path, UninstallPlan};

use crate::app::MemoryRecallApp;
use crate::state::{
    build_palette_items, count_curated_projects, count_hidden_projects, filter_projects_for_tab,
    format_bytes, is_hidden_project, is_pinned_project, merge_projects_with_custom, PaletteAction,
    ProjectPickerTab, ToastTone,
};
use crate::theme::{
    action_btn, code_well, ease_out_expo, modal_shadow, notice_banner, pal, pill, status_dot,
    toast_shadow, tonal_well, BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META,
    FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6, SPACE_GROUP, SPACE_SECTION,
    SPACE_WELL,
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
                .child("未找到匹配的命令或对话"),
        );
    } else {
        let mut last_group = "";
        for (idx, item) in items.iter().enumerate() {
            if item.group != last_group {
                last_group = item.group;
                list = list.child(
                    div()
                        .px(px(SPACE_3))
                        .pt(px(if idx == 0 { SPACE_1 } else { SPACE_3 }))
                        .pb(px(SPACE_1))
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_muted))
                        .child(item.group),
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
                                    .aria_label("搜索命令或对话")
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
                        .child("↑/↓ 选择 · Enter 执行 · Esc 关闭")
                        .child(format!("{} 条结果", items.len())),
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
            ProjectPickerTab::Hidden => "暂无已隐藏项目",
            _ => "没有匹配的项目",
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
            let is_noise = is_noise_project_path(&proj.project_path);
            let pid = proj.project.clone();
            let pid_pin = pid.clone();
            let pid_hide = pid.clone();
            let pending = (proj.pending_count + proj.conflict_count) as usize;
            let path_sub = if proj.project_path.is_empty() {
                "手动添加项目".to_string()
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
                    .child(proj.project.clone()),
            );
            if is_noise {
                title_line = title_line.child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .flex_shrink_0()
                        .child("Bot/临时"),
                );
            }
            if is_hidden && app.project_picker_tab != ProjectPickerTab::Hidden {
                title_line = title_line.child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .flex_shrink_0()
                        .child("· 已隐藏"),
                );
            }

            let mut trailing = h_flex().items_center().gap(px(SPACE_2)).flex_shrink_0();
            if pending > 0 {
                trailing = trailing.child(pill(format!("待审 {pending}"), PillTone::Ochre));
            }
            trailing = trailing.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(pal().ink_muted))
                    .child(format!("{} 会话", proj.session_count)),
            );

            let pin_btn = div()
                .id(SharedString::from(format!("pp-pin-{pid}")))
                .aria_label(if is_pinned { "取消置顶" } else { "置顶项目" })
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
                .aria_label(if is_hidden { "恢复显示" } else { "隐藏项目" })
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
                                            .aria_label("筛选项目")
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
                                    .child(Tab::new().label(format!("常用项目 ({curated_cnt})")))
                                    .child(Tab::new().label(format!("全部 · 含单次/Bot ({})", all_merged.len())))
                                    .child(Tab::new().label(format!("已隐藏 ({hidden_cnt})")))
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
                                        .child("手动添加"),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&app.add_project_path_input)
                                            .h(px(28.))
                                            .cleanable(true)
                                            .aria_label("本地项目路径"),
                                    ),
                                )
                                .child(action_btn(
                                    "pp-add-custom",
                                    "添加",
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
                                .child("↑/↓ 选择 · Enter 切换 · 星标置顶 · 眼睛隐藏")
                                .child(format!("{} / {} 个项目", filtered.len(), all_merged.len())),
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
                .child("撤销"),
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
            .placeholder("简明标题（必填，例如：MCP 默认项目级接入）")
            .default_value(suggested_title)
    });
    let body_state: Entity<TextareaState> = cx.new(|cx| {
        TextareaState::new(window, cx)
            .placeholder("记录结论、原因或避坑细节…")
            .default_value(quote.clone())
    });
    let selected_kind: Rc<Cell<&'static str>> = Rc::new(Cell::new("decision"));
    let selected_scope_global: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let focused_once: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let error_text: Rc<std::cell::RefCell<Option<String>>> = Rc::new(std::cell::RefCell::new(None));

    let kind_options = [
        ("decision", "已决定"),
        ("pitfall", "避坑"),
        ("rule", "经验规则"),
        ("verify", "待验证"),
    ];

    window.open_dialog(cx, move |dialog: Dialog, window, cx| {
        if !focused_once.get() {
            focused_once.set(true);
            title_state.update(cx, |s, cx| {
                s.focus(window, cx);
            });
        }

        let mut kind_row = h_flex().gap(px(SPACE_2)).flex_wrap();
        for (k, lbl) in kind_options {
            let active = selected_kind.get() == k;
            let sk = selected_kind.clone();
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
                        sk.set(k);
                    })
                    .child(lbl),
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
                    .child(format!("当前项目（{default_project}）")),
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
                    .child("global（跨项目个人偏好）"),
            );

        let prov = if !session_id.is_empty() && event_id > 0 {
            format!("来源：{source_agent} · 会话 {session_id} · 第 {event_id} 条")
        } else {
            format!("来源：手动添加到项目 {default_project}")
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
                            .child("记忆类型"),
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
                            .child("归属范围"),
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
                            .child("简明标题 *"),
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
                            .child("记忆内容（保存时自动脱敏）"),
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
                    .child("记住这条结论"),
            )
            .child(body)
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(action_btn(
                        "rem-cancel",
                        "取消",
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
                        "确认记住",
                        BtnKind::Primary,
                        Some(IconName::BookmarkCheck),
                        false,
                        false,
                        move |_, window, cx| {
                            let title = t_save.read(cx).value().to_string();
                            let body = b_save.read(cx).value().to_string();
                            if title.trim().is_empty() {
                                *e_save.borrow_mut() = Some("请填写简明标题后再保存。".into());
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
                        "复制文本",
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
                        "关闭",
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
                        .child(div().text_color(rgb(pal().ink)).child("mrecall 命令行入口"))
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
                        .child(div().text_color(rgb(pal().ink)).child("后台实时监听（Watch）"))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(pal().ink_muted))
                                .child("将会停止"),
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
                                .child("本地数据目录（永久删除）"),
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
                "此操作将永久删除本地数据库、配置与备份，且无法撤销。各 Agent 原始对话历史不会被触碰。",
            )
        } else {
            notice_banner(
                IconName::Info,
                PillTone::Neutral,
                "仅移除 memory-recall 自身接入项与后台监听；本地数据库、备份与各 Agent 原始历史均会保留。",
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
                    .child("确认卸载 Memory Recall 接入项"),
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
                                    .child("将执行的清理项目"),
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
                        "取消",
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
                            "确认卸载并删除数据"
                        } else {
                            "确认卸载"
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
