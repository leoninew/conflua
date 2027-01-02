# Task / 子任务：T05-web-header-activity-chip-and-inline-drawer-reuse

最后修改时间: 2027-01-02 21:58:30

## Parent plan / 上级计划

- 总意图：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../../intent/20270102-unified-inline-activity-and-direct-chat.md)（`A02`–`A05`）
- 总计划：[docs/plan/20270102-unified-inline-activity-and-direct-chat.md](../../plan/20270102-unified-inline-activity-and-direct-chat.md)（§2）
- 频道任务：`0SQG0QYHR05AB` `T13`（负责人：`前端开发`）

## Scope and writable files / 范围与可写文件

- **仓库与基线**：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `ef7cbdd9`）
- **严格白名单（仅允许创建/修改/删除以下文件）**：
  - 新增：`web/src/domains/room/terminal/directStepsToActivityItems.ts`
  - 新增：`web/src/domains/room/terminal/InlineActivityPanel.vue`
  - 修改：`web/src/domains/room/MessageRow.vue`
  - 修改：`web/src/domains/direct/DirectStreamingRow.vue`
  - 修改：`web/src/domains/room/MemberActivityDrawer.vue`
  - 修改：`web/src/domains/room/room-conversation.css`
  - 修改：`web/src/domains/room/member-activity.css`
  - 删除：`web/src/domains/room/MessageStepsPill.vue`
  - 修改/替换单测：`web/tests/domains/room/MessageStepsPill.test.ts`（或删除并新建 `web/tests/domains/room/InlineActivityPanel.test.ts`）、`web/tests/domains/direct/DirectStreamingRow.test.ts`
  - 回填本文档 `Delivery and evidence` 小节
- **绝对红线（并发隔离！）**：
  1. **当前工作区有其他频道正在修改 `RoomPage.vue`、`zh-CN.ts`、`en.ts`、`AppMenu.vue`、`overlays.css`、`ChannelBar.vue` 等 19 个文件——严禁触碰、回滚或格式化上述任何文件！** 本任务复用现有 i18n 键（`direct.thinking`、`direct.stepsSummary`、`direct.stepsExpand`、`direct.stepsCollapse`、`direct.openActivity`、`terminal.activity.*`），无需改动 `zh-CN.ts` / `en.ts` / `RoomPage.vue`。
  2. 如需 Prettier 格式化，**仅可对白名单内显式文件执行 `corepack pnpm exec prettier --write <explicit files>`**，严禁运行全局 `format:write` 或 `lint:fix`！
  3. 严禁触碰 `crates/**` 与运行中的 `dist\conflua\*` 进程；严格遵守 `CONTRIBUTING.md`（Vue SFC 顺序 `<template>` → `<script setup>` → `<style>`；所有 `if`/`for`/`while` 单语句块必须带 `{}` 且块内另起一行；正向业务单测）；**切勿执行 `git commit`**。

## Requirements and constraints / 实施要求与约束

1. **纯映射工具 `web/src/domains/room/terminal/directStepsToActivityItems.ts`**：
   - 导出 `formatStepDuration(ms: number | null | undefined): string`（`<1000` 显示 `${Math.round(ms)}ms`，否则 `${(ms / 1000).toFixed(1)}s`，非法/负数/空值返回 `""`）；
   - 导出 `directStepsToActivityItems(steps: readonly DirectStepSummary[], turnId?: string | null): ActivityItem[]`：
     - `reasoning` → `ActivityReasoningItem`（`status: step.status === "running" ? "running" : "completed"`，`text: step.detail ?? ""`）；
     - `plan` → `ActivityPlanItem`（`entries: step.planEntries ?? []`）；
     - `command` / `file_change` / `mcp` / `tool` / `web_search` → `ActivityStepItem`（映射 `stepKind`、`title`、`status`、`output: step.detail ?? ""`、`error: step.error ?? undefined`、`durationMs: step.durationMs ?? undefined`、`exitCode: step.exitCode ?? undefined`、`confluaSummary: step.confluaSummary ?? undefined`、`files: []`、`progressLines: []`、`truncated: false`）；
   - 导出 `defaultInlineActivityItemExpanded(item: ActivityItem): boolean`：`item.kind === "reasoning"`、`item.kind === "plan"`，或 `item.kind === "step" && (item.status === "running" || item.status === "failed")` 时返回 `true`，其余默认 `false`。
2. **复用原右侧活动抽屉组件的内联面板 `web/src/domains/room/terminal/InlineActivityPanel.vue`**：
   - 引入 `../member-activity.css`，复用 `ActivityReasoningRow`、`ActivityStepRow`、`ActivityPlanCard`（**与原右侧 `MemberActivityDrawer` 的 `ActivityTurnBlock` 使用完全一致的组件与样式体系**）；
   - 容器标记 `class="inline-activity-panel"`、`data-testid="inline-activity-panel"`（并在内部列表保留 `data-testid="direct-steps-list"`），根元素加 `@click.stop` 防止误触发外层消息选中；
   - 维护本地 per-item 展开覆盖 `Map<string, boolean>`（切换 `turnId` 重置），支持单条切换展开/收起；
   - 在 `web/src/domains/room/member-activity.css` 补充 `.inline-activity-panel` 轻量样式（贴合消息气泡的圆角、柔和边框与背景、`margin: 6px 0 8px`、`.activity-row-trigger:focus-visible` 兼容 `.inline-activity-panel`）。
3. **落库消息气泡 `web/src/domains/room/MessageRow.vue` & `room-conversation.css`**：
   - **气泡左上角 `.message-heading-main` 大模型名称右侧添加「思考步数耗时信息」芯片（`class="message-activity-chip"`）**：
     - **`directMode === true`（系统项目）**：放置于 `· {{ message.directMeta.model }}` 紧右侧；当 `hasSteps` 为 `true` 时渲染 `<button type="button" class="message-activity-chip" data-testid="direct-steps-toggle" :aria-expanded="activityExpanded" :aria-label="t(activityExpanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')" @click.stop="activityExpanded = !activityExpanded">`，显示 `<AppIcon name="brain" />` + `t("direct.stepsSummary", { count: messageSteps.length })` + 可选 `· {{ formattedDuration }}` + `<AppIcon :name="activityExpanded ? 'chevron-down' : 'chevron'" />`；
     - **`!directMode`（非系统项目）**：放置于作者 `<MemberActionMenuButton>` 紧右侧（在 `sourceChannel` 与 `→ @recipients` 之前，紧挨大模型名称右侧）：
       - 当 `hasSteps && canOpenStepsActivity` 时渲染 `<button type="button" class="message-activity-chip is-drawer-trigger" data-testid="message-steps-open-activity" :title="t('direct.openActivity')" @click.stop="handleOpenAuthorActivity">`，显示 `<AppIcon name="brain" />` + `t("direct.stepsSummary", { count: messageSteps.length })` + 可选 `· {{ formattedDuration }}`；**点击直接打开右侧 `MemberActivityDrawer`（与成员右键查看活动完全一致）**；
       - 当 `hasSteps && !canOpenStepsActivity` 时渲染静态 `<span class="message-activity-chip is-static" data-testid="message-activity-summary">`，只展示步数与耗时；
   - **气泡内活动区**：仅当 `directMode && hasSteps && activityExpanded` 时，在 `.message-heading` 与 `.message-content-shell` 之间渲染 `<InlineActivityPanel :steps="messageSteps" :turn-id="message.directMeta?.turnId" />`（**非系统项目绝不渲染 `InlineActivityPanel`**）；
   - **底部 `.message-footer`**：移除对 `MessageStepsPill` 与底部「查看活动」的全部引用，`.message-footer` 仅在 `showCollapseToggle` 为 `true` 时渲染非浮动右对齐的 `.message-collapse-toggle`；
   - 在 `room-conversation.css` 精致设计 `.message-activity-chip`（紧凑单行轻量胶囊、与作者名称基线垂直对齐、`font-size: var(--font-size-caption)`、hover/focus-visible/active 反馈清晰、无视觉噪感）。
4. **系统直聊流式气泡 `web/src/domains/direct/DirectStreamingRow.vue`**：
   - 在左上角 `.direct-streaming-author`（紧挨 `· {{ activeTurn.model }}` 右侧）统一渲染实时「思考步数耗时信息」芯片：
     - `activeTurn.steps.length === 0 && !renderedHtml` 时：渲染 `<span class="message-activity-chip is-streaming" data-testid="direct-streaming-thinking" role="status"><AppSpinner class="message-activity-chip-spinner" /><span>{{ t("direct.thinking") }}</span><span v-if="elapsedLabel"> · {{ elapsedLabel }}</span></span>`；
     - `activeTurn.steps.length > 0` 时：渲染 `<button type="button" class="message-activity-chip is-streaming" data-testid="direct-steps-toggle" :aria-expanded="stepsExpanded" :aria-label="t(stepsExpanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')" @click.stop="handleStepsExpandedUpdate(!stepsExpanded)">`，展示 `<AppSpinner v-if="hasRunningStep" />` / `<AppIcon v-else name="brain" />` + `t("direct.stepsSummary", { count: activeTurn.steps.length })` + 可选 `· {{ elapsedLabel }}` + 展开箭头；
   - 基于 `activeTurn.startedAt` 与 1s `setInterval` 计算实时耗时 `elapsedLabel`（卸载或无 `activeTurn` 时清理定时器；无合法时间或 `<= 0` 时省略）；
   - 在 `.message-heading` 与 `.direct-streaming-content` 之间，当 `activeTurn.steps.length > 0 && stepsExpanded` 时直接渲染 `<InlineActivityPanel :steps="activeTurn.steps" :turn-id="activeTurn.turnId" streaming />`；延续自动展开（有步骤无正文）/ 正文开始自动收起 / 尊重用户手动切换的交互；删除原正文区内的空白 thinking 占位，保持卡片清爽紧凑；
   - 删除彻底不再被引用的 `web/src/domains/room/MessageStepsPill.vue`。
5. **右侧抽屉点击豁免 `web/src/domains/room/MemberActivityDrawer.vue`**：
   - 将 `.message-activity-chip` 加入 `OUTSIDE_DISMISS_IGNORE_SELECTOR`，确保右侧抽屉已打开时点另一个消息气泡的左上角芯片不会触发 outside-dismiss 关闭。
6. **单测更新**：
   - 更新/替换原 `MessageStepsPill.test.ts`（删除旧文件并新建 `web/tests/domains/room/InlineActivityPanel.test.ts`，或就地改造）与 `web/tests/domains/direct/DirectStreamingRow.test.ts`，覆盖：
     - `directStepsToActivityItems` 映射 reasoning / command / mcp / plan；
     - 非系统项目 `MessageRow` 左上角大模型名称右侧渲染 `message-steps-open-activity`（含步数与耗时），点击触发 `openActivity`，气泡内不渲染 `inline-activity-panel`，底部 `.message-footer` 仅在 `showCollapseToggle` 时渲染折叠按钮；
     - 系统项目 `MessageRow` 左上角大模型名称右侧渲染 `direct-steps-toggle`（无 `message-steps-open-activity`），点击展开气泡内 `inline-activity-panel` 并复用 `activity-reasoning-row` / `activity-step-row` / `activity-plan-card`；
     - `DirectStreamingRow` 左上角渲染 `direct-streaming-thinking` / `direct-steps-toggle`，思考阶段自动展开 `inline-activity-panel`，正文输出后自动收敛且支持手动展开。

## Checks / 必跑检查

切入 `D:\SourceCodes\mywork\conflua\web` 以 `corepack pnpm` 执行：
- 扫描确认零 `MessageStepsPill` 残留；
- `corepack pnpm run typecheck`
- `corepack pnpm run lint`
- `corepack pnpm exec prettier --check <本任务全部显式文件路径>`
- `corepack pnpm run test`
- `corepack pnpm run build`
- `git diff --check -- <本任务全部显式文件路径>`，并核实 `git status --short` 未误伤同仓他频道的 19 个未提交文件。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `ef7cbdd9`；未执行 `git commit`，未触碰同仓他频道修改中的 `RoomPage.vue`、`zh-CN.ts`、`en.ts`、`AppMenu.vue`、`overlays.css`、`ChannelBar.vue` 等任何非白名单文件，未触碰 `crates/**` 及运行中的 `dist\conflua\*` 进程）。
- **实际改动文件（严格限于白名单）**：
  - 新增：`web/src/domains/room/terminal/directStepsToActivityItems.ts`（导出 `formatStepDuration`、`directStepsToActivityItems`、`defaultInlineActivityItemExpanded`，将 `DirectStepSummary[]` 无损映射为原右侧抽屉 `ActivityReasoningItem` / `ActivityStepItem` / `ActivityPlanItem`）。
  - 新增：`web/src/domains/room/terminal/InlineActivityPanel.vue`（引入 `../member-activity.css`，直接复用原右侧抽屉组件 `ActivityReasoningRow`、`ActivityStepRow`、`ActivityPlanCard`，支持按 `turnId` 重置的 per-item 展开状态与根容器 `@click.stop`）。
  - 修改：`web/src/domains/room/member-activity.css`（新增 `.inline-activity-panel` 气泡内联轻量容器样式与推理/代码块限高，并将 `.inline-activity-panel .activity-row-trigger:focus-visible` 纳入焦点轮廓规则）。
  - 修改：`web/src/domains/room/room-conversation.css`（新增 `.message-activity-chip` 及其 `.is-static` / `.is-streaming` / `prefers-reduced-motion` 样式）。
  - 修改：`web/src/domains/room/MessageRow.vue`（在 `.message-heading-main` 大模型名称右侧统一渲染 `.message-activity-chip`：非系统项目 `!directMode` 放于 `<MemberActionMenuButton>` 紧右侧、`sourceChannel` 与 `→ @recipients` 之前，托管可查看成员为 `data-testid="message-steps-open-activity"` 按钮直开右侧 `MemberActivityDrawer`，不可查看成员退化为静态 `message-activity-summary`，气泡内绝不渲染 `InlineActivityPanel`；系统项目 `directMode` 放于 `· model` 紧右侧，点击 `data-testid="direct-steps-toggle"` 在气泡头部与正文之间展开/收起 `<InlineActivityPanel>`；`.message-footer` 回归纯净，仅在 `showCollapseToggle` 时渲染非浮动 `.message-collapse-toggle`）。
  - 修改：`web/src/domains/direct/DirectStreamingRow.vue`（在 `.direct-streaming-author` 的 `· model` 紧右侧渲染实时 `.message-activity-chip`：首步前为 `direct-streaming-thinking`「正在思考…」+ 实时秒数，有步骤时为 `direct-steps-toggle` 步数 + 实时秒数 + 展开箭头，客户端挂载后以 1s `setInterval` 驱动并在卸载/结束时清理；头部与正文间接入 `<InlineActivityPanel streaming />`，延续思考自动展开 / 正文开始自动收起 / 手动锁定交互；移除旧正文区空白 thinking 占位）。
  - 修改：`web/src/domains/room/MemberActivityDrawer.vue`（将 `.message-activity-chip` 加入 `OUTSIDE_DISMISS_IGNORE_SELECTOR`）。
  - 删除：`web/src/domains/room/MessageStepsPill.vue` 与 `web/tests/domains/room/MessageStepsPill.test.ts`。
  - 新增/更新单测：`web/tests/domains/room/InlineActivityPanel.test.ts`、`web/tests/domains/direct/DirectStreamingRow.test.ts`。
- **实测检查命令与结果（于 `D:\SourceCodes\mywork\conflua\web` 以 `corepack pnpm` / `pnpm@10.34.9` 执行）**：
  - 残留扫描 `rg -n "MessageStepsPill" web`：0 匹配（`ZERO_PILL_REFS`）；
  - `corepack pnpm exec prettier --write <白名单 9 个显式文件>`：通过（仅格式化白名单文件，exit 0）；
  - `corepack pnpm run typecheck`：通过（exit 0）；
  - `corepack pnpm run lint`：通过（exit 0）；
  - `corepack pnpm exec prettier --check <白名单 9 个显式文件>`：通过（`All matched files use Prettier code style!`，exit 0）；
  - `corepack pnpm run test`：通过（`Test Files 249 passed (249)`、`Tests 1676 passed (1676)`，`Duration 11.32s`，exit 0）；
  - `corepack pnpm run build`：通过（`✓ built in 52.89s`，exit 0；仅既有 `> 500 kB` chunk size 提示）；
  - `git diff --check -- <白名单已修改 6 个文件>`：exit 0；`git status --short` 确认他频道未提交文件零越界修改。
- **风险与未验证项**：未执行浏览器真机交互目视核验（待 `T14` 验收与实机重编重启后确认）。
