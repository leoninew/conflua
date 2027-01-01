# Plan / 计划：ctxmenu-tasks-and-dag

最后修改时间: 2027-01-01 22:55:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-tasks-and-dag.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段二 / Flow 2.2；前置 Flow 1.1 `69ebd7cc` 已合入）
- 验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **共享任务动作纯函数真源（新建 `web/src/domains/room/taskActions.ts`）**：
   - 统一构建任务动作，同时供 `TaskPanel.vue`（列表行 `...` 与行右键）及 `TaskDagView.vue`（DAG 节点与父任务分组头右键）消费：
     - `buildTaskDropdownActions(params)`：为列表行 `...` 菜单提供与右键一致的动作定义（查看详情、新建子任务、编辑、定位来源消息[有 `sourceMessageSeq` 时]、复制编号 `T#`、删除）；
     - `buildTaskContextMenuItems(params)`：
       - **非归档可写态**：查看详情、修改状态 ▸（二级单选子菜单，包含 `taskStatuses` 5 态 `todo`/`in_progress`/`blocked`/`done`/`cancelled`，当前状态 `checked: true`，忙碌 `saving` 时禁用）、新建子任务（`saving` 禁用）、编辑（`saving` 禁用） \| 定位来源消息（有 `sourceMessageSeq` 时显示）、复制任务编号 `T#` \| 删除（危险红字，`saving` 禁用）；
       - **归档只读态（`readonly === true`）**：隐藏全部写操作（修改状态、新建子任务、编辑、删除），仅保留「查看详情」、「定位来源消息」（有 `sourceMessageSeq` 时）、「复制任务编号 `T#`」。
     - `buildTaskDagCanvasContextMenuItems(params)`（DAG 画布空白处右键）：
       - 新建任务（非归档且非 `saving` 时显示并启用；归档只读态隐藏） \| 适应画布（`fitView`）、重置布局（非归档且 `hasCustomPositions` 为真时启用，归档态隐藏） \| 放大（受 `canZoomIn` 约束）、缩小（受 `canZoomOut` 约束）。
   - 复制任务编号统一安全捕获剪贴板拒绝（`copyText(\`T\${task.seq}\`).catch(() => undefined)` + toast）。

2. **任务列表行右键与不强切选中（`web/src/domains/room/TaskPanel.vue`）**：
   - 在 `<tr class="task-row">` 挂载 `@contextmenu="handleRowContextMenu(row.task, $event)"`，经 `openContextMenuFromEvent` 高亮 `.is-context-target` 并弹出共享任务菜单；
   - 右键非当前选中任务行**绝不触发 `emit("select", ...)`**，仅在点击「查看详情」时触发 `emit("select", task.id)`；
   - 新增 emit `create: []` 与 `openSourceMessage: [seq: number]`（透传至 `TaskDagView` 及 `RoomPage.vue`）；列表行 `...` 下拉同步复用 `taskActions.ts` 并订阅 `onContextMenuOpen` 关闭已有下拉态。

3. **任务 DAG 节点/分组头/空白画布右键与指针拖拽隔离（`TaskDagView.vue`、`useTaskDagViewport.ts`）**：
   - `TaskDagView.vue` 新增 props `saving?: boolean` 与 emits `create`、`addSubtask`、`edit`、`delete`、`updateStatus`、`openSourceMessage`；
   - **DAG 节点**（`.task-dag-node`）与 **父任务分组头**（`.task-dag-group-header`）：挂载 `@contextmenu.stop="handleTaskContextMenu(task, $event)"`，弹出与任务列表 100% 一致的共享任务菜单（含 5 态单选子菜单）；右键非当前选中节点不触发 `onNodeClick` / `onGroupClick`；
   - **DAG 画布空白处**（`.task-dag-viewport`）：挂载 `@contextmenu="handleCanvasContextMenu($event)"`，若点击命中 `.task-dag-node` / `.task-dag-group-header` / `.task-dag-controls` 则忽略，否则弹出画布空白菜单（新建任务 / 适应画布 / 重置布局 / 放大 / 缩小；空白右键不加整块画布 `.is-context-target`）；
   - **右键与平移/拖拽严格隔离**（`useTaskDagViewport.ts`）：
     - 核查并加固 `onViewportPointerDownCapture`（非 `touch` 或 `event.button !== 0` 直接返回）、`onPointerDown`（`event.button !== 0` 直接返回）与 `onNodePointerDown`（`event.button !== 0` 直接返回），同时检查 `.task-dag-group-header` 的 `@pointerdown` 仅在 `button === 0` 时阻止冒泡，确保鼠标右键按下绝不启动画布平移或节点位移，亦不阻断右键菜单外点关闭；
     - 在 `useTaskDagViewport.ts` 导出/测试 `button === 2` 零位移、零 `panning` 回归用例。

4. **分两拍无冲突协作纪律（与 Flow 2.1 并行）**：
   - **Beat 1（与 Flow 2.1 零重叠并行）**：完成 `taskActions.ts`、`TaskPanel.vue`、`TaskDagView.vue`、`useTaskDagViewport.ts` 及对应全部单测（`taskActions.ts` 通过形参 `translate` 查词并内建新增键默认回退，暂不触碰 `RoomPage.vue`、`zh-CN.ts`、`en.ts`，保证 `i18n.test.ts` 全绿）；
   - **Beat 2（待 Flow 2.1 独立提交后即时收口）**：向 `zh-CN.ts` 与 `en.ts` 补齐任务右键新增双语键（如 `tasks.changeStatusAction`、`tasks.copyId`、`tasks.idCopied`、`tasks.openSourceMessage`、`tasks.dagCanvasActions`），并在 `RoomPage.vue` 为 `<TaskPanel>` 接通 `@create` 与 `@open-source-message`，跑全量门禁后交独立验收。

## Implementation steps / 实施步骤

1. （Beat 1）新建 `web/src/domains/room/taskActions.ts`：实现共享任务动作、5 态单选子菜单与 DAG 画布空白菜单纯函数构造器。
2. （Beat 1）更新 `web/src/domains/room/useTaskDagViewport.ts`：加固右键（`button !== 0`）在捕获与冒泡路径均不触发平移、缩放手势或节点拖拽。
3. （Beat 1）更新 `web/src/domains/room/TaskPanel.vue` 与 `web/src/domains/room/TaskDagView.vue`：接入列表行、DAG 节点、分组头与画布空白右键菜单及事件透传，不强切选中任务。
4. （Beat 1）编写/扩充单测：`web/tests/domains/room/taskActions.test.ts` 及 `TaskPanel` / `TaskDagView` / `useTaskDagViewport` 回归用例（覆盖 5 态子菜单、归档只读守卫、画布空白菜单、`button === 2` 拖拽隔离与移动端零触发）。
5. （Beat 2，Flow 2.1 提交后）同步新增任务右键双语键到 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`，在 `web/src/domains/room/RoomPage.vue` 为 `<TaskPanel>` 接线 `@create` 与 `@open-source-message`，运行全量前端门禁与构建并回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：`.task-dag-group-header` 与 `.task-dag-node` 存在 `@pointerdown.stop`，需确认仅对左键生效或不影响 `window` 捕获阶段 `AppContextMenuHost` 外点关闭，并在单测中覆盖验证。
