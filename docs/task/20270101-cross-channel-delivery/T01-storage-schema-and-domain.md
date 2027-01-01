# Task / 子任务 T01：storage-schema-and-domain

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270101-cross-channel-delivery.md`、`docs/plan/20270101-cross-channel-delivery.md`（Rev 1，对应频道任务 `T1`）
- **交付目标与验收**：完成 SQLite 与 PostgreSQL 双库 `0009_cross_channel_message_sender` 正向迁移、`Message` 领域模型扩展与存储层跨频道发布/查询/投递 claim 支持，满足验收 `A01`、`A02` 的存储基座要求。
- **可写范围与前置依赖**：
  - 前置依赖：无
  - 可写文件边界：
    - `migrations/sqlite/sql/0009_cross_channel_message_sender/01_cross_channel_message_sender.up.sql`
    - `migrations/postgresql/sql/0009_cross_channel_message_sender/01_cross_channel_message_sender.up.sql`
    - `crates/conflua-domain/src/models.rs`
    - `crates/conflua-storage/src/migrations.rs`
    - `crates/conflua-storage/src/repo/messages/**`
    - `crates/conflua-storage/tests/**`
- **实施步骤与检查入口**：
  1. 在 `crates/conflua-storage/src/migrations.rs` 中调整 `migrate_sqlite`：当存在待执行步骤时，在独立连接上于事务外关闭 `PRAGMA foreign_keys = OFF`，执行完 SQL 后事务提交前运行 `PRAGMA foreign_key_check` 校验零违例，提交/失败后均恢复 `PRAGMA foreign_keys = ON`。
  2. 新增 SQLite 与 PostgreSQL `0009_cross_channel_message_sender` 迁移 SQL 并在 `SQLITE_MIGRATIONS` / `POSTGRESQL_MIGRATIONS` 注册：
     - `messages` 新增非空 `sender_channel_id TEXT`，存量回填为 `channel_id`；
     - SQLite 重建 `messages` 表将外键调整为 `FOREIGN KEY(room_id, sender_channel_id, publisher_id) REFERENCES members(room_id, channel_id, id)`，完整重建 `messages_publication`、`messages_sender_page`、`messages_active_channel_seq` 索引；
     - PostgreSQL 新增列、回填、设 `NOT NULL`，用 `DO $$ ... END $$;` 动态移除旧的 `(room_id, channel_id, publisher_id)` 外键并添加新外键。
  3. 在 `crates/conflua-domain/src/models.rs` 的 `Message` 结构体新增：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_id: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_name: Option<String>`
     并兼容全仓结构体初始化（确保现有构造默认 `None` 或仅跨频道赋值）。
  4. 更新 `crates/conflua-storage/src/repo/messages/{mod,publish,helpers,queries,deliveries,context_inbox}.rs`：
     - `insert_message_*` 写入 `sender_channel_id`（`message.sender_channel_id.as_deref().unwrap_or(channel_id)`）；
     - `hydrate_messages_*` 读取 `sender_channel_id`，按 `(room_id, sender_channel_id, publisher_id)` 批量查询发送者名称（不限 `is_deleted`）；**仅当 `sender_channel_id != channel_id` 时**填充 `Message.sender_channel_id = Some(...)` 及查库填充 `sender_channel_name`（含归档/软删频道）；同频道保持 `None`；
     - `ClaimedDeliveryRecord`（`deliveries.rs`）读取 `messages.sender_channel_id`，按 `(room_id, sender_channel_id, publisher_id)` 查 `sender_name`，并在 `sender_channel_id != channel_id` 时向调用方传出 `sender_channel_id: Some(...)`（同频道 `None`）；
     - 补齐按 `session_id` 查询同 Room 活跃频道成员的存储辅助方法（供 T02 鉴权与消歧复用）。
  5. 补齐 `conflua-storage` 迁移单测（空库新建、从 `0008` 升级保留存量消息并验证外键）与跨频道消息写入/回溯/hydrate/claim 单测。
  6. 必跑检查：`cargo test -p conflua-domain -p conflua-storage --locked`、`cargo clippy -p conflua-domain -p conflua-storage --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop @ d571d62c`，未执行 `git commit`）
- 实际变更文件：
  - 新增迁移 SQL：
    - `migrations/sqlite/sql/0009_cross_channel_message_sender/01_cross_channel_message_sender.up.sql`（重建 `messages` 增加非空 `sender_channel_id` 并回填 `channel_id`，外键指向 `(room_id, sender_channel_id, publisher_id) -> members(room_id, channel_id, id)`，按 `rowid ASC` 拷贝存量数据并重建 `messages_publication`、`messages_sender_page`、`messages_active_channel_seq` 三个索引）
    - `migrations/postgresql/sql/0009_cross_channel_message_sender/01_cross_channel_message_sender.up.sql`（`ADD COLUMN IF NOT EXISTS`、回填、`SET NOT NULL`，`DO $$ ... END $$;` 基于 `'messages'::regclass` / `'members'::regclass` 隔离当前 `search_path` 动态查删旧 `(room_id, channel_id, publisher_id)` 外键并幂等新增 `messages_sender_member_fkey`）
  - 领域模型与迁移器：
    - `crates/conflua-domain/src/models.rs`：`Message` 新增 `sender_channel_id`、`sender_channel_name`（均带 `#[serde(default, skip_serializing_if = "Option::is_none")]`）
    - `crates/conflua-storage/src/migrations.rs`：注册 `sqlite_cross_channel_message_sender_20270101` 与 `postgresql_cross_channel_message_sender_20270101`；`migrate_sqlite` 改为独立连接预检 `alembic_version`，仅在存在待执行步骤时于事务外关闭 `PRAGMA foreign_keys = OFF`，提交前执行 `PRAGMA foreign_key_check` 断言零违例，无论成败显式回滚/提交后均恢复 `PRAGMA foreign_keys = ON`；更新既有 revision 断言并新增 `0008 -> 0009` 重建与索引/外键验证、FK 违例回滚与恢复、`postgres_0009_sql_splits_into_expected_statements` 单测
  - 消息存储与会话成员辅助：
    - `crates/conflua-storage/src/repo/messages/mod.rs`：`ClaimedDeliveryRow` 新增 `sender_channel_id: Option<String>`
    - `crates/conflua-storage/src/repo/messages/helpers.rs`：`insert_message_*` 写入 `sender_channel_id.unwrap_or(channel_id)`；`hydrate_messages_*` 读取 `sender_channel_id`，按 `(room_id, sender_channel_id, publisher_id)` 批量查询发送者名（SQLite `(channel_id, id) IN (VALUES ...)` 按 250 对分块，PG `unnest($2::text[], $3::text[])`，不过滤 `is_deleted`）；仅当 `sender_channel_id != channel_id` 时查 `channels`（不限归档/软删）并填充 `Some(...)`，同频道保持 `None`（且不产生额外 `channels` 查询）
    - `crates/conflua-storage/src/repo/messages/{publish,queries,queue,context_inbox}.rs`：所有供给 `hydrate_message*` 的 `SELECT` 补齐 `sender_channel_id`
    - `crates/conflua-storage/src/repo/messages/deliveries.rs`：`claim_next_pending_delivery_in_channel`（SQLite/PG）读取 `messages.sender_channel_id`，按 `(room_id, sender_channel_id, publisher_id)` 查 `sender_name`，仅跨频道时输出 `sender_channel_id: Some(...)`
    - `crates/conflua-storage/src/repo/member_ops/{mod,sessions}.rs`、`crates/conflua-storage/src/repo/mod.rs`、`crates/conflua-storage/src/lib.rs`：新增并导出 `RoomSessionMember` 与 `Storage::list_room_active_members_by_session_id`（按 `default DESC, created_at ASC, id ASC` 排序，严格限定未删 room 与 active/未删 channel）
    - `crates/conflua-storage/src/repo/messages/tests.rs`：新增 `cross_channel_message_publish_hydrate_serde_claim_and_session_lookup`（覆盖同频道 JSON 零新增字段与 `None`、跨频道写入/幂等回放/`find_publication_state`/窗口/队列/收件箱/`claim`、软删发送者与归档/软删源频道名称回退、同 Room 多频道活跃成员查询与大小写不敏感/跨 Room 隔离）
  - 下游 `Message { ... }` 字面量补齐（均填 `sender_channel_id: None, sender_channel_name: None`）：
    - `crates/conflua-storage/src/repo/rooms/tests.rs`、`crates/conflua-storage/tests/{storage_integration,postgres_integration}.rs`
    - `crates/conflua-http/src/{desktop_routes,error}.rs`、`crates/conflua-http/src/routes/messages/{publish,tests}.rs`、`crates/conflua-http/src/routes/rooms/tests.rs`、`crates/conflua-http/src/routes/members/tests.rs`、`crates/conflua-http/src/runtime_adapter/tests.rs`、`crates/conflua-http/tests/protocol_and_lifecycle.rs`
- 偏差记录：
  - 按子任务步骤 4「补齐按 `session_id` 查询同 Room 活跃频道成员的存储辅助方法」，额外修改了 `crates/conflua-storage/src/repo/member_ops/{mod,sessions}.rs`、`repo/mod.rs` 与 `lib.rs`（原边界清单未显式列出 `member_ops/`）。
  - 按约束 4 保证全仓可编译，一并补齐 `conflua-storage` 与 `conflua-http` 中既有 `Message { ... }` 字面量字段。
- 检查结果：
  - `cargo test -p conflua-domain -p conflua-storage --locked`：通过（`conflua-domain` 29/29、`conflua-storage` unit 52/52、`storage_integration` 13/13、`postgres_integration` 3 项因未设置 `CONFLUA_TEST_POSTGRES_URL` 自动跳过，0 失败）
  - `cargo clippy -p conflua-domain -p conflua-storage --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo check --workspace --all-targets --locked`：通过
  - `git diff --check`：通过
  - `rustfmt` 修正新增测试排版后复跑 `cargo fmt --check && cargo test -p conflua-storage --locked --lib`：通过（52/52）
- 风险与阻塞：无；本地未配置 `CONFLUA_TEST_POSTGRES_URL`，PostgreSQL `0009` 迁移与 `unnest` 查询已通过 SQL 切分校验与编译检查，真库执行待 CI / 有 PG 环境复验（T05）。
