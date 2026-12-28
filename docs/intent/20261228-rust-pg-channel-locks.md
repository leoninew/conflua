# Intent / 意图：rust-pg-channel-locks

最后修改时间: 2026-12-28 22:54:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **背景**：`develop` 分支（`701a726d`）已完成 PostgreSQL 锁体系重构：以严格有序的工作区/房间/频道行锁（`FOR NO KEY UPDATE`）取代运行期全 Schema 咨询锁，以基于 `dispatch_leases` 表的短事务租约 `PostgresDispatchLease` 取代长连接会话咨询锁，并将后台投递空闲轮询改为读优先探测与原子认领。
- **纯 Rust 分支现状缺口**：
  1. `crates/conflua-http/src/runtime_adapter.rs` 在 `DbPool::Postgres` 下直接将 `DispatchLock` 置为 `None`，导致 PostgreSQL 模式后台 `DeliveryRunner` 根本不启动；`crates/conflua-runtimes/src/dispatch/lock.rs` 仍停留在废弃的长连接 `PostgresDispatchLock`。
  2. 发消息、任务创建/更新、成员/频道/房间写路径缺少 PG 有序行锁与单事务 UoW 包裹（`seq` 分配、`publication_id` 幂等、DAG 校验、`room_events` 写入分拆在多条独立连接/事务中），并发写入存在 `seq` 冲突、事件游标错序与竞态风险。
  3. 后台投递 `claim_delivery` 空闲轮询全库扫表且无条件更新 `deliveries`，未接通 `wake_dispatcher`。
  4. PG 连接与写事务缺少 `idle_in_transaction_session_timeout`、`lock_timeout`、`statement_timeout` 护栏。
- **目标**：在 `conflua/pure-rust` 分支上对齐 `develop` 的频道级行锁、短事务 `dispatch_leases` 租约、超时护栏与高频写路径单事务原子化，保障 SQLite 与 PostgreSQL 行为一致且无死锁/无僵尸锁。

## Scope / 范围

- **纳入范围**：
  - `crates/conflua-storage`：
    - PG 连接池 `after_connect` 注入 `idle_in_transaction_session_timeout = '60s'`；提供写事务配置辅助（PG `SET LOCAL lock_timeout = '30s'`、`SET LOCAL statement_timeout = '60s'`）。
    - 提供与 `develop` 锁序一致的有序锁原语：`lock_workspace`（PG `pg_advisory_xact_lock(hashtextextended(...))`）、`lock_room`（PG `FOR NO KEY UPDATE`）、`lock_channel` / `lock_channels` / `lock_room_channels`（按 `(room_id, channel_id)` 升序 `FOR NO KEY UPDATE`；SQLite no-op）。
    - 实现 `dispatch_leases` 表短事务操作（`acquire`、`renew`、`release`，使用 `statement_timestamp()` 与 `SET LOCAL lock_timeout = '5s'` / `statement_timeout = '10s'`）。
    - 提供核心写路径的单事务原子方法：原子发消息（锁频道 + 幂等 + `MAX(seq)+1` + 插入消息/提及/投递 + `room_events`）、原子保存任务（锁频道 + `MAX(seq)+1` + DAG 校验 + 保存任务与依赖）、轻量化只读探测待投递频道 + 频道内加锁原子条件认领（`WHERE status = 'pending' AND is_deleted = false`）、以及房间/频道/成员/分组加锁写保护。
  - `crates/conflua-runtimes`：
    - 以 `PostgresDispatchLease` + 存储端口 trait 取代/更新长连接 `PostgresDispatchLock` 方案，支持节流 busy 日志且零凭据泄露。
  - `crates/conflua-http`：
    - `start_live_runtimes` 为 `DbPool::Postgres` 接线 `PostgresDispatchLease`（`lease_ttl = 30s`、`lock_verify_interval = 10s`）并启动 `DeliveryRunner`，同时把 `runner.wake()` 真正注入 `adapter.set_dispatcher_wake(...)`。
    - `StorageDeliveryCoordinator::claim_delivery` 改为读优先轻探测 + 原子条件认领。
    - `routes/messages.rs`、`routes/tasks.rs`、`routes/rooms.rs`、`routes/members.rs` 切换为加锁单事务写路径。
- **明确不纳入范围（防发散）**：
  - **不做多设备并发执行同一 Schema DDL 迁移的 `migrate_postgres` 咨询锁**（用户明确判定该场景过于边缘，保持现状）。
  - 不改动前端 Web UI、桌面端 Tauri 壳、移动端、远端隧道与历史迁移 SQL（`0005_dispatch_leases` 迁移已在仓库中对齐）。
  - 不注入 PostgreSQL 服务端 `tcp_keepalives_*` GUC。

## Acceptance criteria / 验收标准

- A01：`DbPool::Postgres` 模式下 `start_live_runtimes` 使用基于 `dispatch_leases` 表的短事务 `PostgresDispatchLease`（`ttl=30s`、`verify_interval=10s`、`lock_timeout=5s`、`statement_timeout=10s`）启动 `DeliveryRunner`，不再返回 `None`；`wake_dispatcher` 实际触发 `DeliveryRunner::wake()`。
- A02：`PostgresDispatchLease` 正确实现互斥获取、过期接管、持有者续约、失锁检测与幂等释放，节流打印 contention 告警且日志绝不含 DSN/密码。
- A03：PG 连接默认设置 `idle_in_transaction_session_timeout = '60s'`，PG 写事务设置 `SET LOCAL lock_timeout = '30s'` 与 `SET LOCAL statement_timeout = '60s'`，保留 `55P03 → 503 database_busy` 错误映射。
- A04：全仓写路径遵守严格锁序（`工作区 advisory_xact_lock → rooms FOR NO KEY UPDATE → 升序 channels FOR NO KEY UPDATE → 子表`）；发消息与任务创建/更新在单事务内完成锁频道、`seq` 分配、幂等/DAG 校验与事件/明细写入，无事务外竞态与游标空洞。
- A05：后台投递 `claim_delivery` 先执行只读轻探测（无待办时不扫全库），有待办时锁目标频道并以 `WHERE status = 'pending'` 原子认领，防多实例重复投递。
- A06：Rust 全量门禁通过（`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`），含新增租约、锁序、并发发消息/建任务与原子认领单元测试。
- A07：契约一致性回归测试通过（`tests/contract/test_core_server_parity.py`、`tests/contract/test_runtimes_parity.py`），现有 SQLite/HTTP/CLI 行为无回归。

## Workload and decomposition / 工作量与拆分

- 涉及 `conflua-storage`、`conflua-runtimes`、`conflua-http` 三个 crate 及独立审查验收，按模块与依赖拆分为 3 个子任务：
  - `T01`：`conflua-storage` 行锁/单事务/租约 SQL/超时护栏 + `conflua-runtimes` `PostgresDispatchLease`（可写：`crates/conflua-storage/`、`crates/conflua-runtimes/`）
  - `T02`：`conflua-http` 接通 PG `DeliveryRunner` / `wake_dispatcher`、读优先原子 `StorageDeliveryCoordinator` 及 HTTP 路由写路径（依赖 `T01`，可写：`crates/conflua-http/`）
  - `T03`：独立 Diff 审查、全量质量门禁与契约/并发验收（依赖 `T02`）

## Questions and decisions / 未决问题与决定

- **Q1**：是否同步补齐 `migrate_postgres` 的多设备并发 DDL 迁移咨询锁？
  - **决定**：否。用户明确指示多台设备同时迁移相同 Schema 过于边缘，不纳入本轮范围，避免无限发散。
- **Q2**：成员配置与推理强度？
  - **决定**：用户指定 `antigravity` + `gemini-4-neon`，未指定推理强度，按 Lead 规则默认使用 `high`。

## Risks and review / 风险与审查记录

- **风险**：本机若不连独立测试 PG Schema，PG 专属 SQL（`FOR NO KEY UPDATE`、`make_interval(secs => ...)`、`hashtextextended`）需通过静态 SQL 审查 + 单元测试覆盖，必要时在验证阶段如实记录 PG 实库执行范围（严禁污染生产 Schema）。
- **授权来源**：用户于 2026-12-28 22:52 直接授权按 `/conflua:flow` 与 `/conflua:lead` 推进，协作频道 `0SNXFESNM0CAB`（`1228 Rust PG频道锁与投递租约`）。
