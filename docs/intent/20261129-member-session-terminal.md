# 意图：成员实时终端输出抽屉查看能力（真身长连接只读 ANSI 流）
最后修改时间: 2026-11-29 16:56:00

## 审查状态

Accepted（2026-11-29 频道 `seq: 17`、`seq: 18` 用户批准本方案并授权由架构统筹拉起开发与测试会话推进实施与验收；当前基线 `e061807`）。

## 背景与目标

### 背景

在 Conflua 协作聊天室中，当智能体成员处于忙碌状态且尚未主动调用 `message_publish` 向频道通报时，用户无法得知它正在执行什么操作。此前评估与本机实测表明：
- 依赖外部 `resume` 子进程（如 `agy --resume`、`claude --resume` 或非共享 daemon 场景下的 `codex resume`）**无法保证始终跟随 Conflua 托管中的真实活跃会话响应**，且引入跨平台 PTY / ConPTY 进程树管理的高复杂度与残留风险；
- 实际上，Conflua 后端对两个运行时都已经建立了常驻长连接（Codex 的 `PersistentProxyRpc` 共享 daemon 订阅连接、Antigravity 的 `ManagedAcpSession` stdio 连接），思考、命令/工具调用与输出、文件改动、计划及助手回复等过程流**已经在实时到达服务端**，目前只是被忽略丢弃。

因此，聚焦“纯查看（只读透视 + 顶栏一键打断）”需求后，采用 **“直连真身长连接 → 后端统一格式化为 ANSI 字节流 → 前端极简只读 `xterm.js` 抽屉”** 方案：无需复刻一套卡片式 UI，零 PTY / 子进程风险，**100% 永远跟随真实活跃会话不脱节**，且一次同时覆盖 Codex、Antigravity 及未来所有 ACP 运行时。

### 目标

1. **成员级快捷入口 + 极简只读 `xterm.js` 终端抽屉**：为所有已绑定会话的 Agent 成员（同时支持 Codex 与 Antigravity）在左侧成员树与右侧成员详情页提供「查看终端」入口，点击滑出宽抽屉，以纯 CLI 实时输出流形式查看智能体正在做什么；支持随时打开、切换成员、选中复制、清屏、全屏、忙碌态一键打断与 `Esc` 顺滑关闭。
2. **直连真身长连接，100% 实时跟随、零进程副作用**：
   - **Codex 成员**：直接消费 `PersistentProxyRpc` 已收到的实时通知（`turn/*`、`item/started`、`item/completed`、`item/reasoning/*`、`item/commandExecution/outputDelta`、`item/fileChange/*`、`item/mcpToolCall/progress`、`item/agentMessage/delta`、`turn/plan/updated`、`error`）并格式化为 ANSI 字节流写入进程内有界环形缓冲；首次打开且缓冲为空时，轻量拉取最近 3 轮历史（`thread/turns/list(limit=3, itemsView="full")`）无缝回填；
   - **Antigravity / ACP 成员**：直接消费 `ManagedAcpSession` 的 `submit_prompt`、`session/update`（`agent_thought_chunk`、`tool_call`、`tool_call_update`、`plan`、`agent_message_chunk`）与 `prompt_finished`，经 ANSI 格式化写入同一个进程内有界环形缓冲；
   - **零副作用、零额外子进程**：开关抽屉仅注册/注销内存订阅者，不启停任何 PTY 或 CLI 子进程，绝不干扰底层智能体会话执行。
3. **保留未来平滑演进空间**：本方案定位纯只读查看；未来如需在抽屉内增加快捷干预输入，只需在抽屉底部叠加一行输入框直连现有投递/steering 接口，无需推翻现有底座。

## 非目标

- 不提供抽屉内键盘输入或直接发消息干预（发消息干预仍走聊天室 `@成员`，抽屉顶栏提供快捷「打断」）。
- 不启动任何 `codex resume` / `agy --resume` 子进程，不引入 ConPTY / POSIX `pty` / `ttyd` / `iframe`。
- 不复刻一套基于结构化 JSON 卡片/折叠面板的自定义 TUI UI（前端只维护单一只读 `xterm.js` 终端画布）。
- 不将高频流式输出写入 SQLite 数据库或现有 `room_events` 房间事件流（全程进程内有界内存缓冲 + 旁路 WebSocket 推送）。
- 首期不提供 CLI（`conflua member terminal`）或 MCP 读取终端输出接口，聚焦 Web 端成员查看能力。

## 场景

1. **忙碌成员实时透视（Codex）**：某 Codex 成员正在执行耗时测试、命令或代码修改且未在聊天室发消息；用户点击成员树或详情页的「查看终端」，抽屉滑出，立即看到最近历史与正在实时滚动的思考摘要、命令与 stdout、文件改动、MCP 工具进度及助手输出；看到跑偏时可直接点顶栏「打断」。
2. **忙碌成员实时透视（Antigravity / ACP）**：某 Antigravity 成员正在执行 ACP 轮次；用户打开同一个终端抽屉，立即回放该会话自托管接入以来的缓冲输出，并实时流式看到思考、工具调用状态/结果、计划与助手文本。
3. **刚新建尚未开始首轮的空会话**：用户刚创建 Codex 或 Antigravity 成员尚未发消息时打开抽屉，正常连上并展示轻提示「已接入实时输出，等待智能体新活动…」；发送首条消息后立即开始实时滚动输出，无需报错或手动重连。
4. **随时打开与关闭、零副作用**：用户看完后按 `Esc` 或点关闭（或切换成员、切换频道、关闭标签页），后端立即注销内存订阅者，底层 Codex 共享 daemon 会话与 Antigravity 托管进程继续正常运行，零额外进程残留。
5. **长日志背压与边界保护**：当智能体执行海量构建/测试日志输出时，后端单条命令输出截断 + 每会话 512 KiB 环形缓冲 + 慢订阅者丢旧帧保新帧，前端 `xterm.js` 串行写队列 + 4 MiB 背压保护，既不阻塞 RPC 读线程也不卡死浏览器。
6. **异常与边界态**：成员未绑定会话、人类成员、成员已删除/解绑、并发连接超限或连接意外断开时，抽屉给出清晰提示与重试入口（成员删除/解绑或切换频道时自动安全关闭）。

## 验收标准

- A01：**统一内存终端流 Hub 与双运行时 ANSI 格式化接入**：
  - 提供线程安全、非阻塞的进程内 `SessionTerminalHub`（单会话 512 KiB 有界环形缓冲、全局 64 会话 LRU、单锁原子完成“快照读取 + 订阅注册”保证不重不漏、慢订阅者有界队列丢旧帧绝不阻塞 RPC 读线程、`close_all()` 统一唤醒关闭）；
  - `CodexAnsiFormatter` 接入 `PersistentProxyRpc` 通知回调覆盖核心执行事件，并支持空缓冲时通过 `thread/turns/list(limit=3, itemsView="full")` 轻量回填最近轮次（不拉起已归档会话）；
  - `AcpAnsiFormatter` 接入 `ManagedAcpSession` 回调覆盖 `prompt_submitted`、`session/update` 核心事件与 `prompt_finished`；
  - `SessionTerminalService` 完成成员/会话校验、并发上限控制（默认 16）与 `close_all()` 清理。
- A02：**极简只读 WebSocket 终端流路由与 HTTP/lifespan 装配**：
  - 提供 `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream`，复用 `IndependentRoomIdDependency` 解析房间，异常时先 `accept()` 发结构化 `error` 帧再按约定 close code 关闭；
  - 正常连接下发送 `ready` JSON 帧、初始缓冲快照 Binary Frame 与持续实时 ANSI 增量 Binary Frame，支持可选 `ping`/`pong`，天然只读（忽略/拒绝客户端输入）；
  - 在 `bootstrap/http.py` 完成双运行时回调挂载与 `lifespan` 停机 `close_all()` 清理。
- A03：**前端极简只读 `xterm.js` 侧滑抽屉与全运行时成员入口**：
  - 基于 `@xterm/xterm` 与 `@xterm/addon-fit` 实现 `memberTerminal.ts` 与 `MemberTerminalDrawer.vue`：只读画布（`disableStdin: true`、隐藏光标、高对比度深色 16 色配色、`FitAddon` + `ResizeObserver` 自适应宽度、串行写队列 + 4 MiB 背压、`connectionGeneration` 竞态隔离）、顶栏状态与动作（忙碌态一键打断、清屏、重连、全屏、关闭）、空态等待提示及 `Esc` 顺滑关闭；
  - 左侧成员树（`MemberPanel.vue`）与右侧成员详情页（`MessageDetails.vue`）对**所有已绑定会话的 Agent 成员（Codex + Antigravity）**开放「查看终端」入口，`RoomPage.vue` 联动切频道/切房间/成员删除解绑自动关闭；完成全部中英双语 i18n。
- A04：**全仓工程质量门禁与真实双运行时端到端验收**：
  - 后端 `mypy`/`ruff check`/`ruff format`/`pytest`（单元 + 集成）与前端 `vue-tsc`/`eslint`/`prettier`/`vitest`/`build` 全绿；
  - 隔离环境下真实浏览器验证 **Codex**（含历史回填与忙碌实时流）与 **Antigravity**（忙碌实时流）抽屉查看、顶栏打断与随时开关零副作用，产出 `docs/verification/20261129-member-session-terminal.md`。

## 工作量与拆分

### 工作量与复杂度评估

- **工作量**：小到中等（移除 PTY/ConPTY 与交互输入协议后，总体体量与风险降至原方案约 1/3，且一期同时覆盖双运行时）。
- **技术风险**：极低。无操作系统底层 API、无第三方原生二进制依赖、无子进程清理风险，全部数据源均已在本机协议与源码中完整验证。
- **排期基线说明**：前置任务已全部合入基线 `e061807`（工作区干净，仅含本地 `.env.dev` 未提交改动），可直接基于 `e061807` 开展实施。

### 候选子任务拆分（不登记分配）

| 候选 ID | 主要结果与范围 | 初始依赖 | 验收归属 |
| --- | --- | --- | --- |
| T01 | 统一内存流 `SessionTerminalHub`、`CodexAnsiFormatter`（接 `PersistentProxyRpc` + 最近轮次轻量回填）、`AcpAnsiFormatter`（接 `ManagedAcpSession`）、`SessionTerminalService` 及后端单测 | 无 | A01 |
| T02 | 只读 `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream` 路由、`bootstrap/http.py` 回调装配与 `lifespan` 回收及 WS 单测 | T01 | A02 |
| T03 | 安装 `@xterm/xterm` + `@xterm/addon-fit`、`memberTerminal.ts`、`MemberTerminalDrawer.vue`、`AppIcon.vue`、精简双语 i18n，以及 `MemberPanel.vue` / `MessageDetails.vue` / `RoomPage.vue` 入口联动与前端单测 | 无（与 T01–T02 并行） | A03 |
| T04 | 全仓前后端门禁回归、真实 Codex + Antigravity 双运行时端到端实测并产出验收记录 | T02、T03 | A04 |

## 问题与决策

### 已确认决策

1. **采用“纯查看 · 真身长连接 ANSI 流 + 只读 `xterm.js` 抽屉”路线（频道 `seq: 13`、`seq: 15`、`seq: 17`）**：放弃 `resume` 子进程与跨平台 PTY，彻底避免非 daemon 运行时或边界场景下“不跟随真实响应”的问题，并把复杂度大幅收口为 4 个小任务一次性覆盖 Codex 与 Antigravity。
2. **保持非卡片 UI 原则（频道 `seq: 4`）**：前端仅维护单一轻量 `xterm.js` 终端画布，提供类 CLI 实时输出阅读与复制体验，不复刻结构化卡片 UI。

### 待确认问题

- 无未决意图问题；待用户审阅精简后的意图、总计划与 `T01`–`T04` 并确认转 `Accepted` 及开工基线与执行安排。

## 风险 / 假设

- **风险 1（高频 delta 或大构建命令日志冲击内存与读线程）**：缓解——单条命令/工具输出截断（Codex 命令/文件 delta 上限 16 KiB/item，ACP 工具结果上限 4 KiB）、每会话 512 KiB 环形缓冲、写回调全部非阻塞且用 `suppress(Exception)` 保护，绝不影响 RPC 读线程；前端串行 `writeQueue` 上限 4 MiB。
- **风险 2（Codex 历史回填与实时通知交错重复）**：缓解——仅当该 `session_id` 缓冲为空时执行 `thread/turns/list(limit=3)`，并用 `seed_if_empty` 在输出锁内原子写入；若回填期间已有实时事件到达则以实时流为准不覆盖。
- **风险 3（Antigravity 服务重启后打开尚未产生新活动的既有会话）**：此时托管进程尚未重新运行新轮次，缓冲为空，抽屉友好显示「已接入实时输出，等待智能体新活动…」，新消息投递后即时流式呈现。

## 用户审查记录

- 2026-11-29（频道 `seq: 1`、`seq: 3`、`seq: 4`）：明确成员入口 + 抽屉展示终端输出，不复刻卡片 UI。
- 2026-11-29（频道 `seq: 6`、`seq: 8`、`seq: 10`）：参考 `term-bridge` / `term-bridge-py` 并评估任务粒度。
- 2026-11-29（频道 `seq: 13`、`seq: 15`、`seq: 17`、`seq: 18`）：用户确认聚焦“纯查看”并采纳“直连真身长连接 → 统一 ANSI 流 → 极简只读 `xterm.js` 抽屉（4 任务覆盖双运行时）”方案，正式授权拉起 1 个 Antigravity + 2 个 Codex 开发与 1 个 Codex 测试会话由架构统筹实施与验收；本意图正式转为 `Accepted`。
