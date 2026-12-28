# Verification / 验证：rust-pg-channel-locks

最后修改时间: 2026-12-28 23:42:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：完整对齐 `docs/intent/20261228-rust-pg-channel-locks.md`（`A01`–`A07`）与 `docs/plan/20261228-rust-pg-channel-locks.md`（Rev 1），工作区 `/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基线 `1a5ac054`）。
- **范围边界严守**：确认未修改 `crates/conflua-storage/src/migrations.rs`（遵循用户约束，未在 `migrate_postgres` 增加多设备并发 DDL 锁）、未修改 `migrations/` SQL、未触碰前端/Tauri 壳/远端隧道代码、未注入 PG `tcp_keepalives_*` GUC，且全程未触碰现有业务 Schema（`hui` / `leon` / `wangm` / `public`）或 `~/.conflua` 生产配置。
- **子任务集成与审查**：
  - `T01`（频道 `T1` / `0SNXFZ4MM0CYZ`，`done`）：`Rust后端开发` 交付 `conflua-storage` 连接/写事务超时、有序行锁原语、`dispatch_leases` 短事务 SQL、核心单事务原子写方法，以及 `conflua-runtimes` `PostgresDispatchLease` 与 `DeliveryRunner::wake_handle()`；主责逐行审阅真实 `git diff` 验收通过。
  - `T02`（频道 `T2` / `0SNXFZ8QW0DED`，`done`）：`Rust后端开发` 交付 `conflua-http` PG 调度器接线（`start_live_runtimes_with_schema`、`StoragePostgresLeaseStore`、`wake_dispatcher` 绑定）、`StorageDeliveryCoordinator` 读优先轻探测 + 单频道原子认领，以及 `routes/{messages,tasks}` 与 `conflua-server`/`conflua-cli` 启动参数透传；主责审阅真实 `git diff` 并独立运行 `conflua-http` 测试验收通过。
  - `T03`（频道 `T3` / `0SNXFZCV00FN0`，`done`）：`验收测试` 独立只读审查全量真实 `git diff` 并实跑 Rust 全工作区质量门禁与契约回归测试，确认 `A01`–`A07` 全部通过、零代码缺陷。
  - **PostgreSQL 实库补充验收**：经用户明确授权（频道消息 `#18`），新增可选触发的 PostgreSQL 实库集成测试 `crates/conflua-storage/tests/postgres_integration.rs`（通过 `CONFLUA_TEST_POSTGRES_URL` 启用，自动创建独立临时 Schema 并在退出/panic 时强制 `DROP SCHEMA ... CASCADE`），并额外执行双实例 `desktop-host` PostgreSQL 端到端验证（租约抢占、双实例互斥、HTTP 写路径与幂等、主实例优雅退出后的自动接管与租约释放），全部一次性通过，事后审计确认临时 Schema 零残留。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `crates/conflua-http/src/runtime_adapter.rs` 的 `start_live_runtimes_with_schema` 在 `DbPool::Postgres` 下接线 `StoragePostgresLeaseStore` + `PostgresDispatchLease::new`（`ttl=30s`、`scope="dispatch"`、`lock_verify_interval=10s`），`conflua-server/src/main.rs` 与 `conflua-cli/src/desktop_host.rs` 均透传配置 `pg_schema`；`adapter.set_dispatcher_wake(runner.wake_handle())` 在 SQLite/PG 双后端绑定生效；PG 实库双实例 `desktop-host` E2E 实测 `host-1` 成功写入 `dispatch_leases` 行、`host-2` 互斥待命、`host-1` 优雅退出释放后 `host-2` 自动接管、`host-2` 优雅退出后租约表归零。 |
| A02 | 通过 | `crates/conflua-runtimes/src/dispatch/lock.rs` 的 `PostgresDispatchLease` 与 `crates/conflua-storage/src/repo/leases.rs` SQL 均已通过单测与真实 PostgreSQL 实库验证（`pg_dispatch_leases_acquire_renew_expire_takeover_and_release` 实测互斥获取、续约、过期接管、非持有者释放空操作与持有者释放删行）；`busy_log_interval=30s` 节流告警，`sanitize_lease_error` 脱敏所有 DSN/密钥字段。 |
| A03 | 通过 | `crates/conflua-storage/src/pool.rs` 的 `after_connect`、`crates/conflua-storage/src/repo/locks.rs` 的 `begin_pg_write` / `begin_pg_lease` 与 `55P03 → 503 database_busy` 映射均已通过真实 PostgreSQL 实库验证（`pg_timeouts_lock_primitives_and_55p03_database_busy_mapping` 实测 `SHOW search_path`、`SHOW idle_in_transaction_session_timeout = 1min`、写事务 `lock_timeout = 30s` / `statement_timeout = 1min`、租约事务 `lock_timeout = 5s` / `statement_timeout = 10s`，以及真实锁超时返回 `database_busy` / HTTP `503`）。 |
| A04 | 通过 | 全仓 PG 写路径严格遵循 `Level 0 工作区 pg_advisory_xact_lock → Level 1 rooms FOR NO KEY UPDATE → Level 2 升序 (room_id, channel_id) channels FOR NO KEY UPDATE → Level 3 子表` 全序；真实 PostgreSQL 实库测试（`pg_timeouts_lock_primitives_and_55p03_database_busy_mapping`、`pg_concurrent_atomic_writes_channel_parallelism_and_delivery_claim`）实测 `UNNEST($1::text[], $2::text[])` 批量锁、10 并发原子发消息连续 `seq`、6 并发重复 `publication_id` 幂等、频道 A 持锁时频道 B 并行写入不阻塞、8 并发原子建任务连续 `seq`、DAG 环拒绝与原子清理。 |
| A05 | 通过 | `StorageDeliveryCoordinator::claim_delivery` 先执行只读 `list_pending_delivery_channels` 轻探测，再执行 `claim_next_pending_delivery_in_channel` 频道锁单事务 `WHERE status = 'pending' AND NOT is_deleted` 原子认领；真实 PostgreSQL 实库测试实测 8 并发认领竞争仅 1 个胜出、零重复投递，`complete_delivery_atomic` 单事务更新 `deliveries` 并写入 `room_events` 后次条投递按序解锁。 |
| A06 | 通过 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`（199 passed, 0 failed, 0 ignored，含 `postgres_integration` 无 PG 时自动跳过）以及真实 PG 实库 `cargo test -p conflua-storage --test postgres_integration --locked`（3 passed, 0 failed）全部通过。 |
| A07 | 通过 | `cargo build -p conflua-cli -p conflua-server --locked`、SQLite 契约回归（`test_core_server_parity.py` 6 passed + `test_runtimes_parity.py` 3 passed）以及真实 PG 后端 `desktop-host` 端到端 HTTP 回归（`/healthz`、房间/频道/成员/幂等发消息 201→200/任务增改清/`room_events`）全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（exit 0，无空白/冲突标记错误） |
| `cargo fmt --all -- --check` | 通过（exit 0） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过（exit 0，0 warnings） |
| `cargo test --workspace --locked` | 通过（199 passed, 0 failed, 0 ignored，含 `postgres_integration` 离线自动跳过） |
| `CONFLUA_TEST_POSTGRES_URL=<isolated temp schema> cargo test -p conflua-storage --test postgres_integration --locked -- --nocapture` | 通过（3 passed, 0 failed in 32.12s：超时/锁原语/55P03、租约生命周期与过期接管、并发原子写/跨频道并行/并发投递认领与软删级联） |
| 双实例 `conflua-cli desktop-host --shell tauri` PostgreSQL 隔离临时 Schema 端到端实测 | 通过（`host-1` 获取 `dispatch_leases`、`host-2` 互斥待命、HTTP 发消息 201/200 幂等与任务 CRUD、`room_events=1`、`host-1` 优雅退出后 `host-2` 自动接管、`host-2` 优雅退出后 `dispatch_leases` 归零；清理后审计确认仅余原有 4 个 Schema） |
| `cargo build -p conflua-cli -p conflua-server --locked` | 通过（exit 0） |
| `CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py tests/contract/test_runtimes_parity.py -v` | 通过（9 passed in 7.66s：`test_core_server_parity.py` 6 passed、`test_runtimes_parity.py` 3 passed） |

## Risks and conclusion / 风险与结论

- **验收结论**：全部 7 项验收标准（`A01`–`A07`）均已在代码审查、SQLite 契约测试与真实 PostgreSQL 实库集成/双实例端到端验证中全部通过，零代码缺陷、零越界变更、临时 Schema 零残留，具备交付与推送条件。
- **非阻塞备注**：
  - `Storage::update_room` 按计划获取 Level 1 `lock_room_pg`（`workspace_path` 唯一性由 PG 唯一索引 `rooms_active_workspace` 兜底，无死锁风险）；若后续在 Rust 侧扩展跨表 worktree 路径占用校验，可在变更 `workspace_path` 时先加 Level 0 `lock_workspace_pg`。
