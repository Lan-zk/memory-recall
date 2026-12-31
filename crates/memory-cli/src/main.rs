mod cli;
mod output;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use clap::ArgMatches;
use memory_core::adapters::generic::{import_generic_file, save_turn, sync_generic_path};
use memory_core::{
    adopt_native_memory, apply_mcp_patch, approve_memory, archive_memory, audit_project_memories,
    backfill_project_anchors, build_connect_guide, build_handoff_draft, clone_home_for_dev,
    delete_memory, describe_schema, detect_agents, detect_caller_agent_from_env,
    discover_by_needle, distill_project_memories, estimate_tokens,
    evaluate_auto_organize_candidates, execute_readonly_sql, execute_uninstall,
    find_git_worktree_root, find_similar_memories, format_anchor_scope, get_daily_organize_usage,
    get_memory, get_project_context, get_project_context_for_cwd,
    get_project_context_with_options, ground_anchors, has_prod_mrecall_backup,
    inspect_uninstall_plan, install_skill, invalidate_memory, is_noise_project_path,
    is_orca_bot_env, is_orca_bot_path, is_orca_bot_project, list_handoffs, list_hooks,
    list_memories, list_native_memories, list_organize_runs, migrate_session_native,
    normalize_caller_agent, now_iso_and_epoch, parse_anchor_spec, parse_date_bound,
    preview_mcp_patch, preview_organize_scope, propose_memory, prune_noise_memories,
    read_active_dev_home_override, read_l0, redact_secrets, redact_with_count, resolve_conflict,
    resolve_project_key, restore_dev_agent_routing, rollback_organize_run_brief,
    run_agent_organize, run_auto_organize_tick, save_handoff, search_memories, set_hook_enabled,
    set_hook_enabled_with_options, stable_mrecall_binary_path, sync_all, sync_changed_paths,
    sync_native_memories, sync_project_markdown, sync_source, test_mcp_binary, upsert_memory,
    write_l0, AdapterRoots,
    AppConfig,
    AutoOrganizeTickReport, ConflictResolution, ConnectScope, HandoffDraftRequest, HomePaths,
    MemoryDb, MemoryHome, MemoryInput, MemoryWatcher, MigrationRequest, NewCacheEvent,
    OrganizeRequest, OrganizeWriteMode, SaveHandoffRequest, SearchHit, SearchQuery, SessionFilter,
    SourceKind, TargetRoots, UninstallOptions, MEMORY_GUARDRAIL_NOTICE,
};
use memory_mcp::{run_stdio, McpScope};
use serde_json::{json, Value};

fn main() -> Result<()> {
    let matches = cli::build_cli().get_matches();
    let json_mode = matches.get_flag("json");
    let home = match matches.get_one::<String>("home") {
        Some(p) => MemoryHome::from_path(p),
        None => MemoryHome::resolve()?,
    };
    let global_project = matches.get_one::<String>("project").map(|s| s.as_str());
    let all_projects = matches.get_flag("all-projects");
    let caller = resolve_cli_caller(&matches);

    match matches.subcommand() {
        Some(("mcp", _)) => {
            let scope = match global_project {
                Some(p) => McpScope::from_project_arg(p),
                None => McpScope::Archive,
            };
            run_stdio(&home, scope)?;
        }
        Some(("sync", sub)) => cmd_sync(&home, sub, json_mode)?,
        Some(("watch", sub)) => cmd_watch(&home, sub)?,
        Some(("discover", sub)) => cmd_discover(sub, json_mode)?,
        Some(("register", sub)) => cmd_register(&home, sub, json_mode)?,
        Some(("import", sub)) => cmd_import(&home, sub, json_mode)?,
        Some(("save", sub)) => cmd_save(&home, global_project, sub, &caller, json_mode)?,
        Some(("search", sub)) => {
            cmd_search(&home, global_project, all_projects, sub, &caller, json_mode)?
        }
        Some(("overview", sub)) => {
            cmd_overview(&home, global_project, all_projects, sub, &caller, json_mode)?
        }
        Some(("session", sub)) => {
            cmd_session(&home, global_project, all_projects, sub, &caller, json_mode)?
        }
        Some(("handoff", sub)) => {
            cmd_handoff(&home, global_project, all_projects, sub, &caller, json_mode)?
        }
        Some(("transfer", sub)) => cmd_transfer(&home, sub, json_mode)?,
        Some(("context", sub)) => cmd_context(&home, global_project, sub, &caller, json_mode)?,
        Some(("memory", sub)) => {
            cmd_memory(&home, global_project, all_projects, sub, &caller, json_mode)?
        }
        Some(("describe", _)) => cmd_describe(&home, &caller, json_mode)?,
        Some(("sql", sub)) => cmd_sql(&home, global_project, all_projects, sub, &caller, json_mode)?,
        Some(("sync-md", sub)) => cmd_sync_md(&home, global_project, sub, json_mode)?,
        Some(("connect", sub)) => cmd_connect(&home, sub, json_mode)?,
        Some(("hook", sub)) => cmd_hook(&home, global_project, sub)?,
        Some(("install-hooks", sub)) => cmd_install_hooks(&home, sub, json_mode)?,
        Some(("uninstall", sub)) => cmd_uninstall(&home, sub, json_mode)?,
        Some(("distill", sub)) => cmd_distill(&home, global_project, sub, &caller, json_mode)?,
        Some(("organize", sub)) => cmd_organize(&home, global_project, sub, json_mode)?,
        Some(("native-memories", sub)) => {
            cmd_native_memories(&home, global_project, all_projects, sub, &caller, json_mode)?
        }
        Some(("cache-stats", sub)) => cmd_cache_stats(&home, global_project, sub, json_mode)?,
        Some(("dev", sub)) => cmd_dev(&home, sub, json_mode)?,
        _ => unreachable!("subcommand_required is set"),
    }
    Ok(())
}

fn resolve_cli_caller(matches: &ArgMatches) -> String {
    if let Some(raw) = matches.get_one::<String>("caller") {
        normalize_caller_agent(Some(raw), "cli")
    } else {
        detect_caller_agent_from_env()
    }
}

fn resolve_project_name(raw: Option<&str>) -> String {
    if let Some(arg) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        return resolve_project_key(arg);
    }
    std::env::current_dir()
        .map(|d| resolve_project_key(&d.to_string_lossy()))
        .unwrap_or_else(|_| "general".to_string())
}

fn resolve_optional_project_name(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|arg| resolve_project_name(Some(arg)))
}

fn is_user_home_dir(cwd: &Path) -> bool {
    let cwd_canon = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let check = |cand: PathBuf| {
        let cand_canon = std::fs::canonicalize(&cand).unwrap_or(cand);
        cwd_canon == cand_canon
    };
    if check(HomePaths::default_local().home_dir) {
        return true;
    }
    for key in ["HOME", "USERPROFILE"] {
        if let Some(val) = std::env::var_os(key).filter(|v| !v.is_empty()) {
            if check(PathBuf::from(val)) {
                return true;
            }
        }
    }
    false
}

fn resolve_scoped_project(
    db: &MemoryDb,
    global_project: Option<&str>,
    all_projects: bool,
) -> Option<String> {
    if all_projects {
        return None;
    }
    if let Some(explicit) = resolve_optional_project_name(global_project) {
        return Some(explicit);
    }
    let cwd = std::env::current_dir().ok()?;
    if cwd.parent().is_none() || is_user_home_dir(&cwd) {
        return None;
    }
    let cwd_str = cwd.to_string_lossy();
    if is_noise_project_path(&cwd_str) {
        return None;
    }
    let candidate = resolve_project_key(&cwd_str);
    db.resolve_known_project_key(&candidate).ok().flatten()
}

fn current_binary_path() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "mrecall".to_string())
}

fn read_text_or_stdin(opt: Option<&str>) -> Result<String> {
    match opt {
        Some("-") | None => {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf)?;
            Ok(buf)
        }
        Some(s) => Ok(s.to_string()),
    }
}

fn read_body_arg(s: &ArgMatches) -> Result<String> {
    if let Some(path) = s.get_one::<String>("body-file") {
        if path == "-" {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf)?;
            return Ok(buf);
        }
        return std::fs::read_to_string(path)
            .with_context(|| format!("failed reading --body-file {path}"));
    }
    read_text_or_stdin(s.get_one::<String>("body").map(String::as_str))
}

fn parse_csv_strings(opt: Option<&String>) -> Vec<String> {
    opt.map(|s| {
        s.split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()
    })
    .unwrap_or_default()
}

fn parse_csv_i64(opt: Option<&String>) -> Result<Vec<i64>> {
    let mut out = Vec::new();
    for item in parse_csv_strings(opt) {
        let val: i64 = item
            .parse()
            .with_context(|| format!("invalid event id: {item}"))?;
        out.push(val);
    }
    Ok(out)
}

fn cmd_sync(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    let cfg = home.load_config()?;
    let roots = AdapterRoots::default_local();

    if let Some(src_name) = sub.get_one::<String>("source") {
        let kind = SourceKind::parse(src_name)
            .with_context(|| format!("unknown source: {src_name}"))?;
        let stats = sync_source(&db, &roots, kind, &cfg)?;
        if json_mode {
            output::print_json(&stats)?;
        } else {
            println!(
                "Synced {}: scanned={} skipped={} +{} ignored={}",
                stats.source,
                stats.files_scanned,
                stats.files_skipped,
                stats.events_inserted,
                stats.events_ignored
            );
            for w in &stats.warnings {
                println!("  warn: {w}");
            }
        }
        return Ok(());
    }

    let report = sync_all(&db, &roots, &cfg)?;
    if json_mode {
        output::print_json(&report)?;
    } else {
        output::print_sync_report(&report);
    }
    Ok(())
}

fn cmd_watch(home: &MemoryHome, sub: &ArgMatches) -> Result<()> {
    let debounce_ms = *sub.get_one::<u64>("debounce-ms").unwrap_or(&800);
    let roots = AdapterRoots::default_local();
    let mut dirs = roots.watch_dirs();

    let db = MemoryDb::open_home(home)?;
    if let Ok(reg) = db.list_registered_sources() {
        for r in reg {
            let p = PathBuf::from(&r.path);
            let dir = if p.is_file() {
                p.parent().map(Path::to_path_buf).unwrap_or(p)
            } else {
                p
            };
            dirs.push(dir);
        }
    }
    drop(db);

    let home_clone = home.clone();
    let roots_clone = roots.clone();
    let mut cached_db: Option<MemoryDb> = None;
    let watcher = MemoryWatcher::start(dirs, Duration::from_millis(debounce_ms), move |paths| {
        if cached_db.is_none() {
            cached_db = MemoryDb::open_home(&home_clone).ok();
        }
        if let (Some(db), Ok(cfg)) = (cached_db.as_ref(), home_clone.load_config()) {
            match sync_changed_paths(db, &roots_clone, &cfg, &paths) {
                Ok(report) => {
                    println!(
                        "[watch] {} path(s) changed -> +{} inserted, {} ignored",
                        paths.len(),
                        report.total_inserted,
                        report.total_ignored
                    );
                }
                Err(e) => {
                    eprintln!("[watch] sync error: {e}");
                    cached_db = None;
                }
            }
        }
    })?;

    println!(
        "Watching {} directorie(s) (debounce={}ms). Press Ctrl-C to stop.",
        watcher.watched_dirs().len(),
        debounce_ms
    );
    for d in watcher.watched_dirs() {
        println!("  - {}", d.display());
    }
    loop {
        std::thread::park();
    }
}

fn parse_optional_date(opt: Option<&String>, flag: &str, end_of_day: bool) -> Result<Option<i64>> {
    let Some(raw) = opt else {
        return Ok(None);
    };
    parse_date_bound(raw, end_of_day)
        .map(Some)
        .with_context(|| format!("invalid {flag} date `{raw}` (expected YYYY-MM-DD or RFC3339)"))
}

fn is_subagent_session_id(session_id: &str) -> bool {
    let bare = session_id
        .split_once(':')
        .map(|(_, rest)| rest)
        .unwrap_or(session_id);
    bare.starts_with("sess_subagent_") || bare.starts_with("agent-")
}

fn cmd_discover(sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let home_paths = HomePaths::default_local();
    if let Some(needle) = sub.get_one::<String>("needle") {
        let days = *sub.get_one::<u64>("days").unwrap_or(&7);
        let matches = discover_by_needle(&home_paths.home_dir, needle, days, 20);
        if json_mode {
            output::print_json(&json!({
                "needle": needle,
                "days": days,
                "matches": matches,
            }))?;
        } else {
            output::print_needle_matches(needle, days, &matches);
        }
        return Ok(());
    }

    let roots = AdapterRoots::default_local();
    let agents = detect_agents(&home_paths);
    let mut entries: Vec<(&str, PathBuf)> = vec![
        ("claude", roots.claude_projects_dir.clone()),
        ("codex", roots.codex_sessions_dir.clone()),
        ("codex_archived", roots.codex_archived_sessions_dir.clone()),
        ("dsh", roots.dsh_sessions_dir.clone()),
        ("opencode", roots.opencode_db_path.clone()),
        ("opencode_storage", roots.opencode_storage_dir.clone()),
        ("antigravity", roots.antigravity_sessions_dir.clone()),
        ("zcode", roots.zcode_db_path.clone()),
        ("cursor", roots.cursor_workspace_storage_dir.clone()),
        ("gemini_cli", roots.gemini_cli_dir.clone()),
        ("workbuddy", roots.workbuddy_projects_dir.clone()),
        ("hermes", roots.hermes_db_path.clone()),
        ("pi", roots.pi_sessions_dir.clone()),
        ("omp", roots.omp_sessions_dir.clone()),
        ("grok_bot", roots.grok_bot_exports_dir.clone()),
    ];
    for d in &roots.antigravity_extra_dirs {
        entries.push(("antigravity_extra", d.clone()));
    }
    for d in &roots.qwen_work_dirs {
        entries.push(("qwen_work", d.clone()));
    }
    for d in &roots.trae_cn_capture_dirs {
        entries.push(("trae_cn", d.clone()));
    }

    let roots_info: Vec<Value> = entries
        .into_iter()
        .map(|(name, path)| {
            json!({
                "source": name,
                "path": path.to_string_lossy(),
                "exists": path.exists(),
            })
        })
        .collect();

    if json_mode {
        output::print_json(&json!({ "roots": roots_info, "agents": agents }))?;
    } else {
        println!("Session Roots:");
        for r in &roots_info {
            println!(
                "  {:<12} exists={:<5} {}",
                r["source"].as_str().unwrap_or(""),
                r["exists"].as_bool().unwrap_or(false),
                r["path"].as_str().unwrap_or("")
            );
        }
        println!("\nAgent Connect Status:");
        output::print_agents(&agents);
    }
    Ok(())
}

fn cmd_register(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let name = sub.get_one::<String>("name").unwrap();
    let path = sub.get_one::<String>("path").unwrap();
    let format = sub.get_one::<String>("format").unwrap();
    let db = MemoryDb::open_home(home)?;
    let rec = db.register_source(name, path, format)?;

    let sync_stats = if sub.get_flag("sync") {
        let st = sync_generic_path(&db, &rec.name, Path::new(&rec.path))?;
        let _ = db.mark_registered_source_synced(&rec.id, st.events_inserted);
        Some(st)
    } else {
        None
    };

    if json_mode {
        output::print_json(&json!({ "registered": rec, "sync": sync_stats }))?;
    } else {
        println!("Registered source `{}` ({}) -> {}", rec.name, rec.format, rec.path);
        if let Some(st) = sync_stats {
            println!("  Synced: +{} inserted, {} ignored", st.events_inserted, st.events_ignored);
        }
    }
    Ok(())
}

fn cmd_import(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let path_str = sub.get_one::<String>("path").unwrap();
    let source = sub.get_one::<String>("source").unwrap();
    let path = Path::new(path_str);
    let db = MemoryDb::open_home(home)?;

    if path.is_file() {
        let (inserted, ignored) = import_generic_file(&db, path, source)?;
        if json_mode {
            output::print_json(&json!({
                "source": source,
                "path": path_str,
                "events_inserted": inserted,
                "events_ignored": ignored,
            }))?;
        } else {
            println!("Imported {path_str} as `{source}`: +{inserted} inserted, {ignored} ignored");
        }
    } else {
        let stats = sync_generic_path(&db, source, path)?;
        if json_mode {
            output::print_json(&stats)?;
        } else {
            println!(
                "Imported dir {path_str} as `{source}`: scanned={} +{} inserted, {} ignored",
                stats.files_scanned, stats.events_inserted, stats.events_ignored
            );
            for w in &stats.warnings {
                println!("  warn: {w}");
            }
        }
    }
    Ok(())
}

fn cmd_save(
    home: &MemoryHome,
    global_project: Option<&str>,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let content = read_text_or_stdin(sub.get_one::<String>("content").map(String::as_str))?;
    let role = sub.get_one::<String>("role").unwrap();
    let source = sub.get_one::<String>("source").unwrap();
    let session_id = sub.get_one::<String>("session-id").map(String::as_str).unwrap_or("");
    let title = sub.get_one::<String>("title").map(String::as_str).unwrap_or("");
    let project_path = global_project
        .map(str::to_string)
        .unwrap_or_else(|| {
            std::env::current_dir()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
    let project = resolve_project_name(global_project);

    let db = MemoryDb::open_home(home)?;
    let uid = save_turn(&db, source, session_id, &project, &project_path, title, role, &content)?;
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l2".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: project.clone(),
        session_id: session_id.to_string(),
        session_title: title.to_string(),
        operation: "write".into(),
        action: "cli:save".into(),
        hit: true,
        items_returned: 1,
        tokens_served: 0,
        latency_ms: 0,
        detail: format!("role={role}"),
    });
    if json_mode {
        output::print_json(&json!({ "event_uid": uid, "project": project, "role": role }))?;
    } else {
        println!("Saved turn {uid} (project={project}, role={role})");
    }
    Ok(())
}

fn cmd_search(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let query_text = sub.get_one::<String>("query").unwrap();
    let tier = sub.get_one::<String>("tier").map(String::as_str).unwrap_or("all");
    let since_epoch = parse_optional_date(sub.get_one::<String>("since"), "--since", false)?;
    let until_epoch = parse_optional_date(sub.get_one::<String>("until"), "--until", true)?;
    let sort_by_time = sub
        .get_one::<String>("sort")
        .map(|s| s == "time")
        .unwrap_or(false);
    let limit = sub.get_one::<usize>("limit").copied().unwrap_or(20);
    let db = MemoryDb::open_home(home)?;
    let project = resolve_scoped_project(&db, global_project, all_projects);

    let search_l1 = tier == "all" || tier == "l1";
    let search_l2 = tier == "all" || tier == "l2";
    let start = Instant::now();
    let memory_hits = if search_l1 {
        search_memories(&db, query_text, project.as_deref(), None, None, limit.min(20))?
    } else {
        Vec::new()
    };
    let hits = if search_l2 {
        let q = SearchQuery {
            text: query_text.to_string(),
            source: sub.get_one::<String>("source").cloned(),
            project: project.clone(),
            role: sub.get_one::<String>("role").cloned(),
            since_epoch,
            until_epoch,
            include_private: sub.get_flag("include-private"),
            limit: Some(limit),
            sort_by_time,
            per_session: sub.get_one::<usize>("per-session").copied(),
        };
        db.search_events(&q)?
    } else {
        Vec::new()
    };
    let elapsed = start.elapsed().as_millis() as i64;
    let proj_s = project.clone().unwrap_or_default();
    if search_l1 && (!memory_hits.is_empty() || tier == "l1") {
        let (sid_hint, stitle_hint) = db
            .latest_session_for_project(&proj_s)
            .ok()
            .flatten()
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l1".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: proj_s.clone(),
            session_id: sid_hint,
            session_title: stitle_hint,
            operation: "read".into(),
            action: "cli:search".into(),
            hit: !memory_hits.is_empty(),
            items_returned: memory_hits.len() as i64,
            tokens_served: memory_hits.iter().map(|m| m.token_estimate).sum(),
            latency_ms: elapsed,
            detail: format!("memory_hits={} q={}", memory_hits.len(), query_text),
        });
    }
    if search_l2 {
        let (top_sid, top_title) = hits
            .first()
            .map(|h| (h.session_id.clone(), h.title.clone()))
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l2".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: proj_s,
            session_id: top_sid,
            session_title: top_title,
            operation: "read".into(),
            action: "cli:search".into(),
            hit: !hits.is_empty(),
            items_returned: hits.len() as i64,
            tokens_served: 0,
            latency_ms: elapsed,
            detail: format!("hits={} q={}", hits.len(), query_text),
        });
    }
    let hint = (memory_hits.is_empty() && hits.is_empty()).then(|| {
        "No matching L1 memory cards or L2 session events. Try broader keywords, `--all-projects`, or `mrecall memory list`."
    });
    if json_mode {
        let mut payload = json!({
            "query": query_text,
            "project": project,
            "tier": tier,
            "memory_count": memory_hits.len(),
            "memory_hits": memory_hits,
            "count": hits.len(),
            "hits": hits,
        });
        if let Some(h) = hint {
            payload["hint"] = json!(h);
        }
        output::print_json(&payload)?;
    } else {
        output::print_search_results(&memory_hits, &hits, hint);
    }
    Ok(())
}

fn cmd_overview(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let since_epoch = parse_optional_date(sub.get_one::<String>("since"), "--since", false)?;
    let until_epoch = parse_optional_date(sub.get_one::<String>("until"), "--until", true)?;
    let source = sub.get_one::<String>("source").cloned();
    let limit = *sub.get_one::<usize>("limit").unwrap_or(&20);
    let include_subagents = sub.get_flag("include-subagents");

    let db = MemoryDb::open_home(home)?;
    let project = resolve_scoped_project(&db, global_project, all_projects);
    let start = Instant::now();
    let stats = db.overview_stats()?;
    let mut projects = db.list_projects()?;
    projects.truncate(10);
    let fetch_limit = if include_subagents {
        limit
    } else {
        limit.saturating_mul(4).clamp(100, 1000)
    };
    let mut recent = db.list_sessions(&SessionFilter {
        source,
        project: project.clone(),
        since_epoch,
        until_epoch,
        include_private: false,
        include_subagents,
        limit: Some(fetch_limit),
        ..Default::default()
    })?;
    if !include_subagents {
        recent.retain(|s| !s.is_subagent && !is_subagent_session_id(&s.session_id));
    }
    recent.truncate(limit);
    let elapsed = start.elapsed().as_millis() as i64;
    let (top_sid, top_title) = recent
        .first()
        .map(|s| (s.session_id.clone(), s.title.clone()))
        .unwrap_or_default();
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l2".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: project.unwrap_or_default(),
        session_id: top_sid,
        session_title: top_title,
        operation: "read".into(),
        action: "cli:overview".into(),
        hit: !recent.is_empty(),
        items_returned: recent.len() as i64,
        tokens_served: 0,
        latency_ms: elapsed,
        detail: format!("sessions={}", recent.len()),
    });
    if json_mode {
        output::print_json(&json!({
            "stats": stats,
            "top_projects": projects,
            "recent_sessions": recent,
        }))?;
    } else {
        output::print_overview(&stats, &projects, &recent);
    }
    Ok(())
}

fn cmd_session(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    if let Some(("list", list_sub)) = sub.subcommand() {
        let project = resolve_scoped_project(&db, global_project, all_projects);
        let start = Instant::now();
        let sessions = db.list_sessions(&SessionFilter {
            source: list_sub.get_one::<String>("source").cloned(),
            project: project.clone(),
            starred_only: list_sub.get_flag("starred"),
            include_private: list_sub.get_flag("include-private"),
            query: list_sub.get_one::<String>("query").cloned(),
            limit: list_sub.get_one::<usize>("limit").copied(),
            ..Default::default()
        })?;
        let elapsed = start.elapsed().as_millis() as i64;
        let (top_sid, top_title) = sessions
            .first()
            .map(|s| (s.session_id.clone(), s.title.clone()))
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l2".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: project.unwrap_or_default(),
            session_id: top_sid,
            session_title: top_title,
            operation: "read".into(),
            action: "cli:session-list".into(),
            hit: !sessions.is_empty(),
            items_returned: sessions.len() as i64,
            tokens_served: 0,
            latency_ms: elapsed,
            detail: format!("sessions={}", sessions.len()),
        });
        if json_mode {
            output::print_json(&sessions)?;
        } else {
            output::print_session_list(&sessions);
        }
        return Ok(());
    }

    let Some(sid) = sub.get_one::<String>("session_id") else {
        let project = resolve_scoped_project(&db, global_project, all_projects);
        let start = Instant::now();
        let sessions = db.list_sessions(&SessionFilter {
            project: project.clone(),
            limit: Some(20),
            ..Default::default()
        })?;
        let elapsed = start.elapsed().as_millis() as i64;
        let (top_sid, top_title) = sessions
            .first()
            .map(|s| (s.session_id.clone(), s.title.clone()))
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l2".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: project.unwrap_or_default(),
            session_id: top_sid,
            session_title: top_title,
            operation: "read".into(),
            action: "cli:session-list".into(),
            hit: !sessions.is_empty(),
            items_returned: sessions.len() as i64,
            tokens_served: 0,
            latency_ms: elapsed,
            detail: format!("sessions={}", sessions.len()),
        });
        if json_mode {
            output::print_json(&sessions)?;
        } else {
            output::print_session_list(&sessions);
        }
        return Ok(());
    };

    let mut mutated = false;
    if sub.get_flag("star") {
        db.set_session_starred(sid, true)?;
        mutated = true;
    } else if sub.get_flag("unstar") {
        db.set_session_starred(sid, false)?;
        mutated = true;
    }
    if sub.get_flag("private") {
        db.set_session_private(sid, true)?;
        mutated = true;
    } else if sub.get_flag("public") {
        db.set_session_private(sid, false)?;
        mutated = true;
    }
    if let Some(tags_raw) = sub.get_one::<String>("tags") {
        let tags = parse_csv_strings(Some(tags_raw));
        db.set_session_tags(sid, &tags)?;
        mutated = true;
    }

    let start = Instant::now();
    let offset = *sub.get_one::<usize>("offset").unwrap_or(&0);
    let limit = *sub.get_one::<usize>("limit").unwrap_or(&100);
    let query_opt = sub.get_one::<String>("query").map(|s| s.to_lowercase());
    let (mut detail, total_matching) = if let Some(q) = query_opt {
        let mut d = db
            .get_session_detail(sid, 5000)?
            .with_context(|| format!("session not found: {sid}"))?;
        let around = *sub.get_one::<usize>("around").unwrap_or(&0);
        if around == 0 {
            d.events.retain(|e| {
                e.content.to_lowercase().contains(&q)
                    || e.raw_tool_summary.to_lowercase().contains(&q)
            });
        } else {
            let total = d.events.len();
            let mut keep = BTreeSet::new();
            for (idx, ev) in d.events.iter().enumerate() {
                if ev.content.to_lowercase().contains(&q)
                    || ev.raw_tool_summary.to_lowercase().contains(&q)
                {
                    let start = idx.saturating_sub(around);
                    let end = (idx + around).min(total.saturating_sub(1));
                    for k in start..=end {
                        keep.insert(k);
                    }
                }
            }
            d.events = d
                .events
                .into_iter()
                .enumerate()
                .filter_map(|(idx, ev)| keep.contains(&idx).then_some(ev))
                .collect();
        }
        let total = d.events.len();
        d.events = d.events.into_iter().skip(offset).take(limit).collect();
        (d, total)
    } else {
        let (session, total, events) = db
            .get_session_events_page(sid, offset, limit)?
            .with_context(|| format!("session not found: {sid}"))?;
        (memory_core::SessionDetail { session, events }, total)
    };
    let session_title_for_ev = detail.session.title.clone();
    let _ = &mut detail;
    let elapsed = start.elapsed().as_millis() as i64;
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l2".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: detail.session.project.clone(),
        session_id: sid.to_string(),
        session_title: session_title_for_ev,
        operation: "read".into(),
        action: "cli:session".into(),
        hit: !detail.events.is_empty(),
        items_returned: detail.events.len() as i64,
        tokens_served: 0,
        latency_ms: elapsed,
        detail: format!("session={sid} events={}", detail.events.len()),
    });

    if json_mode {
        output::print_json(&json!({
            "mutated": mutated,
            "total_matching": total_matching,
            "offset": offset,
            "detail": detail,
        }))?;
    } else {
        output::print_session_detail(&detail, total_matching, offset);
    }
    Ok(())
}

fn cmd_handoff(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    if let Some(("list", _)) = sub.subcommand() {
        let proj = resolve_scoped_project(&db, global_project, all_projects);
        let start = Instant::now();
        let handoffs = list_handoffs(&db, proj.as_deref())?;
        let elapsed = start.elapsed().as_millis() as i64;
        let proj_s = proj.clone().unwrap_or_default();
        let (sid, stitle) = db
            .latest_session_for_project(&proj_s)
            .ok()
            .flatten()
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l1".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: proj_s,
            session_id: sid,
            session_title: stitle,
            operation: "read".into(),
            action: "cli:handoff-list".into(),
            hit: !handoffs.is_empty(),
            items_returned: handoffs.len() as i64,
            tokens_served: 0,
            latency_ms: elapsed,
            detail: format!("handoffs={}", handoffs.len()),
        });
        if json_mode {
            output::print_json(&handoffs)?;
        } else {
            output::print_handoffs(&handoffs);
        }
        return Ok(());
    }

    let target = sub
        .get_one::<String>("target")
        .context("--target <agent> is required (or use `mrecall handoff list`)")?;
    let project = resolve_project_name(global_project);
    let req = HandoffDraftRequest {
        project: project.clone(),
        title: sub.get_one::<String>("title").cloned(),
        target_agent: target.to_string(),
        session_ids: parse_csv_strings(sub.get_one::<String>("sessions")),
        event_ids: parse_csv_i64(sub.get_one::<String>("events"))?,
        memory_ids: parse_csv_strings(sub.get_one::<String>("memories")),
        next_steps: sub.get_one::<String>("next-steps").cloned(),
        include_open_questions: sub.get_flag("open-questions"),
    };
    let start = Instant::now();
    let draft = build_handoff_draft(&db, &req)?;
    let (sid, stitle) = db
        .latest_session_for_project(&project)
        .ok()
        .flatten()
        .unwrap_or_default();
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l1".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: project.clone(),
        session_id: sid,
        session_title: stitle,
        operation: "write".into(),
        action: "cli:handoff".into(),
        hit: true,
        items_returned: 1,
        tokens_served: draft.token_estimate as i64,
        latency_ms: start.elapsed().as_millis() as i64,
        detail: format!("target={target}"),
    });

    if sub.get_flag("save") || sub.get_flag("active") || sub.get_one::<String>("write-repo").is_some() {
        let saved = save_handoff(
            &db,
            home,
            &SaveHandoffRequest {
                draft,
                set_active_next: sub.get_flag("active"),
                write_repo_file: sub.get_one::<String>("write-repo").cloned(),
            },
        )?;
        if json_mode {
            output::print_json(&saved)?;
        } else {
            println!("Saved handoff {} (active={})", saved.id, saved.is_active_next);
            if let Some(ref bp) = saved.backup_path {
                println!("  Backup: {bp}");
            }
            println!("\n{}", saved.content_md);
        }
    } else if json_mode {
        output::print_json(&draft)?;
    } else {
        println!(
            "# Draft (not saved — pass --save to persist) [tokens ~{}, redacted={}]\n",
            draft.token_estimate, draft.redacted_count
        );
        println!("{}", draft.content_md);
    }
    Ok(())
}

fn cmd_transfer(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let session_id = sub.get_one::<String>("session_id").unwrap();
    let target_agent = sub.get_one::<String>("to").unwrap();
    let event_ids_vec = parse_csv_i64(sub.get_one::<String>("events"))?;
    let selected_event_ids = if event_ids_vec.is_empty() {
        None
    } else {
        Some(event_ids_vec)
    };
    let execute = sub.get_flag("execute");
    let db = MemoryDb::open_home(home)?;
    let targets = TargetRoots::default_local();

    if !execute {
        let detail = db
            .get_session_detail(session_id, 5000)?
            .with_context(|| format!("session not found: {session_id}"))?;
        let mut events_to_write = 0usize;
        let mut secrets_redacted = 0usize;
        for ev in &detail.events {
            if let Some(ref ids) = selected_event_ids {
                if !ids.contains(&ev.id) {
                    continue;
                }
            }
            if !matches!(ev.role.as_str(), "user" | "assistant" | "summary") {
                continue;
            }
            let (_, cnt) = redact_with_count(&ev.content);
            secrets_redacted += cnt;
            events_to_write += 1;
        }
        let target_norm = target_agent.to_ascii_lowercase();
        let (support, _target_path, warning) = memory_core::target_migration_support(
            &targets,
            &target_norm,
            &detail.session.project,
            &detail.session.project_path,
        );
        let preview = json!({
            "dry_run": true,
            "source_session_id": session_id,
            "target_agent": target_norm,
            "support": support,
            "events_to_write": events_to_write,
            "secrets_redacted": secrets_redacted,
            "warning": warning,
            "note": "Pass --execute to back up target and write the redacted native session.",
        });
        if json_mode {
            output::print_json(&preview)?;
        } else {
            println!("Transfer dry-run: {session_id} -> {target_norm} ({support:?})");
            println!("  Events to write: {events_to_write}  Secrets redacted: {secrets_redacted}");
            println!("  Pass --execute to perform backup + native migration.");
        }
        return Ok(());
    }

    let res = migrate_session_native(
        &db,
        home,
        &targets,
        &MigrationRequest {
            session_id: session_id.to_string(),
            target_agent: target_agent.to_string(),
            selected_event_ids,
            force_new: sub.get_flag("force-new"),
            allow_experimental: sub.get_flag("allow-experimental"),
        },
    )?;
    if json_mode {
        output::print_json(&res)?;
    } else {
        println!(
            "Migrated {} -> {} (reused={}, events={}, redacted={})",
            res.source_session_id,
            res.target_agent,
            res.reused,
            res.events_written,
            res.secrets_redacted
        );
        println!("  Target: {}", res.target_path);
        println!("  Resume: {}", res.resume_command);
        if let Some(ref bp) = res.backup_path {
            println!("  Backup: {bp}");
        }
        for w in &res.warnings {
            println!("  warn: {w}");
        }
    }
    Ok(())
}

fn cmd_context(
    home: &MemoryHome,
    global_project: Option<&str>,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let project = resolve_project_name(global_project);
    let default_budget = home
        .load_config()
        .map(|c| c.ui.context_token_budget)
        .unwrap_or(4000);
    let budget = sub.get_one::<usize>("budget").copied().unwrap_or(default_budget);
    let include_cold = sub.get_flag("include-cold");
    let db = MemoryDb::open_home(home)?;
    let (hint_sid, hint_title) = db
        .latest_session_for_project(&project)
        .ok()
        .flatten()
        .unwrap_or_default();
    let start = Instant::now();
    let ctx = get_project_context_with_options(&db, &project, budget, include_cold)?;
    let elapsed = start.elapsed().as_millis() as i64;
    let l0_hit = ctx.l0_summary.is_some();
    let l0_tok = ctx
        .l0_summary
        .as_ref()
        .map(|m| m.token_estimate)
        .unwrap_or(0);
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l0".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: project.clone(),
        session_id: hint_sid.clone(),
        session_title: hint_title.clone(),
        operation: "read".into(),
        action: "cli:context".into(),
        hit: l0_hit,
        items_returned: i64::from(l0_hit),
        tokens_served: l0_tok,
        latency_ms: elapsed,
        detail: if l0_hit { "brief hit" } else { "no brief" }.into(),
    });
    let l1_items = (ctx.l1_cards.len() + usize::from(ctx.active_handoff.is_some())) as i64;
    let l1_tok = (ctx.total_tokens as i64 - l0_tok).max(0);
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l1".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: project.clone(),
        session_id: hint_sid,
        session_title: hint_title,
        operation: "read".into(),
        action: "cli:context".into(),
        hit: l1_items > 0,
        items_returned: l1_items,
        tokens_served: if l1_items > 0 { l1_tok } else { 0 },
        latency_ms: elapsed,
        detail: format!("cards={} handoff={}", ctx.l1_cards.len(), ctx.active_handoff.is_some()),
    });
    if json_mode {
        output::print_json(&ctx)?;
    } else {
        output::print_context(&ctx);
    }
    Ok(())
}

fn cmd_memory(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    match sub.subcommand() {
        Some(("list", s)) => {
            let scope = s.get_one::<String>("scope").map(String::as_str);
            let proj = if scope == Some("global") {
                None
            } else {
                resolve_scoped_project(&db, global_project, all_projects)
            };
            let tier_arg = s.get_one::<String>("tier").map(String::as_str);
            let start = Instant::now();
            let cards = list_memories(
                &db,
                scope,
                proj.as_deref(),
                tier_arg,
                s.get_one::<String>("status").map(String::as_str),
            )?;
            let elapsed = start.elapsed().as_millis() as i64;
            let proj_s = proj.clone().unwrap_or_default();
            let (sid_hint, stitle_hint) = db
                .latest_session_for_project(&proj_s)
                .ok()
                .flatten()
                .unwrap_or_default();
            let tier_for_ev = if tier_arg == Some("l0") { "l0" } else { "l1" };
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: tier_for_ev.into(),
                channel: "cli".into(),
                agent: caller.to_string(),
                project: proj_s,
                session_id: sid_hint,
                session_title: stitle_hint,
                operation: "read".into(),
                action: "cli:memory-list".into(),
                hit: !cards.is_empty(),
                items_returned: cards.len() as i64,
                tokens_served: 0,
                latency_ms: elapsed,
                detail: format!("cards={}", cards.len()),
            });
            if json_mode {
                output::print_json(&cards)?;
            } else {
                output::print_memories(&cards);
            }
        }
        Some(("add", s)) => {
            let scope = s.get_one::<String>("scope").unwrap();
            let project = if scope == "global" {
                String::new()
            } else {
                resolve_project_name(global_project)
            };
            let title = s.get_one::<String>("title").unwrap().to_string();
            let body = read_body_arg(s)?;
            let anchors = resolve_cli_anchors(s, global_project, &title, &body);
            let rec = upsert_memory(
                &db,
                &MemoryInput {
                    id: s.get_one::<String>("id").cloned(),
                    scope: scope.to_string(),
                    project,
                    tier: s.get_one::<String>("tier").unwrap().to_string(),
                    kind: s.get_one::<String>("kind").unwrap().to_string(),
                    title,
                    summary: s.get_one::<String>("summary").unwrap().to_string(),
                    body,
                    status: s.get_one::<String>("status").cloned(),
                    auto_load: s.get_flag("auto-load"),
                    source_session_id: s.get_one::<String>("source-session").cloned(),
                    source_event_id: s.get_one::<i64>("source-event").copied(),
                    source_agent: s.get_one::<String>("source-agent").cloned(),
                    anchors,
                    superseded_by_id: None,
                },
            )?;
            let similar = find_similar_memories(
                &db,
                &rec.scope,
                &rec.project,
                &rec.tier,
                &rec.title,
                Some(&rec.id),
                5,
            )?;
            let (sid_hint, stitle_hint) = db
                .latest_session_for_project(&rec.project)
                .ok()
                .flatten()
                .unwrap_or_default();
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: rec.tier.clone(),
                channel: "cli".into(),
                agent: caller.to_string(),
                project: rec.project.clone(),
                session_id: sid_hint,
                session_title: stitle_hint,
                operation: "write".into(),
                action: "cli:memory-add".into(),
                hit: true,
                items_returned: 1,
                tokens_served: rec.token_estimate,
                latency_ms: 0,
                detail: rec.title.clone(),
            });
            if json_mode {
                let mut val = serde_json::to_value(&rec)?;
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("similar_cards".to_string(), json!(similar));
                }
                output::print_json(&val)?;
            } else {
                println!(
                    "Saved memory {} [{}|{}|auto_load={}] {}",
                    rec.id, rec.tier, rec.status, rec.auto_load, rec.title
                );
                if !rec.auto_load {
                    println!("  hint: auto_load=false; pass --auto-load to include in opening context");
                }
                if !similar.is_empty() {
                    println!("  similar existing card(s):");
                    for h in &similar {
                        println!("    - {} [{}] ({:.2}) {}", h.id, h.kind, h.score, h.title);
                    }
                }
            }
        }
        Some(("propose", s)) => {
            let scope = s.get_one::<String>("scope").unwrap();
            let project = if scope == "global" {
                String::new()
            } else {
                resolve_project_name(global_project)
            };
            let title = s.get_one::<String>("title").unwrap().to_string();
            let body = read_body_arg(s)?;
            let anchors = resolve_cli_anchors(s, global_project, &title, &body);
            let rec = propose_memory(
                &db,
                &MemoryInput {
                    id: None,
                    scope: scope.to_string(),
                    project,
                    tier: s.get_one::<String>("tier").unwrap().to_string(),
                    kind: s.get_one::<String>("kind").unwrap().to_string(),
                    title,
                    summary: s.get_one::<String>("summary").unwrap().to_string(),
                    body,
                    status: None,
                    auto_load: s.get_flag("auto-load"),
                    source_session_id: s.get_one::<String>("source-session").cloned(),
                    source_event_id: s.get_one::<i64>("source-event").copied(),
                    source_agent: s.get_one::<String>("source-agent").cloned(),
                    anchors,
                    superseded_by_id: None,
                },
            )?;
            let (sid_hint, stitle_hint) = db
                .latest_session_for_project(&rec.project)
                .ok()
                .flatten()
                .unwrap_or_default();
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: rec.tier.clone(),
                channel: "cli".into(),
                agent: caller.to_string(),
                project: rec.project.clone(),
                session_id: sid_hint,
                session_title: stitle_hint,
                operation: "write".into(),
                action: "cli:memory-propose".into(),
                hit: true,
                items_returned: 1,
                tokens_served: rec.token_estimate,
                latency_ms: 0,
                detail: rec.title.clone(),
            });
            if json_mode {
                output::print_json(&rec)?;
            } else {
                println!("Proposed memory {} status={} {}", rec.id, rec.status, rec.title);
                if let Some(ref cid) = rec.conflict_with_id {
                    println!("  Conflict with existing memory: {cid}");
                }
            }
        }
        Some(("approve", s)) => {
            let rec = approve_memory(&db, s.get_one::<String>("id").unwrap())?;
            if json_mode {
                output::print_json(&rec)?;
            } else {
                println!("Approved {} -> status={}", rec.id, rec.status);
            }
        }
        Some(("resolve", s)) => {
            let id = s.get_one::<String>("id").unwrap();
            let action = match s.get_one::<String>("action").unwrap().as_str() {
                "keep_existing" => ConflictResolution::KeepExisting,
                "replace" => ConflictResolution::Replace,
                "merge" => ConflictResolution::Merge,
                other => bail!("unsupported resolution action: {other}"),
            };
            let rec = resolve_conflict(
                &db,
                id,
                action,
                s.get_one::<String>("merged-body").map(String::as_str),
            )?;
            if json_mode {
                output::print_json(&rec)?;
            } else {
                println!("Resolved conflict -> {} status={}", rec.id, rec.status);
            }
        }
        Some(("invalidate", s)) => {
            let rec = invalidate_memory(&db, s.get_one::<String>("id").unwrap())?;
            if json_mode {
                output::print_json(&rec)?;
            } else {
                println!("Invalidated {} -> status={}", rec.id, rec.status);
            }
        }
        Some(("archive", s)) => {
            let rec = archive_memory(&db, s.get_one::<String>("id").unwrap())?;
            if json_mode {
                output::print_json(&rec)?;
            } else {
                println!("Archived {} -> status={}", rec.id, rec.status);
            }
        }
        Some(("delete", s)) => {
            let id = s.get_one::<String>("id").unwrap();
            let deleted = delete_memory(&db, id)?;
            if json_mode {
                output::print_json(&json!({ "id": id, "deleted": deleted }))?;
            } else {
                println!("Deleted {id}: {deleted}");
            }
        }
        Some(("l0-read", _)) => {
            let project = resolve_project_name(global_project);
            let start = Instant::now();
            let rec = read_l0(&db, &project)?;
            let elapsed = start.elapsed().as_millis() as i64;
            let hit = rec.is_some();
            let tok = rec.as_ref().map(|m| m.token_estimate).unwrap_or(0);
            let (sid, stitle) = db
                .latest_session_for_project(&project)
                .ok()
                .flatten()
                .unwrap_or_default();
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: "l0".into(),
                channel: "cli".into(),
                agent: caller.to_string(),
                project: project.clone(),
                session_id: sid,
                session_title: stitle,
                operation: "read".into(),
                action: "cli:l0-read".into(),
                hit,
                items_returned: i64::from(hit),
                tokens_served: tok,
                latency_ms: elapsed,
                detail: if hit { "l0 hit" } else { "no l0" }.into(),
            });
            if json_mode {
                output::print_json(&json!({ "project": project, "l0": rec }))?;
            } else if let Some(m) = rec {
                println!("# {} (L0, {})\n\n{}", m.title, m.id, m.body);
            } else {
                println!("No active L0 brief for project `{project}`.");
            }
        }
        Some(("l0-write", s)) => {
            let project = resolve_project_name(global_project);
            let body = read_body_arg(s)?;
            let rec = write_l0(
                &db,
                &project,
                &body,
                s.get_one::<String>("source-agent").map(String::as_str),
            )?;
            let (sid, stitle) = db
                .latest_session_for_project(&project)
                .ok()
                .flatten()
                .unwrap_or_default();
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: "l0".into(),
                channel: "cli".into(),
                agent: caller.to_string(),
                project: project.clone(),
                session_id: sid,
                session_title: stitle,
                operation: "write".into(),
                action: "cli:l0-write".into(),
                hit: true,
                items_returned: 1,
                tokens_served: rec.token_estimate,
                latency_ms: 0,
                detail: "l0 updated".into(),
            });
            if json_mode {
                output::print_json(&rec)?;
            } else {
                println!("Updated L0 brief for `{project}` ({}, ~{} tokens)", rec.id, rec.token_estimate);
            }
        }
        Some(("l1-read", s)) => {
            let start = Instant::now();
            if let Some(id) = s.get_one::<String>("id") {
                let rec = get_memory(&db, id)?;
                let elapsed = start.elapsed().as_millis() as i64;
                let hit = rec.is_some();
                let proj = rec.as_ref().map(|m| m.project.clone()).unwrap_or_default();
                let tok = rec.as_ref().map(|m| m.token_estimate).unwrap_or(0);
                let (sid_hint, stitle_hint) = db
                    .latest_session_for_project(&proj)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let _ = db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "cli".into(),
                    agent: caller.to_string(),
                    project: proj,
                    session_id: sid_hint,
                    session_title: stitle_hint,
                    operation: "read".into(),
                    action: "cli:l1-read".into(),
                    hit,
                    items_returned: i64::from(hit),
                    tokens_served: tok,
                    latency_ms: elapsed,
                    detail: format!("id={id}"),
                });
                if json_mode {
                    output::print_json(&rec)?;
                } else if let Some(m) = rec {
                    println!("# {} [{}|{}]\n\n{}", m.title, m.status, m.kind, m.body);
                } else {
                    println!("Memory `{id}` not found.");
                }
            } else {
                let scope = s.get_one::<String>("scope").map(String::as_str);
                let proj = if scope == Some("global") {
                    None
                } else {
                    resolve_scoped_project(&db, global_project, all_projects)
                };
                let cards = list_memories(
                    &db,
                    scope,
                    proj.as_deref(),
                    Some("l1"),
                    s.get_one::<String>("status").map(String::as_str),
                )?;
                let elapsed = start.elapsed().as_millis() as i64;
                let proj_s = proj.clone().unwrap_or_default();
                let (sid_hint, stitle_hint) = db
                    .latest_session_for_project(&proj_s)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let _ = db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "cli".into(),
                    agent: caller.to_string(),
                    project: proj_s,
                    session_id: sid_hint,
                    session_title: stitle_hint,
                    operation: "read".into(),
                    action: "cli:l1-read".into(),
                    hit: !cards.is_empty(),
                    items_returned: cards.len() as i64,
                    tokens_served: 0,
                    latency_ms: elapsed,
                    detail: format!("cards={}", cards.len()),
                });
                if json_mode {
                    output::print_json(&cards)?;
                } else {
                    output::print_memories(&cards);
                }
            }
        }
        Some(("l1-write", s)) => {
            let scope = s.get_one::<String>("scope").unwrap();
            let project = if scope == "global" {
                String::new()
            } else {
                resolve_project_name(global_project)
            };
            let title = s.get_one::<String>("title").unwrap().to_string();
            let body = read_body_arg(s)?;
            let anchors = resolve_cli_anchors(s, global_project, &title, &body);
            let rec = upsert_memory(
                &db,
                &MemoryInput {
                    id: s.get_one::<String>("id").cloned(),
                    scope: scope.to_string(),
                    project,
                    tier: "l1".to_string(),
                    kind: s.get_one::<String>("kind").unwrap().to_string(),
                    title,
                    summary: s.get_one::<String>("summary").unwrap().to_string(),
                    body,
                    status: s.get_one::<String>("status").cloned(),
                    auto_load: s.get_flag("auto-load"),
                    source_session_id: s.get_one::<String>("source-session").cloned(),
                    source_event_id: s.get_one::<i64>("source-event").copied(),
                    source_agent: s.get_one::<String>("source-agent").cloned(),
                    anchors,
                    superseded_by_id: None,
                },
            )?;
            let similar = find_similar_memories(
                &db,
                &rec.scope,
                &rec.project,
                &rec.tier,
                &rec.title,
                Some(&rec.id),
                5,
            )?;
            let (sid_hint, stitle_hint) = db
                .latest_session_for_project(&rec.project)
                .ok()
                .flatten()
                .unwrap_or_default();
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: rec.tier.clone(),
                channel: "cli".into(),
                agent: caller.to_string(),
                project: rec.project.clone(),
                session_id: sid_hint,
                session_title: stitle_hint,
                operation: "write".into(),
                action: "cli:l1-write".into(),
                hit: true,
                items_returned: 1,
                tokens_served: rec.token_estimate,
                latency_ms: 0,
                detail: rec.title.clone(),
            });
            if json_mode {
                let mut val = serde_json::to_value(&rec)?;
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("similar_cards".to_string(), json!(similar));
                }
                output::print_json(&val)?;
            } else {
                println!(
                    "Saved L1 card {} [{}|auto_load={}] {}",
                    rec.id, rec.status, rec.auto_load, rec.title
                );
                if !rec.auto_load {
                    println!("  hint: auto_load=false; pass --auto-load to include in opening context");
                }
                if !similar.is_empty() {
                    println!("  similar existing card(s):");
                    for h in &similar {
                        println!("    - {} [{}] ({:.2}) {}", h.id, h.kind, h.score, h.title);
                    }
                }
            }
        }
        Some(("audit", s)) => {
            let apply = s.get_flag("apply");
            let project = resolve_project_name(global_project);
            let audit_cwd = global_project
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(|| std::env::current_dir().ok())
                .ok_or_else(|| anyhow::anyhow!("unable to determine current directory for audit"))?;
            let report = audit_project_memories(&db, &project, &audit_cwd, apply)?;
            if json_mode {
                output::print_json(&report)?;
            } else {
                println!(
                    "Audit `{}` (repo: {}): Verified: {} | Unanchored: {} | Mismatched: {}",
                    report.project,
                    report.repo_root,
                    report.verified.len(),
                    report.unanchored.len(),
                    report.mismatched.len()
                );
                for item in &report.mismatched {
                    println!(
                        "  - [mismatched] {} ({}) {} — {}",
                        item.id, item.kind, item.title, item.reason
                    );
                }
                if apply {
                    println!("Marked {} mismatched card(s) as stale.", report.invalidated_count);
                } else if !report.mismatched.is_empty() {
                    println!("Dry-run only. Re-run with --apply to mark mismatched cards as stale.");
                }
            }
        }
        Some(("prune-noise", s)) => {
            let apply = s.get_flag("apply");
            let proj = resolve_scoped_project(&db, global_project, all_projects);
            let matched = prune_noise_memories(&db, proj.as_deref(), !apply)?;
            if json_mode {
                output::print_json(&json!({
                    "dry_run": !apply,
                    "count": matched.len(),
                    "cards": matched,
                }))?;
            } else if matched.is_empty() {
                println!("No noisy active L1 cards found.");
            } else {
                let mode = if apply { "Archived" } else { "Would archive (dry-run; pass --apply)" };
                println!("{mode} {} noisy L1 card(s):", matched.len());
                output::print_memories(&matched);
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn cmd_describe(home: &MemoryHome, caller: &str, json_mode: bool) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    let start = Instant::now();
    let stats = db.overview_stats()?;
    let schema = match db.path() {
        Some(p) => describe_schema(p)?,
        None => Vec::new(),
    };
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l2".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: String::new(),
        session_id: String::new(),
        session_title: String::new(),
        operation: "read".into(),
        action: "cli:describe".into(),
        hit: stats.total_sessions > 0,
        items_returned: stats.total_sessions,
        tokens_served: 0,
        latency_ms: start.elapsed().as_millis() as i64,
        detail: format!("sessions={} events={}", stats.total_sessions, stats.total_events),
    });
    if json_mode {
        output::print_json(&json!({ "overview": stats, "schema": schema }))?;
    } else {
        println!(
            "Database: {}  Sessions: {}  Events: {}  Memories: {}  Handoffs: {}\n",
            home.db_path().display(),
            stats.total_sessions,
            stats.total_events,
            stats.total_memories,
            stats.total_handoffs
        );
        output::print_schema(&schema);
    }
    Ok(())
}

fn cmd_sql(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    let db_path = db
        .path()
        .context("SQL command requires a file-backed database")?;
    let query = sub.get_one::<String>("query").unwrap();
    let limit = sub.get_one::<usize>("limit").copied();
    let start = Instant::now();
    let res = execute_readonly_sql(db_path, query, limit, None)?;
    let proj = resolve_scoped_project(&db, global_project, all_projects).unwrap_or_default();
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l2".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: proj,
        session_id: String::new(),
        session_title: String::new(),
        operation: "read".into(),
        action: "cli:sql".into(),
        hit: res.row_count > 0,
        items_returned: res.row_count as i64,
        tokens_served: 0,
        latency_ms: start.elapsed().as_millis() as i64,
        detail: format!("rows={}", res.row_count),
    });
    if json_mode {
        output::print_json(&res)?;
    } else {
        output::print_sql_result(&res);
    }
    Ok(())
}

fn cmd_sync_md(
    home: &MemoryHome,
    global_project: Option<&str>,
    sub: &ArgMatches,
    json_mode: bool,
) -> Result<()> {
    let repo_dir = match sub.get_one::<String>("repo") {
        Some(r) => PathBuf::from(r),
        None => std::env::current_dir()?,
    };
    let project = resolve_project_name(global_project.or_else(|| repo_dir.to_str()));
    let db = MemoryDb::open_home(home)?;
    let report = sync_project_markdown(&db, &project, &repo_dir, &home.backups_dir())?;
    if json_mode {
        output::print_json(&report)?;
    } else {
        println!(
            "Synced {} card(s) to {}/.ai-memory/ ({} file(s), {} backup(s))",
            report.card_count,
            report.repo_dir,
            report.files_written.len(),
            report.backups_created.len()
        );
        for f in &report.files_written {
            println!("  wrote: {f}");
        }
    }
    Ok(())
}

fn cmd_connect(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let paths = HomePaths::default_local();
    match sub.subcommand() {
        Some(("detect", _)) => {
            let agents = detect_agents(&paths);
            if json_mode {
                output::print_json(&agents)?;
            } else {
                output::print_agents(&agents);
            }
        }
        Some(("diff", s)) => {
            let agent = s.get_one::<String>("agent").unwrap();
            let scope = match s.get_one::<String>("scope").unwrap().as_str() {
                "project" => ConnectScope::ProjectScoped,
                _ => ConnectScope::FullArchive,
            };
            let project_dir = s.get_one::<String>("project-dir").map(String::as_str);
            let bin = s
                .get_one::<String>("binary")
                .cloned()
                .unwrap_or_else(current_binary_path);
            let preview = preview_mcp_patch(&paths, agent, scope, project_dir, &bin)?;
            if json_mode {
                output::print_json(&preview)?;
            } else {
                println!("Config: {} (exists={})", preview.config_path, preview.original_exists);
                println!("{}", preview.unified_diff);
            }
        }
        Some(("apply", s)) => {
            let agent = s.get_one::<String>("agent").unwrap();
            let scope = match s.get_one::<String>("scope").unwrap().as_str() {
                "project" => ConnectScope::ProjectScoped,
                _ => ConnectScope::FullArchive,
            };
            let project_dir = s.get_one::<String>("project-dir").map(String::as_str);
            let bin = s
                .get_one::<String>("binary")
                .cloned()
                .unwrap_or_else(current_binary_path);
            let preview = preview_mcp_patch(&paths, agent, scope, project_dir, &bin)?;
            let res = apply_mcp_patch(&home.backups_dir(), &preview)?;
            if json_mode {
                output::print_json(&res)?;
            } else {
                println!("Updated {} ({} bytes)", res.config_path, res.bytes_written);
                if let Some(ref bp) = res.backup_path {
                    println!("  Backup: {bp}");
                }
            }
        }
        Some(("test-mcp", s)) => {
            let bin = s
                .get_one::<String>("binary")
                .cloned()
                .unwrap_or_else(current_binary_path);
            let timeout = Duration::from_millis(*s.get_one::<u64>("timeout-ms").unwrap_or(&3000));
            let res = test_mcp_binary(&bin, timeout)?;
            if json_mode {
                output::print_json(&res)?;
            } else {
                output::print_ping(&res);
            }
            if !res.ok {
                std::process::exit(1);
            }
        }
        Some(("guide", s)) => {
            let agent = s
                .get_one::<String>("agent")
                .map(String::as_str)
                .unwrap_or("generic");
            let bin = current_binary_path();
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf));
            let skill_src = locate_default_skill_from(exe_dir.as_deref(), None);
            let guide = build_connect_guide(&paths, agent, &bin, skill_src.as_deref())?;
            if json_mode {
                output::print_json(&guide)?;
            } else {
                print!("{}", guide.text);
            }
        }
        Some(("install-skill", s)) => {
            let agent = s.get_one::<String>("agent").unwrap();
            let skill_path = match s.get_one::<String>("skill") {
                Some(p) => PathBuf::from(p),
                None => locate_default_skill()?,
            };
            let dst = install_skill(&paths, &skill_path, agent, &home.backups_dir())?;
            if json_mode {
                output::print_json(&json!({ "agent": agent, "installed_path": dst }))?;
            } else {
                println!("Installed skill for {agent} -> {}", dst.display());
            }
        }
        Some(("hooks", s)) => match s.subcommand() {
            Some(("enable", e)) => {
                let agent = e.get_one::<String>("agent").unwrap();
                let st = set_hook_enabled(&paths, &home.backups_dir(), agent, true)?;
                if json_mode {
                    output::print_json(&st)?;
                } else {
                    println!("Enabled hook for {} -> {}", st.display_name, st.config_path);
                }
            }
            Some(("disable", d)) => {
                let agent = d.get_one::<String>("agent").unwrap();
                let st = set_hook_enabled(&paths, &home.backups_dir(), agent, false)?;
                if json_mode {
                    output::print_json(&st)?;
                } else {
                    println!("Disabled hook for {} -> {}", st.display_name, st.config_path);
                }
            }
            _ => {
                let hooks = list_hooks(&paths);
                if json_mode {
                    output::print_json(&hooks)?;
                } else {
                    output::print_hooks(&hooks);
                }
            }
        },
        _ => unreachable!(),
    }
    Ok(())
}

fn skill_path_candidates(exe_dir: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::with_capacity(4);
    if let Some(dir) = exe_dir {
        out.push(dir.join("../Resources/skills/memory-recall/SKILL.md"));
        out.push(dir.join("skills/memory-recall/SKILL.md"));
    }
    out.push(match cwd {
        Some(dir) => dir.join("skills/memory-recall/SKILL.md"),
        None => PathBuf::from("skills/memory-recall/SKILL.md"),
    });
    if let Some(dir) = exe_dir {
        out.push(dir.join("../../skills/memory-recall/SKILL.md"));
    }
    out
}

fn locate_default_skill_from(exe_dir: Option<&Path>, cwd: Option<&Path>) -> Option<PathBuf> {
    skill_path_candidates(exe_dir, cwd)
        .into_iter()
        .find(|c| c.is_file())
}

fn locate_default_skill() -> Result<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    locate_default_skill_from(exe_dir.as_deref(), None)
        .context("could not locate skills/memory-recall/SKILL.md; pass --skill <path>")
}

fn read_hook_stdin_bytes() -> Vec<u8> {
    let mut raw = Vec::new();
    // Never fail hook invocation on empty or malformed stdin.
    let _ = io::stdin().lock().read_to_end(&mut raw);
    raw
}

fn is_strong_exact_match(term: &str, hit: &SearchHit) -> bool {
    let t_lower = term.to_lowercase();
    let in_title = hit.title.to_lowercase().contains(&t_lower);
    let in_content = hit.content.to_lowercase().contains(&t_lower);
    let char_len = term.chars().count();
    let cjk_count = term.chars().filter(|c| memory_core::is_cjk(*c)).count();
    let has_ident_sep = term.contains(['_', '-', '/', ':']);
    (in_title && char_len >= 3)
        || (in_content && char_len >= 6)
        || (in_content && has_ident_sep && char_len >= 5)
        || (in_content && cjk_count >= 4)
}

fn session_eligible_for_recall(
    db: &MemoryDb,
    cache: &mut HashMap<String, bool>,
    session_id: &str,
) -> bool {
    if let Some(&ok) = cache.get(session_id) {
        return ok;
    }
    let ok = db
        .get_session_by_id(session_id)
        .ok()
        .flatten()
        .map(|s| !s.is_subagent && s.has_human_turns)
        .unwrap_or(false);
    cache.insert(session_id.to_string(), ok);
    ok
}

fn extract_prompt_terms(prompt: &str) -> Vec<String> {
    const EN_STOP: &[&str] = &[
        "the", "and", "for", "with", "this", "that", "what", "how", "why", "who", "when",
        "where", "from", "are", "was", "were", "can", "could", "should", "would", "will", "have",
        "has", "had", "not", "but", "you", "your", "our", "about", "into", "did", "does", "please",
        "help",
    ];
    const CJK_STOP_PHRASES: &[&str] = &[
        "可不可以", "总结一下", "是不是", "查一下", "看一下", "为什么", "怎么办", "怎么修",
        "怎么做", "怎么处理", "有没有", "能不能", "以前", "之前", "上次", "那个", "这个",
        "问题", "一下", "我们", "你们", "他们", "帮我", "请问", "如何", "怎么", "是否",
        "什么", "哪个", "哪些", "哪里", "最近", "回顾", "盘点", "来着",
    ];
    const CJK_STOP_EXACT: &[&str] = &["处理", "解决", "总结", "查看", "查询", "修改", "修复"];

    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |t: &str| {
        let trimmed = t.trim();
        let char_len = trimmed.chars().count();
        if char_len < 2 {
            return;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    };

    // 1. ASCII identifiers / codes / paths
    let mut ascii_buf = String::new();
    for ch in prompt.chars().chain(std::iter::once(' ')) {
        let valid = ch.is_ascii_alphanumeric()
            || (!ascii_buf.is_empty() && matches!(ch, '_' | '.' | '/' | ':' | '-'));
        if valid {
            ascii_buf.push(ch);
        } else if !ascii_buf.is_empty() {
            let tok = ascii_buf.trim_end_matches(['.', '/', ':', '-']);
            if tok.len() >= 3 && !EN_STOP.contains(&tok.to_ascii_lowercase().as_str()) {
                add(tok);
            }
            ascii_buf.clear();
        }
    }

    // 2. CJK phrases with common conversational fillers stripped so FTS bigrams stay tight.
    let mut cleaned = prompt.to_string();
    for phrase in CJK_STOP_PHRASES {
        cleaned = cleaned.replace(phrase, " ");
    }
    for chunk in cleaned.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | '，'
                    | '。'
                    | '？'
                    | '?'
                    | '！'
                    | '!'
                    | '；'
                    | ';'
                    | '：'
                    | ':'
                    | '、'
                    | '（'
                    | '）'
                    | '('
                    | ')'
                    | '【'
                    | '】'
                    | '['
                    | ']'
                    | '"'
                    | '\''
                    | '“'
                    | '”'
                    | '‘'
                    | '’'
            )
    }) {
        let trimmed = chunk.trim_matches(|c: char| matches!(c, '的' | '了' | '吗' | '呢' | '啊' | '吧' | '呀' | '哦' | '和' | '与' | '及' | '或'));
        let has_cjk = trimmed.chars().any(memory_core::is_cjk);
        let char_len = trimmed.chars().count();
        if has_cjk && char_len >= 2 && !CJK_STOP_EXACT.contains(&trimmed) {
            let capped: String = trimmed.chars().take(18).collect();
            add(&capped);
        }
    }

    // Prefer longer (more specific) terms first, cap at 4.
    out.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
    out.truncate(4);
    out
}

fn looks_like_recap(prompt: &str) -> bool {
    const MARKERS: &[&str] = &[
        "之前", "以前", "上次", "最近", "上个月", "这个月", "都做了什么", "做过什么", "聊过什么",
        "回顾", "盘点", "总结一下",
    ];
    if MARKERS.iter().any(|m| prompt.contains(m)) {
        return true;
    }
    let chars: Vec<char> = prompt.chars().collect();
    for i in 0..chars.len() {
        if chars[i] == '月' && i > 0 {
            let mut j = i;
            while j > 0 && chars[j - 1].is_whitespace() {
                j -= 1;
            }
            if j > 0 && chars[j - 1].is_ascii_digit() {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecallProfile {
    SubagentClean,
    CompanionPartner,
    RepoCleanContract,
}

impl RecallProfile {
    fn as_str(self) -> &'static str {
        match self {
            RecallProfile::SubagentClean => "subagent_clean",
            RecallProfile::CompanionPartner => "companion_partner",
            RecallProfile::RepoCleanContract => "repo_clean_contract",
        }
    }
}

fn is_clean_mode_env() -> bool {
    std::env::var("MEMORY_RECALL_CLEAN")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn is_subagent_hook_payload(payload: &Value, payload_sid: Option<&str>, db: &MemoryDb) -> bool {
    if is_clean_mode_env() {
        return true;
    }
    if payload_sid.is_some_and(memory_core::is_subagent_session_id) {
        return true;
    }
    for key in [
        "parentConversationId",
        "parent_conversation_id",
        "parentSessionId",
        "parent_session_id",
    ] {
        if payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        {
            return true;
        }
    }
    if payload
        .get("nestingDepth")
        .or_else(|| payload.get("nesting_depth"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
        > 0
    {
        return true;
    }
    if payload
        .get("isSubagent")
        .or_else(|| payload.get("is_subagent"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(sid) = payload_sid {
        if let Ok(Some(detail)) = db.get_session_detail(sid, 1) {
            if detail.session.is_subagent {
                return true;
            }
        }
    }
    false
}

fn resolve_cli_anchors(
    s: &ArgMatches,
    global_project: Option<&str>,
    title: &str,
    body: &str,
) -> Vec<memory_core::MemoryAnchor> {
    let explicit: Vec<memory_core::MemoryAnchor> = s
        .get_many::<String>("anchor")
        .map(|vals| vals.filter_map(|v| parse_anchor_spec(v)).collect())
        .unwrap_or_default();
    let cwd = global_project
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| {
            if global_project.is_none() {
                std::env::current_dir().ok()
            } else {
                None
            }
        });
    let Some(root) = cwd.as_deref().and_then(find_git_worktree_root) else {
        return Vec::new();
    };
    ground_anchors(&root, &explicit, &format!("{title}\n{body}"))
}

fn assemble_session_start_summary(
    project: &str,
    guardrail: &str,
    l0_body: Option<&str>,
    ho_title: Option<&str>,
    l1_items: &[String],
) -> String {
    if l0_body.is_none() && ho_title.is_none() && l1_items.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    lines.push(format!("<memory-recall-context project=\"{project}\">"));
    lines.push("<guardrail>".to_string());
    lines.push(guardrail.to_string());
    lines.push("</guardrail>".to_string());
    if let Some(body) = l0_body {
        lines.push(format!("<project_brief>{body}</project_brief>"));
    }
    if let Some(title) = ho_title {
        lines.push(format!("<active_handoff>{title}</active_handoff>"));
    }
    if !l1_items.is_empty() {
        lines.push("<key_memories>".to_string());
        for item in l1_items {
            lines.push(format!("- {item}"));
        }
        lines.push("</key_memories>".to_string());
    }
    lines.push("</memory-recall-context>".to_string());
    lines.join("\n")
}

fn assemble_repo_context_summary(
    project: &str,
    guardrail: &str,
    l0_body: Option<&str>,
    ho_title: Option<&str>,
    pointer_items: &[String],
) -> String {
    if l0_body.is_none() && ho_title.is_none() && pointer_items.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    lines.push(format!("<memory-recall-context project=\"{project}\">"));
    lines.push("<guardrail>".to_string());
    lines.push(guardrail.to_string());
    lines.push("</guardrail>".to_string());
    if let Some(body) = l0_body {
        lines.push(format!("<project_brief>{body}</project_brief>"));
    }
    if let Some(title) = ho_title {
        lines.push(format!("<active_handoff>{title}</active_handoff>"));
    }
    if !pointer_items.is_empty() {
        lines.push("<context_pointers note=\"Read full card via `memory_l1_read` (memory_id) or `mrecall memory l1-read --id <id>` ONLY when touching matching files/topics\">".to_string());
        for item in pointer_items {
            lines.push(format!("- {item}"));
        }
        lines.push("</context_pointers>".to_string());
    }
    lines.push("</memory-recall-context>".to_string());
    lines.join("\n")
}

fn hook_prefers_zh(home: &MemoryHome) -> bool {
    if let Ok(raw) = std::env::var("MEMORY_RECALL_LANG") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return matches!(
                memory_core::parse_language_preference(trimmed),
                memory_core::LanguagePreference::ZhCn
            );
        }
    }
    home.load_config()
        .map(|cfg| {
            matches!(
                memory_core::parse_language_preference(&cfg.ui.language),
                memory_core::LanguagePreference::ZhCn
            )
        })
        .unwrap_or(false)
}

fn cmd_hook(home: &MemoryHome, global_project: Option<&str>, sub: &ArgMatches) -> Result<()> {
    let raw_bytes = read_hook_stdin_bytes();
    if let Some(("trae-capture", _)) = sub.subcommand() {
        let home_paths = HomePaths::default_local();
        let capture_dir = home_paths.home_dir.join(".trae-cn/memory-recall");
        let _ = memory_core::adapters::trae_cn::capture_trae_hook_event(&capture_dir, &raw_bytes)?;
        return Ok(());
    }
    let clean_bytes = raw_bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw_bytes);
    let payload: Value = serde_json::from_slice(clean_bytes).unwrap_or(Value::Null);
    let cwd_hint = payload
        .get("cwd")
        .or_else(|| payload.get("workspace"))
        .or_else(|| payload.get("project_dir"))
        .or_else(|| {
            payload
                .get("workspacePaths")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
        })
        .and_then(Value::as_str);
    let project = resolve_project_name(global_project.or(cwd_hint));
    let sub_agent = sub
        .subcommand()
        .and_then(|(_, m)| m.get_one::<String>("agent"))
        .or_else(|| sub.get_one::<String>("agent"))
        .map(String::as_str);
    let payload_agent = payload
        .get("agent")
        .or_else(|| payload.get("client"))
        .or_else(|| payload.get("client_name"))
        .and_then(Value::as_str);
    let explicit_agent = sub_agent.or(payload_agent);
    let has_agy_payload_shape = payload.get("conversationId").is_some()
        || payload.get("invocationNum").is_some()
        || payload.get("lastUserInput").is_some()
        || payload.get("workspaceUris").is_some();
    let use_antigravity_protojson = explicit_agent
        .map(|a| normalize_caller_agent(Some(a), "") == "antigravity")
        .unwrap_or(has_agy_payload_shape);
    let env_agent = detect_caller_agent_from_env();
    let raw_agent = explicit_agent
        .or_else(|| (env_agent != "cli").then_some(env_agent.as_str()));
    let mut hook_agent = normalize_caller_agent(raw_agent, "hook");
    if is_orca_bot_env() || cwd_hint.is_some_and(is_orca_bot_path) {
        hook_agent = "orca_bot".to_string();
    }
    // Fast-path exit for subsequent Antigravity PreInvocation turns before opening SQLite.
    if matches!(sub.subcommand(), Some(("user-prompt-submit", _)))
        && use_antigravity_protojson
        && payload
            .get("invocationNum")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            > 0
    {
        output::print_json(&json!({}))?;
        return Ok(());
    }

    let db = MemoryDb::open_home(home)?;
    let payload_sid = payload
        .get("session_id")
        .or_else(|| payload.get("sessionId"))
        .or_else(|| payload.get("conversationId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (hook_sid, hook_stitle) = if let Some(sid) = payload_sid {
        let title = db
            .get_session_by_id(sid)
            .ok()
            .flatten()
            .map(|s| s.title)
            .unwrap_or_default();
        (sid.to_string(), title)
    } else {
        db.latest_session_for_project(&project)
            .ok()
            .flatten()
            .unwrap_or_default()
    };

    match sub.subcommand() {
        Some(("session-start", _)) => {
            const COMPANION_SESSION_START_BUDGET: usize = 2000;
            const REPO_SESSION_START_BUDGET: usize = 900;
            const MAX_CONTEXT_POINTERS: usize = 12;

            let start = Instant::now();
            let effective_cwd: Option<PathBuf> = cwd_hint
                .map(PathBuf::from)
                .or_else(|| global_project.map(PathBuf::from).filter(|p| p.exists()))
                .or_else(|| {
                    if global_project.is_none() {
                        std::env::current_dir().ok()
                    } else {
                        None
                    }
                });

            let (profile, repo_root) = if is_subagent_hook_payload(&payload, payload_sid, &db) {
                (RecallProfile::SubagentClean, None)
            } else if hook_agent == "orca_bot"
                || hook_agent == "grok_bot"
                || is_orca_bot_project(&project, cwd_hint.unwrap_or(""))
            {
                (RecallProfile::CompanionPartner, None)
            } else if let Some(root) = effective_cwd.as_deref().and_then(find_git_worktree_root) {
                (RecallProfile::RepoCleanContract, Some(root))
            } else {
                (RecallProfile::CompanionPartner, None)
            };

            if profile == RecallProfile::SubagentClean {
                let elapsed = start.elapsed().as_millis() as i64;
                let _ = db.record_cache_event(&NewCacheEvent {
                    tier: "l0".into(),
                    channel: "hook".into(),
                    agent: hook_agent.clone(),
                    project: project.clone(),
                    session_id: hook_sid.clone(),
                    session_title: hook_stitle.clone(),
                    operation: "read".into(),
                    action: "hook:session-start".into(),
                    hit: false,
                    items_returned: 0,
                    tokens_served: 0,
                    latency_ms: elapsed,
                    detail: format!("profile={}", profile.as_str()),
                });
                if use_antigravity_protojson {
                    output::print_json(&json!({}))?;
                } else {
                    output::print_json(&json!({
                        "hook": "session-start",
                        "project": project,
                        "profile": profile.as_str(),
                        "tokens": 0,
                        "summary": "",
                        "has_active_handoff": false,
                        "pending_count": 0,
                        "conflict_count": 0,
                    }))?;
                }
                return Ok(());
            }

            let guardrail = if hook_prefers_zh(home) {
                memory_core::MEMORY_GUARDRAIL_NOTICE_ZH
            } else {
                MEMORY_GUARDRAIL_NOTICE
            };

            let (ctx, summary, emitted_l1_items, l1_block_tag, l0_body, ho_title) = match profile {
                RecallProfile::RepoCleanContract => {
                    let root = repo_root.as_deref().expect("repo_root present");
                    let _ = backfill_project_anchors(&db, &project, root);
                    let ctx = get_project_context_for_cwd(
                        &db,
                        &project,
                        100_000,
                        true,
                        Some(root),
                    )?;
                    let l0_body = ctx
                        .l0_summary
                        .as_ref()
                        .map(|l0| redact_secrets(&l0.summary));
                    let ho_title = ctx
                        .active_handoff
                        .as_ref()
                        .map(|ho| redact_secrets(&ho.title));

                    let mut candidates: Vec<&memory_core::MemoryRecord> = ctx
                        .l1_cards
                        .iter()
                        .filter(|c| {
                            !c.anchors.is_empty() || (c.auto_load && c.kind == "rule")
                        })
                        .collect();
                    candidates.sort_by(|a, b| {
                        let prio = |c: &memory_core::MemoryRecord| -> u8 {
                            if !c.anchors.is_empty() && matches!(c.kind.as_str(), "rule" | "pitfall")
                            {
                                0
                            } else if c.anchors.is_empty() && c.auto_load && c.kind == "rule" {
                                1
                            } else {
                                2
                            }
                        };
                        prio(a)
                            .cmp(&prio(b))
                            .then_with(|| b.auto_load.cmp(&a.auto_load))
                            .then_with(|| b.updated_at.cmp(&a.updated_at))
                    });

                    let mut emitted: Vec<String> = Vec::new();
                    for card in candidates.into_iter().take(MAX_CONTEXT_POINTERS) {
                        let scope_label = format_anchor_scope(&card.anchors);
                        let item = format!(
                            "[{}] {}: {} (id:{})",
                            scope_label,
                            card.kind,
                            redact_secrets(&card.title),
                            card.id
                        );
                        emitted.push(item);
                        let candidate = assemble_repo_context_summary(
                            &project,
                            guardrail,
                            l0_body.as_deref(),
                            ho_title.as_deref(),
                            &emitted,
                        );
                        if estimate_tokens(&candidate) > REPO_SESSION_START_BUDGET {
                            emitted.pop();
                            break;
                        }
                    }
                    let summary = assemble_repo_context_summary(
                        &project,
                        guardrail,
                        l0_body.as_deref(),
                        ho_title.as_deref(),
                        &emitted,
                    );
                    (ctx, summary, emitted, "context_pointers", l0_body, ho_title)
                }
                RecallProfile::CompanionPartner => {
                    let ctx = get_project_context(&db, &project, COMPANION_SESSION_START_BUDGET)?;
                    let l0_body = ctx
                        .l0_summary
                        .as_ref()
                        .map(|l0| redact_secrets(&l0.summary));
                    let ho_title = ctx
                        .active_handoff
                        .as_ref()
                        .map(|ho| redact_secrets(&ho.title));

                    let mut emitted: Vec<String> = Vec::new();
                    for card in &ctx.l1_cards {
                        let date = if card.updated_at.len() >= 10 {
                            &card.updated_at[..10]
                        } else if card.created_at.len() >= 10 {
                            &card.created_at[..10]
                        } else {
                            "-"
                        };
                        let raw_summary = if !card.summary.trim().is_empty() {
                            card.summary.trim()
                        } else {
                            card.body.trim()
                        };
                        let summary_part =
                            memory_core::truncate_chars(&redact_secrets(raw_summary), 90);
                        let item = format!(
                            "[{} {} id:{}] {}: {}",
                            card.kind,
                            date,
                            card.id,
                            redact_secrets(&card.title),
                            summary_part
                        );
                        emitted.push(item);
                        let candidate = assemble_session_start_summary(
                            &project,
                            guardrail,
                            l0_body.as_deref(),
                            ho_title.as_deref(),
                            &emitted,
                        );
                        if estimate_tokens(&candidate) > COMPANION_SESSION_START_BUDGET {
                            emitted.pop();
                            break;
                        }
                    }
                    let summary = assemble_session_start_summary(
                        &project,
                        guardrail,
                        l0_body.as_deref(),
                        ho_title.as_deref(),
                        &emitted,
                    );
                    (ctx, summary, emitted, "key_memories", l0_body, ho_title)
                }
                RecallProfile::SubagentClean => unreachable!(),
            };

            let elapsed = start.elapsed().as_millis() as i64;
            let total_tokens_served = estimate_tokens(&summary);
            let l0_hit = l0_body.is_some();
            let l0_tokens_served = l0_body
                .as_ref()
                .map(|body| {
                    estimate_tokens(&format!("<project_brief>{body}</project_brief>")) as i64
                })
                .unwrap_or(0);
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: "l0".into(),
                channel: "hook".into(),
                agent: hook_agent.clone(),
                project: project.clone(),
                session_id: hook_sid.clone(),
                session_title: hook_stitle.clone(),
                operation: "read".into(),
                action: "hook:session-start".into(),
                hit: l0_hit,
                items_returned: i64::from(l0_hit),
                tokens_served: l0_tokens_served,
                latency_ms: elapsed,
                detail: format!(
                    "profile={} {}",
                    profile.as_str(),
                    if l0_hit { "brief injected" } else { "no brief" }
                ),
            });

            let l1_emitted_items = emitted_l1_items.len() + usize::from(ho_title.is_some());
            if l1_emitted_items > 0 {
                let mut l1_parts = Vec::new();
                if let Some(ref title) = ho_title {
                    l1_parts.push(format!("<active_handoff>{title}</active_handoff>"));
                }
                if !emitted_l1_items.is_empty() {
                    let mut block = format!("<{l1_block_tag}>\n");
                    for item in &emitted_l1_items {
                        block.push_str("- ");
                        block.push_str(item);
                        block.push('\n');
                    }
                    block.push_str(&format!("</{l1_block_tag}>"));
                    l1_parts.push(block);
                }
                let l1_tokens_served = estimate_tokens(&l1_parts.join("\n")) as i64;
                let detail = if profile == RecallProfile::RepoCleanContract {
                    format!(
                        "profile={} pointers={} handoff={}",
                        profile.as_str(),
                        emitted_l1_items.len(),
                        ho_title.is_some()
                    )
                } else {
                    format!(
                        "profile={} cards={} handoff={}",
                        profile.as_str(),
                        emitted_l1_items.len(),
                        ho_title.is_some()
                    )
                };
                let _ = db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "hook".into(),
                    agent: hook_agent.clone(),
                    project: project.clone(),
                    session_id: hook_sid.clone(),
                    session_title: hook_stitle.clone(),
                    operation: "read".into(),
                    action: "hook:session-start".into(),
                    hit: true,
                    items_returned: l1_emitted_items as i64,
                    tokens_served: l1_tokens_served,
                    latency_ms: elapsed,
                    detail,
                });
            }
            if use_antigravity_protojson {
                let agy_out = if summary.is_empty() {
                    json!({})
                } else {
                    json!({
                        "injectSteps": [{
                            "systemMessage": {
                                "systemMessage": summary,
                            }
                        }]
                    })
                };
                output::print_json(&agy_out)?;
            } else {
                let mut out_json = json!({
                    "hook": "session-start",
                    "project": project,
                    "profile": profile.as_str(),
                    "tokens": total_tokens_served,
                    "summary": summary,
                    "has_active_handoff": ho_title.is_some(),
                    "pending_count": ctx.pending_count,
                    "conflict_count": ctx.conflict_count,
                });
                if !summary.is_empty() {
                    out_json["hookSpecificOutput"] = json!({
                        "hookEventName": "SessionStart",
                        "additionalContext": summary,
                    });
                }
                output::print_json(&out_json)?;
            }
        }
        Some(("user-prompt-submit", _)) => {
            if use_antigravity_protojson
                && payload
                    .get("invocationNum")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    > 0
            {
                output::print_json(&json!({}))?;
                return Ok(());
            }
            const RECALL_MAX_AGE_SECS: i64 = 180 * 86_400;
            struct RecallCandidate {
                matched_terms: HashSet<usize>,
                has_strong_exact: bool,
                best_hit: SearchHit,
            }

            let start = Instant::now();
            let prompt = payload
                .get("prompt")
                .or_else(|| payload.get("user_prompt"))
                .or_else(|| payload.get("userPrompt"))
                .or_else(|| payload.get("lastUserInput"))
                .or_else(|| payload.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let terms = extract_prompt_terms(prompt);
            let (_, now_epoch) = now_iso_and_epoch();
            let mut eligible_cache: HashMap<String, bool> = HashMap::new();
            let mut by_session: HashMap<String, RecallCandidate> = HashMap::new();

            for (term_idx, term) in terms.iter().enumerate() {
                let term_lower = term.to_lowercase();
                let found = db
                    .search_events(&SearchQuery {
                        text: term.clone(),
                        project: Some(project.clone()),
                        include_private: false,
                        limit: Some(12),
                        ..Default::default()
                    })
                    .unwrap_or_default();
                for h in found {
                    if !session_eligible_for_recall(&db, &mut eligible_cache, &h.session_id) {
                        continue;
                    }
                    let exact_verbatim = h.title.to_lowercase().contains(&term_lower)
                        || h.content.to_lowercase().contains(&term_lower);
                    let strong = is_strong_exact_match(term, &h);
                    if !exact_verbatim && terms.len() == 1 {
                        continue;
                    }
                    let entry = by_session
                        .entry(h.session_id.clone())
                        .or_insert_with(|| RecallCandidate {
                            matched_terms: HashSet::new(),
                            has_strong_exact: false,
                            best_hit: h.clone(),
                        });
                    entry.matched_terms.insert(term_idx);
                    entry.has_strong_exact |= strong;
                    let better_score = h.score.total_cmp(&entry.best_hit.score).is_gt();
                    let tie_newer = h.score.total_cmp(&entry.best_hit.score).is_eq()
                        && h.ts_epoch > entry.best_hit.ts_epoch;
                    if better_score || tie_newer {
                        entry.best_hit = h;
                    }
                }
            }

            let mut ranked: Vec<RecallCandidate> = by_session
                .into_values()
                .filter(|c| {
                    let age = now_epoch.saturating_sub(c.best_hit.ts_epoch);
                    if age > RECALL_MAX_AGE_SECS && !c.has_strong_exact {
                        return false;
                    }
                    if terms.len() >= 2 && c.matched_terms.len() < 2 && !c.has_strong_exact {
                        let any_exact = terms.iter().any(|t| {
                            let tl = t.to_lowercase();
                            c.best_hit.title.to_lowercase().contains(&tl)
                                || c.best_hit.content.to_lowercase().contains(&tl)
                        });
                        if !any_exact {
                            return false;
                        }
                    }
                    true
                })
                .collect();

            ranked.sort_by(|a, b| {
                b.matched_terms
                    .len()
                    .cmp(&a.matched_terms.len())
                    .then_with(|| b.has_strong_exact.cmp(&a.has_strong_exact))
                    .then_with(|| b.best_hit.score.total_cmp(&a.best_hit.score))
                    .then_with(|| b.best_hit.ts_epoch.cmp(&a.best_hit.ts_epoch))
            });
            ranked.truncate(3);

            let hits: Vec<Value> = ranked
                .into_iter()
                .map(|c| {
                    let h = c.best_hit;
                    json!({
                        "session_id": h.session_id,
                        "source": h.source,
                        "title": redact_secrets(&h.title),
                        "role": h.role,
                        "snippet": redact_secrets(&h.snippet),
                        "ts": h.ts,
                    })
                })
                .collect();

            let elapsed = start.elapsed().as_millis() as i64;
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: "l2".into(),
                channel: "hook".into(),
                agent: hook_agent.clone(),
                project: project.clone(),
                session_id: hook_sid,
                session_title: hook_stitle,
                operation: "read".into(),
                action: "hook:user-prompt-submit".into(),
                hit: !hits.is_empty(),
                items_returned: hits.len() as i64,
                tokens_served: 0,
                latency_ms: elapsed,
                detail: format!("terms={}", terms.join(",")),
            });
            let mut reminder_parts = Vec::new();
            if !hits.is_empty() {
                let lines: Vec<String> = hits
                    .iter()
                    .map(|h| {
                        format!(
                            "- [{}] {} | {} (session_id: {})",
                            h["source"].as_str().unwrap_or(""),
                            h["title"].as_str().unwrap_or(""),
                            h["snippet"].as_str().unwrap_or(""),
                            h["session_id"].as_str().unwrap_or(""),
                        )
                    })
                    .collect();
                reminder_parts.push(format!(
                    "<memory-recall-hints note=\"verify against current code before relying on these\">\n{}\n</memory-recall-hints>",
                    lines.join("\n")
                ));
            }
            if looks_like_recap(prompt) {
                reminder_parts.push(
                    "<memory-recall-hint>\nRecap request detected: get the time-window overview first via `memory_overview` (MCP) or `mrecall overview --since ... --until ...` (CLI) before drilling into individual sessions.\n</memory-recall-hint>"
                        .to_string(),
                );
            }
            let reminder = reminder_parts.join("\n");
            if use_antigravity_protojson {
                let agy_out = if reminder.is_empty() {
                    json!({})
                } else {
                    json!({
                        "injectSteps": [{
                            "systemMessage": {
                                "systemMessage": reminder,
                            }
                        }]
                    })
                };
                output::print_json(&agy_out)?;
            } else {
                let mut out_json = json!({
                    "hook": "user-prompt-submit",
                    "project": project,
                    "terms": terms,
                    "hits": hits,
                    "reminder": reminder,
                });
                if !reminder.is_empty() {
                    out_json["hookSpecificOutput"] = json!({
                        "hookEventName": "UserPromptSubmit",
                        "additionalContext": reminder,
                    });
                }
                output::print_json(&out_json)?;
            }
        }
        Some(("stop", _)) => {
            let cfg = match home.load_config() {
                Ok(c) => c,
                Err(_) if home.config_path().exists() => {
                    output::print_json(&json!({
                        "hook": "stop",
                        "project": project,
                        "paused": true,
                        "reason": "config_load_error",
                        "inserted": 0,
                    }))?;
                    return Ok(());
                }
                Err(_) => AppConfig::default(),
            };
            if cfg.privacy_paused {
                output::print_json(&json!({
                    "hook": "stop",
                    "project": project,
                    "paused": true,
                    "inserted": 0,
                }))?;
                return Ok(());
            }
            let roots = AdapterRoots::default_local();
            let inserted = match SourceKind::parse(&hook_agent) {
                Some(kind) if !matches!(kind, SourceKind::Generic | SourceKind::Manual) => {
                    sync_source(&db, &roots, kind, &cfg)
                        .ok()
                        .map(|s| s.events_inserted)
                        .unwrap_or(0)
                }
                _ => sync_all(&db, &roots, &cfg)
                    .ok()
                    .map(|r| r.total_inserted)
                    .unwrap_or(0),
            };
            output::print_json(&json!({
                "hook": "stop",
                "project": project,
                "paused": false,
                "inserted": inserted,
            }))?;
        }
        Some(("compact", _)) => {
            let start = Instant::now();
            let ctx = get_project_context(&db, &project, 1200)?;
            let elapsed = start.elapsed().as_millis() as i64;
            let l0_hit = ctx.l0_summary.is_some();
            let l0_tok = ctx
                .l0_summary
                .as_ref()
                .map(|m| m.token_estimate)
                .unwrap_or(0);
            let _ = db.record_cache_event(&NewCacheEvent {
                tier: "l0".into(),
                channel: "hook".into(),
                agent: hook_agent.clone(),
                project: project.clone(),
                session_id: hook_sid.clone(),
                session_title: hook_stitle.clone(),
                operation: "read".into(),
                action: "hook:compact".into(),
                hit: l0_hit,
                items_returned: i64::from(l0_hit),
                tokens_served: l0_tok,
                latency_ms: elapsed,
                detail: if l0_hit { "compact brief" } else { "no brief" }.into(),
            });
            if !ctx.l1_cards.is_empty() {
                let _ = db.record_cache_event(&NewCacheEvent {
                    tier: "l1".into(),
                    channel: "hook".into(),
                    agent: hook_agent.clone(),
                    project: project.clone(),
                    session_id: hook_sid,
                    session_title: hook_stitle,
                    operation: "read".into(),
                    action: "hook:compact".into(),
                    hit: true,
                    items_returned: ctx.l1_cards.len() as i64,
                    tokens_served: (ctx.total_tokens as i64 - l0_tok).max(0),
                    latency_ms: elapsed,
                    detail: format!("cards={}", ctx.l1_cards.len()),
                });
            }
            let mut reminder_lines = vec![format!(
                "<memory-recall-anchor project=\"{project}\" note=\"preserve these pointers during compaction\">"
            )];
            if let Some(ref l0) = ctx.l0_summary {
                reminder_lines.push(format!("Brief: {}", redact_secrets(&l0.summary)));
            }
            if let Some(ref ho) = ctx.active_handoff {
                reminder_lines.push(format!("Active handoff: {}", redact_secrets(&ho.title)));
            }
            if !ctx.l1_cards.is_empty() {
                let titles: Vec<String> = ctx
                    .l1_cards
                    .iter()
                    .take(5)
                    .map(|c| redact_secrets(&c.title))
                    .collect();
                reminder_lines.push(format!("Key cards: {}", titles.join("; ")));
            }
            reminder_lines.push("</memory-recall-anchor>".to_string());
            let reminder = reminder_lines.join("\n");
            output::print_json(&json!({
                "hook": "compact",
                "project": project,
                "reminder": reminder,
            }))?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn cmd_cache_stats(
    home: &MemoryHome,
    global_project: Option<&str>,
    sub: &ArgMatches,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    let proj = resolve_optional_project_name(global_project);
    let recent = *sub.get_one::<usize>("recent").unwrap_or(&10);
    let summary = db.cache_telemetry_summary(proj.as_deref(), recent)?;
    if json_mode {
        output::print_json(&summary)?;
    } else {
        output::print_cache_stats(&summary);
    }
    Ok(())
}

fn cmd_install_hooks(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let paths = HomePaths::default_local();
    let enabled = !sub.get_flag("disable");
    let with_prompt_recall = sub.get_flag("with-prompt-recall");
    let target = sub.get_one::<String>("agent").unwrap();
    let agents: Vec<&str> = if target.eq_ignore_ascii_case("all") {
        vec!["claude", "codex", "antigravity", "zcode"]
    } else {
        vec![target.as_str()]
    };
    let mut results = Vec::new();
    for a in agents {
        results.push(set_hook_enabled_with_options(
            &paths,
            &home.backups_dir(),
            a,
            enabled,
            "mrecall",
            with_prompt_recall,
        )?);
    }
    if json_mode {
        output::print_json(&results)?;
    } else {
        output::print_hooks(&results);
    }
    Ok(())
}

fn cmd_uninstall(home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let paths = HomePaths::default_local();
    let dry_run = sub.get_flag("dry-run") || !sub.get_flag("yes");
    if dry_run {
        let plan = inspect_uninstall_plan(home, &paths)?;
        if json_mode {
            output::print_json(&plan)?;
        } else {
            output::print_uninstall_plan(&plan);
        }
        return Ok(());
    }

    let opts = UninstallOptions {
        remove_agent_integrations: true,
        remove_cli_links: !sub.get_flag("keep-cli"),
        disable_watch: true,
        purge_data_dir: sub.get_flag("purge-data"),
    };
    let report = execute_uninstall(home, &paths, &opts)?;
    if json_mode {
        output::print_json(&report)?;
    } else {
        output::print_uninstall_report(&report);
    }
    Ok(())
}

fn cmd_distill(
    home: &MemoryHome,
    global_project: Option<&str>,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    let auto_approve = sub.get_flag("auto-approve");
    let projects: Vec<String> = if let Some(p) = resolve_optional_project_name(global_project) {
        vec![p]
    } else {
        db.list_projects()?
            .into_iter()
            .take(10)
            .map(|p| p.project)
            .collect()
    };
    let mut reports = Vec::new();
    for proj in projects {
        reports.push(distill_project_memories(&db, &proj, auto_approve)?);
    }
    let total_items: usize = reports
        .iter()
        .map(|r| usize::from(r.brief_created) + r.candidates_created)
        .sum();
    if total_items > 0 {
        let proj_ev = if reports.len() == 1 {
            reports[0].project.clone()
        } else {
            String::new()
        };
        let (sid_hint, stitle_hint) = db
            .latest_session_for_project(&proj_ev)
            .ok()
            .flatten()
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l1".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: proj_ev,
            session_id: sid_hint,
            session_title: stitle_hint,
            operation: "write".into(),
            action: "cli:distill".into(),
            hit: true,
            items_returned: total_items as i64,
            tokens_served: 0,
            latency_ms: 0,
            detail: format!("reports={} items={total_items}", reports.len()),
        });
    }
    if json_mode {
        output::print_json(&json!({ "reports": reports }))?;
    } else {
        for r in &reports {
            println!(
                "project={} sessions={} brief_created={} candidates_created={} skipped={}",
                r.project,
                r.sessions_scanned,
                r.brief_created,
                r.candidates_created,
                r.candidates_skipped
            );
        }
    }
    Ok(())
}

fn cmd_organize(
    home: &MemoryHome,
    global_project: Option<&str>,
    sub: &ArgMatches,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;

    if let Some(run_id) = sub.get_one::<String>("rollback") {
        let restored = rollback_organize_run_brief(&db, run_id)?;
        if json_mode {
            output::print_json(&json!({
                "run_id": run_id,
                "restored_brief": restored,
            }))?;
        } else if let Some(ref text) = restored {
            println!("Rolled back L0 brief from run {run_id}:\n{text}");
        } else {
            println!("Rolled back L0 brief from run {run_id} (no previous brief; active L0 invalidated).");
        }
        return Ok(());
    }

    if sub.get_flag("history") {
        let proj = resolve_optional_project_name(global_project);
        let runs = list_organize_runs(&db, proj.as_deref(), 20)?;
        if json_mode {
            output::print_json(&runs)?;
        } else {
            output::print_organize_history(&runs);
        }
        return Ok(());
    }

    if sub.get_flag("auto") {
        let cfg = home.load_config()?;
        if sub.get_flag("dry-run") {
            let (_, now_epoch) = now_iso_and_epoch();
            let usage = get_daily_organize_usage(&db, &cfg.auto_organize, now_epoch)?;
            let candidates = evaluate_auto_organize_candidates(&db, &cfg, now_epoch)?;
            let skipped_reason = if cfg.privacy_paused {
                Some("privacy_paused".to_string())
            } else if let Some(reason) = cfg
                .auto_organize
                .paused_reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(format!("paused: {reason}"))
            } else if usage.runs_today >= usage.runs_limit {
                Some("daily run budget exhausted".to_string())
            } else if usage.input_tokens_today >= usage.tokens_limit {
                Some("daily input token budget exhausted".to_string())
            } else if !candidates.iter().any(|c| c.eligible) {
                Some("no eligible projects".to_string())
            } else {
                Some("dry-run".to_string())
            };
            let report = AutoOrganizeTickReport {
                mode: cfg.auto_organize.mode,
                skipped_reason,
                usage,
                candidates,
                executed_run: None,
                quota_paused: cfg.auto_organize.paused_reason.clone(),
            };
            if json_mode {
                output::print_json(&report)?;
            } else {
                output::print_auto_organize_report(&report);
            }
            return Ok(());
        }

        let cancel = Arc::new(AtomicBool::new(false));
        let report = run_auto_organize_tick(&db, home, &cfg, cancel, |p| {
            if !json_mode {
                eprintln!("[{:>3}%] {:?}: {}", p.percent, p.stage, p.message);
            }
        })?;
        if json_mode {
            output::print_json(&report)?;
        } else {
            output::print_auto_organize_report(&report);
        }
        return Ok(());
    }

    let project_key = resolve_project_name(global_project);
    let agent_id = sub.get_one::<String>("agent").unwrap().to_string();
    let model = sub.get_one::<String>("model").cloned();
    let effort = sub.get_one::<String>("effort").cloned();
    let days = sub.get_one::<u32>("days").copied();
    let sources: Vec<String> = sub
        .get_many::<String>("source")
        .map(|it| it.cloned().collect())
        .unwrap_or_default();
    let max_sessions = *sub.get_one::<usize>("max-sessions").unwrap_or(&25);
    let token_cap = *sub.get_one::<usize>("token-cap").unwrap_or(&24_000);
    let write_mode = if sub.get_flag("apply") {
        OrganizeWriteMode::DirectApply
    } else {
        OrganizeWriteMode::PendingReview
    };

    let req = OrganizeRequest {
        project_key,
        agent_id,
        model,
        effort,
        days,
        sources,
        max_sessions,
        token_cap,
        generate_brief: true,
        extract_memories: true,
        check_obsolete: true,
        write_mode,
        include_native_memories: !sub.get_flag("no-native-memories"),
        since_event_id: None,
        since_native_mtime: None,
    };

    if sub.get_flag("dry-run") {
        let preview = preview_organize_scope(&db, &req)?;
        if json_mode {
            output::print_json(&preview)?;
        } else {
            output::print_organize_preview(&preview);
        }
        return Ok(());
    }

    let cancel = Arc::new(AtomicBool::new(false));
    let res = run_agent_organize(&db, &req, cancel, |p| {
        if !json_mode {
            eprintln!("[{:>3}%] {:?}: {}", p.percent, p.stage, p.message);
        }
    })?;
    if json_mode {
        output::print_json(&res)?;
    } else {
        output::print_organize_result(&res);
    }
    Ok(())
}

fn cmd_native_memories(
    home: &MemoryHome,
    global_project: Option<&str>,
    all_projects: bool,
    sub: &ArgMatches,
    caller: &str,
    json_mode: bool,
) -> Result<()> {
    let db = MemoryDb::open_home(home)?;
    let sync_stats = if sub.get_flag("sync") {
        let roots = AdapterRoots::default_local();
        Some(sync_native_memories(&db, &roots.native_memories)?)
    } else {
        None
    };

    if let Some(native_id) = sub.get_one::<String>("adopt") {
        let auto_load = sub.get_flag("auto-load");
        let adopted = adopt_native_memory(&db, native_id, auto_load)?;
        let (sid_hint, stitle_hint) = db
            .latest_session_for_project(&adopted.project)
            .ok()
            .flatten()
            .unwrap_or_default();
        let _ = db.record_cache_event(&NewCacheEvent {
            tier: "l1".into(),
            channel: "cli".into(),
            agent: caller.to_string(),
            project: adopted.project.clone(),
            session_id: sid_hint,
            session_title: stitle_hint,
            operation: "write".into(),
            action: "cli:native-adopt".into(),
            hit: true,
            items_returned: 1,
            tokens_served: adopted.token_estimate,
            latency_ms: 0,
            detail: adopted.title.clone(),
        });
        if json_mode {
            output::print_json(&json!({
                "sync": sync_stats,
                "adopted": adopted,
            }))?;
        } else {
            println!(
                "Adopted native memory `{native_id}` -> L1 {} [{}] {}",
                adopted.id, adopted.status, adopted.title
            );
        }
        return Ok(());
    }

    let global_only = sub.get_flag("global");
    let project = if global_only {
        None
    } else {
        resolve_scoped_project(&db, global_project, all_projects)
    };
    let scope = if global_only {
        Some("global")
    } else if project.is_some() {
        Some("project")
    } else {
        None
    };
    let agent = sub.get_one::<String>("agent").map(String::as_str);
    let start = Instant::now();
    let items = list_native_memories(&db, scope, project.as_deref(), agent, false)?;
    let elapsed = start.elapsed().as_millis() as i64;
    let proj_s = project.clone().unwrap_or_default();
    let (sid_hint, stitle_hint) = db
        .latest_session_for_project(&proj_s)
        .ok()
        .flatten()
        .unwrap_or_default();
    let _ = db.record_cache_event(&NewCacheEvent {
        tier: "l1".into(),
        channel: "cli".into(),
        agent: caller.to_string(),
        project: proj_s,
        session_id: sid_hint,
        session_title: stitle_hint,
        operation: "read".into(),
        action: "cli:native-memories".into(),
        hit: !items.is_empty(),
        items_returned: items.len() as i64,
        tokens_served: 0,
        latency_ms: elapsed,
        detail: format!("native={}", items.len()),
    });
    if json_mode {
        output::print_json(&json!({
            "sync": sync_stats,
            "count": items.len(),
            "items": items,
        }))?;
    } else {
        if let Some(ref st) = sync_stats {
            println!(
                "Synced native memories: scanned={} upserted={} removed={}",
                st.scanned_files, st.upserted, st.removed
            );
        }
        output::print_native_memories(&items);
    }
    Ok(())
}

fn cmd_dev(active_home: &MemoryHome, sub: &ArgMatches, json_mode: bool) -> Result<()> {
    let prod_home = MemoryHome::resolve_default_prod()?;
    let default_dev_home = MemoryHome::resolve_default_dev()?;

    match sub.subcommand() {
        Some(("status", _)) => {
            let override_cfg = read_active_dev_home_override(&prod_home);
            let stable_bin = stable_mrecall_binary_path(&prod_home);
            let backup_exists = has_prod_mrecall_backup(&prod_home);
            let current_exe = std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().into_owned());
            let payload = json!({
                "resolved_home": active_home.root().to_string_lossy(),
                "prod_home": prod_home.root().to_string_lossy(),
                "default_dev_home": default_dev_home.root().to_string_lossy(),
                "dev_override": override_cfg,
                "stable_mrecall_path": stable_bin.to_string_lossy(),
                "stable_mrecall_exists": stable_bin.exists(),
                "prod_backup_exists": backup_exists,
                "current_exe": current_exe,
            });
            if json_mode {
                output::print_json(&payload)?;
            } else {
                println!("Resolved home:      {}", active_home.root().display());
                println!("Production home:    {}", prod_home.root().display());
                println!("Default dev home:   {}", default_dev_home.root().display());
                if let Some(ref ov) = override_cfg {
                    println!(
                        "Active dev route:   {} (owner PID: {}, started: {})",
                        ov.home_dir, ov.owner_pid, ov.started_at
                    );
                } else {
                    println!("Active dev route:   none (production)");
                }
                println!(
                    "Stable mrecall:     {} (exists={}, prod_backup={})",
                    stable_bin.display(),
                    stable_bin.exists(),
                    backup_exists
                );
                if let Some(exe) = current_exe {
                    println!("Current executable: {exe}");
                }
            }
        }
        Some(("clone", args)) => {
            let src = match args.get_one::<String>("from") {
                Some(p) => MemoryHome::from_path(p),
                None => prod_home,
            };
            let dst = match args.get_one::<String>("to") {
                Some(p) => MemoryHome::from_path(p),
                None => default_dev_home,
            };
            let disable_auto = !args.get_flag("keep-auto-organize");
            let report = clone_home_for_dev(&src, &dst, disable_auto)?;
            if json_mode {
                output::print_json(&report)?;
            } else {
                println!(
                    "Cloned {} -> {} (db={}, config={}, auto_organize_disabled={})",
                    report.source_home.display(),
                    report.target_home.display(),
                    report.db_cloned,
                    report.config_cloned,
                    report.auto_organize_disabled
                );
            }
        }
        Some(("restore", _)) => {
            let report = restore_dev_agent_routing(&prod_home, None)?;
            if json_mode {
                output::print_json(&report)?;
            } else {
                println!(
                    "Restored production routing (override_cleared={}, binary_restored={})",
                    report.override_cleared, report.binary_restored
                );
            }
        }
        _ => unreachable!("dev subcommand_required is set"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn write_skill(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "# memory-recall skill\n").unwrap();
    }

    #[test]
    fn locate_default_skill_prefers_macos_and_windows_bundles_then_cwd_and_dev() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("Memory Recall.app/Contents/MacOS");
        let cwd = tmp.path().join("repo");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(&cwd).unwrap();

        let mac_skill = exe_dir.join("../Resources/skills/memory-recall/SKILL.md");
        let win_skill = exe_dir.join("skills/memory-recall/SKILL.md");
        let cwd_skill = cwd.join("skills/memory-recall/SKILL.md");
        let dev_skill = exe_dir.join("../../skills/memory-recall/SKILL.md");

        assert!(locate_default_skill_from(Some(&exe_dir), Some(&cwd)).is_none());

        write_skill(&dev_skill);
        assert_eq!(
            locate_default_skill_from(Some(&exe_dir), Some(&cwd)).as_deref(),
            Some(dev_skill.as_path())
        );

        write_skill(&cwd_skill);
        assert_eq!(
            locate_default_skill_from(Some(&exe_dir), Some(&cwd)).as_deref(),
            Some(cwd_skill.as_path())
        );

        write_skill(&win_skill);
        assert_eq!(
            locate_default_skill_from(Some(&exe_dir), Some(&cwd)).as_deref(),
            Some(win_skill.as_path())
        );

        write_skill(&mac_skill);
        assert_eq!(
            locate_default_skill_from(Some(&exe_dir), Some(&cwd)).as_deref(),
            Some(mac_skill.as_path())
        );
    }

    #[test]
    fn extract_prompt_terms_skips_stopwords_and_caps_at_four() {
        let terms = extract_prompt_terms("上次那个分页报错怎么修？看一下 pagination_fix 和 bm25 the and for");
        assert!(terms.len() <= 4);
        assert!(terms.iter().any(|t| t == "pagination_fix"));
        assert!(terms.iter().any(|t| t == "分页报错"));
        assert!(terms.iter().any(|t| t == "bm25"));
        assert!(!terms.iter().any(|t| t == "the" || t == "and" || t == "上次"));
    }

    #[test]
    fn session_start_guardrail_points_to_on_demand_retrieval() {
        let summary = assemble_session_start_summary(
            "myrepo",
            memory_core::MEMORY_GUARDRAIL_NOTICE,
            Some("Canonical brief"),
            None,
            &[],
        );
        assert!(summary.starts_with("<memory-recall-context project=\"myrepo\">"));
        assert!(summary.contains("<guardrail>\n"));
        assert!(summary.contains("memory_search"));
        assert!(summary.contains("memory_session_read"));
        assert!(!summary.contains("<status "));
        assert!(summary.ends_with("</memory-recall-context>"));

        let repo_summary = assemble_repo_context_summary(
            "myrepo",
            memory_core::MEMORY_GUARDRAIL_NOTICE,
            Some("Canonical brief"),
            None,
            &["[crates/core/src/watcher.rs] pitfall: Only watch .live-signal (id:abc)".into()],
        );
        assert!(repo_summary.contains("<context_pointers "));
        assert!(repo_summary.contains("memory_l1_read"));
        assert!(repo_summary.contains("mrecall memory l1-read --id"));
        assert!(!repo_summary.contains("<status "));

        let zh = memory_core::MEMORY_GUARDRAIL_NOTICE_ZH;
        assert!(zh.contains("以下仅为项目热摘要"));
        assert!(zh.contains("memory_search"));
        assert!(zh.contains("memory_session_read"));
        assert!(zh.contains("mrecall search"));
    }

    #[test]
    fn subagent_hook_payload_detection() {
        let db = MemoryDb::open_in_memory().unwrap();
        assert!(!is_subagent_hook_payload(&json!({}), None, &db));
        assert!(is_subagent_hook_payload(&json!({}), Some("claude:agent-abc"), &db));
        assert!(is_subagent_hook_payload(&json!({"parentConversationId": "root-1"}), None, &db));
        assert!(is_subagent_hook_payload(&json!({"nestingDepth": 1}), None, &db));
        assert!(is_subagent_hook_payload(&json!({"isSubagent": true}), None, &db));
    }

    #[test]
    fn looks_like_recap_detects_chinese_time_and_recap_prompts() {
        assert!(looks_like_recap("11月我都做了什么"));
        assert!(looks_like_recap("12 月回顾一下"));
        assert!(looks_like_recap("上次聊过什么"));
        assert!(!looks_like_recap("fix null pointer in parser.rs"));
    }
}
