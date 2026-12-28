use memory_core::{
    truncate_chars, AgentConnectStatus, AutoOrganizeTickReport, CacheTelemetrySummary,
    HandoffRecord, HookStatus,
    McpPingResult, MemoryRecord, NativeMemoryRecord, NeedleMatch, OrganizePreview, OrganizeResult,
    OrganizeRunRecord, OverviewStats, ProjectContext, ProjectSummary, SearchHit, SessionDetail,
    SessionRecord, SqlQueryResult, SyncReport, TableSchema, UninstallPlan, UninstallReport,
};
use serde::Serialize;

pub fn print_json<T: Serialize>(value: &T) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub fn print_sync_report(report: &SyncReport) {
    if report.paused {
        println!("Sync paused (privacy_paused=true).");
        return;
    }
    println!(
        "Synced in {}ms: +{} inserted, {} ignored",
        report.duration_ms, report.total_inserted, report.total_ignored
    );
    for st in &report.adapters {
        println!(
            "  {:<12} scanned={} skipped={} +{} ignored={}",
            st.source, st.files_scanned, st.files_skipped, st.events_inserted, st.events_ignored
        );
        for w in &st.warnings {
            println!("    warn: {w}");
        }
    }
}

pub fn print_search_results(memory_hits: &[MemoryRecord], hits: &[SearchHit], hint: Option<&str>) {
    if memory_hits.is_empty() && hits.is_empty() {
        println!("No matching results.");
        if let Some(h) = hint {
            println!("Hint: {h}");
        }
        return;
    }
    if !memory_hits.is_empty() {
        println!("## L1 Memory Cards ({})", memory_hits.len());
        print_memories(memory_hits);
        if !hits.is_empty() {
            println!();
        }
    }
    if !hits.is_empty() {
        println!("## L2 Session Archive ({})", hits.len());
        print_search_hits(hits);
    }
}

pub fn print_search_hits(hits: &[SearchHit]) {
    if hits.is_empty() {
        println!("No matching results.");
        return;
    }
    for (i, h) in hits.iter().enumerate() {
        let star = if h.is_starred { " *" } else { "" };
        println!(
            "[{}] {} | {} | {} | {} (score {:.2}){}",
            i + 1,
            h.source,
            h.project,
            h.role,
            h.session_id,
            h.score,
            star
        );
        if !h.title.is_empty() {
            println!("    title: {}", h.title);
        }
        println!("    {}", h.snippet);
    }
}

pub fn print_overview(stats: &OverviewStats, projects: &[ProjectSummary], recent: &[SessionRecord]) {
    println!("Archive Overview");
    println!(
        "  Sessions: {} ({} private)  Events: {}  Projects: {}",
        stats.total_sessions, stats.private_sessions, stats.total_events, stats.total_projects
    );
    println!(
        "  Memories: {} active, {} pending, {} conflict  Handoffs: {}",
        stats.total_memories, stats.pending_memories, stats.conflict_memories, stats.total_handoffs
    );
    println!(
        "  DB Size:  {} bytes  Last Sync: {}",
        stats.db_size_bytes,
        stats.last_sync_at.as_deref().unwrap_or("never")
    );
    if !stats.sources.is_empty() {
        println!("\nSources:");
        for s in &stats.sources {
            println!(
                "  {:<14} sessions={:<4} events={:<6} last={}",
                s.display_name, s.session_count, s.event_count, s.last_ts
            );
        }
    }
    if !projects.is_empty() {
        println!("\nTop Projects:");
        for p in projects {
            println!(
                "  {:<20} sessions={:<4} events={:<6} active_mem={} pending={} conflict={}",
                p.project, p.session_count, p.event_count, p.memory_count, p.pending_count, p.conflict_count
            );
        }
    }
    if !recent.is_empty() {
        println!("\nRecent Sessions:");
        print_session_list(recent);
    }
}

pub fn print_session_list(sessions: &[SessionRecord]) {
    if sessions.is_empty() {
        println!("No sessions found.");
        return;
    }
    for s in sessions {
        let star = if s.is_starred { "★" } else { " " };
        let lock = if s.is_private { "[private] " } else { "" };
        println!(
            "{star} {:<24} {:<11} {:<16} turns={:<3} {lock}{}",
            truncate_chars(&s.session_id, 24),
            s.source,
            truncate_chars(&s.project, 16),
            s.turn_count,
            truncate_chars(&s.title, 60)
        );
    }
}

pub fn print_session_detail(detail: &SessionDetail, total_matching: usize, offset: usize) {
    let s = &detail.session;
    println!("Session: {} ({})", s.title, s.session_id);
    println!(
        "  Source: {}  Project: {}  Turns: {}  Events: {}  Starred: {}  Private: {}",
        s.source, s.project, s.turn_count, s.event_count, s.is_starred, s.is_private
    );
    if !s.tags.is_empty() {
        println!("  Tags: {}", s.tags.join(", "));
    }
    println!(
        "  Showing {} event(s) from offset {} (matching {total_matching}):\n",
        detail.events.len(),
        offset
    );
    for ev in &detail.events {
        println!("[#{} {} @ {}]", ev.id, ev.role, ev.ts);
        println!("{}\n", ev.content);
        if !ev.raw_tool_summary.is_empty() {
            println!("  (tools: {})\n", ev.raw_tool_summary);
        }
    }
}

pub fn print_context(ctx: &ProjectContext) {
    println!(
        "Project Context: {} (tokens ~{}/{}, pending={}, conflict={}, cold_cards={}, budget_truncated={}, truncated_cards={})",
        ctx.project,
        ctx.total_tokens,
        ctx.budget_tokens,
        ctx.pending_count,
        ctx.conflict_count,
        ctx.cold_cards_count,
        ctx.budget_truncated_cards,
        ctx.truncated_cards
    );
    if let Some(ref h) = ctx.hint {
        println!("Hint: {h}");
    }
    if !ctx.global_preferences.is_empty() {
        println!("\n## Global Preferences");
        for g in &ctx.global_preferences {
            println!("- {} — {}", g.title, g.summary);
        }
    }
    if let Some(ref l0) = ctx.l0_summary {
        println!("\n## Project Brief (L0)\n{}", l0.body.trim());
    }
    if let Some(ref ho) = ctx.active_handoff {
        println!("\n## Active Handoff: {} ({})\n{}", ho.title, ho.target_agent, ho.content_md.trim());
    }
    if !ctx.l1_cards.is_empty() {
        println!("\n## Active Knowledge Cards (L1)");
        for c in &ctx.l1_cards {
            println!("- [{}] {} ({}): {}", c.kind, c.title, c.id, c.summary);
        }
    }
    if !ctx.cold_card_titles.is_empty() {
        println!("\n## Cold L1 Cards (not auto-loaded; use `memory l1-read` or `--include-cold`)");
        for c in &ctx.cold_card_titles {
            println!("- [{}] {} ({}, ~{} tok)", c.kind, c.title, c.id, c.token_estimate);
        }
    }
}

pub fn print_memories(cards: &[MemoryRecord]) {
    if cards.is_empty() {
        println!("No memory cards found.");
        return;
    }
    for m in cards {
        let proj = if m.scope == "global" { "global" } else { m.project.as_str() };
        let conflict = m
            .conflict_with_id
            .as_deref()
            .map(|id| format!(" conflict_with={id}"))
            .unwrap_or_default();
        println!(
            "[{}|{}|{}] {} ({proj}) — {}{conflict}",
            m.tier, m.status, m.kind, m.title, m.id
        );
        println!("    {}", m.summary);
    }
}

pub fn print_handoffs(handoffs: &[HandoffRecord]) {
    if handoffs.is_empty() {
        println!("No handoffs found.");
        return;
    }
    for h in handoffs {
        let active = if h.is_active_next { " [ACTIVE]" } else { "" };
        println!(
            "{} | {} -> {} | {}{active}",
            h.id, h.project, h.target_agent, h.title
        );
    }
}

pub fn print_sql_result(res: &SqlQueryResult) {
    if res.columns.is_empty() {
        println!("(0 columns, {}ms)", res.elapsed_ms);
        return;
    }
    println!("{}", res.columns.join(" | "));
    println!("{}", "-".repeat(res.columns.len() * 14));
    for row in &res.rows {
        println!("{}", row.join(" | "));
    }
    let trunc = if res.truncated {
        format!(" (truncated at limit={})", res.row_limit)
    } else {
        String::new()
    };
    println!("\n{} row(s){trunc} in {}ms", res.row_count, res.elapsed_ms);
    if let Some(ref w) = res.warning {
        println!("WARNING: {w}");
    }
}

pub fn print_schema(tables: &[TableSchema]) {
    for t in tables {
        println!("{} ({})", t.name, t.table_type);
        for c in &t.columns {
            let pk = if c.pk { " PK" } else { "" };
            let nn = if c.not_null { " NOT NULL" } else { "" };
            println!("  - {} {}{}{}", c.name, c.col_type, nn, pk);
        }
    }
}

pub fn print_agents(agents: &[AgentConnectStatus]) {
    for a in agents {
        let scope = a.configured_scope.as_deref().unwrap_or("-");
        let mut flags = Vec::new();
        if a.mcp_configured && !a.mcp_binary_valid {
            flags.push("mcp_binary_missing");
        }
        if a.hook_enabled && !a.hook_binary_valid {
            flags.push("hook_binary_missing");
        }
        if let Some(ref warn) = a.hook_prereq_warning {
            flags.push(warn.as_str());
        }
        let warn_suffix = if flags.is_empty() {
            String::new()
        } else {
            format!(" [WARN: {}]", flags.join(", "))
        };
        println!(
            "{:<14} detected={:<5} mcp={:<5} scope={:<14} hooks={:<5} skill={:<5} {}{warn_suffix}",
            a.display_name, a.detected, a.mcp_configured, scope, a.hook_enabled, a.skill_installed, a.config_path
        );
        if a.mcp_configured && !a.mcp_binary_valid {
            if let Some(ref bin) = a.mcp_binary_path {
                println!("    ! MCP binary missing: {bin}");
            }
        }
        if a.hook_enabled && !a.hook_binary_valid {
            if let Some(ref bin) = a.hook_binary_path {
                println!("    ! Hook binary missing: {bin}");
            }
        }
        if let Some(ref warn) = a.hook_prereq_warning {
            println!("    ! Hook prerequisite warning: {warn}");
        }
    }
}

pub fn print_hooks(hooks: &[HookStatus]) {
    for h in hooks {
        println!(
            "{:<14} supported={:<5} enabled={:<5} {}",
            h.display_name, h.supported, h.enabled, h.config_path
        );
    }
}

pub fn print_ping(res: &McpPingResult) {
    if res.ok {
        println!(
            "MCP OK: {} {} ({}ms)",
            res.server_name.as_deref().unwrap_or("unknown"),
            res.server_version.as_deref().unwrap_or("?"),
            res.latency_ms
        );
    } else {
        println!(
            "MCP FAILED ({}ms): {}",
            res.latency_ms,
            res.error.as_deref().unwrap_or("unknown error")
        );
    }
}

pub fn print_needle_matches(needle: &str, days: u64, matches: &[NeedleMatch]) {
    if matches.is_empty() {
        println!("No files matching `{needle}` within the last {days} day(s).");
        return;
    }
    println!("Found {} candidate file(s) for `{needle}` (last {days} day(s)):", matches.len());
    for (i, m) in matches.iter().enumerate() {
        println!(
            "[{}] {} ({} bytes) {}",
            i + 1,
            m.source_hint,
            m.size_bytes,
            m.path
        );
        println!("    {}", m.snippet);
    }
}

pub fn print_uninstall_plan(plan: &UninstallPlan) {
    println!("Uninstall Plan (dry-run — pass --yes to execute):");
    if plan.agents.is_empty() {
        println!("  Agents: none configured");
    } else {
        println!("  Agents ({}):", plan.agents.len());
        for a in &plan.agents {
            let mut parts = Vec::new();
            if a.mcp_config_path.is_some() {
                parts.push("mcp");
            }
            if a.skill_path.is_some() {
                parts.push("skill");
            }
            if a.hook_config_path.is_some() {
                parts.push("hooks");
            }
            println!("    - {} ({}): {}", a.display_name, a.agent, parts.join(", "));
            if let Some(ref p) = a.mcp_config_path {
                println!("        mcp:   {p}");
            }
            if let Some(ref p) = a.skill_path {
                println!("        skill: {p}");
            }
            if let Some(ref p) = a.hook_config_path {
                println!("        hooks: {p}");
            }
        }
    }
    if plan.cli_paths.is_empty() {
        println!("  CLI links: none detected");
    } else {
        println!("  CLI links ({}):", plan.cli_paths.len());
        for p in &plan.cli_paths {
            println!("    - {p}");
        }
    }
    println!("  Watch active: {}", plan.watch_active);
    println!(
        "  Data dir: {} ({} bytes; preserved unless --purge-data is passed)",
        plan.data_dir, plan.data_size_bytes
    );
}

pub fn print_uninstall_report(report: &UninstallReport) {
    println!("Uninstall Complete:");
    println!(
        "  Agents cleaned: {}",
        if report.agents_cleaned.is_empty() {
            "none".to_string()
        } else {
            report.agents_cleaned.join(", ")
        }
    );
    println!("  Files modified/removed: {}", report.files_modified.len());
    println!("  Backups created: {}", report.backups_created.len());
    println!("  CLI links removed: {}", report.cli_links_removed.len());
    println!("  Watch disabled: {}", report.watch_disabled);
    println!("  Data purged: {}", report.data_purged);
    for w in &report.warnings {
        println!("  warn: {w}");
    }
}

pub fn print_organize_preview(p: &OrganizePreview) {
    println!("Organize Preview (dry-run — no agent spawned):");
    println!(
        "  Project: {} ({} existing active/pending memories, {} project native memories)",
        p.project_name, p.existing_memory_count, p.native_memory_count
    );
    println!(
        "  Scope: {} session(s), {} event(s), {} noise/tool excluded",
        p.session_count, p.event_count, p.excluded_noise_count
    );
    println!(
        "  Tokens: ~{} input / ~{} output (cap={}, truncated={})",
        p.estimated_input_tokens, p.estimated_output_tokens, p.token_cap, p.will_truncate
    );
    if !p.sources_breakdown.is_empty() {
        let src_str: Vec<String> = p
            .sources_breakdown
            .iter()
            .map(|(s, c)| format!("{s}:{c}"))
            .collect();
        println!("  Sources: {}", src_str.join(", "));
    }
    if !p.digest_preview.is_empty() {
        println!("\nDigest Preview:\n{}", p.digest_preview);
    }
}

pub fn print_organize_result(r: &OrganizeResult) {
    println!(
        "Organize Complete: agent={} model={} effort={} elapsed={}ms",
        r.agent_id,
        r.model_used.as_deref().unwrap_or("default"),
        r.effort_used.as_deref().unwrap_or("-"),
        r.elapsed_ms
    );
    println!(
        "  Tokens: est_in={} actual_in={} actual_out={}",
        r.estimated_input_tokens,
        r.actual_input_tokens
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string()),
        r.actual_output_tokens
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string()),
    );
    println!(
        "  Brief: applied={} proposed={}",
        r.brief_applied,
        r.proposed_brief.is_some()
    );
    println!(
        "  Cards: {}  Obsolete marked stale: {}",
        r.cards.len(),
        r.obsolete_marked_count
    );
    for c in &r.cards {
        println!("    - [{}|{}] {}", c.kind, c.status, c.title);
    }
    if let Some(ref warn) = r.raw_warning {
        println!("  warn: {warn}");
    }
}

pub fn print_auto_organize_report(r: &AutoOrganizeTickReport) {
    println!(
        "Auto-Organize ({:?}): runs_today={}/{} tokens_today={}/{}",
        r.mode,
        r.usage.runs_today,
        r.usage.runs_limit,
        r.usage.input_tokens_today,
        r.usage.tokens_limit
    );
    if let Some(ref reason) = r.skipped_reason {
        println!("  Skipped: {reason}");
    }
    if let Some(ref qp) = r.quota_paused {
        println!("  Quota/Auth Paused: {qp}");
    }
    if let Some(ref run) = r.executed_run {
        println!(
            "  Run {} [{}|{}]: project={} events={} native={} in={} cards={} conflicts={} stale={} brief_updated={}",
            run.id,
            run.trigger,
            run.status,
            run.project,
            run.events_consumed,
            run.native_memories_consumed,
            run.input_tokens,
            run.cards_applied,
            run.cards_conflicted,
            run.obsolete_marked,
            run.brief_updated
        );
        if !run.error_message.is_empty() {
            println!("    error: {}", run.error_message);
        }
    }
    if r.candidates.is_empty() {
        println!("  Candidates: none");
    } else {
        println!("  Candidates ({}):", r.candidates.len());
        for c in &r.candidates {
            let verdict = if c.eligible {
                "eligible".to_string()
            } else {
                format!("skip: {}", c.skip_reason.as_deref().unwrap_or("unknown"))
            };
            println!(
                "    - {} (ev={} sess={} native={} idle={}s cd={}s) [{verdict}]",
                c.project,
                c.new_events,
                c.new_sessions,
                c.new_native_memories,
                c.idle_secs,
                c.cooldown_remaining_secs
            );
        }
    }
}

pub fn print_organize_history(runs: &[OrganizeRunRecord]) {
    if runs.is_empty() {
        println!("No organize runs recorded.");
        return;
    }
    for r in runs {
        println!(
            "{} | {} | {} | {} | {} | ev={} in={} cards={} conflict={} stale={} brief={}",
            r.created_at,
            r.id,
            r.project,
            r.trigger,
            r.status,
            r.events_consumed,
            r.input_tokens,
            r.cards_applied,
            r.cards_conflicted,
            r.obsolete_marked,
            r.brief_updated
        );
        if !r.error_message.is_empty() {
            println!("    error: {}", r.error_message);
        }
    }
}

pub fn print_native_memories(items: &[NativeMemoryRecord]) {
    if items.is_empty() {
        println!("No native memories found.");
        return;
    }
    for m in items {
        let scope_label = if m.scope == "global" {
            "global"
        } else {
            m.project.as_str()
        };
        let adopted = if m.adopted_memory_id.is_some() {
            " [adopted]"
        } else {
            ""
        };
        let dismissed = if m.dismissed { " [dismissed]" } else { "" };
        println!(
            "[{}|{}|{}] {} ({scope_label}) — {}{adopted}{dismissed}",
            m.source_agent, m.scope, m.kind, m.title, m.id
        );
        println!("    {}", m.summary);
        println!("    origin: {}", m.origin_path);
    }
}

pub fn print_cache_stats(summary: &CacheTelemetrySummary) {
    let rate_7d = if summary.total_calls_7d > 0 {
        format!(
            "{}%",
            ((summary.total_hits_7d as f64 / summary.total_calls_7d as f64) * 100.0).round() as u32
        )
    } else {
        "-".to_string()
    };
    println!(
        "Cache Telemetry: 7d {}/{} hits ({rate_7d}), ~{} tokens served | all-time {}/{}",
        summary.total_hits_7d,
        summary.total_calls_7d,
        summary.tokens_served_7d,
        summary.total_hits_all,
        summary.total_calls_all
    );
    println!("  Tiers:");
    for t in &summary.tiers {
        println!(
            "    {:<3} 7d={}/{} all={}/{} tokens_7d={}",
            t.tier.to_ascii_uppercase(),
            t.hits_7d,
            t.calls_7d,
            t.hits_total,
            t.calls_total,
            t.tokens_served_7d
        );
    }
    if !summary.by_agent.is_empty() {
        println!("  Agents:");
        for a in &summary.by_agent {
            println!(
                "    {:<12} 7d={}/{} (L0:{} L1:{} L2:{}) channels=[{}]",
                a.agent,
                a.hits_7d,
                a.calls_7d,
                a.l0_hits_7d,
                a.l1_hits_7d,
                a.l2_hits_7d,
                a.channels.join(",")
            );
        }
    }
    if !summary.recent_events.is_empty() {
        println!("  Recent ({}):", summary.recent_events.len());
        for e in &summary.recent_events {
            println!(
                "    [{}|{}|{}] {} {} hit={} items={} {}",
                e.tier.to_ascii_uppercase(),
                e.channel,
                e.agent,
                e.project,
                e.action,
                e.hit,
                e.items_returned,
                e.created_at
            );
        }
    }
}
