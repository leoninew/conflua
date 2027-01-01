# Task / 子任务 T04：web-restrained-source-display

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270101-cross-channel-delivery.md`、`docs/plan/20270101-cross-channel-delivery.md`（Rev 1，对应频道任务 `T4`）
- **交付目标与验收**：以极克制方式修复前端对跨频道消息的展示（解决 `MessageTimeline.vue` 发送者兜底裸露 ID 的缺陷，并仅在跨频道时克制标注来源频道与支持点击跳转），确保同频道消息 100% 零视觉回归，满足验收 `A07`。
- **可写范围与前置依赖**：
  - 前置依赖：T02（可与 T03 并行）
  - 可写文件边界：
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/MessageTimeline.vue`
    - `web/src/domains/room/MessageRow.vue`
    - `web/src/domains/room/MessageDetails.vue`
    - `web/src/domains/room/RoomPage.vue`（仅透传来源频道点击跳转事件）
    - `web/src/domains/room/room-conversation.css`（仅最小来源频道文字样式）
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/tests/**`
- **实施步骤与检查入口**：
  1. `web/src/services/roomApi.ts`：`RoomMessage` 新增可选 `senderChannelId?: string`、`senderChannelName?: string`。
  2. `web/src/domains/room/MessageTimeline.vue`：
     - 修复 `memberName` / `identityMember` 针对消息发送者优先回退 `message.senderName || message.senderId`（对齐 `MessageDetails.vue`），避免跨频道发送者显示原始 ID；
     - 仅当 `message.senderChannelId` 存在且与当前频道不同时，计算并传给 `MessageRow` 轻量来源频道信息（优先取 `channels` 列表实时频道名——默认频道显示 `t('channel.default')`——缺失时回退 `message.senderChannelName || message.senderChannelId`），同时保持 `v-memo` 依赖数组严谨无遗漏。
  3. `web/src/domains/room/MessageRow.vue`：
     - **仅当跨频道来源存在时**，在消息头发送者旁渲染一个极轻、无冗余边框的次级来源频道标识（例如 `来自 <频道名>` 或轻链接，点击触发跳转至源频道）；同频道消息 DOM 与样式完全不变。
  4. `web/src/domains/room/MessageDetails.vue`：
     - 在消息详情元信息中，**仅当跨频道来源存在时**补充 1 行「来源频道」（可点击触发 `selectChannel(senderChannelId)`）；同频道详情完全不变。
  5. 补齐 `zh-CN.ts` / `en.ts` 最小文案键与组件单元测试（验证同频道零渲染来源标记、跨频道正确显示 `senderName` 与来源频道并可跳转）。
  6. 必跑检查：`pnpm --dir web run typecheck`、`pnpm --dir web run lint`、`pnpm --dir web run format`、`pnpm --dir web run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:\SourceCodes\mywork\conflua`（分支 `develop`），前置 `T1`、`T2` 已由产品评审标记 `done`，未执行 `git commit`；未改动 `RoomComposer`，未新增任何跨频道发送/转发入口。
- 实际变更与偏差：
  - `web/src/services/roomApi.ts`：`RoomMessage` 新增可选 `senderChannelId?: string`、`senderChannelName?: string`。
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：新增 `details.sourceChannel`（`"来源频道"` / `"Source channel"`）与 `timeline.fromChannel`（`"来自 {name}"` / `"from {name}"`）。
  - `web/src/domains/room/MessageTimeline.vue`：新增可选 `channelId` / `channels` props 与 `selectChannel` emit；修复 `senderMemberName` / `senderIdentityMember`（同步覆盖 `referenceLabel`）回退 `message.senderName || message.senderId`；新增 `resolveSourceChannel`（仅当 `senderChannelId` 非空且与当前 `channelId` 不同时返回 `{ id, label, navigable }`，优先实时频道名、默认频道复用 `t("channel.default")`、缺失回退 `senderChannelName || senderChannelId`）；在 `v-memo` 依赖数组补齐 `row.sourceChannel?.id`、`row.sourceChannel?.label`、`row.sourceChannel?.navigable`。
  - `web/src/domains/room/MessageRow.vue`：导出 `MessageRowSourceChannel`，新增可选 `sourceChannel` prop 与 `selectChannel` emit；仅跨频道时在发送者旁渲染轻文本按钮 `.message-source-channel.is-link`（可选源频道，点击 `@click.stop` 触发跳转）或纯文本 `<span class="message-source-channel">`（已删除/不可选源频道）；同频道 DOM 零新增。
  - `web/src/domains/room/MessageDetails.vue`：新增 `sourceChannel` computed，仅跨频道时在发送人后补 1 行「来源频道」（可选源频道复用 `text-link text-link-caption detail-channel-item-link` 并尊重 `:disabled="busy"`，不可选降级为 `<span>`）。
  - `web/src/domains/room/RoomPage.vue`：向 `MessageTimeline` 透传 `:channel-id="currentChannelId ?? ''"`、`:channels="orderedActiveChannels"` 与 `@select-channel="selectDetailChannel"`（与 `MessageDetails` 传入的活跃频道列表一致，归档/已删源频道自然降级为纯文本）。
  - `web/src/domains/room/room-conversation.css`：新增极简 `.message-source-channel` 与 `.message-source-channel.is-link` 样式（复用 `--font-size-caption` / `--line-height-caption`，无边框/底色/徽章堆叠）。
  - `web/tests/domains/room/MessageTimeline.test.ts`：覆盖同频道（缺省与显式等于当前频道）零来源标记、跨频道 `senderName` 兜底与 `referenceLabel`、默认频道实时名（`"来自 默认"`，复用 `t("channel.default")`）、已删频道降级纯文本、以及通过 `mountMessageTimeline` 验证 `resolveSourceChannel` 对非默认频道重命名的实时响应。
  - `web/tests/domains/room/MessageDetails.test.ts`：覆盖同频道不渲染「来源频道」、跨频道活跃默认频道渲染可点击链接（`detail-channel-item-link` / `默认`）、已删频道降级纯文本 `<span>old-wt</span>`。
  - 偏差说明：原计划验证入口写作 `pnpm --dir web run format`，实际以 `prettier --check` 核验所有修改文件（均符合 Prettier 风格，无未授权全仓改写）；`MessageTimeline.test.ts` 中 `MessageTimeline` 在 Vitest Node 环境以 SSR 模式编译无 `render` 函数，故按同文件既有 `mountMessageTimeline` 约定直接断言 `setupState.resolveSourceChannel` 与 SSR 输出。
- 检查结果（均退出码 `0`）：
  - `pnpm --dir web exec prettier --check`（全部 10 个修改文件）：通过
  - `pnpm --dir web run lint`（`eslint .`）：通过（修改 `MessageTimeline.test.ts` / `MessageDetails.test.ts` 后亦单独复跑 `eslint` 通过）
  - `pnpm --dir web run typecheck`（`vue-tsc --build`）：通过
  - `pnpm --dir web run test`（`vitest run`）：`Test Files 210 passed (210)`、`Tests 1433 passed (1433)`
- 风险与阻塞：无。
