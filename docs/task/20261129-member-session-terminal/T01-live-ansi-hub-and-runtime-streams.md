# Task / 子任务 T01：后端统一内存流 Hub 与双运行时 ANSI 格式化接入
最后修改时间: 2026-11-29 17:16:55

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-member-session-terminal.md](../../intent/20261129-member-session-terminal.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`；任务 ID：`T01`；方案修订：`1`。

## Goal and acceptance / 目标与验收

- 交付进程内统一内存流容器 `SessionTerminalHub`、ANSI 文本规范化工具、Codex 实时通知格式化与最近 3 轮轻量回填（`CodexAnsiFormatter`）、Antigravity / ACP 实时事件格式化（`AcpAnsiFormatter`）以及应用层 `SessionTerminalService`。
- 对应意图验收：`A01`。
- 完成条件：单锁快照与订阅无缝衔接、512 KiB 环形缓冲截断、慢订阅者丢旧帧非阻塞、Codex 通知与历史回填、ACP 实时事件渲染、并发上限与 `close_all()` 清理全部单测通过，后端静态门禁全绿。

## Scope and files / 范围与文件

- **独占新增/修改文件**：
  - 新增 `src/conflua/application/dto/terminal.py`
  - 新增 `src/conflua/application/errors/terminal.py`
  - 新增 `src/conflua/application/terminal/__init__.py`
  - 新增 `src/conflua/application/terminal/ports.py`
  - 新增 `src/conflua/application/terminal/service.py`
  - 新增 `src/conflua/infrastructure/terminal/__init__.py`
  - 新增 `src/conflua/infrastructure/terminal/ansi.py`
  - 新增 `src/conflua/infrastructure/terminal/hub.py`
  - 新增 `src/conflua/infrastructure/codex/terminal.py`
  - 新增 `src/conflua/infrastructure/acp/terminal.py`
  - 修改 `src/conflua/infrastructure/codex/rpc.py`、`src/conflua/infrastructure/codex/driver.py`（仅新增可选通知回调与 `ensure_stream_ready` 轻量回填方法，零破坏原接口）
  - 修改 `src/conflua/infrastructure/acp/session.py`、`src/conflua/infrastructure/acp/adapter.py`（仅新增可选 `on_terminal_event` 回调，零破坏原接口）
  - 新增单元测试：
    - `tests/unit/infrastructure/terminal/test_hub.py`
    - `tests/unit/infrastructure/codex/test_terminal.py`
    - `tests/unit/infrastructure/acp/test_acp_terminal.py`
    - `tests/unit/application/test_terminal_service.py`
- **非目标**：不修改 `interfaces/http/*`、`bootstrap/*`（T02 范围）或任何前端文件（T03 范围）；不实现任何 PTY / ConPTY 代码。

## Inputs / 输入

- 无上游任务前置依赖；数据结构与事件覆盖范围以总计划第 2 节为准。
- 复用现有模块：`PersistentProxyRpc`、`CodexDriver`、`ManagedAcpSession`、`AcpRuntimeAdapter`、`resolve_channel`。

## Technical decisions / 局部技术设计

1. **`SessionTerminalHub`（`infrastructure/terminal/hub.py`）**：
   - `MAX_SESSION_BYTES = 512 * 1024`、`MAX_SESSIONS = 64`（`OrderedDict` LRU 淘汰无活跃订阅者的最旧会话）、`SUBSCRIBER_QUEUE_SIZE = 256`；
   - `append(session_id, data: bytes)`：在单把 `_lock` 内追加到环形 `deque[bytes]` 并按 512 KiB 裁剪头部、标记 `has_live_data = True`；向全部订阅者队列 `put_nowait`（满则弹出最旧项再放入最新项，绝不阻塞）；
   - `seed_if_empty(session_id, data: bytes) -> bool`：仅当缓冲为空且 `not has_live_data` 时写入历史快照（防并发回填覆盖已到达的实时帧）；
   - `subscribe(session_id) -> TerminalSubscription`：在 `_lock` 内原子生成 `initial_bytes = b"".join(chunks)` 并注册订阅队列；`close()` 幂等注销并推 `None` 哨兵；`close_all()` 唤醒并清理全部活跃订阅者。
2. **ANSI 工具（`infrastructure/terminal/ansi.py`）**：
   - `normalize_crlf(text: str) -> str`：保证全部裸 `\n` 转为 `\r\n` 适配 `xterm.js`；
   - `truncate_text(text: str, max_chars: int) -> str`；统一 ANSI 样式辅助函数（青/暗灰斜体/黄粗体/绿/红/复位）。
3. **Codex 流接入（`infrastructure/codex/terminal.py` + `rpc.py` + `driver.py`）**：
   - `PersistentProxyRpc` 增加可选 `on_notification: Callable[[str, dict[str, Any]], None] | None = None`，`_handle_incoming_message` 在不带 `id` 的通知上用 `suppress(Exception)` 调用；`CodexDriver` 提供 `set_notification_callback(...)` 并在持久连接建立/重建时透传；
   - `CodexAnsiFormatter`：覆盖 `turn/started`、`turn/completed`、`turn/plan/updated`、`item/started`（`userMessage`/`reasoning`/`commandExecution`/`fileChange`/`mcpToolCall`/`dynamicToolCall`/`collabAgentToolCall`/`webSearch`/`agentMessage`）、实时 delta（`item/reasoning/{summaryTextDelta,textDelta}`、`item/commandExecution/outputDelta`、`item/fileChange/outputDelta`、`item/mcpToolCall/progress`、`item/plan/delta`、`item/agentMessage/delta`，其中单 item 的命令/文件 delta 上限 `16 KiB` 超出截断）、`item/completed` 与 `error`；另提供 `format_turns(turns)` 供历史回填复用；
   - `CodexDriver.ensure_stream_ready(session_id: str, *, backfill_turns: int = 3) -> list[dict[str, Any]]`：调用 `_read_thread_summary` + `_ensure_subscribed(..., resume_unloaded=False)`（不强行拉起已归档会话），当 `backfill_turns > 0` 时调用 `thread/turns/list(limit=backfill_turns, sortDirection="desc", itemsView="full")` 返回按时间正序排列的 turns 列表；
   - `CodexTerminalBridge`：作为通知回调写进 `hub.append(thread_id, ...)`，并提供 `prepare(session_id)` 在 `not hub.has_buffer(session_id)` 时拉取回填并 `hub.seed_if_empty(...)`（异常仅记录 warning，不阻断订阅）。
4. **Antigravity / ACP 流接入（`infrastructure/acp/terminal.py` + `session.py` + `adapter.py`）**：
   - `ManagedAcpSession` 增加可选 `on_terminal_event: Callable[[str, str, dict[str, Any]], None] | None = None`，在 `submit_prompt`（`"prompt_submitted"`）、`_on_notification`（`"session_update"`）与 `_finish`（`"prompt_finished"`）中以 `suppress(Exception)` 触发；`AcpRuntimeAdapter` 提供 `set_terminal_event_callback(...)` 透传至现有及后续 worker；
   - `AcpAnsiFormatter`：覆盖 `prompt_submitted`、`agent_thought_chunk`、`tool_call`、`tool_call_update`（单条结果超 `4 KiB` 截断）、`plan`、`agent_message_chunk`、`prompt_finished`，输出通过 `hub.append(session_id, ...)` 写入同一 Hub。
5. **应用层服务（`application/terminal/service.py`）**：
   - `SessionTerminalService` 校验成员存在、未删除、`kind == "agent"`、已绑定 `session_id` 及全局并发订阅上限（默认 `16`）；事务外调用对应 runtime 的可选 `prepare(session_id)`，再调用 `hub.subscribe(session_id)` 并包装注销回调；提供 `close_all()` 委派 `hub.close_all()`。

## Implementation outline / 实施安排

1. 定义 `application/dto/terminal.py`、`application/errors/terminal.py`、`application/terminal/{__init__.py,ports.py,service.py}`。
2. 实现 `infrastructure/terminal/{__init__.py,ansi.py,hub.py}` 及 `tests/unit/infrastructure/terminal/test_hub.py`。
3. 在 `codex/rpc.py`、`codex/driver.py` 增加可选通知回调与 `ensure_stream_ready`，实现 `codex/terminal.py` 及 `tests/unit/infrastructure/codex/test_terminal.py`。
4. 在 `acp/session.py`、`acp/adapter.py` 增加可选事件回调，实现 `acp/terminal.py` 及 `tests/unit/infrastructure/acp/test_terminal.py`。
5. 编写 `tests/unit/application/test_terminal_service.py`，运行全套静态门禁与定向单测。

## Checks and risks / 检查与风险

- 检查命令：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/terminal/test_hub.py tests/unit/infrastructure/codex/test_terminal.py tests/unit/infrastructure/acp/test_terminal.py tests/unit/application/test_terminal_service.py`
  - 回归验证现有 Codex/ACP 单测零破坏：`uv run --locked --no-sync pytest tests/unit/infrastructure/codex/test_persistent_rpc.py tests/unit/infrastructure/acp/test_rpc_and_session.py`
- 风险与缓解：
  - 所有回调入口均须包裹 `suppress(Exception)` 且绝不执行任何阻塞 I/O，确保不影响 `PersistentProxyRpc._read_loop` 与 `AcpRpcClient._read_loop` 的既有稳定性。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`（方案修订 `1`，Accepted）；分配编号 `T01-20261129-dev1-01`；执行者 `开发1（0SCG72W9W00XD）`；授权来源：频道 `0SCED2HR4037M` `seq: 18` 用户授权架构统筹实施与验收；阶段范围：仅限 `T01` 独占后端文件，**禁止擅自执行 `git commit`/`git push`，禁止修改 `.env.dev`、前端文件或 `interfaces/http/*`、`bootstrap/*`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `e061807`（无前置任务）。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-member-session-terminal/T01-live-ansi-hub-and-runtime-streams.md` 的 `Reception and progress` 与 `Delivery and review` 章节（同时更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与交付摘要。

## Reception and progress / 接收与进展

- 开发1（`0SCG72W9W00XD`）已接收 `T01-20261129-dev1-01`。已核对频道 `seq: 19` 派发、Accepted 方案修订 `1`、工作区基线 `e061807`、无前置依赖及独占文件清单。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 16:58:15 | `T01-20261129-dev1-01` / 开发1 | 核对权威文档和基线并完成接收 | 频道 `0SCED2HR4037M` `seq: 19`，`git rev-parse --short HEAD` 为 `e061807` |
| 2026-11-29 17:04:22 | `T01-20261129-dev1-01` / 开发1 | Hub、终端服务和双运行时旁路已实现，开始测试和静态检查 | Codex 终端准备复用当前常驻连接，连接缺失时开放实时订阅等待运行时接入 |
| 2026-11-29 17:11:48 | `T01-20261129-dev1-01` / 开发1 | 交付实现及验证证据，默认 pytest 收集需要仲裁 | 版本 `0b5fd6c8df8738ba6d3561bdeb47b70f56c2dc20`，默认模式出现 `import file mismatch`，`importlib` 模式下 681 项单测通过 |
| 2026-11-29 17:14:56 | `T01-20261129-dev1-01` / 开发1 | 接收架构初审返工 | 频道 `seq: 26` 要求更名 ACP 测试文件并对齐缺失或已删除成员的 `member_not_found` 错误码 |
| 2026-11-29 17:16:55 | `T01-20261129-dev1-01` / 开发1 | 两项返工完成，提交复验结果 | 默认 pytest 的 25 项定向与回归测试及 681 项全量单测通过 |

## Delivery and review / 交付与审查

- 开发1提交 `T01-20261129-dev1-01` 的返工版本和检查证据，等待架构复审。
- `SessionTerminalHub` 提供 512 KiB 会话缓冲、64 会话 LRU、256 帧订阅队列、原子快照与订阅注册、历史原子回填和停机唤醒。`SessionTerminalService` 按频道校验成员与会话，默认允许 16 个并发订阅，预留名额后在事务外准备流，关闭订阅时释放名额。
- Codex 通过 `PersistentProxyRpc` 旁路接收通知，使用 `CodexTerminalBridge` 渲染并写入 Hub。`ensure_stream_ready` 复用已建立的代理，已订阅且已有缓冲时跳过 RPC。空缓冲回填按时间正序读取最近 3 轮，回填期间收到的实时流优先。代理尚不可用时返回空历史，等待运行时正常接入。ACP 通过托管 worker 转发 prompt、更新和结束事件，由 `AcpAnsiFormatter` 渲染。ANSI 工具归一化换行、过滤输入控制序列并裁剪输出。
- T02 装配接口为 `SessionTerminalService(transactions, hub, prepares={"codex": codex_bridge.prepare})`、`service.open(room_id, channel_id, member_id)`、`codex_driver.set_notification_callback(codex_bridge)` 和 `antigravity_adapter.set_terminal_event_callback(AcpAnsiFormatter(hub))`。订阅 `get(timeout=...)` 超时抛出 `queue.Empty`，关闭返回 `None`。
- ACP 测试更名为 `test_acp_terminal.py`，解决默认 pytest 收集冲突。缺失和已删除成员抛出 `RoomNotFoundError(code="member_not_found")`，供 T02 映射到 WS `4404`。活动人类成员和未绑定的智能体成员使用 `member_terminal_unsupported`，两组错误码均有单测断言。
- 所有 18 个产品与测试文件均在任务清单内。工作区版本以基线 `e061807` 和文件清单指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af` 标识。按路径排序后将每行 `<git hash-object --no-filters PATH>  <PATH>` 输入 `git hash-object --stdin` 即可核对。
- A01 单测覆盖并发快照、LRU 和背压、停机、成员与容量校验、双运行时事件转发、输出截断、历史回填与实时优先。待架构完成交付验收。

| 检查 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests migrations` | 通过，共检查 313 个源文件 |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 通过，共检查 593 个文件 |
| `uv run --locked --no-sync pytest` 加任务单指定的四个定向路径及两个回归路径 | 默认模式下 17 项定向与 8 项回归全部通过 |
| `uv run --locked --no-sync pytest` | 默认模式下 681 项全量单测通过 |
| `git diff --check e061807 -- src tests` | 通过 |

- 真实运行时、浏览器及 WebSocket 集成检查归属 T02/T04。
