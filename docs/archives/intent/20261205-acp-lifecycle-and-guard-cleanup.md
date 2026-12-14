# Intent / 意图：修复单实例下 ACP 会话生命周期竞态与纯 DB 写锁误用

最后修改时间: 2026-12-05 13:02:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:52` 授权记录并克制修复，不发散。

## Background and goals / 背景与目标

- 排查 Antigravity 成员在线状态在「忙碌 ↔ 离线」间抖动时，确认现场抖动由本机多个 Conflua 实例共连同一 PostgreSQL 库引起；在回归单实例视角复核状态实现与锁实现后，识别出两处真实、明确、范围极小的单实例缺陷：
  1. **`AcpRuntimeAdapter` / `ManagedAcpSession` 并发与状态边界缺陷**：
     - `_ensure_worker`、`resume_session`、`close_session` 缺少按 `session_id` 的生命周期互斥锁，当后台 `submit()` 与前端 `resume` / `model_catalog` 并发唤醒同一离线会话时，会同时拉起两个子进程，后完成者直接关闭前一个连接。
     - `ManagedAcpSession._on_rpc_closed` 仅在 `had_prompts == True` 时触发活动刷新，空闲 ACP 会话意外断连需延迟等待 5 秒轮询。
     - `AcpRuntimeAdapter` 多处先查 `worker.is_alive` 再调 `worker.snapshot()`，子进程在两行间退出会瞬时返回 `unavailable`（映射为 `unknown`）。
  2. **纯 DB 短写误套非阻塞文件锁 `guard.room`**：
     - `TaskService`（`create`/`update`/`delete`/`clear`）与 `MemberGroupService`（`create`/`update`/`delete`）均为纯数据库短写事务，数据库层已有写事务锁（SQLite `BEGIN IMMEDIATE` / PostgreSQL `pg_advisory_xact_lock`）保证串行；外层套用非阻塞快失败文件锁 `guard.room` 会导致同房间高频并发短写无故返回 HTTP 409 `channel_operation_busy`。

## Scope / 范围

- **本次修复范围（严格克制）**：
  - `src/conflua/infrastructure/acp/adapter.py`：引入按 `session_id` 的进程内互斥锁保护 `_ensure_worker`、`resume_session`、`create_session`、`close_session`；统一用单次原子 `_live_snapshot(worker)` 消除 `is_alive → snapshot` 竞态。
  - `src/conflua/infrastructure/acp/session.py`：`_on_rpc_closed` 断连时无条件触发 `_notify_activity_change()`。
  - `src/conflua/application/tasks/service.py`、`src/conflua/application/members/groups.py`：移除纯 DB 写路径上的 `self.guard.room(room_id)` 包裹，由 `self.scope.write()` 事务锁自然排队；保持房间/频道结构与 Worktree 生命周期（`ChannelService`、`RoomService`）及会话外部操作（`MemberService.guard.session`）的既有锁不变。
  - 对应单元测试补充（遵循 `tests/README.md` 正向测试准入原则）。
- **明确不在本轮范围**：
  - 不改造多实例共享 PostgreSQL 架构、不引入分布式锁/心跳租约/新表或数据库迁移、不修改 `DeliveryRunner` 或 `SubmitterLock`、不改动前端 UI。

## Acceptance criteria / 验收标准

- A01：对同一 `session_id` 并发调用 `AcpRuntimeAdapter._ensure_worker` / `resume_session` 时，只启动一次 ACP 子进程并复用同一活跃 worker，不会重复启动并互杀。
- A02：空闲状态的 `ManagedAcpSession` 在底层 RPC 断开时立即触发 `on_activity_change` 回调；当已存储 worker 处于 `unavailable` 时，`list_sessions` / `find_session` / `inspect_sessions` / `connected_sessions` 不会向外暴露 `status="unavailable"`。
- A03：`TaskService` 与 `MemberGroupService` 的写操作不再获取非阻塞 `guard.room`，仅通过 `scope.write()` 完成写入；`ChannelService` 与 `RoomService` 的房间级保护保持不变。
- A04：后端 `mypy`、`ruff` 与全量 `pytest` 通过，无新增不合规测试入口。

## Workload and decomposition / 工作量与拆分

- 涉及 4 个核心源码文件及对应单元测试，改动小且边界清晰，采用单一计划直接闭环，不拆分子任务。

## Questions and decisions / 未决问题与决定

- **2026-12-05（频道 `0SEAGZ6R8008V` `seq:50`–`seq:52`）**：用户确认以单实例正确性为边界，记录并克制修复上述两处问题，不做多实例大改造。

## Risks and review / 风险与审查记录

- 保持 `TaskService` 和 `MemberGroupService` 的构造函数参数兼容（保留 `guard` 参数避免波及无关调用方与历史测试），仅去掉方法内多余的 `with self.guard.room(room_id)`，将改动面压到最小。
