# Changelog

All notable changes to Memory Recall are documented in this file.

## [0.2.12] - 2026-12-31

### ⚡ 全链路性能优化
- **核心引擎**：Release 启用 thin LTO；`open_home` 以 schema 版本与对账指纹门控，重复打开约 22×；批量去重后才脱敏/分词；单次流式缓存统计；SIMD 预过滤脱敏；SessionStart 锚点校验共享缓存（约 54×）。
- **适配器与同步**：各适配器批量水位与增量 `byte_offset` 读取，Cursor/Claude/Codex/Antigravity 增量同步提速 8–30×；原生记忆文件指纹跳过未改动文件；自动整理前置跳过门控。
- **CLI / MCP**：`watch` 增量同步、会话分页读取（约 22×）、MCP 配置与资源载荷缓存。
- **桌面端 / 托盘**：快照按需刷新、搜索防抖、派生缓存、`Arc` 渲染模型与画布路径合批；托盘启动不再同步扫库，轮询降频。

## [0.2.11] - 2026-12-30

### 🧭 记忆防过时、单活防冲突与三路开场画像
- **纯 Rust 源码锚点引擎（`anchors.rs`）**：写入期实测校验 `(path, symbol)` 锚点（单文件 `<= 512 KB`、密钥过滤、唯一文件名解析、每卡上限 3 个）；读取期基于当前 `cwd`（兼容 Git / Orca Worktree `.git` 文件）做无状态静默抑制，绝不改写共享库。
- **三路 `SessionStart` 自动画像**：子代理或 `MEMORY_RECALL_CLEAN=1`（同时注入无头整理/交接 CLI 子进程）走 `subagent_clean`（0 Token）；Git 仓库/Worktree 主会话走 `repo_clean_contract`（精简 L0 + 最多 12 条 / `900 tok` `<context_pointers>` 超薄路径线索表，惰性回填存量线索）；`orca_bot` / `grok_bot` / 非 Git 目录走 `companion_partner`（`2000 tok` 连续搭档全文摘要）；全部画像移除开场 `<status ... />` 提醒。
- **整理演化与单活防冲突**：修复增量整理触发 `L0_REGROUND_INTERVAL` 或淘汰后重接地误抹 `<existing_l0>` 的问题；`DirectApply` 高置信重叠新卡将旧卡转为 `stale` 并记录 `superseded_by_id`，弱置信重叠挑战卡直接丢弃；12 槽热缓存 LRU 淘汰优先保护 `rule` 红线，并纳入回滚快照；按证据强度判断记忆更新并细化 L0 准入与 L1 经验提取（`b5d275f`）。
- **CLI / MCP / 文档同步**：新增 `mrecall memory audit [--apply]` 及 `add`/`propose`/`l1-write` 的 `--anchor <PATH[:SYMBOL]>`；MCP `get_project_context` 支持 `cwd` 过滤，`memory_l1_write` / `propose_project_memory` 支持 `anchors` 与 `cwd`；同步更新 `SKILL.md`、`AGENTS.md`、中英文 README。

### 🔌 多 Agent 接入与桌面端优化
- **DSH 与 Pi CLI 接入**：支持 DSH desktop/tui 的 MCP 与 Hooks 接入，支持 Pi CLI 的 MCP / Skill 接入；实时流转仅展示已检测或活跃 Agent。
- **接入体验统一**：接入页统一全库并合并一键接入；新增按 Agent 生成的接入说明（CLI + GUI）。
- **Windows 兼容修复**：Win10 无 Mica 时使用不透明 chrome 兜底调色板，避免外框透出桌面。

## [0.2.10] - 2026-12-29

### 🔄 实时记忆流转多 Agent 并发
- **多 Agent 同时流转**：最近 5 分钟内有缓存事件的 Agent 会同时高亮轨道节点，各自独立呈现读取光束或写入共振（相位错开，保持无缝循环）；活跃 Agent 优先占用 5 个轨道席位，并按既有排序保持槽位稳定。
- **移除摘要说明文字**：实时流转画布顶部与底部空闲态不再显示单条事件摘要文案，仅保留状态徽章；同步清理未使用的双语文案键。
- **空闲徽章改名**：`待命监听` / `Standby` 改为 `空闲` / `Idle`。

### 🧭 侧栏与设置页
- **侧栏操作控件固定**：左侧导航中段的分组开关、搜索框与操作行保持固定，仅内容列表区域滚动；同步更新 `DESIGN.md`。
- **设置页重构**：重构为目录锚点长卷布局并精简冗余配置项，更新相关界面文案与状态管理。

## [0.2.9] - 2026-12-28

### 💬 会话页重构与 Markdown 渲染
- **会话与交接 1+3 融合布局**：左侧筛选栏（来源品牌芯片、带占比条的项目筛选与内联搜索）、中间会话列表、右侧双侧聊天气泡；新增「仅看已沉淀」「交接优先」等快捷筛选及中英文文案。
- **气泡原生 Markdown 渲染**：用户与 Agent 消息支持标题、粗体/斜体、行内代码、围栏代码块（带复制按钮与语法高亮）、列表、引用与表格；`http(s)` 与 `file://` 链接可点击；原始 HTML 不解析，`<USER_REQUEST>`、`Vec<String>` 原样展示；会话内搜索高亮保持可用，亮/暗主题自适应。
- **文档截图更新**：刷新 README 中的会话页（中/英）截图。

## [0.2.8] - 2026-12-28

### 💬 会话查看器重构（按轮次折叠 + 分页加载）
- **按轮次折叠**：会话按「用户提问 → 中间步骤（工具调用、系统记录、中间回答）折叠为 N 步 → 最终助手回答直接展示」组织，支持逐轮展开；会话内搜索命中时自动展开所在轮次。
- **系统提醒降噪**：系统注入的提醒、环境块与时间变更显示为「系统提醒」而非用户消息，不提供「记住」操作、不计入用户轮次。
- **从头分页加载**：会话历史从第一条开始展示，每页 100 条事件，底部「加载更多消息」按页追加；`get_session_detail` 上限提升至 50,000 条事件。
- **双语文案**：新增 `role_system_note`、`steps_count`、`load_more` 等中英文文案，并将隐藏项统一为「工具/系统记录」。

### 🧭 会话解析与子 Agent 识别
- **系统注入过滤**：新增 `is_synthetic_user_text` 统一识别 ZCode 英文提醒/环境块/日期变更与 Claude XML 包装等系统消息；ZCode 解析优先按 `semantics.origin` 判定真实用户，跳过 synthetic/ignored part；distill 噪音判定接入同一分类器。
- **子 Agent 标记**：新增 `is_subagent_session_id` 识别 `sess_subagent_*` / `agent-*`，ZCode 读取 `task_type` / `parent_id` 写入元数据；启动时自动为历史会话补标，会话列表默认按元数据与 ID 双重过滤，支持 `overview --include-subagents`。
- **测试与修复**：修复 `overview --include-subagents` 未传递子 Agent 过滤条件的问题，补充分类器与子 Agent 回归测试。

### 🔍 搜索按会话限流
- **per_session 截断**：`search_events` 使用窗口函数按 `session_id` 限制单会话命中数，避免单个长会话刷屏并保留其他会话结果。
- **CLI / MCP / GUI 统一**：`mrecall search --per-session` 默认 2（0 表示不限），MCP `memory_search` 暴露 `per_session` 参数，GUI 会话搜索默认每会话 2 条；新增长会话刷屏回归测试。

## [0.2.7] - 2026-12-28

### 🔌 连接 Agent 页面重构（方案 4 · 中枢总线扩展坞）
- **单页总线工作台**：顶部总线卡融合在线/Skill 胶囊、状态筛选与快选、单轨横向插槽（或展开总览网格）、真实 MCP 测速延迟与 Hooks 徽标；底部控制甲板随选择在空态引导、单卡三模块控制台与批量联动控制面板之间变形。
- **固定页头与配置差异弹窗**：恢复 56px 固定页头（修复/技能徽章与一键接入入口），新增居中的单个/批量合并配置差异弹窗，支持预览后直接应用并写入。
- **交互与细节修复**：修正横向轨道滚轮与按钮滚动计算、画面垂直滚轮横向滑行与总线插针衔接；同步真实已配置作用域，修复预览竞态并跟踪每个 Agent 的测速/写入状态；总线插槽按可用优先排序，批量强制 MCP 作用域暂存更清晰。
- **设计与文案**：对齐 Mica Quiet 设计令牌（去除嵌套边框与眉题），同步中英文文案，并补充作用域、遥测、滚动与总线排序单元测试。

### 🧠 整理管线、Hooks 与评审页完善
- **整理与接入核心**：完善 organizer 提示词与解析、auto_organize、hooks 命令、handoff AI、脱敏、转场与连接健康检查逻辑，新增 organizer prompt 评估测试与 `docs/PROMPTS.md`。
- **界面完善**：优化记忆整理页与项目评审页的结果展示和交互。

## [0.2.6] - 2026-12-28

### ✨ Orca Bot 原生支持与官方图标
- **独立身份与防碰撞分组**：支持通过 `ORCA_BOT_TOOLS_TOKEN` / `/.orca/bots/` 归因识别 `orca_bot`（CLI / Hook / MCP），会话项目键统一使用 `orca/<slug>` 与同名业务仓库隔离（如 `C:\Users\lzk\.orca\bots\home-repo` 与 `D:\home-repo`）。
- **子层级折叠与品牌图标**：记忆缓存与会话侧栏新增可折叠的 `Orca Bots` 子分组（修复选中筛选时无法收起的问题），替换为官方 Orca 矢量图标并统一品牌蓝点色与芯片色；实时流转画布独立展示 `Orca Bot` 节点。
- **真实会话总数统计**：新增 `MemoryDb::count_sessions` 与 `list_sessions` 共用筛选条件，侧栏会话计数不再受 500 条快照分页上限截断。

### ⚡ 实时事件驱动刷新与棱镜光韵写入动效
- **OS 事件驱动监听**：新增 `.live-signal`、`MemoryWatcher::start_db_signal` 与纯 `std` `AsyncNotify` 唤醒（保留 30s 兜底），新事件落库即时触发 GUI 刷新。
- **无痕光场写入动效（方案 C · 棱镜光韵）**：移除旧版实心棕色水珠 `paint_archive_gravity_drop`，改为严格遵循三层色相规则（L0 冰川蓝 / L1 海青 / L2 砂岩金）的三拍光学耦合（源 Agent 声波玻璃环 → M 双环刻度表圈偏振扫光与极淡定向柔光晕 → 目标层涟漪/果冻共振/阻尼液面波 + `+N` 语义微浮标）；召回双螺旋丝带动效保持不变。
- **交互增强**：新增 Agent 悬停毛玻璃浮窗、L2 16 分区磁吸悬停波纹与点击定向写入、右上角状态胶囊重播与历史事件芯片即时回放。

### 🧪 双轨开发/正式隔离测试模式
- **沙盒与 Agent 接管守卫**：新增 `--dev` / `--dev-home` / `--clone-prod` / `--route-agents` 启动参数、PID 守卫的 `.dev-home-override`、RAII `DevAgentRoutingGuard`、`mrecall dev status|clone|restore` 命令、Windows 锁定 EXE 安全替换与 GUI `[DEV · 沙盒]` / `[DEV · 接管 Agent]` 标识。
- **一键开发脚本与统一 PATH**：新增 `scripts/dev-win.ps1`、`scripts/dev-run.sh`，并将 Windows 安装器 `PATH` 中 `%USERPROFILE%\.memory-recall\bin` 置于 `$INSTDIR` 之前。

### 🧠 整理 Prompt 升级与反馈修复（MR-F1 ~ MR-F7）
- **单项目 L0 隔离与 Bitter Lesson Prompt**：重构整理提示词，避免全局原生记忆污染单项目 L0 简报，补强 L0 引用清洗与 Codex Windows 路径解析。
- **ZT 团队反馈全量修复**：收紧标点/CJK 边界脱敏、合并 L1+L2 `search`（`--tier all|l1|l2`）、`context` 增加冷卡索引与 `--include-cold`、支持 `--body-file` 与连字符 `--body`、`sql` 截断告警、写入返回非阻塞 `similar_cards` 提示，以及 `memory prune-noise`（默认 dry-run / `--apply`），并同步更新 `SKILL.md`。

## [0.2.5] - 2026-12-27

### ✨ 实时记忆流转重构（极光星港穹顶 × 相变蒸馏）
- **画布比例与官方品牌轨道**：舞台高度拉升至 `516px`（紧凑模式 `420px`）；引入 14 家官方单色 SVG 图标与品牌色，圆章与同心焦点圈严格以轨道刻度椭圆点为圆心（移除内缩偏移），悬停/点击顶层 Agent 仅高亮该 Agent ↔ L0 径向链路，不联动 L1/L2。
- **静止态 3D 金属 M 核心与翻转表盘**：默认赋予 3/4 倾角与高对比度 12 层金属切片，未点击即呈现立体边缘；支持 1.65s 三段物理翻转至 `L0 HOT` 背面表盘，拉大文字与青色波纹间距避免重叠。
- **真实数据驱动 L1 聚类与空态**：移除写死的 `决策 / 避坑 / 规则` 三簇及占位兜底液滴，改为动态汇总真实 `active_l1_all` 与未采纳、未忽略的 `native_memories`，按真实占比分配液滴与主簇半径（超出 4 簇合并为石板色「其他」），右侧读数展示 Top-2 真实类别，空态居中显示提示胶囊。
- **异步真实权重 L2 → L1 零重力水滴凝结**：新增单调连续时钟 `route_anim_epoch` 与 14 槽互不整除周期（紧凑模式 9 槽），按簇主液滴、Token 体量及活跃项目权重动态采样目标液滴，并在其局部毛细流域（`±3` 根柱条）内变换起点柱条；呈现弯月面隆起、透亮水珠升腾、弯曲凹面液桥融合（Metaball Neck）与同心吸收涟漪，底部 56 根 L2 柱条改用平滑双峰行波。

### 🔀 跨 Agent 续聊交接双模式与界面降噪
- **指针提示词 + 按需 AI 摘要续聊**：新增 `crates/memory-core/src/handoff_ai.rs` 支持通过内置 HTTP AI 或本地 CLI 按需生成摘要续聊稿；续聊稿默认切换为零 LLM 指针提示词模式（附 `session_id`、MCP/CLI 读取命令及原记录路径分类）。
- **隐藏冗余「内置 AI」标签**：在记忆缓存 L0/L1 清单及实时流转悬浮提示中隐藏无信息增量的 `builtin` / `builtin:*` 来源标签，保留设置页与整理日志内的引擎标识。

### 📄 文档与双语桌面截图更新
- 同步更新 `README.md`、`README-zh.md`、`DESIGN.md` 与 `assets/screenshots/` 中英双语浅/深色桌面端截图。

## [0.2.4] - 2026-12-27

### 🔄 后台自动更新与一键升级
- **定时后台检查与右上角提醒**：启动 4s 与运行期每 6 小时静默检查更新（遵循自动检查开关、CNB / GitHub 更新源与已跳过版本）；检测到新版本时在标题栏右上角（`⌘K` 旁）与底部状态栏联动显示提醒图标/胶囊。
- **弹窗预览与串行一键更新**：点击即可弹出更新说明弹窗（含版本号、来源、体积、可滚动 Release Notes 与进度条），一键串行完成下载、SHA-256 校验、安装与重启；设置页更新卡片同步支持「立即更新」与「更新内容」弹窗。

### 🔌 Agent 一键接入与 Antigravity Hooks
- **批量一键接入确认弹窗**：连接中心新增「一键接入」按钮，弹出确认清单列出待配置的已检测 Agent 及能力（MCP 全库、CLI Skill、会话/采集 Hooks）和异常路径/Codex Hooks 前置修复，自动跳过纯旁路采集类与已就绪 Agent，并保留先备份再原子写入机制。
- **Antigravity Hooks 支持**：优先写入 `~/.gemini/config/hooks.json` 命名 `memory-recall` 条目，支持 `SessionStart` / `PreInvocation`（`invocationNum == 0` 门控）与严格 protojson `injectSteps` 输出，并在卸载时同步清理。

### 🧠 记忆缓存 L0 独立预算清单与实时流转增强
- **全部项目 L0 简报清单**：将跨项目 L0 视图升级为按项目独立预算展示的简报清单（支持状态筛选与搜索），避免跨项目累加误报超限；新增 `MemoryDb::get_event_with_session` 支持跨项目 L2 原文溯源跳转。
- **实时流转与图表优化**：收紧 `实时记忆流转` 为 5 分钟活跃窗口并完善内置 AI 内部回流路由，总览 `AreaChart` 改用线性折线展示。

### 🎨 4px 间距体系与亲密性规范
- **全端前端间距复核与 `DESIGN.md` 规范沉淀**：按 4px 层级、亲密性分组与合并视觉距离复核并修正弹窗、L0/L2 视图、设置页更新卡及实时流转工具栏间距，移除裸数值间距字面量，并将完整 `Spacing` 规范写入 `DESIGN.md`。

## [0.2.3] - 2026-12-27

### 🔄 自动同步与实时监听
- **定向路径监听与跨视图自动刷新**：新增 `AdapterRoots::sources_for_paths`、`touches_native_memories` 与 `sync_changed_paths`，按变更目录定向增量同步 15 个内置来源、数据库父目录、原生记忆与自定义注册来源。
- **接通桌面端实时监听链路**：移除 `MemoryWatcher` 空回调，接入 2s 跨视图轮询、启动静默增量 `sync_all`、45s 兜底扫描与 `(latest_cache_event_id, latest_event_id)` 自动刷新，新开会话无需手动点同步。

### 🔌 接入健康校验、稳定入口与 Hook 协议
- **稳定 `mrecall` 软链/副本入口**：新增 `ensure_stable_mrecall_link`（`<MEMORY_RECALL_HOME>/bin/mrecall(.exe)`），应用升级或移动后自动修复，避免硬编码路径变成死链；卸载时同步清理该入口与旧版 Antigravity 配置。
- **Antigravity 与 Codex 接入修复**：Antigravity MCP 优先写入 `~/.gemini/config/mcp_config.json`（兼容旧路径回退与双路径清理）；Codex 开启 Hooks 时自动检测并安全补全 `[features] hooks = true`。
- **真实二进制存活检测与一键修复**：`connect.rs` 真实校验 MCP/Hook 可执行文件路径并由 `test_agent_mcp_connection` 实测配置路径；总览与接入中心对断链/前置缺失显示琥珀色告警与一键修复，并统一 Skill-only 状态（`部分已连` / `Partially connected`）及英文面包屑（`Connect Agents`）。
- **标准 Hook 返回格式与总览图表修复**：`hook session-start` / `user-prompt-submit` 输出标准 `hookSpecificOutput.additionalContext`（保留原有顶层字段），L1 注入补充日期、`id:` 与摘要并修正真实工具名提示；`daily_7d` 与总览 `AreaChart` 新增写入曲线，流转芯片正确识别 `内置 AI` / `API`。

### 🧠 L0/L1 演进、防新旧冲突与热缓存轮换
- **富信息活跃 L1 冲突审计**：整理提示词仅传入 `active L1`（`[HOT]` 优先、最新 `[COLD]` 其次），附带 ID、更新日期、标题与摘要/正文，要求模型显式用 `supersedes_memory_id` / `obsolete_memory_ids` 淘汰被推翻的旧决策。
- **12 槽热缓存 LRU 轮换**：新进高置信度卡片达上限（12 条 / 2,800 tok）时自动将最老热卡降级为冷卡（保留检索），并在同一事务快照中支持一键回滚。
- **尾部轮次采样、自动 L0 脱锚与积压追平**：全量/手动整理改用 `get_session_tail_turns` 保留长会话末尾最终决策；淘汰旧卡后下一轮自动触发 L0 脱锚重写；增量整理截断时标记 `partial` 并免除 6h 冷却以尽快追平尾部事件。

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
