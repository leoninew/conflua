# Plan / 计划：GUI 退出按活跃会话条件确认与关闭会话、聊天室删除可选关闭会话

最后修改时间: 2026-11-30 22:03:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 关联已接受意图：[20261130-desktop-exit-and-room-delete-session-close.md](../intent/20261130-desktop-exit-and-room-delete-session-close.md)
- 已确认目标与验收：`A01`（聊天室删除后端/接口/Skill + 频道归档独立事务修正）、`A02`（GUI 退出活跃会话判定/关闭服务/PyWebView 桥接）、`A03`（前端聊天室删除与 GUI 退出弹窗 + i18n）、`A04`（集成验证与全量门禁）。
- 已确认产品决策（频道 `seq: 5`）：GUI 退出、聊天室删除、频道归档三处的关闭会话复选框均**默认勾选（`true`）且非必选**。

## Technical decisions / 技术设计与决策

### 1. 共享契约 1：聊天室删除 HTTP / 部分失败契约（T01 与 T03 共享）
- 端点：`DELETE /api/room/{room_id}`，新增查询参数 `close_session: bool = True`（与 `DELETE /api/channel/{channel_id}/member/group/{group_id}?close_session=...` 一致）。
- 成功返回：`204 No Content`。
- 部分关闭失败（聊天室软删已提交，但存在 1 个及以上未绑定其他活跃聊天室的会话未能确认关闭）：
  - HTTP 状态码：存在 `SessionCloseUnknownError` 时返回 `503`，仅 `SessionCloseRejectedError` 时返回 `409`。
  - JSON 响应体：
    ```json
    {
      "code": "room_delete_partial",
      "error": "聊天室已删除，但部分关联会话未能确认关闭",
      "requestId": "<request_id>",
      "outcome": "partial",
      "roomId": "<room_id>",
      "sessionCloseFailures": [
        {
          "sessionId": "<session_id>",
          "code": "<error_code>",
          "status": "rejected | unknown",
          "bindings": []
        }
      ]
    }
    ```
- 事务边界：`DELETE /api/room/{room_id}` 与 `POST /api/channel/{channel_id}/archive` 均必须使用独立短事务依赖（`IndependentScopeDependency` / `deps.scope`），确保软删/归档在调用外部 `SessionDriver` 之前已完成提交，既不在 RPC 期间占用 SQLite 写锁，也不会在返回 `409/503` 部分失败时被 `RequestTransactionMiddleware` 回滚。

### 2. 共享契约 2：GUI 退出 PyWebView JS Bridge 契约（T02 与 T03 共享）
- **活跃会话判定**：
  - 数据库侧：查询所有活跃聊天室的活跃频道下 `kind == "agent"`、`is_deleted == False`、`session_id IS NOT NULL` 且 `presence in ("available", "busy")` 的去重 `session_id`。
  - 内存侧：合并 `RuntimeRouter.active_managed_session_ids()` 返回的存活托管 Antigravity ACP worker 会话 ID。
  - 若集合为空，则判定无活跃会话，`on_closing()` 直接设置 `close_confirmed = True`、执行 `on_confirmed_close`（如有）并返回 `True` 免确认退出。
- **Python → JS 弹窗触发**（异步 off-UI-thread，防止 WinForms/Cocoa `evaluate_js` 死锁）：
  - `on_closing()` 在检测到活跃会话且页面已加载时，立即返回 `False` 拦截窗口关闭，并起轻量守护线程调用：
    `window.evaluate_js("window.__confluaRequestDesktopExit ? window.__confluaRequestDesktopExit({activeSessionCount: N}) : false")`
  - 前端 `window.__confluaRequestDesktopExit(payload: { activeSessionCount: number }): boolean` 打开 `<DesktopExitDialog>` 并返回 `true`（若弹窗已打开则保持打开并返回 `true`）。
  - 若页面未就绪或 `evaluate_js` 返回 falsy/抛错，Python 侧回退至原有原生确认弹窗逻辑（若确认则发布离线通知并调用 `window.destroy()`）。
- **JS → Python `window.pywebview.api` 方法**（通过 `webview_api.create_window(..., js_api=exit_bridge)` 暴露）：
  - `confirm_exit(close_sessions: bool = True) -> dict[str, Any]`：
    - `close_sessions=True`：跳过「管理端已离线。」离线通知，逐个关闭全部活跃会话（在 `guard.session(sid)` 保护下调用 `driver.close_session(sid)`，`session_not_found` 视为已关闭并记 warning；成功关闭或 `not_found` 的会话在 DB 中将对应活跃绑定刷新为 `offline`）。
      - 若存在失败：返回 `{"status": "partial", "failures": [{"sessionId": ..., "code": ..., "status": "rejected" | "unknown", "bindings": []}]}`，不销毁窗口。
      - 若全部成功：设置 `close_confirmed = True`、执行 `on_confirmed_close()`、异步触发 `window.destroy()`，返回 `{"status": "closing", "failures": []}`。
    - `close_sessions=False`：执行既有 `_publish_exit_notifications(...)`，设置 `close_confirmed = True`、执行 `on_confirmed_close()`、异步触发 `window.destroy()`，返回 `{"status": "closing", "failures": []}`。
  - `force_exit() -> dict[str, Any]`：
    - 在部分关闭失败或异常后由用户点击「仍要退出」触发：跳过会话关闭，设置 `close_confirmed = True`、执行 `on_confirmed_close()`、异步触发 `window.destroy()`，返回 `{"status": "closing", "failures": []}`。
  - `cancel_exit() -> dict[str, str]`：
    - 取消退出并复位弹窗状态，返回 `{"status": "cancelled"}`。

### 3. 共享文件零冲突划分
- `T01` 仅修改房间删除与频道归档后端、HTTP 路由/依赖/异常、Client/CLI/MCP、`SKILL.md` 及对应后端测试。
- `T02` 仅修改成员仓储活跃会话查询、ACP/Router 存活 worker 查询、`application/desktop/*`、`bootstrap/desktop*.py` 及对应后端测试。
- `T03` 仅修改 `web/` 前端生产代码与前端单测。
- `T04` 仅在 `T01`、`T02`、`T03` 全部被架构师审查接受后执行集成核验与全量门禁回归，不擅改生产代码（发现问题回报主会话仲裁）。

## Implementation steps / 实施步骤

1. **并行批次 1（`T01`、`T02`、`T03` 并行）**：
   - `T01` 完成聊天室删除可选关闭会话全栈后端接口（HTTP/Client/CLI/MCP/Skill）与频道归档独立事务修正及单测（对应 `A01`）。
   - `T02` 完成 GUI 退出活跃会话查询、批量关闭服务、`DesktopExitBridge` 与无活跃会话免确认退出及单测（对应 `A02`）。
   - `T03` 完成前端 `RoomDeleteDialog` / `RoomSwitcher` / `roomsStore` / `api.ts` 聊天室删除关闭会话交互、`<DesktopExitDialog>` + `desktopExit.ts` + `App.vue` + i18n 及前端单测（对应 `A03`）。
2. **主会话（架构）逐项审查与验收 `T01`、`T02`、`T03`**：
   - 核查实际 diff、跨任务契约一致性及各任务自测结果，验收后放行 `T04`。
3. **批次 2（`T04`）**：
   - `T04` 执行全量后端与前端门禁、跨边界契约核验与回归测试，输出验证证据（对应 `A04`）。
4. **整体验证与收尾（架构）**：
   - 复核 `T04` 报告，如有偏差安排修复复验，整理 `docs/verification/20261130-desktop-exit-and-room-delete-session-close.md` 并向用户交付。

## Files to change / 修改范围

- **T01（后端聊天室删除 + 频道归档事务边界）**：
  - `src/conflua/application/errors/members.py`
  - `src/conflua/application/rooms/service.py`
  - `src/conflua/interfaces/http/rooms/dependencies.py`
  - `src/conflua/interfaces/http/rooms/routes.py`
  - `src/conflua/interfaces/http/channels/dependencies.py`
  - `src/conflua/interfaces/http/channels/routes.py`
  - `src/conflua/interfaces/http/exception_handlers.py`
  - `src/conflua/interfaces/client.py`
  - `src/conflua/interfaces/cmds/room.py`
  - `src/conflua/interfaces/mcp.py`
  - `plugins/conflua/skills/conflua/SKILL.md`
  - `tests/unit/application/test_room_service.py`、`tests/unit/interfaces/test_room_updates.py`、`tests/unit/interfaces/test_channels.py`、`tests/unit/interfaces/test_cli_client.py`、`tests/unit/interfaces/test_mcp_catalog.py`
- **T02（桌面端退出后端 + 运行时 + PyWebView 桥接）**：
  - `src/conflua/application/members/ports.py`
  - `src/conflua/infrastructure/persistence/repositories/members.py`
  - `src/conflua/infrastructure/acp/adapter.py`
  - `src/conflua/infrastructure/runtimes/router.py`
  - `src/conflua/application/dto/desktop.py`
  - `src/conflua/application/desktop/ports.py`
  - `src/conflua/application/desktop/queries.py`
  - `src/conflua/application/desktop/service.py`
  - `src/conflua/bootstrap/desktop.py`
  - `src/conflua/bootstrap/desktop_messages.py`
  - `tests/unit/application/test_desktop_exit.py`、`tests/unit/bootstrap/test_desktop.py`（及按需新增仓储/路由单测）
- **T03（前端双弹窗 + Store + API + i18n）**：
  - `web/src/services/api.ts`
  - `web/src/services/roomApi.ts`
  - `web/src/stores/rooms.ts`
  - `web/src/domains/room/RoomDeleteDialog.vue`
  - `web/src/domains/room/RoomSwitcher.vue`
  - `web/src/services/desktopExit.ts`
  - `web/src/components/DesktopExitDialog.vue`
  - `web/src/App.vue`
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/services/api.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/domains/room/RoomDeleteDialog.test.ts`、`web/tests/components/DesktopExitDialog.test.ts`、`web/tests/i18n.test.ts`

## Tasks and coordination / 子任务与协调

### Coordination / 协调信息

- 方案修订：1
- 权威协调根：`d:/sourcecodes/mywork/conflua`（总计划：`docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`）
- 仲裁会话：架构（`0SCW2E6MC02HK`，频道 `0SCW24SD8000D`）
- 阶段授权：用户在频道 `0SCW24SD8000D` `seq: 5` 明确确认方案并授权按 SpecFlow 记录、拆分、分配任务及由架构师审查验收（覆盖 Implementation 与 Verification，不含 Git 提交/推送）。

### Task definitions / 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `docs/task/20261130-desktop-exit-and-room-delete-session-close/T01-room-delete-and-archive-tx-backend.md` | 无 | 聊天室删除支持 `close_session` 与 `room_delete_partial`（服务/HTTP/Client/CLI/MCP/Skill）；频道归档改用独立短事务并补真实中间件测试；后端静态检查与定向 pytest 通过 | A01 |
| T02 | `docs/task/20261130-desktop-exit-and-room-delete-session-close/T02-desktop-exit-backend-and-bridge.md` | 无 | 活跃会话查询（DB + 存活 ACP worker）、`DesktopExitSessionService`、`DesktopExitBridge` 与无活跃会话免确认退出及部分失败/离线通知行为；后端静态检查与定向 pytest 通过 | A02 |
| T03 | `docs/task/20261130-desktop-exit-and-room-delete-session-close/T03-web-exit-and-room-delete-dialogs.md` | 无（按总计划共享契约 1 与契约 2 并行实施） | `RoomDeleteDialog`/`RoomSwitcher`/`roomsStore`/`api.ts` 聊天室删除勾选关闭会话与部分失败恢复；`<DesktopExitDialog>` + `desktopExit.ts` + `App.vue` + 中英文 i18n；前端 typecheck/lint/format/test 通过 | A03 |
| T04 | `docs/task/20261130-desktop-exit-and-room-delete-session-close/T04-integration-and-regression-verification.md` | T01、T02、T03 全部经主会话审查为 `accepted` | 跨边界契约核验（HTTP/JS Bridge/i18n/CLI/MCP）、全量后端与前端质量门禁、频道归档回归与边界用例核查报告 | A04 |

### Execution registry / 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发-Codex-1（0SCW4B08M0190） | DERD-20261130-T01-02 | 基线 `45a2410` 工作区快照（指纹 `80bd405a...12c8`） | 2026-11-30 21:54 架构复审验收通过（`independent_channel_service` 改由 `bootstrap` 统一装配，`ruff`/`mypy` 0 问题、24 项定向及真实事务集成测试全绿） |
| T02 | accepted | 开发-AGY-2（0SCWHVZMW01WT） | DERD-20261130-T02-02 | 基线 `45a2410` 工作区快照（`T02-02` 验证修复） | 2026-11-30 21:48 架构复审验收通过（`force_exit()` 无条件放行退出，`confirm_exit()` 已感知并发确认状态；`ruff`/`mypy` 0 问题、`pytest` 36 passed） |
| T03 | accepted | 开发-AGY-1（0SCW4ERTC004H） | DERD-20261130-T03-02 | 基线 `45a2410` 工作区快照（`T03-02` 验证修复） | 2026-11-30 21:48 架构复审验收通过（`confirming`/`forcing` 解耦超时强退、严格桥接响应校验、提示文案去重；`typecheck`/`lint`/`format` 通过、`vitest` 49 files / 358 tests 全绿） |
| T04 | accepted | 测试-Codex-1（0SCW4DG0C02F2） | DERD-20261130-T04-02 | 基线 `45a2410` + 49 文件共享工作区快照（SHA-256 `ed8ed507...39f3`） | 2026-11-30 22:03 架构整体验收通过：全部 3 项首轮发现与 T01-02 分层清理经真实 Windows EdgeChromium/PyWebView/Vue 复验通过，全量前后端门禁全绿；两处前端防御性兼容（`cancel_exit` 兼容 `undefined`、`closing` 携带有效明细不阻断退出）经架构裁定接受 |

由主会话按协作契约更新执行状态；task 的方案 Accepted 不代表交付已接受。

### DAG and integration / DAG 与集成

```mermaid
flowchart LR
  T01["T01 聊天室删除后端与归档事务"] --> T04["T04 集成与全量回归验证"]
  T02["T02 GUI 退出后端与桥接"] --> T04
  T03["T03 前端双弹窗与 i18n"] --> T04
```

- **合法执行顺序**：`T01`、`T02`、`T03` 零共享写文件，第一批次并行实施；三者全部经架构（主会话）审查 `accepted` 后，放行第二批次 `T04`。
- **集成责任**：主会话（架构）在验收 `T01`、`T02`、`T03` 时对照共享契约 1 与契约 2 逐字段核对对齐情况，并在 `T04` 中做全量回归。

### Assignment history / 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-30 21:02:00 | T01 | DERD-20261130-T01-01 | 开发-Codex-1（0SCW4B08M0190） | 初始分配；依据频道 `seq: 5` 用户授权与总计划修订 1 |
| 2026-11-30 21:02:00 | T02 | DERD-20261130-T02-01 | 开发-Codex-2（0SCW4BVVR03DM） | 初始分配；依据频道 `seq: 5` 用户授权与总计划修订 1 |
| 2026-11-30 21:02:00 | T03 | DERD-20261130-T03-01 | 开发-AGY-1（0SCW4ERTC004H） | 初始分配；依据频道 `seq: 5` 用户授权与总计划修订 1 |
| 2026-11-30 21:32:00 | T04 | DERD-20261130-T04-01 | 测试-Codex-1（0SCW4DG0C02F2） | 前置 T01/T02/T03 均经主会话审查 accepted 后放行分配；依据频道 `seq: 5` 用户授权与总计划修订 1 |
| 2026-11-30 21:43:00 | T02 | DERD-20261130-T02-02 | 开发-AGY-2（0SCWHVZMW01WT） | 验证修复改派（原开发-Codex-2 已应用户 `seq: 16` 替换下线）；依据 T04 发现 1 与用户 `seq: 5` 验证授权修复 `force_exit()` 进行中无条件放行 |
| 2026-11-30 21:43:00 | T03 | DERD-20261130-T03-02 | 开发-AGY-1（0SCW4ERTC004H） | 验证修复返工；依据 T04 发现 1/2/3 与用户 `seq: 5` 验证授权修复挂起强退、严格响应校验与提示去重 |
| 2026-11-30 21:49:00 | T01 | DERD-20261130-T01-02 | 开发-Codex-1（0SCW4B08M0190） | 验证阶段分层清理（依据频道 `seq: 24/25`）；将 `get_channel_archive_service` 改由 `HttpDependencies` 统一注入，消除 HTTP 层直接构造 `GitWorktrees` |
| 2026-11-30 21:54:30 | T04 | DERD-20261130-T04-02 | 测试-Codex-1（0SCW4DG0C02F2） | T01-02/T02-02/T03-02 均已审查 accepted，派发终验复跑（复验 3 项发现修复、T01-02 分层清理与全量门禁） |

## Verification plan / 检查与验证安排

- 后端门禁（Windows 统一加 `--no-sync`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest`
- 前端门禁：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 整体验证：由 `T04` 与架构共同复核契约一致性、边界场景与无越界 diff，并落盘 `docs/verification/20261130-desktop-exit-and-room-delete-session-close.md`。

## Risks and recovery / 风险与恢复

- `T01` 与 `T02` 虽零文件重叠，但均位于同一工作区 `d:/sourcecodes/mywork/conflua`：严格禁止修改各自任务范围外的文件；若需调整共享契约，先暂停受影响部分并向 `@架构` 申请升级方案修订。
- 若 PyWebView 在某平台出现前端未挂载即触发关闭，`T02` 的原生弹窗兜底保证窗口仍可安全关闭。

## User review notes / 用户审查记录

- 频道 `seq: 5` 用户确认 GUI 退出、聊天室删除、频道归档三处均默认勾选关闭会话，并授权按 SpecFlow 记录、拆分、分配任务及由架构师审查验收。
