# Task / 子任务 T03：direct-room-ui-trim-i18n-and-tests

最后修改时间: 2027-01-02 01:48:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-workspace-ui.md`、`docs/plan/20270102-direct-chat-workspace-ui.md`（Rev 1，对应频道任务 `T31`，父任务 `T6`）
- **交付目标与验收**：在工作台主壳层按 `roomKind === "direct"` 精准裁剪 UI（隐藏桌面/移动端成员面板、任务 Tab 与右侧投递队列 Tab），挂载 `DirectChatStage`，简化消息卡片头，补齐中英双语与三端回归测试，满足验收 `A02`、`A05`、`A06`。
- **可写范围与前置依赖**：
  - 前置依赖：`T02`（频道 `T26`）
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/domains/room/{RoomPage,RoomConversationHeader,MessageDetails,MessageRow}.vue`
    - `web/src/domains/room/useRoomWorkbenchShortcuts.ts`
    - `web/src/domains/channel/ChannelBar.vue`
    - `web/src/i18n/**`
    - `web/tests/domains/room/**`
- **实施步骤与检查入口**：
  1. 在 `RoomPage.vue` 中基于 `isDirectRoom(currentRoom)`：
     - 桌面左侧栏隐藏 `MemberPanel`，移动端隐藏「成员」与「任务」Tab；
     - 保留频道（对话）列表（在 `ChannelBar.vue` 频道行轻展示当前对话所用 Agent 图标与快捷 `+ 新建对话` 文案）与「文件」页签（查看/编辑 `~/.conflua/chats/`）；
     - 聊天主区挂载 `DirectChatStage`，保留搜索栏、导出、频道/消息详情及打开完整活动抽屉能力。
  2. 在 `RoomConversationHeader.vue`、`MessageDetails.vue` 与 `useRoomWorkbenchShortcuts.ts` 中：直聊项目隐藏「任务」Tab、右侧「投递队列」Tab 与切任务快捷键；在 `MessageRow.vue` 中对直聊消息隐藏 `→ 接收者` 多人路由箭头，显示简洁发送方与模型标签。
  3. 在 `web/src/i18n/` 补全中英双语文案（直聊选择器、不可用/无 CLI 引导、流式状态、切 Agent 上下文提示、新建对话等），确保 `i18n.test.ts` 中英键完全对称。
  4. 补充 Vitest 单测验证直聊项目三端裁剪、普通代码项目 100% 零回归与快捷键禁用逻辑。
  5. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run format && pnpm --dir web run test && pnpm --dir web run build`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（基于 T01+T02 工作区，未执行 `git commit`，未改动 `crates/**` / `src/`）
- 实际变更与偏差：
  1. **WS 分流防污染 `afterEventId`**：`web/src/services/roomEvents.ts` 的 `subscribeRoomEvents` 新增可选第 6 参数 `onDirectEvent`，使用 `isDirectStreamEvent(parsed)` 拦截 `direct_stream_*` 帧并直接 `return`，绝不进入普通 `RoomEventPage` 队列或覆盖 `afterEventId`；`web/src/domains/room/useRoomEventStream.ts` 将分流事件转发至 `useDirectChatStore().applyStreamEvent(directEvent, current.messages)`（`delta` 按全量 `content`、`step` 按 `itemId`、`finished` 按 `settledTurnIds` 幂等，WS 与 SSE 同时到达零重复追加）。
  2. **三端精准裁剪（仅 `isDirectRoom(currentRoom)`）**：
     - `web/src/domains/room/RoomPage.vue`：桌面隐藏 `MemberPanel`，侧边栏 `+` 按钮适配「新建对话」文案；移动端隐藏 `members` 与 `tasks` Tab；主区隐藏 `tasks` Tab 与 `TaskDetails`，禁用 `queueEnabled`；`watch([isDirectCurrentRoom, mobile, activeMainTab, detailsTab])` 在停留在被隐藏 Tab 时自动回退至 `chat` / `details`。
     - `web/src/domains/channel/ChannelBar.vue`：新增可选 `directMode`，直聊模式下切换为「对话 / 新建对话 / 对话列表」文案，并读取 `useDirectChatStore().getState(channel.id)?.runtime` 展示对应运行时图标（缺省 `chat`）。
     - `web/src/domains/room/RoomConversationHeader.vue`：新增可选 `directMode`，隐藏 `tasks` Tab 与移动端 `members` Tab，移动端 `channels` Tab 改为「对话 / Chats」，直聊模式下清除任务快捷键提示。
     - `web/src/domains/room/useRoomWorkbenchShortcuts.ts`：新增可选 `tasksEnabled?: () => boolean`，直聊项目下禁用 `switch-tab-tasks` 快捷键。
     - `web/src/domains/room/MessageDetails.vue`：新增可选 `directMode`，隐藏「投递队列」Tab 与多人投递明细表 `dispatchRows`，`effectiveDetailsTab` 强制为 `"details"` 并在 `onTabKeydown` 守卫。
  3. **主区挂载 `DirectChatStage` 与消息头简化**：
     - `web/src/domains/room/RoomPage.vue` 在直聊主区挂载 `<DirectChatStage>`（传入同源 `timelineMessages`、`readonly`、`replyTo`、`members`、`availableSkills`，保留搜索栏、导出、连接横幅、归档提示横幅，并接线 `@open-activity`、`@open-message-details`、`@reply-message`、`@cancel-reply`、`@navigate-settings` 跳 `#settings-agents`）。
     - `web/src/domains/room/MessageRow.vue`：新增可选 `directMode`，隐藏 `→ 接收者` 多人路由箭头并展示 `directMeta.model` 标签；对 `messageKind === "system_notice"` 严格调用 `formatDirectSwitchNotice(message.directMeta, message.content, t)` 渲染轻分割条（不依赖 `senderName`）；使用非 scoped `<style>` 定义唯一前缀 `.message-direct-model` 与 `.direct-system-notice*`，保持现有 `MessageTimeline.test.ts` 对 `.message-source-channel` 的 DOM 契约零漂移。
  4. **冷启动核验**：T01 已在 `roomSelection.ts` 与 `useRoomDataSync.ts` 完成默认落地 `roomKind === "direct"`，结合 `RoomPage.vue` 的 `hasRoomContext` 流程，仅含内置直聊项目时直接进入默认对话频道并展示可用输入框，仅加载报错时保留重试态。
  5. **双语文案与错误码**：`web/src/i18n/{zh-CN,en}.ts` 对称新增 `direct.{chatsLabel,newChat,chatsNavigation}` 与 `errors.{direct_room_required,direct_turn_in_progress,direct_channel_publish_not_needed,direct_stream_unavailable,direct_member_missing,session_create_invalid}`。
  6. **测试**：`web/tests/services/roomEvents.test.ts` 新增 WS `direct_stream_*` 分流防污染 `afterEventId` 用例；新增 `web/tests/domains/room/directRoomUiTrim.test.ts` 覆盖 `RoomConversationHeader`、`MessageDetails`、`MessageRow`、`ChannelBar`、`useRoomWorkbenchShortcuts` 的直聊裁剪与普通项目零回归。
  7. 偏差说明：无。未添加普通项目右上角「管家/助手」入口或悬浮抽屉（留待意图 4）。
- 检查结果（`cd web && corepack pnpm ...`，`pnpm 10.34.9`）：
  - `corepack pnpm run typecheck`：通过（0 errors）
  - `corepack pnpm run lint`：通过（0 errors / 0 warnings）
  - `corepack pnpm run format`：通过（`All matched files use Prettier code style!`）
  - `corepack pnpm run test`：通过（`241 passed (241)`、`1583 passed (1583)`；`0` 条 `[Vue warn]`）
  - `corepack pnpm run build`：通过（`vue-tsc --build` + `vite build --mode release`，`✓ built in 30.11s`）
  - `git diff --check -- web/`：通过
- 风险与阻塞：无。
