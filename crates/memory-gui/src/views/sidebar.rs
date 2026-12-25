//! Persistent left navigation rail and symmetric 28px bottom status bar.
//!
//! Visual hierarchy rules:
//! - Recessed chrome (`#E0E8F1`), zero bordered unselected items.
//! - Plain tabular muted numerals for routine counts (no pill soup); tinted pills
//!   reserved strictly for attention badges (`待审 N`).
//! - Compact vertical rhythm fits 8 recent projects + "全部 N 个项目…" + all 6 sources
//!   at 860px window height without clipping.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{
    is_curated_project, is_hidden_project, is_pinned_project, merge_projects_with_custom,
    remind_pending_for, short_hhmm, ActiveView, ProjectTab,
};
use crate::theme::{
    agent_short_name, pill, status_dot, PillTone, BG_CARD, BG_HOVER, BG_SIDEBAR, BORDER, DOT_IDLE,
    FONT_CAPTION, FONT_UI_SM, INDIGO, INDIGO_ACTIVE, INK, INK_2, INK_DISABLED, INK_MUTED,
    MONO_FONT, OCHRE, OK_DOT, STAR_GOLD,
};

fn quiet_count(text: impl Into<SharedString>, muted: bool) -> AnyElement {
    div()
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(if muted { INK_DISABLED } else { INK_MUTED }))
        .flex_shrink_0()
        .child(text.into())
        .into_any_element()
}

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
        .py(px(4.5))
        .rounded(px(7.))
        .bg(if active {
            rgb(BG_CARD).into()
        } else {
            gpui::transparent_black()
        })
        .border_1()
        .border_color(if active {
            rgb(BORDER).into()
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
    let width = if compact { px(190.) } else { px(214.) };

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

    // Merge discovered DB projects with custom_projects, keeping pinned first.
    let all_merged = merge_projects_with_custom(&app.snapshot.projects, &app.snapshot.config);
    let total_projects = all_merged.len();
    let curated_pool: Vec<&memory_core::ProjectSummary> = {
        let curated: Vec<_> = all_merged
            .iter()
            .filter(|p| is_curated_project(p, &app.snapshot.config))
            .collect();
        if curated.is_empty() {
            all_merged
                .iter()
                .filter(|p| !is_hidden_project(&p.project, &app.snapshot.config))
                .collect()
        } else {
            curated
        }
    };
    let mut visible_projects: Vec<&memory_core::ProjectSummary> =
        curated_pool.iter().copied().take(6).collect();
    if !app.active_project.is_empty()
        && !visible_projects.iter().any(|p| p.project == app.active_project)
    {
        if let Some(extra) = all_merged.iter().find(|p| p.project == app.active_project) {
            visible_projects.push(extra);
        }
    }

    let mut project_rows = v_flex().gap(px(1.));
    if visible_projects.is_empty() {
        project_rows = project_rows.child(
            div()
                .px(px(9.))
                .py(px(3.))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(INK_MUTED))
                .child("暂无常用项目"),
        );
    } else {
        for proj in visible_projects {
            let pid = proj.project.clone();
            let pid_click = pid.clone();
            let pr_cnt = (proj.pending_count + proj.conflict_count) as usize;
            let pinned = is_pinned_project(&proj.project, &app.snapshot.config);
            let active =
                app.active_view == ActiveView::Project && app.active_project == proj.project;
            let remind_pending = remind_pending_for(
                &app.snapshot.auto_organize_candidates,
                &app.snapshot.config,
                &proj.project,
            )
            .is_some();
            let trailing = if pr_cnt > 0 || remind_pending {
                let mut t = h_flex().items_center().gap(px(6.)).flex_shrink_0();
                if remind_pending {
                    // Calm ambient dot: new conversations are waiting to be organized.
                    t = t.child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(INDIGO))
                            .flex_shrink_0(),
                    );
                }
                if pr_cnt > 0 {
                    t = t.child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(OCHRE))
                            .flex_shrink_0()
                            .child(pr_cnt.to_string()),
                    );
                }
                Some(t.into_any_element())
            } else {
                None
            };
            let leading = if pinned {
                Icon::new(IconName::Star)
                    .xsmall()
                    .text_color(rgb(STAR_GOLD))
                    .flex_shrink_0()
                    .into_any_element()
            } else {
                status_dot(if active { INDIGO } else { 0x94a3b8 }).into_any_element()
            };
            project_rows = project_rows.child(nav_row(
                SharedString::from(format!("sb-proj-{pid}")),
                active,
                false,
                leading,
                pid,
                true,
                trailing,
                cx.listener(move |this, _, _, cx| {
                    this.open_project(pid_click.clone(), ProjectTab::Context, cx);
                }),
            ));
        }
    }
    project_rows = project_rows.child(nav_row(
        "sb-proj-all",
        false,
        false,
        Icon::new(IconName::Folder)
            .xsmall()
            .text_color(rgb(INK_MUTED))
            .flex_shrink_0()
            .into_any_element(),
        format!("管理 / 全部 {total_projects} 个项目…"),
        false,
        None,
        cx.listener(|this, _, window, cx| {
            this.open_project_picker(window, cx);
        }),
    ));

    let source_order = ["codex", "claude", "opencode", "antigravity", "dsh", "zcode"];
    let active_sources_cnt = source_order
        .iter()
        .filter(|src_id| {
            app.snapshot
                .connect_agents
                .iter()
                .any(|a| a.agent == **src_id && a.detected)
                || app
                    .snapshot
                    .sources
                    .iter()
                    .any(|s| s.source == **src_id && s.session_count > 0)
        })
        .count();
    let mut source_rows = v_flex().gap(px(1.));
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
            Some(quiet_count(trailing_label, !has_data)),
            cx.listener(move |this, _, _, cx| {
                this.toggle_source_filter(sid.clone(), cx);
            }),
        ));
    }

    let sources_open = app.sidebar_sources_open;
    let projects_open = app.sidebar_projects_open;

    let sources_header = div()
        .id("sb-toggle-sources")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.sidebar_sources_open = !this.sidebar_sources_open;
            cx.notify();
        }))
        .child(
            h_flex()
                .items_center()
                .gap(px(4.))
                .child(
                    Icon::new(if sources_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall()
                    .text_color(rgb(INK_MUTED)),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK_MUTED))
                        .child("本地来源"),
                ),
        )
        .child(quiet_count(format!("{active_sources_cnt}/6"), false));

    let projects_header = div()
        .id("sb-toggle-projects")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.sidebar_projects_open = !this.sidebar_projects_open;
            cx.notify();
        }))
        .child(
            h_flex()
                .items_center()
                .gap(px(4.))
                .child(
                    Icon::new(if projects_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall()
                    .text_color(rgb(INK_MUTED)),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK_MUTED))
                        .child("项目档案"),
                ),
        )
        .child(quiet_count(format!("{}/{}", curated_pool.len(), total_projects), false));

    let mut sources_section = v_flex().gap(px(2.)).child(sources_header);
    if sources_open {
        sources_section = sources_section.child(source_rows);
    }

    let mut projects_section = v_flex().gap(px(2.)).child(projects_header);
    if projects_open {
        projects_section = projects_section.child(project_rows);
    }

    v_flex()
        .w(width)
        .h_full()
        .flex_shrink_0()
        .bg(rgb(BG_SIDEBAR))
        .border_r_1()
        .border_color(rgb(BORDER))
        .pt(px(8.))
        .px(px(10.))
        .pb(px(8.))
        .gap(px(8.))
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
                        .gap(px(1.))
                        .child(nav_row(
                            "nav-overview",
                            app.active_view == ActiveView::Overview,
                            false,
                            Icon::new(IconName::Layers)
                                .small()
                                .text_color(rgb(if app.active_view == ActiveView::Overview {
                                    INDIGO_ACTIVE
                                } else {
                                    INK_2
                                }))
                                .flex_shrink_0()
                                .into_any_element(),
                            "缓存总览",
                            false,
                            if app.snapshot.cache_telemetry.total_hits_7d > 0 {
                                Some(quiet_count(
                                    format!("{} 命中", app.snapshot.cache_telemetry.total_hits_7d),
                                    false,
                                ))
                            } else {
                                None
                            },
                            cx.listener(|this, _, _, cx| {
                                this.set_view(ActiveView::Overview);
                                this.reload_snapshot(cx);
                                cx.notify();
                            }),
                        ))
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
                            Some(quiet_count(all_conv_cnt.to_string(), false)),
                            cx.listener(|this, _, _, cx| {
                                this.conv_starred_only = false;
                                this.conv_source_filter = None;
                                this.set_view(ActiveView::Conversations);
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
                            Some(quiet_count(starred_cnt.to_string(), false)),
                            cx.listener(|this, _, _, cx| {
                                this.conv_starred_only = true;
                                this.conv_source_filter = None;
                                this.set_view(ActiveView::Conversations);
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
                            "项目记忆",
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
                                this.set_view(ActiveView::Project);
                                this.reload_snapshot(cx);
                            }),
                        )),
                )
                // Local sources list FIRST (6 fixed items, always visible without scrolling)
                .child(sources_section)
                // Curated projects list (pinned first + active + manage/all trigger)
                .child(projects_section),
        )
        // Footer utility nav
        .child(
            v_flex()
                .pt(px(6.))
                .border_t_1()
                .border_color(rgb(BORDER))
                .gap(px(1.))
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
                    "Agent 接入",
                    false,
                    Some(quiet_count(format!("{connected_cnt}/{detected_cnt}"), false)),
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Connect);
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
                        this.set_view(ActiveView::Settings);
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
    let auto_project = app.auto_running_project.clone();
    let is_busy = app.is_syncing
        || app.syncing_source.is_some()
        || app.is_distilling
        || app.is_migrating
        || auto_project.is_some();
    let detected = app
        .snapshot
        .connect_agents
        .iter()
        .filter(|a| a.detected)
        .count();
    let status_text = if app.is_syncing || app.syncing_source.is_some() {
        "正在增量同步本地来源…".to_string()
    } else if app.is_distilling {
        format!("正在从 {} 提炼项目记忆…", app.active_project)
    } else if app.is_migrating {
        "正在迁移会话…".to_string()
    } else if let Some(ref p) = auto_project {
        format!("后台整理中 · {p}")
    } else if paused {
        "已暂停采集".to_string()
    } else if app.snapshot.config.watch_enabled {
        format!("本机在线 · {detected} 来源 · 实时监听")
    } else {
        format!("本机在线 · {detected} 来源 · 自动脱敏")
    };
    let last_sync = app
        .snapshot
        .overview
        .last_sync_at
        .as_deref()
        .map(short_hhmm)
        .unwrap_or_else(|| "尚未同步".to_string());

    let dot_color = if is_busy {
        INDIGO
    } else if paused {
        STAR_GOLD
    } else {
        OK_DOT
    };
    let dot_el = if is_busy {
        status_dot(dot_color)
            .with_animation(
                "sb-status-pulse",
                Animation::new(Duration::from_millis(900))
                    .repeat()
                    .with_easing(bounce(ease_in_out)),
                |el, delta| el.opacity(1.0 - delta * 0.65),
            )
            .into_any_element()
    } else {
        status_dot(dot_color).into_any_element()
    };

    let sync_icon = if app.is_syncing {
        Spinner::new()
            .xsmall()
            .color(Hsla::from(rgb(INDIGO_ACTIVE)))
            .into_any_element()
    } else {
        Icon::new(IconName::RefreshCw)
            .xsmall()
            .text_color(rgb(INK_2))
            .into_any_element()
    };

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
                .child(dot_el)
                .child(div().min_w_0().truncate().child(status_text))
                .children(auto_project.is_some().then(|| {
                    div()
                        .id("sb-auto-cancel")
                        .flex()
                        .items_center()
                        .h(px(20.))
                        .px(px(7.))
                        .rounded(px(5.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(INDIGO_ACTIVE))
                        .hover(|s| s.bg(rgb(BG_HOVER)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_auto_organize(cx);
                        }))
                        .child("取消")
                })),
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
                        .text_color(rgb(if app.is_syncing { INDIGO_ACTIVE } else { INK_2 }))
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .whitespace_nowrap()
                        .hover(|s| s.bg(rgb(BG_HOVER)).text_color(rgb(INK)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_sync_all(cx);
                        }))
                        .child(sync_icon)
                        .child(if app.is_syncing { "同步中…" } else { "立即同步" }),
                ),
        )
}
