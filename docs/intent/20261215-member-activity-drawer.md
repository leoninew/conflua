# Intent / 意图：member-activity-drawer

最后修改时间: 2026-12-15 20:44:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：
  1. 当前在左侧成员树或右侧成员详情页点击「查看终端」打开的侧滑抽屉，采用「后端将四运行时结构化事件提前拍平为 ANSI 字节流 → WebSocket 二进制帧 → 前端 `xterm.js` 只读画布」的展示方式。
  2. 实际使用中，长命令输出、`git diff` 及 Conflua 自家 MCP（尤其是 `message_publish`、`member_context`）返回的大段转义 JSON 会全量裸铺并迅速刷屏；思考过程、工具起止状态与助手回复混在同一条等宽纯文本流里不可折叠；Markdown 语法裸露难读；且四大运行时信息完整度不均（Claude 缺少工具入参/输出与报错，ACP 缺少 `toolCallId` 起止关联与 diff 渲染）。
  3. 用户点开抽屉的核心诉求是在 3–5 秒内判断“智能体是否在正常工作、当前卡在哪一步、方向是否跑偏需不需要打断、为何迟迟未在频道回复”，并仅在需要排障时展开细节。
- **目标**：
  1. **结构化实时活动流（方案 B）**：后端不再提前丢失结构，直接将四大运行时上游结构化事件归一化为统一事件流推送给前端；前端抽屉以「活动流」为默认视图，按轮次组织并渲染高可读界面，同时提供「原始日志」视图一键切换（无需重连）。
  2. **清爽概览默认策略**：流式思考与运行中步骤实时可见并展示状态与计时；思考结束后自动折叠为单行摘要；成功工具与命令默认折叠输出、失败步骤自动高亮展开；执行计划就地刷新不重复刷屏；助手正文使用 Markdown 完整渲染并支持复制；提供「全部 / 精简」过滤、一键全部展开/收起及智能贴底滚动。
  3. **Conflua MCP 语义化摘要**：识别四大运行时中的 Conflua MCP 调用（`message_publish`、`member_context`、`task_*`、`member_*`、`channel_*` 等），默认以本地化人话摘要行展示，点击展开查看格式化 JSON，彻底消除协作工具返回刷屏。
  4. **一次性统一覆盖四大运行时**：同步覆写并补齐 **Codex、Antigravity、Grok Build、Claude Code** 全部四个运行时的结构化事件接入（包含 Codex 空缓冲回填最近 3 轮结构化历史、ACP `toolCallId` 起止关联与 diff 预览、Claude 工具入参及 `user.tool_result` 返回与错误展示）。
- **约束**：
  - 复用现有只读 WebSocket 路径 `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream`（通过 `?format=events` 协商结构化协议，缺省仍兼容旧 ANSI 二进制流），确保 LAN / Gate 远端设备代理（`peer_proxy.py`）与旧版对端零破坏兼容；
  - 保持零 PTY、零额外子进程、纯进程内有界缓冲（单会话 `512 KiB`、最多 `64` 会话、慢订阅者丢旧保新不阻塞 RPC 读线程），不将高频实时流写入 SQLite / PostgreSQL 或 `room_events`；
  - 沿用现有入口条件（未删除、已绑定会话且非离线的 Agent 成员）与顶栏高频操作（发送消息、忙碌态打断、清屏、全屏、关闭及 `Esc` 关闭），入口文案保持「查看终端」避免既有认知断层；
  - 严格遵循 Conflua 设计系统明暗双主题变量、`docs/design/backend-architecture.md` 分层依赖规则及 `docs/design/terminology.md` 统一术语。

## Scope / 范围

### 包含
1. **后端统一事件模型、内存缓冲 Hub、Conflua MCP 摘要器与 WS 协议**：
   - 定义业务层中立的结构化活动事件契约（轮次起止、思考流与完成、步骤起止/增量/完成、计划更新、助手文本流与完成、运行时错误）；
   - `SessionTerminalHub` 升级为单一结构化事件有界环形缓冲（保持单锁原子“快照 + 订阅”、512 KiB/会话上限、64 会话 LRU、慢订阅者丢旧保新及 `close_all()`）；
   - 纯规则 Conflua MCP 语义化摘要器（跨 Codex / ACP / Claude 识别 Conflua MCP 调用并输出国际化友好的 `actionKey` + `fields`）；
   - 提供纯事件 → ANSI 兼容渲染器，使 `WS .../terminal/stream` 在 `?format=events` 下推送 JSON 结构化快照与增量事件，在无参数/`?format=ansi` 下继续向旧客户端输出二进制 ANSI 流。
2. **四大运行时结构化事件适配**：
   - **Codex**：覆盖 `turn/*`、`item/*` 全部实时通知及空缓冲时最近 3 轮（`thread/turns/list(limit=3, itemsView="full")`）结构化回填（含命令退出码/耗时/输出、文件变更列表与 diff、MCP 入参/进度/结果与 Conflua 摘要、计划、思考、助手文本、错误）；
   - **Antigravity & Grok Build（ACP）**：覆盖 `prompt_submitted`、`session/update`（思考、助手文本、计划、`tool_call`、`tool_call_update`）、`prompt_finished`，按 `toolCallId` 关联起止状态，提取工具入参/输出、diff 内容与 Conflua MCP 摘要；
   - **Claude Code**：覆盖 `prompt_submitted`、`stream_event`（思考/文本/块结束）、`assistant`（`tool_use` 完整入参）、`user`（`tool_result` 执行结果与 `is_error`）、`result`（结束原因与耗时），按工具类别归类 `Bash` / `Edit` / `Write` / `WebSearch` / `mcp__conflua__*` 等并生成 Conflua MCP 摘要。
3. **前端事件流状态机与清爽概览抽屉 UI**：
   - WS 客户端支持 `?format=events` 与老服务端自动降级回只读 `xterm.js` 画布；
   - 纯 TypeScript 活动流归约模型：按轮次分段、按 `itemId` 合并步骤起止、维护当前活跃步骤与计时、就地刷新计划、落实“清爽概览”默认折叠规则与手动展开状态记忆、支持「全部 / 精简」过滤与「活动流 / 原始日志」无重连瞬时切换；
   - 抽屉 UI 升级：顶部忙碌态活跃动作状态条（含实时秒级计时）、顶栏视图/过滤/一键展开收起控件、分轮次与五类块渲染（思考、工具/命令/文件 Diff、Conflua MCP 语义化行、计划卡、Markdown 助手回复 + 代码块与正文一键复制）、智能贴底滚动与「回到底部」浮钮、完整中英文 i18n 与明暗双主题适配。
4. **前后端单测与端到端回归验收**：
   - 覆盖核心状态机、Conflua MCP 摘要器、Hub 并发/背压、四运行时归一化、WS 协议及真实浏览器多运行时与主题联动核验。

### 不包含
- **不考虑重启后无历史回填**：ACP（Antigravity / Grok）与 Claude 会话在服务重启或新建托管进程前不新增落盘存储或外部历史回填（仅保留进程内有界环形缓冲；Codex 维持既有空缓冲回填最近 3 轮机制）。
- **抽屉内关键字搜索与抽屉底部快捷发消息**：按用户要求拆分为独立的后续任务单独排期与规划，不在本次变更中实现（本次维持顶栏既有「发送消息」跳转频道 `@成员` 按钮）。
- 不新增抽屉内交互式 Shell / PTY 键盘输入，不改造左侧成员树与详情页的既有入口位置及权限门禁。

## Acceptance criteria / 验收标准

- **A01（统一结构化事件 Hub 与兼容 WS 协议）**：
  - `SessionTerminalHub` 以单份有界结构化事件缓冲提供线程安全的原子“快照 + 实时订阅”，满足 512 KiB/会话裁剪、64 会话 LRU、慢订阅者丢旧保新、`seed_if_empty` 实时优先及 `close_all()` 唤醒退出；
  - `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream?format=events` 返回 `ready(protocol="events")`、`snapshot` 与增量 `event` JSON 帧；不带参数或 `?format=ansi` 仍输出兼容二进制 ANSI 流；经 LAN / Gate 远端代理转发正常工作。
- **A02（四大运行时一次性统一覆盖）**：
  - **Codex** 实时通知与空缓冲最近 3 轮历史均输出完整结构化事件（轮次、思考、命令与退出码/耗时/stdout、文件变更与 diff、MCP 入参/进度/结果、计划、助手文本、错误）；
  - **Antigravity 与 Grok Build（ACP）** 基于 `toolCallId` 将 `tool_call` 与 `tool_call_update` 合并为同一可关联步骤，正确提取入参、输出、diff 与起止状态；
  - **Claude Code** 补齐 `tool_use` 入参分类（`Bash` / 文件编辑 / 搜索 / MCP / 通用工具）及 `user` 帧中的 `tool_result` 完成态、输出与报错，不再仅显示裸工具名。
- **A03（Conflua MCP 语义化摘要与降噪）**：
  - 跨四大运行时稳定识别 `conflua` MCP 调用（如 `message_publish`、`member_context`、`message_list`、`member_catalog`、`member_tree`、`task_*`、`member_*`、`channel_*`、`queue_*`、`image_upload`）；
  - 前端在活动流中将其渲染为简洁的中/英文人话摘要行（如 `发送频道消息 #5`、`更新任务 T1 → 已完成`、`读取频道上下文（12 条消息）`），大段返回 JSON 默认折叠并在展开时格式化缩进展示。
- **A04（清爽概览抽屉交互与视觉体验）**：
  - 抽屉默认进入「活动流」视图，按轮次分段；忙碌态在顶栏下方展示当前活跃步骤与实时计时；
  - 思考过程流式可见、完成后自动折叠为单行摘要并支持 Markdown 展开；工具/命令起止合并为单行，成功默认收起详情、失败自动高亮展开；文件变更可展开红绿 Diff 预览；计划清单就地刷新勾选状态不重复刷屏；助手正文使用 `markdown-it` 完整渲染并支持正文及代码块一键复制；
  - 支持「活动流 / 原始日志」无重连切换、「全部 / 精简」过滤、一键全部展开/收起、清屏、全屏、发送消息、忙碌打断、`Esc` 关闭、明暗双主题协调以及上翻暂停贴底 +「回到底部」浮钮；
  - 当连接旧版远端服务端（`ready` 不含 `protocol: "events"`）时自动降级回既有只读 `xterm.js` 画布，不报错不白屏。
- **A05（全仓质量门禁与真实端到端验证）**：
  - 后端 `mypy`、`ruff check`、`ruff format --check`、`pytest tests/unit`、`pytest tests/thread/test_terminal_thread.py` 与前端 `format`、`lint`、`typecheck`、`test`、`build` 及 `git diff --check` 全绿；
  - 真实浏览器核验明暗主题、多运行时活动流、清爽概览折叠/展开、Conflua MCP 摘要、原始日志切换及无残留退订，产出 `docs/verification/20261215-member-activity-drawer.md`。

## Workload and decomposition / 工作量与拆分

本变更横跨**后端事件核心与 WS 协议**、**后端四大运行时适配**、**前端协议与状态聚合模型**、**前端活动流抽屉 UI 与 i18n** 以及**整体验证**，通过先冻结 JSON 线协议契约实现前后端并行与物理文件零重叠，拆分为 5 个子任务：

- `T01`：`backend-activity-stream-core`（后端统一事件 DTO、Hub、Conflua MCP 摘要器、ANSI 兼容渲染器、WS 协议升级与单测；覆盖 A01、A03、A05）
- `T02`：`backend-runtime-event-adapters`（依赖 `T01`；Codex / ACP / Claude 四大运行时结构化归一化接入与 `bootstrap/dependencies.py` 接线及单测；覆盖 A02、A03、A05）
- `T03`：`web-activity-stream-state`（无前置，与 `T01` 并行；前端 WS 协议客户端、活动流归约状态机、Conflua MCP 双语摘要格式化、原始日志生成、抽屉 controller 与 Vitest 单测；覆盖 A01、A03、A04、A05）
- `T04`：`web-activity-drawer-ui`（依赖 `T03`；活动流抽屉组件拆分、清爽概览交互、Diff/Markdown/Plan/RawLog 渲染、老服务端 xterm 降级、样式与中英文 i18n；覆盖 A03、A04、A05）
- `T05`：`integration-and-verification`（依赖 `T02`、`T04`；全仓静态检查、单测构建与真实浏览器端到端验收；覆盖 A05）

## Questions and decisions / 未决问题与决定

已在频道 `0SHPE6MT4019G`（`seq: 2` → `seq: 3`）确认核心方向：
1. **总体方案**：采纳 **方案 B（结构化实时活动流抽屉）**（`seq: 3` 确认）。
2. **默认展开策略**：采纳 **清爽概览**（已完成思考与成功工具默认收起，进行中步骤与失败项及助手 Markdown 回复展开）（`seq: 3` 确认）。
3. **Conflua MCP 语义化摘要**：确认对 Conflua MCP 工具调用做专门的人话摘要降噪，其余通用工具结构化折叠（`seq: 3` 确认）。
4. **运行时覆盖范围**：一期一次性统一覆盖 **Codex / Antigravity / Grok / Claude** 全部 4 个运行时（`seq: 3` 确认）。
5. **边界裁剪与后续单列**：明确**不考虑重启后无历史回填**；将**抽屉内关键字搜索 + 快捷发消息**登记为频道独立后续任务，不纳入本次变更（`seq: 3` 确认）。
6. **默认约定（供审阅确认）**：
   - 成员树与详情页入口文案维持「查看终端」避免老用户认知断层，抽屉内默认展示「活动流」并提供一键切换「原始日志」；
   - 当连接未升级的旧版远端设备时，前端按 `ready.protocol` 自动降级回只读 `xterm.js` 画布保障跨版本兼容。

## Risks and review / 风险与审查记录

- **风险 1（高频增量流式渲染卡顿）**：单轮模型输出可能每秒触发数十次 `reasoning_delta` / `assistant_delta` / `step_output_delta`。缓解：后端对单步骤输出保持 `16 KiB` 上限、单会话事件缓冲保持 `512 KiB` 上限；前端对增量写入和 Markdown 重渲染按动画帧/轻量节流合并，且大块折叠内容在未展开时不渲染内部 DOM。
- **风险 2（四运行时协议细微差异与不完整片段）**：Claude `tool_use` 可能先经 `stream_event` 再经 `assistant` 到达，ACP `tool_call_update` 可能在无 `tool_call` 前置帧时到达，Codex 历史回填无实时 delta。缓解：各运行时归一化器按 `itemId`/`toolCallId` 去重补齐，前端归约器对孤立 `step_finished` / `assistant_completed` 自动兜底建项，确保乱序或截断后依然可稳定展示。
- **风险 3（并行交付期的全仓构建稳定性）**：`T01` 改造 `SessionTerminalHub` 时不能破坏尚未迁移的既有运行时 formatter，因此 `T01` 保留过渡兼容方法直至 `T02` 完成四运行时切换并清理；同理 `T03` 保持 `MemberTerminalDrawer.vue` 可编译，由 `T04` 完成 UI 切换。
- **用户确认与授权**：频道 `0SHPE6MT4019G` `seq: 1` 发起评估，`seq: 3` 确认方案 B、清爽概览、Conflua MCP 语义化摘要、四运行时统一覆盖及后续任务拆分，`seq: 5` 正式批准方案并授权按 Lead 拉起 `antigravity + gemini-4-neon (high)` 开发会话统筹实施与验收（未授权自动 `git commit`）。
