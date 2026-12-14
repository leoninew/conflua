# 任务 T01：归档频道可选关闭无其他活跃绑定的关联会话
最后修改时间: 2026-11-29 14:58:00

## 审查状态

Accepted & Reviewed（架构已完成代码复审与独立前后端门禁核验，全部通过）。

## 背景与目标

- 当前归档频道（`POST /api/channel/{channel_id}/archive`）仅将频道状态设为 `archived`，不触碰底层会话，导致仅在该频道使用的 Codex / Antigravity 托管会话不会被自动回收。
- 参照「删除成员目录（`member_group_delete` / `RoomDeleteDialog.vue`）」已有模式，在归档频道时新增 `close_session` 选项：
  - **默认勾选（`true`）**、**非必选**（用户取消勾选仍可正常归档并保留会话）；
  - 勾选时，在频道归档落库成功后，自动关闭该频道内活跃 Agent 成员所绑定的、且**在其他活跃频道中不再有任何成员绑定**的底层会话；仍被其他活跃频道绑定的会话自动跳过保留。
  - 同步对齐 HTTP / Client / CLI / MCP，并顺手修正 `mcp.py` 中 `session_bindings` 关于归档频道的描述偏差。

## 范围与文件

- **后端**：
  - `src/conflua/application/dto/channels.py`（`ArchiveChannel` 扩展 `name: ChannelName | None = None`、`close_session: bool = True`）
  - `src/conflua/application/errors/members.py`（新增 `ChannelArchivePartialError`，与 `MemberGroupRemovalPartialError` 对称）
  - `src/conflua/application/members/service.py`（抽出可复用的 `close_unreferenced_sessions(room_id, session_ids)` 辅助方法，供 `remove_group` 与频道归档共用，避免重复实现）
  - `src/conflua/application/channels/service.py`（`archive()` 支持 `close_session: bool = True` 与可选 `driver: SessionDriver | None = None`）
  - `src/conflua/interfaces/http/channels/routes.py`（`archive_channel` 注入 `SessionDriverDependency` 并传递 `close_session` 与 `driver`）
  - `src/conflua/interfaces/http/exception_handlers.py`（注册 `ChannelArchivePartialError` 处理器 `channel_archive_partial_handler`）
  - `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/channel.py`、`src/conflua/interfaces/mcp.py`（对齐 `close_session: bool = True` 参数与 CLI `--close-session/--no-close-session`，并修正 `session_bindings` 文档说明）
  - 后端单测：`tests/unit/application/test_channel_service.py`、`tests/unit/interfaces/test_channels.py`、`tests/unit/interfaces/test_cli_client.py`、`tests/unit/interfaces/test_mcp_catalog.py`
- **前端**：
  - `web/src/services/api.ts`（`ApiClientError` 新增对称的 `ChannelArchivePartial` 解析，复用 `SessionCloseFailure` 校验）
  - `web/src/services/channelApi.ts`（`archiveChannel` 传递 `closeSession`）
  - `web/src/stores/channels.ts`（`archive()` 支持 `closeSession`，并在命中 `channelArchivePartial` 时仍将频道从活跃列表标记归档并清理选中缓存后再抛出，防止重复归档）
  - `web/src/domains/channel/useChannelArchive.ts`（透传 `closeSession` 并维护 `partialResult: ChannelArchivePartial | null`）
  - `web/src/domains/channel/ChannelArchiveDialog.vue`（新增默认勾选、非必选的 `AppCheckbox`；部分失败时复用 `SessionLookup` 展示失败会话与恢复提示，参照 `RoomDeleteDialog.vue`）
  - `web/src/domains/room/RoomPage.vue`（衔接 `confirmArchive(name, closeSession)` 与 `partialResult` 属性）
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（新增归档关闭会话与部分失败文案）
  - 前端单测：`web/tests/services/api.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/stores/channels.test.ts`、`web/tests/domains/channel/useChannelArchive.test.ts`、`web/tests/i18n.test.ts`
- **非目标与隔离约束**：
  - 不修改数据库 SQLite Schema；不触碰其他频道未跟踪的 `docs/*/20261129-member-session-terminal*` 文件；不执行 `git commit`/`git push`。

## 详细技术设计

### 1. 后端归档与关闭无绑定会话（严守短事务边界）
1. **`ArchiveChannel`（`src/conflua/application/dto/channels.py`）**：
   - `name: ChannelName | None = None`（省略时沿用原频道名；若显式传入 `null` 校验拒绝为 422，空白或超长字符串仍由 `ChannelName` 拒绝为 422）；
   - `close_session: bool = True`（JSON alias `closeSession`）。
2. **`ChannelService.archive(room_id, channel_id, *, name=None, close_session=True, driver=None)`**：
   - 在 `with self.guard.room(room_id), self.scope.write() as repos:` 短写事务内：
     - 校验并调用 `archive_channel(...)`；
     - 若 `existing.status == "archived"`（幂等重复归档）：直接返回，**不再尝试关闭会话**；
     - 否则读取该频道当前活跃 Agent 成员去重后的 `session_ids`（`[m.session_id for m in repos.members.list_members(room.id, channel.id) if m.kind == "agent" and m.session_id]`，按顺序去重），保存 `archived` 频道并追加 `"room"` 事件；
   - **退出数据库事务和房间锁之后**，若 `close_session` 为 `True` 且 `session_ids` 非空且 `driver is not None`：
     - 通过 `MemberService(self.scope, self.guard, driver, channel_id=channel_id)` 调用共用的会话关闭循环（与 `MemberService.remove_group` 完全一致）：
       - 逐个调用 `self._close_after_removal(...)`（内部经 `self.guard.session(session_id)` 与 `session_bindings(session_id)` 检查**所有活跃频道**）；
       - 因为本频道已提交为 `archived`，`active_channel_ids()` 已不含本频道：若该会话不再绑定任何其他活跃频道，则安全关闭；若仍绑定其他活跃频道，命中 `SessionBoundElsewhereError` 静默跳过保留；若底层已不存在（`session_not_found`），视作 `not_found` 不报错；
       - 其他关闭失败（`SessionCloseRejectedError` / `SessionCloseUnknownError`）收集进 `failures: dict[str, SessionCloseFailure]`；
     - 若 `failures` 非空，抛出 `ChannelArchivePartialError(archived, failures)`（`code = "channel_archive_partial"`）。
3. **HTTP 部分失败契约（`exception_handlers.py`）**：
   - 状态码：`503`（存在 `SessionCloseUnknownError`）或 `409`（仅 `SessionCloseRejectedError`）；
   - Body `extra`：`{"outcome": "partial", "channelId": exc.channel.id, "channel": exc.channel.model_dump(mode="json", by_alias=True), "sessionCloseFailures": failures}`（结构与 `member_group_removal_partial_handler` 对称）。
4. **Client / CLI / MCP 对齐**：
   - `ConfluaClient.channel_archive(channel_id, *, close_session: bool = True)`：当 `not close_session` 时发送 `json={"closeSession": False}`（`close_session=True` 时可不传 body 或传 `{"closeSession": True}`，保证兼容现有测试）；
   - `conflua channel archive <channel_id>`：新增 `--close-session/--no-close-session`（默认 `True`，与 `member group delete` 风格一致）；
   - `mcp.py`：`channel_archive` 支持 `close_session: bool = True` 并更新描述；顺手修正 `session_bindings` 描述去掉误导性的 `"including those in archived channels"`。

### 2. 前端交互与部分失败容错
1. **`ChannelArchiveDialog.vue`**：
   - 保留频道名称输入框，在其下方新增 `<AppCheckbox v-model="closeSession" class="node-delete-check" :disabled="busy">{{ t("channel.archiveCloseSessions") }}</AppCheckbox>`；
   - 每次打开弹窗（`watch(() => props.channel, ...)`）重置 `closeSession.value = true`；
   - **非必选**：取消勾选时提交按钮依然可用；`confirm` 事件载荷改为 `{ name: string; closeSession: boolean }`；
   - 若处于 `partialResult` 状态（归档已成功但有会话关闭失败）：隐藏提交表单，展示 `t("channel.archivedPartial")` 状态提示 + `SessionLookup` 列表与失败原因 + 单个关闭按钮（与 `RoomDeleteDialog.vue` 完全一致）。
2. **`useChannelArchive.ts`、`stores/channels.ts`、`services/channelApi.ts`、`services/api.ts`、`RoomPage.vue`**：
   - `api.ts` 新增 `ChannelArchivePartial` 类型与 `ApiClientError.channelArchivePartial` 解析；
   - `stores/channels.ts` 的 `archive(roomId, channelId, name, options)`：若请求抛出 `ApiClientError` 且带有 `channelArchivePartial`（其中包含已归档的 `channel` 或 `channelId`），先更新本地频道缓存为归档态并清理 `recent` 选中项，再重新抛出交由 `useChannelArchive` 展示部分失败恢复界面。
3. **新增 i18n Key（中英对齐）**：
   - `channel.archiveCloseSessions`：「同时关闭未绑定其他频道的会话」/「Close sessions not bound to other active channels」
   - `channel.archivedPartial`：「频道已归档，但部分关联会话未能关闭，请检查以下会话状态。」/「Channel archived, but some linked sessions could not be closed. Check their status below.」

## 检查门禁

- 后端（Windows 环境统一加 `--no-sync`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest`
- 前端：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`

## 交接依据

- 分配与授权：频道 `seq: 191` 用户直接授权；基线：`b7a05a1`；执行者：`开发2`（`0SCCFNENW00DE`）；分配编号：`CA01-20261129-dev2-01`；阶段：Implementation。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止执行 `git commit`/`git push`，不要触碰其他频道未跟踪的 `20261129-member-session-terminal` 文档）。
- 回报渠道：写入本文记录并跑通前后端门禁后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- `CA01-20261129-dev2-01`：已接收任务派发（频道 `seq: 192`，基线 `b7a05a1`；不改 SQLite Schema、不触碰 `20261129-member-session-terminal` 文档、不执行 `git commit`/`git push`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 14:37:00 | CA01-20261129-dev2-01 / 开发2 | 已阅读任务文档并开始逐文件核对后端与前端实现边界。 | 本文「接收与进展」 |
| 2026-11-29 14:51:33 | CA01-20261129-dev2-01 / 开发2 | 完成前后端全部开发、单测补齐与全量门禁验证，已向 `@架构` 提交复审。 | 频道 `seq: 193`、本文「交付与审查」 |

## 交付与审查

- 交付：`CA01-20261129-dev2-01` 已于 2026-11-29 14:51 完成交付并汇报（频道 `seq: 193`，`@架构`）。
- 实际变更与范围偏差：严格限定在任务声明的 25 个前后端文件及本文档内，零 SQLite Schema 改动、未触碰 `20261129-member-session-terminal*` 文档、未执行 `git commit`/`git push`。
  - 后端生产代码：`src/conflua/application/dto/channels.py`、`src/conflua/application/errors/members.py`、`src/conflua/application/members/service.py`、`src/conflua/application/channels/service.py`、`src/conflua/interfaces/http/channels/routes.py`、`src/conflua/interfaces/http/exception_handlers.py`、`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/channel.py`、`src/conflua/interfaces/mcp.py`。
  - 后端单测：`tests/unit/application/test_channel_service.py`、`tests/unit/interfaces/test_channels.py`、`tests/unit/interfaces/test_cli_client.py`、`tests/unit/interfaces/test_mcp_catalog.py`。
  - 前端生产代码：`web/src/services/api.ts`、`web/src/services/channelApi.ts`、`web/src/stores/channels.ts`、`web/src/domains/channel/useChannelArchive.ts`、`web/src/domains/channel/ChannelArchiveDialog.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`。
  - 前端单测：`web/tests/services/api.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/stores/channels.test.ts`、`web/tests/domains/channel/useChannelArchive.test.ts`（并经 `web/tests/i18n.test.ts` 校验）。
- 验收：架构独立复审通过（2026-11-29 14:58）。
  - 代码复审：核验 `ArchiveChannel` DTO、`ChannelArchivePartialError` 与 HTTP 503/409 契约、`MemberService.close_unreferenced_sessions()` 复用与短写事务/无锁外关会话边界、幂等重复归档不重复关会话、HTTP/Client/CLI/MCP 对齐，以及前端 `ChannelArchiveDialog` 默认勾选/非必选与 `partialResult` 恢复流，均符合设计要求且零越界。
  - 架构独立复跑门禁：`uv run --locked --no-sync mypy src tests migrations`（296 files, 0 issues）、`ruff check .`、`ruff format --check .`（566 files）、`pytest` 针对 4 个修改测试文件（65 passed）；前端 `pnpm run typecheck`、`pnpm run lint`、`pnpm run format`、`pnpm run test`（42 files / 308 tests passed）全绿。
- 版本：基线 `b7a05a1` 工作区未提交变更（待用户确认是否交 `@测试` 终验或直接本地提交）。
- 检查与修复：
  - 后端（均使用 `--locked --no-sync`）：`ruff check .` 通过、`ruff format --check .` 通过（566 files）、`mypy src tests migrations` 通过（296 files, 0 issues）、`pytest` 全绿（**644 passed**）。
  - 前端：`pnpm run typecheck`（`vue-tsc --build`）、`pnpm run lint`（`eslint .`）、`pnpm run format`（`prettier --check .`）、`pnpm run test`（`vitest run` **42 files / 308 tests passed**）全绿。
  - 修复记录：首次运行 `test_channel_service.py` 时因测试用例使用了非规范 UUID 占位会话 ID 触发 `canonical_session_id` 校验，已替换为规范 UUID 并补强异常类型断言后全绿通过。
- 未完成项与风险：无未完成项；待 `@架构` 复审及后续端到端/页面核验。
