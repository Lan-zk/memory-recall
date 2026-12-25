//! View models, async snapshot DTOs, and pure formatting/draft helpers with unit tests.

use std::collections::{BTreeMap, BTreeSet};

use memory_core::{
    is_noise_project_path, AgentConnectStatus, AppConfig, CliAgentInfo, ConfigPatchPreview,
    ConnectScope, EventRecord, McpTraceRecord, MemoryRecord, NativeMemoryRecord, OrganizeStage,
    OverviewStats, ProjectSummary, RegisteredSourceRecord, SessionDetail, SessionRecord,
    SourceStats, SqlQueryResult, TableSchema, UninstallAgentItem, UninstallPlan,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveView {
    Conversations,
    Transfer,
    Project,
    Connect,
    Settings,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevTab {
    Tiers,
    Sql,
    Mcp,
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
    pub projects: Vec<ProjectSummary>,
    pub sources: Vec<SourceStats>,
    pub active_detail: Option<SessionDetail>,
    pub active_memories: Vec<MemoryRecord>,
    pub review_memories: Vec<MemoryRecord>,
    pub all_memories: Vec<MemoryRecord>,
    pub global_prefs: Vec<MemoryRecord>,
    pub connect_agents: Vec<AgentConnectStatus>,
    pub registered_sources: Vec<RegisteredSourceRecord>,
    pub mcp_traces: Vec<McpTraceRecord>,
    pub schema_tables: Vec<TableSchema>,
    pub project_events: Vec<(SessionRecord, EventRecord)>,
    pub uninstall_plan: Option<UninstallPlan>,
    pub project_native_memories: Vec<NativeMemoryRecord>,
    pub global_native_memories: Vec<NativeMemoryRecord>,
    pub cli_agents: Vec<CliAgentInfo>,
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
    OpenDevInspector,
    RunSync,
    OpenSession(String),
}

#[derive(Clone, Debug)]
pub struct InitialViewConfig {
    pub view: ActiveView,
    pub transfer_mode: Option<TransferMode>,
    pub project_tab: Option<ProjectTab>,
    pub dev_open: bool,
    pub dev_tab: Option<DevTab>,
    pub settings_uninstall_open: bool,
    pub settings_uninstall_agents_open: bool,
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
    pub sql_reject_demo: bool,
}

impl Default for InitialViewConfig {
    fn default() -> Self {
        Self {
            view: ActiveView::Conversations,
            transfer_mode: None,
            project_tab: None,
            dev_open: false,
            dev_tab: None,
            settings_uninstall_open: false,
            settings_uninstall_agents_open: false,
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
            sql_reject_demo: false,
        }
    }
}

pub fn parse_initial_view(s: &str) -> InitialViewConfig {
    let mut cfg = InitialViewConfig::default();
    match s.trim().to_ascii_lowercase().as_str() {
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
            cfg.project_tab = Some(ProjectTab::Review);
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
        "settings-dev" | "dev" => {
            cfg.view = ActiveView::Settings;
            cfg.dev_open = true;
            cfg.dev_tab = Some(DevTab::Sql);
        }
        "settings-tiers" => {
            cfg.view = ActiveView::Settings;
            cfg.dev_open = true;
            cfg.dev_tab = Some(DevTab::Tiers);
        }
        "settings-mcp" => {
            cfg.view = ActiveView::Settings;
            cfg.dev_open = true;
            cfg.dev_tab = Some(DevTab::Mcp);
        }
        "settings-sql-reject" => {
            cfg.view = ActiveView::Settings;
            cfg.dev_open = true;
            cfg.dev_tab = Some(DevTab::Sql);
            cfg.sql_reject_demo = true;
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

pub fn short_hhmmss(ts: &str) -> String {
    if let Some(pos) = ts.find('T') {
        let rest = &ts[pos + 1..];
        if rest.len() >= 8 {
            return rest[..8].to_string();
        }
    }
    ts.to_string()
}

/// Convert raw core SQL rejection errors into calm, human-friendly Chinese guidance.
pub fn humanize_sql_error(err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("forbidden")
        || lower.contains("read-only")
        || lower.contains("only select")
        || lower.contains("multi-statement")
        || lower.contains("rejected")
    {
        "已拦截写操作：只读控制台仅允许单条 SELECT / WITH / EXPLAIN 查询。".to_string()
    } else if lower.contains("interrupted") || lower.contains("timeout") {
        "查询超时（超过 5 秒已自动中止），请添加 LIMIT 或索引条件后重试。".to_string()
    } else {
        format!("查询执行失败：{err}")
    }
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

pub fn next_relay_kind(cur: &str) -> &'static str {
    match cur {
        "decision" => "verify",
        "verify" => "pitfall",
        "pitfall" => "rule",
        _ => "decision",
    }
}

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
            label: "前往 Agent 接入中心".into(),
            subtitle: "配置 MCP、CLI Skill 与会话 Hooks".into(),
            group: "快速操作",
            action: PaletteAction::SwitchView(ActiveView::Connect),
        },
        PaletteItem {
            label: "带到其他 Agent 继续".into(),
            subtitle: "原生会话迁移或生成精选续聊交接稿".into(),
            group: "快速操作",
            action: PaletteAction::OpenTransfer,
        },
        PaletteItem {
            label: "打开项目记忆与接力台".into(),
            subtitle: "查看自动装载预览与跨 Agent 动态".into(),
            group: "快速操作",
            action: PaletteAction::OpenProjectTab(ProjectTab::Handoff),
        },
        PaletteItem {
            label: "处理待审提议与冲突".into(),
            subtitle: "裁决冲突、复核过期记忆与新提议".into(),
            group: "快速操作",
            action: PaletteAction::OpenProjectTab(ProjectTab::Review),
        },
        PaletteItem {
            label: "立即增量同步全部本地来源".into(),
            subtitle: "重新扫描本地历史（幂等无重复）".into(),
            group: "快速操作",
            action: PaletteAction::RunSync,
        },
        PaletteItem {
            label: "打开开发者透视（高级）".into(),
            subtitle: "三层存储指标、只读 SQL 控制台与 MCP 日志".into(),
            group: "快速操作",
            action: PaletteAction::OpenDevInspector,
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

pub fn format_sql_meta(res: &SqlQueryResult) -> String {
    if res.truncated {
        format!(
            "返回 {} 行（已按上限截断，最多 1000 行）· {}ms",
            res.row_count, res.elapsed_ms
        )
    } else {
        format!("返回 {} 行 · {}ms", res.row_count, res.elapsed_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_error_is_human_friendly() {
        let msg = humanize_sql_error("QueryRejected: forbidden SQL keyword: DELETE");
        assert!(msg.contains("已拦截写操作"));
        assert!(!msg.contains("SQLRejected"));
        assert!(!msg.contains("QueryRejected"));
    }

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
        };
        let items = build_palette_items("bigram", &[s]);
        assert_eq!(items.len(), 1);
        assert!(matches!(items[0].action, PaletteAction::OpenSession(_)));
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
}
