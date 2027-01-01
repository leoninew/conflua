# Task / 子任务 T01：direct-channel-state-storage

最后修改时间: 2027-01-02 01:15:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-runtime-pipeline.md`、`docs/plan/20270102-direct-chat-runtime-pipeline.md`（Rev 1，对应频道任务 `T20`，父任务 `T2`）
- **交付目标与验收**：完成 SQLite + PostgreSQL 双库 `0011_direct_chat_channel_state` 正向迁移、直聊频道活跃绑定（`runtime / model / reasoning_effort / 隐式 member_id / session_id`）及消息 `message_kind / meta_json` 领域与仓储实现，满足验收 `A01`、`A05` 存储侧要求。
- **可写范围与前置依赖**：
  - 前置依赖：意图 1（`T1`）验收提交；与本意图 `T02`（`conflua-runtimes`）完全隔离可并行
  - 建议角色：后端（Rust 存储）
  - 可写文件边界：
    - `migrations/sqlite/sql/0011_direct_chat_channel_state/**`
    - `migrations/postgresql/sql/0011_direct_chat_channel_state/**`
    - `crates/conflua-domain/src/models.rs`
    - `crates/conflua-storage/**`
- **实施步骤与检查入口**：
  1. 新增双库 `0011_direct_chat_channel_state` SQL：
     - 新增 `direct_channel_state` 表（`room_id, channel_id` 主键，外键指向 `channels(room_id, id)`，保存 `runtime, model, reasoning_effort, member_id, session_id, updated_at`）；
     - `messages` 表新增 `message_kind TEXT NOT NULL DEFAULT 'chat'`（`'chat' | 'system_notice'`）与可空 `meta_json TEXT`。
  2. 在 `crates/conflua-storage/src/migrations.rs` 注册双库 `0011` revision 并补齐 `0010 -> 0011` 升级单测。
  3. 在 `crates/conflua-domain/src/models.rs` 扩展 `DirectChannelState`、`MessageKind` 与 `Message` 可选 `message_kind` / `direct_meta` 字段（普通消息序列化保持默认简洁、向后兼容）。
  4. 在 `crates/conflua-storage/src/repo/` 实现直聊频道状态读写、原子切换活跃 Agent/会话绑定、自动生成/复用频道隐式 Agent 成员，以及落库直聊用户消息/助手回复/系统切换提示消息的原子方法。
  5. 补齐 `conflua-storage` 单元与集成测试（迁移、隐式成员复用、跨 Agent 切换保留历史消息、普通消息零回归）。
  6. 必跑检查：`cargo test -p conflua-domain -p conflua-storage --locked`、`cargo clippy -p conflua-domain -p conflua-storage --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，`develop @ 284b564e`（严格隔离 `crates/conflua-runtimes/**`、`web/**` 与 `src/`，未执行 `git commit`）
- 实际变更与偏差：
  - `migrations/sqlite/sql/0011_direct_chat_channel_state/01_direct_chat_channel_state.up.sql` 与 `migrations/postgresql/sql/0011_direct_chat_channel_state/01_direct_chat_channel_state.up.sql`：对称新增 `direct_channel_state` 表（`(room_id, channel_id)` 主键，外键指向 `channels(room_id, id) ON DELETE CASCADE`），并为 `messages` 新增 `message_kind TEXT NOT NULL DEFAULT 'chat'`（`CHECK (message_kind IN ('chat', 'system_notice'))`，PG 端使用幂等 `DO $$ ... $$` 块）与可空 `meta_json TEXT`。
  - `crates/conflua-storage/src/migrations.rs`：接续 `0010` 注册双库 `0011` revision（`sqlite_direct_chat_channel_state_20270102` / `postgresql_direct_chat_channel_state_20270102`），更新既有 head revision 断言，新增 `sqlite_incremental_upgrade_from_0010_adds_direct_channel_state_and_message_meta` 与 `postgres_0011_sql_splits_into_expected_statements`。
  - `crates/conflua-domain/src/models.rs`：新增 `MessageKind { Chat, SystemNotice }`（`Default = Chat`、serde `rename_all = "snake_case"`、`is_chat`）、`DirectMessageMeta`（含 `runtime`、`model`、`reasoning_effort`、`turn_id`、`turn_status`、`notice_kind`、`previous_runtime`、`previous_model`）、`DirectChannelState`，并在 `Message` 上扩展 `#[serde(default, skip_serializing_if = "MessageKind::is_chat")] pub message_kind: MessageKind` 与 `#[serde(default, skip_serializing_if = "Option::is_none")] pub direct_meta: Option<DirectMessageMeta>`（普通消息 JSON 零噪音向后兼容）；补齐 `message_kind_and_direct_meta_default_cleanly_and_roundtrip` 单测。
  - `crates/conflua-storage/src/repo/direct.rs`（并在 `repo/mod.rs`、`lib.rs` 导出）：实现双库对称的 `get_direct_channel_state`、`upsert_direct_channel_state`、`clear_direct_channel_state`、`switch_direct_channel_agent_atomic`（校验频道活跃、原子 upsert `sessions`、同 `session_id` 复用隐式成员、新会话自动去重成员名避开 `members_active_name` 冲突、保留旧 Agent 成员保障历史消息外键、可选原子写入 `system_notice` 切换提示并广播 `room_events`）与 `publish_direct_message_atomic`；补齐 CRUD 与跨 Agent 切换保留历史单测。
  - `crates/conflua-storage/src/repo/messages/{mod,helpers,context_inbox,publish,queries,queue}.rs`：所有 `messages` 读写 SQL 对称接入 `message_kind` 与 `meta_json`；将 `insert_message_*` / `append_room_event_*` / `require_active_channel_*` 可见性放宽为 `pub(in crate::repo)` 供 `direct.rs` 复用。
  - 全量 `Message { ... }` 字面量最小编译补齐（`crates/conflua-storage` 与 `crates/conflua-http` 共 12 个文件 52 处补齐 `message_kind: MessageKind::Chat`、`direct_meta: None`）。
- 检查结果：
  - `cargo test -p conflua-domain -p conflua-storage --locked`：通过（`conflua-domain` 32 passed；`conflua-storage` 61 unit + 3 `postgres_integration` + 13 `storage_integration` passed；0 failed）
  - `cargo clippy -p conflua-domain -p conflua-storage --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo fmt -p conflua-domain -p conflua-storage -p conflua-http --check`：通过
- 风险与阻塞：无；因与 T02（`crates/conflua-runtimes`）并行，未在本次单独运行依赖 `conflua-runtimes` 的 `conflua-http` 全量测试，留待 T03 合流验证。
