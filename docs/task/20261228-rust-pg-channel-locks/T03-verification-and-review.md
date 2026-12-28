# Task / 子任务 T03：verification-and-review

最后修改时间: 2026-12-28 23:21:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：`docs/intent/20261228-rust-pg-channel-locks.md`、`docs/plan/20261228-rust-pg-channel-locks.md`（Rev 1，频道任务 `T3`）
- 交付目标与验收：作为独立验收角色，对照 `A01`–`A07` 审阅 `T01` + `T02` 全量真实 `git diff`、核对锁序无死锁/无凭据泄露/无范围外发散（确认未改 `migrate_postgres` 并发锁），独立执行全量 Rust 门禁与契约一致性测试，并产出逐条验收结论供主责收口。
- 可写范围与前置依赖：
  - 可写文件：只读审查为主，可在验收通过后起草/更新 `docs/task/20261228-rust-pg-channel-locks/T03-verification-and-review.md` 与 `docs/verification/20261228-rust-pg-channel-locks.md`（发现代码缺陷时优先向主责报告具体文件、行号与复现方式，由主责协调修复后再复验）。
  - 前置依赖：`T02` 完成并经主责初审。
- 实施步骤与检查入口：
  1. 审查 `git diff 1a5ac054..HEAD` 及工作区 diff：逐项核对 PG 行锁全序、短事务 `dispatch_leases` SQL 与超时参数、日志脱敏、`wake_dispatcher` 接线、发消息/建任务/认领原子性。
  2. 独立执行：
     - `git diff --check`
     - `cargo fmt --all -- --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test --workspace --locked`
     - `cargo build -p conflua-cli -p conflua-server --locked`
     - `CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py tests/contract/test_runtimes_parity.py -v`
  3. 严禁触碰 `~/.conflua` 生产库与生产 PG Schema；按实跑结果如实记录证据、未覆盖项与剩余风险，通过 `message_publish` 向主责汇报。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基线 `1a5ac054`，15 个已跟踪变更文件 + 2 个新增源码文件 `crates/conflua-storage/src/repo/{locks,leases}.rs` 位于工作区未提交）。
- 实际变更与偏差（独立只读审查结论）：
  - **无代码缺陷 / 无范围外发散**：确认未修改 `crates/conflua-storage/src/migrations.rs`（保留现状，未加 `migrate_postgres` 并发 DDL 锁）、未触碰 `migrations/`、未触碰前端代码、未注入 `tcp_keepalives_*` GUC。
  - **A01（通过）**：`crates/conflua-http/src/runtime_adapter.rs` 的 `start_live_runtimes_with_schema` 在 `DbPool::Postgres` 下构造 `StoragePostgresLeaseStore` + `PostgresDispatchLease::new`（`ttl=30s`、`scope="dispatch"`）并以 `lock_verify_interval=10s` 启动 `DeliveryRunner`；`conflua-server/src/main.rs` 与 `conflua-cli/src/desktop_host.rs` 均透传配置 `pg_schema`；`adapter.set_dispatcher_wake(runner.wake_handle())` 在 SQLite/PG 双分支均真实绑定；`dispatch_leases` 短事务使用 `SET LOCAL lock_timeout = '5s'` 与 `SET LOCAL statement_timeout = '10s'`。
  - **A02（通过）**：`crates/conflua-runtimes/src/dispatch/lock.rs` 的 `PostgresDispatchLease` 实现互斥获取、过期接管、持有者续约、失锁检测与幂等释放；`busy_log_interval=30s` 节流输出 contention 告警；`sanitize_lease_error` 脱敏 URL 凭据与 `password`/`sslpassword`/`sslkey`/`oauth_client_secret`，日志仅记录 `schema`、`scope` 与脱敏后 `error`；`crates/conflua-storage/src/repo/leases.rs` SQL（`statement_timestamp()` + `make_interval(secs => $3)`）与 `develop` 提交 `701a726d` 及 `migrations/postgresql/sql/0005_dispatch_leases/01_dispatch_leases.up.sql` 列定义完全一致。
  - **A03（通过）**：`crates/conflua-storage/src/pool.rs` 的 `PostgresPoolConfig` 默认 `idle_in_transaction_timeout_secs = 60`，`after_connect` 注入 `SET search_path TO "<schema>"` 与 `SET idle_in_transaction_session_timeout = '60s'`；`crates/conflua-storage/src/repo/locks.rs` 的 `begin_pg_write` 注入 `SET LOCAL lock_timeout = '30s'` 与 `SET LOCAL statement_timeout = '60s'`；`crates/conflua-storage/src/repo/mod.rs` 保留 `55P03` / `lock timeout` → `DomainError::database_busy()`（`503 database_busy`）映射。
  - **A04（通过）**：全仓写路径严格遵守 `Level 0 工作区 pg_advisory_xact_lock → Level 1 rooms FOR NO KEY UPDATE → Level 2 升序 (room_id, channel_id) channels FOR NO KEY UPDATE → Level 3 子表` 全序，无锁序反转或死锁风险（`insert_room`: L0；`update_room`/`insert_channel`/`upsert_session`: L1；`delete_room`/`update_channel`/`delete_channel`: L1→L2；`member_groups`/`members`/`messages`/`deliveries`/`room_events`/`member_context_queries`/`tasks`: L2→L3）；`publish_message_atomic`、`create_task_atomic`、`save_task`、`delete_task`、`clear_tasks_atomic` 与 `routes/{messages,tasks}.rs` 均在单事务内完成锁频道、发号、幂等/DAG 校验与明细/事件写入。
  - **A05（通过）**：`StorageDeliveryCoordinator::claim_delivery` 先调用只读 `list_pending_delivery_channels` 轻探测（无待办即返回 `None`，不扫全库不加写锁），有待办时调 `claim_next_pending_delivery_in_channel` 在频道锁单事务内以 `WHERE status = 'pending' AND NOT is_deleted` 原子条件更新并校验 `rows_affected == 1`；`complete` 走 `complete_delivery_atomic` 单事务锁频道更新 `deliveries` 并写 `room_events`。
  - **A06（通过）**：全量 Rust 格式化、Clippy 与工作区 196 个单测/集成测试全部通过（含新增租约、锁序、并发发消息/幂等、并发建任务/环检测/清理、原子认领与唤醒句柄单测）。
  - **A07（通过）**：Rust `conflua-cli` 与 `conflua-server` 编译通过，契约回归测试 `test_core_server_parity.py`（6 passed）与 `test_runtimes_parity.py`（3 passed）全部通过。
  - **非阻塞说明（供后续迭代参考）**：`Storage::update_room` 按 Plan 仅获取 Level 1 `lock_room_pg`（`workspace_path` 唯一性由 PG 唯一索引 `rooms_active_workspace` 兜底，无死锁风险）；若后续在 Rust 侧补齐与 `develop` 同等的跨表 worktree 路径占用校验，可在修改 `workspace_path` 时先加 Level 0 `lock_workspace_pg` 再加 Level 1 `lock_room_pg`。
- 检查结果（本轮独立实跑）：
  - `git diff --check`：通过（exit 0，无空白/冲突标记错误）
  - `cargo fmt --all -- --check`：通过（exit 0）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（exit 0，0 warnings）
  - `cargo test --workspace --locked`：通过（196 passed, 0 failed, 0 ignored；含 `conflua-cli` 21、`conflua` 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-http` 8、`conflua-remote` 2+7、`conflua-runtimes` 38、`conflua-storage` 18+6、`conflua-workspace` 6）
  - `cargo build -p conflua-cli -p conflua-server --locked`：通过（exit 0）
  - `CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py tests/contract/test_runtimes_parity.py -v`：通过（9 passed in 7.66s）
- 风险与阻塞（覆盖边界）：
  - **无阻塞项**；本次独立验收未修改业务代码、未执行 `git commit`、未触碰 `~/.conflua` 生产库与生产 PG Schema。
  - **剩余覆盖边界**：当前本机未直连独立 PostgreSQL 测试库，PostgreSQL 专属语法与运行态行为（`pg_advisory_xact_lock(hashtextextended(...))`、`FOR NO KEY UPDATE`、`UNNEST($1::text[], $2::text[])`、`statement_timestamp() + make_interval(secs => $3)`、`SET LOCAL` 与 `after_connect` session 超时）经对照 `develop` `701a726d` 与 `migrations/postgresql/sql/` 全量静态 SQL 审查、列类型核对及契约单测验证，SQLite 等价路径已实库并发实跑通过；建议在具备独立非生产 PostgreSQL 测试 Schema 的环境中补充一次实库烟雾验证。
