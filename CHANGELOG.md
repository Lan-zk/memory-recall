# Changelog

All notable changes to Memory Recall are documented in this file.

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
