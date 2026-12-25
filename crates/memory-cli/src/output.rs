use memory_core::{
    truncate_chars, AgentConnectStatus, HandoffRecord, HookStatus, McpPingResult, MemoryRecord,
    OverviewStats, ProjectContext, ProjectSummary, SearchHit, SessionDetail, SessionRecord,
    SqlQueryResult, SyncReport, TableSchema,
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
        "Project Context: {} (tokens ~{}/{}, pending={}, conflict={}, truncated_cards={})",
        ctx.project,
        ctx.total_tokens,
        ctx.budget_tokens,
        ctx.pending_count,
        ctx.conflict_count,
        ctx.truncated_cards
    );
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
    let trunc = if res.truncated { " (truncated)" } else { "" };
    println!("\n{} row(s){trunc} in {}ms", res.row_count, res.elapsed_ms);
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
        println!(
            "{:<14} detected={:<5} mcp={:<5} scope={:<14} hooks={:<5} skill={:<5} {}",
            a.display_name, a.detected, a.mcp_configured, scope, a.hook_enabled, a.skill_installed, a.config_path
        );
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
