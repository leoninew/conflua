# Verification / 验证：default-direct-room-and-mcp-tasks

最后修改时间: 2027-01-02 01:13:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`develop @ 09b46b0c`，对照 [意图文档](../intent/20270102-default-direct-room-and-mcp-tasks.md)（`A01`–`A07`、`D01`–`D04`）与 [总计划](../plan/20270102-default-direct-room-and-mcp-tasks.md)（Rev 1）对 `T01`–`T04` 全部 57 个修改文件与 7 个新增文件（含 2 份双库迁移 SQL、1 个存储引导模块与 2 个前端测试文件）完成两轮独立 diff 审查与全仓质量门禁实测。
- **首轮打回与复验闭环**：
  1. **首轮发现并打回的 2 项 A02 缺陷**：
     - `crates/conflua-http/src/state.rs` 的 4 个 `attach_room*_repository_key*` 方法未对 `room.is_direct()` 短路，导致当 `chats_dir` 位于 Git 仓库内（例如 `CONFLUA_PROFILE=debug` 派生的 `<repo>/data/chats`）时，`repositoryKey` 泄漏至跨设备项目穿梭（`remote_routes.rs` `/api/remote/peer-projects`）、频道快照/WS 元数据（`events_ws.rs`）与成员元数据（`members/helpers.rs`）。
     - `crates/conflua-storage/src/repo/rooms/bootstrap.rs` 查询人类成员时带了 `is_deleted = 0 / NOT is_deleted` 过滤，未对齐基线无过滤唯一索引 `members_human`，遇到软删人类成员会撞唯一约束；另历史路径匹配 `legacy_match` 未先做词法规范化。
  2. **定向修复复验（全部通过）**：
     - [crates/conflua-http/src/state.rs](../../crates/conflua-http/src/state.rs) 全部 4 个 `attach_room*_repository_key*` 方法统一在入口短路 `room.is_direct()` 并置 `room.repository_key = None`（不触发缓存或 Git 探测），[crates/conflua-http/src/routes/rooms/crud.rs](../../crates/conflua-http/src/routes/rooms/crud.rs) 随之精简，[crates/conflua-http/src/routes/rooms/tests.rs](../../crates/conflua-http/src/routes/rooms/tests.rs) 新增 `direct_room_inside_git_repo_never_leaks_repository_key` 回归测试并全绿；
     - [crates/conflua-storage/src/repo/rooms/bootstrap.rs](../../crates/conflua-storage/src/repo/rooms/bootstrap.rs) SQLite/PostgreSQL 双路径改为无 `is_deleted` 过滤查询人类成员并在软删态下 `UPDATE` 复活 + 写 `'member'` 事件，`legacy_match` 经 `normalize_dir_lexical` 再算路径身份，[crates/conflua-storage/src/repo/rooms/tests.rs](../../crates/conflua-storage/src/repo/rooms/tests.rs) 新增 `ensure_default_direct_room_revives_soft_deleted_human_and_matches_unnormalized_legacy_path` 并全绿。
- **各子任务集成与范围边界核对**：
  - **T01**（[T01 任务文档](../task/20270102-default-direct-room-and-mcp-tasks/T01-storage-schema-and-bootstrap.md)）：`RoomKind`、`AppPaths::chats_dir`、双库 `0010` 迁移、`Storage::ensure_default_direct_room`（含双库软删复活与 PG 锁序 Level 0→1→2）、`conflua-server` 与 `conflua-desktop-runtime` 双启动入口及全仓 `Room` 结构体字面量编译补齐均核验无误。
  - **T02**（[T02 任务文档](../task/20270102-default-direct-room-and-mcp-tasks/T02-http-guards-and-cross-project-tasks.md)）：`delete_room` / `update_room` / `create_channel` / `room_worktree_context` 硬保护、`AppState` 统一清空 `repository_key`、`validate_cross_project_caller_session` 与 `tasks.rs` 全 7 个端点跨项目管理、外键回退固定人类成员与归档拒写均核验无误。
  - **T03**（[T03 任务文档](../task/20270102-default-direct-room-and-mcp-tasks/T03-cli-mcp-and-skills-sync.md)）：`crates/conflua-cli` 客户端与 MCP 调度无前置成员拦截、透传 `roomKind` 与 `409`/`404` 错误码；`catalog.json`、`plugins/conflua/skills/conflua/SKILL.md`、`plugins/conflua/skills/lead/SKILL.md` 及 `plugins/conflua/skills/lead/references/dispatch-and-acceptance.md` 口径完全同步，契约单测全绿。
  - **T04**（[T04 任务文档](../task/20270102-default-direct-room-and-mcp-tasks/T04-web-default-room-guardrails.md)）：`Room.roomKind?: "project" | "direct"` 缺省向后兼容、三端置顶不可折叠、本地化「对话 / Chats」与 `chat` 图标、隐藏删除/折叠菜单并二次拦截、编辑弹窗锁定目录且提交不含 `workspacePath`、新建频道隐藏并归零 Worktree；未提前隐藏成员/任务/队列页签，未改动 `web/pnpm-lock.yaml`。
  - **隔离红线**：已冻结的 Python `src/` 目录零改动；未改动 `crates/conflua-workspace`；本验证阶段未执行 `git commit` 或 `git push`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | [migrations/sqlite/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql](../../migrations/sqlite/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql) 与 [migrations/postgresql/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql](../../migrations/postgresql/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql) 对称新增 `rooms.room_kind`（`NOT NULL DEFAULT 'project'` + `CHECK (room_kind IN ('project', 'direct'))`）及单活跃 `direct` 局部唯一索引 `rooms_single_active_direct`；[crates/conflua-storage/src/migrations.rs](../../crates/conflua-storage/src/migrations.rs) 注册 `0010` revision，单测验证空库初始化、`0009 -> 0010` 无损增量升级、CHECK 与唯一索引约束及 PG SQL 切分；[crates/conflua-domain/src/models.rs](../../crates/conflua-domain/src/models.rs) 验证 `RoomKind` 缺省反序列化为 `Project`。 |
| A02 | 通过 | [crates/conflua-domain/src/config.rs](../../crates/conflua-domain/src/config.rs) 新增 `AppPaths::chats_dir = user_root.join("chats")`；[crates/conflua-storage/src/repo/rooms/bootstrap.rs](../../crates/conflua-storage/src/repo/rooms/bootstrap.rs) 实现幂等 `Storage::ensure_default_direct_room`（自动创建目录、已有 `direct` 复核并修复默认活跃频道与软删人类成员、同路径存量普通项目平滑升级且兼容未规范化历史路径、PG 按 Level 0→1→2 锁序加锁）；[crates/conflua-server/src/main.rs](../../crates/conflua-server/src/main.rs) 与 [crates/conflua-desktop-runtime/src/lib.rs](../../crates/conflua-desktop-runtime/src/lib.rs) 双入口在迁移后统一调用；[crates/conflua-http/src/state.rs](../../crates/conflua-http/src/state.rs) 全部 4 个 `attach_room*_repository_key*` 方法对直聊项目短路置 `None`，回归单测 `direct_room_inside_git_repo_never_leaks_repository_key` 证明即使 `chats_dir` 位于真实 Git 仓库内，`list_rooms`、`update_room`、`channel_snapshot` 及批量解析（`list_peer_projects` 路径）均恒返回 `repositoryKey: null`。 |
| A03 | 通过 | [crates/conflua-http/src/routes/rooms/crud.rs](../../crates/conflua-http/src/routes/rooms/crud.rs) 与 [crates/conflua-http/src/routes/rooms/channels.rs](../../crates/conflua-http/src/routes/rooms/channels.rs) 强制保护：`delete_room` 返回 `409 system_room_protected`，`update_room` 修改 `workspacePath` 返回 `409 system_room_protected`（允许同路径或仅改名），`create_channel(use_worktree=true)` 返回 `409 worktree_not_supported`，`room_worktree_context` 直接返回 `{ isGitRepo: false, isRepositoryRoot: false, errorCode: "worktree_not_supported" }`；HTTP 单测 `direct_room_guards_protect_delete_workspace_path_worktree_and_repo_key` 与 CLI/MCP 契约单测 `mcp_and_cli_direct_room_guards_and_cross_project_tasks` 均通过。 |
| A04 | 通过 | [crates/conflua-http/src/error.rs](../../crates/conflua-http/src/error.rs) 新增 `validate_cross_project_caller_session`（无/空头走 Web 人类路径、非法格式返回 `422 session_id_invalid`、目标频道成员返回 `Some(member_id)` 并更新外部心跳、全局已注册或活跃托管会话放行、未知会话返回 `404 session_not_found`）；[crates/conflua-http/src/routes/tasks.rs](../../crates/conflua-http/src/routes/tasks.rs) 全 7 个端点切换校验，`create_task` 跨项目时回退目标频道固定人类成员满足外键约束，全部写端点保留 `ch.require_active()`（`409 channel_archived`）；HTTP 与 CLI/MCP 跨项目任务 CRUD 测试全绿。 |
| A05 | 通过 | [web/src/services/roomApi.ts](../../web/src/services/roomApi.ts) 增加可选 `roomKind?: "project" | "direct"`（缺省按 `"project"` 处理）；[web/src/domains/room/projectDisplay.ts](../../web/src/domains/room/projectDisplay.ts) 与 [web/src/domains/room/roomTabCollapse.ts](../../web/src/domains/room/roomTabCollapse.ts) 集中实现本地化名称（「对话 / Chats」）、置顶不可折叠、禁拖拽重排与菜单项裁剪；[RoomSwitcher.vue](../../web/src/domains/room/RoomSwitcher.vue)、[RoomOverviewDialog.vue](../../web/src/domains/room/RoomOverviewDialog.vue)、[RoomOverviewItem.vue](../../web/src/domains/room/RoomOverviewItem.vue)、[MobileRoomPicker.vue](../../web/src/domains/room/MobileRoomPicker.vue)、[RoomSetupDialog.vue](../../web/src/domains/room/RoomSetupDialog.vue) 与 [ChannelCreateDialog.vue](../../web/src/domains/channel/ChannelCreateDialog.vue) 均完成护栏与双语文案（`zh-CN` / `en`）；Vitest 234 文件 / 1556 例全绿且生产构建通过。 |
| A06 | 通过 | [crates/conflua-cli/src/mcp/catalog.json](../../crates/conflua-cli/src/mcp/catalog.json)（`instructions` 及 `room_delete`/`room_update`/`channel_create`/`task_*` 描述）、[plugins/conflua/skills/conflua/SKILL.md](../../plugins/conflua/skills/conflua/SKILL.md)、[plugins/conflua/skills/lead/SKILL.md](../../plugins/conflua/skills/lead/SKILL.md) 与 [plugins/conflua/skills/lead/references/dispatch-and-acceptance.md](../../plugins/conflua/skills/lead/references/dispatch-and-acceptance.md) 全部同步为跨项目任务管理与系统直聊项目保护口径，无旧口径残留。 |
| A07 | 通过（待提交） | 复验阶段全仓 `make check`、`make test-python`、`make test-web`、`cargo test --workspace --exclude conflua-workspace --locked`、`cd web && corepack pnpm run build` 与 `git diff --check` 全部通过（未改动的 `conflua-workspace` 存在 1 例 macOS 基线既有失败，详见下节）；按分工本次不自行提交，交由主责复核后按 `/commit` 规范执行意图 1 独立提交。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `make check` | **通过**（exit 0）：`mypy` 14 files 0 issues；`ruff check .` 全过；`ruff format --check .` 1043 files formatted；`web` `vue-tsc --build`、`eslint .`、`prettier --check .` 全部通过；`cargo fmt --all --check` & `cargo clippy --workspace --all-targets -- -D warnings` 0 warnings。 |
| `make test-python` | **通过**（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py` — `219 passed in 5.20s`。 |
| `make test-web` | **通过**（exit 0）：Vitest `Test Files 234 passed (234)`、`Tests 1556 passed (1556)`。 |
| `cargo test --workspace --exclude conflua-workspace --locked` | **通过**（exit 0）：12 个工作区 crate 共 **547 passed, 0 failed, 4 ignored**（4 项为 `conflua-gate` 显式忽略压测），其中 `conflua-domain` 31、`conflua-storage` 57+3+13（含 `ensure_default_direct_room_revives_soft_deleted_human_and_matches_unnormalized_legacy_path`）、`conflua-server` 7、`conflua-desktop-runtime` 13、`conflua-http` 82+2+5+6（含 `direct_room_inside_git_repo_never_leaks_repository_key`）、`conflua-cli` 40+8+1、`conflua` 47、`conflua-desktop-host` 23+12、`conflua-gate` 47、`conflua-protocol` 8、`conflua-remote` 22、`conflua-runtimes` 120 全部通过。 |
| `cd web && corepack pnpm run build` | **通过**（exit 0）：`vue-tsc --build` + `vite build --mode release`，`4653 modules transformed`，`built in 30.67s`。*说明：本机非交互 shell PATH 无全局 `pnpm`，根目录执行 `corepack pnpm --dir web` 会命中 corepack 默认 `v12.30.1` 触发 `ERR_PNPM_BAD_PM_VERSION`，进入 `web/` 调用 `corepack pnpm` 自动匹配 `web/package.json` 声明的 `pnpm@10.34.9`。* |
| `git diff --check` | **通过**（exit 0）：全仓 0 空白/冲突标记告警。 |
| `make test`（首轮全量实跑，含 `conflua-workspace`） | **exit 2（基线既有问题）**：除未改动的 `crates/conflua-workspace/src/local_git_history.rs:1386`（`history_covers_root_merge_rename_binary_truncation_tags_detached_and_worktrees`）外其余全绿；单跑复现 `left: Some("main"), right: Some("wt-branch")`，已核实 `git status --porcelain -- crates/conflua-workspace` 为空，系基线 `1fef9f01`（`c83f449a`）在 macOS `/var`→`/private/var` tempdir 软链未规范化导致的既有测试 bug；按主责口径维持在意图 1 范围外，不混入提交。 |
| PostgreSQL 实库集成测试（`CONFLUA_TEST_POSTGRES_URL`） | **未实库运行（本地环境未配置 PG 实例）**：`crates/conflua-storage/tests/postgres_integration.rs` 3 项用例因环境变量未设置跳过；已通过 `postgres_0010_sql_splits_into_expected_statements` 单元测试并对照 `migrations/postgresql/sql/0001_baseline`、`0004`、`0006`、`0009` 人工逐行审计 `0010` SQL、`bootstrap.rs` 与 `crud.rs` 的全部 PG 语句、类型绑定与锁序（Level 0→1→2）。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**。意图 1（`20270102-default-direct-room-and-mcp-tasks`）的 `A01`–`A07`（除提交收口外）全部满足，首轮审查发现的 2 项 A02 缺陷均已定向修复并经回归单测与全仓门禁复验通过；可交由主责统筹统一复核后按 `/commit` 规范执行意图 1 独立提交，解锁意图 2。
- **剩余风险与后续关注项（非阻塞）**：
  1. **PostgreSQL 实库演进与引导实测**：本地环境无 `CONFLUA_TEST_POSTGRES_URL`，`0010` 迁移与 `Storage::ensure_default_direct_room` 的 PG 分支（含并发启动 advisory lock 与软删人类成员复活）尚未在真实 PostgreSQL 实例执行，建议在后续接入 PG 环境的集成流水线中带 `CONFLUA_TEST_POSTGRES_URL` 补跑一次 `conflua-storage` 实库验收。
  2. **`conflua-workspace` macOS 基线单测**：`crates/conflua-workspace/src/local_git_history.rs:1386` 在 macOS `/var -> /private/var` 软链下的既有用例失败独立于本意图，建议后续单独开小修（对 `tempdir` 测试路径 `canonicalize` 或在 `build_workspace_roots` 按物理路径去重）恢复 macOS 本机 `make test` 全绿。
  3. **跨意图演进衔接**：本意图仅落地内置直聊项目底座、硬保护、前端列表护栏与跨项目任务 MCP；未提前修改直聊消息管线（意图 2）、隐藏成员/任务/队列页签（意图 3）或新增全局管家抽屉（意图 4），后续意图可直接基于当前稳定契约继续推进。
