//! View models, async snapshot DTOs, and pure formatting/draft helpers with unit tests.

use std::collections::{BTreeMap, BTreeSet};

use memory_core::{
    AgentConnectStatus, AppConfig, ConfigPatchPreview, ConnectScope, EventRecord, HandoffRecord,
    McpTraceRecord, MemoryRecord, OverviewStats, ProjectSummary, RegisteredSourceRecord,
    SessionDetail, SessionRecord, SourceStats, SqlQueryResult, TableSchema,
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
    pub handoffs: Vec<HandoffRecord>,
    pub connect_agents: Vec<AgentConnectStatus>,
    pub registered_sources: Vec<RegisteredSourceRecord>,
    pub mcp_traces: Vec<McpTraceRecord>,
    pub schema_tables: Vec<TableSchema>,
    pub project_events: Vec<(SessionRecord, EventRecord)>,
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

pub fn parse_initial_view(s: &str) -> (ActiveView, Option<TransferMode>, Option<ProjectTab>, bool, bool) {
    match s.trim().to_ascii_lowercase().as_str() {
        "transfer" | "conv-transfer" => (ActiveView::Transfer, Some(TransferMode::Native), None, false, false),
        "transfer-draft" => (ActiveView::Transfer, Some(TransferMode::Draft), None, false, false),
        "project" | "project-context" => (ActiveView::Project, None, Some(ProjectTab::Context), false, false),
        "project-handoff" => (ActiveView::Project, None, Some(ProjectTab::Handoff), false, false),
        "project-review" => (ActiveView::Project, None, Some(ProjectTab::Review), false, false),
        "connect" | "connect-default" => (ActiveView::Connect, None, None, false, false),
        "settings" | "settings-default" => (ActiveView::Settings, None, None, false, false),
        "settings-dev" | "dev" => (ActiveView::Settings, None, None, true, false),
        "cmd" | "palette" => (ActiveView::Conversations, None, None, false, true),
        _ => (ActiveView::Conversations, None, None, false, false),
    }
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
        if !picked_ids.contains(&ev.id) {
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
}
