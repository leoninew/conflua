# Task / 子任务 T01：聊天室删除可选关闭无绑定会话与频道归档事务修正（后端 + 接口 + Skill）

最后修改时间: 2026-11-30 21:52:35

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-desktop-exit-and-room-delete-session-close.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`；任务 ID：`T01`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A01`。
- 交付结果：
  1. `RoomService.delete_room()` 支持 `close_session: bool = True` 与可选 `driver: SessionDriver | None = None`，短写事务提交软删后在锁外复用 `MemberService.close_unreferenced_sessions()` 关闭不再绑定其他活跃聊天室的会话；存在关闭失败时抛出 `RoomDeletionPartialError`（`code="room_delete_partial"`）。
  2. 对齐 HTTP `DELETE /api/room/{room_id}?close_session=true`、`exception_handlers.py`（409/503 结构化响应）、`ConfluaClient.room_delete`、CLI `conflua room delete --close-session/--no-close-session`、MCP `room_delete(room_id, close_session=True)` 与 `plugins/conflua/skills/conflua/SKILL.md`。
  3. 修正 `POST /api/channel/{channel_id}/archive` 的事务依赖，改用独立短事务依赖，并通过真实 `create_app` + `RequestTransactionMiddleware` 测试证明：无论是 `channel_archive_partial` 还是 `room_delete_partial` 返回 `409/503`，数据库内的归档/删除提交均保持持久化不被回滚。
  4. 补齐后端单元测试并通过静态检查与定向测试。

## Scope and files / 范围与文件

- **允许修改范围**（严格禁止修改 `T02` / `T03` 独占文件，如 `application/desktop/*`、`bootstrap/desktop*`、`members/ports.py`、`repositories/members.py`、`acp/adapter.py`、`runtimes/router.py`、`web/`）：
  - `src/conflua/application/errors/members.py`
  - `src/conflua/application/rooms/service.py`
  - `src/conflua/interfaces/http/rooms/dependencies.py`
  - `src/conflua/interfaces/http/rooms/routes.py`
  - `src/conflua/interfaces/http/channels/dependencies.py`
  - `src/conflua/interfaces/http/channels/routes.py`
  - `src/conflua/interfaces/http/exception_handlers.py`
  - `src/conflua/interfaces/client.py`
  - `src/conflua/interfaces/cmds/room.py`
  - `src/conflua/interfaces/mcp.py`
  - `plugins/conflua/skills/conflua/SKILL.md`
  - 对应测试文件：`tests/unit/application/test_room_service.py`、`tests/unit/interfaces/test_room_updates.py`、`tests/unit/interfaces/test_channels.py`、`tests/unit/interfaces/test_cli_client.py`、`tests/unit/interfaces/test_mcp_catalog.py`（以及必要的独立新增测试文件）
- **非目标**：不修改 SQLite Schema；不修改 `web/`；不执行 `git commit`/`git push`。

## Inputs / 输入

- 前置任务：无。
- 参考既有对称实现：`docs/task/20261129-channel-archive-close-sessions/T01-channel-archive-close-sessions.md`、`ChannelService.archive`、`MemberService.close_unreferenced_sessions`。
- 须严格遵守总计划「共享契约 1」。

## Technical decisions / 局部技术设计

1. **`RoomDeletionPartialError`（`src/conflua/application/errors/members.py`）**：
   - 新增 `RoomDeletionPartialError(room_id: str, failures: dict[str, SessionCloseFailure])`，`super().__init__("聊天室已删除，但部分关联会话未能确认关闭")`，`self.room_id = room_id`，`self.failures = failures`，`self.code = "room_delete_partial"`。
2. **`RoomService.delete_room`（`src/conflua/application/rooms/service.py`）**：
   - 签名：`def delete_room(self, room_id: str, *, close_session: bool = True, driver: SessionDriver | None = None) -> None:`。
   - 在 `with self.guard.room(room_id), self.scope.write() as repos:` 内：
     - 校验 `repos.rooms.room(room_id)` 与 `not repos.deliveries.has_submitting(room_id)`；
     - 收集该聊天室**活跃频道**（`active_channel_ids = {ch_id for _, ch_id in repos.channels.active_channel_ids([room_id])}`）下活跃 Agent 成员去重 `session_ids`：
       `[sid for sid, ch_id, _ in repos.members.active_bindings_in_room(room_id) if ch_id in active_channel_ids]` 按序去重；
     - 执行既有软删：`mark_deleted`、`mark_room_deleted`、`mark_agents_deleted`、`soft_delete_pending`。
   - 退出 `self.scope.write()` 与 `self.guard.room(room_id)` 后：
     - 若 `close_session and session_ids and driver is not None`：
       调用 `MemberService(self.scope, self.guard, driver).close_unreferenced_sessions(room_id, session_ids)`；
     - 若 `failures` 非空，抛出 `RoomDeletionPartialError(room_id, failures)`。
3. **HTTP 依赖、路由与异常处理器**：
   - `src/conflua/interfaces/http/rooms/dependencies.py`：提供 `RoomDeleteServiceDependency`（或直接复用 `RoomClearServiceDependency`，使用 `IndependentScopeDependency`）供 `DELETE /api/room/{room_id}` 使用。
   - `src/conflua/interfaces/http/rooms/routes.py`：`delete_room(room_id: str, service: RoomDeleteServiceDependency, driver: SessionDriverDependency, close_session: bool = True) -> None`。
   - `src/conflua/interfaces/http/channels/dependencies.py` 与 `channels/routes.py`：为 `POST /api/channel/{channel_id}/archive` 提供独立短事务依赖 `ChannelArchiveServiceDependency`（基于 `get_http_dependencies(request).scope` 与 `guard`，注意保持 `test_channels.py` 兼容或同步更新依赖覆盖），避免 `RequestTransactionMiddleware` 在返回 `409/503` 时回滚频道归档。
   - `src/conflua/interfaces/http/exception_handlers.py`：注册 `room_deletion_partial_handler`，返回 `503`（存在 `SessionCloseUnknownError`）或 `409`（仅 `SessionCloseRejectedError`），`extra={"outcome": "partial", "roomId": exc.room_id, "sessionCloseFailures": failures}`，并按 `channel_archive_partial_handler` 同样级别打日志。
4. **Client / CLI / MCP / Skill 对齐**：
   - `ConfluaClient.room_delete(self, room_id: str, close_session: bool = True) -> ApiResult`：当 `not close_session` 时传 `params={"close_session": "false"}`（或统一传布尔 query，注意兼容已有单测断言风格，参照 `member_group_delete`）。
   - `src/conflua/interfaces/cmds/room.py`：`room_delete` 新增 `--close-session/--no-close-session`（`default=True, show_default=True`）。
   - `src/conflua/interfaces/mcp.py`：`room_delete` 同步 `close_session: bool = True`，更新 docstring、`strict_tools`、`open_world_hint` 与 `instructions`（同步核对 `test_mcp_catalog.py`）。
   - `plugins/conflua/skills/conflua/SKILL.md`：在聊天室管理表格与说明中补充 `room_delete(room_id, close_session=True|False)` / `conflua room delete ROOM [--no-close-session]` 与 `room_delete_partial` 恢复说明。

## Implementation outline / 实施安排

1. 扩展 `RoomDeletionPartialError` 与 `RoomService.delete_room` 逻辑。
2. 补齐房间删除与频道归档的独立短事务 HTTP 依赖、路由及 `room_deletion_partial_handler`。
3. 对齐 `ConfluaClient`、CLI `room delete`、MCP `room_delete` 与 `SKILL.md`。
4. 编写/更新单测（覆盖：默认关会话、跨聊天室共享会话跳过保留、`close_session=False` 保留、部分关闭失败 409/503 契约、真实 `create_app` + `RequestTransactionMiddleware` 下 `room_delete_partial` 与 `channel_archive_partial` 均持久化不回滚、CLI/Client/MCP 契约）。
5. 运行静态检查与定向测试，填写交付记录并向 `@架构` 汇报。

## Checks and risks / 检查与风险

- 检查命令（Windows 统一 `--no-sync`）：
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync pytest tests/unit/application/test_room_service.py tests/unit/application/test_channel_service.py tests/unit/interfaces/test_channels.py tests/unit/interfaces/test_room_updates.py tests/unit/interfaces/test_cli_client.py tests/unit/interfaces/test_mcp_catalog.py`
- 风险注意：`T02` 同时修改其他后端文件，请仅检查/提交自身改动相关断言，不修改 `T02` 范围文件。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`（修订 1）；用户频道 `seq: 5` 与 `seq: 25` 授权 Verification 修复；当前有效分配编号 `DERD-20261130-T01-02`（收口 `seq: 24` 分层审查建议：在 `HttpDependencies` 增加 `independent_channel_service: Callable[[], ChannelService]`，由 `bootstrap/dependencies.py` 构造，`interfaces/http/channels/dependencies.py` 的 `get_channel_archive_service` 改从 `HttpDependencies` 取得服务，消除接口层直接引用 `GitWorktrees` 与 `database.path`）；执行者：`开发-Codex-1（0SCW4B08M0190）`。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `45a2410`；无前置依赖。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报接收与交付摘要。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：2026-11-30 21:18:00 已接收任务 `T01`，分配编号 `DERD-20261130-T01-01`，执行者为开发-Codex-1（`0SCW4B08M0190`）。已核对方案修订 `1`、用户频道 `seq: 5` 的 Implementation 授权、工作区 `d:/sourcecodes/mywork/conflua`、Git 基线 `45a2410` 与无前置依赖。实施范围限定为聊天室删除/频道归档后端、HTTP/Client/CLI/MCP/Skill 及对应测试，遵守不修改 T02/T03 文件和不执行 Git 提交/推送的约束。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 21:18:00 | `DERD-20261130-T01-01` / 开发-Codex-1（`0SCW4B08M0190`） | 已接收并开始实施。 | 本节接收记录；实现与检查结果写入下方交付记录。 |
| 2026-11-30 21:19:00 | `DERD-20261130-T01-01` / 开发-Codex-1（`0SCW4B08M0190`） | 服务、独立事务依赖和接口已实现，正在补回归测试。 | 待验证驱动调用时写入已提交、部分失败响应后数据保持持久化。 |
| 2026-11-30 21:28:18 | `DERD-20261130-T01-01` / 开发-Codex-1（`0SCW4B08M0190`） | 107 项定向单测、4 项事务集成测试及全仓后端静态检查均通过。 | 交付与审查记录。 |
| 2026-11-30 21:50:24 | `DERD-20261130-T01-02` / 开发-Codex-1（`0SCW4B08M0190`） | 已接收方案修订 `1` 的 Verification 修复分配。以 `45a2410` 和 `T01-01` 交付后的共享工作区为基线，将频道归档服务的基础设施装配移至 `bootstrap`。 | 已核对总计划登记、频道 `seq: 24` 审查建议、`seq: 25` 用户授权及 `seq: 26` 分配。 |
| 2026-11-30 21:52:35 | `DERD-20261130-T01-02` / 开发-Codex-1（`0SCW4B08M0190`） | 已完成依赖装配调整。全仓后端静态检查与 24 项定向测试通过。 | 下方 `T01-02` 交付记录。 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- **交付**　`T01` / `DERD-20261130-T01-01` / 方案修订 `1`，开发-Codex-1（`0SCW4B08M0190`）完成实现与开发检查，待架构审查。前置输入为已接受的意图、总计划共享契约 1 和 T01 方案，无前置任务。
- **实际变更与范围**　`RoomService.delete_room` 在短写事务内筛选并去重原活跃频道的绑定会话及提交原软删操作，再于房间锁外调用 `MemberService.close_unreferenced_sessions`。`close_session=false` 保留会话。删除和归档路由使用独立 scope，聊天室删除新增 `RoomDeletionPartialError` 和 `409/503` 响应，Client 保留 `roomId` 和 `sessionCloseFailures`，CLI、MCP 和 Skill 同步支持关闭选项和恢复契约。变更覆盖范围清单中的 11 个产品文件、5 个定向测试文件和新增的 1 个独立集成测试文件 [test_lifecycle_partial_transactions.py](../../../tests/integration/test_lifecycle_partial_transactions.py)。范围偏差无。
- **验收证据**　应用测试覆盖默认关闭、多个原活跃频道的绑定去重、保留跨活跃聊天室共享会话、跳过原已归档频道、关闭选项禁用以及有提交中投递时拒绝删除。接口测试覆盖 HTTP `204/422`、CLI 默认与显式选项、部分失败结构透传、MCP schema 和调用转发。4 个集成用例使用真实 `create_app`、`RequestTransactionMiddleware` 与文件 SQLite，在驱动回调中取得第二个写事务并验证软删或归档已可见，返回 `409/503` 后再次核验聊天室、频道、Agent 成员和待投递记录仍为已删除，或频道仍为已归档。响应核对 `requestId`、错误码、部分失败状态和会话明细，并验证内部诊断未泄露。
- **版本**　`d:/sourcecodes/mywork/conflua` 工作区未提交快照，Git 基线 `45a2410`。上述 17 个产品与测试文件的内容指纹为 SHA-256 `74947d2e545a6446eab4f09ffa705f1f0637128c37f8b083f33f4a5713a0f0eb`。复核时逐文件取 `git hash-object`，按仓库相对路径序数升序排列 `路径 blob` 记录，以 LF 分隔并保留末尾 LF，对 UTF-8 文本计算 SHA-256。
- **检查与修复**　以下命令均从仓库根目录运行。首轮检查发现 Client 遗漏 `roomId`、通用错误 writer 替换了契约约定的 `503` 安全提示，以及测试夹具的会话 ID 和复合主键问题，均已修正并复验。

| 命令 | 最终结果 |
| --- | --- |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 通过，634 个文件符合格式 |
| `uv run --locked --no-sync mypy src tests migrations` | 通过，328 个源文件无问题 |
| `uv run --locked --no-sync pytest tests/unit/application/test_room_service.py tests/unit/application/test_channel_service.py tests/unit/interfaces/test_channels.py tests/unit/interfaces/test_room_updates.py tests/unit/interfaces/test_cli_client.py tests/unit/interfaces/test_mcp_catalog.py` | 107 通过 |
| `uv run --locked --no-sync pytest tests/integration/test_lifecycle_partial_transactions.py --tb=short` | 4 通过 |
| `git diff --check -- <T01 路径>` | 通过 |

- **未完成项与风险**　T01 暂无实施阻塞。集成测试使用替身运行时驱动注入关闭失败，覆盖实际 HTTP 与 SQLite 持久化边界。实际 Codex／Antigravity 运行时和全量前后端门禁留待整体集成验证。待架构审查交付，执行登记由主会话维护。

### `DERD-20261130-T01-02` 验证修复交付

- **交付与依据**　2026-11-30 21:52:35，开发-Codex-1（`0SCW4B08M0190`）按方案修订 `1` 完成频道 `seq: 24` 提出的分层清理。`seq: 25` 为授权依据，`seq: 26` 为本轮分配。待架构复审。
- **实际变更与范围**　`HttpDependencies` 新增 `independent_channel_service`。`bootstrap/dependencies.py` 为请求级和独立频道服务工厂统一装配 `guard`、`GitWorktrees` 和 worktree 根目录，独立工厂使用 `HttpDependencies.scope`。HTTP 归档依赖仅调用独立工厂，移除了对 `GitWorktrees`、`Path` 和 `request.app.state.database.path` 的直接引用。变更限于 3 个产品文件、`test_dependencies.py` 和本文。
- **验收证据**　依赖单测确认归档可在无请求事务和数据库状态对象的情况下从工厂取得服务。真实 `create_app`、请求事务中间件与文件 SQLite 的 4 项回归验证，归档和删除在会话驱动调用前已提交，返回 `409/503` 后写入仍有效。
- **版本**　Git 基线 `45a2410`，交付位置为共享工作区。沿用上次的指纹算法，纳入原 17 个文件及本次新增至 T01 范围的 `src/conflua/interfaces/http/dto.py`、`src/conflua/bootstrap/dependencies.py`、`tests/unit/interfaces/test_dependencies.py`，共 20 个产品与测试文件，SHA-256 为 `80bd405a5e5d9c3326e41ab7dc4bb397cbabb09f1418ec505f35f082bc4812c8`。
- **检查与修复**　首轮 Ruff 报告测试断言超长，调整换行后复跑全部指定检查。

| 命令 | 最终结果 |
| --- | --- |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 通过，634 个文件符合格式 |
| `uv run --locked --no-sync mypy src tests migrations` | 通过，328 个源文件无问题 |
| `uv run --locked --no-sync pytest tests/unit/interfaces/test_dependencies.py tests/unit/interfaces/test_channels.py tests/integration/test_lifecycle_partial_transactions.py` | 24 通过，含 4 项事务回归 |
| `git diff --check -- <T01 路径>` | 通过 |

- **未完成项与风险**　无局部阻塞或已知回归。全量集成复验由 `T04` 负责。
