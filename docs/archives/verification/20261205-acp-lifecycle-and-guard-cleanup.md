# Verification / 验证：修复单实例下 ACP 会话生命周期竞态与纯 DB 写锁误用

最后修改时间: 2026-12-05 13:07:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:52` 授权记录并克制修复。

## Scope and integration / 范围与集成

- 与 [意图](../intent/20261205-acp-lifecycle-and-guard-cleanup.md) 及 [计划](../plan/20261205-acp-lifecycle-and-guard-cleanup.md) 严格对齐，未扩展至多实例锁或数据库迁移。
- 实际代码与测试改动（8 个文件，+246 / -109 行）：
  - `src/conflua/infrastructure/acp/adapter.py`：引入 `_session_locks` / `_session_lock(session_id)` 保护 `_ensure_worker`、`resume_session`、`create_session`、`close_session`；统一通过 `_live_snapshot(worker)` 消除 `is_alive → snapshot()` 瞬时 `unavailable` 竞态。
  - `src/conflua/infrastructure/acp/session.py`：`_on_rpc_closed` 断连后无条件调用 `_notify_activity_change()`。
  - `src/conflua/application/tasks/service.py`、`src/conflua/application/members/groups.py`：移除纯 DB 短写上的 `self.guard.room(room_id)`，交由 `self.scope.write()` 事务锁串行排队。
  - `tests/unit/infrastructure/acp/test_acp_adapter.py`、`test_rpc_and_session.py`、`tests/unit/application/test_task_service.py`、`test_member_groups.py`：补充并发打开复用、断连回落 `offline`、空闲断连立即通知以及不调用 `operation_guard.room` 的正向单元测试。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_acp_runtime_adapter_serializes_concurrent_open_and_falls_back_to_offline` 验证 `resume_session` 与 `submit` 并发唤醒同一 `session_id` 时仅启动 1 次子进程并共同复用。 |
| A02 | 通过 | `test_managed_acp_idle_disconnect_notifies_activity_change` 验证空闲断开立即触发回调；`test_acp_runtime_adapter_serializes_concurrent_open_and_falls_back_to_offline` 验证 worker 断连后 `inspect_sessions`/`find_session` 返回 `offline` 且 `connected_sessions` 为空。 |
| A03 | 通过 | `test_task_service.py` 与 `test_member_groups.py` 验证写操作不调用 `operation_guard.room`；`test_channel_service.py`（14 项）与 `test_room_service.py`（21 项）全量通过，既有房间/Worktree 保护未受影响。 |
| A04 | 通过 | 见下方检查结果；后端 `mypy`、`ruff`、`pytest`（800 项）全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（343 个源文件，0 issues） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 个源文件，0 issues） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（769 files already formatted） |
| `uv run --locked --no-sync pytest` | 通过（800 passed in 13.55s，清理壳层继承 `CONFLUA_SERVER__PORT` 后执行） |
| `git diff --check -- src tests` | 通过（无空白/行尾问题） |
| 前端检查与测试（`web/`） | 未运行（本次变更不涉及 `web/`） |

## Risks and conclusion / 风险与结论

- 符合预期，可交付。
- 未执行 Git 提交（工作区另有无关的 `20261204-remote-mobile-access` 草稿未触碰）；运行中的 Conflua 服务需重启加载本次后端修复。
- 建议提交信息：`fix(acp): serialize session worker lifecycle and drop redundant db room guards`
