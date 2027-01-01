# Intent / 意图：ctxmenu-tasks-and-dag

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段二 / Flow 2.2**（前置依赖：Flow 1.1；可与 Flow 2.1、2.3 并行）。
- **痛点与目标**：
  - 任务列表（`TaskPanel`）目前仅靠行尾 `...` 与状态下拉操作；任务依赖图（`TaskDagView`）节点与父任务分组头则**完全没有快捷菜单**，修改状态、新建子任务、编辑或删除必须先选中再切到右侧详情面板操作；
  - 需通过共享任务动作真源为任务列表行、DAG 节点/分组头及 DAG 画布空白区补齐高效右键菜单，并确保右键不误触发画布平移或节点拖拽。

## Scope / 范围

- **纳入本轮范围**：
  1. **共享任务动作纯函数**（`web/src/domains/room/taskActions.ts`）：
     - 统一构建任务动作（查看详情、修改状态 ▸ 5 态单选子菜单 `todo`/`in_progress`/`blocked`/`done`/`cancelled`、新建子任务、编辑、定位来源消息（有 `sourceMessageSeq` 时）、复制任务编号 `T#`、删除）；
     - 复用至 `TaskPanel.vue`（列表行 `...` 与行右键）及 `TaskDagView.vue`（节点与分组头右键）。
  2. **任务列表行右键**（`TaskPanel.vue`）：
     - 右键任意任务行弹出完整任务菜单（归档只读态仅保留查看详情、定位来源消息、复制编号）；
     - 右键非当前选中任务行不强制覆盖右侧详情面板焦点（仅高亮 `.is-context-target`，点击「查看详情」才选中并展开详情）。
  3. **任务 DAG 视图右键与指针事件隔离**（`TaskDagView.vue`、`useTaskDagViewport.ts`、`RoomPage.vue`）：
     - 透传任务写操作事件（`addSubtask`、`edit`、`delete`、`updateStatus`、`openSourceMessage`）至 `TaskDagView`；
     - **DAG 节点 & 父任务分组头右键**：弹出与列表一致的共享任务菜单（含 5 态单选子菜单实时打勾）；
     - **DAG 画布空白处右键**：新建任务（非归档）、分隔线、适应视图（`fitView`）、重置自定义布局（有自定义节点位置且非归档时启用）、放大 / 缩小；
     - **右键与拖拽防冲突**：严格限制 `useTaskDagViewport.ts` 的画布平移（`onPointerDown`）与节点拖拽（`onNodePointerDown`）仅在主键（`event.button === 0`）触发，右键点击绝不启动平移或拖动。
  4. **i18n 与单元测试**：
     - 补齐中英双语新文案；覆盖任务行右键、状态子菜单切换、DAG 节点/分组头/空白画布右键、归档只读守卫与 `button === 2` 拖拽隔离单测。
- **明确不纳入范围**：
  - 不改动 DAG 自动布局算法与连线路由逻辑；
  - 不在移动端（`<= 720px`）启用右键接管。

## Acceptance criteria / 验收标准

- **A01（列表与 DAG 动作一致）**：任务列表行与 DAG 节点/分组头右键菜单项完全一致，支持通过二级子菜单一键修改 5 种任务状态，归档只读态不出现任何写操作。
- **A02（DAG 画布空白右键可用）**：右键 DAG 画布空白处可执行新建任务、适应视图、重置布局与缩放。
- **A03（拖拽零误触）**：在 DAG 节点、分组头及画布空白处按下鼠标右键不会触发节点位移或画布平移。
- **A04（门禁全绿与独立可提交）**：`web` `typecheck`、`lint`、`format`、`test` 全绿，独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，聚焦 `TaskPanel.vue`、`TaskDagView.vue`、`useTaskDagViewport.ts`、`taskActions.ts` 及 `RoomPage.vue` 中 `TaskPanel` 接线，可与 Flow 2.1 / 2.3 并行推进、独立验收与提交。

## Questions and decisions / 未决问题与决定

- **D01（状态切换采用子菜单）**：将 5 个任务状态收拢为「修改状态 ▸」二级单选子菜单，保持一级右键菜单紧凑克制。

## Risks and review / 风险与审查记录

- **风险**：`TaskDagView` 存在 `pointerdown.capture` 捕获监听用于手势追踪——须确保右键按下（`event.button !== 0`）在捕获和冒泡路径均直接跳过，避免干扰 `AppContextMenuHost` 外点关闭逻辑。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
