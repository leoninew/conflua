# Verification / 验证：rust-pg-channel-locks

最后修改时间: 2026-12-28 23:24:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：完整对齐 `docs/intent/20261228-rust-pg-channel-locks.md`（`A01`–`A07`）与 `docs/plan/20261228-rust-pg-channel-locks.md`（Rev 1），工作区 `/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基线 `1a5ac054`）。
- **范围边界严守**：确认未修改 `crates/conflua-storage/src/migrations.rs`（遵循用户约束，未在 `migrate_postgres` 增加多设备并发 DDL 锁）、未修改 `migrations/` SQL、未触碰前端/Tauri 壳/远端隧道代码、未注入 PG `tcp_keepalives_*` GUC，且全程未触碰 `~/.conflua` 生产库与生产 PG Schema。
- **子任务集成与审查**：
  - `T01`（频道 `T1` / `0SNXFZ4MM0CYZ`，`done`）：`Rust后端开发` 交付 `conflua-storage` 连接/写事务超时、有序行锁原语、`dispatch_leases` 短事务 SQL、核心单事务原子写方法，以及 `conflua-runtimes` `PostgresDispatchLease` 与 `DeliveryRunner::wake_handle()`；主责逐行审阅真实 `git diff` 验收通过。
  - `T02`（频道 `T2` / `0SNXFZ8QW0DED`，`done`）：`Rust后端开发` 交付 `conflua-http` PG 调度器接线（`start_live_runtimes_with_schema`、`StoragePostgresLeaseStore`、`wake_dispatcher` 绑定）、`StorageDeliveryCoordinator` 读优先轻探测 + 单频道原子认领，以及 `routes/{messages,tasks}` 与 `conflua-server`/`conflua-cli` 启动参数透传；主责审阅真实 `git diff` 并独立运行 `conflua-http` 测试验收通过。
  - `T03`（频道 `T3` / `0SNXFZCV00FN0`，`done`）：`验收测试` 独立只读审查全量真实 `git diff` 并实跑 Rust 全工作区质量门禁与契约回归测试，确认 `A01`–`A07` 全部通过、零代码缺陷。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `crates/conflua-http/src/runtime_adapter.rs` 的 `start_live_runtimes_with_schema` 在 `DbPool::Postgres` 下接线 `StoragePostgresLeaseStore` + `PostgresDispatchLease::new`（`ttl=30s`、`scope="dispatch"`、`lock_verify_interval=10s`），`conflua-server/src/main.rs` 与 `conflua-cli/src/desktop_host.rs` 均透传配置 `pg_schema`；`adapter.set_dispatcher_wake(runner.wake_handle())` 在 SQLite/PG 双后端绑定生效；租约短事务使用 `SET LOCAL lock_timeout = '5s'` 与 `SET LOCAL statement_timeout = '10s'`。 |
| A02 | 通过 | `crates/conflua-runtimes/src/dispatch/lock.rs` 的 `PostgresDispatchLease` 完整覆盖互斥获取、过期接管、持有者续约、失锁检测与幂等释放，`busy_log_interval=30s` 节流输出告警；`sanitize_lease_error` 脱敏 URL 凭据与 `password`/`sslpassword`/`sslkey`/`oauth_client_secret`，日志仅记录 `schema`、`scope` 与脱敏后 `error`；`crates/conflua-storage/src/repo/leases.rs` SQL（`statement_timestamp()` + `make_interval(secs => $3)`）与 `develop` `701a726d` 及 `migrations/postgresql/sql/0005_dispatch_leases/` 一致。 |
| A03 | 通过 | `crates/conflua-storage/src/pool.rs` 默认 `idle_in_transaction_timeout_secs = 60` 并在 `after_connect` 注入 `SET search_path TO "<schema>"` 与 `SET idle_in_transaction_session_timeout = '60s'`；`crates/conflua-storage/src/repo/locks.rs` 的 `begin_pg_write` 注入 `SET LOCAL lock_timeout = '30s'` 与 `SET LOCAL statement_timeout = '60s'`；`crates/conflua-storage/src/repo/mod.rs` 保留 `55P03` / `lock timeout` → `503 database_busy` 映射。 |
| A04 | 通过 | 全仓 PG 写路径严格遵循 `Level 0 工作区 pg_advisory_xact_lock → Level 1 rooms FOR NO KEY UPDATE → Level 2 升序 (room_id, channel_id) channels FOR NO KEY UPDATE → Level 3 子表` 全序，无锁序反转风险；`publish_message_atomic`、`create_task_atomic`、`save_task`、`delete_task`、`clear_tasks_atomic` 及 `routes/{messages,tasks}.rs` 均在单事务内完成锁频道、发号、幂等/DAG 校验与明细/事件写入。 |
| A05 | 通过 | `StorageDeliveryCoordinator::claim_delivery` 先调用只读 `list_pending_delivery_channels` 轻探测（空闲直接返回 `None`，不扫全库不加写锁），有待办时调 `claim_next_pending_delivery_in_channel` 在频道锁单事务内以 `WHERE status = 'pending' AND NOT is_deleted` 原子条件更新并校验 `rows_affected == 1`；`complete` 走 `complete_delivery_atomic` 单事务更新 `deliveries` 与 `room_events`。 |
| A06 | 通过 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace --locked`（196 passed, 0 failed, 0 ignored）全部通过。 |
| A07 | 通过 | `cargo build -p conflua-cli -p conflua-server --locked` 与契约回归 `test_core_server_parity.py`、`test_runtimes_parity.py`（9 passed）全部通过，现有 SQLite/HTTP/CLI 行为无回归。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（exit 0，无空白/冲突标记错误） |
| `cargo fmt --all -- --check` | 通过（exit 0） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过（exit 0，0 warnings） |
| `cargo test --workspace --locked` | 通过（196 passed, 0 failed, 0 ignored：`conflua-cli` 21、`conflua` 47、`conflua-desktop-host` 25、`conflua-domain` 18、`conflua-http` 8、`conflua-remote` 9、`conflua-runtimes` 38、`conflua-storage` 24、`conflua-workspace` 6） |
| `cargo build -p conflua-cli -p conflua-server --locked` | 通过（exit 0） |
| `CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py tests/contract/test_runtimes_parity.py -v` | 通过（9 passed in 7.66s：`test_core_server_parity.py` 6 passed、`test_runtimes_parity.py` 3 passed） |

## Risks and conclusion / 风险与结论

- **验收结论**：全部 7 项验收标准（`A01`–`A07`）均已满足，无代码缺陷、无越界变更、无阻塞项，允许按用户授权执行暂存、规范提交与推送。
- **覆盖边界说明（非阻塞）**：
  - 本机未直连独立 PostgreSQL 测试库，PG 专属 SQL 语法与运行态行为（`pg_advisory_xact_lock(hashtextextended(...))`、`FOR NO KEY UPDATE`、`UNNEST($1::text[], $2::text[])`、`statement_timestamp() + make_interval(secs => $3)`、`SET LOCAL` 与 `after_connect` session 超时）已对照 `develop` `701a726d` 与 `migrations/postgresql/sql/` 完成全量静态审查、列类型核对与契约单测验证，SQLite 等价路径已完成并发实库实跑；建议后续在独立非生产 PG 测试 Schema 补做一次实库烟雾验证。
  - `Storage::update_room` 按计划获取 Level 1 `lock_room_pg`（`workspace_path` 唯一性由 PG 唯一索引 `rooms_active_workspace` 兜底，无死锁风险）；若后续在 Rust 侧扩展跨表 worktree 路径占用校验，可在变更 `workspace_path` 时先加 Level 0 `lock_workspace_pg`。
