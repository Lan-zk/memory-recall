<p align="center"><img src="packaging/assets/icon.png" width="84" alt="Memory Recall" /></p>

<h1 align="center">Memory Recall</h1>

<p align="center">
  <b>本地优先的跨 Agent 记忆中枢与原生会话接力工作台 —— 桌面端 + CLI + MCP + Skill，基于 Rust + GPUI 构建。</b>
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.101-F74C00?logo=rust&logoColor=white" />
  <img alt="GPUI" src="https://img.shields.io/badge/UI-GPUI%20Desktop-7C5CFC" />
  <img alt="SQLite FTS5" src="https://img.shields.io/badge/SQLite-WAL%20%2B%20FTS5%20Bigram-003B57?logo=sqlite&logoColor=white" />
  <img alt="MCP" src="https://img.shields.io/badge/MCP-stdio%20JSON--RPC%202.0-111827" />
  <img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-4B5563" />
  <img alt="Local-First" src="https://img.shields.io/badge/privacy-100%25%20Local--First-16A34A" />
  <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-2563EB" />
</p>

<p align="center"><a href="README.md">English</a> | <b>简体中文</b></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/overview-zh-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/overview-zh-light.png" />
    <img src="assets/screenshots/overview-zh-dark.png" alt="Memory Recall — 实时记忆流转总览" width="100%" />
  </picture>
</p>

---

## 为什么需要 Memory Recall？

日常写代码时，我们往往会在 **15 家本地编程 Agent**（**Claude Code**、**Codex CLI**、**Cursor**、**Gemini CLI**、**WorkBuddy**、**OpenCode**、**Antigravity**、**DeepSeek Harness (DSH)**、**ZCode**、**Hermes**、**Pi CLI**、**oh-my-pi**、**千问办公**、**Trae CN**、**Grok Bot**）之间来回切换——但每家工具都把对话历史锁在各自私有的本地格式里，彼此完全割裂。

- **一切换 Agent，上下文瞬间归零。** 在 Claude Code 里花两小时排查出的根因与架构取舍，切到 Codex CLI 或 OpenCode 打开同一个仓库，一切又得重头讲起。
- **项目规矩和踩坑结论反复口述。** 目录约定、构建禁忌、“这个方案试过走不通”，每隔几天就要在不同会话里重新敲一遍。
- **Token 见底或额度受限时被迫断档。** 长会话一旦撞上上下文上限或配额耗尽，手写交接摘要既费神又容易漏掉关键细节。

**Memory Recall** 将本机所有编程 Agent 的历史会话增量汇聚到同一个本地私有库（`~/.memory-recall`），在严格受控的 Token 预算内提炼出随取随用的项目热简报，并支持把当前会话直接转换成目标 Agent 的**原生会话格式**，一键 `--resume` 无缝接力。

---

## 三层记忆架构（`L0` / `L1` / `L2`）

设计理念源自 Hatchery 的 [*The Bitter Lesson for Agent Memory*](https://hatchery.build/blog/the-bitter-lesson-for-agent-memory)：与其依赖脆弱的切片检索往每次提问里硬塞噪音，不如为 Agent 提供**零跳直达的热简报（L0）**、**一跳按需召回的精选索引（L1）**与**不可变的全量事件日志（L2）**，让模型按需逐层下钻。

```mermaid
flowchart LR
    Agents["15 家本地编程 Agents<br/>Claude Code · Codex · Cursor · Gemini CLI · WorkBuddy<br/>OpenCode · Antigravity · DSH · ZCode · Hermes · Pi/omp · 千问办公 · Trae · Grok"] -->|"增量水位线同步"| L2

    subgraph Store["~/.memory-recall/memory.db（100% 本地存储）"]
        L2["L2 · 不可变事件日志<br/>SQLite WAL + 中英 FTS5 Bigram"]
        L1["L1 · 提炼记忆索引<br/>架构决策 · 交接单 · 跨 Agent 原生记忆"]
        L0["L0 · 热上下文缓存<br/>受 Token 预算约束的项目简报"]
        L2 -->|"distill / AI 整理"| L1
        L1 -->|"归纳晋升"| L0
    end

    L0 -->|"0 跳 · 会话启动即加载"| Target["当前活跃 Agent 会话"]
    L1 -->|"1 跳 · 按需精准召回"| Target
    L2 -->|"BM25 检索 / 原文回溯"| Target
```

| 层级 | 核心职责 | 读取路径 | 底层表结构 |
| --- | --- | --- | --- |
| **L0 · 热上下文（Hot Context）** | 高度凝练的项目简报 + 全局偏好 + 当前活跃交接单，严格控制在 Token 预算内 | **0 跳（0-hop）**：会话启动即自动注入（Hook、MCP Resource 或 `mrecall context --budget`） | `memories` (`tier = 'l0'`) |
| **L1 · 提炼记忆索引（Distilled Index）** | 已确认决策、编码偏好、带冲突检测的记忆提案、历史交接单，以及只读纳管的各 Agent 原生记忆文件 | **1 跳（1-hop）**：通过 MCP 工具（`memory_l1_read`、`get_project_context`）或 `mrecall memory` 按需调取 | `memories` (`tier = 'l1'`), `handoffs`, `native_memories` |
| **L2 · 不可变事件日志（Event Log）** | 按来源水位线增量同步的完整对话流水，内置中英文二元分词（CJK Bigram）+ BM25 全文索引 | **深度回溯**：`mrecall search`、`memory_search`、`memory_session_read` 或只读安全 SQL | `events`, `events_fts`, `sessions`, `watermarks` |

---

## 支持的编程 Agent 矩阵

| 编程 Agent | 增量同步 | 原生会话接力（`--resume`） | MCP / Hook 接入 | 原生记忆纳管 |
| --- | :---: | --- | --- | :---: |
| **Claude Code** | ✅ | ✅ `claude --resume <id>` | ✅ MCP + Hooks + Skill | ✅ |
| **Codex CLI** | ✅（含 `archived_sessions` 与 `.zst`） | ✅ `codex resume <id>` | ✅ MCP + Hooks + Skill | ✅ |
| **OpenCode** | ✅（SQLite 与旧版 `storage/`） | ✅ `opencode --session <id>`（自动备份本地库后写入） | ✅ MCP + Skill | ✅ |
| **Antigravity** | ✅（Orca 与独立版 `brain/`） | 🧪 便携转写实验导入（`--allow-experimental`） | ✅ MCP + Hooks + Skill | ✅ |
| **DeepSeek Harness (DSH)** | ✅（`.jsonl.zstd` 与 `.jsonl`） | ✅ `dsh --resume <id>` | ✅ MCP（JSON / `cordis.patch.yml`）+ Hooks（desktop/tui）+ Skill | ✅ |
| **ZCode** | ✅（parts 与通用 SQLite） | ✅ `zcode --resume <id>`（检测到本地客户端时启用） | ✅ MCP + Hooks + Skill | ✅ |
| **Cursor** | ✅（只读 `state.vscdb`） | ✅ Composer 回写（存在工作区库时） | ✅ MCP + Skill | ✅（`rules/*.md(c)`） |
| **Gemini CLI** | ✅（`session-*.json(l)`） | ✅ `gemini --resume <id>` | ✅ MCP + Skill | — |
| **WorkBuddy** | ✅（`projects/**/*.jsonl`） | ✅ JSONL + SQLite 索引 | ✅ MCP + Skill | — |
| **Hermes** | ✅（只读 `state.db`） | ✅ `hermes --resume <id>`（存在库时） | —（仅采集） | — |
| **Pi CLI** | ✅（活跃分支 JSONL） | ✅ `pi --session <path>` | ✅ MCP + Skill | — |
| **oh-my-pi (`omp`)** | ✅（`.jsonl` / `.jsonl.gz`） | ✅ `omp --session <path>` | —（仅采集） | — |
| **千问办公** | ✅（SQLite / JSONL / JSON） | ✅ SQLite / JSONL 回写 | —（仅采集） | — |
| **Trae CN** | ✅（Hook 主动采集 + 手动 `.md`） | 📝 交接提示词草稿 | ✅ 采集 Hooks（`hooks.json`） | — |
| **Grok Bot** | ✅（导出 `.json`） | 📝 交接提示词草稿 | —（仅采集） | — |

> **在用其他小众或自研 Agent？** 运行 `mrecall discover --needle "<对话里的唯一短语>"` 即可自动扫描近期日志路径，并通过 `mrecall register` 或 `mrecall import` 接入归档。

---

## 核心特性

### Mica Quiet 原生桌面工作台（Rust + GPUI）
- **真实毛玻璃浅色 / 深色主题**：基于 `gpui-kit` 打造的 *Mica Quiet* 视觉语言，硬件加速毛玻璃通透质感，自动跟随 macOS 与 Windows 系统外观切换。
- **中英双语界面（`简体中文` / `English`）实时热切换**：设置页支持跟随系统或手动切换语言（启动亦支持 `--lang` 覆盖），无需重启即可同步更新核心提示、界面文案、控件、输入框占位符与系统托盘菜单。
- **实时记忆流转总览**：升级为 **极光星港穹顶 × 相变蒸馏** 原生 GPU 画布 —— 官方品牌 SVG 圆章严格同心落于轨道刻度并支持分层独立聚焦，默认 3/4 倾角的 12 层 3D 挤出 M 核心（1.65s 三段物理翻转至 `L0 HOT` 背面表盘），基于真实 L1 与原生记忆动态聚类、由 14 槽异步真实权重驱动的零重力 L2 → L1 水滴凝结与凹面液桥融合，以及平滑双峰行波 56 柱 L2 底座；搭配 4 张原生 GPU 图表（7 日调用/命中/写入趋势、各 Agent 命中分布、缓存层占比、L2 → L1 → L0 → Agent 桑基流向图）与可拖拽回溯的 **24 小时缓存命中时间轴**。
- **实时监听自动同步与跨视图刷新**：启动静默增量同步、防抖定向路径监听（`sync_changed_paths`）、45 秒兜底扫描及跨视图数据库轮询，让新开的 Agent 会话自动出现，无需手动点击同步。
- **真实接入健康检测、一键批量接入与修复**：实查 MCP / Hook 配置内可执行文件路径与 Codex 前置开关状态，拒绝“假绿灯”；提供**「一键接入」**确认清单（批量配置 MCP 全库、CLI Skill、会话 Hooks 并修复异常路径/Codex 前置项），在总览与接入中心支持一键修复。
- **后台自动更新与一键升级**：启动与运行期每 6 小时静默检查更新，有新版本时在标题栏 `⌘K` 旁显示提醒图标，点击弹出更新内容并一键串行完成下载、SHA-256 校验、安装与重启。
- **2.5D 三层缓存探索器**：立体分层展示 L0 / L1 / L2 记忆地层，支持逐层下钻审阅、编辑、批准提案、一键回滚 L0 简报或直接跳回 L2 原始对话。
- **菜单栏 / 系统托盘快捷胶囊**：常驻系统托盘的毛玻璃微胶囊，无需切出编辑器即可一眼查看缓存就绪度、命中率、手动触发同步或生成交接。

### 跨 Agent 原生会话接力
- **直写原生会话格式 + 终端一键续跑**：将完整历史（或勾选的关键轮次）连同项目当前 **L0 热简报**直接写入 **Claude Code**、**Codex CLI**、**OpenCode**、**DSH**、**ZCode**、**Cursor**、**Gemini CLI**、**WorkBuddy**、**Hermes**、**Pi CLI**、**oh-my-pi** 或 **千问办公** 的原生会话存储（**Trae CN** 与 **Grok Bot** 提供脱敏交接草稿），并在桌面端一键拉起 **Terminal** 直接续跑支持的会话。
- **双模式续聊交接稿**：想开一个干净的新会话？默认生成零 LLM 的**指针提示词**（含 `session_id`、MCP/CLI 读取命令与源文件路径分类），让目标 Agent 直接读取原始记录；也可按需切换为 **AI 摘要续聊**（调用内置 HTTP AI 或本地 CLI 生成，支持 `mrecall handoff` 或同步至仓库 `.ai-memory/`）。
- **默认 Dry-Run 安全预演**：CLI 与 MCP 的原生迁移默认仅预览目标路径与写入条数，只有显式传入 `--execute`（`dry_run: false`）才会落盘。

### 内置纯 Rust AI 整理引擎与零门槛导入
- **纯 Rust 进程内 HTTP 引擎**：基于 `reqwest` + `rustls-tls` + `socks`，零 Node / Python 依赖；原生内置 **OpenAI**、**Claude (Anthropic)**、**Gemini**、**DeepSeek**、**Kimi**、**Qwen（通义千问）**、**智谱 GLM**、**MiniMax**、**Ollama** 以及任意 OpenAI / Anthropic 兼容网关支持。
- **一键只读识别与预览导入**：支持从本机 **`cc-switch`**、**`Magpie`** 或粘贴的 JSON 中只读扫描已有模型与密钥，先预览勾选再导入，无需重复填表。
- **本地 CLI 兜底与零 LLM 蒸馏**：不配 API Key 也能用——既可调用本机已装好的无头 CLI（`mrecall organize --agent claude|codex|opencode|dsh`，支持 `--rollback <run_id>` 一键回滚 L0），也可运行完全确定性的零 LLM 提取（`mrecall distill`）。
- **防冲突 L0/L1 演进与源码锚点保鲜**：向整理模型传入活跃 L1 的 ID、日期与摘要，被推翻的旧决策直接转为带 `superseded_by_id` 的 `stale` 状态（不再双卡并存冲突），弱置信重叠提议直接丢弃；12 槽热缓存 LRU 轮换优先保护 `rule` 红线并纳入回滚快照；增量整理保留 `<existing_l0>`（仅全量整理执行周期/淘汰后重接地）；写入期可选校验并绑定最多 3 个仓库相对 `(path, symbol)` 锚点（纯本地零 LLM），增量截断时免除长冷却以尽快追平。

### 零 Node 依赖的 CLI（`mrecall`）、MCP Server 与 Agent Skill
- **`mrecall` 命令行**：单文件纯 Rust 二进制，包揽增量同步、文件监听、中英文 BM25 检索、记忆治理（含默认只读的 `mrecall memory audit [--apply]` 与 `--anchor path[:symbol]`）、原生迁移与接入自检（自动维护 `<MEMORY_RECALL_HOME>/bin/mrecall(.exe)` 稳定入口，Antigravity 优先写入 `~/.gemini/config/mcp_config.json` 与 `~/.gemini/config/hooks.json` 并输出严格 protojson `injectSteps`，Codex 自动补全 `[features] hooks = true`，`session-start` 按三路画像自动分流：子代理或 `MEMORY_RECALL_CLEAN=1` 零注入、Git 仓库/Worktree 主会话输出精简 L0 与按当前工作树静默过滤的 `<context_pointers>` 超薄路径线索、Bot/非 Git 伴随会话保持连续搭档全文摘要）。
- **`memory-mcp` 服务**：高性能 stdio JSON-RPC 2.0 服务（兼容换行分隔与 `Content-Length` 帧协议），提供 **17 个 MCP 工具**与 **4 个 MCP 资源**，所有调用耗时与脱敏参数均记录在 `mcp_traces` 审计表中。
- **开箱即用的 Agent Skill（[`skills/memory-recall`](skills/memory-recall/SKILL.md)）**：让 Agent 在听到“上次怎么修的”“接着刚才 Codex 的进度做”或同一报错连续失败两次时主动检索记忆，彻底告别脆弱的 Node 包装脚本。

### 本地优先的隐私安全与干净卸载
- **100% 本地可控**：所有 SQLite WAL 数据库、备份与配置默认仅存于 `~/.memory-recall`（可通过 `$MEMORY_RECALL_HOME` 或 `--home` 覆盖），绝不偷偷上传。
- **全链路自动密钥脱敏**：记忆写入、交接草稿、`.ai-memory/` 导出、原生会话迁移与 MCP 审计日志均自动识别并掩码 `Bearer`、`sk-`、`ghp_` / `github_pat_`、`AKIA`、`api_key=` / `token=` / `password=` / `密码：` 及 PEM 私钥块。
- **写前备份与只读 SQL 护栏**：每次修改 Agent 配置、Hooks 或原生会话库前都会先备份到 `~/.memory-recall/backups/` 并采用临时文件原子替换；`mrecall sql` 强制启用 `SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only = ON`。
- **一键干净卸载向导**：桌面设置页与 `mrecall uninstall` 均支持先只读预览将移除的 MCP 配置、Hooks、Skill 与 CLI 软链；默认保留你的记忆库（仅显式勾选 / 传入 `--purge-data` 才彻底清除），且**永远不会触碰或删除任何 Agent 的原始会话文件**。

---

## 界面预览

<table>
  <tr>
    <td width="50%" align="center">
      <img src="assets/screenshots/cache-zh-light.png" alt="2.5D 三层缓存探索器" width="100%" /><br />
      <sub><b>2.5D 三层缓存探索器（L0 / L1 / L2）</b></sub>
    </td>
    <td width="50%" align="center">
      <img src="assets/screenshots/sessions-zh-dark.png" alt="会话管理与跨 Agent 接力" width="100%" /><br />
      <sub><b>会话管理与跨 Agent 接力</b></sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="assets/screenshots/connect-zh-light.png" alt="Agent 接入中心" width="100%" /><br />
      <sub><b>Agent 接入中心（MCP / Skill / Hooks）</b></sub>
    </td>
    <td width="50%" align="center">
      <img src="assets/screenshots/settings-zh-dark.png" alt="设置与双语实时切换" width="100%" /><br />
      <sub><b>设置与双语实时切换</b></sub>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/screenshots/tray-zh-dark.png" alt="菜单栏 / 系统托盘微胶囊" width="360" /><br />
  <sub><b>菜单栏 / 系统托盘微胶囊</b></sub>
</p>

---

## 快速上手

### 1. 启动桌面应用

从 [GitHub Releases](https://github.com/Lan-zk/memory-recall/releases) 或国内镜像 [CNB Releases](https://cnb.cool/waitforit-lan/memory-recall/-/releases) 下载 macOS（`.dmg`）、Windows（`-setup.exe` / `-portable.zip`）或 Linux（`.deb` / `.tar.gz`），或直接从源码构建运行：

```bash
# macOS 首次打开 ad-hoc 签名包若遇到 Gatekeeper 提示：
xattr -cr "/Applications/Memory Recall.app"

# 可选：将内置的 mrecall 软链到 /usr/local/bin 或 ~/.local/bin
bash "/Applications/Memory Recall.app/Contents/Resources/install-cli.sh"
```

### 2. `mrecall` 命令行速查

全局参数：`--home <PATH>`、`-p, --project <路径或项目名>`、`--json`、`--caller <AGENT>`。

```bash
# 1. 发现并增量同步本机各 Agent 历史会话
mrecall discover
mrecall sync                                   # 可指定单一来源：--source claude|codex|cursor|gemini_cli|workbuddy|opencode|antigravity|dsh|zcode|hermes|pi|omp|qwen_work|trae_cn|grok_bot
mrecall watch --debounce-ms 800                # 常驻监听会话文件变更并自动增量入库

# 2. 获取项目热上下文 & 中英文 BM25 全文检索
mrecall --project . context --budget 4000      # 按 Token 预算输出 0 跳热上下文
mrecall --project . search "中文分词 缓存命中" --limit 10
mrecall overview
mrecall session list
mrecall session <session_id> --query "报错关键字" --around 2
mrecall describe
mrecall sql "SELECT source, COUNT(*) AS sessions FROM sessions GROUP BY source"

# 3. 蒸馏、治理与 AI 整理 L0 / L1 记忆
mrecall --project . distill                    # 零 LLM 确定性提取 L0 简报与 L1 候选
mrecall --project . native-memories --sync     # 只读索引各 Agent 原生记忆文件
mrecall --project . organize --dry-run         # 预览整理范围与 Token 估算
mrecall --project . organize --agent claude --days 30
mrecall --project . memory list
mrecall --project . memory l0-write --body "纯 Rust 工作区：GPUI 桌面端 + stdio MCP"
mrecall --project . memory propose --title "FTS5 分词" --body "采用 CJK 二元分词保障中文召回" --auto-load
mrecall memory approve <id>
mrecall --project . sync-md --repo .           # 导出脱敏 Markdown 到仓库 .ai-memory/

# 4. 跨 Agent 交接单与原生会话迁移
mrecall --project . handoff --target codex --sessions <id> --next-steps "补齐集成测试" --save --active
mrecall transfer <session_id> --to claude              # 默认 dry-run 安全预览
mrecall transfer <session_id> --to claude --execute    # 自动备份 + 脱敏 + 写入原生会话

# 5. 缓存命中遥测与干净卸载预览
mrecall cache-stats
mrecall uninstall --dry-run
```

### 3. 接入 MCP Server

推荐使用内置的 `connect` 子命令先预览 Unified Diff，自动备份后再原子写入：

```bash
mrecall connect detect
mrecall connect diff  --agent claude --scope project --project-dir /path/to/repo
mrecall connect apply --agent claude --scope project --project-dir /path/to/repo
mrecall connect test-mcp
```

也可以手动写入客户端的 MCP JSON 配置（加 `--project` 可将服务锁定在单个仓库作用域；省略则为全库模式）：

```json
{
  "mcpServers": {
    "memory-recall": {
      "command": "mrecall",
      "args": ["--project", "/path/to/repo", "mcp"]
    }
  }
}
```

> Codex CLI（`~/.codex/config.toml`）使用 `[mcp_servers.memory-recall]` 段，可直接用 `mrecall connect apply --agent codex` 自动写入。

<details>
<summary><b>查看全部 17 个 MCP 工具与 4 个 MCP 资源</b></summary>

**MCP 工具（17 个）：**
- **项目上下文与总览**：`get_project_context`、`memory_overview`、`memory_describe`
- **L0 / L1 记忆读写与蒸馏**：`memory_l0_read`、`memory_l0_write`、`memory_l0_invalidate`、`memory_l1_read`、`memory_l1_write`、`propose_project_memory`、`memory_distill_project`
- **跨 Agent 原生记忆**：`memory_list_native_memories`、`memory_adopt_native_memory`
- **L2 检索与会话精读**：`memory_search`、`memory_session_read`、`memory_sql_query`
- **跨 Agent 交接与原生迁移**：`memory_handoff`、`memory_transfer_native`（默认 `dry_run: true`）

**MCP 资源（4 个）：**
- `memory://projects`
- `memory://l0/hot`
- `memory://project/{name}/context`
- `memory://project/{name}/handoff`

</details>

### 4. 安装 Agent Skill 与生命周期 Hooks

```bash
# 为支持 Skill 的 Agent 安装 SKILL.md（claude | codex | opencode | antigravity | dsh | zcode | cursor | gemini_cli | workbuddy）
mrecall connect install-skill --agent claude

# 无损合并安装生命周期 Hooks（claude | codex | antigravity | zcode | trae_cn | all；trae_cn 安装 UserPromptSubmit/Stop 采集 Hook）
mrecall install-hooks --agent claude
mrecall install-hooks --agent claude --with-prompt-recall   # 可选：每次提问时自动做项目级关键词召回

# 生成一段可直接发给用户自己 Agent 的接入说明，让它自行完成配置与验证
mrecall connect guide --agent pi
mrecall connect guide --agent generic --json
```

---

## 从源码构建

仓库通过 [`rust-toolchain.toml`](rust-toolchain.toml) 锁定稳定版 Rust **`1.101.0`**（`gpui-kit = "1.1.0"` 依赖要求）。

```bash
# 编译 CLI 与内置 MCP Server
cargo build --release --bin mrecall

# 编译 GPUI 原生桌面应用
cargo build --release --bin memory-recall-app

# 运行全工作区隔离测试（绝不触碰你真实的 ~/.memory-recall）
cargo test --workspace
```

### 本地开发与正式版双轨验证（免打 tag / 免重新打包）

- **沙盒模式**（默认隔离到 `~/.memory-recall-dev`，支持一键快照拷贝正式库并自动关闭 `auto_organize`，标题栏带 `[DEV]` 标识且不占系统托盘）：
  ```powershell
  # Windows（兼容 PowerShell 5.1+ / 7+）
  .\scripts\dev-win.ps1 sandbox -CloneProd
  ```
  ```bash
  # macOS / Linux
  ./scripts/dev-run.sh sandbox --clone-prod
  ```
- **真实 Agent 接管模式**（通过带 PID 存活校验的 `.dev-home-override` 与自动备份/还原 `~/.memory-recall/bin/mrecall(.exe)`，让外部 Agent 的 Skill / Hook / 新启 MCP 临时读写开发库、测完关窗或 `Ctrl+C` 自动还原，正式 `memory.db` 零污染）：
  ```powershell
  # Windows：会自动将 %USERPROFILE%\.memory-recall\bin 置于安装目录之前
  .\scripts\dev-win.ps1 route -CloneProd -SyncSkills
  .\scripts\dev-win.ps1 status
  .\scripts\dev-win.ps1 restore   # 异常退出后的手动兜底还原
  ```
  ```bash
  # macOS / Linux
  ./scripts/dev-run.sh route --clone-prod --sync-skills
  ./scripts/dev-run.sh status
  ./scripts/dev-run.sh restore
  ```
  *（Windows NSIS 安装器也会同步写入 `%USERPROFILE%\.memory-recall\bin\mrecall.exe` 并将其排在用户 `PATH` 的安装目录之前，确保 Skill / MCP / Hook 统一走同一入口。）*

### 打包双平台发行版

- **macOS（`.app` + `.dmg`）**：
  ```bash
  bash packaging/macos/build-macos.sh --arch arm64   # 同时支持 x86_64 | universal
  ```
- **Windows（`-setup.exe` 安装包 + `-portable.zip` 便携包）** —— 需在 Windows 本机环境编译（依赖 Rust `1.101.0`、MSVC Build Tools、提供 `fxc.exe` 以编译 GPUI D3D11 HLSL 着色器的 Windows SDK，以及 NSIS）：
  ```powershell
  pwsh -NoProfile -ExecutionPolicy Bypass -File packaging/windows/build-windows.ps1
  ```
- **Linux（`.deb` 安装包 + `.tar.gz` 压缩包）**：
  ```bash
  bash packaging/linux/build-linux.sh
  ```

---

## 工作区结构

```text
memory-recall/
├── crates/
│   ├── memory-core/   # SQLite WAL + 中英 FTS5 Bigram 检索引擎、密钥脱敏、15 家 Agent 适配器、
│   │                  # 原生会话迁移与终端续跑、纯 Rust AI HTTP 引擎、cc-switch/Magpie 导入、
│   │                  # 零 LLM 蒸馏、无头 CLI 整理器、MCP/Hooks 接入与干净卸载
│   ├── memory-cli/    # `mrecall` 命令行二进制（26 个子命令，封装 memory-core 与 memory-mcp）
│   ├── memory-mcp/    # Stdio JSON-RPC 2.0 MCP Server（17 个工具、4 个资源、mcp_traces 审计日志）
│   └── memory-gui/    # `memory-recall-app` 原生桌面端（Rust + GPUI / gpui-kit，含系统托盘微胶囊）
├── skills/
│   └── memory-recall/ # 零 Node 跨 Agent 记忆与接力 SKILL.md
├── packaging/         # macOS (.app / .dmg)、Windows (NSIS / portable.zip) 与 Linux (.deb / .tar.gz)
├── AGENTS.md          # 通用跨平台编程 Agent 协作指南
└── DESIGN.md          # Mica Quiet 桌面端设计系统规范
```

---

## 致谢

- 三层记忆架构（`L0` 零跳热上下文、`L1` 一跳提炼索引与 `L2` 不可变事件日志）的灵感源自 Hatchery 的文章 [*The Bitter Lesson for Agent Memory*](https://hatchery.build/blog/the-bitter-lesson-for-agent-memory)，在此致谢。

---

## 开源许可

基于 [Apache License 2.0](LICENSE) 许可发布。
