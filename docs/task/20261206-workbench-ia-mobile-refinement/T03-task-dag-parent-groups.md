# Task / 子任务 T03：task-dag-parent-groups

最后修改时间: 2026-12-06 10:10:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-workbench-ia-mobile-refinement.md`、`docs/plan/20261206-workbench-ia-mobile-refinement.md`（`T03`，`rev2`）
- 交付与验收：覆盖 `A07`（任务依赖图按父任务分组背景展示，替换不合理的全局「无依赖任务」混排；来源频道 `#184`）。
- 工作范围与直接依赖：
  - **可写文件（与 T01、T02 100% 零重叠）**：
    - `web/src/domains/room/taskDag.ts`
    - `web/src/domains/room/TaskDagView.vue`
    - `web/tests/domains/room/taskDag.test.ts`
    - `docs/task/20261206-workbench-ia-mobile-refinement/T03-task-dag-parent-groups.md`（填写接收记录与进展/交付章节）
  - **禁止修改**：`TaskPanel.vue`、`RoomPage.vue`、`zh-CN.ts`、`en.ts`、`room.css` 等 T01/T02 文件与 `.env.dev`，且**不要** `git commit`。
- 技术方案与检查：
  1. **分组数据模型与布局（`web/src/domains/room/taskDag.ts`）**：
     - 在 `TaskDagLayout` 中新增 `groups: TaskDagGroup[]`（包含 `id`、`task: Task`、`x`、`y`、`width`、`height`、`headerHeight`、`nodeIds: string[]`）。
     - 按**可见任务集中的顶层根父任务**划分分组：
       - 若一个顶层任务在当前可见 `tasks` 中拥有至少一个后代子任务（例如 `T1` 有 `T2..T9`、`T10` 有 `T11/T12`、`T13` 有 `T14/T15`），则该顶层任务作为**分组大背景容器（`TaskDagGroup`）**，**不再**生成为底部「无依赖任务」里的普通节点卡片；
       - 该分组内的后代子任务按组内依赖边（含跨组边的端点仍属于各自父分组）进行布局：组内存在依赖关系的节点用 Dagre 横向排布，组内无依赖的并行子任务（如 `T11/T12`、`T14/T15`）整齐排在该组背景内（每行最多 4 列；若组内既有依赖子图又有并行无依赖子任务，则紧接在组内依赖子图下方、同处一个分组背景框内）；
       - 各父任务分组按根任务 `seq` 升序自上而下依次排布，组间留出清晰间距；
       - 如果父任务本身也声明了 `dependsOnTaskIds`（或被其他任务依赖），依赖边可连到对应分组或将其保留为节点——优先支持常见无父节点依赖的容器分组，若某父任务自身参与依赖边则妥善处理（例如将边端点锚定到组边界或将父任务也作为节点放在组首，不丢失依赖边）；
       - 不属于任何父分组的**真正独立顶层任务**（无可见父任务且无可见子任务）：若彼此之间有依赖关系则单独成 DAG 块，完全无依赖的零散顶层任务只在确实存在时放进独立区（仅当存在此类真正无父子关系的独立任务时才展示 `isolatedSectionY` 分隔线）；
       - **拖拽动态包裹**：支持用户拖拽组内节点，应用 `customPositions` 后重新计算每个 `TaskDagGroup` 的包围盒（带内边距与标题栏高度），确保大背景框始终完整包裹组内节点，同时重新路由所有依赖边（含跨组依赖边）并更新画布 `bounds` / `width` / `height`。
  2. **分组大背景渲染与交互（`web/src/domains/room/TaskDagView.vue`）**：
     - 在 `<div class="task-dag-stage">` 内、边 SVG 之下渲染所有 `dagLayout.groups` 大背景容器（柔和圆角面板背景 + 淡边框，亮色/暗色主题均清晰有层次，支持 `:data-status="group.task.status"` 和选中态高亮 `.is-selected`）；
     - 每个分组顶部展示可点击的父任务标题栏（`T{group.task.seq}` + 父任务标题 + 状态徽章 + 负责人），点击标题栏触发 `emit("select", group.task.id)` 打开右侧任务详情（且 `@pointerdown.stop` 不误触发画布拖拽）；
     - 组内直接子任务若其 `parentTaskId === group.id`（已处在对应大背景框内），可省略节点卡片上重复的 `属于 T{seq}` 标签，仅对更深层子孙节点（`parentTaskId !== group.id`）保留 `属于 T{parent.seq}` 徽章；
     - 仅当 `dagLayout.groups.length > 0` 或 `dagLayout.nodes.length > 0` 时渲染画布（保持缩放、Fit View、拖拽、重置布局全部正常，复用现有 i18n keys 不改动 `zh-CN.ts`/`en.ts`）。
  3. **单测（`web/tests/domains/room/taskDag.test.ts`）**：
     - 更新并补充单测覆盖：三批父子任务分成 3 个互不重叠的 `groups`（父任务不再落入孤立区）；含依赖子图（如 `T1` 组）与纯并行子任务（如 `T10`、`T13` 组）混排；跨组依赖边正常路由；拖拽组内节点后分组背景框自动扩展包裹；状态过滤导致子任务父节点不可见时优雅降级不报错。
  - **必跑检查（`web/`）**：`npx vitest run tests/domains/room/taskDag.test.ts`、`pnpm run typecheck`、变更文件的 `eslint`、`prettier --check` 和 `git diff --check`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev2`｜分配编号 `A-T03-01`｜执行者：`高级开发（0SENBWJT403H7）`｜授权依据：频道 `0SDZVDPWM030V` `#184`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `a9f1725`），无前置依赖
- 回报位置与渠道：更新本文件 `接收记录` 与 `Progress and submission` 后，在频道 `0SDZVDPWM030V` 定向回报 `@架构` 并引用派发消息
- 接收记录：2026-12-06 10:05 由 `高级开发（0SENBWJT403H7）` 确认接收 `A-T03-01`（对应频道任务 `#16`，基线 `develop` `a9f1725`），已将频道任务 `#16` 置为 `in_progress` 并按文件边界完成交付后置为 `done`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部改造与单测验证，无阻塞，未触碰 T01/T02 文件及 `.env.dev`，未执行 `git commit`。
- 交付：
  - `web/src/domains/room/taskDag.ts`：新增 `TaskDagGroup` 与分组布局常量（`DAG_GROUP_HEADER_HEIGHT`、`DAG_GROUP_PADDING_X/TOP/BOTTOM`），在 `TaskDagLayout` 中新增 `groups: TaskDagGroup[]`；按可见任务集中的顶层根父任务划分分组并按根 `seq` 升序纵向排布，组内依赖子图由 Dagre 横向排布、并行无依赖子任务按最多 4 列排在同组背景内；若父任务自身参与依赖边则保留为组内节点以防丢边；仅真正无可见父子关系的零散顶层任务进入独立区与 `isolatedSectionY`；支持拖拽节点后基于 `customPositions` 重算各 `TaskDagGroup` 包围盒、重新路由全部依赖边（含跨组边）并同步画布 `bounds`。
  - `web/src/domains/room/TaskDagView.vue`：在 `.task-dag-stage` 边层下方渲染 `.task-dag-group` 柔和圆角分组背景及可点击顶部标题栏（展示 `T{seq}`、标题、状态徽章、负责人，支持选中高亮 `.is-selected`、`@pointerdown.stop` 防误触画布平移、筛选与链路高亮联动）；组内直接子任务隐藏重复的「属于 Txx」徽章，更深层子孙仍保留；以 `hasRenderableDag`（`groups.length > 0 || nodes.length > 0`）控制渲染与 Fit View。
  - `web/tests/domains/room/taskDag.test.ts`：更新空布局与无依赖父子测试，补充覆盖三批父子任务成组不重叠与不混入独立区、组内依赖+并行混排、跨组依赖边路由、独立顶层任务保留、拖拽组内节点后背景框自动扩展包裹、父任务自身有依赖以及状态筛选过滤父任务后的优雅降级（共 15 条用例）。
- 版本和证据：工作区 `D:\SourceCodes\mywork\conflua`（基线 `develop` `a9f1725` 工作树未提交变更）；已确认仅修改 4 个授权文件。
- 检查和验收：
  - `npx vitest run tests/domains/room/taskDag.test.ts`：15/15 passed
  - `pnpm run typecheck`：passed（`vue-tsc --build` 退出码 0）
  - `npx eslint src/domains/room/taskDag.ts src/domains/room/TaskDagView.vue tests/domains/room/taskDag.test.ts`：passed（0 errors / 0 warnings）
  - `npx prettier --check src/domains/room/taskDag.ts src/domains/room/TaskDagView.vue tests/domains/room/taskDag.test.ts`：passed（All matched files use Prettier code style）
  - `git diff --check`（针对 4 个 T03 交付文件）：passed
- 风险与未完成项：浏览器实机交互与桌面/移动端截图复核留待合流验收阶段统一确认。
