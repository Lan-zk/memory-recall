# Changelog

All notable changes to Memory Recall are documented in this file.

## [0.2.0] - 2026-12-26

### ✨ 新功能 / Features
- **15 家本地编程 Agent 全矩阵支持**：新增 **Cursor**（只读 `state.vscdb`、Composer 回写、MCP / Skill、Cursor Rules 原生记忆纳管）、**Gemini CLI**（`session-*.json(l)`、`gemini --resume`、MCP / Skill）、**WorkBuddy**（JSONL + SQLite 索引、MCP / Skill）、**Hermes**（只读 `state.db`、`hermes --resume`）、**Pi CLI** 与 **oh-my-pi (`omp`)**（活跃分支 JSONL / `.jsonl.gz`、`--session` 接力）、**千问办公**（SQLite / JSONL / JSON 同步与回写）、**Trae CN**（`UserPromptSubmit` / `Stop` 脱敏采集 Hook `mrecall hook trae-capture` + 手工 `.md`）、**Grok Bot**（导出 `.json` 同步与交接草稿）。
- **既有 6 家适配器全面增强**：Codex CLI 兼容 `archived_sessions` 与 `.zst`；OpenCode 兼容 SQLite 与旧版 `storage/`；Antigravity 同时覆盖 Orca 与独立版 `brain/`；DSH 支持 `.jsonl.zstd` / `.jsonl` 与 `cordis.patch.yml` MCP；ZCode 支持 parts 与通用 SQLite。
- **桌面端多 Agent 体验升级**：`实时记忆流转` 画布按活跃度动态筛选 15 家 Agent 节点并配备完整 15 色系标识；侧边栏、接入中心与设置页来源按已检测 / 已接入 / 仅本地采集自动排序并支持单来源重扫；交接与 MCP 工具扩展至全部 15 个目标。
- **工程与设计规范文档**：新增通用跨平台 `AGENTS.md` 与 `DESIGN.md`（及 `.impeccable/design.json`），统一后续开发与 Mica Quiet 前端风格。

## [0.1.0] - 2026-12-26

### ✨ 新功能 / Features
- **本地优先跨 Agent 记忆中心**：支持 Claude Code、Codex CLI、OpenCode、Antigravity、DeepSeek Harness (DSH) 与 ZCode 会话增量同步、全文检索（Bigram FTS5）与私密隔离。
- **Mica Quiet 云母静室桌面端（Rust + GPUI）**：跟随系统浅/深磨砂外框、86% 清晰工作区、折翼书签 M 品牌图标、系统托盘微胶囊与快捷键命令面板（`⌘K` / `Ctrl+K`）。
- **实时记忆流转 & 2.5D 三层缓存全景**：实时双向读写流转星图、24h 命中时间轴回放、4 张原生 GPU 统计图表、方案 D 2.5D 倾斜玻璃层级下钻与双栏实时快照 Deck。
- **跨 Agent 原生会话交接与历史记录**：支持直接创建目标 Agent 原生会话（可选附带 L0 简报）并在终端中立即继续，或生成脱敏交接提示词，统一归档于「交接记录」。
- **内置纯 Rust HTTP AI 模型引擎与一键导入**：兼容 OpenAI Completions/Responses、Anthropic Messages、Gemini、Ollama；支持从 `cc-switch` 与 `Magpie`（含 Magpie 本地统一网关）只读一键导入与预览勾选。
- **自动整理与失败重试**：支持内置 API / 本机 CLI 联动后台增量整理，支持简报回滚与失败记录一键重试。
- **应用内自动更新**：自动检测 GitHub Releases 新版本、流式下载进度条、SHA-256 校验及 macOS / Windows / Linux 跨平台更新重启流程。
- **MCP Server + CLI + Agent Skill + 干净卸载**：提供 17 个 MCP 工具、4 个资源、`mrecall` CLI、跨平台一键卸载与配置备份。
