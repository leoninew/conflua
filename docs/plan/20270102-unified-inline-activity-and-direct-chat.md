# Plan / 计划：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 21:58:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../intent/20270102-unified-inline-activity-and-direct-chat.md)（状态：`Accepted` r3；来源频道 `0SQG0QYHR05AB` `seq: 30, 32, 33`）
- 覆盖验收编号：`A01`–`A05`
- 仓库与分支：`D:\SourceCodes\mywork\conflua` 分支 `develop`（r1 已提交于 `4674b7a6`，r2 已提交于 `ef7cbdd9`；r3 在 `ef7cbdd9` 之上纯前端增量收敛）

## Technical decisions / 技术设计与决策

### 1. r1 & r2 既定基线（已完成并提交于 `4674b7a6` & `ef7cbdd9`）

- **Rust 后端（`T01` + `T03`）**：`DirectMessageMeta` 有界 `steps`/`durationMs` 持久化、常规频道 Agent `message_publish` 自动快照前置步骤、全局唯一 TSID `direct_turn_id` 与 `publication_id` 防重启撞车，全部稳定运行无需再改。
- **Web 前端基线（`T02` + `T6` + `T04`）**：系统直聊零右侧双抽屉、已移除 `ChannelBusyActivityBar`、已移除 `.message-collapse-toggle` 的 `position: absolute` 浮动定位。

### 2. r3 终态架构：左上角「思考步数耗时」统一入口 + 双场景复用原右侧活动组件（`T05`，仅触碰未冲突的 `web/` 文件）

**零重叠并发隔离设计**：本轮全程复用现有 i18n 键（`direct.thinking`、`direct.stepsSummary`、`direct.stepsExpand`、`direct.stepsCollapse`、`direct.openActivity` 及全套 `terminal.activity.*`），**不改动 `RoomPage.vue`、`zh-CN.ts`、`en.ts` 或任何他频道正在编辑的文件**。

1. **纯数据映射层 `web/src/domains/room/terminal/directStepsToActivityItems.ts`**：
   - 导出纯函数 `directStepsToActivityItems(steps: readonly DirectStepSummary[], turnId?: string | null): ActivityItem[]` 与 `defaultInlineActivityItemExpanded(item: ActivityItem): boolean`、`formatStepDuration(ms: number | null | undefined): string`：
     - `step.kind === "reasoning"` → `ActivityReasoningItem`（`status: step.status === "running" ? "running" : "completed"`，`text: step.detail ?? ""`）；
     - `step.kind === "plan"` → `ActivityPlanItem`（`entries: step.planEntries ?? []`）；
     - 其余 `command` / `file_change` / `mcp` / `tool` / `web_search` → `ActivityStepItem`（完整映射 `stepKind`、`title`、`status`、`output: step.detail ?? ""`、`error`、`durationMs`、`exitCode`、`confluaSummary`、`files: []`、`progressLines: []`、`truncated: false`）；
   - 默认展开策略 `defaultInlineActivityItemExpanded(item)`：
     - 思考项（`item.kind === "reasoning"`）、计划项（`item.kind === "plan"`）以及运行中/失败的步骤项（`item.kind === "step" && (item.status === "running" || item.status === "failed")`）默认展开，让用户在系统直聊点开一次芯片就能直接看到 Markdown 思考内容与关键进度，同时保留每条行自身点击展开/收起交互。

2. **气泡内联活动面板 `web/src/domains/room/terminal/InlineActivityPanel.vue`**：
   - 直接引入 `../member-activity.css` 并复用原右侧抽屉核心展示组件：`ActivityReasoningRow`、`ActivityStepRow`、`ActivityPlanCard`；
   - Props：`steps: readonly DirectStepSummary[]`、`turnId?: string | null`、`streaming?: boolean`；
   - 维护本地 per-item 展开覆盖 `expandedOverrides`（切换 `turnId` 重置），点击任意子项调用 `toggleItemExpanded(item)`，外层 `@click.stop` 防止误触发外层消息卡片选中；
   - 在 `member-activity.css` 新增轻量 `.inline-activity-panel` 样式（紧凑间距、贴合气泡圆角与柔和浅底边框、无抽屉外框阴影，推理/步骤限高合理滚动，视觉与原右侧 `MemberActivityDrawer` 100% 同源）。

3. **落库消息气泡 `web/src/domains/room/MessageRow.vue` + `room-conversation.css`**：
   - **气泡左上角 `.message-heading-main` 大模型名称右侧添加「思考步数耗时」芯片**（当 `hasSteps` 为 `true`）：
     - 在 `directMode` 下放置于 `· {{ message.directMeta.model }}` 紧右侧（紧贴大模型名称+模型）；点击（`data-testid="direct-steps-toggle"`，`aria-expanded`）切换气泡内 `<InlineActivityPanel>` 展开/收起；
     - 在 `!directMode`（非系统项目）下放置于作者 `<MemberActionMenuButton>` 紧右侧（在 `sourceChannel` 与 `→ @recipients` 之前，视觉上紧挨大模型名称右侧）：
       - 当 `canOpenStepsActivity === true` 时为可点击 `<button class="message-activity-chip is-drawer-trigger" data-testid="message-steps-open-activity" @click.stop="handleOpenAuthorActivity">`，点击直接触发 `openActivity` 打开右侧 `MemberActivityDrawer`（与成员右键「查看活动」100% 一致）；
       - 当 `canOpenStepsActivity === false`（如外部非托管成员）时为非交互 `<span class="message-activity-chip is-static">`，只展示步数与耗时；
   - **气泡内联活动面板挂载**：仅当 `directMode && hasSteps && activityExpanded` 时，在 `.message-heading` 与 `.message-content-shell` 之间渲染 `<InlineActivityPanel :steps="messageSteps" :turn-id="message.directMeta?.turnId" />`（**非系统项目绝不渲染内联活动面板**）；
   - **底部栏 `.message-footer` 回归纯净**：仅在 `showCollapseToggle` 为 `true` 时渲染非浮动右对齐的 `.message-collapse-toggle`（移除所有底部 `MessageStepsPill` 与底部 `View activity` 按钮）。

4. **系统直聊流式气泡 `web/src/domains/direct/DirectStreamingRow.vue`**：
   - **左上角 `.direct-streaming-author` 大模型名称右侧添加实时「思考步数耗时」芯片**：
     - 首步到达前（`activeTurn.steps.length === 0 && !renderedHtml`）：紧接 `· model` 右侧显示 `<span class="message-activity-chip is-streaming" data-testid="direct-streaming-thinking" role="status"><AppSpinner /> <span>{{ t("direct.thinking") }}</span></span>`（带实时经过秒数 `elapsedSeconds > 0` 时一并展示 `· Xs`）；
     - 已有步骤（`activeTurn.steps.length > 0`）：紧接 `· model` 右侧显示可点击 `<button class="message-activity-chip is-streaming" data-testid="direct-steps-toggle" :aria-expanded="stepsExpanded" @click.stop="handleStepsExpandedUpdate(!stepsExpanded)">`，展示旋转/思考图标 + `t("direct.stepsSummary", { count: activeTurn.steps.length })` + 实时耗时 `· Xs`（由 `activeTurn.startedAt` 与 1s 定时器驱动，组件卸载/流结束自动清理）+ 展开箭头；
   - **气泡内联活动区**：当 `activeTurn.steps.length > 0 && stepsExpanded` 时，在 `.message-heading` 与正文之间直接渲染 `<InlineActivityPanel :steps="activeTurn.steps" :turn-id="activeTurn.turnId" streaming />`；延续“有步骤无正文自动展开、正文开始输出自动收起、用户手动点击锁定偏好”的流畅体验；移除原空白正文区冗余占位（思考状态已在左上角芯片呈现）。

5. **右侧抽屉点击豁免 & 清理废弃组件**：
   - `web/src/domains/room/MemberActivityDrawer.vue`：在 `OUTSIDE_DISMISS_IGNORE_SELECTOR` 中补入 `.message-activity-chip`，确保右侧抽屉已开启时点击另一条消息的气泡左上角芯片可以直接无缝切换目标成员而不触发外部关闭；
   - 删除彻底废弃的 `web/src/domains/room/MessageStepsPill.vue`；
   - 重写/更新 `web/tests/domains/room/MessageStepsPill.test.ts`（或替换为 `InlineActivityPanel.test.ts`）与 `web/tests/domains/direct/DirectStreamingRow.test.ts`，完整覆盖正向业务场景。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：r3，`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `ef7cbdd9`），用户授权消息 `0SQG0QYHR05AB#32`、`#33`。

| ID | 频道任务 | 负责人 | 任务文档 | 直接前置依赖 | 可写文件边界 |
| --- | --- | --- | --- | --- | --- |
| T01–T04 | `T2`/`T3`/`T6`/`T9`/`T10` (已完成) | 后端/前端 | `T01`–`T04` | — | 已合入 `4674b7a6` & `ef7cbdd9` |
| T05 | `T13` | `前端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T05-web-header-activity-chip-and-inline-drawer-reuse.md` | 无 | 仅限上述 9 个未冲突 `web/` 文件及 `T05` 文档 |
| 验收 r3 | `T14` | `测试验收` | `docs/verification/20270102-unified-inline-activity-and-direct-chat.md` | `T13` | `docs/verification/20270102-unified-inline-activity-and-direct-chat.md` |

## Checks and review / 检查与审查记录

- **必跑检查入口**（切入 `D:\SourceCodes\mywork\conflua\web` 以 `corepack pnpm` 执行）：
  - `corepack pnpm run typecheck`
  - `corepack pnpm run lint`
  - `corepack pnpm exec prettier --check <本任务显式文件路径>`（严禁全局 `format:write`，严禁碰他频道未提交文件）
  - `corepack pnpm run test`
  - `corepack pnpm run build`
  - `git diff --check -- <本任务显式文件路径>`
