# Task / 子任务 S3T3：mobile-readonly-git-graph

最后修改时间: 2027-01-02 17:39:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-collab-and-mobile.md](../../intent/20270102-git-graph-collab-and-mobile.md)
  - 总计划：[20270102-git-graph-collab-and-mobile.md](../../plan/20270102-git-graph-collab-and-mobile.md)（频道任务 `T14` / `0SQEQ7V28064P`，父任务 `T11`，依赖 `T13`）
  - 参考原 P3 设计：`docs/task/20270101-desktop-git-graph/P3T1-mobile-git-graph-entry-and-list.md` 与 `P3T2-mobile-commit-detail-and-inline-diff.md`
- **交付目标与验收**：完成 `A04`，为移动端（`<= 720px`，PWA 与 Capacitor Android）实现完整的**纯只读** Git Graph（历史列表 + Commit 详情 Sheet + 全屏 Inline Commit Diff + `mobileBack.ts` 逐层返回栈），严禁引入任何 Git 写操作或写接口调用。
- **可写文件边界**（严禁触碰 `crates/` 与执行 `git commit`）：
  - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`
  - `web/src/domains/workspace/MobileGitGraphList.vue`（新建）
  - `web/src/domains/workspace/MobileGitCommitSheet.vue`（新建）
  - `web/src/domains/workspace/MobileWorkspaceViewer.vue`
  - `web/src/domains/workspace/WorkspaceGitChangedFiles.vue`（仅当需补可选 `readonly` / `compact` 适配时，保持桌面零回归）
  - `web/src/domains/workspace/index.ts`、`web/src/domains/workspace/workspaceI18n.ts`
  - `web/src/domains/room/RoomPage.vue`（仅对接 `MobileWorkspaceBrowser` 的 `@open-commit-diff` 至 `MobileWorkspaceViewer`）
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 配套测试：`web/tests/domains/workspace/mobileWorkspaceBrowser.test.ts`、`web/tests/domains/workspace/mobileWorkspaceViewer.test.ts`、`web/tests/domains/workspace/mobileGitGraph.test.ts`（新建）、`web/tests/domains/room/RoomPageMobileWorkspace.test.ts`、`web/tests/i18n.test.ts`
- **精确契约与实施要求**：
  1. **`MobileWorkspaceBrowser.vue`（`files | changes | history` 模式与复用）**：
     - 在 `.mwb-toolbar-actions` 新增只读 Git 历史切换按钮（`data-testid="mobile-ws-history-toggle"`，图标 `GitBranch` 或 `History`，显示激活态 `aria-pressed`），不破坏既有 `files` / `changes` 模式与 `workspace.sidebarMode`；
     - 进入 `history` 模式时复用顶部多根选择器（`AppSheet`）与 `usePullToRefresh`（下拉刷新调用 `MobileGitGraphList` 暴露的 `refresh()`）；
     - 切房或切换当前模式到 `files`/`changes` 时妥善收起搜索框与提交详情 Sheet，但当 `props.active` 因打开 `MobileWorkspaceViewer` 而变为 `false` 时**保留**当前 `history` 模式与 `selectedCommitSha`，以便关闭全屏 `commit-diff` 后无缝还原 `MobileGitCommitSheet`；
     - 在 `useBackHandler` 中接入返回层序：关闭内层搜索/分支 Sheet → 关闭 `MobileGitCommitSheet` → 退出 `history` 模式返回 `files`。
  2. **`MobileGitGraphList.vue`（触控友好只读历史列表）**：
     - 复用 `useWorkspaceGitGraph`（仅只读查询：`refs`、`log`、`commitDetail`、`loadMore`、`refresh`）与 `WorkspaceGitGraphSvgCell`（窄轨道几何参数：`laneWidth: 12`、`rowHeight: 52`、`paddingX: 8`、`nodeRadius: 3.5`，外层限宽防挤压右侧文字）；
     - 顶部紧凑筛选栏：
       - 分支筛选触发按钮（`data-testid="mobile-git-branch-trigger"`）→ 打开分组 `AppSheet`（全部 / 本地 / 远程 / Tag，含搜索过滤，并可选展示本地分支 Worktree 占用徽标提示）；
       - 显示/隐藏远程分支开关（`data-testid="mobile-git-remotes-toggle"`）；
       - 可展开搜索框（`data-testid="mobile-git-search-input"`，支持 SHA/消息防抖搜索与一键清空）；
     - 每行 Commit 触控热区 `>= 52px`（满足 `>= 48px` 标准，`data-testid="mobile-git-commit-row"`）：第 1 行渲染精简 ref 徽标与单行省略 Subject，第 2 行渲染 `authorName · relativeTime · shortSha`；
     - 底部增量「加载更多」按钮（`data-testid="mobile-git-load-more"`）；完整覆盖加载态、错误重试态、非 Git 仓态、空仓态、空搜索结果（带清除筛选按钮）。
  3. **`MobileGitCommitSheet.vue`（基于 `AppSheet` 的只读详情抽屉）**：
     - `:open="active && open"`（利用 `AppSheet` 内置 `useBackHandler` 与 `RoomPage` 的 `!mobileViewerOpen` 自动实现全屏 Diff 关闭后还原详情 Sheet）；
     - 展示：完整 Subject 与 Body、短/完整 SHA 与一键复制按钮（`data-testid="mobile-git-sheet-copy-sha"`）、Author/Committer 与时间、Ref 徽标、可点击 Parent SHA 芯片（`data-testid="mobile-git-sheet-parent-btn"`，点击切换查看该 Parent 提交详情）；
     - 若为 Merge Commit（`parents.length > 1`），支持 `Parent 1 / Parent 2` 芯片切换对比父提交（复用 `selectCommitParentIndex`）；
     - 变更文件清单：复用 `WorkspaceGitChangedFiles.vue`（支持树/列表切换与文件名过滤，零右键菜单与写入口，触控行 `>= 44px`），点击文件发出 `open-commit-diff` 事件（携带 `rootId`、`commitSha`、`commitShortSha`、`parentSha`、`parentIndex`、`path`、`oldPath`）。
  4. **`MobileWorkspaceViewer.vue` & `RoomPage.vue`（`commit-diff` 全屏只读 Inline Diff）**：
     - 扩展 `MobileViewerEntry` 支持可选 `commitSha`、`commitShortSha`、`parentSha`、`parentIndex`、`oldPath`；
     - `entryKey`、`headerSubtitle`（显示 `<parentShortSha> → <commitShortSha>` 或初始提交标签）、`loadCurrentEntry` 对 `viewKind === "commit-diff"` 调用 `fetchWorkspaceGitCommitDiff`，并复用 `WorkspaceDiffView.vue`（`:mobile="true"` Inline 模式 + hunk 上下跳转 + 自动换行 + 刷新 + 二进制/截断守卫 + 重命名路径提示）；
     - 保持既有 `source` / `preview` / `diff` 与图片预览零回归；
     - `RoomPage.vue` 新增 `handleMobileOpenCommitDiff` 对接 `MobileWorkspaceBrowser` 的 `@open-commit-diff` 到 `openMobileViewer`。
  5. **严格只读红线**：移动端任何组件禁止引入或调用 `postWorkspaceGit*` 写接口、禁止渲染写操作菜单或弹窗。
- **必跑检查入口**：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`

## Delivery and evidence / 交付与验证证据

- **交付时间**：2027-01-02 17:59（基于 `S3T2` 已核验改动继续推进，未触碰 `crates/`，未执行 `git commit`）
- **变更文件清单（15 个前端文件：3 个新建 + 12 个修改）**：
  - 移动端只读 Git 历史与详情组件：
    - `web/src/domains/workspace/MobileGitGraphList.vue`（新建）：复用 `useWorkspaceGitGraph` 只读能力与 `WorkspaceGitGraphSvgCell`（窄几何 `MOBILE_GIT_GRAPH_GEOMETRY`：`laneWidth: 12`、`rowHeight: 52`、`paddingX: 8`、`nodeRadius: 3.5`，外层限宽 `88px` 防挤压），每行触控热区 `>= 52px`（`mobile-git-commit-row`）；顶部紧凑筛选条含分支分组 `AppSheet`（全部/本地/远程/Tag + 搜索 + 本地分支只读 Worktree 占用徽标 `mobile-git-worktree-badge`）、显示远程分支开关（`mobile-git-remotes-toggle`）、可展开搜索框（`mobile-git-search-input`）、底部增量加载更多（`mobile-git-load-more`）以及非 Git/加载/错/空仓/空搜索完整状态。
    - `web/src/domains/workspace/MobileGitCommitSheet.vue`（新建）：基于 `AppSheet`（`:open="active && open"`），展示提交主题、短/完整 SHA 与一键复制（`mobile-git-sheet-copy-sha`）、Ref 与 Worktree 只读徽标、Author/Committer/时间、完整 Body、可点击 Parent 跳转芯片（`mobile-git-sheet-parent-btn`）、Merge Commit `Parent 1 / Parent 2` 切换及复用只读移动端 `WorkspaceGitChangedFiles`（零右键菜单，触控行 `>= 44px`），点选文件发出 `open-commit-diff`。
    - `web/src/domains/workspace/WorkspaceGitChangedFiles.vue`：新增可选 `mobile?: boolean`（默认 `false`，桌面端零回归），移动端启用 `>= 44px` 触控行与流式高度。
  - 移动端工作区浏览器、全屏查看器与 RoomPage 闭环：
    - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`：扩展 `files | changes | history` 本地三态（不修改桌面 `WorkspaceSidebarMode`），工具栏新增 `mobile-ws-history-toggle`（图标 `History`），复用顶部多根 `AppSheet` 与 `usePullToRefresh`，在 `active` 因打开全屏查看器置 `false` 时保留 `history` 模式与提交选择状态，并在 `useBackHandler` 接入逐层返回。
    - `web/src/domains/workspace/MobileWorkspaceViewer.vue`：扩展 `MobileViewerEntry` 支持 `viewKind: "commit-diff"`（`commitSha`/`commitShortSha`/`parentSha`/`parentIndex`/`oldPath`），调用 `fetchWorkspaceGitCommitDiff` 并复用 `WorkspaceDiffView`（`:mobile="true"`、`:cache-key="entryKey"`、hunk 上下跳转、自动换行、重命名横幅、二进制/截断守卫），保持 `source`/`preview`/`diff`/图片预览零回归。
    - `web/src/domains/room/RoomPage.vue`（仅移动端区块）：对接 `MobileWorkspaceBrowser` 的 `@open-commit-diff` 至 `handleMobileOpenCommitDiff` → `openMobileViewer`。
    - `web/src/domains/workspace/index.ts`：导出 `MobileGitGraphList`、`MobileGitCommitSheet`、`MOBILE_GIT_GRAPH_GEOMETRY`、`MobileOpenCommitDiffPayload`。
  - 双语 i18n：`web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（新增 6 个 `workspace.mobile.*` 键，全量中英与回退对称）。
  - 配套 Vitest 单测（5 个文件）：`web/tests/domains/workspace/mobileGitGraph.test.ts`（新建，含移动端源码零 `postWorkspaceGit` 红线静态断言）、`web/tests/domains/workspace/mobileWorkspaceBrowser.test.ts`、`web/tests/domains/workspace/mobileWorkspaceViewer.test.ts`、`web/tests/domains/room/RoomPageMobileWorkspace.test.ts`（含 `commit-diff` → `MobileGitCommitSheet` → `history` → `files` 全链 `mobileBack` 测试）、`web/tests/i18n.test.ts`。
- **只读红线核验**：4 个移动端工作区组件零 `postWorkspaceGit*` 引用、零写操作按钮/菜单/弹窗（已写入单测防回归）。
- **质量门禁验证结果**（`D:/SourceCodes/mywork/conflua/web`）：
  - `pnpm run typecheck`（`vue-tsc --build`）：通过
  - `pnpm run lint`（`eslint .`）：通过
  - `pnpm run format`（`prettier --check .`）：通过
  - `pnpm run test`（`vitest run`）：**247/247 测试文件、1665/1665 用例全部通过**
