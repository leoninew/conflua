# Plan / 计划：member-bound-channels

最后修改时间: 2026-12-14 17:50:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261214-member-bound-channels.md`（状态：`Accepted`）
- 覆盖验收标准：`A01`–`A05`
- 频道任务：频道 `0SHAYW21M005G` 任务 `T1`（来源消息 `#5`）

## Technical decisions / 技术设计与决策

1. **DTO 分层与防循环引用**
   - 将 `SessionChannel(id, name, is_default=False, workspace_kind="existing")` 与 `RoomSession(Session)`（增加 `joined_channels: list[SessionChannel]`）定义在 `src/conflua/application/dto/rooms.py`，`RoomMetadata.sessions` 改为 `list[RoomSession]`。
   - 在 `src/conflua/application/dto/members.py` 重新导出 `SessionChannel`（供 `SessionCandidate` 及外部调用复用），保持零循环依赖与已有导入兼容。
   - 领域模型 `domain.rooms.models.Session` 保持不变，避免污染 `save_sessions` 的 diff 与持久化逻辑。
2. **统一聚合查询**
   - 在 `src/conflua/application/persistence.py` 提供 `session_joined_channels(repos, room_id, workspace_path, *, session_ids=None)`：
     - 当 `session_ids` 为空时直接返回 `{}`；
     - 复用 `repos.channels.list_active` 与 `repos.members.active_bindings_in_room`，过滤活跃非归档频道并按 `(not is_default, created_at, channel_id)` 排序，去重后构造 `SessionChannel` 列表。
   - `build_metadata` 与 `MemberSessionService.candidates` 均复用该函数，保证两处口径完全一致。
3. **跨频道会话绑定变更事件同步**
   - 在 `src/conflua/application/persistence.py` 新增 `record_session_changes(repos, room_id, session_ids, *, exclude_channel_id=None)`，向同房间中绑定了目标 `session_ids` 的其他**活跃**频道追加 `("session", session_id)` 事件。
   - 在 `save_room_state` 中对比保存前后活跃智能体成员的 `session_id` 集合对称差；若发生绑定增减，调用 `record_session_changes(..., exclude_channel_id=state.channel_id)`。
   - `ChannelService` 的频道改名/归档/恢复/删除已通过 `_record_directory_event` 通知房间所有活跃频道，无需重复处理。
4. **前端类型、排序与组件交互**
   - `web/src/services/roomApi.ts`：新增 `SessionChannel` 类型，`Session` 增加可选 `joinedChannels?: SessionChannel[]`，`SessionCandidate` 继承并收紧 `joinedChannels: SessionChannel[]`。
   - `web/src/domains/room/memberSessionName.ts`：新增 `memberSessionJoinedChannels(member, members, sessions, orderedChannels?)`，按左侧频道顺序对齐并用 `orderedChannels` 补齐缺失的 `isDefault`/`workspaceKind` 字段。
   - `web/src/domains/room/MessageDetails.vue` & `web/src/domains/room/room-details.css`：在成员详情新增独立第三区块 `<h3>已加入频道</h3>`，仅对 `member.kind === 'agent' && member.sessionId` 渲染；沿用 `--font-size-caption`、`channelIconName`、`.detail-action-link` 和 `AppTooltip`；发出 `selectChannel` 事件，在 `RoomPage.vue` 中接入频道切换（移动端/抽屉态自动同步主 Tab 并收起抽屉）。
   - `web/src/domains/room/MemberExistingSessionTab.vue`：同步复用 `channel.isDefault ? t("channel.default") : channel.name`。
   - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：补充 `details.joinedChannels`、`details.currentChannel`、`details.noJoinedChannels`。

## Implementation steps / 实施步骤

1. **后端实现**
   - `src/conflua/application/dto/rooms.py`、`src/conflua/application/dto/members.py`
   - `src/conflua/application/persistence.py`、`src/conflua/application/members/sessions.py`
2. **前端实现**
   - `web/src/services/roomApi.ts`、`web/src/domains/room/memberSessionName.ts`
   - `web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/room-details.css`
   - `web/src/domains/room/RoomPage.vue`、`web/src/domains/room/MemberExistingSessionTab.vue`
   - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
3. **测试补充与更新**
   - 后端：`tests/unit/application/test_room_reader.py`、`tests/unit/application/test_member_binding.py`
   - 前端：`web/tests/domains/room/memberSessionName.test.ts`、新增 `web/tests/domains/room/MessageDetails.test.ts`
4. **质量检查与验证记录**
   - 运行后端 `mypy`、`ruff`、`pytest` 与前端 `typecheck`、`lint`、`format`、`test`（含告警排查）。
   - 生成并填写 `docs/verification/20261214-member-bound-channels.md`，更新频道任务 `T1` 为 `done` 并向用户汇报。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：R1，`D:\SourceCodes\mywork\conflua`，主责 `产品（0SHAYYDJ403SY）`
- 阶段授权：频道 `0SHAYW21M005G` 消息 `#5` 授权记录任务后连续推进实施与验证。
- 本次为单一计划实施，频道任务在 `0SHAYW21M005G` 记为 `T1`（无子任务拆分）。

## Checks and review / 检查与审查记录

- 已完成全部实现与前后端检查、单元测试验证，详见 `docs/verification/20261214-member-bound-channels.md`（`mypy`、`ruff`、`pytest` 1119 passed + SQLite 集成 10 passed；前端 `vue-tsc`、`eslint`、`prettier`、`vitest` 800 passed 均无错误和警告）。
