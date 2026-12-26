//! View models, async snapshot DTOs, and pure formatting/draft helpers with unit tests.

use std::collections::{BTreeMap, BTreeSet};

use memory_core::{
    is_noise_project_path, AgentConnectStatus, AppConfig, AutoOrganizeMode, CacheTelemetrySummary,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectTab {
    Context,
    Handoff,
    #[allow(dead_code)]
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
    #[allow(dead_code)]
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

/// Top-level category tabs of the Settings page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    AiAndAuto,
    Sources,
    PrivacyAndMaintenance,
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
    ReadyToInstall {
        info: UpdateInfo,
        staged: StagedUpdate,
    },
    Error(String),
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
    pub project_events: Vec<(SessionRecord, EventRecord)>,
    pub handoffs: Vec<HandoffRecord>,
    pub uninstall_plan: Option<UninstallPlan>,
    pub project_native_memories: Vec<NativeMemoryRecord>,
    pub global_native_memories: Vec<NativeMemoryRecord>,
    pub all_native_total: usize,
    pub all_native_by_agent: Vec<(String, usize)>,
    pub native_projects_top: Vec<(String, usize)>,
    pub cli_agents: Vec<CliAgentInfo>,
    pub auto_organize_candidates: Vec<ProjectDeltaCandidate>,
    pub recent_organize_runs: Vec<OrganizeRunRecord>,
    pub daily_organize_usage: DailyOrganizeUsage,
    pub cache_telemetry: CacheTelemetrySummary,
    #[allow(dead_code)]
    pub active_project_static_synced: bool,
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
    pub group: &'static str,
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
    pub project_tab: Option<ProjectTab>,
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
    pub show_tool_calls: bool,
    pub simulate_syncing: bool,
}

impl Default for InitialViewConfig {
    fn default() -> Self {
        Self {
            view: ActiveView::Overview,
            overview_content_scope: OverviewContentScope::Project,
            transfer_mode: None,
            project_tab: None,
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
        }
        "project" | "project-context" => {
            cfg.view = ActiveView::Project;
            cfg.project_tab = Some(ProjectTab::Context);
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

pub fn short_date(ts: &str) -> String {
    if ts.len() >= 10 {
        ts[5..10].to_string()
    } else {
        ts.to_string()
    }
}

pub fn short_hhmm(ts: &str) -> String {
    if let Some(pos) = ts.find('T') {
        let rest = &ts[pos + 1..];
        if rest.len() >= 5 {
            return rest[..5].to_string();
        }
    }
    if ts.len() >= 16 {
        return ts[11..16].to_string();
    }
    "刚刚".to_string()
}

#[allow(dead_code)]
pub fn short_hhmmss(ts: &str) -> String {
    if let Some(pos) = ts.find('T') {
        let rest = &ts[pos + 1..];
        if rest.len() >= 8 {
            return rest[..8].to_string();
        }
    }
    ts.to_string()
}

/// Live client-side draft builder for View 2 (Selective Handoff Draft).
pub fn compose_selective_draft(
    session: &SessionRecord,
    events: &[EventRecord],
    picked_ids: &BTreeSet<i64>,
    project_memories: &[MemoryRecord],
    include_memories: bool,
    include_citations: bool,
    include_path: bool,
    next_question: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "请接续我在 {} 中的讨论（{}）。",
        crate::theme::agent_short_name(&session.source),
        session.title
    ));
    if include_path && !session.project_path.is_empty() {
        lines.push(format!("项目目录：{}", session.project_path));
    }
    lines.push(String::new());

    if include_memories && !project_memories.is_empty() {
        lines.push("【已确认项目记忆】".to_string());
        for m in project_memories {
            if m.status == "active" && m.auto_load && m.tier == "l1" {
                lines.push(format!("- [{}] {}：{}", crate::theme::memory_kind_label(&m.kind), m.title, m.summary));
            }
        }
        lines.push(String::new());
    }

    for (idx, ev) in events.iter().enumerate() {
        if !picked_ids.contains(&ev.id) || ev.content.trim().is_empty() {
            continue;
        }
        let who = if ev.role == "user" { "我" } else { "助手" };
        let clean = memory_core::redact_secrets(ev.content.trim());
        if include_citations {
            lines.push(format!(
                "[{} · 第 {} 条] {}：{}",
                crate::theme::agent_short_name(&session.source),
                idx + 1,
                who,
                clean
            ));
        } else {
            lines.push(format!("{who}：{clean}"));
        }
    }

    let q = next_question.trim();
    if !q.is_empty() {
        lines.push(String::new());
        lines.push(format!("接下来请帮我：{q}"));
    }

    lines.join("\n")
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
    lines.push(format!("项目接力 · {project}"));
    let g = goal.trim();
    lines.push(format!(
        "目标：{}",
        if g.is_empty() { "（请在上方输入下一步目标）" } else { g }
    ));
    lines.push(String::new());

    let buckets = [
        ("decision", "已决定"),
        ("verify", "待验证"),
        ("pitfall", "避坑"),
        ("rule", "经验规则"),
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
        lines.push(format!("【{label}】"));
        for (sess, ev) in matched {
            if include_citations {
                lines.push(format!(
                    "[{} · {} · 第 {} 条]",
                    crate::theme::agent_short_name(&sess.source),
                    short_date(&ev.ts),
                    ev.id
                ));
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
pub fn relay_kind_label(cur: &str) -> &'static str {
    match cur {
        "verify" => "待验证",
        "pitfall" => "避坑",
        "rule" => "经验规则",
        _ => "已决定",
    }
}

pub fn build_palette_items(
    query: &str,
    sessions: &[SessionRecord],
) -> Vec<PaletteItem> {
    let q = query.trim().to_lowercase();
    let actions = vec![
        PaletteItem {
            label: "打开实时总览（实时路由与图表）".into(),
            subtitle: "查看实时流转动画、7 天趋势、Agent 对比与后台自治动态".into(),
            group: "快速操作",
            action: PaletteAction::SwitchView(ActiveView::Overview),
        },
        PaletteItem {
            label: "连接 Agent".into(),
            subtitle: "配置 MCP、CLI Skill 与开场 Hook".into(),
            group: "快速操作",
            action: PaletteAction::SwitchView(ActiveView::Connect),
        },
        PaletteItem {
            label: "带到其他 Agent 续作交接".into(),
            subtitle: "原生会话迁移或生成精选交接稿".into(),
            group: "快速操作",
            action: PaletteAction::OpenTransfer,
        },
        PaletteItem {
            label: "抽检记忆缓存".into(),
            subtitle: "查看热缓存简报、生效记忆条目与交接记录".into(),
            group: "快速操作",
            action: PaletteAction::OpenProjectTab(ProjectTab::Context),
        },
        PaletteItem {
            label: "查看交接记录".into(),
            subtitle: "跨 Agent 会话交接工作台".into(),
            group: "快速操作",
            action: PaletteAction::OpenProjectTab(ProjectTab::Handoff),
        },
        PaletteItem {
            label: "立即同步本地来源".into(),
            subtitle: "增量扫描各 Agent 本地对话（幂等无重复）".into(),
            group: "快速操作",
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
                group: "匹配对话",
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
        return "未检测到可移除的接入项，本地数据目录仍保留".to_string();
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
            parts.push(format!("{} 个 Agent 接入项", p.agents.len()));
        } else {
            parts.push(format!(
                "{} 个 Agent 接入项（{}）",
                p.agents.len(),
                kinds.join(" / ")
            ));
        }
    }
    if !p.cli_paths.is_empty() {
        parts.push("mrecall CLI 入口".to_string());
    }
    if p.watch_active {
        parts.push("后台实时监听".to_string());
    }
    match parts.len() {
        0 => "未检测到可移除的接入项，本地数据目录默认保留".to_string(),
        1 => parts.remove(0),
        2 => format!("{}与{}", parts[0], parts[1]),
        _ => format!("{}、{}与{}", parts[0], parts[1], parts[2]),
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
        AutoOrganizeMode::Remind => 1,
        AutoOrganizeMode::Off => 2,
    }
}

pub fn auto_mode_from_index(idx: usize) -> AutoOrganizeMode {
    match idx {
        0 => AutoOrganizeMode::Auto,
        1 => AutoOrganizeMode::Remind,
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
    format!(
        "已用 {} / {} 次 · {} / {} tok",
        u.runs_today,
        u.runs_limit,
        format_tokens_k(u.input_tokens_today as i64),
        format_tokens_k(u.tokens_limit as i64)
    )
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

pub fn organize_run_status(run: &OrganizeRunRecord) -> (&'static str, crate::theme::PillTone) {
    use crate::theme::PillTone;
    match run.status.as_str() {
        "ok" => ("已完成", PillTone::Ok),
        "noop" => ("无变化", PillTone::Neutral),
        "failed" => ("失败", PillTone::Rose),
        "cancelled" => ("已取消", PillTone::Neutral),
        "quota_paused" => ("额度暂停", PillTone::Ochre),
        _ => ("未知", PillTone::Neutral),
    }
}

/// One-line outcome: `简报已更新 · +2 卡片`, `无变化`, or a short failure note.
pub fn organize_run_summary(run: &OrganizeRunRecord) -> String {
    match run.status.as_str() {
        "ok" => {
            let mut parts = Vec::new();
            if run.brief_updated {
                parts.push("简报已更新".to_string());
            }
            if run.cards_applied > 0 {
                parts.push(format!("+{} 卡片", run.cards_applied));
            }
            if parts.is_empty() {
                "无变化".to_string()
            } else {
                parts.join(" · ")
            }
        }
        "noop" => "无变化".to_string(),
        "failed" | "quota_paused" => {
            let msg = run.error_message.trim();
            if msg.is_empty() {
                "执行未完成".to_string()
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
                "执行未完成".to_string()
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
pub fn l0_budget_health(tokens: usize, budget: usize) -> (&'static str, &'static str, crate::theme::PillTone) {
    use crate::theme::PillTone;
    if tokens == 0 {
        return ("未生成", "待生成简报", PillTone::Neutral);
    }
    let pct = ((tokens as f64 / budget.max(1) as f64) * 100.0).round() as u32;
    if pct <= 35 {
        ("轻量", "轻量 · 预算充裕", PillTone::Ok)
    } else if pct <= 70 {
        ("适中", "适中 · 预算健康", PillTone::Ok)
    } else if pct <= 90 {
        ("偏满", "偏满 · 建议精简", PillTone::Ochre)
    } else {
        ("超预算", "超出开场上限", PillTone::Rose)
    }
}

pub fn organize_run_can_rollback(run: &OrganizeRunRecord) -> bool {
    run.brief_updated && run.previous_brief.is_some()
}

/// `后台已自动整理 · 更新简报、生效 2 条记忆`
pub fn auto_run_strip_text(run: &OrganizeRunRecord) -> String {
    let mut parts = Vec::new();
    if run.brief_updated {
        parts.push("更新简报".to_string());
    }
    if run.cards_applied > 0 {
        parts.push(format!("生效 {} 条记忆", run.cards_applied));
    }
    format!("后台已自动整理 · {}", parts.join("、"))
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

/// Translate core skip reasons into calm Chinese guidance.
pub fn humanize_auto_skip_reason(reason: &str) -> String {
    let l = reason.to_ascii_lowercase();
    if l.contains("privacy") {
        "隐私暂停中，已跳过后台整理".into()
    } else if l.starts_with("paused") {
        "自动整理已暂停，请先恢复".into()
    } else if l.contains("mode is off") {
        "自动整理已关闭".into()
    } else if l.contains("daily run") {
        "今日整理次数已用完".into()
    } else if l.contains("daily input token") {
        "今日 token 额度已用完".into()
    } else if l.contains("lock busy") {
        "另一个整理任务正在运行".into()
    } else if l.contains("no available cli agent") || l.contains("is not available") {
        "未检测到可用的 CLI Agent".into()
    } else if l.contains("no eligible") {
        "暂无满足条件的项目（新对话不足、仍在冷却或刚有活动）".into()
    } else {
        format!("已跳过：{reason}")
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

pub fn effort_label_zh(effort: &str) -> &'static str {
    match effort.to_ascii_lowercase().as_str() {
        "minimal" => "极简",
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        "xhigh" | "max" => "极高",
        _ => "中",
    }
}

pub fn native_kind_label(kind: &str) -> &'static str {
    match kind {
        "preference" => "个人偏好",
        "convention" => "约定",
        "decision" => "已决定",
        "pitfall" => "避坑",
        _ => "事实",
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
        "刚刚".to_string()
    } else if delta < 3600 {
        format!("{} 分钟前", delta / 60)
    } else if delta < 86_400 {
        format!("{} 小时前", delta / 3600)
    } else {
        format!("{} 天前", delta / 86_400)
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
        _ => "CLI",
    }
}

/// Returns true when a detected agent has at least one active integration channel (MCP / Hook / Skill).
pub fn is_agent_wired(a: &AgentConnectStatus) -> bool {
    a.detected && (a.mcp_configured || a.hook_enabled || a.skill_installed)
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

/// Map a session's computed `handoff_state` to a compact badge label and semantic pill tone.
pub fn handoff_state_badge(state: &str) -> Option<(&'static str, crate::theme::PillTone)> {
    use crate::theme::PillTone;
    match state.trim() {
        "active" => Some(("进行中", PillTone::Ok)),
        "interrupted" => Some(("疑似中断", PillTone::Ochre)),
        _ => None,
    }
}

/// Returns `(label, has_connected_agent, has_cached_l0_or_l1)`.
pub fn overall_cache_readiness(
    agents: &[AgentConnectStatus],
    l0_cnt: usize,
    l1_cnt: usize,
) -> (&'static str, bool, bool) {
    let (wired, _) = count_wired_agents(agents);
    let connected = wired > 0;
    let populated = l0_cnt > 0 || l1_cnt > 0;
    let label = if connected && populated {
        "多级缓存已生效"
    } else if connected {
        "已接入待充实"
    } else {
        "待接入 Agent"
    };
    (label, connected, populated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting_and_time_slicing() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(short_date("2026-12-25T10:12:00Z"), "12-25");
        assert_eq!(short_hhmm("2026-12-25T10:12:00Z"), "10:12");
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
        assert_eq!(handoff_state_badge("active"), Some(("进行中", PillTone::Ok)));
        assert_eq!(
            handoff_state_badge("interrupted"),
            Some(("疑似中断", PillTone::Ochre))
        );
        assert_eq!(handoff_state_badge("normal"), None);
        assert_eq!(handoff_state_badge(""), None);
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
    fn auto_organize_helpers_format_and_pick() {
        assert_eq!(format_tokens_k(820), "820");
        assert_eq!(format_tokens_k(9_400), "9.4k");
        assert_eq!(format_tokens_k(80_000), "80k");
        assert_eq!(step_value(12, -2, 2, 60), 10);
        assert_eq!(step_value(2, -5, 2, 60), 2);
        assert_eq!(auto_mode_from_index(auto_mode_index(AutoOrganizeMode::Remind)), AutoOrganizeMode::Remind);
        assert_eq!(format_run_time("2026-12-25T06:48:46+00:00"), "12-25 06:48");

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
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(!is_demo_mode_from_args(&a(&["app"]), None));
        assert!(is_demo_mode_from_args(&a(&["app", "--demo"]), None));
        assert!(is_demo_mode_from_args(&a(&["app", "--seed-demo"]), None));
        assert!(is_demo_mode_from_args(&a(&["app"]), Some("settings")));
        assert!(humanize_auto_skip_reason("paused: quota").contains("暂停"));
        assert!(humanize_auto_skip_reason("no eligible projects").contains("暂无"));
        let cfg = parse_initial_view("settings-auto-organize");
        assert_eq!(cfg.view, ActiveView::Settings);
        assert!(cfg.settings_auto_organize);
    }

    #[test]
    fn organize_and_native_memory_helpers() {
        assert_eq!(effort_label_zh("low"), "低");
        assert_eq!(effort_label_zh("medium"), "中");
        assert_eq!(effort_label_zh("high"), "高");
        assert_eq!(effort_label_zh("xhigh"), "极高");
        assert_eq!(effort_label_zh("max"), "极高");
        assert_eq!(native_kind_label("convention"), "约定");
        assert_eq!(native_kind_label("preference"), "个人偏好");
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
        assert_eq!(parse_initial_view("overview").view, ActiveView::Overview);
        assert_eq!(
            parse_initial_view("overview-global").overview_content_scope,
            OverviewContentScope::All
        );
        assert_eq!(parse_initial_view("conversations").view, ActiveView::Conversations);
        assert_eq!(hit_rate_pct(0, 0), None);
        assert_eq!(hit_rate_pct(3, 4), Some(75));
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
            skill_supported: true,
            hook_supported: true,
            hook_enabled: true,
            prompt_recall_enabled: false,
            skill_installed: true,
        }];
        assert_eq!(overall_cache_readiness(&wired, 0, 0).0, "已接入待充实");
        assert_eq!(overall_cache_readiness(&wired, 1, 2).0, "多级缓存已生效");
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
                skill_supported: true,
                hook_supported: true,
                hook_enabled: false,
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
                skill_supported: true,
                hook_supported: false,
                hook_enabled: false,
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
                skill_supported: false,
                hook_supported: false,
                hook_enabled: false,
                prompt_recall_enabled: false,
                skill_installed: false,
            },
        ];
        assert_eq!(count_wired_agents(&agents), (1, 2));
    }

    #[test]
    fn l0_budget_health_and_detail_error_summary() {
        use crate::theme::PillTone;

        assert_eq!(l0_budget_health(0, 4000), ("未生成", "待生成简报", PillTone::Neutral));
        assert_eq!(l0_budget_health(410, 4000), ("轻量", "轻量 · 预算充裕", PillTone::Ok));
        assert_eq!(l0_budget_health(1400, 4000), ("轻量", "轻量 · 预算充裕", PillTone::Ok));
        assert_eq!(l0_budget_health(2000, 4000), ("适中", "适中 · 预算健康", PillTone::Ok));
        assert_eq!(l0_budget_health(3200, 4000), ("偏满", "偏满 · 建议精简", PillTone::Ochre));
        assert_eq!(l0_budget_health(3800, 4000), ("超预算", "超出开场上限", PillTone::Rose));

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
}
