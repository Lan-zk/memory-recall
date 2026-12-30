//! Safe isolated demo data seeding for development, visual QA, and screenshot verification.
//!
//! Safety invariant: `is_safe_isolated_home` rejects the user's default `~/.memory-recall`
//! directory so seeding NEVER mutates real archives, configs, or client histories.

use std::fs;
use std::path::Path;

use anyhow::{bail, Result};
use memory_core::{
    adopt_native_memory, list_native_memories, sync_native_memories, upsert_memory, write_l0,
    MemoryDb, MemoryHome, MemoryInput, NativeMemoryRoots, NewEvent,
};

pub fn is_safe_isolated_home(home: &MemoryHome) -> bool {
    let Ok(explicit) = std::env::var("MEMORY_RECALL_HOME") else {
        return false;
    };
    if explicit.trim().is_empty() {
        return false;
    }
    if let Some(real_home) = dirs::home_dir() {
        let default_dir = real_home.join(".memory-recall");
        if home.root() == default_dir {
            return false;
        }
        if let (Ok(a), Ok(b)) = (fs::canonicalize(home.root()), fs::canonicalize(&default_dir)) {
            if a == b {
                return false;
            }
        }
    }
    true
}

/// Seed realistic Chinese/English multi-agent fixtures into an isolated `MEMORY_RECALL_HOME`.
pub fn seed_demo_workspace(home: &MemoryHome, db: &MemoryDb) -> Result<()> {
    if !is_safe_isolated_home(home) {
        bail!(
            "Refusing to seed demo data outside an explicit isolated MEMORY_RECALL_HOME (got {})",
            home.root().display()
        );
    }

    // Create isolated fake client dirs for Connect Center & native migration previews.
    let fake_home = home.root().join("fake-home");
    for rel in [
        ".claude",
        ".codex",
        ".dsh",
        ".config/opencode",
        ".gemini/antigravity",
    ] {
        fs::create_dir_all(fake_home.join(rel))?;
    }
    // Intentionally DO NOT create `.zcode` so missing-agent UI state is exercised!
    let claude_cfg = fake_home.join(".claude.json");
    if !claude_cfg.exists() {
        fs::write(
            &claude_cfg,
            r#"{
  "mcpServers": {
    "memory-recall": {
      "command": "mrecall",
      "args": ["--project", "/Users/demo/workspace/memory-recall-desktop-workbench", "mcp"]
    }
  }
}
"#,
        )?;
    }
    let codex_cfg = fake_home.join(".codex/config.toml");
    if !codex_cfg.exists() {
        fs::write(
            &codex_cfg,
            "model = \"gpt-5-codex\"\n\n[projects.\"/Users/demo/workspace/memory-recall-desktop-workbench\"]\ntrust_level = \"trusted\"\n",
        )?;
    }
    let opencode_cfg = fake_home.join(".config/opencode/opencode.json");
    if !opencode_cfg.exists() {
        fs::write(
            &opencode_cfg,
            r#"{
  "mcp": {
    "memory-recall": {
      "type": "local",
      "command": ["mrecall", "mcp"],
      "enabled": true
    }
  }
}
"#,
        )?;
    }
    let dsh_cfg = fake_home.join(".dsh/config.json");
    if !dsh_cfg.exists() {
        fs::write(&dsh_cfg, "{\n  \"theme\": \"light\"\n}\n")?;
    }
    let agy_cfg = fake_home.join(".gemini/antigravity/mcp_config.json");
    if !agy_cfg.exists() {
        fs::write(&agy_cfg, "{\n  \"mcpServers\": {}\n}\n")?;
    }
    let claude_skill = fake_home.join(".claude/skills/memory-recall/SKILL.md");
    if !claude_skill.exists() {
        fs::create_dir_all(claude_skill.parent().unwrap())?;
        fs::write(&claude_skill, "# memory-recall skill (demo)\n")?;
    }
    let codex_skill = fake_home.join(".codex/skills/memory-recall/SKILL.md");
    if !codex_skill.exists() {
        fs::create_dir_all(codex_skill.parent().unwrap())?;
        fs::write(&codex_skill, "# memory-recall skill (demo)\n")?;
    }
    #[cfg(unix)]
    {
        let demo_bin_dir = home.root().join("demo-bin");
        let demo_bin = demo_bin_dir.join("mrecall");
        if !demo_bin.exists() {
            fs::create_dir_all(&demo_bin_dir)?;
            fs::write(&demo_bin, "#!/bin/sh\necho demo\n")?;
        }
        let local_link = fake_home.join(".local/bin/mrecall");
        if std::fs::symlink_metadata(&local_link).is_err() {
            fs::create_dir_all(local_link.parent().unwrap())?;
            let _ = std::os::unix::fs::symlink(&demo_bin, &local_link);
        }
    }
    let claude_hooks = fake_home.join(".claude/settings.json");
    if !claude_hooks.exists() {
        fs::write(
            &claude_hooks,
            r#"{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "",
        "hooks": [{ "type": "command", "command": "mrecall hook session-start", "_managed_by": "memory-recall" }]
      }
    ]
  }
}
"#,
        )?;
    }

    // Create sample local project dirs whose folder names match the seeded memory `project` keys
    // so `MemoryDb::reconcile_session_projects()` keeps session/memory links aligned.
    let proj_mr = home.root().join("repos/memory-recall");
    let proj_atlas = home.root().join("repos/atlas-billing");
    let proj_notes = home.root().join("repos/personal-dotfiles");
    fs::create_dir_all(&proj_mr)?;
    fs::create_dir_all(&proj_atlas)?;
    fs::create_dir_all(&proj_notes)?;

    // Ensure config.json exists in demo home so inspect_uninstall_plan reflects default watch_enabled=true.
    if !home.config_path().exists() {
        let cfg = home.load_config().unwrap_or_default();
        home.save_config(&cfg)?;
    }

    // Only seed DB once.
    if db.overview_stats()?.total_events > 0 {
        return Ok(());
    }

    let p1 = proj_mr.to_string_lossy().into_owned();
    let p2 = proj_atlas.to_string_lossy().into_owned();
    let p3 = proj_notes.to_string_lossy().into_owned();

    let events = vec![
        // Session 1: Antigravity — long Chinese title + tools + secret redaction example
        ev("demo-1", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "user",
            "我们把桌面端主线收敛到跨 Agent 上下文共享、原生会话续作和项目记忆接力台，底层三层引擎和只读 SQL 控制台放到「数据与设置 → 开发者透视」默认折叠。另外不要让 token 出现在日志里，例如 Bearer *** 或 sk-*** 都要先脱敏。",
            "", "2026-12-25T10:12:00Z", 1798193520),
        ev("demo-2", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "assistant",
            "已按北欧雾蓝（Nordic Mist）规范整理 5 个主界面与 ⌘K 快速命令：1) 全部对话与续作保持主从双栏；2) 卡片统一使用 1px 描边去除了双重阴影；3) 侧栏subtitle、状态 pill 与底部状态栏严格遵守 11px 最小字号下限。",
            "", "2026-12-25T10:13:10Z", 1798193590),
        ev("demo-3", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "tool",
            "read_file docs/design/nordic-gpui-spec.md → 577 lines verified, contrast AA+ checked",
            "read_file nordic-gpui-spec.md", "2026-12-25T10:14:00Z", 1798193640),
        // Empty-content tool-only record (must stay hidden when collapsed, show summary when expanded)
        ev("demo-3b", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "tool",
            "",
            "rg --files crates/memory-gui/src", "2026-12-25T10:14:20Z", 1798193660),
        // Totally blank non-text turn (must NEVER render an empty bubble)
        ev("demo-3c", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "assistant",
            "   ",
            "", "2026-12-25T10:14:40Z", 1798193680),
        ev("demo-4", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "assistant",
            "决定：MCP 接入中心默认推荐「项目级（Project-Scoped）」模式，避免无关项目的上下文污染；所有自动写入配置前都必须先备份原文件至 ~/.memory-recall/backups/ 并展示真实统一 diff。",
            "", "2026-12-25T10:15:30Z", 1798193730),
        ev("demo-5", "antigravity", "antigravity:10aaa29b", "memory-recall", &p1,
            "跨 Agent 上下文共享与北欧雾蓝桌面端视觉方案落地复盘及验收清单", "user",
            "太好了，继续检查 Rust 1.101.0 下 gpui-kit 1.1.0 的编译和 960x640 紧凑窗口的换行表现。",
            "", "2026-12-25T10:17:00Z", 1798193820),

        // Session 2: Codex CLI — SQLite Bigram FTS5
        ev("demo-6", "codex", "codex:8f41c2ab", "memory-recall", &p1,
            "中文 Bigram 分词与 FTS5 检索排序调优", "user",
            "中文没有空格分词，SQLite 默认 unicode61 对「跨项目交接」召回太弱，帮我设计确定性 Bigram + ASCII 保留分词器。",
            "", "2026-12-24T19:40:00Z", 1798141200),
        ev("demo-7", "codex", "codex:8f41c2ab", "memory-recall", &p1,
            "中文 Bigram 分词与 FTS5 检索排序调优", "assistant",
            "已实现 Overlapping Bigram + 标识符拆分方案，并配合 bm25(events_fts, 1.0, 3.0, 0.5) 让标题命中权重高于正文。同时对 FTS5 特殊操作符做了安全转义，避免用户输入引号或 AND/OR 导致查询报错。",
            "", "2026-12-24T19:42:30Z", 1798141350),
        ev("demo-8", "codex", "codex:8f41c2ab", "memory-recall", &p1,
            "中文 Bigram 分词与 FTS5 检索排序调优", "tool",
            "cargo test -p memory-core tokenizer → 9 passed in 0.04s",
            "cargo test tokenizer", "2026-12-24T19:43:10Z", 1798141390),

        // Session 3: Claude Code — Starred, DSH zstd framing
        ev("demo-9", "claude", "claude:3b7e9d10", "memory-recall", &p1,
            "修复 DSH 拼接 zstd 帧尾部截断崩溃", "user",
            "DSH 会话正在写入时 `.jsonl.zstd` 末尾可能只有半个 frame，增量同步时直接解压报错怎么办？",
            "", "2026-12-24T15:10:00Z", 1798125000),
        ev("demo-10", "claude", "claude:3b7e9d10", "memory-recall", &p1,
            "修复 DSH 拼接 zstd 帧尾部截断崩溃", "assistant",
            "避坑：按 magic header `28 b5 2f fd` 逐帧切分，遇到未完成的尾帧时保留上次 byte_offset 水位，不推进到尾帧之后，等下次同步补齐完整帧再入库，确保 0 丢失且 0 重复。",
            "", "2026-12-24T15:12:40Z", 1798125160),

        // Session 4: OpenCode — Atlas billing service
        ev("demo-11", "opencode", "opencode:7c22aa19", "atlas-billing", &p2,
            "账单对账任务幂等键设计与重试策略", "user",
            "支付回调偶发重复投递，我们要把结算任务的幂等键统一改成 invoice_id + billing_cycle 吗？",
            "", "2026-12-23T11:20:00Z", 1798024800),
        ev("demo-12", "opencode", "opencode:7c22aa19", "atlas-billing", &p2,
            "账单对账任务幂等键设计与重试策略", "assistant",
            "建议额外拼上 currency_code，防止多币种客户同月切换结算币种时撞键；重试队列保持指数退避，上限 6 次后转入死信待人工复核。",
            "", "2026-12-23T11:22:00Z", 1798024920),

        // Session 5: DeepSeek Harness — Atlas billing API key note
        ev("demo-13", "dsh", "dsh:5e9012ff", "atlas-billing", &p2,
            "OpenCode v2 Schema 兼容与密钥脱敏检查", "user",
            "测试环境配置文件里不小心写了 api_key=*** 和 password=***，迁移会话前一定要自动掩码。",
            "", "2026-12-22T18:05:00Z", 1797962700),
        ev("demo-14", "dsh", "dsh:5e9012ff", "atlas-billing", &p2,
            "OpenCode v2 Schema 兼容与密钥脱敏检查", "assistant",
            "已在迁移和交接稿导出前统一调用 redact_with_count，覆盖 Bearer、sk-、ghp_、AKIA、api_key=、token=、password=、中文密码和 PEM 私钥块。",
            "", "2026-12-22T18:07:20Z", 1797962840),

        // Session 6: Claude Code — Private session!
        ev("demo-15", "claude", "claude:priv-901", "personal-dotfiles", &p3,
            "本地 SSH 与私有仓库访问凭证轮换清单", "user",
            "这份笔记包含我本机的私有 SSH host 别名与轮换节奏，设为私密后绝不能出现在跨 Agent 共享或 MCP 检索结果里。",
            "", "2026-12-21T20:15:00Z", 1797884100),
        ev("demo-16", "claude", "claude:priv-901", "personal-dotfiles", &p3,
            "本地 SSH 与私有仓库访问凭证轮换清单", "assistant",
            "已标记为私密会话。在列表里仅你本人可见，所有项目记忆、交接稿导出与 MCP 查询都会自动跳过该会话。",
            "", "2026-12-21T20:16:00Z", 1797884160),
    ];

    let mut events = events;
    // Seed 21 additional projects (24 total) to stress-test sidebar top-8 + searchable Project Picker.
    let extra_projects = [
        ("nova-gateway", "codex", "HTTP/3 边缘路由与限流配置检查", 1797800000i64),
        ("orbit-scheduler", "claude", "分布式 Cron 租约续期边界排查", 1797790000),
        ("pulse-telemetry", "opencode", "OpenTelemetry 采样率与 Span 聚合规则", 1797780000),
        ("kestrel-auth", "dsh", "OAuth2 PKCE 刷新令牌轮换校验", 1797770000),
        ("harbor-sync", "codex", "增量快照压缩与断点续传状态机", 1797760000),
        ("quartz-search", "claude", "倒排索引分片合并阈值调优", 1797750000),
        ("verge-ui", "antigravity", "设计令牌对比度回归验证清单", 1797740000),
        ("cobalt-worker", "opencode", "任务队列背压与死信重放脚本", 1797730000),
        ("drift-etl", "dsh", "Parquet Schema 演化兼容测试", 1797720000),
        ("lumen-docs", "claude", "多语言 API 文档静态构建加速", 1797710000),
        ("relay-proxy", "codex", "WebSocket 心跳超时重连退避", 1797700000),
        ("amber-cache", "opencode", "LRU-K 淘汰策略基准测试结果", 1797690000),
        ("forge-ci", "claude", "Windows NSIS 打包 UTF-8 参数修复", 1797680000),
        ("beacon-alerts", "antigravity", "告警聚合静默窗口规则重构", 1797670000),
        ("strata-db", "codex", "SQLite WAL Checkpoint 锁竞争分析", 1797660000),
        ("nexus-cli", "dsh", "子命令补全脚本生成与安装路径", 1797650000),
        ("delta-billing", "opencode", "按量计费阶梯单价舍入校验", 1797640000),
        ("cypress-qa", "claude", "端到端截图回归基线更新规范", 1797630000),
        ("frost-edge", "codex", "CDN 缓存键规范化规则整理", 1797620000),
        ("solaris-api", "antigravity", "GraphQL 查询复杂度限额设定", 1797610000),
        ("timber-logs", "dsh", "结构化日志脱敏字段白名单审查", 1797600000),
    ];
    for (idx, (slug, source, title, epoch)) in extra_projects.iter().enumerate() {
        let proj_dir = home.root().join("repos").join(slug);
        fs::create_dir_all(&proj_dir)?;
        let p_str = proj_dir.to_string_lossy().into_owned();
        let sid = format!("{source}:stress-{idx:02}");
        let ts_day = 20u32.saturating_sub((idx / 2) as u32).max(1);
        let ts_u = format!("2026-12-{ts_day:02}T09:{:02}:00Z", idx % 55);
        let ts_a = format!("2026-12-{ts_day:02}T09:{:02}:30Z", idx % 55);
        events.push(ev(
            &format!("stress-{idx:02}-u"),
            source,
            &sid,
            slug,
            &p_str,
            title,
            "user",
            &format!("检查 {slug} 模块的近期决策与配置边界：{title}。"),
            "",
            &ts_u,
            *epoch,
        ));
        events.push(ev(
            &format!("stress-{idx:02}-a"),
            source,
            &sid,
            slug,
            &p_str,
            title,
            "assistant",
            &format!("决定：保持 {slug} 默认安全策略并补充单元测试与回滚说明。"),
            "",
            &ts_a,
            epoch + 30,
        ));
    }

    // Give `nova-gateway` a 2nd session from another agent so curated view shows cross-agent breadth.
    let nova_dir = home.root().join("repos/nova-gateway");
    let nova_path = nova_dir.to_string_lossy().into_owned();
    events.push(ev(
        "nova-s2-u",
        "claude",
        "claude:nova-s2",
        "nova-gateway",
        &nova_path,
        "限流熔断阈值压测复盘",
        "user",
        "压测 QPS 到 8k 时边缘网关 429 抖动明显，要不要调大 burst？",
        "",
        "2026-12-21T14:10:00Z",
        1797862200,
    ));
    events.push(ev(
        "nova-s2-a",
        "claude",
        "claude:nova-s2",
        "nova-gateway",
        &nova_path,
        "限流熔断阈值压测复盘",
        "assistant",
        "决定：维持令牌桶稳态速率，将突发 burst 上限从 120 调至 240 并加观测指标。",
        "",
        "2026-12-21T14:11:00Z",
        1797862260,
    ));

    // Seed a bot/noise path (`.orca/bots/news/out`) so smart filtering visibly hides it from 常用项目.
    let bot_dir = fake_home.join(".orca/bots/news/out");
    fs::create_dir_all(&bot_dir)?;
    let bot_path = bot_dir.to_string_lossy().into_owned();
    events.push(ev(
        "bot-news-1",
        "codex",
        "codex:bot-news-01",
        "news",
        &bot_path,
        "每日早报自动抓取任务",
        "user",
        "汇总今日 AI 动态并输出简报。",
        "",
        "2026-12-24T08:00:00Z",
        1798099200,
    ));
    events.push(ev(
        "bot-news-2",
        "codex",
        "codex:bot-news-01",
        "news",
        &bot_path,
        "每日早报自动抓取任务",
        "assistant",
        "已写入今日早报输出目录。",
        "",
        "2026-12-24T08:01:00Z",
        1798099260,
    ));

    db.insert_events_batch(&events)?;
    db.set_session_starred("claude:3b7e9d10", true)?;
    db.set_session_starred("antigravity:10aaa29b", true)?;
    db.set_session_private("claude:priv-901", true)?;

    // Project brief (L0) — realistic multi-line overview to verify read/edit modes with zero clipping.
    write_l0(
        db,
        "memory-recall",
        "统一收录 Claude Code / Codex CLI / OpenCode / DSH / Antigravity 的本地对话与关键决策，主推跨 Agent 原生续作、精选交接稿与项目记忆接力。\n技术栈：Rust Workspace（memory-core / memory-cli / memory-mcp / memory-gui），SQLite WAL + FTS5 中文 Bigram，GPUI 1.1.0 北欧雾蓝桌面端。\n常用命令：cargo test --workspace、cargo build --bin memory-recall-app、mrecall context --project memory-recall。\n安全边界：默认仅存本机 ~/.memory-recall，改写外部配置前必备份并展示统一 diff，自动脱敏常见密钥与令牌。\n当前推进：已完成干净卸载引擎、项目简报阅读/编辑态优化与 CLI 检索对齐，正在验收 1360×860 与 960×640 桌面端布局。",
        Some("antigravity"),
    )?;
    write_l0(
        db,
        "atlas-billing",
        "多币种结算与账单对账微服务，要求所有异步回调与结算任务具备严格幂等键和可追溯重试记录。",
        Some("builtin:deepseek"),
    )?;

    // Confirmed project memories (L1)
    let ev_decision_id = db
        .get_session_detail("antigravity:10aaa29b", 20)?
        .and_then(|d| {
            d.events
                .iter()
                .find(|e| e.event_uid == "demo-4")
                .map(|e| e.id)
        });
    let ev_dsh_id = db
        .get_session_detail("claude:3b7e9d10", 20)?
        .and_then(|d| d.events.get(1).map(|e| e.id));
    let ev_fts_id = db
        .get_session_detail("codex:8f41c2ab", 20)?
        .and_then(|d| d.events.get(1).map(|e| e.id));

    upsert_memory(
        db,
        &MemoryInput {
            id: Some("mem-mcp-scope".into()),
            scope: "project".into(),
            project: "memory-recall".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "MCP 默认采用项目级接入".into(),
            summary: "避免跨项目无关上下文污染新会话".into(),
            body: "在 Agent 接入中心默认选中「项目级（推荐）」模式（--project <dir> mcp），仅在用户显式需要跨项目回忆时切换到全库模式。".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: Some("antigravity:10aaa29b".into()),
            source_event_id: ev_decision_id,
            source_agent: Some("antigravity".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    upsert_memory(
        db,
        &MemoryInput {
            id: Some("mem-fts-bigram".into()),
            scope: "project".into(),
            project: "memory-recall".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "中文检索统一走确定性 Bigram 分词".into(),
            summary: "配合 bm25(1.0, 3.0, 0.5) 提升标题命中率".into(),
            body: "所有入库文本通过 tokenize_for_fts 生成重叠 Bigram 与拆分后的标识符，查询前安全转义 FTS5 操作符。".into(),
            status: Some("active".into()),
            auto_load: false,
            source_session_id: Some("codex:8f41c2ab".into()),
            source_event_id: ev_fts_id,
            source_agent: Some("codex".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    // Global shared personal preferences
    upsert_memory(
        db,
        &MemoryInput {
            id: Some("pref-zh-concise".into()),
            scope: "global".into(),
            project: String::new(),
            tier: "l1".into(),
            kind: "preference".into(),
            title: "中文回复简洁直接，先结论后依据".into(),
            summary: "避免冗余客套与重复总结".into(),
            body: "代码说明、排障与设计评审优先用清晰中文陈述关键决定、文件位置与验证结果。".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("manual".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;
    upsert_memory(
        db,
        &MemoryInput {
            id: Some("pref-backup-first".into()),
            scope: "global".into(),
            project: String::new(),
            tier: "l1".into(),
            kind: "preference".into(),
            title: "改写外部配置前必备份并展示 diff".into(),
            summary: "所有写操作可回滚、幂等".into(),
            body: "涉及 ~/.claude、~/.codex、~/.dsh 或项目仓库配置文件时，先备份到 ~/.memory-recall/backups/ 再原子写入。".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("manual".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    // Active UI typography rule (zero-approval demo keeps 0 pending/conflict items).
    let _ = ev_fts_id;
    upsert_memory(
        db,
        &MemoryInput {
            id: Some("mem-ui-floor".into()),
            scope: "project".into(),
            project: "memory-recall".into(),
            tier: "l1".into(),
            kind: "rule".into(),
            title: "所有界面文字遵守 11px 最小字号下限".into(),
            summary: "CJK 导航/按钮/胶囊优先 12px".into(),
            body: "侧栏副标题、状态 pill、时间戳与底部状态栏均不得小于 11px，避免低密度屏幕发虚。".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: Some("antigravity:10aaa29b".into()),
            source_event_id: ev_decision_id,
            source_agent: Some("antigravity".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    upsert_memory(
        db,
        &MemoryInput {
            id: Some("mem-stale-theme".into()),
            scope: "project".into(),
            project: "memory-recall".into(),
            tier: "l1".into(),
            kind: "verify".into(),
            title: "旧版暗色毛玻璃配色已冻结待复核".into(),
            summary: "方案 A 已切换至北欧雾蓝浅色主题".into(),
            body: "早先草拟的深色毛玻璃主题已被「北欧雾蓝（Nordic Mist）」浅色工作台取代，请确认是否归档。".into(),
            status: Some("stale".into()),
            auto_load: false,
            source_session_id: Some("claude:3b7e9d10".into()),
            source_event_id: ev_dsh_id,
            source_agent: Some("claude".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    // Demo keeps zero legacy pending/conflict items so the zero-approval UI is clean by default.
    upsert_memory(
        db,
        &MemoryInput {
            id: Some("mem-atlas-idempotent".into()),
            scope: "project".into(),
            project: "atlas-billing".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "结算幂等键包含 currency_code".into(),
            summary: "防止多币种客户同月切换币种撞键".into(),
            body: "幂等键格式统一为 invoice_id:billing_cycle:currency_code，最多重试 6 次后转死信。".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: Some("opencode:7c22aa19".into()),
            source_event_id: None,
            source_agent: Some("builtin:deepseek".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )?;

    // Sample MCP live traces for Developer Insights
    db.record_mcp_trace(
        "get_project_context",
        Some("memory-recall"),
        r#"{"project":"memory-recall","budget":4000}"#,
        "loaded 2 globals + L0 + 2 L1 (~310 tok)",
        4,
        false,
    )?;
    db.record_mcp_trace(
        "memory_search",
        Some("memory-recall"),
        r#"{"query":"Bigram FTS5","limit":10}"#,
        "3 hits (top score 6.42)",
        7,
        false,
    )?;
    db.record_mcp_trace(
        "memory_sql_query",
        Some("memory-recall"),
        r#"{"sql":"DELETE FROM events;"}"#,
        "blocked write statement (read-only guard)",
        1,
        true,
    )?;

    // Rich 7-day multi-tier cache hit + write telemetry for live route canvas & 4 GPU charts.
    let (_, now_epoch) = memory_core::now_iso_and_epoch();
    let ce = |tier: &str, channel: &str, agent: &str, project: &str, sid: &str, stitle: &str, op: &str, action: &str, hit: bool, items: i64, tokens: i64, latency: i64, detail: &str, age_secs: i64| {
        let ep = now_epoch - age_secs;
        let iso = memory_core::text::epoch_to_iso_and_secs(ep).0;
        let ev = memory_core::NewCacheEvent {
            tier: tier.into(),
            channel: channel.into(),
            agent: agent.into(),
            project: project.into(),
            session_id: sid.into(),
            session_title: stitle.into(),
            operation: op.into(),
            action: action.into(),
            hit,
            items_returned: items,
            tokens_served: tokens,
            latency_ms: latency,
            detail: detail.into(),
        };
        (ev, iso, ep)
    };
    let d = 86_400i64;
    for (ev, iso, ep) in [
        // Day -6..-1 spread for smooth AreaChart, BarChart, Donut, and Sankey
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief injected", 6 * d + 1200),
        ce("l2", "mcp", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "mcp:memory_search", true, 3, 0, 7, "hits=3", 6 * d + 600),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief injected", 5 * d + 3600),
        ce("l1", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:get_project_context", true, 2, 160, 5, "cards=2", 5 * d + 2000),
        ce("l2", "mcp", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "mcp:memory_search", false, 0, 0, 9, "miss", 5 * d + 900),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief injected", 4 * d + 1800),
        ce("l1", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:context", true, 3, 390, 6, "cards=3", 4 * d + 1500),
        ce("l1", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:get_project_context", true, 1, 120, 5, "cards=1", 4 * d + 900),
        ce("l2", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:memory_search", true, 2, 0, 7, "hits=2", 4 * d + 400),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief injected", 3 * d + 2400),
        ce("l1", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 3, 410, 4, "cards=3", 3 * d + 2300),
        ce("l2", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:search", true, 4, 0, 8, "hits=4", 3 * d + 1100),
        ce("l0", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:get_project_context", true, 1, 96, 5, "brief hit", 2 * d + 3200),
        ce("l1", "mcp", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "mcp:get_project_context", true, 2, 290, 5, "cards=2", 2 * d + 1800),
        ce("l2", "mcp", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "mcp:memory_search", true, 5, 0, 6, "hits=5", 2 * d + 900),
        ce("l0", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:context", true, 1, 182, 6, "brief hit", 2 * d + 300),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief injected", d + 3000),
        ce("l1", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 3, 410, 4, "cards=3", d + 2950),
        ce("l2", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:memory_search", true, 2, 0, 7, "hits=2", d + 1600),
        ce("l0", "mcp", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "mcp:get_project_context", false, 0, 0, 5, "miss", d + 900),
        ce("l1", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:context", true, 2, 240, 6, "cards=2", d + 600),
        // Today spread across last 24h so the 24h scrubber timeline looks alive and interactive
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief hit", 21 * 3600),
        ce("l1", "mcp", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "mcp:get_project_context", true, 2, 240, 6, "cards=2", 19 * 3600),
        ce("l2", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:memory_search", true, 3, 0, 8, "hits=3", 17 * 3600),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief hit", 15 * 3600 + 600),
        ce("l0", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:context", true, 1, 182, 5, "brief hit", 15 * 3600 + 300),
        ce("l1", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:get_project_context", true, 2, 190, 5, "cards=2", 13 * 3600),
        ce("l2", "cli", "zcode", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:search", false, 0, 0, 9, "miss", 11 * 3600),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief hit", 9 * 3600 + 900),
        ce("l1", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 3, 390, 5, "cards=3", 9 * 3600 + 300),
        ce("l0", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:get_project_context", true, 1, 96, 5, "brief hit", 6 * 3600),
        ce("l1", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "read", "cli:context", true, 2, 260, 6, "cards=2", 4 * 3600),
        ce("l2", "mcp", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "mcp:memory_search", true, 4, 0, 7, "hits=4", 3 * 3600),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief hit", 2 * 3600 + 600),
        // Newest 5 feed the live route hop strip!
        ce("l2", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:memory_search", true, 3, 0, 7, "hits=3 q=幂等", 3900),
        ce("l1", "cli", "codex", "memory-recall", "codex:8f41c2ab", "中文 Bigram 分词与 FTS5 检索排序调优", "write", "organize:cards", true, 2, 0, 12, "applied=2", 2400),
        ce("l0", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:get_project_context", true, 1, 96, 5, "brief hit", 1500),
        ce("l1", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 3, 410, 4, "cards=3", 600),
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 182, 4, "brief injected", 90),
        // Older than 7d for All-Time toggle
        ce("l0", "hook", "claude", "memory-recall", "claude:3b7e9d10", "修复 DSH 拼接 zstd 帧尾部截断崩溃", "read", "hook:session-start", true, 1, 175, 4, "old hit", 10 * d),
        ce("l2", "mcp", "opencode", "atlas-billing", "opencode:7c22aa19", "账单对账任务幂等键设计与重试策略", "read", "mcp:memory_search", true, 3, 0, 9, "old hit", 12 * d),
    ] {
        db.record_cache_event_at(&ev, &iso, ep)?;
    }

    // Mark watermarks so "上次同步" displays cleanly
    let now = memory_core::now_iso_and_epoch().0;
    db.set_watermark(&memory_core::WatermarkRecord {
        source_key: "demo-seed".into(),
        source: "antigravity".into(),
        path: fake_home.join(".gemini/antigravity").to_string_lossy().into_owned(),
        mtime: 0,
        size: 0,
        byte_offset: 0,
        last_rowid: 0,
        updated_at: now,
    })?;

    // Seed realistic multi-agent native memory files under fake-home and run the real read-only indexer.
    let claude_mem_dir = fake_home.join(".claude/projects/demo-memory-recall/memory");
    fs::create_dir_all(&claude_mem_dir)?;
    fs::write(
        claude_mem_dir.join("dsh-zstd-frames.md"),
        "---\nname: DSH zstd 帧水位保护\ndescription: 按 magic 切帧避免半帧推进偏移\ntype: project\noriginSessionId: claude:3b7e9d10\n---\n\nDSH 正在写入 .jsonl.zstd 时末帧可能未完成，必须按 28 b5 2f fd 边界逐帧解码并在不完整尾帧前停住 byte_offset。\n",
    )?;
    fs::write(
        fake_home.join(".claude/CLAUDE.md"),
        "## 回复偏好\n先给结论、改动文件与验证结果，避免重复客套。\n\n## 安全约束\n改写外部 Agent 配置前必须先备份到 `~/.memory-recall/backups/` 并展示 diff。\n",
    )?;

    let zcode_mem_dir = fake_home.join(".zcode/cli/memories/projects/memory-recall-0123456789abcdef/memory");
    fs::create_dir_all(&zcode_mem_dir)?;
    fs::write(
        zcode_mem_dir.join("project-picker-3tabs.md"),
        "---\nname: 项目选择器三页签过滤规则\ndescription: 默认展示常用项目，隐藏 Bot 与单次噪声目录\nmetadata:\n  type: feedback\n---\n\n项目选择器默认进入「常用项目」，将 .orca/bots/* 与单次会话归入「全部 · 含单次/Bot」，用户可置顶或隐藏任意项目。\n",
    )?;

    let codex_mem_dir = fake_home.join(".codex/memories");
    fs::create_dir_all(&codex_mem_dir)?;
    fs::write(
        codex_mem_dir.join("memory_summary.md"),
        format!(
            "## User preferences\n偏好 Rust 强类型模块与最小 diff，提交前跑通测试且零警告。\n\n## General Tips\n在 macOS 上不要在测试中触碰真实 `~/.memory-recall`，始终通过 `MEMORY_RECALL_HOME` 隔离。\n\n## What's in Memory\n\n### {}\n已验证 SQLite WAL + FTS5 Bigram 分词可显著提升中文召回，标题权重高于正文。\n",
            proj_mr.to_string_lossy()
        ),
    )?;

    fs::write(
        fake_home.join(".dsh/AGENTS.md"),
        "## 代码审查准则\n修复 bug 时优先排查根因并补齐回归测试，不要添加兜底吞错逻辑。\n",
    )?;
    fs::write(
        fake_home.join(".config/opencode/AGENTS.md"),
        "## 文档规范\n面向用户的 UI 文案保持简洁中文，避免暴露内部术语（如 FTS5/WAL/L0/L1）。\n",
    )?;

    // `from_home` matches dotfile layout (`.claude`, `.zcode`, `.codex`, `.dsh`, `.config/opencode`).
    let native_roots = NativeMemoryRoots::from_home(&fake_home);
    let _ = sync_native_memories(&db, &native_roots)?;

    // Mark one Claude native memory as already adopted so both「已整合」and「采纳为共享记忆」render.
    let claude_items = list_native_memories(&db, Some("project"), Some("memory-recall"), Some("claude"), false)?;
    if let Some(first_done) = claude_items.iter().find(|n| n.title.contains("zstd")) {
        let _ = adopt_native_memory(&db, &first_done.id, true)?;
    }

    seed_auto_organize_demo(db, home)?;

    Ok(())
}

fn iso_from_epoch(epoch: i64) -> String {
    chrono::DateTime::from_timestamp(epoch, 0)
        .unwrap_or_default()
        .to_rfc3339()
}

fn sql_str(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn sql_opt(s: Option<&str>) -> String {
    s.map(sql_str).unwrap_or_else(|| "NULL".to_string())
}

fn max_event_id(db: &MemoryDb, project: &str) -> Result<i64> {
    let id: i64 = db.conn().query_row(
        "SELECT COALESCE(MAX(id), 0) FROM events WHERE project = ?1",
        [project],
        |r| r.get(0),
    )?;
    Ok(id)
}

/// Seed realistic autonomous-organize fixtures: per-project watermarks, eligible fresh deltas
/// (timestamped relative to *now* so they stay eligible), and an organize audit trail including an
/// `auto` run for `memory-recall` with a rollback-able previous brief.
fn seed_auto_organize_demo(db: &MemoryDb, home: &MemoryHome) -> Result<()> {
    let (_, now) = memory_core::now_iso_and_epoch();
    let repos = home.root().join("repos");

    // 1) Watermarks: everything seeded so far counts as already consumed.
    let wm = |project: &str, status: &str, run_epoch: i64| -> Result<String> {
        Ok(format!(
            "INSERT OR REPLACE INTO organize_watermarks \
             (project, last_event_id, last_event_epoch, last_native_mtime, last_run_at, last_run_epoch, \
              last_status, consecutive_failures, next_retry_epoch) \
             VALUES ({}, {}, {}, {}, {}, {}, {}, 0, 0);",
            sql_str(project),
            max_event_id(db, project)?,
            run_epoch,
            now + 60,
            sql_str(&iso_from_epoch(run_epoch)),
            run_epoch,
            sql_str(status),
        ))
    };
    let mut batch = String::new();
    batch.push_str(&wm("memory-recall", "ok", now - 2 * 3600)?);
    batch.push_str(&wm("atlas-billing", "ok", now - 26 * 3600)?);
    batch.push_str(&wm("nova-gateway", "ok", now - 5 * 3600)?);
    db.conn().execute_batch(&batch)?;

    // 2) Fresh deltas (eligible: >=12 events, >=2 sessions, idle > 15m, cooldown elapsed).
    let atlas_path = repos.join("atlas-billing").to_string_lossy().into_owned();
    let nova_path = repos.join("nova-gateway").to_string_lossy().into_owned();
    let atlas_turns: [(&str, &str, &str, &str); 7] = [
        ("opencode", "opencode:delta-a1", "账单对账幂等键迁移评审", "对账任务重跑时发现同一张发票被结算两次，幂等键是不是漏了 billing_cycle？|确认：幂等键需要 invoice_id、billing_cycle、currency_code 三元组，已补充唯一索引与回归用例。"),
        ("opencode", "opencode:delta-a1", "账单对账幂等键迁移评审", "死信队列里堆积的失败任务怎么人工复核比较安全？|决定：死信任务只允许通过只读复核面板重放，重放前必须记录操作人与原因，并限制单次最多 50 条。"),
        ("opencode", "opencode:delta-a1", "账单对账幂等键迁移评审", "多币种客户月中切换结算币种，会不会影响已出账单？|不会影响已出账单；新币种仅对下一个 billing_cycle 生效，切换时间点写入审计日志。"),
        ("dsh", "dsh:delta-a2", "Webhook 签名失败与金额舍入规则", "Webhook 回调签名校验失败的重试策略要不要和结算任务共用？|避坑：签名失败属于不可重试错误，直接丢弃并告警，不要进入指数退避队列。"),
        ("dsh", "dsh:delta-a2", "Webhook 签名失败与金额舍入规则", "账单导出 CSV 里金额字段的舍入规则统一用银行家舍入吗？|统一使用四舍五入到分，并在导出头部注明币种精度，避免财务对账出现 0.01 偏差。"),
        ("codex", "codex:delta-a3", "对账报表时区与迁移回滚说明", "对账报表的时区要不要统一成 UTC？|决定：存储与计算一律使用 UTC，仅在展示层按租户时区转换。"),
        ("codex", "codex:delta-a3", "对账报表时区与迁移回滚说明", "补一份关于幂等键迁移的回滚说明。|已补充：迁移前备份结算表，灰度 10% 租户验证后再全量，出现冲突可一键回退到旧键。"),
    ];
    let nova_turns: [(&str, &str, &str, &str); 6] = [
        ("claude", "claude:delta-n1", "边缘网关 502 与连接池调优", "边缘网关在 8k QPS 下偶发 502，是上游连接池耗尽吗？|定位：上游空闲连接 30s 回收过早，调整为 90s 并开启连接预热后 502 消失。"),
        ("claude", "claude:delta-n1", "边缘网关 502 与连接池调优", "限流配置按租户还是按路由维度更合理？|决定：以租户为主维度、路由为辅助维度，两者取更严格的限制值。"),
        ("claude", "claude:delta-n1", "边缘网关 502 与连接池调优", "HTTP/3 开启后移动端首包延迟反而变高？|避坑：弱网下 QUIC 握手重传较多，保留 TCP 回退并把 0-RTT 仅用于幂等 GET。"),
        ("codex", "codex:delta-n2", "限流规则灰度回滚与 429 告警", "灰度发布时怎样快速回滚限流规则？|规则按版本号存储，回滚只需把活动版本指针指回上一版，生效时间小于 2 秒。"),
        ("codex", "codex:delta-n2", "限流规则灰度回滚与 429 告警", "观测指标里 429 抖动要不要单独告警？|决定：对 5 分钟内 429 占比超过 3% 告警，并附带租户与路由维度的 Top5。"),
        ("codex", "codex:delta-n2", "限流规则灰度回滚与 429 告警", "把今天的压测结论整理成一页复盘。|已整理：突发上限 240、连接池 90s、QUIC 回退策略三项结论，并附复测命令。"),
    ];
    let mut delta = Vec::new();
    let mut t = now - 3 * 3600;
    for (project, path, turns, prefix) in [
        ("atlas-billing", &atlas_path, &atlas_turns[..], "da"),
        ("nova-gateway", &nova_path, &nova_turns[..], "dn"),
    ] {
        for (i, (source, sid, title, pair)) in turns.iter().enumerate() {
            let (user, assistant) = pair.split_once('|').unwrap_or(("", ""));
            for (role, text, off) in [("user", user, 0i64), ("assistant", assistant, 40)] {
                t += 55;
                delta.push(ev(
                    &format!("{prefix}-{i:02}-{role}"),
                    source,
                    sid,
                    project,
                    path,
                    title,
                    role,
                    text,
                    "",
                    &iso_from_epoch(t + off),
                    t + off,
                ));
            }
        }
    }
    db.insert_events_batch(&delta)?;

    // 3) Audit trail. `memory-recall` has an `auto` run that updated the brief (rollback-able).
    let brief_now = memory_core::read_l0(db, "memory-recall")?
        .map(|m| m.body)
        .unwrap_or_default();
    let old_brief = "统一收录多个 Coding Agent 的本地对话与决策，支持跨 Agent 续作。\n技术栈：Rust Workspace + SQLite，桌面端使用 GPUI。\n当前推进：干净卸载引擎与项目简报编辑态。";
    struct DemoRun<'a> {
        id: &'a str,
        project: &'a str,
        trigger: &'a str,
        agent: &'a str,
        status: &'a str,
        events: i64,
        native: i64,
        tok_in: i64,
        tok_out: i64,
        cards: i64,
        obsolete: i64,
        brief: bool,
        prev: Option<&'a str>,
        applied: Option<&'a str>,
        err: &'a str,
        age_h: i64,
    }
    let runs = [
        DemoRun { id: "run-demo-mr-auto", project: "memory-recall", trigger: "auto", agent: "claude", status: "ok", events: 18, native: 2, tok_in: 9_400, tok_out: 1_150, cards: 2, obsolete: 1, brief: true, prev: Some(old_brief), applied: Some(brief_now.as_str()), err: "", age_h: 2 },
        DemoRun { id: "run-demo-nova-noop", project: "nova-gateway", trigger: "auto", agent: "codex", status: "noop", events: 12, native: 0, tok_in: 4_100, tok_out: 220, cards: 0, obsolete: 0, brief: false, prev: None, applied: None, err: "", age_h: 5 },
        DemoRun { id: "run-demo-atlas-auto", project: "atlas-billing", trigger: "auto", agent: "codex", status: "ok", events: 14, native: 0, tok_in: 6_800, tok_out: 940, cards: 1, obsolete: 0, brief: false, prev: None, applied: None, err: "", age_h: 26 },
        DemoRun { id: "run-demo-nova-failed", project: "nova-gateway", trigger: "auto", agent: "claude", status: "failed", events: 0, native: 0, tok_in: 0, tok_out: 0, cards: 0, obsolete: 0, brief: false, prev: None, applied: None, err: "CLI 响应超时（120s），将在 1 小时后自动重试", age_h: 30 },
        DemoRun { id: "run-demo-mr-manual", project: "memory-recall", trigger: "manual", agent: "claude", status: "ok", events: 42, native: 3, tok_in: 12_300, tok_out: 1_620, cards: 3, obsolete: 0, brief: true, prev: None, applied: Some(brief_now.as_str()), err: "", age_h: 72 },
    ];
    let mut run_sql = String::new();
    for r in &runs {
        let at = now - r.age_h * 3600;
        run_sql.push_str(&format!(
            "INSERT OR REPLACE INTO organize_runs \
             (id, project, trigger, agent_id, model, effort, events_consumed, native_memories_consumed, \
              input_tokens, output_tokens, cards_applied, cards_conflicted, obsolete_marked, brief_updated, \
              previous_brief, applied_brief, status, error_message, created_at, created_epoch) \
             VALUES ({}, {}, {}, {}, '', 'medium', {}, {}, {}, {}, {}, 0, {}, {}, {}, {}, {}, {}, {}, {});",
            sql_str(r.id),
            sql_str(r.project),
            sql_str(r.trigger),
            sql_str(r.agent),
            r.events,
            r.native,
            r.tok_in,
            r.tok_out,
            r.cards,
            r.obsolete,
            if r.brief { 1 } else { 0 },
            sql_opt(r.prev),
            sql_opt(r.applied),
            sql_str(r.status),
            sql_str(r.err),
            sql_str(&iso_from_epoch(at)),
            at,
        ));
    }
    db.conn().execute_batch(&run_sql)?;

    // 4) Seed sample handoff history rows so 「交接记录」 shows realistic native & draft entries.
    let handoff_sql = format!(
        "INSERT OR IGNORE INTO handoffs \
         (id, project, title, mode, target_agent, source_session_ids_json, \
          selected_memory_ids_json, content_md, resume_command, backup_path, \
          is_active_next, created_at) VALUES \
         ('demo-handoff-native-1', 'memory-recall', 'Antigravity → Claude Code 原生续聊', \
          'native_migration', 'claude', '[\"antigravity:10aaa29b\"]', '[]', \
          '已迁移 5 条正文并附带 L0 项目简报。', \
          'claude --resume 9f2c8b1e-demo-4a7d-8c31-7e5a01b2c3d4', NULL, 0, \
          '2026-12-25T14:20:00Z'), \
         ('demo-handoff-draft-1', 'memory-recall', '北欧雾蓝视觉规范与 FTS5 检索交接稿', \
          'selective_handoff', 'codex', '[\"codex:8f41c2ab\"]', '[]', \
          {}, '', NULL, 1, '2026-12-25T11:05:00Z');",
        sql_str("# memory-recall 交接要点\n- 已确认：Bigram FTS5 标题权重 3.0，所有敏感字段先脱敏\n- 下一步：补充 960x640 紧凑窗口回归验证并更新桌面端图例")
    );
    db.conn().execute_batch(&handoff_sql)?;
    Ok(())
}

pub fn fake_home_if_seeded(home: &MemoryHome) -> Option<std::path::PathBuf> {
    let p = home.root().join("fake-home");
    if p.exists() && is_safe_isolated_home(home) {
        Some(p)
    } else {
        None
    }
}

pub fn ensure_demo_skill_source(home: &MemoryHome) -> std::path::PathBuf {
    let bundled = Path::new("skills/memory-recall/SKILL.md");
    if bundled.exists() {
        return bundled.to_path_buf();
    }
    let fallback = home.root().join("demo-SKILL.md");
    if !fallback.exists() {
        let _ = fs::write(
            &fallback,
            "---\nname: memory-recall\ndescription: Cross-agent memory recall and handoff via mrecall\n---\n\nUse `mrecall context`, `mrecall search`, and `mrecall handoff`.\n",
        );
    }
    fallback
}

fn ev(
    uid: &str,
    source: &str,
    sid: &str,
    project: &str,
    project_path: &str,
    title: &str,
    role: &str,
    content: &str,
    raw_tool_summary: &str,
    ts: &str,
    ts_epoch: i64,
) -> NewEvent {
    NewEvent {
        event_uid: uid.to_string(),
        source: source.to_string(),
        session_id: sid.to_string(),
        project: project.to_string(),
        project_path: project_path.to_string(),
        title: title.to_string(),
        role: role.to_string(),
        content: content.to_string(),
        raw_tool_summary: raw_tool_summary.to_string(),
        ts: ts.to_string(),
        ts_epoch,
        origin_path: format!("{project_path}/demo-session.jsonl"),
        meta_json: "{}".to_string(),
    }
}
