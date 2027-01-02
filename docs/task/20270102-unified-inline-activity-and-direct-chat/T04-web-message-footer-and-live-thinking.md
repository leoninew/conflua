# Task / 子任务：T04-web-message-footer-and-live-thinking

最后修改时间: 2027-01-02 21:22:30

## Parent plan / 上级计划

- 总意图：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../../intent/20270102-unified-inline-activity-and-direct-chat.md)（`A02`、`A03`、`A04`）
- 总计划：[docs/plan/20270102-unified-inline-activity-and-direct-chat.md](../../plan/20270102-unified-inline-activity-and-direct-chat.md)（§4）
- 频道任务：`0SQG0QYHR05AB` `T10`（负责人：`前端开发`）

## Scope and writable files / 范围与可写文件

- **仓库与基线**：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `4674b7a6` + 已完成的 `T6` 清理）
- **可写文件范围**：仅限本任务相关的 `web/src/domains/room/*`、`web/src/domains/direct/*`、`web/src/i18n/{zh-CN,en}.ts`、`web/tests/**` 及本文档 `Delivery and evidence` 小节。
- **绝对红线**：
  1. **严禁触碰、回滚或格式化他频道正在修改的 `web/src/components/AppMenu.vue` 与 `web/src/styles/overlays.css`**！如需 Prettier 格式化，**仅可对本任务显式修改的文件执行 `corepack pnpm exec prettier --write <explicit files>`**，严禁执行全局 `format:write` 或 `lint:fix` 波及他人文件！
  2. `后端开发` 正并行修改 `crates/**`；严禁触碰 `crates/**` 与运行中的 `dist\conflua\*` 进程；
  3. 严格遵守 `CONTRIBUTING.md`（Vue SFC 顺序 `<template>` → `<script setup>` → `<style>`；所有 `if`/`for`/`while` 单语句块必须加 `{}` 且块内另起一行；新增测试仅写正向业务场景）；
  4. **切勿执行 `git commit`**。

## Requirements and constraints / 实施要求与约束

1. **落库消息卡片右下角非浮动底部栏重组（`MessageRow.vue`、`MessageStepsPill.vue`、`room-conversation.css`）**：
   - **删除正文上方的步骤横幅（红框区域）**：
     - 从 `MessageRow.vue` 正文 `.message-content-shell` 上方移除 `<MessageStepsPill>`；
     - 在落库模式（`footer` / 非 `streaming` 模式）下，绝不再渲染最新工具图标与随机工具名（例如原截图红框里的 `[wrench] Run update_steps`）。
   - **在 `.message-content-shell` 下方建立正常文档流 `.message-footer`（零浮动定位）**：
     - 仅当 `hasSteps || showCollapseToggle` 时渲染 `.message-footer`；
     - 在 `room-conversation.css` 中移除 `.message-collapse-toggle` 的 `position: absolute; right: 0; bottom: 0; z-index: 1; backdrop-filter: blur(4px);` 浮动定位（保留 `.message-content-shell.is-collapsed .message-content` 的 `max-height: 360px` 与渐隐 `mask-image`），将其改造为正常文档流右下角工具栏成员；
     - `.message-footer-bar`（`display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; margin-top: 8px;`）统一将以下最多 3 个控件清爽合理地组织在右下角（字号统一 `var(--font-size-caption)`，视觉轻盈克制、层次清晰、不拥挤、不遮挡正文最后一行）：
       1. 步骤摘要触发按钮（仅 `hasSteps` 时显示，`data-testid="direct-steps-toggle"`，`aria-expanded`）：展示 `已执行 N 个步骤` / `N steps executed` + 可选 `· Xs` 总耗时 + `chevron` / `chevron-down` 图标；
       2. 查看活动按钮（仅 `hasSteps && canOpenStepsActivity` 时显示，`data-testid="message-steps-open-activity"`，**`directMode` 下绝不渲染**）：轻量化主色链接/按钮 `t("direct.openActivity")`；
       3. 折叠/展开消息按钮（仅 `showCollapseToggle` 时显示，`.message-collapse-toggle`）：`t(isCollapsed ? "timeline.expandMessage" : "timeline.collapseMessage")`，位于右下角最右侧。
     - **步骤展开列表（正常文档流）**：点击步骤摘要按钮后，在 `.message-footer` 内部、`.message-footer-bar` 正下方展开步骤列表（保留 `data-testid="message-steps-pill"` 与 `data-testid="direct-steps-list"` 及完整步骤图标、分类、标题、`renderConfluaMcpSummary`、耗时、状态、`detail`、`error`、`planEntries` 渲染），展开/折叠过程不影响上方消息正文，无任何浮动层叠。
   - **移动端与窄屏适配**：`.message-footer-bar` 开启 `flex-wrap: wrap`，在窄屏下自然折行居右对齐不溢出。
2. **系统直聊流式思考过程 UI/UX 完善（`DirectStreamingRow.vue`、`MessageStepsPill.vue`、`zh-CN.ts`、`en.ts`）**：
   - **首字/首步到达前的思考中提示**：
     - 在 `zh-CN.ts` / `en.ts` 的 `direct` 命名空间补充 `thinking: "正在思考…"` / `thinking: "Thinking…"`（若已有对应键则直接复用，避免重复定义）；
     - 在 `DirectStreamingRow.vue` 中，当 `activeTurn.steps.length === 0 && !renderedHtml` 时，在内容区域渲染柔和的 `<div class="direct-streaming-thinking" data-testid="direct-streaming-thinking"><AppSpinner /> <span>{{ t("direct.thinking") }}</span></div>`，告别纯白卡片。
   - **思考与执行步骤实时可见 + 正文开始后自动收起**：
     - 在 `DirectStreamingRow.vue` 保留流式态 `<MessageStepsPill>`（`streaming` 模式，展示当前运行步状态与步数；无 `open-activity` 按钮）；
     - 增加 `userToggledSteps` 状态（切换 `activeTurn?.turnId` 时重置为 `false`）：
       - 当 `activeTurn.steps.length > 0 && !activeTurn.content.trim()` 且 `!userToggledSteps` 时，自动将 `stepsExpanded` 置为 `true`（实时展开让用户看到思考文字与正在运行的工具步骤，包括 `initial` / SSR 渲染阶段即可感知！）；
       - 当 `Boolean(activeTurn.content.trim())` 且 `!userToggledSteps` 时，自动将 `stepsExpanded` 收敛为 `false`（让正式回答成为视觉焦点，用户仍可随时点击手动展开）；
       - 一旦用户主动点击 `direct-steps-toggle`（监听 `@update:expanded`），置 `userToggledSteps = true` 尊重用户选择；
     - 优化 `MessageStepsPill.vue` 展开态下推理步骤（`step.kind === "reasoning"`）的展示质感（简洁易读、限高可滚动、避免过重代码块噪感）。
3. **测试同步与新增正向单测**：
   - 更新 `web/tests/domains/room/MessageStepsPill.test.ts`：验证落库 `MessageRow` 不再在正文上方渲染顶部步骤横幅（不渲染随机最新工具标题于收起态）、`.message-footer` 右下角统一组织步骤触发器 + `View activity`（`directMode` 隐藏）+ 非浮动 `.message-collapse-toggle`（同时存在步骤与折叠消息按钮时验证两者同处 `.message-footer` 且不位于 `.message-content-shell` 内）；
   - 更新 `web/tests/domains/direct/DirectStreamingRow.test.ts`：覆盖 ① 首字/首步前展示 `direct-streaming-thinking`（「正在思考…」）；② 仅有思考/工具步且正文为空时默认自动展开展示思考详情；③ 正文开始输出后默认收敛为折叠态且支持手动展开；④ 依然无 `direct-open-activity` / `message-steps-open-activity`。

## Checks / 必跑检查

切入 `D:\SourceCodes\mywork\conflua\web` 以 `corepack pnpm` 执行：
- `corepack pnpm run typecheck`
- `corepack pnpm run lint`
- `corepack pnpm run format`
- `corepack pnpm run test`
- `corepack pnpm run build`
- `git diff --check -- <本任务显式文件路径>`，并核对 `git status --short` 确认 `AppMenu.vue` 与 `overlays.css` 未被触碰。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `4674b7a6` + `T6` 清理；未执行 `git commit`，未触碰 `AppMenu.vue`、`overlays.css`、`crates/**` 及运行中的 `dist\conflua\*` 进程）。
- **实际改动文件（仅限本任务 8 个前端文件与本文档）**：
  - `web/src/domains/room/room-conversation.css`：彻底移除 `.message-collapse-toggle` 的 `position: absolute; right: 0; bottom: 0; z-index: 1; backdrop-filter: blur(4px);` 浮动定位（保留 `.message-content-shell.is-collapsed .message-content` 的 `max-height: 360px` 与渐隐 `mask-image`）；新增正常文档流 `.message-footer` 与右对齐可换行 `.message-footer-bar`（`display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px;`）。
  - `web/src/domains/room/MessageStepsPill.vue`：区分 `streaming`（`.is-streaming`）与落库底部栏（`.is-footer`）两种模式；落库态触发器仅渲染 `已执行 N 个步骤` / `N steps executed` + 可选 `· Xs` + 展开箭头（不再显示最新工具图标与随机工具名），支持 `#footer-end` 插槽在 `.message-footer-bar` 最右侧承接 `.message-collapse-toggle`，展开态 `data-testid="direct-steps-list"` 以正常文档流落于底部栏正下方（含 `@click.stop` 避免误触消息选中）；针对 `step.kind === "reasoning"` 改用柔和可读的 `.message-step-reasoning`（`data-step-kind="reasoning"`，限高可滚动）替代过重 `<pre>` 代码块。
  - `web/src/domains/room/MessageRow.vue`：移除 `.message-content-shell` 上方的步骤横幅，在正文下方新增按 `hasSteps || showCollapseToggle` 条件渲染的非浮动 `.message-footer`（`data-testid="message-footer"`），于 `.message-footer-bar` 右下角统一组织步骤触发器、常规频道托管 Agent 专属「查看活动」（`directMode` 绝不渲染）与 `.message-collapse-toggle`。
  - `web/src/domains/direct/DirectStreamingRow.vue`：当 `activeTurn.steps.length === 0 && !renderedHtml` 时渲染柔和的 `data-testid="direct-streaming-thinking"`（`<AppSpinner />` + `t("direct.thinking")`）；新增 `userToggledSteps` 与自动展开/收敛逻辑（切 `turnId` 重置）：`steps.length > 0 && !content.trim()` 时自动展开实时思考/步骤预览（含 SSR/初始渲染），正文开始输出后自动收敛为单行折叠条，用户手动切换后锁定偏好。
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：新增 `direct.thinking`（`"正在思考…"` / `"Thinking…"`）。
  - `web/tests/domains/room/MessageStepsPill.test.ts`、`web/tests/domains/direct/DirectStreamingRow.test.ts`：同步更新并补充正向单测，覆盖非浮动 `.message-footer` 布局顺序与收起态不渲染最新工具名、`directMode` 不渲染「查看活动」、无步骤长消息底部折叠栏、首字前「正在思考…」双语占位、思考态自动展开与正文开始自动收敛及手动锁定/切 turn 重置。
- **实测检查命令与结果（于 `D:\SourceCodes\mywork\conflua\web` 下以 `corepack pnpm` / `pnpm@10.34.9` 执行）**：
  - `corepack pnpm exec prettier --write src/domains/room/room-conversation.css src/domains/room/MessageStepsPill.vue src/domains/room/MessageRow.vue src/domains/direct/DirectStreamingRow.vue src/i18n/zh-CN.ts src/i18n/en.ts tests/domains/room/MessageStepsPill.test.ts tests/domains/direct/DirectStreamingRow.test.ts`：通过（仅格式化显式指定的本任务文件，exit 0）；
  - `corepack pnpm run typecheck`：通过（exit 0）；
  - `corepack pnpm run lint`：通过（exit 0）；
  - `corepack pnpm run format`：通过（`All matched files use Prettier code style!`，exit 0）；
  - `corepack pnpm run test`：通过（`Test Files 248 passed (248)`、`Tests 1668 passed (1668)`，`Duration 12.27s`，exit 0）；
  - `corepack pnpm run build`：通过（`✓ built in 33.29s`，exit 0；仅既有 `> 500 kB` chunk size 提示）；
  - `git diff --check -- web/src/domains/room/room-conversation.css web/src/domains/room/MessageStepsPill.vue web/src/domains/room/MessageRow.vue web/src/domains/direct/DirectStreamingRow.vue web/src/i18n/zh-CN.ts web/src/i18n/en.ts web/tests/domains/room/MessageStepsPill.test.ts web/tests/domains/direct/DirectStreamingRow.test.ts`：exit 0；`git status --short` 确认 `AppMenu.vue` / `overlays.css` 未被本任务触碰。
- **风险与未验证项**：未执行浏览器真机联调（待 `T03` 后端 `turnId` 改造合入并重编重启后在 `T11` / 实机统一验收）。
