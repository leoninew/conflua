# Plan / 计划：message-speech-and-delete

最后修改时间: 2026-12-16 16:20:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261216-message-speech-and-delete.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`
- 仓库基线：`2ca823e`（分支 `develop`，工作区 `D:/SourceCodes/mywork/conflua`）

## Technical decisions / 技术设计与决策

### 1. 后端单条消息删除与事件契约（锁定供 `T01`、`T02`、`T03` 严格对齐）

#### 1.1 事件类型扩展（无需数据库迁移）
- `src/conflua/domain/rooms/models/rooms.py`：
  - `RoomChangeKind = Literal["room", "member", "session", "message", "message_deleted", "delivery", "clear", "task"]`
  - 核查确认 SQLite 与 PostgreSQL 基线建表脚本中 `room_events.kind` 均为无 `CHECK` 约束的 `TEXT NOT NULL`，Go Gate 亦不校验 `RoomEvent.kind`，无需迁移脚本。
- 删除单条消息后写入一条事件：`repos.events.append(room_id, channel.id, "message_deleted", message_id, message_id=message_id)`。

#### 1.2 仓储与服务层行为
- **`MessageRepository`（`src/conflua/application/messages/ports.py`）与 `SQLAlchemyMessageRepository`（`src/conflua/infrastructure/persistence/repositories/messages.py`）**：
  - 新增 `mark_deleted(self, room_id: str, channel_id: str, message_id: str, deleted_at: datetime) -> bool`：
    - 更新条件：`room_id == room_id`、`channel_id == channel_id`、`id == message_id`、`is_deleted == false()`；
    - 设置 `is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at`，通过 `.returning(MessageRecord.id)` 判断是否实际删除，返回 `bool`。
    - 既有 `next_seq` 取 `max(seq)+1`（包含已删行），保证 `seq` 单调递增不复用；`message_exists`、`select_window`、`list_updates`、`publication` 均已过滤 `is_deleted == false()`。
- **`DeliveryRepository`（`src/conflua/application/delivery/ports.py`）与 `SQLAlchemyDeliveryRepository`（`src/conflua/infrastructure/persistence/repositories/deliveries.py`）**：
  - 新增 `soft_delete_by_message(self, room_id: str, channel_id: str, message_id: str, deleted_at: datetime) -> int`：
    - 更新条件：`room_id == room_id`、`channel_id == channel_id`、`message_id == message_id`、`is_deleted == false()`；
    - 设置 `is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at`，返回软删行数。
    - 软删该消息全部未删投递记录，既保证待投递/排队中的投递不会再被分发或滞留队列（`active_message_ids`），也保证频道摘要统计（`status_counts`）不残留已删消息计数；不触发 Codex/Agent 会话撤回或打断。
- **`MessageService.delete_message(self, room_id: str, message_id: str) -> None`（`src/conflua/application/messages/service.py`）**：
  - 在 `with self.scope.write() as repos:` 内执行：
    1. `room, channel = resolve_active_channel(repos, room_id, self.channel_id)`（归档只读频道自动抛出 `409 channel_archived`）；
    2. `now = datetime.now(UTC)`；
    3. `if not repos.messages.mark_deleted(room.id, channel.id, message_id, now): raise RoomNotFoundError("消息不存在", code="message_not_found")`；
    4. `repos.deliveries.soft_delete_by_message(room.id, channel.id, message_id, now)`；
    5. `repos.events.append(room.id, channel.id, "message_deleted", message_id, message_id=message_id)`。
  - 允许删除频道内任意消息（不限制发送者是人类还是智能体）。

#### 1.3 HTTP 接口契约
- 路由：`DELETE /api/channel/{channel_id}/message/{message_id}`（定义于 `src/conflua/interfaces/http/messages/routes.py`，`router = APIRouter(prefix="/channel/{channel_id}", tags=["message"])`）
- 依赖：`room_id: RequestRoomIdDependency`、`service: MessageServiceDependency`
- 响应：HTTP `204 No Content`（与 `DELETE /channel/{channel_id}/task/{task_id}`、`DELETE /channel/{channel_id}` 保持一致）
- 错误码：
  - `404 message_not_found`（消息不存在或已删除）
  - `404 channel_not_found`（频道不存在）
  - `409 channel_archived`（归档只读频道禁止删除）

### 2. Client、CLI 与 Skill 契约（对应 `T02`）
- **`src/conflua/interfaces/_client_messages.py`**：
  - 新增 `message_delete(self, message_id: str | None = None, *, message_seq: int | None = None) -> ApiResult`：
    - 复用 `self._message_id(message_id, message_seq)` 校验二选一（同 `queue_delete`）并按需通过 `/message/by-seq/{seq}` 解析 ID；
    - 调用 `self.request("DELETE", f"{self._channel_path()}/message/{_segment(target_id)}")`。
- **`src/conflua/interfaces/cmds/message.py`**：
  - 新增命令 `conflua message delete`：
    - 签名：`conflua message delete [MESSAGE_ID] [--message-seq SEQ] --channel-id CH`（与 `message get`、`queue delete` 参数习惯完全一致）；
    - 帮助文案说明仅移除 Conflua 消息记录与未完成投递，不撤回智能体会话上下文。
- **MCP 边界（`src/conflua/interfaces/mcp.py`）**：
  - 保持 `READ_TOOLS` / `WRITE_TOOLS` 不加入 `message_delete`，确认 MCP 不暴露单条消息删除工具，并在单元测试中显式断言。
- **Skill 文档（`plugins/conflua/skills/conflua/SKILL.md`）**：
  - 仅在消息管理表格 CLI 列补充 `conflua message delete`，MCP 列保持不变。

### 3. Web 气泡朗读入口与打断交互（对应 `T03`）
- **`web/src/services/speechPlayback.ts`**：
  - `useSpeechPlayback()` 补充返回 `isSupported: isSpeechPlaybackSupported`（或由 `MessageTimeline.vue` 直接导入 `isSpeechPlaybackSupported`），在运行时动态判断是否支持 Web `speechSynthesis` 或 Android 原生 TTS。
- **`web/src/domains/room/MessageTimeline.vue`**：
  - 朗读按钮条件从 `v-if="speech.autoReadEnabled.value"` 改为 `v-if="speechSupported"`（`const speechSupported = computed(() => isSpeechPlaybackSupported())` 或方法调用，确保测试中 mock `window.speechSynthesis` / `__confluaAndroidShell` 生效）；
  - 按钮交互沿用 `toggleSpeakMessage(message)`：
    - 未朗读时点击 → 打断其他正在朗读的消息并开始朗读当前消息；
    - 朗读中再次点击 → 立即打断并停止播放（`speakingMessageId` 归 `null`）；
  - 朗读中视觉反馈：气泡保持 `.is-speaking`（操作区常显不因移出 hover 隐藏），按钮保持 `.is-active` 主色高亮，图标在朗读中切换为 `stop`（未朗读为 `volume`）以直观传达“点击打断”，`aria-pressed` 与 `aria-label`/`title` 同步切换为停止朗读文案；
  - 归档只读频道同样保留朗读图标（不受 `!readonly` 限制）；
  - 自动朗读逻辑（`useRoomEventStream.ts`）保持仅在 `speech.autoReadEnabled.value === true` 且处于当前可见活跃聊天室时自动入队新智能体消息。
- **设置页文案（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：
  - `settings.autoReadHint` 更新为仅描述新智能体消息自动朗读，去掉“并在消息气泡右上角显示朗读按钮”的旧耦合表述。

### 4. Web 右面板消息详情 `...` 菜单与单条消息删除（对应 `T03`）
- **API 与 Store 层**：
  - `web/src/services/roomApi.ts`：
    - `RoomEvent["kind"]` 新增 `"message_deleted"`；
    - 新增 `deleteRoomMessage(roomId: string, messageId: string, channelId: string): Promise<void>`，请求 `DELETE ${channelBase(roomId, channelId)}/message/${encodeURIComponent(messageId)}`（与 `deleteRoomTask` 一致）。
  - `web/src/stores/rooms.ts`：
    - 新增 `removeMessages(roomId: string, messageIds: readonly string[], channelId: string): void`，原地过滤移除 `snapshot.messages` 中命中的消息 ID。
- **事件流与实时同步**：
  - `web/src/domains/room/roomEventUpdates.ts`：
    - `queueChangedSince` 纳入 `event.kind === "message_deleted"`；
    - `loadRoomEventUpdates` 返回 `{ state, messages, deletedMessageIds }`：从 `kind === "message_deleted"` 事件收集 `deletedMessageIds`（取 `event.messageId ?? event.entityId`），并从 `messageIds` 中剔除这些已删 ID（同时过滤 `retainedIds`）以避免无效请求。
  - `web/src/domains/room/useRoomEventStream.ts`：
    - 当 `deletedMessageIds.length > 0` 时：
      1. `roomsStore.removeMessages(roomId, deletedMessageIds, channelId)`；
      2. 若 `speech.speakingMessageId.value` 在 `deletedMessageIds` 中，调用 `speech.stopSpeech()`；
      3. 若 `replyTo.value` 在 `deletedMessageIds` 中，清除引用（调用 `cancelReply()` 或同步清理草稿中的 `replyToMessageId`）；
      4. 若 `roomPanel.target.value?.kind === "message"` 且命中 `deletedMessageIds`，调用 `roomPanel.closeDetails()`。
- **右面板消息详情（`web/src/domains/room/MessageDetails.vue`）**：
  - 将消息详情区块头部改造为与频道/成员/分组详情一致的 `.detail-section-header`：
    - 左侧 `<h3>{{ t("queue.message") }}</h3>`；
    - 右侧 `v-if="!readonly"` 展示 `DropdownMenuRoot` + `.icon-button.detail-more-button`（`<AppIcon name="more" />`）+ `.room-switcher-menu`，内含红色危险项「删除」（`<AppIcon name="trash" />{{ t("common.delete") }}`），点击触发 `emit("deleteMessage", message)`；
    - 归档/只读频道隐藏 `...` 菜单。
- **确认弹窗与状态收口（`RoomPage.vue`、`RoomDialogsHost.vue`、删除状态管理）**：
  - 参照任务删除弹窗模式，在 `RoomDialogsHost.vue` 新增轻量 `AppDialog` 消息删除确认框（不向已较复杂的 `RoomDeleteDialog.vue` 堆砌会话/worktree 无关分支）：
    - 标题：`删除消息 #{seq}` / `Delete message #{seq}`；
    - 正文说明：仅从 Conflua 记录和未完成投递队列中移除，不会撤回已送达智能体会话的内容；
    - 默认焦点在「取消」按钮，确认按钮带 loading 态，失败时在弹窗内展示 `field-error`；
    - 删除成功后：关闭弹窗、toast 提示成功、立即从本地 `roomsStore.removeMessages` 移除该消息、停止若正在朗读的该消息、清除若正在引用的该消息、关闭指向该消息的详情面板，并按需刷新队列/摘要（避免等待下一次事件轮询的感知延迟）。
- **双语 i18n（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：
  - 补充消息管理 `aria-label`、删除弹窗标题/正文、删除成功提示等词条。

## Implementation steps / 实施步骤

1. **并行执行 `T01`（后端单条消息删除与事件接口）与 `T03`（Web 气泡朗读图标与消息详情删除交互）**：
   - `T01` 仅修改 `src/conflua/domain/`、`src/conflua/application/`、`src/conflua/infrastructure/`、`src/conflua/interfaces/http/messages/` 及对应后端单测，严格遵守本计划第 1 节锁定契约；
   - `T03` 仅修改 `web/`，严格遵守本计划第 1、3、4 节锁定契约；
2. **执行 `T02`（Client、CLI `conflua message delete` 与 Skill 同步，依赖 `T01` 验收通过）**：
   - 仅修改 `src/conflua/interfaces/_client_messages.py`、`src/conflua/interfaces/cmds/message.py`、`plugins/conflua/skills/conflua/SKILL.md` 及接口/CLI/MCP 契约单测；
3. **执行 `T04`（频道 `T4`，主责集成审查与整体验证）**：
   - 逐项审查 `T01`、`T02`、`T03` 真实 diff 与跨端契约一致性；
   - 运行全量后端与前端质量门禁、构建与 `git diff --check`，按需执行 `uv run --no-project python scripts/refresh_plugin.py` 刷新本机插件；
   - 生成并填写 `docs/verification/20261216-message-speech-and-delete.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1` ｜ 协调根 `D:/SourceCodes/mywork/conflua` ｜ 主责 `产品`（`0SHYNJ4T8023P`，频道 `0SHYNFFS002J4`）
- 阶段授权：频道 `0SHYNFFS002J4` `seq: 3` 确认全部 3 项产品细节并授权按 SpecFlow 记录和拆分任务；`seq: 5` 确认方案并授权按 Lead 规范拉起 `antigravity + gemini-4-neon (high)` 成员开展并行开发、统筹与验收（未授权自动 `git commit`）。
- 频道任务板同步（频道 `0SHYNFFS002J4`）：
  - 频道 `T1`（`0SHYQWY8401Y3`）对应 `T01`（无前置）
  - 频道 `T2`（`0SHYQWYXC01NM`）对应 `T03`（无前置，可与 `T01` 并行）
  - 频道 `T3`（`0SHYQXM3W03M5`）对应 `T02`（前置 `T1`）
  - 频道 `T4`（`0SHYQY6TR01RN`）对应 `T04` 集成审查与整体验证（前置 `T1`、`T2`、`T3`）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261216-message-speech-and-delete/T01-backend-message-delete-api.md` | 无（基线 `2ca823e`） | `RoomChangeKind` 扩展、消息/投递软删仓储方法、`MessageService.delete_message`、`DELETE /api/channel/{channel_id}/message/{message_id}` 路由 + 后端单测（A03、A06） |
| T02 | `docs/task/20261216-message-speech-and-delete/T02-cli-message-delete.md` | `T01`（需 `T01` 已验收的 HTTP 路由与错误码契约） | `ConfluaClient.message_delete`、`conflua message delete` CLI 命令、Skill 文档更新、MCP 不暴露断言 + 接口单测（A05、A06） |
| T03 | `docs/task/20261216-message-speech-and-delete/T03-web-speech-icon-and-message-delete.md` | 无（基线 `2ca823e`，遵循本计划第 1 节锁定契约，可与 `T01` 并行） | 气泡环境支持即展示朗读图标及点击打断、设置文案更新、消息详情 `...` 菜单与确认弹窗、删除 API 与 `message_deleted` 实时同步、双语 i18n + 前端单测（A01、A02、A04、A06） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（`0SHYZ51AG01HW`） | `A01-T01` | 基线 `2ca823e` + 后端 7 个生产文件 / 5 个单测文件工作区变更 | 主责审查真实 diff 并独立复跑核心单测（19 passed）通过，契约对齐验收通过 |
| T02 | accepted | 后端开发（`0SHYZ51AG01HW`） | `A01-T02` | 基线 `2ca823e` + 客户端/CLI/Skill/单测 4 文件变更 | 主责审查真实 diff 并独立复跑 5 项接口/CLI/MCP 契约单测通过，确认 MCP 未暴露 `message_delete` |
| T03 | accepted | 前端开发（`0SHYZ62B0007X`） | `A01-T03` | 基线 `2ca823e` + `web/` 14 个源码文件 / 8 个单测文件变更 | 主责审查真实 diff 与跨端契约对齐，独立复跑全量前端门禁（123 文件 894 单测 + prod build）全部通过 |

- 集成顺序与责任：`T01`（后端核心/HTTP）与 `T03`（`web/`）写入范围完全互斥，可并行推进；`T02`（`src/conflua/interfaces/` 客户端/CLI 与 `plugins/`）在 `T01` 验收通过后串行接入。三项交付后由主责统一审查 diff 并执行 `T04`（频道 `T4`）整体验证。
- 分配历史：
  - `2026-12-16 16:07:00`：`T01`（频道 `T1`）分配给 `后端开发`（`0SHYZ51AG01HW`，`A01-T01`，`antigravity/gemini-4-neon/high`）；`T03`（频道 `T2`）分配给 `前端开发`（`0SHYZ62B0007X`，`A01-T03`，`antigravity/gemini-4-neon/high`）；依据频道 `0SHYNFFS002J4` `seq: 5`。
  - `2026-12-16 16:14:00`：`T01` 审查验收通过（频道 `T1` 标记 `done`）；`T02`（频道 `T3`）正式派发给 `后端开发`（`0SHYZ51AG01HW`，`A01-T02`），依据频道 `0SHYNFFS002J4` `seq: 5`。

## Checks and review / 检查与审查记录

- **后端检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
- **前端检查入口**（`web/`）：
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run test`
  - `corepack.cmd pnpm run build`
- **插件与卫生检查**：
  - `uv run --no-project python scripts/refresh_plugin.py`
  - `git diff --check`
- **审查结论**：`T01`、`T02`、`T03` 均已验收通过，整体验证记录见 `docs/verification/20261216-message-speech-and-delete.md`（全量后端 1252 单测 + 前端 894 单测与 prod build 全部通过，待用户终审与授权提交）。
