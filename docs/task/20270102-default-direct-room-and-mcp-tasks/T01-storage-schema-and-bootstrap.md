# Task / 子任务 T01：storage-schema-and-bootstrap

最后修改时间: 2027-01-02 00:40:00

## Review status / 审查状态

Accepted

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

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，`develop @ 09b46b0c`（未修改 `src/`，未执行 `git commit`）
- 实际变更与偏差：
  - `crates/conflua-domain/src/config.rs`：`AppPaths` 新增 `chats_dir: PathBuf`（`user_root.join("chats")`）并更新 `app_paths_derives_standard_layout` 断言。
  - `crates/conflua-domain/src/models.rs`：新增 `RoomKind { Project, Direct }`（`Default = Project`、serde `rename_all = "lowercase"`、`as_str`/`parse`）；`Room` 新增 `#[serde(default)] pub room_kind: RoomKind`（序列化字段 `roomKind`）与 `is_direct()` / `is_system()` 方法，并补齐 `room_kind_roundtrips_and_defaults_to_project` 单测。
  - `migrations/sqlite/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql` 与 `migrations/postgresql/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql`：对称新增 `rooms.room_kind`（`NOT NULL DEFAULT 'project'` + `CHECK (room_kind IN ('project', 'direct'))`）及单活跃 `direct` 局部唯一索引 `rooms_single_active_direct`（SQLite `is_deleted = 0`，PostgreSQL `NOT is_deleted`）。
  - `crates/conflua-storage/src/migrations.rs`：接续 `0009` 注册双库 `0010` revision（`sqlite_room_kind_and_direct_chat_20270102` / `postgresql_room_kind_and_direct_chat_20270102`），更新既有 head revision 断言，新增 `sqlite_incremental_upgrade_from_0009_adds_room_kind_and_unique_direct_index` 与 `postgres_0010_sql_splits_into_expected_statements` 测试。
  - `crates/conflua-storage/src/repo/rooms/{mod.rs,crud.rs,bootstrap.rs,tests.rs}`：读写 `room_kind`（普通 `update_room` / `update_room_atomic` 保持不改写 `room_kind`），新增 `Storage::ensure_default_direct_room(&self, chats_dir)`（自动 `create_dir_all` 与路径规范化/macOS 软链别名兼容、已有活跃 `direct` 时复核并修复默认活跃频道与固定人类成员、存量同路径活跃普通项目平滑升级为 `direct` 并清 `repository_key`、否则原子创建 `name = "Chats"` / `description = ""` / `repository_key = None` / `room_kind = 'direct'` 默认项目及其默认活跃频道与固定人类成员）；PostgreSQL 路径按 Level 0→1→2 顺序加锁；补齐幂等重启、默认频道修复与存量同路径平滑升级单测。
  - `crates/conflua-server/src/main.rs` 与 `crates/conflua-desktop-runtime/src/lib.rs`：迁移完成后统一调用 `storage.ensure_default_direct_room(&chats_dir)`。
  - 全仓 `Room { ... }` 结构体字面量最小编译补齐（共 53 处，跨 20 个文件，均补齐 `room_kind: conflua_domain::models::RoomKind::Project`）。
- 检查结果：
  - `cargo test -p conflua-domain -p conflua-storage -p conflua-server -p conflua-desktop-runtime --locked`：通过（`conflua-domain` 31 passed、`conflua-storage` 56 unit + 3 `postgres_integration` + 13 `storage_integration` passed、`conflua-server` 7 passed、`conflua-desktop-runtime` 13 passed；0 failed）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo fmt --all --check`：通过
- 风险与阻塞：无；注意本次环境未设置 `CONFLUA_TEST_POSTGRES_URL`，PostgreSQL `0010` 迁移仅通过 `sql_split` 语句切分单测验证，真实 PG 实库执行留待后续集成/验收环境复核。
