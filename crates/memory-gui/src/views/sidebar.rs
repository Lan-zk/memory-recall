//! Persistent left navigation rail (Contextual Rail / 方案 D) and symmetric 28px status bar.
//!
//! Visual hierarchy rules:
//! - Single-layer frosted chrome (inherited from outer root), zero bordered unselected nav items.
//! - Primary nav stays fixed (`实时总览` / `记忆缓存` / `会话与交接`), while the middle rail
//!   adapts strictly to the active view so every click operates on the current page.
//!   Operation controls (section toggles, filter/search inputs, action rows) stay pinned;
//!   only content rows scroll inside the middle rail:
//!   - `Overview`: `已接入回流` vs `仅旁路采集` source health groups.
//!   - `Project` (`记忆缓存`): inline-searchable project archive with `全部项目` + `L0`/`L1·N` badges.
//!   - `Conversations` / `Transfer`: combinable `按来源筛选` 2-col chip cloud × `按项目筛选` list.
//!   - `Connect` / `Settings`: clean rail (no redundant lists alongside page-local controls).
//! - Hard floor 11px (`FONT_MONO_META`) and plain tabular muted numerals for routine counts.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{
    count_wired_agents, is_agent_wired, is_curated_project, is_hidden_project, is_pinned_project,
    remind_pending_for, short_hhmm, ActiveView, CacheDrillLevel,
    CacheScope, ProjectTab, SettingsAnchor, UpdateUiState,
};
use crate::theme::{
    agent_brand_icon, agent_compact_name, agent_dot_color, agent_short_name, is_dark_mode, pal,
    status_dot, status_ring, FONT_CAPTION, FONT_MONO_META, FONT_UI_SM, MONO_FONT, SPACE_1,
    SPACE_2, SPACE_3, SPACE_INLINE, SPACE_SECTION,
};

const CANONICAL_SOURCE_ORDER: [&str; 15] = [
    "codex",
    "claude",
    "cursor",
    "gemini_cli",
    "workbuddy",
    "opencode",
    "antigravity",
    "dsh",
    "zcode",
    "hermes",
    "pi",
    "omp",
    "qwen_work",
    "trae_cn",
    "grok_bot",
];

fn quiet_count(text: impl Into<SharedString>, muted: bool) -> AnyElement {
    div()
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_META))
        .text_color(rgb(if muted {
            pal().ink_disabled
        } else {
            pal().ink_muted
        }))
        .flex_shrink_0()
        .child(text.into())
        .into_any_element()
}

fn nav_row_styled(
    id: impl Into<ElementId>,
    active: bool,
    disabled: bool,
    secondary: bool,
    muted_label: bool,
    leading: AnyElement,
    label: impl Into<SharedString>,
    mono: bool,
    trailing: Option<AnyElement>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let dark = is_dark_mode();
    let (bg_col, bd_col) = if active {
        if secondary {
            if dark {
                (rgba(0x3b76b830).into(), rgba(0x6ca3de56).into())
            } else {
                (rgb(pal().indigo_soft).into(), rgb(pal().indigo_border).into())
            }
        } else {
            (rgb(pal().bg_card).into(), rgb(pal().border).into())
        }
    } else {
        (gpui::transparent_black(), gpui::transparent_black())
    };
    let mut row = div()
        .id(id.into())
        .w_full()
        .min_w_0()
        .h(px(28.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_2))
        .px(px(SPACE_2))
        .rounded(px(7.))
        .bg(bg_col)
        .border_1()
        .border_color(bd_col)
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
            pal().ink_disabled
        } else if active {
            pal().indigo_active
        } else if muted_label {
            pal().ink_muted
        } else {
            pal().ink_2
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
                    s.bg(rgb(pal().bg_hover)).text_color(rgb(if muted_label {
                        pal().ink_2
                    } else {
                        pal().ink
                    }))
                }
            })
            .on_click(on_click)
    }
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
    nav_row_styled(id, active, disabled, false, false, leading, label, mono, trailing, on_click)
}

fn sub_nav_row(
    id: impl Into<ElementId>,
    active: bool,
    muted_label: bool,
    leading: AnyElement,
    label: impl Into<SharedString>,
    mono: bool,
    trailing: Option<AnyElement>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    nav_row_styled(id, active, false, true, muted_label, leading, label, mono, trailing, on_click)
}

fn section_label(
    title: impl Into<SharedString>,
    right_text: String,
    accent_right: bool,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .px(px(SPACE_2))
        .py(px(SPACE_1))
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_muted))
                .child(title.into()),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .font_weight(if accent_right {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if accent_right {
                    pal().indigo_active
                } else {
                    pal().ink_muted
                }))
                .flex_shrink_0()
                .child(right_text),
        )
}

fn collapsible_header(
    id: &'static str,
    title: impl Into<SharedString>,
    open: bool,
    right_text: String,
    accent_right: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(px(24.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(SPACE_1))
        .px(px(SPACE_2))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(on_click)
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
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
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_muted))
                        .child(title.into()),
                ),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(if accent_right {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if accent_right {
                    pal().indigo_active
                } else {
                    pal().ink_muted
                }))
                .flex_shrink_0()
                .child(right_text),
        )
}

fn collect_visible_sources(app: &MemoryRecallApp) -> Vec<(&'static str, i64, bool, bool, bool)> {
    // (src_id, session_count, wired, connectable, rank)
    let mut rows: Vec<(&'static str, i64, bool, bool, usize)> = CANONICAL_SOURCE_ORDER
        .iter()
        .enumerate()
        .filter_map(|(rank, &src_id)| {
            let status = app.snapshot.connect_agents.iter().find(|a| a.agent == src_id);
            let detected = status.map(|a| a.detected).unwrap_or(false);
            let wired = status.is_some_and(is_agent_wired);
            let connectable = status
                .map(|a| a.detected && (a.mcp_supported || a.skill_supported || a.hook_supported))
                .unwrap_or(false);
            let sess_cnt = app
                .snapshot
                .sources
                .iter()
                .find(|s| s.source == src_id)
                .map(|s| s.session_count)
                .unwrap_or(0);
            let is_filtered = app.conv_source_filter.as_deref() == Some(src_id);
            let has_data = detected || sess_cnt > 0;
            (has_data || is_filtered).then_some((src_id, sess_cnt, wired, connectable, rank))
        })
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.4.cmp(&b.4)));
    rows.into_iter()
        .map(|(src_id, sess_cnt, wired, connectable, _)| (src_id, sess_cnt, wired, connectable, true))
        .collect()
}

fn tier_badge(label: String, is_l0: bool) -> AnyElement {
    div()
        .h(px(18.))
        .flex()
        .items_center()
        .px(px(SPACE_1))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(if is_l0 {
            pal().indigo_border
        } else {
            pal().teal_border
        }))
        .bg(rgb(if is_l0 {
            pal().indigo_soft
        } else {
            pal().teal_soft
        }))
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_META))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if is_l0 {
            pal().indigo_active
        } else {
            pal().teal
        }))
        .flex_shrink_0()
        .child(label)
        .into_any_element()
}

/// Split middle-rail output into pinned controls and the scrollable content body.
struct SidebarContextual {
    fixed_top: Option<AnyElement>,
    scroll_body: Option<AnyElement>,
    fixed_bottom: Option<AnyElement>,
}

fn sidebar_scroll_area(id: &'static str, content: AnyElement) -> AnyElement {
    v_flex()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .child(content)
        .into_any_element()
}

fn render_overview_sources_section(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> SidebarContextual {
    let sources = collect_visible_sources(app);
    if sources.is_empty() {
        return SidebarContextual {
            fixed_top: None,
            scroll_body: Some(sidebar_scroll_area(
                "sidebar-overview-scroll",
                v_flex()
                    .gap(px(SPACE_1))
                    .child(section_label(
                        t!("nav.local_sources").into_owned(),
                        t!("nav.active_count", count = 0).into_owned(),
                        false,
                    ))
                    .child(nav_row(
                        "sb-src-empty",
                        false,
                        false,
                        status_dot(pal().dot_idle).into_any_element(),
                        t!("nav.no_local_sources").into_owned(),
                        false,
                        None,
                        cx.listener(|this, _, _, cx| {
                            this.jump_to_settings_anchor(SettingsAnchor::Sources, cx);
                        }),
                    ))
                    .into_any_element(),
            )),
            fixed_bottom: None,
        };
    }

    let wired: Vec<_> = sources.iter().copied().filter(|s| s.2).collect();
    let unwired: Vec<_> = sources.iter().copied().filter(|s| !s.2).collect();
    let orca_bot_sessions: i64 = app
        .snapshot
        .projects
        .iter()
        .filter(|p| memory_core::is_orca_bot_project(&p.project, &p.project_path))
        .map(|p| p.session_count)
        .sum();
    let orca_bot_calls: i64 = app
        .snapshot
        .cache_telemetry
        .by_agent
        .iter()
        .find(|u| u.agent == "orca_bot")
        .map(|u| u.calls_7d)
        .unwrap_or(0);

    let mut container = v_flex().gap(px(SPACE_SECTION));

    if !wired.is_empty() || orca_bot_sessions > 0 || orca_bot_calls > 0 {
        let wired_total = wired.len() + usize::from(orca_bot_sessions > 0 || orca_bot_calls > 0);
        let mut group = v_flex()
            .gap(px(SPACE_1))
            .child(section_label(
                t!("nav.wired_in").into_owned(),
                wired_total.to_string(),
                false,
            ));
        for (src_id, sess_cnt, _, _, _) in wired {
            let sid = src_id.to_string();
            group = group.child(sub_nav_row(
                SharedString::from(format!("sb-ov-wired-{src_id}")),
                false,
                false,
                status_dot(agent_dot_color(src_id)).into_any_element(),
                agent_short_name(src_id),
                false,
                Some(quiet_count(sess_cnt.to_string(), sess_cnt == 0)),
                cx.listener(move |this, _, _, cx| {
                    this.open_agent_conversations(sid.clone(), None, cx);
                }),
            ));
        }
        if orca_bot_sessions > 0 || orca_bot_calls > 0 {
            group = group.child(sub_nav_row(
                "sb-ov-wired-orca_bot",
                false,
                false,
                status_dot(agent_dot_color("orca_bot")).into_any_element(),
                agent_short_name("orca_bot"),
                false,
                Some(quiet_count(
                    orca_bot_sessions.to_string(),
                    orca_bot_sessions == 0,
                )),
                cx.listener(|this, _, _, cx| {
                    this.conv_source_filter = None;
                    this.conv_project_filter =
                        Some(memory_core::ORCA_BOTS_GROUP_FILTER.to_string());
                    this.sidebar_orca_bots_open = true;
                    this.set_view(ActiveView::Conversations);
                    this.reload_snapshot(cx);
                }),
            ));
        }
        container = container.child(group);
    }

    if !unwired.is_empty() {
        let dark = is_dark_mode();
        let mut group = v_flex()
            .gap(px(SPACE_1))
            .child(section_label(
                t!("nav.capture_only").into_owned(),
                unwired.len().to_string(),
                false,
            ));
        for (src_id, sess_cnt, _, connectable, _) in unwired {
            let sid = src_id.to_string();
            let trailing = if connectable {
                div()
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .px(px(SPACE_2))
                    .rounded(px(5.))
                    .bg(rgba(if dark { 0xffffff0e } else { 0x0f172a0a }))
                    .border_1()
                    .border_color(rgba(pal().chrome_border_rgba))
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(pal().ink_muted))
                    .flex_shrink_0()
                    .child(t!("nav.pending_connect").into_owned())
                    .into_any_element()
            } else {
                quiet_count(sess_cnt.to_string(), sess_cnt == 0)
            };
            group = group.child(sub_nav_row(
                SharedString::from(format!("sb-ov-cap-{src_id}")),
                false,
                true,
                status_ring(agent_dot_color(src_id)).into_any_element(),
                agent_short_name(src_id),
                false,
                Some(trailing),
                cx.listener(move |this, _, _, cx| {
                    if connectable {
                        this.open_connect_agent(sid.clone(), cx);
                    } else {
                        this.open_agent_conversations(sid.clone(), None, cx);
                    }
                }),
            ));
        }
        container = container.child(group);
    }

    SidebarContextual {
        fixed_top: None,
        scroll_body: Some(sidebar_scroll_area(
            "sidebar-overview-scroll",
            container.into_any_element(),
        )),
        fixed_bottom: None,
    }
}

fn render_cache_projects_section(
    app: &MemoryRecallApp,
    all_merged: &[memory_core::ProjectSummary],
    curated_pool: &[&memory_core::ProjectSummary],
    cx: &mut Context<MemoryRecallApp>,
) -> SidebarContextual {
    let total_projects = all_merged.len();
    let projects_open = app.sidebar_projects_open;
    let query = app.sidebar_project_query.trim().to_lowercase();

    let header = collapsible_header(
        "sb-toggle-projects",
        t!("nav.projects").into_owned(),
        projects_open,
        format!("{}/{}", curated_pool.len(), total_projects),
        false,
        cx.listener(|this, _, _, cx| {
            this.sidebar_projects_open = !this.sidebar_projects_open;
            cx.notify();
        }),
    );

    if !projects_open {
        return SidebarContextual {
            fixed_top: Some(
                v_flex()
                    .flex_shrink_0()
                    .gap(px(SPACE_1))
                    .child(header)
                    .into_any_element(),
            ),
            scroll_body: None,
            fixed_bottom: None,
        };
    }

    // Precompute per-project (has_l0, l1_count) across active project-scoped memories.
    let mut tier_stats: BTreeMap<&str, (bool, usize)> = BTreeMap::new();
    for m in &app.snapshot.all_memories {
        if m.scope == "project" && m.status == "active" {
            let entry = tier_stats.entry(m.project.as_str()).or_insert((false, 0));
            if m.tier == "l0" {
                entry.0 = true;
            } else if m.tier == "l1" {
                entry.1 += 1;
            }
        }
    }

    let mut fixed_top = v_flex()
        .flex_shrink_0()
        .gap(px(SPACE_1))
        .child(header)
        .child(
            div().pb(px(SPACE_1)).child(
                Input::new(&app.sidebar_project_search_input)
                    .h(px(26.))
                    .cleanable(true)
                    .aria_label(t!("nav.filter_projects_aria").into_owned())
                    .prefix(
                        Icon::new(IconName::Search)
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                    ),
            ),
        );

    if query.is_empty() {
        let all_active =
            app.cache_scope == CacheScope::AllProjects && app.project_tab == ProjectTab::Context;
        fixed_top = fixed_top.child(sub_nav_row(
            "sb-cache-all-projects",
            all_active,
            false,
            Icon::new(IconName::Layers)
                .xsmall()
                .text_color(rgb(if all_active {
                    pal().indigo_active
                } else {
                    pal().ink_muted
                }))
                .flex_shrink_0()
                .into_any_element(),
            t!("nav.all_projects").into_owned(),
            false,
            Some(quiet_count(total_projects.to_string(), total_projects == 0)),
            cx.listener(|this, _, _, cx| {
                this.project_tab = ProjectTab::Context;
                this.cache_scope = CacheScope::AllProjects;
                this.cache_drill = CacheDrillLevel::Overview;
                cx.notify();
            }),
        ));
    }

    let mut body = v_flex().gap(px(SPACE_1));

    let mut visible_projects: Vec<&memory_core::ProjectSummary> = if !query.is_empty() {
        all_merged
            .iter()
            .filter(|p| !is_hidden_project(&p.project, &app.snapshot.config))
            .filter(|p| !memory_core::is_orca_bot_project(&p.project, &p.project_path))
            .filter(|p| {
                p.project.to_lowercase().contains(&query)
                    || p.project_path.to_lowercase().contains(&query)
            })
            .take(12)
            .collect()
    } else {
        let mut list: Vec<&memory_core::ProjectSummary> = curated_pool
            .iter()
            .copied()
            .filter(|p| !memory_core::is_orca_bot_project(&p.project, &p.project_path))
            .take(10)
            .collect();
        if app.cache_scope == CacheScope::SingleProject
            && !app.active_project.is_empty()
            && !memory_core::is_orca_bot_project(&app.active_project, "")
            && !list.iter().any(|p| p.project == app.active_project)
        {
            if let Some(extra) = all_merged.iter().find(|p| p.project == app.active_project) {
                list.push(extra);
            }
        }
        list
    };

    let orca_bots: Vec<&memory_core::ProjectSummary> = all_merged
        .iter()
        .filter(|p| !is_hidden_project(&p.project, &app.snapshot.config))
        .filter(|p| memory_core::is_orca_bot_project(&p.project, &p.project_path))
        .filter(|p| {
            if query.is_empty() {
                return true;
            }
            let label = crate::state::display_project_label(&p.project, &app.snapshot.orca_bot_names)
                .to_lowercase();
            label.contains(&query)
                || p.project.to_lowercase().contains(&query)
                || p.project_path.to_lowercase().contains(&query)
                || "orca".contains(&query)
        })
        .collect();

    if visible_projects.is_empty() && orca_bots.is_empty() {
        body = body.child(
            div()
                .px(px(SPACE_2))
                .py(px(SPACE_1))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(if query.is_empty() {
                    t!("nav.no_curated_projects").into_owned()
                } else {
                    t!("nav.no_matching_projects").into_owned()
                }),
        );
    } else {
        for proj in visible_projects.drain(..) {
            let pid = proj.project.clone();
            let pid_click = pid.clone();
            let pinned = is_pinned_project(&proj.project, &app.snapshot.config);
            let active = app.cache_scope == CacheScope::SingleProject
                && app.active_project == proj.project;
            let (has_l0, l1_count) = tier_stats
                .get(proj.project.as_str())
                .copied()
                .unwrap_or((false, 0));
            let remind_pending = remind_pending_for(
                &app.snapshot.auto_organize_candidates,
                &app.snapshot.config,
                &proj.project,
            )
            .is_some();

            let mut trailing_row = h_flex().items_center().gap(px(SPACE_INLINE)).flex_shrink_0();
            if remind_pending {
                trailing_row = trailing_row.child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(rgb(pal().indigo))
                        .flex_shrink_0(),
                );
            }
            let badge = if has_l0 {
                tier_badge("L0".to_string(), true)
            } else if l1_count > 0 {
                tier_badge(format!("L1·{l1_count}"), false)
            } else {
                quiet_count(proj.session_count.to_string(), proj.session_count == 0)
            };
            trailing_row = trailing_row.child(badge);

            let leading = if pinned {
                Icon::new(IconName::Star)
                    .xsmall()
                    .text_color(rgb(pal().star_gold))
                    .flex_shrink_0()
                    .into_any_element()
            } else {
                status_dot(if active || has_l0 {
                    pal().indigo
                } else {
                    pal().dot_idle
                })
                .into_any_element()
            };

            body = body.child(sub_nav_row(
                SharedString::from(format!("sb-proj-{pid}")),
                active,
                false,
                leading,
                pid,
                true,
                Some(trailing_row.into_any_element()),
                cx.listener(move |this, _, _, cx| {
                    this.open_project(pid_click.clone(), ProjectTab::Context, cx);
                }),
            ));
        }

        if !orca_bots.is_empty() {
            let bots_open = app.sidebar_orca_bots_open || !query.is_empty();
            let bot_active = app.cache_scope == CacheScope::SingleProject
                && orca_bots.iter().any(|b| b.project == app.active_project);
            body = body.child(sub_nav_row(
                "sb-cache-orca-bots-group",
                bot_active && !bots_open,
                false,
                h_flex()
                    .items_center()
                    .gap(px(2.))
                    .flex_shrink_0()
                    .child(
                        Icon::new(if bots_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .xsmall()
                        .text_color(rgb(pal().ink_muted)),
                    )
                    .child(status_dot(agent_dot_color("orca_bot")))
                    .into_any_element(),
                t!("nav.orca_bots").into_owned(),
                false,
                Some(quiet_count(orca_bots.len().to_string(), false)),
                cx.listener(|this, _, _, cx| {
                    this.sidebar_orca_bots_open = !this.sidebar_orca_bots_open;
                    cx.notify();
                }),
            ));
            if bots_open {
                for bot in orca_bots {
                    let pid = bot.project.clone();
                    let pid_click = pid.clone();
                    let label = crate::state::display_project_label(
                        &bot.project,
                        &app.snapshot.orca_bot_names,
                    );
                    let active = app.cache_scope == CacheScope::SingleProject
                        && app.active_project == bot.project;
                    let (has_l0, l1_count) = tier_stats
                        .get(bot.project.as_str())
                        .copied()
                        .unwrap_or((false, 0));
                    let badge = if has_l0 {
                        tier_badge("L0".to_string(), true)
                    } else if l1_count > 0 {
                        tier_badge(format!("L1·{l1_count}"), false)
                    } else {
                        quiet_count(bot.session_count.to_string(), bot.session_count == 0)
                    };
                    body = body.child(
                        div().pl(px(14.)).child(sub_nav_row(
                            SharedString::from(format!("sb-proj-bot-{pid}")),
                            active,
                            false,
                            status_dot(if active || has_l0 {
                                agent_dot_color("orca_bot")
                            } else {
                                pal().dot_idle
                            })
                            .into_any_element(),
                            label,
                            true,
                            Some(badge),
                            cx.listener(move |this, _, _, cx| {
                                this.open_project(pid_click.clone(), ProjectTab::Context, cx);
                            }),
                        )),
                    );
                }
            }
        }
    }

    SidebarContextual {
        fixed_top: Some(fixed_top.into_any_element()),
        scroll_body: Some(sidebar_scroll_area(
            "sidebar-projects-scroll",
            body.into_any_element(),
        )),
        fixed_bottom: Some(
            v_flex()
                .flex_shrink_0()
                .child(nav_row(
                    "sb-proj-all",
                    false,
                    false,
                    Icon::new(IconName::Folder)
                        .xsmall()
                        .text_color(rgb(pal().ink_muted))
                        .flex_shrink_0()
                        .into_any_element(),
                    t!("nav.manage_all_projects", count = total_projects).into_owned(),
                    false,
                    None,
                    cx.listener(|this, _, window, cx| {
                        this.open_project_picker(window, cx);
                    }),
                ))
                .into_any_element(),
        ),
    }
}

fn collapsible_filter_header(
    toggle_id: &'static str,
    title: impl Into<SharedString>,
    open: bool,
    idle_right: String,
    reset_id: Option<&'static str>,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_reset: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
) -> AnyElement {
    let toggle_btn = div()
        .id(toggle_id)
        .flex_1()
        .min_w_0()
        .h(px(24.))
        .px(px(SPACE_2))
        .rounded(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(pal().bg_hover)))
        .on_click(on_toggle)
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
                .min_w_0()
                .truncate()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_muted))
                .child(title.into()),
        );

    let right_el: AnyElement = if let (Some(rid), Some(reset_fn)) = (reset_id, on_reset) {
        div()
            .id(rid)
            .h(px(20.))
            .px(px(SPACE_2))
            .rounded(px(5.))
            .flex()
            .items_center()
            .flex_shrink_0()
            .cursor_pointer()
            .text_size(px(FONT_MONO_META))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(pal().indigo_active))
            .hover(|s| s.bg(rgb(pal().indigo_soft)))
            .on_click(reset_fn)
            .child(t!("common.reset").into_owned())
            .into_any_element()
    } else {
        div()
            .pr(px(SPACE_2))
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_META))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(pal().ink_muted))
            .flex_shrink_0()
            .child(idle_right)
            .into_any_element()
    };

    h_flex()
        .w_full()
        .h(px(24.))
        .items_center()
        .justify_between()
        .gap(px(SPACE_1))
        .child(toggle_btn)
        .child(right_el)
        .into_any_element()
}

fn brand_tile_bg(dot_hex: u32, dark: bool) -> Hsla {
    let mut c = Hsla::from(rgb(dot_hex));
    c.a = if dark { 0.18 } else { 0.13 };
    c
}

fn render_conv_filters_section(
    app: &MemoryRecallApp,
    all_merged: &[memory_core::ProjectSummary],
    curated_pool: &[&memory_core::ProjectSummary],
    cx: &mut Context<MemoryRecallApp>,
) -> SidebarContextual {
    let sources = collect_visible_sources(app);
    let active_sources_cnt = sources.len();
    let total_projects = all_merged.len();
    let sources_open = app.sidebar_sources_open;
    let projects_open = app.sidebar_projects_open;
    let query = app.sidebar_project_query.trim().to_lowercase();
    let dark = is_dark_mode();

    let sources_header = collapsible_filter_header(
        "sb-toggle-sources",
        t!("nav.filter_by_source").into_owned(),
        sources_open,
        t!("nav.active_count", count = active_sources_cnt).into_owned(),
        app.conv_source_filter.as_ref().map(|_| "sb-src-reset"),
        cx.listener(|this, _, _, cx| {
            this.sidebar_sources_open = !this.sidebar_sources_open;
            cx.notify();
        }),
        app.conv_source_filter.as_ref().map(|_| {
            cx.listener(|this, _, _, cx| {
                this.conv_source_filter = None;
                this.reload_snapshot(cx);
            })
        }),
    );

    let mut sources_section = v_flex().gap(px(SPACE_1)).child(sources_header);
    if sources_open {
        if sources.is_empty() {
            sources_section = sources_section.child(
                div()
                    .px(px(SPACE_2))
                    .py(px(SPACE_1))
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child(t!("nav.no_local_sources").into_owned()),
            );
        } else {
            let mut shown: Vec<_> = if app.sidebar_sources_expanded {
                sources.clone()
            } else {
                let mut slice: Vec<_> = sources.iter().copied().take(8).collect();
                if let Some(ref active_src) = app.conv_source_filter {
                    if !slice.iter().any(|s| s.0 == active_src.as_str()) {
                        if let Some(extra) =
                            sources.iter().copied().find(|s| s.0 == active_src.as_str())
                        {
                            slice.push(extra);
                        }
                    }
                }
                slice
            };

            let mut cloud = v_flex().gap(px(SPACE_1));
            for pair in shown.chunks(2) {
                let mut row = h_flex().w_full().gap(px(SPACE_1));
                for &(src_id, sess_cnt, wired, _, _) in pair {
                    let selected = app.conv_source_filter.as_deref() == Some(src_id);
                    let dot_hex = agent_dot_color(src_id);
                    let sid = src_id.to_string();
                    let (bg_col, bd_col, hover_bg, hover_bd): (Rgba, Rgba, Rgba, Rgba) = if selected
                    {
                        (
                            rgb(pal().bg_card),
                            rgb(pal().border_selected),
                            rgb(pal().bg_card),
                            rgb(pal().border_selected),
                        )
                    } else if dark {
                        (
                            rgba(0xffffff0d),
                            rgba(0xffffff1a),
                            rgba(0xffffff1a),
                            rgba(0xffffff2e),
                        )
                    } else {
                        (
                            rgba(0xffffff8a),
                            rgba(0x11161d18),
                            rgba(0xffffffdc),
                            rgb(pal().border),
                        )
                    };
                    let brand_tile = div()
                        .size(px(16.))
                        .rounded(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .bg(brand_tile_bg(dot_hex, dark))
                        .opacity(if wired || selected { 1.0 } else { 0.78 })
                        .child(agent_brand_icon(src_id, 10.5, Hsla::from(rgb(dot_hex))));

                    let count_col = if selected {
                        pal().indigo_active
                    } else {
                        pal().ink_muted
                    };

                    row = row.child(
                        div()
                            .id(SharedString::from(format!("sb-src-chip-{src_id}")))
                            .flex_1()
                            .min_w_0()
                            .h(px(28.))
                            .px(px(SPACE_1))
                            .rounded(px(8.))
                            .border_1()
                            .bg(bg_col)
                            .border_color(bd_col)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(SPACE_1))
                            .cursor_pointer()
                            .hover(move |s| {
                                if selected {
                                    s
                                } else {
                                    s.bg(hover_bg).border_color(hover_bd)
                                }
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_source_filter(sid.clone(), cx);
                            }))
                            .child(brand_tile)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(FONT_MONO_META))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(rgb(if selected {
                                        pal().indigo_active
                                    } else {
                                        pal().ink_2
                                    }))
                                    .child(agent_compact_name(src_id)),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(count_col))
                                    .flex_shrink_0()
                                    .child(sess_cnt.to_string()),
                            ),
                    );
                }
                if pair.len() == 1 {
                    row = row.child(div().flex_1().min_w_0());
                }
                cloud = cloud.child(row);
            }
            sources_section = sources_section.child(cloud);

            if sources.len() > 8 {
                let expanded = app.sidebar_sources_expanded;
                sources_section = sources_section.child(
                    div()
                        .id("sb-src-toggle-expand")
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .px(px(SPACE_2))
                        .rounded(px(6.))
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().indigo_active))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(pal().bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sidebar_sources_expanded = !this.sidebar_sources_expanded;
                            cx.notify();
                        }))
                        .child(if expanded {
                            t!("common.collapse").into_owned()
                        } else {
                            t!("nav.expand_all_sources", count = sources.len()).into_owned()
                        }),
                );
            }
            shown.clear();
        }
    }

    let projects_header = collapsible_filter_header(
        "sb-toggle-projects",
        t!("nav.filter_by_project").into_owned(),
        projects_open,
        format!("{}/{}", curated_pool.len(), total_projects),
        app.conv_project_filter.as_ref().map(|_| "sb-proj-reset"),
        cx.listener(|this, _, _, cx| {
            this.sidebar_projects_open = !this.sidebar_projects_open;
            cx.notify();
        }),
        app.conv_project_filter.as_ref().map(|_| {
            cx.listener(|this, _, _, cx| {
                this.conv_project_filter = None;
                this.reload_snapshot(cx);
            })
        }),
    );

    let mut projects_fixed = v_flex().gap(px(SPACE_1)).child(projects_header);
    let mut projects_scroll: Option<AnyElement> = None;
    let mut projects_bottom: Option<AnyElement> = None;
    if projects_open {
        projects_fixed = projects_fixed.child(
            div().pb(px(SPACE_1)).child(
                Input::new(&app.sidebar_project_search_input)
                    .h(px(26.))
                    .cleanable(true)
                    .aria_label(t!("nav.filter_projects_aria").into_owned())
                    .prefix(
                        Icon::new(IconName::Search)
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                    ),
            ),
        );

        let mut body = v_flex().gap(px(SPACE_1));

        let mut visible_projects: Vec<&memory_core::ProjectSummary> = if !query.is_empty() {
            all_merged
                .iter()
                .filter(|p| !is_hidden_project(&p.project, &app.snapshot.config))
                .filter(|p| !memory_core::is_orca_bot_project(&p.project, &p.project_path))
                .filter(|p| {
                    p.project.to_lowercase().contains(&query)
                        || p.project_path.to_lowercase().contains(&query)
                })
                .take(12)
                .collect()
        } else {
            let mut list: Vec<&memory_core::ProjectSummary> = curated_pool
                .iter()
                .copied()
                .filter(|p| !memory_core::is_orca_bot_project(&p.project, &p.project_path))
                .take(8)
                .collect();
            if let Some(ref pf) = app.conv_project_filter {
                if pf != memory_core::ORCA_BOTS_GROUP_FILTER
                    && !memory_core::is_orca_bot_project(pf, "")
                    && !list.iter().any(|p| p.project == *pf)
                {
                    if let Some(extra) = all_merged.iter().find(|p| p.project == *pf) {
                        list.push(extra);
                    }
                }
            }
            list
        };
        let orca_bots: Vec<&memory_core::ProjectSummary> = all_merged
            .iter()
            .filter(|p| !is_hidden_project(&p.project, &app.snapshot.config))
            .filter(|p| memory_core::is_orca_bot_project(&p.project, &p.project_path))
            .filter(|p| {
                if query.is_empty() {
                    return true;
                }
                let label = crate::state::display_project_label(
                    &p.project,
                    &app.snapshot.orca_bot_names,
                )
                .to_lowercase();
                label.contains(&query)
                    || p.project.to_lowercase().contains(&query)
                    || p.project_path.to_lowercase().contains(&query)
                    || "orca".contains(&query)
            })
            .collect();

        let max_proj_count = visible_projects
            .iter()
            .map(|p| p.session_count)
            .max()
            .unwrap_or(1)
            .max(1);
        let bar_fill: u32 = if dark { 0x6ca3de1e } else { 0x2563a813 };

        if visible_projects.is_empty() && orca_bots.is_empty() {
            body = body.child(
                div()
                    .px(px(SPACE_2))
                    .py(px(SPACE_1))
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(pal().ink_muted))
                    .child(if query.is_empty() {
                        t!("nav.no_curated_projects").into_owned()
                    } else {
                        t!("nav.no_matching_projects").into_owned()
                    }),
            );
        } else {
            for proj in visible_projects.drain(..) {
                let pid = proj.project.clone();
                let pid_click = pid.clone();
                let pinned = is_pinned_project(&proj.project, &app.snapshot.config);
                let has_active_sess = app.snapshot.active_session_projects.contains(&proj.project);
                let active = app.conv_project_filter.as_deref() == Some(proj.project.as_str());
                let pct = (proj.session_count as f32 / max_proj_count as f32).clamp(0.08, 1.0);

                let leading = if has_active_sess {
                    status_dot(pal().ok_dot).into_any_element()
                } else if pinned {
                    Icon::new(IconName::Star)
                        .xsmall()
                        .text_color(rgb(pal().star_gold))
                        .flex_shrink_0()
                        .into_any_element()
                } else {
                    status_dot(if active {
                        pal().indigo
                    } else {
                        pal().dot_idle
                    })
                    .into_any_element()
                };

                let mut row_outer = div()
                    .id(SharedString::from(format!("sb-conv-proj-{pid}")))
                    .relative()
                    .overflow_hidden()
                    .w_full()
                    .min_w_0()
                    .h(px(28.))
                    .rounded(px(7.))
                    .border_1()
                    .bg(if active {
                        rgb(pal().bg_card).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .border_color(if active {
                        rgb(pal().border_selected).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(pal().bg_hover))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_conv_project_filter(pid_click.clone(), cx);
                    }));

                if !active && proj.session_count > 0 {
                    row_outer = row_outer.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(relative(pct))
                            .rounded(px(6.))
                            .bg(rgba(bar_fill)),
                    );
                }

                row_outer = row_outer.child(
                    h_flex()
                        .relative()
                        .size_full()
                        .items_center()
                        .gap(px(SPACE_2))
                        .px(px(SPACE_2))
                        .child(leading)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_CAPTION))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(rgb(if active {
                                    pal().indigo_active
                                } else {
                                    pal().ink_2
                                }))
                                .child(pid),
                        )
                        .child(quiet_count(
                            proj.session_count.to_string(),
                            proj.session_count == 0,
                        )),
                );

                body = body.child(row_outer);
            }

            if !orca_bots.is_empty() {
                let total_bot_sessions: i64 = orca_bots.iter().map(|b| b.session_count).sum();
                let group_active = app.conv_project_filter.as_deref()
                    == Some(memory_core::ORCA_BOTS_GROUP_FILTER);
                let bots_open = app.sidebar_orca_bots_open || !query.is_empty();
                let chev_btn = div()
                    .id("sb-conv-orca-bots-toggle")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.sidebar_orca_bots_open = !this.sidebar_orca_bots_open;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if bots_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .xsmall()
                        .text_color(rgb(pal().ink_muted)),
                    );
                body = body.child(sub_nav_row(
                    "sb-conv-orca-bots-group",
                    group_active,
                    false,
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .flex_shrink_0()
                        .child(chev_btn)
                        .child(status_dot(agent_dot_color("orca_bot")))
                        .into_any_element(),
                    t!("nav.orca_bots").into_owned(),
                    false,
                    Some(quiet_count(
                        total_bot_sessions.to_string(),
                        total_bot_sessions == 0,
                    )),
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_orca_bots_open = !this.sidebar_orca_bots_open;
                        this.toggle_conv_project_filter(
                            memory_core::ORCA_BOTS_GROUP_FILTER.to_string(),
                            cx,
                        );
                    }),
                ));
                if bots_open {
                    for bot in orca_bots {
                        let pid = bot.project.clone();
                        let pid_click = pid.clone();
                        let label = crate::state::display_project_label(
                            &bot.project,
                            &app.snapshot.orca_bot_names,
                        );
                        let has_active_sess =
                            app.snapshot.active_session_projects.contains(&bot.project);
                        let active =
                            app.conv_project_filter.as_deref() == Some(bot.project.as_str());
                        let leading = if has_active_sess {
                            status_dot(pal().ok_dot).into_any_element()
                        } else {
                            status_dot(if active {
                                agent_dot_color("orca_bot")
                            } else {
                                pal().dot_idle
                            })
                            .into_any_element()
                        };
                        body = body.child(
                            div().pl(px(14.)).child(sub_nav_row(
                                SharedString::from(format!("sb-conv-bot-{pid}")),
                                active,
                                false,
                                leading,
                                label,
                                true,
                                Some(quiet_count(
                                    bot.session_count.to_string(),
                                    bot.session_count == 0,
                                )),
                                cx.listener(move |this, _, _, cx| {
                                    this.toggle_conv_project_filter(pid_click.clone(), cx);
                                }),
                            )),
                        );
                    }
                }
            }
        }

        projects_scroll = Some(sidebar_scroll_area(
            "sidebar-conv-projects-scroll",
            body.into_any_element(),
        ));

        projects_bottom = Some(
            div()
                .id("sb-conv-proj-all")
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .h(px(28.))
                .px(px(SPACE_2))
                .rounded(px(7.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_2))
                .cursor_pointer()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(pal().indigo_active))
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_project_picker(window, cx);
                }))
                .child(
                    Icon::new(IconName::Folder)
                        .xsmall()
                        .text_color(rgb(pal().indigo_active))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(t!("nav.filter_all_projects", count = total_projects).into_owned()),
                )
                .into_any_element(),
        );
    }

    SidebarContextual {
        fixed_top: Some(
            v_flex()
                .flex_shrink_0()
                .gap(px(SPACE_SECTION))
                .child(sources_section)
                .child(projects_fixed)
                .into_any_element(),
        ),
        scroll_body: projects_scroll,
        fixed_bottom: projects_bottom,
    }
}

pub fn render_sidebar(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let width = if compact { px(190.) } else { px(214.) };

    let all_conv_cnt = app.snapshot.all_sessions_count;
    let (connected_cnt, detected_cnt) = count_wired_agents(&app.snapshot.connect_agents);
    let is_conv_active = matches!(app.active_view, ActiveView::Conversations | ActiveView::Transfer);

    // Reuse pre-merged projects cached on app refresh.
    let all_merged = &app.cached_merged_projects;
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

    let contextual_section: Option<SidebarContextual> = match app.active_view {
        ActiveView::Overview => Some(render_overview_sources_section(app, cx)),
        ActiveView::Project => Some(render_cache_projects_section(
            app,
            all_merged,
            &curated_pool,
            cx,
        )),
        ActiveView::Conversations | ActiveView::Transfer => Some(render_conv_filters_section(
            app,
            all_merged,
            &curated_pool,
            cx,
        )),
        ActiveView::Connect | ActiveView::Settings => None,
    };

    let mut col = v_flex()
        .w(width)
        .h_full()
        .flex_shrink_0()
        .p(px(SPACE_2))
        .gap(px(SPACE_2))
        // Primary workspace nav (fixed order across all views, pinned above the scroll area)
        .child(
            v_flex()
                .flex_shrink_0()
                .gap(px(SPACE_1))
                .child(nav_row(
                    "nav-overview",
                    app.active_view == ActiveView::Overview,
                    false,
                    Icon::new(IconName::Layers)
                        .small()
                        .text_color(rgb(if app.active_view == ActiveView::Overview {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    t!("nav.overview").into_owned(),
                    false,
                    if app.snapshot.cache_telemetry.total_hits_7d > 0 {
                        Some(quiet_count(
                            t!("nav.hits_count", count = app.snapshot.cache_telemetry.total_hits_7d)
                                .into_owned(),
                            false,
                        ))
                    } else {
                        None
                    },
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Overview);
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
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    t!("nav.memory_cache").into_owned(),
                    false,
                    None,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Project);
                        cx.notify();
                    }),
                ))
                .child(nav_row(
                    "nav-all-conv",
                    is_conv_active,
                    false,
                    Icon::new(IconName::MessageSquare)
                        .small()
                        .text_color(rgb(if is_conv_active {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    t!("nav.conversations").into_owned(),
                    false,
                    Some(if is_conv_active {
                        div()
                            .h(px(18.))
                            .px(px(SPACE_1))
                            .rounded(px(5.))
                            .bg(rgb(pal().indigo_soft))
                            .flex()
                            .items_center()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().indigo_active))
                            .flex_shrink_0()
                            .child(all_conv_cnt.to_string())
                            .into_any_element()
                    } else {
                        quiet_count(all_conv_cnt.to_string(), false)
                    }),
                    cx.listener(|this, _, _, cx| {
                        let had_filter = this.conv_starred_only
                            || this.conv_source_filter.is_some()
                            || this.conv_project_filter.is_some();
                        this.conv_starred_only = false;
                        this.conv_source_filter = None;
                        this.conv_project_filter = None;
                        this.set_view(ActiveView::Conversations);
                        if had_filter {
                            this.refresh_sessions_async(cx);
                        }
                        cx.notify();
                    }),
                )),
        );

    if let Some(section) = contextual_section {
        // Operation controls stay pinned; only content rows scroll.
        let mut region = v_flex()
            .flex_1()
            .min_h_0()
            .mt(px(SPACE_1))
            .gap(px(SPACE_1))
            .pt(px(SPACE_3))
            .border_t_1()
            .border_color(rgba(pal().chrome_border_rgba));
        if let Some(top) = section.fixed_top {
            region = region.child(top);
        }
        if let Some(body) = section.scroll_body {
            region = region.child(body);
        }
        if let Some(bottom) = section.fixed_bottom {
            region = region.child(bottom);
        }
        col = col.child(region);
    } else {
        col = col.child(div().flex_1().min_h_0());
    }

    col
        // Footer utility nav
        .child(
            v_flex()
                .flex_shrink_0()
                .pt(px(SPACE_2))
                .border_t_1()
                .border_color(rgba(pal().chrome_border_rgba))
                .gap(px(SPACE_1))
                .child(nav_row(
                    "nav-connect",
                    app.active_view == ActiveView::Connect,
                    false,
                    Icon::new(IconName::Plug)
                        .small()
                        .text_color(rgb(if app.active_view == ActiveView::Connect {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    t!("nav.connect").into_owned(),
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
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .flex_shrink_0()
                        .into_any_element(),
                    t!("nav.settings").into_owned(),
                    false,
                    None,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Settings);
                        cx.notify();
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
        t!("statusbar.syncing_sources").into_owned()
    } else if app.is_distilling {
        t!("statusbar.distilling_project", project = app.active_project.as_str()).into_owned()
    } else if app.is_migrating {
        t!("statusbar.migrating_session").into_owned()
    } else if let Some(ref p) = auto_project {
        t!("statusbar.auto_organizing", project = p.as_str()).into_owned()
    } else if paused {
        t!("statusbar.capture_paused").into_owned()
    } else if app.snapshot.config.watch_enabled {
        t!("statusbar.online_watching", count = detected).into_owned()
    } else {
        t!("statusbar.online_redacting", count = detected).into_owned()
    };
    let last_sync = app
        .snapshot
        .overview
        .last_sync_at
        .as_deref()
        .map(short_hhmm)
        .unwrap_or_else(|| t!("statusbar.never_synced").into_owned());

    let dot_color = if is_busy {
        pal().indigo
    } else if paused {
        pal().star_gold
    } else {
        pal().ok_dot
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
            .color(Hsla::from(rgb(pal().indigo_active)))
            .into_any_element()
    } else {
        Icon::new(IconName::RefreshCw)
            .xsmall()
            .text_color(rgb(pal().ink_2))
            .into_any_element()
    };

    h_flex()
        .h(px(28.))
        .w_full()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .px(px(SPACE_3))
        .bg(rgba(pal().statusbar_rgba))
        .border_t_1()
        .border_color(rgba(pal().chrome_border_rgba))
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(pal().ink_muted))
        .child(
            h_flex()
                .min_w_0()
                .flex_1()
                .items_center()
                .gap(px(SPACE_2))
                .child(dot_el)
                .child(div().min_w_0().truncate().child(status_text))
                .children(auto_project.is_some().then(|| {
                    div()
                        .id("sb-auto-cancel")
                        .flex()
                        .items_center()
                        .h(px(20.))
                        .px(px(SPACE_2))
                        .rounded(px(5.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(pal().indigo_active))
                        .hover(|s| s.bg(rgb(pal().bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_auto_organize(cx);
                        }))
                        .child(t!("common.cancel").into_owned())
                })),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(SPACE_3))
                .children(
                    match &app.update_state {
                        UpdateUiState::Available(info)
                        | UpdateUiState::ReadyToInstall { info, .. } => Some((
                            t!("statusbar.new_version", version = info.version.as_str()).into_owned(),
                            pal().ochre_soft,
                            pal().ochre_subtle_border,
                            pal().ochre,
                            pal().ochre_hover,
                        )),
                        UpdateUiState::Downloading { info, .. } => Some((
                            t!("statusbar.update_downloading", version = info.version.as_str())
                                .into_owned(),
                            pal().indigo_soft,
                            pal().indigo_border,
                            pal().indigo_active,
                            pal().indigo_soft,
                        )),
                        UpdateUiState::Installing { info } => Some((
                            t!("statusbar.update_installing", version = info.version.as_str())
                                .into_owned(),
                            pal().indigo_soft,
                            pal().indigo_border,
                            pal().indigo_active,
                            pal().indigo_soft,
                        )),
                        _ => None,
                    }
                    .map(|(label, bg, border, fg, hover_bg)| {
                        div()
                            .id("sb-update-pill")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(SPACE_INLINE))
                            .h(px(20.))
                            .px(px(SPACE_2))
                            .rounded_full()
                            .bg(rgb(bg))
                            .border_1()
                            .border_color(rgb(border))
                            .text_color(rgb(fg))
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(hover_bg)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_update_modal(cx);
                            }))
                            .child(label)
                    }),
                )
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(pal().ink_muted))
                        .child(t!("statusbar.last_sync", time = last_sync.as_str()).into_owned()),
                )
                .child(
                    div()
                        .id("btn-sb-sync")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(SPACE_INLINE))
                        .h(px(22.))
                        .px(px(SPACE_2))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_color(rgb(if app.is_syncing {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .whitespace_nowrap()
                        .hover(|s| s.bg(rgb(pal().bg_hover)).text_color(rgb(pal().ink)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_sync_all(cx);
                        }))
                        .child(sync_icon)
                        .child(if app.is_syncing {
                            t!("common.syncing").into_owned()
                        } else {
                            t!("common.sync_now").into_owned()
                        }),
                ),
        )
}
