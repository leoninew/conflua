# Plan / 计划：member-channel-migration

最后修改时间: 2026-12-11 14:10:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261211-member-channel-migration.md`（`Accepted`）
- 覆盖验收标准：`A01`–`A07`

## Technical decisions / 技术设计与决策

### 1. 锁定 HTTP / DTO 契约（前后端共用）

- 接口：`PATCH /api/channel/{channel_id}/member/{member_id}`（前端走 `roomResourcePath(roomId, channelId, /member/{memberId})`）
- 请求体（`UpdateMember`，`extra="forbid"`）：
  - `name?: string`（非空、去空白后 1–80 字符、不含空白字符；同频道改名或迁移时同时改名）
  - `groupId?: string | null`（同频道编辑分组；**当触发跨频道迁移时不可传非空 `groupId`**，否则返回 400 `member_migrate_group_forbidden`）
  - `sessionName?: string`（仅 Codex 绑定会话可改）
  - `targetChannelId?: string`（去首尾空白后非空；与当前 `channel_id` 相同视为同频道更新，不同则触发跨频道迁移）
- 成功响应（200 OK，`ChangedMember`）：
  - 继承 `Member` 字段，新增可选字段 `channelId?: string | null`（`channel_id: str | None = None`）：未迁移时为源 `channel_id`，迁移时为 `target_channel_id`；`id` 为目标频道的新 `member_id`、`groupId` 为 `null`、`sessionId` 保留原值。
  - `metadata: RoomMetadata`：**始终返回源频道最新 `RoomMetadata`**，使当前停留在源频道的前端可直接 `applyResourceChange(result.metadata, channelId)` 刷新。
- 关键错误码：
  - `channel_not_found`（404）：目标频道不存在或不属于当前聊天室
  - `channel_archived` / `channel_unavailable`（409）：目标频道已归档或已删除
  - `channel_directory_mismatch`（409）：目标频道工作目录与当前频道不一致
  - `member_migrate_group_forbidden`（400）：迁移成员时不允许指定非空分组（方案 A）
  - `member_name_conflict`（409）：目标频道中已有同名成员（校验目标频道所有未删除成员，不论分组、绑定或在线状态）
  - `member_session_conflict`（409）：目标频道中已有绑定同一会话的成员
  - `human_member_edit_forbidden`（400）：固定人类成员禁止编辑或迁移
  - `member_update_partial`（409/现有状态码）：迁移已提交落库，但同步修改 Codex 会话名失败（`details.member` 含迁移后的 `ChangedMember` 与源频道 `metadata`）

### 2. 后端迁移实现要点（单事务原子化）

- 在 `MemberService.update_member` 中检测 `migrating = request.target_channel_id is not None and request.target_channel_id != source_channel_id`：
  1. 校验方案 A：若 `"group_id" in request.model_fields_set and request.group_id is not None`，抛 `RoomInputError(..., code="member_migrate_group_forbidden")`。
  2. 单写事务内加载源频道 `source_state`（`active_only=True`）和目标频道 `target_state`（`active_only=True`，校验同 `room_id` 且未归档/未删除）。
  3. 用 `repos.channels.working_path(...)` 结合 `normalize_workspace_identity(...)` 校验两频道工作目录严格一致；不一致抛 `RoomConflictError(..., code="channel_directory_mismatch")`。
  4. 校验源成员可编辑（`editable_member(source_state, member_id)`）。
  5. 计算目标名称 `next_name = request.name if request.name is not None else source_member.name`，调用 `validate_member(target_state, next_name)` 检查目标频道所有未删除成员无重名（涵盖所有分组、未绑定/离线成员和固定人类成员）。
  6. 若 `source_member.session_id is not None`，检查目标频道所有未删除成员中无 `same_session_id(item.session_id, source_member.session_id)`；冲突抛 `RoomConflictError("目标频道中已有绑定同一会话的成员", code="member_session_conflict")`。
  7. 源频道调用 `retire_member(source_state, member_id, now)`（软删除，不关闭会话）；目标频道新建 `Member(id=new_tsid(), session_id=source_member.session_id, group_id=None, name=next_name, initials=next_name[:2].upper(), kind="agent", presence=source_member.presence, activity=source_member.activity, activity_source=source_member.activity_source, observed_at=source_member.observed_at or now)`；分别调用 `save_room_state(repos, source_state, source_original)` 与 `save_room_state(repos, target_state, target_original)`（分别向源、目标两频道写入 `room_events`）。
  8. 事务提交后若 `session_name` 非空，执行 `self.rename_session(...)`；异常时抛出 `MemberUpdatePartialError(changed, exc)`。
- CLI & MCP：
  - `ConfluaClient.member_update` 新增 `target_channel_id: str | None = None`（校验不能与 `group_id` 同时非空，传入请求体 `targetChannelId`）。
  - `conflua member update` 新增 `--target-channel-id` 选项。
  - `mcp.py` 沿用 `ConfluaClient.member_update` 签名自动暴露 `target_channel_id` 并更新 `strict_tools` 校验及 `plugins/conflua/skills/conflua/SKILL.md` 说明。

### 3. 前端与移动端实现要点

- **Toast 快捷按钮**：
  - `web/src/stores/toasts.ts` 扩展 `ToastAction = { label: MessageDescriptor; onClick: () => void }`，`ToastMessage` 支持 `action?: ToastAction`，`show/success/info/error` 接受可选 `{ action?: ToastAction }`（向后兼容）。
  - `web/src/components/AppToasts.vue` 使用 Reka UI `<ToastAction>` 渲染可点击快捷按钮（点击触发 `action.onClick()` 并关闭 Toast）；在 `web/src/style.css` 添加清晰且适配移动端触控的 `.app-toast-action` 样式。
- **成员编辑模态窗（`MemberEditDialog.vue`）**：
  - 新增 Props：`currentChannelId?: string`、`workingPath?: string`、`channels?: Channel[]`。
  - 新增「当前目录」只读字段（绑定当前频道 `workingPath`，样式紧凑、`title` 显示全路径、窄屏折行/防横向溢出）。
  - 新增「所属频道」下拉（`AppSelect`）：通过前端规范化目录比对函数过滤 `channels` 中 `status === "active" && !archivedAt` 且与当前频道目录一致的频道（保留当前频道在首项或原顺序）；若无其他同目录活跃频道，下拉禁用并展示轻提示。
  - 方案 A 分组联动：当选中 `channelId !== currentChannelId` 时，暂存原选择并将分组强制置为 `null`（无分组）且禁用 `MemberGroupSelect`，下方展示轻提示；切回当前频道时恢复原选择。
  - 提交校验（`validateMemberEditSubmission`）：跨频道时自动带上 `targetChannelId` 且不传 `groupId`（忽略原分组变更）；未改名/未改会话名仅换频道也允许提交。
- **`RoomPage.vue` 接入与反馈**：
  - 向 `MemberEditDialog` 传递 `currentChannelId`、`currentChannel?.workingPath ?? snapshot?.workingPath` 与 `activeChannels`。
  - `saveMember` 区分普通保存与迁移：
    - 迁移成功：停留在当前频道，关闭弹窗，若该成员终端抽屉打开则关闭，刷新源频道元数据，弹出 `toasts.success({ key: "notice.memberMigrated", params: { channel: targetChannelName } }, { action: { label: { key: "notice.goToChannel" }, onClick: () => void selectChannel(targetChannelId) } })`。
    - `member_update_partial` 且属于迁移：刷新源频道、关闭编辑窗与终端抽屉、弹提示（告知成员已迁移但会话名未更新）并附跳转快捷按钮。
- **i18n 与错误码映射**：在 `web/src/i18n/{zh-CN,en}.ts` 补齐模态窗文案、Toast 文案以及新后端错误码（`channel_directory_mismatch`、`member_migrate_group_forbidden` 等）。

## Implementation steps / 实施步骤

1. **T01（后端）**：实现后端 DTO/Service/HTTP/CLI/MCP 迁移能力与单测，跑通后端 `pytest`、`mypy`、`ruff`。
2. **T02（前端）**：实现 Toast 快捷按钮、`MemberEditDialog` 目录与频道迁移交互、移动端样式、`RoomPage` 接入、i18n 与单测，跑通前端 `vitest`、`vue-tsc`、`eslint`、`prettier`。
3. **集成与验收（主责）**：审查真实 diff，联合运行全量前后端检查与测试，编写 `docs/verification/20261211-member-channel-migration.md` 并向用户交付。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev1`、`D:/SourceCodes/mywork/conflua`、`产品（0SG9BHGN401ES）`
- 阶段授权：用户在频道 `0SG9BE9AC00K9` 消息 `#9`、`#11`、`#12` 授权完整设计、拆分、实施与验证。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261211-member-channel-migration/T01-backend-member-migration.md` | 无（基于 `cc4bc1a` 与本总计划锁定契约） | 后端迁移 API/Service + CLI/MCP + skill + 单测（A03, A04, A07） |
| T02 | `docs/task/20261211-member-channel-migration/T02-frontend-member-migration.md` | 无（基于 `cc4bc1a` 与本总计划锁定契约并行开发） | Toast 快捷按钮 + MemberEditDialog + RoomPage + 移动端适配 + i18n + 单测（A01, A02, A05, A06） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发 | A01-T01-r1 | `cc4bc1a` + 工作区后端变更（22 项单测） | 审查通过，频道任务 `T2` 已标记 `done` |
| T02 | accepted | 前端开发 | A01-T02-r1 | `cc4bc1a` + 工作区前端变更（104 files / 767 tests） | 审查通过（主责补强迁移冲突精准文案），频道任务 `T3` 已标记 `done` |

- 集成顺序与责任：T01 仅写后端 Python / `plugins/conflua/skills/conflua/SKILL.md` / `tests/`，T02 仅写 `web/`，零文件重叠，并行实施；双方交付后由主责（`产品`）统一审查 diff、核验前后端契约一致并运行全量测试。
- 分配历史：
  - `2026-12-11 14:10`：派发 `T01`（`A01-T01-r1`）给 `后端开发`，派发 `T02`（`A01-T02-r1`）给 `前端开发`（授权依据：频道 `0SG9BE9AC00K9` `#12`）。
  - `2026-12-11 14:21`：`T01` 交付并经主责真实 diff 审查验收通过。
  - `2026-12-11 14:24`：`T02` 交付并经主责真实 diff 审查、补强迁移冲突精准提示并完成全量复测验收通过，留痕见 `docs/verification/20261211-member-channel-migration.md`。

## Checks and review / 检查与审查记录

- 后端全量复测：`pytest tests/unit`（1002 passed）、`mypy src tests`（402 files, 0 errors）、`ruff check .`、`ruff format --check .` 全部通过。
- 前端全量复测：`vitest run`（104 files / 767 tests passed）、`vue-tsc --noEmit`、`eslint .`、`prettier --check .`、`git diff --check` 全部通过。
