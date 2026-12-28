# Plan / 计划：rust-pg-channel-locks

最后修改时间: 2026-12-28 23:24:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261228-rust-pg-channel-locks.md`（`Accepted`）
- 验收标准：`A01`–`A07`；明确排除 `migrate_postgres` 并发 DDL 迁移锁。

## Technical decisions / 技术设计与决策

1. **PG 连接与写事务超时护栏（`crates/conflua-storage/src/pool.rs` & `repo/mod.rs`）**：
   - `PostgresPoolConfig` 增加 `idle_in_transaction_timeout_secs: u64`（默认 `60`），在 `open_postgres_pool_with_config` 的 `after_connect` 中执行 `SET search_path TO "<schema>"` 与 `SET idle_in_transaction_session_timeout = '<N>s'`。
   - 在 `crates/conflua-storage/src/repo/locks.rs`（或 `repo/mod.rs`）提供统一的 PG 写事务初始化辅助 `configure_pg_write_tx(tx)`：执行 `SET LOCAL lock_timeout = '30s'` 与 `SET LOCAL statement_timeout = '60s'`。
2. **有序行锁原语（严格防死锁全序）**：
   - Level 0（工作区）：`lock_workspace_pg(tx, workspace_identity)` → `SELECT pg_advisory_xact_lock(hashtextextended('conflua:workspace:' || current_schema() || ':' || $1, 0))`。
   - Level 1（房间）：`lock_room_pg(tx, room_id)` → `SELECT id FROM rooms WHERE id = $1 FOR NO KEY UPDATE`。
   - Level 2（频道）：`lock_channel_pg(tx, room_id, channel_id)` → `SELECT id FROM channels WHERE room_id = $1 AND id = $2 FOR NO KEY UPDATE`；`lock_channels_pg(tx, targets)` 去重并按 `(room_id, channel_id)` 升序加 `FOR NO KEY UPDATE`；`lock_room_channels_pg(tx, room_id)` 按 `(room_id, id)` 升序加 `FOR NO KEY UPDATE`。
   - SQLite 侧依靠 WAL + 短写事务（`BEGIN IMMEDIATE`）串行化写操作，行锁原语在 SQLite 上为空操作。
3. **短事务 `dispatch_leases` 租约表与 `PostgresDispatchLease`**：
   - 在 `crates/conflua-runtimes/src/dispatch/lock.rs` 定义解耦端口 trait `PostgresLeaseStore: Send + Sync`：
     - `acquire_lease(&self, scope: &str, owner_id: &str, ttl_secs: f64) -> BoxFuture<Result<bool, String>>`
     - `renew_lease(&self, scope: &str, owner_id: &str, ttl_secs: f64) -> BoxFuture<Result<bool, String>>`
     - `release_lease(&self, scope: &str, owner_id: &str) -> BoxFuture<Result<(), String>>`
   - 新增 `PostgresDispatchLease` 实现 `DispatchLock`：
     - 默认 `scope = "dispatch"`、`lease_ttl_secs = 30.0`、`busy_log_interval = 30s`、`owner_id = format!("pid-{}-{}", std::process::id(), &uuid[..12])`；
     - 节流输出 contention 告警日志（仅记录 `schema`、`scope`、`error`，严禁输出 DSN/凭据）；
     - 保留 `FileDispatchLock` 给 SQLite，保留或标记清理旧 `PostgresDispatchLock`（如无外部引用直接精简或保留向后兼容单测）。
   - 在 `crates/conflua-storage/src/repo/leases.rs` 提供 `Storage` 的租约短事务方法（并在 `conflua-http` 中用极薄适配器实现 `PostgresLeaseStore`）：
     - 每次调用独立短事务：`SET LOCAL lock_timeout = '5s'`、`SET LOCAL statement_timeout = '10s'`；
     - SQL 与 `develop` `src/conflua/infrastructure/dispatch/lock.py` 完全一致：使用 `statement_timestamp()` 与 `make_interval(secs => $3)` 做 `INSERT ... ON CONFLICT (scope) DO UPDATE ... WHERE owner_id = EXCLUDED.owner_id OR expires_at <= statement_timestamp() RETURNING owner_id`、`UPDATE ... WHERE scope = $1 AND owner_id = $2 AND expires_at > statement_timestamp() RETURNING owner_id`、`DELETE ... WHERE scope = $1 AND owner_id = $2`。
4. **核心写路径单事务原子收口（`Storage` 新增/升级方法契约）**：
   - **发消息**：`Storage::publish_message_atomic(&self, room_id: &str, channel_id: &str, message: &mut Message) -> Result<PublishOutcome, DomainError>`（`PublishOutcome::Created(Message)` / `PublishOutcome::Existing(Message)`）——单事务内先锁频道 → 查 `publication_id` 幂等（命中直接返回 `Existing`）→ 查 `MAX(seq) + 1` → 插入 `messages`/`mentions`/`group_mentions`/`recipients`/`deliveries` → 同事务内插入 `room_events`（type=`"message"`）→ 提交！
   - **任务创建/更新/删除/清理**：
     - `Storage::create_task_atomic(&self, task: &mut Task) -> Result<Task, DomainError>`：单事务内锁频道 → 查 `MAX(seq) + 1` → 事务内读取现有任务并 `validate_task_graph` → 写入 `tasks` + `task_dependencies` → 提交。
     - `Storage::save_task`（更新路径）：单事务内锁频道 → 事务内读现有任务做 `validate_task_graph` → 更新 `tasks` + `task_dependencies` → 提交。
     - `Storage::delete_task` / `clear_tasks_atomic`：单事务内锁频道后软删。
   - **投递读优先探测与原子认领**：
     - `Storage::list_pending_delivery_channels(&self, excluded_sessions: &HashSet<String>) -> Result<Vec<(String, String)>, DomainError>`：轻量只读查询存在 `status = 'pending' AND is_deleted = false`（且 `target_session_id` 不在 `excluded_sessions`）的去重 `(room_id, channel_id)`，空闲时零写锁、不扫全库。
     - `Storage::claim_next_pending_delivery_in_channel(&self, room_id: &str, channel_id: &str, excluded_sessions: &HashSet<String>, now: DateTime<Utc>) -> Result<Option<ClaimedDeliveryRow>, DomainError>`：单事务内锁目标频道 → 找最早一条待投递记录及消息/发送者/接收者/工作目录/会话 runtime → 用条件更新 `UPDATE deliveries SET status = 'submitting', updated_at = ... WHERE room_id = ... AND channel_id = ... AND id = ... AND status = 'pending' AND is_deleted = false`（校验 `rows_affected == 1`）→ 提交返回！
     - `Storage::complete_delivery_atomic(&self, room_id: &str, channel_id: &str, message_id: &str, delivery: &Delivery) -> Result<(), DomainError>`：单事务内锁频道 → 更新 `deliveries` + 写 `room_events` → 提交。
   - **房间/频道/成员/分组加锁写**：
     - `insert_room` 单事务先 `lock_workspace_pg`；`update_room`/`delete_room` 先 `lock_room_pg`（`delete_room` 再 `lock_room_channels_pg`）；
     - `insert_channel` 先 `lock_room_pg`；`update_channel`/`delete_channel` 先 `lock_room_pg` 再 `lock_channel_pg`；
     - `insert_member`/`update_member`/`delete_member`、`insert_member_group`/`update_member_group`/`delete_member_group` 单事务内先 `lock_channel_pg`。
5. **PG 调度器接线与唤醒（`crates/conflua-http/src/runtime_adapter.rs`）**：
   - `start_live_runtimes` 读取 `storage.pool()`：
     - `DbPool::Sqlite(_)` → `FileDispatchLock`，`lock_verify_interval = 30s`；
     - `DbPool::Postgres(_)` → `PostgresDispatchLease`（基于 `Storage` 租约表适配器，`lease_ttl = 30s`），`lock_verify_interval = 10s`；
   - 保留 `runner.wake_handle()`（或在 `DeliveryRunner` 暴露 `wake_fn() -> Arc<dyn Fn() + Send + Sync>`）注入 `adapter.set_dispatcher_wake(...)`，发消息后立即唤醒调度器。

## Implementation steps / 实施步骤

1. **T01（存储底层与租约实现）**：完成 `conflua-storage` 超时护栏、有序行锁、`dispatch_leases` 短事务 SQL、核心单事务原子方法，以及 `conflua-runtimes` `PostgresDispatchLease` 与 `DeliveryRunner::wake_handle()`，补齐单元测试。
2. **T02（HTTP 路由与 PG 调度接线）**：在 `conflua-http` 接通 PG `DeliveryRunner` + `wake_dispatcher`、切换 `StorageDeliveryCoordinator` 为读优先轻探测 + 原子认领、切换 `messages`/`tasks`/`rooms`/`members` 路由到新单事务原子接口。
3. **T03（独立验收与验证）**：独立审阅全量 `git diff`，运行 Rust 质量门禁、SQLite 并发/契约回归测试，按需核验 PG SQL 语义，补齐 `docs/verification/20261228-rust-pg-channel-locks.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1；工作目录 `/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基线 `1a5ac054`）；用户 2026-12-28 22:52 直接授权，协作频道 `0SNXFESNM0CAB`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T1 | `docs/task/20261228-rust-pg-channel-locks/T01-storage-locks-and-pg-lease.md` | 无 | `conflua-storage` 行锁/单事务/租约/超时 + `conflua-runtimes` `PostgresDispatchLease` 与唤醒句柄 + 单测（A01–A06） |
| T02 | T2 | `docs/task/20261228-rust-pg-channel-locks/T02-http-write-paths-and-pg-dispatcher.md` | T01 | `conflua-http` PG 调度器接线、读优先原子 `StorageDeliveryCoordinator` 与全路由单事务切换（A01, A04, A05, A07） |
| T03 | T3 | `docs/task/20261228-rust-pg-channel-locks/T03-verification-and-review.md` | T02 | 独立 Diff 审查、全量检查门禁与契约验收报告（A01–A07） |

- 集成顺序与责任：`T01` → 主责（统筹）审查真实 diff 验收 → `T02` → 主责审查真实 diff 验收 → `T03` 独立复核与门禁验收 → 主责汇总写入验证文档并向用户交付。

## Checks and review / 检查与审查记录

- **T01（T1）**：`Rust后端开发` 完成交付，主责逐行审阅真实 `git diff` 通过（`done`）。
- **T02（T2）**：`Rust后端开发` 完成交付，主责审阅真实 `git diff` 并运行 `cargo test -p conflua-http --locked --quiet` 通过（`done`）。
- **T03（T3）**：`验收测试` 独立只读审查全量真实 `git diff` 并实跑 `git diff --check`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`（196 passed）、`cargo build -p conflua-cli -p conflua-server --locked` 及契约回归（9 passed），`A01`–`A07` 全部通过（`done`）。
- **收口验证文档**：`docs/verification/20261228-rust-pg-channel-locks.md`（`Accepted`）。
