# Changelog

All notable changes to Memory Recall are documented in this file.

## [0.2.2] - 2026-12-26

### 🌐 双语国际化（i18n）
- **中英双语全覆盖（`zh-CN` / `en`）**：复用 `rust-i18n = "4"` 与 `sys-locale = "0.3"` 完整本地化 `memory-core` 与 `memory-gui` 全部页面、弹窗、托盘微胶囊及系统托盘菜单。
- **实时热切换与 `--lang` 参数**：设置页新增「跟随系统 / 简体中文 / English」三段切换，即时同步核心层、界面层、`gpui-component` 控件、原生托盘菜单与所有持久输入框占位符；CLI/GUI 启动支持 `--lang <system|zh|zh-cn|en>` 覆盖。
- **自动化译文守卫测试**：新增双语键/占位符一致性校验、`t!()` 调用参数静态检查与零硬编码 CJK 泄漏守卫测试。

### 🛡️ 会话中断检测精度修复
- **收紧 `疑似中断`（`handoff_state`）判定**：移除正文宽泛子串匹配（`"超时"` / `"限额"` / `"quota"` / `"429"` 等），改用精确错误短语与消息长度收敛规则；排除 `/compact` + `summary`、结束工具（`finish` / `complete_task` 等）、CLI 合成 XML 信封与无回复单条桩会话。
- **7 天优先置顶窗口与自动修复**：`handoff_first` 仅将近 7 天内的 `interrupted` 会话顶至普通会话之前；`reconcile_session_projects` 启动与同步时自动幂等修正旧库误标行。

### 📄 许可与文档
- **切换至 Apache-2.0 许可**：替换 `LICENSE` 并同步 `Cargo.toml`、`README*.md` 与安装包元数据。
- **移除废弃 DBX 导入描述**：清理 `README.md` / `README-zh.md` 与文档中的过时表述。
- **双语真实桌面截图**：在 `README.md` 与 `README-zh.md` 中新增自适应明暗主图与 2.5D 缓存、会话接力、接入中心、设置页及托盘微胶囊截图画廊。

## [0.2.1] - 2026-12-26

### 🛡️ 安全、隔离与防记忆毒化（Core / MCP / CLI）
- **项目级作用域强隔离**：禁用项目限定模式下的跨库只读 SQL 查询，阻止交接与 L1 写入按裸 ID 越界访问其他项目、私密或已失效记录。
- **全链路密钥脱敏**：入库 FTS 前对正文、标题与工具摘要统一执行脱敏，并覆盖 MCP 与 CLI Hook 出站返回内容。
- **项目键与会话 ID 防碰撞**：统一 Git / Orca worktree 项目键解析；跨来源同 ID 会话自动添加来源命名空间防覆盖。
- **WAL 安全 SQLite 备份**：启用 `rusqlite` `backup` 特性，使用只读连接与在线备份 API（非 SQLite 文件自动校验魔数后回退主文件及 `-wal`/`-shm` 拷贝）。
- **零人工审批防记忆毒化整理**：引入三档准入（高置信有证据热载 / 中置信或原生记忆背书冷存 / 低置信或无证据静默丢弃）、真实证据 ID 校验、每 8 轮重锚 L0 防漂移、事务化原子写入以及 L0+L1 双层原子回滚。
- **增量游标与交接保鲜**：改用连续单调事件游标避免漏读；交接改用尾页倒查捕获最新纠错并附带只读 Git 状态快照；修复 Cursor 损坏索引误覆盖与 ZCode 实验性校验。
- **CLI Hook 与召回信噪比**：修复 Trae CN Hook 双重读取 stdin 及 Stop Hook fail-closed 行为；优化 `user-prompt-submit` 过滤子代理、多词合排、会话去重并允许零命中。

### 🎨 桌面端交互、视觉与 4px 间距体系（GUI）
- **上下文自适应侧栏与视觉降噪**：升级为方案 D 上下文侧栏，全面切换至石墨冰青（Graphite & Glacier Slate）低疲劳浅/深色系，并打磨实时记忆流转胶囊节点。
- **4px 网格层级间距体系**：建立 `SPACE_1..SPACE_6`（`4 / 8 / 12 / 16 / 20 / 24px`）及语义别名，全视图统一 `24px`（紧凑 `16px`）主轴对齐、亲密性分组与等距居中分割线，消除叠加留白与非 4px 间距字面量（清零至 0）。

### 📦 macOS 安装与开发体验
- **安装包与开发启动隔离**：重制 Retina Mica Quiet DMG 安装器背景，新增独立隔离的本地开发启动脚本 `packaging/macos/run-dev.sh`。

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
