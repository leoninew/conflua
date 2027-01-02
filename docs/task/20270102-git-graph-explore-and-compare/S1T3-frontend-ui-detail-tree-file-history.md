# Task / 子任务 S1T3：frontend-ui-detail-tree-file-history

最后修改时间: 2027-01-02 15:40:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-explore-and-compare.md](../../intent/20270102-git-graph-explore-and-compare.md)
  - 总计划：[20270102-git-graph-explore-and-compare.md](../../plan/20270102-git-graph-explore-and-compare.md)（Rev 1，对应频道任务 `T4` / `0SQDVVJXG07AP`，父任务 `T1`）
- **交付目标与验收**：完成 `A03` 与 `A04`——将 VS Code Git Graph 核心浏览、筛选、对比、树形详情、历史快照与单文件历史交互全面落地到 PC 桌面端组件与中英 i18n，保持移动端零改动、零回归。
- **可写范围与前置依赖**：
  - 前置依赖：`S1T2`（`T3` / `0SQDVR31006ES`）。
  - 可写文件范围（严禁触碰 `crates/` 与 `MobileWorkspace*.vue`）：
    - `web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue`
    - `web/src/domains/workspace/WorkspaceGitBranchFilter.vue`（新建：可搜索多选分支 Popover）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`
    - `web/src/domains/workspace/WorkspaceGitCommitDetail.vue`
    - `web/src/domains/workspace/WorkspaceGitChangedFiles.vue`（新建：可复用变更文件清单组件，支持树形/列表视图切换、文件名搜索、右键菜单，同时服务 Commit 详情、双提交对比与 Uncommitted Changes）
    - `web/src/domains/workspace/WorkspaceEditorStage.vue`
    - `web/src/domains/workspace/workspaceContextMenu.ts`
    - `web/src/domains/workspace/WorkspaceTreeBranch.vue`
    - `web/src/domains/workspace/WorkspaceMultiRootSidebar.vue`
    - `web/src/domains/workspace/WorkspaceChangesList.vue`
    - `web/src/domains/workspace/workspaceI18n.ts`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/src/domains/workspace/index.ts`
    - 配套测试：`web/tests/domains/workspace/workspaceGitGraphView.test.ts`、`web/tests/domains/workspace/workspaceGitCommitDetail.test.ts`、`web/tests/domains/workspace/workspaceGitGraphActions.test.ts`、`web/tests/domains/workspace/workspaceComponents.test.ts`、`web/tests/i18n.test.ts`
- **实施步骤与检查入口**：
  1. **Uncommitted Changes 置顶虚线行**：
     - `WorkspaceGitGraphSvgCell.vue` 支持虚线边（`dashed: true` → `stroke-dasharray="3 2"`）与 Uncommitted 虚线空心圆节点样式。
     - `WorkspaceGitGraphView.vue` 读取当前 Root 的 `workspace.changesByRootId.value.get(rootId)`；当无搜索/路径/作者过滤（或过滤下存在匹配变更文件）且有未提交文件时，在 `<tbody>` 第一行渲染 `Uncommitted Changes (N)` 行（`data-testid="ws-gg-uncommitted-row"`），展示 `Staged / Unstaged / Conflicted` 统计徽标；点选在详情区展示未提交文件清单（复用 `WorkspaceGitChangedFiles.vue`，点击文件打开工作区 `diff` Tab）。
  2. **工具栏多维筛选与导航升级**：
     - 新建 `WorkspaceGitBranchFilter.vue`：点击按钮弹出搜索 + 多选分支列表（分组展示 Local / Remote / Tag，顶部「全部分支 / 清空选择」快捷项，保留 `data-testid="ws-gg-branch-filter"`，支持键盘 Esc 关闭与点击外部关闭）。
     - 工具栏新增：
       - **一键定位 HEAD** 图标按钮（`data-testid="ws-gg-jump-head"`）：当 HEAD 在已加载列表中直接滚动并高亮选中；若被分支/搜索/筛选隐藏或未加载，则提示或重置筛选后定位。
       - **排序下拉**（`Topo` / `Date` / `Author Date`，`data-testid="ws-gg-order-select"`）与 **`First Parent` 开关**（`data-testid="ws-gg-first-parent"`）。
       - **高级筛选切换按钮**（`data-testid="ws-gg-toggle-filters"`）：展开次级筛选条，支持按 **Author**、**File Path** 过滤；当处于单文件历史模式时，在图谱顶部显示清晰的文件历史提示条（含完整相对路径与一键清除按钮 `data-testid="ws-gg-clear-path-filter"`）。
  3. **列表交互与双提交对比**：
     - 表格滚动容器监听 `scroll`，距底 `< 120px` 时自动触发 `gitGraph.loadMore()`（仍保留底部「加载更多」按钮兜底）。
     - 表格支持键盘 `ArrowDown` / `ArrowUp` 上下切换选中提交、`Escape` 退出对比/关闭详情。
     - **任意双 Commit 对比**：
       - 支持 `Ctrl/Cmd + 点击` 第二个 Commit 行（或 Uncommitted 行）自动与当前选中提交进入对比模式；
       - Commit 右键菜单新增「选择用于对比」（设锚点）/「与 `<shortSha>` 对比」/「与当前工作区对比」；
       - 进入对比模式后，表格高亮 `Base` / `Head` 两行，详情区切换为双提交对比视图（展示 `Base <shortSha> ↔ Head <shortSha|Working Tree>`、一键互换方向按钮 `data-testid="ws-gg-compare-swap"`、变更文件树/列表与统计；点击文件调用 `workspace.openCommitCompareDiff(...)` 打开独立 `commit-compare-diff` Tab）。
  4. **可调分栏详情、树形文件视图、多父 Diff 与历史快照**：
     - `WorkspaceGitGraphView.vue` 主体拆分为列表区 + 拖拽分隔条（`data-testid="ws-gg-detail-resizer"`，支持鼠标拖拽调整高度或宽度并持久化至 `localStorage`）+ 详情区，详情头部新增 **底部 / 右侧分栏布局切换按钮**（`data-testid="ws-gg-detail-layout-toggle"`，窄屏自动回退底部）。
     - 新建 `WorkspaceGitChangedFiles.vue`：支持 **树形目录（调用 `buildGitChangedFileTree` 自动折叠单目录链，目录可展开/折叠） / 扁平列表**切换（`data-testid="ws-gg-files-view-toggle"`）与文件名即时过滤输入框（`data-testid="ws-gg-files-filter"`）；Commit 详情文件行支持右键菜单（`openContextMenuFromEvent`）：**打开 Diff**、**查看此提交文件快照**（调用 `workspace.openCommitFile`）、**查看当前工作区文件**（非删除文件可用）、**查看此文件历史**（切到该文件路径过滤）、**复制相对路径**。
     - `WorkspaceGitCommitDetail.vue`：当 `detail.parents.length > 1` 时渲染 Parent 对比切换芯片（`Parent 1 (<short>)` / `Parent 2 (<short>)`，`data-testid="ws-gg-parent-diff-tab"`），切换调用 `gitGraph.selectCommitParentIndex(idx)` 并透传 `parentIndex` 给 `openCommitDiff`。
  5. **`WorkspaceEditorStage.vue` 支持新 Tab 类型 & 左侧单文件历史入口**：
     - `WorkspaceEditorStage.vue` 支持渲染 `viewKind === "commit-file"`（顶部 sub-bar 显示 `<shortSha> · 只读历史快照`，正文复用 `WorkspaceMonacoEditor.vue` 与二进制/截断守卫）与 `viewKind === "commit-compare-diff"`（顶部 sub-bar 显示 `<baseShortSha> → <headShortSha|Working Tree>`，正文复用 `WorkspaceDiffView.vue` 并传递准确 `originalLabel` / `modifiedLabel`）。
     - `workspaceContextMenu.ts`、`WorkspaceTreeBranch.vue`、`WorkspaceMultiRootSidebar.vue`、`WorkspaceChangesList.vue` 在文件右键菜单新增「查看文件历史」（仅当目标 Root `isGitRepo` 时展示），点击调用 `workspace.openGitGraphForPath(rootId, path)`；`WorkspaceGitGraphView.vue` 监听 `workspace.gitGraphNavigationRequest` 自动切 Root 并设置 `pathFilter`。
  6. 补齐 `workspaceI18n.ts`、`zh-CN.ts`、`en.ts` 双语键（注意任何含 `@` 字面量的文案用 `{'@'}` 转义并确保 `web/tests/i18n.test.ts` 全绿！）。
  7. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `15909926` + 已核验 `S1T2` 改动，未触碰 `crates/` 与 `MobileWorkspace*.vue`，未执行 `git commit`）
- 实际变更与偏差：无范围外改动；为保持既有 `t04Integration.test.ts` 对 `workspace.contextMenu.*` 精确 33 键的约束，左侧文件/变更右键「查看文件历史」复用 `workspace.gitGraph.fileMenuViewFileHistory` 单一真源键，其余 100% 对齐任务书。涉及 19 个前端源码与测试文件（含 2 个新建组件）：
  - `web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue`：支持 `dashed: true` 虚线边（`stroke-dasharray="3 2"`）与 Uncommitted 虚线空心圆节点（`ws-git-node-uncommitted`）。
  - `web/src/domains/workspace/WorkspaceGitBranchFilter.vue`（新建）：可搜索多选分支 Popover（`data-testid="ws-gg-branch-filter"`），分组展示 Local / Remote / Tag，支持清空选择、全选本地、Esc 与点击外部关闭。
  - `web/src/domains/workspace/WorkspaceGitChangedFiles.vue`（新建）：复用于 Commit 详情、双提交对比与 Uncommitted Changes 的变更文件组件，支持树形目录（自动折叠单目录链、目录展开/折叠与一键展开/收起）与扁平列表切换（持久化 `localStorage`）、文件名即时搜索、以及 5 项右键菜单（打开 Diff / 查看此提交文件快照 / 查看当前工作区文件 / 查看此文件历史 / 复制相对路径，删除文件自动禁用快照与工作区打开）。
  - `web/src/domains/workspace/WorkspaceGitCommitDetail.vue`：接入 `WorkspaceGitChangedFiles`，新增 Merge Commit 多父切换条（`data-testid="ws-gg-parent-diff-tab"`，切换 `selectCommitParentIndex`）与底部/右侧分栏切换按钮（`data-testid="ws-gg-detail-layout-toggle"`），适配右侧垂直堆叠布局。
  - `web/src/domains/workspace/WorkspaceGitGraphView.vue`：
    - 置顶渲染 `Uncommitted Changes (N)` 虚线行（`data-testid="ws-gg-uncommitted-row"`，含 Staged/Unstaged/Conflicted 徽标），点击展示未提交文件详情面板；
    - 工具栏集成 `WorkspaceGitBranchFilter`、排序下拉（`ws-gg-order-select`）、`First Parent` 开关（`ws-gg-first-parent`）、可展开高级筛选条（Author / Path）、单文件历史提示条（`ws-gg-file-history-banner` / `ws-gg-clear-path-filter`）与一键定位 HEAD（`ws-gg-jump-head`）；
    - 支持滚动触底 `< 120px` 自动加载更多、键盘 `↑ / ↓` 导航与 `Esc` 退出对比/关闭详情；
    - 支持 `Ctrl/Cmd + 点击` 与右键菜单进入双 Commit（及 Commit ↔ Working Tree）对比，高亮 Base/Head 行并在详情区提供方向互换（`ws-gg-compare-swap`）与打开 `commit-compare-diff` Tab；
    - 详情面板支持鼠标拖拽分隔条（`ws-gg-detail-resizer`）调高/调宽与底部/右侧分栏布局切换并持久化至 `localStorage`（窄容器自动回退底部）；
    - 监听 `workspace.gitGraphNavigationRequest` 自动切根并应用单文件历史路径过滤。
  - `web/src/domains/workspace/WorkspaceEditorStage.vue`：支持 `commit-file`（顶部 `<shortSha> · 只读历史快照` sub-bar + 复用 `WorkspaceMonacoEditor` 与二进制/截断守卫）与 `commit-compare-diff`（顶部 `<base> → <head|Working Tree>` sub-bar + 复用 `WorkspaceDiffView` 并传入准确 Base/Head/Working 标签）。
  - `web/src/domains/workspace/workspaceContextMenu.ts`、`WorkspaceTreeBranch.vue`、`WorkspaceMultiRootSidebar.vue`、`WorkspaceChangesList.vue`：文件树、搜索结果与变更列表右键菜单新增「查看文件历史」（仅 Git 仓显示），点击调用 `workspace.openGitGraphForPath(rootId, path)`。
  - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/workspace/index.ts`：补齐全部中英双语键（`tabCommitFile` 字面 `@` 已转义 `{'@'}`）与新建组件导出。
  - 配套测试：`web/tests/domains/workspace/workspaceGitGraphView.test.ts`、`workspaceGitCommitDetail.test.ts`、`workspaceGitGraphActions.test.ts`、`workspaceComponents.test.ts`、`web/tests/i18n.test.ts`。
- 检查结果（2027-01-02）：
  - `cd web && pnpm run typecheck`：通过（`vue-tsc --build`，0 错误）
  - `cd web && pnpm run lint`：通过（`eslint .`，0 错误）
  - `cd web && pnpm run format`：通过（`prettier --check .`，All matched files use Prettier code style）
  - `cd web && pnpm run test`：通过（`vitest run`，246 个测试文件 / 1637 个用例全绿）
- 风险与阻塞：无
