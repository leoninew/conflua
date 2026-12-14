# Task / 子任务 T02：只读 WS 终端流路由与 HTTP/lifespan 装配
最后修改时间: 2026-11-29 17:28:01

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-member-session-terminal.md](../../intent/20261129-member-session-terminal.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`；任务 ID：`T02`；方案修订：`1`。

## Goal and acceptance / 目标与验收

- 交付只读 WebSocket 终端流端点 `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream`，并在 `bootstrap/http.py` 完成双运行时回调挂载、`SessionTerminalService` 注入与 `lifespan` 停机回收。
- 对应意图验收：`A02`。
- 完成条件：WS 路由严格执行总计划冻结只读协议、结构化错误码关闭、断连自动退订与停机 `close_all()` 清理，后端单测与静态检查全绿。

## Scope and files / 范围与文件

- **独占新增/修改文件**：
  - 新增 `src/conflua/interfaces/http/terminal/__init__.py`
  - 新增 `src/conflua/interfaces/http/terminal/dependencies.py`
  - 新增 `src/conflua/interfaces/http/terminal/routes.py`
  - 修改 `src/conflua/interfaces/http/routes.py`（注册 `terminal_router`）
  - 修改 `src/conflua/interfaces/http/dto.py`（`HttpDependencies` 新增可选 `terminal_service: SessionTerminalService | None = None`）
  - 修改 `src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`（构造共享 `SessionTerminalHub`、挂载 Codex 与 Antigravity 回调、注入 `SessionTerminalService` 并在 `lifespan` `finally` 调用 `terminal_service.close_all()`）
  - 新增 `tests/unit/interfaces/test_member_terminal_ws.py`
- **非目标**：不修改 Hub / Formatter 核心（T01 范围）或任何前端文件（T03 范围）。

## Inputs / 输入

- 直接前置：`T01 accepted`（已验收基线 `e061807` + 工作区 `T01` 指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`）。
- **已落地 `T01` 装配签名（请以工作区代码为准）**：
  - `SessionTerminalHub()`（`conflua.infrastructure.terminal.hub`）
  - `CodexTerminalBridge(codex_driver, hub)`（`conflua.infrastructure.codex.terminal`），作为通知回调传入 `codex_driver.set_notification_callback(codex_bridge)`，并提供 `codex_bridge.prepare`
  - `AcpAnsiFormatter(hub)`（`conflua.infrastructure.acp.terminal`），直接作为回调传入 `antigravity_adapter.set_terminal_event_callback(AcpAnsiFormatter(hub))`
  - `SessionTerminalService(transactions, hub, prepares={"codex": codex_bridge.prepare})`（`conflua.application.terminal.service`）
  - 打开方法：`service.open(room_id, channel_id, member_id) -> OpenedMemberTerminal(session_id, runtime, subscription)`
  - 订阅读取：`subscription.get(timeout=...)` 超时抛出 `queue.Empty`，关闭/停机返回 `None`；`subscription.close()` 幂等注销并释放名额。

## Technical decisions / 局部技术设计

1. **只读 WebSocket 路由（`interfaces/http/terminal/routes.py`）**：
   - 路由：`@router.websocket("/channel/{channel_id}/member/{member_id}/terminal/stream")`
   - 使用 `IndependentRoomIdDependency` 解析 `room_id`（不经过 HTTP 事务中间件）；
   - `await websocket.accept()` 后调用 `await run_in_threadpool(service.open, room_id, channel_id, member_id)`：
     - `RoomNotFoundError` → 发送 `{"type": "error", "code": exc.code, "message": str(exc)}` 并以 `4404` 关闭；
     - `MemberTerminalUnsupportedError` → 发送 `error` 并以 `4400` 关闭；
     - `TerminalCapacityExceededError` → 发送 `error` 并以 `4429` 关闭；
     - `TerminalUnavailableError` → 发送 `error` 并以 `4503` 关闭。
   - 打开成功后：
     - 发送 `{"type": "ready", "runtime": opened.runtime, "sessionId": opened.session_id, "hasHistory": bool(opened.subscription.initial_bytes)}`；
     - 若 `opened.subscription.initial_bytes` 非空，立即 `await websocket.send_bytes(opened.subscription.initial_bytes)`；
     - 并发运行 `sender_task`（在 `run_in_threadpool` 中循环读取 `subscription.get(timeout=0.5)`，超时 `queue.Empty` 继续循环，收到字节流 `send_bytes`，收到 `None` 哨兵结束）与 `receiver_task`（循环 `websocket.receive()`，仅对合法 JSON `{"type": "ping", "nonce": ...}` 回复 `{"type": "pong", "nonce": ...}`，静默忽略其他输入，捕获断开事件退出）；
     - 任一任务结束即取消另一任务，并在 `finally` 中调用 `opened.subscription.close()`。
2. **DI 与生命周期装配（`bootstrap/http.py`）**：
   - 仅当构建默认 `codex_driver` / `antigravity_adapter` 或显式传入 `terminal_service` 时装配 `SessionTerminalHub` 与回调桥接，保持现有单测通过 `create_app(session_driver=fake, ...)` 调用的零破坏兼容；
   - `lifespan` 关闭顺序：`presence_runner.close()` → `delivery_runner.close()` → `terminal_service.close_all()` → `runtime_router.close()` → `database.close()`。

## Implementation outline / 实施安排

1. 更新 `interfaces/http/dto.py`、`bootstrap/dependencies.py`、`bootstrap/http.py` 完成 Hub、双运行时回调桥接与 `lifespan` 回收装配。
2. 实现 `interfaces/http/terminal/{__init__.py,dependencies.py,routes.py}` 并在 `interfaces/http/routes.py` 注册。
3. 编写 `tests/unit/interfaces/test_member_terminal_ws.py`，使用 FastAPI `TestClient.websocket_connect` 覆盖：初始快照 + 实时 ANSI 二进制流推送、`hasHistory=false` 空缓冲态、`ping/pong`、忽略客户端输入、成员不存在/人类成员/未绑定会话/并发超限错误码、客户端断开自动退订及 `close_all()` 唤醒关闭。
4. 运行静态门禁与定向单测。

## Checks and risks / 检查与风险

- 检查命令：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_member_terminal_ws.py`
- 风险与缓解：
  - `sender_task` 取消时通过 `subscription.close()` 投递 `None` 哨兵立刻唤醒阻塞中的 `subscription.get(...)`，避免线程池线程泄漏。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`（方案修订 `1`，Accepted）；分配编号 `T02-20261129-dev2-01`；执行者 `开发2（0SCG73QC001AT）`；授权来源：频道 `0SCED2HR4037M` `seq: 18` 用户授权架构统筹实施与验收；阶段范围：仅限 `T02` 独占后端路由与装配文件，**禁止修改 `T01` 核心文件、`T03` 前端文件或 `.env.dev`，禁止擅自执行 `git commit`/`git push`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `e061807` + 已接受前置 `T01`（指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`）。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-member-session-terminal/T02-readonly-terminal-ws-and-wiring.md` 的 `Reception and progress` 与 `Delivery and review` 章节（同时更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与交付摘要。

## Reception and progress / 接收与进展

- `开发2（0SCG73QC001AT）` 已接收 `T02-20261129-dev2-01`（方案修订 `1`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 17:20:09 | `T02-20261129-dev2-01` / 开发2 | 已核对授权、工作区和前置交付，开始只读 WS 路由、HTTP 装配和对应单测。 | 频道 `seq: 28`，`HEAD=e061807`，T01 的 18 个文件复算指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`，总计划登记 `T01`、`T03` 均已接受。 |
| 2026-11-29 17:28:01 | `T02-20261129-dev2-01` / 开发2 | 完成路由、双运行时装配和断连清理，所需检查与后端集成套件通过。 | 见下方交付记录。 |

## Delivery and review / 交付与审查

- `开发2` 已交付 `T02-20261129-dev2-01`（修订 `1`），等待架构审查。
- 在 `interfaces/http/terminal/` 注册只读端点，依次发送 `ready`、可选历史快照和实时 ANSI 二进制帧，只回复带字符串 `nonce` 的文本 `ping`。四类业务错误先发结构化 `error` 帧，再按 `4404`、`4400`、`4429`、`4503` 关闭。
- 端点在 `accept()` 后、线程池内调用 `IndependentRoomIdDependency` 使用的 `get_independent_scope()` 和 `get_independent_room_id()`。该调用顺序让频道或房间解析失败也能返回 WS 错误帧，并复用现有的调用者校验。
- 默认运行时将 Codex 和 ACP 回调接入同一个 `SessionTerminalHub`。`create_app` / `build_app` 支持显式注入 `terminal_service`，未装配服务时端点返回 `terminal_unavailable`。停机顺序为 presence → delivery → terminal → runtime → 自有数据库。
- 13 项 WS 用例覆盖 `A02`，包括双运行时、初始快照、空态、实时帧、输入过滤、错误帧、并发限额、断连后重新订阅、`close_all()` 和停机顺序。针对断连时 `TestClient` 偶发取消异常，退订先唤醒阻塞读取，再在取消保护内等待子任务退出。断连与停机 3 项用例连续复验 5 轮通过。
- 工作区版本为 `e061807` + 已接受的 T01（复算 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`）与 T03 + T02 的 8 个约定产品和测试文件（指纹 `3ecdb6d0069e6610cda78a8ffcf0370c28472ba6`）。复算 T02 时按路径排序，将每行 `<git hash-object --no-filters PATH>  <PATH>` 输入 `git hash-object --stdin`。本文的接收与交付记录独立于该指纹。
- 真实 Codex 和 Antigravity 浏览器端到端验收归属 T04。此处验证使用真实 Hub、服务及双运行时格式化器，运行时进程与持久层由测试替身提供。

| 仓库根目录检查命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests migrations` | 317 个文件通过 |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 597 个文件均符合格式 |
| `uv run --locked --no-sync pytest tests/unit/interfaces/test_member_terminal_ws.py` | 13 项通过 |
| `uv run --locked --no-sync pytest` | 694 项通过 |
| `uv run --locked --no-sync pytest -m integration tests/integration` | 15 项通过 |
| `git diff --check e061807 -- src tests` | 通过 |
