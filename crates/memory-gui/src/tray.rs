//! Native OS menu bar / system tray integration and GPUI frosted micro-capsule popup.
//!
//! Safety guards:
//! - Never creates an OS tray icon during `--demo`, `GPUI_KIT_DRIVER`, or `MEMORY_RECALL_NO_TRAY=1`.
//! - Never touches real `$HOME` when `fake_home_if_seeded(home)` is present.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::TitleBar;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use memory_core::{
    build_handoff_draft, detect_agents, now_iso_and_epoch, sync_all, truncate_chars,
    AdapterRoots, DevAgentRoutingGuard, HandoffDraftRequest, HomePaths, MemoryDb, MemoryHome,
    SessionFilter,
};

use crate::app::MemoryRecallApp;
use crate::demo::fake_home_if_seeded;
use crate::state::{
    count_wired_agents, format_relative_age, hit_rate_pct, overall_cache_readiness, ActiveView,
    Snapshot,
};
use crate::theme::{
    action_btn, agent_chip, agent_short_name, apply_mica_quiet_theme, brand_mark, pal,
    parse_theme_preference, pill, resolve_is_dark, status_dot, BtnKind, PillTone, ThemePreference,
    FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_6, SPACE_INLINE,
};

#[cfg(target_os = "macos")]
const TRAY_TEMPLATE_RGBA: &[u8] = include_bytes!("../assets/tray_template_44.rgba");
#[cfg(not(target_os = "macos"))]
const TRAY_COLOR_RGBA: &[u8] = include_bytes!("../assets/tray_color_32.rgba");

pub const CAPSULE_W: f32 = 412.0;
pub const CAPSULE_H: f32 = 504.0;

#[derive(Clone, Debug)]
pub struct TraySessionSummary {
    pub id: String,
    pub title: String,
    pub agent: String,
    pub project: String,
    pub time_label: String,
    pub handoff_state: String,
}

#[derive(Clone, Debug, Default)]
pub struct TrayStateSnapshot {
    pub ready_label: String,
    pub ready_ok: bool,
    pub hits_7d: i64,
    pub hit_rate_pct: Option<u32>,
    pub wired_cnt: usize,
    pub detected_cnt: usize,
    pub latest_event_line: String,
    pub is_syncing: bool,
    pub recent_sessions: Vec<TraySessionSummary>,
}

fn format_tray_latest_event_line(
    telemetry: &memory_core::CacheTelemetrySummary,
    hit_rate: Option<u32>,
    now_epoch: i64,
) -> String {
    if let Some(ev) = telemetry.recent_events.first() {
        let arrow = if ev.operation == "write" || ev.operation == "sync" {
            "→"
        } else {
            "←"
        };
        let tier = ev.tier.to_ascii_uppercase();
        if ev.tokens_served > 0 {
            format!(
                "{} {} {} · {} tok",
                agent_short_name(&ev.agent),
                arrow,
                tier,
                ev.tokens_served
            )
        } else {
            format!(
                "{} {} {} · {}",
                agent_short_name(&ev.agent),
                arrow,
                tier,
                format_relative_age(ev.created_epoch, now_epoch)
            )
        }
    } else if telemetry.total_calls_7d > 0 {
        let rate_str = hit_rate.map(|r| format!(" ({r}%)")).unwrap_or_default();
        t!(
            "tray.hits_7d_rate",
            hits = telemetry.total_hits_7d,
            rate = rate_str.as_str()
        )
        .into_owned()
    } else {
        t!("tray.waiting_first_read").into_owned()
    }
}

fn summarize_tray_session(s: &memory_core::SessionRecord, now_epoch: i64) -> TraySessionSummary {
    TraySessionSummary {
        id: s.session_id.clone(),
        title: if s.title.trim().is_empty() {
            t!("tray.untitled_session").into_owned()
        } else {
            s.title.clone()
        },
        agent: s.source.clone(),
        project: if s.project.trim().is_empty() {
            t!("common.global").into_owned()
        } else {
            s.project.clone()
        },
        time_label: format_relative_age(s.last_ts_epoch, now_epoch),
        handoff_state: s.handoff_state.clone(),
    }
}

pub fn build_tray_snapshot_from_app(snap: &Snapshot, is_syncing: bool) -> TrayStateSnapshot {
    let (wired_cnt, detected_cnt) = count_wired_agents(&snap.connect_agents);
    let mut active_l0 = 0usize;
    let mut active_l1 = 0usize;
    for m in &snap.all_memories {
        if m.status == "active" {
            match m.tier.as_str() {
                "l0" => active_l0 += 1,
                "l1" => active_l1 += 1,
                _ => {}
            }
        }
    }
    let (ready_label, has_connected, has_populated) =
        overall_cache_readiness(&snap.connect_agents, active_l0, active_l1);
    let hit_rate = hit_rate_pct(
        snap.cache_telemetry.total_hits_7d,
        snap.cache_telemetry.total_calls_7d,
    );
    let (_, now_epoch) = now_iso_and_epoch();
    let latest_event_line = format_tray_latest_event_line(&snap.cache_telemetry, hit_rate, now_epoch);
    let recent_sessions = snap
        .sessions
        .iter()
        .filter(|s| !s.is_subagent)
        .take(5)
        .map(|s| summarize_tray_session(s, now_epoch))
        .collect();

    TrayStateSnapshot {
        ready_label,
        ready_ok: has_connected && has_populated,
        hits_7d: snap.cache_telemetry.total_hits_7d,
        hit_rate_pct: hit_rate,
        wired_cnt,
        detected_cnt,
        latest_event_line,
        is_syncing,
        recent_sessions,
    }
}

pub fn push_tray_snapshot(snap: TrayStateSnapshot, cx: &mut App) {
    let cap_entity = if let Some(ctrl) = cx.try_global::<TrayAppController>() {
        ctrl.apply_snapshot_to_os_tray(snap.clone());
        ctrl.capsule_window.borrow().as_ref().map(|(_, e)| e.clone())
    } else {
        return;
    };
    if let Some(ent) = cap_entity {
        let _ = ent.update(cx, |view, cx| {
            view.snap = snap;
            cx.notify();
        });
    }
}

pub fn load_tray_snapshot(home: &MemoryHome) -> TrayStateSnapshot {
    let fake_home = fake_home_if_seeded(home);
    let home_paths = match fake_home {
        Some(ref fh) => HomePaths::from_root(fh.clone()),
        None => HomePaths::default_local(),
    };
    let agents = detect_agents(&home_paths);
    let (wired_cnt, detected_cnt) = count_wired_agents(&agents);

    let Ok(db) = MemoryDb::open_home(home) else {
        return TrayStateSnapshot {
            ready_label: t!("tray.waiting_db").into_owned(),
            wired_cnt,
            detected_cnt,
            latest_event_line: t!("tray.open_db_failed").into_owned(),
            ..Default::default()
        };
    };

    let telemetry = db.cache_telemetry_summary(None, 6).unwrap_or_default();
    let active_l0 = memory_core::list_memories(&db, None, None, Some("l0"), Some("active"))
        .unwrap_or_default()
        .len();
    let active_l1 = memory_core::list_memories(&db, None, None, Some("l1"), Some("active"))
        .unwrap_or_default()
        .len();
    let (ready_label, has_connected, has_populated) =
        overall_cache_readiness(&agents, active_l0, active_l1);
    let hit_rate = hit_rate_pct(telemetry.total_hits_7d, telemetry.total_calls_7d);
    let (_, now_epoch) = now_iso_and_epoch();

    let latest_event_line = format_tray_latest_event_line(&telemetry, hit_rate, now_epoch);

    let sessions = db
        .list_sessions(&SessionFilter {
            limit: Some(5),
            include_subagents: false,
            handoff_first: true,
            ..Default::default()
        })
        .unwrap_or_default()
        .into_iter()
        .map(|s| summarize_tray_session(&s, now_epoch))
        .collect();

    TrayStateSnapshot {
        ready_label,
        ready_ok: has_connected && has_populated,
        hits_7d: telemetry.total_hits_7d,
        hit_rate_pct: hit_rate,
        wired_cnt,
        detected_cnt,
        latest_event_line,
        is_syncing: false,
        recent_sessions: sessions,
    }
}

pub fn build_tray_handoff_pack(home: &MemoryHome, session_id: &str) -> anyhow::Result<String> {
    let db = MemoryDb::open_home(home)?;
    let detail = db
        .get_session_detail(session_id, 40)?
        .ok_or_else(|| anyhow::anyhow!("{}", t!("tray.session_not_found")))?;
    let recent_event_ids: Vec<i64> = detail
        .events
        .iter()
        .rev()
        .filter(|e| e.role == "user" || e.role == "assistant")
        .take(6)
        .map(|e| e.id)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let project = if detail.session.project.trim().is_empty() {
        "global".to_string()
    } else {
        detail.session.project.clone()
    };
    let draft = build_handoff_draft(
        &db,
        &HandoffDraftRequest {
            project,
            title: Some(detail.session.title.clone()),
            target_agent: "other-agent".to_string(),
            session_ids: vec![session_id.to_string()],
            event_ids: recent_event_ids,
            memory_ids: Vec::new(),
            next_steps: Some(t!("tray.default_next_steps").into_owned()),
            include_open_questions: true,
        },
    )?;
    Ok(draft.content_md)
}

pub fn configure_frosted_backdrop(window: &mut Window) {
    #[cfg(target_os = "macos")]
    window.set_background_appearance(WindowBackgroundAppearance::Blurred);
    #[cfg(target_os = "windows")]
    if crate::theme::mica_backdrop_available() {
        window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
    }
}

fn should_disable_os_tray(is_demo_mode: bool, is_dev_mode: bool) -> bool {
    is_demo_mode
        || is_dev_mode
        || std::env::var("GPUI_KIT_DRIVER").is_ok()
        || std::env::var("MEMORY_RECALL_NO_TRAY").as_deref() == Ok("1")
}

struct OsTrayState {
    tray_icon: tray_icon::TrayIcon,
    status_item: tray_icon::menu::MenuItem,
    open_capsule_item: tray_icon::menu::MenuItem,
    show_main_item: tray_icon::menu::MenuItem,
    sync_item: tray_icon::menu::MenuItem,
    quit_item: tray_icon::menu::MenuItem,
    id_open_capsule: tray_icon::menu::MenuId,
    id_show_main: tray_icon::menu::MenuId,
    id_sync: tray_icon::menu::MenuId,
    id_quit: tray_icon::menu::MenuId,
    session_menu_ids: Vec<(tray_icon::menu::MenuId, String)>,
}

pub struct TrayAppController {
    pub home: MemoryHome,
    pub is_demo_mode: bool,
    pub is_dev_mode: bool,
    pub dev_route_agents: bool,
    pub driver_headless: bool,
    pub minimize_to_tray: Cell<bool>,
    pub theme_override: RefCell<Option<ThemePreference>>,
    pub main_window: RefCell<Option<(AnyWindowHandle, Entity<MemoryRecallApp>)>>,
    pub capsule_window: RefCell<Option<(AnyWindowHandle, Entity<TrayCapsuleView>)>>,
    pub state: RefCell<TrayStateSnapshot>,
    dev_routing_guard: Arc<Mutex<Option<DevAgentRoutingGuard>>>,
    os_tray: RefCell<Option<OsTrayState>>,
}

impl Global for TrayAppController {}

impl TrayAppController {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        home: MemoryHome,
        is_demo_mode: bool,
        is_dev_mode: bool,
        dev_route_agents: bool,
        driver_headless: bool,
        minimize_to_tray: bool,
        theme_override: Option<ThemePreference>,
        dev_routing_guard: Arc<Mutex<Option<DevAgentRoutingGuard>>>,
    ) -> Self {
        // Populated immediately by MemoryRecallApp::new via push_tray_snapshot so frame 1 avoids
        // a redundant synchronous DB open + agent scan.
        let initial_snap = TrayStateSnapshot::default();
        Self {
            home,
            is_demo_mode,
            is_dev_mode,
            dev_route_agents,
            driver_headless,
            minimize_to_tray: Cell::new(minimize_to_tray),
            theme_override: RefCell::new(theme_override),
            main_window: RefCell::new(None),
            capsule_window: RefCell::new(None),
            state: RefCell::new(initial_snap),
            dev_routing_guard,
            os_tray: RefCell::new(None),
        }
    }

    pub fn release_dev_routing_guard(&self) {
        if let Ok(mut guard) = self.dev_routing_guard.lock() {
            drop(guard.take());
        }
    }

    pub fn init_os_tray(&self) {
        if should_disable_os_tray(self.is_demo_mode, self.is_dev_mode) {
            return;
        }
        let snap = self.state.borrow().clone();
        let Some((icon, is_template)) = load_native_tray_icon() else {
            return;
        };

        let menu = tray_icon::menu::Menu::new();
        let status_label = format_status_line(&snap);
        let status_item = tray_icon::menu::MenuItem::new(status_label, false, None);
        let open_capsule = tray_icon::menu::MenuItem::new(t!("tray.menu_open_capsule").as_ref(), true, None);
        let show_main = tray_icon::menu::MenuItem::new(t!("tray.menu_show_main").as_ref(), true, None);
        let sync_now = tray_icon::menu::MenuItem::new(t!("tray.menu_sync_now").as_ref(), true, None);
        let quit_item = tray_icon::menu::MenuItem::new(t!("tray.menu_quit").as_ref(), true, None);

        let _ = menu.append(&status_item);
        let _ = menu.append(&tray_icon::menu::PredefinedMenuItem::separator());
        let _ = menu.append(&open_capsule);
        let _ = menu.append(&show_main);
        let _ = menu.append(&sync_now);

        let mut session_menu_ids = Vec::new();
        if !snap.recent_sessions.is_empty() {
            let _ = menu.append(&tray_icon::menu::PredefinedMenuItem::separator());
            for s in snap.recent_sessions.iter().take(3) {
                let lbl = format!(
                    "[{}] {}",
                    agent_short_name(&s.agent),
                    truncate_chars(&s.title, 26)
                );
                let item = tray_icon::menu::MenuItem::new(lbl, true, None);
                session_menu_ids.push((item.id().clone(), s.id.clone()));
                let _ = menu.append(&item);
            }
        }

        let _ = menu.append(&tray_icon::menu::PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let mut builder = tray_icon::TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip(format_tooltip(&snap))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false);

        if is_template {
            builder = builder.with_icon_as_template(true);
        }
        #[cfg(target_os = "macos")]
        if snap.hits_7d > 0 {
            builder = builder.with_title(format!(" {}", snap.hits_7d));
        }

        if let Ok(tray_icon) = builder.build() {
            *self.os_tray.borrow_mut() = Some(OsTrayState {
                tray_icon,
                status_item,
                id_open_capsule: open_capsule.id().clone(),
                id_show_main: show_main.id().clone(),
                id_sync: sync_now.id().clone(),
                id_quit: quit_item.id().clone(),
                open_capsule_item: open_capsule,
                show_main_item: show_main,
                sync_item: sync_now,
                quit_item,
                session_menu_ids,
            });
        }
    }

    pub fn refresh_locale(&self) {
        let snap = load_tray_snapshot(&self.home);
        if let Some(ref os) = *self.os_tray.borrow() {
            os.open_capsule_item
                .set_text(t!("tray.menu_open_capsule").as_ref());
            os.show_main_item
                .set_text(t!("tray.menu_show_main").as_ref());
            os.sync_item.set_text(t!("tray.menu_sync_now").as_ref());
            os.quit_item.set_text(t!("tray.menu_quit").as_ref());
        }
        self.apply_snapshot_to_os_tray(snap);
    }

    pub fn apply_snapshot_to_os_tray(&self, snap: TrayStateSnapshot) {
        let tooltip = format_tooltip(&snap);
        let status_line = format_status_line(&snap);
        let hits = snap.hits_7d;
        *self.state.borrow_mut() = snap;
        if let Some(ref os) = *self.os_tray.borrow() {
            os.status_item.set_text(status_line);
            let _ = os.tray_icon.set_tooltip(Some(tooltip));
            #[cfg(target_os = "macos")]
            {
                let title = if hits > 0 {
                    Some(format!(" {hits}"))
                } else {
                    None
                };
                os.tray_icon.set_title(title);
            }
            let _ = hits;
        }
    }
}

fn format_status_line(snap: &TrayStateSnapshot) -> String {
    let rate = snap
        .hit_rate_pct
        .map(|r| format!(" ({r}%)"))
        .unwrap_or_default();
    t!(
        "tray.status_line",
        ready = snap.ready_label.as_str(),
        hits = snap.hits_7d,
        rate = rate.as_str(),
        wired = snap.wired_cnt,
        detected = snap.detected_cnt
    )
    .into_owned()
}

fn format_tooltip(snap: &TrayStateSnapshot) -> String {
    format!("Memory Recall — {}", format_status_line(snap))
}

fn load_native_tray_icon() -> Option<(tray_icon::Icon, bool)> {
    #[cfg(target_os = "macos")]
    {
        tray_icon::Icon::from_rgba(TRAY_TEMPLATE_RGBA.to_vec(), 44, 44)
            .ok()
            .map(|ic| (ic, true))
    }
    #[cfg(not(target_os = "macos"))]
    {
        tray_icon::Icon::from_rgba(TRAY_COLOR_RGBA.to_vec(), 32, 32)
            .ok()
            .map(|ic| (ic, false))
    }
}

pub fn trigger_tray_sync(cx: &mut App) {
    let Some((home, is_demo)) = cx
        .try_global::<TrayAppController>()
        .map(|c| (c.home.clone(), c.is_demo_mode))
    else {
        return;
    };
    let cap_ent_start = cx.try_global::<TrayAppController>().and_then(|ctrl| {
        ctrl.state.borrow_mut().is_syncing = true;
        ctrl.capsule_window.borrow().as_ref().map(|(_, e)| e.clone())
    });
    if let Some(ent) = cap_ent_start {
        let _ = ent.update(cx, |v, cx| {
            v.snap.is_syncing = true;
            v.feedback = Some(t!("tray.syncing_feedback").into_owned());
            cx.notify();
        });
    }
    let home_for_sync = home.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let res = cx
            .background_executor()
            .spawn(async move {
                if is_demo {
                    return Ok::<usize, anyhow::Error>(0);
                }
                let db = MemoryDb::open_home(&home_for_sync)?;
                let cfg = home_for_sync.load_config().unwrap_or_default();
                let roots = match fake_home_if_seeded(&home_for_sync) {
                    Some(fh) => AdapterRoots::under_root(fh),
                    None => AdapterRoots::default_local(),
                };
                let report = sync_all(&db, &roots, &cfg)?;
                Ok(report.total_inserted)
            })
            .await;
        let snap = cx
            .background_executor()
            .spawn(async move { load_tray_snapshot(&home) })
            .await;
        let _ = cx.update(|cx| {
            let msg = match res {
                Ok(n) if n > 0 => t!("tray.synced_inserted", count = n).into_owned(),
                Ok(_) => t!("tray.synced_none").into_owned(),
                Err(e) => t!("tray.sync_failed", error = truncate_chars(&e.to_string(), 24)).into_owned(),
            };
            let (cap_ent, main_ent) = if let Some(ctrl) = cx.try_global::<TrayAppController>() {
                ctrl.apply_snapshot_to_os_tray(snap.clone());
                (
                    ctrl.capsule_window.borrow().as_ref().map(|(_, e)| e.clone()),
                    ctrl.main_window.borrow().as_ref().map(|(_, e)| e.clone()),
                )
            } else {
                (None, None)
            };
            if let Some(ent) = cap_ent {
                let _ = ent.update(cx, |v, cx| {
                    v.snap = snap;
                    v.feedback = Some(msg.clone());
                    cx.notify();
                });
            }
            if let Some(main_ent) = main_ent {
                let _ = main_ent.update(cx, |app, cx| {
                    app.reload_snapshot(cx);
                });
            }
        });
    })
    .detach();
}

pub fn open_or_activate_main_window(
    cx: &mut App,
    initial_view_arg: Option<String>,
    nav_view: Option<ActiveView>,
    open_session_id: Option<String>,
) {
    let existing = cx
        .try_global::<TrayAppController>()
        .and_then(|c| c.main_window.borrow().clone());

    if let Some((handle, entity)) = existing {
        let updated = handle.update(cx, |_, window, cx| {
            window.activate_window();
            if let Some(sid) = open_session_id.clone() {
                entity.update(cx, |app, cx| {
                    if nav_view == Some(ActiveView::Transfer) {
                        app.open_transfer_for_session(sid, cx);
                    } else {
                        app.jump_to_session_event(sid, None, cx);
                    }
                });
            } else if let Some(v) = nav_view {
                entity.update(cx, |app, cx| {
                    app.set_view(v);
                    app.reload_snapshot(cx);
                    cx.notify();
                });
            }
        });
        if updated.is_ok() {
            cx.activate(true);
            return;
        }
    }

    let Some((home, is_demo_mode, is_dev_mode, dev_route_agents, driver_headless, theme_override)) =
        cx.try_global::<TrayAppController>().map(|c| {
            (
                c.home.clone(),
                c.is_demo_mode,
                c.is_dev_mode,
                c.dev_route_agents,
                c.driver_headless,
                *c.theme_override.borrow(),
            )
        })
    else {
        return;
    };

    let mut options = TitleBar::window_options();
    if let Some(ref mut tb) = options.titlebar {
        tb.title = Some(
            if is_dev_mode && dev_route_agents {
                "Memory Recall [DEV · Agents]"
            } else if is_dev_mode {
                "Memory Recall [DEV]"
            } else {
                "Memory Recall"
            }
            .into(),
        );
    }
    options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(1360.), px(860.)),
        cx,
    )));
    options.window_min_size = Some(size(px(960.), px(640.)));

    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        configure_frosted_backdrop(window);
        let view = cx.new(|cx| {
            MemoryRecallApp::new(
                home,
                initial_view_arg,
                is_demo_mode,
                is_dev_mode,
                dev_route_agents,
                window,
                cx,
            )
        });
        if let Some(sid) = open_session_id {
            view.update(cx, |app, cx| {
                if nav_view == Some(ActiveView::Transfer) {
                    app.open_transfer_for_session(sid, cx);
                } else {
                    app.jump_to_session_event(sid, None, cx);
                }
            });
        } else if let Some(v) = nav_view {
            view.update(cx, |app, cx| {
                app.set_view(v);
                cx.notify();
            });
        }
        let _ = theme_override;
        view
    });

    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Ok((handle, entity)) = task.await {
            let _ = cx.update(|cx| {
                if let Some(ctrl) = cx.try_global::<TrayAppController>() {
                    *ctrl.main_window.borrow_mut() = Some((handle, entity));
                }
                if !driver_headless {
                    cx.activate(true);
                }
            });
        }
    })
    .detach();
}

pub fn close_tray_capsule(cx: &mut App) {
    let existing = cx
        .try_global::<TrayAppController>()
        .and_then(|c| c.capsule_window.borrow_mut().take());
    if let Some((handle, _)) = existing {
        let _ = handle.update(cx, |_, window, _| {
            window.remove_window();
        });
    }
}

pub fn toggle_tray_capsule(cx: &mut App) {
    let is_open = cx
        .try_global::<TrayAppController>()
        .map(|c| c.capsule_window.borrow().is_some())
        .unwrap_or(false);
    if is_open {
        close_tray_capsule(cx);
    } else {
        open_tray_capsule(cx, false);
    }
}

pub fn open_tray_capsule(cx: &mut App, preview_mode: bool) {
    if !preview_mode {
        close_tray_capsule(cx);
    }
    let Some((home, driver_headless)) = cx
        .try_global::<TrayAppController>()
        .map(|c| (c.home.clone(), c.driver_headless))
    else {
        return;
    };
    let snap = load_tray_snapshot(&home);
    if let Some(ctrl) = cx.try_global::<TrayAppController>() {
        ctrl.apply_snapshot_to_os_tray(snap.clone());
    }

    let bounds = if preview_mode {
        Bounds::centered(None, size(px(CAPSULE_W), px(CAPSULE_H)), cx)
    } else if let Some(display) = cx.primary_display() {
        let db = display.bounds();
        let x = db.right() - px(CAPSULE_W + 12.0);
        #[cfg(target_os = "macos")]
        let y = db.top() + px(32.0);
        #[cfg(not(target_os = "macos"))]
        let y = db.bottom() - px(CAPSULE_H + 54.0);
        Bounds::new(point(x, y), size(px(CAPSULE_W), px(CAPSULE_H)))
    } else {
        Bounds::centered(None, size(px(CAPSULE_W), px(CAPSULE_H)), cx)
    };

    let options = WindowOptions {
        kind: if preview_mode {
            WindowKind::Normal
        } else {
            WindowKind::PopUp
        },
        titlebar: None,
        is_resizable: false,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        focus: !driver_headless,
        show: true,
        ..Default::default()
    };

    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        configure_frosted_backdrop(window);
        cx.new(|cx| TrayCapsuleView::new(home, snap, preview_mode, window, cx))
    });

    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Ok((handle, entity)) = task.await {
            let _ = cx.update(|cx| {
                if let Some(ctrl) = cx.try_global::<TrayAppController>() {
                    *ctrl.capsule_window.borrow_mut() = Some((handle, entity));
                }
                if !driver_headless {
                    cx.activate(true);
                }
            });
        }
    })
    .detach();
}

pub fn handle_window_closed(cx: &mut App, closed_id: WindowId) {
    let mut should_quit = false;
    if let Some(ctrl) = cx.try_global::<TrayAppController>() {
        let clear_main = ctrl
            .main_window
            .borrow()
            .as_ref()
            .map(|(h, _)| h.window_id() == closed_id)
            .unwrap_or(false);
        if clear_main {
            *ctrl.main_window.borrow_mut() = None;
        }
        let clear_cap = ctrl
            .capsule_window
            .borrow()
            .as_ref()
            .map(|(h, _)| h.window_id() == closed_id)
            .unwrap_or(false);
        if clear_cap {
            *ctrl.capsule_window.borrow_mut() = None;
        }
        if cx.windows().is_empty()
            && (ctrl.is_demo_mode
                || ctrl.is_dev_mode
                || ctrl.driver_headless
                || !ctrl.minimize_to_tray.get())
        {
            ctrl.release_dev_routing_guard();
            should_quit = true;
        }
    }
    if should_quit {
        cx.quit();
    }
}

pub fn start_tray_event_loop(cx: &mut App) {
    let Some((is_demo, is_dev)) = cx
        .try_global::<TrayAppController>()
        .map(|c| (c.is_demo_mode, c.is_dev_mode))
    else {
        return;
    };
    if should_disable_os_tray(is_demo, is_dev) {
        return;
    }

    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut ticks: u32 = 0;
        let mut last_watermark: Option<(i64, i64)> = None;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            ticks = ticks.wrapping_add(1);

            let mut left_clicked = false;
            while let Ok(ev) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if let tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } = ev
                {
                    left_clicked = true;
                }
            }

            let mut menu_ids = Vec::new();
            while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                menu_ids.push(ev.id);
            }

            // Only poll DB watermarks (~30s) when the main window is closed; while open,
            // MemoryRecallApp pushes tray updates directly from apply_snapshot.
            let check_closed_bg = ticks % 200 == 0;
            if left_clicked || !menu_ids.is_empty() || check_closed_bg {
                let mut closed_home: Option<MemoryHome> = None;
                let _ = cx.update(|cx| {
                    if left_clicked {
                        toggle_tray_capsule(cx);
                    }
                    let mut action_open_capsule = false;
                    let mut action_show_main = false;
                    let mut action_sync = false;
                    let mut action_quit = false;
                    let mut action_session: Option<String> = None;

                    if let Some(ctrl) = cx.try_global::<TrayAppController>() {
                        if check_closed_bg && ctrl.main_window.borrow().is_none() {
                            closed_home = Some(ctrl.home.clone());
                        }
                        if let Some(ref os) = *ctrl.os_tray.borrow() {
                            for id in menu_ids {
                                if id == os.id_open_capsule {
                                    action_open_capsule = true;
                                } else if id == os.id_show_main {
                                    action_show_main = true;
                                } else if id == os.id_sync {
                                    action_sync = true;
                                } else if id == os.id_quit {
                                    action_quit = true;
                                } else if let Some((_, sid)) =
                                    os.session_menu_ids.iter().find(|(mid, _)| *mid == id)
                                {
                                    action_session = Some(sid.clone());
                                }
                            }
                        }
                    }

                    if action_open_capsule {
                        open_tray_capsule(cx, false);
                    }
                    if action_show_main {
                        open_or_activate_main_window(cx, None, None, None);
                    }
                    if let Some(sid) = action_session {
                        open_or_activate_main_window(cx, None, None, Some(sid));
                    }
                    if action_sync {
                        trigger_tray_sync(cx);
                    }
                    if action_quit {
                        cx.quit();
                    }
                });

                if let Some(home) = closed_home {
                    let prev_wm = last_watermark;
                    let next = cx
                        .background_executor()
                        .spawn(async move {
                            let wm = MemoryDb::open(home.db_path()).ok().map(|db| {
                                (
                                    db.latest_cache_event_id().unwrap_or(0),
                                    db.latest_event_id().unwrap_or(0),
                                )
                            })?;
                            if Some(wm) == prev_wm {
                                return Some((wm, None));
                            }
                            Some((wm, Some(load_tray_snapshot(&home))))
                        })
                        .await;
                    if let Some((wm, maybe_snap)) = next {
                        last_watermark = Some(wm);
                        if let Some(snap) = maybe_snap {
                            let _ = cx.update(|cx| push_tray_snapshot(snap, cx));
                        }
                    }
                }
            }
        }
    })
    .detach();
}

// ---------------------------------------------------------------------------
// GPUI Native Frosted Micro-Capsule View (`TrayCapsuleView`)
// ---------------------------------------------------------------------------

pub struct TrayCapsuleView {
    home: MemoryHome,
    snap: TrayStateSnapshot,
    feedback: Option<String>,
    copied_sid: Option<String>,
    focus_handle: FocusHandle,
    _preview_mode: bool,
    _subs: Vec<Subscription>,
}

impl TrayCapsuleView {
    pub fn new(
        home: MemoryHome,
        snap: TrayStateSnapshot,
        preview_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subs = Vec::new();
        let focus_handle = cx.focus_handle();

        if !preview_mode {
            focus_handle.focus(window, cx);
            subs.push(cx.observe_window_activation(window, |_, window, cx| {
                if !window.is_window_active() {
                    window.remove_window();
                    cx.notify();
                }
            }));
        }

        subs.push(window.observe_window_appearance(|window, cx| {
            let override_pref = cx
                .try_global::<TrayAppController>()
                .and_then(|c| *c.theme_override.borrow());
            if override_pref.is_none() {
                if let Some(home) = cx.try_global::<TrayAppController>().map(|c| c.home.clone()) {
                    let cfg = home.load_config().unwrap_or_default();
                    let pref = parse_theme_preference(&cfg.ui.theme);
                    if pref == ThemePreference::System {
                        let dark = resolve_is_dark(pref, window.appearance());
                        apply_mica_quiet_theme(dark, cx);
                        cx.refresh_windows();
                    }
                }
            }
        }));

        Self {
            home,
            snap,
            feedback: None,
            copied_sid: None,
            focus_handle,
            _preview_mode: preview_mode,
            _subs: subs,
        }
    }

    fn copy_session_handoff(&mut self, sid: String, cx: &mut Context<Self>) {
        match build_tray_handoff_pack(&self.home, &sid) {
            Ok(md) => {
                cx.write_to_clipboard(ClipboardItem::new_string(md));
                self.copied_sid = Some(sid);
                self.feedback = Some(t!("tray.copied_handoff").into_owned());
            }
            Err(e) => {
                self.feedback = Some(
                    t!("tray.handoff_failed", error = truncate_chars(&e.to_string(), 24))
                        .into_owned(),
                );
            }
        }
        cx.notify();
    }
}

impl Render for TrayCapsuleView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal();
        let ready_tone = if self.snap.ready_ok {
            PillTone::Ok
        } else {
            PillTone::Ochre
        };
        let header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .min_w_0()
                    .child(brand_mark(20.))
                    .child(
                        div()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink_focal))
                            .child("Memory Recall"),
                    )
                    .child(pill(
                        t!(
                            "tray.wired_badge",
                            wired = self.snap.wired_cnt,
                            detected = self.snap.detected_cnt
                        )
                        .into_owned(),
                        ready_tone,
                    )),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_1))
                    .flex_shrink_0()
                    .child(action_btn(
                        "cap-open-main",
                        t!("tray.open_main").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::ArrowUpRight),
                        true,
                        false,
                        cx.listener(|_, _, _, cx| {
                            open_or_activate_main_window(cx, None, None, None);
                            close_tray_capsule(cx);
                        }),
                    ))
                    .child(
                        div()
                            .id("cap-close")
                            .aria_label(t!("tray.close_capsule").into_owned())
                            .size(px(26.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(pal().bg_hover)))
                            .active(|s| s.bg(rgb(pal().border_soft)))
                            .on_click(cx.listener(|_, _, _, cx| {
                                close_tray_capsule(cx);
                            }))
                            .child(Icon::new(IconName::X).xsmall().text_color(rgb(p.ink_2))),
                    ),
            );

        let pulse_row = h_flex()
            .w_full()
            .px(px(SPACE_3))
            .py(px(SPACE_2))
            .rounded(px(9.))
            .bg(rgb(p.bg_card))
            .border_1()
            .border_color(rgb(p.border_soft))
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(status_dot(if self.snap.ready_ok {
                        p.ok_dot
                    } else {
                        p.dot_idle
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(SPACE_1))
                            .child(
                                div()
                                    .text_size(px(FONT_UI_SM))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.ink))
                                    .truncate()
                                    .child(self.snap.latest_event_line.clone()),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(p.ink_muted))
                                    .child(match self.snap.hit_rate_pct {
                                        Some(r) => t!(
                                            "tray.pulse_meta_rate",
                                            ready = self.snap.ready_label.as_str(),
                                            hits = self.snap.hits_7d,
                                            rate = r
                                        )
                                        .into_owned(),
                                        None => t!(
                                            "tray.pulse_meta",
                                            ready = self.snap.ready_label.as_str(),
                                            hits = self.snap.hits_7d
                                        )
                                        .into_owned(),
                                    }),
                            ),
                    ),
            )
            .child(action_btn(
                "cap-sync-now",
                if self.snap.is_syncing {
                    t!("common.syncing").into_owned()
                } else {
                    t!("tray.sync_short").into_owned()
                },
                BtnKind::Ghost,
                Some(IconName::RefreshCw),
                true,
                self.snap.is_syncing,
                cx.listener(|_, _, _, cx| {
                    trigger_tray_sync(cx);
                }),
            ));

        let mut list = v_flex().w_full().gap(px(SPACE_2));
        if self.snap.recent_sessions.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .py(px(SPACE_6))
                    .gap(px(SPACE_2))
                    .child(Icon::new(IconName::Inbox).text_color(rgb(p.ink_muted)))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(p.ink_muted))
                            .child(t!("tray.no_sessions").into_owned()),
                    ),
            );
        } else {
            for s in self.snap.recent_sessions.iter().take(5) {
                let sid_transfer = s.id.clone();
                let sid_copy = s.id.clone();
                let sid_open = s.id.clone();
                let copied = self.copied_sid.as_deref() == Some(s.id.as_str());
                let priority_badge = match s.handoff_state.trim() {
                    "active" => Some((t!("handoff_state.active").into_owned(), PillTone::Ok)),
                    "interrupted" => Some((t!("handoff_state.pending").into_owned(), PillTone::Ochre)),
                    _ => None,
                };
                let mut title_row = h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(SPACE_1))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.ink))
                            .child(s.title.clone()),
                    );
                if let Some((lbl, tone)) = priority_badge {
                    title_row = title_row.child(pill(lbl, tone).h(px(18.)).px(px(SPACE_2)));
                }
                let project_label = s.project.trim();
                let mut meta_row = h_flex()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .min_w_0()
                    .child(agent_chip(&s.agent));
                if !project_label.is_empty() {
                    meta_row = meta_row.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(p.ink_muted))
                            .child(project_label.to_string()),
                    );
                }
                meta_row = meta_row.child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .child(if project_label.is_empty() {
                            s.time_label.clone()
                        } else {
                            format!("· {}", s.time_label)
                        }),
                );

                list = list.child(
                    h_flex()
                        .w_full()
                        .px(px(SPACE_3))
                        .py(px(SPACE_2))
                        .rounded(px(9.))
                        .bg(rgb(p.bg_card))
                        .border_1()
                        .border_color(rgb(if copied { p.ok_border } else { p.border_soft }))
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(SPACE_1))
                                .child(title_row)
                                .child(meta_row),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap(px(SPACE_1))
                                .child(action_btn(
                                    SharedString::from(format!("cap-transfer-{}", s.id)),
                                    t!("tray.handoff_btn").into_owned(),
                                    BtnKind::Secondary,
                                    None,
                                    true,
                                    false,
                                    cx.listener(move |_, _, _, cx| {
                                        open_or_activate_main_window(
                                            cx,
                                            None,
                                            Some(ActiveView::Transfer),
                                            Some(sid_transfer.clone()),
                                        );
                                        close_tray_capsule(cx);
                                    }),
                                ))
                                .child(action_btn(
                                    SharedString::from(format!("cap-copy-{}", s.id)),
                                    if copied {
                                        t!("common.copied").into_owned()
                                    } else {
                                        t!("tray.copy_draft").into_owned()
                                    },
                                    if copied { BtnKind::Ok } else { BtnKind::Ghost },
                                    Some(IconName::Copy),
                                    true,
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.copy_session_handoff(sid_copy.clone(), cx);
                                    }),
                                ))
                                .child(action_btn(
                                    SharedString::from(format!("cap-open-{}", s.id)),
                                    t!("common.open").into_owned(),
                                    BtnKind::Ghost,
                                    None,
                                    true,
                                    false,
                                    cx.listener(move |_, _, _, cx| {
                                        open_or_activate_main_window(
                                            cx,
                                            None,
                                            None,
                                            Some(sid_open.clone()),
                                        );
                                        close_tray_capsule(cx);
                                    }),
                                )),
                        ),
                );
            }
        }

        let footer = h_flex()
            .w_full()
            .pt(px(SPACE_3))
            .border_t_1()
            .border_color(rgb(p.border_soft))
            .items_center()
            .justify_between()
            .gap(px(SPACE_1))
            .child(action_btn(
                "cap-nav-ov",
                t!("tray.nav_overview").into_owned(),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|_, _, _, cx| {
                    open_or_activate_main_window(cx, None, Some(ActiveView::Overview), None);
                    close_tray_capsule(cx);
                }),
            ))
            .child(action_btn(
                "cap-nav-mem",
                t!("tray.nav_memory").into_owned(),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|_, _, _, cx| {
                    open_or_activate_main_window(cx, None, Some(ActiveView::Project), None);
                    close_tray_capsule(cx);
                }),
            ))
            .child(action_btn(
                "cap-nav-conv",
                t!("tray.nav_sessions").into_owned(),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|_, _, _, cx| {
                    open_or_activate_main_window(cx, None, Some(ActiveView::Conversations), None);
                    close_tray_capsule(cx);
                }),
            ))
            .child(action_btn(
                "cap-nav-conn",
                t!("tray.nav_connect").into_owned(),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|_, _, _, cx| {
                    open_or_activate_main_window(cx, None, Some(ActiveView::Connect), None);
                    close_tray_capsule(cx);
                }),
            ))
            .child(action_btn(
                "cap-nav-settings",
                t!("tray.nav_settings").into_owned(),
                BtnKind::Ghost,
                None,
                true,
                false,
                cx.listener(|_, _, _, cx| {
                    open_or_activate_main_window(cx, None, Some(ActiveView::Settings), None);
                    close_tray_capsule(cx);
                }),
            ));

        let mut body = v_flex()
            .size_full()
            .rounded(px(12.))
            .bg(rgba(p.bg_inset_rgba))
            .border_1()
            .border_color(rgba(p.border_inset_rgba))
            .p(px(SPACE_3))
            .gap(px(SPACE_3))
            .child(header)
            .child(pulse_row);

        if let Some(ref fb) = self.feedback {
            body = body.child(
                div()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(7.))
                    .bg(rgb(p.ok_soft))
                    .border_1()
                    .border_color(rgb(p.ok_border))
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(p.ok))
                    .child(fb.clone()),
            );
        }

        body = body
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(list),
            )
            .child(footer);

        div()
            .id("tray-capsule-shell")
            .track_focus(&self.focus_handle)
            .size_full()
            .p(px(SPACE_2))
            .bg(rgba(p.chrome_rgba))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if !this._preview_mode && ev.keystroke.key == "escape" {
                    close_tray_capsule(cx);
                }
            }))
            .child(body)
    }
}
