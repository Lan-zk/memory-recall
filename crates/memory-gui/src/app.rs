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
    canonical_project_from_path, delete_handoff, detect_agents, detect_cli_agents,
    dismiss_native_memory, discover_cc_switch_configs, discover_magpie_configs,
    distill_project_memories, execute_uninstall, fetch_ai_models, get_project_context,
    has_static_ai_memory_sync, inspect_uninstall_plan, install_skill, invalidate_memory,
    list_handoffs, list_memories, list_native_memories, merge_ai_configs,
    migrate_session_native_with_options, parse_dbx_ai_configs_json, preview_mcp_patch,
    preview_organize_scope, read_l0, resolve_conflict, run_agent_organize, run_builtin_organize,
    save_handoff, set_handoff_active_next, set_hook_enabled_with_bin, sync_all,
    sync_project_markdown, sync_source, test_ai_connection, test_mcp_binary, upsert_memory,
    write_l0, AdapterRoots, AiApiStyle, AiAuthMethod, AiConfig, AiConfigItem,
    AiConnectionTestResult, AiModelListItem, AiProvider, AiReasoningLevel, CacheTelemetrySummary,
    ConflictResolution, ConnectScope, CustomProjectConfig, ExternalAiImportSkipped,
    HandoffDraftRequest, HomePaths, MemoryDb, MemoryHome, MemoryInput, MemoryWatcher,
    MigrationRequest, OrganizeEngine, OrganizePreferences, OrganizePreview, OrganizeProgress,
    OrganizeRequest, OrganizeResult, OrganizeStage, OrganizeWriteMode, OverviewStats,
    SaveHandoffRequest, SearchQuery, SessionFilter, SourceKind, TargetRoots, UninstallOptions,
    MAGPIE_GATEWAY_IMPORT_ID,
};

use memory_core::{
    apply_staged_update_and_relaunch, check_for_update_with_source, download_and_verify_update,
    evaluate_auto_organize_candidates, get_daily_organize_usage, list_organize_runs,
    now_iso_and_epoch, open_url_in_browser, retry_auto_organize_project,
    rollback_organize_run_brief, run_auto_organize_tick, sync_native_memories,
    AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeTickReport, DailyOrganizeUsage,
    StagedUpdate, UninstallPlan, UpdateInfo, UpdateSource,
};

use crate::demo::{ensure_demo_skill_source, fake_home_if_seeded};
use crate::paths::{resolve_bundled_mrecall, resolve_bundled_skill_path};
use crate::state::{
    build_palette_items, filter_projects_for_tab, humanize_auto_skip_reason, is_text_turn,
    merge_projects_with_custom, organize_run_detail_summary, organize_run_summary,
    parse_initial_view, summarize_native_memories, ActiveView, CacheDrillLevel, CacheScope,
    ConnectPreviewData, OrganizeModalPhase, OverviewContentScope, OverviewStatsWindow,
    PaletteAction, ProjectPickerTab, ProjectTab, ReviewScope, RouteCanvasTarget, SettingsTab,
    Snapshot, ToastState, ToastTone, TransferMode, TransferReceipt, UpdateUiState,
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

/// Child index of the `AI 模型与整理引擎` card inside `SettingsTab::AiAndAuto`.
pub const AI_CARD_SCROLL_IX: usize = 0;
/// Child index of the `自动整理记忆` card inside `SettingsTab::AiAndAuto`.
pub const AUTO_CARD_SCROLL_IX: usize = 1;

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
    pub route_hover_target: Option<RouteCanvasTarget>,
    pub route_pinned_target: Option<RouteCanvasTarget>,
    pub expanded_memory_ids: BTreeSet<String>,
    last_seen_cache_event_id: i64,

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
    pub transfer_include_l0_brief: bool,
    pub is_migrating: bool,

    // Project state
    pub active_project: String,
    pub project_tab: ProjectTab,
    // 「记忆缓存」 page (方案 D) drill-down state
    pub cache_drill: CacheDrillLevel,
    pub cache_scope: CacheScope,
    pub cache_hover_tier: Option<CacheDrillLevel>,
    pub cache_prev_hover_tier: Option<CacheDrillLevel>,
    pub cache_hover_gen: u64,
    pub cache_drill_gen: u64,
    pub cache_l1_cat: String,
    pub cache_l2_agent: String,
    pub cache_search_query: String,
    pub cache_trace_event_id: Option<i64>,
    pub receive_shared_prefs: bool,
    pub relay_goal: String,
    pub relay_picked_ids: BTreeSet<i64>,
    #[allow(dead_code)]
    pub relay_kinds: BTreeMap<i64, String>,
    #[allow(dead_code)]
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
    pub organize_use_builtin: bool,
    pub organize_ai_config_id: Option<String>,
    pub organize_preview: Option<OrganizePreview>,
    pub organize_preview_open: bool,
    pub organize_preview_loading: bool,
    pub organize_progress: Option<OrganizeProgress>,
    pub organize_result: Option<OrganizeResult>,
    pub organize_error: Option<String>,
    pub organize_cancel: Option<Arc<AtomicBool>>,
    pub organize_open_gen: u64,
    pub sidebar_sources_open: bool,
    pub sidebar_sources_expanded: bool,
    pub settings_missing_sources_open: bool,
    pub sidebar_projects_open: bool,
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

    // Settings / Uninstall state
    pub is_syncing: bool,
    pub syncing_source: Option<String>,
    pub uninstall_card_open: bool,
    pub uninstall_agents_expanded: bool,
    pub uninstall_purge_data: bool,
    pub is_uninstalling: bool,
    pub uninstall_completed_hint: Option<String>,
    pub brief_editing: bool,
    pub settings_tab: SettingsTab,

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
    pending_settings_scroll_auto: u8,
    pending_settings_scroll_ai: u8,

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
            false,
            true,
            None,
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
        let default_relay_goal = String::new();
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
        let cache_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("跨层检索记忆或原始对话...")
        });
        let palette_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("输入命令或搜索历史对话…")
        });
        let project_picker_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("筛选项目名称或目录路径…")
        });
        let sidebar_project_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("筛选项目…")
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
        let ai_form_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("例如：OpenAI 工作账号 / 本地 Ollama")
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
            InputState::new(window, cx).placeholder("例如：gpt-4o-mini / claude-sonnet-4-20250514")
        });
        let ai_form_max_tokens_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("4096")
        });
        let ai_form_proxy_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("socks5://127.0.0.1:7890")
        });
        let ai_json_import_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("粘贴 AI 模型配置 JSON（支持单条对象、数组或 { \"configs\": [...] }）…")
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

        let init_settings_tab = init_cfg.settings_tab.unwrap_or(if init_cfg.settings_uninstall_open {
            SettingsTab::PrivacyAndMaintenance
        } else if init_cfg.settings_auto_organize {
            SettingsTab::AiAndAuto
        } else {
            SettingsTab::General
        });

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
            route_hover_target: None,
            route_pinned_target: None,
            expanded_memory_ids: BTreeSet::new(),
            last_seen_cache_event_id: initial_last_cache_event_id,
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
            transfer_mode: init_cfg.transfer_mode.unwrap_or(TransferMode::Native),
            transfer_target_agent: "codex".to_string(),
            transfer_target_dir: initial_target_dir,
            transfer_picked_events: initial_picked_events,
            transfer_include_memories: true,
            transfer_include_citations: true,
            transfer_include_path: true,
            transfer_next_question: String::new(),
            transfer_receipt: None,
            transfer_include_l0_brief: true,
            is_migrating: false,
            active_project: initial_project.clone(),
            project_tab: init_cfg.project_tab.unwrap_or(ProjectTab::Context),
            cache_drill: CacheDrillLevel::Overview,
            cache_scope: CacheScope::AllProjects,
            cache_hover_tier: None,
            cache_prev_hover_tier: None,
            cache_hover_gen: 0,
            cache_drill_gen: 0,
            cache_l1_cat: "all".to_string(),
            cache_l2_agent: "all".to_string(),
            cache_search_query: String::new(),
            cache_trace_event_id: None,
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
            sidebar_sources_expanded: false,
            settings_missing_sources_open: false,
            sidebar_projects_open: init_cfg.sidebar_projects_open,
            sidebar_project_query: String::new(),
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
            settings_tab: init_settings_tab,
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
            pending_settings_scroll_auto: if init_cfg.settings_auto_organize { 6 } else { 0 },
            pending_settings_scroll_ai: 0,
            is_demo_mode,
            auto_cancel: None,
            auto_running_project: None,
            auto_advanced_open: false,
            dismissed_auto_runs: BTreeSet::new(),
            rolled_back_runs: BTreeSet::new(),
            update_state: UpdateUiState::Idle,
            update_cancel: None,
            auto_check_gen: 0,
            uninstall_plan_stale: false,
            _subscriptions: subs,
            _watcher: watcher,
            brief_synced_project: initial_project,
            pending_brief_text: None,
        };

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
        app.start_live_cache_poller(cx);
        app.sync_native_memories_on_startup(cx);
        app.start_startup_update_check(cx);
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

    fn start_startup_update_check(&mut self, cx: &mut Context<Self>) {
        if self.is_demo_mode || !self.snapshot.config.ui.auto_check_updates {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |app, cx| {
                app.check_for_updates_action(true, cx);
            });
        })
        .detach();
    }

    pub fn set_auto_check_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.snapshot.config.ui.auto_check_updates = enabled;
        let _ = self.home.save_config(&self.snapshot.config);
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
            UpdateUiState::Checking | UpdateUiState::Downloading { .. }
        ) {
            return;
        }
        if self.is_demo_mode {
            if !silent {
                self.update_state = UpdateUiState::UpToDate;
                self.show_toast_tone("演示模式：当前版本已是最新", ToastTone::Info, cx);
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
                                    format!("发现新版本 v{}", info.version),
                                    ToastTone::Ok,
                                    cx,
                                );
                            }
                            app.update_state = UpdateUiState::Available(info);
                        }
                    } else if !silent {
                        app.update_state = UpdateUiState::UpToDate;
                        app.show_toast_tone("当前已是最新版本", ToastTone::Ok, cx);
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
        self.show_toast(format!("已跳过 v{version} 的自动提示"), cx);
        cx.notify();
    }

    pub fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        if let Some(ref cancel) = self.update_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.update_cancel = None;
        cx.notify();
    }

    pub fn download_update_action(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(self.update_state, UpdateUiState::Downloading { .. }) {
            return;
        }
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
                app.update_cancel = None;
                match res {
                    Ok(staged) => {
                        app.update_state = UpdateUiState::ReadyToInstall {
                            info: info.clone(),
                            staged,
                        };
                        app.show_toast_tone(
                            format!("v{} 下载并校验完成，点击「安装并重启」完成更新", info.version),
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if msg.contains("已取消") {
                            app.update_state = UpdateUiState::Available(info.clone());
                            app.show_toast("已取消下载更新", cx);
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
        let home = self.home.clone();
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
                    }
                }
                Err(e) => {
                    app.show_toast_tone(format!("安装更新失败：{e}"), ToastTone::Error, cx);
                }
            });
        })
        .detach();
    }

    pub fn open_external_url(&mut self, url: String, cx: &mut Context<Self>) {
        if let Err(e) = open_url_in_browser(&url) {
            self.show_toast_tone(format!("打开链接失败：{e}"), ToastTone::Error, cx);
        }
    }

    pub fn retry_failed_organize_run(&mut self, project: String, cx: &mut Context<Self>) {
        if self.is_demo_mode {
            self.show_toast_tone(
                format!("演示模式：已模拟重跑 {project}"),
                ToastTone::Info,
                cx,
            );
            return;
        }
        if self.auto_running_project.is_some() {
            self.show_toast_tone("后台已有整理任务正在运行，请稍候", ToastTone::Warn, cx);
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
                                format!("{project} 重跑结果：{summary}"),
                                tone,
                                cx,
                            );
                        } else if let Some(reason) = report.skipped_reason {
                            app.show_toast_tone(
                                format!("{project} 暂未执行：{reason}"),
                                ToastTone::Warn,
                                cx,
                            );
                        }
                        app.reload_snapshot(cx);
                    }
                    Err(e) => {
                        app.show_toast_tone(
                            format!("重跑 {project} 失败：{e}"),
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
        let include_subagents = self.conv_include_subagents;
        let handoff_first = self.conv_handoff_first;
        let src = self.conv_source_filter.clone();
        let proj_filter = self.conv_project_filter.clone();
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
                        include_subagents,
                        handoff_first,
                        src,
                        proj_filter,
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
        self.cache_l2_agent = source_agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "all".to_string());
        cx.notify();
    }

    pub fn request_settings_scroll_auto(&mut self) {
        self.settings_tab = SettingsTab::AiAndAuto;
        self.pending_settings_scroll_auto = 6;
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

    pub fn open_transfer_for_session(&mut self, session_id: String, cx: &mut Context<Self>) {
        self.transfer_receipt = None;
        self.transfer_picked_events.clear();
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
                format!("演示模式：已准备终端命令 {cmd}"),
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
                Ok(()) => app.show_toast_tone("已在终端中打开目标会话", ToastTone::Ok, cx),
                Err(e) => app.show_toast_tone(format!("启动终端失败：{e}"), ToastTone::Error, cx),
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
                format!("演示模式：已准备终端命令 {cmd}"),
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
                Ok(()) => app.show_toast_tone("已在终端中打开目标会话", ToastTone::Ok, cx),
                Err(e) => app.show_toast_tone(format!("启动终端失败：{e}"), ToastTone::Error, cx),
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
                            "已设为下次启动自动注入"
                        } else {
                            "已取消下次启动自动注入"
                        },
                        ToastTone::Ok,
                        cx,
                    );
                    app.reload_snapshot(cx);
                }
                Ok(false) => {
                    app.show_toast_tone("未找到该交接记录", ToastTone::Warn, cx);
                }
                Err(e) => {
                    app.show_toast_tone(format!("更新自动注入失败：{e}"), ToastTone::Error, cx);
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
                    app.show_toast_tone("已删除交接记录", ToastTone::Ok, cx);
                    app.reload_snapshot(cx);
                }
                Ok(false) => {
                    app.show_toast_tone("未找到该交接记录", ToastTone::Warn, cx);
                }
                Err(e) => {
                    app.show_toast_tone(format!("删除交接记录失败：{e}"), ToastTone::Error, cx);
                }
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
            self.transfer_receipt = None;
            self.transfer_picked_events.clear();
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
        self.settings_tab = SettingsTab::AiAndAuto;
        self.set_view(ActiveView::Settings);
        self.pending_settings_scroll_ai = 6;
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
            self.show_toast_tone(format!("保存整理引擎失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        let label = match engine {
            OrganizeEngine::Auto => "自动（优先内置 API，无配置时回退本机 CLI）",
            OrganizeEngine::BuiltinApi => "内置模型 API",
            OrganizeEngine::LocalCli => "本机 CLI Agent",
        };
        self.show_toast_tone(format!("整理引擎已切换为：{label}"), ToastTone::Ok, cx);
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
            self.show_toast_tone("请填写 Endpoint URL", ToastTone::Error, cx);
            return;
        }
        if ai_cfg.model.trim().is_empty() {
            self.show_toast_tone("请填写默认模型 ID", ToastTone::Error, cx);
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
                format!("已存在同名配置「{name}」，请换一个名称"),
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
            self.show_toast_tone(format!("保存模型配置失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.ai_editor_open = false;
        self.ai_editing_id = None;
        self.ai_test_results.remove("__form__");
        self.show_toast_tone(format!("已保存 AI 模型配置「{name}」"), ToastTone::Ok, cx);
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
            self.show_toast_tone(format!("删除配置失败：{e}"), ToastTone::Error, cx);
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
        self.show_toast_tone("已删除 AI 模型配置", ToastTone::Ok, cx);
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
            self.show_toast_tone(format!("设置默认模型失败：{e}"), ToastTone::Error, cx);
            return;
        }
        self.snapshot.config = cfg;
        self.organize_ai_config_id = Some(id);
        let msg = if cleared_override {
            format!("已设「{target_name}」为默认模型，自动整理已同步跟随")
        } else {
            format!("已设「{target_name}」为默认内置模型")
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
                            format!("连接成功（{}ms）", tr.latency_ms)
                        } else {
                            format!("连接失败：{}", tr.message)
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
                        app.show_toast_tone(format!("连接检查错误：{err_msg}"), ToastTone::Error, cx);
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
                            app.show_toast("接口返回了空模型列表，请手动填写模型 ID", cx);
                        } else {
                            app.show_toast_tone(
                                format!("已拉取 {count} 个可用模型，点击下方标签即可填入"),
                                ToastTone::Ok,
                                cx,
                            );
                        }
                    }
                    Err(e) => {
                        app.show_toast_tone(
                            format!("拉取模型失败（可手动填写模型 ID）：{e}"),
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
                    format!(
                        "已复制 {} 个模型配置 JSON 到剪贴板（已自动隐去 API Key）",
                        sanitized.len()
                    ),
                    ToastTone::Ok,
                    cx,
                );
            }
            Err(e) => {
                self.show_toast_tone(format!("导出 JSON 失败：{e}"), ToastTone::Error, cx);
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
                                app.ai_json_import_error = Some(format!(
                                    "未在本机默认目录检测到 {source_label} 配置文件。"
                                ));
                            } else {
                                app.ai_json_import_error = Some(format!(
                                    "已读取 {source_label} 配置，但未发现可导入的可用模型条目。"
                                ));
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
                        app.ai_json_import_error =
                            Some(format!("读取 {source_label} 配置失败：{e}"));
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
        self.settings_tab = SettingsTab::AiAndAuto;
        self.pending_settings_scroll_ai = 4;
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
                    self.ai_json_import_error = Some(
                        "未解析到可用的 HTTP/API 模型配置（CLI-only 配置已自动跳过）。".to_string(),
                    );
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
                self.ai_json_import_error = Some(format!("JSON 解析失败：{e}"));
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
            self.show_toast_tone(format!("保存导入配置失败：{e}"), ToastTone::Error, cx);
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
            "所选配置均已存在（已自动去重）".to_string()
        } else if needs_key_count > 0 {
            format!("已导入 {added} 个 AI 模型配置（其中 {needs_key_count} 个需补填 API Key）")
        } else {
            format!("已导入 {added} 个 AI 模型配置")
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
                            "未找到可用的内置 AI 模型配置".into(),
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

        if self.pending_settings_scroll_ai > 0 && self.active_view == ActiveView::Settings {
            self.pending_settings_scroll_ai -= 1;
            self.settings_scroll_handle.scroll_to_top_of_item(AI_CARD_SCROLL_IX);
            let more = self.pending_settings_scroll_ai > 0;
            let handle = self.settings_scroll_handle.clone();
            window.defer(cx, move |window, cx| {
                handle.scroll_to_top_of_item(AI_CARD_SCROLL_IX);
                if more {
                    window.refresh();
                }
                let _ = cx;
            });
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
                let mut parts = vec!["会话与交接".to_string()];
                if self.conv_starred_only {
                    parts.push("收藏".to_string());
                }
                if let Some(ref src) = self.conv_source_filter {
                    parts.push(crate::theme::agent_short_name(src).to_string());
                }
                if let Some(ref proj) = self.conv_project_filter {
                    parts.push(proj.clone());
                }
                parts.join(" · ")
            }
            ActiveView::Transfer => "跨 Agent 交接".to_string(),
            ActiveView::Project => {
                let scope_label = match self.cache_scope {
                    CacheScope::AllProjects => "记忆缓存 · 全部项目".to_string(),
                    CacheScope::SingleProject => {
                        if self.active_project.is_empty() {
                            "记忆缓存".to_string()
                        } else {
                            format!("记忆缓存 · {}", self.active_project)
                        }
                    }
                };
                if self.project_tab == ProjectTab::Handoff {
                    format!("{scope_label} · 交接记录")
                } else {
                    match self.cache_drill {
                        CacheDrillLevel::Overview => scope_label,
                        CacheDrillLevel::L0 => format!("{scope_label} · L0"),
                        CacheDrillLevel::L1 => format!("{scope_label} · L1"),
                        CacheDrillLevel::L2 => format!("{scope_label} · L2"),
                    }
                }
            }
            ActiveView::Connect => "连接 Agent".to_string(),
            ActiveView::Settings => "设置".to_string(),
        };

        let mut tb_right = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(SPACE_2))
            .pr(px(SPACE_3));
        if let Some(stage) = busy_label {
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
                    .child(stage),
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
    include_subagents: bool,
    handoff_first: bool,
    source_filter: Option<String>,
    project_filter: Option<String>,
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
        include_subagents,
        handoff_first,
        limit: Some(500),
        ..Default::default()
    })?;
    let all_sessions_count = all_sessions.len();
    let starred_count = all_sessions.iter().filter(|s| s.is_starred).count();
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
        })?;
        let mut seen = BTreeSet::new();
        let mut matched = Vec::new();
        for h in hits {
            if seen.insert(h.session_id.clone()) {
                if let Some(s) = all_sessions.iter().find(|s| s.session_id == h.session_id) {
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
    let handoffs = list_handoffs(&db, None).unwrap_or_default();
    let cache_telemetry = db.cache_telemetry_summary(None, 160).unwrap_or_default();
    let active_proj_path = projects
        .iter()
        .find(|p| p.project == proj_name)
        .map(|p| p.project_path.as_str())
        .unwrap_or("");
    let active_project_static_synced = has_static_ai_memory_sync(active_proj_path);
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
        project_events,
        handoffs,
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
        project_events: vec![],
        handoffs: vec![],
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
