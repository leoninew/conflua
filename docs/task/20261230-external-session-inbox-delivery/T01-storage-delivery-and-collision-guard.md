# Task / 子任务 T01：storage-delivery-and-collision-guard

最后修改时间: 2026-12-30 23:08:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261230-external-session-inbox-delivery.md`（`Accepted`）、`docs/plan/20261230-external-session-inbox-delivery.md`（`rev1`）；频道任务：待建。
- **交付目标与验收**：完成外部会话托管模式与收件箱的领域、迁移、存储原语与投递防碰撞保护，满足 `A01`、`A05`。
- **可写范围与前置依赖**：
  - 前置依赖：无。
  - 可写文件边界：
    - `migrations/sqlite/sql/0006_external_session_inbox/01_external_session_inbox.up.sql`（新建）
    - `migrations/postgresql/sql/0006_external_session_inbox/01_external_session_inbox.up.sql`（新建）
    - `crates/conflua-domain/src/models.rs`
    - `crates/conflua-storage/src/migrations.rs`
    - `crates/conflua-storage/src/repo/{rooms,member_ops,messages}.rs`
    - `crates/conflua-storage/tests/storage_integration.rs`
    - `crates/conflua-http/src/{state,error,runtime_adapter}.rs`
- **实施步骤与检查入口**：
  1. 在 `conflua-domain/src/models.rs` 新增 `HostingMode`（`Managed` / `External`，默认 `Managed`）与 `DeliveryMode`（`Push` / `Pull`，默认 `Push`），扩展 `Member`（`hosting_mode`, `last_external_seen_at`）与 `Delivery`（`delivery_mode`）。
  2. 新增 SQLite 与 PostgreSQL `0006` 纯增量列迁移脚本（零表重建），注册进 `migrations.rs` 并补齐 `0005 -> 0006` 升级单测。
  3. 更新 `Storage` 成员与投递读写 SQL；在 `probe_pending_deliveries` / `claim_delivery_atomic` 严格过滤 `delivery_mode = 'push'`；新增 `list_member_inbox`、`ack_member_inbox_atomic`、`update_member_hosting_mode_atomic`、`touch_member_external_seen`。
  4. 在 `AppState` 新增 `ExternalSessionTracker`（记录非托管活跃 `X-Conflua-Session-Id`，TTL 180s），并在 `validate_caller_session` / 中间件中轻量触达更新。
  5. 在 `StorageDeliveryCoordinator` 与 `PresenceRefresher` 中跳过 `delivery_mode = 'pull'` 与 `hosting_mode = 'external'`，并对 `ExternalSessionTracker` 命中的 `managed` 会话执行防碰撞延迟与告警，严禁盲目 `spawn/resume`。
  6. 必跑检查：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test -p conflua-domain -p conflua-storage -p conflua-http --locked`。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`，分支 `conflua/pure-rust`，基线 `28858435`（频道任务 `T1` / `0SPJ2CJP00CY6`；未执行 `git commit` / `git push`）。
- **实际变更与偏差**：
  - **正向迁移 `0006`（零表重建）**：
    - 新建 `migrations/sqlite/sql/0006_external_session_inbox/01_external_session_inbox.up.sql` 与 `migrations/postgresql/sql/0006_external_session_inbox/01_external_session_inbox.up.sql`，仅增量追加 `members.hosting_mode`（默认 `'managed'`）、`members.last_external_seen_at`、`deliveries.delivery_mode`（默认 `'push'`）及局部索引 `deliveries_pull_inbox`。
    - 在 `crates/conflua-storage/src/migrations.rs` 注册 `sqlite_external_session_inbox_20261230` 与 `postgresql_external_session_inbox_20261230`，并补充 `0005 -> 0006` 平滑升级保活与默认值单测。
  - **Domain 模型（`crates/conflua-domain/src/models.rs`）**：
    - 新增 `HostingMode`（`Managed`/`External`，默认 `Managed`）与 `DeliveryMode`（`Push`/`Pull`，默认 `Push`），扩展 `Member`（`hosting_mode`、`last_external_seen_at`；禁止 `Human` 使用 `External`）与 `Delivery`（`delivery_mode`），并补充 serde 默认值向后兼容单测。
  - **Storage 原语与后台投递隔离（`crates/conflua-storage/src/repo/{rooms,member_ops,messages}.rs`、`tests/storage_integration.rs`）**：
    - 全部成员与投递读写 SQL（SQLite & PostgreSQL）补齐新列；`migrate_member_atomic` 保留源成员 `hosting_mode` 与 `last_external_seen_at`。
    - 后台投递路径（`list_pending_delivery_channels`、`claim_next_pending_delivery_in_channel`、`list_unconfirmed_codex_inputs`、`confirm_delivery_received_atomic`、`confirm_delivery_queued_atomic`、`list_queued_activation_candidates`、`claim_activation_atomic`、`interrupt_submitting_deliveries`）全部严格过滤 `delivery_mode = 'push'` 及 `hosting_mode = 'managed'`。
    - `delete_channel_atomic`、`delete_room_atomic` 与 `mark_channel_sessions_offline` 过滤 `hosting_mode = 'managed'`（并新增 `list_active_managed_channel_session_ids`），避免误杀外部会话。
    - 新增 `list_member_inbox(room_id, channel_id, member_id, limit, include_acked)`（先读 `event_id` 再扫描以保障两段式 `pull -> ws` 零漏消息）、`ack_member_inbox_atomic(room_id, channel_id, member_id, delivery_ids, up_to_seq, now)`（幂等更新 `pull+queued -> received`、追加 `delivery` 事件并校验活跃频道）、`update_member_hosting_mode_atomic`、`touch_member_external_seen`。
  - **外部会话防碰撞追踪与调度器保护（`crates/conflua-http/src/{state,error,runtime_adapter}.rs`）**：
    - `AppState` 新增 `ExternalSessionTracker`（规范小写 `session_id`、默认 180s TTL、30s DB 写节流），并在 `start_live_runtimes_with_schema` + `AppState::with_runtime_adapter` 间自动共享同一追踪实例（无需改动 `ports.rs` / `conflua-server` / `desktop_host` 签名）。
    - `validate_caller_session` 对不在 `runtime_adapter.active_managed_session_ids()` 的调用方会话标记外部活跃并按 30s 节流落库 `last_external_seen_at`。
    - `StorageDeliveryCoordinator` 跳过 `Pull`/`External` 投递，并在对非托管活跃会话冷启动 `deliver`/`activate` 前检测 `ExternalSessionTracker::is_recently_active`，命中即记录 `external_session_collision_prevented` 告警并返回 `Deferred` 延迟重试而不拉起子进程；`StoragePresenceRefresher` 与 `update_member_and_session_presence_atomic` 跳过覆写 `hosting_mode == External` 成员。
  - **边界说明（纯机械默认字段补齐）**：因 `Member`/`Delivery` 新增结构字段，为保证全仓编译通过，在以下文件的字面量构造处仅补充 `hosting_mode: HostingMode::Managed, last_external_seen_at: None` 或 `delivery_mode: DeliveryMode::Push`，零业务逻辑改动：`crates/conflua-storage/tests/postgres_integration.rs`、`crates/conflua-http/src/desktop_routes.rs`、`crates/conflua-http/src/routes/{members/mod,members/sessions,messages,rooms,runtimes,tasks}.rs`、`crates/conflua-cli/src/desktop_host.rs`。
- **检查结果**：
  - `cargo fmt --all -- --check`：✅ 通过
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`：✅ 通过（0 warnings）
  - `cargo test --workspace --locked --offline`：✅ 全仓 387 个测试全部通过（0 failed；含新增迁移 `0005 -> 0006`、`external_session_inbox_pull_ack_and_push_dispatch_isolation`、`validate_caller_session` 追踪与节流、`coordinator_skips_pull_and_external_and_defers_external_collision_without_spawn`、`start_live_runtimes_shares_external_session_tracker_with_app_state` 等回归用例）
  - `git diff --check`：✅ 通过
- **风险与阻塞**：无阻塞；T02 可直接基于上述 Storage / `ExternalSessionTracker` 原语接入 HTTP `hostingMode`/`inbox` 路由、CLI `conflua inbox` 与 MCP 工具。PostgreSQL 集成测试在当前本机无 PG 实例环境下按既有策略跳过（0 failed），所有 PostgreSQL SQL 已同步实现并通过编译与静态检查。
