# Plan / 计划：任务主面板只读 DAG 视图

最后修改时间: 2026-12-04 11:03:00

## Review status / 审查状态

Accepted。依据频道 `0SDZWD18000BS` 用户消息 `seq:6` 及后续交互确认（`seq:9`–`seq:33`）迭代修订至 `R2`。

## Intent basis / 意图依据

- [意图](../intent/20261204-task-dag-view.md) A01–A04；频道 `0SDZWD18000BS` 用户消息 `seq:1`、`seq:3`、`seq:5`、`seq:6`、`seq:9`、`seq:10`、`seq:11`、`seq:13`、`seq:17`、`seq:21`、`seq:25`、`seq:28`、`seq:33`。

## Technical decisions / 技术设计与决策

1. **图布局、正交避障路由与本地坐标持久化（`web/src/domains/room/taskDag.ts`、`web/src/services/cacheKeys.ts`）**：
   - 引入 `@dagrejs/dagre`（`^3.1.4`）计算连通依赖子图的 LR 分层坐标（节点尺寸 `240×112`、`ranksep: 68`、`nodesep: 28`）；孤立节点按最多 4 列紧凑网格排布在连通子图下方。
   - **边方向、锚点与正交避障**：按 `dependsOnTaskIds` 建立 `前置 -> 后继` 边，标记 `satisfied`（前置 `done`）与 `active`（目标 `in_progress`）；全部边固定从源节点右侧中点水平出、到目标节点左侧中点水平进；前向跨层边与回折边统一通过水平/垂直线段避障检测（覆盖中间间隙走廊、障碍物外缘与垂直转折位偏移），以 `radius = 10` 圆角正交 SVG 路径渲染。
   - **拖拽坐标覆盖与持久化**：`buildTaskDagLayout(tasks, overrides)` 支持应用手工拖拽坐标并实时重算正交边与真实外接矩形 `bounds`（含负坐标）；`loadTaskDagPositions` / `saveTaskDagPositions` / `pruneTaskDagPositions` 按 `channelCacheKey(roomId, channelId, "task-dag-positions")` 读写 `localStorage`，删除房间时随 `removeRoomCacheStorage` 自动清理；当节点跨过孤立分隔线时自动隐藏分隔线。
   - **链路与视口适配**：提供 `taskDagLineage(tasks, taskId)` 计算传递上下游集合；`computeFitTransform(bounds, viewportWidth, viewportHeight)` 基于 `bounds.minX/minY/width/height` 居中适配且不放大超过 100%。
2. **只读画布组件（`web/src/domains/room/TaskDagView.vue`）**：
   - 底层 SVG 有向边 + 上层 HTML `<button>` 节点卡片，消费语义 CSS 变量适配明暗主题；卡片采用四周均匀 1px 单边框（无左侧加重条、无外环阴影、无右下黄点），头部 `18px` + 标题两行截断（`line-height: 20px; max-height: 40px`）+ 底部负责人 `18px` 贴底；键盘 `:focus-visible` 使用内嵌 `1.5px` 单边框加粗，在 `nodeAriaLabel` 中补充未完成前置语义。
   - 目标为 `in_progress` 的入边应用主色蓝色（`--primary`）匀速流动虚线动画（`stroke-dasharray: 6 5`，兼容 `prefers-reduced-motion: reduce`）。
   - **交互与状态稳定性**：指针拖动超过 `4px` 进入卡片拖拽并按当前缩放比换算位移（拖完抑制误触点击并落盘，若拖拽中节点被远端刷新删除或组件卸载则立即清空拖拽状态）；背景拖拽平移、滚轮指针中心缩放、右下角提供缩放/适应画布/重置布局按钮；点击节点触发 `select` 联动 `TaskDetails`；悬停/聚焦高亮完整上下游链路；状态筛选保持拓扑不断裂、淡化非匹配节点；切换频道时重置并 `nextTick(fitView)`，普通实时刷新不重置视口。
3. **主面板集成与偏好持久化**：
   - `web/src/stores/panelPreferences.ts` 增加 `taskView: "list" | "dag"`（默认 `"list"`）；`TaskPanel.vue` 筛选栏右侧增加「列表 / 依赖图」分段切换；`AppIcon.vue` 与 `i18n/{zh-CN,en}.ts` 同步补齐图标与中英文文案。
4. **重试界面精简**：
   - `web/src/stores/rooms.ts` 增加 `loadFailed` 标志；`RoomSwitcher.vue` 加载失败时不渲染左上错误/重试条（也不误显「暂无聊天室」），并清理 `style.css` 无用的 `.room-navigation-retry`；
   - `web/src/App.vue` 仅在设置页（`route.name === 'preferences'`）展示 `.preferences-alert`；`RoomPage.vue` `retry()` 在存在 `preferencesStore.error` 时同步触发 `preferencesStore.load()`，点击居中「重新加载」一次恢复房间列表与偏好设置；`room.css` `.room-initial-state` 使用 `min-height: 100%`。
5. **恢复与回滚边界**：
   - 纯前端改动，不涉及数据库迁移与后端 API；回退前端提交即可无损还原。

## Implementation steps / 实施步骤

1. **T01（`T2`）**：安装 `@dagrejs/dagre`，实现 `taskDag.ts` 与 `taskDag.test.ts`。
2. **T02（`T3`）**：实现 `TaskDagView.vue`、`TaskPanel.vue`、`panelPreferences.ts`、`AppIcon.vue`、`i18n` 与重试界面精简。
3. **T03（`T4`）**：运行全量前端门禁与生产构建。
4. **T04（`T5`）**：由 `审查` 执行独立代码审查，主责针对 P1/P2 审查结论定向修复并补充单测。
5. **T05 / T06（`T6` / `T7`）**：完成测试验证与最终验证文档收口。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`R2`，协调根 `D:/SourceCodes/mywork/conflua`（基线 `develop@3768452`），主责 `架构（0SDZWF4K401K1）`。
- 阶段授权：频道 `0SDZWD18000BS` 用户消息 `seq:6`、`seq:28` 及 `seq:9`–`seq:33` 交互确认；频道任务维护在 `T1`（父）与 `T2`–`T7`（子）。

| ID | 任务文档 / 频道任务 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [T01](../task/20261204-task-dag-view/T01-dag-layout-model.md) / `T2` | 无；基线 `develop@3768452` | `@dagrejs/dagre`、`taskDag.ts`、`taskDag.test.ts`；A02、A04 |
| T02 | [T02](../task/20261204-task-dag-view/T02-dag-view-and-panel.md) / `T3` | T01 | `TaskDagView.vue`、`TaskPanel.vue`、偏好、i18n 与重试界面精简；A01、A03、A04 |
| T03 | [T03](../task/20261204-task-dag-view/T03-verification.md) / `T4` | T02 | 前端全量门禁与生产构建基线；A01–A04 |
| T04 | 频道任务 `T5`（代码审查） | `T4` | `审查` 对全部 diff 的分级审查报告（频道 `seq:35`） |
| T05 | 频道任务 `T6`（测试验证） | `T4` | 独立测试核验（待用户确认 `测试` 人选） |
| T06 | 频道任务 `T7`（审查与测试收口） | `T5`、`T6` | 审查问题修复、最终文档同步与提交建议 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 架构 | R1-T01 | `develop@3768452` + 工作区改动 | 已验收并按 R2 增强正交避障与拖拽持久化 |
| T02 | accepted | 架构 | R1-T02 | `develop@3768452` + 工作区改动 | 已验收并按用户反馈与审查结论迭代 |
| T03 | accepted | 架构 | R1-T03 | `develop@3768452` + 工作区改动 | 全量前端门禁与生产构建通过 |
| T04 | accepted | 审查 | R2-T04 | `develop@3768452` + 工作区改动 | 频道 `seq:35` 交付审查结论，全部 P1/P2 已由主责修复复验 |
| T05 | accepted | 审查 | R2-T05 | `develop@3768452` + 工作区改动 | 频道 `seq:39` 交付测试核验，新增 `taskDag.test.ts` 2 例与 `rooms.test.ts` 2 项正向断言，447/447 全过 |
| T06 | accepted | 架构 | R2-T06 | `develop@3768452` + 工作区改动 | 已核对真实 diff、独立复验全部门禁与构建，并同步最终[验证记录](../verification/20261204-task-dag-view.md) |

## Checks and review / 检查与审查记录

- 检查入口：`cd web && corepack.cmd pnpm run typecheck`、`lint`、`format`、`test`、`build`、`git diff --check`。
- 测试边界：遵循 `tests/README.md`，仅编写正向业务用例，聚焦纯函数图布局、正交避障、拖拽覆盖、本地存储、链路与偏好存储，不增写 E2E 测试。
