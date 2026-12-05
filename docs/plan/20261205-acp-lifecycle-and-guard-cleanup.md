# Plan / 计划：修复单实例下 ACP 会话生命周期竞态与纯 DB 写锁误用

最后修改时间: 2026-12-05 13:02:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:52` 授权闭环修复。当前工作区基线：`0722597`。

## Intent basis / 意图依据

- [意图](../intent/20261205-acp-lifecycle-and-guard-cleanup.md) A01–A04；频道 `0SEAGZ6R8008V` 消息 `seq:52`。

## Technical decisions / 技术设计与决策

1. **`AcpRuntimeAdapter` 按会话生命周期互斥与原子快照（`src/conflua/infrastructure/acp/adapter.py`）**：
   - 新增 `self._session_locks: dict[str, Lock] = {}` 与 `_session_lock(self, session_id: str) -> Lock`（在 `self._lock` 保护下 `setdefault`，避免删除锁引发等待线程竞态）。
   - 新增静态方法 `_live_snapshot(worker: ManagedAcpSession | None) -> SessionInfo | None`：单次调用 `worker.snapshot()`，仅当 `snapshot.status != "unavailable"` 时返回，否则返回 `None`。
   - `_ensure_worker(session_id, cwd)`：快速路径检查存活 worker；未命中时进入 `with self._session_lock(session_id):` 二次检查后再 `_open_worker`，彻底串行化同会话打开，避免并发启动双子进程。
   - `resume_session(session_id, cwd)`：快速路径调用 `_live_snapshot`；未命中时进入 `with self._session_lock(session_id):` 二次检查，仍未存活再 `_find_summary` + `_open_worker`。
   - `close_session(session_id)`：在 `with self._session_lock(session_id):` 内弹出并关闭 worker，与打开/恢复互斥。
   - `create_session`：分配 `session_id` 后在 `with self._session_lock(session_id):` 内 `_open_worker`。
   - `list_sessions`、`find_session`、`inspect_sessions`、`connected_sessions` 全部改为使用 `_live_snapshot(worker)`，消除 `is_alive → snapshot()` 间进程退出闪现 `unavailable` 的微竞态。
2. **`ManagedAcpSession` 空闲断连即时通知（`src/conflua/infrastructure/acp/session.py`）**：
   - `_on_rpc_closed` 清理 `_sending_prompts` / `_pending_prompts` 并通知等待者后，无条件调用 `self._notify_activity_change()`，与 `ManagedClaudeSession` 对齐。
3. **移除纯 DB 短写上的 `guard.room`（`src/conflua/application/tasks/service.py`、`src/conflua/application/members/groups.py`）**：
   - `TaskService.create/update/delete/clear` 与 `MemberGroupService.create/update/delete` 将 `with self.guard.room(room_id), self.scope.write() as repos:` 改为 `with self.scope.write() as repos:`。
   - 保留 `TaskService` / `MemberGroupService` 构造函数签名不变，保持 `ChannelService` 与 `RoomService` 中涉及目录/Worktree/删除的 `guard.room` 逻辑不变。
4. **单元测试（遵循 `tests/README.md`）**：
   - `tests/unit/infrastructure/acp/test_acp_adapter.py`：新增并发 `_ensure_worker` / `resume_session` 仅打开一次子进程、以及 worker 断连后 `inspect_sessions` 回落 `offline` 不返回 `unavailable` 的正向用例。
   - `tests/unit/infrastructure/acp/test_rpc_and_session.py`：新增空闲 `ManagedAcpSession` 在 RPC 断开时触发 `on_activity_change` 的正向用例。
   - `tests/unit/application/test_task_service.py`、`tests/unit/application/test_member_groups.py`：补充验证任务与分组写操作不调用 `operation_guard.room`。

## Implementation steps / 实施步骤

1. 修改 `src/conflua/infrastructure/acp/session.py` 与 `src/conflua/infrastructure/acp/adapter.py`。
2. 修改 `src/conflua/application/tasks/service.py` 与 `src/conflua/application/members/groups.py`。
3. 补充对应单元测试并运行 `mypy`、`ruff`、`pytest` 与 `git diff --check`。
4. 生成验证文档 `docs/verification/20261205-acp-lifecycle-and-guard-cleanup.md`，更新频道任务 `T4` 状态并回报。

## Tasks and coordination / 子任务与协调

小变更在本计划直接闭环，不拆分子任务。

- 权威协调根与主责：`D:/SourceCodes/mywork/conflua`，主责：高级开发（`0SEAH776803K0`）。
- 阶段授权：频道 `0SEAGZ6R8008V` 消息 `seq:52`。
- 频道任务：`T4`（`0SECB9QP401YJ`）。

## Checks and review / 检查与审查记录

2026-12-05，高级开发（`0SEAH776803K0`）在工作区 `D:\SourceCodes\mywork\conflua`（基线 `0722597`）完成实施与回归验证，详见[验证记录](../verification/20261205-acp-lifecycle-and-guard-cleanup.md)。

- 门禁结果：`mypy src tests`（343 文件）、`mypy migrations`（8 文件）、`ruff check .`、`ruff format --check .`（769 文件）、`pytest`（800 passed in 13.55s）与 `git diff --check -- src tests` 全部通过；未改动 `web/`，未执行前端检查与 Git 提交。
