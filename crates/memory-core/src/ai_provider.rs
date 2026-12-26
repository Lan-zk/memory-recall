//! Built-in pure-Rust AI Model Provider & DBX-compatible configuration engine.
//!
//! Mirrors DBX's camelCase AI model schema (`AiProvider`, `AiApiStyle`, `AiAuthMethod`,
//! `AiReasoningLevel`, `AiModelListItem`, `AiConfig`, `AiConfigItem`), supports read-only
//! discovery and JSON import from local DBX installations, and provides a blocking pure-Rust
//! HTTP client (`reqwest` + `rustls-tls` + `socks`) for OpenAI Chat Completions, OpenAI
//! Responses, Anthropic Messages, and Gemini `generateContent` with retry/backoff and strict
//! credential redaction.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::config::resolve_user_home_dir;
use crate::error::{MemoryError, Result};

/// Default automatic retry count for transient HTTP/network failures.
pub const DEFAULT_MAX_RETRIES: u32 = 2;
/// Upper bound on automatic retries.
pub const MAX_MAX_RETRIES: u32 = 10;

const DEFAULT_LLM_TIMEOUT_SECS: u64 = 180;
const TEST_CONN_TIMEOUT_SECS: u64 = 15;
const LIST_MODELS_TIMEOUT_SECS: u64 = 30;
const MAX_ERROR_DETAIL_CHARS: usize = 500;
const MAX_TRANSPORT_ERROR_CAUSES: usize = 4;
const MAX_RETRY_AFTER_SECS: u64 = 15;
const MAX_PAGINATION_PAGES: usize = 10;

const DBX_CLI_ONLY_PROVIDERS: &[&str] = &[
    "codex-cli",
    "claude-code-cli",
    "pi-agent-cli",
    "opencode-cli",
    "opencode2-cli",
    "cursor-cli",
    "grok-cli",
    "codebuddy-cli",
    "qoder-cli",
];

/// Supported HTTP/API LLM providers (DBX-compatible wire identifiers).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum AiProvider {
    #[serde(alias = "anthropic")]
    Claude,
    #[serde(rename = "anthropic-compatible")]
    AnthropicCompatible,
    Openai,
    #[serde(rename = "openai-compatible")]
    OpenaiCompatible,
    Gemini,
    Deepseek,
    Kimi,
    Qwen,
    Zhipu,
    MiniMax,
    Ollama,
    Custom,
}

impl AiProvider {
    /// All built-in API providers in canonical display order.
    pub fn all() -> &'static [AiProvider] {
        &[
            AiProvider::Claude,
            AiProvider::Openai,
            AiProvider::Gemini,
            AiProvider::Deepseek,
            AiProvider::Kimi,
            AiProvider::Qwen,
            AiProvider::Zhipu,
            AiProvider::MiniMax,
            AiProvider::Ollama,
            AiProvider::AnthropicCompatible,
            AiProvider::OpenaiCompatible,
            AiProvider::Custom,
        ]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AiProvider::Claude => "claude",
            AiProvider::AnthropicCompatible => "anthropic-compatible",
            AiProvider::Openai => "openai",
            AiProvider::OpenaiCompatible => "openai-compatible",
            AiProvider::Gemini => "gemini",
            AiProvider::Deepseek => "deepseek",
            AiProvider::Kimi => "kimi",
            AiProvider::Qwen => "qwen",
            AiProvider::Zhipu => "zhipu",
            AiProvider::MiniMax => "minimax",
            AiProvider::Ollama => "ollama",
            AiProvider::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AiProvider::Claude => "Claude",
            AiProvider::AnthropicCompatible => "Anthropic Compatible",
            AiProvider::Openai => "OpenAI",
            AiProvider::OpenaiCompatible => "OpenAI Compatible",
            AiProvider::Gemini => "Gemini",
            AiProvider::Deepseek => "DeepSeek",
            AiProvider::Kimi => "Kimi",
            AiProvider::Qwen => "Qwen",
            AiProvider::Zhipu => "Zhipu",
            AiProvider::MiniMax => "MiniMax",
            AiProvider::Ollama => "Ollama",
            AiProvider::Custom => "Custom",
        }
    }

    /// Canonical DBX default endpoint for this provider (empty for custom/compatible gateways).
    pub fn default_endpoint(self) -> &'static str {
        match self {
            AiProvider::Claude => "https://api.anthropic.com/v1/messages",
            AiProvider::Openai => "https://api.openai.com/v1/chat/completions",
            AiProvider::Gemini => "https://generativelanguage.googleapis.com",
            AiProvider::Deepseek => "https://api.deepseek.com/v1",
            AiProvider::Kimi => "https://api.moonshot.cn/v1",
            AiProvider::Qwen => "https://dashscope.aliyuncs.com/compatible-mode/v1",
            AiProvider::Zhipu => "https://open.bigmodel.cn/api/paas/v4",
            AiProvider::MiniMax => "https://api.minimax.io/v1",
            AiProvider::Ollama => "http://localhost:11434/v1",
            AiProvider::AnthropicCompatible | AiProvider::OpenaiCompatible | AiProvider::Custom => "",
        }
    }

    /// Suggested default model ID for newly created profiles.
    pub fn default_model(self) -> &'static str {
        match self {
            AiProvider::Claude => "claude-sonnet-4-20250514",
            AiProvider::Openai => "gpt-4o-mini",
            AiProvider::Gemini => "gemini-2.5-flash",
            AiProvider::Deepseek => "deepseek-chat",
            AiProvider::Kimi => "moonshot-v1-8k",
            AiProvider::Qwen => "qwen-plus",
            AiProvider::Zhipu => "glm-4-plus",
            AiProvider::MiniMax => "MiniMax-M3.1-Flash",
            AiProvider::Ollama => "llama3.1",
            AiProvider::AnthropicCompatible | AiProvider::OpenaiCompatible | AiProvider::Custom => "",
        }
    }

    pub fn default_auth_method(self) -> AiAuthMethod {
        match self {
            AiProvider::Claude | AiProvider::Gemini => AiAuthMethod::ApiKey,
            _ => AiAuthMethod::Bearer,
        }
    }

    pub fn default_api_style(self) -> AiApiStyle {
        match self {
            AiProvider::Claude | AiProvider::AnthropicCompatible => AiApiStyle::AnthropicMessages,
            _ => AiApiStyle::Completions,
        }
    }

    /// Whether this hosted provider normally requires a non-empty API key.
    pub fn requires_api_key(self) -> bool {
        matches!(
            self,
            AiProvider::Claude
                | AiProvider::Openai
                | AiProvider::Gemini
                | AiProvider::Deepseek
                | AiProvider::Kimi
                | AiProvider::Qwen
                | AiProvider::Zhipu
                | AiProvider::MiniMax
        )
    }
}

/// Convenience helper returning the default endpoint URL for `provider`.
pub fn default_endpoint_for_provider(provider: AiProvider) -> &'static str {
    provider.default_endpoint()
}

/// Wire protocol family used for completion requests.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AiApiStyle {
    #[default]
    Completions,
    Responses,
    #[serde(rename = "anthropic-messages")]
    AnthropicMessages,
}

/// Authentication header strategy (primarily distinguishes `x-api-key` vs `Authorization: Bearer`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AiAuthMethod {
    #[default]
    ApiKey,
    Bearer,
}

/// Reasoning / effort level preference (DBX-compatible).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AiReasoningLevel {
    #[default]
    Default,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl AiReasoningLevel {
    pub fn as_effort_str(self) -> Option<&'static str> {
        match self {
            AiReasoningLevel::Default => None,
            AiReasoningLevel::Minimal => Some("minimal"),
            AiReasoningLevel::Low => Some("low"),
            AiReasoningLevel::Medium => Some("medium"),
            AiReasoningLevel::High => Some("high"),
            AiReasoningLevel::Xhigh => Some("xhigh"),
            AiReasoningLevel::Max => Some("max"),
        }
    }
}

/// Model entry returned by `/models` discovery or cached inside an `AiConfig`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiModelListItem {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, alias = "supported_effort_levels", skip_serializing_if = "Vec::is_empty")]
    pub supported_effort_levels: Vec<String>,
}

fn default_enable_thinking() -> bool {
    true
}

/// Provider connection & inference parameters (DBX-compatible camelCase JSON schema).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub provider: AiProvider,
    #[serde(default, alias = "api_key")]
    pub api_key: String,
    #[serde(default, alias = "auth_method")]
    pub auth_method: AiAuthMethod,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub models: Vec<AiModelListItem>,
    #[serde(default, alias = "api_style")]
    pub api_style: AiApiStyle,
    /// Additional HTTP headers attached to API requests. Values may hold gateway
    /// credentials and are never exposed in Debug output or error diagnostics.
    #[serde(default, alias = "custom_headers")]
    pub custom_headers: HashMap<String, String>,
    #[serde(default, alias = "proxy_enabled")]
    pub proxy_enabled: bool,
    #[serde(default, alias = "proxy_url")]
    pub proxy_url: String,
    #[serde(default, alias = "skip_tls_verify")]
    pub skip_tls_verify: bool,
    #[serde(default = "default_enable_thinking", alias = "enable_thinking")]
    pub enable_thinking: bool,
    #[serde(default, alias = "reasoning_level")]
    pub reasoning_level: AiReasoningLevel,
    #[serde(default, alias = "max_output_tokens", skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    #[serde(default, alias = "context_window", skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u32>,
    #[serde(default, alias = "max_retries", skip_serializing_if = "Option::is_none")]
    pub max_retries: Option<u32>,
}

impl fmt::Debug for AiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let masked_headers: Vec<&str> = self.custom_headers.keys().map(String::as_str).collect();
        f.debug_struct("AiConfig")
            .field("provider", &self.provider)
            .field("api_key", &mask_api_key(&self.api_key))
            .field("auth_method", &self.auth_method)
            .field("endpoint", &redact_url_query(&self.endpoint))
            .field("model", &self.model)
            .field("models_count", &self.models.len())
            .field("api_style", &self.api_style)
            .field("custom_header_keys", &masked_headers)
            .field("proxy_enabled", &self.proxy_enabled)
            .field("proxy_url", &redact_url_query(&self.proxy_url))
            .field("skip_tls_verify", &self.skip_tls_verify)
            .field("enable_thinking", &self.enable_thinking)
            .field("reasoning_level", &self.reasoning_level)
            .field("max_output_tokens", &self.max_output_tokens)
            .field("context_window", &self.context_window)
            .field("max_retries", &self.max_retries)
            .finish()
    }
}

impl AiConfig {
    /// Construct a new configuration seeded with provider defaults.
    pub fn from_provider(provider: AiProvider) -> Self {
        Self {
            provider,
            api_key: String::new(),
            auth_method: provider.default_auth_method(),
            endpoint: provider.default_endpoint().to_string(),
            model: provider.default_model().to_string(),
            models: Vec::new(),
            api_style: provider.default_api_style(),
            custom_headers: HashMap::new(),
            proxy_enabled: false,
            proxy_url: String::new(),
            skip_tls_verify: false,
            enable_thinking: true,
            reasoning_level: AiReasoningLevel::Default,
            max_output_tokens: None,
            context_window: None,
            max_retries: None,
        }
    }

    /// Return the configured endpoint or fall back to the provider's canonical default.
    pub fn effective_endpoint(&self) -> String {
        let trimmed = self.endpoint.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            self.provider.default_endpoint().to_string()
        }
    }

    /// Whether this profile has enough configuration (endpoint, model, and required API key)
    /// to execute a built-in LLM request.
    pub fn is_ready(&self) -> bool {
        if self.effective_endpoint().trim().is_empty() {
            return false;
        }
        if self.model.trim().is_empty() {
            return false;
        }
        if self.provider.requires_api_key() && self.api_key.trim().is_empty() {
            return false;
        }
        true
    }
}

/// Named AI model profile stored in `AppConfig.ai_configs` (DBX-compatible camelCase schema).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigItem {
    pub id: String,
    pub name: String,
    #[serde(default, alias = "is_default")]
    pub is_default: bool,
    #[serde(flatten)]
    pub config: AiConfig,
}

impl AiConfigItem {
    pub fn new_id() -> String {
        Uuid::new_v4().to_string()
    }

    pub fn from_provider(name: impl Into<String>, provider: AiProvider) -> Self {
        Self {
            id: Self::new_id(),
            name: name.into(),
            is_default: false,
            config: AiConfig::from_provider(provider),
        }
    }
}

/// Outcome of discovering and importing AI profiles from local DBX storage.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DbxImportReport {
    pub searched_paths: Vec<PathBuf>,
    pub discovered_sources: Vec<PathBuf>,
    pub imported: Vec<AiConfigItem>,
    pub skipped_cli_count: usize,
    pub deduplicated_count: usize,
    pub needs_api_key_count: usize,
    pub warnings: Vec<String>,
}

/// Result of a lightweight connectivity probe against a configured AI provider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiConnectionTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
    pub model_used: String,
}

/// Result of a single non-streaming built-in LLM completion call.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuiltinLlmResponse {
    pub text: String,
    pub model_used: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub latency_ms: u64,
    pub finish_reason: Option<String>,
}

// ---------------------------------------------------------------------------
// Secret masking & error redaction
// ---------------------------------------------------------------------------

/// Mask an API key for safe display in UI and logs (never returns raw key).
pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let len = chars.len();
    if len <= 6 {
        "****".to_string()
    } else if len <= 12 {
        let prefix: String = chars[..2].iter().collect();
        let suffix: String = chars[len - 2..].iter().collect();
        format!("{prefix}****{suffix}")
    } else {
        let prefix: String = chars[..4].iter().collect();
        let suffix: String = chars[len - 4..].iter().collect();
        format!("{prefix}****{suffix}")
    }
}

fn is_credential_header(name: &str) -> bool {
    name.trim()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| {
            part.eq_ignore_ascii_case("authorization")
                || part.eq_ignore_ascii_case("auth")
                || part.eq_ignore_ascii_case("token")
                || part.eq_ignore_ascii_case("secret")
                || part.eq_ignore_ascii_case("credential")
                || part.eq_ignore_ascii_case("key")
        })
}

fn push_secret(secrets: &mut Vec<String>, value: &str, min_chars: usize) {
    let trimmed = value.trim();
    if !trimmed.is_empty()
        && trimmed.chars().count() >= min_chars
        && !secrets.iter().any(|s| s == trimmed)
    {
        secrets.push(trimmed.to_string());
    }
}

/// Collect all credential-bearing values from `cfg` so they can be scrubbed from errors.
fn collect_sensitive_values(cfg: &AiConfig) -> Vec<String> {
    let mut secrets = Vec::new();
    push_secret(&mut secrets, &cfg.api_key, 3);
    for (name, value) in &cfg.custom_headers {
        let min_len = if is_credential_header(name) { 2 } else { 3 };
        push_secret(&mut secrets, value, min_len);
        if name.trim().eq_ignore_ascii_case("authorization") {
            if let Some((_, bare)) = value.trim().split_once(char::is_whitespace) {
                push_secret(&mut secrets, bare, 2);
            }
        }
    }
    if let Ok(url) = reqwest::Url::parse(&normalize_proxy_url(&cfg.proxy_url)) {
        if let Some(pass) = url.password() {
            push_secret(&mut secrets, pass, 2);
        }
        if !url.username().is_empty() {
            push_secret(&mut secrets, url.username(), 3);
        }
    }
    secrets.sort_by(|a, b| b.len().cmp(&a.len()));
    secrets
}

/// Scrub every `api_key`, `custom_headers` value, proxy password, and URL userinfo/query
/// from a diagnostic string before it can reach callers, logs, or UI.
pub fn redact_ai_error(message: &str, cfg: &AiConfig) -> String {
    let secrets = collect_sensitive_values(cfg);
    redact_with_secret_list(message, &secrets)
}

fn redact_with_secret_list(message: &str, secrets: &[String]) -> String {
    let mut out = message.to_string();
    for secret in secrets {
        if !secret.is_empty() && out.contains(secret.as_str()) {
            out = out.replace(secret.as_str(), "***");
        }
    }
    redact_url_query(&out)
}

fn redact_url_query(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(offset) = url_start_offset(rest) {
        let (head, tail) = rest.split_at(offset);
        output.push_str(head);
        let end = url_token_end(tail);
        let (url, remainder) = tail.split_at(end);
        push_redacted_url(&mut output, url);
        rest = remainder;
    }
    output.push_str(rest);
    output
}

fn url_start_offset(value: &str) -> Option<usize> {
    let lowered = value.to_ascii_lowercase();
    match (lowered.find("http://"), lowered.find("https://")) {
        (Some(http), Some(https)) => Some(http.min(https)),
        (Some(off), None) | (None, Some(off)) => Some(off),
        (None, None) => None,
    }
}

fn url_token_end(value: &str) -> usize {
    value
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ',' | ';' | '>'))
        .map_or(value.len(), |(idx, _)| idx)
}

fn push_redacted_url(output: &mut String, url: &str) {
    let authority_start = url.find("://").map_or(0, |idx| idx + 3);
    let authority_end = url[authority_start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |off| authority_start + off);
    let authority = &url[authority_start..authority_end];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let tail_end = url[authority_end..]
        .find(['?', '#'])
        .map_or(url.len(), |off| authority_end + off);
    output.push_str(&url[..authority_start]);
    output.push_str(host);
    output.push_str(&url[authority_end..tail_end]);
}

fn truncate_diagnostic(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let head: String = trimmed.chars().take(keep).collect();
    format!("{head}…")
}

// ---------------------------------------------------------------------------
// DBX JSON & local storage import
// ---------------------------------------------------------------------------

fn is_cli_only_provider_str(provider: &str) -> bool {
    let norm = provider.trim().to_ascii_lowercase();
    DBX_CLI_ONLY_PROVIDERS.contains(&norm.as_str())
}

/// Parse DBX-exported or pasted AI config JSON.
///
/// Accepts:
/// - a single `AiConfigItem` (or raw `AiConfig`) object
/// - a JSON array `Vec<AiConfigItem>`
/// - wrapper objects `{ "configs": [...] }`, `{ "aiConfigs": [...] }`, `{ "ai_configs": [...] }`, or `{ "config": { ... } }`
///
/// CLI-only DBX providers (`codex-cli`, `claude-code-cli`, `pi-agent-cli`, `opencode-cli`,
/// `cursor-cli`, `grok-cli`, `codebuddy-cli`, `qoder-cli`) are filtered out cleanly.
pub fn parse_dbx_ai_configs_json(raw: &str) -> Result<Vec<AiConfigItem>> {
    let (items, _skipped_cli) = parse_dbx_ai_configs_json_with_stats(raw)?;
    Ok(items)
}

fn parse_dbx_ai_configs_json_with_stats(raw: &str) -> Result<(Vec<AiConfigItem>, usize)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MemoryError::InvalidInput("empty AI config JSON".into()));
    }
    let value: Value = serde_json::from_str(trimmed)
        .map_err(|e| MemoryError::InvalidInput(format!("invalid AI config JSON: {e}")))?;

    let entries: Vec<&Value> = match &value {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(map) => {
            if let Some(arr) = map
                .get("configs")
                .or_else(|| map.get("aiConfigs"))
                .or_else(|| map.get("ai_configs"))
                .and_then(Value::as_array)
            {
                arr.iter().collect()
            } else if let Some(single) = map.get("config").filter(|v| v.is_object()) {
                vec![single]
            } else if map.contains_key("provider") {
                vec![&value]
            } else {
                return Err(MemoryError::InvalidInput(
                    "unrecognized AI config JSON structure (expected object with `provider`, array, or `{configs|aiConfigs}`)".into(),
                ));
            }
        }
        _ => {
            return Err(MemoryError::InvalidInput(
                "AI config JSON must be an object or array".into(),
            ));
        }
    };

    let mut out = Vec::new();
    let mut skipped_cli = 0usize;
    for entry in entries {
        match parse_single_dbx_entry(entry)? {
            ParsedDbxEntry::Api(item) => out.push(item),
            ParsedDbxEntry::CliSkipped => skipped_cli += 1,
        }
    }
    Ok((out, skipped_cli))
}

enum ParsedDbxEntry {
    Api(AiConfigItem),
    CliSkipped,
}

fn parse_single_dbx_entry(entry: &Value) -> Result<ParsedDbxEntry> {
    let Some(obj) = entry.as_object() else {
        return Err(MemoryError::InvalidInput(
            "each AI config entry must be a JSON object".into(),
        ));
    };

    let Some(provider_str) = obj.get("provider").and_then(Value::as_str) else {
        return Err(MemoryError::InvalidInput(
            "AI config entry is missing `provider`".into(),
        ));
    };

    if is_cli_only_provider_str(provider_str) {
        return Ok(ParsedDbxEntry::CliSkipped);
    }

    let mut config: AiConfig = serde_json::from_value(entry.clone())
        .map_err(|e| MemoryError::InvalidInput(format!("invalid AI config entry: {e}")))?;

    if config.endpoint.trim().is_empty() {
        let def = config.provider.default_endpoint();
        if !def.is_empty() {
            config.endpoint = def.to_string();
        }
    }

    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(AiConfigItem::new_id);

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if config.model.trim().is_empty() {
                config.provider.label().to_string()
            } else {
                format!("{} ({})", config.provider.label(), config.model.trim())
            }
        });

    let is_default = obj
        .get("isDefault")
        .or_else(|| obj.get("is_default"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Ok(ParsedDbxEntry::Api(AiConfigItem {
        id,
        name,
        is_default,
        config,
    }))
}

/// Deduplication key `(provider, normalized_endpoint, normalized_model)`.
pub(crate) fn ai_config_dedup_key(cfg: &AiConfig) -> (AiProvider, String, String) {
    let ep = cfg
        .effective_endpoint()
        .trim()
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let model = cfg.model.trim().to_ascii_lowercase();
    (cfg.provider, ep, model)
}

/// Merge `incoming` profiles into `existing`, deduplicating by `(provider, endpoint, model)`.
///
/// If a duplicate exists whose stored `api_key` is empty while the incoming entry has a
/// non-empty `api_key`, the existing entry's credentials are upgraded in place.
/// Returns the number of newly added profiles.
pub fn merge_ai_configs(existing: &mut Vec<AiConfigItem>, incoming: Vec<AiConfigItem>) -> usize {
    let mut index_by_key: HashMap<(AiProvider, String, String), usize> = HashMap::new();
    for (idx, item) in existing.iter().enumerate() {
        index_by_key.insert(ai_config_dedup_key(&item.config), idx);
    }
    let has_default = existing.iter().any(|c| c.is_default);
    let mut added = 0usize;

    for mut item in incoming {
        let key = ai_config_dedup_key(&item.config);
        if let Some(&idx) = index_by_key.get(&key) {
            if existing[idx].config.api_key.trim().is_empty()
                && !item.config.api_key.trim().is_empty()
            {
                existing[idx].config.api_key = item.config.api_key;
            }
            if existing[idx].config.custom_headers.is_empty()
                && !item.config.custom_headers.is_empty()
            {
                existing[idx].config.custom_headers = item.config.custom_headers;
            }
            continue;
        }
        if has_default || existing.iter().any(|c| c.is_default) {
            item.is_default = false;
        }
        if existing.iter().any(|c| c.id == item.id) {
            item.id = AiConfigItem::new_id();
        }
        index_by_key.insert(key, existing.len());
        existing.push(item);
        added += 1;
    }
    added
}

// ---------------------------------------------------------------------------
// External read-only importers: Magpie (`providers.json`) and cc-switch (SQLite).
// ---------------------------------------------------------------------------

/// One external provider entry that could not be imported (never contains secrets).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExternalAiImportSkipped {
    pub source: String,
    pub name: String,
    pub reason: String,
}

/// Preview of AI profiles discovered in an external tool's local configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExternalAiImportReport {
    pub source: String,
    pub configs: Vec<AiConfigItem>,
    /// Candidate model ids per generated `AiConfigItem.id`.
    pub available_models: std::collections::BTreeMap<String, Vec<String>>,
    pub skipped: Vec<ExternalAiImportSkipped>,
    pub found_path: Option<String>,
}

fn ext_trim_str(v: Option<&Value>) -> String {
    v.and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn push_unique_model(out: &mut Vec<String>, model: &str) {
    let m = model.trim();
    if !m.is_empty() && !out.iter().any(|x| x == m) {
        out.push(m.to_string());
    }
}

fn skip_entry(report: &mut ExternalAiImportReport, name: &str, reason: &str) {
    report.skipped.push(ExternalAiImportSkipped {
        source: report.source.clone(),
        name: name.to_string(),
        reason: reason.to_string(),
    });
}

fn finalize_external_item(
    report: &mut ExternalAiImportReport,
    name: String,
    mut cfg: AiConfig,
    candidates: Vec<String>,
) {
    if cfg.model.trim().is_empty() {
        if let Some(first) = candidates.first() {
            cfg.model = first.clone();
        } else {
            cfg.model = cfg.provider.default_model().to_string();
        }
    }
    cfg.models = candidates
        .iter()
        .map(|m| AiModelListItem {
            name: m.clone(),
            label: None,
            supported_effort_levels: Vec::new(),
        })
        .collect();
    let item = AiConfigItem {
        id: AiConfigItem::new_id(),
        name,
        is_default: false,
        config: cfg,
    };
    report.available_models.insert(item.id.clone(), candidates);
    report.configs.push(item);
}

fn magpie_chat_provider(preset: &str) -> AiProvider {
    match preset {
        "openai" => AiProvider::Openai,
        "deepseek" => AiProvider::Deepseek,
        "kimi" | "moonshot" => AiProvider::Kimi,
        "qwen" | "dashscope" | "tongyi" => AiProvider::Qwen,
        "zhipu" | "glm" | "bigmodel" => AiProvider::Zhipu,
        "minimax" => AiProvider::MiniMax,
        "ollama" => AiProvider::Ollama,
        _ => AiProvider::OpenaiCompatible,
    }
}

/// Parse Magpie's on-disk `providers.json` (`{ "providers": [...] }`) into an import preview.
/// Pure: no filesystem access, and secrets never appear in `skipped` or errors.
pub fn parse_magpie_providers_json(raw: &str) -> Result<ExternalAiImportReport> {
    let root: Value = serde_json::from_str(raw)
        .map_err(|e| MemoryError::InvalidInput(format!("invalid Magpie providers.json: {e}")))?;
    let entries: &[Value] = match &root {
        Value::Array(a) => a.as_slice(),
        Value::Object(o) => o
            .get("providers")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| {
                MemoryError::InvalidInput("Magpie providers.json has no `providers` array".into())
            })?,
        _ => {
            return Err(MemoryError::InvalidInput(
                "Magpie providers.json must be an object or array".into(),
            ))
        }
    };

    let mut report = ExternalAiImportReport {
        source: "magpie".to_string(),
        ..Default::default()
    };

    for entry in entries {
        let id = ext_trim_str(entry.get("id"));
        let preset = ext_trim_str(entry.get("preset")).to_ascii_lowercase();
        let mut name = ext_trim_str(entry.get("name"));
        if name.is_empty() {
            name = if !id.is_empty() { id.clone() } else { preset.clone() };
        }
        if name.is_empty() {
            name = "Magpie provider".to_string();
        }

        let mut api_key = ext_trim_str(entry.get("key"));
        if api_key.is_empty() {
            if let Some(keys) = entry.get("keys").and_then(Value::as_array) {
                for k in keys {
                    let off = k.get("off").and_then(Value::as_bool).unwrap_or(false);
                    let key = ext_trim_str(k.get("key"));
                    if !off && !key.is_empty() {
                        api_key = key;
                        break;
                    }
                }
            }
        }

        let delisted: Vec<String> = entry
            .get("delisted")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|v| ext_trim_str(Some(v))).collect())
            .unwrap_or_default();
        let mut candidates: Vec<String> = Vec::new();
        let mut gather = |v: &Value| {
            if let Some(s) = v.as_str() {
                if !delisted.iter().any(|d| d == s.trim()) {
                    push_unique_model(&mut candidates, s);
                }
            }
        };
        if let Some(models) = entry.get("models").and_then(Value::as_array) {
            models.iter().for_each(&mut gather);
        }
        if let Some(acct) = entry.get("accountModels").and_then(Value::as_object) {
            for list in acct.values() {
                if let Some(arr) = list.as_array() {
                    arr.iter().for_each(&mut gather);
                }
            }
        }

        let anthropic = ext_trim_str(entry.get("anthropic"));
        let chat = ext_trim_str(entry.get("chat"));
        let responses = ext_trim_str(entry.get("responses"));
        let gemini = ext_trim_str(entry.get("gemini"));

        let (provider, endpoint, style) = if !anthropic.is_empty() {
            let p = if matches!(preset.as_str(), "claude" | "anthropic") {
                AiProvider::Claude
            } else {
                AiProvider::AnthropicCompatible
            };
            (p, anthropic, AiApiStyle::AnthropicMessages)
        } else if !chat.is_empty() {
            (magpie_chat_provider(&preset), chat, AiApiStyle::Completions)
        } else if !responses.is_empty() {
            let p = if preset == "openai" {
                AiProvider::Openai
            } else {
                AiProvider::OpenaiCompatible
            };
            (p, responses, AiApiStyle::Responses)
        } else if !gemini.is_empty() {
            (AiProvider::Gemini, gemini, AiApiStyle::Completions)
        } else {
            skip_entry(&mut report, &name, "no usable endpoint (anthropic/chat/responses/gemini)");
            continue;
        };

        if api_key.is_empty() && provider != AiProvider::Ollama && !url_is_loopback(&endpoint) {
            skip_entry(&mut report, &name, "no active API key");
            continue;
        }

        let mut cfg = AiConfig::from_provider(provider);
        cfg.endpoint = endpoint;
        cfg.api_style = style;
        cfg.api_key = api_key;
        cfg.model = candidates.first().cloned().unwrap_or_default();
        finalize_external_item(&mut report, name, cfg, candidates);
    }
    Ok(report)
}

/// Stable import ID assigned to Magpie's unified local HTTP gateway profile.
pub const MAGPIE_GATEWAY_IMPORT_ID: &str = "ext-magpie-gateway";

fn normalize_magpie_gateway_endpoint(raw_addr: &str) -> Option<(String, String)> {
    let trimmed = raw_addr.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let ep_base = trimmed.trim_end_matches('/');
        let scheme_end = ep_base.find("://")? + 3;
        let after_scheme = &ep_base[scheme_end..];
        let (host_port, has_path) = match after_scheme.find('/') {
            Some(pos) => (&after_scheme[..pos], !after_scheme[pos + 1..].is_empty()),
            None => (after_scheme, false),
        };
        if host_port.is_empty() {
            return None;
        }
        let endpoint = if has_path {
            ep_base.to_string()
        } else {
            format!("{ep_base}/v1")
        };
        return Some((endpoint, host_port.to_string()));
    }

    let host_port = if let Some(port) = trimmed.strip_prefix("0.0.0.0:") {
        format!("127.0.0.1:{port}")
    } else if let Some(port) = trimmed.strip_prefix("[::]:") {
        format!("127.0.0.1:{port}")
    } else if let Some(port) = trimmed.strip_prefix(':') {
        format!("127.0.0.1:{port}")
    } else {
        trimmed.trim_end_matches('/').to_string()
    };
    if host_port.is_empty() {
        return None;
    }
    Some((format!("http://{host_port}/v1"), host_port))
}

fn normalize_magpie_gateway_model(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.len() >= 7 && s[..7].eq_ignore_ascii_case("magpie/") {
        s = &s[7..];
    }
    if s.len() >= 4 && s[s.len() - 4..].eq_ignore_ascii_case("[1m]") {
        s = s[..s.len() - 4].trim_end();
    }
    if s.is_empty() || s.eq_ignore_ascii_case("off") {
        return None;
    }
    Some(s.to_string())
}

fn collect_magpie_gateway_models(
    providers_raw: Option<&str>,
    applied_raw: Option<&str>,
    settings_raw: Option<&str>,
) -> Vec<String> {
    const MAX_MODELS: usize = 40;
    let mut out = Vec::new();
    let push_norm = |out: &mut Vec<String>, raw: &str| {
        if out.len() >= MAX_MODELS {
            return;
        }
        if let Some(m) = normalize_magpie_gateway_model(raw) {
            push_unique_model(out, &m);
        }
    };

    // Priority 1: currently applied models from `applied.json`
    if let Some(raw) = applied_raw {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
            let preferred = ["claude", "pi", "dsh", "opencode", "alma"];
            let mut order: Vec<&str> = Vec::new();
            for k in preferred {
                if map.contains_key(k) {
                    order.push(k);
                }
            }
            for k in map.keys() {
                if !order.contains(&k.as_str()) {
                    order.push(k.as_str());
                }
            }
            for k in order {
                if let Some(fields) = map.get(k).and_then(|v| v.get("fields")).and_then(Value::as_object) {
                    for fk in ["model", "sonnet", "haiku", "opus"] {
                        if let Some(s) = fields.get(fk).and_then(Value::as_str) {
                            push_norm(&mut out, s);
                        }
                    }
                }
            }
        }
    }

    // Priority 2: `settings.json` vision model
    if let Some(raw) = settings_raw {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
            if let Some(s) = map.get("vision").and_then(Value::as_str) {
                push_norm(&mut out, s);
            }
        }
    }

    // Priority 3: qualified `<provider_id>/<model>` across EVERY provider in `providers.json`
    // (including free/OAuth providers that lack a direct API key, since Magpie routes them too)
    if let Some(raw) = providers_raw {
        if let Ok(root) = serde_json::from_str::<Value>(raw) {
            let arr = root
                .get("providers")
                .and_then(Value::as_array)
                .or_else(|| root.as_array());
            if let Some(entries) = arr {
                for entry in entries {
                    if out.len() >= MAX_MODELS {
                        break;
                    }
                    let pid = ext_trim_str(entry.get("id"));
                    if pid.is_empty() {
                        continue;
                    }
                    let delisted: Vec<String> = entry
                        .get("delisted")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().map(|v| ext_trim_str(Some(v))).collect())
                        .unwrap_or_default();
                    let mut gather = |v: &Value| {
                        if out.len() >= MAX_MODELS {
                            return;
                        }
                        if let Some(s) = v.as_str() {
                            let ms = s.trim();
                            if !ms.is_empty() && !delisted.iter().any(|d| d == ms) {
                                let qual = if ms.contains('/') {
                                    ms.to_string()
                                } else {
                                    format!("{pid}/{ms}")
                                };
                                push_norm(&mut out, &qual);
                            }
                        }
                    };
                    if let Some(models) = entry.get("models").and_then(Value::as_array) {
                        models.iter().for_each(&mut gather);
                    }
                    if let Some(acct) = entry.get("accountModels").and_then(Value::as_object) {
                        for list in acct.values() {
                            if let Some(arr) = list.as_array() {
                                arr.iter().for_each(&mut gather);
                            }
                        }
                    }
                }
            }
        }
    }

    out
}

fn resolve_magpie_gateway_key(
    endpoint: &str,
    caller_keys_raw: Option<&str>,
    settings_raw: Option<&str>,
) -> String {
    if url_is_loopback(endpoint) {
        return "magpie".to_string();
    }
    if let Some(raw) = caller_keys_raw {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw) {
            for item in arr {
                let sec = ext_trim_str(item.get("secret"));
                if !sec.is_empty() {
                    return sec;
                }
            }
        }
    }
    if let Some(raw) = settings_raw {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
            let lan_key = ext_trim_str(map.get("lanKey"));
            if !lan_key.is_empty() {
                return lan_key;
            }
        }
    }
    "magpie".to_string()
}

fn magpie_candidate_dirs(home_override: Option<&Path>) -> Vec<PathBuf> {
    if let Some(home) = home_override {
        return vec![home.join(".config").join("magpie")];
    }
    let mut out = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        out.push(xdg.join("magpie"));
    }
    if let Some(home) = resolve_user_home_dir() {
        out.push(home.join(".config").join("magpie"));
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            out.push(appdata.join("magpie"));
        }
    }
    out
}

/// Locate and parse Magpie's local gateway (`gateway.json`) and `providers.json` (read-only).
/// Missing files are not errors.
pub fn discover_magpie_configs(home_override: Option<&Path>) -> Result<ExternalAiImportReport> {
    for dir in magpie_candidate_dirs(home_override) {
        let gw_path = dir.join("gateway.json");
        let prov_path = dir.join("providers.json");
        let has_gw = gw_path.is_file();
        let has_prov = prov_path.is_file();
        if !has_gw && !has_prov {
            continue;
        }

        let providers_raw = if has_prov {
            Some(std::fs::read_to_string(&prov_path).map_err(|e| {
                MemoryError::Other(format!("failed reading {}: {e}", prov_path.display()))
            })?)
        } else {
            None
        };
        let applied_raw = std::fs::read_to_string(dir.join("applied.json")).ok();
        let settings_raw = std::fs::read_to_string(dir.join("settings.json")).ok();
        let caller_keys_raw = std::fs::read_to_string(dir.join("caller-keys.json")).ok();

        let mut report = match providers_raw.as_deref() {
            Some(raw) => parse_magpie_providers_json(raw)?,
            None => ExternalAiImportReport {
                source: "magpie".to_string(),
                ..Default::default()
            },
        };

        if has_gw {
            if let Ok(gw_raw) = std::fs::read_to_string(&gw_path) {
                if let Ok(gw_val) = serde_json::from_str::<Value>(&gw_raw) {
                    let addr = ext_trim_str(gw_val.get("addr"));
                    if let Some((endpoint, display_addr)) = normalize_magpie_gateway_endpoint(&addr)
                    {
                        let api_key = resolve_magpie_gateway_key(
                            &endpoint,
                            caller_keys_raw.as_deref(),
                            settings_raw.as_deref(),
                        );
                        let gateway_models = collect_magpie_gateway_models(
                            providers_raw.as_deref(),
                            applied_raw.as_deref(),
                            settings_raw.as_deref(),
                        );
                        let mut cfg = AiConfig::from_provider(AiProvider::OpenaiCompatible);
                        cfg.api_style = AiApiStyle::Completions;
                        cfg.auth_method = AiAuthMethod::Bearer;
                        cfg.endpoint = endpoint;
                        cfg.api_key = api_key;
                        cfg.model = gateway_models.first().cloned().unwrap_or_default();
                        cfg.models = gateway_models
                            .iter()
                            .take(30)
                            .map(|m| AiModelListItem {
                                name: m.clone(),
                                label: None,
                                supported_effort_levels: Vec::new(),
                            })
                            .collect();

                        let item = AiConfigItem {
                            id: MAGPIE_GATEWAY_IMPORT_ID.to_string(),
                            name: rust_i18n::t!(
                                "ai_provider.magpie_local_gateway",
                                locale = crate::i18n::core_locale_code(),
                                addr = display_addr
                            )
                            .into_owned(),
                            is_default: false,
                            config: cfg,
                        };
                        report.configs.insert(0, item);
                        if !gateway_models.is_empty() {
                            report
                                .available_models
                                .insert(MAGPIE_GATEWAY_IMPORT_ID.to_string(), gateway_models);
                        }
                    }
                }
            }
        }

        report.found_path = Some(
            if has_gw && has_prov {
                dir.to_string_lossy().into_owned()
            } else if has_gw {
                gw_path.to_string_lossy().into_owned()
            } else {
                prov_path.to_string_lossy().into_owned()
            },
        );
        return Ok(report);
    }
    Ok(ExternalAiImportReport {
        source: "magpie".to_string(),
        ..Default::default()
    })
}

struct CcSwitchDraft {
    provider: AiProvider,
    api_key: String,
    auth: AiAuthMethod,
    endpoint: String,
    model: String,
    style: AiApiStyle,
    models: Vec<String>,
}

fn toml_scalar(toml: &str, key: &str, top_level_only: bool) -> String {
    let mut in_section = false;
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = true;
            continue;
        }
        if top_level_only && in_section {
            continue;
        }
        if let Some(rest) = line.strip_prefix(key) {
            if let Some(val) = rest.trim_start().strip_prefix('=') {
                return val.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_string();
            }
        }
    }
    String::new()
}

fn cc_switch_draft_from_settings(app: &str, cfg: &Value) -> Option<CcSwitchDraft> {
    let env = cfg.get("env");
    match app {
        "claude" => {
            let token = ext_trim_str(env.and_then(|e| e.get("ANTHROPIC_AUTH_TOKEN")));
            let (api_key, auth) = if !token.is_empty() {
                (token, AiAuthMethod::Bearer)
            } else {
                (
                    ext_trim_str(env.and_then(|e| e.get("ANTHROPIC_API_KEY"))),
                    AiAuthMethod::ApiKey,
                )
            };
            let base = ext_trim_str(env.and_then(|e| e.get("ANTHROPIC_BASE_URL")));
            let mut models = Vec::new();
            for k in [
                "ANTHROPIC_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                "ANTHROPIC_REASONING_MODEL",
            ] {
                push_unique_model(&mut models, &ext_trim_str(env.and_then(|e| e.get(k))));
            }
            let official = base.is_empty() || base.contains("anthropic.com");
            Some(CcSwitchDraft {
                provider: if official {
                    AiProvider::Claude
                } else {
                    AiProvider::AnthropicCompatible
                },
                api_key,
                auth,
                endpoint: base,
                model: models.first().cloned().unwrap_or_default(),
                style: AiApiStyle::AnthropicMessages,
                models,
            })
        }
        "codex" => {
            let api_key = ext_trim_str(cfg.get("auth").and_then(|a| a.get("OPENAI_API_KEY")));
            let toml = cfg.get("config").and_then(Value::as_str).unwrap_or("");
            let base = toml_scalar(toml, "base_url", false);
            let model = toml_scalar(toml, "model", true);
            let wire = toml_scalar(toml, "wire_api", false);
            let official = base.is_empty() || base.contains("api.openai.com");
            let mut models = Vec::new();
            push_unique_model(&mut models, &model);
            Some(CcSwitchDraft {
                provider: if official {
                    AiProvider::Openai
                } else {
                    AiProvider::OpenaiCompatible
                },
                api_key,
                auth: AiAuthMethod::Bearer,
                endpoint: base,
                model,
                style: if wire == "responses" {
                    AiApiStyle::Responses
                } else {
                    AiApiStyle::Completions
                },
                models,
            })
        }
        "gemini" => {
            let model = ext_trim_str(env.and_then(|e| e.get("GEMINI_MODEL")));
            let mut models = Vec::new();
            push_unique_model(&mut models, &model);
            Some(CcSwitchDraft {
                provider: AiProvider::Gemini,
                api_key: ext_trim_str(env.and_then(|e| e.get("GEMINI_API_KEY"))),
                auth: AiAuthMethod::ApiKey,
                endpoint: ext_trim_str(env.and_then(|e| e.get("GOOGLE_GEMINI_BASE_URL"))),
                model,
                style: AiApiStyle::Completions,
                models,
            })
        }
        _ => None,
    }
}

/// Inspect cc-switch's SQLite store (`~/.cc-switch/cc-switch.db`) in strict read-only mode and
/// preview its Claude / Codex / Gemini providers. A missing database is not an error.
pub fn discover_cc_switch_configs(home_override: Option<&Path>) -> Result<ExternalAiImportReport> {
    let mut report = ExternalAiImportReport {
        source: "cc-switch".to_string(),
        ..Default::default()
    };
    let Some(home) = home_override
        .map(Path::to_path_buf)
        .or_else(resolve_user_home_dir)
    else {
        return Ok(report);
    };
    let dir = home.join(".cc-switch");
    let db_path = dir.join("cc-switch.db");
    if !db_path.is_file() {
        return Ok(report);
    }
    report.found_path = Some(db_path.to_string_lossy().into_owned());

    // Optional settings.json hints which providers are currently active.
    let mut current_ids: HashSet<String> = HashSet::new();
    if let Ok(raw) = std::fs::read_to_string(dir.join("settings.json")) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
            for (k, v) in &map {
                if k.starts_with("currentProvider") || k.starts_with("current_provider") {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        current_ids.insert(s.to_string());
                    }
                }
            }
        }
    }

    let conn = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA query_only = ON;")?;

    if !sqlite_table_exists(&conn, "providers") {
        skip_entry(&mut report, "providers", "providers table not found");
        return Ok(report);
    }
    let cols = sqlite_table_columns(&conn, "providers");
    let pick = |names: &[&str]| names.iter().find(|n| cols.contains(**n)).map(|s| s.to_string());
    let col_id = pick(&["id"]);
    let col_app = pick(&["app_type", "app"]);
    let col_name = pick(&["name"]);
    let col_settings = pick(&["settings_config"]);
    let col_key = pick(&["api_key"]);
    let col_base = pick(&["base_url", "endpoint"]);
    let col_model = pick(&["model"]);
    let col_current = pick(&["is_current"]);

    let select_expr = |c: &Option<String>| match c {
        Some(c) => format!("CAST(\"{c}\" AS TEXT)"),
        None => "NULL".to_string(),
    };
    let sql = format!(
        "SELECT {}, {}, {}, {}, {}, {}, {}, {} FROM providers",
        select_expr(&col_id),
        select_expr(&col_app),
        select_expr(&col_name),
        select_expr(&col_settings),
        select_expr(&col_key),
        select_expr(&col_base),
        select_expr(&col_model),
        select_expr(&col_current),
    );
    type Row = (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        bool,
    );
    let mut rows: Vec<Row> = Vec::new();
    {
        let mut stmt = conn.prepare(&sql)?;
        let mapped = stmt.query_map([], |r| {
            let g = |i: usize| -> rusqlite::Result<String> {
                Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default().trim().to_string())
            };
            let current = matches!(g(7)?.as_str(), "1" | "true");
            Ok((g(0)?, g(1)?, g(2)?, g(3)?, g(4)?, g(5)?, g(6)?, current))
        })?;
        for row in mapped {
            rows.push(row?);
        }
    }
    rows.sort_by_key(|r| !(r.7 || current_ids.contains(&r.0)));

    let mut seen: HashSet<(AiProvider, String, String)> = HashSet::new();
    for (id, app, name_raw, settings, d_key, d_base, d_model, _) in rows {
        let app = app.to_ascii_lowercase();
        let name = if !name_raw.is_empty() {
            name_raw
        } else if !id.is_empty() {
            id.clone()
        } else {
            "cc-switch provider".to_string()
        };

        let mut draft = if settings.is_empty() {
            None
        } else {
            match serde_json::from_str::<Value>(&settings) {
                Ok(v) => cc_switch_draft_from_settings(&app, &v),
                Err(_) => {
                    skip_entry(&mut report, &name, "invalid settings_config JSON");
                    continue;
                }
            }
        };
        if draft.is_none() && (!d_key.is_empty() || !d_base.is_empty()) {
            let provider = match app.as_str() {
                "claude" => AiProvider::AnthropicCompatible,
                "gemini" => AiProvider::Gemini,
                _ => AiProvider::OpenaiCompatible,
            };
            draft = Some(CcSwitchDraft {
                provider,
                api_key: String::new(),
                auth: provider.default_auth_method(),
                endpoint: String::new(),
                model: String::new(),
                style: provider.default_api_style(),
                models: Vec::new(),
            });
        }
        let Some(mut draft) = draft else {
            skip_entry(&mut report, &name, "unsupported provider type or empty settings_config");
            continue;
        };
        // Fill gaps from direct columns when present.
        if draft.api_key.is_empty() {
            draft.api_key = d_key;
        }
        if draft.endpoint.is_empty() {
            draft.endpoint = d_base;
        }
        if draft.model.is_empty() {
            draft.model = d_model;
        }
        push_unique_model(&mut draft.models, &draft.model.clone());

        if draft.api_key.is_empty() {
            skip_entry(&mut report, &name, "no API key (official login or empty credentials)");
            continue;
        }
        let mut cfg = AiConfig::from_provider(draft.provider);
        cfg.api_key = draft.api_key;
        cfg.auth_method = draft.auth;
        cfg.api_style = draft.style;
        if !draft.endpoint.is_empty() {
            cfg.endpoint = draft.endpoint;
        }
        cfg.model = draft.model;
        if !seen.insert((cfg.provider, cfg.effective_endpoint(), cfg.api_key.clone())) {
            skip_entry(&mut report, &name, "duplicate of an earlier provider");
            continue;
        }
        finalize_external_item(&mut report, name, cfg, draft.models);
    }
    Ok(report)
}

/// Build the list of default local DBX storage directories to inspect on the current OS.
fn default_dbx_candidate_dirs() -> Vec<PathBuf> {
    dbx_candidate_dirs_from(
        cfg!(target_os = "macos"),
        cfg!(windows),
        std::env::var_os("DBX_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
        resolve_user_home_dir(),
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(dirs::config_dir),
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(dirs::data_local_dir),
    )
}

pub(crate) fn dbx_candidate_dirs_from(
    is_macos: bool,
    is_windows: bool,
    env_override: Option<PathBuf>,
    home: Option<PathBuf>,
    appdata: Option<PathBuf>,
    local_appdata: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if !p.as_os_str().is_empty() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    };

    if let Some(env_dir) = env_override {
        push(env_dir);
    }

    if is_macos {
        if let Some(ref h) = home {
            push(
                h.join("Library")
                    .join("Application Support")
                    .join("com.dbx.app"),
            );
            push(h.join(".dbx-web"));
            push(h.join(".dbx"));
        }
    } else if is_windows {
        if let Some(ref roaming) = appdata {
            push(roaming.join("com.dbx.app"));
        }
        if let Some(ref local) = local_appdata {
            push(local.join("com.dbx.app"));
        }
        if let Some(ref h) = home {
            push(h.join(".dbx-web"));
            push(h.join(".dbx"));
        }
    } else if let Some(ref h) = home {
        push(h.join(".local").join("share").join("com.dbx.app"));
        push(h.join(".config").join("com.dbx.app"));
        push(h.join(".dbx-web"));
        push(h.join(".dbx"));
    }

    dirs
}

struct DiscoveredProfile {
    item: AiConfigItem,
    encrypted_secret_present: bool,
}

struct DbxSecretEntry {
    plaintext_blob: Option<String>,
    has_encrypted: bool,
}

/// Inspect local DBX storage in strict READ-ONLY mode and import all HTTP/API model profiles.
///
/// Pass `dbx_root_override = Some(path)` to scan a specific directory or SQLite/JSON file
/// (used in tests and custom DBX data-dir setups). Never reads OS keychains or logs raw keys.
pub fn discover_and_import_dbx_configs(
    dbx_root_override: Option<&Path>,
) -> Result<DbxImportReport> {
    let mut report = DbxImportReport::default();
    let mut raw_profiles: Vec<DiscoveredProfile> = Vec::new();

    if let Some(override_path) = dbx_root_override {
        report.searched_paths.push(override_path.to_path_buf());
        if override_path.is_file() {
            let ext = override_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "json" {
                read_dbx_json_file(override_path, &mut report, &mut raw_profiles);
            } else {
                read_dbx_sqlite_file(override_path, &mut report, &mut raw_profiles);
            }
        } else if override_path.is_dir() {
            scan_dbx_directory(override_path, &mut report, &mut raw_profiles);
        }
    } else {
        let candidates = default_dbx_candidate_dirs();
        report.searched_paths = candidates.clone();
        for dir in candidates {
            if dir.is_dir() {
                scan_dbx_directory(&dir, &mut report, &mut raw_profiles);
            }
        }
    }

    // Deduplicate cleanly by (provider, normalized_endpoint, normalized_model).
    let mut dedup_index: HashMap<(AiProvider, String, String), usize> = HashMap::new();
    let mut kept: Vec<DiscoveredProfile> = Vec::new();
    let mut has_default = false;

    for mut profile in raw_profiles {
        let key = ai_config_dedup_key(&profile.item.config);
        if let Some(&idx) = dedup_index.get(&key) {
            report.deduplicated_count += 1;
            // Upgrade empty key if a duplicate source had a plaintext key.
            if kept[idx].item.config.api_key.trim().is_empty()
                && !profile.item.config.api_key.trim().is_empty()
            {
                kept[idx].item.config.api_key = profile.item.config.api_key;
                kept[idx].encrypted_secret_present = false;
            }
            if kept[idx].item.config.custom_headers.is_empty()
                && !profile.item.config.custom_headers.is_empty()
            {
                kept[idx].item.config.custom_headers = profile.item.config.custom_headers;
            }
            if profile.encrypted_secret_present && kept[idx].item.config.api_key.trim().is_empty() {
                kept[idx].encrypted_secret_present = true;
            }
            continue;
        }
        if profile.item.is_default {
            if has_default {
                profile.item.is_default = false;
            } else {
                has_default = true;
            }
        }
        dedup_index.insert(key, kept.len());
        kept.push(profile);
    }

    for entry in kept {
        let needs_key = entry.item.config.api_key.trim().is_empty()
            && (entry.encrypted_secret_present || entry.item.config.provider.requires_api_key());
        if needs_key {
            report.needs_api_key_count += 1;
        }
        report.imported.push(entry.item);
    }

    Ok(report)
}

fn scan_dbx_directory(
    dir: &Path,
    report: &mut DbxImportReport,
    out: &mut Vec<DiscoveredProfile>,
) {
    for db_name in ["dbx.db", "storage.db"] {
        let db_path = dir.join(db_name);
        if db_path.is_file() {
            read_dbx_sqlite_file(&db_path, report, out);
        }
    }
    for json_name in ["ai_configs.json", "ai_config.json"] {
        let json_path = dir.join(json_name);
        if json_path.is_file() {
            read_dbx_json_file(&json_path, report, out);
        }
    }
}

fn read_dbx_json_file(
    path: &Path,
    report: &mut DbxImportReport,
    out: &mut Vec<DiscoveredProfile>,
) {
    let raw = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            report
                .warnings
                .push(format!("failed reading {}: {e}", path.display()));
            return;
        }
    };
    match parse_dbx_ai_configs_json_with_stats(&raw) {
        Ok((items, skipped)) => {
            report.discovered_sources.push(path.to_path_buf());
            report.skipped_cli_count += skipped;
            for item in items {
                out.push(DiscoveredProfile {
                    item,
                    encrypted_secret_present: false,
                });
            }
        }
        Err(e) => {
            report
                .warnings
                .push(format!("failed parsing {}: {e}", path.display()));
        }
    }
}

fn sqlite_table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1",
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

fn sqlite_table_columns(conn: &Connection, table: &str) -> HashSet<String> {
    let mut cols = HashSet::new();
    let sql = format!("PRAGMA table_info({table})");
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) {
            for col in rows.flatten() {
                cols.insert(col);
            }
        }
    }
    cols
}

fn merge_dbx_plaintext_secret_blob(config: &mut AiConfig, blob: &str) {
    let Ok(Value::Object(secret_obj)) = serde_json::from_str::<Value>(blob) else {
        return;
    };
    if config.api_key.trim().is_empty() {
        if let Some(key) = secret_obj
            .get("apiKey")
            .or_else(|| secret_obj.get("api_key"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            config.api_key = key.to_string();
        }
    }
    if config.proxy_url.trim().is_empty() {
        if let Some(proxy) = secret_obj
            .get("proxyUrl")
            .or_else(|| secret_obj.get("proxy_url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            config.proxy_url = proxy.to_string();
        }
    }
    if config.custom_headers.is_empty() {
        if let Some(headers) = secret_obj
            .get("customHeaders")
            .or_else(|| secret_obj.get("custom_headers"))
            .and_then(Value::as_object)
        {
            for (k, v) in headers {
                if let Some(s) = v.as_str() {
                    config.custom_headers.insert(k.clone(), s.to_string());
                }
            }
        }
    }
}

fn load_dbx_secret_entries(conn: &Connection) -> HashMap<String, DbxSecretEntry> {
    let mut secrets = HashMap::new();
    if !sqlite_table_exists(conn, "connection_secrets") {
        return secrets;
    }
    let cols = sqlite_table_columns(conn, "connection_secrets");
    let has_secret_enc = cols.contains("secret_enc");
    let sql = if has_secret_enc {
        "SELECT connection_id, secret, COALESCE(secret_enc, '') FROM connection_secrets WHERE connection_id LIKE 'ai_config.%' AND key = 'config'"
    } else {
        "SELECT connection_id, secret, '' FROM connection_secrets WHERE connection_id LIKE 'ai_config.%' AND key = 'config'"
    };
    let Ok(mut stmt) = conn.prepare(sql) else {
        return secrets;
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1).unwrap_or_default(),
            row.get::<_, String>(2).unwrap_or_default(),
        ))
    }) else {
        return secrets;
    };
    for row in rows.flatten() {
        let (ns, plain, enc) = row;
        let plaintext_blob = if plain.trim().is_empty() {
            None
        } else {
            Some(plain)
        };
        let has_encrypted = !enc.trim().is_empty();
        secrets.insert(
            ns,
            DbxSecretEntry {
                plaintext_blob,
                has_encrypted,
            },
        );
    }
    secrets
}

fn read_dbx_sqlite_file(
    path: &Path,
    report: &mut DbxImportReport,
    out: &mut Vec<DiscoveredProfile>,
) {
    let conn = match Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => {
            report
                .warnings
                .push(format!("failed opening {} read-only: {e}", path.display()));
            return;
        }
    };
    let _ = conn.busy_timeout(Duration::from_millis(500));

    let secret_map = load_dbx_secret_entries(&conn);
    let mut found_any_in_db = false;

    // 1. Modern DBX table: `ai_configs`
    if sqlite_table_exists(&conn, "ai_configs") {
        let cols = sqlite_table_columns(&conn, "ai_configs");
        let has_model_col = cols.contains("model");
        let has_models_col = cols.contains("models");
        let has_default_col = cols.contains("is_default");

        let sql = format!(
            "SELECT id, name, {}, {}, config_json, {} FROM ai_configs",
            if has_model_col { "model" } else { "''" },
            if has_models_col { "models" } else { "'[]'" },
            if has_default_col { "is_default" } else { "0" },
        );

        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2).unwrap_or_default(),
                    row.get::<_, String>(3).unwrap_or_default(),
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5).unwrap_or(0) != 0,
                ))
            }) {
                for row in rows.flatten() {
                    let (id, name, model_col, models_json_col, config_json, is_default) = row;
                    let Ok(val) = serde_json::from_str::<Value>(&config_json) else {
                        report
                            .warnings
                            .push(format!("skipped malformed ai_configs row `{id}`"));
                        continue;
                    };
                    if let Some(prov) = val.get("provider").and_then(Value::as_str) {
                        if is_cli_only_provider_str(prov) {
                            report.skipped_cli_count += 1;
                            found_any_in_db = true;
                            continue;
                        }
                    }
                    let Ok(mut config) = serde_json::from_value::<AiConfig>(val) else {
                        report
                            .warnings
                            .push(format!("skipped unsupported ai_configs row `{id}`"));
                        continue;
                    };
                    if !model_col.trim().is_empty() {
                        config.model = model_col;
                    }
                    if !models_json_col.trim().is_empty() && models_json_col.trim() != "[]" {
                        if let Ok(models) =
                            serde_json::from_str::<Vec<AiModelListItem>>(&models_json_col)
                        {
                            config.models = models;
                        }
                    }
                    if config.endpoint.trim().is_empty() {
                        let def = config.provider.default_endpoint();
                        if !def.is_empty() {
                            config.endpoint = def.to_string();
                        }
                    }

                    let mut encrypted_secret_present = false;
                    let ns = format!("ai_config.{id}");
                    if let Some(sec) = secret_map.get(&ns) {
                        if let Some(ref plain) = sec.plaintext_blob {
                            merge_dbx_plaintext_secret_blob(&mut config, plain);
                        }
                        encrypted_secret_present = sec.has_encrypted;
                    }

                    out.push(DiscoveredProfile {
                        item: AiConfigItem {
                            id,
                            name,
                            is_default,
                            config,
                        },
                        encrypted_secret_present,
                    });
                    found_any_in_db = true;
                }
            }
        }
    }

    // 2. Legacy DBX tables (only if `ai_configs` yielded no rows)
    if !found_any_in_db && sqlite_table_exists(&conn, "ai_provider_configs") {
        if let Ok(mut stmt) =
            conn.prepare("SELECT provider, config_json FROM ai_provider_configs")
        {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            }) {
                for row in rows.flatten() {
                    let (provider_key, config_json) = row;
                    if is_cli_only_provider_str(&provider_key) {
                        report.skipped_cli_count += 1;
                        found_any_in_db = true;
                        continue;
                    }
                    let Ok(val) = serde_json::from_str::<Value>(&config_json) else {
                        continue;
                    };
                    if let Some(p) = val.get("provider").and_then(Value::as_str) {
                        if is_cli_only_provider_str(p) {
                            report.skipped_cli_count += 1;
                            found_any_in_db = true;
                            continue;
                        }
                    }
                    let Ok(mut config) = serde_json::from_value::<AiConfig>(val) else {
                        continue;
                    };
                    if config.endpoint.trim().is_empty() {
                        let def = config.provider.default_endpoint();
                        if !def.is_empty() {
                            config.endpoint = def.to_string();
                        }
                    }
                    let mut encrypted_secret_present = false;
                    let ns = format!("ai_config.provider.{provider_key}");
                    if let Some(sec) = secret_map.get(&ns) {
                        if let Some(ref plain) = sec.plaintext_blob {
                            merge_dbx_plaintext_secret_blob(&mut config, plain);
                        }
                        encrypted_secret_present = sec.has_encrypted;
                    }
                    let label = if config.model.trim().is_empty() {
                        config.provider.label().to_string()
                    } else {
                        format!("{} ({})", config.provider.label(), config.model.trim())
                    };
                    out.push(DiscoveredProfile {
                        item: AiConfigItem {
                            id: format!("dbx-provider-{provider_key}"),
                            name: label,
                            is_default: false,
                            config,
                        },
                        encrypted_secret_present,
                    });
                    found_any_in_db = true;
                }
            }
        }
    }

    if !found_any_in_db && sqlite_table_exists(&conn, "ai_config") {
        if let Ok(config_json) = conn.query_row(
            "SELECT config_json FROM ai_config WHERE id = 1",
            [],
            |row| row.get::<_, String>(0),
        ) {
            if let Ok(val) = serde_json::from_str::<Value>(&config_json) {
                let is_cli = val
                    .get("provider")
                    .and_then(Value::as_str)
                    .is_some_and(is_cli_only_provider_str);
                if is_cli {
                    report.skipped_cli_count += 1;
                    found_any_in_db = true;
                } else if let Ok(mut config) = serde_json::from_value::<AiConfig>(val) {
                    if config.endpoint.trim().is_empty() {
                        let def = config.provider.default_endpoint();
                        if !def.is_empty() {
                            config.endpoint = def.to_string();
                        }
                    }
                    let mut encrypted_secret_present = false;
                    if let Some(sec) = secret_map.get("ai_config.legacy") {
                        if let Some(ref plain) = sec.plaintext_blob {
                            merge_dbx_plaintext_secret_blob(&mut config, plain);
                        }
                        encrypted_secret_present = sec.has_encrypted;
                    }
                    let name = config.provider.label().to_string();
                    out.push(DiscoveredProfile {
                        item: AiConfigItem {
                            id: "dbx-legacy-default".to_string(),
                            name,
                            is_default: true,
                            config,
                        },
                        encrypted_secret_present,
                    });
                    found_any_in_db = true;
                }
            }
        }
    }

    if found_any_in_db {
        report.discovered_sources.push(path.to_path_buf());
    }
}

// ---------------------------------------------------------------------------
// Endpoint resolution & HTTP helpers
// ---------------------------------------------------------------------------

/// Whether the provider/config uses Anthropic's `/v1/messages` wire format.
pub fn uses_anthropic_messages_api(cfg: &AiConfig) -> bool {
    matches!(
        cfg.provider,
        AiProvider::Claude | AiProvider::AnthropicCompatible
    ) || (matches!(cfg.provider, AiProvider::Custom)
        && cfg.api_style == AiApiStyle::AnthropicMessages)
}

fn ensure_openai_version_prefix(endpoint: &str) -> String {
    let ep = endpoint.trim().trim_end_matches('/');
    if ep.ends_with("/v1") {
        return ep.to_string();
    }
    let origin_only = match ep.split_once("://") {
        Some((_scheme, rest)) => !rest.contains('/'),
        None => !ep.contains('/'),
    };
    if origin_only {
        format!("{ep}/v1")
    } else {
        ep.to_string()
    }
}

fn ensure_anthropic_version_prefix(endpoint: &str) -> String {
    let ep = endpoint.trim().trim_end_matches('/');
    if ep.ends_with("/v1") {
        ep.to_string()
    } else {
        format!("{ep}/v1")
    }
}

/// Resolve the full HTTP completion URL for `cfg` (DBX-compatible routing).
pub fn resolve_completion_endpoint(cfg: &AiConfig) -> Result<String> {
    let raw = cfg.effective_endpoint();
    let ep = raw.trim().trim_end_matches('/');
    if ep.is_empty() {
        return Err(MemoryError::Config("AI endpoint is required".into()));
    }

    if matches!(cfg.provider, AiProvider::Gemini) {
        if ep.ends_with(":generateContent") {
            return Ok(ep.to_string());
        }
        if let Some(prefix) = ep.strip_suffix(":streamGenerateContent") {
            return Ok(format!("{prefix}:generateContent"));
        }
        let model = cfg.model.trim();
        if model.is_empty() {
            return Err(MemoryError::Config("Gemini model is required".into()));
        }
        let base = ep.trim_end_matches("/v1beta").trim_end_matches('/');
        return Ok(format!("{base}/v1beta/models/{model}:generateContent"));
    }

    if uses_anthropic_messages_api(cfg) {
        if ep.ends_with("/messages") {
            return Ok(ep.to_string());
        }
        let base = ensure_anthropic_version_prefix(ep);
        return Ok(format!("{base}/messages"));
    }

    // OpenAI-compatible family (Chat Completions or Responses API).
    if let Some(base) = ep
        .strip_suffix("/chat/completions")
        .or_else(|| ep.strip_suffix("/responses"))
    {
        let base = base.trim_end_matches('/');
        return Ok(if cfg.api_style == AiApiStyle::Responses {
            format!("{base}/responses")
        } else {
            format!("{base}/chat/completions")
        });
    }

    let base = ensure_openai_version_prefix(ep);
    Ok(if cfg.api_style == AiApiStyle::Responses {
        format!("{base}/responses")
    } else {
        format!("{base}/chat/completions")
    })
}

/// Resolve the `/models` discovery URL for `cfg`.
pub fn resolve_model_list_endpoint(cfg: &AiConfig) -> Result<String> {
    let raw = cfg.effective_endpoint();
    let ep = raw.trim().trim_end_matches('/');
    if ep.is_empty() {
        return Err(MemoryError::Config("AI endpoint is required".into()));
    }

    if matches!(cfg.provider, AiProvider::Gemini) {
        let base = ep
            .split("/v1beta/models/")
            .next()
            .unwrap_or(ep)
            .trim_end_matches("/v1beta")
            .trim_end_matches('/');
        return Ok(format!("{base}/v1beta/models"));
    }

    if ep.ends_with("/models") {
        return Ok(ep.to_string());
    }

    let base = ep
        .strip_suffix("/chat/completions")
        .or_else(|| ep.strip_suffix("/responses"))
        .or_else(|| ep.strip_suffix("/messages"))
        .unwrap_or(ep)
        .trim_end_matches('/');

    if uses_anthropic_messages_api(cfg) {
        let base = ensure_anthropic_version_prefix(base);
        return Ok(format!("{base}/models"));
    }

    let base = ensure_openai_version_prefix(base);
    Ok(format!("{base}/models"))
}

fn normalize_proxy_url(proxy_url: &str) -> String {
    let trimmed = proxy_url.trim();
    if trimmed.is_empty() || trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

fn url_is_loopback(url_str: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url_str.trim()) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

fn build_blocking_client(cfg: &AiConfig, endpoint_hint: &str, timeout_secs: u64) -> Result<Client> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(timeout_secs.min(15)))
        .timeout(Duration::from_secs(timeout_secs));
    if cfg.skip_tls_verify {
        builder = builder.danger_accept_invalid_certs(true);
    }
    if url_is_loopback(endpoint_hint) {
        builder = builder.no_proxy();
    } else if cfg.proxy_enabled && !cfg.proxy_url.trim().is_empty() {
        let normalized = normalize_proxy_url(&cfg.proxy_url);
        let proxy = reqwest::Proxy::all(&normalized).map_err(|e| {
            MemoryError::Config(redact_ai_error(&format!("invalid AI proxy URL: {e}"), cfg))
        })?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| {
        MemoryError::Config(redact_ai_error(
            &format!("failed building HTTP client: {e}"),
            cfg,
        ))
    })
}

fn append_custom_headers(headers: &mut HeaderMap, cfg: &AiConfig) -> Result<()> {
    const RESERVED: &[&str] = &[
        "host",
        "content-length",
        "content-type",
        "connection",
        "transfer-encoding",
        "proxy-authorization",
    ];
    let mut seen = HashSet::new();
    for (raw_name, raw_value) in &cfg.custom_headers {
        let trimmed_name = raw_name.trim();
        let name = HeaderName::from_bytes(trimmed_name.as_bytes()).map_err(|_| {
            MemoryError::Config(format!("invalid AI custom header name: {trimmed_name}"))
        })?;
        if RESERVED
            .iter()
            .any(|r| name.as_str().eq_ignore_ascii_case(r))
        {
            return Err(MemoryError::Config(format!(
                "invalid AI custom header name: {trimmed_name} (reserved)"
            )));
        }
        if !seen.insert(name.clone()) {
            return Err(MemoryError::Config(format!(
                "duplicate AI custom header name: {trimmed_name}"
            )));
        }
        let value = HeaderValue::from_str(raw_value).map_err(|_| {
            MemoryError::Config(format!(
                "invalid AI custom header value for `{trimmed_name}`"
            ))
        })?;
        headers.insert(name, value);
    }
    Ok(())
}

fn build_openai_headers(cfg: &AiConfig) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let api_key = cfg.api_key.trim();
    if !api_key.is_empty() {
        let val = HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| {
            MemoryError::Config("invalid characters in AI API key".into())
        })?;
        headers.insert(AUTHORIZATION, val);
    }
    append_custom_headers(&mut headers, cfg)?;
    Ok(headers)
}

fn build_anthropic_headers(cfg: &AiConfig) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let api_key = cfg.api_key.trim();
    if !api_key.is_empty() {
        match cfg.auth_method {
            AiAuthMethod::Bearer => {
                let val = HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| {
                    MemoryError::Config("invalid characters in AI API key".into())
                })?;
                headers.insert(AUTHORIZATION, val);
            }
            AiAuthMethod::ApiKey => {
                let val = HeaderValue::from_str(api_key).map_err(|_| {
                    MemoryError::Config("invalid characters in AI API key".into())
                })?;
                headers.insert("x-api-key", val);
            }
        }
    }
    headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    append_custom_headers(&mut headers, cfg)?;
    Ok(headers)
}

fn build_gemini_headers(cfg: &AiConfig) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    append_custom_headers(&mut headers, cfg)?;
    Ok(headers)
}

fn format_transport_error(label: &str, err: reqwest::Error, cfg: &AiConfig) -> String {
    let mut causes = Vec::new();
    {
        let mut source = std::error::Error::source(&err);
        while let Some(cause) = source {
            let text = cause.to_string();
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                causes.push(trimmed.to_string());
            }
            if causes.len() >= MAX_TRANSPORT_ERROR_CAUSES.saturating_sub(1) {
                break;
            }
            source = cause.source();
        }
    }
    let mut parts = vec![err.without_url().to_string()];
    for cause in causes {
        if !parts.iter().any(|p| p.contains(&cause)) {
            parts.push(cause);
        }
    }
    let joined = format!("{label} request failed: {}", parts.join(" -> "));
    truncate_diagnostic(&redact_ai_error(&joined, cfg), MAX_ERROR_DETAIL_CHARS)
}

fn extract_error_detail(body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = val
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| val.get("error").and_then(Value::as_str))
            .or_else(|| val.get("message").and_then(Value::as_str))
        {
            if !msg.trim().is_empty() {
                return msg.trim().to_string();
            }
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "empty response body".to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_http_error(label: &str, status: reqwest::StatusCode, body: &str, cfg: &AiConfig) -> String {
    let raw_detail = extract_error_detail(body);
    let scrubbed = truncate_diagnostic(&redact_ai_error(&raw_detail, cfg), MAX_ERROR_DETAIL_CHARS);
    format!("{label} API error (HTTP {}): {scrubbed}", status.as_u16())
}

fn is_retryable_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 408 | 429 | 500 | 502 | 503 | 504 | 529)
}

fn parse_retry_after_header(headers: &HeaderMap) -> Option<Duration> {
    let val = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    let secs = val.parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS)))
}

fn sleep_cancellable(duration: Duration, cancel: &AtomicBool) -> bool {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(50)));
    }
    cancel.load(Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// Public HTTP operations: fetch_ai_models, test_ai_connection, invoke_builtin_llm
// ---------------------------------------------------------------------------

fn validate_config_for_inference(cfg: &AiConfig) -> Result<()> {
    if cfg.effective_endpoint().trim().is_empty() {
        return Err(MemoryError::Config("AI endpoint is required".into()));
    }
    if cfg.model.trim().is_empty() {
        return Err(MemoryError::Config("AI model is required".into()));
    }
    if cfg.provider.requires_api_key() && cfg.api_key.trim().is_empty() {
        return Err(MemoryError::Config(format!(
            "API key is required for provider `{}`",
            cfg.provider.as_str()
        )));
    }
    Ok(())
}

fn parse_openai_model_list(data: &Value) -> Result<Vec<AiModelListItem>> {
    let Some(arr) = data
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| data.get("models").and_then(Value::as_array))
    else {
        return Err(MemoryError::Other("invalid model list response".into()));
    };

    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in arr {
        let Some(id) = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen.insert(id.to_string()) {
            continue;
        }
        let label = item
            .get("display_name")
            .or_else(|| item.get("displayName"))
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != id)
            .map(str::to_string);
        models.push(AiModelListItem {
            name: id.to_string(),
            label,
            supported_effort_levels: Vec::new(),
        });
    }
    Ok(models)
}

fn parse_gemini_model_list(data: &Value) -> Result<Vec<AiModelListItem>> {
    let Some(arr) = data.get("models").and_then(Value::as_array) else {
        return Err(MemoryError::Other(
            "invalid Gemini model list response".into(),
        ));
    };
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in arr {
        if let Some(methods) = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
        {
            let supports_generate = methods
                .iter()
                .filter_map(Value::as_str)
                .any(|m| m == "generateContent");
            if !supports_generate {
                continue;
            }
        }
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let id = raw_name.trim().trim_start_matches("models/");
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        let label = item
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != id)
            .map(str::to_string);
        models.push(AiModelListItem {
            name: id.to_string(),
            label,
            supported_effort_levels: Vec::new(),
        });
    }
    Ok(models)
}

/// Fetch available models from the provider's `/models` endpoint (OpenAI-compatible, Ollama,
/// Anthropic, or Gemini).
pub fn fetch_ai_models(cfg: &AiConfig) -> Result<Vec<AiModelListItem>> {
    if cfg.provider.requires_api_key() && cfg.api_key.trim().is_empty() {
        return Err(MemoryError::Config(format!(
            "API key is required for provider `{}`",
            cfg.provider.as_str()
        )));
    }
    let endpoint = resolve_model_list_endpoint(cfg)?;
    let client = build_blocking_client(cfg, &endpoint, LIST_MODELS_TIMEOUT_SECS)?;

    if matches!(cfg.provider, AiProvider::Gemini) {
        let headers = build_gemini_headers(cfg)?;
        let mut page_token: Option<String> = None;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for _ in 0..MAX_PAGINATION_PAGES {
            let mut req = client
                .get(&endpoint)
                .headers(headers.clone())
                .query(&[("pageSize", "1000")]);
            if !cfg.api_key.trim().is_empty() {
                req = req.query(&[("key", cfg.api_key.trim())]);
            }
            if let Some(ref tok) = page_token {
                req = req.query(&[("pageToken", tok.as_str())]);
            }
            let res = req
                .send()
                .map_err(|e| MemoryError::Other(format_transport_error("Gemini models", e, cfg)))?;
            let status = res.status();
            let body = res
                .text()
                .map_err(|e| MemoryError::Other(format_transport_error("Gemini models", e, cfg)))?;
            if !status.is_success() {
                return Err(MemoryError::Other(format_http_error(
                    "Gemini models",
                    status,
                    &body,
                    cfg,
                )));
            }
            let data: Value = serde_json::from_str(&body).map_err(|e| {
                MemoryError::Other(redact_ai_error(
                    &format!("invalid JSON from Gemini models: {e}"),
                    cfg,
                ))
            })?;
            for m in parse_gemini_model_list(&data)? {
                if seen.insert(m.name.clone()) {
                    out.push(m);
                }
            }
            page_token = data
                .get("nextPageToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if page_token.is_none() {
                break;
            }
        }
        return Ok(out);
    }

    if uses_anthropic_messages_api(cfg) {
        let headers = build_anthropic_headers(cfg)?;
        let mut after_id: Option<String> = None;
        let mut seen_cursors = HashSet::new();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for _ in 0..MAX_PAGINATION_PAGES {
            let mut req = client.get(&endpoint).headers(headers.clone());
            if let Some(ref cursor) = after_id {
                req = req.query(&[("after_id", cursor.as_str())]);
            }
            let res = req
                .send()
                .map_err(|e| MemoryError::Other(format_transport_error("Claude models", e, cfg)))?;
            let status = res.status();
            let body = res
                .text()
                .map_err(|e| MemoryError::Other(format_transport_error("Claude models", e, cfg)))?;
            if !status.is_success() {
                return Err(MemoryError::Other(format_http_error(
                    "Claude models",
                    status,
                    &body,
                    cfg,
                )));
            }
            let data: Value = serde_json::from_str(&body).map_err(|e| {
                MemoryError::Other(redact_ai_error(
                    &format!("invalid JSON from Claude models: {e}"),
                    cfg,
                ))
            })?;
            for m in parse_openai_model_list(&data)? {
                if seen.insert(m.name.clone()) {
                    out.push(m);
                }
            }
            if data.get("has_more").and_then(Value::as_bool) != Some(true) {
                break;
            }
            let Some(next) = data
                .get("last_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                break;
            };
            if !seen_cursors.insert(next.to_string()) {
                break;
            }
            after_id = Some(next.to_string());
        }
        return Ok(out);
    }

    // OpenAI-compatible & Ollama
    let headers = build_openai_headers(cfg)?;
    let res = client
        .get(&endpoint)
        .headers(headers.clone())
        .send()
        .map_err(|e| MemoryError::Other(format_transport_error("AI models", e, cfg)))?;
    let status = res.status();
    let body = res
        .text()
        .map_err(|e| MemoryError::Other(format_transport_error("AI models", e, cfg)))?;

    if status.is_success() {
        let data: Value = serde_json::from_str(&body).map_err(|e| {
            MemoryError::Other(redact_ai_error(
                &format!("invalid JSON from models endpoint: {e}"),
                cfg,
            ))
        })?;
        return parse_openai_model_list(&data);
    }

    // Ollama fallback: try native `/api/tags` if `/v1/models` returned 404.
    if matches!(cfg.provider, AiProvider::Ollama) && status == reqwest::StatusCode::NOT_FOUND {
        if let Ok(mut tags_url) = reqwest::Url::parse(&endpoint) {
            tags_url.set_path("/api/tags");
            tags_url.set_query(None);
            if let Ok(resp) = client.get(tags_url).headers(headers).send() {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text() {
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            if let Ok(models) = parse_openai_model_list(&val) {
                                return Ok(models);
                            }
                        }
                    }
                }
            }
        }
    }

    Err(MemoryError::Other(format_http_error(
        "AI models",
        status,
        &body,
        cfg,
    )))
}

/// Perform a lightweight connectivity probe against `cfg`.
///
/// Validates configuration locally (returning `Err` for missing endpoint/key or invalid headers),
/// then probes the provider and returns `Ok(AiConnectionTestResult { ok, latency_ms, message, model_used })`
/// with all credentials scrubbed from `message`.
pub fn test_ai_connection(cfg: &AiConfig) -> Result<AiConnectionTestResult> {
    if cfg.effective_endpoint().trim().is_empty() {
        return Err(MemoryError::Config("AI endpoint is required".into()));
    }
    if cfg.provider.requires_api_key() && cfg.api_key.trim().is_empty() {
        return Err(MemoryError::Config(format!(
            "API key is required for provider `{}`",
            cfg.provider.as_str()
        )));
    }
    // Validate custom headers and proxy URL up front.
    let endpoint = if cfg.model.trim().is_empty() {
        resolve_model_list_endpoint(cfg)?
    } else {
        resolve_completion_endpoint(cfg)?
    };
    let _ = build_blocking_client(cfg, &endpoint, TEST_CONN_TIMEOUT_SECS)?;
    if uses_anthropic_messages_api(cfg) {
        let _ = build_anthropic_headers(cfg)?;
    } else if matches!(cfg.provider, AiProvider::Gemini) {
        let _ = build_gemini_headers(cfg)?;
    } else {
        let _ = build_openai_headers(cfg)?;
    }

    let start = Instant::now();
    if cfg.model.trim().is_empty() {
        return match fetch_ai_models(cfg) {
            Ok(models) => {
                let latency_ms = start.elapsed().as_millis() as u64;
                let first = models.first().map(|m| m.name.clone()).unwrap_or_default();
                Ok(AiConnectionTestResult {
                    ok: true,
                    latency_ms,
                    message: format!("Connected ({} models, {}ms)", models.len(), latency_ms),
                    model_used: first,
                })
            }
            Err(e) => {
                let latency_ms = start.elapsed().as_millis() as u64;
                Ok(AiConnectionTestResult {
                    ok: false,
                    latency_ms,
                    message: redact_ai_error(&e.to_string(), cfg),
                    model_used: String::new(),
                })
            }
        };
    }

    let mut probe_cfg = cfg.clone();
    probe_cfg.max_output_tokens = Some(16);
    probe_cfg.max_retries = Some(0);
    let cancel = Arc::new(AtomicBool::new(false));
    match invoke_builtin_llm_with_timeout(
        &probe_cfg,
        "Respond concisely.",
        "Reply with OK.",
        cancel,
        TEST_CONN_TIMEOUT_SECS,
    ) {
        Ok(resp) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            Ok(AiConnectionTestResult {
                ok: true,
                latency_ms,
                message: format!("OK ({}ms)", latency_ms),
                model_used: resp.model_used,
            })
        }
        Err(e) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            Ok(AiConnectionTestResult {
                ok: false,
                latency_ms,
                message: redact_ai_error(&e.to_string(), cfg),
                model_used: cfg.model.trim().to_string(),
            })
        }
    }
}

/// Invoke the configured pure-Rust built-in HTTP LLM provider with retry/backoff and cancellation.
///
/// Supports:
/// - OpenAI Chat Completions (`/chat/completions`)
/// - OpenAI Responses (`/responses`)
/// - Anthropic Messages (`/v1/messages`, `x-api-key` or `Authorization: Bearer` + `anthropic-version: 2023-06-01`)
/// - Gemini (`models/{model}:generateContent`)
pub fn invoke_builtin_llm(
    cfg: &AiConfig,
    system_prompt: &str,
    user_prompt: &str,
    cancel: Arc<AtomicBool>,
) -> Result<BuiltinLlmResponse> {
    invoke_builtin_llm_with_timeout(
        cfg,
        system_prompt,
        user_prompt,
        cancel,
        DEFAULT_LLM_TIMEOUT_SECS,
    )
}

fn invoke_builtin_llm_with_timeout(
    cfg: &AiConfig,
    system_prompt: &str,
    user_prompt: &str,
    cancel: Arc<AtomicBool>,
    timeout_secs: u64,
) -> Result<BuiltinLlmResponse> {
    if cancel.load(Ordering::Relaxed) {
        return Err(MemoryError::Other("organize cancelled".into()));
    }
    validate_config_for_inference(cfg)?;
    let endpoint = resolve_completion_endpoint(cfg)?;
    let client = build_blocking_client(cfg, &endpoint, timeout_secs)?;

    let max_retries = cfg
        .max_retries
        .unwrap_or(DEFAULT_MAX_RETRIES)
        .min(MAX_MAX_RETRIES);
    let overall_start = Instant::now();
    let mut last_err: Option<String> = None;
    let mut next_server_delay: Option<Duration> = None;

    for attempt in 0..=max_retries {
        if cancel.load(Ordering::Relaxed) {
            return Err(MemoryError::Other("organize cancelled".into()));
        }
        if attempt > 0 {
            let exp_ms = 250u64.saturating_mul(1u64 << (attempt - 1).min(5)).min(8_000);
            let delay = next_server_delay
                .take()
                .map(|d| d.max(Duration::from_millis(exp_ms)))
                .unwrap_or_else(|| Duration::from_millis(exp_ms));
            if sleep_cancellable(delay, &cancel) {
                return Err(MemoryError::Other("organize cancelled".into()));
            }
        }

        let outcome = execute_single_llm_attempt(
            &client,
            cfg,
            &endpoint,
            system_prompt,
            user_prompt,
            overall_start,
        );

        match outcome {
            Ok(resp) => return Ok(resp),
            Err(AttemptError::Fatal(msg)) => return Err(MemoryError::Other(msg)),
            Err(AttemptError::Config(msg)) => return Err(MemoryError::Config(msg)),
            Err(AttemptError::Retryable {
                message,
                retry_after,
            }) => {
                if attempt < max_retries {
                    last_err = Some(message);
                    next_server_delay = retry_after;
                } else {
                    return Err(MemoryError::Other(message));
                }
            }
        }
    }

    Err(MemoryError::Other(
        last_err.unwrap_or_else(|| "AI request failed after retries".into()),
    ))
}

enum AttemptError {
    Config(String),
    Fatal(String),
    Retryable {
        message: String,
        retry_after: Option<Duration>,
    },
}

fn is_openai_reasoning_model(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    m.starts_with("gpt-5") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4")
}

fn claude_http_model(model: &str) -> &str {
    let trimmed = model.trim();
    if trimmed.to_ascii_lowercase().ends_with("[1m]") {
        trimmed[..trimmed.len() - "[1m]".len()].trim_end()
    } else {
        trimmed
    }
}

fn execute_single_llm_attempt(
    client: &Client,
    cfg: &AiConfig,
    endpoint: &str,
    system_prompt: &str,
    user_prompt: &str,
    start: Instant,
) -> std::result::Result<BuiltinLlmResponse, AttemptError> {
    if matches!(cfg.provider, AiProvider::Gemini) {
        return attempt_gemini(client, cfg, endpoint, system_prompt, user_prompt, start);
    }
    if uses_anthropic_messages_api(cfg) {
        return attempt_anthropic(client, cfg, endpoint, system_prompt, user_prompt, start);
    }
    if cfg.api_style == AiApiStyle::Responses {
        return attempt_openai_responses(client, cfg, endpoint, system_prompt, user_prompt, start);
    }
    attempt_openai_completions(client, cfg, endpoint, system_prompt, user_prompt, start)
}

fn attempt_openai_completions(
    client: &Client,
    cfg: &AiConfig,
    endpoint: &str,
    system_prompt: &str,
    user_prompt: &str,
    start: Instant,
) -> std::result::Result<BuiltinLlmResponse, AttemptError> {
    let headers = build_openai_headers(cfg).map_err(|e| AttemptError::Config(e.to_string()))?;
    let max_tokens = cfg.max_output_tokens.unwrap_or(8192);
    let mut messages = Vec::new();
    if !system_prompt.trim().is_empty() {
        messages.push(json!({ "role": "system", "content": system_prompt }));
    }
    messages.push(json!({ "role": "user", "content": user_prompt }));

    let mut body = json!({
        "model": cfg.model.trim(),
        "messages": messages,
    });
    let use_max_completion = matches!(cfg.provider, AiProvider::MiniMax)
        || (matches!(cfg.provider, AiProvider::Openai) && is_openai_reasoning_model(&cfg.model));
    if use_max_completion {
        body["max_completion_tokens"] = json!(max_tokens);
    } else {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(effort) = cfg.reasoning_level.as_effort_str() {
        if effort != "max" {
            body["reasoning_effort"] = json!(effort);
        }
    }

    let (status, resp_headers, resp_body) =
        send_post_json(client, endpoint, headers, &[], &body, "OpenAI", cfg)?;
    if !status.is_success() {
        return Err(classify_http_failure(
            "OpenAI",
            status,
            &resp_headers,
            &resp_body,
            cfg,
        ));
    }

    let data: Value = serde_json::from_str(&resp_body).map_err(|e| {
        AttemptError::Fatal(redact_ai_error(
            &format!("invalid OpenAI JSON response: {e}"),
            cfg,
        ))
    })?;

    let text = extract_openai_completions_text(&data);
    let input_tokens = data
        .pointer("/usage/prompt_tokens")
        .or_else(|| data.pointer("/usage/input_tokens"))
        .and_then(Value::as_u64);
    let output_tokens = data
        .pointer("/usage/completion_tokens")
        .or_else(|| data.pointer("/usage/output_tokens"))
        .and_then(Value::as_u64);
    let model_used = data
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.model.trim())
        .to_string();

    let finish_reason = data
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(BuiltinLlmResponse {
        text,
        model_used,
        input_tokens,
        output_tokens,
        latency_ms: start.elapsed().as_millis() as u64,
        finish_reason,
    })
}

fn attempt_openai_responses(
    client: &Client,
    cfg: &AiConfig,
    endpoint: &str,
    system_prompt: &str,
    user_prompt: &str,
    start: Instant,
) -> std::result::Result<BuiltinLlmResponse, AttemptError> {
    let headers = build_openai_headers(cfg).map_err(|e| AttemptError::Config(e.to_string()))?;
    let max_output_tokens = cfg.max_output_tokens.unwrap_or(8192).max(16);
    let mut input = Vec::new();
    if !system_prompt.trim().is_empty() {
        input.push(json!({ "role": "developer", "content": system_prompt }));
    }
    input.push(json!({ "role": "user", "content": user_prompt }));

    let mut body = json!({
        "model": cfg.model.trim(),
        "input": input,
        "max_output_tokens": max_output_tokens,
    });
    if let Some(effort) = cfg.reasoning_level.as_effort_str() {
        if effort != "max" {
            body["reasoning"] = json!({ "effort": effort });
        }
    }

    let (status, resp_headers, resp_body) =
        send_post_json(client, endpoint, headers, &[], &body, "OpenAI Responses", cfg)?;
    if !status.is_success() {
        return Err(classify_http_failure(
            "OpenAI Responses",
            status,
            &resp_headers,
            &resp_body,
            cfg,
        ));
    }

    let data: Value = serde_json::from_str(&resp_body).map_err(|e| {
        AttemptError::Fatal(redact_ai_error(
            &format!("invalid OpenAI Responses JSON: {e}"),
            cfg,
        ))
    })?;

    let text = extract_openai_responses_text(&data);
    let input_tokens = data.pointer("/usage/input_tokens").and_then(Value::as_u64);
    let output_tokens = data.pointer("/usage/output_tokens").and_then(Value::as_u64);
    let model_used = data
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.model.trim())
        .to_string();

    let finish_reason = data
        .pointer("/incomplete_details/reason")
        .or_else(|| data.get("status"))
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(BuiltinLlmResponse {
        text,
        model_used,
        input_tokens,
        output_tokens,
        latency_ms: start.elapsed().as_millis() as u64,
        finish_reason,
    })
}

fn attempt_anthropic(
    client: &Client,
    cfg: &AiConfig,
    endpoint: &str,
    system_prompt: &str,
    user_prompt: &str,
    start: Instant,
) -> std::result::Result<BuiltinLlmResponse, AttemptError> {
    let headers =
        build_anthropic_headers(cfg).map_err(|e| AttemptError::Config(e.to_string()))?;
    let max_tokens = cfg.max_output_tokens.unwrap_or(8192);
    let mut body = json!({
        "model": claude_http_model(&cfg.model),
        "max_tokens": max_tokens,
        "messages": [
            { "role": "user", "content": user_prompt }
        ],
    });
    if !system_prompt.trim().is_empty() {
        body["system"] = json!(system_prompt);
    }

    let (status, resp_headers, resp_body) =
        send_post_json(client, endpoint, headers, &[], &body, "Anthropic", cfg)?;
    if !status.is_success() {
        return Err(classify_http_failure(
            "Anthropic",
            status,
            &resp_headers,
            &resp_body,
            cfg,
        ));
    }

    let data: Value = serde_json::from_str(&resp_body).map_err(|e| {
        AttemptError::Fatal(redact_ai_error(
            &format!("invalid Anthropic JSON response: {e}"),
            cfg,
        ))
    })?;

    let text = extract_anthropic_text(&data);
    let input_tokens = data.pointer("/usage/input_tokens").and_then(Value::as_u64);
    let output_tokens = data.pointer("/usage/output_tokens").and_then(Value::as_u64);
    let model_used = data
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| claude_http_model(&cfg.model))
        .to_string();

    let finish_reason = data
        .get("stop_reason")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(BuiltinLlmResponse {
        text,
        model_used,
        input_tokens,
        output_tokens,
        latency_ms: start.elapsed().as_millis() as u64,
        finish_reason,
    })
}

fn attempt_gemini(
    client: &Client,
    cfg: &AiConfig,
    endpoint: &str,
    system_prompt: &str,
    user_prompt: &str,
    start: Instant,
) -> std::result::Result<BuiltinLlmResponse, AttemptError> {
    let headers = build_gemini_headers(cfg).map_err(|e| AttemptError::Config(e.to_string()))?;
    let max_output_tokens = cfg.max_output_tokens.unwrap_or(8192);
    let mut body = json!({
        "contents": [
            { "role": "user", "parts": [{ "text": user_prompt }] }
        ],
        "generationConfig": {
            "maxOutputTokens": max_output_tokens,
        },
    });
    if !system_prompt.trim().is_empty() {
        body["systemInstruction"] = json!({
            "parts": [{ "text": system_prompt }]
        });
    }

    let mut query: Vec<(&str, &str)> = Vec::new();
    let api_key = cfg.api_key.trim();
    if !api_key.is_empty() {
        query.push(("key", api_key));
    }

    let (status, resp_headers, resp_body) =
        send_post_json(client, endpoint, headers, &query, &body, "Gemini", cfg)?;
    if !status.is_success() {
        return Err(classify_http_failure(
            "Gemini",
            status,
            &resp_headers,
            &resp_body,
            cfg,
        ));
    }

    let data: Value = serde_json::from_str(&resp_body).map_err(|e| {
        AttemptError::Fatal(redact_ai_error(
            &format!("invalid Gemini JSON response: {e}"),
            cfg,
        ))
    })?;

    let text = extract_gemini_text(&data);
    if text.is_empty() {
        if let Some(reason) = data
            .pointer("/promptFeedback/blockReason")
            .and_then(Value::as_str)
        {
            return Err(AttemptError::Fatal(format!(
                "Gemini blocked prompt (blockReason={reason})"
            )));
        }
    }
    let input_tokens = data
        .pointer("/usageMetadata/promptTokenCount")
        .and_then(Value::as_u64);
    let output_tokens = data
        .pointer("/usageMetadata/candidatesTokenCount")
        .and_then(Value::as_u64);
    let model_used = data
        .get("modelVersion")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.model.trim())
        .to_string();
    let finish_reason = data
        .pointer("/candidates/0/finishReason")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(BuiltinLlmResponse {
        text,
        model_used,
        input_tokens,
        output_tokens,
        latency_ms: start.elapsed().as_millis() as u64,
        finish_reason,
    })
}

fn send_post_json(
    client: &Client,
    endpoint: &str,
    headers: HeaderMap,
    query: &[(&str, &str)],
    body: &Value,
    label: &str,
    cfg: &AiConfig,
) -> std::result::Result<(reqwest::StatusCode, HeaderMap, String), AttemptError> {
    let mut req = client.post(endpoint).headers(headers).json(body);
    if !query.is_empty() {
        req = req.query(query);
    }
    let res = req.send().map_err(|e| AttemptError::Retryable {
        message: format_transport_error(label, e, cfg),
        retry_after: None,
    })?;
    let status = res.status();
    let resp_headers = res.headers().clone();
    let resp_body = res.text().map_err(|e| AttemptError::Retryable {
        message: format_transport_error(label, e, cfg),
        retry_after: None,
    })?;
    Ok((status, resp_headers, resp_body))
}

fn classify_http_failure(
    label: &str,
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &str,
    cfg: &AiConfig,
) -> AttemptError {
    let message = format_http_error(label, status, body, cfg);
    if is_retryable_status(status) {
        AttemptError::Retryable {
            message,
            retry_after: parse_retry_after_header(headers),
        }
    } else {
        AttemptError::Fatal(message)
    }
}

fn text_from_content_value(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str().filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    value.as_array().and_then(|parts| {
        let joined: String = parts
            .iter()
            .filter_map(|p| {
                p.get("text")
                    .or_else(|| p.get("content"))
                    .or_else(|| p.get("output_text"))
                    .and_then(Value::as_str)
            })
            .collect();
        (!joined.is_empty()).then_some(joined)
    })
}

fn extract_openai_completions_text(data: &Value) -> String {
    data.pointer("/choices/0/message/content")
        .and_then(text_from_content_value)
        .or_else(|| {
            data.pointer("/choices/0/text")
                .and_then(text_from_content_value)
        })
        .or_else(|| data.get("content").and_then(text_from_content_value))
        .unwrap_or_default()
}

fn extract_openai_responses_text(data: &Value) -> String {
    if let Some(s) = data
        .get("output_text")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return s.to_string();
    }
    if let Some(output) = data.get("output").and_then(Value::as_array) {
        let mut texts = Vec::new();
        for item in output {
            if let Some(content) = item.get("content").and_then(Value::as_array) {
                for part in content {
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        texts.push(t);
                    }
                }
            }
        }
        if !texts.is_empty() {
            return texts.join("");
        }
    }
    String::new()
}

fn extract_anthropic_text(data: &Value) -> String {
    let Some(blocks) = data.get("content").and_then(Value::as_array) else {
        return String::new();
    };
    let text_blocks: Vec<&str> = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    if !text_blocks.is_empty() {
        return text_blocks.join("");
    }
    blocks
        .iter()
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("")
}

fn extract_gemini_text(data: &Value) -> String {
    data.pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbx_candidate_dirs_cover_macos_and_windows_paths() {
        let mac = dbx_candidate_dirs_from(
            true,
            false,
            None,
            Some(PathBuf::from("/Users/alice")),
            None,
            None,
        );
        assert_eq!(
            mac,
            vec![
                PathBuf::from("/Users/alice/Library/Application Support/com.dbx.app"),
                PathBuf::from("/Users/alice/.dbx-web"),
                PathBuf::from("/Users/alice/.dbx"),
            ]
        );

        let win = dbx_candidate_dirs_from(
            false,
            true,
            None,
            Some(PathBuf::from(r"C:\Users\alice")),
            Some(PathBuf::from(r"C:\Users\alice\AppData\Roaming")),
            Some(PathBuf::from(r"C:\Users\alice\AppData\Local")),
        );
        assert_eq!(
            win,
            vec![
                PathBuf::from(r"C:\Users\alice\AppData\Roaming").join("com.dbx.app"),
                PathBuf::from(r"C:\Users\alice\AppData\Local").join("com.dbx.app"),
                PathBuf::from(r"C:\Users\alice").join(".dbx-web"),
                PathBuf::from(r"C:\Users\alice").join(".dbx"),
            ]
        );
    }
}
