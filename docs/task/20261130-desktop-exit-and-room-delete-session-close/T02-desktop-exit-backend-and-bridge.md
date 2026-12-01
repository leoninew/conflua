# Task / 子任务 T02：GUI 退出活跃会话判定、批量关闭服务与 PyWebView 桥接（后端 + Desktop）

最后修改时间: 2026-11-30 21:45:30

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-desktop-exit-and-room-delete-session-close.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`；任务 ID：`T02`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A02`。
- 交付结果：
  1. 新增活跃会话查询能力：合并数据库活跃聊天室活跃频道下 `presence in ("available", "busy")` 的绑定 Agent 会话 ID 与内存中存活托管 Antigravity ACP worker 会话 ID。
  2. 新增 `DesktopExitSessionService`：负责查询活跃会话列表、批量关闭全部活跃会话（在 `guard.session(sid)` 保护下直接调用 `driver.close_session(sid)`，不因成员仍绑定而被 `SessionBoundElsewhereError` 拦截；`session_not_found` 视作已关闭；关闭成功后将对应活跃绑定刷新为 `offline`），并返回结构化关闭失败明细。
  3. 升级 `src/conflua/bootstrap/desktop.py`：
     - `on_closing()` 在无活跃会话时免确认直接放行退出（不弹确认框、不发离线通知）。
     - 有活跃会话时通过后台线程异步调用 `window.evaluate_js("window.__confluaRequestDesktopExit ? window.__confluaRequestDesktopExit({activeSessionCount: N}) : false")` 打开前端退出弹窗并立即返回 `False` 拦截关闭，绝不阻塞 WinForms/Cocoa UI 线程；页面未加载完成或 JS 未挂载时回退至原生确认弹窗。
     - 通过 `js_api=DesktopExitBridge` 暴露 `confirm_exit(close_sessions: bool = True)`、`force_exit()`、`cancel_exit()`，严格遵守总计划「共享契约 2」。
  4. 补齐桌面端、应用层与仓储单元测试并通过静态检查与定向测试。

## Scope and files / 范围与文件

- **允许修改范围**（严格禁止修改 `T01` / `T03` 独占文件，如 `application/rooms/service.py`、`application/errors/members.py`、`interfaces/http/*`、`interfaces/client.py`、`interfaces/cmds/*`、`interfaces/mcp.py`、`plugins/*`、`web/`）：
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
  - 对应测试文件：`tests/unit/application/test_desktop_exit.py`、`tests/unit/bootstrap/test_desktop.py`（及必要的新增测试文件）
- **非目标**：不修改 SQLite Schema；不修改 `web/`；不执行 `git commit`/`git push`。

## Inputs / 输入

- 前置任务：无。
- 须严格遵守总计划「共享契约 2」的 JS Bridge 方法名、参数名与返回 JSON 字段名。

## Technical decisions / 局部技术设计

1. **活跃会话汇总查询**：
   - `MemberRepository` / `SQLAlchemyMemberRepository` 新增 `active_agent_session_ids(self, pairs: Sequence[tuple[str, str]]) -> list[str]`：筛选条件与 `has_active_agent_sessions` 一致（`kind == "agent"`, `is_deleted == false()`, `session_id.is_not(None)`, `presence.in_(("available", "busy"))`），返回按确定顺序去重的 `session_id` 列表。
   - `AcpRuntimeAdapter` 新增 `active_worker_session_ids(self) -> list[str]`：在 `self._lock` 下返回 `[sid for sid, worker in self._workers.items() if worker.is_alive]`。
   - `RuntimeRouter` 新增 `active_managed_session_ids(self) -> list[str]`：遍历注册 adapters，若 adapter 提供 `active_worker_session_ids()` 则汇总并去重返回。
   - `DesktopActiveSessionQueries`（`application/desktop/ports.py`）与 `DesktopActiveSessionReader`（`application/desktop/queries.py`）：读取全部活跃房间 -> 活跃频道 -> 调用 `repos.members.active_agent_session_ids(pairs)`。
2. **退出会话关闭服务（`DesktopExitSessionService`，`application/desktop/service.py`）**：
   - 依赖：`DesktopActiveSessionQueries`、`RepositoryScope[Repositories]`、`OperationGuard`、`SessionDriver`、`logger`、可选 `managed_session_ids_provider: Callable[[], Sequence[str]] | None = None`。
   - `active_session_ids() -> list[str]`：合并 `queries.active_session_ids()` 与 `managed_session_ids_provider()` 并保序去重。
   - `close_active_sessions(session_ids: Sequence[str] | None = None) -> list[DesktopExitSessionFailure]`：
     - 若 `session_ids` 为 `None`，重新查询 `self.active_session_ids()`；
     - 逐个在 `with self.guard.session(canonical_session_id(sid)):` 下调用 `self.driver.close_session(sid)`：
       - 成功或命中 `SessionCloseRejectedError(code="session_not_found")` -> 记录为已关闭（`not_found` 记 `WARNING`）；
       - 命中其他 `SessionCloseRejectedError` -> 记录失败（`status="rejected"`, `code=exc.code`）；
       - 命中 `SessionCloseUnknownError` -> 记录失败（`status="unknown"`, `code=exc.code`）；
       - 命中其他未预期异常 -> 记 `exception` 日志并记录失败（`status="unknown"`, `code="session_close_unknown"`）。
     - 对成功关闭（及 `not_found`）的会话，在一个短写事务中更新所有活跃绑定（`repos.members.all_active_bindings()` 过滤活跃房间与活跃频道）的观测状态为 `presence="offline"`，避免下次启动首次轮询前残留陈旧 `available`/`busy`。
3. **PyWebView 退出流与 `DesktopExitBridge`（`bootstrap/desktop.py`）**：
   - 共享状态受 `threading.Lock` 保护：`close_confirmed`、`exit_in_progress`、`exit_dialog_open`、`window_revealed`。
   - `on_closing() -> bool`：
     - 若 `close_confirmed` 为 `True` -> 直接返回 `True`；
     - 若 `exit_in_progress` 为 `True` -> 返回 `False`（正在执行关闭流程，不重复弹出）；
     - 查活跃会话数 `active_count = len(_active_exit_session_ids(api_server.app))`：
       - 若 `active_count == 0`：设 `close_confirmed = True`，执行 `on_confirmed_close()`（如有），返回 `True`（**免确认直接退出**）！
     - 若 `active_count > 0`：
       - 若页面尚未加载完成（`not window_revealed`）：走原生兜底确认框 `window.create_confirmation_dialog(...)`；取消返回 `False`，确认则执行离线通知 + `on_confirmed_close()` 并返回 `True`。
       - 若页面已加载完成：标记 `exit_dialog_open = True`，启动轻量守护线程调用 `window.evaluate_js(f"Boolean(window.__confluaRequestDesktopExit && window.__confluaRequestDesktopExit({{activeSessionCount: {active_count}}}))")`：
         - 若返回非 `True` 或抛错：复位 `exit_dialog_open = False`，回退到原生确认框；若原生框确认则执行离线通知、`close_confirmed = True`、`on_confirmed_close()` 并调用 `window.destroy()`。
       - `on_closing()` 本身立即返回 `False`（绝不在 UI 线程同步调用 `evaluate_js`）。
   - `DesktopExitBridge`（通过 `webview_api.create_window(..., js_api=exit_bridge)` 传入）：
     - `confirm_exit(self, close_sessions: bool = True) -> dict[str, Any]`：
       - 防重入：在锁下设 `exit_in_progress = True`（结束后若未进入 closing 则复位）。
       - 若 `close_sessions` 为 `True`：
         - 调用 `DesktopExitSessionService.close_active_sessions()`；
         - 若有失败：返回 `{"status": "partial", "failures": [{"sessionId": f.session_id, "code": f.code, "status": f.status, "bindings": []} for f in failures]}`；
         - 全部成功：跳过离线通知，设 `close_confirmed = True`，执行 `on_confirmed_close()`，起守护线程调用 `window.destroy()`，返回 `{"status": "closing", "failures": []}`。
       - 若 `close_sessions` 为 `False`：
         - 调用 `_publish_exit_notifications(...)`，设 `close_confirmed = True`，执行 `on_confirmed_close()`，起守护线程调用 `window.destroy()`，返回 `{"status": "closing", "failures": []}`。
     - `force_exit(self) -> dict[str, Any]`：
       - 设 `close_confirmed = True`，执行 `on_confirmed_close()`，起守护线程调用 `window.destroy()`，返回 `{"status": "closing", "failures": []}`。
     - `cancel_exit(self) -> dict[str, str]`：
       - 复位 `exit_dialog_open = False`，返回 `{"status": "cancelled"}`。
   - 注意：`api_server.app` 获取 `database`、`http_dependencies.guard`、`http_dependencies.session_driver` 与 `runtime_router` 时做好 `getattr(..., None)` 容错，保持对现有测试中裸 `FastAPI()` mock 的向后兼容！

## Implementation outline / 实施安排

1. 在 `members/ports.py`、`repositories/members.py`、`acp/adapter.py`、`runtimes/router.py` 增加活跃会话 ID 查询辅助方法。
2. 在 `application/dto/desktop.py`、`application/desktop/ports.py`、`queries.py`、`service.py` 实现 `DesktopActiveSessionReader` 与 `DesktopExitSessionService`。
3. 更新 `bootstrap/desktop.py`（及按需 `desktop_messages.py`），接入无活跃会话免确认退出、异步前端弹窗触发、原生兜底及 `DesktopExitBridge`。
4. 补齐并运行单测（无活跃会话直接退出、有活跃会话触发前端弹窗、未就绪原生兜底、`confirm_exit(True)` 关会话跳过离线通知且更新 offline、`confirm_exit(True)` 部分失败返回 `partial`、`confirm_exit(False)` 发离线通知退出、`force_exit()` 强制退出、`cancel_exit()` 取消退出）。
5. 填写交付记录并向 `@架构` 汇报。

## Checks and risks / 检查与风险

- 检查命令（Windows 统一 `--no-sync`）：
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync pytest tests/unit/application/test_desktop_exit.py tests/unit/bootstrap/test_desktop.py`（及新增单测文件）
- 风险注意：`tests/unit/bootstrap/test_desktop.py` 中已有 `run_desktop` 单元测试使用 mock `FastAPI()`（无 `database`），需确保无 `database` 时判定无活跃会话且不崩溃；同时注意 `window.destroy()` 必须异步调度以便 `js_api` 调用正常返回 JSON 给前端。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`（修订 1）；用户频道 `seq: 5` 授权 Verification 修复；当前有效分配编号 `DERD-20261130-T02-02`；执行者：`开发-AGY-2（0SCWHVZMW01WT）`（原 `DERD-20261130-T02-01` 已交付，本轮仅修复 T04 发现 1：`DesktopExitBridge.force_exit()` 在 `confirm_exit()` 正在执行/挂起时须无条件调用 `_finish_exit(destroy=True)` 放行退出，不被 `_exit_in_progress` 阻断；并在 `confirm_exit()` 返回前若 `_close_confirmed` 已为 `True` 则直接返回 `closing`，同步补齐并发/挂起单测）。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `45a2410`；无前置依赖。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报接收与交付摘要。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：2026-11-30 21:05:49，已核对协议入口、总意图、总计划与 T02 任务方案均可读，任务方案为 Accepted；确认分配编号 `DERD-20261130-T02-01`、执行者 `开发-Codex-2（0SCW4BVVR03DM）`、方案修订 `1`、工作基线 `45a2410`、用户频道 `seq: 5` Implementation 授权及无前置依赖。按授权开始实施允许范围内的 T02 文件，完成后运行 Windows `--no-sync` 后端检查并回报架构。
- 接收（Verification 修复）：2026-11-30 21:44:00，已核对协议入口、总计划（修订 `1`）、T02 与 T04 文档均可读；确认有效分配编号 `DERD-20261130-T02-02`、执行者 `开发-AGY-2（0SCWHVZMW01WT）`、频道 `seq: 5` 验证授权及 `seq: 20` 任务派发消息。按授权仅修改 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py` 修复 T04 发现 1 并补齐并发/挂起单测。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 21:05:49 | `DERD-20261130-T02-01` / 开发-Codex-2（0SCW4BVVR03DM） | 已接收 T02，开始检查现有实现与测试入口。 | 本节接收记录；协议入口为 `C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md` 与 `references/task-coordination.md` |
| 2026-11-30 21:28:53 | `DERD-20261130-T02-01` / 开发-Codex-2（0SCW4BVVR03DM） | 已实现并通过定向测试、仓储查询回归及静态检查，交架构审查。 | 本文「交付与审查」 |
| 2026-11-30 21:44:00 | `DERD-20261130-T02-02` / 开发-AGY-2（0SCWHVZMW01WT） | 已接收 T02 验证修复（T04 发现 1），开始修改 `desktop.py` 与 `test_desktop.py`。 | 本节接收记录；交接依据见总计划登记表及频道 `seq: 20` |
| 2026-11-30 21:45:30 | `DERD-20261130-T02-02` / 开发-AGY-2（0SCWHVZMW01WT） | 已完成 `DesktopExitBridge.force_exit()` / `confirm_exit()` 并发放行修复与挂起单测补齐，静态检查与定向测试全部通过，交架构复核。 | 本文「交付与审查」 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- **交付**　`T02` / `DERD-20261130-T02-01` / 方案修订 `1`，执行者为开发-Codex-2（`0SCW4BVVR03DM`）。输入为已接受的意图、总计划共享契约 2 与 T02 方案，无前置交付。请架构复核 A02 及跨前后端的桥接契约。
- **实际变更**　`MemberRepository` 与 `DesktopActiveSessionReader` 查询活跃房间、频道中处于 `available` 或 `busy` 的绑定。`AcpRuntimeAdapter` 和 `RuntimeRouter` 汇总存活 worker，路由器同时记录未绑定 worker 所属运行时。`DesktopExitSessionService` 去重后在逐会话锁内调用驱动，`session_not_found` 记 warning 并视为已关闭。短写事务将成功关闭会话的活跃绑定写为 `offline`，并发布相应的成员与会话变更事件。DB 回写失败记录为 `session_offline_update_failed`，允许用户选择强制退出。
- **桥接与范围**　`DesktopExitBridge` 以 `js_api` 接入。无活跃会话时直接放行。有活跃会话时后台调用 `window.__confluaRequestDesktopExit({activeSessionCount})`，JS 未加载、缺少处理器或执行失败时走原生确认。页面未就绪分支也在后台执行原生确认，确认后异步销毁窗口，原因是 Cocoa 的原生对话框实现须调度到 UI 线程并同步等待。`confirm_exit`、`force_exit` 与 `cancel_exit` 的 JSON 字段与共享契约 2 一致。T02 变更限于本任务获准的 Python 文件、对应测试和本文。
- **验收证据**　`tests/unit/application/test_desktop_exit.py` 使用 SQLite 验证活跃查询过滤、去重、逐会话锁、RPC 前无 SQLite 写锁、缺失会话识别、仅回写活跃绑定与结构化失败。`tests/unit/bootstrap/test_desktop.py` 验证无活跃免确认、异步 JS 与原生兜底、取消后可重新关闭、离线通知分支、部分失败及强制退出。ACP 和 Router 单测验证排除已失活 worker、会话 ID 去重和未绑定 worker 的关闭路由。
- **版本**　Git 基线 `45a241030e13a29618aebfe696ffd12eaba7351c`，交付位置 `d:/sourcecodes/mywork/conflua`。仅 T02 的 9 个生产文件与 4 个测试文件对基线的差异为 `+800/-60`，按同一 PowerShell 会话执行 `git diff --binary 45a2410 -- @taskPaths | git hash-object --stdin` 得到 `b08c7bbee12dc875606ce4bae1bdd1078db31fdf`。`@taskPaths` 为本任务范围内的变更路径，含 `tests/unit/infrastructure/acp/test_acp_adapter.py` 与 `tests/unit/infrastructure/runtimes/test_router.py`。本文单独落盘，版本核对以此范围为准。
- **检查与修复**　在仓库根目录执行。修正首轮检查发现的测试夹具回调捕获、类型标注与格式问题后复跑，结果如下。
  - `uv run --locked --no-sync ruff check .` 通过。
  - `uv run --locked --no-sync ruff format --check .` 通过，634 个文件格式正确。
  - `uv run --locked --no-sync mypy src tests migrations` 通过，检查 328 个源文件。
  - `uv run --locked --no-sync pytest -q tests/unit/application/test_desktop_exit.py tests/unit/bootstrap/test_desktop.py tests/unit/infrastructure/acp/test_acp_adapter.py tests/unit/infrastructure/runtimes/test_router.py` 通过，40 项。
  - `uv run --locked --no-sync pytest -q tests/integration/test_query_scoping.py` 通过，11 项。
  - T02 路径范围内的 `git diff --check` 通过。
- **未完成项与风险**　T02 实现暂无阻塞。PyWebView 时序用测试替身验证，EdgeChromium 与 Cocoa 实窗未手测。窗口销毁在线程中延迟 100 毫秒，为 PyWebView 回传成功结果留出时间。ACP 关闭沿用现有驱动语义，远端 `session/close` 尽力调用，本地托管 worker 随后停止。全量回归与打包界面验收由 T04 统筹。

### Verification fix / 验证修复交付（`DERD-20261130-T02-02`）

- **交付**　`T02` / `DERD-20261130-T02-02` / 方案修订 `1`，执行者为开发-AGY-2（`0SCWHVZMW01WT`）。依据 `T04` 发现 1 与总计划（修订 `1`）授权，针对 `DesktopExitBridge.force_exit()` 在 `confirm_exit()` 挂起期间被 `_exit_in_progress` 阻断的问题完成修复并提交架构复核。
- **实际变更与范围**　仅修改授权范围内的 `src/conflua/bootstrap/desktop.py`、`tests/unit/bootstrap/test_desktop.py` 与本文：
  - `src/conflua/bootstrap/desktop.py`：`DesktopExitBridge.force_exit()` 改为直接调用 `self._finish_exit(destroy=True)` 并返回 `{"status": "closing", "failures": []}`，不再调用 `_begin_exit()`，从而不被 `_exit_in_progress` 阻断；新增 `_is_close_confirmed()` 在锁下读取 `_close_confirmed`；`confirm_exit()` 在 `close_active_sessions()` 或 `_notify_offline()` 返回后若检测到 `self._is_close_confirmed()` 为 `True`，直接返回 `{"status": "closing", "failures": []}`，不再返回 `partial` 或重复调用 `_finish_exit()`。
  - `tests/unit/bootstrap/test_desktop.py`：新增参数化并发/挂起单测 `test_desktop_exit_bridge_force_exit_proceeds_while_confirm_exit_is_blocked`，覆盖 `close_sessions=True`（返回空列表与返回失败列表）和 `close_sessions=False`（`_notify_offline` 阻塞）三种场景，验证阻塞期间并发调用 `force_exit()` 立即返回 `closing`、`_on_closing()` 返回 `True`、`on_confirmed_close` 仅触发一次、`window.destroy()` 仅调度一次，释放阻塞后 `confirm_exit` 不抛错且返回 `closing`。
- **检查与证据**　在仓库根目录执行以下命令全部通过：
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）。
  - `uv run --locked --no-sync ruff format --check .`：通过（`634 files already formatted`）。
  - `uv run --locked --no-sync mypy src tests migrations`：通过（`Success: no issues found in 328 source files`）。
  - `uv run --locked --no-sync pytest tests/unit/application/test_desktop_exit.py tests/unit/bootstrap/test_desktop.py`：通过（`36 passed in 1.22s`，含新增 3 组参数化并发用例）。
  - `git diff --check -- src/conflua/bootstrap/desktop.py tests/unit/bootstrap/test_desktop.py`：通过（无空白错误）。
- **未完成项与风险**　无新增阻塞；真实 EdgeChromium/Cocoa 窗口与前端联合复验交由 `T04` 统筹。未执行 `git commit`/`git push`，未修改 `web/` 或 `T01` 文件。
