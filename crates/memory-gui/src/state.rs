//! View models, async snapshot DTOs, and pure formatting/draft helpers with unit tests.

use std::collections::{BTreeMap, BTreeSet};

use memory_core::{
    is_noise_project_path, AgentConnectStatus, AppConfig, AutoOrganizeConfig, AutoOrganizeMode,
    CacheTelemetrySummary,
    CliAgentInfo, ConfigPatchPreview, ConnectScope, DailyOrganizeUsage, EventRecord,
    HandoffRecord, MemoryRecord, NativeMemoryRecord, OrganizeRunRecord, OrganizeStage,
    OverviewStats, ProjectDeltaCandidate, ProjectSummary, RegisteredSourceRecord, SessionDetail,
    SessionRecord, SourceStats, StagedUpdate, UninstallAgentItem, UninstallPlan,
    UpdateDownloadProgress, UpdateInfo,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveView {
    Overview,
    Conversations,
    Transfer,
    Project,
    Connect,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewContentScope {
    Project,
    All,
}

/// Interactive node target inside the `实时记忆流转` constellation canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteCanvasTarget {
    Agent(usize),
    Hub,
    Orb(usize),
    L2Band,
}

/// One-shot click-triggered flow burst rendered on top of the live route canvas.
#[derive(Clone, Copy, Debug)]
pub struct RoutePulseBurst {
    pub agent_idx: Option<usize>,
    pub orb_idx: Option<usize>,
    pub tier_idx: usize,
    pub bar_idx: Option<usize>,
    pub items_count: usize,
    pub is_write: bool,
    pub started_at: std::time::Instant,
    pub gen: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewStatsWindow {
    Days7,
    AllTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferMode {
    Native,
    Draft,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferDraftMode {
    #[default]
    Pointer,
    AiSummary,
}

#[derive(Clone, Debug)]
pub struct TransferAiSummaryState {
    pub session_id: String,
    pub markdown: String,
    pub engine_label: String,
    pub events_used: usize,
    pub secrets_redacted: usize,
    pub elapsed_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectTab {
    Context,
    Handoff,
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectPickerTab {
    Curated,
    All,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewScope {
    CurrentProject,
    AllProjects,
}

/// Drill level inside the 「记忆缓存」 page (方案 D): landing strata overview or one tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheDrillLevel {
    #[default]
    Overview,
    L0,
    L1,
    L2,
}

/// Scope of the 「记忆缓存」 page: every project at once or the active project only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheScope {
    #[default]
    AllProjects,
    SingleProject,
}

/// Filter tabs for the cross-project L0 startup footprint roster.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheL0Filter {
    #[default]
    Built,
    HeavyOrOver,
    Unbuilt,
    All,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectL0Footprint {
    pub project: String,
    pub brief_tokens: usize,
    pub auto_l1_count: usize,
    pub auto_l1_tokens: usize,
    pub global_tokens: usize,
    pub total_tokens: usize,
    pub has_brief: bool,
    pub l1_total_count: usize,
    pub session_count: i64,
    pub brief_source_agent: Option<String>,
    pub brief_updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AllProjectsL0Summary {
    pub total_projects: usize,
    pub built_count: usize,
    pub over_budget_count: usize,
    pub heavy_count: usize,
    pub max_project_tokens: usize,
    pub max_project_name: Option<String>,
    pub rows: Vec<ProjectL0Footprint>,
}

/// Filter chip on the Connect Agent bus rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectFilter {
    #[default]
    All,
    Online,
    Pending,
    NotInstalled,
}

/// Top-level category tabs of the Settings page (kept for CLI view flag compatibility).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    AiAndAuto,
    Sources,
    PrivacyAndMaintenance,
}

impl SettingsTab {
    pub fn default_anchor(self) -> SettingsAnchor {
        match self {
            SettingsTab::General => SettingsAnchor::Appearance,
            SettingsTab::AiAndAuto => SettingsAnchor::AiModels,
            SettingsTab::Sources => SettingsAnchor::Sources,
            SettingsTab::PrivacyAndMaintenance => SettingsAnchor::Privacy,
        }
    }
}

/// Ordered section anchors inside the continuous Settings scroll view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsAnchor {
    #[default]
    Appearance,
    Updates,
    AiModels,
    AutoOrganize,
    Sources,
    Privacy,
    Backup,
    Uninstall,
}

impl SettingsAnchor {
    pub const ALL: [SettingsAnchor; 8] = [
        SettingsAnchor::Appearance,
        SettingsAnchor::Updates,
        SettingsAnchor::AiModels,
        SettingsAnchor::AutoOrganize,
        SettingsAnchor::Sources,
        SettingsAnchor::Privacy,
        SettingsAnchor::Backup,
        SettingsAnchor::Uninstall,
    ];

    pub fn group_index(self) -> usize {
        match self {
            SettingsAnchor::Appearance | SettingsAnchor::Updates => 0,
            SettingsAnchor::AiModels | SettingsAnchor::AutoOrganize => 1,
            SettingsAnchor::Sources => 2,
            SettingsAnchor::Privacy | SettingsAnchor::Backup | SettingsAnchor::Uninstall => 3,
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            SettingsAnchor::Appearance => "appearance",
            SettingsAnchor::Updates => "updates",
            SettingsAnchor::AiModels => "ai-models",
            SettingsAnchor::AutoOrganize => "auto-organize",
            SettingsAnchor::Sources => "sources",
            SettingsAnchor::Privacy => "privacy",
            SettingsAnchor::Backup => "backup",
            SettingsAnchor::Uninstall => "uninstall",
        }
    }
}

/// Three-level frequency preset collapsing the 5 heuristic auto-organize trigger thresholds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoOrganizePreset {
    Conservative,
    #[default]
    Balanced,
    Active,
}

impl AutoOrganizePreset {
    pub fn index(self) -> usize {
        match self {
            AutoOrganizePreset::Conservative => 0,
            AutoOrganizePreset::Balanced => 1,
            AutoOrganizePreset::Active => 2,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => AutoOrganizePreset::Conservative,
            2 => AutoOrganizePreset::Active,
            _ => AutoOrganizePreset::Balanced,
        }
    }

    pub fn from_config(cfg: &AutoOrganizeConfig) -> Self {
        if cfg.min_new_events <= 8 && cfg.cooldown_hours <= 3 {
            AutoOrganizePreset::Active
        } else if cfg.min_new_events >= 18 || cfg.cooldown_hours >= 10 {
            AutoOrganizePreset::Conservative
        } else {
            AutoOrganizePreset::Balanced
        }
    }

    pub fn apply(self, cfg: &mut AutoOrganizeConfig) {
        let (ev, ss, nm, idle, cd) = match self {
            AutoOrganizePreset::Conservative => (24, 4, 4, 30, 12),
            AutoOrganizePreset::Balanced => (12, 2, 2, 15, 6),
            AutoOrganizePreset::Active => (6, 1, 1, 5, 2),
        };
        cfg.min_new_events = ev;
        cfg.min_new_sessions = ss;
        cfg.min_new_native_memories = nm;
        cfg.idle_minutes = idle;
        cfg.cooldown_hours = cd;
    }
}

/// Filter Settings anchors by matching every whitespace-separated query token against each haystack.
pub fn filter_settings_anchors(
    query: &str,
    entries: &[(SettingsAnchor, String)],
) -> Vec<SettingsAnchor> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return entries.iter().map(|(a, _)| *a).collect();
    }
    entries
        .iter()
        .filter(|(_, hay)| {
            let low = hay.to_ascii_lowercase();
            tokens.iter().all(|tok| low.contains(tok))
        })
        .map(|(a, _)| *a)
        .collect()
}

/// Determine which TOC anchor should be highlighted based on click lock and scroll position.
pub fn resolve_active_settings_anchor(
    visible: &[SettingsAnchor],
    clicked: SettingsAnchor,
    from_click: bool,
    top_item: usize,
    offset_y: f32,
    max_offset_y: f32,
) -> Option<SettingsAnchor> {
    if visible.is_empty() {
        return None;
    }
    if from_click && visible.contains(&clicked) {
        return Some(clicked);
    }
    if max_offset_y > 4.0 && offset_y <= -max_offset_y + 6.0 {
        return visible.last().copied();
    }
    visible.get(top_item).or_else(|| visible.first()).copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrganizeModalPhase {
    Config,
    Running,
    Result,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Ok,
    Warn,
    Error,
}

#[derive(Clone, Debug, Default)]
pub enum UpdateUiState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading {
        info: UpdateInfo,
        progress: UpdateDownloadProgress,
    },
    Installing {
        info: UpdateInfo,
    },
    ReadyToInstall {
        info: UpdateInfo,
        staged: StagedUpdate,
    },
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchConnectPlanItem {
    pub agent: String,
    pub display_name: String,
    pub do_mcp: bool,
    pub repair_mcp: bool,
    pub do_skill: bool,
    pub do_hooks: bool,
    pub repair_hooks: bool,
    pub is_trae_capture_hook: bool,
    pub preserve_project_scope: bool,
    pub target_scope: ConnectScope,
    pub scope_changed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchConnectPlan {
    pub items: Vec<BatchConnectPlanItem>,
    pub skipped_capture_only: Vec<String>,
    pub already_ready: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ToastState {
    pub text: String,
    pub tone: ToastTone,
    pub undo_archive_id: Option<String>,
    pub undo_prev_status: Option<String>,
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub config: AppConfig,
    pub overview: OverviewStats,
    pub sessions: Vec<SessionRecord>,
    pub all_sessions_count: usize,
    pub starred_count: usize,
    pub active_session_projects: BTreeSet<String>,
    pub projects: Vec<ProjectSummary>,
    pub sources: Vec<SourceStats>,
    pub active_detail: Option<SessionDetail>,
    pub active_memories: Vec<MemoryRecord>,
    pub review_memories: Vec<MemoryRecord>,
    pub all_memories: Vec<MemoryRecord>,
    pub global_prefs: Vec<MemoryRecord>,
    pub connect_agents: Vec<AgentConnectStatus>,
    pub registered_sources: Vec<RegisteredSourceRecord>,
    pub handoffs: Vec<HandoffRecord>,
    pub uninstall_plan: Option<UninstallPlan>,
    pub project_native_memories: Vec<NativeMemoryRecord>,
    pub global_native_memories: Vec<NativeMemoryRecord>,
    pub all_native_memories: Vec<NativeMemoryRecord>,
    pub all_native_total: usize,
    pub all_native_by_agent: Vec<(String, usize)>,
    pub native_projects_top: Vec<(String, usize)>,
    pub cli_agents: Vec<CliAgentInfo>,
    pub auto_organize_candidates: Vec<ProjectDeltaCandidate>,
    pub recent_organize_runs: Vec<OrganizeRunRecord>,
    pub daily_organize_usage: DailyOrganizeUsage,
    pub cache_telemetry: CacheTelemetrySummary,
    pub latest_cache_event_id: i64,
    pub latest_event_id: i64,
    pub orca_bot_names: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct ConnectPreviewData {
    pub agent: String,
    pub scope: ConnectScope,
    pub preview: Result<ConfigPatchPreview, String>,
}

#[derive(Clone, Debug)]
pub struct TransferReceipt {
    pub target_agent: String,
    pub target_path: String,
    pub resume_command: String,
    pub backup_path: Option<String>,
    pub events_written: usize,
    pub secrets_redacted: usize,
    pub reused: bool,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub label: String,
    pub subtitle: String,
    pub group: String,
    pub action: PaletteAction,
}

#[derive(Clone, Debug)]
pub enum PaletteAction {
    SwitchView(ActiveView),
    OpenTransfer,
    OpenProjectTab(ProjectTab),
    RunSync,
    OpenSession(String),
}

#[derive(Clone, Debug)]
pub struct InitialViewConfig {
    pub view: ActiveView,
    pub overview_content_scope: OverviewContentScope,
    pub transfer_mode: Option<TransferMode>,
    pub transfer_draft_mode: Option<TransferDraftMode>,
    pub transfer_draft_ai_demo: bool,
    pub project_tab: Option<ProjectTab>,
    pub cache_scope: Option<CacheScope>,
    pub cache_drill: Option<CacheDrillLevel>,
    pub settings_tab: Option<SettingsTab>,
    pub settings_uninstall_open: bool,
    pub settings_uninstall_agents_open: bool,
    pub settings_auto_organize: bool,
    pub project_brief_editing: bool,
    pub organize_modal_phase: Option<OrganizeModalPhase>,
    pub palette_open: bool,
    pub project_picker_open: bool,
    pub project_picker_tab: ProjectPickerTab,
    pub sidebar_sources_open: bool,
    pub sidebar_projects_open: bool,
    pub connect_diff_open: bool,
    pub connect_batch_open: bool,
    pub update_modal_demo: bool,
    pub route_hub_flipped_demo: bool,
    pub show_tool_calls: bool,
    pub simulate_syncing: bool,
}

impl Default for InitialViewConfig {
    fn default() -> Self {
        Self {
            view: ActiveView::Overview,
            overview_content_scope: OverviewContentScope::Project,
            transfer_mode: None,
            transfer_draft_mode: None,
            transfer_draft_ai_demo: false,
            project_tab: None,
            cache_scope: None,
            cache_drill: None,
            settings_tab: None,
            settings_uninstall_open: false,
            settings_uninstall_agents_open: false,
            settings_auto_organize: false,
            project_brief_editing: false,
            organize_modal_phase: None,
            palette_open: false,
            project_picker_open: false,
            project_picker_tab: ProjectPickerTab::Curated,
            sidebar_sources_open: true,
            sidebar_projects_open: true,
            connect_diff_open: false,
            connect_batch_open: false,
            update_modal_demo: false,
            route_hub_flipped_demo: false,
            show_tool_calls: false,
            simulate_syncing: false,
        }
    }
}

pub fn parse_initial_view(s: &str) -> InitialViewConfig {
    let mut cfg = InitialViewConfig::default();
    match s.trim().to_ascii_lowercase().as_str() {
        "overview" | "home" | "cache" => {
            cfg.view = ActiveView::Overview;
            cfg.overview_content_scope = OverviewContentScope::Project;
        }
        "overview-hub-back" => {
            cfg.view = ActiveView::Overview;
            cfg.overview_content_scope = OverviewContentScope::Project;
            cfg.route_hub_flipped_demo = true;
        }
        "overview-global" | "overview-all" => {
            cfg.view = ActiveView::Overview;
            cfg.overview_content_scope = OverviewContentScope::All;
        }
        "conversations" | "conv" => {
            cfg.view = ActiveView::Conversations;
        }
        "transfer" | "conv-transfer" => {
            cfg.view = ActiveView::Transfer;
            cfg.transfer_mode = Some(TransferMode::Native);
        }
        "transfer-draft" => {
            cfg.view = ActiveView::Transfer;
            cfg.transfer_mode = Some(TransferMode::Draft);
            cfg.transfer_draft_mode = Some(TransferDraftMode::Pointer);
        }
        "transfer-draft-ai" => {
            cfg.view = ActiveView::Transfer;
            cfg.transfer_mode = Some(TransferMode::Draft);
            cfg.transfer_draft_mode = Some(TransferDraftMode::AiSummary);
            cfg.transfer_draft_ai_demo = true;
        }
        "project" | "project-context" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
        }
        "project-l0" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.cache_scope = Some(CacheScope::AllProjects);
            cfg.cache_drill = Some(CacheDrillLevel::L0);
        }
        "project-single-l0" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.cache_scope = Some(CacheScope::SingleProject);
            cfg.cache_drill = Some(CacheDrillLevel::L0);
        }
        "project-l1" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.cache_scope = Some(CacheScope::AllProjects);
            cfg.cache_drill = Some(CacheDrillLevel::L1);
        }
        "project-l2" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.cache_scope = Some(CacheScope::AllProjects);
            cfg.cache_drill = Some(CacheDrillLevel::L2);
        }
        "project-picker" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.project_picker_open = true;
            cfg.project_picker_tab = ProjectPickerTab::Curated;
        }
        "project-picker-all" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.project_picker_open = true;
            cfg.project_picker_tab = ProjectPickerTab::All;
        }
        "sidebar-collapsed" => {
            cfg.view = ActiveView::Conversations;
            cfg.sidebar_projects_open = false;
        }
        "project-handoff" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Handoff);
        }
        "project-review" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
        }
        "connect" | "connect-default" => {
            cfg.view = ActiveView::Connect;
        }
        "connect-diff" => {
            cfg.view = ActiveView::Connect;
            cfg.connect_diff_open = true;
        }
        "connect-batch" => {
            cfg.view = ActiveView::Connect;
            cfg.connect_batch_open = true;
        }
        "update-modal" => {
            cfg.view = ActiveView::Overview;
            cfg.update_modal_demo = true;
        }
        "settings" | "settings-default" => {
            cfg.view = ActiveView::Settings;
        }
        "settings-uninstall" | "uninstall" => {
            cfg.view = ActiveView::Settings;
            cfg.settings_uninstall_open = true;
        }
        "settings-auto-organize" | "auto-organize" => {
            cfg.view = ActiveView::Settings;
            cfg.settings_auto_organize = true;
        }
        "settings-uninstall-agents" => {
            cfg.view = ActiveView::Settings;
            cfg.settings_uninstall_open = true;
            cfg.settings_uninstall_agents_open = true;
        }
        "project-brief-edit" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.cache_scope = Some(CacheScope::SingleProject);
            cfg.cache_drill = Some(CacheDrillLevel::L0);
            cfg.project_brief_editing = true;
        }
        "project-organize" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.organize_modal_phase = Some(OrganizeModalPhase::Config);
        }
        "project-organize-running" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
            cfg.organize_modal_phase = Some(OrganizeModalPhase::Running);
        }
        "settings-ai" | "settings-ai-auto" => {
            cfg.view = ActiveView::Settings;
            cfg.settings_tab = Some(SettingsTab::AiAndAuto);
        }
        "settings-sources" => {
            cfg.view = ActiveView::Settings;
            cfg.settings_tab = Some(SettingsTab::Sources);
        }
        "settings-privacy" => {
            cfg.view = ActiveView::Settings;
            cfg.settings_tab = Some(SettingsTab::PrivacyAndMaintenance);
        }
        "syncing" => {
            cfg.view = ActiveView::Conversations;
            cfg.simulate_syncing = true;
        }
        "conv-tools" => {
            cfg.view = ActiveView::Conversations;
            cfg.show_tool_calls = true;
        }
        "cmd" | "palette" => {
            cfg.view = ActiveView::Conversations;
            cfg.palette_open = true;
        }
        _ => {}
    }
    cfg
}

/// True for tool-role records or events with blank/whitespace-only text content.
pub fn is_tool_or_empty_event(ev: &EventRecord) -> bool {
    ev.role == "tool" || ev.content.trim().is_empty()
}

/// Text to show for a tool/non-text record when `show_tool_calls` is enabled.
/// Returns `None` if both `content` and `raw_tool_summary` are empty (skip completely).
pub fn event_tool_display_text(ev: &EventRecord) -> Option<String> {
    let c = ev.content.trim();
    if !c.is_empty() {
        return Some(c.to_string());
    }
    let s = ev.raw_tool_summary.trim();
    if !s.is_empty() {
        return Some(s.to_string());
    }
    None
}

/// True if an event is a non-empty user/assistant/summary conversational turn.
pub fn is_text_turn(ev: &EventRecord) -> bool {
    matches!(ev.role.as_str(), "user" | "assistant" | "summary") && !ev.content.trim().is_empty()
}

pub fn is_pinned_project(name: &str, cfg: &AppConfig) -> bool {
    cfg.pinned_projects.iter().any(|p| p == name)
}

pub fn is_hidden_project(name: &str, cfg: &AppConfig) -> bool {
    cfg.hidden_projects.iter().any(|p| p == name)
}

pub fn is_custom_project(name: &str, cfg: &AppConfig) -> bool {
    cfg.custom_projects.iter().any(|c| c.name == name)
}

/// Curated rule: pinned OR custom OR has memories/pending/conflicts OR (non-noise && >= 2 sessions),
/// and never hidden.
pub fn is_curated_project(p: &ProjectSummary, cfg: &AppConfig) -> bool {
    if is_hidden_project(&p.project, cfg) {
        return false;
    }
    if is_pinned_project(&p.project, cfg) || is_custom_project(&p.project, cfg) {
        return true;
    }
    if p.memory_count > 0 || p.pending_count > 0 || p.conflict_count > 0 {
        return true;
    }
    !is_noise_project_path(&p.project_path) && p.session_count >= 2
}

/// Format a project key for UI display:
/// - `"orca/*"` -> `"Orca Bots"`
/// - `"orca/<slug>"` -> `bot.json` display name from `orca_bot_names`, or `<slug>`
/// - anything else -> raw project key
pub fn display_project_label(project: &str, orca_bot_names: &BTreeMap<String, String>) -> String {
    if project == memory_core::ORCA_BOTS_GROUP_FILTER {
        return t!("nav.orca_bots").into_owned();
    }
    if let Some(name) = orca_bot_names.get(project) {
        if !name.trim().is_empty() {
            return name.clone();
        }
    }
    if memory_core::is_orca_bot_project(project, "") {
        return memory_core::orca_bot_slug(project).to_string();
    }
    project.to_string()
}

/// Merge discovered DB projects with `config.custom_projects`, ordering pinned projects first.
pub fn merge_projects_with_custom(
    projects: &[ProjectSummary],
    cfg: &AppConfig,
) -> Vec<ProjectSummary> {
    let mut out = projects.to_vec();
    for cp in &cfg.custom_projects {
        let name = cp.name.trim();
        if name.is_empty() || out.iter().any(|p| p.project == name) {
            continue;
        }
        out.push(ProjectSummary {
            project: name.to_string(),
            project_path: cp.path.clone(),
            session_count: 0,
            event_count: 0,
            memory_count: 0,
            pending_count: 0,
            conflict_count: 0,
            last_ts: String::new(),
            last_ts_epoch: 0,
            sources: vec![],
        });
    }
    out.sort_by(|a, b| {
        let pa = cfg.pinned_projects.iter().position(|n| n == &a.project);
        let pb = cfg.pinned_projects.iter().position(|n| n == &b.project);
        match (pa, pb) {
            (Some(ia), Some(ib)) => ia.cmp(&ib),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => b
                .last_ts_epoch
                .cmp(&a.last_ts_epoch)
                .then_with(|| a.project.cmp(&b.project)),
        }
    });
    out
}

/// Filter merged projects by tab (`Curated`, `All`, `Hidden`) and search query.
/// If the curated bucket is empty, falls back to non-hidden projects.
pub fn filter_projects_for_tab(
    projects: &[ProjectSummary],
    cfg: &AppConfig,
    tab: ProjectPickerTab,
    query: &str,
) -> Vec<ProjectSummary> {
    let has_curated = projects.iter().any(|p| is_curated_project(p, cfg));
    let q = query.trim().to_ascii_lowercase();
    projects
        .iter()
        .filter(|p| match tab {
            ProjectPickerTab::Curated => {
                if has_curated {
                    is_curated_project(p, cfg)
                } else {
                    !is_hidden_project(&p.project, cfg)
                }
            }
            ProjectPickerTab::All => true,
            ProjectPickerTab::Hidden => is_hidden_project(&p.project, cfg),
        })
        .filter(|p| {
            q.is_empty()
                || p.project.to_ascii_lowercase().contains(&q)
                || p.project_path.to_ascii_lowercase().contains(&q)
        })
        .cloned()
        .collect()
}

pub fn count_curated_projects(projects: &[ProjectSummary], cfg: &AppConfig) -> usize {
    let n = projects.iter().filter(|p| is_curated_project(p, cfg)).count();
    if n > 0 {
        n
    } else {
        projects
            .iter()
            .filter(|p| !is_hidden_project(&p.project, cfg))
            .count()
    }
}

pub fn count_hidden_projects(projects: &[ProjectSummary], cfg: &AppConfig) -> usize {
    projects
        .iter()
        .filter(|p| is_hidden_project(&p.project, cfg))
        .count()
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn parse_local_datetime(ts: &str) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(ts.trim())
        .ok()
        .map(|dt| dt.with_timezone(&chrono::Local))
}

pub fn short_date(ts: &str) -> String {
    if let Some(dt) = parse_local_datetime(ts) {
        return dt.format("%m-%d").to_string();
    }
    if ts.len() >= 10 {
        ts[5..10].to_string()
    } else {
        ts.to_string()
    }
}

pub fn short_hhmm(ts: &str) -> String {
    if let Some(dt) = parse_local_datetime(ts) {
        return dt.format("%H:%M").to_string();
    }
    if let Some(pos) = ts.find('T') {
        let rest = &ts[pos + 1..];
        if rest.len() >= 5 {
            return rest[..5].to_string();
        }
    }
    if ts.len() >= 16 {
        return ts[11..16].to_string();
    }
    t!("time.just_now").into_owned()
}

#[allow(dead_code)]
pub fn short_hhmmss(ts: &str) -> String {
    if let Some(dt) = parse_local_datetime(ts) {
        return dt.format("%H:%M:%S").to_string();
    }
    if let Some(pos) = ts.find('T') {
        let rest = &ts[pos + 1..];
        if rest.len() >= 8 {
            return rest[..8].to_string();
        }
    }
    ts.to_string()
}

/// Live zero-LLM pointer handoff prompt builder for View 2 (`TransferDraftMode::Pointer`).
///
/// Gives the receiving Agent session metadata, MCP/CLI read commands, classified disk
/// `origin_path`, optional concise L0/L1 context, and follow-up question — without dumping
/// raw verbatim transcript turns.
#[cfg(test)]
pub fn compose_pointer_handoff_prompt(
    session: &SessionRecord,
    text_turn_count: usize,
    project_memories: &[MemoryRecord],
    include_memories: bool,
    include_origin_path: bool,
    include_path: bool,
    next_question: &str,
) -> String {
    let refs: Vec<&MemoryRecord> = project_memories.iter().collect();
    compose_pointer_handoff_prompt_refs(
        session,
        text_turn_count,
        &refs,
        include_memories,
        include_origin_path,
        include_path,
        next_question,
    )
}

pub fn compose_pointer_handoff_prompt_refs(
    session: &SessionRecord,
    text_turn_count: usize,
    project_memories: &[&MemoryRecord],
    include_memories: bool,
    include_origin_path: bool,
    include_path: bool,
    next_question: &str,
) -> String {
    let agent = crate::theme::agent_short_name(&session.source);
    let ts_label = if session.last_ts.trim().is_empty() {
        "-".to_string()
    } else {
        short_date(&session.last_ts)
    };
    let mut lines = Vec::new();
    lines.push(
        t!(
            "draft.pointer_intro",
            agent = agent.as_str(),
            title = session.title.as_str()
        )
        .into_owned(),
    );
    lines.push(String::new());
    lines.push(
        t!(
            "draft.pointer_session_line",
            agent = agent.as_str(),
            turns = text_turn_count,
            ts = ts_label.as_str()
        )
        .into_owned(),
    );
    lines.push(t!("draft.pointer_session_id_line", sid = session.session_id.as_str()).into_owned());
    if !session.project.trim().is_empty() {
        lines.push(t!("draft.pointer_project_line", project = session.project.as_str()).into_owned());
    }
    if include_path && !session.project_path.trim().is_empty() {
        lines.push(
            t!(
                "draft.pointer_project_dir_line",
                path = session.project_path.trim()
            )
            .into_owned(),
        );
    }

    lines.push(String::new());
    lines.push(t!("draft.pointer_raw_header").into_owned());
    lines.push(
        t!(
            "draft.pointer_read_mcp",
            sid = session.session_id.as_str(),
            project = session.project.as_str()
        )
        .into_owned(),
    );
    lines.push(t!("draft.pointer_read_cli", sid = session.session_id.as_str()).into_owned());
    if include_origin_path {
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
    }

    if include_memories && !project_memories.is_empty() {
        let mut mem_lines = Vec::new();
        if let Some(l0) = project_memories
            .iter()
            .find(|m| m.status == "active" && m.tier == "l0" && !m.body.trim().is_empty())
        {
            let compact_l0 = memory_core::truncate_chars(
                &memory_core::compact_whitespace(l0.body.trim()),
                400,
            );
            mem_lines.push(t!("draft.pointer_l0_label", text = compact_l0.as_str()).into_owned());
        }
        for m in project_memories
            .iter()
            .filter(|m| m.status == "active" && m.auto_load && m.tier == "l1")
            .take(8)
        {
            let summary = if m.summary.trim().is_empty() {
                memory_core::truncate_chars(m.body.trim(), 120)
            } else {
                m.summary.trim().to_string()
            };
            mem_lines.push(
                t!(
                    "draft.pointer_l1_item",
                    kind = crate::theme::memory_kind_label(&m.kind),
                    title = m.title.as_str(),
                    summary = summary.as_str()
                )
                .into_owned(),
            );
        }
        if !mem_lines.is_empty() {
            lines.push(String::new());
            lines.push(t!("draft.pointer_memories_header").into_owned());
            lines.extend(mem_lines);
        }
    }

    let q = next_question.trim();
    if !q.is_empty() {
        lines.push(String::new());
        lines.push(t!("draft.pointer_next_header").into_owned());
        lines.push(q.to_string());
    }

    lines.push(String::new());
    lines.push(t!("draft.pointer_closing").into_owned());

    memory_core::redact_secrets_cow(&lines.join("\n")).into_owned()
}

/// Live client-side draft builder for View 3 (MemoDock-style Project Relay Workbench).
#[allow(dead_code)]
pub fn compose_relay_draft(
    project: &str,
    goal: &str,
    items: &[(SessionRecord, EventRecord)],
    picked_keys: &BTreeSet<i64>,
    kinds: &BTreeMap<i64, String>,
    include_citations: bool,
) -> String {
    let mut lines = Vec::new();
    lines.push(t!("draft.relay_title", project = project).into_owned());
    let g = goal.trim();
    let goal_text = if g.is_empty() {
        t!("draft.relay_goal_empty").into_owned()
    } else {
        g.to_string()
    };
    lines.push(t!("draft.relay_goal", goal = goal_text.as_str()).into_owned());
    lines.push(String::new());

    let buckets = [
        ("decision", t!("memory_kind.decision")),
        ("verify", t!("memory_kind.verify")),
        ("pitfall", t!("memory_kind.pitfall")),
        ("rule", t!("memory_kind.rule")),
    ];
    for (bucket_key, label) in buckets {
        let matched: Vec<_> = items
            .iter()
            .filter(|(_, ev)| {
                picked_keys.contains(&ev.id)
                    && !ev.content.trim().is_empty()
                    && kinds.get(&ev.id).map(String::as_str).unwrap_or("decision") == bucket_key
            })
            .collect();
        if matched.is_empty() {
            continue;
        }
        lines.push(t!("draft.relay_bucket", label = label.as_ref()).into_owned());
        for (sess, ev) in matched {
            if include_citations {
                lines.push(
                    t!(
                        "draft.relay_citation",
                        agent = crate::theme::agent_short_name(&sess.source),
                        date = short_date(&ev.ts),
                        id = ev.id
                    )
                    .into_owned(),
                );
            }
            let clean = memory_core::redact_secrets(ev.content.trim());
            lines.push(format!("> {}", memory_core::truncate_chars(&clean, 280)));
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

#[allow(dead_code)]
pub fn next_relay_kind(cur: &str) -> &'static str {
    match cur {
        "decision" => "verify",
        "verify" => "pitfall",
        "pitfall" => "rule",
        _ => "decision",
    }
}

#[allow(dead_code)]
pub fn relay_kind_label(cur: &str) -> String {
    match cur {
        "verify" => t!("memory_kind.verify").into_owned(),
        "pitfall" => t!("memory_kind.pitfall").into_owned(),
        "rule" => t!("memory_kind.rule").into_owned(),
        _ => t!("memory_kind.decision").into_owned(),
    }
}

pub fn build_palette_items(
    query: &str,
    sessions: &[SessionRecord],
) -> Vec<PaletteItem> {
    let q = query.trim().to_lowercase();
    let group_actions = t!("palette.group_actions").into_owned();
    let group_sessions = t!("palette.group_sessions").into_owned();
    let actions = vec![
        PaletteItem {
            label: t!("palette.open_overview").into_owned(),
            subtitle: t!("palette.open_overview_sub").into_owned(),
            group: group_actions.clone(),
            action: PaletteAction::SwitchView(ActiveView::Overview),
        },
        PaletteItem {
            label: t!("palette.open_connect").into_owned(),
            subtitle: t!("palette.open_connect_sub").into_owned(),
            group: group_actions.clone(),
            action: PaletteAction::SwitchView(ActiveView::Connect),
        },
        PaletteItem {
            label: t!("palette.open_transfer").into_owned(),
            subtitle: t!("palette.open_transfer_sub").into_owned(),
            group: group_actions.clone(),
            action: PaletteAction::OpenTransfer,
        },
        PaletteItem {
            label: t!("palette.open_cache").into_owned(),
            subtitle: t!("palette.open_cache_sub").into_owned(),
            group: group_actions.clone(),
            action: PaletteAction::OpenProjectTab(ProjectTab::Context),
        },
        PaletteItem {
            label: t!("palette.open_handoff").into_owned(),
            subtitle: t!("palette.open_handoff_sub").into_owned(),
            group: group_actions.clone(),
            action: PaletteAction::OpenProjectTab(ProjectTab::Handoff),
        },
        PaletteItem {
            label: t!("palette.run_sync").into_owned(),
            subtitle: t!("palette.run_sync_sub").into_owned(),
            group: group_actions,
            action: PaletteAction::RunSync,
        },
    ];

    let mut out: Vec<PaletteItem> = actions
        .into_iter()
        .filter(|it| {
            q.is_empty()
                || it.label.to_lowercase().contains(&q)
                || it.subtitle.to_lowercase().contains(&q)
        })
        .collect();

    let mut sess_hits = 0usize;
    for s in sessions {
        if sess_hits >= 8 {
            break;
        }
        let hay = format!("{} {} {}", s.title, s.project, s.summary).to_lowercase();
        if q.is_empty() || hay.contains(&q) {
            out.push(PaletteItem {
                label: s.title.clone(),
                subtitle: format!(
                    "{} · {} · {}",
                    crate::theme::agent_short_name(&s.source),
                    s.project,
                    short_date(&s.last_ts)
                ),
                group: group_sessions.clone(),
                action: PaletteAction::OpenSession(s.session_id.clone()),
            });
            sess_hits += 1;
        }
    }
    out
}

pub fn uninstall_has_removable(plan: Option<&UninstallPlan>, purge_data: bool) -> bool {
    if purge_data {
        return true;
    }
    let Some(p) = plan else {
        return false;
    };
    !p.agents.is_empty() || !p.cli_paths.is_empty() || p.watch_active
}

pub fn uninstall_agent_artifact_tags(item: &UninstallAgentItem) -> String {
    let mut parts = Vec::new();
    if item.mcp_config_path.is_some() {
        parts.push("MCP");
    }
    if item.skill_path.is_some() {
        parts.push("Skill");
    }
    if item.hook_config_path.is_some() {
        parts.push("Hooks");
    }
    parts.join(" · ")
}

pub fn uninstall_summary_subtitle(plan: Option<&UninstallPlan>) -> String {
    let Some(p) = plan else {
        return t!("uninstall.none_detected").into_owned();
    };
    let mut parts = Vec::new();
    if !p.agents.is_empty() {
        let mut kinds = Vec::new();
        if p.agents.iter().any(|a| a.mcp_config_path.is_some()) {
            kinds.push("MCP");
        }
        if p.agents.iter().any(|a| a.skill_path.is_some()) {
            kinds.push("Skill");
        }
        if p.agents.iter().any(|a| a.hook_config_path.is_some()) {
            kinds.push("Hooks");
        }
        if kinds.is_empty() {
            parts.push(t!("uninstall.agent_items", count = p.agents.len()).into_owned());
        } else {
            parts.push(
                t!(
                    "uninstall.agent_items_with_kinds",
                    count = p.agents.len(),
                    kinds = kinds.join(" / ")
                )
                .into_owned(),
            );
        }
    }
    if !p.cli_paths.is_empty() {
        parts.push(t!("uninstall.cli_entry").into_owned());
    }
    if p.watch_active {
        parts.push(t!("uninstall.bg_watcher").into_owned());
    }
    match parts.len() {
        0 => t!("uninstall.none_detected_default").into_owned(),
        1 => parts.remove(0),
        2 => t!("uninstall.pair_join", a = parts[0].as_str(), b = parts[1].as_str()).into_owned(),
        _ => t!(
            "uninstall.triple_join",
            a = parts[0].as_str(),
            b = parts[1].as_str(),
            c = parts[2].as_str()
        )
        .into_owned(),
    }
}

// ---------------------------------------------------------------------------
// Auto-organize (background scheduler) helpers
// ---------------------------------------------------------------------------

/// True when the app was launched with `--demo`, `--seed-demo`, or any `--view` driver flag.
/// Demo mode must NEVER spawn real CLI agents.
pub fn is_demo_mode_from_args(args: &[String], initial_view: Option<&str>) -> bool {
    initial_view.is_some()
        || args.iter().any(|a| {
            a == "--demo" || a == "--seed-demo" || a == "--view" || a.starts_with("--view=")
        })
}

pub fn auto_mode_index(mode: AutoOrganizeMode) -> usize {
    match mode {
        AutoOrganizeMode::Auto => 0,
        AutoOrganizeMode::Off | AutoOrganizeMode::Remind => 1,
    }
}

pub fn auto_mode_from_index(idx: usize) -> AutoOrganizeMode {
    match idx {
        0 => AutoOrganizeMode::Auto,
        _ => AutoOrganizeMode::Off,
    }
}

/// Compact token count: `820`, `9.4k`, `14k`.
pub fn format_tokens_k(n: i64) -> String {
    let n = n.max(0);
    if n < 1_000 {
        n.to_string()
    } else if n < 10_000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        format!("{}k", (n as f64 / 1000.0).round() as i64)
    }
}

pub fn format_usage_label(u: &DailyOrganizeUsage) -> String {
    t!(
        "organize_status.usage_label",
        runs = u.runs_today,
        runs_limit = u.runs_limit,
        tokens = format_tokens_k(u.input_tokens_today as i64),
        tokens_limit = format_tokens_k(u.tokens_limit as i64)
    )
    .into_owned()
}

/// Fraction (0..=1) of the tighter daily cap already consumed.
pub fn usage_ratio(u: &DailyOrganizeUsage) -> f32 {
    let runs = if u.runs_limit == 0 {
        1.0
    } else {
        u.runs_today as f32 / u.runs_limit as f32
    };
    let toks = if u.tokens_limit == 0 {
        1.0
    } else {
        u.input_tokens_today as f32 / u.tokens_limit as f32
    };
    runs.max(toks).clamp(0.0, 1.0)
}

/// Step a bounded numeric setting by `delta`.
pub fn step_value(cur: usize, delta: i64, min: usize, max: usize) -> usize {
    let next = cur as i64 + delta;
    next.clamp(min as i64, max as i64) as usize
}

/// `MM-DD HH:MM` slice of an RFC3339 timestamp.
pub fn format_run_time(created_at: &str) -> String {
    format!("{} {}", short_date(created_at), short_hhmm(created_at))
}

pub fn organize_run_status(run: &OrganizeRunRecord) -> (String, crate::theme::PillTone) {
    use crate::theme::PillTone;
    match run.status.as_str() {
        "ok" => (t!("organize_status.ok").into_owned(), PillTone::Ok),
        "noop" => (t!("organize_status.noop").into_owned(), PillTone::Neutral),
        "failed" => (t!("organize_status.failed").into_owned(), PillTone::Rose),
        "cancelled" => (t!("organize_status.cancelled").into_owned(), PillTone::Neutral),
        "quota_paused" => (t!("organize_status.quota_paused").into_owned(), PillTone::Ochre),
        _ => (t!("organize_status.unknown").into_owned(), PillTone::Neutral),
    }
}

/// One-line outcome: localized brief update + card count, no-op, or short failure note.
pub fn organize_run_summary(run: &OrganizeRunRecord) -> String {
    match run.status.as_str() {
        "ok" => {
            let mut parts = Vec::new();
            if run.brief_updated {
                parts.push(t!("organize_status.brief_updated").into_owned());
            }
            if run.cards_applied > 0 {
                parts.push(t!("organize_status.cards_added", count = run.cards_applied).into_owned());
            }
            if parts.is_empty() {
                t!("organize_status.noop").into_owned()
            } else {
                parts.join(" · ")
            }
        }
        "noop" => t!("organize_status.noop").into_owned(),
        "failed" | "quota_paused" => {
            let msg = run.error_message.trim();
            if msg.is_empty() {
                t!("organize_status.incomplete").into_owned()
            } else {
                memory_core::truncate_chars(msg, 28)
            }
        }
        _ => String::new(),
    }
}

/// Detailed run summary preserving model tag and a longer error message for diagnostics/toasts.
pub fn organize_run_detail_summary(run: &OrganizeRunRecord, max_chars: usize) -> String {
    match run.status.as_str() {
        "failed" | "quota_paused" => {
            let msg = run.error_message.trim();
            let body = if msg.is_empty() {
                t!("organize_status.incomplete").into_owned()
            } else if !run.model.trim().is_empty() {
                format!("[{}] {}", run.model.trim(), msg)
            } else {
                msg.to_string()
            };
            memory_core::truncate_chars(&body, max_chars.max(24))
        }
        _ => organize_run_summary(run),
    }
}

/// Semantic health verdict for L0 opening-context token footprint (replaces misleading `%` bars).
/// Returns `(short_label, card_badge_label, tone)`.
pub fn l0_budget_health(tokens: usize, budget: usize) -> (String, String, crate::theme::PillTone) {
    use crate::theme::PillTone;
    if tokens == 0 {
        return (
            t!("l0_health.empty_short").into_owned(),
            t!("l0_health.empty_badge").into_owned(),
            PillTone::Neutral,
        );
    }
    let pct = ((tokens as f64 / budget.max(1) as f64) * 100.0).round() as u32;
    if pct <= 35 {
        (
            t!("l0_health.light_short").into_owned(),
            t!("l0_health.light_badge").into_owned(),
            PillTone::Ok,
        )
    } else if pct <= 70 {
        (
            t!("l0_health.medium_short").into_owned(),
            t!("l0_health.medium_badge").into_owned(),
            PillTone::Ok,
        )
    } else if pct <= 90 {
        (
            t!("l0_health.full_short").into_owned(),
            t!("l0_health.full_badge").into_owned(),
            PillTone::Ochre,
        )
    } else {
        (
            t!("l0_health.over_short").into_owned(),
            t!("l0_health.over_badge").into_owned(),
            PillTone::Rose,
        )
    }
}

/// Compute single-project opening-context token breakdown:
/// `(brief_tokens, auto_l1_count, auto_l1_tokens, global_tokens)`.
pub fn compute_single_project_l0_tokens(
    active_memories: &[MemoryRecord],
    global_prefs: &[MemoryRecord],
    receive_shared_prefs: bool,
) -> (usize, usize, usize, usize) {
    let brief_tok: usize = active_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l0")
        .map(|m| m.token_estimate.max(0) as usize)
        .sum();
    let mut auto_l1_count = 0usize;
    let mut auto_l1_tok = 0usize;
    for m in active_memories {
        if m.status == "active" && m.tier == "l1" && m.auto_load {
            auto_l1_count += 1;
            auto_l1_tok += m.token_estimate.max(0) as usize;
        }
    }
    let global_tok = if receive_shared_prefs {
        global_prefs
            .iter()
            .filter(|m| m.status == "active" && m.auto_load)
            .map(|m| m.token_estimate.max(0) as usize)
            .sum()
    } else {
        0
    };
    (brief_tok, auto_l1_count, auto_l1_tok, global_tok)
}

/// Summarize per-project L0 startup footprints across all projects without summing budgets.
pub fn compute_all_projects_l0_summary(
    merged_projects: &[ProjectSummary],
    all_memories: &[MemoryRecord],
    global_prefs: &[MemoryRecord],
    budget: usize,
) -> AllProjectsL0Summary {
    let global_tok: usize = global_prefs
        .iter()
        .filter(|m| m.status == "active" && m.auto_load)
        .map(|m| m.token_estimate.max(0) as usize)
        .sum();

    let mut map: BTreeMap<String, ProjectL0Footprint> = BTreeMap::new();
    for p in merged_projects {
        if p.project.is_empty() {
            continue;
        }
        map.entry(p.project.clone()).or_insert_with(|| ProjectL0Footprint {
            project: p.project.clone(),
            brief_tokens: 0,
            auto_l1_count: 0,
            auto_l1_tokens: 0,
            global_tokens: 0,
            total_tokens: 0,
            has_brief: false,
            l1_total_count: 0,
            session_count: p.session_count.max(0),
            brief_source_agent: None,
            brief_updated_at: String::new(),
        });
    }

    for m in all_memories {
        if m.status != "active" || m.scope != "project" || m.project.is_empty() {
            continue;
        }
        let row = map.entry(m.project.clone()).or_insert_with(|| ProjectL0Footprint {
            project: m.project.clone(),
            brief_tokens: 0,
            auto_l1_count: 0,
            auto_l1_tokens: 0,
            global_tokens: 0,
            total_tokens: 0,
            has_brief: false,
            l1_total_count: 0,
            session_count: 0,
            brief_source_agent: None,
            brief_updated_at: String::new(),
        });
        if m.tier == "l0" {
            let has_content = !m.body.trim().is_empty() || m.token_estimate > 0;
            row.has_brief = row.has_brief || has_content;
            row.brief_tokens += m.token_estimate.max(0) as usize;
            if row.brief_updated_at.is_empty() || m.updated_at >= row.brief_updated_at {
                row.brief_updated_at = m.updated_at.clone();
                if let Some(ref ag) = m.source_agent {
                    if !ag.trim().is_empty() {
                        row.brief_source_agent = Some(ag.clone());
                    }
                }
            }
        } else if m.tier == "l1" {
            row.l1_total_count += 1;
            if m.auto_load {
                row.auto_l1_count += 1;
                row.auto_l1_tokens += m.token_estimate.max(0) as usize;
            }
        }
    }

    let mut built_count = 0usize;
    let mut over_budget_count = 0usize;
    let mut heavy_count = 0usize;
    let mut max_project_tokens = 0usize;
    let mut max_project_name: Option<String> = None;
    let mut max_has_brief = false;

    let mut rows: Vec<ProjectL0Footprint> = map.into_values().collect();
    for row in &mut rows {
        if row.has_brief || row.auto_l1_count > 0 {
            row.global_tokens = global_tok;
            row.total_tokens = row.brief_tokens + row.auto_l1_tokens + row.global_tokens;
        } else {
            row.global_tokens = 0;
            row.total_tokens = 0;
        }
        if row.has_brief {
            built_count += 1;
        }
        let (_, _, tone) = l0_budget_health(row.total_tokens, budget);
        match tone {
            crate::theme::PillTone::Rose => over_budget_count += 1,
            crate::theme::PillTone::Ochre => heavy_count += 1,
            _ => {}
        }
        if row.total_tokens > max_project_tokens
            || (row.total_tokens == max_project_tokens
                && row.total_tokens > 0
                && row.has_brief
                && !max_has_brief)
        {
            max_project_tokens = row.total_tokens;
            max_project_name = Some(row.project.clone());
            max_has_brief = row.has_brief;
        }
    }

    rows.sort_by(|a, b| {
        b.has_brief
            .cmp(&a.has_brief)
            .then_with(|| b.total_tokens.cmp(&a.total_tokens))
            .then_with(|| b.l1_total_count.cmp(&a.l1_total_count))
            .then_with(|| b.session_count.cmp(&a.session_count))
            .then_with(|| a.project.cmp(&b.project))
    });

    let total_projects = rows.len();
    AllProjectsL0Summary {
        total_projects,
        built_count,
        over_budget_count,
        heavy_count,
        max_project_tokens,
        max_project_name,
        rows,
    }
}

/// Cross-project L0 health badge verdict based on per-project caps rather than summed tokens.
pub fn l0_all_projects_health(summary: &AllProjectsL0Summary) -> (String, crate::theme::PillTone) {
    use crate::theme::PillTone;
    if summary.built_count == 0 && summary.max_project_tokens == 0 {
        (t!("l0_health.all_empty").into_owned(), PillTone::Neutral)
    } else if summary.over_budget_count > 0 {
        (
            t!("l0_health.all_over", count = summary.over_budget_count).into_owned(),
            PillTone::Rose,
        )
    } else if summary.heavy_count > 0 {
        (
            t!("l0_health.all_heavy", count = summary.heavy_count).into_owned(),
            PillTone::Ochre,
        )
    } else {
        (t!("l0_health.all_healthy").into_owned(), PillTone::Ok)
    }
}

pub fn organize_run_can_rollback(run: &OrganizeRunRecord) -> bool {
    run.brief_updated && run.previous_brief.is_some()
}

/// Counts of organized cards by persisted status: `(active, pending, conflict)`.
pub fn organize_card_counts(cards: &[memory_core::OrganizedCardPreview]) -> (usize, usize, usize) {
    let mut active = 0usize;
    let mut pending = 0usize;
    let mut conflict = 0usize;
    for card in cards {
        match card.status.as_str() {
            "active" => active += 1,
            "conflict" => conflict += 1,
            _ => pending += 1,
        }
    }
    (active, pending, conflict)
}

/// True when an organize result still carries review work that has not taken effect:
/// pending/conflict cards, or a brief suggestion the user has not adopted yet.
pub fn organize_result_awaits_review(
    res: &memory_core::OrganizeResult,
    brief_rolled_back: bool,
) -> bool {
    let (_, pending, conflict) = organize_card_counts(&res.cards);
    pending > 0
        || conflict > 0
        || (res.proposed_brief.is_some() && !res.brief_applied && !brief_rolled_back)
}

/// Ambient auto-run strip summary.
pub fn auto_run_strip_text(run: &OrganizeRunRecord) -> String {
    let mut parts = Vec::new();
    if run.brief_updated {
        parts.push(t!("organize_status.auto_strip_brief").into_owned());
    }
    if run.cards_applied > 0 {
        parts.push(t!("organize_status.auto_strip_cards", count = run.cards_applied).into_owned());
    }
    let sep = if memory_core::current_app_locale().is_zh() {
        "、"
    } else {
        ", "
    };
    t!("organize_status.auto_strip_prefix", parts = parts.join(sep)).into_owned()
}

/// Latest qualifying `auto` run (changed brief or cards, within 48h, not dismissed) for `project`.
pub fn pick_ambient_auto_run<'a>(
    runs: &'a [OrganizeRunRecord],
    project: &str,
    dismissed: &BTreeSet<String>,
    now_epoch: i64,
) -> Option<&'a OrganizeRunRecord> {
    let latest = runs
        .iter()
        .find(|r| r.project == project && r.trigger == "auto" && r.status == "ok")?;
    let fresh = now_epoch - latest.created_epoch <= 48 * 3_600;
    let changed = latest.brief_updated || latest.cards_applied > 0;
    if fresh && changed && !dismissed.contains(&latest.id) {
        Some(latest)
    } else {
        None
    }
}

/// Latest qualifying `auto` run across all projects (changed brief or cards, within 48h, not dismissed).
pub fn pick_ambient_auto_run_any<'a>(
    runs: &'a [OrganizeRunRecord],
    dismissed: &BTreeSet<String>,
    now_epoch: i64,
) -> Option<&'a OrganizeRunRecord> {
    let latest = runs
        .iter()
        .find(|r| r.trigger == "auto" && r.status == "ok")?;
    let fresh = now_epoch - latest.created_epoch <= 48 * 3_600;
    let changed = latest.brief_updated || latest.cards_applied > 0;
    if fresh && changed && !dismissed.contains(&latest.id) {
        Some(latest)
    } else {
        None
    }
}

/// Aggregate eligible pending deltas across all projects in `Remind` mode.
/// Returns `Some((project_count, total_new_events))`.
pub fn remind_pending_all(
    cands: &[ProjectDeltaCandidate],
    cfg: &AppConfig,
) -> Option<(usize, usize)> {
    if cfg.auto_organize.mode != AutoOrganizeMode::Remind || cfg.privacy_paused {
        return None;
    }
    let mut proj_cnt = 0usize;
    let mut total_events = 0usize;
    for c in cands {
        if c.eligible && c.new_events > 0 {
            proj_cnt += 1;
            total_events += c.new_events;
        }
    }
    if proj_cnt > 0 {
        Some((proj_cnt, total_events))
    } else {
        None
    }
}

/// Eligible pending delta for `project` — only surfaced in `Remind` mode.
pub fn remind_pending_for<'a>(
    cands: &'a [ProjectDeltaCandidate],
    cfg: &AppConfig,
    project: &str,
) -> Option<&'a ProjectDeltaCandidate> {
    if cfg.auto_organize.mode != AutoOrganizeMode::Remind || cfg.privacy_paused {
        return None;
    }
    cands
        .iter()
        .find(|c| c.project == project && c.eligible && c.new_events > 0)
}

/// Translate core skip reasons into calm localized guidance.
pub fn humanize_auto_skip_reason(reason: &str) -> String {
    let l = reason.to_ascii_lowercase();
    if l.contains("privacy") {
        t!("auto_skip.privacy").into_owned()
    } else if l.starts_with("paused") {
        t!("auto_skip.paused").into_owned()
    } else if l.contains("mode is off") {
        t!("auto_skip.mode_off").into_owned()
    } else if l.contains("daily run") {
        t!("auto_skip.daily_runs").into_owned()
    } else if l.contains("daily input token") {
        t!("auto_skip.daily_tokens").into_owned()
    } else if l.contains("lock busy") {
        t!("auto_skip.lock_busy").into_owned()
    } else if l.contains("no available cli agent") || l.contains("is not available") {
        t!("auto_skip.no_agent").into_owned()
    } else if l.contains("no eligible") {
        t!("auto_skip.no_eligible").into_owned()
    } else {
        t!("auto_skip.generic", reason = reason).into_owned()
    }
}

/// Summarize all non-dismissed native memories into:
/// `(total, by_agent_sorted_desc, top_projects_sorted_desc)`.
pub fn summarize_native_memories(
    items: &[NativeMemoryRecord],
) -> (usize, Vec<(String, usize)>, Vec<(String, usize)>) {
    let mut by_agent: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_project: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        *by_agent.entry(item.source_agent.clone()).or_insert(0) += 1;
        let proj = item.project.trim();
        if item.scope == "project" && !proj.is_empty() {
            *by_project.entry(proj.to_string()).or_insert(0) += 1;
        }
    }
    let mut agents: Vec<(String, usize)> = by_agent.into_iter().collect();
    agents.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut projects: Vec<(String, usize)> = by_project.into_iter().collect();
    projects.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    (items.len(), agents, projects)
}

pub fn format_native_agent_breakdown(by_agent: &[(String, usize)]) -> String {
    by_agent
        .iter()
        .map(|(ag, cnt)| format!("{} {}", crate::theme::agent_short_name(ag), cnt))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn effort_label_zh(effort: &str) -> String {
    match effort.to_ascii_lowercase().as_str() {
        "minimal" => t!("effort.minimal").into_owned(),
        "low" => t!("effort.low").into_owned(),
        "medium" => t!("effort.medium").into_owned(),
        "high" => t!("effort.high").into_owned(),
        "xhigh" | "max" => t!("effort.xhigh").into_owned(),
        _ => t!("effort.medium").into_owned(),
    }
}

pub fn native_kind_label(kind: &str) -> String {
    match kind {
        "preference" => t!("native_kind.preference").into_owned(),
        "convention" => t!("native_kind.convention").into_owned(),
        "decision" => t!("native_kind.decision").into_owned(),
        "pitfall" => t!("native_kind.pitfall").into_owned(),
        _ => t!("native_kind.fact").into_owned(),
    }
}

pub fn native_kind_tone(kind: &str) -> crate::theme::PillTone {
    match kind {
        "preference" => crate::theme::PillTone::Teal,
        "convention" => crate::theme::PillTone::Accent,
        "decision" => crate::theme::PillTone::Ok,
        "pitfall" => crate::theme::PillTone::Ochre,
        _ => crate::theme::PillTone::Neutral,
    }
}

pub fn short_origin_path(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let parts: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 3 {
        norm
    } else {
        format!("…/{}", parts[parts.len() - 3..].join("/"))
    }
}

pub fn format_elapsed_s(ms: u64) -> String {
    format!("{:.1}s", ms as f64 / 1000.0)
}

pub fn organize_step_index(stage: OrganizeStage) -> usize {
    match stage {
        OrganizeStage::Preparing => 0,
        OrganizeStage::RunningAgent => 1,
        OrganizeStage::Parsing => 2,
        OrganizeStage::Applying | OrganizeStage::Done => 3,
        OrganizeStage::Cancelled | OrganizeStage::Failed => 1,
    }
}

pub fn hit_rate_pct(hits: i64, calls: i64) -> Option<u32> {
    if calls <= 0 {
        return None;
    }
    let clamped = hits.clamp(0, calls);
    Some(((clamped as f64 / calls as f64) * 100.0).round() as u32)
}

pub fn format_relative_age(epoch: i64, now_epoch: i64) -> String {
    if epoch <= 0 {
        return "—".to_string();
    }
    let delta = (now_epoch - epoch).max(0);
    if delta < 60 {
        t!("time.just_now").into_owned()
    } else if delta < 3600 {
        t!("time.minutes_ago", count = delta / 60).into_owned()
    } else if delta < 86_400 {
        t!("time.hours_ago", count = delta / 3600).into_owned()
    } else {
        t!("time.days_ago", count = delta / 86_400).into_owned()
    }
}

pub fn cache_tier_label(tier: &str) -> &'static str {
    match tier.to_ascii_lowercase().as_str() {
        "l0" => "L0",
        "l1" => "L1",
        _ => "L2",
    }
}

pub fn cache_channel_label(channel: &str) -> &'static str {
    match channel.to_ascii_lowercase().as_str() {
        "hook" => "Hook",
        "mcp" => "MCP",
        "builtin-api" => "API",
        _ => "CLI",
    }
}

/// Returns true when a detected agent's existing wiring points to a missing binary or lacks a prerequisite.
pub fn agent_has_broken_wiring(a: &AgentConnectStatus) -> bool {
    a.detected
        && ((a.mcp_configured && !a.mcp_binary_valid)
            || (a.hook_enabled && !a.hook_binary_valid)
            || a.hook_prereq_warning.is_some())
}

/// Returns true when a detected agent has at least one healthy integration channel (MCP / Hook / Skill).
pub fn is_agent_wired(a: &AgentConnectStatus) -> bool {
    a.detected
        && ((a.mcp_configured && a.mcp_binary_valid)
            || (a.hook_enabled && a.hook_binary_valid && a.hook_prereq_warning.is_none())
            || a.skill_installed)
}

/// Returns `(wired_count, connectable_detected_count)` with a single unified definition across Sidebar, Overview, and Tray.
/// Capture-only agents (neither MCP, Skill, nor Hook supported) are excluded from the denominator so
/// they do not permanently look "unwired".
pub fn count_wired_agents(agents: &[AgentConnectStatus]) -> (usize, usize) {
    let connectable_detected = agents
        .iter()
        .filter(|a| a.detected && (a.mcp_supported || a.skill_supported || a.hook_supported))
        .count();
    let wired = agents.iter().filter(|a| is_agent_wired(a)).count();
    (wired, connectable_detected)
}

/// Derive the configured `ConnectScope` for an agent status record.
pub fn scope_from_agent_status(ag: &AgentConnectStatus) -> ConnectScope {
    if ag.configured_scope.as_deref() == Some("project_scoped") {
        ConnectScope::ProjectScoped
    } else {
        ConnectScope::FullArchive
    }
}

/// Normalize agent identifiers and aliases to the canonical key used in `connect_agents`.
fn normalize_agent_alias(agent: &str) -> String {
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => "claude".to_string(),
        "codex" | "codex-cli" | "codex_cli" => "codex".to_string(),
        "antigravity" | "agy" | "orca" => "antigravity".to_string(),
        "gemini_cli" | "gemini-cli" | "geminicli" | "gemini" => "gemini_cli".to_string(),
        "pi" | "pi-cli" | "pi_cli" => "pi".to_string(),
        "omp" | "oh-my-pi" | "oh_my_pi" => "omp".to_string(),
        "opencode" | "open-code" | "open_code" => "opencode".to_string(),
        "trae_cn" | "trae-cn" | "trae" | "traecn" => "trae_cn".to_string(),
        "workbuddy" | "work-buddy" | "work_buddy" => "workbuddy".to_string(),
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => "qwen_work".to_string(),
        "grok_bot" | "grok-bot" | "grokbot" => "grok_bot".to_string(),
        "dsh" | "deepseek_harness" | "deepseek-harness" => "dsh".to_string(),
        other => other.to_string(),
    }
}

/// Look up real per-agent cache telemetry matching `agent_id` (alias-tolerant).
pub fn find_agent_telemetry<'a>(
    by_agent: &'a [memory_core::AgentCacheUsage],
    agent_id: &str,
) -> Option<&'a memory_core::AgentCacheUsage> {
    let target = normalize_agent_alias(agent_id);
    by_agent
        .iter()
        .find(|u| normalize_agent_alias(&u.agent) == target)
}

/// Clamp a horizontal `ScrollHandle` offset where GPUI stores `max_offset.x` as a positive value
/// and scrolling right moves `offset.x` negative (`-max_offset.x ..= 0.0`).
pub fn clamp_horizontal_scroll(cur_x: f32, delta_x: f32, max_offset_x: f32) -> f32 {
    let min_x = -(max_offset_x.max(0.0));
    (cur_x + delta_x).clamp(min_x, 0.0)
}

/// Sort agents for the Connect bus in Operate priority order while preserving
/// canonical relative order within each group:
/// 0 = detected with broken wiring (needs repair)
/// 1 = detected & connectable (MCP / Skill / Hook), pending setup
/// 2 = detected & connectable, wired/healthy
/// 3 = detected passive capture-only
/// 4 = not installed
pub fn sort_connect_agents_for_bus(agents: &[AgentConnectStatus]) -> Vec<&AgentConnectStatus> {
    let mut ranked: Vec<(u8, usize, &AgentConnectStatus)> = agents
        .iter()
        .enumerate()
        .map(|(idx, ag)| {
            let rank = if !ag.detected {
                4
            } else if agent_has_broken_wiring(ag) {
                0
            } else if !ag.mcp_supported && !ag.skill_supported && !ag.hook_supported {
                3
            } else if !is_agent_wired(ag) {
                1
            } else {
                2
            };
            (rank, idx, ag)
        })
        .collect();
    ranked.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    ranked.into_iter().map(|(_, _, ag)| ag).collect()
}

/// Build the one-click batch connect plan for all detected agents.
/// - Enables full integration (MCP in FullArchive mode, CLI Skill, Session/Capture Hooks).
/// - Repairs broken MCP/Hook binary paths or missing prerequisites (preserving existing
///   `project_scoped` MCP scope when only repairing).
/// - Leaves already healthy capabilities untouched.
/// - Skips purely passive capture-only agents (no MCP, Skill, or Hook support).
#[cfg(test)]
pub fn build_batch_connect_plan(agents: &[AgentConnectStatus]) -> BatchConnectPlan {
    build_batch_connect_plan_with_scope(agents, None)
}

fn build_batch_connect_plan_with_scope(
    agents: &[AgentConnectStatus],
    forced_scope: Option<ConnectScope>,
) -> BatchConnectPlan {
    let mut plan = BatchConnectPlan::default();
    for a in agents {
        if !a.detected {
            continue;
        }
        if !a.mcp_supported && !a.skill_supported && !a.hook_supported {
            plan.skipped_capture_only.push(a.display_name.clone());
            continue;
        }
        let current_is_project = a.configured_scope.as_deref() == Some("project_scoped");
        let repair_mcp = a.mcp_supported && a.mcp_configured && !a.mcp_binary_valid;
        let target_scope = match forced_scope {
            Some(s) => s,
            None => {
                if repair_mcp && current_is_project {
                    ConnectScope::ProjectScoped
                } else {
                    ConnectScope::FullArchive
                }
            }
        };
        let scope_changed = forced_scope.is_some_and(|fs| {
            a.mcp_supported
                && a.mcp_configured
                && ((fs == ConnectScope::ProjectScoped) != current_is_project)
        });
        let do_mcp = a.mcp_supported && (!a.mcp_configured || repair_mcp || scope_changed);
        let do_skill = a.skill_supported && !a.skill_installed;
        let repair_hooks = a.hook_supported
            && a.hook_enabled
            && (!a.hook_binary_valid || a.hook_prereq_warning.is_some());
        let do_hooks = a.hook_supported && (!a.hook_enabled || repair_hooks);
        let preserve_project_scope = target_scope == ConnectScope::ProjectScoped;

        if do_mcp || do_skill || do_hooks {
            plan.items.push(BatchConnectPlanItem {
                agent: a.agent.clone(),
                display_name: a.display_name.clone(),
                do_mcp,
                repair_mcp,
                do_skill,
                do_hooks,
                repair_hooks,
                is_trae_capture_hook: a.agent == "trae_cn",
                preserve_project_scope,
                target_scope,
                scope_changed,
            });
        } else {
            plan.already_ready.push(a.display_name.clone());
        }
    }
    plan
}

/// Build the batch connect plan restricted to a checked selection from the bus rail.
/// Falls back to the full detected plan when the selection is empty.
pub fn build_batch_connect_plan_filtered(
    agents: &[AgentConnectStatus],
    selected: &BTreeSet<String>,
    forced_scope: Option<ConnectScope>,
) -> BatchConnectPlan {
    if selected.is_empty() {
        return build_batch_connect_plan_with_scope(agents, forced_scope);
    }
    let picked: Vec<AgentConnectStatus> = agents
        .iter()
        .filter(|a| selected.contains(&a.agent))
        .cloned()
        .collect();
    build_batch_connect_plan_with_scope(&picked, forced_scope)
}

/// Map a session's computed `handoff_state` to a compact badge label and semantic pill tone.
pub fn handoff_state_badge(state: &str) -> Option<(String, crate::theme::PillTone)> {
    use crate::theme::PillTone;
    match state.trim() {
        "active" => Some((t!("handoff_state.active").into_owned(), PillTone::Ok)),
        "interrupted" => Some((t!("handoff_state.interrupted").into_owned(), PillTone::Ochre)),
        _ => None,
    }
}

/// Returns `(label, has_connected_agent, has_cached_l0_or_l1)`.
pub fn overall_cache_readiness(
    agents: &[AgentConnectStatus],
    l0_cnt: usize,
    l1_cnt: usize,
) -> (String, bool, bool) {
    let (wired, _) = count_wired_agents(agents);
    let connected = wired > 0;
    let populated = l0_cnt > 0 || l1_cnt > 0;
    let label = if connected && populated {
        t!("cache_readiness.active").into_owned()
    } else if connected {
        t!("cache_readiness.connected_empty").into_owned()
    } else {
        t!("cache_readiness.needs_connect").into_owned()
    };
    (label, connected, populated)
}

fn parse_local_date(ts: &str) -> Option<chrono::NaiveDate> {
    parse_local_datetime(ts).map(|dt| dt.date_naive()).or_else(|| {
        let s = ts.trim();
        if s.len() >= 10 {
            chrono::NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").ok()
        } else {
            None
        }
    })
}

/// Group header label for session cards (Today / Yesterday / MM-DD / YYYY-MM-DD).
pub fn session_date_group_label(ts: &str, today: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let Some(date) = parse_local_date(ts) else {
        return short_date(ts);
    };
    let mm_dd = date.format("%m-%d").to_string();
    if date == today {
        t!("conversations.group_today", date = mm_dd.as_str()).into_owned()
    } else if today.pred_opt() == Some(date) {
        t!("conversations.group_yesterday", date = mm_dd.as_str()).into_owned()
    } else if date.year() == today.year() {
        mm_dd
    } else {
        date.format("%Y-%m-%d").to_string()
    }
}

/// Short time label shown on the right of a session card (`HH:MM` today, `MM-DD` otherwise).
pub fn session_card_time_label(ts: &str, today: chrono::NaiveDate) -> String {
    if parse_local_date(ts) == Some(today) {
        short_hhmm(ts)
    } else {
        short_date(ts)
    }
}

/// Normalized one-line snippet for a session card, hiding duplicates of the title
/// and stripping common inline markdown markers so previews read cleanly.
pub fn session_card_snippet(title: &str, summary: &str) -> Option<String> {
    let raw = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    let stripped = raw
        .trim_start_matches('#')
        .trim_start()
        .replace('`', "")
        .replace("**", "")
        .replace("__", "");
    let norm = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    if norm.is_empty() {
        return None;
    }
    let t_norm = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if norm.eq_ignore_ascii_case(&t_norm) {
        return None;
    }
    let t_low = t_norm.to_lowercase();
    let n_low = norm.to_lowercase();
    if !n_low.is_empty() && t_low.starts_with(&n_low) {
        return None;
    }
    Some(memory_core::truncate_chars(&norm, 120))
}

/// Replace a matching home-directory prefix with `~` for compact display while preserving full paths for copy.
pub fn shorten_display_path_with_home(path: &str, home: Option<&str>) -> String {
    let trimmed = path.trim();
    if let Some(h_raw) = home {
        let h = h_raw.trim().trim_end_matches(['/', '\\']);
        if !h.is_empty() {
            if trimmed == h {
                return "~".to_string();
            }
            if let Some(rest) = trimmed.strip_prefix(h) {
                if rest.starts_with('/') || rest.starts_with('\\') {
                    return format!("~{rest}");
                }
            }
        }
    }
    trimmed.to_string()
}

pub fn shorten_display_path(path: &str) -> String {
    let home = dirs::home_dir();
    shorten_display_path_with_home(path, home.as_deref().and_then(|p| p.to_str()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStepKind {
    Git,
    Edit,
    Test,
    Read,
    Cmd,
    Notice,
    Message,
}

/// Classify a folded turn step event for semantic badge display.
pub fn classify_tool_step(ev: &EventRecord, is_tool: bool, is_synth: bool) -> (ToolStepKind, &'static str) {
    if is_synth {
        return (ToolStepKind::Notice, "NOTE");
    }
    if !is_tool {
        return (ToolStepKind::Message, "STEP");
    }
    let first_line = ev
        .content
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let hay = format!("{} {}", ev.raw_tool_summary, first_line).to_ascii_lowercase();
    if hay.contains("git ") || hay.contains("git_") {
        (ToolStepKind::Git, "GIT")
    } else if hay.contains("cargo test")
        || hay.contains("pytest")
        || hay.contains("vitest")
        || hay.contains("jest")
        || hay.contains("npm test")
        || hay.contains("go test")
        || hay.contains(" test")
    {
        (ToolStepKind::Test, "TEST")
    } else if hay.contains("edit")
        || hay.contains("write")
        || hay.contains("patch")
        || hay.contains("apply_patch")
        || hay.contains("create")
        || hay.contains("delete")
        || hay.contains("rename")
    {
        (ToolStepKind::Edit, "EDIT")
    } else if hay.contains("read")
        || hay.contains("grep")
        || hay.contains("rg ")
        || hay.contains("find")
        || hay.contains("search")
        || hay.contains("list")
        || hay.contains("ls ")
        || hay.contains("glob")
        || hay.contains("view")
    {
        (ToolStepKind::Read, "READ")
    } else {
        (ToolStepKind::Cmd, "TOOL")
    }
}

/// Concise summary of up to 3 distinct steps inside a folded turn divider.
pub fn summarize_turn_steps(steps: &[&EventRecord]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for ev in steps {
        let raw = if !ev.raw_tool_summary.trim().is_empty() {
            ev.raw_tool_summary.trim()
        } else {
            ev.content
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim()
        };
        if raw.is_empty() {
            continue;
        }
        let norm = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let short = memory_core::truncate_chars(&norm, 36);
        if !parts.iter().any(|p| p == &short) {
            parts.push(short);
            if parts.len() >= 3 {
                break;
            }
        }
    }
    parts.join(" · ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichSpanKind {
    InlineCode,
    SearchHit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichTextLayout {
    pub highlights: Vec<(std::ops::Range<usize>, RichSpanKind)>,
    pub mono_ranges: Vec<std::ops::Range<usize>>,
    pub hit_count: usize,
}

/// Case-insensitive, UTF-8 char-boundary-safe search returning non-overlapping byte ranges of `haystack`.
pub fn find_ci_match_ranges(haystack: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let text = haystack;
    let mut hit_ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return hit_ranges;
    }
    let mut folded = String::with_capacity(text.len());
    let mut byte_map: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (b_start, ch) in text.char_indices() {
        let b_end = b_start + ch.len_utf8();
        for lc in ch.to_lowercase() {
            for _ in 0..lc.len_utf8() {
                byte_map.push((b_start, b_end));
            }
            folded.push(lc);
        }
    }
    let mut pos = 0usize;
    while pos < folded.len() {
        let Some(rel) = folded[pos..].find(&needle) else {
            break;
        };
        let match_start = pos + rel;
        let match_end = match_start + needle.len();
        if match_start < byte_map.len() && match_end <= byte_map.len() && match_end > match_start {
            let orig_start = byte_map[match_start].0;
            let orig_end = byte_map[match_end - 1].1;
            if orig_start < orig_end
                && text.is_char_boundary(orig_start)
                && text.is_char_boundary(orig_end)
            {
                hit_ranges.push(orig_start..orig_end);
            }
            let mut next_pos = match_end;
            while next_pos < byte_map.len() && byte_map[next_pos].0 < orig_end {
                next_pos += 1;
            }
            pos = next_pos;
        } else {
            break;
        }
    }
    hit_ranges
}

/// Parse a `file://` link into `(clean_url_without_fragment, decoded_filesystem_path)`.
pub fn parse_file_link_target(url: &str) -> Option<(String, String)> {
    let trimmed = url.trim();
    let rest = trimmed.strip_prefix("file://")?;
    let without_frag = rest.split('#').next().unwrap_or(rest);
    let without_frag = without_frag.split('?').next().unwrap_or(without_frag);
    let bytes = without_frag.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let mut path = String::from_utf8_lossy(&out).into_owned();
    // Strip optional authority (`file://localhost/...`).
    if let Some(p) = path.strip_prefix("localhost") {
        path = p.to_string();
    }
    // Windows drive path: `/C:/Users/...` -> `C:/Users/...`.
    let b = path.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[2] == b':' && b[1].is_ascii_alphabetic() {
        path = path[1..].to_string();
    }
    if path.is_empty() {
        return None;
    }
    Some((format!("file://{without_frag}"), path))
}

/// UTF-8-safe span analyzer for single-line inline `` `code` `` and case-insensitive search hits.
pub fn analyze_message_text(text: &str, query: &str) -> RichTextLayout {
    let mut code_ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut line_offset = 0usize;
    let mut in_fence = false;
    for chunk in text.split_inclusive('\n') {
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            line_offset += chunk.len();
            continue;
        }
        if !in_fence {
            let bytes = line.as_bytes();
            let mut i = 0usize;
            while i < bytes.len() {
                if bytes[i] == b'`' {
                    let mut ticks = 1usize;
                    while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                        ticks += 1;
                    }
                    if ticks == 1 {
                        let start = i;
                        let mut j = i + 1;
                        let mut closed = None;
                        while j < bytes.len() {
                            if bytes[j] == b'`' {
                                let mut end_ticks = 1usize;
                                while j + end_ticks < bytes.len() && bytes[j + end_ticks] == b'`' {
                                    end_ticks += 1;
                                }
                                if end_ticks == 1 {
                                    if j > start + 1 {
                                        closed = Some(j + 1);
                                    }
                                    break;
                                }
                                j += end_ticks;
                            } else {
                                j += 1;
                            }
                        }
                        if let Some(end) = closed {
                            let s = line_offset + start;
                            let e = line_offset + end;
                            if text.is_char_boundary(s) && text.is_char_boundary(e) {
                                code_ranges.push(s..e);
                            }
                            i = end;
                            continue;
                        }
                        i += 1;
                    } else {
                        i += ticks;
                    }
                } else {
                    i += 1;
                }
            }
        }
        line_offset += chunk.len();
    }

    let hit_ranges = find_ci_match_ranges(text, query);

    if code_ranges.is_empty() && hit_ranges.is_empty() {
        return RichTextLayout {
            highlights: Vec::new(),
            mono_ranges: Vec::new(),
            hit_count: 0,
        };
    }

    let mut bounds: Vec<usize> = Vec::with_capacity((code_ranges.len() + hit_ranges.len()) * 2);
    for r in code_ranges.iter().chain(hit_ranges.iter()) {
        bounds.push(r.start);
        bounds.push(r.end);
    }
    bounds.sort_unstable();
    bounds.dedup();

    let mut highlights: Vec<(std::ops::Range<usize>, RichSpanKind)> = Vec::new();
    let mut mono_ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for pair in bounds.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if a >= b {
            continue;
        }
        let in_code = code_ranges.iter().any(|r| r.start <= a && r.end >= b);
        let in_hit = hit_ranges.iter().any(|r| r.start <= a && r.end >= b);
        if in_code {
            if let Some(last) = mono_ranges.last_mut() {
                if last.end == a {
                    last.end = b;
                } else {
                    mono_ranges.push(a..b);
                }
            } else {
                mono_ranges.push(a..b);
            }
        }
        if in_hit {
            if let Some((last_r, last_k)) = highlights.last_mut() {
                if *last_k == RichSpanKind::SearchHit && last_r.end == a {
                    last_r.end = b;
                    continue;
                }
            }
            highlights.push((a..b, RichSpanKind::SearchHit));
        } else if in_code {
            if let Some((last_r, last_k)) = highlights.last_mut() {
                if *last_k == RichSpanKind::InlineCode && last_r.end == a {
                    last_r.end = b;
                    continue;
                }
            }
            highlights.push((a..b, RichSpanKind::InlineCode));
        }
    }

    RichTextLayout {
        highlights,
        mono_ranges,
        hit_count: hit_ranges.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting_and_time_slicing() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        let sample = "2026-12-25T10:12:00Z";
        let expected_local = chrono::DateTime::parse_from_rfc3339(sample)
            .unwrap()
            .with_timezone(&chrono::Local);
        assert_eq!(short_date(sample), expected_local.format("%m-%d").to_string());
        assert_eq!(short_hhmm(sample), expected_local.format("%H:%M").to_string());
        assert_eq!(short_hhmm("2026-12-25 09:45"), "09:45");
    }

    #[test]
    fn relay_kind_cycles_cleanly() {
        assert_eq!(next_relay_kind("decision"), "verify");
        assert_eq!(next_relay_kind("verify"), "pitfall");
        assert_eq!(next_relay_kind("pitfall"), "rule");
        assert_eq!(next_relay_kind("rule"), "decision");
    }

    #[test]
    fn palette_filters_actions_and_sessions() {
        let s = SessionRecord {
            session_id: "s1".into(),
            source: "codex".into(),
            project: "demo".into(),
            project_path: "/tmp/demo".into(),
            title: "中文 Bigram 调优".into(),
            summary: "FTS5".into(),
            first_ts: "2026-12-25T00:00:00Z".into(),
            last_ts: "2026-12-25T10:00:00Z".into(),
            last_ts_epoch: 100,
            turn_count: 2,
            event_count: 2,
            is_starred: false,
            is_private: false,
            origin_path: String::new(),
            tags: vec![],
            ..Default::default()
        };
        let items = build_palette_items("bigram", &[s]);
        assert_eq!(items.len(), 1);
        assert!(matches!(items[0].action, PaletteAction::OpenSession(_)));
    }

    #[test]
    fn handoff_state_badge_maps_priority_states() {
        use crate::theme::PillTone;
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert_eq!(handoff_state_badge("active"), Some(("进行中".into(), PillTone::Ok)));
        assert_eq!(
            handoff_state_badge("interrupted"),
            Some(("疑似中断".into(), PillTone::Ochre))
        );
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(handoff_state_badge("active"), Some(("Active".into(), PillTone::Ok)));
        assert_eq!(
            handoff_state_badge("interrupted"),
            Some(("Interrupted".into(), PillTone::Ochre))
        );
        assert_eq!(handoff_state_badge("normal"), None);
        assert_eq!(handoff_state_badge(""), None);
        crate::i18n::apply_locale(prev);
    }

    #[test]
    fn demo_guard_rejects_missing_env() {
        let home = memory_core::MemoryHome::from_path("/tmp/not-checked");
        if std::env::var("MEMORY_RECALL_HOME").is_err() {
            assert!(!crate::demo::is_safe_isolated_home(&home));
        }
    }

    #[test]
    fn empty_and_tool_events_are_classified_cleanly() {
        let make = |role: &str, content: &str, summary: &str| EventRecord {
            id: 1,
            event_uid: "u".into(),
            source: "codex".into(),
            session_id: "s".into(),
            project: "p".into(),
            project_path: "/p".into(),
            title: "t".into(),
            role: role.into(),
            content: content.into(),
            raw_tool_summary: summary.into(),
            ts: "2026-12-25T00:00:00Z".into(),
            ts_epoch: 1,
            meta_json: "{}".into(),
        };
        let tool_summary_only = make("tool", "", "rg --files");
        assert!(is_tool_or_empty_event(&tool_summary_only));
        assert_eq!(
            event_tool_display_text(&tool_summary_only).as_deref(),
            Some("rg --files")
        );
        assert!(!is_text_turn(&tool_summary_only));

        let blank_assistant = make("assistant", "   ", "");
        assert!(is_tool_or_empty_event(&blank_assistant));
        assert!(event_tool_display_text(&blank_assistant).is_none());
        assert!(!is_text_turn(&blank_assistant));

        let real_user = make("user", "hello", "");
        assert!(!is_tool_or_empty_event(&real_user));
        assert!(is_text_turn(&real_user));
    }

    #[test]
    fn curated_merge_and_tab_filtering_work_cleanly() {
        let mut cfg = AppConfig::default();
        cfg.pinned_projects.push("atlas-billing".into());
        cfg.hidden_projects.push("noise-bot".into());
        cfg.custom_projects.push(memory_core::CustomProjectConfig {
            name: "my-custom".into(),
            path: "/dev/my-custom".into(),
        });

        let mk = |name: &str, path: &str, sessions: i64, memories: i64, epoch: i64| ProjectSummary {
            project: name.into(),
            project_path: path.into(),
            session_count: sessions,
            event_count: sessions * 2,
            memory_count: memories,
            pending_count: 0,
            conflict_count: 0,
            last_ts: "2026-12-25T00:00:00Z".into(),
            last_ts_epoch: epoch,
            sources: vec![],
        };

        let raw = vec![
            mk("memory-recall", "/dev/memory-recall", 3, 2, 100),
            mk("atlas-billing", "/services/billing", 1, 0, 50),
            mk("one-off", "/dev/one-off", 1, 0, 90),
            mk("news", "/Users/demo/.orca/bots/news/out", 5, 0, 120),
            mk("noise-bot", "/Users/demo/.orca/bots/bot2", 3, 0, 110),
        ];

        let merged = merge_projects_with_custom(&raw, &cfg);
        assert_eq!(merged.len(), 6);
        // Pinned first
        assert_eq!(merged[0].project, "atlas-billing");

        let curated = filter_projects_for_tab(&merged, &cfg, ProjectPickerTab::Curated, "");
        let curated_names: Vec<_> = curated.iter().map(|p| p.project.as_str()).collect();
        assert!(curated_names.contains(&"atlas-billing"));
        assert!(curated_names.contains(&"memory-recall"));
        assert!(curated_names.contains(&"my-custom"));
        assert!(!curated_names.contains(&"one-off"));
        assert!(!curated_names.contains(&"news"));
        assert!(!curated_names.contains(&"noise-bot"));

        let all = filter_projects_for_tab(&merged, &cfg, ProjectPickerTab::All, "orca");
        assert_eq!(all.len(), 2);

        let hidden = filter_projects_for_tab(&merged, &cfg, ProjectPickerTab::Hidden, "");
        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].project, "noise-bot");
    }

    #[test]
    fn uninstall_summary_and_enablement_helpers() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        let empty = UninstallPlan {
            agents: vec![],
            cli_paths: vec![],
            watch_active: false,
            data_dir: "/tmp/demo/.memory-recall".into(),
            data_size_bytes: 0,
        };
        assert!(!uninstall_has_removable(Some(&empty), false));
        assert!(uninstall_has_removable(Some(&empty), true));
        assert!(uninstall_summary_subtitle(Some(&empty)).contains("未检测到"));

        let full = UninstallPlan {
            agents: vec![
                UninstallAgentItem {
                    agent: "claude".into(),
                    display_name: "Claude Code".into(),
                    mcp_config_path: Some("/tmp/.claude.json".into()),
                    skill_path: Some("/tmp/.claude/skills/memory-recall/SKILL.md".into()),
                    hook_config_path: Some("/tmp/.claude/settings.json".into()),
                },
                UninstallAgentItem {
                    agent: "opencode".into(),
                    display_name: "OpenCode".into(),
                    mcp_config_path: Some("/tmp/opencode.json".into()),
                    skill_path: None,
                    hook_config_path: None,
                },
            ],
            cli_paths: vec!["/tmp/.local/bin/mrecall".into()],
            watch_active: true,
            data_dir: "/tmp/.memory-recall".into(),
            data_size_bytes: 4096,
        };
        assert!(uninstall_has_removable(Some(&full), false));
        assert_eq!(
            uninstall_agent_artifact_tags(&full.agents[0]),
            "MCP · Skill · Hooks"
        );
        assert_eq!(
            uninstall_summary_subtitle(Some(&full)),
            "2 个 Agent 接入项（MCP / Skill / Hooks）、mrecall CLI 入口与后台实时监听"
        );
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert!(uninstall_summary_subtitle(Some(&empty)).contains("No removable"));
        assert_eq!(
            uninstall_summary_subtitle(Some(&full)),
            "2 agent integrations (MCP / Skill / Hooks), mrecall CLI, and background watcher"
        );
        crate::i18n::apply_locale(prev);

        let cfg = parse_initial_view("settings-uninstall");
        assert_eq!(cfg.view, ActiveView::Settings);
        assert!(cfg.settings_uninstall_open);
    }

    fn mk_run(trigger: &str, status: &str, brief: bool, cards: i64, epoch: i64) -> OrganizeRunRecord {
        OrganizeRunRecord {
            id: format!("r-{epoch}"),
            project: "memory-recall".into(),
            trigger: trigger.into(),
            agent_id: "claude".into(),
            model: String::new(),
            effort: "medium".into(),
            events_consumed: 10,
            native_memories_consumed: 0,
            input_tokens: 9_400,
            output_tokens: 800,
            cards_applied: cards,
            cards_conflicted: 0,
            obsolete_marked: 0,
            brief_updated: brief,
            previous_brief: if brief { Some("旧简报".into()) } else { None },
            applied_brief: None,
            status: status.into(),
            error_message: String::new(),
            created_at: "2026-12-25T06:48:46+00:00".into(),
            created_epoch: epoch,
            l1_snapshot_json: String::new(),
        }
    }

    #[test]
    fn organize_result_card_counts_and_review_state() {
        let card = |status: &str| memory_core::OrganizedCardPreview {
            memory_id: None,
            kind: "decision".into(),
            title: "T".into(),
            content: "C".into(),
            confidence: 0.9,
            status: status.into(),
            evidence_event_ids: vec![],
        };
        assert_eq!(
            organize_card_counts(&[
                card("active"),
                card("active"),
                card("pending"),
                card("conflict"),
            ]),
            (2, 1, 1)
        );

        let mut res = memory_core::OrganizeResult {
            agent_id: "builtin:openai".into(),
            model_used: None,
            effort_used: None,
            elapsed_ms: 0,
            estimated_input_tokens: 0,
            actual_input_tokens: None,
            actual_output_tokens: None,
            proposed_brief: Some("brief".into()),
            brief_applied: false,
            cards: vec![card("pending")],
            obsolete_memory_ids: vec![],
            obsolete_marked_count: 0,
            raw_warning: None,
            run_id: None,
        };
        assert!(organize_result_awaits_review(&res, false));
        assert!(organize_result_awaits_review(&res, true));
        res.cards.clear();
        assert!(organize_result_awaits_review(&res, false));
        assert!(!organize_result_awaits_review(&res, true));
        res.brief_applied = true;
        assert!(!organize_result_awaits_review(&res, false));
        res.proposed_brief = None;
        res.brief_applied = false;
        assert!(!organize_result_awaits_review(&res, false));
        res.cards = vec![card("conflict")];
        assert!(organize_result_awaits_review(&res, false));
    }

    #[test]
    fn auto_organize_helpers_format_and_pick() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert_eq!(format_tokens_k(820), "820");
        assert_eq!(format_tokens_k(9_400), "9.4k");
        assert_eq!(format_tokens_k(80_000), "80k");
        assert_eq!(step_value(12, -2, 2, 60), 10);
        assert_eq!(step_value(2, -5, 2, 60), 2);
        assert_eq!(auto_mode_index(AutoOrganizeMode::Auto), 0);
        assert_eq!(auto_mode_index(AutoOrganizeMode::Off), 1);
        assert_eq!(auto_mode_index(AutoOrganizeMode::Remind), 1);
        assert_eq!(auto_mode_from_index(0), AutoOrganizeMode::Auto);
        assert_eq!(auto_mode_from_index(1), AutoOrganizeMode::Off);

        let mut pcfg = AutoOrganizeConfig::default();
        assert_eq!(AutoOrganizePreset::from_config(&pcfg), AutoOrganizePreset::Balanced);
        AutoOrganizePreset::Conservative.apply(&mut pcfg);
        assert_eq!(AutoOrganizePreset::from_config(&pcfg), AutoOrganizePreset::Conservative);
        assert_eq!((pcfg.min_new_events, pcfg.cooldown_hours), (24, 12));
        AutoOrganizePreset::Active.apply(&mut pcfg);
        assert_eq!(AutoOrganizePreset::from_config(&pcfg), AutoOrganizePreset::Active);
        assert_eq!((pcfg.min_new_events, pcfg.idle_minutes), (6, 5));
        AutoOrganizePreset::Balanced.apply(&mut pcfg);
        assert_eq!(AutoOrganizePreset::from_config(&pcfg), AutoOrganizePreset::Balanced);
        // Custom legacy threshold classification
        pcfg.min_new_events = 20;
        pcfg.cooldown_hours = 6;
        assert_eq!(AutoOrganizePreset::from_config(&pcfg), AutoOrganizePreset::Conservative);
        pcfg.min_new_events = 6;
        pcfg.cooldown_hours = 3;
        assert_eq!(AutoOrganizePreset::from_config(&pcfg), AutoOrganizePreset::Active);
        assert_eq!(AutoOrganizePreset::from_index(AutoOrganizePreset::Active.index()), AutoOrganizePreset::Active);
        let run_ts = "2026-12-25T06:48:46+00:00";
        let expected_run = chrono::DateTime::parse_from_rfc3339(run_ts)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%m-%d %H:%M")
            .to_string();
        assert_eq!(format_run_time(run_ts), expected_run);

        let usage = DailyOrganizeUsage {
            runs_today: 2,
            input_tokens_today: 13_500,
            runs_limit: 6,
            tokens_limit: 80_000,
        };
        assert_eq!(format_usage_label(&usage), "已用 2 / 6 次 · 14k / 80k tok");
        assert!(usage_ratio(&usage) > 0.3 && usage_ratio(&usage) < 0.4);

        let run = mk_run("auto", "ok", true, 2, 1_000_000);
        assert_eq!(organize_run_summary(&run), "简报已更新 · +2 卡片");
        assert_eq!(auto_run_strip_text(&run), "后台已自动整理 · 更新简报、生效 2 条记忆");
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(format_usage_label(&usage), "Used 2/6 runs · 14k/80k tok");
        assert_eq!(organize_run_summary(&run), "Brief updated · +2 cards");
        assert_eq!(auto_run_strip_text(&run), "Auto-organized · brief updated, 2 memories applied");
        crate::i18n::apply_locale(prev);
        assert!(organize_run_can_rollback(&run));
        assert!(!organize_run_can_rollback(&mk_run("auto", "ok", false, 1, 1)));
        let runs = vec![run.clone()];
        let mut dismissed = BTreeSet::new();
        assert!(pick_ambient_auto_run(&runs, "memory-recall", &dismissed, 1_000_000 + 3_600).is_some());
        assert!(pick_ambient_auto_run(&runs, "memory-recall", &dismissed, 1_000_000 + 49 * 3_600).is_none());
        assert!(pick_ambient_auto_run(&runs, "other", &dismissed, 1_000_100).is_none());
        dismissed.insert(run.id.clone());
        assert!(pick_ambient_auto_run(&runs, "memory-recall", &dismissed, 1_000_100).is_none());
        let manual = vec![mk_run("manual", "ok", true, 1, 5)];
        assert!(pick_ambient_auto_run(&manual, "memory-recall", &BTreeSet::new(), 10).is_none());
    }

    #[test]
    fn remind_pending_only_in_remind_mode() {
        let cand = ProjectDeltaCandidate {
            project: "atlas-billing".into(),
            project_path: "/tmp/atlas".into(),
            new_events: 14,
            new_sessions: 3,
            new_native_memories: 0,
            latest_event_epoch: 1,
            max_event_id: 99,
            max_native_mtime: 0,
            idle_secs: 9_000,
            cooldown_remaining_secs: 0,
            eligible: true,
            skip_reason: None,
        };
        let mut cfg = AppConfig::default();
        assert!(remind_pending_for(std::slice::from_ref(&cand), &cfg, "atlas-billing").is_none());
        cfg.auto_organize.mode = AutoOrganizeMode::Remind;
        assert_eq!(
            remind_pending_for(std::slice::from_ref(&cand), &cfg, "atlas-billing").map(|c| c.new_events),
            Some(14)
        );
        cfg.privacy_paused = true;
        assert!(remind_pending_for(std::slice::from_ref(&cand), &cfg, "atlas-billing").is_none());
    }

    #[test]
    fn summarize_native_memories_sorts_desc() {
        let mk = |id: &str, agent: &str, scope: &str, proj: &str| NativeMemoryRecord {
            id: id.into(),
            source_agent: agent.into(),
            scope: scope.into(),
            project: proj.into(),
            project_path: String::new(),
            kind: "fact".into(),
            title: id.into(),
            summary: String::new(),
            body: String::new(),
            origin_path: String::new(),
            section_key: String::new(),
            origin_session_id: None,
            file_mtime: 0,
            token_estimate: 10,
            adopted_memory_id: None,
            dismissed: false,
            updated_at: String::new(),
        };
        let items = vec![
            mk("1", "claude", "project", "alpha"),
            mk("2", "zcode", "project", "beta"),
            mk("3", "zcode", "project", "beta"),
            mk("4", "codex", "global", ""),
        ];
        let (total, by_agent, top_proj) = summarize_native_memories(&items);
        assert_eq!(total, 4);
        assert_eq!(by_agent[0], ("zcode".into(), 2));
        assert_eq!(top_proj, vec![("beta".into(), 2), ("alpha".into(), 1)]);
        assert_eq!(
            format_native_agent_breakdown(&by_agent),
            "ZCode 2 · Claude Code 1 · Codex CLI 1"
        );
    }

    #[test]
    fn demo_mode_and_skip_reason_helpers() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(!is_demo_mode_from_args(&a(&["app"]), None));
        assert!(is_demo_mode_from_args(&a(&["app", "--demo"]), None));
        assert!(is_demo_mode_from_args(&a(&["app", "--seed-demo"]), None));
        assert!(is_demo_mode_from_args(&a(&["app"]), Some("settings")));
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert!(humanize_auto_skip_reason("paused: quota").contains("暂停"));
        assert!(humanize_auto_skip_reason("no eligible projects").contains("暂无"));
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert!(humanize_auto_skip_reason("paused: quota").contains("paused"));
        assert!(humanize_auto_skip_reason("no eligible projects").contains("No eligible"));
        crate::i18n::apply_locale(prev);
        let cfg = parse_initial_view("settings-auto-organize");
        assert_eq!(cfg.view, ActiveView::Settings);
        assert!(cfg.settings_auto_organize);
    }

    #[test]
    fn organize_and_native_memory_helpers() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert_eq!(effort_label_zh("low"), "低");
        assert_eq!(effort_label_zh("medium"), "中");
        assert_eq!(effort_label_zh("high"), "高");
        assert_eq!(effort_label_zh("xhigh"), "极高");
        assert_eq!(effort_label_zh("max"), "极高");
        assert_eq!(native_kind_label("convention"), "约定");
        assert_eq!(native_kind_label("preference"), "个人偏好");
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(effort_label_zh("low"), "Low");
        assert_eq!(effort_label_zh("max"), "Max");
        assert_eq!(native_kind_label("convention"), "Convention");
        assert_eq!(native_kind_label("preference"), "Preference");
        crate::i18n::apply_locale(prev);
        assert_eq!(
            short_origin_path("/Users/demo/.claude/projects/mr/memory/rule.md"),
            "…/mr/memory/rule.md"
        );
        assert_eq!(format_elapsed_s(8400), "8.4s");
        assert_eq!(organize_step_index(OrganizeStage::Preparing), 0);
        assert_eq!(organize_step_index(OrganizeStage::RunningAgent), 1);
        assert_eq!(organize_step_index(OrganizeStage::Parsing), 2);
        assert_eq!(organize_step_index(OrganizeStage::Applying), 3);
        let cfg = parse_initial_view("project-organize-running");
        assert_eq!(cfg.view, ActiveView::Project);
        assert_eq!(cfg.organize_modal_phase, Some(OrganizeModalPhase::Running));
    }

    #[test]
    fn overview_cache_helpers_and_routes() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        assert_eq!(parse_initial_view("overview").view, ActiveView::Overview);
        assert_eq!(
            parse_initial_view("overview-global").overview_content_scope,
            OverviewContentScope::All
        );
        assert_eq!(parse_initial_view("conversations").view, ActiveView::Conversations);
        assert_eq!(hit_rate_pct(0, 0), None);
        assert_eq!(hit_rate_pct(3, 4), Some(75));
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert_eq!(format_relative_age(1000, 1020), "刚刚");
        assert_eq!(format_relative_age(1000, 1300), "5 分钟前");
        assert_eq!(format_relative_age(1000, 8200), "2 小时前");
        assert_eq!(format_relative_age(1000, 1000 + 3 * 86_400), "3 天前");
        assert_eq!(cache_tier_label("l0"), "L0");
        assert_eq!(cache_channel_label("hook"), "Hook");
        assert_eq!(overall_cache_readiness(&[], 0, 0).0, "待接入 Agent");
        let wired = vec![AgentConnectStatus {
            agent: "claude".into(),
            display_name: "Claude Code".into(),
            detected: true,
            config_path: String::new(),
            config_exists: true,
            mcp_supported: true,
            mcp_configured: true,
            configured_scope: None,
            mcp_binary_path: None,
            mcp_binary_valid: true,
            skill_supported: true,
            hook_supported: true,
            hook_enabled: true,
            hook_binary_path: None,
            hook_binary_valid: true,
            hook_prereq_warning: None,
            prompt_recall_enabled: false,
            skill_installed: true,
        }];
        assert_eq!(overall_cache_readiness(&wired, 0, 0).0, "已接入待充实");
        assert_eq!(overall_cache_readiness(&wired, 1, 2).0, "多级缓存已生效");
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(format_relative_age(1000, 1020), "Just now");
        assert_eq!(format_relative_age(1000, 1300), "5m ago");
        assert_eq!(overall_cache_readiness(&[], 0, 0).0, "Connect an Agent");
        assert_eq!(overall_cache_readiness(&wired, 0, 0).0, "Ready to Populate");
        assert_eq!(overall_cache_readiness(&wired, 1, 2).0, "Cache Active");
        crate::i18n::apply_locale(prev);
    }

    #[test]
    fn count_wired_agents_excludes_capture_only_agents_from_denominator() {
        let agents = vec![
            AgentConnectStatus {
                agent: "claude".into(),
                display_name: "Claude Code".into(),
                detected: true,
                config_path: String::new(),
                config_exists: true,
                mcp_supported: true,
                mcp_configured: true,
                configured_scope: None,
                mcp_binary_path: None,
                mcp_binary_valid: true,
                skill_supported: true,
                hook_supported: true,
                hook_enabled: false,
                hook_binary_path: None,
                hook_binary_valid: true,
                hook_prereq_warning: None,
                prompt_recall_enabled: false,
                skill_installed: false,
            },
            AgentConnectStatus {
                agent: "cursor".into(),
                display_name: "Cursor".into(),
                detected: true,
                config_path: String::new(),
                config_exists: false,
                mcp_supported: true,
                mcp_configured: false,
                configured_scope: None,
                mcp_binary_path: None,
                mcp_binary_valid: true,
                skill_supported: true,
                hook_supported: false,
                hook_enabled: false,
                hook_binary_path: None,
                hook_binary_valid: true,
                hook_prereq_warning: None,
                prompt_recall_enabled: false,
                skill_installed: false,
            },
            AgentConnectStatus {
                agent: "pi".into(),
                display_name: "Pi CLI".into(),
                detected: true,
                config_path: String::new(),
                config_exists: false,
                mcp_supported: false,
                mcp_configured: false,
                configured_scope: None,
                mcp_binary_path: None,
                mcp_binary_valid: true,
                skill_supported: false,
                hook_supported: false,
                hook_enabled: false,
                hook_binary_path: None,
                hook_binary_valid: true,
                hook_prereq_warning: None,
                prompt_recall_enabled: false,
                skill_installed: false,
            },
        ];
        assert_eq!(count_wired_agents(&agents), (1, 2));
    }

    #[test]
    fn broken_wiring_and_builtin_api_channel_label() {
        let base = AgentConnectStatus {
            agent: "codex".into(),
            display_name: "Codex CLI".into(),
            detected: true,
            config_path: String::new(),
            config_exists: true,
            mcp_supported: true,
            mcp_configured: false,
            configured_scope: None,
            mcp_binary_path: None,
            mcp_binary_valid: true,
            skill_supported: true,
            hook_supported: true,
            hook_enabled: false,
            hook_binary_path: None,
            hook_binary_valid: true,
            hook_prereq_warning: None,
            prompt_recall_enabled: false,
            skill_installed: false,
        };
        assert!(!agent_has_broken_wiring(&base));
        assert!(!is_agent_wired(&base));

        let broken_mcp = AgentConnectStatus {
            mcp_configured: true,
            mcp_binary_path: Some("/old/app/mrecall".into()),
            mcp_binary_valid: false,
            ..base.clone()
        };
        assert!(agent_has_broken_wiring(&broken_mcp));
        assert!(!is_agent_wired(&broken_mcp));
        assert_eq!(count_wired_agents(&[broken_mcp.clone()]), (0, 1));

        let broken_hook = AgentConnectStatus {
            hook_enabled: true,
            hook_binary_path: Some("/old/app/mrecall".into()),
            hook_binary_valid: false,
            ..base.clone()
        };
        assert!(agent_has_broken_wiring(&broken_hook));
        assert!(!is_agent_wired(&broken_hook));

        let codex_prereq = AgentConnectStatus {
            hook_enabled: true,
            hook_binary_valid: true,
            hook_prereq_warning: Some("codex_hooks_feature_disabled".into()),
            ..base.clone()
        };
        assert!(agent_has_broken_wiring(&codex_prereq));
        assert!(!is_agent_wired(&codex_prereq));

        let healthy_mcp_broken_hook = AgentConnectStatus {
            mcp_configured: true,
            mcp_binary_valid: true,
            hook_enabled: true,
            hook_binary_valid: false,
            ..base.clone()
        };
        assert!(agent_has_broken_wiring(&healthy_mcp_broken_hook));
        assert!(is_agent_wired(&healthy_mcp_broken_hook));

        let undetected_broken = AgentConnectStatus {
            detected: false,
            ..broken_mcp
        };
        assert!(!agent_has_broken_wiring(&undetected_broken));
        assert!(!is_agent_wired(&undetected_broken));

        let skill_only = AgentConnectStatus {
            skill_installed: true,
            ..base
        };
        assert!(!agent_has_broken_wiring(&skill_only));
        assert!(is_agent_wired(&skill_only));

        assert_eq!(cache_channel_label("builtin-api"), "API");
    }

    #[test]
    fn batch_connect_plan_handles_fresh_broken_healthy_trae_and_capture_only() {
        let mk = |agent: &str, name: &str| AgentConnectStatus {
            agent: agent.into(),
            display_name: name.into(),
            detected: true,
            config_path: String::new(),
            config_exists: true,
            mcp_supported: true,
            mcp_configured: false,
            configured_scope: None,
            mcp_binary_path: None,
            mcp_binary_valid: true,
            skill_supported: true,
            hook_supported: true,
            hook_enabled: false,
            hook_binary_path: None,
            hook_binary_valid: true,
            hook_prereq_warning: None,
            prompt_recall_enabled: false,
            skill_installed: false,
        };

        let fresh = mk("claude", "Claude Code");
        let broken_project = AgentConnectStatus {
            mcp_configured: true,
            configured_scope: Some("project_scoped".into()),
            mcp_binary_valid: false,
            skill_installed: true,
            hook_enabled: true,
            hook_prereq_warning: Some("codex_hooks_feature_disabled".into()),
            ..mk("codex", "Codex CLI")
        };
        let healthy = AgentConnectStatus {
            mcp_configured: true,
            configured_scope: Some("project_scoped".into()),
            skill_installed: true,
            hook_enabled: true,
            ..mk("zcode", "ZCode")
        };
        let trae = AgentConnectStatus {
            mcp_supported: false,
            skill_supported: false,
            hook_supported: true,
            ..mk("trae_cn", "Trae CN")
        };
        let capture_only = AgentConnectStatus {
            mcp_supported: false,
            skill_supported: false,
            hook_supported: false,
            ..mk("pi", "Pi CLI")
        };
        let undetected = AgentConnectStatus {
            detected: false,
            ..mk("cursor", "Cursor")
        };

        let plan = build_batch_connect_plan(&[
            fresh,
            broken_project,
            healthy,
            trae,
            capture_only,
            undetected,
        ]);

        assert_eq!(plan.items.len(), 3);
        assert_eq!(plan.items[0].agent, "claude");
        assert!(plan.items[0].do_mcp && !plan.items[0].repair_mcp);
        assert!(plan.items[0].do_skill);
        assert!(plan.items[0].do_hooks && !plan.items[0].repair_hooks);
        assert!(!plan.items[0].preserve_project_scope);

        assert_eq!(plan.items[1].agent, "codex");
        assert!(plan.items[1].do_mcp && plan.items[1].repair_mcp);
        assert!(plan.items[1].preserve_project_scope);
        assert!(!plan.items[1].do_skill);
        assert!(plan.items[1].do_hooks && plan.items[1].repair_hooks);

        assert_eq!(plan.items[2].agent, "trae_cn");
        assert!(!plan.items[2].do_mcp);
        assert!(!plan.items[2].do_skill);
        assert!(plan.items[2].do_hooks && plan.items[2].is_trae_capture_hook);

        assert_eq!(plan.already_ready, vec!["ZCode"]);
        assert_eq!(plan.skipped_capture_only, vec!["Pi CLI"]);

        // Forced ProjectScoped must include a healthy full_archive agent with scope_changed = true.
        let healthy_full = AgentConnectStatus {
            mcp_configured: true,
            configured_scope: Some("full_archive".into()),
            mcp_binary_valid: true,
            skill_installed: true,
            hook_enabled: true,
            hook_binary_valid: true,
            ..mk("zcode", "ZCode")
        };
        let healthy_project = AgentConnectStatus {
            mcp_configured: true,
            configured_scope: Some("project_scoped".into()),
            mcp_binary_valid: true,
            skill_installed: true,
            hook_enabled: true,
            hook_binary_valid: true,
            ..mk("claude", "Claude Code")
        };
        let sel: BTreeSet<String> = ["zcode", "claude"]
            .into_iter()
            .map(String::from)
            .collect();
        let proj_plan = build_batch_connect_plan_filtered(
            &[healthy_full.clone(), healthy_project.clone()],
            &sel,
            Some(ConnectScope::ProjectScoped),
        );
        assert_eq!(proj_plan.items.len(), 1);
        assert_eq!(proj_plan.items[0].agent, "zcode");
        assert!(proj_plan.items[0].do_mcp);
        assert!(proj_plan.items[0].scope_changed);
        assert_eq!(proj_plan.items[0].target_scope, ConnectScope::ProjectScoped);
        assert_eq!(proj_plan.already_ready, vec!["Claude Code"]);

        // Forced FullArchive must override a healthy project_scoped agent instead of preserving it.
        let global_plan = build_batch_connect_plan_filtered(
            &[healthy_full, healthy_project],
            &sel,
            Some(ConnectScope::FullArchive),
        );
        assert_eq!(global_plan.items.len(), 1);
        assert_eq!(global_plan.items[0].agent, "claude");
        assert!(global_plan.items[0].do_mcp);
        assert!(global_plan.items[0].scope_changed);
        assert!(!global_plan.items[0].preserve_project_scope);
        assert_eq!(global_plan.items[0].target_scope, ConnectScope::FullArchive);
        assert_eq!(global_plan.already_ready, vec!["ZCode"]);
    }

    #[test]
    fn connect_scope_telemetry_and_scroll_helpers() {
        let mk_status = |scope: Option<&str>| AgentConnectStatus {
            agent: "claude".into(),
            display_name: "Claude Code".into(),
            detected: true,
            config_path: String::new(),
            config_exists: true,
            mcp_supported: true,
            mcp_configured: scope.is_some(),
            configured_scope: scope.map(String::from),
            mcp_binary_path: None,
            mcp_binary_valid: true,
            skill_supported: true,
            hook_supported: true,
            hook_enabled: true,
            hook_binary_path: None,
            hook_binary_valid: true,
            hook_prereq_warning: None,
            prompt_recall_enabled: false,
            skill_installed: true,
        };
        assert_eq!(
            scope_from_agent_status(&mk_status(Some("project_scoped"))),
            ConnectScope::ProjectScoped
        );
        assert_eq!(
            scope_from_agent_status(&mk_status(Some("full_archive"))),
            ConnectScope::FullArchive
        );
        assert_eq!(scope_from_agent_status(&mk_status(None)), ConnectScope::FullArchive);

        let usage = vec![memory_core::AgentCacheUsage {
            agent: "claude-code".into(),
            calls_7d: 25,
            hits_7d: 19,
            last_active_epoch: 1234,
            ..Default::default()
        }];
        assert_eq!(
            find_agent_telemetry(&usage, "claude").map(|u| u.hits_7d),
            Some(19)
        );
        assert!(find_agent_telemetry(&usage, "codex").is_none());

        assert_eq!(clamp_horizontal_scroll(0.0, -260.0, 600.0), -260.0);
        assert_eq!(clamp_horizontal_scroll(-260.0, -500.0, 600.0), -600.0);
        assert_eq!(clamp_horizontal_scroll(-260.0, 400.0, 600.0), 0.0);
        assert_eq!(clamp_horizontal_scroll(0.0, -260.0, 0.0), 0.0);
    }

    #[test]
    fn sort_connect_agents_for_bus_orders_by_operate_priority_stably() {
        let mk = |id: &str,
                  detected: bool,
                  mcp_sup: bool,
                  mcp_cfg: bool,
                  mcp_ok: bool,
                  skill_sup: bool,
                  skill_ok: bool,
                  hook_sup: bool| AgentConnectStatus {
            agent: id.into(),
            display_name: id.into(),
            detected,
            config_path: String::new(),
            config_exists: detected,
            mcp_supported: mcp_sup,
            mcp_configured: mcp_cfg,
            configured_scope: None,
            mcp_binary_path: None,
            mcp_binary_valid: mcp_ok,
            skill_supported: skill_sup,
            hook_supported: hook_sup,
            hook_enabled: false,
            hook_binary_path: None,
            hook_binary_valid: true,
            hook_prereq_warning: None,
            prompt_recall_enabled: false,
            skill_installed: skill_ok,
        };
        let input = [
            mk("missing_a", false, true, false, true, true, false, true),
            mk("capture_a", true, false, false, true, false, false, false),
            mk("wired_a", true, true, true, true, true, true, true),
            mk("pending_a", true, true, false, true, true, false, false),
            mk("broken_a", true, true, true, false, true, true, true),
            mk("wired_b", true, true, true, true, true, false, false),
            mk("pending_b", true, true, false, true, true, false, true),
            mk("broken_b", true, true, true, false, true, false, false),
            mk("capture_b", true, false, false, true, false, false, false),
            mk("missing_b", false, true, false, true, true, false, false),
        ];
        let ordered: Vec<&str> = sort_connect_agents_for_bus(&input)
            .into_iter()
            .map(|a| a.agent.as_str())
            .collect();
        assert_eq!(
            ordered,
            vec![
                "broken_a",
                "broken_b",
                "pending_a",
                "pending_b",
                "wired_a",
                "wired_b",
                "capture_a",
                "capture_b",
                "missing_a",
                "missing_b",
            ]
        );
    }

    #[test]
    fn l0_budget_health_and_detail_error_summary() {
        use crate::theme::PillTone;
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();

        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert_eq!(l0_budget_health(0, 4000), ("未生成".into(), "待生成简报".into(), PillTone::Neutral));
        assert_eq!(l0_budget_health(410, 4000), ("轻量".into(), "轻量 · 预算充裕".into(), PillTone::Ok));
        assert_eq!(l0_budget_health(1400, 4000), ("轻量".into(), "轻量 · 预算充裕".into(), PillTone::Ok));
        assert_eq!(l0_budget_health(2000, 4000), ("适中".into(), "适中 · 预算健康".into(), PillTone::Ok));
        assert_eq!(l0_budget_health(3200, 4000), ("偏满".into(), "偏满 · 建议精简".into(), PillTone::Ochre));
        assert_eq!(l0_budget_health(3800, 4000), ("超预算".into(), "超出开场上限".into(), PillTone::Rose));
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(l0_budget_health(0, 4000), ("Empty".into(), "No Brief Yet".into(), PillTone::Neutral));
        assert_eq!(l0_budget_health(410, 4000), ("Light".into(), "Light · Healthy".into(), PillTone::Ok));
        assert_eq!(l0_budget_health(3800, 4000), ("Over".into(), "Over Budget".into(), PillTone::Rose));
        crate::i18n::apply_locale(prev);

        let mut fail_run = mk_run("auto", "failed", false, 0, 1_000);
        fail_run.model = "deepseek-v4.1-flash".into();
        fail_run.error_message =
            "Anthropic API error (HTTP 400): Request is missing x-opencode-session and cannot be routed efficiently."
                .into();
        let detail = organize_run_detail_summary(&fail_run, 120);
        assert!(detail.contains("[deepseek-v4.1-flash]"));
        assert!(detail.contains("HTTP 400"));
        assert!(detail.contains("x-opencode-session"));
        assert!(detail.chars().count() > 40);
    }

    fn mk_mem(
        id: &str,
        scope: &str,
        project: &str,
        tier: &str,
        auto_load: bool,
        tok: i64,
        body: &str,
    ) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            scope: scope.into(),
            project: project.into(),
            tier: tier.into(),
            kind: if tier == "l0" { "summary" } else { "decision" }.into(),
            title: id.into(),
            summary: String::new(),
            body: body.into(),
            status: "active".into(),
            auto_load,
            token_estimate: tok,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".into()),
            conflict_with_id: None,
            created_at: "2026-12-01T00:00:00Z".into(),
            updated_at: "2026-12-01T00:00:00Z".into(),
            invalidated_at: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        }
    }

    #[test]
    fn compute_single_and_all_projects_l0_summary_avoids_false_over_budget() {
        let mut projects = Vec::new();
        let mut all_mems = Vec::new();
        for i in 0..11 {
            let name = format!("proj-{i}");
            projects.push(ProjectSummary {
                project: name.clone(),
                project_path: format!("/tmp/{name}"),
                session_count: 10 + i as i64,
                event_count: 0,
                memory_count: 0,
                pending_count: 0,
                conflict_count: 0,
                last_ts: String::new(),
                last_ts_epoch: 0,
                sources: vec![],
            });
            all_mems.push(mk_mem(&format!("l0-{i}"), "project", &name, "l0", true, 400, "brief"));
        }
        // 11 * 400 = 4,400 > 4,000 if summed, but each project individually is only 400 (10%).
        let summary = compute_all_projects_l0_summary(&projects, &all_mems, &[], 4000);
        assert_eq!(summary.total_projects, 11);
        assert_eq!(summary.built_count, 11);
        assert_eq!(summary.over_budget_count, 0);
        assert_eq!(summary.heavy_count, 0);
        assert_eq!(summary.max_project_tokens, 400);

        let globals = vec![mk_mem("g1", "global", "global", "l1", true, 120, "pref")];
        let (b, c, l1_t, g) = compute_single_project_l0_tokens(
            &[
                mk_mem("l0-x", "project", "p", "l0", true, 300, "brief"),
                mk_mem("l1-auto", "project", "p", "l1", true, 500, "auto"),
                mk_mem("l1-cold", "project", "p", "l1", false, 900, "cold"),
            ],
            &globals,
            true,
        );
        assert_eq!((b, c, l1_t, g), (300, 1, 500, 120));
        assert_eq!(
            compute_single_project_l0_tokens(&[], &globals, false),
            (0, 0, 0, 0)
        );

        // Add one project with total 3,800 (>90% of 4,000) and verify over_budget_count == 1.
        all_mems.push(mk_mem("l1-heavy", "project", "proj-0", "l1", true, 3_280, "big"));
        let summary_over = compute_all_projects_l0_summary(&projects, &all_mems, &globals, 4000);
        assert_eq!(summary_over.over_budget_count, 1);
        assert_eq!(summary_over.max_project_name.as_deref(), Some("proj-0"));
        assert_eq!(summary_over.max_project_tokens, 3_800);

        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);
        assert_eq!(l0_all_projects_health(&summary).0, "全部项目健康");
        assert_eq!(l0_all_projects_health(&summary_over).0, "1 个项目超预算");
        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(l0_all_projects_health(&summary).0, "All Projects Healthy");
        assert_eq!(l0_all_projects_health(&summary_over).0, "1 Over Budget");
        crate::i18n::apply_locale(prev);
    }

    #[test]
    fn ambient_any_and_parse_initial_view_cache_presets() {
        let mut r1 = mk_run("auto", "ok", true, 2, 1_000_000);
        r1.id = "r1".into();
        r1.project = "ardea".into();
        let mut dismissed = BTreeSet::new();
        assert_eq!(
            pick_ambient_auto_run_any(&[r1.clone()], &dismissed, 1_000_500).map(|r| r.project.as_str()),
            Some("ardea")
        );
        dismissed.insert("r1".into());
        assert!(pick_ambient_auto_run_any(&[r1], &dismissed, 1_000_500).is_none());

        let l0 = parse_initial_view("project-l0");
        assert_eq!(l0.view, ActiveView::Project);
        assert_eq!(l0.cache_scope, Some(CacheScope::AllProjects));
        assert_eq!(l0.cache_drill, Some(CacheDrillLevel::L0));

        let single = parse_initial_view("project-single-l0");
        assert_eq!(single.cache_scope, Some(CacheScope::SingleProject));
        assert_eq!(single.cache_drill, Some(CacheDrillLevel::L0));

        let edit = parse_initial_view("project-brief-edit");
        assert_eq!(edit.cache_scope, Some(CacheScope::SingleProject));
        assert_eq!(edit.cache_drill, Some(CacheDrillLevel::L0));
        assert!(edit.project_brief_editing);

        assert_eq!(parse_initial_view("project-l1").cache_drill, Some(CacheDrillLevel::L1));
        assert_eq!(parse_initial_view("project-l2").cache_drill, Some(CacheDrillLevel::L2));
    }

    #[test]
    fn builtin_ai_source_filter_hides_builtin_and_preserves_external_agents() {
        use crate::theme::{display_memory_source_agent, is_builtin_ai_source};

        assert!(is_builtin_ai_source("builtin"));
        assert!(is_builtin_ai_source("BUILTIN"));
        assert!(is_builtin_ai_source("builtin:deepseek"));
        assert!(is_builtin_ai_source("  builtin:openai "));
        assert!(!is_builtin_ai_source("claude"));
        assert!(!is_builtin_ai_source("antigravity"));
        assert!(!is_builtin_ai_source("builtiner"));

        assert_eq!(display_memory_source_agent(None), None);
        assert_eq!(display_memory_source_agent(Some("   ")), None);
        assert_eq!(display_memory_source_agent(Some("builtin")), None);
        assert_eq!(display_memory_source_agent(Some("builtin:deepseek")), None);
        assert_eq!(display_memory_source_agent(Some("codex")), Some("codex"));
        assert_eq!(
            display_memory_source_agent(Some("antigravity")),
            Some("antigravity")
        );
    }

    #[test]
    fn pointer_handoff_prompt_includes_read_commands_origin_path_and_redacts_secrets() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::En);

        let secret = "sk-proj-ABCDEFGH1234567890SECRETKEYXYZ";
        let base_sess = SessionRecord {
            session_id: "claude:abc123".into(),
            source: "claude".into(),
            project: "memory-recall".into(),
            project_path: "/repo/memory-recall".into(),
            title: format!("Debug key {secret}"),
            summary: String::new(),
            first_ts: "2026-12-27T08:00:00Z".into(),
            last_ts: "2026-12-27T10:00:00Z".into(),
            last_ts_epoch: 1000,
            turn_count: 16,
            event_count: 16,
            is_starred: false,
            is_private: false,
            origin_path: "/Users/demo/.claude/projects/mr/sess.jsonl".into(),
            tags: vec![],
            is_subagent: false,
            parent_session_id: String::new(),
            handoff_state: String::new(),
            has_human_turns: true,
        };
        let mems = vec![
            mk_mem("l0-mr", "project", "memory-recall", "l0", true, 120, "Brief with key info"),
            mk_mem("l1-mr", "project", "memory-recall", "l1", true, 60, "Keep 4px spacing"),
        ];

        let text_prompt = compose_pointer_handoff_prompt(
            &base_sess,
            16,
            &mems,
            true,
            true,
            true,
            "Continue tests",
        );
        assert!(!text_prompt.contains(secret));
        assert!(text_prompt.contains("memory_session_read(session_id=\"claude:abc123\", limit=40)"));
        assert!(text_prompt.contains("mrecall session \"claude:abc123\" --limit 40 --json"));
        assert!(text_prompt.contains("/Users/demo/.claude/projects/mr/sess.jsonl"));
        assert!(text_prompt.contains("readable directly"));
        assert!(text_prompt.contains("Keep 4px spacing"));
        assert!(text_prompt.contains("Continue tests"));
        assert!(memory_core::estimate_tokens(&text_prompt) < 600);

        let mut archive_sess = base_sess.clone();
        archive_sess.origin_path = "/Users/demo/.opencode/opencode.db".into();
        let archive_prompt =
            compose_pointer_handoff_prompt(&archive_sess, 8, &mems, false, true, false, "");
        assert!(archive_prompt.contains("/Users/demo/.opencode/opencode.db"));
        assert!(archive_prompt.contains("SQLite/compressed"));
        assert!(!archive_prompt.contains("/repo/memory-recall"));
        assert!(!archive_prompt.contains("Keep 4px spacing"));

        let mut missing_sess = base_sess;
        missing_sess.origin_path = "manual".into();
        let missing_prompt =
            compose_pointer_handoff_prompt(&missing_sess, 4, &[], false, true, true, "");
        assert!(!missing_prompt.contains("Raw transcript file"));
        assert!(!missing_prompt.contains("Raw archive store"));

        let draft_view = parse_initial_view("transfer-draft");
        assert_eq!(draft_view.transfer_draft_mode, Some(TransferDraftMode::Pointer));
        assert!(!draft_view.transfer_draft_ai_demo);
        let ai_view = parse_initial_view("transfer-draft-ai");
        assert_eq!(ai_view.transfer_draft_mode, Some(TransferDraftMode::AiSummary));
        assert!(ai_view.transfer_draft_ai_demo);

        crate::i18n::apply_locale(prev);
    }

    #[test]
    fn session_date_grouping_and_snippet_helpers() {
        let _guard = crate::i18n::TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = memory_core::current_app_locale();
        crate::i18n::apply_locale(memory_core::AppLocale::ZhCn);

        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(session_date_group_label("2026-12-28 16:40", today), "今天 · 12-28");
        assert_eq!(session_date_group_label("2026-12-27 09:15", today), "昨天 · 12-27");
        assert_eq!(session_date_group_label("2026-12-20 11:00", today), "12-20");
        assert_eq!(session_date_group_label("2025-11-05 11:00", today), "2025-11-05");
        assert_eq!(session_card_time_label("2026-12-28 16:40", today), "16:40");
        assert_eq!(session_card_time_label("2026-12-27 09:15", today), "12-27");

        crate::i18n::apply_locale(memory_core::AppLocale::En);
        assert_eq!(session_date_group_label("2026-12-28 16:40", today), "Today · 12-28");
        assert_eq!(session_date_group_label("2026-12-27 09:15", today), "Yesterday · 12-27");

        assert_eq!(session_card_snippet("Fix bug", ""), None);
        assert_eq!(session_card_snippet("Fix bug", "  fix   bug "), None);
        assert_eq!(session_card_snippet("Fix bug in router", "Fix bug"), None);
        assert_eq!(
            session_card_snippet("Fix bug", "Updated router validation and added tests"),
            Some("Updated router validation and added tests".into())
        );
        assert_eq!(
            session_card_snippet("Fix DSH", "### 避坑：按 `28 b5 2f fd` **逐帧** __切分__"),
            Some("避坑：按 28 b5 2f fd 逐帧 切分".into())
        );
        assert_eq!(
            shorten_display_path_with_home("/Users/alice/Dev/memory-recall", Some("/Users/alice")),
            "~/Dev/memory-recall"
        );
        assert_eq!(
            shorten_display_path_with_home("/Users/alice", Some("/Users/alice/")),
            "~"
        );
        assert_eq!(
            shorten_display_path_with_home("/Users/alice2/Dev/app", Some("/Users/alice")),
            "/Users/alice2/Dev/app"
        );
        assert_eq!(
            shorten_display_path_with_home(r"C:\Users\alice\repo", Some(r"C:\Users\alice")),
            r"~\repo"
        );

        crate::i18n::apply_locale(prev);
    }

    #[test]
    fn classify_and_summarize_tool_steps() {
        let mk_ev = |id: i64, role: &str, content: &str, summary: &str| EventRecord {
            id,
            event_uid: format!("u{id}"),
            source: "codex".into(),
            session_id: "s1".into(),
            project: "p".into(),
            project_path: "/p".into(),
            title: "t".into(),
            role: role.into(),
            content: content.into(),
            raw_tool_summary: summary.into(),
            ts: "2026-12-28T10:00:00Z".into(),
            ts_epoch: id,
            meta_json: "{}".into(),
        };
        let e_git = mk_ev(1, "tool", "git status -sb", "git status");
        let e_test = mk_ev(2, "tool", "cargo test --workspace", "");
        let e_edit = mk_ev(3, "tool", "apply_patch connect.rs", "edit connect.rs");
        let e_read = mk_ev(4, "tool", "rg --files", "read src/");
        let e_cmd = mk_ev(5, "tool", "ls", "python3 script.py");
        let e_note = mk_ev(6, "user", "system reminder", "");
        let e_msg = mk_ev(7, "assistant", "checking now", "");

        assert_eq!(classify_tool_step(&e_git, true, false), (ToolStepKind::Git, "GIT"));
        assert_eq!(classify_tool_step(&e_test, true, false), (ToolStepKind::Test, "TEST"));
        assert_eq!(classify_tool_step(&e_edit, true, false), (ToolStepKind::Edit, "EDIT"));
        assert_eq!(classify_tool_step(&e_read, true, false), (ToolStepKind::Read, "READ"));
        assert_eq!(classify_tool_step(&e_cmd, true, false), (ToolStepKind::Cmd, "TOOL"));
        assert_eq!(classify_tool_step(&e_note, false, true), (ToolStepKind::Notice, "NOTE"));
        assert_eq!(classify_tool_step(&e_msg, false, false), (ToolStepKind::Message, "STEP"));

        let summary = summarize_turn_steps(&[&e_git, &e_test, &e_edit, &e_read]);
        assert_eq!(summary, "git status · cargo test --workspace · edit connect.rs");
    }

    #[test]
    fn analyze_message_text_utf8_and_overlaps() {
        let empty = analyze_message_text("plain text", "");
        assert!(empty.highlights.is_empty());
        assert!(empty.mono_ranges.is_empty());
        assert_eq!(empty.hit_count, 0);

        let sample = "检查 `connect.rs` 与 `SPACE_WELL`，还有 İstanbul 的 İ 字符";
        let layout = analyze_message_text(sample, "connect");
        assert_eq!(layout.hit_count, 1);
        assert_eq!(layout.mono_ranges.len(), 2);
        assert!(layout
            .highlights
            .iter()
            .any(|(r, k)| *k == RichSpanKind::SearchHit && &sample[r.clone()] == "connect"));
        for (r, _) in &layout.highlights {
            assert!(sample.is_char_boundary(r.start) && sample.is_char_boundary(r.end));
        }

        // Multi-byte Unicode case-expansion (`İ` -> `i\u{307}`) must never panic or slice mid-char.
        let turk_text = "İstanbul İZMİR";
        let turk_after = analyze_message_text(turk_text, "stan");
        assert_eq!(turk_after.hit_count, 1);
        assert_eq!(&turk_text[turk_after.highlights[0].0.clone()], "stan");
        let turk_exact = analyze_message_text(turk_text, "İZMİR");
        assert_eq!(turk_exact.hit_count, 1);
        assert_eq!(&turk_text[turk_exact.highlights[0].0.clone()], "İZMİR");
        let turk_partial = analyze_message_text(turk_text, "i");
        assert_eq!(turk_partial.hit_count, 3);
        for (r, _) in &turk_partial.highlights {
            assert!(turk_text.is_char_boundary(r.start));
            assert!(turk_text.is_char_boundary(r.end));
        }

        // Fenced code blocks should not be treated as inline backtick spans.
        let fenced = "```rust\nlet x = `ignored`;\n```\n外部 `kept` 文本";
        let fenced_layout = analyze_message_text(fenced, "kept");
        assert_eq!(fenced_layout.mono_ranges.len(), 1);
        assert_eq!(&fenced[fenced_layout.mono_ranges[0].clone()], "`kept`");
        assert_eq!(fenced_layout.hit_count, 1);

        // Shared range finder + file link parsing.
        assert_eq!(find_ci_match_ranges("Foo foo FOO", "foo"), vec![0..3, 4..7, 8..11]);
        assert!(find_ci_match_ranges("abc", "  ").is_empty());
        assert_eq!(
            parse_file_link_target("file:///Users/a/My%20Dir/x.rs#L10-L20"),
            Some(("file:///Users/a/My%20Dir/x.rs".to_string(), "/Users/a/My Dir/x.rs".to_string()))
        );
        assert_eq!(
            parse_file_link_target("file:///Users/a/%E4%BA%A4%E6%8E%A5.md").map(|t| t.1),
            Some("/Users/a/交接.md".to_string())
        );
        assert_eq!(
            parse_file_link_target("file:///C:/Users/a/x.rs").map(|t| t.1),
            Some("C:/Users/a/x.rs".to_string())
        );
        assert_eq!(parse_file_link_target("https://example.com"), None);

        // CJK search hit.
        let cjk = analyze_message_text("跨项目交接上下文", "交接");
        assert_eq!(cjk.hit_count, 1);
        assert_eq!(cjk.highlights.len(), 1);
        assert_eq!(&"跨项目交接上下文"[cjk.highlights[0].0.clone()], "交接");
    }

    #[test]
    fn settings_anchor_filtering_and_active_resolution() {
        let entries = vec![
            (SettingsAnchor::Appearance, "外观与托盘 theme dark light".to_string()),
            (SettingsAnchor::AiModels, "AI 模型网关 magpie deepseek".to_string()),
            (SettingsAnchor::AutoOrganize, "自动整理配额 quota token".to_string()),
            (SettingsAnchor::Uninstall, "卸载清理 uninstall".to_string()),
        ];
        assert_eq!(filter_settings_anchors("  ", &entries).len(), 4);
        assert_eq!(
            filter_settings_anchors("DARK theme", &entries),
            vec![SettingsAnchor::Appearance]
        );
        assert_eq!(
            filter_settings_anchors("ai deepseek", &entries),
            vec![SettingsAnchor::AiModels]
        );
        assert!(filter_settings_anchors("missing-xyz", &entries).is_empty());

        let visible: Vec<_> = entries.iter().map(|(a, _)| *a).collect();
        // Click lock keeps bottom target highlighted even when max scroll stops earlier.
        assert_eq!(
            resolve_active_settings_anchor(&visible, SettingsAnchor::Uninstall, true, 1, -100.0, 200.0),
            Some(SettingsAnchor::Uninstall)
        );
        // Reaching bottom highlights last visible anchor when scrolling freely.
        assert_eq!(
            resolve_active_settings_anchor(&visible, SettingsAnchor::Appearance, false, 1, -196.0, 200.0),
            Some(SettingsAnchor::Uninstall)
        );
        // Normal scroll tracks top_item.
        assert_eq!(
            resolve_active_settings_anchor(&visible, SettingsAnchor::Appearance, false, 2, -80.0, 400.0),
            Some(SettingsAnchor::AutoOrganize)
        );
        assert_eq!(
            resolve_active_settings_anchor(&[], SettingsAnchor::Appearance, false, 0, 0.0, 0.0),
            None
        );
        assert_eq!(SettingsTab::AiAndAuto.default_anchor(), SettingsAnchor::AiModels);
        assert_eq!(SettingsAnchor::Uninstall.group_index(), 3);
    }
}
