# Task / 子任务 T03：direct-room-ui-trim-i18n-and-tests

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
