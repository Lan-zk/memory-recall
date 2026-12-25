//! Core application entity, async background worker calls, keyboard shortcuts, and watcher.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable, TitleBar};
use gpui_kit::*;

use memory_core::adapters::generic::import_generic_file;
use memory_core::{
    adopt_native_memory, apply_mcp_patch, approve_memory, archive_memory,
    build_agent_summary_prompt, build_handoff_draft, bulk_resolve_legacy_pending,
    canonical_project_from_path, detect_agents,
    detect_cli_agents, dismiss_native_memory, distill_project_memories, execute_readonly_sql,
    execute_uninstall, get_project_context, has_static_ai_memory_sync, inspect_uninstall_plan,
    install_skill, invalidate_memory, list_memories, list_native_memories, migrate_session_native,
    preview_mcp_patch, preview_organize_scope, read_l0, resolve_conflict, run_agent_organize,
    save_handoff, set_hook_enabled_with_bin, sync_all, sync_project_markdown, sync_source,
    test_mcp_binary, upsert_memory, write_l0, AdapterRoots, CacheTelemetrySummary,
    ConflictResolution, ConnectScope, CustomProjectConfig, HandoffDraftRequest, HomePaths,
    MemoryDb, MemoryHome, MemoryInput, MemoryWatcher, MigrationRequest, OrganizePreferences,
    OrganizePreview, OrganizeProgress, OrganizeRequest, OrganizeResult, OrganizeStage,
    OrganizeWriteMode, OverviewStats, SaveHandoffRequest, SearchQuery, SessionFilter, SourceKind,
    SqlQueryResult, TargetRoots, UninstallOptions,
};

use memory_core::{
    evaluate_auto_organize_candidates, get_daily_organize_usage, list_organize_runs,
    now_iso_and_epoch, rollback_organize_run_brief, run_auto_organize_tick, sync_native_memories,
    AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeTickReport, DailyOrganizeUsage,
    UninstallPlan,
};

use crate::demo::{ensure_demo_skill_source, fake_home_if_seeded};
use crate::paths::{resolve_bundled_mrecall, resolve_bundled_skill_path};
use crate::state::{
    build_palette_items, filter_projects_for_tab, humanize_auto_skip_reason, is_text_turn,
    merge_projects_with_custom, organize_run_summary, parse_initial_view,
    summarize_native_memories, ActiveView, ConnectPreviewData, DevTab, OrganizeModalPhase,
    OverviewContentScope, OverviewStatsWindow, PaletteAction, ProjectPickerTab, ProjectTab,
    ReviewScope, Snapshot, ToastState, ToastTone, TransferMode, TransferReceipt,
};
use crate::theme::{
    apply_mica_quiet_theme, brand_mark, ease_out_expo, pal, parse_theme_preference,
    resolve_is_dark, ThemePreference, FONT_CAPTION, FONT_MONO_META, FONT_UI_SM, MONO_FONT,
    PALETTE_SHORTCUT_LABEL,
};
use crate::views::{
    connect, conversations, organize, overlays, overview, project, settings, sidebar, transfer,
};

gpui_kit::actions!(
    memory_recall,
    [TogglePalette, ClosePalette, PaletteUp, PaletteDown, PaletteEnter]
);

/// Child index of the `自动整理记忆` card inside the Settings scroll column.
pub const AUTO_CARD_SCROLL_IX: usize = 4;

pub const DEFAULT_SQL_QUERY: &str =
    "SELECT source, COUNT(*) AS sessions, SUM(event_count) AS events FROM sessions GROUP BY source;";

pub struct MemoryRecallApp {
    pub home: MemoryHome,
    pub adapter_roots: AdapterRoots,
    pub target_roots: TargetRoots,
    pub home_paths: HomePaths,

    pub snapshot: Snapshot,
    pub active_view: ActiveView,
    pub overview_content_scope: OverviewContentScope,
    pub overview_stats_window: OverviewStatsWindow,
    pub route_replay_enabled: bool,
    pub route_focus_event_id: Option<i64>,
    pub route_scrub_hour: Option<usize>,
    pub expanded_memory_ids: BTreeSet<String>,
    last_seen_cache_event_id: i64,
    pub show_onboarding: bool,
    pub onboarding_transferred: bool,

    // Conversations state
    pub conv_search_query: String,
    pub conv_starred_only: bool,
    pub conv_source_filter: Option<String>,
    pub active_session_id: Option<String>,
    pub highlight_event_id: Option<i64>,
    pub in_thread_query: String,
    pub show_tool_calls: bool,

    // Transfer state
    pub transfer_mode: TransferMode,
    pub transfer_target_agent: String,
    pub transfer_target_dir: String,
    pub transfer_picked_events: BTreeSet<i64>,
    pub transfer_include_memories: bool,
    pub transfer_include_citations: bool,
    pub transfer_include_path: bool,
    pub transfer_next_question: String,
    pub transfer_receipt: Option<TransferReceipt>,
    pub is_migrating: bool,

    // Project state
    pub active_project: String,
    pub project_tab: ProjectTab,
    pub receive_shared_prefs: bool,
    pub relay_goal: String,
    pub relay_picked_ids: BTreeSet<i64>,
    pub relay_kinds: BTreeMap<i64, String>,
    pub relay_include_citations: bool,
    #[allow(dead_code)]
    pub review_scope: ReviewScope,
    pub is_distilling: bool,
    pub is_copying_prompt: bool,
    pub native_section_open: bool,
    pub native_agent_filter: Option<String>,
    pub expanded_native_ids: BTreeSet<String>,
    pub global_native_strip_open: bool,
    pub organize_open: bool,
    pub organize_phase: OrganizeModalPhase,
    pub organize_req: OrganizeRequest,
    pub organize_preview: Option<OrganizePreview>,
    pub organize_preview_open: bool,
    pub organize_preview_loading: bool,
    pub organize_progress: Option<OrganizeProgress>,
    pub organize_result: Option<OrganizeResult>,
    pub organize_error: Option<String>,
    pub organize_cancel: Option<Arc<AtomicBool>>,
    pub organize_open_gen: u64,
    pub sidebar_sources_open: bool,
    pub sidebar_projects_open: bool,
    pub project_picker_open: bool,
    pub project_picker_tab: ProjectPickerTab,
    pub project_picker_query: String,
    pub project_picker_selected: usize,
    pub project_picker_gen: u64,

    // Connect state
    pub connect_agent_id: String,
    pub connect_scope: ConnectScope,
    pub connect_preview: Option<ConnectPreviewData>,
    pub connect_ping: Option<memory_core::McpPingResult>,
    pub connect_applying: bool,
    pub connect_pinging: bool,
    pub connect_diff_open: bool,

    // Settings / Uninstall / Developer Inspector state (ALWAYS collapsed by default!)
    pub is_syncing: bool,
    pub syncing_source: Option<String>,
    pub uninstall_card_open: bool,
    pub uninstall_agents_expanded: bool,
    pub uninstall_purge_data: bool,
    pub is_uninstalling: bool,
    pub uninstall_completed_hint: Option<String>,
    pub brief_editing: bool,
    pub dev_inspector_open: bool,
    pub dev_tab: DevTab,
    pub sql_result: Option<SqlQueryResult>,
    pub sql_error: Option<String>,

    // Motion, command palette & toast
    pub view_transition_gen: u64,
    pub palette_open: bool,
    pub palette_open_gen: u64,
    pub palette_query: String,
    pub palette_selected: usize,
    pub toast: Option<ToastState>,
    toast_generation: u64,

    // Persistent input entities & subscriptions (NEVER drop!)
    pub conv_search_input: Entity<InputState>,
    pub in_thread_search_input: Entity<InputState>,
    pub transfer_next_q_input: Entity<InputState>,
    pub project_brief_input: Entity<TextareaState>,
    pub relay_goal_input: Entity<InputState>,
    pub custom_source_name_input: Entity<InputState>,
    pub custom_source_path_input: Entity<InputState>,
    pub sql_query_input: Entity<InputState>,
    pub palette_input: Entity<InputState>,
    pub project_picker_input: Entity<InputState>,
    pub add_project_path_input: Entity<InputState>,
    pub organize_model_input: Entity<InputState>,
    pub auto_model_input: Entity<InputState>,
    pub focus_handle: FocusHandle,
    pub settings_scroll_handle: ScrollHandle,
    pending_settings_scroll_frames: u8,
    pending_settings_scroll_auto: u8,

    // Embedded auto-organize scheduler state
    /// True when launched with `--demo` / `--seed-demo` / `--view`: NEVER spawns real CLI agents.
    pub is_demo_mode: bool,
    pub auto_cancel: Option<Arc<AtomicBool>>,
    pub auto_running_project: Option<String>,
    pub auto_advanced_open: bool,
    pub dismissed_auto_runs: BTreeSet<String>,
    pub rolled_back_runs: BTreeSet<String>,
    auto_check_gen: u64,
    uninstall_plan_stale: bool,
    _subscriptions: Vec<Subscription>,
    _watcher: Option<MemoryWatcher>,
    brief_synced_project: String,
    pending_brief_text: Option<String>,
}

impl MemoryRecallApp {
    pub fn new(
        home: MemoryHome,
        initial_view_arg: Option<String>,
        is_demo_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fake_home = fake_home_if_seeded(&home);
        let (adapter_roots, target_roots, home_paths) = if let Some(ref fh) = fake_home {
            (
                AdapterRoots::under_root(fh),
                TargetRoots::under_root(fh),
                HomePaths::from_root(fh.clone()),
            )
        } else {
            (
                AdapterRoots::default_local(),
                TargetRoots::default_local(),
                HomePaths::default_local(),
            )
        };

        let init_cfg = initial_view_arg
            .as_deref()
            .map(parse_initial_view)
            .unwrap_or_default();

        // Load initial snapshot synchronously once so frame 1 is populated cleanly.
        let mut initial_snapshot = load_snapshot_blocking(
            &home,
            &home_paths,
            None,
            false,
            None,
            None,
            None,
        )
        .unwrap_or_else(|_| empty_snapshot());
        // The uninstall plan may spawn `powershell.exe` on Windows: load it lazily, only when
        // Settings is the very first view (afterwards: on entering Settings / after Connect actions).
        if init_cfg.view == ActiveView::Settings {
            initial_snapshot.uninstall_plan = load_uninstall_plan_blocking(&home, &home_paths);
        }

        let initial_connected_cnt = initial_snapshot
            .connect_agents
            .iter()
            .filter(|a| a.detected && a.mcp_configured)
            .count();

        let initial_session_id = initial_snapshot
            .sessions
            .first()
            .map(|s| s.session_id.clone());
        let initial_project = initial_snapshot
            .projects
            .first()
            .map(|p| p.project.clone())
            .unwrap_or_else(|| "memory-recall".to_string());
        let initial_target_dir = initial_snapshot
            .projects
            .first()
            .map(|p| p.project_path.clone())
            .unwrap_or_default();
        let initial_brief = initial_snapshot
            .active_memories
            .iter()
            .find(|m| m.tier == "l0")
            .map(|m| m.body.clone())
            .unwrap_or_default();
        let initial_picked_events: BTreeSet<i64> = initial_snapshot
            .active_detail
            .as_ref()
            .map(|d| d.events.iter().filter(|e| is_text_turn(e)).map(|e| e.id).collect())
            .unwrap_or_default();
        let initial_relay_picked: BTreeSet<i64> = initial_snapshot
            .project_events
            .iter()
            .take(3)
            .map(|(_, e)| e.id)
            .collect();
        let mut initial_relay_kinds = BTreeMap::new();
        for (idx, (_, e)) in initial_snapshot.project_events.iter().take(3).enumerate() {
            let k = match idx {
                0 => "decision",
                1 => "pitfall",
                _ => "verify",
            };
            initial_relay_kinds.insert(e.id, k.to_string());
        }

        let initial_connect_agent = initial_snapshot
            .connect_agents
            .iter()
            .find(|a| a.detected && !a.mcp_configured)
            .or_else(|| initial_snapshot.connect_agents.iter().find(|a| a.detected))
            .map(|a| a.agent.clone())
            .unwrap_or_else(|| "codex".to_string());

        let conv_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("搜索标题、原文或关键词…")
        });
        let in_thread_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("在当前对话内查找…")
        });
        let transfer_next_q_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("例如：请继续实现测试并检查边界条件")
        });
        let project_brief_input = cx.new(|cx| {
            let mut st = TextareaState::new(window, cx).placeholder("简述项目目标、架构约定与关键边界…");
            if !initial_brief.is_empty() {
                st.set_value(initial_brief, window, cx);
            }
            st
        });
        let default_relay_goal = "基于上述已确认决策，完成新客户端的 MCP 接入并跑通验证测试".to_string();
        let relay_goal_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("下一步要让新 Agent 完成什么？");
            st.set_value(default_relay_goal.clone(), window, cx);
            st
        });
        let custom_source_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("来源名称（如 cursor）")
        });
        let custom_source_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("输入本地 JSON / JSONL 文件或目录绝对路径…")
        });
        let sql_query_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("输入只读 SQL 查询…");
            st.set_value(DEFAULT_SQL_QUERY, window, cx);
            st
        });
        let palette_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("输入命令或搜索历史对话…")
        });
        let project_picker_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("筛选项目名称或目录路径…")
        });
        let org_pref = &initial_snapshot.config.organize;
        let initial_org_agent = if initial_snapshot
            .cli_agents
            .iter()
            .any(|a| a.id == org_pref.agent_id && a.available)
        {
            org_pref.agent_id.clone()
        } else {
            initial_snapshot
                .cli_agents
                .iter()
                .find(|a| a.available)
                .map(|a| a.id.clone())
                .unwrap_or_else(|| org_pref.agent_id.clone())
        };
        let initial_organize_req = OrganizeRequest {
            project_key: initial_project.clone(),
            agent_id: initial_org_agent,
            model: org_pref.model.clone(),
            effort: org_pref.effort.clone(),
            days: if org_pref.days == 0 {
                None
            } else {
                Some(org_pref.days)
            },
            sources: Vec::new(),
            max_sessions: org_pref.max_sessions.max(10),
            token_cap: org_pref.token_cap.max(8_000),
            generate_brief: org_pref.generate_brief,
            extract_memories: org_pref.extract_memories,
            check_obsolete: org_pref.check_obsolete,
            write_mode: org_pref.write_mode,
            include_native_memories: org_pref.include_native_memories,
            since_event_id: None,
            since_native_mtime: None,
        };
        let init_model_str = initial_organize_req
            .model
            .clone()
            .filter(|m| m != "default")
            .unwrap_or_default();
        let organize_model_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("自定义模型");
            if !init_model_str.is_empty() {
                st.set_value(init_model_str, window, cx);
            }
            st
        });
        let add_project_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("输入本地项目目录绝对路径…")
        });
        let init_auto_model = initial_snapshot
            .config
            .auto_organize
            .model
            .clone()
            .unwrap_or_default();
        let auto_model_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("自定义模型");
            if !init_auto_model.is_empty() {
                st.set_value(init_auto_model, window, cx);
            }
            st
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(&auto_model_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let val = state.read(cx).value().trim().to_string();
                let next = if val.is_empty() { None } else { Some(val) };
                if this.snapshot.config.auto_organize.model != next {
                    this.save_auto_organize_config(|c| c.model = next, cx);
                }
            }
        }));
        subs.push(cx.subscribe(&conv_search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.conv_search_query = state.read(cx).value().to_string();
                this.refresh_sessions_async(cx);
            }
        }));
        subs.push(cx.subscribe(&in_thread_search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.in_thread_query = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&transfer_next_q_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.transfer_next_question = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&relay_goal_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.relay_goal = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&sql_query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.run_readonly_sql(cx);
            }
        }));
        subs.push(cx.subscribe(&palette_input, |this, state, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    this.palette_query = state.read(cx).value().to_string();
                    this.palette_selected = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.execute_selected_palette_item(cx);
                }
                _ => {}
            }
        }));
        subs.push(cx.subscribe(&project_picker_input, |this, state, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    this.project_picker_query = state.read(cx).value().to_string();
                    this.project_picker_selected = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.execute_selected_project_item(cx);
                }
                _ => {}
            }
        }));

        subs.push(cx.subscribe(&add_project_path_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                // Handled via click button (window needed to clear input).
                cx.notify();
                let _ = this;
            }
        }));
        subs.push(cx.subscribe(&organize_model_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let val = state.read(cx).value().trim().to_string();
                this.organize_req.model = if val.is_empty() { None } else { Some(val) };
                this.save_organize_prefs();
                cx.notify();
            }
        }));
        let watcher = if initial_snapshot.config.watch_enabled
            && !initial_snapshot.config.privacy_paused
        {
            start_watcher_safe(&adapter_roots)
        } else {
            None
        };

        let initial_global_native_open = initial_snapshot.global_prefs.is_empty()
            && !initial_snapshot.global_native_memories.is_empty();

        let initial_last_cache_event_id = initial_snapshot
            .cache_telemetry
            .recent_events
            .first()
            .map(|e| e.id)
            .unwrap_or(0);

        let mut app = Self {
            home,
            adapter_roots,
            target_roots,
            home_paths,
            snapshot: initial_snapshot,
            active_view: init_cfg.view,
            overview_content_scope: init_cfg.overview_content_scope,
            overview_stats_window: OverviewStatsWindow::Days7,
            route_replay_enabled: true,
            route_focus_event_id: None,
            route_scrub_hour: None,
            expanded_memory_ids: BTreeSet::new(),
            last_seen_cache_event_id: initial_last_cache_event_id,
            show_onboarding: initial_connected_cnt == 0,
            onboarding_transferred: false,
            conv_search_query: String::new(),
            conv_starred_only: false,
            conv_source_filter: None,
            active_session_id: initial_session_id,
            highlight_event_id: None,
            in_thread_query: String::new(),
            show_tool_calls: init_cfg.show_tool_calls,
            transfer_mode: init_cfg.transfer_mode.unwrap_or(TransferMode::Native),
            transfer_target_agent: "codex".to_string(),
            transfer_target_dir: initial_target_dir,
            transfer_picked_events: initial_picked_events,
            transfer_include_memories: true,
            transfer_include_citations: true,
            transfer_include_path: true,
            transfer_next_question: String::new(),
            transfer_receipt: None,
            is_migrating: false,
            active_project: initial_project.clone(),
            project_tab: init_cfg.project_tab.unwrap_or(ProjectTab::Context),
            receive_shared_prefs: true,
            relay_goal: default_relay_goal,
            relay_picked_ids: initial_relay_picked,
            relay_kinds: initial_relay_kinds,
            relay_include_citations: true,
            review_scope: ReviewScope::CurrentProject,
            is_distilling: false,
            is_copying_prompt: false,
            native_section_open: true,
            native_agent_filter: None,
            expanded_native_ids: BTreeSet::new(),
            global_native_strip_open: initial_global_native_open,
            organize_open: init_cfg.organize_modal_phase.is_some(),
            organize_phase: init_cfg.organize_modal_phase.unwrap_or(OrganizeModalPhase::Config),
            organize_req: initial_organize_req,
            organize_preview: None,
            organize_preview_open: false,
            organize_preview_loading: false,
            organize_progress: if init_cfg.organize_modal_phase == Some(OrganizeModalPhase::Running) {
                Some(OrganizeProgress {
                    stage: OrganizeStage::RunningAgent,
                    percent: 54,
                    elapsed_ms: 8_400,
                    message: "正在调用 CLI Agent 深度整理会话与原生记忆…".to_string(),
                })
            } else {
                None
            },
            organize_result: None,
            organize_error: None,
            organize_cancel: None,
            organize_open_gen: if init_cfg.organize_modal_phase.is_some() { 1 } else { 0 },
            sidebar_sources_open: init_cfg.sidebar_sources_open,
            sidebar_projects_open: init_cfg.sidebar_projects_open,
            project_picker_open: init_cfg.project_picker_open,
            project_picker_tab: init_cfg.project_picker_tab,
            project_picker_query: String::new(),
            project_picker_selected: 0,
            project_picker_gen: if init_cfg.project_picker_open { 1 } else { 0 },
            connect_agent_id: initial_connect_agent,
            connect_scope: ConnectScope::ProjectScoped,
            connect_preview: None,
            connect_ping: None,
            connect_applying: false,
            connect_pinging: false,
            connect_diff_open: init_cfg.connect_diff_open,
            is_syncing: init_cfg.simulate_syncing,
            syncing_source: None,
            uninstall_card_open: init_cfg.settings_uninstall_open,
            uninstall_agents_expanded: init_cfg.settings_uninstall_agents_open,
            uninstall_purge_data: false,
            is_uninstalling: false,
            uninstall_completed_hint: None,
            brief_editing: init_cfg.project_brief_editing,
            dev_inspector_open: init_cfg.dev_open,
            dev_tab: init_cfg.dev_tab.unwrap_or(DevTab::Tiers),
            sql_result: None,
            sql_error: None,
            view_transition_gen: 0,
            palette_open: init_cfg.palette_open,
            palette_open_gen: if init_cfg.palette_open { 1 } else { 0 },
            palette_query: String::new(),
            palette_selected: 0,
            toast: None,
            toast_generation: 0,
            conv_search_input,
            in_thread_search_input,
            transfer_next_q_input,
            project_brief_input,
            relay_goal_input,
            custom_source_name_input,
            custom_source_path_input,
            sql_query_input,
            palette_input,
            project_picker_input,
            add_project_path_input,
            organize_model_input,
            auto_model_input,
            focus_handle: cx.focus_handle(),
            settings_scroll_handle: ScrollHandle::new(),
            pending_settings_scroll_frames: if init_cfg.dev_open || init_cfg.settings_uninstall_open {
                4
            } else {
                0
            },
            pending_settings_scroll_auto: if init_cfg.settings_auto_organize { 6 } else { 0 },
            is_demo_mode,
            auto_cancel: None,
            auto_running_project: None,
            auto_advanced_open: false,
            dismissed_auto_runs: BTreeSet::new(),
            rolled_back_runs: BTreeSet::new(),
            auto_check_gen: 0,
            uninstall_plan_stale: false,
            _subscriptions: subs,
            _watcher: watcher,
            brief_synced_project: initial_project,
            pending_brief_text: None,
        };

        if init_cfg.dev_open {
            app.settings_scroll_handle.scroll_to_bottom();
            if init_cfg.sql_reject_demo {
                app.test_sql_write_rejection(window, cx);
            } else {
                app.run_readonly_sql(cx);
            }
        } else if init_cfg.settings_uninstall_open {
            app.settings_scroll_handle.scroll_to_bottom();
        }
        if init_cfg.organize_modal_phase.is_some() {
            app.refresh_organize_preview(cx);
        }
        app.refresh_connect_preview(cx);
        app.start_auto_organize_heartbeat(cx);
        app.start_live_cache_poller(cx);
        app.sync_native_memories_on_startup(cx);
        app._subscriptions.push(
            window.observe_window_appearance({
                let this_weak = cx.entity().downgrade();
                move |window, cx| {
                    let cli_override = cx
                        .try_global::<crate::tray::TrayAppController>()
                        .and_then(|c| *c.theme_override.borrow());
                    if cli_override.is_some() {
                        return;
                    }
                    let pref = this_weak
                        .read_with(cx, |this, _| parse_theme_preference(&this.snapshot.config.ui.theme))
                        .unwrap_or(ThemePreference::System);
                    if pref == ThemePreference::System {
                        let dark = resolve_is_dark(pref, window.appearance());
                        apply_mica_quiet_theme(dark, cx);
                        cx.refresh_windows();
                    }
                }
            }),
        );
        app
    }

    fn start_live_cache_poller(&self, cx: &mut Context<Self>) {
        if self.is_demo_mode {
            return;
        }
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                let Some(poll_needed) = this
                    .update(cx, |app, _| {
                        app.active_view == ActiveView::Overview && !app.snapshot.config.privacy_paused
                    })
                    .ok()
                else {
                    break;
                };
                if !poll_needed {
                    continue;
                }
                let h = home.clone();
                let latest = cx
                    .background_executor()
                    .spawn(async move {
                        let db = MemoryDb::open_home(&h).ok()?;
                        db.latest_cache_event_id().ok()
                    })
                    .await;
                if let Some(latest_id) = latest {
                    let _ = this.update(cx, |app, cx| {
                        if latest_id > app.last_seen_cache_event_id {
                            app.last_seen_cache_event_id = latest_id;
                            if app.route_scrub_hour.is_none() {
                                app.route_focus_event_id = None;
                            }
                            app.reload_snapshot(cx);
                        }
                    });
                }
            }
        })
        .detach();
    }

    /// Lightweight non-blocking native memory scan on live startup so upgrading over an existing
    /// DB immediately surfaces disk memories without requiring a manual sync.
    fn sync_native_memories_on_startup(&mut self, cx: &mut Context<Self>) {
        if self.is_demo_mode || self.snapshot.config.privacy_paused {
            return;
        }
        let home = self.home.clone();
        let native_roots = self.adapter_roots.native_memories.clone();
        let had_global_native = !self.snapshot.global_native_memories.is_empty();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    sync_native_memories(&db, &native_roots)
                })
                .await;
            if let Ok(stats) = res {
                if stats.upserted > 0 || stats.removed > 0 {
                    let _ = this.update(cx, |app, cx| {
                        if !had_global_native && app.snapshot.global_prefs.is_empty() {
                            app.global_native_strip_open = true;
                        }
                        app.reload_snapshot(cx);
                    });
                }
            }
        })
        .detach();
    }

    pub fn set_view(&mut self, view: ActiveView) {
        if self.active_view != view {
            self.active_view = view;
            self.view_transition_gen += 1;
            if view == ActiveView::Settings {
                // Lazy: refresh the (potentially expensive) uninstall plan only when Settings opens.
                self.uninstall_plan_stale = true;
            }
        }
    }

    /// Re-inspect the uninstall plan off-thread (spawns `powershell.exe` on Windows).
    pub fn refresh_uninstall_plan(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let hp = self.home_paths.clone();
        cx.spawn(async move |this, cx| {
            let plan = cx
                .background_executor()
                .spawn(async move { load_uninstall_plan_blocking(&home, &hp) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.snapshot.uninstall_plan = plan;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn reload_snapshot(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let hp = self.home_paths.clone();
        let q = self.conv_search_query.clone();
        let starred = self.conv_starred_only;
        let src = self.conv_source_filter.clone();
        let sid = self.active_session_id.clone();
        let proj = Some(self.active_project.clone());

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    load_snapshot_blocking(
                        &home,
                        &hp,
                        if q.trim().is_empty() { None } else { Some(q) },
                        starred,
                        src,
                        sid,
                        proj,
                    )
                })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |app, cx| {
                    app.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();
    }

    fn apply_snapshot(&mut self, snap: Snapshot, cx: &mut Context<Self>) {
        if self.active_project.is_empty() || !snap.projects.iter().any(|p| p.project == self.active_project) {
            if let Some(first) = snap.projects.first() {
                self.active_project = first.project.clone();
            }
        }
        if self.active_session_id.is_none() {
            self.active_session_id = snap.sessions.first().map(|s| s.session_id.clone());
        }
        if let Some(ref detail) = snap.active_detail {
            if self.transfer_picked_events.is_empty() {
                self.transfer_picked_events = detail
                    .events
                    .iter()
                    .filter(|e| is_text_turn(e))
                    .map(|e| e.id)
                    .collect();
            }
        }
        if self.brief_synced_project != self.active_project {
            let brief = snap
                .active_memories
                .iter()
                .find(|m| m.tier == "l0")
                .map(|m| m.body.clone())
                .unwrap_or_default();
            self.pending_brief_text = Some(brief);
            self.brief_synced_project = self.active_project.clone();
        }
        // Preserve the lazily-loaded uninstall plan across ordinary sync / filter / memory reloads.
        let mut snap = snap;
        snap.uninstall_plan = self.snapshot.uninstall_plan.take();
        self.snapshot = snap;
        crate::tray::sync_tray_from_snapshot(cx);
        cx.notify();
    }

    pub fn refresh_sessions_async(&mut self, cx: &mut Context<Self>) {
        self.reload_snapshot(cx);
    }

    pub fn clear_conv_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conv_search_query.clear();
        self.conv_starred_only = false;
        self.conv_source_filter = None;
        self.conv_search_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.reload_snapshot(cx);
    }

    pub fn toggle_source_filter(&mut self, src: String, cx: &mut Context<Self>) {
        if self.conv_source_filter.as_deref() == Some(src.as_str()) {
            self.conv_source_filter = None;
        } else {
            self.conv_source_filter = Some(src);
        }
        self.conv_starred_only = false;
        self.set_view(ActiveView::Conversations);
        self.reload_snapshot(cx);
    }

    pub fn select_session(&mut self, sid: String, highlight: Option<i64>, cx: &mut Context<Self>) {
        self.active_session_id = Some(sid);
        self.highlight_event_id = highlight;
        self.transfer_receipt = None;
        self.transfer_picked_events.clear();
        self.reload_snapshot(cx);
    }

    pub fn jump_to_session_event(&mut self, sid: String, eid: Option<i64>, cx: &mut Context<Self>) {
        self.set_view(ActiveView::Conversations);
        self.conv_starred_only = false;
        self.conv_source_filter = None;
        self.select_session(sid, eid, cx);
    }

    pub fn open_project(&mut self, project_id: String, tab: ProjectTab, cx: &mut Context<Self>) {
        let changed = self.active_project != project_id;
        self.active_project = project_id;
        self.project_tab = tab;
        self.set_view(ActiveView::Project);
        self.project_picker_open = false;
        if changed {
            self.brief_synced_project.clear();
            self.brief_editing = false;
            self.native_agent_filter = None;
            self.expanded_native_ids.clear();
            self.organize_req.project_key = self.active_project.clone();
            self.relay_picked_ids.clear();
        }
        let home = self.home.clone();
        let hp = self.home_paths.clone();
        let q = self.conv_search_query.clone();
        let starred = self.conv_starred_only;
        let src = self.conv_source_filter.clone();
        let sid = self.active_session_id.clone();
        let proj = Some(self.active_project.clone());
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    load_snapshot_blocking(
                        &home,
                        &hp,
                        if q.trim().is_empty() { None } else { Some(q) },
                        starred,
                        src,
                        sid,
                        proj,
                    )
                })
                .await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |app, cx| {
                    app.apply_snapshot(snap, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn focus_overview_project(&mut self, project_id: String, cx: &mut Context<Self>) {
        self.active_project = project_id;
        self.project_picker_open = false;
        self.overview_content_scope = OverviewContentScope::Project;
        self.brief_synced_project.clear();
        self.native_agent_filter = None;
        self.expanded_native_ids.clear();
        self.organize_req.project_key = self.active_project.clone();
        self.reload_snapshot(cx);
        cx.notify();
    }

    pub fn open_connect_agent(&mut self, agent_id: String, cx: &mut Context<Self>) {
        self.connect_agent_id = agent_id;
        self.connect_ping = None;
        self.set_view(ActiveView::Connect);
        self.refresh_connect_preview(cx);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn open_project_brief_editor(&mut self, project_id: String, cx: &mut Context<Self>) {
        self.open_project(project_id, ProjectTab::Context, cx);
        self.brief_editing = true;
        cx.notify();
    }

    pub fn toggle_memory_expanded(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.expanded_memory_ids.remove(&id) {
            self.expanded_memory_ids.insert(id);
        }
        cx.notify();
    }

    pub fn bulk_resolve_legacy_pending_action(
        &mut self,
        activate: bool,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let proj = if self.active_project.is_empty() {
            None
        } else {
            Some(self.active_project.clone())
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    bulk_resolve_legacy_pending(&db, proj.as_deref(), activate)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(n) => {
                        let msg = if activate {
                            format!("已一键生效 {n} 条旧版记忆")
                        } else {
                            format!("已忽略 {n} 条旧版记忆")
                        };
                        app.show_toast_tone(msg, ToastTone::Ok, cx);
                        app.reload_snapshot(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(format!("批量处理失败：{e}"), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn request_settings_scroll_auto(&mut self) {
        self.pending_settings_scroll_auto = 6;
    }

    #[allow(dead_code)]
    pub fn open_dev_mcp_log(&mut self, cx: &mut Context<Self>) {
        self.set_view(ActiveView::Settings);
        self.dev_inspector_open = true;
        self.dev_tab = DevTab::Mcp;
        self.request_settings_scroll_bottom();
        self.reload_snapshot(cx);
        cx.notify();
    }

    pub fn open_transfer_for_active(&mut self, cx: &mut Context<Self>) {
        self.transfer_receipt = None;
        if let Some(ref detail) = self.snapshot.active_detail {
            if !detail.session.project_path.is_empty() {
                self.transfer_target_dir = detail.session.project_path.clone();
            }
            self.transfer_picked_events = detail
                .events
                .iter()
                .filter(|e| is_text_turn(e))
                .map(|e| e.id)
                .collect();
        }
        self.set_view(ActiveView::Transfer);
        cx.notify();
    }

    pub fn toggle_session_star(&mut self, sid: String, starred: bool, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    db.set_session_starred(&sid, starred)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast(if starred { "已加入收藏" } else { "已取消收藏" }, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("更新收藏失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn toggle_session_private(&mut self, sid: String, is_private: bool, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    db.set_session_private(&sid, is_private)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast(
                        if is_private {
                            "已设为私密，不参与跨 Agent 共享"
                        } else {
                            "已恢复跨 Agent 共享"
                        },
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("更新隐私状态失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn open_remember_dialog(
        &mut self,
        session_id: String,
        event_id: i64,
        source_agent: String,
        default_project: String,
        quote: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let proj = if default_project.is_empty() {
            self.active_project.clone()
        } else {
            default_project
        };
        overlays::open_remember_modal(
            cx.entity().clone(),
            session_id,
            event_id,
            source_agent,
            proj,
            quote,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_remembered_memory(
        &mut self,
        scope: String,
        project: String,
        kind: String,
        title: String,
        body: String,
        source_session_id: Option<String>,
        source_event_id: Option<i64>,
        source_agent: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    upsert_memory(
                        &db,
                        &MemoryInput {
                            id: None,
                            scope,
                            project,
                            tier: "l1".into(),
                            kind,
                            title,
                            summary: String::new(),
                            body,
                            status: Some("active".into()),
                            auto_load: true,
                            source_session_id,
                            source_event_id,
                            source_agent,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone("已记住并加入自动装载", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("保存记忆失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn execute_native_migration(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.active_session_id.clone() else {
            return;
        };
        self.is_migrating = true;
        cx.notify();

        let home = self.home.clone();
        let targets = self.target_roots.clone();
        let target_agent = self.transfer_target_agent.clone();
        let allow_experimental = target_agent == "antigravity";

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    migrate_session_native(
                        &db,
                        &home,
                        &targets,
                        &MigrationRequest {
                            session_id: sid,
                            target_agent,
                            selected_event_ids: None,
                            force_new: false,
                            allow_experimental,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_migrating = false;
                match res {
                    Ok(r) => {
                        app.onboarding_transferred = true;
                        app.transfer_receipt = Some(TransferReceipt {
                            target_agent: r.target_agent,
                            target_path: r.target_path,
                            resume_command: r.resume_command,
                            backup_path: r.backup_path,
                            events_written: r.events_written,
                            secrets_redacted: r.secrets_redacted,
                            reused: r.reused,
                            warnings: r.warnings,
                        });
                        app.show_toast_tone("已完成原生会话迁移", ToastTone::Ok, cx);
                        app.reload_snapshot(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(format!("迁移失败：{e}"), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_handoff_draft(
        &mut self,
        content_md: String,
        set_active_next: bool,
        export_repo_file: bool,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let project = self.active_project.clone();
        let target_agent = self.transfer_target_agent.clone();
        let session_ids: Vec<String> = self.active_session_id.clone().into_iter().collect();
        let repo_dir = if export_repo_file {
            self.snapshot
                .projects
                .iter()
                .find(|p| p.project == project)
                .map(|p| p.project_path.clone())
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    let mut draft = build_handoff_draft(
                        &db,
                        &HandoffDraftRequest {
                            project: project.clone(),
                            title: Some(format!("{project} 续聊交接稿")),
                            target_agent,
                            session_ids,
                            event_ids: vec![],
                            memory_ids: vec![],
                            next_steps: None,
                            include_open_questions: false,
                        },
                    )?;
                    draft.content_md = content_md;
                    save_handoff(
                        &db,
                        &home,
                        &SaveHandoffRequest {
                            draft,
                            set_active_next,
                            write_repo_file: repo_dir,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.onboarding_transferred = true;
                    let msg = if export_repo_file {
                        "已导出 .ai-memory/HANDOFF.md（原文件已备份）"
                    } else {
                        "已设为下次启动自动装载交接稿"
                    };
                    app.show_toast_tone(msg, ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => {
                    app.show_toast_tone(format!("保存交接稿失败：{e}"), ToastTone::Error, cx);
                }
            });
        })
        .detach();
    }

    pub fn distill_active_project(&mut self, cx: &mut Context<Self>) {
        if self.is_distilling || self.active_project.trim().is_empty() {
            return;
        }
        self.is_distilling = true;
        cx.notify();

        let home = self.home.clone();
        let proj = self.active_project.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    let report = distill_project_memories(&db, &proj, false)?;
                    let brief = list_memories(&db, Some("project"), Some(&proj), Some("l0"), Some("active"))?
                        .into_iter()
                        .next()
                        .map(|m| m.body);
                    Ok::<_, memory_core::MemoryError>((report, brief))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_distilling = false;
                match res {
                    Ok((rep, brief_opt)) => {
                        if rep.brief_created || rep.brief_updated {
                            if let Some(b) = brief_opt {
                                app.pending_brief_text = Some(b);
                                app.brief_synced_project = app.active_project.clone();
                            }
                        }
                        let msg = match (rep.brief_created || rep.brief_updated, rep.candidates_created) {
                            (true, n) if n > 0 => format!("已生成项目简报与 {n} 条候选记忆"),
                            (true, _) => "已生成项目简报".to_string(),
                            (false, n) if n > 0 => format!("已生成 {n} 条候选记忆（待审）"),
                            _ => "暂无新的可提炼记忆".to_string(),
                        };
                        let tone = if rep.brief_created || rep.brief_updated || rep.candidates_created > 0 {
                            ToastTone::Ok
                        } else {
                            ToastTone::Info
                        };
                        app.show_toast_tone(msg, tone, cx);
                        app.reload_snapshot(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(format!("提炼失败：{e}"), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_edit_project_brief(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .snapshot
            .active_memories
            .iter()
            .find(|m| m.tier == "l0")
            .map(|m| m.body.clone())
            .unwrap_or_default();
        self.project_brief_input.update(cx, |s, cx| {
            s.set_value(current, window, cx);
            s.focus(window, cx);
        });
        self.brief_editing = true;
        cx.notify();
    }

    pub fn cancel_edit_project_brief(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .snapshot
            .active_memories
            .iter()
            .find(|m| m.tier == "l0")
            .map(|m| m.body.clone())
            .unwrap_or_default();
        self.project_brief_input.update(cx, |s, cx| {
            s.set_value(current, window, cx);
        });
        self.brief_editing = false;
        cx.notify();
    }

    pub fn save_project_brief(&mut self, cx: &mut Context<Self>) {
        let body = self.project_brief_input.read(cx).value().to_string();
        if body.trim().is_empty() {
            self.clear_project_brief(cx);
            return;
        }
        let proj = self.active_project.clone();
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    write_l0(&db, &proj, &body, Some("manual"))
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.brief_editing = false;
                    app.show_toast_tone("已保存项目简报", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("保存简报失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn clear_project_brief(&mut self, cx: &mut Context<Self>) {
        let proj = self.active_project.clone();
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    if let Some(l0) = read_l0(&db, &proj)? {
                        invalidate_memory(&db, &l0.id)?;
                    }
                    Ok::<(), memory_core::MemoryError>(())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => {
                    app.brief_editing = false;
                    app.pending_brief_text = Some(String::new());
                    app.show_toast_tone("已清空项目简报", ToastTone::Info, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("清空简报失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn toggle_memory_autoload(
        &mut self,
        mem: memory_core::MemoryRecord,
        auto_load: bool,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    upsert_memory(
                        &db,
                        &MemoryInput {
                            id: Some(mem.id),
                            scope: mem.scope,
                            project: mem.project,
                            tier: mem.tier,
                            kind: mem.kind,
                            title: mem.title,
                            summary: mem.summary,
                            body: mem.body,
                            status: Some(mem.status),
                            auto_load,
                            source_session_id: mem.source_session_id,
                            source_event_id: mem.source_event_id,
                            source_agent: mem.source_agent,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.reload_snapshot(cx),
                Err(e) => app.show_toast_tone(format!("更新失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn open_context_preview_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let proj = self.active_project.clone();
        let brief = self.project_brief_input.read(cx).value().to_string();
        let mut md = format!("# {proj} 开场上下文\n\n");
        if !brief.trim().is_empty() {
            md.push_str(brief.trim());
            md.push_str("\n\n");
        }
        if self.receive_shared_prefs {
            let globals: Vec<_> = self
                .snapshot
                .global_prefs
                .iter()
                .filter(|m| m.auto_load)
                .collect();
            if !globals.is_empty() {
                md.push_str("## 个人偏好\n");
                for g in globals {
                    md.push_str(&format!("- {}：{}\n", g.title, g.summary));
                }
                md.push('\n');
            }
        }
        for m in self
            .snapshot
            .active_memories
            .iter()
            .filter(|m| m.tier == "l1" && m.auto_load)
        {
            md.push_str(&format!(
                "## [{}] {}\n{}\n\n",
                crate::theme::memory_kind_label(&m.kind),
                m.title,
                m.body
            ));
        }
        overlays::open_text_preview_modal(
            format!("开场自动装载预览（{proj}）"),
            "新开已接入的 Coding Agent 会话时，将自动带入以下精简上下文。".into(),
            md,
            window,
            cx,
        );
    }

    pub fn sync_project_markdown_action(&mut self, cx: &mut Context<Self>) {
        let proj = self.active_project.clone();
        let repo_path = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == proj)
            .map(|p| PathBuf::from(&p.project_path))
            .filter(|p| p.exists());
        let Some(repo) = repo_path else {
            self.show_toast_tone("当前项目本地目录不存在，无法导出 .ai-memory/", ToastTone::Warn, cx);
            return;
        };
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    sync_project_markdown(&db, &proj, &repo, &home.backups_dir())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(rep) => app.show_toast_tone(
                    format!("已同步 .ai-memory/（{} 个文件，{} 张卡片）", rep.files_written.len(), rep.card_count),
                    ToastTone::Ok,
                    cx,
                ),
                Err(e) => app.show_toast_tone(format!("导出失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    #[allow(dead_code)]
    pub fn approve_memory_action(&mut self, id: String, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    approve_memory(&db, &id)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone("已采纳并加入项目记忆", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("操作失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    #[allow(dead_code)]
    pub fn resolve_conflict_action(
        &mut self,
        id: String,
        resolution: ConflictResolution,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    resolve_conflict(&db, &id, resolution, None)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    let label = match resolution {
                        ConflictResolution::Replace => "已采纳新结论并替代旧记忆",
                        ConflictResolution::Merge => "已合并两者内容",
                        ConflictResolution::KeepExisting => "已保留旧记忆并归档新提议",
                    };
                    app.show_toast_tone(label, ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("裁决失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn archive_memory_with_undo(
        &mut self,
        id: String,
        prev_status: String,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let id_toast = id.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    archive_memory(&db, &id)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    let msg = if prev_status == "active" {
                        "已将记忆移出自动装载"
                    } else {
                        "已忽略该条记录"
                    };
                    app.toast_generation += 1;
                    let gen = app.toast_generation;
                    app.toast = Some(ToastState {
                        text: msg.into(),
                        tone: ToastTone::Info,
                        undo_archive_id: Some(id_toast),
                        undo_prev_status: Some(prev_status),
                        generation: gen,
                    });
                    app.schedule_toast_clear(gen, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("归档失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn undo_archive_memory(
        &mut self,
        id: String,
        prev_status: String,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    if let Some(mem) = memory_core::get_memory(&db, &id)? {
                        upsert_memory(
                            &db,
                            &MemoryInput {
                                id: Some(mem.id),
                                scope: mem.scope,
                                project: mem.project,
                                tier: mem.tier,
                                kind: mem.kind,
                                title: mem.title,
                                summary: mem.summary,
                                body: mem.body,
                                status: Some(prev_status),
                                auto_load: mem.auto_load,
                                source_session_id: mem.source_session_id,
                                source_event_id: mem.source_event_id,
                                source_agent: mem.source_agent,
                            },
                        )?;
                    }
                    Ok::<(), memory_core::MemoryError>(())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone("已恢复该条记忆", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("撤销失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Connect Center actions
    // -----------------------------------------------------------------------
    pub fn refresh_connect_preview(&mut self, cx: &mut Context<Self>) {
        let hp = self.home_paths.clone();
        let agent = self.connect_agent_id.clone();
        let scope = self.connect_scope;
        let project_dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == self.active_project)
            .map(|p| p.project_path.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(".".into()));

        let mrecall_bin = resolve_bundled_mrecall();
        cx.spawn(async move |this, cx| {
            let preview = cx
                .background_executor()
                .spawn(async move {
                    preview_mcp_patch(&hp, &agent, scope, project_dir.as_deref(), &mrecall_bin)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.connect_scope == scope {
                    app.connect_preview = Some(ConnectPreviewData {
                        agent: app.connect_agent_id.clone(),
                        scope,
                        preview,
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn apply_mcp_config(&mut self, agent: String, cx: &mut Context<Self>) {
        if self.connect_applying {
            return;
        }
        let Some(preview) = self
            .connect_preview
            .as_ref()
            .filter(|p| p.agent == agent)
            .and_then(|p| p.preview.as_ref().ok())
            .cloned()
        else {
            self.show_toast_tone("配置预览尚未就绪，请稍候", ToastTone::Warn, cx);
            return;
        };
        self.connect_applying = true;
        cx.notify();
        let backups = self.home.backups_dir();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { apply_mcp_patch(&backups, &preview) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_applying = false;
                match res {
                    Ok(r) => {
                        let msg = if r.backup_path.is_some() {
                            "已备份并写入 MCP 配置"
                        } else {
                            "已写入 MCP 配置"
                        };
                        app.show_toast_tone(msg, ToastTone::Ok, cx);
                        app.reload_snapshot(cx);
                        app.refresh_connect_preview(cx);
                        app.refresh_uninstall_plan(cx);
                    }
                    Err(e) => app.show_toast_tone(format!("写入失败：{e}"), ToastTone::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_mcp_connection(&mut self, cx: &mut Context<Self>) {
        if self.connect_pinging {
            return;
        }
        self.connect_pinging = true;
        cx.notify();
        let mrecall_bin = resolve_bundled_mrecall();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { test_mcp_binary(&mrecall_bin, Duration::from_secs(3)) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_pinging = false;
                match res {
                    Ok(p) => app.connect_ping = Some(p),
                    Err(e) => app.show_toast_tone(format!("连通性检测失败：{e}"), ToastTone::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn install_agent_skill(&mut self, agent: String, cx: &mut Context<Self>) {
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let skill_src =
            resolve_bundled_skill_path().unwrap_or_else(|| ensure_demo_skill_source(&self.home));
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { install_skill(&hp, &skill_src, &agent, &backups) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone("已安装 memory-recall Skill", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                    app.refresh_uninstall_plan(cx);
                }
                Err(e) => app.show_toast_tone(format!("安装 Skill 失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn toggle_agent_hook(&mut self, agent: String, enabled: bool, cx: &mut Context<Self>) {
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let mrecall_bin = resolve_bundled_mrecall();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    set_hook_enabled_with_bin(&hp, &backups, &agent, enabled, &mrecall_bin)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone(
                        if enabled {
                            "已开启会话 Hooks（不影响现有其他 Hooks）"
                        } else {
                            "已关闭会话 Hooks"
                        },
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                    app.refresh_uninstall_plan(cx);
                }
                Err(e) => app.show_toast_tone(format!("切换 Hooks 失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Settings & Developer Inspector actions
    // -----------------------------------------------------------------------
    pub fn run_sync_all(&mut self, cx: &mut Context<Self>) {
        if self.is_syncing {
            return;
        }
        self.is_syncing = true;
        cx.notify();

        let home = self.home.clone();
        let roots = self.adapter_roots.clone();
        let cfg = self.snapshot.config.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    sync_all(&db, &roots, &cfg)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_syncing = false;
                match res {
                    Ok(rep) => {
                        if rep.paused {
                            app.show_toast_tone("当前处于隐私暂停模式，已跳过采集", ToastTone::Warn, cx);
                        } else {
                            app.show_toast_tone(
                                format!(
                                    "增量同步完成（新增 {} 条，跳过 {} 条重复）",
                                    rep.total_inserted, rep.total_ignored
                                ),
                                ToastTone::Ok,
                                cx,
                            );
                        }
                        app.reload_snapshot(cx);
                        app.schedule_auto_organize_check(20, cx);
                    }
                    Err(e) => app.show_toast_tone(format!("同步失败：{e}"), ToastTone::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn rescan_single_source(&mut self, src: String, cx: &mut Context<Self>) {
        if self.syncing_source.is_some() || self.is_syncing {
            return;
        }
        let Some(kind) = SourceKind::parse(&src) else {
            return;
        };
        self.syncing_source = Some(src.clone());
        cx.notify();
        let home = self.home.clone();
        let roots = self.adapter_roots.clone();
        let cfg = self.snapshot.config.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    sync_source(&db, &roots, kind, &cfg)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.syncing_source = None;
                match res {
                    Ok(st) => {
                        app.show_toast_tone(
                            format!(
                                "{} 重扫完成（新增 {} 条）",
                                crate::theme::agent_short_name(&src),
                                st.events_inserted
                            ),
                            ToastTone::Ok,
                            cx,
                        );
                        app.reload_snapshot(cx);
                    }
                    Err(e) => app.show_toast_tone(format!("重扫失败：{e}"), ToastTone::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_uninstall_confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.snapshot.uninstall_plan.clone();
        let purge = self.uninstall_purge_data;
        overlays::open_uninstall_confirm_modal(cx.entity().clone(), plan, purge, window, cx);
    }

    pub fn request_settings_scroll_bottom(&mut self) {
        self.pending_settings_scroll_frames = 3;
        self.settings_scroll_handle.scroll_to_bottom();
    }

    pub fn run_clean_uninstall(&mut self, cx: &mut Context<Self>) {
        if self.is_uninstalling {
            return;
        }
        self.is_uninstalling = true;
        cx.notify();

        let home = self.home.clone();
        let hp = self.home_paths.clone();
        let opts = UninstallOptions {
            remove_agent_integrations: true,
            remove_cli_links: true,
            disable_watch: true,
            purge_data_dir: self.uninstall_purge_data,
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { execute_uninstall(&home, &hp, &opts) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_uninstalling = false;
                match res {
                    Ok(report) => {
                        if report.watch_disabled {
                            app._watcher = None;
                            app.snapshot.config.watch_enabled = false;
                        }
                        app.uninstall_purge_data = false;

                        #[cfg(target_os = "macos")]
                        let platform_hint =
                            "若不再使用桌面端，可将 /Applications 中的 Memory Recall.app 拖入废纸篓。";
                        #[cfg(target_os = "windows")]
                        let platform_hint =
                            "若不再使用桌面端，请运行安装目录下的 Uninstall.exe 或在系统“应用”中卸载。";
                        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                        let platform_hint = "若不再使用桌面端，请移除对应的可执行文件或安装包。";

                        let data_note = if report.data_purged {
                            "本地数据目录已删除。"
                        } else {
                            "本地数据库、备份与各 Agent 原始历史已保留。"
                        };
                        let warn_note = if report.warnings.is_empty() {
                            String::new()
                        } else {
                            format!("（另有 {} 项提醒）", report.warnings.len())
                        };
                        let summary = format!(
                            "已清理 {} 个 Agent、{} 个 CLI 入口{warn_note}。{data_note}{platform_hint}",
                            report.agents_cleaned.len(),
                            report.cli_links_removed.len(),
                        );
                        app.uninstall_completed_hint = Some(summary.clone());
                        app.show_toast_tone(
                            if report.warnings.is_empty() {
                                format!("卸载清理完成。{data_note}")
                            } else {
                                summary
                            },
                            if report.warnings.is_empty() {
                                ToastTone::Ok
                            } else {
                                ToastTone::Warn
                            },
                            cx,
                        );
                        if report.data_purged {
                            // Never call reload_snapshot after purge — open_home would recreate the DB!
                            app.snapshot.uninstall_plan =
                                inspect_uninstall_plan(&app.home, &app.home_paths).ok();
                            app.snapshot.config.watch_enabled = false;
                            app.snapshot.overview.db_size_bytes = 0;
                        } else {
                            app.reload_snapshot(cx);
                            app.refresh_uninstall_plan(cx);
                        }
                    }
                    Err(e) => {
                        app.show_toast_tone(format!("卸载失败：{e}"), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_watch_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.watch_enabled = enabled;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存配置失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self._watcher = if enabled && !cfg.privacy_paused {
            start_watcher_safe(&self.adapter_roots)
        } else {
            None
        };
        self.snapshot.config = cfg;
        self.refresh_uninstall_plan(cx);
        self.show_toast(
            if enabled {
                "已开启实时文件监听"
            } else {
                "已关闭实时文件监听"
            },
            cx,
        );
        cx.notify();
    }

    pub fn set_privacy_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.privacy_paused = paused;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存配置失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self._watcher = if !paused && cfg.watch_enabled {
            start_watcher_safe(&self.adapter_roots)
        } else {
            None
        };
        self.snapshot.config = cfg;
        self.show_toast_tone(
            if paused {
                "已进入隐私暂停模式，停止本地采集"
            } else {
                "已恢复本地采集"
            },
            if paused { ToastTone::Warn } else { ToastTone::Ok },
            cx,
        );
        cx.notify();
    }

    pub fn import_custom_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.custom_source_name_input.read(cx).value().trim().to_string();
        let path_str = self.custom_source_path_input.read(cx).value().trim().to_string();
        if path_str.is_empty() {
            self.show_toast_tone("请输入要导入的文件或目录路径", ToastTone::Warn, cx);
            return;
        }
        let label = if name.is_empty() {
            "custom".to_string()
        } else {
            name
        };
        let home = self.home.clone();
        self.custom_source_path_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    let path = PathBuf::from(&path_str);
                    db.register_source(&label, &path_str, "jsonl")?;
                    import_generic_file(&db, &path, &label)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok((inserted, _ignored)) => {
                    app.show_toast_tone(
                        format!("已导入自定义来源（新增 {inserted} 条）"),
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("导入失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn remove_custom_source(&mut self, id: String, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    db.remove_registered_source(&id)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast("已移除自定义来源登记", cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("移除失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn create_db_backup(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    db.backup_database(&home.backups_dir(), "manual-snapshot")
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(path) => app.show_toast_tone(
                    format!("快照备份已保存：{}", path.file_name().and_then(|s| s.to_str()).unwrap_or("backup.db")),
                    ToastTone::Ok,
                    cx,
                ),
                Err(e) => app.show_toast_tone(format!("备份失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn export_json_snapshot(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    let ts = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
                    let out = home.exports_dir().join(format!("memory-snapshot-{ts}.json"));
                    let n = db.export_snapshot_json(&out)?;
                    Ok::<_, memory_core::MemoryError>((out, n))
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok((out, n)) => app.show_toast_tone(
                    format!(
                        "已导出 {n} 段非私密对话至 {}",
                        out.file_name().and_then(|s| s.to_str()).unwrap_or("snapshot.json")
                    ),
                    ToastTone::Ok,
                    cx,
                ),
                Err(e) => app.show_toast_tone(format!("导出失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn run_readonly_sql(&mut self, cx: &mut Context<Self>) {
        let sql = self.sql_query_input.read(cx).value().to_string();
        let db_path = self.home.db_path();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    execute_readonly_sql(&db_path, &sql, Some(200), Some(Duration::from_secs(5)))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(r) => {
                        app.sql_result = Some(r);
                        app.sql_error = None;
                    }
                    Err(e) => {
                        app.sql_error = Some(e.to_string());
                        app.sql_result = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_sql_write_rejection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sql_query_input.update(cx, |s, cx| {
            s.set_value("DELETE FROM events WHERE id = 1;", window, cx);
        });
        self.run_readonly_sql(cx);
    }

    pub fn restore_sample_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sql_query_input.update(cx, |s, cx| {
            s.set_value(DEFAULT_SQL_QUERY, window, cx);
        });
        self.run_readonly_sql(cx);
    }

    // -----------------------------------------------------------------------
    // Command Palette & Toast helpers
    // -----------------------------------------------------------------------
    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_picker_open = false;
        self.palette_open = true;
        self.palette_open_gen += 1;
        self.palette_selected = 0;
        self.palette_input.update(cx, |s, cx| {
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub fn open_project_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = false;
        self.project_picker_open = true;
        self.project_picker_gen += 1;
        self.project_picker_query.clear();
        self.project_picker_selected = 0;
        self.project_picker_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub fn toggle_pin_project(&mut self, name: String, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        let pinned = if let Some(pos) = cfg.pinned_projects.iter().position(|p| p == &name) {
            cfg.pinned_projects.remove(pos);
            false
        } else {
            cfg.hidden_projects.retain(|p| p != &name);
            cfg.pinned_projects.push(name.clone());
            true
        };
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存置顶状态失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.show_toast(
            if pinned {
                format!("已置顶 {name}")
            } else {
                format!("已取消置顶 {name}")
            },
            cx,
        );
    }

    pub fn toggle_hide_project(&mut self, name: String, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        let hidden = if let Some(pos) = cfg.hidden_projects.iter().position(|p| p == &name) {
            cfg.hidden_projects.remove(pos);
            false
        } else {
            cfg.pinned_projects.retain(|p| p != &name);
            cfg.hidden_projects.push(name.clone());
            true
        };
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存隐藏状态失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.show_toast(
            if hidden {
                format!("已隐藏 {name}")
            } else {
                format!("已恢复显示 {name}")
            },
            cx,
        );
    }

    pub fn add_custom_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.add_project_path_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            self.show_toast_tone("请输入本地项目目录路径", ToastTone::Warn, cx);
            return;
        }
        let (name, canon_path, _) = canonical_project_from_path(&raw);
        let mut cfg = self.snapshot.config.clone();
        if !cfg.custom_projects.iter().any(|c| c.name == name) {
            cfg.custom_projects.push(CustomProjectConfig {
                name: name.clone(),
                path: if canon_path.is_empty() {
                    raw.clone()
                } else {
                    canon_path
                },
            });
        }
        cfg.hidden_projects.retain(|p| p != &name);
        if !cfg.pinned_projects.iter().any(|p| p == &name) {
            cfg.pinned_projects.push(name.clone());
        }
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("添加项目失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.add_project_path_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.open_project(name.clone(), ProjectTab::Context, cx);
        self.show_toast_tone(format!("已添加并置顶项目 {name}"), ToastTone::Ok, cx);
    }

    // -----------------------------------------------------------------------
    // Embedded auto-organize scheduler (heartbeat, background tick, rollback)
    // -----------------------------------------------------------------------
    /// Persist an `auto_organize` config mutation (auto-saved from the Settings card).
    pub fn save_auto_organize_config(
        &mut self,
        f: impl FnOnce(&mut AutoOrganizeConfig),
        cx: &mut Context<Self>,
    ) {
        let mut cfg = self.snapshot.config.clone();
        f(&mut cfg.auto_organize);
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存配置失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        cx.notify();
    }

    pub fn set_route_scrub_hour(&mut self, hour: Option<usize>, cx: &mut Context<Self>) {
        self.route_scrub_hour = hour;
        self.route_focus_event_id = hour.and_then(|idx| {
            self.snapshot
                .cache_telemetry
                .hourly_24h
                .get(idx)
                .and_then(|b| b.latest_event_id)
        });
        cx.notify();
    }

    pub fn set_theme_preference(
        &mut self,
        pref: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut cfg = self.snapshot.config.clone();
        cfg.ui.theme = pref.as_config_str().to_string();
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存外观设置失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        let win_appearance = match pref {
            ThemePreference::System => None,
            ThemePreference::Light => Some(WindowAppearance::Light),
            ThemePreference::Dark => Some(WindowAppearance::Dark),
        };
        cx.set_window_appearance(win_appearance);
        let dark = resolve_is_dark(pref, window.appearance());
        apply_mica_quiet_theme(dark, cx);
        if let Some(ctrl) = cx.try_global::<crate::tray::TrayAppController>() {
            let mut st = ctrl.theme_override.borrow_mut();
            *st = match pref {
                ThemePreference::System => None,
                other => Some(other),
            };
        }
        cx.refresh_windows();
        cx.notify();
    }

    pub fn set_minimize_to_tray(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.ui.minimize_to_tray = enabled;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(format!("保存托盘设置失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        let stay_resident = enabled && !self.is_demo_mode;
        cx.set_quit_mode(if stay_resident {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        });
        if let Some(ctrl) = cx.try_global::<crate::tray::TrayAppController>() {
            ctrl.minimize_to_tray.set(enabled);
        }
        cx.notify();
    }

    pub fn set_auto_organize_mode(&mut self, mode: AutoOrganizeMode, cx: &mut Context<Self>) {
        if self.snapshot.config.auto_organize.mode == mode {
            return;
        }
        self.save_auto_organize_config(|c| c.mode = mode, cx);
        // Refresh candidate badges (pure read — never spawns a CLI agent).
        self.reload_snapshot(cx);
        self.schedule_auto_organize_check(3, cx);
    }

    pub fn set_auto_model(
        &mut self,
        model: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = model.clone().unwrap_or_default();
        self.auto_model_input.update(cx, |s, cx| {
            s.set_value(shown, window, cx);
        });
        if self.snapshot.config.auto_organize.model != model {
            self.save_auto_organize_config(|c| c.model = model, cx);
        }
    }

    pub fn resume_auto_organize(&mut self, cx: &mut Context<Self>) {
        self.save_auto_organize_config(|c| c.paused_reason = None, cx);
        self.show_toast_tone("已恢复自动整理", ToastTone::Ok, cx);
        self.schedule_auto_organize_check(5, cx);
    }

    pub fn dismiss_auto_run_strip(&mut self, run_id: String, cx: &mut Context<Self>) {
        self.dismissed_auto_runs.insert(run_id);
        cx.notify();
    }

    /// Debounced one-shot heartbeat (used after startup, sync settle, and config changes).
    pub fn schedule_auto_organize_check(&mut self, delay_secs: u64, cx: &mut Context<Self>) {
        if self.is_demo_mode {
            return;
        }
        self.auto_check_gen += 1;
        let gen = self.auto_check_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(delay_secs))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.auto_check_gen == gen {
                    app.run_auto_organize_heartbeat(cx);
                }
            });
        })
        .detach();
    }

    /// ~20s after startup, then every 5 minutes. No-op in demo mode.
    fn start_auto_organize_heartbeat(&mut self, cx: &mut Context<Self>) {
        if self.is_demo_mode {
            return;
        }
        self.schedule_auto_organize_check(20, cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(300))
                .await;
            if this
                .update(cx, |app, cx| app.run_auto_organize_heartbeat(cx))
                .is_err()
            {
                break;
            }
        })
        .detach();
    }

    /// Lightweight check: refresh candidate badges (0 tokens); in `Auto` mode, spawn at most
    /// one background tick when an eligible project exists and nothing else is running.
    pub fn run_auto_organize_heartbeat(&mut self, cx: &mut Context<Self>) {
        if self.is_demo_mode || self.snapshot.config.privacy_paused {
            return;
        }
        let cfg = self.snapshot.config.clone();
        if cfg.auto_organize.mode == AutoOrganizeMode::Off {
            if !self.snapshot.auto_organize_candidates.is_empty() {
                self.snapshot.auto_organize_candidates.clear();
                cx.notify();
            }
            return;
        }
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    let (_, now) = now_iso_and_epoch();
                    let cands = evaluate_auto_organize_candidates(&db, &cfg, now)?;
                    let usage = get_daily_organize_usage(&db, &cfg.auto_organize, now)?;
                    Ok::<_, memory_core::MemoryError>((cands, usage))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let Ok((cands, usage)) = res else {
                    return;
                };
                let has_eligible = cands.iter().any(|c| c.eligible);
                let within_budget = usage.runs_today < usage.runs_limit
                    && usage.input_tokens_today < usage.tokens_limit;
                app.snapshot.auto_organize_candidates = cands;
                app.snapshot.daily_organize_usage = usage;
                cx.notify();
                let c = &app.snapshot.config;
                if c.auto_organize.mode == AutoOrganizeMode::Auto
                    && c.auto_organize.paused_reason.is_none()
                    && !c.privacy_paused
                    && has_eligible
                    && within_budget
                    && app.auto_cancel.is_none()
                    && app.organize_phase != OrganizeModalPhase::Running
                {
                    app.spawn_auto_organize_tick(false, cx);
                }
            });
        })
        .detach();
    }

    /// Run one `run_auto_organize_tick` on a plain `std::thread`. `trial = true` is the explicit
    /// `立即检查并试跑一次` button. NEVER spawns a CLI in demo mode or while privacy-paused.
    pub fn spawn_auto_organize_tick(&mut self, trial: bool, cx: &mut Context<Self>) {
        if self.auto_cancel.is_some() || self.organize_phase == OrganizeModalPhase::Running {
            if trial {
                self.show_toast("已有整理任务在运行，请稍候", cx);
            }
            return;
        }
        if self.is_demo_mode {
            if trial {
                self.show_toast(
                    "演示模式：不会调用真实 CLI Agent，下方记录为示例数据",
                    cx,
                );
            }
            return;
        }
        if self.snapshot.config.privacy_paused {
            if trial {
                self.show_toast_tone("隐私暂停中，已跳过后台整理", ToastTone::Warn, cx);
            }
            return;
        }

        let orig_mode = self.snapshot.config.auto_organize.mode;
        let mut cfg = self.snapshot.config.clone();
        if trial {
            cfg.auto_organize.mode = AutoOrganizeMode::Auto;
        }
        let project_label = self
            .snapshot
            .auto_organize_candidates
            .iter()
            .find(|c| c.eligible)
            .map(|c| c.project.clone())
            .unwrap_or_else(|| "待选项目".to_string());

        let cancel = Arc::new(AtomicBool::new(false));
        self.auto_cancel = Some(cancel.clone());
        self.auto_running_project = Some(project_label);
        cx.notify();

        let (tx, rx) = mpsc::channel::<Result<AutoOrganizeTickReport, String>>();
        let home = self.home.clone();
        std::thread::spawn(move || {
            let res = MemoryDb::open_home(&home)
                .and_then(|db| run_auto_organize_tick(&db, &home, &cfg, cancel, |_| {}));
            if trial && orig_mode != AutoOrganizeMode::Auto {
                // The trial temporarily forces `Auto`; never persist that override.
                if let Ok(mut disk) = home.load_config() {
                    if disk.auto_organize.mode != orig_mode {
                        disk.auto_organize.mode = orig_mode;
                        let _ = home.save_config(&disk);
                    }
                }
            }
            let _ = tx.send(res.map_err(|e| e.to_string()));
        });

        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let msg = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("后台整理线程异常退出".to_string()))
                }
            };
            if let Some(res) = msg {
                let _ = this.update(cx, |app, cx| app.finish_auto_organize_tick(res, trial, cx));
                break;
            }
            if this.update(cx, |_, _| ()).is_err() {
                break;
            }
        })
        .detach();
    }

    fn finish_auto_organize_tick(
        &mut self,
        res: Result<AutoOrganizeTickReport, String>,
        trial: bool,
        cx: &mut Context<Self>,
    ) {
        self.auto_cancel = None;
        self.auto_running_project = None;
        match res {
            Err(e) => {
                self.show_toast_tone(format!("后台整理失败：{e}"), ToastTone::Warn, cx);
            }
            Ok(report) => {
                if let Some(ref reason) = report.quota_paused {
                    if self.snapshot.config.auto_organize.paused_reason.is_none() {
                        let r = reason.clone();
                        self.save_auto_organize_config(|c| c.paused_reason = Some(r), cx);
                    }
                }
                if let Some(ref run) = report.executed_run {
                    let name = run.project.clone();
                    match run.status.as_str() {
                        "ok" => {
                            self.show_toast_tone(
                                format!("后台整理完成 · {name}：{}", organize_run_summary(run)),
                                ToastTone::Ok,
                                cx,
                            );
                            if run.brief_updated
                                && name == self.active_project
                                && !self.brief_editing
                            {
                                self.brief_synced_project.clear();
                            }
                        }
                        "noop" => self.show_toast(
                            format!("后台整理完成 · {name}：没有需要更新的内容"),
                            cx,
                        ),
                        "cancelled" => self.show_toast("已取消后台整理，现有记忆未被覆盖", cx),
                        "quota_paused" => self.show_toast_tone(
                            "额度或登录异常，已暂停自动整理，可在设置中恢复",
                            ToastTone::Warn,
                            cx,
                        ),
                        _ => self.show_toast_tone(
                            format!("后台整理未完成 · {name}"),
                            ToastTone::Warn,
                            cx,
                        ),
                    }
                } else if trial {
                    let msg = report
                        .skipped_reason
                        .as_deref()
                        .map(humanize_auto_skip_reason)
                        .unwrap_or_else(|| "暂无需要整理的内容".to_string());
                    self.show_toast(msg, cx);
                }
            }
        }
        self.reload_snapshot(cx);
        cx.notify();
    }

    pub fn cancel_auto_organize(&mut self, cx: &mut Context<Self>) {
        if let Some(ref flag) = self.auto_cancel {
            flag.store(true, Ordering::SeqCst);
            self.show_toast("正在取消后台整理…", cx);
        }
    }

    /// One-click rollback of the L0 brief written by an organize run.
    pub fn rollback_auto_run_brief(
        &mut self,
        run_id: String,
        project: String,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let rid = run_id.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    rollback_organize_run_brief(&db, &rid)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(prev) => {
                    app.rolled_back_runs.insert(run_id);
                    if project == app.active_project {
                        app.pending_brief_text = Some(prev.unwrap_or_default());
                        app.brief_synced_project = app.active_project.clone();
                    }
                    app.show_toast_tone("已撤回简报，恢复为整理前版本", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("撤回失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    fn save_organize_prefs(&mut self) {
        let mut cfg = self.snapshot.config.clone();
        cfg.organize = OrganizePreferences {
            agent_id: self.organize_req.agent_id.clone(),
            model: self.organize_req.model.clone(),
            effort: self.organize_req.effort.clone(),
            days: self.organize_req.days.unwrap_or(0),
            max_sessions: self.organize_req.max_sessions,
            token_cap: self.organize_req.token_cap,
            write_mode: self.organize_req.write_mode,
            generate_brief: self.organize_req.generate_brief,
            extract_memories: self.organize_req.extract_memories,
            check_obsolete: self.organize_req.check_obsolete,
            include_native_memories: self.organize_req.include_native_memories,
        };
        if self.home.save_config(&cfg).is_ok() {
            self.snapshot.config = cfg;
        }
    }

    pub fn open_organize_modal(
        &mut self,
        force_include_native: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        self.project_picker_open = false;
        self.organize_req.project_key = self.active_project.clone();
        if force_include_native {
            self.organize_req.include_native_memories = true;
        }
        if !self
            .snapshot
            .cli_agents
            .iter()
            .any(|a| a.id == self.organize_req.agent_id && a.available)
        {
            if let Some(first_avail) = self.snapshot.cli_agents.iter().find(|a| a.available) {
                self.organize_req.agent_id = first_avail.id.clone();
                self.organize_req.effort = Some(first_avail.default_effort.clone());
            }
        }
        let model_display = self
            .organize_req
            .model
            .clone()
            .filter(|m| m != "default")
            .unwrap_or_default();
        self.organize_model_input.update(cx, |s, cx| {
            s.set_value(model_display, window, cx);
        });
        self.organize_open = true;
        self.organize_open_gen += 1;
        self.organize_phase = OrganizeModalPhase::Config;
        self.organize_error = None;
        self.organize_result = None;
        self.organize_progress = None;
        self.refresh_organize_preview(cx);
        cx.notify();
    }

    pub fn close_organize_modal(&mut self, cx: &mut Context<Self>) {
        if self.organize_phase == OrganizeModalPhase::Running {
            return;
        }
        self.organize_open = false;
        self.organize_error = None;
        cx.notify();
    }

    pub fn select_organize_agent(
        &mut self,
        agent_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ag) = self.snapshot.cli_agents.iter().find(|a| a.id == agent_id) {
            if !ag.available {
                return;
            }
            self.organize_req.agent_id = ag.id.clone();
            self.organize_req.model = None;
            self.organize_req.effort = if ag.supports_effort {
                Some(ag.default_effort.clone())
            } else {
                None
            };
        }
        self.organize_model_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.save_organize_prefs();
        cx.notify();
    }

    pub fn set_organize_model(
        &mut self,
        model: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_default = model.trim().is_empty() || model == "default";
        self.organize_req.model = if is_default { None } else { Some(model.clone()) };
        self.organize_model_input.update(cx, |s, cx| {
            s.set_value(if is_default { "" } else { &model }, window, cx);
        });
        self.save_organize_prefs();
        cx.notify();
    }

    pub fn set_organize_effort(&mut self, effort: Option<String>, cx: &mut Context<Self>) {
        self.organize_req.effort = effort;
        self.save_organize_prefs();
        cx.notify();
    }

    pub fn set_organize_days(&mut self, days: Option<u32>, cx: &mut Context<Self>) {
        self.organize_req.days = days;
        self.save_organize_prefs();
        self.refresh_organize_preview(cx);
    }

    pub fn set_organize_max_sessions(&mut self, n: usize, cx: &mut Context<Self>) {
        self.organize_req.max_sessions = n;
        self.save_organize_prefs();
        self.refresh_organize_preview(cx);
    }

    pub fn set_organize_token_cap(&mut self, cap: usize, cx: &mut Context<Self>) {
        self.organize_req.token_cap = cap;
        self.save_organize_prefs();
        self.refresh_organize_preview(cx);
    }

    pub fn clear_organize_sources(&mut self, cx: &mut Context<Self>) {
        self.organize_req.sources.clear();
        self.refresh_organize_preview(cx);
    }

    pub fn toggle_organize_source(&mut self, src: String, cx: &mut Context<Self>) {
        if let Some(pos) = self.organize_req.sources.iter().position(|s| s == &src) {
            self.organize_req.sources.remove(pos);
        } else {
            self.organize_req.sources.push(src);
        }
        self.refresh_organize_preview(cx);
    }

    pub fn set_organize_flag(&mut self, key: &'static str, val: bool, cx: &mut Context<Self>) {
        match key {
            "native" => self.organize_req.include_native_memories = val,
            "brief" => self.organize_req.generate_brief = val,
            "cards" => self.organize_req.extract_memories = val,
            "obsolete" => self.organize_req.check_obsolete = val,
            _ => {}
        }
        self.save_organize_prefs();
        self.refresh_organize_preview(cx);
    }

    pub fn set_organize_write_mode(&mut self, mode: OrganizeWriteMode, cx: &mut Context<Self>) {
        self.organize_req.write_mode = mode;
        self.save_organize_prefs();
        cx.notify();
    }

    pub fn refresh_organize_preview(&mut self, cx: &mut Context<Self>) {
        if self.active_project.trim().is_empty() {
            return;
        }
        self.organize_req.project_key = self.active_project.clone();
        self.organize_preview_loading = true;
        cx.notify();

        let home = self.home.clone();
        let req = self.organize_req.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    preview_organize_scope(&db, &req)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.organize_preview_loading = false;
                match res {
                    Ok(prev) => {
                        app.organize_preview = Some(prev);
                        app.organize_error = None;
                    }
                    Err(e) => {
                        app.organize_error = Some(format!("计算整理范围失败：{e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_organize(&mut self, cx: &mut Context<Self>) {
        if self.organize_phase == OrganizeModalPhase::Running {
            return;
        }
        self.organize_req.project_key = self.active_project.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.organize_cancel = Some(cancel.clone());
        self.organize_error = None;
        self.organize_result = None;
        self.organize_phase = OrganizeModalPhase::Running;
        self.organize_progress = Some(OrganizeProgress {
            stage: OrganizeStage::Preparing,
            percent: 5,
            elapsed_ms: 0,
            message: "正在准备脱敏会话摘要与原生记忆…".to_string(),
        });
        cx.notify();

        enum OrgEvent {
            Progress(OrganizeProgress),
            Done(memory_core::Result<OrganizeResult>),
        }
        let (tx, rx) = mpsc::channel::<OrgEvent>();
        let home = self.home.clone();
        let req = self.organize_req.clone();
        let cancel_bg = cancel.clone();

        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = MemoryDb::open_home(&home).and_then(|db| {
                run_agent_organize(&db, &req, cancel_bg, move |prog| {
                    let _ = tx_prog.send(OrgEvent::Progress(prog));
                })
            });
            let _ = tx.send(OrgEvent::Done(res));
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let mut done: Option<memory_core::Result<OrganizeResult>> = None;
                let mut latest_prog: Option<OrganizeProgress> = None;
                while let Ok(ev) = rx.try_recv() {
                    match ev {
                        OrgEvent::Progress(p) => latest_prog = Some(p),
                        OrgEvent::Done(r) => done = Some(r),
                    }
                }
                let stop = this
                    .update(cx, |app, cx| {
                        if let Some(p) = latest_prog {
                            app.organize_progress = Some(p);
                            cx.notify();
                        }
                        if let Some(res) = done {
                            let was_cancelled = cancel.load(Ordering::SeqCst);
                            app.organize_cancel = None;
                            match res {
                                Ok(r) => {
                                    app.organize_result = Some(r);
                                    app.organize_phase = OrganizeModalPhase::Result;
                                    app.reload_snapshot(cx);
                                }
                                Err(e) => {
                                    app.organize_phase = OrganizeModalPhase::Config;
                                    let msg = e.to_string();
                                    if was_cancelled
                                        || msg.to_ascii_lowercase().contains("cancel")
                                    {
                                        app.show_toast_tone(
                                            "已停止 AI 整理，现有记忆未被覆盖",
                                            ToastTone::Info,
                                            cx,
                                        );
                                    } else {
                                        app.organize_error = Some(format!("AI 整理失败：{msg}"));
                                    }
                                }
                            }
                            cx.notify();
                            return true;
                        }
                        false
                    })
                    .unwrap_or(true);
                if stop {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn cancel_organize(&mut self, cx: &mut Context<Self>) {
        if let Some(ref flag) = self.organize_cancel {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(ref mut prog) = self.organize_progress {
            prog.message = "正在停止 Agent 进程…".to_string();
        }
        cx.notify();
    }

    pub fn apply_proposed_brief(&mut self, brief: String, cx: &mut Context<Self>) {
        let proj = self.active_project.clone();
        let home = self.home.clone();
        let agent = self.organize_req.agent_id.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    write_l0(&db, &proj, &brief, Some(&agent))
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(saved) => {
                    if let Some(ref mut r) = app.organize_result {
                        r.brief_applied = true;
                    }
                    app.pending_brief_text = Some(saved.body);
                    app.brief_synced_project = app.active_project.clone();
                    app.show_toast_tone("已采纳为项目简报", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                    cx.notify();
                }
                Err(e) => app.show_toast_tone(format!("采纳简报失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn adopt_native_memory_action(
        &mut self,
        native_id: String,
        auto_load: bool,
        is_global: bool,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    adopt_native_memory(&db, &native_id, auto_load)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone(
                        if is_global {
                            "已采纳为全局共享偏好"
                        } else {
                            "已采纳为项目共享记忆"
                        },
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("采纳失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn dismiss_native_memory_action(&mut self, native_id: String, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    dismiss_native_memory(&db, &native_id, true)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => {
                    app.show_toast("已忽略该条原生记忆", cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(format!("忽略失败：{e}"), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn copy_agent_summary_prompt(&mut self, cx: &mut Context<Self>) {
        if self.is_copying_prompt || self.active_project.trim().is_empty() {
            return;
        }
        self.is_copying_prompt = true;
        cx.notify();
        let home = self.home.clone();
        let proj = self.active_project.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    build_agent_summary_prompt(&db, &proj)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_copying_prompt = false;
                match res {
                    Ok(prompt) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(prompt));
                        app.show_toast_tone(
                            "已复制跨 Agent 总结提示词，粘贴给任意 Agent 即可深度汇总并回写",
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    Err(e) => {
                        app.show_toast_tone(format!("生成提示词失败：{e}"), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_selected_project_item(&mut self, cx: &mut Context<Self>) {
        let merged = merge_projects_with_custom(&self.snapshot.projects, &self.snapshot.config);
        let filtered = filter_projects_for_tab(
            &merged,
            &self.snapshot.config,
            self.project_picker_tab,
            &self.project_picker_query,
        );
        if let Some(proj) = filtered.get(self.project_picker_selected.min(filtered.len().saturating_sub(1))) {
            let pid = proj.project.clone();
            if self.active_view == ActiveView::Overview {
                self.focus_overview_project(pid, cx);
            } else {
                self.open_project(pid, self.project_tab, cx);
            }
        }
    }

    pub fn run_palette_action(&mut self, action: PaletteAction, cx: &mut Context<Self>) {
        self.palette_open = false;
        match action {
            PaletteAction::SwitchView(v) => {
                self.set_view(v);
                if v == ActiveView::Connect {
                    self.refresh_connect_preview(cx);
                }
            }
            PaletteAction::OpenTransfer => {
                self.open_transfer_for_active(cx);
                return;
            }
            PaletteAction::OpenProjectTab(t) => {
                self.open_project(self.active_project.clone(), t, cx);
                return;
            }
            PaletteAction::OpenDevInspector => {
                self.set_view(ActiveView::Settings);
                self.dev_inspector_open = true;
                self.dev_tab = DevTab::Sql;
                self.run_readonly_sql(cx);
            }
            PaletteAction::RunSync => {
                self.run_sync_all(cx);
            }
            PaletteAction::OpenSession(sid) => {
                self.set_view(ActiveView::Conversations);
                self.select_session(sid, None, cx);
                return;
            }
        }
        cx.notify();
    }

    fn execute_selected_palette_item(&mut self, cx: &mut Context<Self>) {
        let items = build_palette_items(&self.palette_query, &self.snapshot.sessions);
        if let Some(item) = items.get(self.palette_selected.min(items.len().saturating_sub(1))) {
            let action = item.action.clone();
            self.run_palette_action(action, cx);
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.show_toast_tone(msg, ToastTone::Info, cx);
    }

    pub fn show_toast_tone(
        &mut self,
        msg: impl Into<String>,
        tone: ToastTone,
        cx: &mut Context<Self>,
    ) {
        self.toast_generation += 1;
        let gen = self.toast_generation;
        self.toast = Some(ToastState {
            text: msg.into(),
            tone,
            undo_archive_id: None,
            undo_prev_status: None,
            generation: gen,
        });
        self.schedule_toast_clear(gen, cx);
        cx.notify();
    }

    fn schedule_toast_clear(&self, gen: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2800))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.toast.as_ref().map(|t| t.generation) == Some(gen) {
                    app.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for MemoryRecallApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_settings_scroll_frames > 0 && self.active_view == ActiveView::Settings {
            self.pending_settings_scroll_frames -= 1;
            self.settings_scroll_handle.scroll_to_bottom();
            let more = self.pending_settings_scroll_frames > 0;
            let handle = self.settings_scroll_handle.clone();
            window.defer(cx, move |window, cx| {
                handle.scroll_to_bottom();
                if more {
                    window.refresh();
                }
                let _ = cx;
            });
        }

        if self.uninstall_plan_stale && self.active_view == ActiveView::Settings {
            self.uninstall_plan_stale = false;
            self.refresh_uninstall_plan(cx);
        }

        if self.pending_settings_scroll_auto > 0 && self.active_view == ActiveView::Settings {
            self.pending_settings_scroll_auto -= 1;
            self.settings_scroll_handle.scroll_to_top_of_item(AUTO_CARD_SCROLL_IX);
            let more = self.pending_settings_scroll_auto > 0;
            let handle = self.settings_scroll_handle.clone();
            window.defer(cx, move |window, cx| {
                handle.scroll_to_top_of_item(AUTO_CARD_SCROLL_IX);
                if more {
                    window.refresh();
                }
                let _ = cx;
            });
        }

        if let Some(next_brief) = self.pending_brief_text.take() {
            let brief_input = self.project_brief_input.clone();
            window.defer(cx, move |window, cx| {
                brief_input.update(cx, |s, cx| {
                    s.set_value(next_brief, window, cx);
                });
            });
        }

        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(320.0);
        let vp_h = f32::from(vp.height).max(480.0);
        let compact = vp_w < 1120.0;
        let short = vp_h <= 680.0;

        let busy_label: Option<&'static str> = if self.is_syncing || self.syncing_source.is_some() {
            Some("同步中…")
        } else if self.is_distilling {
            Some("提炼中…")
        } else if self.is_migrating {
            Some("迁移中…")
        } else {
            None
        };

        let breadcrumb = match self.active_view {
            ActiveView::Overview => "实时总览".to_string(),
            ActiveView::Conversations => {
                if self.conv_starred_only {
                    "会话与交接 · 收藏".to_string()
                } else {
                    "会话与交接".to_string()
                }
            }
            ActiveView::Transfer => "跨 Agent 交接".to_string(),
            ActiveView::Project => {
                if self.active_project.is_empty() {
                    "记忆缓存".to_string()
                } else {
                    format!("记忆缓存 · {}", self.active_project)
                }
            }
            ActiveView::Connect => "连接 Agent".to_string(),
            ActiveView::Settings => "设置".to_string(),
        };

        let mut tb_right = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .pr(px(10.));
        if let Some(stage) = busy_label {
            tb_right = tb_right.child(
                h_flex()
                    .items_center()
                    .gap(px(5.))
                    .h(px(22.))
                    .px(px(8.))
                    .rounded_full()
                    .bg(rgb(pal().indigo_soft))
                    .border_1()
                    .border_color(rgb(pal().indigo_border))
                    .text_color(rgb(pal().indigo_active))
                    .text_size(px(FONT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .child(Spinner::new().xsmall().color(Hsla::from(rgb(pal().indigo_active))))
                    .child(stage),
            );
        }
        tb_right = tb_right.child(
            div()
                .id("tb-cmd-btn")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.))
                .h(px(22.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(rgb(pal().bg_card))
                .border_1()
                .border_color(rgb(pal().border))
                .text_color(rgb(pal().ink_2))
                .text_size(px(FONT_CAPTION))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)).text_color(rgb(pal().ink)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_command_palette(window, cx);
                }))
                .child(Icon::new(IconName::Search).xsmall().text_color(rgb(pal().ink_muted)))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(pal().ink_muted))
                        .child(PALETTE_SHORTCUT_LABEL),
                ),
        );

        let title_bar = TitleBar::new()
            .window_controls(true)
            .bg(rgba(pal().titlebar_rgba))
            .border_b_1()
            .border_color(rgba(pal().chrome_border_rgba))
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .items_center()
                    .gap(px(8.))
                    .child(brand_mark(20.))
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink_focal))
                            .flex_shrink_0()
                            .child("Memory Recall"),
                    )
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .flex_shrink_0()
                            .child("/"),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_UI_SM))
                            .text_color(rgb(pal().ink_2))
                            .child(breadcrumb),
                    ),
            )
            .child(tb_right);

        let main_view: AnyElement = match self.active_view {
            ActiveView::Overview => {
                overview::render_overview_view(self, compact, cx).into_any_element()
            }
            ActiveView::Conversations => {
                conversations::render_conversations_view(self, compact, short, cx).into_any_element()
            }
            ActiveView::Transfer => {
                transfer::render_transfer_view(self, compact, cx).into_any_element()
            }
            ActiveView::Project => {
                project::render_project_view(self, compact, cx).into_any_element()
            }
            ActiveView::Connect => {
                connect::render_connect_view(self, compact, cx).into_any_element()
            }
            ActiveView::Settings => {
                settings::render_settings_view(self, compact, cx).into_any_element()
            }
        };

        let animated_main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .pr(px(8.))
            .py(px(6.))
            .child(
                div()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(px(12.))
                    .bg(rgb(pal().bg_inset))
                    .border_1()
                    .border_color(rgb(pal().border_inset))
                    .child(main_view),
            )
            .with_animation(
                SharedString::from(format!("view-enter-{}", self.view_transition_gen)),
                Animation::new(Duration::from_millis(150)).with_easing(ease_out_expo),
                |el, delta| el.opacity(0.68 + 0.32 * delta),
            );

        let mut shell = v_flex()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(title_bar);

        if busy_label.is_some() {
            let beam_w = (vp_w * 0.28).clamp(160.0, 380.0);
            shell = shell.child(
                div()
                    .w_full()
                    .h(px(2.))
                    .flex_shrink_0()
                    .bg(rgb(pal().indigo_soft))
                    .overflow_hidden()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .h_full()
                            .w(px(beam_w))
                            .rounded_full()
                            .bg(rgb(pal().indigo))
                            .with_animation(
                                "global-progress-beam",
                                Animation::new(Duration::from_millis(1150))
                                    .repeat()
                                    .with_easing(ease_in_out),
                                move |el, delta| {
                                    let x = -beam_w + (vp_w + beam_w) * delta;
                                    el.left(px(x))
                                },
                            ),
                    ),
            );
        }

        shell = shell
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(sidebar::render_sidebar(self, compact, cx))
                    .child(animated_main),
            )
            .child(sidebar::render_status_bar(self, cx));

        let mut root = div()
            .id("memory-recall-root")
            .key_context("MemoryRecall")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgba(pal().chrome_rgba))
            .text_color(rgb(pal().ink))
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &TogglePalette, window, cx| {
                if this.palette_open {
                    this.palette_open = false;
                    cx.notify();
                } else {
                    this.open_command_palette(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ClosePalette, _, cx| {
                if this.organize_open && this.organize_phase != OrganizeModalPhase::Running {
                    this.organize_open = false;
                    cx.notify();
                } else if this.palette_open {
                    this.palette_open = false;
                    cx.notify();
                } else if this.project_picker_open {
                    this.project_picker_open = false;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| {
                if this.palette_open {
                    this.palette_selected = this.palette_selected.saturating_sub(1);
                    cx.notify();
                } else if this.project_picker_open {
                    this.project_picker_selected = this.project_picker_selected.saturating_sub(1);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| {
                if this.palette_open {
                    let count = build_palette_items(&this.palette_query, &this.snapshot.sessions).len();
                    if count > 0 {
                        this.palette_selected = (this.palette_selected + 1).min(count - 1);
                    }
                    cx.notify();
                } else if this.project_picker_open {
                    let merged = merge_projects_with_custom(&this.snapshot.projects, &this.snapshot.config);
                    let count = filter_projects_for_tab(
                        &merged,
                        &this.snapshot.config,
                        this.project_picker_tab,
                        &this.project_picker_query,
                    )
                    .len();
                    if count > 0 {
                        this.project_picker_selected = (this.project_picker_selected + 1).min(count - 1);
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &PaletteEnter, _, cx| {
                if this.palette_open {
                    this.execute_selected_palette_item(cx);
                } else if this.project_picker_open {
                    this.execute_selected_project_item(cx);
                }
            }))
            .child(shell);

        if self.palette_open {
            root = root.child(overlays::render_command_palette(self, cx));
        }

        if self.project_picker_open {
            root = root.child(overlays::render_project_picker(self, cx));
        }

        if self.organize_open {
            root = root.child(organize::render_organize_modal(self, vp_h, cx));
        }

        if let Some(toast_el) = overlays::render_toast(self, cx) {
            root = root.child(toast_el);
        }

        root
    }
}

fn start_watcher_safe(roots: &AdapterRoots) -> Option<MemoryWatcher> {
    let dirs = roots.watch_dirs();
    if dirs.is_empty() {
        return None;
    }
    MemoryWatcher::start(dirs, Duration::from_millis(800), |_| {}).ok()
}

fn load_snapshot_blocking(
    home: &MemoryHome,
    home_paths: &HomePaths,
    search_query: Option<String>,
    starred_only: bool,
    source_filter: Option<String>,
    active_session_id: Option<String>,
    active_project: Option<String>,
) -> anyhow::Result<Snapshot> {
    let config = home.load_config().unwrap_or_default();
    let db = MemoryDb::open_home(home)?;
    let overview = db.overview_stats()?;
    let projects = db.list_projects()?;
    let sources = db.list_sources()?;

    let all_sessions = db.list_sessions(&SessionFilter {
        include_private: true,
        limit: Some(500),
        ..Default::default()
    })?;
    let all_sessions_count = all_sessions.len();
    let starred_count = all_sessions.iter().filter(|s| s.is_starred).count();

    let sessions = if let Some(ref q) = search_query {
        let hits = db.search_events(&SearchQuery {
            text: q.clone(),
            source: source_filter.clone(),
            project: None,
            role: None,
            since_epoch: None,
            until_epoch: None,
            include_private: true,
            limit: Some(100),
            sort_by_time: false,
        })?;
        let mut seen = BTreeSet::new();
        let mut matched = Vec::new();
        for h in hits {
            if seen.insert(h.session_id.clone()) {
                if let Some(s) = all_sessions.iter().find(|s| s.session_id == h.session_id) {
                    if !starred_only || s.is_starred {
                        matched.push(s.clone());
                    }
                }
            }
        }
        matched
    } else {
        db.list_sessions(&SessionFilter {
            source: source_filter,
            starred_only,
            include_private: true,
            limit: Some(200),
            ..Default::default()
        })?
    };

    let target_sid = active_session_id
        .filter(|id| all_sessions.iter().any(|s| &s.session_id == id))
        .or_else(|| sessions.first().map(|s| s.session_id.clone()));
    let active_detail = match target_sid {
        Some(ref id) => db.get_session_detail(id, 500)?,
        None => None,
    };

    let proj_name = active_project
        .filter(|p| !p.is_empty())
        .or_else(|| projects.first().map(|p| p.project.clone()))
        .unwrap_or_else(|| "memory-recall".to_string());

    let _ctx = get_project_context(&db, &proj_name, config.ui.context_token_budget)?;
    let all_memories = list_memories(&db, None, None, None, None)?;
    let active_memories = list_memories(&db, Some("project"), Some(&proj_name), None, Some("active"))?;
    let global_prefs = list_memories(&db, Some("global"), None, None, Some("active"))?;
    let review_memories: Vec<_> = all_memories
        .iter()
        .filter(|m| matches!(m.status.as_str(), "pending" | "conflict" | "stale"))
        .cloned()
        .collect();

    // Gather non-private turns across sessions in active project for Project Relay Workbench
    let mut project_events = Vec::new();
    for sess in all_sessions
        .iter()
        .filter(|s| s.project == proj_name && !s.is_private)
    {
        if let Some(detail) = db.get_session_detail(&sess.session_id, 50)? {
            for ev in detail.events {
                if matches!(ev.role.as_str(), "user" | "assistant") && !ev.content.trim().is_empty() {
                    project_events.push((sess.clone(), ev));
                }
            }
        }
    }

    let connect_agents = detect_agents(home_paths);
    let registered_sources = db.list_registered_sources()?;
    let mcp_traces = db.list_mcp_traces(50)?;
    let cache_telemetry = db.cache_telemetry_summary(None, 160).unwrap_or_default();
    let active_proj_path = projects
        .iter()
        .find(|p| p.project == proj_name)
        .map(|p| p.project_path.as_str())
        .unwrap_or("");
    let active_project_static_synced = has_static_ai_memory_sync(active_proj_path);
    let schema_tables = memory_core::describe_schema(&home.db_path()).unwrap_or_default();
    // `uninstall_plan` is intentionally NOT inspected here (it can spawn `powershell.exe` on
    // Windows). `apply_snapshot` preserves the cached plan; see `refresh_uninstall_plan`.
    let uninstall_plan: Option<UninstallPlan> = None;

    let (_, now_epoch) = now_iso_and_epoch();
    let auto_organize_candidates = if config.auto_organize.mode == AutoOrganizeMode::Off {
        Vec::new()
    } else {
        evaluate_auto_organize_candidates(&db, &config, now_epoch).unwrap_or_default()
    };
    let recent_organize_runs = list_organize_runs(&db, None, 30).unwrap_or_default();
    let daily_organize_usage = get_daily_organize_usage(&db, &config.auto_organize, now_epoch)
        .unwrap_or_else(|_| zero_usage(&config.auto_organize));

    let all_native_memories =
        list_native_memories(&db, None, None, None, false).unwrap_or_default();
    let (all_native_total, all_native_by_agent, native_projects_top) =
        summarize_native_memories(&all_native_memories);
    let project_native_memories = all_native_memories
        .iter()
        .filter(|n| n.scope == "project" && n.project == proj_name)
        .cloned()
        .collect();
    let global_native_memories = all_native_memories
        .iter()
        .filter(|n| n.scope == "global")
        .cloned()
        .collect();
    let cli_agents = detect_cli_agents();

    Ok(Snapshot {
        config,
        overview,
        sessions,
        all_sessions_count,
        starred_count,
        projects,
        sources,
        active_detail,
        active_memories,
        review_memories,
        all_memories,
        global_prefs,
        connect_agents,
        registered_sources,
        mcp_traces,
        schema_tables,
        project_events,
        uninstall_plan,
        project_native_memories,
        global_native_memories,
        all_native_total,
        all_native_by_agent,
        native_projects_top,
        cli_agents,
        auto_organize_candidates,
        recent_organize_runs,
        daily_organize_usage,
        cache_telemetry,
        active_project_static_synced,
    })
}

fn zero_usage(cfg: &AutoOrganizeConfig) -> DailyOrganizeUsage {
    DailyOrganizeUsage {
        runs_today: 0,
        input_tokens_today: 0,
        runs_limit: cfg.max_runs_per_day,
        tokens_limit: cfg.max_daily_input_tokens,
    }
}

/// Inspect the uninstall plan (may spawn `powershell.exe` on Windows — call lazily, off-thread).
fn load_uninstall_plan_blocking(
    home: &MemoryHome,
    home_paths: &HomePaths,
) -> Option<UninstallPlan> {
    let mut plan = inspect_uninstall_plan(home, home_paths).ok()?;
    // AppConfig::default() enables watch; keep plan consistent before first config save.
    if !home.config_path().exists() {
        plan.watch_active = home.load_config().unwrap_or_default().watch_enabled;
    }
    Some(plan)
}

fn empty_snapshot() -> Snapshot {
    Snapshot {
        config: Default::default(),
        overview: OverviewStats {
            total_sessions: 0,
            total_events: 0,
            total_projects: 0,
            total_memories: 0,
            pending_memories: 0,
            conflict_memories: 0,
            total_handoffs: 0,
            private_sessions: 0,
            db_size_bytes: 0,
            last_sync_at: None,
            sources: vec![],
        },
        sessions: vec![],
        all_sessions_count: 0,
        starred_count: 0,
        projects: vec![],
        sources: vec![],
        active_detail: None,
        active_memories: vec![],
        review_memories: vec![],
        all_memories: vec![],
        global_prefs: vec![],
        connect_agents: vec![],
        registered_sources: vec![],
        mcp_traces: vec![],
        schema_tables: vec![],
        project_events: vec![],
        uninstall_plan: None,
        project_native_memories: vec![],
        global_native_memories: vec![],
        all_native_total: 0,
        all_native_by_agent: vec![],
        native_projects_top: vec![],
        cli_agents: vec![],
        auto_organize_candidates: vec![],
        recent_organize_runs: vec![],
        daily_organize_usage: zero_usage(&AutoOrganizeConfig::default()),
        cache_telemetry: CacheTelemetrySummary::default(),
        active_project_static_synced: false,
    }
}

pub fn should_seed_demo_from_args_or_env(args: &[String]) -> bool {
    args.iter().any(|a| a == "--seed-demo")
        || matches!(
            std::env::var("MRECALL_SEED_DEMO").as_deref(),
            Ok("1") | Ok("true")
        )
}

pub fn parse_view_arg(args: &[String]) -> Option<String> {
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == "--view" {
            return iter.next().cloned();
        }
        if let Some(rest) = a.strip_prefix("--view=") {
            return Some(rest.to_string());
        }
    }
    std::env::var("MRECALL_INITIAL_VIEW").ok().filter(|s| !s.trim().is_empty())
}
