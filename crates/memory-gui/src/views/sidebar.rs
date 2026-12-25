//! Persistent left navigation rail and symmetric 28px bottom status bar.

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{short_hhmm, ActiveView, ProjectTab};
use crate::theme::{
    agent_short_name, pill, status_dot, PillTone, BG_CARD, BG_HOVER, BG_SIDEBAR, BORDER,
    DOT_IDLE, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, INDIGO, INDIGO_ACTIVE,
    INK, INK_2, INK_DISABLED, INK_MUTED, MONO_FONT, OK_DOT, PALETTE_SHORTCUT_LABEL, STAR_GOLD,
};

fn nav_row(
    id: impl Into<ElementId>,
    active: bool,
    disabled: bool,
    leading: AnyElement,
    label: impl Into<SharedString>,
    mono: bool,
    trailing: Option<AnyElement>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let mut row = div()
        .id(id.into())
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(6.5))
        .rounded(px(8.))
        .border_1()
        .border_color(if active {
            rgb(BORDER).into()
        } else {
            gpui::transparent_black()
        })
        .bg(if active {
            rgb(BG_CARD).into()
        } else {
            gpui::transparent_black()
        })
        .child(leading);

    let mut text = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(FONT_UI_SM))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(rgb(if disabled {
            INK_DISABLED
        } else if active {
            INDIGO_ACTIVE
        } else {
            INK_2
        }))
        .child(label.into());
    if mono {
        text = text.font_family(MONO_FONT).text_size(px(FONT_CAPTION));
    }
    row = row.child(text);

    if let Some(tr) = trailing {
        row = row.child(tr);
    }

    if disabled {
        row.cursor_default()
    } else {
        row.cursor_pointer()
            .hover(move |s| {
                if active {
                    s
                } else {
                    s.bg(rgb(BG_HOVER)).text_color(rgb(INK))
                }
            })
            .on_click(on_click)
    }
}

pub fn render_sidebar(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let width = if compact { px(218.) } else { px(224.) };
    let top_pad = if cfg!(target_os = "macos") {
        px(36.)
    } else {
        px(12.)
    };

    let all_conv_cnt = app.snapshot.all_sessions_count;
    let starred_cnt = app.snapshot.starred_count;
    let review_cnt = app.snapshot.review_memories.len();
    let detected_cnt = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected)
        .count();
    let connected_cnt = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected && a.mcp_configured)
        .count();

    let is_all_active = matches!(app.active_view, ActiveView::Conversations | ActiveView::Transfer)
        && !app.conv_starred_only
        && app.conv_source_filter.is_none();
    let is_star_active = app.active_view == ActiveView::Conversations && app.conv_starred_only;

    let mut project_rows = v_flex().gap(px(2.));
    if app.snapshot.projects.is_empty() {
        project_rows = project_rows.child(
            div()
                .px(px(9.))
                .py(px(4.))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(INK_MUTED))
                .child("暂无项目档案"),
        );
    } else {
        for proj in &app.snapshot.projects {
            let pid = proj.project.clone();
            let pid_click = pid.clone();
            let pr_cnt = (proj.pending_count + proj.conflict_count) as usize;
            let active =
                app.active_view == ActiveView::Project && app.active_project == proj.project;
            let trailing = if pr_cnt > 0 {
                Some(pill(pr_cnt.to_string(), PillTone::Ochre).into_any_element())
            } else {
                None
            };
            project_rows = project_rows.child(nav_row(
                SharedString::from(format!("sb-proj-{pid}")),
                active,
                false,
                status_dot(INDIGO).into_any_element(),
                pid,
                true,
                trailing,
                cx.listener(move |this, _, _, cx| {
                    this.open_project(pid_click.clone(), ProjectTab::Context, cx);
                }),
            ));
        }
    }

    let source_order = ["codex", "claude", "opencode", "antigravity", "dsh", "zcode"];
    let mut source_rows = v_flex().gap(px(2.));
    for src_id in source_order {
        let detected = app
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == src_id)
            .map(|a| a.detected)
            .unwrap_or(false);
        let sess_cnt = app
            .snapshot
            .sources
            .iter()
            .find(|s| s.source == src_id)
            .map(|s| s.session_count)
            .unwrap_or(0);
        let has_data = detected || sess_cnt > 0;
        let active = app.active_view == ActiveView::Conversations
            && app.conv_source_filter.as_deref() == Some(src_id);
        let sid = src_id.to_string();
        let trailing_label = if has_data {
            sess_cnt.to_string()
        } else {
            "未检".to_string()
        };
        source_rows = source_rows.child(nav_row(
            SharedString::from(format!("sb-src-{src_id}")),
            active,
            !has_data,
            status_dot(if has_data { OK_DOT } else { DOT_IDLE }).into_any_element(),
            agent_short_name(src_id),
            false,
            Some(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(if has_data { INK_MUTED } else { INK_DISABLED }))
                    .flex_shrink_0()
                    .child(trailing_label)
                    .into_any_element(),
            ),
            cx.listener(move |this, _, _, cx| {
                this.toggle_source_filter(sid.clone(), cx);
            }),
        ));
    }

    v_flex()
        .w(width)
        .h_full()
        .flex_shrink_0()
        .bg(rgb(BG_SIDEBAR))
        .border_r_1()
        .border_color(rgb(BORDER))
        .pt(top_pad)
        .px(px(10.))
        .pb(px(10.))
        .gap(px(10.))
        // Brand row (NO fake traffic lights; real macOS lights sit cleanly above in top_pad)
        .child(
            h_flex()
                .items_center()
                .gap(px(9.))
                .px(px(6.))
                .pb(px(10.))
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .size(px(28.))
                        .rounded(px(8.))
                        .bg(rgb(INDIGO))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(Icon::new(IconName::Layers).small().text_color(rgb(BG_CARD))),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(INK))
                                .line_height(px(17.))
                                .truncate()
                                .child("Memory Recall"),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .text_color(rgb(INK_MUTED))
                                .line_height(px(15.))
                                .truncate()
                                .child("跨 Agent 记忆与续作"),
                        ),
                ),
        )
        // Scrollable nav sections
        .child(
            v_flex()
                .id("sidebar-nav-scroll")
                .flex_1()
                .min_h_0()
                .gap(px(12.))
                .overflow_y_scrollbar()
                // Primary workspace nav
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(nav_row(
                            "nav-all-conv",
                            is_all_active,
                            false,
                            Icon::new(IconName::MessageSquare)
                                .small()
                                .text_color(rgb(if is_all_active { INDIGO_ACTIVE } else { INK_2 }))
                                .flex_shrink_0()
                                .into_any_element(),
                            "全部对话",
                            false,
                            Some(
                                pill(all_conv_cnt.to_string(), PillTone::Neutral)
                                    .into_any_element(),
                            ),
                            cx.listener(|this, _, _, cx| {
                                this.conv_starred_only = false;
                                this.conv_source_filter = None;
                                this.active_view = ActiveView::Conversations;
                                this.refresh_sessions_async(cx);
                                cx.notify();
                            }),
                        ))
                        .child(nav_row(
                            "nav-starred",
                            is_star_active,
                            false,
                            Icon::new(IconName::Star)
                                .small()
                                .text_color(rgb(if is_star_active { STAR_GOLD } else { INK_2 }))
                                .flex_shrink_0()
                                .into_any_element(),
                            "我的收藏",
                            false,
                            Some(
                                pill(starred_cnt.to_string(), PillTone::Neutral)
                                    .into_any_element(),
                            ),
                            cx.listener(|this, _, _, cx| {
                                this.conv_starred_only = true;
                                this.conv_source_filter = None;
                                this.active_view = ActiveView::Conversations;
                                this.refresh_sessions_async(cx);
                                cx.notify();
                            }),
                        ))
                        .child(nav_row(
                            "nav-project",
                            app.active_view == ActiveView::Project,
                            false,
                            Icon::new(IconName::BookOpen)
                                .small()
                                .text_color(rgb(if app.active_view == ActiveView::Project {
                                    INDIGO_ACTIVE
                                } else {
                                    INK_2
                                }))
                                .flex_shrink_0()
                                .into_any_element(),
                            "项目记忆与接力",
                            false,
                            if review_cnt > 0 {
                                Some(
                                    pill(format!("待审 {review_cnt}"), PillTone::Ochre)
                                        .into_any_element(),
                                )
                            } else {
                                None
                            },
                            cx.listener(|this, _, _, cx| {
                                this.active_view = ActiveView::Project;
                                this.reload_snapshot(cx);
                            }),
                        )),
                )
                // Projects list
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .px(px(9.))
                                .pb(px(2.))
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK_MUTED))
                                .child("项目档案"),
                        )
                        .child(project_rows),
                )
                // Local sources list
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .px(px(9.))
                                .pb(px(2.))
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK_MUTED))
                                .child("本地来源"),
                        )
                        .child(source_rows),
                ),
        )
        // Footer utility nav
        .child(
            v_flex()
                .pt(px(8.))
                .border_t_1()
                .border_color(rgb(BORDER))
                .gap(px(2.))
                .child(nav_row(
                    "nav-cmd-palette",
                    false,
                    false,
                    Icon::new(IconName::Search)
                        .small()
                        .text_color(rgb(INK_2))
                        .flex_shrink_0()
                        .into_any_element(),
                    "快速命令",
                    false,
                    Some(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(rgb(BG_CARD))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(INK_MUTED))
                            .flex_shrink_0()
                            .child(PALETTE_SHORTCUT_LABEL)
                            .into_any_element(),
                    ),
                    cx.listener(|this, _, window, cx| {
                        this.open_command_palette(window, cx);
                    }),
                ))
                .child(nav_row(
                    "nav-connect",
                    app.active_view == ActiveView::Connect,
                    false,
                    Icon::new(IconName::Plug)
                        .small()
                        .text_color(rgb(if app.active_view == ActiveView::Connect {
                            INDIGO_ACTIVE
                        } else {
                            INK_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    "Agent 接入中心",
                    false,
                    Some(
                        pill(format!("{connected_cnt}/{detected_cnt}"), PillTone::Accent)
                            .into_any_element(),
                    ),
                    cx.listener(|this, _, _, cx| {
                        this.active_view = ActiveView::Connect;
                        this.refresh_connect_preview(cx);
                        cx.notify();
                    }),
                ))
                .child(nav_row(
                    "nav-settings",
                    app.active_view == ActiveView::Settings,
                    false,
                    Icon::new(IconName::Settings)
                        .small()
                        .text_color(rgb(if app.active_view == ActiveView::Settings {
                            INDIGO_ACTIVE
                        } else {
                            INK_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    "数据与设置",
                    false,
                    None,
                    cx.listener(|this, _, _, cx| {
                        this.active_view = ActiveView::Settings;
                        this.reload_snapshot(cx);
                    }),
                )),
        )
}

pub fn render_status_bar(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let paused = app.snapshot.config.privacy_paused;
    let detected = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected)
        .count();
    let watch_label = if paused {
        ""
    } else if app.snapshot.config.watch_enabled {
        " · 实时监听"
    } else {
        " · 监听已关"
    };
    let status_text = if paused {
        "已暂停本地采集（隐私模式）".to_string()
    } else {
        format!("本机在线 · {detected} 个本地来源 · 自动脱敏{watch_label}")
    };
    let last_sync = app
        .snapshot
        .overview
        .last_sync_at
        .as_deref()
        .map(short_hhmm)
        .unwrap_or_else(|| "尚未同步".to_string());

    h_flex()
        .h(px(28.))
        .w_full()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(12.))
        .bg(rgb(BG_SIDEBAR))
        .border_t_1()
        .border_color(rgb(BORDER))
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(INK_MUTED))
        .child(
            h_flex()
                .min_w_0()
                .flex_1()
                .items_center()
                .gap(px(6.))
                .child(status_dot(if paused { STAR_GOLD } else { OK_DOT }))
                .child(div().min_w_0().truncate().child(status_text)),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(INK_MUTED))
                        .child(format!("上次同步：{last_sync}")),
                )
                .child(
                    div()
                        .id("btn-sb-sync")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .h(px(22.))
                        .px(px(7.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_color(rgb(INK_2))
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .whitespace_nowrap()
                        .hover(|s| s.bg(rgb(BG_HOVER)).text_color(rgb(INK)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_sync_all(cx);
                        }))
                        .child(Icon::new(IconName::RefreshCw).xsmall().text_color(rgb(INK_2)))
                        .child(if app.is_syncing { "同步中…" } else { "立即同步" }),
                ),
        )
}
