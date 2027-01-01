# Task / 子任务 T01：storage-schema-and-bootstrap

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`、`docs/plan/20270102-default-direct-room-and-mcp-tasks.md`（Rev 1，对应频道任务 `T19`，父任务 `T1`）
- **交付目标与验收**：完成 `RoomKind` 领域枚举、`AppPaths::chats_dir`、SQLite/PostgreSQL 双库 `0010` 正向迁移、`Storage::ensure_default_direct_room` 幂等初始化以及独立服务/嵌入式桌面双启动入口接入，满足验收 `A01`、`A02`。
- **可写范围与前置依赖**：
  - 前置依赖：无
  - 建议角色：后端（Rust）
  - 可写文件边界：
    - `migrations/sqlite/sql/0010_room_kind_and_direct_chat/**`
    - `migrations/postgresql/sql/0010_room_kind_and_direct_chat/**`
    - `crates/conflua-domain/src/{config,models}.rs`
    - `crates/conflua-storage/**`
    - `crates/conflua-server/src/main.rs`
    - `crates/conflua-desktop-runtime/src/lib.rs`
    - （全仓结构体字面量最小编译补齐：`Room { ..., room_kind: RoomKind::Project }`）
- **实施步骤与检查入口**：
  1. 在 `crates/conflua-domain/src/config.rs` 的 `AppPaths` 新增 `chats_dir: PathBuf`（`user_root.join("chats")`）并补充单测。
  2. 在 `crates/conflua-domain/src/models.rs` 新增 `RoomKind { Project, Direct }`（默认 `Project`，serde 小写）并为 `Room` 增加 `room_kind: RoomKind` 与 `is_direct()` 辅助。
  3. 新增双库 `0010_room_kind_and_direct_chat` 迁移 SQL（`rooms` 新增非空默认 `'project'` 的 `room_kind` 列及单活跃 `'direct'` 局部唯一索引），在 `crates/conflua-storage/src/migrations.rs` 接续 `0009` 注册。
  4. 更新 `crates/conflua-storage/src/repo/rooms/**` 读写 `room_kind`，实现 `Storage::ensure_default_direct_room(chats_dir)`：自动 `create_dir_all`、存在即复核默认频道、存量同路径普通项目平滑升级标记并清 `repository_key`、否则新建默认直聊项目与默认频道。
  5. 在 `crates/conflua-server/src/main.rs` 与 `crates/conflua-desktop-runtime/src/lib.rs` 迁移完成后调用 `ensure_default_direct_room`。
  6. 补齐空库迁移、`0009 -> 0010` 升级、幂等重启初始化与存量同路径兼容单测。
  7. 必跑检查：`cargo test -p conflua-domain -p conflua-storage -p conflua-server -p conflua-desktop-runtime --locked`、`cargo clippy --workspace --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
