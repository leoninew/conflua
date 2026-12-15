# Task / 子任务 T01：backend-worktree-core-and-http

最后修改时间: 2026-12-15 21:10:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-worktree-branch-lifecycle.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-worktree-branch-lifecycle.md`（任务 `T01`，方案修订 `r1`，对应频道任务 `T1`=`0SHPPDM7W00P2`）
- 交付与验收：完成 `channels.base_branch` 双端数据库迁移、领域规则与 `GitWorktrees` 扩展、`ChannelService` 基准分支创建 / 房间 Git 上下文查询 / 删除前只读预检 / 策略 3 删除与 `ChannelDeletionPartialError` 扩展、HTTP 路由与后端单元测试（验收归属：`A01`、`A02`、`A04`、`A05`、`A07`）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `8b5c02f`，与 `T03` 目录完全隔离可并行）。
  - **可写文件范围**（严禁修改 `web/`、`plugins/`、`src/conflua/interfaces/_client_rooms.py`、`src/conflua/interfaces/cmds/`、`src/conflua/interfaces/mcp.py`、`src/conflua/interfaces/worktree_local.py`）：
    - `migrations/sqlite/versions/0004_channel_base_branch.py`（新增）
    - `migrations/sqlite/sql/0004_channel_base_branch/01_channel_base_branch.up.sql`（新增）
    - `migrations/postgresql/versions/0004_channel_base_branch.py`（新增）
    - `migrations/postgresql/sql/0004_channel_base_branch/01_channel_base_branch.up.sql`（新增）
    - `migrations/README.md`
    - `src/conflua/infrastructure/persistence/migrations.py`
    - `src/conflua/infrastructure/persistence/schema/models.py`
    - `src/conflua/infrastructure/persistence/schema/mappers.py`（按需核验）
    - `src/conflua/infrastructure/persistence/repositories/channels.py`（按需核验）
    - `src/conflua/domain/rooms/models/rooms.py`
    - `src/conflua/domain/rooms/channels.py`
    - `src/conflua/domain/rooms/worktrees.py`
    - `src/conflua/application/dto/channels.py`
    - `src/conflua/application/channels/ports.py`
    - `src/conflua/application/channels/service.py`
    - `src/conflua/application/errors/members.py`
    - `src/conflua/infrastructure/git/worktrees.py`
    - `src/conflua/interfaces/http/channels/routes.py`
    - `src/conflua/interfaces/http/exception_handlers.py`
    - 后端单测：`tests/unit/domain/test_worktrees.py`、`tests/unit/domain/test_channels_and_members.py`、`tests/unit/application/test_channel_service.py`、`tests/unit/interfaces/http/test_channels_routes.py`、`tests/unit/infrastructure/test_sqlite_database.py`、`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/infrastructure/test_schema_audit.py`（及新增 `tests/unit/infrastructure/test_git_worktrees.py`）
  - **共享契约约束**：严格遵循总计划第 3 节锁定的 JSON 字段名（camelCase）、HTTP 状态码与错误码，不得擅自更改字段名或删除已有字段。
- 技术方案与检查：
  1. **双端迁移与通道模型（A01）**：
     - 参照 `0003_task_timing` 新增 SQLite（`sqlite_channel_base_branch_20261215`）与 PostgreSQL（`postgresql_channel_base_branch_20261215`）迁移脚本，在 `channels` 表新增可空列 `base_branch TEXT`；同步更新 `MIGRATION_HEAD`、`POSTGRESQL_MIGRATION_HEAD` 与 `migrations/README.md`；
     - `ChannelRecord`、`Channel`、`new_channel` 新增 `base_branch: str | None = None`。
  2. **领域校验与 `GitWorktrees`（A02、A04、A05）**：
     - `domain/rooms/worktrees.py` 新增 `normalize_worktree_base_branch(value: str) -> str`（拒绝控制字符、空白、`-` 开头、`..`、`@{`、`//`、`~^:?*[\`、`.lock` 段等，非法抛 `RoomInputError(..., code="worktree_base_branch_invalid")`）；
     - `WorktreeDriver` 与 `GitWorktrees` 新增 `context`、`resolve_base`、`preview_removal`、`remove_worktree`、`delete_branch`（所有 git 引用/路径参数均使用 `--end-of-options` / `--` 传参防注入；`remove_worktree` 严禁 `--force`；`preview_removal` 同时检查 `branch_tip == base_commit`、合入 `HEAD`、合入 `base_branch` 三种安全状态并精确统计 `unmerged_commit_count`；`delete_branch` 在 `force=False` 且因跨基准分支导致 `git branch -d` 受限时，须复核当前 ref tip 仍等于 `safe_verified_tip` 后方可执行安全清理）。
  3. **`ChannelService` 与 HTTP 路由（A02、A04、A05）**：
     - `CreateChannel` 新增 `base_branch: NulFreeText | None = None`；`ChannelService.create` 拒绝非 worktree 传入 `base_branch`（`worktree_base_branch_requires_worktree`），传入不存在引用时报 `worktree_base_branch_not_found` 不回退 HEAD，留空时自动记录主目录当前分支（detached HEAD 记 `None`）；
     - 新增 `ChannelService.worktree_context(room_id)` 对应 `GET /api/room/{room_id}/worktree-context`（非 Git/非根返回 200 带 `errorCode`）；
     - 新增 `ChannelService.preview_worktree_removal(room_id, channel_id)` 对应 `GET /api/channel/{channel_id}/worktree-removal-preview`（非 worktree 报 `422 channel_not_worktree`）；
     - 扩展 `ChannelService.delete(..., remove_worktree=False, delete_branch=False, force_delete_branch=False)` 与 `DELETE /api/channel/{channel_id}`：严格按总计划第 3.4 节完成前置只读拦截（422/409 不删频道）、DB 软删、关闭会话、移除目录、删除分支；后置失败（含会话未关闭时跳过目录清理）统一构造 `ChannelDeletionPartialError` 并在 `channel_deletion_partial_handler` 输出 `sessionCloseFailures` + `worktreeCleanupFailure`（超时/unknown 返回 503，其余部分失败返回 409）。
  4. **测试约束与检查入口**：
     - 遵循 `tests/README.md`，单元测试使用局部替身或隔离临时仓库（验证 `GitWorktrees` 真实命令时严格使用 `tmp_path`，不触碰现场仓库）；
     - 检查命令：
       - `uv run --locked --no-sync mypy src tests`
       - `uv run --locked --no-sync mypy migrations`
       - `uv run --locked --no-sync ruff check .`
       - `uv run --locked --no-sync ruff format --check .`
       - `uv run --locked --no-sync pytest tests/unit/domain/test_worktrees.py tests/unit/application/test_channel_service.py tests/unit/interfaces/http/test_channels_routes.py tests/unit/infrastructure/test_sqlite_database.py tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/test_schema_audit.py`
       - `uv run --locked --no-sync pytest tests/unit`
  5. **风险提示**：
     - 同步检查既有 `ChannelService` 测试替身（fake `WorktreeDriver`）对新协议方法的适配，避免破坏既有单测；
     - 确认 `migrations/sqlite` 与 `migrations/postgresql` SQL 及版本号命名均符合 `test_schema_audit.py` 规则。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-worktree-branch-lifecycle.md`（`r1`），频道任务 `T1`（`0SHPPDM7W00P2`），分配编号 `A01-T01`，执行者 `后端开发`（`0SHPQM4GM00BH`），授权依据频道 `0SHPEDF7G00FC` `seq: 9`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215-branch`，基线 `8b5c02f`，无前置依赖
- 回报位置与渠道：写入本文档「进展与交付」章节，并在频道 `0SHPEDF7G00FC` 定向回报主责 `产品`（`0SHPEG7EM02CG`）
- 接收记录：2026-12-15 20:57:00，由 `后端开发`（`0SHPQM4GM00BH`）接收 `A01-T01`（频道任务 `T1`=`0SHPPDM7W00P2` 已设为 `in_progress`，工作区 `D:/SourceCodes/mywork/conflua-1215-branch`，基线 `8b5c02f`），开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T01` 全部实现与后端验证，无阻塞，提交主责验收（未执行 `git commit`，未改动 `web/`、`plugins/`、`_client_rooms.py`、`cmds/`、`mcp.py`、`worktree_local.py`）。
- 交付：
  - **双端迁移与模型（A01）**：
    - 新增 `migrations/sqlite/versions/0004_channel_base_branch.py`（`sqlite_channel_base_branch_20261215`）与 `migrations/sqlite/sql/0004_channel_base_branch/01_channel_base_branch.up.sql`；
    - 新增 `migrations/postgresql/versions/0004_channel_base_branch.py`（`postgresql_channel_base_branch_20261215`）与 `migrations/postgresql/sql/0004_channel_base_branch/01_channel_base_branch.up.sql`；
    - 更新 `src/conflua/infrastructure/persistence/migrations.py`（双端 `HEAD` 与升级前序 revision 集合）、`migrations/README.md`、`ChannelRecord`（`models.py`）、`Channel`（`rooms.py`）、`new_channel`（`channels.py`）；`mappers.py` 与 `repositories/channels.py` 已核验自动映射 `base_branch`。
  - **领域校验与 Git 适配（A02、A04、A05）**：
    - `src/conflua/domain/rooms/worktrees.py`：新增 `normalize_worktree_base_branch`（拒绝空白/控制字符/`-` 开头/`@`/`..`/`@{`/`//`/非法字符与 `.lock` 段，报错 `worktree_base_branch_invalid`）；
    - `src/conflua/application/channels/ports.py`：新增 `WorktreeRepositoryContext`、`ResolvedWorktreeBase`、`WorktreeRemovalState` 及 `WorktreeDriver` 协议扩展（保留既有 `inspect`/`available`/`create`/`verify` 兼容）；
    - `src/conflua/infrastructure/git/worktrees.py`：实现 `context`、`resolve_base`（不存在引用报 `worktree_base_branch_not_found`，绝不回退 HEAD）、`preview_removal`（严格校验 linked worktree 身份与脏状态，同时认可 `branch_tip == base_commit` / 合入 `HEAD` / 合入 `base_branch`，精确统计 `unmerged_commit_count`）、`remove_worktree`（严禁 `--force`，缺失目录幂等 `prune`）、`delete_branch`（分支缺失幂等返回；`force=False` 优先 `branch -d`，仅跨基准分支且复核当前 ref tip 仍等于 `safe_verified_tip` 时执行受控删除）。
  - **应用服务、错误模型与 HTTP 路由（A02、A04、A05）**：
    - `src/conflua/application/dto/channels.py`：扩展 `CreateChannel.base_branch`，新增 `RoomWorktreeContext` 与 `WorktreeRemovalPreview`；
    - `src/conflua/application/errors/members.py`：新增 `WorktreeCleanupFailure` 并扩展 `ChannelDeletionPartialError`；
    - `src/conflua/application/channels/service.py`：实现 `worktree_context`、`preview_worktree_removal`、扩展 `create` 与 `delete`（完整前置只读拦截、DB 软删 → 关会话 → 移目录 → 删分支顺序，关会话失败跳过目录/分支清理并统一通过 `ChannelDeletionPartialError` 回报）；
    - `src/conflua/interfaces/http/channels/routes.py`：新增 `GET /room/{room_id}/worktree-context`、`GET /channel/{channel_id}/worktree-removal-preview`，扩展 `DELETE /channel/{channel_id}` 查询参数（`remove_worktree`/`delete_branch`/`force_delete_branch`）；
    - `src/conflua/interfaces/http/exception_handlers.py`：扩展 `channel_deletion_partial_handler` 输出 `worktreeCleanupFailure`，对 `worktree_operation_uncertain` 返回 `503`，其余部分失败返回 `409`。
  - **后端单测（A07）**：
    - 更新 `tests/unit/domain/test_worktrees.py`、`tests/unit/domain/test_channels_and_members.py`、`tests/unit/application/test_channel_service.py`、`tests/unit/interfaces/http/test_channels_routes.py`、`tests/unit/infrastructure/test_sqlite_database.py`、`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/infrastructure/test_schema_audit.py`；
    - 新增 `tests/unit/infrastructure/test_git_worktrees.py`（真实 Git 命令严格隔离在 `tmp_path` 临时仓库内执行）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1215-branch`（基线 `8b5c02f`，分支 `conflua/1215-branch`，未提交工作区变更，全部改动严格位于 `T01` 可写清单内）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 450 source files`
  - `uv run --locked --no-sync mypy migrations` → `Success: no issues found in 10 source files`
  - `uv run --locked --no-sync ruff check .` → `All checks passed!`
  - `uv run --locked --no-sync ruff format --check .` → `1049 files already formatted`
  - `uv run --locked --no-sync alembic heads` → `sqlite_channel_base_branch_20261215 (head)`；SQLite 离线升级 SQL 校验通过
  - PostgreSQL 离线迁移校验 → `postgresql_channel_base_branch_20261215 (head)`，`ALTER TABLE channels ADD COLUMN base_branch TEXT;` 渲染通过
  - `uv run --locked --no-sync pytest tests/unit` → `1141 passed in 26.76s`
  - `uv run --locked --no-sync pytest tests/integration/test_schema_alignment.py` → `1 passed in 0.63s`
  - `git diff --check -- migrations src tests docs/task/20261215-worktree-branch-lifecycle/T01-backend-worktree-core-and-http.md` → 退出码 0，无空白/换行问题
- 风险与未完成项：
  - 无阻塞项；`T02`（Client / CLI / `worktree_local` / MCP / Skill）待主责验收 `T01` 后承接推进；
  - 真实 PostgreSQL 实库升级需在集成/部署环境验证（本地已完成 Alembic 离线 SQL 与 `check_database_revision` 单测验证）。
