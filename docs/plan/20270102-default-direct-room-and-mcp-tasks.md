# Plan / 计划：default-direct-room-and-mcp-tasks

最后修改时间: 2027-01-02 00:40:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`（状态：`Accepted`，来源频道 `0SQ6VNN8406ZX` `seq: 5, 7, 9, 11, 13`）
- 覆盖验收编号：`A01`–`A07`
- 频道主任务：`T1`

## Technical decisions / 技术设计与决策

1. **项目模式标记属性（`RoomKind`）**：
   - 在 `conflua_domain::models` 新增枚举 `RoomKind { Project, Direct }`（serde `rename_all = "lowercase"`，默认 `Project`）；
   - `Room` 结构体新增 `#[serde(default)] pub room_kind: RoomKind`（序列化字段 `roomKind`），提供派生辅助 `is_direct(&self) -> bool` 与 `is_system(&self) -> bool`，统一控制后端强保护与前端 UI 行为。
2. **双库正向迁移 `0010_room_kind_and_direct_chat`（SQLite + PostgreSQL 对称）**：
   - `migrations/sqlite/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql` 与 `migrations/postgresql/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql`：
     - `rooms` 表新增 `room_kind TEXT NOT NULL DEFAULT 'project' CHECK(room_kind IN ('project', 'direct'))`；
     - 新增局部唯一索引 `CREATE UNIQUE INDEX IF NOT EXISTS rooms_single_active_direct ON rooms(room_kind) WHERE room_kind = 'direct' AND is_deleted = 0;` 确保任意时刻最多存在 1 个活跃内置直聊项目；
   - 在 `crates/conflua-storage/src/migrations.rs` 接续 `0009_cross_channel_message_sender` 注册双库 `0010` revision。
3. **内置默认目录与两启动入口幂等初始化**：
   - `conflua_domain::config::AppPaths` 新增 `pub chats_dir: PathBuf`（派生自 `user_root.join("chats")`，桌面默认即 `~/.conflua/chats/`）；
   - `Storage` 新增幂等初始化方法 `ensure_default_direct_room(&self, chats_dir: &Path) -> Result<Room, DomainError>`：
     1. 自动执行 `std::fs::create_dir_all(chats_dir)` 并规范化路径；
     2. 若已存在活跃 `room_kind = 'direct'` 项目，直接校验其默认频道完整后返回；
     3. 若不存在但已有绑定同一规范化路径的存量活跃普通项目，平滑将其升级标记为 `room_kind = 'direct'` 且清空 `repository_key`（避免唯一路径冲突导致老用户启动失败）；
     4. 否则新建 `room_kind = 'direct'` 项目（原始名 `"Chats"`、描述 `""`、`repository_key = None`）及其默认活跃频道与固定人类成员。
   - 独立服务入口 `crates/conflua-server/src/main.rs` 与桌面嵌入式入口 `crates/conflua-desktop-runtime/src/lib.rs` 在执行完数据库迁移后统一调用 `ensure_default_direct_room`，保证双形态行为完全一致。
4. **内置默认项目全链路硬保护（HTTP / CLI / MCP）**：
   - `DELETE /api/room/{room_id}`（`room_delete`）：若 `room.is_direct()` 直接拒绝，返回 `409 system_room_protected`；
   - `PATCH /api/room/{room_id}`（`room_update`）：若 `room.is_direct()` 且请求试图修改 `workspacePath` 为非锁定路径，返回 `409 system_room_protected`；
   - `POST /api/room/{room_id}/channel`（`channel_create`）：若 `room.is_direct()` 且 `use_worktree == true`，返回 `409 worktree_not_supported`；
   - `room_worktree_context`：对 `room.is_direct()` 返回非 Git / 不支持 Worktree 语义。
5. **跨项目任务管理开放（HTTP / CLI / MCP / Skill）**：
   - `crates/conflua-http/src/routes/tasks.rs` 的 `list_tasks`、`get_task`、`get_task_by_seq`、`create_task`、`update_task`、`delete_task` 及批量清理端点，将 `validate_caller_session` 从「强制要求加入目标频道」调整为跨项目管理校验：
     - 不带 `X-Conflua-Session-Id`：沿用现有 Web 人类调用路径；
     - 携带 `X-Conflua-Session-Id`：校验格式合法且为已知会话（或活跃系统/托管/外部会话，复用管理类会话校验口径），若在目标频道有成员身份则取其 `member_id`，否则以跨项目管理身份放行；
     - `create_task` 外键兜底：仅当调用者会话在目标频道有 `member_id` 时记为 `created_by_member_id`，否则回退为目标频道固定人类成员（满足 `FOREIGN KEY(room_id, channel_id, created_by_member_id) REFERENCES members(room_id, channel_id, id)`）；
     - 写操作（`create` / `update` / `delete` / `clear`）严格保留 `ch.require_active()`（目标归档频道仍返回 `409 channel_archived`）。
6. **前端护栏与本地化展示（`web/`）**：
   - `Room` 类型增加 `roomKind?: "project" | "direct"`（缺省按 `"project"` 兼容旧主机）；
   - 新增共享判定辅助（`isDirectRoom(room)`、`displayRoomName(room, t)`）：中文展示「对话」，英文展示 `Chats`；
   - 桌面项目切换器（`RoomSwitcher.vue`）、总览弹窗（`RoomOverviewDialog.vue`）与移动端选择器（`MobileRoomPicker.vue`）将内置默认项目固定置顶、不参与折叠/取消折叠与拖拽排序、隐藏删除与折叠菜单项、显示对话图标；编辑项目弹窗对默认项目锁定工作目录只读；新建频道弹窗（`ChannelCreateDialog.vue`）在默认项目下隐藏 Git Worktree 勾选区。

## Implementation steps / 实施步骤

1. **T01（存储与启动底座）**：完成 `RoomKind`、`AppPaths::chats_dir`、双库 `0010` 迁移、`Storage::ensure_default_direct_room` 及 `conflua-server` / `conflua-desktop-runtime` 启动接入与存储单测。
2. **T02（HTTP 保护与跨项目任务开放）**：基于 T01 落地默认项目禁删/锁目录/禁 Worktree 硬保护，开放 `tasks.rs` 跨项目增删改查并处理 `created_by_member_id` 外键回退，补齐 HTTP 单测与集成测试。
3. **T03（CLI / MCP 与 Skill 同步，与 T04 并行）**：更新 `crates/conflua-cli/src/mcp/catalog.json`、CLI 错误映射与 `plugins/conflua/skills/{conflua,lead}/SKILL.md`，补齐契约测试。
4. **T04（Web 前端默认项目护栏，与 T03 并行）**：完成 `Room.roomKind` 识别、内置项目置顶/本地化/图标/禁删/禁折叠/锁目录/隐 Worktree 及 Vitest 单测。
5. **T05（独立审查验收与独立提交）**：审阅 T01–T04 真实 diff，对照 `A01`–`A07` 实跑全仓 `make check`、`make test` 与 `git diff --check`，形成验证文档并完成意图 1 独立提交。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `D:/SourceCodes/mywork/conflua`（基线 `8ae28386`），来源频道 `0SQ6VNN8406ZX` `seq: 5, 7, 9, 11, 13`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T19 | `docs/task/20270102-default-direct-room-and-mcp-tasks/T01-storage-schema-and-bootstrap.md` | 无 | `RoomKind`、`AppPaths::chats_dir`、双库 `0010` 迁移、两启动入口幂等初始化及单测（A01、A02） |
| T02 | T24 | `docs/task/20270102-default-direct-room-and-mcp-tasks/T02-http-guards-and-cross-project-tasks.md` | T01 | 默认项目禁删/锁目录/禁 Worktree 硬保护、跨项目 `task_*` 全接口开放及外键回退单测（A03、A04） |
| T03 | T28 | `docs/task/20270102-default-direct-room-and-mcp-tasks/T03-cli-mcp-and-skills-sync.md` | T02 | `conflua-cli` / MCP `catalog.json` / `conflua` & `lead` Skill 同步与契约单测（A04、A06） |
| T04 | T29 | `docs/task/20270102-default-direct-room-and-mcp-tasks/T04-web-default-room-guardrails.md` | T02 | Web 默认项目置顶本地化「对话/Chats」、禁删禁折叠、锁目录与隐藏 Worktree 及单测（A05） |
| T05 | T33 | `docs/task/20270102-default-direct-room-and-mcp-tasks/T05-verification-and-commit.md` | T03、T04 | 独立 diff 审查、全仓门禁复验、验证报告与意图 1 独立提交（A01–A07） |

- 集成顺序与责任：`T01 → T02 → (T03 || T04) → T05`。`T03`（`crates/conflua-cli/**` + `plugins/**`）与 `T04`（`web/**`）可写文件完全隔离，可由后端/CLI 与前端并行推进；`T05` 由独立验收角色核验真实 diff 与全仓门禁后执行意图 1 独立提交，解锁意图 2。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
  - Web：`pnpm --dir web run typecheck`、`pnpm --dir web run lint`、`pnpm --dir web run format`、`pnpm --dir web run test`、`pnpm --dir web run build`
  - 全仓：`make check`、`make test`、`git diff --check`
- **提交纪律**：意图 1 独立验收全部通过后单独执行一次清晰提交，再启动意图 2。
