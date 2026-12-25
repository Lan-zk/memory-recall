//! Deterministic zero-LLM distillation from L2 conversation events into L0 briefs
//! and L1 candidate memory cards.

use std::collections::BTreeSet;

use crate::db::MemoryDb;
use crate::error::Result;
use crate::memory_mgr::{list_memories, propose_memory, write_l0};
use crate::models::{DistillReport, MemoryInput, SessionFilter};
use crate::redact::redact_secrets;
use crate::text::{compact_whitespace, estimate_tokens, truncate_chars};

const MAX_SESSIONS_SCAN: usize = 30;
const MAX_EVENTS_PER_SESSION: usize = 40;
const MAX_CANDIDATES: usize = 6;
const MIN_SCORE: i32 = 3;

/// Distill an L0 project brief (if missing) and up to 6 L1 candidate cards from recent
/// non-private L2 events for `project`. Idempotent: skips duplicates via title overlap.
pub fn distill_project_memories(
    db: &MemoryDb,
    project: &str,
    auto_approve: bool,
) -> Result<DistillReport> {
    let project = project.trim();
    let mut report = DistillReport {
        project: project.to_string(),
        ..Default::default()
    };
    if project.is_empty() {
        return Ok(report);
    }

    let sessions = db.list_sessions(&SessionFilter {
        project: Some(project.to_string()),
        include_private: false,
        limit: Some(MAX_SESSIONS_SCAN),
        ..Default::default()
    })?;
    report.sessions_scanned = sessions.len();
    if sessions.is_empty() {
        return Ok(report);
    }

    let existing = list_memories(db, Some("project"), Some(project), None, None)?;
    let has_active_l0 = existing
        .iter()
        .any(|m| m.tier == "l0" && m.status == "active" && !m.body.trim().is_empty());

    let mut agents = BTreeSet::new();
    let mut project_path = String::new();
    let mut topics = Vec::new();
    let mut latest_goal = String::new();

    struct ScoredCandidate {
        score: i32,
        kind: &'static str,
        title: String,
        body: String,
        session_id: String,
        event_id: i64,
        source_agent: String,
        ts_epoch: i64,
    }
    let mut candidates: Vec<ScoredCandidate> = Vec::new();

    for sess in &sessions {
        agents.insert(sess.source.clone());
        if project_path.is_empty() && !sess.project_path.is_empty() {
            project_path = sess.project_path.clone();
        }
        let clean_title = compact_whitespace(&redact_secrets(&sess.title));
        if !clean_title.is_empty()
            && !is_xml_noise(&clean_title)
            && topics.len() < 5
            && !topics.contains(&clean_title)
        {
            topics.push(truncate_chars(&clean_title, 48));
        }

        let Some(detail) = db.get_session_detail(&sess.session_id, MAX_EVENTS_PER_SESSION)? else {
            continue;
        };
        for ev in detail.events {
            if !matches!(ev.role.as_str(), "user" | "assistant") {
                continue;
            }
            let text = ev.content.trim();
            if text.is_empty() || is_xml_noise(text) {
                continue;
            }
            if latest_goal.is_empty()
                && ev.role == "user"
                && text.chars().count() >= 6
                && !is_candidate_noise(text)
            {
                latest_goal = truncate_chars(&compact_whitespace(&redact_secrets(text)), 120);
            }

            if is_candidate_noise(text) {
                continue;
            }
            if let Some((score, kind)) = score_turn(&ev.role, text) {
                let redacted = redact_secrets(text);
                let title = build_candidate_title(&redacted);
                if title.chars().count() < 4 {
                    continue;
                }
                let body = truncate_chars(&redacted, 420);
                candidates.push(ScoredCandidate {
                    score,
                    kind,
                    title,
                    body,
                    session_id: ev.session_id,
                    event_id: ev.id,
                    source_agent: ev.source,
                    ts_epoch: ev.ts_epoch,
                });
            }
        }
    }

    // 1) Synthesize L0 project brief if missing
    if !has_active_l0 {
        let mut lines = Vec::new();
        lines.push(format!("项目：{project}"));
        if !project_path.is_empty() {
            lines.push(format!("目录：{project_path}"));
        }
        if !agents.is_empty() {
            let list: Vec<_> = agents.into_iter().collect();
            lines.push(format!("活跃来源：{}", list.join("、")));
        }
        lines.push(format!("已归档会话：{} 条（自动提炼）", sessions.len()));
        if !topics.is_empty() {
            lines.push("近期主题：".to_string());
            for t in &topics {
                lines.push(format!("- {t}"));
            }
        }
        if !latest_goal.is_empty() {
            lines.push(format!("最近诉求：{latest_goal}"));
        }
        let body = truncate_chars(&lines.join("\n"), 800);
        let _ = write_l0(db, project, &body, Some("distill"))?;
        report.brief_created = true;
    }

    // 2) Rank and propose top diverse L1 candidates
    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| b.ts_epoch.cmp(&a.ts_epoch)));

    let mut seen_titles: Vec<String> = existing
        .iter()
        .filter(|m| m.tier == "l1" && m.status != "archived")
        .map(|m| m.title.clone())
        .collect();

    for c in candidates {
        if report.candidates_created >= MAX_CANDIDATES {
            break;
        }
        if seen_titles.iter().any(|t| titles_overlap(t, &c.title)) {
            report.candidates_skipped += 1;
            continue;
        }
        let summary = truncate_chars(&compact_whitespace(&c.body), 110);
        let _tok = estimate_tokens(&c.body);
        let input = MemoryInput {
            id: None,
            scope: "project".to_string(),
            project: project.to_string(),
            tier: "l1".to_string(),
            kind: c.kind.to_string(),
            title: c.title.clone(),
            summary,
            body: c.body,
            status: Some(if auto_approve { "active" } else { "pending" }.to_string()),
            auto_load: auto_approve,
            source_session_id: Some(c.session_id),
            source_event_id: Some(c.event_id),
            source_agent: Some(c.source_agent),
        };
        if auto_approve {
            let mut m = propose_memory(db, &input)?;
            if m.status != "active" {
                m = crate::memory_mgr::approve_memory(db, &m.id)?;
            }
            let _ = m;
        } else {
            let _ = propose_memory(db, &input)?;
        }
        seen_titles.push(c.title);
        report.candidates_created += 1;
    }

    Ok(report)
}

fn is_xml_noise(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with("<local-command-")
        || t.starts_with("<command-")
        || t.starts_with("<environment_context>")
        || t.starts_with("<system-reminder>")
        || t.starts_with("<permissions instructions>")
        || t.starts_with("<task-notification>")
        || t.starts_with("# AGENTS.md instructions")
}

fn is_candidate_noise(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with('{')
        || t.starts_with('[')
        || t.starts_with("Available agent types")
        || t.starts_with("Tool result:")
        || t.starts_with("<task-notification>")
}

fn score_turn(role: &str, text: &str) -> Option<(i32, &'static str)> {
    let len = text.chars().count();
    if len < 24 || len > 6000 {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let mut score = 0i32;

    let decision_hits = count_hits(
        &lower,
        text,
        &["决定", "方案", "采用", "统一", "架构", "选型", "最终", "改为", "迁移到"],
        &["decision", "decided", "architecture", "switch to", "migrate to", "chosen"],
    );
    let pitfall_hits = count_hits(
        &lower,
        text,
        &["根因", "坑", "修复", "报错", "失败", "原因", "不要", "避免", "注意", "冲突", "回归"],
        &["root cause", "workaround", "pitfall", "avoid", "must not", "regression", "crash"],
    );
    let rule_hits = count_hits(
        &lower,
        text,
        &["约定", "规范", "必须", "默认", "配置", "端口", "命令", "路径", "环境变量"],
        &["convention", "must", "default", "config", "port", "command", "env", "rule"],
    );

    score += (decision_hits + pitfall_hits + rule_hits) * 2;
    if text.contains("\n- ") || text.contains("\n* ") || text.contains("\n1. ") {
        score += 1;
    }
    if text.contains("```") {
        score += 1;
    }
    if role == "assistant" {
        score += 1;
    }
    if score < MIN_SCORE {
        return None;
    }

    let kind = if pitfall_hits >= decision_hits && pitfall_hits >= rule_hits && pitfall_hits > 0 {
        "pitfall"
    } else if rule_hits >= decision_hits && rule_hits > 0 {
        "rule"
    } else {
        "decision"
    };
    Some((score, kind))
}

fn count_hits(lower: &str, orig: &str, zh: &[&str], en: &[&str]) -> i32 {
    let mut n = 0i32;
    for kw in zh {
        if orig.contains(kw) {
            n += 1;
        }
    }
    for kw in en {
        if lower.contains(kw) {
            n += 1;
        }
    }
    n.min(3)
}

fn build_candidate_title(text: &str) -> String {
    for line in text.lines() {
        let cleaned = line
            .trim()
            .trim_start_matches('#')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .trim_start_matches('>')
            .trim()
            .trim_end_matches(':')
            .trim_end_matches('：')
            .trim();
        if cleaned.chars().count() >= 6 {
            return truncate_chars(&compact_whitespace(cleaned), 36);
        }
    }
    truncate_chars(&compact_whitespace(text), 36)
}

fn titles_overlap(a: &str, b: &str) -> bool {
    let ta: BTreeSet<String> = crate::tokenizer::tokenize_for_fts(a)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let tb: BTreeSet<String> = crate::tokenizer::tokenize_for_fts(b)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if ta.is_empty() || tb.is_empty() {
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    (inter / union) >= 0.55
}
