# Task / 子任务 T01：storage-locks-and-pg-lease

最后修改时间: 2026-12-28 23:08:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：`docs/intent/20261228-rust-pg-channel-locks.md`、`docs/plan/20261228-rust-pg-channel-locks.md`（Rev 1，频道任务 `T1`）
- 交付目标与验收：交付 `conflua-storage` 有序行锁、PG 超时护栏、`dispatch_leases` 短事务租约 SQL、核心单事务原子方法，以及 `conflua-runtimes` `PostgresDispatchLease` 与 `DeliveryRunner` 唤醒句柄（覆盖 `A01`、`A02`、`A03`、`A04`、`A05`、`A06`）。
- 可写范围与前置依赖：
  - 可写文件：`crates/conflua-storage/`、`crates/conflua-runtimes/src/dispatch/`（不得修改 `crates/conflua-http/`、`migrations/`、前端文件，也不得修改 `migrate_postgres` 加迁移锁）。
  - 前置依赖：无。
- 实施步骤与检查入口：
  1. `crates/conflua-storage/src/pool.rs`：`PostgresPoolConfig` 增加 `idle_in_transaction_timeout_secs: u64`（默认 `60`），在 `after_connect` 同时执行 `SET search_path TO "<schema>"` 和 `SET idle_in_transaction_session_timeout = '<N>s'`；确保 SQLite `begin_write` 支持短写事务。
  2. `crates/conflua-storage/src/repo/`：
     - 新增行锁与写事务超时辅助（PG 写事务执行 `SET LOCAL lock_timeout = '30s'`、`SET LOCAL statement_timeout = '60s'`；提供 `lock_workspace_pg`、`lock_room_pg`、`lock_channel_pg`、`lock_channels_pg`、`lock_room_channels_pg`，严格按 `workspace → room → sorted (room_id, channel_id)` 锁序）。
     - 新增 `dispatch_leases` 租约仓库方法（`acquire_dispatch_lease`、`renew_dispatch_lease`、`release_dispatch_lease`，短事务内先 `SET LOCAL lock_timeout = '5s'`、`SET LOCAL statement_timeout = '10s'`，SQL 对齐 `develop` `lock.py` 的 `statement_timestamp()` + `make_interval(secs => $3)`；同时提供 SQLite 侧测试友好支持或明确 PG 分支）。
     - 在 `repo/messages.rs` 新增：
       - `publish_message_atomic(room_id, channel_id, message)`：单事务锁频道 + `publication_id` 幂等检查 + `MAX(seq)+1` + 插入消息/提及/投递 + 同事务写 `room_events`；
       - `list_pending_delivery_channels(excluded_sessions)`：只读轻量查询存在 `pending` 投递的 `(room_id, channel_id)`；
       - `claim_next_pending_delivery_in_channel(room_id, channel_id, excluded_sessions, now)`：单事务锁频道 + 原子条件更新 `WHERE status = 'pending' AND is_deleted = false` 返回认领载荷（含消息正文/seq/发送者/接收者/cwd/session runtime/delivery）；
       - `complete_delivery_atomic(room_id, channel_id, message_id, delivery)`：单事务锁频道 + 更新 `deliveries` + 写 `room_events`。
     - 在 `repo/tasks.rs` 新增/升级 `create_task_atomic`（单事务锁频道 + `MAX(seq)+1` + 事务内 `validate_task_graph` + 写入）、升级 `save_task` / `delete_task` / 新增 `clear_tasks_atomic` 在单事务内锁频道执行。
     - 在 `repo/rooms.rs` 为 `insert_room`（锁工作区）、`update_room`/`delete_room`（锁房间/房间频道）、`insert_channel`/`update_channel`/`delete_channel`（锁房间+频道）、`insert/update/delete_member` 及 `member_group`（锁频道）补齐 PG 单事务行锁。
  3. `crates/conflua-runtimes/src/dispatch/lock.rs` & `scheduler.rs`：
     - 新增 `PostgresLeaseStore` trait 与 `PostgresDispatchLease`（实现 `DispatchLock`，默认 `scope="dispatch"`、`lease_ttl=30s`、`busy_log_interval=30s`，节流打印 busy 警告且不泄露凭据）。
     - 在 `DeliveryRunner` 暴露 `wake_handle(&self) -> Arc<dyn Fn() + Send + Sync>`（直接调用 `notify.notify_one()`）供上层接线。
  4. 补充单元测试（`PostgresDispatchLease` 获取/互斥/过期接管/续约/失锁/释放、`publish_message_atomic` 并发幂等与连续 seq、`create_task_atomic` 并发 seq 与环检测、`claim_next_pending_delivery_in_channel` 原子防重认领）。
  5. 必跑检查：`cargo fmt --all -- --check`、`cargo clippy -p conflua-storage -p conflua-runtimes --all-targets -- -D warnings`、`cargo test -p conflua-storage -p conflua-runtimes --locked`（并确认 `cargo check --workspace` 不破坏 `conflua-http`）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基线 `1a5ac054`，未提交）
- 实际变更与偏差：
  - `crates/conflua-storage/src/pool.rs`：`PostgresPoolConfig` 新增 `idle_in_transaction_timeout_secs: u64`（默认 `60`），`open_postgres_pool_with_config` 的 `after_connect` 同时执行 `SET search_path TO "<schema>"` 与 `SET idle_in_transaction_session_timeout = '<N>s'`；新增 `begin_sqlite_write`（`BEGIN IMMEDIATE`）。
  - `crates/conflua-storage/src/repo/locks.rs`（新增）：提供 PG 写事务超时护栏（`lock_timeout = '30s'`、`statement_timeout = '60s'`）、租约短事务超时护栏（`lock_timeout = '5s'`、`statement_timeout = '10s'`）以及严格按全序排列的行锁原语：`lock_workspace_pg`（Level 0）、`lock_room_pg`（Level 1）、`lock_channel_pg` / `lock_channels_pg` / `lock_room_channels_pg`（Level 2，升序 `(room_id, channel_id)` `FOR NO KEY UPDATE`）。
  - `crates/conflua-storage/src/repo/leases.rs`（新增）：实现 `Storage::{acquire_dispatch_lease, renew_dispatch_lease, release_dispatch_lease}`，PG 侧短事务采用 `SET LOCAL lock_timeout = '5s'`、`statement_timeout = '10s'` 及与 `develop` `lock.py` 一致的 `statement_timestamp()` + `make_interval(secs => $3)` SQL；SQLite 侧实现等价语义供本地端到端单测覆盖。
  - `crates/conflua-storage/src/repo/mod.rs` & `crates/conflua-storage/src/lib.rs`：`Storage::begin_uow` 切换为 SQLite `BEGIN IMMEDIATE` / PG 带超时护栏写事务；`UnitOfWork` 暴露 `lock_workspace` / `lock_room` / `lock_channel` / `lock_channels` / `lock_room_channels`（SQLite no-op）；导出 `PublishOutcome`、`ClaimedDeliveryRow`、`begin_sqlite_write`、`DEFAULT_POSTGRES_IDLE_IN_TRANSACTION_TIMEOUT_SECS`。
  - `crates/conflua-storage/src/repo/messages.rs`：新增 `publish_message_atomic`（单事务锁频道 + `publication_id` 幂等 + `MAX(seq)+1` + 插入消息/提及/投递 + `room_events`）、`list_pending_delivery_channels`（只读轻探测，排除 busy session 与 `excluded_sessions`）、`claim_next_pending_delivery_in_channel`（单事务锁频道 + `WHERE status = 'pending' AND is_deleted = false` 原子条件更新并返回 `ClaimedDeliveryRow`）、`complete_delivery_atomic`（单事务锁频道 + 更新 `deliveries` + 写 `room_events`）；既有写方法保留原签名并补齐单事务行锁/超时护栏。
  - `crates/conflua-storage/src/repo/tasks.rs`：新增 `create_task_atomic`、`clear_tasks_atomic`，升级 `save_task`、`delete_task` 为单事务内锁频道执行 DAG 校验、发号与软删重挂。
  - `crates/conflua-storage/src/repo/rooms.rs`：按严格锁序为 `insert_room`（Level 0）、`update_room`（Level 1）、`delete_room`（Level 1 → Level 2 升序频道）、`insert_channel`（Level 1）、`update_channel`/`delete_channel`（Level 1 → Level 2）、`upsert_session`（Level 1）及 `member` / `member_group` 写方法（Level 2）补齐单事务行锁与超时护栏。
  - `crates/conflua-runtimes/src/dispatch/lock.rs` & `mod.rs`：新增 `PostgresLeaseStore` trait、`PostgresDispatchLease`（默认 `scope = "dispatch"`、`lease_ttl_secs = 30.0`、`busy_log_interval = 30s`、默认 `owner_id = pid-<pid>-<tsid>`）、以及 `sanitize_lease_error`（脱敏 DSN/URL 凭据与 `password`/`sslpassword`/`sslkey` 键值，日志仅输出 `schema`、`scope`、脱敏 `error`）；保留旧 `PostgresDispatchLock` 确保向后兼容。
  - `crates/conflua-runtimes/src/dispatch/scheduler.rs`：新增 `DeliveryRunner::wake_handle(&self) -> Arc<dyn Fn() + Send + Sync>`；同步修复 `DeliveryRunner` 主循环 `tokio::select!` 等待时长未考虑 `pending_results` 最早 `complete_delay` 与 `next_lock_verify` 截止时间的问题，避免长 `poll_interval` 下唤醒后延迟执行 `complete`。
  - `crates/conflua-storage/tests/storage_integration.rs`：新增 `dispatch_leases`、`publish_message_atomic` 并发发号与幂等、`create_task_atomic` / `clear_tasks_atomic` 并发发号与 DAG 环检测、`list_pending_delivery_channels` + `claim_next_pending_delivery_in_channel` 并发防重认领 + `complete_delivery_atomic` 集成测试。
  - 偏差说明：无超范围变更；未修改 `crates/conflua-http/`、`migrations/`、前端及 `migrate_postgres`。
- 检查结果：
  - `cargo fmt --all -- --check`：通过（0 diff）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings，含 `conflua-http` / `conflua-server` / `conflua-cli` 全工作区验证）
  - `cargo test -p conflua-storage -p conflua-runtimes --locked`：通过（`conflua-runtimes` 38 passed；`conflua-storage` unit 18 passed + integration 6 passed；0 failed）
- 风险与阻塞：
  - 当前环境未直连独立 PostgreSQL 测试库，PG 专属语法（`FOR NO KEY UPDATE`、`UNNEST`、`hashtextextended`、`statement_timestamp()`、`make_interval(secs => $3)`、`SET LOCAL`、`SET idle_in_transaction_session_timeout`）已通过 SQL 契约单测与静态审查核对，SQLite 等价逻辑已完整实跑通过；PG 实库行为留待后续有独立测试 Schema 时补充验证（严禁触碰 `~/.conflua` 生产库）。
