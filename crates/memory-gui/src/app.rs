//! Core application entity, async background worker calls, keyboard shortcuts, and watcher.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::adapters::generic::import_generic_file;
use memory_core::{
    adopt_native_memory, apply_mcp_patch, approve_memory, archive_memory,
    build_agent_summary_prompt, build_handoff_draft, bulk_resolve_legacy_pending,
    canonical_project_from_path, delete_handoff, detect_agents, detect_cli_agents,
    dismiss_native_memory, discover_cc_switch_configs, discover_magpie_configs,
    distill_project_memories, execute_uninstall, fetch_ai_models, generate_ai_handoff_summary,
    inspect_uninstall_plan, install_skill, invalidate_memory,
    list_handoffs, list_memories, list_native_memories, merge_ai_configs,
    migrate_session_native_with_options, parse_dbx_ai_configs_json, preview_mcp_patch,
    preview_organize_scope, read_l0, refresh_agent_hook_binary, resolve_conflict,
    run_agent_organize, run_builtin_organize, save_handoff, set_handoff_active_next,
    set_hook_enabled_with_bin, sync_all, sync_changed_paths, sync_project_markdown, sync_source,
    test_agent_mcp_connection, test_ai_connection, upsert_memory, write_l0, AdapterRoots,
    AiApiStyle, AiAuthMethod, AiConfig, AiConfigItem, AiConnectionTestResult, AiModelListItem,
    AiProvider, AiReasoningLevel, CacheTelemetrySummary, ConflictResolution, ConnectScope,
    CustomProjectConfig, EventRecord, ExternalAiImportSkipped, HandoffDraftRequest,
    HandoffSummaryRequest, HandoffSummaryResult, HomePaths,
    MemoryDb, MemoryHome, MemoryInput, MemoryWatcher, MigrationRequest, OrganizeEngine,
    OrganizePreferences, OrganizePreview, OrganizeProgress, OrganizeRequest, OrganizeResult,
    OrganizeStage, OrganizeWriteMode, OverviewStats, RegisteredSourceRecord, SaveHandoffRequest,
    SearchQuery, SessionFilter, SessionRecord, SourceKind, TargetRoots, UninstallOptions,
    MAGPIE_GATEWAY_IMPORT_ID,
};

use memory_core::{
    apply_staged_update_and_relaunch, check_for_update_with_source,
    cleanup_stale_prod_mrecall_backup, download_and_verify_update,
    evaluate_auto_organize_candidates, get_daily_organize_usage, list_organize_runs,
    now_iso_and_epoch, open_url_in_browser, read_active_dev_home_override,
    retry_auto_organize_project, rollback_organize_run_brief, rollback_organize_run_l0_only,
    run_auto_organize_tick,
    AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeTickReport,
    DailyOrganizeUsage, StagedUpdate, UninstallPlan, UpdateInfo, UpdateSource,
};

use crate::demo::{ensure_demo_skill_source, fake_home_if_seeded};
use crate::paths::{resolve_bundled_skill_path, resolve_connect_mrecall};
use crate::state::{
    build_batch_connect_plan_filtered, build_palette_items, compute_all_projects_l0_summary,
    filter_projects_for_tab, humanize_auto_skip_reason, is_text_turn,
    merge_projects_with_custom, organize_run_detail_summary, organize_run_summary,
    parse_initial_view, scope_from_agent_status, summarize_native_memories, ActiveView,
    AllProjectsL0Summary, CacheDrillLevel, CacheL0Filter, CacheScope, ConnectFilter,
    ConnectPreviewData, OrganizeModalPhase, OverviewContentScope, OverviewStatsWindow,
    PaletteAction, ProjectPickerTab, ProjectTab, ReviewScope, RouteCanvasTarget, RoutePulseBurst,
    SettingsAnchor, Snapshot, ToastState, ToastTone, TransferAiSummaryState, TransferDraftMode,
    TransferMode, TransferReceipt, UpdateUiState,
};
use crate::theme::{
    apply_mica_quiet_theme, brand_mark, ease_out_expo, pal, parse_theme_preference,
    resolve_is_dark, ThemePreference, FONT_CAPTION, FONT_MONO_META, FONT_UI_SM, MONO_FONT,
    PALETTE_SHORTCUT_LABEL, SPACE_2, SPACE_3, SPACE_INLINE,
};
use crate::views::{
    connect, conversations, organize, overlays, overview, project, settings, sidebar, transfer,
};

gpui_kit::actions!(
    memory_recall,
    [TogglePalette, ClosePalette, PaletteUp, PaletteDown, PaletteEnter]
);

/// Number of session events loaded per page in the conversation reader.
pub const CONV_EVENT_PAGE: usize = 100;

pub struct MemoryRecallApp {
    pub home: MemoryHome,
    pub adapter_roots: AdapterRoots,
    pub target_roots: TargetRoots,
    pub home_paths: HomePaths,
    pub is_dev_mode: bool,
    pub dev_route_agents: bool,

    pub snapshot: Snapshot,
    pub active_view: ActiveView,
    pub overview_content_scope: OverviewContentScope,
    pub overview_stats_window: OverviewStatsWindow,
    pub route_replay_enabled: bool,
    pub route_focus_event_id: Option<i64>,
    pub route_scrub_hour: Option<usize>,
    pub route_hover_target: Option<RouteCanvasTarget>,
    pub route_l2_hover_bar: Option<usize>,
    pub route_pinned_target: Option<RouteCanvasTarget>,
    pub route_hub_flipped: bool,
    pub route_hub_flip_started_at: Option<Instant>,
    pub route_hub_flip_gen: u64,
    pub route_anim_epoch: Instant,
    pub route_pulse_burst: Option<RoutePulseBurst>,
    pub route_pulse_gen: u64,
    pub route_live_event_pulse: Option<(i64, Instant)>,
    pub expanded_memory_ids: BTreeSet<String>,
    last_seen_cache_event_id: i64,
    last_seen_event_id: i64,
    pending_watch_paths: Arc<Mutex<Vec<PathBuf>>>,
    wake_signal: AsyncNotify,
    db_signal_dirty: Arc<AtomicBool>,
    bg_sync_in_flight: Arc<AtomicBool>,

    // Conversations state
    pub conv_search_query: String,
    pub conv_starred_only: bool,
    pub conv_include_subagents: bool,
    pub conv_handoff_first: bool,
    pub conv_source_filter: Option<String>,
    pub conv_project_filter: Option<String>,
    pub active_session_id: Option<String>,
    pub highlight_event_id: Option<i64>,
    pub in_thread_query: String,
    pub show_tool_calls: bool,
    pub conv_only_remembered: bool,
    /// Turn folds opened by the reader; key is `<session_id>#<turn_index>`.
    pub open_turns: BTreeSet<String>,
    /// Loaded event window for the active session (first N events, chronological).
    pub conv_event_limit: usize,

    // Transfer state
    pub transfer_mode: TransferMode,
    pub transfer_draft_mode: TransferDraftMode,
    pub transfer_target_agent: String,
    pub transfer_target_dir: String,
    pub transfer_picked_events: BTreeSet<i64>,
    pub transfer_include_memories: bool,
    pub transfer_include_origin_path: bool,
    pub transfer_include_path: bool,
    pub transfer_next_question: String,
    pub transfer_receipt: Option<TransferReceipt>,
    pub transfer_include_l0_brief: bool,
    pub transfer_ai_summary: Option<TransferAiSummaryState>,
    pub transfer_ai_generating: bool,
    pub transfer_ai_error: Option<String>,
    transfer_ai_cancel: Option<Arc<AtomicBool>>,
    pub is_migrating: bool,

    // Project state
    pub active_project: String,
    pub project_tab: ProjectTab,
    // 「记忆缓存」 page (方案 D) drill-down state
    pub cache_drill: CacheDrillLevel,
    pub cache_scope: CacheScope,
    pub cache_l0_filter: CacheL0Filter,
    pub cache_hover_tier: Option<CacheDrillLevel>,
    pub cache_prev_hover_tier: Option<CacheDrillLevel>,
    pub cache_hover_gen: u64,
    pub cache_drill_gen: u64,
    pub cache_l1_cat: String,
    pub cache_l2_agent: String,
    pub cache_search_query: String,
    pub cache_trace_event_id: Option<i64>,
    pub cache_trace_result: Option<(SessionRecord, EventRecord)>,
    pub receive_shared_prefs: bool,
    pub relay_goal: String,
    pub relay_picked_ids: BTreeSet<i64>,
    #[allow(dead_code)]
    pub relay_kinds: BTreeMap<i64, String>,
    #[allow(dead_code)]
    pub relay_include_citations: bool,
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
    pub organize_use_builtin: bool,
    pub organize_ai_config_id: Option<String>,
    pub organize_preview: Option<OrganizePreview>,
    pub organize_preview_open: bool,
    pub organize_preview_loading: bool,
    pub organize_progress: Option<OrganizeProgress>,
    pub organize_result: Option<OrganizeResult>,
    pub organize_error: Option<String>,
    pub organize_modal_brief_rolled_back: bool,
    pub organize_modal_brief_manual: bool,
    pub organize_cancel: Option<Arc<AtomicBool>>,
    pub organize_open_gen: u64,
    pub sidebar_sources_open: bool,
    pub sidebar_sources_expanded: bool,
    pub settings_missing_sources_open: bool,
    pub sidebar_projects_open: bool,
    pub sidebar_orca_bots_open: bool,
    pub sidebar_project_query: String,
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
    pub connect_diff_batch: bool,
    pub connect_diff_gen: u64,
    pub connect_batch_open: bool,
    pub connect_batch_gen: u64,
    pub connect_batch_running: bool,
    pub connect_filter: ConnectFilter,
    pub connect_batch_mode: bool,
    pub connect_batch_selected: BTreeSet<String>,
    pub connect_rail_expanded: bool,
    pub connect_rail_scroll_handle: ScrollHandle,
    pub connect_latency_ms: BTreeMap<String, u64>,
    pub connect_pinging_agents: BTreeSet<String>,
    pub connect_writing_agents: BTreeSet<String>,
    pub connect_batch_pinging: bool,
    pub connect_batch_diff: Option<Result<String, String>>,
    pub connect_batch_diff_loading: bool,
    pub connect_batch_scope: Option<ConnectScope>,

    // Settings / Uninstall state
    pub is_syncing: bool,
    pub syncing_source: Option<String>,
    pub uninstall_card_open: bool,
    pub uninstall_agents_expanded: bool,
    pub uninstall_purge_data: bool,
    pub is_uninstalling: bool,
    pub uninstall_completed_hint: Option<String>,
    pub brief_editing: bool,
    pub settings_active_anchor: SettingsAnchor,
    pub settings_anchor_from_click: bool,
    pub settings_search_query: String,
    pub ai_engine_override_open: bool,
    pub settings_custom_sources_open: bool,
    pub settings_watch_troubleshoot_open: bool,

    // AI Model Settings (DBX-style List <-> Edit & JSON Import Preview)
    pub ai_editor_open: bool,
    pub ai_editing_id: Option<String>,
    pub ai_form_provider: AiProvider,
    pub ai_form_api_style: AiApiStyle,
    pub ai_form_auth_method: AiAuthMethod,
    pub ai_form_reasoning: AiReasoningLevel,
    pub ai_form_proxy_enabled: bool,
    pub ai_form_skip_tls_verify: bool,
    pub ai_form_is_default: bool,
    pub ai_form_advanced_open: bool,
    pub ai_form_fetched_models: Vec<AiModelListItem>,
    pub ai_form_fetching_models: bool,
    pub ai_testing_id: Option<String>,
    pub ai_test_results: BTreeMap<String, AiConnectionTestResult>,
    ai_form_edit_gen: u64,
    pub ai_json_import_open: bool,
    pub ai_json_preview: Vec<AiConfigItem>,
    pub ai_json_selected: BTreeSet<usize>,
    pub ai_json_import_error: Option<String>,
    pub ai_import_source_label: String,
    pub ai_import_found_path: Option<String>,
    pub ai_import_available_models: BTreeMap<String, Vec<String>>,
    pub ai_import_skipped: Vec<ExternalAiImportSkipped>,
    pub ai_import_scanning: bool,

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
    #[allow(dead_code)]
    pub relay_goal_input: Entity<InputState>,
    pub custom_source_name_input: Entity<InputState>,
    pub custom_source_path_input: Entity<InputState>,
    pub cache_search_input: Entity<InputState>,
    pub palette_input: Entity<InputState>,
    pub project_picker_input: Entity<InputState>,
    pub sidebar_project_search_input: Entity<InputState>,
    pub settings_search_input: Entity<InputState>,
    pub add_project_path_input: Entity<InputState>,
    pub organize_model_input: Entity<InputState>,
    pub auto_model_input: Entity<InputState>,
    pub ai_form_name_input: Entity<InputState>,
    pub ai_form_endpoint_input: Entity<InputState>,
    pub ai_form_api_key_input: Entity<InputState>,
    pub ai_form_model_input: Entity<InputState>,
    pub ai_form_max_tokens_input: Entity<InputState>,
    pub ai_form_proxy_input: Entity<InputState>,
    pub ai_json_import_input: Entity<TextareaState>,
    pub focus_handle: FocusHandle,
    pub settings_scroll_handle: ScrollHandle,
    pub palette_scroll_handle: ScrollHandle,
    pub project_picker_scroll_handle: ScrollHandle,
    pending_settings_scroll_frames: u8,
    pending_settings_scroll_anchor: Option<(SettingsAnchor, u8)>,
    pending_clear_settings_search: bool,

    // Embedded auto-organize scheduler state
    /// True when launched with `--demo` / `--seed-demo` / `--view`: NEVER spawns real CLI agents.
    pub is_demo_mode: bool,
    pub auto_cancel: Option<Arc<AtomicBool>>,
    pub auto_running_project: Option<String>,
    pub auto_advanced_open: bool,
    pub dismissed_auto_runs: BTreeSet<String>,
    pub rolled_back_runs: BTreeSet<String>,
    pub update_state: UpdateUiState,
    pub update_cancel: Option<Arc<AtomicBool>>,
    pub update_modal_open: bool,
    pub update_modal_gen: u64,
    pub update_auto_install: bool,
    pub last_update_info: Option<UpdateInfo>,
    auto_check_gen: u64,
    uninstall_plan_stale: bool,
    pub cached_merged_projects: Vec<memory_core::ProjectSummary>,
    pub cached_l0_summary: AllProjectsL0Summary,
    pub cached_session_l1_counts: HashMap<String, usize>,
    pub cached_connect_mrecall: String,
    pub cached_skill_src: Option<PathBuf>,
    cached_connect_guide: RefCell<Option<((String, bool, String), memory_core::ConnectGuide)>>,
    reload_gen: u64,
    search_debounce_gen: u64,
    detail_gen: u64,
    _subscriptions: Vec<Subscription>,
    _watcher: Option<MemoryWatcher>,
    _db_signal_watcher: Option<MemoryWatcher>,
    brief_synced_project: String,
    pending_brief_text: Option<String>,
}

impl MemoryRecallApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        home: MemoryHome,
        initial_view_arg: Option<String>,
        is_demo_mode: bool,
        is_dev_mode: bool,
        dev_route_agents: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fake_home = fake_home_if_seeded(&home);
        let cached_connect_mrecall = resolve_connect_mrecall(&home, is_demo_mode);
        let cached_skill_src = resolve_bundled_skill_path();
        if !is_demo_mode && !is_dev_mode && read_active_dev_home_override(&home).is_none() {
            cleanup_stale_prod_mrecall_backup(&home);
        }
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
            false,
            true,
            None,
            None,
            None,
            None,
            CONV_EVENT_PAGE,
            SnapshotLoadOptions {
                refresh_agents: true,
                refresh_organize: true,
            },
            None,
        )
        .unwrap_or_else(|_| empty_snapshot());
        // The uninstall plan may spawn `powershell.exe` on Windows: load it lazily, only when
        // Settings is the very first view (afterwards: on entering Settings / after Connect actions).
        if init_cfg.view == ActiveView::Settings {
            initial_snapshot.uninstall_plan = load_uninstall_plan_blocking(&home, &home_paths);
        }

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
        let initial_relay_picked: BTreeSet<i64> = BTreeSet::new();
        let initial_relay_kinds: BTreeMap<i64, String> = BTreeMap::new();

        let initial_connect_agent = initial_snapshot
            .connect_agents
            .iter()
            .find(|a| a.detected && a.mcp_supported && !a.mcp_configured)
            .or_else(|| {
                initial_snapshot
                    .connect_agents
                    .iter()
                    .find(|a| a.detected && (a.mcp_supported || a.hook_supported))
            })
            .or_else(|| initial_snapshot.connect_agents.iter().find(|a| a.detected))
            .map(|a| a.agent.clone())
            .unwrap_or_else(|| "codex".to_string());
        let initial_connect_scope = ConnectScope::FullArchive;

        let conv_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_conv_search"))
        });
        let in_thread_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_in_thread_search"))
        });
        let transfer_next_q_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_transfer_next_q"))
        });
        let project_brief_input = cx.new(|cx| {
            let mut st = TextareaState::new(window, cx).placeholder(t!("app.ph_project_brief"));
            if !initial_brief.is_empty() {
                st.set_value(initial_brief, window, cx);
            }
            st
        });
        let default_relay_goal = String::new();
        let relay_goal_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(t!("app.ph_relay_goal"));
            st.set_value(default_relay_goal.clone(), window, cx);
            st
        });
        let custom_source_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_custom_source_name"))
        });
        let custom_source_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_custom_source_path"))
        });
        let cache_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_cache_search"))
        });
        let palette_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_palette"))
        });
        let project_picker_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_project_picker"))
        });
        let sidebar_project_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_sidebar_project_search"))
        });
        let settings_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("settings_ui.search_placeholder"))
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
            let mut st = InputState::new(window, cx).placeholder(t!("app.ph_custom_model"));
            if !init_model_str.is_empty() {
                st.set_value(init_model_str, window, cx);
            }
            st
        });
        let add_project_path_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_add_project_path"))
        });
        let init_auto_model = initial_snapshot
            .config
            .auto_organize
            .model
            .clone()
            .unwrap_or_default();
        let auto_model_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(t!("app.ph_custom_model"));
            if !init_auto_model.is_empty() {
                st.set_value(init_auto_model, window, cx);
            }
            st
        });
        let ai_form_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_ai_form_name"))
        });
        let ai_form_endpoint_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://api.openai.com/v1/chat/completions")
        });
        let ai_form_api_key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("sk-...");
            st.set_masked(true, window, cx);
            st
        });
        let ai_form_model_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("app.ph_ai_form_model"))
        });
        let ai_form_max_tokens_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("4096")
        });
        let ai_form_proxy_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("socks5://127.0.0.1:7890")
        });
        let ai_json_import_input = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(t!("app.ph_ai_json_import"))
        });

        let mut subs = Vec::new();
        for inp in [
            &ai_form_endpoint_input,
            &ai_form_api_key_input,
            &ai_form_model_input,
            &ai_form_proxy_input,
        ] {
            subs.push(cx.subscribe(inp, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.invalidate_ai_form_test_result();
                    cx.notify();
                }
            }));
        }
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
                this.schedule_conv_search_reload(cx);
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
        subs.push(cx.subscribe(&cache_search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.cache_search_query = state.read(cx).value().to_string();
                cx.notify();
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
        subs.push(cx.subscribe(&sidebar_project_search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.sidebar_project_query = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&settings_search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.settings_search_query = state.read(cx).value().to_string();
                this.settings_anchor_from_click = false;
                cx.notify();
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
        let pending_watch_paths = Arc::new(Mutex::new(Vec::new()));
        let wake_signal = AsyncNotify::new();
        let db_signal_dirty = Arc::new(AtomicBool::new(false));
        let bg_sync_in_flight = Arc::new(AtomicBool::new(false));
        let db_signal_watcher = if !is_demo_mode {
            start_db_signal_watcher_safe(&home, db_signal_dirty.clone(), wake_signal.clone())
        } else {
            None
        };
        let watcher = if !is_demo_mode
            && initial_snapshot.config.watch_enabled
            && !initial_snapshot.config.privacy_paused
        {
            start_watcher_safe(
                &adapter_roots,
                &initial_snapshot.config,
                &initial_snapshot.registered_sources,
                pending_watch_paths.clone(),
                wake_signal.clone(),
            )
        } else {
            None
        };

        let initial_global_native_open = initial_snapshot.global_prefs.is_empty()
            && !initial_snapshot.global_native_memories.is_empty();

        let initial_last_cache_event_id = initial_snapshot.latest_cache_event_id;
        let initial_last_event_id = initial_snapshot.latest_event_id;

        let initial_organize_use_builtin = match initial_snapshot.config.organize_engine {
            OrganizeEngine::BuiltinApi => true,
            OrganizeEngine::LocalCli => false,
            OrganizeEngine::Auto => initial_snapshot.config.ready_default_ai_config().is_some(),
        };
        let initial_organize_ai_id = initial_snapshot
            .config
            .ready_default_ai_config()
            .or_else(|| initial_snapshot.config.default_ai_config())
            .map(|c| c.id.clone());

        let (init_settings_anchor, init_pending_scroll_anchor) = if init_cfg.settings_uninstall_open {
            (SettingsAnchor::Uninstall, None)
        } else if init_cfg.settings_auto_organize {
            (SettingsAnchor::AutoOrganize, Some((SettingsAnchor::AutoOrganize, 6)))
        } else if let Some(tab) = init_cfg.settings_tab {
            let anchor = tab.default_anchor();
            let pending = (anchor != SettingsAnchor::Appearance).then_some((anchor, 6));
            (anchor, pending)
        } else {
            (SettingsAnchor::Appearance, None)
        };

        let initial_transfer_ai_summary = if is_demo_mode && init_cfg.transfer_draft_ai_demo {
            initial_snapshot.active_detail.as_ref().map(|d| {
                let turns = d.events.iter().filter(|e| is_text_turn(e)).count();
                demo_ai_handoff_summary(&d.session, turns)
            })
        } else {
            None
        };

        let init_engine_override_open =
            initial_snapshot.config.organize_engine != OrganizeEngine::Auto;
        let init_custom_sources_open = !initial_snapshot.registered_sources.is_empty();
        let init_watch_troubleshoot_open = !initial_snapshot.config.watch_enabled;

        let mut app = Self {
            home,
            adapter_roots,
            target_roots,
            home_paths,
            is_dev_mode,
            dev_route_agents,
            snapshot: initial_snapshot,
            active_view: init_cfg.view,
            overview_content_scope: init_cfg.overview_content_scope,
            overview_stats_window: OverviewStatsWindow::Days7,
            route_replay_enabled: true,
            route_focus_event_id: None,
            route_scrub_hour: None,
            route_hover_target: None,
            route_l2_hover_bar: None,
            route_pinned_target: None,
            route_hub_flipped: init_cfg.route_hub_flipped_demo,
            route_hub_flip_started_at: None,
            route_hub_flip_gen: 0,
            route_anim_epoch: Instant::now(),
            route_pulse_burst: None,
            route_pulse_gen: 0,
            route_live_event_pulse: None,
            expanded_memory_ids: BTreeSet::new(),
            last_seen_cache_event_id: initial_last_cache_event_id,
            last_seen_event_id: initial_last_event_id,
            pending_watch_paths,
            wake_signal,
            db_signal_dirty,
            bg_sync_in_flight,
            conv_search_query: String::new(),
            conv_starred_only: false,
            conv_include_subagents: false,
            conv_handoff_first: true,
            conv_source_filter: None,
            conv_project_filter: None,
            active_session_id: initial_session_id,
            highlight_event_id: None,
            in_thread_query: String::new(),
            show_tool_calls: init_cfg.show_tool_calls,
            conv_only_remembered: false,
            open_turns: BTreeSet::new(),
            conv_event_limit: CONV_EVENT_PAGE,
            transfer_mode: init_cfg.transfer_mode.unwrap_or(TransferMode::Native),
            transfer_draft_mode: init_cfg.transfer_draft_mode.unwrap_or_default(),
            transfer_target_agent: "codex".to_string(),
            transfer_target_dir: initial_target_dir,
            transfer_picked_events: initial_picked_events,
            transfer_include_memories: true,
            transfer_include_origin_path: true,
            transfer_include_path: true,
            transfer_next_question: String::new(),
            transfer_receipt: None,
            transfer_include_l0_brief: true,
            transfer_ai_summary: initial_transfer_ai_summary,
            transfer_ai_generating: false,
            transfer_ai_error: None,
            transfer_ai_cancel: None,
            is_migrating: false,
            active_project: initial_project.clone(),
            project_tab: init_cfg.project_tab.unwrap_or(ProjectTab::Context),
            cache_drill: init_cfg.cache_drill.unwrap_or(CacheDrillLevel::Overview),
            cache_scope: init_cfg.cache_scope.unwrap_or(CacheScope::AllProjects),
            cache_l0_filter: CacheL0Filter::Built,
            cache_hover_tier: None,
            cache_prev_hover_tier: None,
            cache_hover_gen: 0,
            cache_drill_gen: 0,
            cache_l1_cat: "all".to_string(),
            cache_l2_agent: "all".to_string(),
            cache_search_query: String::new(),
            cache_trace_event_id: None,
            cache_trace_result: None,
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
            organize_use_builtin: initial_organize_use_builtin,
            organize_ai_config_id: initial_organize_ai_id,
            organize_preview: None,
            organize_preview_open: false,
            organize_preview_loading: false,
            organize_progress: if init_cfg.organize_modal_phase == Some(OrganizeModalPhase::Running) {
                Some(OrganizeProgress {
                    stage: OrganizeStage::RunningAgent,
                    percent: 54,
                    elapsed_ms: 8_400,
                    message: t!("app.demo_organize_progress").into_owned(),
                })
            } else {
                None
            },
            organize_result: None,
            organize_error: None,
            organize_modal_brief_rolled_back: false,
            organize_modal_brief_manual: false,
            organize_cancel: None,
            organize_open_gen: if init_cfg.organize_modal_phase.is_some() { 1 } else { 0 },
            sidebar_sources_open: init_cfg.sidebar_sources_open,
            sidebar_sources_expanded: false,
            settings_missing_sources_open: false,
            sidebar_projects_open: init_cfg.sidebar_projects_open,
            sidebar_orca_bots_open: memory_core::is_orca_bot_project(&initial_project, ""),
            sidebar_project_query: String::new(),
            project_picker_open: init_cfg.project_picker_open,
            project_picker_tab: init_cfg.project_picker_tab,
            project_picker_query: String::new(),
            project_picker_selected: 0,
            project_picker_gen: if init_cfg.project_picker_open { 1 } else { 0 },
            connect_agent_id: initial_connect_agent,
            connect_scope: initial_connect_scope,
            connect_preview: None,
            connect_ping: None,
            connect_applying: false,
            connect_pinging: false,
            connect_diff_open: init_cfg.connect_diff_open,
            connect_diff_batch: false,
            connect_diff_gen: if init_cfg.connect_diff_open { 1 } else { 0 },
            connect_batch_open: init_cfg.connect_batch_open,
            connect_batch_gen: if init_cfg.connect_batch_open { 1 } else { 0 },
            connect_batch_running: false,
            connect_filter: ConnectFilter::All,
            connect_batch_mode: false,
            connect_batch_selected: BTreeSet::new(),
            connect_rail_expanded: false,
            connect_rail_scroll_handle: ScrollHandle::new(),
            connect_latency_ms: BTreeMap::new(),
            connect_pinging_agents: BTreeSet::new(),
            connect_writing_agents: BTreeSet::new(),
            connect_batch_pinging: false,
            connect_batch_diff: None,
            connect_batch_diff_loading: false,
            connect_batch_scope: None,
            is_syncing: init_cfg.simulate_syncing,
            syncing_source: None,
            uninstall_card_open: init_cfg.settings_uninstall_open,
            uninstall_agents_expanded: init_cfg.settings_uninstall_agents_open,
            uninstall_purge_data: false,
            is_uninstalling: false,
            uninstall_completed_hint: None,
            brief_editing: init_cfg.project_brief_editing,
            settings_active_anchor: init_settings_anchor,
            settings_anchor_from_click: init_settings_anchor != SettingsAnchor::Appearance,
            settings_search_query: String::new(),
            ai_engine_override_open: init_engine_override_open,
            settings_custom_sources_open: init_custom_sources_open,
            settings_watch_troubleshoot_open: init_watch_troubleshoot_open,
            ai_editor_open: false,
            ai_editing_id: None,
            ai_form_provider: AiProvider::Openai,
            ai_form_api_style: AiApiStyle::Completions,
            ai_form_auth_method: AiAuthMethod::Bearer,
            ai_form_reasoning: AiReasoningLevel::Default,
            ai_form_proxy_enabled: false,
            ai_form_skip_tls_verify: false,
            ai_form_is_default: false,
            ai_form_advanced_open: false,
            ai_form_fetched_models: Vec::new(),
            ai_form_fetching_models: false,
            ai_testing_id: None,
            ai_test_results: BTreeMap::new(),
            ai_form_edit_gen: 0,
            ai_json_import_open: false,
            ai_json_preview: Vec::new(),
            ai_json_selected: BTreeSet::new(),
            ai_json_import_error: None,
            ai_import_source_label: "JSON".to_string(),
            ai_import_found_path: None,
            ai_import_available_models: BTreeMap::new(),
            ai_import_skipped: Vec::new(),
            ai_import_scanning: false,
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
            cache_search_input,
            palette_input,
            project_picker_input,
            sidebar_project_search_input,
            settings_search_input,
            add_project_path_input,
            organize_model_input,
            auto_model_input,
            ai_form_name_input,
            ai_form_endpoint_input,
            ai_form_api_key_input,
            ai_form_model_input,
            ai_form_max_tokens_input,
            ai_form_proxy_input,
            ai_json_import_input,
            focus_handle: cx.focus_handle(),
            settings_scroll_handle: ScrollHandle::new(),
            palette_scroll_handle: ScrollHandle::new(),
            project_picker_scroll_handle: ScrollHandle::new(),
            pending_settings_scroll_frames: if init_cfg.settings_uninstall_open {
                4
            } else {
                0
            },
            pending_settings_scroll_anchor: init_pending_scroll_anchor,
            pending_clear_settings_search: false,
            is_demo_mode,
            auto_cancel: None,
            auto_running_project: None,
            auto_advanced_open: false,
            dismissed_auto_runs: BTreeSet::new(),
            rolled_back_runs: BTreeSet::new(),
            update_state: if init_cfg.update_modal_demo {
                UpdateUiState::Available(demo_update_info())
            } else {
                UpdateUiState::Idle
            },
            update_cancel: None,
            update_modal_open: init_cfg.update_modal_demo,
            update_modal_gen: if init_cfg.update_modal_demo { 1 } else { 0 },
            update_auto_install: false,
            last_update_info: if init_cfg.update_modal_demo {
                Some(demo_update_info())
            } else {
                None
            },
            auto_check_gen: 0,
            uninstall_plan_stale: false,
            cached_merged_projects: Vec::new(),
            cached_l0_summary: AllProjectsL0Summary::default(),
            cached_session_l1_counts: HashMap::new(),
            cached_connect_mrecall,
            cached_skill_src,
            cached_connect_guide: RefCell::new(None),
            reload_gen: 0,
            search_debounce_gen: 0,
            detail_gen: 0,
            _subscriptions: subs,
            _watcher: watcher,
            _db_signal_watcher: db_signal_watcher,
            brief_synced_project: initial_project,
            pending_brief_text: None,
        };

        app.refresh_derived_caches();
        crate::tray::push_tray_snapshot(
            crate::tray::build_tray_snapshot_from_app(&app.snapshot, app.is_syncing),
            cx,
        );
        if init_cfg.settings_uninstall_open {
            app.settings_scroll_handle.scroll_to_bottom();
        }
        if init_cfg.organize_modal_phase.is_some() {
            app.refresh_organize_preview(cx);
        }
        if !init_cfg.palette_open && !init_cfg.project_picker_open {
            window.focus(&app.focus_handle, cx);
        }
        app.refresh_connect_preview(cx);
        app.start_auto_organize_heartbeat(cx);
        app.start_live_sync_and_db_listener(cx);
        app.sync_sessions_on_startup(cx);
        app.start_background_update_checker(cx);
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

    /// Silent update check 4s after launch, then every 6 hours while running.
    fn start_background_update_checker(&mut self, cx: &mut Context<Self>) {
        if self.is_demo_mode || self.is_dev_mode {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let keep = this
                .update(cx, |app, cx| {
                    if app.snapshot.config.ui.auto_check_updates {
                        app.check_for_updates_action(true, cx);
                    }
                })
                .is_ok();
            if !keep {
                return;
            }
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(6 * 3600))
                    .await;
                if this
                    .update(cx, |app, cx| {
                        if app.snapshot.config.ui.auto_check_updates {
                            app.check_for_updates_action(true, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn open_update_modal(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.update_state,
            UpdateUiState::Available(_)
                | UpdateUiState::Downloading { .. }
                | UpdateUiState::Installing { .. }
                | UpdateUiState::ReadyToInstall { .. }
                | UpdateUiState::Error(_)
        ) && self.last_update_info.is_none()
        {
            return;
        }
        self.update_modal_gen = self.update_modal_gen.wrapping_add(1);
        self.update_modal_open = true;
        cx.notify();
    }

    pub fn start_one_click_update(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateUiState::Downloading { .. } | UpdateUiState::Installing { .. }
        ) {
            return;
        }
        if let UpdateUiState::ReadyToInstall {
            info: ready_info,
            staged,
        } = self.update_state.clone()
        {
            if ready_info.version == info.version {
                self.update_state = UpdateUiState::Installing { info: ready_info };
                cx.notify();
                self.apply_update_action(staged, cx);
                return;
            }
        }
        self.last_update_info = Some(info.clone());
        self.update_auto_install = true;
        self.download_update_action(info, cx);
    }

    pub fn set_auto_check_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.snapshot.config.ui.auto_check_updates = enabled;
        let _ = self.home.save_config(&self.snapshot.config);
        if enabled && matches!(self.update_state, UpdateUiState::Idle) {
            self.check_for_updates_action(true, cx);
        }
        cx.notify();
    }

    pub fn set_update_source(&mut self, source: UpdateSource, cx: &mut Context<Self>) {
        self.snapshot.config.ui.update_source = source;
        let _ = self.home.save_config(&self.snapshot.config);
        cx.notify();
    }

    pub fn check_for_updates_action(&mut self, silent: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateUiState::Checking
                | UpdateUiState::Downloading { .. }
                | UpdateUiState::Installing { .. }
        ) {
            return;
        }
        if silent && matches!(self.update_state, UpdateUiState::ReadyToInstall { .. }) {
            return;
        }
        if self.is_demo_mode {
            if !silent {
                self.update_state = UpdateUiState::UpToDate;
                self.show_toast_tone(t!("app.update_demo_latest"), ToastTone::Info, cx);
                cx.notify();
            }
            return;
        }
        if !silent {
            self.update_state = UpdateUiState::Checking;
            cx.notify();
        }
        let source = self.snapshot.config.ui.update_source;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { check_for_update_with_source(source) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(check) => {
                    if check.has_update {
                        if let Some(info) = check.latest {
                            let skipped = app
                                .snapshot
                                .config
                                .ui
                                .skipped_update_version
                                .as_deref()
                                == Some(info.version.as_str());
                            if silent && skipped {
                                return;
                            }
                            if !silent {
                                app.show_toast_tone(
                                    t!("app.update_found", version = info.version),
                                    ToastTone::Ok,
                                    cx,
                                );
                            }
                            app.last_update_info = Some(info.clone());
                            app.update_state = UpdateUiState::Available(info);
                        }
                    } else if !silent {
                        app.update_state = UpdateUiState::UpToDate;
                        app.show_toast_tone(t!("app.update_up_to_date"), ToastTone::Ok, cx);
                    }
                    cx.notify();
                }
                Err(e) => {
                    if !silent {
                        let msg = e.to_string();
                        app.update_state = UpdateUiState::Error(msg.clone());
                        app.show_toast_tone(msg, ToastTone::Error, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn skip_update_version(&mut self, version: String, cx: &mut Context<Self>) {
        self.snapshot.config.ui.skipped_update_version = Some(version.clone());
        let _ = self.home.save_config(&self.snapshot.config);
        self.update_state = UpdateUiState::Idle;
        self.last_update_info = None;
        self.update_modal_open = false;
        self.show_toast(t!("app.update_skipped", version = version), cx);
        cx.notify();
    }

    pub fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        self.update_auto_install = false;
        if let Some(ref cancel) = self.update_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.update_cancel = None;
        cx.notify();
    }

    pub fn download_update_action(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateUiState::Downloading { .. } | UpdateUiState::Installing { .. }
        ) {
            return;
        }
        self.last_update_info = Some(info.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        self.update_cancel = Some(cancel);
        let init_total = info.asset.as_ref().map(|a| a.size).unwrap_or(0);
        self.update_state = UpdateUiState::Downloading {
            info: info.clone(),
            progress: memory_core::UpdateDownloadProgress {
                downloaded_bytes: 0,
                total_bytes: init_total,
            },
        };
        cx.notify();

        let (tx, rx) = mpsc::channel();
        let home = self.home.clone();
        let info_bg = info.clone();
        cx.spawn(async move |this, cx| {
            let task = cx.background_executor().spawn(async move {
                download_and_verify_update(&home, &info_bg, cancel_bg, |p| {
                    let _ = tx.send(p);
                })
            });
            let drain_weak = this.clone();
            let drain_task = cx.spawn(async move |cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let mut latest = None;
                while let Ok(p) = rx.try_recv() {
                    latest = Some(p);
                }
                if let Some(prog) = latest {
                    let keep = drain_weak
                        .update(cx, |app, cx| {
                            if let UpdateUiState::Downloading { progress, .. } =
                                &mut app.update_state
                            {
                                *progress = prog;
                                cx.notify();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                } else {
                    let still = drain_weak
                        .read_with(cx, |app, _| {
                            matches!(app.update_state, UpdateUiState::Downloading { .. })
                        })
                        .unwrap_or(false);
                    if !still {
                        break;
                    }
                }
            });
            let res = task.await;
            drop(drain_task);
            let _ = this.update(cx, |app, cx| {
                let was_cancelled = app
                    .update_cancel
                    .as_ref()
                    .is_some_and(|c| c.load(Ordering::Relaxed));
                app.update_cancel = None;
                let auto_install = std::mem::take(&mut app.update_auto_install);
                match res {
                    Ok(staged) => {
                        if auto_install {
                            app.update_state = UpdateUiState::Installing { info: info.clone() };
                            app.show_toast_tone(
                                t!("app.update_installing", version = info.version),
                                ToastTone::Info,
                                cx,
                            );
                            cx.notify();
                            app.apply_update_action(staged, cx);
                            return;
                        }
                        app.update_state = UpdateUiState::ReadyToInstall {
                            info: info.clone(),
                            staged,
                        };
                        app.show_toast_tone(
                            t!("app.update_ready", version = info.version),
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if was_cancelled
                            // Fallback sentinel for localized core cancel errors ("已取消" / "cancel").
                            || msg.contains("\u{5df2}\u{53d6}\u{6d88}")
                            || msg.to_ascii_lowercase().contains("cancel")
                        {
                            app.update_state = UpdateUiState::Available(info.clone());
                            app.show_toast(t!("app.update_cancelled"), cx);
                        } else {
                            app.update_state = UpdateUiState::Error(msg.clone());
                            app.show_toast_tone(msg, ToastTone::Error, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_update_action(&mut self, staged: StagedUpdate, cx: &mut Context<Self>) {
        let info_for_restore = match &self.update_state {
            UpdateUiState::Installing { info }
            | UpdateUiState::ReadyToInstall { info, .. }
            | UpdateUiState::Available(info)
            | UpdateUiState::Downloading { info, .. } => Some(info.clone()),
            _ => self.last_update_info.clone(),
        };
        if let Some(ref info) = info_for_restore {
            self.update_state = UpdateUiState::Installing { info: info.clone() };
            cx.notify();
        }
        let home = self.home.clone();
        let staged_fallback = staged.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { apply_staged_update_and_relaunch(&home, &staged) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(outcome) => {
                    app.show_toast_tone(outcome.message, ToastTone::Ok, cx);
                    if outcome.should_quit {
                        cx.quit();
                    } else if let Some(info) = info_for_restore.clone() {
                        app.update_state = UpdateUiState::ReadyToInstall {
                            info,
                            staged: staged_fallback,
                        };
                        cx.notify();
                    }
                }
                Err(e) => {
                    if let Some(info) = info_for_restore.clone() {
                        app.update_state = UpdateUiState::ReadyToInstall {
                            info,
                            staged: staged_fallback,
                        };
                    }
                    app.show_toast_tone(
                        t!("app.update_install_failed", err = e),
                        ToastTone::Error,
                        cx,
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_external_url(&mut self, url: String, cx: &mut Context<Self>) {
        if let Err(e) = open_url_in_browser(&url) {
            self.show_toast_tone(t!("app.open_url_failed", err = e), ToastTone::Error, cx);
        }
    }

    pub fn retry_failed_organize_run(&mut self, project: String, cx: &mut Context<Self>) {
        if self.is_demo_mode {
            self.show_toast_tone(
                t!("app.retry_demo", project = project),
                ToastTone::Info,
                cx,
            );
            return;
        }
        if self.auto_running_project.is_some() {
            self.show_toast_tone(t!("app.retry_busy"), ToastTone::Warn, cx);
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        self.auto_running_project = Some(project.clone());
        self.auto_cancel = Some(cancel);
        cx.notify();

        let home = self.home.clone();
        let cfg = self.snapshot.config.clone();
        let proj_bg = project.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    retry_auto_organize_project(&db, &home, &cfg, &proj_bg, cancel_bg, |_| {})
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.auto_running_project = None;
                app.auto_cancel = None;
                match res {
                    Ok(report) => {
                        if let Some(run) = report.executed_run {
                            let summary = organize_run_detail_summary(&run, 110);
                            let tone = match run.status.as_str() {
                                "ok" | "noop" => ToastTone::Ok,
                                "cancelled" => ToastTone::Info,
                                _ => ToastTone::Error,
                            };
                            app.show_toast_tone(
                                t!("app.retry_result", project = project, summary = summary),
                                tone,
                                cx,
                            );
                        } else if let Some(reason) = report.skipped_reason {
                            app.show_toast_tone(
                                t!("app.retry_skipped", project = project, reason = reason),
                                ToastTone::Warn,
                                cx,
                            );
                        }
                        app.reload_snapshot_with(
                            SnapshotLoadOptions {
                                refresh_agents: false,
                                refresh_organize: true,
                            },
                            cx,
                        );
                    }
                    Err(e) => {
                        app.show_toast_tone(
                            t!("app.retry_failed", project = project, err = e),
                            ToastTone::Error,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_live_sync_and_db_listener(&self, cx: &mut Context<Self>) {
        if self.is_demo_mode {
            return;
        }
        let home = self.home.clone();
        let roots = self.adapter_roots.clone();
        let queue = self.pending_watch_paths.clone();
        let wake_signal = self.wake_signal.clone();
        let db_dirty = self.db_signal_dirty.clone();
        let bg_flag = self.bg_sync_in_flight.clone();
        cx.spawn(async move |this, cx| {
            let mut last_fallback_sync = Instant::now();
            loop {
                let wake_reason = wait_signal_or_timeout(
                    &wake_signal,
                    cx.background_executor().timer(Duration::from_secs(30)),
                )
                .await;
                let poll_state = match this.update(cx, |app, _| {
                    if app.snapshot.config.privacy_paused {
                        None
                    } else {
                        Some((
                            app.snapshot.config.watch_enabled,
                            app.is_syncing,
                            app.snapshot.config.clone(),
                        ))
                    }
                }) {
                    Ok(v) => v,
                    Err(_) => break,
                };
                let Some((watch_enabled, is_syncing, cfg)) = poll_state else {
                    db_dirty.store(false, Ordering::Release);
                    continue;
                };

                // 1) Drain debounced watcher paths or run quiet 45s fallback incremental sync.
                if !is_syncing && !bg_flag.swap(true, Ordering::AcqRel) {
                    let drained = drain_watch_queue(&queue);
                    let run_fallback = drained.is_empty()
                        && watch_enabled
                        && last_fallback_sync.elapsed() >= Duration::from_secs(45);
                    if !drained.is_empty() || run_fallback {
                        if run_fallback {
                            last_fallback_sync = Instant::now();
                        }
                        let this_sync = this.clone();
                        let h_sync = home.clone();
                        let r_sync = roots.clone();
                        let flag_sync = bg_flag.clone();
                        cx.spawn(async move |cx| {
                            let res = cx
                                .background_executor()
                                .spawn(async move {
                                    let _reset = ResetBoolGuard(flag_sync);
                                    let db = MemoryDb::open_home(&h_sync)?;
                                    let rep = if drained.is_empty() {
                                        sync_all(&db, &r_sync, &cfg)?
                                    } else {
                                        sync_changed_paths(&db, &r_sync, &cfg, &drained)?
                                    };
                                    let latest_ev_id = db.latest_event_id().ok();
                                    Ok::<_, memory_core::MemoryError>((rep, latest_ev_id))
                                })
                                .await;
                            if let Ok((rep, latest_ev_id)) = res {
                                if rep.total_inserted > 0 {
                                    let _ = this_sync.update(cx, |app, cx| {
                                        if let Some(eid) = latest_ev_id {
                                            app.last_seen_event_id = app.last_seen_event_id.max(eid);
                                        }
                                        app.reload_snapshot_with(
                                            SnapshotLoadOptions {
                                                refresh_agents: false,
                                                refresh_organize: true,
                                            },
                                            cx,
                                        );
                                        app.schedule_auto_organize_check(20, cx);
                                    });
                                }
                            }
                        })
                        .detach();
                    } else {
                        bg_flag.store(false, Ordering::Release);
                    }
                }

                // 2) Check DB watermarks only on DB filesystem signals or the 30s fallback timer.
                let check_db = db_dirty.swap(false, Ordering::AcqRel)
                    || matches!(wake_reason, WakeReason::Timer);
                if check_db {
                    let h = home.clone();
                    let latest = cx
                        .background_executor()
                        .spawn(async move {
                            let db = MemoryDb::open(h.db_path()).ok()?;
                            Some((db.latest_cache_event_id().ok(), db.latest_event_id().ok()))
                        })
                        .await;
                    if let Some((latest_cache_id, latest_ev_id)) = latest {
                        let _ = this.update(cx, |app, cx| {
                            let mut changed = false;
                            if let Some(cid) = latest_cache_id {
                                if cid > app.last_seen_cache_event_id {
                                    app.last_seen_cache_event_id = cid;
                                    if app.route_scrub_hour.is_none() {
                                        app.route_focus_event_id = None;
                                        if app.route_replay_enabled {
                                            app.route_live_event_pulse =
                                                Some((cid, Instant::now()));
                                        }
                                    }
                                    changed = true;
                                }
                            }
                            if let Some(eid) = latest_ev_id {
                                if eid > app.last_seen_event_id {
                                    app.last_seen_event_id = eid;
                                    changed = true;
                                }
                            }
                            if changed {
                                app.reload_snapshot_with(
                                    SnapshotLoadOptions {
                                        refresh_agents: false,
                                        refresh_organize: true,
                                    },
                                    cx,
                                );
                            }
                        });
                    }
                }
            }
        })
        .detach();
    }

    /// Quiet non-blocking incremental session sync on live startup so new transcripts appear
    /// without manual action or overlapping watcher/fallback syncs.
    fn sync_sessions_on_startup(&mut self, cx: &mut Context<Self>) {
        if self.is_demo_mode || self.snapshot.config.privacy_paused {
            return;
        }
        if self.bg_sync_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        let home = self.home.clone();
        let roots = self.adapter_roots.clone();
        let cfg = self.snapshot.config.clone();
        let flag = self.bg_sync_in_flight.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let _reset = ResetBoolGuard(flag);
                    let db = MemoryDb::open_home(&home)?;
                    let rep = sync_all(&db, &roots, &cfg)?;
                    let latest_ev_id = db.latest_event_id().ok();
                    Ok::<_, memory_core::MemoryError>((rep, latest_ev_id))
                })
                .await;
            if let Ok((rep, latest_ev_id)) = res {
                if rep.total_inserted > 0 {
                    let _ = this.update(cx, |app, cx| {
                        if let Some(eid) = latest_ev_id {
                            app.last_seen_event_id = app.last_seen_event_id.max(eid);
                        }
                        app.reload_snapshot_with(
                            SnapshotLoadOptions {
                                refresh_agents: false,
                                refresh_organize: true,
                            },
                            cx,
                        );
                        app.schedule_auto_organize_check(20, cx);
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

    fn refresh_derived_caches(&mut self) {
        self.cached_merged_projects =
            merge_projects_with_custom(&self.snapshot.projects, &self.snapshot.config);
        let budget = self.snapshot.config.ui.context_token_budget.max(400);
        self.cached_l0_summary = compute_all_projects_l0_summary(
            &self.cached_merged_projects,
            &self.snapshot.all_memories,
            &self.snapshot.global_prefs,
            budget,
        );
        let mut l1_counts: HashMap<String, usize> = HashMap::new();
        for m in &self.snapshot.all_memories {
            if m.status == "active" {
                if let Some(ref sid) = m.source_session_id {
                    *l1_counts.entry(sid.clone()).or_insert(0) += 1;
                }
            }
        }
        self.cached_session_l1_counts = l1_counts;
        self.cached_connect_guide.borrow_mut().take();
    }

    pub fn cached_connect_guide(&self, agent: &str) -> Option<memory_core::ConnectGuide> {
        let locale = rust_i18n::locale().to_string();
        let key = (agent.to_string(), self.is_demo_mode, locale);
        if let Some((ref cached_key, ref guide)) = *self.cached_connect_guide.borrow() {
            if cached_key == &key {
                return Some(guide.clone());
            }
        }
        let guide = memory_core::build_connect_guide(
            &self.home_paths,
            agent,
            &self.cached_connect_mrecall,
            self.cached_skill_src.as_deref(),
        )
        .ok()?;
        *self.cached_connect_guide.borrow_mut() = Some((key, guide.clone()));
        Some(guide)
    }

    fn schedule_conv_search_reload(&mut self, cx: &mut Context<Self>) {
        self.search_debounce_gen = self.search_debounce_gen.wrapping_add(1);
        let gen = self.search_debounce_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.search_debounce_gen == gen {
                    app.reload_snapshot(cx);
                }
            });
        })
        .detach();
    }

    fn load_session_detail_async(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.active_session_id.clone() else {
            self.snapshot.active_detail = None;
            cx.notify();
            return;
        };
        self.detail_gen = self.detail_gen.wrapping_add(1);
        let gen = self.detail_gen;
        let home = self.home.clone();
        let event_limit = self.conv_event_limit;
        cx.spawn(async move |this, cx| {
            let sid_query = sid.clone();
            let detail = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home).ok()?;
                    db.get_session_detail(&sid_query, event_limit).ok().flatten()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.detail_gen != gen || app.active_session_id.as_deref() != Some(sid.as_str()) {
                    return;
                }
                if let Some(ref d) = detail {
                    if app.transfer_picked_events.is_empty() {
                        app.transfer_picked_events = d
                            .events
                            .iter()
                            .filter(|e| is_text_turn(e))
                            .map(|e| e.id)
                            .collect();
                    }
                }
                app.snapshot.active_detail = detail;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn reload_snapshot(&mut self, cx: &mut Context<Self>) {
        self.reload_snapshot_with(SnapshotLoadOptions::default(), cx);
    }

    fn reload_snapshot_with(&mut self, opts: SnapshotLoadOptions, cx: &mut Context<Self>) {
        self.reload_gen = self.reload_gen.wrapping_add(1);
        let gen = self.reload_gen;
        let start_detail_gen = self.detail_gen;
        let effective_opts = SnapshotLoadOptions {
            refresh_agents: opts.refresh_agents || self.active_view == ActiveView::Connect,
            refresh_organize: opts.refresh_organize,
        };
        let prev = PrevSnapshotCache {
            connect_agents: self.snapshot.connect_agents.clone(),
            cli_agents: self.snapshot.cli_agents.clone(),
            auto_organize_candidates: self.snapshot.auto_organize_candidates.clone(),
            orca_bot_names: self.snapshot.orca_bot_names.clone(),
        };
        let home = self.home.clone();
        let hp = self.home_paths.clone();
        let q = self.conv_search_query.clone();
        let starred = self.conv_starred_only;
        let include_subagents = self.conv_include_subagents;
        let handoff_first = self.conv_handoff_first;
        let src = self.conv_source_filter.clone();
        let proj_filter = self.conv_project_filter.clone();
        let sid = self.active_session_id.clone();
        let proj = Some(self.active_project.clone());
        let event_limit = self.conv_event_limit;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    load_snapshot_blocking(
                        &home,
                        &hp,
                        if q.trim().is_empty() { None } else { Some(q) },
                        starred,
                        include_subagents,
                        handoff_first,
                        src,
                        proj_filter,
                        sid,
                        proj,
                        event_limit,
                        effective_opts,
                        Some(&prev),
                    )
                })
                .await;
            if let Ok(mut snap) = res {
                let _ = this.update(cx, |app, cx| {
                    if app.reload_gen != gen {
                        return;
                    }
                    if app.detail_gen != start_detail_gen {
                        snap.active_detail = app.snapshot.active_detail.take();
                    }
                    app.last_seen_cache_event_id =
                        app.last_seen_cache_event_id.max(snap.latest_cache_event_id);
                    app.last_seen_event_id = app.last_seen_event_id.max(snap.latest_event_id);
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
        self.refresh_derived_caches();
        crate::tray::push_tray_snapshot(
            crate::tray::build_tray_snapshot_from_app(&self.snapshot, self.is_syncing),
            cx,
        );
        cx.notify();
    }

    pub fn refresh_sessions_async(&mut self, cx: &mut Context<Self>) {
        self.reload_snapshot(cx);
    }

    pub fn clear_conv_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conv_search_query.clear();
        self.conv_starred_only = false;
        self.conv_source_filter = None;
        self.conv_project_filter = None;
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
        if self.active_view != ActiveView::Conversations {
            self.set_view(ActiveView::Conversations);
        }
        self.reload_snapshot(cx);
    }

    pub fn toggle_conv_project_filter(&mut self, project: String, cx: &mut Context<Self>) {
        if self.conv_project_filter.as_deref() == Some(project.as_str()) {
            self.conv_project_filter = None;
        } else {
            self.conv_project_filter = Some(project);
        }
        if self.active_view == ActiveView::Transfer {
            self.set_view(ActiveView::Conversations);
        }
        self.reload_snapshot(cx);
    }

    pub fn select_conv_project_filter(&mut self, project: String, cx: &mut Context<Self>) {
        self.conv_project_filter = Some(project);
        self.project_picker_open = false;
        self.set_view(ActiveView::Conversations);
        self.reload_snapshot(cx);
    }

    fn reset_transfer_state_for_session_change(&mut self) {
        if let Some(cancel) = self.transfer_ai_cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        self.transfer_receipt = None;
        self.transfer_picked_events.clear();
        self.transfer_ai_summary = None;
        self.transfer_ai_error = None;
        self.transfer_ai_generating = false;
    }

    pub fn load_more_events(&mut self, cx: &mut Context<Self>) {
        let next = self
            .conv_event_limit
            .saturating_add(CONV_EVENT_PAGE)
            .min(50_000);
        if next == self.conv_event_limit {
            return;
        }
        self.conv_event_limit = next;
        self.load_session_detail_async(cx);
        cx.notify();
    }

    pub fn select_session(&mut self, sid: String, highlight: Option<i64>, cx: &mut Context<Self>) {
        self.active_session_id = Some(sid);
        self.highlight_event_id = highlight;
        self.conv_event_limit = CONV_EVENT_PAGE;
        self.conv_only_remembered = false;
        self.reset_transfer_state_for_session_change();
        self.load_session_detail_async(cx);
        cx.notify();
    }

    pub fn jump_to_session_event(&mut self, sid: String, eid: Option<i64>, cx: &mut Context<Self>) {
        self.set_view(ActiveView::Conversations);
        self.conv_starred_only = false;
        self.conv_source_filter = None;
        self.conv_project_filter = None;
        self.select_session(sid, eid, cx);
    }

    pub fn open_project(&mut self, project_id: String, tab: ProjectTab, cx: &mut Context<Self>) {
        let changed = self.active_project != project_id;
        let entering_project = self.active_view != ActiveView::Project;
        self.active_project = project_id;
        self.project_tab = tab;
        self.cache_scope = CacheScope::SingleProject;
        if entering_project || changed {
            self.cache_drill = CacheDrillLevel::Overview;
            self.cache_trace_event_id = None;
            self.cache_trace_result = None;
        }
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
        self.reload_snapshot(cx);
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

    #[allow(dead_code)]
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
                            t!("app.legacy_activated", count = n)
                        } else {
                            t!("app.legacy_dismissed", count = n)
                        };
                        app.show_toast_tone(msg, ToastTone::Ok, cx);
                        app.reload_snapshot(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(t!("app.bulk_failed", err = e), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_cache_hover_tier(
        &mut self,
        next: Option<CacheDrillLevel>,
        cx: &mut Context<Self>,
    ) {
        if self.cache_hover_tier != next {
            self.cache_prev_hover_tier = self.cache_hover_tier;
            self.cache_hover_tier = next;
            self.cache_hover_gen = self.cache_hover_gen.wrapping_add(1);
            cx.notify();
        }
    }

    pub fn open_project_at_tier(
        &mut self,
        project_id: String,
        tier: CacheDrillLevel,
        cx: &mut Context<Self>,
    ) {
        self.open_project(project_id, ProjectTab::Context, cx);
        self.cache_drill = tier;
        self.cache_drill_gen = self.cache_drill_gen.wrapping_add(1);
        if tier != CacheDrillLevel::Overview {
            self.cache_hover_tier = None;
            self.cache_prev_hover_tier = None;
        }
        if tier != CacheDrillLevel::L2 {
            self.cache_trace_event_id = None;
            self.cache_trace_result = None;
        }
        cx.notify();
    }

    pub fn set_cache_drill(&mut self, level: CacheDrillLevel, cx: &mut Context<Self>) {
        self.project_tab = ProjectTab::Context;
        self.cache_drill = level;
        self.cache_drill_gen = self.cache_drill_gen.wrapping_add(1);
        if level != CacheDrillLevel::Overview {
            self.cache_hover_tier = None;
            self.cache_prev_hover_tier = None;
        }
        if level != CacheDrillLevel::L2 {
            self.cache_trace_event_id = None;
            self.cache_trace_result = None;
        }
        cx.notify();
    }

    pub fn trace_memory_to_l2(
        &mut self,
        ev_id: Option<i64>,
        source_agent: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.project_tab = ProjectTab::Context;
        self.cache_drill = CacheDrillLevel::L2;
        self.cache_drill_gen = self.cache_drill_gen.wrapping_add(1);
        self.cache_hover_tier = None;
        self.cache_prev_hover_tier = None;
        self.cache_trace_event_id = ev_id;
        self.cache_trace_result = None;
        self.cache_l2_agent = source_agent
            .filter(|s| {
                matches!(
                    s.as_str(),
                    "claude" | "codex" | "dsh" | "antigravity" | "opencode" | "zcode"
                )
            })
            .unwrap_or_else(|| "all".to_string());
        if let Some(id) = ev_id {
            let home = self.home.clone();
            cx.spawn(async move |this, cx| {
                let hit = cx
                    .background_executor()
                    .spawn(async move {
                        let db = MemoryDb::open_home(&home).ok()?;
                        db.get_event_with_session(id).ok().flatten()
                    })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app.cache_trace_event_id == Some(id) {
                        app.cache_trace_result = hit;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub fn select_settings_anchor(&mut self, anchor: SettingsAnchor, cx: &mut Context<Self>) {
        self.settings_active_anchor = anchor;
        self.settings_anchor_from_click = true;
        self.pending_settings_scroll_anchor = Some((anchor, 3));
        cx.notify();
    }

    pub fn jump_to_settings_anchor(&mut self, anchor: SettingsAnchor, cx: &mut Context<Self>) {
        self.settings_search_query.clear();
        self.pending_clear_settings_search = true;
        self.settings_active_anchor = anchor;
        self.settings_anchor_from_click = true;
        self.pending_settings_scroll_anchor = Some((anchor, 6));
        self.set_view(ActiveView::Settings);
        cx.notify();
    }

    pub fn clear_settings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_search_query.clear();
        self.settings_anchor_from_click = false;
        self.settings_search_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        cx.notify();
    }

    pub fn copy_db_path(&mut self, cx: &mut Context<Self>) {
        let path = self.home.db_path().to_string_lossy().into_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
        self.show_toast_tone(t!("settings_ui.bak_copied_toast"), ToastTone::Ok, cx);
    }

    pub fn open_local_data_dir(&mut self, cx: &mut Context<Self>) {
        let dir = self.home.root().to_path_buf();
        if self.is_demo_mode {
            self.show_toast_tone(
                t!(
                    "settings_ui.bak_open_dir_demo",
                    path = dir.to_string_lossy()
                ),
                ToastTone::Info,
                cx,
            );
            return;
        }
        if let Err(err) = crate::paths::open_dir_in_file_manager(&dir) {
            self.show_toast_tone(
                t!("settings_ui.bak_open_dir_failed", err = err),
                ToastTone::Error,
                cx,
            );
        }
    }

    pub fn open_transfer_for_active(&mut self, cx: &mut Context<Self>) {
        self.transfer_receipt = None;
        if let Some(ref detail) = self.snapshot.active_detail {
            let sid = detail.session.session_id.as_str();
            if self
                .transfer_ai_summary
                .as_ref()
                .is_some_and(|s| s.session_id != sid)
            {
                if let Some(cancel) = self.transfer_ai_cancel.take() {
                    cancel.store(true, Ordering::SeqCst);
                }
                self.transfer_ai_summary = None;
                self.transfer_ai_error = None;
                self.transfer_ai_generating = false;
            }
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

    pub fn open_transfer_for_active_with_target(
        &mut self,
        target_agent: String,
        cx: &mut Context<Self>,
    ) {
        self.transfer_target_agent = target_agent.clone();
        self.transfer_mode = if matches!(target_agent.as_str(), "trae_cn" | "grok_bot") {
            TransferMode::Draft
        } else {
            TransferMode::Native
        };
        self.open_transfer_for_active(cx);
    }

    pub fn open_transfer_from_event(&mut self, up_to_event_id: i64, cx: &mut Context<Self>) {
        self.open_transfer_for_active(cx);
        let filtered: BTreeSet<i64> = self
            .transfer_picked_events
            .iter()
            .copied()
            .filter(|id| *id <= up_to_event_id)
            .collect();
        if !filtered.is_empty() {
            self.transfer_picked_events = filtered;
        }
        self.transfer_mode = TransferMode::Draft;
        cx.notify();
    }

    pub fn open_transfer_for_session(&mut self, session_id: String, cx: &mut Context<Self>) {
        self.reset_transfer_state_for_session_change();
        if let Some(s) = self
            .snapshot
            .sessions
            .iter()
            .find(|s| s.session_id == session_id)
        {
            if !s.project_path.is_empty() {
                self.transfer_target_dir = s.project_path.clone();
            }
            if !s.project.is_empty() {
                self.active_project = s.project.clone();
            }
        }
        self.active_session_id = Some(session_id);
        self.highlight_event_id = None;
        self.set_view(ActiveView::Transfer);
        self.reload_snapshot(cx);
        cx.notify();
    }

    pub fn launch_transfer_in_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(ref receipt) = self.transfer_receipt else {
            return;
        };
        let cmd = receipt.resume_command.clone();
        let dir = self.transfer_target_dir.clone();
        if self.is_demo_mode {
            self.show_toast_tone(
                t!("app.terminal_demo_cmd", cmd = cmd),
                ToastTone::Info,
                cx,
            );
            return;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    memory_core::launch_resume_in_terminal(&cmd, &dir)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => app.show_toast_tone(t!("app.terminal_opened"), ToastTone::Ok, cx),
                Err(e) => app.show_toast_tone(t!("app.terminal_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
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
                    app.show_toast(
                        if starred {
                            t!("app.star_added")
                        } else {
                            t!("app.star_removed")
                        },
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.star_failed", err = e), ToastTone::Error, cx),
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
                            t!("app.private_on")
                        } else {
                            t!("app.private_off")
                        },
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.private_failed", err = e), ToastTone::Error, cx),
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
                            anchors: Vec::new(),
                            superseded_by_id: None,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone(t!("app.memory_saved_autoload"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.memory_save_failed", err = e), ToastTone::Error, cx),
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
        let include_l0_brief = self.transfer_include_l0_brief;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    migrate_session_native_with_options(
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
                        include_l0_brief,
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_migrating = false;
                match res {
                    Ok(r) => {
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
                        app.show_toast_tone(t!("app.migration_done"), ToastTone::Ok, cx);
                        app.reload_snapshot(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(t!("app.migration_failed", err = e), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn launch_handoff_command(
        &mut self,
        cmd: String,
        project: String,
        cx: &mut Context<Self>,
    ) {
        let dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == project)
            .map(|p| p.project_path.clone())
            .unwrap_or_default();
        if self.is_demo_mode {
            self.show_toast_tone(
                t!("app.terminal_demo_cmd", cmd = cmd),
                ToastTone::Info,
                cx,
            );
            return;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { memory_core::launch_resume_in_terminal(&cmd, &dir) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => app.show_toast_tone(t!("app.terminal_opened"), ToastTone::Ok, cx),
                Err(e) => app.show_toast_tone(t!("app.terminal_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn toggle_handoff_active_next(
        &mut self,
        handoff_id: String,
        active: bool,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    set_handoff_active_next(&db, &handoff_id, active)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(true) => {
                    app.show_toast_tone(
                        if active {
                            t!("app.handoff_autoinject_on")
                        } else {
                            t!("app.handoff_autoinject_off")
                        },
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Ok(false) => {
                    app.show_toast_tone(t!("app.handoff_not_found"), ToastTone::Warn, cx);
                }
                Err(e) => {
                    app.show_toast_tone(t!("app.handoff_autoinject_failed", err = e), ToastTone::Error, cx);
                }
            });
        })
        .detach();
    }

    pub fn delete_handoff_action(&mut self, handoff_id: String, cx: &mut Context<Self>) {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let db = MemoryDb::open_home(&home)?;
                    delete_handoff(&db, &handoff_id)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(true) => {
                    app.show_toast_tone(t!("app.handoff_deleted"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Ok(false) => {
                    app.show_toast_tone(t!("app.handoff_not_found"), ToastTone::Warn, cx);
                }
                Err(e) => {
                    app.show_toast_tone(t!("app.handoff_delete_failed", err = e), ToastTone::Error, cx);
                }
            });
        })
        .detach();
    }

    pub fn cancel_transfer_ai_summary(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.transfer_ai_cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        self.transfer_ai_generating = false;
        self.show_toast_tone(t!("transfer.ai_summary_cancelled"), ToastTone::Info, cx);
        cx.notify();
    }

    pub fn generate_transfer_ai_summary(&mut self, cx: &mut Context<Self>) {
        if self.transfer_ai_generating {
            return;
        }
        let Some(detail) = self.snapshot.active_detail.as_ref() else {
            return;
        };
        let session = detail.session.clone();
        let all_text_ids: Vec<i64> = detail
            .events
            .iter()
            .filter(|e| is_text_turn(e))
            .map(|e| e.id)
            .collect();
        let picked: Vec<i64> = all_text_ids
            .iter()
            .copied()
            .filter(|id| self.transfer_picked_events.contains(id))
            .collect();
        if picked.is_empty() {
            return;
        }

        if self.is_demo_mode {
            let demo = demo_ai_handoff_summary(&session, picked.len());
            self.transfer_ai_error = None;
            self.transfer_ai_summary = Some(demo.clone());
            self.show_toast_tone(
                t!("transfer.ai_summary_generated", redacted = demo.secrets_redacted),
                ToastTone::Ok,
                cx,
            );
            cx.notify();
            return;
        }

        let selected_event_ids = if picked.len() == all_text_ids.len() {
            None
        } else {
            Some(picked)
        };
        let req = HandoffSummaryRequest {
            session_id: session.session_id.clone(),
            selected_event_ids,
            include_memories: self.transfer_include_memories,
            include_project_path: self.transfer_include_path,
            include_origin_path: self.transfer_include_origin_path,
            next_question: (!self.transfer_next_question.trim().is_empty())
                .then(|| self.transfer_next_question.clone()),
            ai_config_id: None,
            cli_agent_id: None,
            locale: memory_core::current_app_locale().as_code().to_string(),
        };
        let expected_sid = session.session_id.clone();
        let home = self.home.clone();
        let cfg = self.snapshot.config.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        self.transfer_ai_cancel = Some(cancel.clone());
        self.transfer_ai_generating = true;
        self.transfer_ai_error = None;
        cx.notify();

        let (tx, rx) = mpsc::channel::<memory_core::Result<HandoffSummaryResult>>();
        std::thread::spawn(move || {
            let res = MemoryDb::open_home(&home)
                .and_then(|db| generate_ai_handoff_summary(&db, &cfg, &req, cancel_bg));
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let Ok(res) = rx.try_recv() else {
                    continue;
                };
                let _ = this.update(cx, |app, cx| {
                    let current_sid = app
                        .snapshot
                        .active_detail
                        .as_ref()
                        .map(|d| d.session.session_id.as_str())
                        .or(app.active_session_id.as_deref());
                    if current_sid != Some(expected_sid.as_str()) {
                        return;
                    }
                    let was_cancelled = cancel.load(Ordering::SeqCst);
                    app.transfer_ai_cancel = None;
                    app.transfer_ai_generating = false;
                    match res {
                        Ok(out) => {
                            app.transfer_ai_error = None;
                            app.transfer_ai_summary = Some(TransferAiSummaryState {
                                session_id: out.session_id,
                                markdown: out.markdown,
                                engine_label: out.engine_label,
                                events_used: out.events_used,
                                secrets_redacted: out.secrets_redacted,
                                elapsed_ms: out.elapsed_ms,
                            });
                            app.show_toast_tone(
                                t!("transfer.ai_summary_generated", redacted = out.secrets_redacted),
                                ToastTone::Ok,
                                cx,
                            );
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            if was_cancelled || msg.to_ascii_lowercase().contains("cancel") {
                                app.show_toast_tone(
                                    t!("transfer.ai_summary_cancelled"),
                                    ToastTone::Info,
                                    cx,
                                );
                            } else {
                                app.transfer_ai_error = Some(
                                    t!("transfer.ai_summary_failed", err = msg).into_owned(),
                                );
                            }
                        }
                    }
                    cx.notify();
                });
                break;
            }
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
        let active_session = self.snapshot.active_detail.as_ref().map(|d| &d.session);
        let project = active_session
            .map(|s| s.project.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.active_project.clone());
        let draft_title = active_session
            .map(|s| s.title.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| t!("app.handoff_default_title", project = project.as_str()).into_owned());
        let target_agent = self.transfer_target_agent.clone();
        let session_ids: Vec<String> = self.active_session_id.clone().into_iter().collect();
        let repo_dir = if export_repo_file {
            active_session
                .map(|s| s.project_path.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    self.snapshot
                        .projects
                        .iter()
                        .find(|p| p.project == project)
                        .map(|p| p.project_path.clone())
                        .filter(|s| !s.is_empty())
                })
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
                            title: Some(draft_title),
                            target_agent,
                            session_ids,
                            event_ids: vec![],
                            memory_ids: vec![],
                            next_steps: None,
                            include_open_questions: false,
                        },
                    )?;
                    draft.content_md = memory_core::redact_secrets(&content_md);
                    draft.token_estimate = memory_core::estimate_tokens(&draft.content_md);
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
                    let msg = if export_repo_file {
                        t!("app.handoff_exported_repo")
                    } else {
                        t!("app.handoff_saved_next")
                    };
                    app.show_toast_tone(msg, ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => {
                    app.show_toast_tone(t!("app.handoff_save_failed", err = e), ToastTone::Error, cx);
                }
            });
        })
        .detach();
    }

    #[allow(dead_code)]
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
                            (true, n) if n > 0 => t!("app.distill_brief_and_cards", count = n),
                            (true, _) => t!("app.distill_brief_only"),
                            (false, n) if n > 0 => t!("app.distill_cards_only", count = n),
                            _ => t!("app.distill_none"),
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
                        app.show_toast_tone(t!("app.distill_failed", err = e), ToastTone::Error, cx);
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
                    app.show_toast_tone(t!("app.brief_saved"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.brief_save_failed", err = e), ToastTone::Error, cx),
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
                    app.show_toast_tone(t!("app.brief_cleared"), ToastTone::Info, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.brief_clear_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn toggle_memory_autoload(
        &mut self,
        mem_id: String,
        auto_load: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(mem) = self
            .snapshot
            .all_memories
            .iter()
            .find(|m| m.id == mem_id)
            .cloned()
        else {
            return;
        };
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
                            anchors: mem.anchors,
                            superseded_by_id: mem.superseded_by_id,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => app.reload_snapshot(cx),
                Err(e) => app.show_toast_tone(t!("app.update_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    pub fn open_context_preview_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let proj = self.active_project.clone();
        let brief = self.project_brief_input.read(cx).value().to_string();
        let mut md = t!("app.opening_ctx_heading", project = proj).into_owned();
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
                md.push_str(&t!("app.opening_ctx_prefs"));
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
            t!("app.opening_ctx_preview_title", project = proj).into_owned(),
            t!("app.opening_ctx_preview_desc").into_owned(),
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
            self.show_toast_tone(t!("app.export_no_repo"), ToastTone::Warn, cx);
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
                    t!(
                        "app.export_synced",
                        files = rep.files_written.len(),
                        cards = rep.card_count
                    ),
                    ToastTone::Ok,
                    cx,
                ),
                Err(e) => app.show_toast_tone(t!("app.export_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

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
                    app.show_toast_tone(t!("app.approved_memory"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.op_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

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
                        ConflictResolution::Replace => t!("app.conflict_replaced"),
                        ConflictResolution::Merge => t!("app.conflict_merged"),
                        ConflictResolution::KeepExisting => t!("app.conflict_kept"),
                    };
                    app.show_toast_tone(label, ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.conflict_failed", err = e), ToastTone::Error, cx),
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
                        t!("app.memory_removed_autoload")
                    } else {
                        t!("app.memory_dismissed")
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
                Err(e) => app.show_toast_tone(t!("app.archive_failed", err = e), ToastTone::Error, cx),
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
                                anchors: mem.anchors,
                                superseded_by_id: mem.superseded_by_id,
                            },
                        )?;
                    }
                    Ok::<(), memory_core::MemoryError>(())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(_) => {
                    app.show_toast_tone(t!("app.memory_restored"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.undo_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Connect Center actions
    // -----------------------------------------------------------------------
    pub fn select_connect_agent(&mut self, agent_id: String, cx: &mut Context<Self>) {
        self.connect_agent_id = agent_id;
        self.connect_scope = ConnectScope::FullArchive;
        self.connect_ping = None;
        self.connect_diff_open = false;
        self.connect_diff_batch = false;
        self.refresh_connect_preview(cx);
        cx.notify();
    }

    pub fn open_single_diff_modal(&mut self, cx: &mut Context<Self>) {
        self.connect_diff_batch = false;
        self.connect_diff_open = true;
        self.connect_diff_gen = self.connect_diff_gen.wrapping_add(1);
        let matches = self
            .connect_preview
            .as_ref()
            .is_some_and(|pv| pv.agent == self.connect_agent_id && pv.scope == self.connect_scope);
        if !matches {
            self.refresh_connect_preview(cx);
        }
        cx.notify();
    }

    pub fn open_batch_diff_modal(&mut self, cx: &mut Context<Self>) {
        self.connect_diff_batch = true;
        self.connect_diff_open = true;
        self.connect_diff_gen = self.connect_diff_gen.wrapping_add(1);
        self.refresh_batch_diff(cx);
    }

    pub fn refresh_connect_preview(&mut self, cx: &mut Context<Self>) {
        let supports_mcp = self
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == self.connect_agent_id)
            .map(|a| a.mcp_supported)
            .unwrap_or(true);
        if !supports_mcp {
            self.connect_preview = None;
            cx.notify();
            return;
        }
        let hp = self.home_paths.clone();
        let agent = self.connect_agent_id.clone();
        let agent_key = agent.clone();
        let scope = self.connect_scope;
        let project_dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == self.active_project)
            .map(|p| p.project_path.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(".".into()));

        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        cx.spawn(async move |this, cx| {
            let preview = cx
                .background_executor()
                .spawn(async move {
                    preview_mcp_patch(&hp, &agent, scope, project_dir.as_deref(), &mrecall_bin)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.connect_agent_id == agent_key && app.connect_scope == scope {
                    app.connect_preview = Some(ConnectPreviewData {
                        agent: agent_key,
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
        let scope = self.connect_scope;
        let cached_preview = self
            .connect_preview
            .as_ref()
            .filter(|p| p.agent == agent && p.scope == scope)
            .and_then(|p| p.preview.as_ref().ok())
            .cloned();
        let project_dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == self.active_project)
            .map(|p| p.project_path.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(".".into()));
        self.connect_applying = true;
        self.connect_writing_agents.insert(agent.clone());
        cx.notify();
        let backups = self.home.backups_dir();
        let hp = self.home_paths.clone();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        let has_hook = self
            .snapshot
            .connect_agents
            .iter()
            .any(|a| a.agent == agent && a.hook_supported && a.hook_enabled);
        let agent_bg = agent.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let preview = match cached_preview {
                        Some(p) => p,
                        None => preview_mcp_patch(
                            &hp,
                            &agent_bg,
                            scope,
                            project_dir.as_deref(),
                            &mrecall_bin,
                        )?,
                    };
                    let applied = apply_mcp_patch(&backups, &preview)?;
                    let hook_err = if has_hook {
                        refresh_agent_hook_binary(&hp, &backups, &agent_bg, &mrecall_bin)
                            .err()
                            .map(|e| e.to_string())
                    } else {
                        None
                    };
                    Ok::<_, memory_core::MemoryError>((applied, hook_err))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_applying = false;
                app.connect_writing_agents.remove(&agent);
                match res {
                    Ok((r, hook_err)) => {
                        app.connect_diff_open = false;
                        app.connect_diff_batch = false;
                        if let Some(err) = hook_err {
                            app.show_toast_tone(
                                t!("app.repair_hook_warn", err = err),
                                ToastTone::Warn,
                                cx,
                            );
                        } else {
                            let msg = if r.backup_path.is_some() {
                                t!("app.mcp_written_backup")
                            } else {
                                t!("app.mcp_written")
                            };
                            app.show_toast_tone(msg, ToastTone::Ok, cx);
                        }
                        app.reload_snapshot(cx);
                        app.refresh_connect_preview(cx);
                        app.refresh_uninstall_plan(cx);
                    }
                    Err(e) => app.show_toast_tone(t!("app.write_failed", err = e), ToastTone::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn connect_agent_all(&mut self, agent: String, cx: &mut Context<Self>) {
        if self.connect_applying {
            return;
        }
        let Some(status) = self
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == agent)
            .cloned()
        else {
            return;
        };
        if !status.detected {
            return;
        }
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        let skill_src =
            resolve_bundled_skill_path().unwrap_or_else(|| ensure_demo_skill_source(&self.home));
        let agent_key = agent.clone();
        self.connect_applying = true;
        self.connect_writing_agents.insert(agent.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut failures = Vec::new();
                    if status.mcp_supported {
                        if let Err(e) = preview_mcp_patch(
                            &hp,
                            &agent,
                            ConnectScope::FullArchive,
                            None,
                            &mrecall_bin,
                        )
                        .and_then(|preview| apply_mcp_patch(&backups, &preview))
                        {
                            failures.push(format!("MCP: {e}"));
                        }
                    }
                    if status.skill_supported {
                        if let Err(e) = install_skill(&hp, &skill_src, &agent, &backups) {
                            failures.push(format!("Skill: {e}"));
                        }
                    }
                    if status.hook_supported {
                        if let Err(e) =
                            set_hook_enabled_with_bin(&hp, &backups, &agent, true, &mrecall_bin)
                        {
                            failures.push(format!("Hooks: {e}"));
                        }
                    }
                    if failures.is_empty() {
                        Ok::<(), memory_core::MemoryError>(())
                    } else {
                        Err(memory_core::MemoryError::Config(failures.join("; ")))
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_applying = false;
                app.connect_writing_agents.remove(&agent_key);
                match res {
                    Ok(()) => {
                        app.connect_diff_open = false;
                        app.connect_diff_batch = false;
                        app.show_toast_tone(
                            t!("app.connect_agent_done", agent = &agent_key),
                            ToastTone::Ok,
                            cx,
                        );
                        app.reload_snapshot(cx);
                        app.refresh_connect_preview(cx);
                        app.refresh_uninstall_plan(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(t!("app.write_failed", err = e), ToastTone::Error, cx)
                    }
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
        let agent = self.connect_agent_id.clone();
        let agent_key = agent.clone();
        self.connect_pinging = true;
        self.connect_pinging_agents.insert(agent_key.clone());
        cx.notify();
        let hp = self.home_paths.clone();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    test_agent_mcp_connection(&hp, &agent, &mrecall_bin, Duration::from_secs(3))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_pinging = false;
                app.connect_pinging_agents.remove(&agent_key);
                match res {
                    Ok(p) => {
                        if p.ok {
                            app.connect_latency_ms.insert(agent_key.clone(), p.latency_ms);
                        } else {
                            app.connect_latency_ms.remove(&agent_key);
                        }
                        app.connect_ping = Some(p);
                    }
                    Err(e) => {
                        app.connect_latency_ms.remove(&agent_key);
                        app.show_toast_tone(t!("app.ping_failed", err = e), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn repair_agent_connection(&mut self, agent: String, cx: &mut Context<Self>) {
        if self.connect_applying {
            return;
        }
        let Some(status) = self
            .snapshot
            .connect_agents
            .iter()
            .find(|a| a.agent == agent)
            .cloned()
        else {
            return;
        };
        let scope = scope_from_agent_status(&status);
        let project_dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == self.active_project)
            .map(|p| p.project_path.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(".".into()));
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        let repair_mcp = status.mcp_supported && (status.mcp_configured || !status.mcp_binary_valid);
        let repair_hook = status.hook_supported && status.hook_enabled;
        let agent_bg = agent.clone();

        self.connect_applying = true;
        self.connect_writing_agents.insert(agent.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if repair_mcp {
                        let preview = preview_mcp_patch(
                            &hp,
                            &agent_bg,
                            scope,
                            project_dir.as_deref(),
                            &mrecall_bin,
                        )?;
                        apply_mcp_patch(&backups, &preview)?;
                    }
                    if repair_hook {
                        refresh_agent_hook_binary(&hp, &backups, &agent_bg, &mrecall_bin)?;
                    }
                    Ok::<(), memory_core::MemoryError>(())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_applying = false;
                app.connect_writing_agents.remove(&agent);
                match res {
                    Ok(()) => {
                        app.show_toast_tone(
                            t!(
                                "app.repair_done",
                                agent = crate::theme::agent_short_name(&agent)
                            ),
                            ToastTone::Ok,
                            cx,
                        );
                        app.reload_snapshot(cx);
                        app.refresh_connect_preview(cx);
                        app.refresh_uninstall_plan(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(
                            t!("app.repair_failed", err = e),
                            ToastTone::Error,
                            cx,
                        );
                    }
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
        let agent_key = agent.clone();
        self.connect_writing_agents.insert(agent_key.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { install_skill(&hp, &skill_src, &agent, &backups) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_writing_agents.remove(&agent_key);
                match res {
                    Ok(_) => {
                        app.show_toast_tone(t!("app.skill_installed"), ToastTone::Ok, cx);
                        app.reload_snapshot(cx);
                        app.refresh_uninstall_plan(cx);
                    }
                    Err(e) => app.show_toast_tone(
                        t!("app.skill_install_failed", err = e),
                        ToastTone::Error,
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_batch_connect_modal(&mut self, cx: &mut Context<Self>) {
        let plan = build_batch_connect_plan_filtered(
            &self.snapshot.connect_agents,
            &self.connect_batch_selected,
            Some(ConnectScope::FullArchive),
        );
        if plan.items.is_empty() {
            self.show_toast_tone(t!("app.batch_connect_empty"), ToastTone::Info, cx);
            return;
        }
        self.connect_batch_gen = self.connect_batch_gen.wrapping_add(1);
        self.connect_batch_open = true;
        cx.notify();
    }

    pub fn run_batch_connect(&mut self, cx: &mut Context<Self>) {
        if self.connect_batch_running || self.connect_applying {
            return;
        }
        let plan = build_batch_connect_plan_filtered(
            &self.snapshot.connect_agents,
            &self.connect_batch_selected,
            Some(ConnectScope::FullArchive),
        );
        if plan.items.is_empty() {
            self.connect_batch_open = false;
            cx.notify();
            return;
        }
        let writing_ids: Vec<String> = plan.items.iter().map(|i| i.agent.clone()).collect();
        for id in &writing_ids {
            self.connect_writing_agents.insert(id.clone());
        }
        self.connect_batch_running = true;
        self.connect_applying = true;
        cx.notify();

        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        let skill_src =
            resolve_bundled_skill_path().unwrap_or_else(|| ensure_demo_skill_source(&self.home));
        let project_dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == self.active_project)
            .map(|p| p.project_path.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(".".into()));

        cx.spawn(async move |this, cx| {
            let (ok_count, failures) = cx
                .background_executor()
                .spawn(async move {
                    let mut ok_count = 0usize;
                    let mut failures: Vec<(String, String)> = Vec::new();
                    for item in plan.items {
                        let mut item_err: Option<String> = None;
                        if item.do_mcp {
                            let scope = item.target_scope;
                            let pd = if scope == ConnectScope::ProjectScoped {
                                project_dir.as_deref()
                            } else {
                                None
                            };
                            match preview_mcp_patch(&hp, &item.agent, scope, pd, &mrecall_bin)
                                .and_then(|p| apply_mcp_patch(&backups, &p))
                            {
                                Ok(_) => {}
                                Err(e) => {
                                    item_err = Some(format!("MCP: {e}"));
                                }
                            }
                        }
                        if item.do_skill {
                            if let Err(e) = install_skill(&hp, &skill_src, &item.agent, &backups) {
                                item_err.get_or_insert_with(|| format!("Skill: {e}"));
                            }
                        }
                        if item.do_hooks {
                            let hook_res = if item.repair_hooks {
                                refresh_agent_hook_binary(&hp, &backups, &item.agent, &mrecall_bin)
                                    .map(|_| ())
                            } else {
                                set_hook_enabled_with_bin(
                                    &hp,
                                    &backups,
                                    &item.agent,
                                    true,
                                    &mrecall_bin,
                                )
                                .map(|_| ())
                            };
                            if let Err(e) = hook_res {
                                item_err.get_or_insert_with(|| format!("Hooks: {e}"));
                            }
                        }
                        if let Some(err) = item_err {
                            failures.push((item.display_name, err));
                        } else {
                            ok_count += 1;
                        }
                    }
                    (ok_count, failures)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.connect_batch_running = false;
                app.connect_applying = false;
                app.connect_batch_open = false;
                app.connect_diff_open = false;
                app.connect_diff_batch = false;
                app.connect_batch_diff = None;
                app.connect_batch_diff_loading = false;
                for id in &writing_ids {
                    app.connect_writing_agents.remove(id);
                }
                if failures.is_empty() {
                    app.show_toast_tone(
                        t!("app.batch_connect_done", count = ok_count),
                        ToastTone::Ok,
                        cx,
                    );
                } else if ok_count == 0 {
                    let first = &failures[0];
                    app.show_toast_tone(
                        t!(
                            "app.batch_connect_failed",
                            err = format!("{}: {}", first.0, first.1)
                        ),
                        ToastTone::Error,
                        cx,
                    );
                } else {
                    let first = &failures[0];
                    app.show_toast_tone(
                        t!(
                            "app.batch_connect_partial",
                            ok = ok_count,
                            fail = failures.len(),
                            err = format!("{}: {}", first.0, first.1)
                        ),
                        ToastTone::Warn,
                        cx,
                    );
                }
                app.reload_snapshot(cx);
                app.refresh_connect_preview(cx);
                app.refresh_uninstall_plan(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_agent_hook(&mut self, agent: String, enabled: bool, cx: &mut Context<Self>) {
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        let agent_key = agent.clone();
        self.connect_writing_agents.insert(agent_key.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    set_hook_enabled_with_bin(&hp, &backups, &agent, enabled, &mrecall_bin)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_writing_agents.remove(&agent_key);
                match res {
                    Ok(_) => {
                        app.show_toast_tone(
                            if enabled {
                                t!("app.hooks_enabled")
                            } else {
                                t!("app.hooks_disabled")
                            },
                            ToastTone::Ok,
                            cx,
                        );
                        app.reload_snapshot(cx);
                        app.refresh_uninstall_plan(cx);
                    }
                    Err(e) => app.show_toast_tone(
                        t!("app.hooks_toggle_failed", err = e),
                        ToastTone::Error,
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_batch_connections(&mut self, selected_only: bool, cx: &mut Context<Self>) {
        if self.connect_batch_pinging || self.connect_pinging {
            return;
        }
        let targets: Vec<String> = self
            .snapshot
            .connect_agents
            .iter()
            .filter(|a| {
                a.detected
                    && a.mcp_supported
                    && (!selected_only || self.connect_batch_selected.contains(&a.agent))
            })
            .map(|a| a.agent.clone())
            .collect();
        if targets.is_empty() {
            return;
        }
        let total = targets.len();
        self.connect_batch_pinging = true;
        for id in &targets {
            self.connect_pinging_agents.insert(id.clone());
        }
        cx.notify();
        let hp = self.home_paths.clone();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    let mut latencies: Vec<(String, Option<u64>)> = Vec::new();
                    for agent in targets {
                        let ms = test_agent_mcp_connection(
                            &hp,
                            &agent,
                            &mrecall_bin,
                            Duration::from_secs(3),
                        )
                        .ok()
                        .filter(|p| p.ok)
                        .map(|p| p.latency_ms);
                        latencies.push((agent, ms));
                    }
                    latencies
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_batch_pinging = false;
                let mut ok = 0usize;
                for (agent, ms_opt) in &results {
                    app.connect_pinging_agents.remove(agent);
                    if let Some(ms) = ms_opt {
                        app.connect_latency_ms.insert(agent.clone(), *ms);
                        ok += 1;
                    } else {
                        app.connect_latency_ms.remove(agent);
                    }
                }
                if ok == 0 {
                    app.show_toast_tone(
                        t!("app.batch_ping_failed").to_string(),
                        ToastTone::Warn,
                        cx,
                    );
                } else {
                    app.show_toast_tone(
                        t!("app.batch_ping_done", ok = ok, total = total).to_string(),
                        ToastTone::Ok,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_batch_diff(&mut self, cx: &mut Context<Self>) {
        self.connect_batch_diff_loading = true;
        self.connect_batch_diff = None;
        cx.notify();
        let agents: Vec<(String, String, String)> = self
            .snapshot
            .connect_agents
            .iter()
            .filter(|a| {
                a.detected && a.mcp_supported && self.connect_batch_selected.contains(&a.agent)
            })
            .map(|a| (a.agent.clone(), a.display_name.clone(), a.config_path.clone()))
            .collect();
        let scope = ConnectScope::FullArchive;
        let project_dir = self
            .snapshot
            .projects
            .iter()
            .find(|p| p.project == self.active_project)
            .map(|p| p.project_path.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(".".into()));
        let hp = self.home_paths.clone();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut out = String::new();
                    let mut failures: Vec<String> = Vec::new();
                    for (agent, name, path) in agents {
                        let pd = if scope == ConnectScope::ProjectScoped {
                            project_dir.as_deref()
                        } else {
                            None
                        };
                        match preview_mcp_patch(&hp, &agent, scope, pd, &mrecall_bin) {
                            Ok(preview) => {
                                out.push_str(&format!("### {name} · {path}\n"));
                                let diff = preview.unified_diff.trim();
                                if diff.is_empty() {
                                    out.push_str(&t!("connect.diff_none"));
                                } else {
                                    out.push_str(diff);
                                }
                                out.push_str("\n\n");
                            }
                            Err(e) => failures.push(format!("{name}: {e}")),
                        }
                    }
                    if out.trim().is_empty() && !failures.is_empty() {
                        Err(failures.join("; "))
                    } else {
                        Ok(out.trim_end().to_string())
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_batch_diff_loading = false;
                app.connect_batch_diff = Some(res);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn sync_batch_skills(&mut self, cx: &mut Context<Self>) {
        if self.connect_batch_running {
            return;
        }
        let targets: Vec<String> = self
            .snapshot
            .connect_agents
            .iter()
            .filter(|a| {
                a.detected && a.skill_supported && self.connect_batch_selected.contains(&a.agent)
            })
            .map(|a| a.agent.clone())
            .collect();
        if targets.is_empty() {
            return;
        }
        let writing_ids = targets.clone();
        for id in &writing_ids {
            self.connect_writing_agents.insert(id.clone());
        }
        self.connect_batch_running = true;
        cx.notify();
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let skill_src =
            resolve_bundled_skill_path().unwrap_or_else(|| ensure_demo_skill_source(&self.home));
        cx.spawn(async move |this, cx| {
            let (ok, first_err) = cx
                .background_executor()
                .spawn(async move {
                    let mut ok = 0usize;
                    let mut first_err: Option<String> = None;
                    for agent in targets {
                        match install_skill(&hp, &skill_src, &agent, &backups) {
                            Ok(_) => ok += 1,
                            Err(e) => {
                                first_err.get_or_insert_with(|| e.to_string());
                            }
                        }
                    }
                    (ok, first_err)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_batch_running = false;
                for id in &writing_ids {
                    app.connect_writing_agents.remove(id);
                }
                match first_err {
                    Some(err) => app.show_toast_tone(
                        t!("app.batch_skill_failed", ok = ok, err = err).to_string(),
                        if ok == 0 {
                            ToastTone::Error
                        } else {
                            ToastTone::Warn
                        },
                        cx,
                    ),
                    None => app.show_toast_tone(
                        t!("app.batch_skill_done", count = ok).to_string(),
                        ToastTone::Ok,
                        cx,
                    ),
                }
                app.reload_snapshot(cx);
                app.refresh_uninstall_plan(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_batch_hooks(&mut self, enable: bool, cx: &mut Context<Self>) {
        if self.connect_batch_running {
            return;
        }
        let targets: Vec<String> = self
            .snapshot
            .connect_agents
            .iter()
            .filter(|a| {
                a.detected
                    && a.hook_supported
                    && a.hook_enabled != enable
                    && self.connect_batch_selected.contains(&a.agent)
            })
            .map(|a| a.agent.clone())
            .collect();
        if targets.is_empty() {
            self.show_toast_tone(
                t!("app.batch_hooks_noop").to_string(),
                ToastTone::Info,
                cx,
            );
            return;
        }
        let writing_ids = targets.clone();
        for id in &writing_ids {
            self.connect_writing_agents.insert(id.clone());
        }
        self.connect_batch_running = true;
        cx.notify();
        let hp = self.home_paths.clone();
        let backups = self.home.backups_dir();
        let mrecall_bin = resolve_connect_mrecall(&self.home, self.is_demo_mode);
        cx.spawn(async move |this, cx| {
            let (ok, first_err) = cx
                .background_executor()
                .spawn(async move {
                    let mut ok = 0usize;
                    let mut first_err: Option<String> = None;
                    for agent in targets {
                        match set_hook_enabled_with_bin(&hp, &backups, &agent, enable, &mrecall_bin)
                        {
                            Ok(_) => ok += 1,
                            Err(e) => {
                                first_err.get_or_insert_with(|| e.to_string());
                            }
                        }
                    }
                    (ok, first_err)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.connect_batch_running = false;
                for id in &writing_ids {
                    app.connect_writing_agents.remove(id);
                }
                match first_err {
                    Some(err) => app.show_toast_tone(
                        t!("app.batch_hooks_failed", ok = ok, err = err).to_string(),
                        if ok == 0 {
                            ToastTone::Error
                        } else {
                            ToastTone::Warn
                        },
                        cx,
                    ),
                    None => app.show_toast_tone(
                        t!("app.batch_hooks_done", count = ok).to_string(),
                        ToastTone::Ok,
                        cx,
                    ),
                }
                app.reload_snapshot(cx);
                app.refresh_uninstall_plan(cx);
                cx.notify();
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
                            app.show_toast_tone(t!("app.sync_privacy_paused"), ToastTone::Warn, cx);
                        } else {
                            app.show_toast_tone(
                                t!(
                                    "app.sync_done",
                                    inserted = rep.total_inserted,
                                    ignored = rep.total_ignored
                                ),
                                ToastTone::Ok,
                                cx,
                            );
                        }
                        app.reload_snapshot_with(
                            SnapshotLoadOptions {
                                refresh_agents: false,
                                refresh_organize: true,
                            },
                            cx,
                        );
                        app.schedule_auto_organize_check(20, cx);
                    }
                    Err(e) => app.show_toast_tone(t!("app.sync_failed", err = e), ToastTone::Error, cx),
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
                            t!(
                                "app.rescan_done",
                                agent = crate::theme::agent_short_name(&src),
                                inserted = st.events_inserted
                            ),
                            ToastTone::Ok,
                            cx,
                        );
                        app.reload_snapshot_with(
                            SnapshotLoadOptions {
                                refresh_agents: false,
                                refresh_organize: true,
                            },
                            cx,
                        );
                    }
                    Err(e) => app.show_toast_tone(t!("app.rescan_failed", err = e), ToastTone::Error, cx),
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
                        let platform_hint = t!("app.uninstall_hint_macos");
                        #[cfg(target_os = "windows")]
                        let platform_hint = t!("app.uninstall_hint_windows");
                        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                        let platform_hint = t!("app.uninstall_hint_linux");

                        let data_note = if report.data_purged {
                            t!("app.uninstall_data_purged")
                        } else {
                            t!("app.uninstall_data_kept")
                        };
                        let warn_note = if report.warnings.is_empty() {
                            String::new()
                        } else {
                            t!("app.uninstall_warn_more", count = report.warnings.len())
                                .into_owned()
                        };
                        let summary = t!(
                            "app.uninstall_summary",
                            agents = report.agents_cleaned.len(),
                            cli = report.cli_links_removed.len(),
                            warn_note = warn_note,
                            data_note = data_note,
                            platform_hint = platform_hint
                        )
                        .into_owned();
                        app.uninstall_completed_hint = Some(summary.clone());
                        app.show_toast_tone(
                            if report.warnings.is_empty() {
                                t!("app.uninstall_done", data_note = data_note).into_owned()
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
                            app.refresh_uninstall_plan(cx);
                            app.snapshot.config.watch_enabled = false;
                            app.snapshot.overview.db_size_bytes = 0;
                        } else {
                            app.reload_snapshot(cx);
                            app.refresh_uninstall_plan(cx);
                        }
                    }
                    Err(e) => {
                        app.show_toast_tone(t!("app.uninstall_failed", err = e), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_watcher(&mut self) {
        self._watcher = if !self.is_demo_mode
            && self.snapshot.config.watch_enabled
            && !self.snapshot.config.privacy_paused
        {
            start_watcher_safe(
                &self.adapter_roots,
                &self.snapshot.config,
                &self.snapshot.registered_sources,
                self.pending_watch_paths.clone(),
                self.wake_signal.clone(),
            )
        } else {
            None
        };
    }

    pub fn set_watch_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.watch_enabled = enabled;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.save_config_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.refresh_watcher();
        self.refresh_uninstall_plan(cx);
        self.show_toast(
            if enabled {
                t!("app.watch_enabled")
            } else {
                t!("app.watch_disabled")
            },
            cx,
        );
        cx.notify();
    }

    pub fn set_privacy_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.privacy_paused = paused;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.save_config_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.refresh_watcher();
        if !paused {
            self.db_signal_dirty.store(true, Ordering::Release);
            self.wake_signal.notify();
        }
        self.show_toast_tone(
            if paused {
                t!("app.privacy_paused_on")
            } else {
                t!("app.privacy_paused_off")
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
            self.show_toast_tone(t!("app.custom_src_path_empty"), ToastTone::Warn, cx);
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
                    let (inserted, ignored) = import_generic_file(&db, &path, &label)?;
                    let sources = db.list_registered_sources().ok();
                    Ok::<_, memory_core::MemoryError>((inserted, ignored, sources))
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok((inserted, _ignored, sources)) => {
                    if let Some(s) = sources {
                        app.snapshot.registered_sources = s;
                    }
                    app.refresh_watcher();
                    app.show_toast_tone(
                        t!("app.custom_src_imported", count = inserted),
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.import_failed", err = e), ToastTone::Error, cx),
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
                    db.remove_registered_source(&id)?;
                    Ok::<_, memory_core::MemoryError>(db.list_registered_sources().ok())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(sources) => {
                    if let Some(s) = sources {
                        app.snapshot.registered_sources = s;
                    }
                    app.refresh_watcher();
                    app.show_toast(t!("app.custom_src_removed"), cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.remove_failed", err = e), ToastTone::Error, cx),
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
                    t!(
                        "app.backup_saved",
                        name = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("backup.db")
                    ),
                    ToastTone::Ok,
                    cx,
                ),
                Err(e) => app.show_toast_tone(t!("app.backup_failed", err = e), ToastTone::Error, cx),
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
                    t!(
                        "app.json_exported",
                        count = n,
                        name = out
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("snapshot.json")
                    ),
                    ToastTone::Ok,
                    cx,
                ),
                Err(e) => app.show_toast_tone(t!("app.export_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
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
            self.show_toast_tone(t!("app.pin_save_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.refresh_derived_caches();
        self.show_toast(
            if pinned {
                t!("app.project_pinned", name = name)
            } else {
                t!("app.project_unpinned", name = name)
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
            self.show_toast_tone(t!("app.hide_save_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.refresh_derived_caches();
        self.show_toast(
            if hidden {
                t!("app.project_hidden", name = name)
            } else {
                t!("app.project_unhidden", name = name)
            },
            cx,
        );
    }

    pub fn add_custom_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.add_project_path_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            self.show_toast_tone(t!("app.add_project_path_empty"), ToastTone::Warn, cx);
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
            self.show_toast_tone(t!("app.add_project_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.refresh_derived_caches();
        self.add_project_path_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.open_project(name.clone(), ProjectTab::Context, cx);
        self.show_toast_tone(t!("app.project_added_pinned", name = name), ToastTone::Ok, cx);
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
        cfg.auto_organize.ai_config_id = None;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.save_config_failed", err = e), ToastTone::Error, cx);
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

    pub fn set_route_hover_target(
        &mut self,
        target: Option<RouteCanvasTarget>,
        cx: &mut Context<Self>,
    ) {
        if self.route_hover_target != target {
            self.route_hover_target = target;
            cx.notify();
        }
    }

    pub fn set_route_l2_hover_bar(&mut self, bar: Option<usize>, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.route_l2_hover_bar != bar {
            self.route_l2_hover_bar = bar;
            changed = true;
        }
        if bar.is_some() {
            if self.route_hover_target != Some(RouteCanvasTarget::L2Band) {
                self.route_hover_target = Some(RouteCanvasTarget::L2Band);
                changed = true;
            }
        } else if self.route_hover_target == Some(RouteCanvasTarget::L2Band) {
            self.route_hover_target = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub fn toggle_route_pinned_target(
        &mut self,
        target: RouteCanvasTarget,
        cx: &mut Context<Self>,
    ) {
        if self.route_pinned_target == Some(target) {
            self.route_pinned_target = None;
        } else {
            self.route_pinned_target = Some(target);
        }
        cx.notify();
    }

    pub fn clear_route_pinned_target(&mut self, cx: &mut Context<Self>) {
        if self.route_pinned_target.take().is_some() {
            cx.notify();
        }
    }

    pub fn trigger_route_hub_flip(&mut self, cx: &mut Context<Self>) {
        self.route_hub_flipped = !self.route_hub_flipped;
        self.route_hub_flip_started_at = Some(Instant::now());
        self.route_hub_flip_gen = self.route_hub_flip_gen.wrapping_add(1);
        self.route_pinned_target = Some(RouteCanvasTarget::Hub);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn trigger_route_pulse(
        &mut self,
        agent_idx: Option<usize>,
        orb_idx: Option<usize>,
        tier_idx: usize,
        bar_idx: Option<usize>,
        items_count: usize,
        is_write: bool,
        cx: &mut Context<Self>,
    ) {
        self.route_pulse_gen = self.route_pulse_gen.wrapping_add(1);
        self.route_pulse_burst = Some(RoutePulseBurst {
            agent_idx,
            orb_idx,
            tier_idx,
            bar_idx,
            items_count: items_count.max(1),
            is_write,
            started_at: Instant::now(),
            gen: self.route_pulse_gen,
        });
        cx.notify();
    }

    pub fn open_agent_conversations(
        &mut self,
        source: String,
        session_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.conv_starred_only = false;
        self.conv_source_filter = Some(source);
        self.conv_project_filter = None;
        if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
            self.active_session_id = Some(sid);
            self.highlight_event_id = None;
            self.conv_event_limit = CONV_EVENT_PAGE;
            self.conv_only_remembered = false;
            self.reset_transfer_state_for_session_change();
        }
        self.set_view(ActiveView::Conversations);
        self.reload_snapshot(cx);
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
            self.show_toast_tone(t!("app.save_appearance_failed", err = e), ToastTone::Error, cx);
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

    pub fn set_language_preference(
        &mut self,
        pref: memory_core::LanguagePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut cfg = self.snapshot.config.clone();
        cfg.ui.language = pref.as_config_str().to_string();
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.save_language_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        let locale = memory_core::resolve_locale(pref);
        crate::i18n::apply_locale(locale);
        self.refresh_localized_placeholders(window, cx);
        if let Some(ctrl) = cx.try_global::<crate::tray::TrayAppController>() {
            ctrl.refresh_locale();
        }
        cx.refresh_windows();
        cx.notify();
    }

    pub fn refresh_localized_placeholders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inputs = [
            (&self.conv_search_input, t!("app.ph_conv_search")),
            (&self.in_thread_search_input, t!("app.ph_in_thread_search")),
            (&self.transfer_next_q_input, t!("app.ph_transfer_next_q")),
            (&self.relay_goal_input, t!("app.ph_relay_goal")),
            (&self.custom_source_name_input, t!("app.ph_custom_source_name")),
            (&self.custom_source_path_input, t!("app.ph_custom_source_path")),
            (&self.cache_search_input, t!("app.ph_cache_search")),
            (&self.palette_input, t!("app.ph_palette")),
            (&self.project_picker_input, t!("app.ph_project_picker")),
            (&self.sidebar_project_search_input, t!("app.ph_sidebar_project_search")),
            (&self.organize_model_input, t!("app.ph_custom_model")),
            (&self.add_project_path_input, t!("app.ph_add_project_path")),
            (&self.auto_model_input, t!("app.ph_custom_model")),
            (&self.ai_form_name_input, t!("app.ph_ai_form_name")),
            (&self.ai_form_model_input, t!("app.ph_ai_form_model")),
        ];
        for (entity, ph) in inputs {
            entity.update(cx, |st, cx| st.set_placeholder(ph, window, cx));
        }
        let brief_ph = t!("app.ph_project_brief");
        self.project_brief_input
            .update(cx, |st, cx| st.set_placeholder(brief_ph, window, cx));
        let json_ph = t!("app.ph_ai_json_import");
        self.ai_json_import_input
            .update(cx, |st, cx| st.set_placeholder(json_ph, window, cx));
    }

    pub fn set_minimize_to_tray(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.ui.minimize_to_tray = enabled;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.save_tray_failed", err = e), ToastTone::Error, cx);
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
        if mode != AutoOrganizeMode::Off {
            self.reload_snapshot_with(
                SnapshotLoadOptions {
                    refresh_agents: false,
                    refresh_organize: true,
                },
                cx,
            );
        }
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
        self.show_toast_tone(t!("app.auto_org_resumed"), ToastTone::Ok, cx);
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
                self.show_toast(t!("app.auto_org_busy"), cx);
            }
            return;
        }
        if self.is_demo_mode {
            if trial {
                self.show_toast(t!("app.auto_org_demo"), cx);
            }
            return;
        }
        if self.snapshot.config.privacy_paused {
            if trial {
                self.show_toast_tone(t!("app.auto_org_privacy_paused"), ToastTone::Warn, cx);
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
            .unwrap_or_else(|| t!("app.auto_org_pending_project").into_owned());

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
                    Some(Err(t!("app.auto_org_thread_exited").into_owned()))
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
                self.show_toast_tone(t!("app.auto_org_failed", err = e), ToastTone::Warn, cx);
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
                                t!(
                                    "app.auto_org_done_summary",
                                    name = name,
                                    summary = organize_run_summary(run)
                                ),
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
                            t!("app.auto_org_done_noop", name = name),
                            cx,
                        ),
                        "cancelled" => self.show_toast(t!("app.auto_org_cancelled"), cx),
                        "quota_paused" => self.show_toast_tone(
                            t!("app.auto_org_quota_paused"),
                            ToastTone::Warn,
                            cx,
                        ),
                        _ => self.show_toast_tone(
                            t!("app.auto_org_incomplete", name = name),
                            ToastTone::Warn,
                            cx,
                        ),
                    }
                } else if trial {
                    let msg = report
                        .skipped_reason
                        .as_deref()
                        .map(humanize_auto_skip_reason)
                        .unwrap_or_else(|| t!("app.auto_org_nothing_to_do").into_owned());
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
            self.show_toast(t!("app.auto_org_cancelling"), cx);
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
                    app.show_toast_tone(t!("app.rollback_done"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.rollback_failed", err = e), ToastTone::Error, cx),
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
        self.organize_use_builtin = match self.snapshot.config.organize_engine {
            OrganizeEngine::BuiltinApi => true,
            OrganizeEngine::LocalCli => false,
            OrganizeEngine::Auto => self.snapshot.config.ready_default_ai_config().is_some(),
        };
        if self
            .organize_ai_config_id
            .as_deref()
            .is_none_or(|id| !self.snapshot.config.ai_configs.iter().any(|c| c.id == id))
        {
            self.organize_ai_config_id = self
                .snapshot
                .config
                .ready_default_ai_config()
                .or_else(|| self.snapshot.config.default_ai_config())
                .map(|c| c.id.clone());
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
        self.organize_modal_brief_rolled_back = false;
        self.organize_modal_brief_manual = false;
        self.organize_progress = None;
        self.refresh_organize_preview(cx);
        cx.notify();
    }

    pub fn set_organize_use_builtin(&mut self, use_builtin: bool, cx: &mut Context<Self>) {
        self.organize_use_builtin = use_builtin;
        if use_builtin && self.organize_ai_config_id.is_none() {
            self.organize_ai_config_id = self
                .snapshot
                .config
                .ready_default_ai_config()
                .or_else(|| self.snapshot.config.default_ai_config())
                .map(|c| c.id.clone());
        }
        cx.notify();
    }

    pub fn select_organize_ai_config(&mut self, id: String, cx: &mut Context<Self>) {
        self.organize_ai_config_id = Some(id);
        cx.notify();
    }

    pub fn open_ai_settings_from_organize(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.organize_open = false;
        self.settings_search_query.clear();
        self.pending_clear_settings_search = true;
        self.settings_active_anchor = SettingsAnchor::AiModels;
        self.settings_anchor_from_click = true;
        self.set_view(ActiveView::Settings);
        self.pending_settings_scroll_anchor = Some((SettingsAnchor::AiModels, 6));
        if self.snapshot.config.ai_configs.is_empty() {
            self.open_ai_editor_new(window, cx);
        } else {
            cx.notify();
        }
    }

    // -----------------------------------------------------------------------
    // Built-in AI Model Config & JSON Import/Export Actions
    // -----------------------------------------------------------------------

    pub fn invalidate_ai_form_test_result(&mut self) {
        self.ai_form_edit_gen = self.ai_form_edit_gen.wrapping_add(1);
        self.ai_test_results.remove("__form__");
    }

    pub fn set_organize_engine(&mut self, engine: OrganizeEngine, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        cfg.organize_engine = engine;
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.save_engine_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        let label = match engine {
            OrganizeEngine::Auto => t!("app.engine_desc_auto"),
            OrganizeEngine::BuiltinApi => t!("app.engine_desc_builtin"),
            OrganizeEngine::LocalCli => t!("app.engine_desc_cli"),
        };
        self.show_toast_tone(t!("app.engine_switched", label = label), ToastTone::Ok, cx);
        cx.notify();
    }

    pub fn open_ai_editor_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let provider = AiProvider::Openai;
        self.ai_json_import_open = false;
        self.ai_editor_open = true;
        self.ai_editing_id = None;
        self.ai_form_provider = provider;
        self.ai_form_api_style = provider.default_api_style();
        self.ai_form_auth_method = provider.default_auth_method();
        self.ai_form_reasoning = AiReasoningLevel::Default;
        self.ai_form_proxy_enabled = false;
        self.ai_form_skip_tls_verify = false;
        self.ai_form_is_default = self.snapshot.config.ai_configs.is_empty();
        self.ai_form_advanced_open = false;
        self.ai_form_fetched_models.clear();
        self.invalidate_ai_form_test_result();

        self.ai_form_name_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.ai_form_endpoint_input
            .update(cx, |s, cx| s.set_value(provider.default_endpoint(), window, cx));
        self.ai_form_api_key_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.set_masked(true, window, cx);
        });
        self.ai_form_model_input
            .update(cx, |s, cx| s.set_value(provider.default_model(), window, cx));
        self.ai_form_max_tokens_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.ai_form_proxy_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    pub fn open_ai_editor_edit(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self
            .snapshot
            .config
            .ai_configs
            .iter()
            .find(|c| c.id == id)
            .cloned()
        else {
            return;
        };
        let is_def = self
            .snapshot
            .config
            .default_ai_config()
            .is_some_and(|d| d.id == item.id);
        self.ai_json_import_open = false;
        self.ai_editor_open = true;
        self.ai_editing_id = Some(item.id.clone());
        self.ai_form_provider = item.config.provider;
        self.ai_form_api_style = item.config.api_style;
        self.ai_form_auth_method = item.config.auth_method;
        self.ai_form_reasoning = item.config.reasoning_level;
        self.ai_form_proxy_enabled = item.config.proxy_enabled;
        self.ai_form_skip_tls_verify = item.config.skip_tls_verify;
        self.ai_form_is_default = is_def;
        self.ai_form_advanced_open = item.config.proxy_enabled
            || item.config.skip_tls_verify
            || item.config.max_output_tokens.is_some()
            || item.config.reasoning_level != AiReasoningLevel::Default;
        self.ai_form_fetched_models = item.config.models.clone();
        self.invalidate_ai_form_test_result();

        let ep = item.config.effective_endpoint();
        let max_tok = item
            .config
            .max_output_tokens
            .map(|n| n.to_string())
            .unwrap_or_default();
        self.ai_form_name_input
            .update(cx, |s, cx| s.set_value(item.name, window, cx));
        self.ai_form_endpoint_input
            .update(cx, |s, cx| s.set_value(ep, window, cx));
        self.ai_form_api_key_input.update(cx, |s, cx| {
            s.set_value(item.config.api_key, window, cx);
            s.set_masked(true, window, cx);
        });
        self.ai_form_model_input
            .update(cx, |s, cx| s.set_value(item.config.model, window, cx));
        self.ai_form_max_tokens_input
            .update(cx, |s, cx| s.set_value(max_tok, window, cx));
        self.ai_form_proxy_input
            .update(cx, |s, cx| s.set_value(item.config.proxy_url, window, cx));
        cx.notify();
    }

    pub fn close_ai_editor(&mut self, cx: &mut Context<Self>) {
        self.ai_editor_open = false;
        self.ai_editing_id = None;
        self.invalidate_ai_form_test_result();
        cx.notify();
    }

    pub fn set_ai_form_provider(
        &mut self,
        provider: AiProvider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev = self.ai_form_provider;
        self.ai_form_provider = provider;
        self.ai_form_api_style = provider.default_api_style();
        self.ai_form_auth_method = provider.default_auth_method();
        self.ai_form_fetched_models.clear();
        self.invalidate_ai_form_test_result();

        let cur_ep = self.ai_form_endpoint_input.read(cx).value().trim().to_string();
        if cur_ep.is_empty() || cur_ep == prev.default_endpoint() {
            self.ai_form_endpoint_input
                .update(cx, |s, cx| s.set_value(provider.default_endpoint(), window, cx));
        }
        let cur_model = self.ai_form_model_input.read(cx).value().trim().to_string();
        if cur_model.is_empty() || cur_model == prev.default_model() {
            self.ai_form_model_input
                .update(cx, |s, cx| s.set_value(provider.default_model(), window, cx));
        }
        cx.notify();
    }

    pub fn set_ai_form_api_style(&mut self, style: AiApiStyle, cx: &mut Context<Self>) {
        self.ai_form_api_style = style;
        self.invalidate_ai_form_test_result();
        cx.notify();
    }

    pub fn set_ai_form_auth_method(&mut self, auth: AiAuthMethod, cx: &mut Context<Self>) {
        self.ai_form_auth_method = auth;
        self.invalidate_ai_form_test_result();
        cx.notify();
    }

    pub fn set_ai_form_reasoning(&mut self, level: AiReasoningLevel, cx: &mut Context<Self>) {
        self.ai_form_reasoning = level;
        cx.notify();
    }

    pub fn set_ai_form_model_pick(
        &mut self,
        model: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ai_form_model_input
            .update(cx, |s, cx| s.set_value(model, window, cx));
        self.invalidate_ai_form_test_result();
        cx.notify();
    }

    fn build_ai_config_from_form(&self, cx: &App) -> AiConfig {
        let endpoint_raw = self.ai_form_endpoint_input.read(cx).value().trim().to_string();
        let endpoint = if endpoint_raw.is_empty() {
            self.ai_form_provider.default_endpoint().to_string()
        } else {
            endpoint_raw
        };
        let api_key = self.ai_form_api_key_input.read(cx).value().trim().to_string();
        let model = self.ai_form_model_input.read(cx).value().trim().to_string();
        let proxy_url = self.ai_form_proxy_input.read(cx).value().trim().to_string();
        let max_output_tokens = self
            .ai_form_max_tokens_input
            .read(cx)
            .value()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&n| n > 0);
        let existing_custom_headers = self
            .ai_editing_id
            .as_deref()
            .and_then(|id| {
                self.snapshot
                    .config
                    .ai_configs
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.config.custom_headers.clone())
            })
            .unwrap_or_default();

        AiConfig {
            provider: self.ai_form_provider,
            api_key,
            auth_method: self.ai_form_auth_method,
            endpoint,
            model,
            models: self.ai_form_fetched_models.clone(),
            api_style: self.ai_form_api_style,
            custom_headers: existing_custom_headers,
            proxy_enabled: self.ai_form_proxy_enabled,
            proxy_url,
            skip_tls_verify: self.ai_form_skip_tls_verify,
            enable_thinking: true,
            reasoning_level: self.ai_form_reasoning,
            max_output_tokens,
            context_window: None,
            max_retries: None,
        }
    }

    pub fn save_ai_config_item(&mut self, cx: &mut Context<Self>) {
        let ai_cfg = self.build_ai_config_from_form(cx);
        if ai_cfg.endpoint.trim().is_empty() {
            self.show_toast_tone(t!("app.ai_endpoint_required"), ToastTone::Error, cx);
            return;
        }
        if ai_cfg.model.trim().is_empty() {
            self.show_toast_tone(t!("app.ai_model_required"), ToastTone::Error, cx);
            return;
        }
        let raw_name = self.ai_form_name_input.read(cx).value().trim().to_string();
        let name = if raw_name.is_empty() {
            format!("{} ({})", ai_cfg.provider.label(), ai_cfg.model.trim())
        } else {
            raw_name
        };

        let mut cfg = self.snapshot.config.clone();
        let dup_name = cfg.ai_configs.iter().any(|c| {
            c.name.eq_ignore_ascii_case(&name)
                && self.ai_editing_id.as_deref() != Some(c.id.as_str())
        });
        if dup_name {
            self.show_toast_tone(
                t!("app.ai_duplicate_name", name = name),
                ToastTone::Error,
                cx,
            );
            return;
        }

        let item_id = self
            .ai_editing_id
            .clone()
            .unwrap_or_else(AiConfigItem::new_id);
        let make_default = self.ai_form_is_default || cfg.ai_configs.is_empty();
        if make_default {
            for c in &mut cfg.ai_configs {
                c.is_default = false;
            }
            cfg.default_ai_config_id = Some(item_id.clone());
        }

        let new_item = AiConfigItem {
            id: item_id.clone(),
            name: name.clone(),
            is_default: make_default,
            config: ai_cfg,
        };
        if let Some(slot) = cfg.ai_configs.iter_mut().find(|c| c.id == item_id) {
            *slot = new_item;
        } else {
            cfg.ai_configs.push(new_item);
        }

        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.ai_save_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.ai_editor_open = false;
        self.ai_editing_id = None;
        self.ai_test_results.remove("__form__");
        self.show_toast_tone(t!("app.ai_saved", name = name), ToastTone::Ok, cx);
        cx.notify();
    }

    pub fn delete_ai_config_item(&mut self, id: String, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        let before = cfg.ai_configs.len();
        cfg.ai_configs.retain(|c| c.id != id);
        if cfg.ai_configs.len() == before {
            return;
        }
        if cfg.default_ai_config_id.as_deref() == Some(id.as_str())
            || !cfg.ai_configs.iter().any(|c| c.is_default)
        {
            for c in &mut cfg.ai_configs {
                c.is_default = false;
            }
            if let Some(first) = cfg.ai_configs.first_mut() {
                first.is_default = true;
                cfg.default_ai_config_id = Some(first.id.clone());
            } else {
                cfg.default_ai_config_id = None;
            }
        }
        if cfg.auto_organize.ai_config_id.as_deref() == Some(id.as_str()) {
            cfg.auto_organize.ai_config_id = None;
        }
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.ai_delete_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.ai_test_results.remove(&id);
        if self.ai_editing_id.as_deref() == Some(id.as_str()) {
            self.ai_editor_open = false;
            self.ai_editing_id = None;
        }
        if self.organize_ai_config_id.as_deref() == Some(id.as_str()) {
            self.organize_ai_config_id = self
                .snapshot
                .config
                .default_ai_config()
                .map(|c| c.id.clone());
        }
        self.show_toast_tone(t!("app.ai_deleted"), ToastTone::Ok, cx);
        cx.notify();
    }

    pub fn set_default_ai_config(&mut self, id: String, cx: &mut Context<Self>) {
        let mut cfg = self.snapshot.config.clone();
        let mut target_name = String::new();
        for c in &mut cfg.ai_configs {
            c.is_default = c.id == id;
            if c.is_default {
                target_name = c.name.clone();
            }
        }
        if target_name.is_empty() {
            return;
        }
        cfg.default_ai_config_id = Some(id.clone());
        let cleared_override = cfg.auto_organize.ai_config_id.take().is_some();
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.ai_set_default_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.organize_ai_config_id = Some(id);
        let msg = if cleared_override {
            t!("app.ai_set_default_followed", name = target_name)
        } else {
            t!("app.ai_set_default_done", name = target_name)
        };
        self.show_toast_tone(msg, ToastTone::Ok, cx);
        cx.notify();
    }

    pub fn test_ai_config_connection(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.ai_testing_id.is_some() {
            return;
        }
        let (key, ai_cfg, expected_gen) = match id {
            Some(ref cid) => {
                let Some(item) = self
                    .snapshot
                    .config
                    .ai_configs
                    .iter()
                    .find(|c| &c.id == cid)
                else {
                    return;
                };
                (cid.clone(), item.config.clone(), None)
            }
            None => (
                "__form__".to_string(),
                self.build_ai_config_from_form(cx),
                Some(self.ai_form_edit_gen),
            ),
        };
        self.ai_testing_id = Some(key.clone());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { test_ai_connection(&ai_cfg) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.ai_testing_id.as_deref() == Some(key.as_str()) {
                    app.ai_testing_id = None;
                }
                if let Some(gen) = expected_gen {
                    if app.ai_form_edit_gen != gen {
                        cx.notify();
                        return;
                    }
                }
                match res {
                    Ok(tr) => {
                        let ok = tr.ok;
                        let msg = if ok {
                            t!("app.ai_conn_ok", ms = tr.latency_ms)
                        } else {
                            t!("app.ai_conn_fail", msg = tr.message)
                        };
                        app.ai_test_results.insert(key, tr);
                        app.show_toast_tone(
                            msg,
                            if ok { ToastTone::Ok } else { ToastTone::Error },
                            cx,
                        );
                    }
                    Err(e) => {
                        let err_msg = e.to_string();
                        app.ai_test_results.insert(
                            key,
                            AiConnectionTestResult {
                                ok: false,
                                latency_ms: 0,
                                message: err_msg.clone(),
                                model_used: String::new(),
                            },
                        );
                        app.show_toast_tone(t!("app.ai_conn_check_err", err = err_msg), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn fetch_ai_config_models(&mut self, cx: &mut Context<Self>) {
        if self.ai_form_fetching_models {
            return;
        }
        let ai_cfg = self.build_ai_config_from_form(cx);
        let gen = self.ai_form_edit_gen;
        self.ai_form_fetching_models = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { fetch_ai_models(&ai_cfg) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.ai_form_fetching_models = false;
                if app.ai_form_edit_gen != gen {
                    cx.notify();
                    return;
                }
                match res {
                    Ok(models) => {
                        let count = models.len();
                        app.ai_form_fetched_models = models;
                        if count == 0 {
                            app.show_toast(t!("app.ai_models_empty"), cx);
                        } else {
                            app.show_toast_tone(
                                t!("app.ai_models_fetched", count = count),
                                ToastTone::Ok,
                                cx,
                            );
                        }
                    }
                    Err(e) => {
                        app.show_toast_tone(
                            t!("app.ai_models_fetch_failed", err = e),
                            ToastTone::Error,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn export_ai_configs_json(&mut self, cx: &mut Context<Self>) {
        // Redact api_key & custom_headers values before copying JSON to clipboard.
        let sanitized: Vec<AiConfigItem> = self
            .snapshot
            .config
            .ai_configs
            .iter()
            .cloned()
            .map(|mut item| {
                item.config.api_key.clear();
                item.config.custom_headers.clear();
                item
            })
            .collect();
        let payload = serde_json::json!({ "configs": sanitized });
        match serde_json::to_string_pretty(&payload) {
            Ok(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_toast_tone(
                    t!("app.ai_json_exported", count = sanitized.len()),
                    ToastTone::Ok,
                    cx,
                );
            }
            Err(e) => {
                self.show_toast_tone(t!("app.ai_json_export_failed", err = e), ToastTone::Error, cx);
            }
        }
    }

    pub fn open_ai_json_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_editor_open = false;
        self.ai_json_import_open = true;
        self.ai_import_source_label = "JSON".to_string();
        self.ai_import_found_path = None;
        self.ai_import_available_models.clear();
        self.ai_import_skipped.clear();
        self.ai_import_scanning = false;
        self.ai_json_preview.clear();
        self.ai_json_selected.clear();
        self.ai_json_import_error = None;
        self.ai_json_import_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    pub fn import_from_cc_switch(&mut self, cx: &mut Context<Self>) {
        self.start_external_ai_import("cc-switch", true, cx);
    }

    pub fn import_from_magpie(&mut self, cx: &mut Context<Self>) {
        self.start_external_ai_import("Magpie", false, cx);
    }

    fn start_external_ai_import(
        &mut self,
        source_label: &'static str,
        is_cc_switch: bool,
        cx: &mut Context<Self>,
    ) {
        self.ai_editor_open = false;
        self.ai_json_import_open = true;
        self.ai_import_source_label = source_label.to_string();
        self.ai_import_found_path = None;
        self.ai_import_available_models.clear();
        self.ai_import_skipped.clear();
        self.ai_json_preview.clear();
        self.ai_json_selected.clear();
        self.ai_json_import_error = None;
        self.ai_import_scanning = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if is_cc_switch {
                        discover_cc_switch_configs(None)
                    } else {
                        discover_magpie_configs(None)
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if !app.ai_json_import_open || app.ai_import_source_label != source_label {
                    return;
                }
                app.ai_import_scanning = false;
                match res {
                    Ok(report) => {
                        app.ai_import_found_path = report.found_path.clone();
                        app.ai_import_available_models = report.available_models;
                        app.ai_import_skipped = report.skipped;
                        app.ai_json_selected.clear();
                        if report.configs.is_empty() {
                            app.ai_json_preview.clear();
                            if report.found_path.is_none() {
                                app.ai_json_import_error = Some(
                                    t!("app.ai_import_not_found", source = source_label).into_owned(),
                                );
                            } else {
                                app.ai_json_import_error = Some(
                                    t!("app.ai_import_no_entries", source = source_label).into_owned(),
                                );
                            }
                        } else {
                            // When Magpie's unified local gateway is discovered and not yet imported,
                            // pre-select ONLY the gateway so users don't accidentally dump redundant
                            // direct upstream providers. Otherwise pre-select all non-duplicate rows.
                            let is_dup = |item: &AiConfigItem| -> bool {
                                let ep = item
                                    .config
                                    .effective_endpoint()
                                    .trim()
                                    .trim_end_matches('/')
                                    .to_ascii_lowercase();
                                let model = item.config.model.trim().to_ascii_lowercase();
                                app.snapshot.config.ai_configs.iter().any(|ex| {
                                    ex.config.provider == item.config.provider
                                        && ex
                                            .config
                                            .effective_endpoint()
                                            .trim()
                                            .trim_end_matches('/')
                                            .to_ascii_lowercase()
                                            == ep
                                        && ex.config.model.trim().to_ascii_lowercase() == model
                                })
                            };
                            if let Some((gw_idx, _)) = report
                                .configs
                                .iter()
                                .enumerate()
                                .find(|(_, item)| {
                                    item.id == MAGPIE_GATEWAY_IMPORT_ID && !is_dup(item)
                                })
                            {
                                app.ai_json_selected.insert(gw_idx);
                            } else {
                                for (idx, item) in report.configs.iter().enumerate() {
                                    if !is_dup(item) {
                                        app.ai_json_selected.insert(idx);
                                    }
                                }
                            }
                            app.ai_json_preview = report.configs;
                        }
                    }
                    Err(e) => {
                        app.ai_json_preview.clear();
                        app.ai_json_selected.clear();
                        app.ai_json_import_error = Some(
                            t!("app.ai_import_read_failed", source = source_label, err = e)
                                .into_owned(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn select_ai_import_item_model(
        &mut self,
        idx: usize,
        model: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(item) = self.ai_json_preview.get_mut(idx) {
            item.config.model = model;
            cx.notify();
        }
    }

    pub fn jump_to_ai_models_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_search_query.clear();
        self.pending_clear_settings_search = true;
        self.settings_active_anchor = SettingsAnchor::AiModels;
        self.settings_anchor_from_click = true;
        self.pending_settings_scroll_anchor = Some((SettingsAnchor::AiModels, 4));
        if self.snapshot.config.ai_configs.is_empty() {
            self.open_ai_editor_new(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn close_ai_json_import(&mut self, cx: &mut Context<Self>) {
        self.ai_json_import_open = false;
        self.ai_import_scanning = false;
        self.ai_import_found_path = None;
        self.ai_import_available_models.clear();
        self.ai_import_skipped.clear();
        self.ai_json_preview.clear();
        self.ai_json_selected.clear();
        self.ai_json_import_error = None;
        cx.notify();
    }

    pub fn parse_ai_json_import_preview(&mut self, cx: &mut Context<Self>) {
        let raw = self.ai_json_import_input.read(cx).value().to_string();
        match parse_dbx_ai_configs_json(&raw) {
            Ok(items) => {
                self.ai_json_import_error = None;
                self.ai_json_selected.clear();
                if items.is_empty() {
                    self.ai_json_preview.clear();
                    self.ai_json_import_error =
                        Some(t!("app.ai_import_no_http").into_owned());
                } else {
                    for idx in 0..items.len() {
                        self.ai_json_selected.insert(idx);
                    }
                    self.ai_json_preview = items;
                }
            }
            Err(e) => {
                self.ai_json_preview.clear();
                self.ai_json_selected.clear();
                self.ai_json_import_error =
                    Some(t!("app.ai_import_json_parse_failed", err = e).into_owned());
            }
        }
        cx.notify();
    }

    pub fn toggle_all_ai_json_preview(&mut self, select_all: bool, cx: &mut Context<Self>) {
        self.ai_json_selected.clear();
        if select_all {
            for idx in 0..self.ai_json_preview.len() {
                self.ai_json_selected.insert(idx);
            }
        }
        cx.notify();
    }

    pub fn confirm_ai_json_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen: Vec<AiConfigItem> = self
            .ai_json_preview
            .iter()
            .enumerate()
            .filter(|(idx, _)| self.ai_json_selected.contains(idx))
            .map(|(_, item)| item.clone())
            .collect();
        if chosen.is_empty() {
            return;
        }
        let needs_key_count = chosen
            .iter()
            .filter(|c| c.config.provider.requires_api_key() && c.config.api_key.trim().is_empty())
            .count();

        let mut cfg = self.snapshot.config.clone();
        let was_empty = cfg.ai_configs.is_empty();
        // Auto-suffix name collisions so imported profiles never overwrite existing names.
        let mut used_names: BTreeSet<String> = cfg
            .ai_configs
            .iter()
            .map(|c| c.name.to_ascii_lowercase())
            .collect();
        let incoming: Vec<AiConfigItem> = chosen
            .into_iter()
            .map(|mut item| {
                let base = item.name.trim().to_string();
                let mut candidate = base.clone();
                let mut suffix = 2usize;
                while used_names.contains(&candidate.to_ascii_lowercase()) {
                    candidate = format!("{base} ({suffix})");
                    suffix += 1;
                }
                used_names.insert(candidate.to_ascii_lowercase());
                item.name = candidate;
                item
            })
            .collect();

        let added = merge_ai_configs(&mut cfg.ai_configs, incoming);
        if was_empty {
            if let Some(first) = cfg.ai_configs.first_mut() {
                first.is_default = true;
                cfg.default_ai_config_id = Some(first.id.clone());
            }
        }
        if let Err(e) = self.home.save_config(&cfg) {
            self.show_toast_tone(t!("app.ai_import_save_failed", err = e), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.ai_json_import_open = false;
        self.ai_import_scanning = false;
        self.ai_import_found_path = None;
        self.ai_import_available_models.clear();
        self.ai_import_skipped.clear();
        self.ai_json_preview.clear();
        self.ai_json_selected.clear();
        self.ai_json_import_error = None;
        self.ai_json_import_input
            .update(cx, |s, cx| s.set_value("", window, cx));

        let msg = if added == 0 {
            t!("app.ai_import_all_dup").into_owned()
        } else if needs_key_count > 0 {
            t!(
                "app.ai_import_added_need_key",
                added = added,
                missing = needs_key_count
            )
            .into_owned()
        } else {
            t!("app.ai_import_added", added = added).into_owned()
        };
        self.show_toast_tone(msg, ToastTone::Ok, cx);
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
                        app.organize_error =
                            Some(t!("app.org_preview_failed", err = e).into_owned());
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
        self.organize_modal_brief_rolled_back = false;
        self.organize_modal_brief_manual = false;
        self.organize_phase = OrganizeModalPhase::Running;
        self.organize_progress = Some(OrganizeProgress {
            stage: OrganizeStage::Preparing,
            percent: 5,
            elapsed_ms: 0,
            message: t!("app.org_preparing").into_owned(),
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
        let builtin_item = if self.organize_use_builtin {
            self.snapshot
                .config
                .resolve_ai_config(self.organize_ai_config_id.as_deref())
                .cloned()
        } else {
            None
        };
        let use_builtin = self.organize_use_builtin;

        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = MemoryDb::open_home(&home).and_then(|db| {
                if use_builtin {
                    let Some(item) = builtin_item else {
                        return Err(memory_core::MemoryError::Config(
                            t!("app.org_no_builtin_ready").into_owned(),
                        ));
                    };
                    run_builtin_organize(&db, &req, &item, cancel_bg, move |prog| {
                        let _ = tx_prog.send(OrgEvent::Progress(prog));
                    })
                } else {
                    run_agent_organize(&db, &req, cancel_bg, move |prog| {
                        let _ = tx_prog.send(OrgEvent::Progress(prog));
                    })
                }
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
                                    app.reload_snapshot_with(
                                        SnapshotLoadOptions {
                                            refresh_agents: false,
                                            refresh_organize: true,
                                        },
                                        cx,
                                    );
                                }
                                Err(e) => {
                                    app.organize_phase = OrganizeModalPhase::Config;
                                    let msg = e.to_string();
                                    if was_cancelled
                                        || msg.to_ascii_lowercase().contains("cancel")
                                    {
                                        app.show_toast_tone(
                                            t!("app.org_stopped"),
                                            ToastTone::Info,
                                            cx,
                                        );
                                    } else {
                                        app.organize_error = Some(
                                            t!("app.org_failed", err = msg).into_owned(),
                                        );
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
            prog.message = t!("app.org_stopping_agent").into_owned();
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
                    app.organize_modal_brief_manual = true;
                    app.pending_brief_text = Some(saved.body);
                    app.brief_synced_project = app.active_project.clone();
                    app.show_toast_tone(t!("app.org_brief_applied"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                    cx.notify();
                }
                Err(e) => app.show_toast_tone(t!("app.org_brief_apply_failed", err = e), ToastTone::Error, cx),
            });
        })
        .detach();
    }

    /// Roll back only the L0 brief written by the organize run shown in the modal,
    /// keeping memory cards created by the same run intact.
    pub fn rollback_organize_modal_brief(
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
                    rollback_organize_run_l0_only(&db, &rid)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(prev) => {
                    app.organize_modal_brief_rolled_back = true;
                    if project == app.active_project {
                        app.pending_brief_text = Some(prev.unwrap_or_default());
                        app.brief_synced_project = app.active_project.clone();
                    }
                    app.show_toast_tone(t!("app.org_brief_rolled_back"), ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                    cx.notify();
                }
                Err(e) => app.show_toast_tone(
                    t!("app.org_brief_rollback_failed", err = e),
                    ToastTone::Error,
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Remember "apply directly" as the manual organize write mode from the result modal.
    pub fn prefer_direct_organize_mode(&mut self, cx: &mut Context<Self>) {
        self.set_organize_write_mode(OrganizeWriteMode::DirectApply, cx);
        self.show_toast_tone(t!("app.org_mode_direct_saved"), ToastTone::Ok, cx);
    }

    /// Jump from a pending organize result to the project's review queue.
    pub fn open_project_review_from_organize(&mut self, cx: &mut Context<Self>) {
        let proj = self.active_project.clone();
        self.close_organize_modal(cx);
        self.review_scope = ReviewScope::CurrentProject;
        self.open_project(proj, ProjectTab::Review, cx);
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
                            t!("app.native_adopted_global")
                        } else {
                            t!("app.native_adopted_project")
                        },
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.native_adopt_failed", err = e), ToastTone::Error, cx),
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
                    app.show_toast(t!("app.native_dismissed"), cx);
                    app.reload_snapshot(cx);
                }
                Err(e) => app.show_toast_tone(t!("app.native_dismiss_failed", err = e), ToastTone::Error, cx),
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
                            t!("app.summary_prompt_copied"),
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    Err(e) => {
                        app.show_toast_tone(t!("app.summary_prompt_failed", err = e), ToastTone::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_selected_project_item(&mut self, cx: &mut Context<Self>) {
        let filtered = filter_projects_for_tab(
            &self.cached_merged_projects,
            &self.snapshot.config,
            self.project_picker_tab,
            &self.project_picker_query,
        );
        if let Some(proj) = filtered.get(self.project_picker_selected.min(filtered.len().saturating_sub(1))) {
            let pid = proj.project.clone();
            if self.active_view == ActiveView::Overview {
                self.focus_overview_project(pid, cx);
            } else if matches!(self.active_view, ActiveView::Conversations | ActiveView::Transfer) {
                self.select_conv_project_filter(pid, cx);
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

        if self.pending_clear_settings_search {
            self.pending_clear_settings_search = false;
            let search_input = self.settings_search_input.clone();
            window.defer(cx, move |window, cx| {
                search_input.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                });
            });
        }

        if let Some((anchor, remaining)) = self.pending_settings_scroll_anchor {
            if self.active_view == ActiveView::Settings {
                let visible = settings::visible_settings_anchors(self);
                if let Some(ix) = visible.iter().position(|a| *a == anchor) {
                    self.settings_scroll_handle.scroll_to_top_of_item(ix);
                    if remaining <= 1 {
                        self.pending_settings_scroll_anchor = None;
                    } else {
                        self.pending_settings_scroll_anchor = Some((anchor, remaining - 1));
                    }
                    let more = remaining > 1;
                    let handle = self.settings_scroll_handle.clone();
                    window.defer(cx, move |window, cx| {
                        handle.scroll_to_top_of_item(ix);
                        if more {
                            window.refresh();
                        }
                        let _ = cx;
                    });
                } else {
                    self.pending_settings_scroll_anchor = None;
                }
            }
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

        let busy_label: Option<String> = if self.is_syncing || self.syncing_source.is_some() {
            Some(t!("app.busy_syncing").into_owned())
        } else if self.is_distilling {
            Some(t!("app.busy_distilling").into_owned())
        } else if self.is_migrating {
            Some(t!("app.busy_migrating").into_owned())
        } else {
            None
        };

        let breadcrumb = match self.active_view {
            ActiveView::Overview => t!("app.bc_overview").into_owned(),
            ActiveView::Conversations => {
                let mut parts = vec![t!("app.bc_conversations").into_owned()];
                if self.conv_starred_only {
                    parts.push(t!("app.bc_starred").into_owned());
                }
                if let Some(ref src) = self.conv_source_filter {
                    parts.push(crate::theme::agent_short_name(src));
                }
                if let Some(ref proj) = self.conv_project_filter {
                    parts.push(proj.clone());
                }
                parts.join(" · ")
            }
            ActiveView::Transfer => t!("app.bc_transfer").into_owned(),
            ActiveView::Project => {
                let scope_label = match self.cache_scope {
                    CacheScope::AllProjects => t!("app.bc_cache_all").into_owned(),
                    CacheScope::SingleProject => {
                        if self.active_project.is_empty() {
                            t!("app.bc_cache").into_owned()
                        } else {
                            t!("app.bc_cache_project", project = self.active_project).into_owned()
                        }
                    }
                };
                if self.project_tab == ProjectTab::Handoff {
                    t!("app.bc_handoff_records", scope = scope_label).into_owned()
                } else {
                    match self.cache_drill {
                        CacheDrillLevel::Overview => scope_label,
                        CacheDrillLevel::L0 => format!("{scope_label} · L0"),
                        CacheDrillLevel::L1 => format!("{scope_label} · L1"),
                        CacheDrillLevel::L2 => format!("{scope_label} · L2"),
                    }
                }
            }
            ActiveView::Connect => t!("app.bc_connect").into_owned(),
            ActiveView::Settings => t!("app.bc_settings").into_owned(),
        };

        let mut tb_right = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(SPACE_2))
            .pr(px(SPACE_3));
        if let Some(ref stage) = busy_label {
            tb_right = tb_right.child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .h(px(22.))
                    .px(px(SPACE_2))
                    .rounded_full()
                    .bg(rgb(pal().indigo_soft))
                    .border_1()
                    .border_color(rgb(pal().indigo_border))
                    .text_color(rgb(pal().indigo_active))
                    .text_size(px(FONT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .child(Spinner::new().xsmall().color(Hsla::from(rgb(pal().indigo_active))))
                    .child(stage.clone()),
            );
        }
        let update_tb_badge = match &self.update_state {
            UpdateUiState::Available(info) => Some((
                IconName::Download,
                pal().ochre_soft,
                pal().ochre_subtle_border,
                pal().ochre,
                pal().ochre_hover,
                false,
                true,
                t!("overlays.upd_tb_aria", version = info.version.as_str()).into_owned(),
            )),
            UpdateUiState::Downloading { info, .. } => Some((
                IconName::Download,
                pal().indigo_soft,
                pal().indigo_border,
                pal().indigo_active,
                pal().indigo_soft,
                true,
                false,
                t!("overlays.upd_tb_dl_aria", version = info.version.as_str()).into_owned(),
            )),
            UpdateUiState::Installing { info } => Some((
                IconName::Download,
                pal().indigo_soft,
                pal().indigo_border,
                pal().indigo_active,
                pal().indigo_soft,
                true,
                false,
                t!(
                    "overlays.upd_tb_installing_aria",
                    version = info.version.as_str()
                )
                .into_owned(),
            )),
            UpdateUiState::ReadyToInstall { info, .. } => Some((
                IconName::Check,
                pal().ok_soft,
                pal().ok_border,
                pal().ok,
                pal().ok_soft,
                false,
                true,
                t!("overlays.upd_tb_ready_aria", version = info.version.as_str()).into_owned(),
            )),
            _ => None,
        };
        if let Some((icon, bg, border, fg, hover_bg, spinning, show_dot, aria)) = update_tb_badge {
            tb_right = tb_right.child(
                div()
                    .id("tb-update-btn")
                    .aria_label(aria)
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(22.))
                    .rounded(px(6.))
                    .bg(rgb(bg))
                    .border_1()
                    .border_color(rgb(border))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover_bg)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_update_modal(cx);
                    }))
                    .child(if spinning {
                        Spinner::new()
                            .xsmall()
                            .color(Hsla::from(rgb(fg)))
                            .into_any_element()
                    } else {
                        Icon::new(icon)
                            .xsmall()
                            .text_color(rgb(fg))
                            .into_any_element()
                    })
                    .when(show_dot, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(-2.))
                                .right(px(-2.))
                                .size(px(6.))
                                .rounded_full()
                                .bg(rgb(fg)),
                        )
                    }),
            );
        }
        tb_right = tb_right.child(
            div()
                .id("tb-cmd-btn")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .h(px(22.))
                .px(px(SPACE_2))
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
                    .when(self.is_dev_mode, |el| {
                        let (bg, border, fg, label) = if self.dev_route_agents {
                            (
                                pal().rose_soft,
                                pal().rose_border,
                                pal().rose,
                                t!("app.dev_badge_agents"),
                            )
                        } else {
                            (
                                pal().ochre_soft,
                                pal().ochre_border,
                                pal().ochre,
                                t!("app.dev_badge_sandbox"),
                            )
                        };
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(border))
                                .bg(rgb(bg))
                                .text_size(px(FONT_MONO_META))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(fg))
                                .child(label),
                        )
                    })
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
                conversations::render_conversations_view(self, compact, short, window, cx).into_any_element()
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
            .pr(px(SPACE_2))
            .py(px(SPACE_2))
            .child(
                div()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(px(12.))
                    .bg(rgba(pal().bg_inset_rgba))
                    .border_1()
                    .border_color(rgba(pal().border_inset_rgba))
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
                if this.update_modal_open
                    && !matches!(this.update_state, UpdateUiState::Installing { .. })
                {
                    this.update_modal_open = false;
                    cx.notify();
                } else if this.connect_diff_open
                    && !this.connect_applying
                    && !this.connect_batch_running
                {
                    this.connect_diff_open = false;
                    this.connect_diff_batch = false;
                    cx.notify();
                } else if this.connect_batch_open && !this.connect_batch_running {
                    this.connect_batch_open = false;
                    cx.notify();
                } else if this.organize_open && this.organize_phase != OrganizeModalPhase::Running {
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
                    let count = filter_projects_for_tab(
                        &this.cached_merged_projects,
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

        if self.connect_diff_open {
            root = root.child(overlays::render_connect_diff_modal(self, cx));
        }

        if self.connect_batch_open {
            root = root.child(overlays::render_batch_connect_modal(self, cx));
        }

        if self.update_modal_open {
            root = root.child(overlays::render_update_modal(self, cx));
        }

        if let Some(toast_el) = overlays::render_toast(self, cx) {
            root = root.child(toast_el);
        }

        root
    }
}

fn demo_ai_handoff_summary(session: &SessionRecord, events_used: usize) -> TransferAiSummaryState {
    let agent = crate::theme::agent_short_name(&session.source);
    let clean_title = memory_core::redact_secrets(&session.title);
    let mut lines = vec![
        t!(
            "transfer.ai_demo_summary",
            title = clean_title.as_str(),
            agent = agent.as_str(),
            project = session.project.as_str(),
            turns = events_used
        )
        .into_owned(),
        String::new(),
        t!("draft.pointer_raw_header").into_owned(),
        t!("draft.pointer_session_id_line", sid = session.session_id.as_str()).into_owned(),
        t!(
            "draft.pointer_read_mcp",
            sid = session.session_id.as_str(),
            project = session.project.as_str()
        )
        .into_owned(),
        t!("draft.pointer_read_cli", sid = session.session_id.as_str()).into_owned(),
    ];
    match memory_core::classify_origin_path(&session.origin_path) {
        memory_core::OriginPathKind::DirectTextFile => {
            lines.push(
                t!("draft.pointer_origin_text", path = session.origin_path.trim()).into_owned(),
            );
        }
        memory_core::OriginPathKind::ArchiveDbOrCompressed => {
            lines.push(
                t!(
                    "draft.pointer_origin_archive",
                    path = session.origin_path.trim()
                )
                .into_owned(),
            );
        }
        memory_core::OriginPathKind::Unavailable => {}
    }
    lines.push(String::new());
    lines.push(t!("draft.pointer_closing").into_owned());
    let markdown = memory_core::redact_secrets(&lines.join("\n"));
    TransferAiSummaryState {
        session_id: session.session_id.clone(),
        markdown,
        engine_label: t!("transfer.ai_engine_demo").into_owned(),
        events_used,
        secrets_redacted: 1,
        elapsed_ms: 1_840,
    }
}

fn demo_update_info() -> UpdateInfo {
    UpdateInfo {
        version: "0.9.0".to_string(),
        tag_name: "v0.9.0".to_string(),
        title: "v0.9.0".to_string(),
        notes: t!("overlays.upd_demo_notes").into_owned(),
        html_url: "https://github.com/Lan-zk/memory-recall/releases/tag/v0.9.0".to_string(),
        published_at: "2026-12-27T08:00:00Z".to_string(),
        asset: Some(memory_core::ReleaseAssetInfo {
            name: "memory-recall-0.9.0-macos-arm64.tar.gz".to_string(),
            download_url: "https://example.invalid/memory-recall-0.9.0-macos-arm64.tar.gz".to_string(),
            size: 14_820_000,
        }),
        checksums_url: None,
        source_label: t!("settings_ui.upd_source_cnb").into_owned(),
    }
}

struct ResetBoolGuard(Arc<AtomicBool>);

impl Drop for ResetBoolGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn push_registered_watch_dir(raw_path: &str, seen: &mut BTreeSet<PathBuf>, out: &mut Vec<PathBuf>) {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return;
    }
    let p = PathBuf::from(trimmed);
    let dir = if p.is_file() {
        p.parent().map(std::path::Path::to_path_buf)
    } else {
        Some(p)
    };
    if let Some(d) = dir {
        if !d.as_os_str().is_empty() && seen.insert(d.clone()) {
            out.push(d);
        }
    }
}

fn collect_watch_dirs(
    roots: &AdapterRoots,
    config: &memory_core::AppConfig,
    db_sources: &[RegisteredSourceRecord],
) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut dirs = Vec::new();
    for d in roots.watch_dirs() {
        if seen.insert(d.clone()) {
            dirs.push(d);
        }
    }
    for s in db_sources {
        if s.enabled {
            push_registered_watch_dir(&s.path, &mut seen, &mut dirs);
        }
    }
    for s in &config.registered_sources {
        if s.enabled {
            push_registered_watch_dir(&s.path, &mut seen, &mut dirs);
        }
    }
    dirs
}

#[derive(Clone, Default)]
struct AsyncNotify {
    inner: Arc<Mutex<AsyncNotifyState>>,
}

#[derive(Default)]
struct AsyncNotifyState {
    notified: bool,
    waker: Option<std::task::Waker>,
}

impl AsyncNotify {
    fn new() -> Self {
        Self::default()
    }

    fn notify(&self) {
        let waker = {
            let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            state.notified = true;
            state.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    fn notified(&self) -> impl std::future::Future<Output = ()> + '_ {
        std::future::poll_fn(move |cx: &mut std::task::Context<'_>| {
            let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if state.notified {
                state.notified = false;
                state.waker = None;
                std::task::Poll::Ready(())
            } else {
                state.waker = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
    }
}

enum WakeReason {
    Signal,
    Timer,
}

async fn wait_signal_or_timeout<F>(notify: &AsyncNotify, timer: F) -> WakeReason
where
    F: std::future::Future<Output = ()>,
{
    use std::future::Future;

    let mut sig = std::pin::pin!(notify.notified());
    let mut tmr = std::pin::pin!(timer);
    std::future::poll_fn(|cx: &mut std::task::Context<'_>| {
        if sig.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(WakeReason::Signal);
        }
        if tmr.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(WakeReason::Timer);
        }
        std::task::Poll::Pending
    })
    .await
}

fn start_db_signal_watcher_safe(
    home: &MemoryHome,
    dirty: Arc<AtomicBool>,
    wake: AsyncNotify,
) -> Option<MemoryWatcher> {
    let _ = home.ensure_dirs();
    MemoryWatcher::start_db_signal(
        home.root().to_path_buf(),
        Duration::from_millis(60),
        move || {
            dirty.store(true, Ordering::Release);
            wake.notify();
        },
    )
    .ok()
}

fn drain_watch_queue(queue: &Arc<Mutex<Vec<PathBuf>>>) -> Vec<PathBuf> {
    let Ok(mut guard) = queue.lock() else {
        return Vec::new();
    };
    if guard.is_empty() {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    guard.drain(..).filter(|p| seen.insert(p.clone())).collect()
}

fn start_watcher_safe(
    roots: &AdapterRoots,
    config: &memory_core::AppConfig,
    db_sources: &[RegisteredSourceRecord],
    queue: Arc<Mutex<Vec<PathBuf>>>,
    wake: AsyncNotify,
) -> Option<MemoryWatcher> {
    let dirs = collect_watch_dirs(roots, config, db_sources);
    if dirs.is_empty() {
        return None;
    }
    MemoryWatcher::start(dirs, Duration::from_millis(800), move |paths| {
        if let Ok(mut q) = queue.lock() {
            q.extend(paths);
            if q.len() > 4096 {
                let overflow = q.len() - 4096;
                q.drain(..overflow);
            }
        }
        wake.notify();
    })
    .ok()
}

#[derive(Clone, Copy, Debug, Default)]
struct SnapshotLoadOptions {
    refresh_agents: bool,
    refresh_organize: bool,
}

struct PrevSnapshotCache {
    connect_agents: Vec<memory_core::AgentConnectStatus>,
    cli_agents: Vec<memory_core::CliAgentInfo>,
    auto_organize_candidates: Vec<memory_core::ProjectDeltaCandidate>,
    orca_bot_names: BTreeMap<String, String>,
}

#[allow(clippy::too_many_arguments)]
fn load_snapshot_blocking(
    home: &MemoryHome,
    home_paths: &HomePaths,
    search_query: Option<String>,
    starred_only: bool,
    include_subagents: bool,
    handoff_first: bool,
    source_filter: Option<String>,
    project_filter: Option<String>,
    active_session_id: Option<String>,
    active_project: Option<String>,
    active_event_limit: usize,
    opts: SnapshotLoadOptions,
    prev: Option<&PrevSnapshotCache>,
) -> anyhow::Result<Snapshot> {
    let config = home.load_config().unwrap_or_default();
    let db = MemoryDb::open_home(home)?;
    let overview = db.overview_stats()?;
    let projects = db.list_projects()?;
    let sources = overview.sources.clone();

    let all_sessions = db.list_sessions(&SessionFilter {
        include_private: true,
        include_subagents,
        handoff_first,
        limit: Some(500),
        ..Default::default()
    })?;
    let all_sessions = if include_subagents {
        all_sessions
    } else {
        all_sessions
            .into_iter()
            .filter(|s| !s.is_subagent && !memory_core::is_subagent_session_id(&s.session_id))
            .collect()
    };
    // The list above is capped at 500 rows for snapshot memory; the sidebar badge and
    // starred filter label need the true archive totals, so count independently.
    let all_sessions_count = db.count_sessions(&SessionFilter {
        include_private: true,
        include_subagents,
        handoff_first,
        ..Default::default()
    })? as usize;
    let starred_count = db.count_sessions(&SessionFilter {
        include_private: true,
        include_subagents,
        handoff_first,
        starred_only: true,
        ..Default::default()
    })? as usize;
    let active_session_projects: BTreeSet<String> = all_sessions
        .iter()
        .filter(|s| s.handoff_state == "active")
        .map(|s| s.project.clone())
        .collect();

    let sessions = if let Some(ref q) = search_query {
        let hits = db.search_events(&SearchQuery {
            text: q.clone(),
            source: source_filter.clone(),
            project: project_filter.clone(),
            role: None,
            since_epoch: None,
            until_epoch: None,
            include_private: true,
            limit: Some(100),
            sort_by_time: false,
            per_session: Some(2),
        })?;
        let session_by_id: HashMap<&str, &SessionRecord> = all_sessions
            .iter()
            .map(|s| (s.session_id.as_str(), s))
            .collect();
        let mut seen = BTreeSet::new();
        let mut matched = Vec::new();
        for h in hits {
            if seen.insert(h.session_id.clone()) {
                if let Some(&s) = session_by_id.get(h.session_id.as_str()) {
                    if (!starred_only || s.is_starred)
                        && project_filter
                            .as_deref()
                            .map_or(true, |p| s.project == p)
                    {
                        matched.push(s.clone());
                    }
                }
            }
        }
        matched
    } else {
        db.list_sessions(&SessionFilter {
            source: source_filter.clone(),
            project: project_filter.clone(),
            starred_only,
            include_private: true,
            include_subagents,
            handoff_first,
            limit: Some(200),
            ..Default::default()
        })?
    };

    let has_conv_filter = search_query.is_some()
        || starred_only
        || source_filter.is_some()
        || project_filter.is_some();
    let target_sid = active_session_id
        .filter(|id| {
            if has_conv_filter {
                sessions.iter().any(|s| &s.session_id == id)
            } else {
                all_sessions.iter().any(|s| &s.session_id == id)
            }
        })
        .or_else(|| sessions.first().map(|s| s.session_id.clone()));
    let active_detail = match target_sid {
        Some(ref id) => db.get_session_detail(id, active_event_limit)?,
        None => None,
    };

    let proj_name = active_project
        .filter(|p| !p.is_empty())
        .or_else(|| projects.first().map(|p| p.project.clone()))
        .unwrap_or_else(|| "memory-recall".to_string());

    let all_memories = list_memories(&db, None, None, None, None)?;
    let active_memories: Vec<_> = all_memories
        .iter()
        .filter(|m| m.scope == "project" && m.project == proj_name && m.status == "active")
        .cloned()
        .collect();
    let global_prefs: Vec<_> = all_memories
        .iter()
        .filter(|m| m.scope == "global" && m.status == "active")
        .cloned()
        .collect();
    let review_memories: Vec<_> = all_memories
        .iter()
        .filter(|m| matches!(m.status.as_str(), "pending" | "conflict" | "stale"))
        .cloned()
        .collect();

    let connect_agents = if opts.refresh_agents || prev.is_none() {
        detect_agents(home_paths)
    } else {
        prev.unwrap().connect_agents.clone()
    };
    let registered_sources = db.list_registered_sources()?;
    let handoffs = list_handoffs(&db, None).unwrap_or_default();
    let cache_telemetry = db.cache_telemetry_summary(None, 160).unwrap_or_default();
    let latest_cache_event_id = db.latest_cache_event_id().unwrap_or(0);
    let latest_event_id = db.latest_event_id().unwrap_or(0);
    // `uninstall_plan` is intentionally NOT inspected here (it can spawn `powershell.exe` on
    // Windows). `apply_snapshot` preserves the cached plan; see `refresh_uninstall_plan`.
    let uninstall_plan: Option<UninstallPlan> = None;

    let (_, now_epoch) = now_iso_and_epoch();
    let auto_organize_candidates = if config.auto_organize.mode == AutoOrganizeMode::Off {
        Vec::new()
    } else if opts.refresh_organize || prev.is_none() {
        evaluate_auto_organize_candidates(&db, &config, now_epoch).unwrap_or_default()
    } else {
        prev.unwrap().auto_organize_candidates.clone()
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
    let cli_agents = if opts.refresh_agents || prev.is_none() {
        detect_cli_agents()
    } else {
        prev.unwrap().cli_agents.clone()
    };
    let orca_bot_names = if opts.refresh_agents || opts.refresh_organize || prev.is_none() {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        for p in &projects {
            if memory_core::is_orca_bot_project(&p.project, &p.project_path) {
                map.insert(
                    p.project.clone(),
                    memory_core::read_orca_bot_display_name(&p.project, &p.project_path),
                );
            }
        }
        map
    } else {
        prev.unwrap().orca_bot_names.clone()
    };

    Ok(Snapshot {
        config,
        overview,
        sessions,
        all_sessions_count,
        starred_count,
        active_session_projects,
        projects,
        sources,
        active_detail,
        active_memories,
        review_memories,
        all_memories,
        global_prefs,
        connect_agents,
        registered_sources,
        handoffs,
        uninstall_plan,
        project_native_memories,
        global_native_memories,
        all_native_memories,
        all_native_total,
        all_native_by_agent,
        native_projects_top,
        cli_agents,
        auto_organize_candidates,
        recent_organize_runs,
        daily_organize_usage,
        cache_telemetry,
        latest_cache_event_id,
        latest_event_id,
        orca_bot_names,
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
        active_session_projects: BTreeSet::new(),
        projects: vec![],
        sources: vec![],
        active_detail: None,
        active_memories: vec![],
        review_memories: vec![],
        all_memories: vec![],
        global_prefs: vec![],
        connect_agents: vec![],
        registered_sources: vec![],
        handoffs: vec![],
        uninstall_plan: None,
        project_native_memories: vec![],
        global_native_memories: vec![],
        all_native_memories: vec![],
        all_native_total: 0,
        all_native_by_agent: vec![],
        native_projects_top: vec![],
        cli_agents: vec![],
        auto_organize_candidates: vec![],
        recent_organize_runs: vec![],
        daily_organize_usage: zero_usage(&AutoOrganizeConfig::default()),
        cache_telemetry: CacheTelemetrySummary::default(),
        latest_cache_event_id: 0,
        latest_event_id: 0,
        orca_bot_names: BTreeMap::new(),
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

#[cfg(test)]
mod tests {
    use super::{wait_signal_or_timeout, AsyncNotify, WakeReason};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Condvar, Mutex};
    use std::task::{Poll, Wake, Waker};
    use std::thread;
    use std::time::Duration;

    struct FlagWake {
        pair: (Mutex<bool>, Condvar),
    }

    impl FlagWake {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                pair: (Mutex::new(false), Condvar::new()),
            })
        }

        fn wait(&self) {
            let (lock, cvar) = &self.pair;
            let mut ready = lock.lock().unwrap();
            while !*ready {
                ready = cvar.wait(ready).unwrap();
            }
            *ready = false;
        }
    }

    impl Wake for FlagWake {
        fn wake(self: Arc<Self>) {
            let (lock, cvar) = &self.pair;
            let mut ready = lock.lock().unwrap();
            *ready = true;
            cvar.notify_one();
        }
    }

    fn poll_once<F: Future + Unpin>(fut: &mut F) -> Poll<F::Output> {
        let waker = Waker::from(FlagWake::new());
        let mut cx = std::task::Context::from_waker(&waker);
        Pin::new(fut).poll(&mut cx)
    }

    fn block_on<F: Future>(fut: F) -> F::Output {
        let mut fut = std::pin::pin!(fut);
        let flag = FlagWake::new();
        let waker = Waker::from(flag.clone());
        let mut cx = std::task::Context::from_waker(&waker);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(out) => return out,
                Poll::Pending => flag.wait(),
            }
        }
    }

    #[test]
    fn async_notify_coalesces_pre_await_notifications() {
        let notify = AsyncNotify::new();
        notify.notify();
        notify.notify();

        let mut first = notify.notified();
        assert_eq!(poll_once(&mut first), Poll::Ready(()));

        let mut second = notify.notified();
        assert_eq!(poll_once(&mut second), Poll::Pending);
    }

    #[test]
    fn wait_signal_or_timeout_prefers_signal_and_falls_back_to_timer() {
        let notify = AsyncNotify::new();
        let sender = notify.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            sender.notify();
        });

        let got_signal = block_on(wait_signal_or_timeout(&notify, std::future::pending()));
        handle.join().unwrap();
        assert!(matches!(got_signal, WakeReason::Signal));

        let fresh = AsyncNotify::new();
        let got_timer = block_on(wait_signal_or_timeout(&fresh, std::future::ready(())));
        assert!(matches!(got_timer, WakeReason::Timer));
    }
}
