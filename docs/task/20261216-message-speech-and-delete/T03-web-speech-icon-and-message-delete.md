# Task / 子任务 T03：web-speech-icon-and-message-delete

最后修改时间: 2026-12-16 16:16:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261216-message-speech-and-delete.md`（`Accepted`）
  - 总计划：`docs/plan/20261216-message-speech-and-delete.md`（任务 ID：`T03`，频道任务 `T2`=`0SHYQWYXC01NM`，方案修订：`r1`）
- 交付与验收：
  - 交付：
    1. 消息气泡在环境支持语音合成时常驻朗读图标（不受「自动朗读」开关影响），点击朗读、朗读中点击打断/停止，同步更新设置页自动朗读中英文说明文案；
    2. 右面板消息详情区新增 `...` 更多菜单与「删除」危险项（归档只读频道隐藏），接入二次确认弹窗、删除 API 与 `"message_deleted"` 实时事件同步、联动状态清理、双语 i18n 及前端单元测试。
  - 验收归属：`A01`、`A02`、`A04`、`A06`（前端部分）。
- 工作范围与直接依赖：
  - 直接前置任务：无（基线 `2ca823e`，遵循总计划第 1 节锁定契约，可与 `T01` 并行）。
  - 允许修改文件范围：仅限 `web/` 目录内相关源码、样式、i18n 与单元测试：
    - `web/src/services/speechPlayback.ts`
    - `web/src/services/roomApi.ts`
    - `web/src/stores/rooms.ts`
    - `web/src/domains/room/MessageTimeline.vue`
    - `web/src/domains/room/MessageDetails.vue`
    - `web/src/domains/room/roomEventUpdates.ts`
    - `web/src/domains/room/useRoomEventStream.ts`
    - `web/src/domains/room/RoomPage.vue`、`RoomDialogsHost.vue` 及对应房间交互/删除 composable
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 对应前端单元测试（`web/tests/`）
  - 共享约束：不得修改 `src/`、`tests/`、`migrations/`、`plugins/`。
- 技术方案与检查：
  1. **朗读图标与自动朗读解耦**：
     - `MessageTimeline.vue`：移除 `v-if="speech.autoReadEnabled.value"`，改为基于 `isSpeechPlaybackSupported()` 判断环境支持即渲染朗读按钮（归档只读频道同样展示）；点击触发 `toggleSpeakMessage(message)`，未朗读点击开始朗读，朗读中点击打断/停止，点另一条打断当前并切换朗读；朗读中气泡保持 `.is-speaking`、按钮保持 `.is-active` 并将图标切换为 `stop`（未朗读为 `volume`）；
     - 保持 `useRoomEventStream.ts` 仅在 `speech.autoReadEnabled.value === true` 时自动朗读新智能体消息；
     - 更新 `zh-CN.ts` / `en.ts` 的 `settings.autoReadHint` 文案，去掉与气泡朗读按钮显隐的绑定描述。
  2. **右面板消息详情 `...` 菜单与删除确认**：
     - `MessageDetails.vue`：将消息详情区标题行改为 `.detail-section-header`，`v-if="!readonly"` 时在右侧展示统一风格的 `DropdownMenuRoot` + `.icon-button.detail-more-button`（`<AppIcon name="more" />`）+ `.room-switcher-menu`，内含红色「删除」项并 `emit("deleteMessage", message)`；
     - `RoomDialogsHost.vue` / `RoomPage.vue`：新增消息删除确认 `AppDialog`（参照任务删除确认窗，初始焦点在取消按钮），文案清晰展示消息序号（`#{seq}`）并提示“仅从 Conflua 记录和未完成投递队列中移除，不会撤回已送达智能体会话的内容”，支持 loading 与内联错误提示；
     - `roomApi.ts` 新增 `deleteRoomMessage(roomId, messageId, channelId)` 并扩展 `RoomEvent["kind"]` 增加 `"message_deleted"`；
     - `rooms.ts` 新增 `removeMessages(roomId, messageIds, channelId)`；
     - `roomEventUpdates.ts` 与 `useRoomEventStream.ts`：`queueChangedSince` 纳入 `"message_deleted"`，提取 `deletedMessageIds` 并剔除冗余 `fetchRoomMessageUpdates` 查询；收到 `"message_deleted"` 或本地删除成功时，同步移除时间线消息、停止正在朗读的被删消息、清除正引用的草稿回复、关闭指向被删消息的右侧详情面板，并刷新投递队列（若活跃）。
  3. **前端单元测试覆盖**：
     - `MessageTimeline`：自动朗读关闭且环境支持时显示朗读图标、环境不支持时隐藏、点击开始朗读并切换图标/高亮态、再次点击打断停止、点击另一条打断并切换；
     - `MessageDetails`：活跃频道消息详情显示 `...` 与「删除」菜单项并触发事件、归档只读频道不显示 `...` 菜单；
     - `roomEventUpdates` / `rooms` store / 房间删除交互：`"message_deleted"` 事件原地移除消息并触发队列刷新、确认弹窗提交成功/失败错误态、联动停止朗读与清除引用回复与详情关闭。
  4. 检查入口（在 `web/` 下执行）：
     - `corepack.cmd pnpm run typecheck`
     - `corepack.cmd pnpm run lint`
     - `corepack.cmd pnpm run format`
     - `corepack.cmd pnpm run test`
     - `corepack.cmd pnpm run build`
  5. 风险：注意单元测试默认 jsdom 环境不含 `window.speechSynthesis`，既有 `MessageTimeline` 单测不受影响，新增朗读单测需显式 mock `window.speechSynthesis` 或 `__confluaAndroidShell` 并在 `afterEach` 还原。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `r1` ｜ 分配编号 `A01-T03` ｜ 执行者 `前端开发`（`0SHYZ62B0007X`） ｜ 授权依据：频道 `0SHYNFFS002J4` `seq: 5`
- 工作区、基线和前置版本：工作区 `D:/SourceCodes/mywork/conflua`，基线 `2ca823e`（`develop`），无前置产物
- 回报位置与渠道：本文件 `Progress and submission` 章节 + 频道 `0SHYNFFS002J4` 定向回报主责 `产品`（`0SHYNJ4T8023P`）
- 接收记录：2026-12-16 16:08:00 `前端开发`（`0SHYZ62B0007X`）已核对权威总计划 `r1`、分配编号 `A01-T03`、工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `2ca823e`）与仅限 `web/` 写入边界，并将频道任务 `T2`（`0SHYQWYXC01NM`）状态更新为 `in_progress`，开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部前端源码、双语 i18n 与单元测试实施，无阻塞；未执行 `git commit`。
- 交付：
  1. **朗读图标与自动朗读解耦**：
     - `web/src/services/speechPlayback.ts`：`useSpeechPlayback()` 暴露 `isSupported: isSpeechPlaybackSupported`。
     - `web/src/domains/room/MessageTimeline.vue`：朗读按钮显示条件由 `speech.autoReadEnabled.value` 改为 `speech.isSupported()`（归档只读频道同样保留）；朗读中气泡保持 `.is-speaking`、按钮保持 `.is-active` 并将图标由 `volume` 切换为 `stop`，再次点击打断/停止，点其他消息打断当前并切换朗读。
     - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：更新 `settings.autoReadHint` 中英文文案，移除与气泡朗读按钮显隐耦合的表述。
  2. **右面板消息详情 `...` 菜单与单条消息删除**：
     - `web/src/domains/room/MessageDetails.vue`：消息区标题行改造为 `.detail-section-header`，非只读频道展示统一风格 `...` 下拉菜单（`DropdownMenuRoot` + `.icon-button.detail-more-button` + `.room-switcher-menu`），内含红色「删除」项并触发 `deleteMessage` 事件；归档只读频道隐藏。
     - `web/src/domains/room/useMessageDelete.ts`（新增）：管理消息删除确认弹窗状态、提交防重与错误展示；删除成功后原地移除本地消息、停止正在朗读的被删消息、清除正引用的草稿回复、关闭指向该消息的详情面板、刷新投递队列并提示成功。
     - `web/src/domains/room/RoomDialogsHost.vue`、`web/src/domains/room/RoomPage.vue`：新增轻量消息删除确认 `AppDialog`（标题含 `#{seq}`、说明仅移除 Conflua 记录与未完成投递而不撤回智能体会话、默认焦点在取消按钮、支持 loading 与内联 `.field-error`），并在切房间/切频道/频道归档时清理弹窗状态。
     - `web/src/services/roomApi.ts`、`web/src/stores/rooms.ts`：`RoomEvent["kind"]` 扩展 `"message_deleted"`，新增 `deleteRoomMessage(roomId, messageId, channelId)` 与 `roomsStore.removeMessages(roomId, messageIds, channelId)`。
     - `web/src/domains/room/roomEventUpdates.ts`、`web/src/domains/room/useRoomEventStream.ts`、`web/src/domains/room/useRoomDataSync.ts`、`web/src/domains/room/useRoomMessageSync.ts`：`queueChangedSince` 纳入 `"message_deleted"`；`loadRoomEventUpdates` 提取 `deletedMessageIds` 并剔除冗余 `fetchRoomMessageUpdates` 查询；收到 `"message_deleted"` 事件原地移除消息并联动停止朗读、清除草稿引用回复、关闭对应详情、推进队列游标；`refreshDetailMessage` 遇到 404 自动关闭失效详情。
     - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：补充 `details.manageMessage`、`details.deleteMessageTitle`、`details.deleteMessagePrompt`、`notice.messageDeleted` 双语词条。
  3. **前端单元测试**：
     - 新增：`web/tests/domains/room/MessageTimeline.test.ts`、`web/tests/domains/room/useMessageDelete.test.ts`、`web/tests/domains/room/useRoomEventStream.test.ts`。
     - 更新：`web/tests/domains/room/MessageDetails.test.ts`、`web/tests/domains/room/roomEventUpdates.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/i18n.test.ts`。
- 版本和证据：
  - 工作区：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `2ca823e`，工作区未提交变更严格隔离在 `web/` 与本任务文档）。
  - 修改文件 18 个 + 新增文件 4 个（均在 `web/` 下）：`git diff --check -- web` 退出码 `0`。
- 检查和验收（在 `web/` 下顺序执行，全部通过且零警告）：
  - `corepack.cmd pnpm run typecheck`：通过（exit 0）
  - `corepack.cmd pnpm run lint`：通过（exit 0）
  - `corepack.cmd pnpm run format`：通过（All matched files use Prettier code style!）
  - `corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color`：通过（123 test files / 894 tests passed，无 Vue/Vitest 警告）
  - `corepack.cmd pnpm run build`：通过（3236 modules transformed，10.45s）
- 风险与未完成项：
  - 本任务仅在前端侧基于总计划 `r1` 锁定契约完成实现与单测，真实联调（前端删除弹窗对接后端 `DELETE /api/channel/{channel_id}/message/{message_id}` 与 `"message_deleted"` SSE/轮询广播）需在 `T01` 验收合入后由主责 `T04` 统一验证。
  - Vitest 运行环境为 `node`（SSR 编译模式），`MessageTimeline.test.ts` 通过 SSR 渲染配合 `speechPlayback` 状态切换验证显隐、`.is-speaking`/`.is-active` 与 `volume`/`stop` 图标联动；生产浏览器端点击绑定已由 `vue-tsc` 与 `vite build` 校验。
