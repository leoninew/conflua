# Plan / 计划：已归档频道查看、恢复与删除

最后修改时间: 2026-12-04 20:12:00

## Review status / 审查状态

Accepted。依据频道 `0SE4YNGTW00HP` 用户消息 `seq:6`、`seq:7` 授权，拉起 `后端开发`（Antigravity `gemini-4-hydrogen`，`high`）与 `前端开发`（Codex `group/gpt-6.1`，`high`）按冻结契约并行实施（方案修订 `R1`）。

## Intent basis / 意图依据

- [意图](../intent/20261204-archived-channel-view.md) A01–A06；频道 `0SE4YNGTW00HP` 用户消息 `seq:1`、`seq:3`、`seq:4`。

## Technical decisions / 技术设计与决策

1. **后端查询契约与快照扩展**：
   - `GET /api/room/{room_id}/channel` 新增可选查询参数 `status: Literal["active", "archived", "all"] = "active"`（默认 `"active"`，对旧调用方零破坏）。
   - `SQLAlchemyChannelRepository` 新增 `list_by_status(room_id, *, workspace_path, status)`（或拆 `list_archived` 与 `list_channels`）：
     - 活跃频道维持原有排序：`is_default DESC, created_at ASC, id ASC`；
     - 归档频道按 `archived_at DESC, id DESC` 排序；`status="all"` 时返回活跃在前、归档在后（或同库查询后稳定排序）。
     - 始终过滤 `is_deleted == false()`，已软删频道绝不返回。
   - `ChannelSnapshot`（`src/conflua/application/dto/channels.py`）增加 `status: ChannelStatus` 与 `archived_at: datetime | None = None`，在 `routes.py` 的 `get_channel_snapshot` 填入，确保刷新直达 `/channel/{id}` 时前端无需二次探测即可确认只读态。

2. **后端归档删除与恢复（`unarchive`）契约**：
   - **删除已归档频道**：修改 `ChannelService.delete()`，移除 `if existing.status == "archived": return` 的静默空返回，使其与删除活跃频道执行相同的软删流程（`mark_deleted`、`mark_agents_deleted`、`soft_delete_pending`，并补充 `repos.events.append(room_id, channel_id, "room", channel_id)` 通知同房间客户端刷新频道列表）。
   - **恢复已归档频道**：
     - 领域层 `domain/rooms/channels.py` 新增 `unarchive_channel(channel, *, name=None, existing_names=()) -> Channel`：
       - 默认频道或已活跃频道：若已 `active` 且 `name` 为 `None` 或与原名一致则幂等返回；若已 `active` 且传入不同 `name` 抛 `RoomConflictError`（与 `archive_channel` 对称）。
       - 目标名称（`name or channel.name`）若与 `existing_names`（同房间现存活跃频道名）冲突，抛 `RoomConflictError("频道名称已存在", code="channel_name_conflict")`。
       - 恢复后置 `status = "active"`、`archived_at = None`。
     - 应用层 `ChannelService.unarchive(room_id, channel_id, *, name=None) -> Channel`：
       - 在 `guard.room(room_id)` 与写事务内读取频道；
       - **worktree 目录存在性校验**：当 `existing.workspace_kind == "worktree"` 且 `existing.status == "archived"` 时，调用目录校验（`not existing.working_path or not Path(existing.working_path).is_dir()`）——缺失时拒绝恢复并抛出 `RoomConflictError("频道工作目录不存在，无法恢复", code="channel_directory_missing")`；
       - 仅恢复频道状态与可选重命名，**不自动复活旧 Agent 会话**；保存并追加 `"room"` 事件。
     - HTTP 层新增 `POST /api/channel/{channel_id}/unarchive`，请求体 `UnarchiveChannel(name: ChannelName | None = None)`（可选，结构与 `ArchiveChannel` 对称，拒绝显式 `null`）。
     - 同步补齐 `ConfluaClient`（`channel_list(room_id, status=...)`、`channel_unarchive(channel_id, name=...)`）、CLI（`channel list --status`、`channel unarchive CH [--name NAME]`）、MCP（`channel_list(room_id, status="active")`、`channel_unarchive(channel_id, name=None)`）与 `plugins/conflua/skills/conflua/SKILL.md`。

3. **后端全量归档只读守卫与历史可读容错**：
   - 在 `domain/rooms/channels.py` 新增 `require_active_channel(channel: Channel) -> None`：当 `channel.status == "archived"` 时抛出 `RoomConflictError("频道已归档，当前为只读", code="channel_archived")`。
   - 为避免破坏既有测试中 `validate_channel_editable` / `archive_channel` 已断言的行为，保持 `validate_channel_editable` 与 `archive_channel` 既有契约不变（或在确认无冲突时统一映射错误码）；其余所有频道级写入口统一在写操作前调用 `require_active_channel(channel)`（可在 `application/persistence.py` 提供 `resolve_active_channel(repos, room_id, channel_id)` 助手，简化接入并防止遗漏）：
     - `MessageService`：`post_in_scope`、队列 `delete` / `clear`
     - `TaskService`：`create` / `update` / `delete` / `clear`
     - `MemberService`：成员与分组的全部写操作（`add`/`create`/`update`/`remove`/`delete`/`bind`/`unbind`/`resume`/`interrupt`/`update_model`/`create_group`/`update_group`/`delete_group`）
     - `RoomService.clear_room`
     - `ImageService`（图片上传）
     - `TerminalService`（成员终端创建/写入）
     - `ContextService`（若涉及写上下文）
   - 核查所有读接口（`GET /channel/{id}`、`/snapshot`、`/metadata`、`/activity`、`/message`、`/message/{id}`、`/task`、`/task/{id}`、`/member/tree`、`/queue`）：均走 `resolve_channel` 而**不调用 `working_path()`**，确保 `worktree` 目录缺失时依然可完整查阅历史记录。

4. **前端 Store、路由与导航入口**：
   - `web/src/services/channelApi.ts`：
     - `fetchChannels(roomId, options?: { status?: ChannelListStatus; signal?: AbortSignal })` 支持传 `status`；
     - 新增 `unarchiveChannel(roomId, channelId, options?: { name?: string })`；
     - `ChannelSnapshot` 补充 `status?: ChannelStatus` 与 `archivedAt?: string | null`。
   - `web/src/stores/channels.ts`：
     - `load(roomId)` 请求 `status=all`，维护同一份频道列表并提供 `activeChannels(roomId)` 与 `archivedChannels(roomId)`（按 `archivedAt` 倒序）两个选择器；
     - `resolveChannelId(roomId, requested)` 允许命中活跃或已归档频道（支持 `/channel/:archivedId` 直达与刷新）；
     - `remember(roomId, channelId)` 与 `entryChannelId(roomId)` **仅记录/解析活跃频道**，查看归档不污染房间默认入口；
     - `applyArchived` 补充 `archivedAt`；新增 `unarchive(roomId, channelId, name?)` 将频道原地恢复为 `status: "active", archivedAt: null`；`remove(roomId, channelId)` 复用既有删除逻辑，从列表移除已删归档频道。
   - `web/src/domains/channel/ChannelBar.vue`：
     - 保留顶部默认频道 + 活跃频道可拖拽列表不变；
     - 下方新增「已归档 (N)」折叠区块（仅 `archivedChannels.length > 0` 时显示），默认折叠；当当前选中的 `channelId` 属于归档频道时自动展开并高亮；归档数量超过阈值（如 > 8）时顶部展示轻量关键词过滤输入框；
     - 归档频道项采用弱化样式 + 归档图标（不参与拖拽、不显示未读点、不显示“归档”按钮）。

5. **前端工作区只读复用与恢复/删除交互**：
   - `RoomPage.vue` 派生 `isArchivedChannel = computed(() => currentChannel.value?.status === "archived" || snapshot.value?.status === "archived")`：
     - **停用运行态副作用**：当 `isArchivedChannel` 为真时，跳过 `startEvents()`、`capabilities` 技能加载、`useMessageQueue` 轮询以及 `navigationActivity.presented` 未读更新。
     - **只读横幅替代输入区**：隐藏 `RoomComposer`，展示简洁只读状态条（图标 + 「已归档 · 归档于 {time}」说明 + 「返回活跃频道」+「恢复频道」按钮）；归档频道头部隐藏「清空」和「新建任务」按钮。
     - **组件透传 `readonly?: boolean`**：
       - `MessageTimeline.vue`：`readonly` 时隐藏每条消息的「回复」按钮，保留复制、查看详情、引用跳转、加载更早消息、关键词搜索。
       - `TaskPanel.vue` & `TaskDetails.vue`：`readonly` 时隐藏操作列、空态「新建任务」按钮、详情「编辑/删除」按钮，状态徽章渲染为静态只读徽章而非下拉菜单；**完整保留列表、状态筛选、DAG 依赖图、依赖跳转、详情与跳转源消息**。
       - `MemberPanel.vue`：`readonly` 时隐藏新增成员/分组按钮、拖拽、行内中断/恢复/终端按钮；保留点击成员筛选消息与点击查看历史成员详情。
       - `MessageDetails.vue`：`readonly` 时成员/分组详情隐藏编辑/删除/打开终端，并隐藏「待投递队列」区块；**归档频道详情**展示「已归档」状态与归档时间，并在标题操作区提供「恢复」与「删除」入口（复用 `RoomDeleteDialog` 删除，删除当前正在查看的归档频道后自动跳转回房间活跃/默认频道）。
     - **恢复频道弹窗（轻量复用 `AppDialog` / `ChannelUnarchiveDialog.vue`）**：点击「恢复」可直接提交或提供轻量确认弹窗（遇到重名冲突 `channel_name_conflict` 时允许在弹窗内直接修改频道名再恢复；遇到 `channel_directory_missing` 时清晰提示工作目录缺失不可恢复）。恢复成功后自动跳转/保持在该已恢复的活跃频道并启动正常事件流与能力加载。
   - **恢复与回滚边界**：无数据库表结构迁移（复用现有 `channels.status` / `archived_at` / `is_deleted` / 唯一索引），回退对应提交即可无损恢复。

## Implementation steps / 实施步骤

1. **T01（频道任务 `T2`）**：实现后端归档列表查询、`unarchive`（含 worktree 目录缺失校验与重名校验）、修复归档 `delete`、全量写入口 `require_active_channel` 守卫、`ChannelSnapshot` 字段补充、CLI/MCP/Skill 同步与后端测试。
2. **T02（频道任务 `T3`）**：实现前端 `channelApi`、`useChannelsStore`、`ChannelBar` 归档折叠区、`RoomPage` 及子组件 `readonly` 复用、恢复与删除弹窗、中英文 i18n 与前端测试。
3. **T03（频道任务 `T4`）**：运行前后端全量门禁与构建，对照 A01–A06 核验真实 diff 与端到端行为，完成验证文档与收口。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`R1`，协调根 `D:/SourceCodes/mywork/conflua`（基线 `develop@048e468`），主责 `架构（0SE4YYGHR02DC）`。
- 阶段授权：频道 `0SE4YNGTW00HP` 用户消息 `seq:3`、`seq:4` 确认意图与范围，`seq:6` 授权拉起 `codex + group/gpt-6.1` 与 `agy + gemini-4-hydrogen` 完成开发。频道任务维护在 `T1`（父，`0SE51PBRC01M1`）与 `T2`–`T4`（子）。

| ID | 任务文档 / 频道任务 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [T01](../task/20261204-archived-channel-view/T01-backend-archive-lifecycle-and-readonly-guards.md) / `T2`（`0SE51QTTC01XF`） | 无；基线 `develop@048e468` | 后端归档列表/恢复/删除/只读守卫、CLI/MCP/Skill 与后端测试；A01、A03、A04、A05、A06 |
| T02 | [T02](../task/20261204-archived-channel-view/T02-web-archived-channel-view-and-actions.md) / `T3`（`0SE51SNWC00SV`） | 无（按冻结 HTTP 契约与 T01 并行）；基线 `develop@048e468` | 前端归档折叠入口、工作区只读复用、恢复/删除交互、i18n 与前端单测；A01–A06 |
| T03 | [T03](../task/20261204-archived-channel-view/T03-integration-verification.md) / `T4`（`0SE51VM2R00VX`） | T01（`T2`）、T02（`T3`）已验收 | 前后端全量门禁、端到端核验与[验证记录](../verification/20261204-archived-channel-view.md)；A01–A06 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（0SE53X60801VF） | R1-T01-02 | `develop@048e468` + 工作区后端改动 | 主责已核对真实 diff，`ruff`/`mypy`/`pytest`(790 passed) 全过，已验收 |
| T02 | accepted | 前端开发（0SE53W5KW00KJ） | R1-T02-02 | `develop@048e468` + 工作区前端改动 | 主责已核对真实 diff 并顺手修复 3 项边界细节，前端门禁/单测(450 passed)/构建全过，已验收 |
| T03 | accepted | 架构（0SE4YYGHR02DC） | R1-T03 | `develop@048e468` + 合流复验与验证文档 | 全量后端/前端门禁、`TestClient` 端到端契约与 `git diff --check` 全过，详见[验证记录](../verification/20261204-archived-channel-view.md) |

- 集成顺序与责任：先冻结前后端共用 HTTP/JSON 契约，并行推进 `T01`（后端 `src/`、`plugins/`、`tests/`）与 `T02`（前端 `web/`），文件边界零重叠；合流后由主责 `架构（0SE4YYGHR02DC）` 执行 `T03` 联调审查、门禁复验与收口。
- 分配历史：
  - 2026-12-04 20:10：初次分配 `R1-T01`（Codex）与 `R1-T02`（AGY），依据 `seq:6`。
  - 2026-12-04 20:11：依据 `seq:7` 对调职责，已中断旧轮次、核实工作区无脏改动并撤销 `R1-T01`/`R1-T02`；改派 `T01`（`R1-T01-02`）给 `后端开发（0SE53X60801VF）`（AGY `gemini-4-hydrogen` / `high`），改派 `T02`（`R1-T02-02`）给 `前端开发（0SE53W5KW00KJ）`（Codex `group/gpt-6.1` / `high`）。

## Checks and review / 检查与审查记录

- 后端检查入口：`uv run ruff check .`、`uv run ruff format --check .`、`uv run mypy src`、`uv run pytest`。
- 前端检查入口：`cd web && corepack.cmd pnpm run typecheck`、`lint`、`format`、`test`、`build`。
- 仓库检查入口：`git diff --check`。
