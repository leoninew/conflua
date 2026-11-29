# 子任务 T05：设置页宽幅与可用模型紧凑多列卡片布局优化
最后修改时间: 2026-11-29 12:31:43

## 审查状态

Accepted（随总计划修订 4 依据 `seq: 120`、`seq: 126`、`seq: 128` 实看页面后收口：保持从上至下展示，可用模型去勾选框改为行式多列可点击切换卡片）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-agent-allowed-models.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-agent-allowed-models.md`；任务 ID：`T05`；方案修订：`3`。

## 目标与验收

- 保持现有左侧锚点导航结构（`SettingsPage.vue` `settings-index`）不变，放宽设置页内容区宽度（`min(100%, 1440px)`），避免大屏两侧无效留白。
- 智能体卡片内部保持**从上至下**展示（`CLI 路径` → `权限策略` → `可用模型`，不做左右分栏），将可用模型区铺满右侧全宽，**去掉勾选框**，改为行式多列紧凑卡片按钮列表，支持点击选中、再点取消选中。
- 验收归属：`A03`（设置页可用模型选择体验优化）。

## 范围与文件

- **独占可写文件**：
  - `web/src/domains/settings/SettingsPage.vue`
  - `web/src/domains/settings/AgentSettingsCard.vue`
  - `web/src/domains/settings/SettingsCard.vue`（按需）
- **非目标与隔离约束**：
  - 不改变左侧导航结构（锚点跳转、`settings-index` 语义不变）；
  - 不改动后端文件、`stores/`、`services/`、`i18n/`、`agentModels.ts` 及房间组件；
  - 不改变路径保存、权限保存、模型异步加载/重试/搜索/多选/全部可用等既有交互语义与无障碍属性；
  - 不执行 `git commit`/`git push`。

## 输入

- 前置任务：`T02`（`T02-20261129-dev2-02`）已达到 `accepted`。

## 局部技术设计

1. **`SettingsPage.vue`（释放桌面端水平宽度）**：
   - 保持左侧 `.settings-index` 宽度与粘性导航结构不变；
   - 保持放宽后的 `.settings-page` 宽度（`width: min(100%, 1440px)`）。
2. **`AgentSettingsCard.vue`（按 `seq: 126`、`seq: 128` 收口）**：
   - **恢复从上至下结构**：移除 `@container (min-width: 740px)` 的左右两列分栏，`.agent-settings-fields` 保持单列全宽纵向排列（`CLI 路径` → `权限策略` → `可用模型`）；基础配置区 `.agent-settings-basics` 可保留 `max-width: 520px` 保证输入框/下拉框阅读宽度舒适，而 `.agent-models-field` 撑满整个 `.settings-content` 宽度；
   - **可用模型区工具栏**：单行整合「可用模型 + 已选摘要」「紧凑搜索框」「全部可用 / 刷新」操作；
   - **去掉勾选框，改为行式多列点击切换卡片（`.agent-models-list`）**：
     - 移除 `AppCheckbox` 及其 import，每个模型项改用原生 `<button type="button" class="agent-model-option" :aria-pressed="item.selected" :disabled="controlsDisabled" :title="..." @click="toggleModel(item.model, !item.selected)">`；
     - 容器保持行式多列等宽卡片网格：`grid-template-columns: repeat(auto-fill, minmax(min(100%, 210px), 1fr)); gap: 6px;`（大屏全宽下一行可横排 4–5 项，高度紧凑）；
     - 选中态（`.agent-model-option[aria-pressed="true"]`）：明确的主色边框与浅主色底色高亮（如 `border-color: hsl(var(--primary) / 0.45); background: hsl(var(--primary) / 0.1);`），点击选中、再点取消选中；未选中态保持轻边框与 hover 反馈；
     - 保留单行截断省略（`ellipsis`）、完整 `:title`、`unavailable` 标记与键盘 `:focus-visible` 高亮。

## 检查与风险

- `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险：确保 Checkbox 点击区域完整覆盖卡片、键盘焦点可见（`:focus-visible`）、长模型名不撑破网格列宽（`min-width: 0`）。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-agent-allowed-models.md`（修订 3）；频道 `seq: 120` 用户直接授权；执行者：`开发1`（`0SCCFQ5M400X4`）；分配编号：`T05-20261129-dev1-01`；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `d715459` + 已接受的 T01/T02/T03 工作区差异。
- 协调说明：`T04`（`@测试`）已暂挂等待本任务审查 accepted 后统一执行第二轮复验与最终收口，请聚焦 `SettingsPage.vue`、`AgentSettingsCard.vue`（及按需 `SettingsCard.vue`）快速交付。
- 可写回报位置：本文「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录并跑通前端全套门禁后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- 开发1依据频道 `seq: 120` 接收任务，在 `seq: 122` 通知架构与开发2，按 `seq: 126`、`seq: 128` 和 `seq: 130` 完成最终布局。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 12:19:49 | `T05-20261129-dev1-01` / 开发1 | 接收设置页紧凑多列卡片任务 | 频道 `seq: 122` |
| 2026-11-29 12:31:43 | `T05-20261129-dev1-01` / 开发1 | 完成实施与验证，申请架构复审 | 本文「交付与审查」 |

## 交付与审查

- 交付位于基线 `d715459` 的共享工作区，源码改动在 `SettingsPage.vue` 与 `AgentSettingsCard.vue`。
- 设置页最大宽度为 `1440px`。智能体区块从上至下展示 CLI 路径、权限策略、可用模型，模型区横向铺满内容区。
- 等宽卡片按钮支持点击选中、再点取消，通过 `aria-pressed` 表达状态。卡片保留完整名称及 ID 的悬停提示、下线标记和键盘焦点轮廓。
- 在 `web/` 运行 `pnpm run typecheck`、`pnpm run lint`、`pnpm run format` 与 `pnpm run test`，全部通过（42 个文件、300 项测试）。T05 补丁通过 `git diff --check`。
- 用 Chrome 验证 `1440px`、`820px`、`390px` 视口，模型网格分别为五列、两列和一列。实测等宽无内部滚动、长名称省略、搜索、清空与 Tab 焦点。选中和取消选中通过浏览器拦截并模拟偏好更新响应验证。
- `A03` 布局优化待架构复审，T04 统一复验按总计划安排。
