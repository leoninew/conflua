# Task / 子任务 T03：application-channel-locking

最后修改时间: 2026-12-28 09:14:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-channel-scoped-db-locks.md](../../intent/20261228-channel-scoped-db-locks.md)
  - 计划：[20261228-channel-scoped-db-locks.md](../../plan/20261228-channel-scoped-db-locks.md)（修订 1）
  - 频道任务：`T4`（负责人：`开发-持久化`）
- **交付目标与验收**：对应 `A03`、`A06`（应用层锁序与投递空闲只读测试部分）。
  1. 在 `src/conflua/application/persistence.py` 落地统一写锁编排助手：
     - 扩展 `resolve_channel(..., lock: bool = False)`、`resolve_active_channel(..., lock: bool = False)`、`load_room_state(..., lock: bool = False)`：`lock=True` 时先解析 `target_id` 并立即调用 `repos.channels.lock(room_id, target_id)`，再读取可变频道/成员/会话状态。
     - 新增 `lock_room_session_channels(repos, room_id, session_ids, *, include_channel_ids=()) -> None` 与 `lock_active_session_channels(repos, session_ids, *, include_targets=()) -> None`，确保修改会话或可能向多频道触发 `record_session_changes` / `save_observation_and_emit` 之前，按升序锁定所有受影响 `(room_id, channel_id)`。
  2. 严格按全序锁序（`Level 0 工作区 -> Level 1 rooms -> Level 2 升序 channels -> Level 3 子表`）改造全部应用层写服务：
     - `messages/service.py`（`post_in_scope`、`delete_message`、`_clear_scoped_queue`）
     - `tasks/service.py`（`_tasks(..., active_only=True, lock=True)` 覆盖 `create`/`update`/`delete`/`clear`）
     - `members/groups.py`（`create`/`update` 单频道加锁；`delete` 按可能被移除成员的会话集合先升序锁定关联频道）
     - `rooms/service.py`（`create_room` 先 `lock_workspace`；`update_room` 按需 `lock_workspace` → `rooms.lock` → `channels.lock`；`delete_room` `rooms.lock` → `channels.lock_room_channels`；`clear_room` 按受影响会话锁定关联频道）
     - `channels/service.py`（`create` worktree 先 `lock_workspace` → `rooms.lock` → `channels.lock_room_channels` 并复核工作区可用性；`update`/`delete`/`unarchive`/`archive` `rooms.lock` → `channels.lock_room_channels`）
     - `members/service.py`（`update_member` 迁移走 `rooms.lock` → `channels.lock_room_channels`，非迁移单频道加锁；`_create_member`/`_bind`/`unbind`/`delete_member` 按受影响会话通过 `lock_room_session_channels` 加锁）
     - `members/sessions.py`（`_record_closed_sessions_offline`、`rename_session`、`resume`、`close_member_session`、`_sync_session_model`）
     - `members/presence.py`（`record_observations`、`refresh_session_presence`）
     - `desktop/service.py`（`_mark_closed_sessions_offline`、`discard_pending`）
     - `delivery/service.py`（`claim_delivery`/`claim_activation_work` 先 `scope.read()` 扫描候选，无候选零写事务零锁，有候选再开短 `scope.write()` 锁单频道并复核 `can_dispatch_delivery` 与 `not has_submitting_for_session`；`complete` 锁单频道；`_claim_activation_if_dispatchable`/`_write_note`/`observe`/`_observe_queue`/`recover` 先定位目标频道，为空跳过写事务，非空按升序锁受影响频道后更新）
     - 确认 `context/service.py` 保持不抢占频道排他写锁。
  3. 同步更新 `tests/unit/application/conftest.py`、`tests/unit/application/test_delivery_actions.py` 并新增 `tests/unit/application/test_channel_locking.py`，显式验证关键写路径的锁调用顺序（含 `workspace -> room -> channels`、`lock_many` 跨频道升序、`claim_delivery`/`claim_activation_work`/`recover` 空闲不开启写事务、`claim_delivery` 锁后复核 session busy 与渠道可用性）。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（`T2`）完成并提供 `RoomRepository` / `ChannelRepository` / `DeliveryRepository` 新增锁与定位端口实现。
  - 严格可写文件边界（禁止修改 `migrations/*`、`infrastructure/persistence/*`、`infrastructure/dispatch/*`）：
    - `src/conflua/application/persistence.py`
    - `src/conflua/application/messages/service.py`
    - `src/conflua/application/tasks/service.py`
    - `src/conflua/application/members/groups.py`
    - `src/conflua/application/members/service.py`
    - `src/conflua/application/members/sessions.py`
    - `src/conflua/application/members/presence.py`
    - `src/conflua/application/rooms/service.py`
    - `src/conflua/application/channels/service.py`
    - `src/conflua/application/delivery/service.py`
    - `src/conflua/application/desktop/service.py`
    - `tests/unit/application/conftest.py`
    - `tests/unit/application/test_delivery_actions.py`
    - `tests/unit/application/test_channel_locking.py`（新建）
    - 本任务文档 `docs/task/20261228-channel-scoped-db-locks/T03-application-channel-locking.md`（交付证据段）
- **实施步骤与检查入口**：
  1. 核对 `T01` 交付的端口签名并先改造 `application/persistence.py`。
  2. 逐服务改造所有写路径，特别确认在 `READ COMMITTED` 下“先加锁、再读取可变状态并校验、再写库/写事件”的顺序，以及同一事务内绝不逆序追加频道锁。
  3. 更新既有应用层单测并新增 `test_channel_locking.py`。
  4. 定向检查与全量单测：
     - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
     - `uv run --locked --no-sync ruff check src/conflua/application tests/unit/application`
     - `uv run --locked --no-sync ruff format --check src/conflua/application tests/unit/application`
     - `uv run --locked --no-sync mypy src tests`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `dbcd7e66`（叠加已验收 `T01`/`T02` 及 `test_schema_audit.py` 改动）；未执行 `git commit` / `git push`。未触碰 `migrations/*`、`infrastructure/persistence/*`、`infrastructure/dispatch/*`。
- 实际变更与偏差：
  - `src/conflua/application/persistence.py`：为 `resolve_channel`、`resolve_active_channel`、`load_room_state` 增加 `lock: bool = False`（`lock=True` 时先 `repos.rooms.room(room_id)` 与解析 `target_id`，立即 `repos.channels.lock(room.id, target_id)` 再读取 `channel`/`members`/`sessions`）；新增 `lock_room_session_channels` 与 `lock_active_session_channels`（基于 `same_session_id` 双向匹配，通过 `repos.channels.lock_many(sorted(targets))` 一次性升序加锁）。
  - 全量应用层写服务严格遵循 `Level 0 工作区 -> Level 1 rooms -> Level 2 升序 channels -> Level 3 子表` 锁序：
    - `messages/service.py`（`post_in_scope`、`delete_message`、`_clear_scoped_queue`）与 `tasks/service.py`（`_tasks(..., active_only=True, lock=True)` 覆盖 `create`/`update`/`delete`/`clear`）：单频道加锁。
    - `members/groups.py`：`create`/`update` 单频道加锁；`delete` 预读子树涉及会话并通过 `lock_room_session_channels` 升序锁目标及关联频道后再 `load_room_state`。
    - `rooms/service.py`：`create_room` 先 `lock_workspace`；`update_room` 按需 `lock_workspace` → `rooms.lock` → `channels.lock`；`delete_room` `rooms.lock` → `channels.lock_room_channels`；`clear_room` 按受影响会话集合调 `lock_room_session_channels`。
    - `channels/service.py`：`create` worktree 先 `lock_workspace` → `rooms.lock` → `channels.lock_room_channels` 并在写事务内复核 `channel_exists` 与 `ensure_workspace_available`；`update`/`delete`/`unarchive`/`archive` 均 `rooms.lock` → `channels.lock_room_channels`。
    - `members/service.py`：`update_member` 迁移走 `rooms.lock` → `channels.lock_room_channels`，同频道非迁移改名/改组走单频道 `lock=True`，纯 `session_name` 维持 `scope.read()`；`_create_member`（有 `info` 时）、`_bind`、`unbind`、`delete_member` 通过 `lock_room_session_channels` 加锁（`_create_member` 无 `info` 时单频道加锁）。
    - `members/sessions.py`（`_record_closed_sessions_offline`、`rename_session`、`resume`、`close_member_session`、`_sync_session_model`）、`members/presence.py`（`record_observations`、`refresh_session_presence`）、`desktop/service.py`（`_mark_closed_sessions_offline`、`discard_pending`）：均在写表/追加事件前一次性升序锁定全部受影响 `(room_id, channel_id)`。
    - `delivery/service.py`：`claim_delivery` / `claim_activation_work` 先 `scope.read()` 扫候选，无候选直接返回 `None`（零写事务零锁），有候选时逐个开短 `scope.write()` 锁单频道并复核 `can_dispatch_delivery` 与 `not has_submitting_for_session`；`complete` 写事务开头锁单频道；`_claim_activation_if_dispatchable`（未知目标先只读定位再锁单频道复核）、`_write_note`、`observe`、`_observe_queue`、`recover` 先通过 `channels_by_client_messages` / `recovery_channels` 只读定位，为空不开启写事务，非空则 `lock_many` 后更新。
    - `context/service.py` 确认保持纯追加 TSID 审计记录，不抢占频道排他写锁。
  - 测试更新：`tests/unit/application/conftest.py`、`tests/unit/application/test_delivery_actions.py`、新建 `tests/unit/application/test_channel_locking.py`（8 条锁序、跨频道升序、`same_session_id`、空闲只读与锁后复核测试）。
  - 范围外同步说明（1 处 4 行）：`tests/unit/application/test_member_binding.py:306` 原断言 `active_bindings_in_room.assert_called_once_with("conflua")`，因 `candidates()` 内 `record_observations()` 写事务调用一次用于 `lock_room_session_channels`，随后的 `session_joined_channels()` 读事务调用一次，已对齐为 `[call("conflua"), call("conflua")]`。
- 检查结果（均已通过，退出码 0）：
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`（首次全量跑 1705 passed / 6 failed，失败仅限新建 `test_channel_locking.py` 的 4 处 mock 输入与 `test_member_binding.py` 上述断言；修复后复跑 `tests/unit/application tests/integration` → `390 passed in 18.72s`，且未修改任何其他目录代码）
  - `uv run --locked --no-sync ruff check src/conflua/application tests/unit/application` → `All checks passed!`
  - `uv run --locked --no-sync ruff format --check src/conflua/application tests/unit/application` → `133 files already formatted`
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 540 source files`
  - `git diff --check` → 通过
- 风险与阻塞：无阻塞。本机未直连外部 PostgreSQL 实机进行并发压测；应用层锁序与空闲只读逻辑已由单测与内存 SQLite 集成测试覆盖，待 `T04` 独立审查与全仓复验。
