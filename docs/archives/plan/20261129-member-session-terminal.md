# 计划：成员实时终端输出抽屉查看能力（真身长连接只读 ANSI 流）
最后修改时间: 2026-11-29 20:46:07

## 审查状态

Accepted（2026-11-29 频道 `seq: 17`、`seq: 18` 用户批准并授权推进实施与验收；基于基线 `e061807` 正式派发第一波并行任务 `T01` 给 `开发1`、`T03` 给 `开发3`）。

## 意图依据

- 意图文档：[docs/intent/20261129-member-session-terminal.md](../intent/20261129-member-session-terminal.md)（Accepted）
- 核心验收：`A01`–`A04`
  - 统一内存终端流 Hub + Codex（`PersistentProxyRpc` 通知 & 最近 3 轮轻量回填）与 Antigravity / ACP（`ManagedAcpSession` 实时事件）双运行时 ANSI 格式化接入；
  - 极简只读 WebSocket 终端流端点与 `bootstrap/http.py` 装配及 `lifespan` 停机清理；
  - 前端单一只读 `xterm.js` 侧滑抽屉 + 全运行时 Agent 成员入口（成员树 & 详情页）与双语 i18n；
  - 全仓前后端门禁与真实 Codex + Antigravity 双运行时端到端验证。

## 技术设计与决策

### 1. 架构总览（零 PTY、零子进程、双运行时统一管道）

```
Codex 共享 daemon ──(PersistentProxyRpc 通知)──▶ CodexAnsiFormatter ──┐
                                                                      ├──▶ SessionTerminalHub (512 KiB/session 环形缓冲 + 非阻塞广播)
Antigravity ACP   ──(ManagedAcpSession 回调)───▶ AcpAnsiFormatter   ──┘          │
                                                                                 ▼
                                                      WS /api/channel/{ch}/member/{m}/terminal/stream
                                                                                 │ (Binary ANSI 字节流 + 极简 JSON 控制帧)
                                                                                 ▼
                                                             MemberTerminalDrawer.vue (只读 xterm.js)
```

- **绝对实时跟随**：直接消费 Conflua 已经连着的真身通道，无需 `resume` 子进程，永不分叉，刚建好的空会话也可即时接入。
- **保留的 `term-bridge` / `term-bridge-py` 精华**：
  - 后端单锁原子完成“缓冲快照 + 订阅注册”（保证快照与增量严格无缝衔接，参考 `term-bridge` `outputMu`）；
  - 前端只读模式配置（`disableStdin: true`、`cursorBlink: false`、`cursorInactiveStyle: "none"`、写入后隐藏光标 `\x1b[?25l`）、串行 `writeQueue` + `4 MiB` 背压上限、`connectionGeneration` 竞态隔离、高对比度深色 16 色 ANSI 调色板（参考 `ttyd.py`）。

### 2. 统一内存流 `SessionTerminalHub` 与 ANSI 格式化器（A01，`T01`）

- **应用层 DTO / Errors / Ports / Service**：
  - `src/conflua/application/dto/terminal.py`：`OpenedMemberTerminal(session_id: str, runtime: AgentRuntime, subscription: TerminalSubscription)`；
  - `src/conflua/application/errors/terminal.py`：`MemberTerminalUnsupportedError`（`member_terminal_unsupported`）、`TerminalCapacityExceededError`（`terminal_limit_reached`）、`TerminalUnavailableError`（`terminal_unavailable`）；
  - `src/conflua/application/terminal/ports.py`：`TerminalSubscription(Protocol)`（`initial_bytes: bytes`、`get(timeout: float | None = None) -> bytes | None`、`close() -> None`）与 `TerminalStreamPrepare(Protocol)`（可选打开前钩子，供 Codex 执行“确保订阅 + 空缓冲时回填最近 3 轮”）；
  - `src/conflua/application/terminal/service.py`：`SessionTerminalService` 校验成员存在性、未删除、`kind == "agent"`、非空 `session_id` 及全局并发订阅上限（默认 `16`）；短读事务查出 `(session_id, runtime)` 后，在事务外调用对应 runtime 的可选 `prepare(session_id)`，再从 `SessionTerminalHub` 原子订阅并返回；支持 `close_all()` 停机统一关闭。
- **`SessionTerminalHub`（`src/conflua/infrastructure/terminal/hub.py`）**：
  - 常量：`MAX_SESSION_BYTES = 512 * 1024`（512 KiB/会话）、`MAX_SESSIONS = 64`（LRU 淘汰）、`SUBSCRIBER_QUEUE_SIZE = 256`；
  - `append(session_id: str, data: bytes) -> None`：在 `_lock` 内追加至环形缓冲（超 512 KiB 从头部弹出旧 chunk）并标记 `has_live_data = True`，对所有订阅者队列 `put_nowait(data)`（队列满时 `get_nowait()` 丢弃最旧帧再放入最新帧，**绝不阻塞**）；
  - `seed_if_empty(session_id: str, data: bytes) -> bool`：在 `_lock` 内仅当该会话尚无缓冲且 `not has_live_data` 时写入历史回填快照（若已有实时数据则跳过，杜绝回填覆盖实时流）；
  - `has_buffer(session_id: str) -> bool`：供 Codex 回填前快速判断避免多余 RPC；
  - `subscribe(session_id: str) -> TerminalSubscription`：在 `_lock` 内原子拼接当前 `initial_bytes = b"".join(chunks)` 并登记新订阅队列，返回 `TerminalSubscription`；`close()` 幂等注销并投递 `None` 哨兵；
  - `close_all() -> None`：向全部活跃订阅者投递 `None` 哨兵并清空订阅表。
- **ANSI 文本归一化共用工具（`src/conflua/infrastructure/terminal/ansi.py`）**：
  - `normalize_crlf(text: str) -> str`：将所有裸 `\n`（前非 `\r`）规范为 `\r\n`，确保 `xterm.js` 行首对齐；
  - `truncate_text(text: str, limit: int) -> str`：按字符/字节截断并追加暗灰省略标记；
  - 统一 ANSI 样式常量（青色用户输入、暗灰斜体思考、黄色工具/命令标题、绿色成功 `✓`、红色失败 `✗`、暗灰分隔线）。
- **Codex 实时格式化与轻量回填（`src/conflua/infrastructure/codex/terminal.py`）**：
  - 在 `PersistentProxyRpc`（`infrastructure/codex/rpc.py`）新增可选 `on_notification: Callable[[str, dict[str, Any]], None] | None = None`（零破坏保留 `on_activity_change`），并在 `CodexDriver` 中提供 `set_notification_callback(...)` 在创建与重连持久连接时透传；
  - `CodexAnsiFormatter`（按 `threadId` 维护轻状态机，跟踪当前段落类型、每 `itemId` 已输出 delta 字节数上限 `16 KiB` 及是否收到过 delta）：
    - `turn/started` → 暗灰分隔线；
    - `turn/completed` → 状态收尾行（失败时红色附 `error.message`）；
    - `turn/plan/updated` → 勾选步骤列表；
    - `item/started` → `userMessage`（青色 `› ` 首行摘要）、`reasoning`（暗灰 `Thinking:`）、`commandExecution`（黄色粗体 `$ <command>`）、`fileChange`（洋红 `✎ file change`）、`mcpToolCall`（黄色 `● mcp <server>.<tool>`）、`dynamicToolCall`/`collabAgentToolCall`/`webSearch`（黄色 `● <label>`）；
    - 实时 delta：`item/reasoning/{summaryTextDelta,textDelta}`（暗灰斜体）、`item/commandExecution/outputDelta` & `item/fileChange/outputDelta`（单 item 累计超 `16 KiB` 后截断并提示）、`item/mcpToolCall/progress`（暗灰行）、`item/plan/delta` & `item/agentMessage/delta`（高对比前景流式）；
    - `item/completed` → `commandExecution`（`✓` / `✗ exit <code>` + 耗时）、`fileChange`（列出变更文件 path 与 kind）、`mcpToolCall`（`✓` / `✗` + 简要错误）、`agentMessage`（未流式过时补输出 `text` + 换行）；
    - `error` → 红色错误提示（附 `willRetry`）。
  - `prepare_codex_session(session_id: str)`：
    - 若 `hub.has_buffer(session_id)` 为 True，直接确保已订阅后返回（零多余 RPC）；
    - 否则调用 `CodexDriver.ensure_stream_ready(session_id, backfill_turns=3)`：确保已加载线程已通过 `thread/resume(excludeTurns=True)` 订阅（不强行拉起已归档会话），调用 `thread/turns/list(limit=3, sortDirection="desc", itemsView="full")` 取得最近至多 3 轮，按时间正序经 `CodexAnsiFormatter.format_turns(turns)` 格式化并 `hub.seed_if_empty(session_id, data)`；RPC 失败时记录 warning 不阻断实时订阅。
- **Antigravity / ACP 实时格式化（`src/conflua/infrastructure/acp/terminal.py`）**：
  - 在 `ManagedAcpSession`（`infrastructure/acp/session.py`）新增可选 `on_terminal_event: Callable[[str, str, dict[str, Any]], None] | None = None`，于 `submit_prompt`、`session/update` 通知与 `_finish` 中以 `suppress(Exception)` 非阻塞触发；`AcpRuntimeAdapter` 提供 `set_terminal_event_callback(...)` 透传至所有活跃与新建 worker；
  - `AcpAnsiFormatter`（按 `session_id` 维护轻段落状态机）：
    - `prompt_submitted` → 分隔线 + 青色 `› ` 首行摘要；
    - `agent_thought_chunk` → 暗灰斜体流式思考；
    - `tool_call` → 黄色粗体 `● <title>`；
    - `tool_call_update` → `completed` 绿色 `✓` / `failed` 红色 `✗` + 简要结果（超 `4 KiB` 截断）；
    - `plan` → 勾选步骤列表；
    - `agent_message_chunk` → 高对比前景流式输出；
    - `prompt_finished` → 暗灰轮次结束状态行（`completed` / `cancelled` / `error`）。

### 3. 冻结的极简只读 WebSocket 契约（A02，`T02`）

- **端点**：`WS /api/channel/{channel_id}/member/{member_id}/terminal/stream`（无多余查询参数）
  - 使用 `IndependentRoomIdDependency` 解析 `room_id`；
  - 校验失败（`RoomNotFoundError` / `MemberTerminalUnsupportedError` / `TerminalCapacityExceededError` / `TerminalUnavailableError`）：先 `accept()` 发 `{"type": "error", "code": "...", "message": "..."}` 再按 close code（`4404` / `4400` / `4429` / `4503`）关闭。
- **帧格式**：
  - **Server → Client**：
    - Text JSON：`{"type": "ready", "runtime": "codex" | "antigravity", "sessionId": "...", "hasHistory": true | false}`
    - Binary Frame (`bytes`)：若 `initial_bytes` 非空立即发首帧快照，随后持续推送实时 ANSI 字节流
    - Text JSON：`{"type": "error", "code": "...", "message": "..."}`、`{"type": "pong", "nonce": "..."}`
  - **Client → Server**：
    - 仅响应 Text JSON `{"type": "ping", "nonce": "..."}` → `{"type": "pong", "nonce": "..."}`；忽略任何其他输入（天然只读）。
- **生命周期**：
  - `bootstrap/http.py` 构造共享 `SessionTerminalHub` 与 `SessionTerminalService`，向 `codex_driver.set_notification_callback(...)` 和 `antigravity_adapter.set_terminal_event_callback(...)` 挂载格式化推送器；
  - `lifespan` `finally` 顺序：`presence_runner.close()` → `delivery_runner.close()` → `terminal_service.close_all()` → `runtime_router.close()` → `database.close()`。

### 4. 前端极简只读 `xterm.js` 抽屉与全运行时成员入口（A03，`T03`）

- **前端依赖**：仅在 `web/package.json` 新增 `@xterm/xterm`（`^6.0.0`）与 `@xterm/addon-fit`（`^0.11.0`），引入 `@xterm/xterm/css/xterm.css`。
- **WS 客户端（`web/src/services/memberTerminal.ts`）**：
  - 使用 `roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/terminal/stream`)` 构造 `ws://` / `wss://` URL，`binaryType = "arraybuffer"`；
  - 内置递增 `connectionGeneration` 严格隔离旧连接迟到回调；分发 `onOutput(bytes: Uint8Array)`、`onReady(info)`、`onError(code, message)`、`onClose()`；`close()` 幂等清理。
- **只读终端抽屉（`web/src/domains/room/MemberTerminalDrawer.vue` + `member-terminal.css`）**：
  - 基于 `reka-ui` `DialogRoot / DialogPortal / DialogOverlay / DialogContent` 右侧滑出：默认 `width: min(880px, 85vw)`，全屏 `100vw`，移动端（`<= 720px`）自动 `100vw`；**`Esc` 键直接顺滑关闭抽屉**；
  - 顶栏：`MemberIdentity` + 实时状态标签（`sidebar.${member.presence}`）+ 动作按钮组（按序排列）：
    - 「发送消息」（`AppIcon name="chat"`，置于首位；点击后关闭终端抽屉并跳过默认回焦，自动在聊天室消息栏勾选该成员并聚焦输入框，避免在抽屉内重复绘制文本框）
    - 忙碌态快捷「打断」（仅 `member.presence === "busy"`，采用 `AppIcon name="stop"` 极简警告红图标按钮，复用现有 `interruptMember`）
    - 「清屏」（`terminal.clear()` + 重新写入 `\x1b[?25l`）
    - 「全屏 / 还原」
    - 「关闭」（移除顶栏常驻「重新连接」图标，仅在画布断连/报错提示条内保留「重新连接」按钮，避免与底层会话恢复心智混淆）
  - 主题搭配（方案修订 `2`，`seq: 42` 用户拍板采用方案 A）：
    - **抽屉外壳全面复用 Conflua 主题变量**：顶栏（`--card`）、主画布容器（`--background`）、文字（`--foreground` / `--muted-foreground`）、边框（`--border`）、悬停底（`--muted`）、打断与错误语义（`--destructive`）、状态/提示弹层（`--popover`）均随 `:root` / `.dark` 自动切换；
    - **只读 `xterm.js` 画布提供明/暗双套高对比度 16 色 ANSI 调色板**（浅色底 `#f5f7fa` 对齐 `--background: hsl(216 33% 97%)`，配深石板正文 `#0f172a` 与深青/深琥珀/深翠绿/深紫红/深红/柔和灰思考；深色底 `#0f1115` 对齐 `.dark --background: hsl(220 18% 7%)`，配高对比亮色 16 色），并监听 `document.documentElement` 的 `data-theme`/`class` 变化实时更新 `terminal.options.theme`，无需重连且保留已渲染内容；
  - 只读 `xterm.js` 画布核心参数：
    - 配置 `disableStdin: true`、`cursorBlink: false`、`cursorInactiveStyle: "none"`、`scrollback: 5000`、`fontSize: 13`、`fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace"`；
    - 串行 `writeQueue` + `terminal.write(chunk, cb)` 逐块排空（累计待写超 `4 MiB` 安全丢弃防卡死），每次队列排空后追加 `\x1b[?25l` 确保光标隐藏；
    - 绑定 `FitAddon` + `ResizeObserver`（80ms 防抖）+ `document.fonts.ready` 二次 `fit()`（纯客户端自适应换行，无需向后端发 `resize`）；
    - 状态提示：连接中显示柔和加载提示；收到 `ready` 且尚未收到任何字节时显示轻提示 `terminal.waiting`（首块字节到达即隐藏）；断开或报错时显示具体错误与「重新连接」按钮；
    - 切换 `member.id`/`member.sessionId` 时清理旧连接、清空队列、`terminal.reset()` 并重新建连；打开抽屉时通过 `@open-auto-focus` 聚焦抽屉自身避免误触成员 tooltip；关闭或卸载彻底释放 Socket、`ResizeObserver`、`MutationObserver` 与 `Terminal`。
- **全运行时成员入口集成**：
  - `MemberPanel.vue`：所有 `kind === "agent" && !deletedAt && Boolean(sessionId)` 的成员行操作区增加紧凑「查看终端」图标按钮（`AppIcon name="terminal"`，`@click.stop="$emit('openTerminal', item.value.member)"`），不破坏点击筛选与拖拽排序；
  - `MessageDetails.vue`：成员详情在推理强度下方单独显示「终端」一行，点击该行的「查看」按钮打开抽屉（对上述同一条件显示）；
  - `RoomPage.vue`：维护 `terminalMemberId`，切换房间/频道或目标成员被删除/解绑时自动关闭抽屉，移动端从左侧导航点击「查看终端」顺带关闭导航抽屉，透传 `interruptMember`。
- **双语终端文案（`web/src/i18n/{zh-CN,en}.ts`）**：
  - `terminal.label`：「终端」 / 「Terminal」
  - `terminal.view`：「查看」 / 「View」
  - `terminal.open`：「查看终端」 / 「View terminal」
  - `terminal.openMember`：「查看 {name} 的实时输出」 / 「View live output for {name}」
  - `terminal.message`：「发送消息」 / 「Send message」
  - `terminal.title`：「{name} · 实时输出」 / 「{name} · Live output」
  - `terminal.connecting`：「正在连接实时输出…」 / 「Connecting to live output…」
  - `terminal.waiting`：「已接入实时输出，等待智能体新活动…」 / 「Connected to live output. Waiting for agent activity…」
  - `terminal.clear`：「清屏」 / 「Clear」
  - `terminal.reconnect`：「重新连接」 / 「Reconnect」
  - `terminal.expand`：「全屏显示」 / 「Expand full screen」
  - `terminal.restore`：「退出全屏」 / 「Exit full screen」
  - `terminal.close`：「关闭终端（不影响智能体会话运行）」 / 「Close terminal (agent session keeps running)」
  - `terminal.errors.member_not_found`：「成员不存在或已被移除。」 / 「Member not found or already removed.」
  - `terminal.errors.member_terminal_unsupported`：「该成员未绑定可查看的智能体会话。」 / 「This member has no bound agent session to view.」
  - `terminal.errors.terminal_limit_reached`：「当前打开的终端数量已达上限，请先关闭其他终端后重试。」 / 「Maximum concurrent terminals reached. Close another terminal and try again.」
  - `terminal.errors.terminal_unavailable`：「无法接入该会话的实时输出，请稍后重试。」 / 「Unable to connect to live session output. Please retry.」
  - `terminal.errors.disconnected`：「实时输出连接已断开。」 / 「Live output connection closed.」

## 实施步骤

1. **T01（后端统一内存流 Hub、双运行时 ANSI 格式化接入与 `SessionTerminalService`，无前置）**：落地 `application/{dto,errors,terminal}/*`、`infrastructure/terminal/{hub,ansi}.py`、`infrastructure/codex/terminal.py`（+ `rpc.py`/`driver.py` 通知回调与轻量回填）、`infrastructure/acp/terminal.py`（+ `session.py`/`adapter.py` 回调）及后端单测（`A01`）。
2. **T02（只读 WS 终端流路由与 `bootstrap/http.py` 装配，依赖 `T01 accepted`）**：落地 `interfaces/http/terminal/*`、路由与 `bootstrap/http.py` 回调/停机清理装配及 WS 单元测试（`A02`）。
3. **T03（前端只读 `xterm.js` 抽屉、WS 客户端、成员入口与双语 i18n，无前置，与 T01–T02 并行）**：安装 `@xterm/xterm` + `@xterm/addon-fit`，落地 `memberTerminal.ts`、`MemberTerminalDrawer.vue`、`AppIcon.vue`、双语 i18n、`MemberPanel.vue`、`MessageDetails.vue`、`RoomPage.vue`、`room.css` 及前端单测（`A03`）。
4. **T04（全仓前后端门禁与真实 Codex + Antigravity 双运行时端到端验收，依赖 `T02`、`T03` accepted）**：执行全仓检查与真实双运行时端到端实测，产出 `docs/verification/20261129-member-session-terminal.md`（`A04`）。

## 修改范围与共享写入约束

各并行子任务物理文件严格零重叠：

- **T01 独占（后端流 Hub、双运行时格式化与核心服务）**：
  - 新增 `src/conflua/application/dto/terminal.py`
  - 新增 `src/conflua/application/errors/terminal.py`
  - 新增 `src/conflua/application/terminal/{__init__.py,ports.py,service.py}`
  - 新增 `src/conflua/infrastructure/terminal/{__init__.py,ansi.py,hub.py}`
  - 新增 `src/conflua/infrastructure/codex/terminal.py`
  - 新增 `src/conflua/infrastructure/acp/terminal.py`
  - 修改 `src/conflua/infrastructure/codex/rpc.py`、`src/conflua/infrastructure/codex/driver.py`（仅新增可选通知回调与 `ensure_stream_ready` 轻量回填方法）
  - 修改 `src/conflua/infrastructure/acp/session.py`、`src/conflua/infrastructure/acp/adapter.py`（仅新增可选 `on_terminal_event` 回调）
  - 新增 `tests/unit/infrastructure/terminal/test_hub.py`、`tests/unit/infrastructure/codex/test_terminal.py`、`tests/unit/infrastructure/acp/test_acp_terminal.py`、`tests/unit/application/test_terminal_service.py`
- **T02 独占（后端 WS 路由与装配，等待 T01 accepted）**：
  - 新增 `src/conflua/interfaces/http/terminal/{__init__.py,dependencies.py,routes.py}`
  - 修改 `src/conflua/interfaces/http/routes.py`、`src/conflua/interfaces/http/dto.py`
  - 修改 `src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`
  - 新增 `tests/unit/interfaces/test_member_terminal_ws.py`
- **T03 独占（纯前端只读抽屉、客户端、i18n 与成员入口，与 T01–T02 并行）**：
  - 修改 `web/package.json`、`web/pnpm-lock.yaml`
  - 修改 `web/src/components/AppIcon.vue`
  - 新增 `web/src/services/memberTerminal.ts`
  - 新增 `web/src/domains/room/MemberTerminalDrawer.vue`
  - 新增 `web/src/domains/room/member-terminal.css`
  - 修改 `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 修改 `web/src/domains/room/MemberPanel.vue`、`web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/room.css`
  - 新增/更新 `web/tests/services/memberTerminal.test.ts`、`web/tests/domains/room/MemberTerminalDrawer.test.ts` 及成员入口单测
- **T04 职责（测试验收，等待 T02、T03 accepted）**：
  - 只读验证、全仓门禁、真实双运行时端到端实测与产出 `docs/verification/20261129-member-session-terminal.md`。
- **工作区基线隔离约束**：
  - 当前工作基线为干净提交 `e061807`（仅本地 `.env.dev` 有未提交开发环境配置，所有执行者严禁修改或提交 `.env.dev`，禁止擅自执行 `git commit`/`git push`）。

## 子任务与协调

### 协调信息

- 方案修订：2（Accepted，2026-11-29 频道 `seq: 42` 用户拍板方案 A：终端抽屉外壳与 `xterm.js` 画布均跟随 Conflua 明暗主题并支持实时联动切换；并同步吸收 `seq: 35`、`seq: 38` 焦点与打断图标微调）。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：`架构`（`0SCED688400KC`，频道 `0SCED2HR4037M`）。
- 工作基线：`e061807`。
- 阶段授权：频道 `seq: 18` 用户授权架构统筹拉起 `开发1`（`0SCG72W9W00XD`，Codex `group/gpt-6.1`）、`开发2`（`0SCG73QC001AT`，Codex `group/gpt-6.1`）、`开发3`（`0SCG7650C00X0`，Antigravity `gemini-4-neon`）与 `测试`（`0SCG764P400V8`，Codex `group/gpt-6.1`）完成全部实现与验收；**严禁擅自执行 `git commit`/`git push`**。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [T01-live-ansi-hub-and-runtime-streams.md](../task/20261129-member-session-terminal/T01-live-ansi-hub-and-runtime-streams.md) | 无 | 统一内存流 `SessionTerminalHub`、`CodexAnsiFormatter`（接 `PersistentProxyRpc` + 最近 3 轮轻量回填）、`AcpAnsiFormatter`（接 `ManagedAcpSession`）、`SessionTerminalService` 与后端单测 | A01 |
| T02 | [T02-readonly-terminal-ws-and-wiring.md](../task/20261129-member-session-terminal/T02-readonly-terminal-ws-and-wiring.md) | T01 accepted | 只读 `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream` 路由、`bootstrap/http.py` 回调挂载与 `lifespan` 清理及 WS 单测 | A02 |
| T03 | [T03-web-readonly-xterm-drawer-and-entry.md](../task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md) | 无 | `@xterm/xterm` + `@xterm/addon-fit`、`memberTerminal.ts`、只读 `MemberTerminalDrawer.vue`、双语 i18n、成员树/详情页全运行时入口与 `RoomPage.vue` 联动及前端单测 | A03 |
| T04 | [T04-integration-and-verification.md](../task/20261129-member-session-terminal/T04-integration-and-verification.md) | T02、T03 accepted | 全仓前后端门禁回归、真实 Codex 与 Antigravity 双运行时端到端实测及验收报告 | A04 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发1（`0SCG72W9W00XD`） | `T01-20261129-dev1-01` | 基线 `e061807` + 工作区差异（指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`）；[T01](../task/20261129-member-session-terminal/T01-live-ansi-hub-and-runtime-streams.md) | 2026-11-29 17:19 架构复审通过：ACP 测试已更名为 `test_acp_terminal.py`，缺失/已删除成员错误码对齐 `RoomNotFoundError(code="member_not_found")`；独立复验 `mypy`（313 文件）、`ruff check/format`、17 项定向与默认全量 681 项 `pytest` 全绿 |
| T02 | accepted | 开发2（`0SCG73QC001AT`） | `T02-20261129-dev2-01` | 基线 `e061807` + 工作区差异（指纹 `3ecdb6d0069e6610cda78a8ffcf0370c28472ba6`）；[T02](../task/20261129-member-session-terminal/T02-readonly-terminal-ws-and-wiring.md) | 2026-11-29 17:31 架构审查通过：只读 WS 端点（`accept()` 后校验房间/频道返回 `4404`、`ready` + 快照 + 实时二进制帧、严格 ping/pong、断连退订与取消保护）与 `bootstrap/http.py` 共享 Hub/双运行时回调/停机顺序完全对齐契约且兼容 fake driver；独立复验 `mypy`（317 文件）、`ruff check/format`、13 项 WS 单测与 694 项全量单测全绿 |
| T03 | accepted | 开发3（`0SCG7650C00X0`） | `T03-20261129-dev3-02` | 基线 `e061807` + 工作区 `web/` 差异；[T03](../task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md) | 2026-11-29 17:52 架构复审修订 2（方案 A 主题联动）通过：`member-terminal.css` 全量复用 Conflua 语义变量、`memberTerminal.ts` 落地明/暗双套高对比度 16 色调色板（`#f5f7fa` / `#0f1115`）及 `MutationObserver` 无断连实时同步；独立复验 `vue-tsc`/`eslint`/`prettier`/45 文件 332 项 Vitest 与 `vite build` 全绿零告警 |
| T04 | accepted | 测试（`0SCG764P400V8`） | `T04-20261129-qa-01` | 基线 `e061807` + 修订 1 快照 `53850996e2e47e34a80acea0ebfc658d82f55fcc` + 修订 2 补验快照 `8215dc8557e9a3a38d929ba926aa8e81dad8f941`；[验证报告](../verification/20261129-member-session-terminal.md) | 2026-11-29 18:14 架构终审通过：后端静态门禁/694 单测/15 集成、前端全套门禁/332 Vitest/生产构建、隔离真实 Codex + Antigravity 双运行时 Playwright Chromium 实测与修订 2 方案 A 明暗主题联动实测全绿，临时会话/进程/端口/目录零残留 |

由主会话按协作契约更新执行状态；task 的方案 Accepted 不代表交付已接受。

### DAG 与集成

```mermaid
flowchart LR
    T01["T01 后端统一内存流Hub与双运行时ANSI格式化接入（开发1）"] --> T02["T02 只读WS终端流路由与HTTP/lifespan装配（开发2）"]
    T02 --> T04["T04 全仓门禁与真实双运行时端到端验收（测试）"]
    T03["T03 前端极简只读xterm抽屉与全运行时成员入口（开发3）"] --> T04
```

- 第一波：`T01`（`开发1`，纯后端流核心）与 `T03`（`开发3`，纯前端抽屉、i18n 与成员入口）物理文件零重叠，完全并行；
- 第二波：`T01 accepted` 后派发 `T02`（`开发2`，纯后端 WS 路由与装配）；
- 第三波：`T02` 与 `T03` 全部 `accepted` 后派发 `T04`（`测试`）执行全仓集成与真实 Codex + Antigravity 端到端验收。

### 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-29 14:17:00 | — | — | 架构 | 起草初版 Draft 方案。 |
| 2026-11-29 14:27:00 | — | — | 架构 | 审阅 `term-bridge` 与 `term-bridge-py` 补充网页终端与后端细节。 |
| 2026-11-29 14:53:00 | — | — | 架构 | 细化拆分评估。 |
| 2026-11-29 16:52:00 | — | — | 架构 | 依据 `seq: 13`、`seq: 15`、`seq: 17` 彻底放弃 `resume`/PTY，重构为“纯查看 · 真身长连接只读 ANSI 流 + 极简 `xterm.js` 抽屉”精简 4 任务方案（`T01`–`T04`，Draft）。 |
| 2026-11-29 16:56:00 | T01 | `T01-20261129-dev1-01` | 开发1（`0SCG72W9W00XD`） | 依据 `seq: 18` 授权，计划与 T01–T04 方案转 Accepted，正式派发第一波 T01（基线 `e061807`）。 |
| 2026-11-29 16:56:00 | T03 | `T03-20261129-dev3-01` | 开发3（`0SCG7650C00X0`） | 依据 `seq: 18` 授权，正式派发第一波并行 T03（基线 `e061807`，与 T01 文件零重叠）。 |
| 2026-11-29 17:15:00 | T03 | `T03-20261129-dev3-01` | 架构 | 审查并通过 T03 交付，状态置为 `accepted`。 |
| 2026-11-29 17:19:00 | T01 | `T01-20261129-dev1-01` | 架构 | 复审并通过 T01 返工交付（指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`），状态置为 `accepted`。 |
| 2026-11-29 17:19:00 | T02 | `T02-20261129-dev2-01` | 开发2（`0SCG73QC001AT`） | `T01` 验收放行，正式派发第二波 T02（基线 `e061807` + 已接受 T01）。 |
| 2026-11-29 17:31:00 | T02 | `T02-20261129-dev2-01` | 架构 | 审查并通过 T02 交付（指纹 `3ecdb6d0069e6610cda78a8ffcf0370c28472ba6`），状态置为 `accepted`。 |
| 2026-11-29 17:31:00 | T04 | `T04-20261129-qa-01` | 测试（`0SCG764P400V8`） | `T01`–`T03` 全部 `accepted`，正式派发第三波 T04 全仓门禁与真实双运行时端到端验收。 |
| 2026-11-29 17:42:00 | T03 | `T03-20261129-dev3-02` | 开发3（`0SCG7650C00X0`） | 依据用户 `seq: 42` 批准方案 A（终端外壳与画布双跟随主题），方案升至修订 2，派发前端主题联动增量调整。 |
| 2026-11-29 17:52:00 | T03 | `T03-20261129-dev3-02` | 架构 | 复审并通过 T03 修订 2（方案 A 主题联动）交付，45 文件 332 项 Vitest 与前端构建全绿，状态置为 `accepted`。 |
| 2026-11-29 18:14:00 | T04 | `T04-20261129-qa-01` | 架构 | 终审并通过 T04 全仓门禁、双运行时端到端验收与修订 2 主题补验，验证报告转 `Accepted`，`T04` 状态置为 `accepted`，全部任务收官。 |
| 2026-11-29 19:42:00 | T03 | 后续体验微调 | 架构 | 依据用户 `seq: 68`/`69`/`71`/`72`/`76` 确认，在终端抽屉顶栏首位新增「发送消息」图标（关闭抽屉并选人聚焦输入框），移除顶栏常驻「重新连接」图标（保留断连提示条重连入口），并同步更新总计划与 `T03` 文档。 |

## 检查与验证安排

- **T01**：`uv run --locked --no-sync mypy src tests migrations`、`ruff check .`、`ruff format --check .`、`pytest tests/unit/infrastructure/terminal/test_hub.py tests/unit/infrastructure/codex/test_terminal.py tests/unit/infrastructure/acp/test_acp_terminal.py tests/unit/application/test_terminal_service.py`。
- **T02**：同上静态门禁 + `pytest tests/unit/interfaces/test_member_terminal_ws.py`。
- **T03**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。
- **T04**：全仓后端门禁 + 全量单测与集成测试 + 前端门禁、Vitest 与 `pnpm run build` + 隔离真实 Codex & Antigravity 双运行时端到端演练。

## 风险与恢复

- **风险 1（高吞吐日志背压）**：后端单条命令/工具输出截断 + 512 KiB/会话环形缓冲 + 非阻塞订阅队列丢旧保新；前端串行 `writeQueue` 上限 4 MiB，绝不阻塞主事件循环或 RPC 读线程。
- **风险 2（Codex 历史回填 RPC 超时/失败）**：`prepare_codex_session` 仅在空缓冲时触发，异常捕获并记 warning，绝不阻断后续实时流订阅。
- **回滚安排**：不涉及数据库迁移、偏好文件或额外子进程，全部为增量只读旁路模块，可随时无损回滚。

## 用户审查记录

- 2026-11-29（频道 `seq: 15`、`seq: 17`、`seq: 18`）：用户确认“纯查看 · 真身长连接只读 ANSI 流 + 极简 `xterm.js` 抽屉”方案，并授权拉起 1 个 Antigravity + 2 个 Codex 开发与 1 个 Codex 测试会话由架构统筹实施与验收；本计划及 `T01`–`T04` 方案正式转为 `Accepted`，第一波派发 `T01`（`开发1`）与 `T03`（`开发3`）。
