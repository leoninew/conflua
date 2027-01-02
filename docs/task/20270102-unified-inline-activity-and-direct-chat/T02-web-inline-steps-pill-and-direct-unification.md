# Task / 子任务 T02：web-inline-steps-pill-and-direct-unification

最后修改时间: 2027-01-02 20:18:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../../intent/20270102-unified-inline-activity-and-direct-chat.md)
  - 计划：[docs/plan/20270102-unified-inline-activity-and-direct-chat.md](../../plan/20270102-unified-inline-activity-and-direct-chat.md)（对应频道任务 `T30`）
- **交付目标与验收**：统一流式与落库消息卡片样式及共享内联过程胶囊 `MessageStepsPill.vue`，彻底移除系统直聊模式的右侧双抽屉（活动抽屉 + 右侧详情栏），并在常规项目频道落地同款消息内联过程胶囊与底部忙碌成员实时脉搏条 `ChannelBusyActivityBar.vue`，满足 `A02`、`A03` 与 `A04`（Web 部分）。
- **可写范围与红线**：
  - 可写范围：仅限 `D:\SourceCodes\mywork\conflua\web/**` 及本任务文档 `Delivery and evidence` 小节。
  - **红线**：**严禁触碰 `crates/**`（`后端开发` 正并行开发）、严禁停止或覆盖 `dist\conflua\*` 在线进程、严格遵守 `CONTRIBUTING.md`（Vue SFC 按 `<template>` → `<script setup>` → `<style>` 排列；所有 `if` / `for` / `while` 即使只有单条语句也必须带 `{}` 且块内另起一行；新增测试只写正向业务场景）、切勿执行 `git commit`**。
- **实施步骤**：
  1. **前端类型扩展（`web/src/services/roomApi.ts`）**：
     - 在 `DirectMessageMeta` 中新增可选字段 `durationMs?: number | null` 与 `steps?: DirectStepSummary[]`（复用 `directChatApi.ts` 的 `DirectStepSummary`，注意避免循环依赖，可将 `DirectStepKind` / `DirectStepStatus` / `DirectStepSummary` 放在基础类型或从 `directChatApi.ts` 单向导入）。
  2. **共享内联过程胶囊组件（`web/src/domains/room/MessageStepsPill.vue`）**：
     - 接收 `steps: readonly DirectStepSummary[]`、`streaming?: boolean`、`durationMs?: number | null`、`canOpenFullActivity?: boolean`（默认 `false`），事件 `openActivity: []`；
     - 保留测试友好的 `data-testid="direct-steps-toggle"` 与展开列表 `data-testid="direct-steps-list"`（或同时提供语义类名），头部展示当前运行步或已完成步骤摘要、`已执行 N 个步骤`（`direct.stepsSummary`）及可选格式化总耗时（如 `· 1.2s`）；
     - 仅当 `canOpenFullActivity === true`（常规项目频道且作者托管会话可打开活动）时渲染「查看活动」按钮（`openActivity`）；**`directMode`（含全屏直聊与 `GlobalAssistantDrawer`）下绝不渲染「查看活动」按钮**；
     - 展开态清晰渲染每步图标、类别（`direct.stepKinds.*`）、标题（支持 `renderConfluaMcpSummary`）、耗时、状态图标、`detail` / `error` 与 `planEntries`。
  3. **系统直聊卡片视觉统一与彻底去右抽屉**：
     - `DirectStreamingRow.vue`：移除 `.direct-streaming-row { border-left: 2px solid ... }`，使其 `.message-main` 与落库 `MessageRow` 视觉边框/底色/间距完全一致（消除生成结束落库瞬间的跳变）；内部步骤盒替换为 `<MessageStepsPill :steps="activeTurn.steps" streaming />`，移除 `direct-open-activity` 按钮（保留 `defineExpose({ stepsExpanded })` 或联动 `v-model:expanded="stepsExpanded"` 以兼容组件控制与测试）；
     - `MessageRow.vue` & `MessageTimeline.vue`：当 `message.directMeta?.steps?.length` 大于 `0` 时，在 `.message-content-shell` 上方内联渲染 `<MessageStepsPill>`（默认折叠单行）；在非 `directMode` 且 `authorActionMember` 支持 `canOpenMemberActivity`（非 external）时设置 `:can-open-full-activity="true"`，点击触发 `emit('openActivity', authorActionMember)`；注意将 `row.message.directMeta`（或 `steps?.length`）纳入 `MessageTimeline.vue` 的 `v-memo` 依赖数组；
     - **移除直聊右侧活动抽屉与右侧详情分栏**：
       - `MemberActionMenuButton.vue` 与 `web/src/domains/room/messageContextMenu.ts`：当 `directMode === true` 时，不再包含 `"activity"`（`terminal.open`）动作（仅在 `showFilterMessages` / `showDirectFilterAction` 为 `true` 时保留 `filterMessages`；若 `directMode && !showFilterMessages`，`interactiveMember` 为 `undefined`，作者名称呈纯静态展示不弹空菜单）；
       - `DirectChatStage.vue`：默认 `effectiveShowDetailsAction` 改为 `props.showDetailsAction ?? false`；
       - `RoomConversationHeader.vue`：`showDetailsToggle` 在 `props.directMode` 为 `true` 时返回 `false`；
       - `RoomWorkbench.vue` & `RoomPage.vue`：`RoomWorkbench` 支持 `hideDetails?: boolean`（与 `filesMode` 类似隐藏右侧 `SplitterResizeHandle`、`room-details-panel` 与紧凑屏 `room-details-drawer`）；`RoomPage.vue` 在 `isDirectCurrentRoom` 为 `true` 时传 `:hide-details="isDirectCurrentRoom"`、在 `useRoomWorkbenchShortcuts` 禁用直聊下的 `toggleDetails` 快捷键，并在 `watch(isDirectCurrentRoom, (isDirect) => { if (isDirect) { memberActivityStore.close(); drawerOpen.value = false; } }, { immediate: true })` 自动关闭残留右侧抽屉。
  4. **常规项目频道底部忙碌成员实时脉搏条（`web/src/domains/room/ChannelBusyActivityBar.vue` + `RoomPage.vue`）**：
     - 在常规项目频道（`!isDirectCurrentRoom`）的 `<MessageTimeline>` 传入 `:has-after-messages="busyChannelAgents.length > 0"` 并在 `#after-messages` 插槽渲染 `<ChannelBusyActivityBar :members="busyChannelAgents" :sessions="snapshot?.sessions ?? []" @open-activity="openMemberActivity" />`；
     - 展示当前频道所有 `member.kind === "agent" && !member.deletedAt && member.presence === "busy"` 成员的紧凑脉冲状态条（含脉冲圆点、运行时/成员标识、实时 `member.activity` 摘要；非 external 托管会话点击可直接打开该成员的 `MemberActivityDrawer`）。
  5. **中英双语、测试更新与门禁核验**：
     - 在 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补齐所需文案；
     - 同步更新既有单测（如 `web/tests/domains/direct/DirectStreamingRow.test.ts` 中移除对 `direct-open-activity` 的旧断言、`web/tests/domains/room/directRoomUiTrim.test.ts` 中更新 `directMode` 下隐藏 `details-toggle` 与不显示 `terminal.open` 的正向断言），并新增覆盖：① 落库消息 `MessageRow` 在直聊与常规频道下内联渲染与展开 `MessageStepsPill`；② 常规频道 `ChannelBusyActivityBar` 渲染忙碌成员并触发 `openActivity`；
     - 依次实跑 `corepack pnpm --dir web run lint:fix`、`corepack pnpm --dir web run format:write`、`corepack pnpm --dir web run typecheck`、`corepack pnpm --dir web run lint`、`corepack pnpm --dir web run format`、`corepack pnpm --dir web run test`、`corepack pnpm --dir web run build` 全绿。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `38f80c27`；未执行 `git commit`，未触碰 `crates/**`，未停止或覆盖在线 `dist\conflua\*` 进程）。
- **实际改动文件（仅限 `web/**` 与本任务文档）**：
  - 契约与类型：
    - `web/src/services/roomApi.ts`：定义并导出 `DirectStepKind`、`DirectStepStatus`、`DirectStepSummary`，并在 `DirectMessageMeta` 新增 `durationMs?: number | null` 与 `steps?: DirectStepSummary[]`；
    - `web/src/services/directChatApi.ts`：改为从 `roomApi.ts` 单向导入并重导出上述类型，避免循环依赖。
  - 共享内联过程胶囊与频道实时忙碌脉搏条：
    - `web/src/domains/room/MessageStepsPill.vue`（新增）：同时服务流式态与落库消息态，保留 `data-testid="direct-steps-toggle"` 与 `data-testid="direct-steps-list"`，支持步骤数与总耗时摘要、按 `renderConfluaMcpSummary` 渲染标题、展开展示 `detail`/`error`/`planEntries` 与耗时，并仅在 `canOpenFullActivity === true`（非 `directMode` 且作者托管会话非 external 可打开活动）时渲染「查看完整活动」按钮；
    - `web/src/domains/room/ChannelBusyActivityBar.vue`（新增）：在常规项目频道展示 `presence === "busy"` Agent 成员的紧凑脉冲状态条，含运行时图标、成员名与实时 `member.activity`；仅托管会话可点击打开对应 `MemberActivityDrawer`。
  - 系统直聊卡片视觉统一与彻底移除右侧双抽屉：
    - `web/src/domains/direct/DirectStreamingRow.vue`：移除 `.direct-streaming-row { border-left: 2px solid ... }`，与落库 `MessageRow` `.message-main` 外观一致；步骤盒替换为 `<MessageStepsPill v-model:expanded="stepsExpanded" :steps="activeTurn.steps" streaming />`，移除 `direct-open-activity` 与 `openActivity` 事件；
    - `web/src/domains/room/MessageRow.vue` & `web/src/domains/room/MessageTimeline.vue`：当 `message.directMeta?.steps?.length` 非空时在正文上方内联渲染 `<MessageStepsPill>`，常规项目频道托管会话透传 `canOpenFullActivity=true`，并在 `v-memo` 中纳入 `row.message.directMeta`、`steps?.length`、`durationMs`；
    - `web/src/domains/room/MemberActionMenuButton.vue` & `web/src/domains/room/messageContextMenu.ts`：`directMode === true` 时剔除 `"activity"`（`terminal.open`），仅按开关保留 `filterMessages`（`directMode && !showFilterMessages` 时 `interactiveMember` 为 `undefined` 退化为静态展示）；
    - `web/src/domains/direct/DirectChatStage.vue`：移除对 `DirectStreamingRow` 已删除的 `@open-activity` 绑定，`effectiveShowDetailsAction` 默认改为 `props.showDetailsAction ?? false`；
    - `web/src/domains/room/RoomConversationHeader.vue`：`directMode === true` 时 `showDetailsToggle` 返回 `false`；
    - `web/src/domains/room/RoomWorkbench.vue` & `web/src/domains/room/useRoomWorkbenchShortcuts.ts` & `web/src/domains/room/RoomPage.vue`：`RoomWorkbench` 新增 `hideDetails?: boolean` 隐藏右侧 `SplitterResizeHandle`、`room-details-panel` 与紧凑屏详情抽屉并在禁用时忽略 `expandDetails`/`toggleDetails`；`useRoomWorkbenchShortcuts` 新增 `detailsEnabled?: () => boolean`；`RoomPage.vue` 在直聊项目传入 `:hide-details="isDirectCurrentRoom"`、`detailsEnabled: () => !isDirectCurrentRoom.value`、切入直聊时自动执行 `memberActivityStore.close(); drawerOpen.value = false;`，并在常规项目频道 `<MessageTimeline>` `#after-messages` 插槽挂载 `ChannelBusyActivityBar`。
  - 中英双语与测试：
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：新增 `timeline.busyActivityLabel` 与 `timeline.busyAgentOpenActivity`；
    - 更新 `web/tests/domains/direct/DirectStreamingRow.test.ts`、`web/tests/domains/direct/DirectChatStage.test.ts`、`web/tests/domains/room/directRoomUiTrim.test.ts`；
    - 新增 `web/tests/domains/room/MessageStepsPill.test.ts` 与 `web/tests/domains/room/ChannelBusyActivityBar.test.ts`。
- **实测门禁结果（于 `D:\SourceCodes\mywork\conflua\web` 下以 `corepack pnpm` 执行，`pnpm@10.34.9`）**：
  - 注：仓库根目录无 `package.json`，从根目录执行 `corepack pnpm --dir web` 会命中 corepack 默认 `v12.18.0` 并报 `ERR_PNPM_BAD_PM_VERSION`，切入 `web/` 目录后命中项目锁定的 `pnpm@10.34.9`；
  - `corepack pnpm run lint:fix`：通过（exit 0）；
  - `corepack pnpm run format:write`：通过（exit 0）；
  - `corepack pnpm run typecheck`：通过（exit 0）；
  - `corepack pnpm run lint`：通过（exit 0）；
  - `corepack pnpm run format`：通过（`All matched files use Prettier code style!`，exit 0）；
  - `corepack pnpm run test`：通过（`Test Files 249 passed (249)`、`Tests 1669 passed (1669)`，`Duration 11.12s`，exit 0）；
  - `corepack pnpm run build`：通过（`✓ built in 32.48s`，exit 0；仅存在既有的 `> 500 kB` chunk size 提示）；
  - `git diff --check -- web docs/task/20270102-unified-inline-activity-and-direct-chat/T02-web-inline-steps-pill-and-direct-unification.md`：exit 0。
- **未执行项**：未执行浏览器端到端联调（依赖 `T01` 后端落库 `directMeta.steps` / `durationMs` 及重编重启服务后的线上核验）。
