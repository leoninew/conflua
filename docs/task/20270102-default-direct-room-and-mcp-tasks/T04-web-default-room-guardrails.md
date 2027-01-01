# Task / 子任务 T04：web-default-room-guardrails

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`、`docs/plan/20270102-default-direct-room-and-mcp-tasks.md`（Rev 1，对应频道任务 `T29`，父任务 `T1`）
- **交付目标与验收**：在 Web 前端识别 `roomKind === "direct"` 内置默认直聊项目，实现三端项目列表固定置顶、名称本地化（「对话 / Chats」）与对话图标、隐藏删除与折叠菜单、编辑弹窗锁定目录只读及新建频道隐藏 Worktree 选项，满足验收 `A05`。
- **可写范围与前置依赖**：
  - 前置依赖：`T02`（频道 `T24`）；与 `T03`（CLI/MCP/Skill）完全隔离可并行
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/{RoomSwitcher,RoomOverviewDialog,RoomOverviewItem,MobileRoomPicker,RoomSetupDialog}.vue`
    - `web/src/domains/room/{projectDisplay,roomTabCollapse}.ts`
    - `web/src/domains/channel/ChannelCreateDialog.vue`
    - `web/src/i18n/**`
    - `web/tests/**`
- **实施步骤与检查入口**：
  1. 在 `web/src/services/roomApi.ts` 为 `Room` 增加可选 `roomKind?: "project" | "direct"`（缺省按 `"project"` 兼容旧版远端主机）。
  2. 在 `web/src/domains/room/projectDisplay.ts` 与 `roomTabCollapse.ts` 集中实现 `isDirectRoom(room)`、`displayRoomName(room, t)` 及置顶/不可折叠策略（排除内置直聊项目于折叠集合和普通拖拽排序之外）。
  3. 更新桌面项目栏（`RoomSwitcher.vue`）、项目总览弹窗（`RoomOverviewDialog.vue` / `RoomOverviewItem.vue`）与移动端选择器（`MobileRoomPicker.vue`）：固定首位显示本地化名称与对话图标，隐藏「删除」与「折叠」菜单项，兼容搜索过滤。
  4. 更新编辑项目弹窗（`RoomSetupDialog.vue`）锁定直聊项目 `workspacePath` 只读不可改；更新 `ChannelCreateDialog.vue` 在直聊项目下隐藏 Git Worktree 选项。
  5. 补齐 `zh-CN` / `en` 双语文案（`对话` / `Chats`、`system_room_protected`、`worktree_not_supported` 等错误文案）与 Vitest 单测。
  6. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run test && pnpm --dir web run build`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
