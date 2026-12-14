# Task / 子任务 T01：后端归档频道查询、恢复、删除与只读守卫

最后修改时间: 2026-12-04 20:11:00

## Review status / 审查状态

Accepted。随总计划 `R1` 同步接受。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261204-archived-channel-view.md)、[总计划](../../plan/20261204-archived-channel-view.md)，任务 ID：`T01`（频道任务 `T2`，ID `0SE51QTTC01XF`），方案修订 `R1`。
- 交付与验收：完成后端归档频道查询、恢复（含 worktree 目录缺失校验）、软删除修复、全量写接口只读守卫、`ChannelSnapshot` 字段补齐、HTTP Client / CLI / MCP / Skill 同步及后端测试；对应 A01、A03、A04、A05、A06。
- 工作范围与直接依赖：
  - 直接前置任务：无（基线 `develop@048e468`）。
  - 可写文件：
    - `src/conflua/domain/rooms/channels.py`
    - `src/conflua/application/persistence.py`
    - `src/conflua/application/dto/channels.py`
    - `src/conflua/application/channels/{ports.py,service.py}`
    - `src/conflua/application/messages/service.py`
    - `src/conflua/application/tasks/service.py`
    - `src/conflua/application/members/service.py`
    - `src/conflua/application/rooms/service.py`
    - `src/conflua/application/images/service.py`
    - `src/conflua/application/terminal/service.py`
    - `src/conflua/infrastructure/persistence/repositories/channels.py`
    - `src/conflua/interfaces/http/channels/routes.py`
    - `src/conflua/interfaces/client.py`
    - `src/conflua/interfaces/cmds/channel.py`
    - `src/conflua/interfaces/mcp.py`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - `tests/` 下对应单元与接口测试文件
- 技术方案与检查：
  1. **列表筛选与快照**：
     - `GET /api/room/{room_id}/channel` 新增 `status: Literal["active", "archived", "all"] = "active"`；归档按 `archived_at DESC, id DESC` 排序，始终排除 `is_deleted`。
     - `ChannelSnapshot` 补充 `status` 与 `archived_at` 并在 `get_channel_snapshot` 填入。
  2. **归档恢复（`unarchive`）与删除修复**：
     - `domain/rooms/channels.py` 新增 `unarchive_channel`（校验活跃频道重名 `channel_name_conflict`，清除 `archived_at`、置 `status="active"`，活跃态幂等返回）。
     - `ChannelService.unarchive` 在 `guard.room` + 写事务内校验 `workspace_kind == "worktree"` 的目录存在性（缺失抛 `RoomConflictError(..., code="channel_directory_missing")`），保存并记录 `"room"` 事件，不复活旧会话。
     - `ChannelService.delete` 移除 `if existing.status == "archived": return`，对已归档非默认频道执行与活跃频道一致的软删流程并追加 `"room"` 事件。
     - HTTP 新增 `POST /api/channel/{channel_id}/unarchive`（可选 `{ name }`）。
  3. **全量归档只读守卫**：
     - 新增 `require_active_channel(channel)`（归档抛 `RoomConflictError(..., code="channel_archived")`）及 `resolve_active_channel` 助手，接入发消息、队列删除/清空、任务增删改清、成员/分组全量写操作与会话控制、清屏、图片上传、终端创建。
     - 核对所有历史只读接口不触发 `working_path()` 目录检查。
  4. **多端同步与测试**：
     - 同步 `ConfluaClient`、CLI、MCP 与 Skill；补充领域、应用与 HTTP 集成测试，覆盖归档查询、只读拒绝、worktree 缺失可读但不可恢复、重名恢复与归档删除。
  5. **检查入口**：`uv run ruff check .`、`uv run ruff format --check .`、`uv run mypy src`、`uv run pytest`。

## Handoff and reception / 交接与接收

- 分配与授权：依总计划 `R1` 及频道 `0SE4YNGTW00HP` 消息 `seq:11`（对调更新，原 `seq:9` 作废），指派 `后端开发（0SE53X60801VF）`（分配编号 `R1-T01-02`）承接。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `develop@048e468`。
- 回报位置与渠道：更新本任务文档「进展与交付」并同步频道任务 `T2` 状态，在频道 `0SE4YNGTW00HP` 回报主责 `架构（0SE4YYGHR02DC）`。
- 接收记录：2026-12-04 20:13 接收任务并置 `T2` 为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部后端开发、多端接口同步、文档及测试，无阻塞。
- 交付：
  - 领域与模型：`src/conflua/domain/rooms/models/rooms.py`、`src/conflua/domain/rooms/models/__init__.py`、`src/conflua/domain/rooms/channels.py` 新增 `ChannelListStatus` / `CHANNEL_LIST_STATUSES`、`require_active_channel` 与 `unarchive_channel`。
  - DTO、仓储与持久化：`src/conflua/application/dto/channels.py`（`UnarchiveChannel`、`ChannelSnapshot` 补齐 `status` 与 `archived_at`）、`src/conflua/application/channels/ports.py`、`src/conflua/infrastructure/persistence/repositories/channels.py`（`list_archived`、`list_by_status` 按 `archived_at DESC, id DESC` 排序且排除 `is_deleted`）、`src/conflua/application/persistence.py`（`resolve_active_channel`、`load_room_state(..., active_only=...)`）。
  - 应用层与全量只读守卫：`src/conflua/application/channels/service.py`（`channels(status=...)`、`unarchive` 含 worktree 目录校验与重名校验、修复 `delete` 允许软删已归档频道并追加 `"room"` 事件）、`messages/service.py`、`tasks/service.py`、`members/{groups.py,service.py}`、`rooms/{ports.py,queries.py,service.py}`、`context/{queries.py,service.py}`、`images/service.py`、`terminal/service.py`；并移除 `RoomReader.events` 与 `ContextReader.catalog` 的 `working_path()` 磁盘目录校验。
  - HTTP / Client / CLI / MCP / Skill：`src/conflua/interfaces/http/channels/routes.py`（`GET /room/{room_id}/channel?status=...`、`POST /channel/{channel_id}/unarchive`、快照返回 `status` 与 `archivedAt`）、`src/conflua/interfaces/http/terminal/routes.py`（WebSocket 捕获 `RoomConflictError` 返回 4409）、`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/channel.py`、`src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/conflua/SKILL.md`。
  - 测试：`tests/unit/domain/test_channels_and_members.py`、`tests/unit/application/{conftest.py,test_channel_service.py,test_room_reader.py,test_image_service.py}`、`tests/unit/interfaces/test_runtime_interfaces.py`、`tests/integration/test_repository_sql.py`。
- 版本和证据：工作基线 `develop@048e468` 上未提交工作区变更，仅涉及 `src/conflua/**`、`plugins/conflua/skills/conflua/SKILL.md`、`tests/**` 与本文档，未修改 `web/`。
- 检查和验收：`uv run ruff check .`、`uv run ruff format --check .`、`uv run mypy src`、`uv run --locked pytest`（790 passed）、`git diff --check` 均通过；另以内存 FastAPI `TestClient` 核验了全部冻结 HTTP/WS 契约与错误码（`channel_archived`、`channel_directory_missing`、`channel_name_conflict`、`channel_unavailable`、422 校验、已归档软删 204、missing worktree 全读接口 200）。
- 风险与未完成项：无；待 `T3`（前端）完成后进入 `T4`（`T03`）合流联调验收。
