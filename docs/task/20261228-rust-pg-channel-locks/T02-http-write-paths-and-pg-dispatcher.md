# Task / 子任务 T02：http-write-paths-and-pg-dispatcher

最后修改时间: 2026-12-28 23:15:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：`docs/intent/20261228-rust-pg-channel-locks.md`、`docs/plan/20261228-rust-pg-channel-locks.md`（Rev 1，频道任务 `T2`）
- 交付目标与验收：在 `conflua-http` 接通 PostgreSQL `DeliveryRunner`（使用 `PostgresDispatchLease` + `lock_verify_interval=10s`）、绑定 `wake_dispatcher`、将 `StorageDeliveryCoordinator` 改造为读优先轻探测 + 原子认领，并将 `messages`/`tasks`/`rooms`/`members` 写路由切换到 `T01` 提供的原子加锁方法（覆盖 `A01`、`A04`、`A05`、`A06`、`A07`）。
- 可写范围与前置依赖：
  - 可写文件：`crates/conflua-http/`、`crates/conflua-server/src/main.rs`（仅当需传 `schema` 给 `start_live_runtimes`）、`crates/conflua-cli/src/desktop_host.rs`（仅当需传 `schema` 给 `start_live_runtimes`）。
  - 前置依赖：`T01` 完成并经主责验收。
- 实施步骤与检查入口：
  1. `crates/conflua-http/src/runtime_adapter.rs`：
     - 实现薄适配器将 `Storage` 桥接到 `PostgresLeaseStore` trait。
     - `start_live_runtimes`（按需传入 `pg_schema: Option<String>` 或保留兼容封装）：`DbPool::Postgres` 时创建 `PostgresDispatchLease`（`ttl=30s`）并以 `lock_verify_interval = Duration::from_secs(10)` 启动 `DeliveryRunner`；`DbPool::Sqlite` 保持 `FileDispatchLock` 与 `30s` 校验间隔。
     - 将 `runner.wake_handle()` 注入 `adapter.set_dispatcher_wake(...)`，消除“发消息后干等轮询”的空窗。
     - 改造 `StorageDeliveryCoordinator::claim_delivery`：先调 `list_pending_delivery_channels(&excluded_sessions)` 轻探测，无待办直接返回 `Ok(None)`；有待办再调用 `claim_next_pending_delivery_in_channel(...)` 原子认领，并将 session runtime 注册到 `RuntimeManager`。
     - 改造 `StorageDeliveryCoordinator::complete` 调用 `complete_delivery_atomic`。
  2. `crates/conflua-http/src/routes/messages.rs`：
     - 切换 `publish_internal` 调用 `Storage::publish_message_atomic`，消除事务外 `next_message_seq`、`publication_id` 检查与独立 `append_room_event` 竞态；保持重复 `publication_id` 返回 `200 OK`、新建返回 `201 Created` 的既有 HTTP 契约。
  3. `crates/conflua-http/src/routes/tasks.rs`：
     - 切换 `create_task` 调用 `Storage::create_task_atomic`，`clear_tasks` 调用 `Storage::clear_tasks_atomic`，确保单事务频道锁下发号、环检测与清理无竞态。
  4. 核对 `crates/conflua-http/src/routes/rooms.rs` 与 `members.rs` 写路径，确保房间/频道/成员/分组均走 `T01` 已加锁的 `Storage` 写方法，不留事务外二次写空洞。
  5. 必跑检查：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、契约测试 `tests/contract/test_core_server_parity.py` 与 `tests/contract/test_runtimes_parity.py`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基于 T01 验收后工作区，未提交）
- 实际变更与偏差：
  - `crates/conflua-http/src/runtime_adapter.rs`：
    - 新增薄适配器 `StoragePostgresLeaseStore` 将 `Storage::{acquire_dispatch_lease, renew_dispatch_lease, release_dispatch_lease}` 桥接到 `PostgresLeaseStore` trait。
    - 保留 `start_live_runtimes` 向后兼容封装并新增 `start_live_runtimes_with_schema(..., pg_schema: Option<String>)`：`DbPool::Postgres` 模式接线 `PostgresDispatchLease`（`ttl = 30s`，schema 取自配置默认 `"public"`）并以 `lock_verify_interval = 10s` 启动 `DeliveryRunner`；`DbPool::Sqlite` 模式保持 `FileDispatchLock` 与 `lock_verify_interval = 30s`；两种后端均将 `runner.wake_handle()` 绑定到 `adapter.set_dispatcher_wake(...)`。
    - 改造 `StorageDeliveryCoordinator::claim_delivery`：先调 `Storage::list_pending_delivery_channels(excluded_sessions)` 只读轻探测，无待办直接返回 `Ok(None)`；有待办再调用 `Storage::claim_next_pending_delivery_in_channel(...)` 原子认领、注册 session runtime 到 `RuntimeManager`，并填充 `refer_message_seq` 与 `capabilities`。
    - 改造 `StorageDeliveryCoordinator::complete` 调用 `Storage::complete_delivery_atomic`，在单事务内锁频道更新 `deliveries` 并写入 `room_events`。
    - 补充 `StorageDeliveryCoordinator` 轻探测/原子认领/原子完成与 `start_live_runtimes_with_schema` 唤醒句柄注入单测。
  - `crates/conflua-http/src/routes/messages.rs`：`publish_internal` 切换为 `Storage::publish_message_atomic`，消除事务外 `next_message_seq` 与独立 `append_room_event` 竞态；保持重复 `publication_id` 返回 `200 OK`、新建返回 `201 Created` 并在含 `deliveries` 时触发 `wake_dispatcher()`；补充并发重复 `publication_id` 幂等单测。
  - `crates/conflua-http/src/routes/tasks.rs`：`create_task` 切换为 `Storage::create_task_atomic`，`clear_tasks` 切换为 `Storage::clear_tasks_atomic`；补充并发创建与原子清理单测。
  - `crates/conflua-http/src/routes/rooms.rs` & `crates/conflua-http/src/routes/members.rs`：全量核对房间/频道/成员/分组/会话/上下文写路径，均直接调用 T01 已补齐单事务有序行锁的 `Storage` 方法，无事务外二次写空洞（无需代码修改）。
  - `crates/conflua-server/src/main.rs` & `crates/conflua-cli/src/desktop_host.rs`：调用 `start_live_runtimes_with_schema` 传入实际配置的 `pg_schema`。
  - 偏差说明：无超范围变更；未修改 `migrations/`、前端、或 `crates/conflua-http/src/lib.rs`。
- 检查结果：
  - `cargo fmt --all -- --check`：通过（0 diff）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo test --workspace --locked`：通过（全工作区 196 tests passed, 0 failed；含 `conflua-http` 8 passed、`conflua-runtimes` 38 passed、`conflua-storage` 24 passed）
  - `cargo build -p conflua-cli -p conflua-server --locked`：通过
  - `CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py tests/contract/test_runtimes_parity.py -v`：通过（9 passed in 7.33s）
- 风险与阻塞：
  - 同 T01，当前未直连独立 PostgreSQL 测试库；PG 接线逻辑（`DbPool::Postgres` 分支构造 `PostgresDispatchLease` 与 `10s` 续约间隔）已通过静态编译/clippy 与 SQLite 侧完整契约回归核验（未触碰 `~/.conflua` 生产库）。
