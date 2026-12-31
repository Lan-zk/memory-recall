//! Core storage, FTS5 search, redaction, adapters, transfer, memory curation,
//! read-only SQL console, markdown sync, and agent connect engine for `memory-recall`.

rust_i18n::i18n!("locales", fallback = "en");

pub mod adapters;
pub mod ai_provider;
pub mod anchors;
pub mod auto_organize;
pub mod config;
pub mod connect;
pub mod connect_guide;
pub mod db;
pub mod distill;
pub mod error;
pub mod handoff_ai;
pub mod i18n;
pub mod markdown_sync;
pub mod memory_mgr;
pub mod models;
pub mod native_memories;
pub mod organizer;
pub mod redact;
pub mod sql_exec;
pub mod sync;
pub mod text;
pub mod tokenizer;
pub mod transfer;
pub mod uninstall;
pub mod updater;
pub mod watcher;

pub use adapters::generic::{discover_by_needle, NeedleMatch};
pub use adapters::{AdapterRoots, NativeMemoryRoots};
pub use ai_provider::{
    default_endpoint_for_provider, discover_and_import_dbx_configs, discover_cc_switch_configs,
    discover_magpie_configs, fetch_ai_models, invoke_builtin_llm, mask_api_key, merge_ai_configs,
    parse_dbx_ai_configs_json, parse_magpie_providers_json, ExternalAiImportReport,
    ExternalAiImportSkipped,
    redact_ai_error, resolve_completion_endpoint, resolve_model_list_endpoint, test_ai_connection,
    uses_anthropic_messages_api, AiApiStyle, AiAuthMethod, AiConfig, AiConfigItem,
    AiConnectionTestResult, AiModelListItem, AiProvider, AiReasoningLevel, BuiltinLlmResponse,
    DbxImportReport, DEFAULT_MAX_RETRIES, MAGPIE_GATEWAY_IMPORT_ID, MAX_MAX_RETRIES,
};
pub use anchors::{
    audit_project_memories, evaluate_anchors, evaluate_anchors_cached, find_git_worktree_root,
    format_anchor_scope, ground_anchors, parse_anchor_spec, text_has_anchor_hints,
    AnchorEvalCache, AnchorGroundingContext, MemoryAuditItem, MemoryAuditReport, MAX_CARD_ANCHORS,
};
pub use auto_organize::{
    evaluate_auto_organize_candidates, get_daily_organize_usage, get_organize_watermark,
    is_quota_or_auth_error, list_organize_runs, resolve_auto_organize_ai_config,
    clear_project_retry_backoff, retry_auto_organize_project,
    retry_auto_organize_project_with_builtin_invoker, rollback_organize_run_brief,
    rollback_organize_run_l0_only,
    run_auto_organize_tick, run_auto_organize_tick_with_builtin_invoker,
    run_auto_organize_tick_with_runner, try_acquire_organize_lock, AutoOrganizeTickReport,
    DailyOrganizeUsage, OrganizeLockGuard, OrganizeRunRecord, OrganizeWatermarkRecord,
    ProjectDeltaCandidate,
};
pub use config::{
    atomic_write, backup_file, backup_sqlite_file, clear_dev_home_override, clone_home_for_dev,
    configure_background_command, dev_home_override_path, is_process_alive,
    read_active_dev_home_override, read_active_dev_home_override_with, write_dev_home_override,
    AppConfig, AutoOrganizeConfig, AutoOrganizeMode, AutoOrganizeScope, CustomProjectConfig,
    CustomSourceConfig, DevCloneReport, DevHomeOverride, MemoryHome, OrganizeEngine,
    OrganizePreferences, UiPreferences, UpdateSource, DEFAULT_DEV_HOME_DIR_NAME,
    DEV_HOME_OVERRIDE_FILE_NAME, MEMORY_RECALL_DEV_ENV, MEMORY_RECALL_HOME_ENV,
};
pub use connect::{
    apply_mcp_patch, cleanup_stale_prod_mrecall_backup, detect_agents, ensure_stable_mrecall_link,
    format_hook_command, format_hook_command_for, format_hook_command_for_agent,
    has_prod_mrecall_backup, install_skill, list_hooks, preview_mcp_patch,
    refresh_agent_hook_binary, remove_mcp_config, remove_skill, restore_dev_agent_routing,
    set_hook_enabled, set_hook_enabled_with_bin, set_hook_enabled_with_options,
    stable_mrecall_binary_path, test_agent_mcp_connection, test_mcp_binary, DevAgentRoutingGuard,
    DevRoutingRestoreReport, HomePaths,
};
pub use connect_guide::{
    build_connect_guide, ConnectGuide, GENERIC_AGENT,
};
pub use db::{MemoryDb, LIVE_SIGNAL_FILE_NAME};
pub use distill::{build_agent_summary_prompt, distill_project_memories, is_candidate_noise};
pub use error::{MemoryError, Result};
pub use handoff_ai::{
    build_handoff_cli_command_spec, classify_origin_path, describe_handoff_ai_engine,
    extract_handoff_cli_markdown, generate_ai_handoff_summary,
    generate_ai_handoff_summary_with_executors, resolve_handoff_ai_engine, HandoffAiEngineChoice,
    HandoffSummaryRequest, HandoffSummaryResult, OriginPathKind,
};
pub use i18n::{
    current_app_locale, parse_language_preference, resolve_locale, resolve_system_locale,
    set_app_locale, AppLocale, LanguagePreference,
};
pub use markdown_sync::{has_static_ai_memory_sync, sync_project_markdown};
pub use memory_mgr::{
    approve_memory, archive_memory, backfill_project_anchors, bulk_resolve_legacy_pending,
    delete_memory, find_similar_memories, get_memory, get_project_context,
    get_project_context_for_cwd, get_project_context_with_options, invalidate_memory,
    list_memories, propose_memory, prune_noise_memories, read_l0, resolve_conflict,
    search_memories, supersede_memory, update_memory_anchors, upsert_memory, write_l0,
    MEMORY_GUARDRAIL_NOTICE, MEMORY_GUARDRAIL_NOTICE_ZH,
};
pub use models::*;
pub use native_memories::{
    adopt_native_memory, dismiss_native_memory, get_native_memory, list_native_memories,
    sync_native_memories, NativeMemoryRecord, NativeMemorySyncStats,
};
pub use organizer::{
    build_cli_command_spec, build_organize_prompt, detect_cli_agents, parse_agent_organize_output,
    preview_organize_scope, run_agent_organize, run_agent_organize_with_runner,
    run_builtin_organize, run_builtin_organize_with_invoker, run_organize_with_config,
    CliAgentInfo, CliCommandSpec, CliLaunchKind, CliRunnerOutput, OrganizePreview,
    OrganizeProgress, OrganizeRequest, OrganizeResult, OrganizeStage, OrganizeWriteMode,
    OrganizedCardPreview, ParsedOrganizeCard, ParsedOrganizeOutput, CLAUDE_ORGANIZE_SYSTEM_PROMPT,
};
pub use redact::{contains_secret, redact_secrets, redact_secrets_cow, redact_with_count};
pub use sql_exec::{describe_schema, execute_readonly_sql, DEFAULT_ROW_LIMIT, MAX_ROW_LIMIT};
pub use sync::{sync_all, sync_changed_paths, sync_source};
pub use text::{
    canonical_project_from_path, compact_whitespace, detect_caller_agent_from_env,
    detect_caller_agent_from_lookup, encode_claude_project_dir, estimate_tokens, is_cjk,
    is_noise_project_path, is_orca_bot_env, is_orca_bot_env_lookup, is_orca_bot_path,
    is_orca_bot_project, is_subagent_session_id, is_synthetic_user_text,
    normalize_caller_agent, normalize_timestamp, now_iso_and_epoch,
    orca_bot_slug, parse_date_bound, project_name_from_path, read_orca_bot_display_name,
    resolve_project_key, slice_chars, slugify, snippet_around, truncate_chars,
    ORCA_BOTS_GROUP_FILTER, ORCA_BOT_PROJECT_PREFIX,
};
pub use tokenizer::{build_fts_query, build_fts_query_any, tokenize_for_fts};
pub use transfer::{
    build_handoff_draft, delete_handoff, format_terminal_launch_command, launch_resume_in_terminal,
    list_handoffs, migrate_session_native, migrate_session_native_with_options, save_handoff,
    set_handoff_active_next, target_migration_support, TargetRoots,
};
pub use uninstall::{
    execute_uninstall, inspect_uninstall_plan, UninstallAgentItem, UninstallOptions, UninstallPlan,
    UninstallReport,
};
pub use updater::{
    apply_staged_update_and_relaunch, check_for_update, check_for_update_from_candidates,
    check_for_update_from_url, check_for_update_with_source, download_and_verify_update,
    is_newer_version, open_url_in_browser, parse_sha256sums, select_release_asset_for_platform,
    ReleaseAssetInfo, StagedUpdate, UpdateApplyOutcome, UpdateCheckResult, UpdateDownloadProgress,
    UpdateInfo, CURRENT_APP_VERSION, UPDATE_CNB_REPO, UPDATE_GITHUB_REPO,
};
pub use watcher::{is_db_signal_path, MemoryWatcher};
