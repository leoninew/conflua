# Task / 子任务 T03：前端聊天室删除关闭会话交互与 GUI 退出弹窗（Web + i18n）

最后修改时间: 2026-11-30 21:46:00

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-desktop-exit-and-room-delete-session-close.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`；任务 ID：`T03`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A03`。
- 交付结果：
  1. **聊天室删除关闭会话与部分失败恢复**（与 `ChannelArchiveDialog` 对齐）：
     - `api.ts` 新增 `RoomDeletionPartial` 类型与 `ApiClientError.roomDeletionPartial` 解析（匹配 `code === "room_delete_partial"`）。
     - `roomApi.ts` 的 `deleteRoom(roomId, options?)` 透传 `params: { close_session: options?.closeSession ?? true }`。
     - `stores/rooms.ts` 的 `remove(roomId, options?)` 在命中 `roomDeletionPartial` 时仍先清理该聊天室的本地快照、缓存、频道与列表项再抛出，避免重复删除或保留死路由。
     - `RoomDeleteDialog.vue` 针对 `target.kind === "room"` 新增默认勾选（`true`）、非必选的复选框「同时关闭未绑定其他聊天室的会话」，删除时按勾选值发出 `{ closeSession }`；命中 `roomDeletionPartial` 时展示部分失败提示 + `<SessionLookup>` 列表 + 单一关闭按钮。
     - `RoomSwitcher.vue` 透传 `closeSession` 并在命中 `roomDeletionPartial` 时保持弹窗展示失败明细，同时若删除的是当前活跃聊天室则立即切换路由。
  2. **GUI 桌面端退出弹窗（`<DesktopExitDialog>`）**：
     - 新增 `web/src/services/desktopExit.ts`，封装 `window.__confluaRequestDesktopExit` 注册与 `window.pywebview.api.{confirm_exit, force_exit, cancel_exit}` 类型安全调用。
     - 新增 `web/src/components/DesktopExitDialog.vue` 并挂载到 `web/src/App.vue`：
       - 复用 `AppDialog`、`AppCheckbox`、`AppButton` 与 `SessionLookup`；
       - 默认勾选（`true`）、非必选的复选框「同时关闭所有活跃会话」；
       - 显示活跃会话数量说明，提交时带 loading 态调用 `confirm_exit(closeSession)`；
       - 命中 `status === "partial"`（或桥接异常）时展示失败会话明细/错误并提供「取消」与「仍要退出」（`force_exit()`）按钮，绝不卡死退出。
  3. **中英文 i18n 与前端单测**：
     - `zh-CN.ts` 与 `en.ts` 完整对称（并修正 `forms.removeRoom` 去掉旧文案「关联的会话不受影响」）。
     - 补齐/更新前端单测，跑通 `typecheck`、`lint`、`format`、`test`。

## Scope and files / 范围与文件

- **允许修改范围**（严格限定在 `web/` 内，禁止修改 `src/`、`tests/`、`plugins/`）：
  - `web/src/services/api.ts`
  - `web/src/services/roomApi.ts`
  - `web/src/stores/rooms.ts`
  - `web/src/domains/room/RoomDeleteDialog.vue`
  - `web/src/domains/room/RoomSwitcher.vue`
  - `web/src/services/desktopExit.ts`（新增）
  - `web/src/components/DesktopExitDialog.vue`（新增）
  - `web/src/App.vue`
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - 对应单测：`web/tests/services/api.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/domains/room/RoomDeleteDialog.test.ts`（新增）、`web/tests/components/DesktopExitDialog.test.ts`（新增）、`web/tests/i18n.test.ts`（核对通过）
- **非目标**：不改动 `ChannelArchiveDialog.vue`（已满足要求）；不修改后端代码；不执行 `git commit`/`git push`。

## Inputs / 输入

- 前置任务：无。
- 须严格遵守总计划「共享契约 1（聊天室删除 HTTP 契约）」与「共享契约 2（GUI 退出 PyWebView JS Bridge 契约）」。
- 交互样式参考：`web/src/domains/channel/ChannelArchiveDialog.vue` 与 `web/src/domains/room/RoomDeleteDialog.vue`。

## Technical decisions / 局部技术设计

1. **`api.ts` / `roomApi.ts` / `stores/rooms.ts`**：
   - `RoomDeletionPartial = { roomId: string; sessionCloseFailures: SessionCloseFailure[] }`，复用现有 `parseSessionCloseFailures` 解析逻辑（与 `ChannelArchivePartial`、`GroupRemovalPartial` 对称）。
   - `deleteRoom(roomId: string, options?: DeleteRoomOptions)`：默认 `closeSession = true`，`apiClient.delete(..., { params: { close_session: options?.closeSession ?? true } })`（注意检查现有 `roomApi.test.ts` 中对 `deleteRoom` 的断言并同步更新）。
   - `roomsStore.remove(roomId: string, options?: DeleteRoomOptions)`：抽出 `evictRoom(roomId)` 在成功或捕获 `caught.roomDeletionPartial?.roomId === roomId` 时均执行清理，再重新抛出 `caught`。
2. **`RoomDeleteDialog.vue` 与 `RoomSwitcher.vue`**：
   - `RoomDeleteDialog.vue`：
     - 新增可选 prop `roomDeletionPartial?: RoomDeletionPartial`；
     - `target.kind === "room"` 时进入 `.node-delete-content` 区块，渲染删除确认说明（`forms.removeConfirm` + `forms.removeRoom`）与 `<AppCheckbox v-model="closeSession" class="node-delete-check" :disabled="saving || locked">{{ t("forms.removeRoomCloseSessions") }}</AppCheckbox>`；
     - 每次 `props.target` 变化时重置 `closeSession.value = true`；
     - `confirmDelete()` 对 `target.kind === "room"` 传 `{ closeSession: closeSession.value }`，对 `member` 保持 `{ closeSession: !!sessionId.value && closeSession.value }`，对 `channel`/`group` 保持原行为；
     - `roomDeletionPartial` 非空时（如同 `groupRemovalPartial`）隐藏确认文案与复选框，显示 `role="status"` 的 `t("forms.roomDeletedPartial")` 与 `sessionCloseFailures` 的 `<SessionLookup>` 列表，且底部仅显示关闭按钮（配合 `locked`）。
   - `RoomSwitcher.vue`：
     - 维护 `roomDeletionPartial = ref<RoomDeletionPartial>()`，打开弹窗或关闭弹窗时清空；
     - `deleteRoom({ closeSession }: DeleteOptions)` 调用 `roomsStore.remove(room.id, { closeSession })`；
     - 命中 `ApiClientError` 且 `caught.roomDeletionPartial?.roomId === room.id` 时：设置 `roomDeletionPartial.value = caught.roomDeletionPartial`、`deleteError.value = describeApiError(caught, "errors.room_delete_partial")`，若 `activeRoomId.value === room.id` 仍立即切换路由（因 `RoomSwitcher` 位于 `App.vue` 顶栏不随路由卸载，弹窗保持打开展示恢复视图）。
3. **`desktopExit.ts`、`DesktopExitDialog.vue` 与 `App.vue`**：
   - `desktopExit.ts`：
     - 定义 `DesktopExitRequest = { activeSessionCount: number }`、`DesktopExitResult = { status: "closing" | "partial"; failures: SessionCloseFailure[] }`；
     - 提供 `registerDesktopExitHandler(handler)` 注册 `window.__confluaRequestDesktopExit` 并返回清理函数；
     - 提供 `confirmDesktopExit(closeSessions: boolean)`、`forceDesktopExit()`、`cancelDesktopExit()` 调用 `window.pywebview?.api` 对应方法（注意方法名严格为 snake_case：`confirm_exit`、`force_exit`、`cancel_exit`）。
   - `DesktopExitDialog.vue`：
     - 打开时重置 `closeSessions = true`、`busy = false`、`error = null`、`failures = []`、`allowForceExit = false`；
     - 正常态：展示提示文案（含 `activeSessionCount`）、默认勾选的非必选 `<AppCheckbox v-model="closeSessions">`（样式对齐 `ChannelArchiveDialog` 的 `.node-delete-check`），操作按钮为「取消」与「退出」；
     - 确认提交时设 `busy = true`，调 `confirmDesktopExit(closeSessions)`：
       - 若 `status === "partial"`：保存 `failures`、设 `allowForceExit = true`、`busy = false`，展示部分失败提示与 `<SessionLookup>` 列表，底部按钮切换为「取消」与「仍要退出」；
       - 若调用抛错：设置错误提示与 `allowForceExit = true`、`busy = false`，底部提供「取消」与「仍要退出」；
       - 若 `status === "closing"`：保持 `busy = true` 等待桌面窗口销毁。
     - 取消或关闭弹窗时调用 `cancelDesktopExit()`（忽略非桌面环境异常）并关闭弹窗。
   - `App.vue`：在模板底部（`<AppToasts />` 同级）挂载 `<DesktopExitDialog />`。

## Implementation outline / 实施安排

1. 更新 `api.ts`、`roomApi.ts`、`stores/rooms.ts` 支持聊天室删除 `closeSession` 与 `roomDeletionPartial`。
2. 更新 `RoomDeleteDialog.vue` 与 `RoomSwitcher.vue` 完成聊天室删除复选框与部分失败恢复流。
3. 新增 `desktopExit.ts` 与 `DesktopExitDialog.vue`，并在 `App.vue` 中挂载。
4. 更新 `zh-CN.ts` 与 `en.ts` 中英文文案（确保无多余/缺失 key）。
5. 补齐并运行前端单测与全量前端检查，填写交付记录并向 `@架构` 汇报。

## Checks and risks / 检查与风险

- 检查命令：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险注意：
  - `RoomDeleteDialog.vue` 复用于 `room`/`channel`/`member`/`group` 四种目标，改动时需确保 `channel`、`member`、`group` 原有行为与测试完全不受影响；
  - `web/tests/i18n.test.ts` 会严格校验 `zh-CN.ts` 与 `en.ts` key 结构一致。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`（修订 1）；用户频道 `seq: 5` 授权 Verification 修复；当前有效分配编号 `DERD-20261130-T03-02`；执行者：`开发-AGY-1（0SCW4ERTC004H）`（本轮修复 T04 发现 1/2/3：① `desktopExit.ts`/`DesktopExitDialog.vue` 区分 `confirming` 与 `forcing` 状态，`confirmExit()` 耗时超过可配置阈值如 3000ms 时即开放可点击的「仍要退出」按钮且 `forceExit()` 不受 `confirming` 阻塞并忽略过期 `confirmExit` 结果；② `parseDesktopExitResult` 严格要求 `Array.isArray(record.failures)`、`failures.every(isSessionCloseFailure)` 且 `partial` 时 `failures.length > 0`，`cancelDesktopExit` 若有返回值校验 `status === "cancelled"`；③ 消除 `DesktopExitDialog.vue` 中 `failures.length === 0` 时 `exitFailed` 重复显示，以及 `RoomDeleteDialog.vue` 中 `roomDeletionPartial` 改为复用短状态 `notice.roomDeleted` 配合带 `requestId` 的 `errors.room_delete_partial` `alert`，同步更新 i18n 与单测）。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `45a2410`；无前置依赖。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报接收与交付摘要。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：2026-11-30 21:04:00 由 `开发-AGY-1（0SCW4ERTC004H）` 接收，已核对分配编号 `DERD-20261130-T03-01`、总计划修订 `1`、用户频道 `seq: 5` 授权与基线 `45a2410`，开始实施。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 21:04:00 | DERD-20261130-T03-01 / 开发-AGY-1（0SCW4ERTC004H） | 已核对方案修订 `1`、基线 `45a2410` 与权限范围（仅改 `web/`），正式接收并开始实施 | 本文「接收与进展」；Conflua 频道 `0SCW24SD8000D` |
| 2026-11-30 21:11:00 | DERD-20261130-T03-01 / 开发-AGY-1（0SCW4ERTC004H） | 完成聊天室删除会话关闭与部分失败恢复、GUI 桌面退出桥接与弹窗、i18n 对齐及单测，全量前端门禁通过 | 本文「交付与审查」；`web/` 工作区改动 |
| 2026-11-30 21:44:00 | DERD-20261130-T03-02 / 开发-AGY-1（0SCW4ERTC004H） | 已核对验证修复指派（`seq: 21`、总计划修订 `1`、T04 发现 1/2/3、范围限 `web/`），正式接收并开始实施 3 项修复 | 本文「接收与进展」；`T04` 发现 1/2/3 |
| 2026-11-30 21:46:00 | DERD-20261130-T03-02 / 开发-AGY-1（0SCW4ERTC004H） | 完成 T04 发现 1/2/3 全部 3 项前端修复并补齐单测，全量前端门禁复验通过 | 本文「交付与审查」；`web/` 工作区改动 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- 交付：2026-11-30 21:11:00 由 `开发-AGY-1（0SCW4ERTC004H）` 提交任务 `T03`（分配编号 `DERD-20261130-T03-01`，方案修订 `1`）交付，请 `@架构（0SCW2E6MC02HK）` 审查。
- 实际变更与范围偏差：
  - 变更全部严格限定在 `web/` 内（未修改 `src/`、`tests/`、`plugins/` 或 `ChannelArchiveDialog.vue`，未执行 `git commit`/`git push`）：
    - 修改 `web/src/services/api.ts`：新增 `RoomDeletionPartial` 类型、导出 `isSessionCloseFailure` 校验函数，在 `ApiClientError` / `normalizeApiError` 解析 `code === "room_delete_partial"`。
    - 修改 `web/src/services/roomApi.ts`：新增 `DeleteRoomOptions` 并更新 `deleteRoom(roomId, options?)` 透传 `params: { close_session: options.closeSession ?? true }`。
    - 修改 `web/src/stores/rooms.ts`：抽取 `evictRoom(roomId)`，使 `remove(roomId, options?)` 透传 `options` 并在命中 `roomDeletionPartial.roomId === roomId` 时仍清理本地快照、频道、缓存与列表后再抛出异常。
    - 新增 `web/src/domains/room/roomDeleteDialog.ts`（范围说明：因 `web/vitest.config.ts` 运行在无 `@vitejs/plugin-vue` 的 `node` 环境，为使 `RoomDeleteDialog.test.ts` 可直接单测对话框状态与 `useRoomDeletion` 逻辑而拆分纯 TS 模块，均在 `web/` 边界内）并更新 `web/src/domains/room/RoomDeleteDialog.vue`、`web/src/domains/room/RoomSwitcher.vue`：为 `target.kind === "room"` 增加默认勾选（`true`）非必选复选框 `forms.removeRoomCloseSessions`；`roomDeletionPartial` 命中时锁定弹窗展示 `forms.roomDeletedPartial` 与 `<SessionLookup>` 失败会话列表，且在当前聊天室被删时立即切换路由并保留弹窗。
    - 新增 `web/src/services/desktopExit.ts` 与 `web/src/components/DesktopExitDialog.vue` 并挂载到 `web/src/App.vue`：封装 `window.__confluaRequestDesktopExit` 注册与 `window.pywebview.api.{confirm_exit, force_exit, cancel_exit}` 调用；提供 `useDesktopExitDialog` 与弹窗 UI，复选框「同时关闭所有活跃会话」默认勾选（`true`）非必选，支持加载态、`status === "partial"` 或异常时展示失败明细并提供「取消」与「仍要退出」（`force_exit()`）兜底。
    - 修改 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：修正 `forms.removeRoom` 移除旧文案「关联的会话不受影响」，补齐 `forms.removeRoomCloseSessions`、`forms.roomDeletedPartial`、`errors.room_delete_partial` 与 `desktopExit.*` 对称中英文文案。
    - 更新与新增单测：`web/tests/services/api.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/domains/room/RoomDeleteDialog.test.ts`（新增）、`web/tests/components/DesktopExitDialog.test.ts`（新增）。
- 验收：
  - 对应 `A03` 及共享契约 1、契约 2：
    - `api.ts` / `roomApi.ts` / `rooms.ts` 对齐 `DELETE /api/room/{room_id}?close_session=...` 与 `room_delete_partial` 契约，单测覆盖默认 `close_session=true`、`close_session=false` 与部分失败清理缓存逻辑。
    - `RoomDeleteDialog.vue` / `RoomSwitcher.vue` 支持默认勾选关闭会话与部分失败 `<SessionLookup>` 恢复视图，保留 `channel`/`member`/`group` 既有行为。
    - `desktopExit.ts` / `DesktopExitDialog.vue` / `App.vue` 对齐 `window.__confluaRequestDesktopExit` 与 `window.pywebview.api.{confirm_exit, force_exit, cancel_exit}`，默认勾选 `true`、支持 `partial` 失败明细与 `force_exit()` 兜底。
    - `zh-CN.ts` 与 `en.ts` 通过 `tests/i18n.test.ts` 键与插值一致性校验。
- 版本：Git 基线 `45a2410` 之上的未提交工作区快照（`web/` 内 11 个修改文件、5 个新增文件；`git diff --stat -- web/` 共 `+286/-81` 行）。
- 检查与修复：
  - 首次运行门禁时 `prettier --check .` 提示 `RoomDeleteDialog.vue`、`en.ts`、`roomApi.ts` 存在格式差异，已对这 3 个文件执行 `prettier --write` 修复。
  - 修复后在 `d:/sourcecodes/mywork/conflua/web` 完整通过全部 4 项检查：
    - `pnpm run typecheck`（`vue-tsc --build`）：通过（exit code 0）
    - `pnpm run lint`（`eslint .`）：通过（exit code 0）
    - `pnpm run format`（`prettier --check .`）：通过（All matched files use Prettier code style!）
    - `pnpm run test`（`vitest run`）：通过（49 个测试文件、357 条测试全部通过）
- 未完成项与风险：
  - `web/vitest.config.ts` 使用 `node` 环境且未配置 `@vitejs/plugin-vue` / DOM 挂载库，因此 `.vue` 模板绑定通过 `vue-tsc`、`eslint` 与 `roomDeleteDialog.ts`/`useDesktopExitDialog` 组合逻辑单测覆盖，未在浏览器或 PyWebView 窗口中执行真实 DOM/端到端点击测试（留待 `T04` 跨边界集成核验）。

### Verification fix / 验证修复（`DERD-20261130-T03-02`）

- **交付**：2026-11-30 21:46:00 由 `开发-AGY-1（0SCW4ERTC004H）` 提交 `T03` 验证修复（分配编号 `DERD-20261130-T03-02`，方案修订 `1`），对应 `T04` 发现 1 / 2 / 3，请 `@架构（0SCW2E6MC02HK）` 复核。
- **实际变更与范围偏差**：严格限定在 `web/`（未触碰 `src/`、`tests/`、`plugins/` 或 `ChannelArchiveDialog.vue`，无 Git 提交/推送）：
  1. **挂起关闭时可点击「仍要退出」**（`web/src/services/desktopExit.ts`、`web/src/components/DesktopExitDialog.vue`）：
     - 在 `useDesktopExitDialog(options?)` 中拆分为 `confirming` 与 `forcing`（`busy = computed(() => confirming.value || forcing.value)`），导出 `DEFAULT_EXIT_FORCE_TIMEOUT_MS = 3000` 并支持 `forceTimeoutMs` 注入；`confirmExit()` 启动计时器，超时仍处于 `confirming` 且未 `forcing` 时将 `allowForceExit` 置为 `true`；在 `unmount()`、`cancel()`、`forceExit()` 及 `confirmExit()` 结束后清理计时器。
     - `forceExit()` 仅在 `!open.value || forcing.value` 时早退，不受 `confirming` 阻塞；`confirmExit()` 结算后若 `!open.value || forcing.value` 则忽略过期结果。
     - `DesktopExitDialog.vue` 在 `confirming && allowForceExit` 时继续展示退出中状态（`desktopExit.exiting`）并提供可点击的「仍要退出」按钮（`:loading="forcing"`、`:disabled="forcing"`）。
  2. **严格校验桥接响应**（`web/src/services/desktopExit.ts`）：
     - `parseDesktopExitResult` 严格要求 `Array.isArray(record.failures)` 与 `record.failures.every(isSessionCloseFailure)`，且 `status === "partial"` 时 `failures.length > 0`，否则抛出协议错误触发错误提示与「仍要退出」。
     - `cancelDesktopExit()` 在收到非 `undefined` 返回值时校验其为对象且 `status === "cancelled"`，否则抛出错误（由 `cancel()` 内 `.catch(() => {})` 兜底不阻塞弹窗关闭）。
  3. **消除重复失败提示文案**（`web/src/components/DesktopExitDialog.vue`、`web/src/domains/room/RoomDeleteDialog.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）：
     - `DesktopExitDialog.vue` 在 `allowForceExit && failures.length === 0 && !confirming` 时不再渲染 `desktopExit.exitFailed` 的 `<p role="status">`，仅保留 `<p v-if="error" class="field-error" role="alert">`；仅 `failures.length > 0` 时渲染 `desktopExit.partial` 状态提示。
     - `RoomDeleteDialog.vue` 将 `roomDeletionPartial` 的 `partialStatusKey` 改为 `"notice.roomDeleted"`，由 `errors.room_delete_partial`（含 `requestId`）承担详细警告，并从 `zh-CN.ts` / `en.ts` 移除无引用的 `forms.roomDeletedPartial`。
  4. **单测补齐**（`web/tests/components/DesktopExitDialog.test.ts`）：
     - 覆盖 `parseDesktopExitResult` 缺字段/空数组/畸形条目拒绝、`cancelDesktopExit` 返回值校验、3000ms 超时开放 `forceExit` 且 `confirming` 不阻塞 `forceExit()`、以及忽略过期 `confirmExit` 结果。
- **版本**：Git 基线 `45a2410` 之上的未提交工作区快照（`web/` 内 11 个修改文件 `git diff --stat -- web/` 为 `+283/-81` 及 5 个新增文件）。
- **检查与复验**（`d:/sourcecodes/mywork/conflua/web`）：
  - `pnpm run typecheck`（`vue-tsc --build`）：通过（exit code 0）
  - `pnpm run lint`（`eslint .`）：通过（exit code 0）
  - `pnpm run format`（`prettier --check .`）：通过（All matched files use Prettier code style!）
  - `pnpm run test`（`vitest run`）：49 个测试文件、358 条测试全部通过（exit code 0）
- **未完成项与风险**：`.vue` 模板未在真实浏览器/PyWebView DOM 中点击实测，挂起强制退出端到端效果需待 `T02-02`（`desktop.py` `force_exit()`）完成与 `T04` 联调复验。
