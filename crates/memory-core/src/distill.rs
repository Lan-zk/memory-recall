//! Deterministic zero-LLM distillation from L2 conversation events into L0 briefs
//! and L1 candidate memory cards.

use std::collections::{BTreeMap, BTreeSet};

use crate::db::MemoryDb;
use crate::error::Result;
use crate::memory_mgr::{list_memories, propose_memory, write_l0};
use crate::models::{DistillReport, MemoryInput, SessionFilter};
use crate::redact::redact_secrets;
use crate::text::{compact_whitespace, estimate_tokens, is_synthetic_user_text, truncate_chars};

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
        let Some(detail) = db.get_session_detail(&sess.session_id, MAX_EVENTS_PER_SESSION)? else {
            continue;
        };
        for ev in detail.events {
            if !matches!(ev.role.as_str(), "user" | "assistant") {
                continue;
            }
            let text = ev.content.trim();
            if text.is_empty() || is_xml_noise(text) || is_candidate_noise(text) {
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

    // 1) Rank and propose top diverse L1 candidates
    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| b.ts_epoch.cmp(&a.ts_epoch)));

    let mut seen_titles: Vec<String> = existing
        .iter()
        .filter(|m| m.tier == "l1" && m.status != "archived")
        .map(|m| m.title.clone())
        .collect();
    let mut accepted_bullets: Vec<String> = Vec::new();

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
            summary: summary.clone(),
            body: c.body,
            status: Some(if auto_approve { "active" } else { "pending" }.to_string()),
            auto_load: auto_approve,
            source_session_id: Some(c.session_id),
            source_event_id: Some(c.event_id),
            source_agent: Some(c.source_agent),
            anchors: Vec::new(),
            superseded_by_id: None,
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
        accepted_bullets.push(format!("- {}: {}", c.title, summary));
        seen_titles.push(c.title);
        report.candidates_created += 1;
    }

    // 2) Only write L0 when missing AND concrete distilled takeaways were actually found.
    if !has_active_l0 && !accepted_bullets.is_empty() {
        let body = truncate_chars(&accepted_bullets.into_iter().take(6).collect::<Vec<_>>().join("\n"), 800);
        let _ = write_l0(db, project, &body, Some("distill"))?;
        report.brief_created = true;
    }

    Ok(report)
}

/// Build a concise, ready-to-paste prompt asking a coding agent to inspect recent
/// non-private cross-agent sessions for `project` and write back L0 brief + L1 memories.
pub fn build_agent_summary_prompt(db: &MemoryDb, project: &str) -> Result<String> {
    let project = project.trim();
    let sessions = if project.is_empty() {
        Vec::new()
    } else {
        db.list_sessions(&SessionFilter {
            project: Some(project.to_string()),
            include_private: false,
            limit: Some(MAX_SESSIONS_SCAN),
            ..Default::default()
        })?
    };

    let mut project_path = String::new();
    let mut grouped: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
    for s in &sessions {
        if project_path.is_empty() && !s.project_path.is_empty() {
            project_path = s.project_path.clone();
        }
        let date = s.last_ts.chars().take(10).collect::<String>();
        let clean_title = compact_whitespace(&redact_secrets(&s.title));
        let title = if clean_title.is_empty() || is_xml_noise(&clean_title) {
            "(untitled)".to_string()
        } else {
            truncate_chars(&clean_title, 72)
        };
        grouped
            .entry(s.source.clone())
            .or_default()
            .push((s.session_id.clone(), date, title));
    }

    let mut out = String::new();
    out.push_str(&format!(
        "请基于本地 memory-recall 归档，为项目 `{project}` 整理跨 Agent 持久记忆。\n"
    ));
    if !project_path.is_empty() {
        out.push_str(&format!("- 项目目录：`{project_path}`\n"));
    }
    out.push_str(&format!("- 最近非私密会话数：{}\n\n", sessions.len()));

    out.push_str("<recent_sessions>\n");
    if grouped.is_empty() {
        out.push_str("当前暂无已归档会话；请先确认项目名或执行 `mrecall sync`。\n");
    } else {
        for (source, items) in &grouped {
            out.push_str(&format!("### {source}（{}）\n", items.len()));
            for (sid, date, title) in items.iter().take(10) {
                let safe_title = crate::redact::neutralize_xml_closing_tag(title, "recent_sessions");
                out.push_str(&format!("- `{sid}` | {date} | {safe_title}\n"));
            }
            if items.len() > 10 {
                out.push_str(&format!("- … 其余 {} 条已省略\n", items.len() - 10));
            }
        }
    }
    out.push_str("</recent_sessions>\n\n");

    out.push_str("## 执行步骤\n");
    out.push_str(&format!(
        "1. **先读现状**：调用 `get_project_context(project=\"{project}\")` 查看现有 L0 简报与 active L1 记忆，避免重复写入或误删有效条目。\n"
    ));
    out.push_str("2. **按需深读**：使用 `memory_session_read`（或 `mrecall session <id> --limit 40`）只读高价值会话，跳过纯工具输出、日志噪音与一次性调试过程。\n");
    out.push_str("3. **增量更新 L0（`memory_l0_write`）**：\n");
    out.push_str("   - 仅保留读代码目录不易发现、且跨多轮会话反复影响正确性的项目硬事实（特有环境/工具前提、不可违背的项目红线、稳定架构边界）。\n");
    out.push_str("   - 最多 4 条要点、`≤ 300 字`，每条末尾标注真实来源 `[session:<id>]`；若现状已准确且无实质更新，跳过写入。\n");
    out.push_str("   - **不写**：看目录即知的结构/框架、跨项目个人偏好、当前分支/短期进度（属 Handoff）、L1 实现细节。\n");
    out.push_str("4. **沉淀 L1（`propose_project_memory`）**：\n");
    out.push_str("   - 仅写入脱离原对话仍可独立读懂的新增经验（`decision` / `rule` / `pitfall`），每条写明结论与依据。\n");
    out.push_str("   - 若新结论推翻了步骤 1 中读到的旧卡片，同步标记旧卡过时或说明替代关系；严禁写入任何密钥或 token。\n");
    Ok(out)
}

pub(crate) fn is_xml_noise(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with("<local-command-")
        || t.starts_with("<command-")
        || t.starts_with("<environment_context>")
        || t.starts_with("<system-reminder>")
        || t.starts_with("<permissions instructions>")
        || t.starts_with("<task-notification>")
        || t.starts_with("# AGENTS.md instructions")
        || is_synthetic_user_text(t)
}

/// Return true when a candidate memory card title or body matches known skill-header,
/// conversational-echo, or git-status boilerplate noise.
pub fn is_candidate_noise(s: &str) -> bool {
    let t = s.trim_start();
    if t.starts_with('{')
        || t.starts_with('[')
        || t.starts_with("Available agent types")
        || t.starts_with("Tool result:")
        || t.starts_with("<task-notification>")
        || t.starts_with("<USER_REQUEST>")
        || t.starts_with("<CONTEXT_SUMMARY>")
    {
        return true;
    }
    static NOISE_SET: std::sync::OnceLock<regex::RegexSet> = std::sync::OnceLock::new();
    let set = NOISE_SET.get_or_init(|| {
        const EXACT: &[&str] = &[
            "Base directory for this skill:",
            "SKILL.md",
            "## 项目识别",
            "本 skill 是",
            "我先复述一下",
            "复述一下我对",
            "请确认以下",
            "确认无误后再",
            "我目前做的假设",
            "你想知道",
            "请确认",
            "本地工作区原本处于干净状态",
            "同步 master 分支",
            "同步 main 分支",
            "The following is a summary of the conversation",
        ];
        const LOWER: &[&str] = &[
            "git checkout ",
            "git pull ",
            "clean compile",
            "working tree clean",
            "already up to date",
            "let me summarize my understanding",
            "<user_request>",
            "<context_summary>",
        ];
        let mut patterns = Vec::with_capacity(EXACT.len() + LOWER.len());
        for p in EXACT {
            patterns.push(regex::escape(p));
        }
        for p in LOWER {
            patterns.push(format!("(?i){}", regex::escape(p)));
        }
        regex::RegexSet::new(patterns).unwrap()
    });
    set.is_match(t)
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
