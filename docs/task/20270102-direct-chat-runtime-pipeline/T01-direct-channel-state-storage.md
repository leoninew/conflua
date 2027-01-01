# Task / 子任务 T01：direct-channel-state-storage

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
