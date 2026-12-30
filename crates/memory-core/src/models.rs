use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Claude,
    Codex,
    Dsh,
    Opencode,
    Antigravity,
    Zcode,
    Cursor,
    GeminiCli,
    Workbuddy,
    Hermes,
    Pi,
    Omp,
    QwenWork,
    TraeCn,
    GrokBot,
    Generic,
    Manual,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::Claude => "claude",
            SourceKind::Codex => "codex",
            SourceKind::Dsh => "dsh",
            SourceKind::Opencode => "opencode",
            SourceKind::Antigravity => "antigravity",
            SourceKind::Zcode => "zcode",
            SourceKind::Cursor => "cursor",
            SourceKind::GeminiCli => "gemini_cli",
            SourceKind::Workbuddy => "workbuddy",
            SourceKind::Hermes => "hermes",
            SourceKind::Pi => "pi",
            SourceKind::Omp => "omp",
            SourceKind::QwenWork => "qwen_work",
            SourceKind::TraeCn => "trae_cn",
            SourceKind::GrokBot => "grok_bot",
            SourceKind::Generic => "generic",
            SourceKind::Manual => "manual",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            SourceKind::Claude => "Claude Code",
            SourceKind::Codex => "Codex CLI",
            SourceKind::Dsh => "DSH",
            SourceKind::Opencode => "OpenCode",
            SourceKind::Antigravity => "Antigravity",
            SourceKind::Zcode => "ZCode",
            SourceKind::Cursor => "Cursor",
            SourceKind::GeminiCli => "Gemini CLI",
            SourceKind::Workbuddy => "WorkBuddy",
            SourceKind::Hermes => "Hermes",
            SourceKind::Pi => "Pi CLI",
            SourceKind::Omp => "oh-my-pi",
            SourceKind::QwenWork => "千问办公",
            SourceKind::TraeCn => "Trae CN",
            SourceKind::GrokBot => "Grok Bot",
            SourceKind::Generic => "Generic",
            SourceKind::Manual => "Manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" | "claudecode" => Some(Self::Claude),
            "codex" | "codex-cli" | "codex_cli" => Some(Self::Codex),
            "dsh" | "deepseek_harness" | "deepseek-harness" => Some(Self::Dsh),
            "opencode" | "open-code" | "open_code" => Some(Self::Opencode),
            "antigravity" | "agy" | "orca" => Some(Self::Antigravity),
            "zcode" => Some(Self::Zcode),
            "cursor" => Some(Self::Cursor),
            "gemini_cli" | "gemini-cli" | "geminicli" => Some(Self::GeminiCli),
            "workbuddy" | "work-buddy" | "work_buddy" => Some(Self::Workbuddy),
            "hermes" => Some(Self::Hermes),
            "pi" | "pi-cli" | "pi_cli" => Some(Self::Pi),
            "omp" | "oh-my-pi" | "oh_my_pi" => Some(Self::Omp),
            "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => Some(Self::QwenWork),
            "trae_cn" | "trae-cn" | "trae" | "traecn" => Some(Self::TraeCn),
            "grok_bot" | "grok-bot" | "grokbot" => Some(Self::GrokBot),
            "generic" | "import" => Some(Self::Generic),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    pub fn all_builtin() -> &'static [SourceKind] {
        &[
            SourceKind::Claude,
            SourceKind::Codex,
            SourceKind::Dsh,
            SourceKind::Opencode,
            SourceKind::Antigravity,
            SourceKind::Zcode,
            SourceKind::Cursor,
            SourceKind::GeminiCli,
            SourceKind::Workbuddy,
            SourceKind::Hermes,
            SourceKind::Pi,
            SourceKind::Omp,
            SourceKind::QwenWork,
            SourceKind::TraeCn,
            SourceKind::GrokBot,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewEvent {
    pub event_uid: String,
    pub source: String,
    pub session_id: String,
    pub project: String,
    pub project_path: String,
    pub title: String,
    pub role: String,
    pub content: String,
    pub raw_tool_summary: String,
    pub ts: String,
    pub ts_epoch: i64,
    pub origin_path: String,
    pub meta_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRecord {
    pub id: i64,
    pub event_uid: String,
    pub source: String,
    pub session_id: String,
    pub project: String,
    pub project_path: String,
    pub title: String,
    pub role: String,
    pub content: String,
    pub raw_tool_summary: String,
    pub ts: String,
    pub ts_epoch: i64,
    pub meta_json: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionRecord {
    pub session_id: String,
    pub source: String,
    pub project: String,
    pub project_path: String,
    pub title: String,
    pub summary: String,
    pub first_ts: String,
    pub last_ts: String,
    pub last_ts_epoch: i64,
    pub turn_count: i64,
    pub event_count: i64,
    pub is_starred: bool,
    pub is_private: bool,
    pub origin_path: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_subagent: bool,
    #[serde(default)]
    pub parent_session_id: String,
    #[serde(default)]
    pub handoff_state: String,
    #[serde(default)]
    pub has_human_turns: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDetail {
    pub session: SessionRecord,
    pub events: Vec<EventRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionFilter {
    pub source: Option<String>,
    pub project: Option<String>,
    pub starred_only: bool,
    pub include_private: bool,
    pub query: Option<String>,
    pub since_epoch: Option<i64>,
    pub until_epoch: Option<i64>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    #[serde(default)]
    pub include_subagents: bool,
    #[serde(default)]
    pub handoff_first: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub source: Option<String>,
    pub project: Option<String>,
    pub role: Option<String>,
    pub since_epoch: Option<i64>,
    pub until_epoch: Option<i64>,
    pub include_private: bool,
    pub limit: Option<usize>,
    #[serde(default)]
    pub sort_by_time: bool,
    /// Maximum hits returned per session (None or Some(0) = unlimited).
    #[serde(default)]
    pub per_session: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub event_id: i64,
    pub event_uid: String,
    pub session_id: String,
    pub source: String,
    pub project: String,
    pub project_path: String,
    pub title: String,
    pub role: String,
    pub snippet: String,
    pub content: String,
    pub ts: String,
    pub ts_epoch: i64,
    pub score: f64,
    pub is_starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatermarkRecord {
    pub source_key: String,
    pub source: String,
    pub path: String,
    pub mtime: i64,
    pub size: i64,
    pub byte_offset: i64,
    pub last_rowid: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryScope {
    Project,
    Global,
}

impl MemoryScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            MemoryScope::Project => "project",
            MemoryScope::Global => "global",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "global" => Self::Global,
            _ => Self::Project,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryTier {
    L0,
    L1,
}

impl MemoryTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            MemoryTier::L0 => "l0",
            MemoryTier::L1 => "l1",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "l0" => Self::L0,
            _ => Self::L1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryStatus {
    Active,
    Pending,
    Conflict,
    Stale,
    Archived,
}

impl MemoryStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            MemoryStatus::Active => "active",
            MemoryStatus::Pending => "pending",
            MemoryStatus::Conflict => "conflict",
            MemoryStatus::Stale => "stale",
            MemoryStatus::Archived => "archived",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "active" => Self::Active,
            "pending" => Self::Pending,
            "conflict" => Self::Conflict,
            "stale" => Self::Stale,
            "archived" => Self::Archived,
            _ => Self::Pending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolution {
    KeepExisting,
    Replace,
    Merge,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemoryAnchor {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorVerdict {
    Unanchored,
    Verified,
    Suppressed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: String,
    pub scope: String,
    pub project: String,
    pub tier: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub status: String,
    pub conflict_with_id: Option<String>,
    pub auto_load: bool,
    pub source_session_id: Option<String>,
    pub source_event_id: Option<i64>,
    pub source_agent: Option<String>,
    pub token_estimate: i64,
    pub created_at: String,
    pub updated_at: String,
    pub invalidated_at: Option<String>,
    #[serde(default)]
    pub anchors: Vec<MemoryAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemoryInput {
    pub id: Option<String>,
    pub scope: String,
    pub project: String,
    pub tier: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub status: Option<String>,
    pub auto_load: bool,
    pub source_session_id: Option<String>,
    pub source_event_id: Option<i64>,
    pub source_agent: Option<String>,
    #[serde(default)]
    pub anchors: Vec<MemoryAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffRecord {
    pub id: String,
    pub project: String,
    pub title: String,
    pub mode: String,
    pub target_agent: String,
    pub source_session_ids: Vec<String>,
    pub selected_memory_ids: Vec<String>,
    pub content_md: String,
    pub resume_command: String,
    pub backup_path: Option<String>,
    pub is_active_next: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffDraftRequest {
    pub project: String,
    pub title: Option<String>,
    pub target_agent: String,
    pub session_ids: Vec<String>,
    pub event_ids: Vec<i64>,
    pub memory_ids: Vec<String>,
    pub next_steps: Option<String>,
    pub include_open_questions: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffDraft {
    pub project: String,
    pub title: String,
    pub target_agent: String,
    pub source_session_ids: Vec<String>,
    pub selected_memory_ids: Vec<String>,
    pub content_md: String,
    pub redacted_count: usize,
    pub token_estimate: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveHandoffRequest {
    pub draft: HandoffDraft,
    pub set_active_next: bool,
    pub write_repo_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColdCardIndexItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub token_estimate: i64,
    #[serde(default)]
    pub anchors: Vec<MemoryAnchor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarMemoryHint {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectContext {
    pub project: String,
    pub global_preferences: Vec<MemoryRecord>,
    pub l0_summary: Option<MemoryRecord>,
    pub active_handoff: Option<HandoffRecord>,
    pub l1_cards: Vec<MemoryRecord>,
    pub pending_count: usize,
    pub conflict_count: usize,
    pub budget_tokens: usize,
    pub total_tokens: usize,
    pub truncated_cards: usize,
    #[serde(default)]
    pub cold_cards_count: usize,
    #[serde(default)]
    pub budget_truncated_cards: usize,
    #[serde(default)]
    pub cold_card_titles: Vec<ColdCardIndexItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisteredSourceRecord {
    pub id: String,
    pub name: String,
    pub path: String,
    pub format: String,
    pub enabled: bool,
    pub last_synced_at: Option<String>,
    pub event_count: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTraceRecord {
    pub id: i64,
    pub tool_name: String,
    pub project: Option<String>,
    pub args_json: String,
    pub result_summary: String,
    pub duration_ms: i64,
    pub is_error: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub project: String,
    pub project_path: String,
    pub session_count: i64,
    pub event_count: i64,
    pub memory_count: i64,
    pub pending_count: i64,
    pub conflict_count: i64,
    pub last_ts: String,
    pub last_ts_epoch: i64,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceStats {
    pub source: String,
    pub display_name: String,
    pub session_count: i64,
    pub event_count: i64,
    pub last_ts: String,
    pub last_ts_epoch: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewStats {
    pub total_sessions: i64,
    pub total_events: i64,
    pub total_projects: i64,
    pub total_memories: i64,
    pub pending_memories: i64,
    pub conflict_memories: i64,
    pub total_handoffs: i64,
    pub private_sessions: i64,
    pub db_size_bytes: u64,
    pub last_sync_at: Option<String>,
    pub sources: Vec<SourceStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnSchema {
    pub cid: i64,
    pub name: String,
    pub col_type: String,
    pub not_null: bool,
    pub pk: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableSchema {
    pub name: String,
    pub table_type: String,
    pub columns: Vec<ColumnSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqlQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub row_count: usize,
    pub row_limit: usize,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdapterSyncStats {
    pub source: String,
    pub files_scanned: usize,
    pub files_skipped: usize,
    pub events_inserted: usize,
    pub events_ignored: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncReport {
    pub paused: bool,
    pub total_inserted: usize,
    pub total_ignored: usize,
    pub duration_ms: u64,
    pub adapters: Vec<AdapterSyncStats>,
    pub finished_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MigrationSupport {
    Native,
    Experimental,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationRequest {
    pub session_id: String,
    pub target_agent: String,
    pub selected_event_ids: Option<Vec<i64>>,
    pub force_new: bool,
    pub allow_experimental: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationResult {
    pub handoff_id: String,
    pub source_session_id: String,
    pub target_agent: String,
    pub target_session_id: String,
    pub target_path: String,
    pub resume_command: String,
    pub backup_path: Option<String>,
    pub support: MigrationSupport,
    pub reused: bool,
    pub events_written: usize,
    pub secrets_redacted: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectScope {
    FullArchive,
    ProjectScoped,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConnectStatus {
    pub agent: String,
    pub display_name: String,
    pub detected: bool,
    pub config_path: String,
    pub config_exists: bool,
    #[serde(default = "default_true")]
    pub mcp_supported: bool,
    pub mcp_configured: bool,
    pub configured_scope: Option<String>,
    #[serde(default)]
    pub mcp_binary_path: Option<String>,
    #[serde(default = "default_true")]
    pub mcp_binary_valid: bool,
    #[serde(default = "default_true")]
    pub skill_supported: bool,
    pub hook_supported: bool,
    pub hook_enabled: bool,
    #[serde(default)]
    pub hook_binary_path: Option<String>,
    #[serde(default = "default_true")]
    pub hook_binary_valid: bool,
    #[serde(default)]
    pub hook_prereq_warning: Option<String>,
    #[serde(default)]
    pub prompt_recall_enabled: bool,
    pub skill_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigPatchPreview {
    pub agent: String,
    pub config_path: String,
    pub scope: ConnectScope,
    pub project_dir: Option<String>,
    pub unified_diff: String,
    pub proposed_content: String,
    pub original_exists: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_patches: Vec<ConfigFilePatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigFilePatch {
    pub config_path: String,
    pub unified_diff: String,
    pub proposed_content: String,
    pub original_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigApplyResult {
    pub agent: String,
    pub config_path: String,
    pub backup_path: Option<String>,
    pub bytes_written: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookStatus {
    pub agent: String,
    pub display_name: String,
    pub supported: bool,
    pub config_path: String,
    pub installed: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpPingResult {
    pub ok: bool,
    pub server_name: Option<String>,
    pub server_version: Option<String>,
    pub latency_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkdownSyncReport {
    pub repo_dir: String,
    pub files_written: Vec<String>,
    pub backups_created: Vec<String>,
    pub card_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DistillReport {
    pub project: String,
    pub brief_created: bool,
    pub brief_updated: bool,
    pub candidates_created: usize,
    pub candidates_skipped: usize,
    pub sessions_scanned: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewCacheEvent {
    pub tier: String,
    pub channel: String,
    pub agent: String,
    pub project: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub session_title: String,
    #[serde(default)]
    pub operation: String,
    pub action: String,
    pub hit: bool,
    pub items_returned: i64,
    pub tokens_served: i64,
    pub latency_ms: i64,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheEventRecord {
    pub id: i64,
    pub tier: String,
    pub channel: String,
    pub agent: String,
    pub project: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub session_title: String,
    #[serde(default)]
    pub operation: String,
    pub action: String,
    pub hit: bool,
    pub items_returned: i64,
    pub tokens_served: i64,
    pub latency_ms: i64,
    pub detail: String,
    pub created_at: String,
    pub created_epoch: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TierHitStats {
    pub tier: String,
    pub calls_7d: i64,
    pub hits_7d: i64,
    pub calls_total: i64,
    pub hits_total: i64,
    pub tokens_served_7d: i64,
    pub last_hit_at: Option<String>,
    pub last_hit_epoch: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentCacheUsage {
    pub agent: String,
    pub calls_7d: i64,
    pub hits_7d: i64,
    pub calls_total: i64,
    pub hits_total: i64,
    pub l0_hits_7d: i64,
    pub l1_hits_7d: i64,
    pub l2_hits_7d: i64,
    pub last_active_at: Option<String>,
    pub last_active_epoch: i64,
    pub channels: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DailyCachePoint {
    pub day: String,
    pub calls: i64,
    pub hits: i64,
    pub l0_hits: i64,
    pub l1_hits: i64,
    pub l2_hits: i64,
    pub tokens_served: i64,
    #[serde(default)]
    pub writes: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheFlowEdge {
    pub tier: String,
    pub agent: String,
    pub count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HourlyCacheBucket {
    pub hour_label: String,
    pub start_epoch: i64,
    pub end_epoch: i64,
    pub read_calls: i64,
    pub hits: i64,
    pub writes: i64,
    pub tokens_served: i64,
    pub top_tier: String,
    pub top_agent: String,
    pub latest_event_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheTelemetrySummary {
    pub total_calls_7d: i64,
    pub total_hits_7d: i64,
    pub total_calls_all: i64,
    pub total_hits_all: i64,
    #[serde(default)]
    pub total_writes_7d: i64,
    #[serde(default)]
    pub total_writes_all: i64,
    pub tokens_served_7d: i64,
    pub tiers: Vec<TierHitStats>,
    pub by_agent: Vec<AgentCacheUsage>,
    pub recent_events: Vec<CacheEventRecord>,
    #[serde(default)]
    pub daily_7d: Vec<DailyCachePoint>,
    #[serde(default)]
    pub tier_agent_flows: Vec<CacheFlowEdge>,
    #[serde(default)]
    pub hourly_24h: Vec<HourlyCacheBucket>,
}
