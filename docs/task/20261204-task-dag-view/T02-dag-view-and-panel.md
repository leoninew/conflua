# Task / 子任务 T02：只读 DAG 画布组件与主面板集成

最后修改时间: 2026-12-04 08:19:00

## Review status / 审查状态

Accepted。随总计划 `R1` 同步接受。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261204-task-dag-view.md)、[总计划](../../plan/20261204-task-dag-view.md)，任务 ID：`T02`（频道任务 `T3`），方案修订 `R1`。
- 交付与验收：实现只读画布组件 `TaskDagView.vue`，在 `TaskPanel.vue` 集成列表/依赖图视图切换、偏好持久化、筛选高亮与右侧详情联动，补齐中英文 i18n；对应 A01、A03、A04。
- 工作范围与直接依赖：
  - 直接前置任务：`T01`（`web/src/domains/room/taskDag.ts`）。
  - 可写文件：`web/src/components/AppIcon.vue`、`web/src/stores/panelPreferences.ts`、`web/tests/stores/panelPreferences.test.ts`、`web/src/domains/room/TaskDagView.vue`、`web/src/domains/room/TaskPanel.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`。
- 技术方案与检查：
  - `TaskDagView.vue` 采用底层 SVG 边 + 上层 HTML 卡片节点，消费现有 CSS 变量适配明暗主题；支持平移/缩放/Fit View、悬停高亮上下游链、筛选淡化非匹配节点、点击触发 `select`；实时刷新不重置用户视口；
  - `TaskPanel.vue` 在 `.task-filter-bar` 右侧加入「列表 / 依赖图」分段切换，视图偏好写入 `panelPreferences`；
  - 检查入口：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Handoff and reception / 交接与接收

- 分配与授权：`R1-T02`，执行者 `架构（0SDZWF4K401K1）`，授权依据频道 `0SDZWD18000BS` `seq:6`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，前置 `T01`。
- 回报位置与渠道：更新本任务文档并同步频道任务 `T3` 状态。
- 接收记录：2026-12-04 08:14 架构核对 T01 产物后开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：2026-12-04 08:17 实施完成，无阻塞。
- 交付：2026-12-04 08:17，`R1-T02`，新增 `web/src/domains/room/TaskDagView.vue`，更新 `web/src/domains/room/TaskPanel.vue`、`web/src/components/AppIcon.vue`、`web/src/stores/panelPreferences.ts`、`web/tests/stores/panelPreferences.test.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`。
- 版本和证据：基线 `develop@3768452` 加 T01 与 T02 工作区改动。
- 检查和验收：`typecheck`、`lint`、`format`、`test`（59 文件 / 442 用例）全部通过。
- 风险与未完成项：无。
