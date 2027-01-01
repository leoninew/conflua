# Verification / 验证：ctxmenu-tasks-and-dag

最后修改时间: 2027-01-01 23:16:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据文档**：`docs/intent/20270101-ctxmenu-tasks-and-dag.md`、`docs/plan/20270101-ctxmenu-tasks-and-dag.md`
- **对应频道任务**：`T9`（实现：`实现-2`，独立审查与复验：`验收`，统筹收口：`统筹`）
- **实际改动文件（共 13 个源码/测试文件 + 计划/验证/蓝图文档）**：
  - 新增：`web/src/domains/room/taskActions.ts`、`web/tests/domains/room/taskActions.test.ts`、`web/tests/domains/room/TaskDagView.test.ts`
  - 修改：`web/src/domains/room/TaskPanel.vue`、`web/src/domains/room/TaskDagView.vue`、`web/src/domains/room/useTaskDagViewport.ts`、`web/src/domains/room/RoomPage.vue`、`web/src/services/contextMenu.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/tests/domains/room/TaskPanel.test.ts`、`web/tests/domains/room/useTaskDagViewport.test.ts`、`web/tests/services/contextMenu.test.ts`
- **首轮审查发现与系统性根治**：
  1. 显式传入 `targetEl: null` 被 `contextMenu.ts` 的 `options.targetEl ?? fallbackTarget` 回退至 `event.currentTarget`，导致 DAG 画布空白右键给整块视口施加 `.is-context-target` → 在 `web/src/services/contextMenu.ts`（`openContextMenuFromEvent` 与 `openContextMenuFromKeyboard`）统一收紧为 `options.targetEl === undefined ? fallbackTarget : options.targetEl`（同步消除 `WorkspaceMarkdownView` 与 `MemberActivityDrawer` 同类隐患），并补齐 `contextMenu.test.ts` 与 `TaskDagView.test.ts` 回归单测；
  2. `TaskPanel.vue` 顺手收口 `setStatusMenuOpen` / `setActionMenuOpen` 防跨行切换下拉竞争态，并将列表下拉分隔线统一改为 Reka UI `<DropdownMenuSeparator>`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（列表与 DAG 动作一致） | 通过 | `taskActions.ts` 作为单一真源驱动 `TaskPanel` 列表行 `...`/右键及 `TaskDagView` 节点/父任务分组头右键；5 态单选二级子菜单实时勾选且同态点击不重复派发；归档只读态严格隐藏所有写操作并保留查看详情、定位来源消息与复制 `T#`（含 toast 与拒绝吞错）；右键不强切当前选中任务。 |
| A02（DAG 画布空白右键可用） | 通过 | `.task-dag-viewport` 空白区右键支持新建任务（非归档）、适应画布、重置布局（受 `hasCustomPositions` 约束）、放大与缩小；排除节点/分组头/控制栏且显式 `targetEl: null` 零整块高亮框。 |
| A03（拖拽零误触） | 通过 | `useTaskDagViewport.ts` 捕获与冒泡路径（`onViewportPointerDownCapture` / `onPointerDown` / `onNodePointerDown`）及 `TaskDagView.vue` 节点/分组头 `@pointerdown` 均严格隔离非左键（`button !== 0`），右键零平移、零拖拽且不干扰右键菜单外点关闭。 |
| A04（门禁全绿与独立可提交） | 通过 | 中英新增 6 个 `tasks.*` 键完全对称零 i18n 告警；前端 `typecheck`、`lint`、`format`、`test`（224 文件 / 1493 用例）、`build` 与 `git diff --check` 全部独立复验通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run lint` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run format` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run test` | 通过（224 文件 / 1493 用例全过，含 `contextMenu.test.ts` 7、`taskActions.test.ts` 6、`TaskPanel.test.ts` 8、`TaskDagView.test.ts` 1、`useTaskDagViewport.test.ts` 4、`i18n.test.ts` 4） |
| `cd web && corepack.cmd pnpm run build` | 通过（50.78s，exit 0，独立复验） |
| `git diff --check -- <T9 13 个文件>` | 通过（exit 0） |

## Risks and conclusion / 风险与结论

- **独立审查结论**：`验收` 成员复验给出 **PASS**，满足 `A01`–`A04` 全部验收标准，允许独立本地提交并关单 `T9`。
