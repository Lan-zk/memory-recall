//! Per-agent "connect guide" prompt generator.
//!
//! Produces a ready-to-send instruction block that lets a user's own coding agent
//! configure memory-recall (MCP server, skill, optional hooks) and verify the connection.
//! Shared by the CLI (`mrecall connect guide`) and the desktop GUI so both stay in sync.

use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;

use crate::connect::{agent_spec, HomePaths};
use crate::error::Result;

/// Pseudo-agent id used for clients without a built-in memory-recall integration.
pub const GENERIC_AGENT: &str = "generic";

/// Generated guide payload shared by CLI JSON output and the desktop GUI.
#[derive(Debug, Clone, Serialize)]
pub struct ConnectGuide {
    /// Normalized agent id (`generic` for unknown/custom clients).
    pub agent: String,
    /// Human-readable display name used in the prompt.
    pub display_name: String,
    /// Full prompt text ready to paste into the user's own agent.
    pub text: String,
    /// Standalone MCP config snippet; `None` for capture-only agents.
    pub mcp_snippet: Option<String>,
}

const DSH_YAML_START: &str = "# >>> memory-recall-mcp-start >>>";
const DSH_YAML_END: &str = "# <<< memory-recall-mcp-end <<<";

/// Build the connect guide for a known agent id (or aliases) or `generic`.
pub fn build_connect_guide(
    paths: &HomePaths,
    agent: &str,
    binary_path: &str,
    skill_source: Option<&Path>,
) -> Result<ConnectGuide> {
    let trimmed = agent.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case(GENERIC_AGENT)
        || trimmed.eq_ignore_ascii_case("any")
    {
        return Ok(build_generic_guide(binary_path, skill_source));
    }

    let spec = agent_spec(trimmed)?;
    let raw_bin = binary_arg(binary_path);
    let bin = shell_command(binary_path);
    let mcp_snippet = if spec.mcp_supported {
        Some(mcp_snippet(spec.id, raw_bin))
    } else {
        None
    };

    let mut text = String::new();
    let _ = writeln!(text, "# 请为 {} 接入 memory-recall", spec.display);
    let _ = writeln!(text);
    if spec.mcp_supported || spec.skill_supported || spec.hook_supported {
        let _ = writeln!(
            text,
            "目标：在本机为 {} 完成 memory-recall 接入（{}）并验证连接可用。",
            spec.display,
            support_summary(spec.mcp_supported, spec.skill_supported, spec.hook_supported)
        );
    } else {
        let _ = writeln!(
            text,
            "目标：确认 {} 与 memory-recall 的本地采集接入。{} 目前仅支持被动采集会话记录，不需要写入 MCP、Skill 或 Hooks 配置。",
            spec.display, spec.display
        );
    }
    let _ = writeln!(
        text,
        "约束：保留目标文件中已有的其他条目与字段，不要整文件覆盖；修改任何文件前先备份。"
    );
    let _ = writeln!(text);

    // 1. MCP
    let _ = writeln!(text, "## 1. MCP 服务");
    if spec.mcp_supported {
        let cfg_paths = config_paths(paths, spec);
        for path in &cfg_paths {
            let _ = writeln!(text, "配置文件：{}", path.display());
        }
        let _ = writeln!(
            text,
            "把 \"memory-recall\" 条目合并进该文件（保留其余内容；如已存在同名条目则替换）："
        );
        let _ = writeln!(text, "```{}", snippet_lang(spec.id));
        if let Some(snippet) = mcp_snippet.as_deref() {
            let _ = writeln!(text, "{snippet}");
        }
        let _ = writeln!(text, "```");
        if spec.id == "dsh" {
            let _ = writeln!(
                text,
                "说明：保留 `{}` 至 `{}` 标记块整体插入或替换；DSH 需同时写入 desktop 与 tui 两个 profile 的 cordis.patch.yml。",
                DSH_YAML_START, DSH_YAML_END
            );
        }
    } else if spec.hook_supported {
        let _ = writeln!(
            text,
            "{} 不支持 memory-recall MCP 接入，跳过此步。",
            spec.display
        );
    } else {
        let _ = writeln!(
            text,
            "{} 不支持 memory-recall MCP 接入，无需写入任何配置；memory-recall 会从本地采集路径读取会话。",
            spec.display
        );
    }
    let _ = writeln!(text);

    // 2. Skill
    let _ = writeln!(text, "## 2. 指令技能包（Skill）");
    if spec.skill_supported {
        if let Ok(target) = paths.skill_target_path(spec.id) {
            let _ = writeln!(
                text,
                "把 memory-recall 的 SKILL.md 安装到：{}",
                target.display()
            );
        }
        if let Some(src) = skill_source {
            let _ = writeln!(text, "SKILL.md 源文件：{}", src.display());
        }
        let _ = writeln!(text, "或直接运行：");
        let _ = writeln!(text, "  {} connect install-skill --agent {}", bin, spec.id);
    } else {
        let _ = writeln!(
            text,
            "{} 不支持 memory-recall 指令技能包，跳过此步。",
            spec.display
        );
    }
    let _ = writeln!(text);

    // 3. Hooks
    let _ = writeln!(text, "## 3. 会话生命周期钩子（Hooks，可选）");
    if spec.hook_supported {
        let _ = writeln!(text, "运行：");
        let _ = writeln!(
            text,
            "  {} connect hooks enable --agent {}",
            bin, spec.id
        );
        if let Ok(hook_path) = paths.hook_config_path(spec.id) {
            let _ = writeln!(
                text,
                "说明：写入 {}。启用后新会话会自动注入 L0 开场热缓存，并在会话结束时同步会话记录。",
                hook_path.display()
            );
        }
    } else {
        let _ = writeln!(
            text,
            "{} 不支持 memory-recall 会话钩子，跳过此步。",
            spec.display
        );
    }
    let _ = writeln!(text);

    // 4. Verify
    let _ = writeln!(text, "## 4. 验证");
    let checks = verification_fields(spec.mcp_supported, spec.skill_supported, spec.hook_supported);
    if checks.is_empty() {
        let source = config_paths(paths, spec)
            .first()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "本地采集目录".to_string());
        let _ = writeln!(
            text,
            "1. 运行 {} connect detect --json，确认 {} 的 detected = true（本地采集路径：{}）。",
            bin, spec.id, source
        );
    } else {
        let _ = writeln!(
            text,
            "1. 运行 {} connect detect --json，确认 {} 的 {}（以及 detected = true）。",
            bin, spec.id, checks
        );
    }
    if spec.mcp_supported {
        let _ = writeln!(
            text,
            "2. 运行 {} connect test-mcp --timeout-ms 3000，确认 MCP initialize 握手成功。",
            bin
        );
    }
    let verify_session = if spec.mcp_supported {
        format!(
            "3. 重启 {} 或开启一个新会话，让它调用 memory-recall 的 MCP 工具（例如 memory_search）确认可用。",
            spec.display
        )
    } else if spec.hook_supported {
        format!(
            "3. 重启 {} 或开启一个新会话并完成一轮对话，确认 memory-recall 已采集到会话记录（可在 GUI 会话页查看）。",
            spec.display
        )
    } else {
        format!(
            "3. 运行 {} sync 采集本地会话，确认 {} 的会话进入 L2 归档。",
            bin, spec.display
        )
    };
    let _ = writeln!(text, "{verify_session}");
    let _ = writeln!(text, "完成后请告诉我：修改了哪些文件、验证结果如何。");

    Ok(ConnectGuide {
        agent: spec.id.to_string(),
        display_name: spec.display.to_string(),
        text,
        mcp_snippet,
    })
}

fn build_generic_guide(binary_path: &str, skill_source: Option<&Path>) -> ConnectGuide {
    let raw_bin = binary_arg(binary_path);
    let bin = shell_command(binary_path);
    let snippet = mcp_snippet("generic", raw_bin);

    let mut text = String::new();
    let _ = writeln!(text, "# 请为你的 Agent 接入 memory-recall");
    let _ = writeln!(text);
    let _ = writeln!(
        text,
        "目标：在本机为当前 Agent 配置 memory-recall 的 MCP 服务与指令技能包（可选 Hooks），并验证连接可用。"
    );
    let _ = writeln!(
        text,
        "约束：保留目标文件中已有的其他条目与字段，不要整文件覆盖；修改任何文件前先备份。"
    );
    let _ = writeln!(text);

    let _ = writeln!(text, "## 1. MCP 服务");
    let _ = writeln!(
        text,
        "把 \"memory-recall\" 条目合并进当前 Agent 的 MCP 配置文件（例如 Claude Code `~/.claude.json`、Cursor `~/.cursor/mcp.json`、Gemini CLI `~/.gemini/settings.json`；其他客户端请通过其 MCP 配置入口添加）："
    );
    let _ = writeln!(text, "```json");
    let _ = writeln!(text, "{snippet}");
    let _ = writeln!(text, "```");
    let _ = writeln!(text);

    let _ = writeln!(text, "## 2. 指令技能包（Skill）");
    let _ = writeln!(
        text,
        "把 memory-recall 的 SKILL.md 放入当前 Agent 的 skills 目录（例如 `<agent-dir>/skills/memory-recall/SKILL.md`）。"
    );
    if let Some(src) = skill_source {
        let _ = writeln!(text, "SKILL.md 源文件：{}", src.display());
    } else {
        let _ = writeln!(
            text,
            "SKILL.md 位于 memory-recall 仓库的 `skills/memory-recall/SKILL.md`。"
        );
    }
    let _ = writeln!(text);

    let _ = writeln!(text, "## 3. 会话生命周期钩子（Hooks，可选）");
    let _ = writeln!(
        text,
        "如果当前 Agent 支持生命周期 Hooks 且已内置在 memory-recall 中，可在「连接 Agent」页面开启；否则跳过此步即可。"
    );
    let _ = writeln!(text);

    let _ = writeln!(text, "## 4. 验证");
    let _ = writeln!(
        text,
        "1. 运行 {} connect detect --json，确认当前 Agent 已被检测到。",
        bin
    );
    let _ = writeln!(
        text,
        "2. 运行 {} connect test-mcp --timeout-ms 3000，确认 MCP initialize 握手成功。",
        bin
    );
    let _ = writeln!(
        text,
        "3. 重启当前 Agent 或开启一个新会话，调用 memory-recall 的 MCP 工具（例如 memory_search）确认可用。"
    );
    let _ = writeln!(text, "完成后请告诉我：修改了哪些文件、验证结果如何。");

    ConnectGuide {
        agent: GENERIC_AGENT.to_string(),
        display_name: "通用 Agent".to_string(),
        text,
        mcp_snippet: Some(snippet),
    }
}

fn support_summary(mcp: bool, skill: bool, hook: bool) -> String {
    let mut parts = Vec::new();
    if mcp {
        parts.push("MCP 服务");
    }
    if skill {
        parts.push("指令技能包");
    }
    if hook {
        parts.push("会话钩子");
    }
    if parts.is_empty() {
        "本地采集".to_string()
    } else {
        parts.join("、")
    }
}

fn verification_fields(mcp: bool, skill: bool, hook: bool) -> String {
    let mut parts = Vec::new();
    if mcp {
        parts.push("mcp_configured = true");
    }
    if skill {
        parts.push("skill_installed = true");
    }
    if hook {
        parts.push("hook_enabled = true");
    }
    parts.join("、")
}

fn config_paths(
    paths: &HomePaths,
    spec: &crate::connect::AgentSpec,
) -> Vec<std::path::PathBuf> {
    if spec.mcp_supported {
        if spec.id == "dsh" {
            paths.all_mcp_config_paths(spec.id).unwrap_or_default()
        } else {
            paths
                .mcp_config_path(spec.id)
                .map(|p| vec![p])
                .unwrap_or_default()
        }
    } else if spec.hook_supported {
        paths
            .hook_config_path(spec.id)
            .map(|p| vec![p])
            .unwrap_or_default()
    } else {
        paths
            .display_source_path(spec.id)
            .map(|p| vec![p])
            .unwrap_or_default()
    }
}

fn snippet_lang(agent_id: &str) -> &'static str {
    match agent_id {
        "codex" => "toml",
        "dsh" => "yaml",
        _ => "json",
    }
}

fn mcp_snippet(agent_id: &str, raw_bin: &str) -> String {
    match agent_id {
        "codex" => {
            let escaped = raw_bin.replace('\\', "\\\\").replace('"', "\\\"");
            format!(
                "[mcp_servers.memory-recall]\ncommand = \"{escaped}\"\nargs = [\"mcp\"]"
            )
        }
        "opencode" => {
            let value = serde_json::json!({
                "mcp": {
                    "memory-recall": {
                        "type": "local",
                        "command": [raw_bin, "mcp"],
                        "enabled": true
                    }
                }
            });
            serde_json::to_string_pretty(&value).unwrap_or_default()
        }
        "dsh" => {
            let cmd = serde_json::to_string(raw_bin).unwrap_or_else(|_| "\"mrecall\"".to_string());
            format!(
                "{DSH_YAML_START}\n- insert:\n    - id: memory-recall\n      name: \"@deepseek-ai/dsh-mcp-client\"\n      config:\n        serverName: memory-recall\n        transport: stdio\n        command: {cmd}\n        args:\n          - \"mcp\"\n{DSH_YAML_END}"
            )
        }
        _ => {
            let value = serde_json::json!({
                "mcpServers": {
                    "memory-recall": {
                        "command": raw_bin,
                        "args": ["mcp"]
                    }
                }
            });
            serde_json::to_string_pretty(&value).unwrap_or_default()
        }
    }
}

fn binary_arg(binary_path: &str) -> &str {
    let trimmed = binary_path.trim();
    if trimmed.is_empty() {
        "mrecall"
    } else {
        trimmed.trim_matches(|c| c == '"' || c == '\'')
    }
}

fn shell_command(binary_path: &str) -> String {
    let raw = binary_arg(binary_path);
    format!("\"{}\"", raw.replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect::HomePaths;
    use tempfile::tempdir;

    fn temp_paths() -> (tempfile::TempDir, HomePaths) {
        let dir = tempdir().unwrap();
        let paths = HomePaths::from_root(dir.path().to_path_buf());
        (dir, paths)
    }

    #[test]
    fn generic_guide_includes_mcp_snippet_and_verification() {
        let (_dir, paths) = temp_paths();
        let guide =
            build_connect_guide(&paths, "generic", r"C:\Tools\mrecall.exe", None).unwrap();
        assert_eq!(guide.agent, GENERIC_AGENT);
        assert!(guide.text.contains("mcpServers"));
        assert!(guide.text.contains(r#""command": "C:\\Tools\\mrecall.exe""#));
        assert!(guide.text.contains("connect test-mcp"));
        assert!(guide.mcp_snippet.as_deref().unwrap().contains("memory-recall"));
    }

    #[test]
    fn pi_guide_uses_pi_paths_and_skill_support() {
        let (_dir, paths) = temp_paths();
        let guide = build_connect_guide(&paths, "pi", "mrecall", None).unwrap();
        assert_eq!(guide.agent, "pi");
        assert!(guide.text.contains("Pi CLI"));
        assert!(guide.text.contains(".pi/agent/mcp.json") || guide.text.contains(r".pi\agent\mcp.json"));
        assert!(guide.text.contains("connect install-skill --agent pi"));
        assert!(guide.text.contains("不支持 memory-recall 会话钩子"));
        assert!(guide.mcp_snippet.as_deref().unwrap().contains("mcpServers"));
    }

    #[test]
    fn codex_guide_uses_toml_snippet() {
        let (_dir, paths) = temp_paths();
        let guide = build_connect_guide(&paths, "codex", "mrecall", None).unwrap();
        assert!(guide.text.contains("[mcp_servers.memory-recall]"));
        assert!(guide.text.contains("connect hooks enable --agent codex"));
        assert_eq!(guide.mcp_snippet.as_deref().unwrap().split('\n').next(), Some("[mcp_servers.memory-recall]"));
    }

    #[test]
    fn trae_cn_guide_skips_mcp_and_skill() {
        let (_dir, paths) = temp_paths();
        let guide = build_connect_guide(&paths, "trae_cn", "mrecall", None).unwrap();
        assert!(guide.mcp_snippet.is_none());
        assert!(guide.text.contains("不支持 memory-recall MCP 接入"));
        assert!(guide.text.contains("不支持 memory-recall 指令技能包"));
        assert!(guide.text.contains("connect hooks enable --agent trae_cn"));
    }

    #[test]
    fn capture_only_guide_uses_local_source_path() {
        let (_dir, paths) = temp_paths();
        let guide = build_connect_guide(&paths, "hermes", "mrecall", None).unwrap();
        assert!(guide.mcp_snippet.is_none());
        assert!(guide.text.contains("仅支持被动采集"));
        assert!(guide.text.contains("state.db"));
        assert!(guide.text.contains("detected = true"));
    }

    #[test]
    fn unknown_agent_is_rejected() {
        let (_dir, paths) = temp_paths();
        assert!(build_connect_guide(&paths, "not-a-real-agent", "mrecall", None).is_err());
    }
}
