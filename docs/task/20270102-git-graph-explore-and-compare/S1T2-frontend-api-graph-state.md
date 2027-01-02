# Task / 子任务 S1T2：frontend-api-graph-state

最后修改时间: 2027-01-02 15:40:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-explore-and-compare.md](../../intent/20270102-git-graph-explore-and-compare.md)
  - 总计划：[20270102-git-graph-explore-and-compare.md](../../plan/20270102-git-graph-explore-and-compare.md)（Rev 1，对应频道任务 `T3` / `0SQDVR31006ES`，父任务 `T1`）
- **交付目标与验收**：完成 `A02`——按总计划锁定契约补齐前端 API 强类型与运行时守卫、Uncommitted 虚线泳道布局与变更文件树纯函数、`useWorkspaceGitGraph.ts` 增强状态机、`useWorkspaceMultiRoot.ts` 扩展 Tab 模型及全套 Vitest 单测。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `S1T1` 并行实施）。
  - 可写文件范围（仅限前端非视图底座与测试，严禁触碰 `crates/` 与移动端组件）：
    - `web/src/services/workspaceFilesApi.ts`
    - `web/src/domains/workspace/workspacePaths.ts`
    - `web/src/domains/workspace/gitGraphLayout.ts`
    - `web/src/domains/workspace/gitFileTree.ts`（新建：变更文件树纯函数，自动折叠单目录链）
    - `web/src/domains/workspace/useWorkspaceGitGraph.ts`
    - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`
    - `web/src/domains/workspace/index.ts`
    - 配套测试：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/gitGraphLayout.test.ts`、`web/tests/domains/workspace/gitFileTree.test.ts`（新建）、`web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`、`web/tests/domains/workspace/useWorkspaceMultiRoot.test.ts`
- **实施步骤与检查入口**：
  1. **扩展 `workspaceFilesApi.ts`**：
     - 扩展 `FetchWorkspaceGitLogOptions` 支持 `branches?: readonly string[]`、`order?: WorkspaceGitLogOrder`（`"topo" | "date" | "author-date"`）、`firstParent?: boolean`、`author?: string`、`path?: string`（发请求时 `branches` 以逗号拼接，仍兼容旧 `branch`）。
     - 扩展 `WorkspaceGitCommitDetailResponse`（向后兼容新增 `parentIndex?: number`、`parentSha?: string | null`）与 `FetchWorkspaceGitCommitDetailOptions`（`parentIndex?: number`）；扩展 `WorkspaceGitCommitDiffResponse`（`parentIndex?: number`）与 `FetchWorkspaceGitCommitDiffOptions`（`parentIndex?: number`）。
     - 新增 `WorkspaceGitCommitFileResponse` + `fetchWorkspaceGitCommitFile`。
     - 新增 `WorkspaceGitCompareResponse` + `fetchWorkspaceGitCompare`（`base`, `head` 支持 SHA 或 `"WORKING"`）与 `WorkspaceGitCompareDiffResponse` + `fetchWorkspaceGitCompareDiff`。
     - 所有新增字段与接口均补齐严格运行时守卫（`ensureContract`）。
  2. **扩展 `gitGraphLayout.ts` 与新建 `gitFileTree.ts`**：
     - `gitGraphLayout.ts` 新增纯函数 `buildUncommittedGraphRowLayout(headLane, headColorIndex, maxLanes)`：生成置顶虚拟行（`isUncommitted: true`、从节点向下到 `headLane` 的虚线出边 `dashed: true`），不破坏既有分页增量续算。
     - `gitFileTree.ts` 实现 `buildGitChangedFileTree(files, filterQuery?)`：
       - 支持按文件路径大小写不敏感子串过滤；
       - 构建目录与文件树，自动将仅包含单个子目录（且无直接文件）的目录节点折叠为压缩路径（如 `crates/conflua-workspace/src`）；
       - 目录优先于文件、同类按名称不区分大小写稳定排序，返回可折叠节点列表及汇总统计。
  3. **升级 `useWorkspaceGitGraph.ts`**：
     - 多分支筛选 `selectedBranches: Ref<string[]>`（保留向后兼容 `selectedBranch` computed 与 `setBranch(branch | null)`，新增 `setBranches(branches)` / `toggleBranch(branch)` / `clearBranches()`）；
     - 新增 `commitOrder`（`"topo" | "date" | "author-date"`）、`firstParent`（`boolean`）、`authorQuery` / `activeAuthorQuery`（防抖）、`pathFilter` / `activePathFilter`（支持 `setPathFilter(path)` 与 `clearPathFilter()`）；
     - Commit 详情支持 `selectedParentIndex` 与 `selectCommitParentIndex(index)`（缓存 key 纳入 `parentIndex`）；
     - 新增双提交对比状态机：
       - `compareTarget: Ref<GitGraphCompareTarget | null>`（`{ baseSha: string; headSha: string | null; headIsWorking: boolean }`，以及单选待对比锚点 `compareAnchorSha: Ref<string | null>`）；
       - `compareDetail`、`compareLoading`、`compareError` + `AbortController` + `compareRequestSeq` 防竞态；
       - 方法：`startCompare(baseSha, headSha, options?)`、`toggleCompareCommit(sha)`、`compareWithWorking(baseSha)`、`swapCompareDirection()`、`clearCompare()`；
       - 选中未提交行支持 `uncommittedSelected: Ref<boolean>`（与 `selectedCommitSha` / `compareTarget` 互斥切换）。
     - 切房/切根时统一中止并清理 compare/detail/log 请求。
  4. **扩展 `workspacePaths.ts` & `useWorkspaceMultiRoot.ts`**：
     - `WorkspaceTabViewKind` 扩展 `"commit-file"` 与 `"commit-compare-diff"`；新增 `makeCommitFileTabKey(rootId, commitSha, path)` 与 `makeCommitCompareDiffTabKey(rootId, baseSha, headKey, path)`；
     - `WorkspaceTab` 扩展 `commitFileData?: WorkspaceGitCommitFileResponse | null`、`compareDiffData?: WorkspaceGitCompareDiffResponse | null`、`commitParentIndex?: number`、`compareBaseSha?: string`、`compareBaseShortSha?: string`、`compareHeadSha?: string | null`、`compareHeadShortSha?: string`、`compareHeadIsWorking?: boolean`；
     - `openCommitDiff` 兼容可选 `parentIndex?: number`（key 区分非 0 `parentIndex`）；新增 `openCommitFile`、`openCommitCompareDiff`、`openGitGraphForPath(rootId, path)`（通过响应式 `gitGraphNavigationRequest` 通知 `WorkspaceGitGraphView` 切根并应用单文件历史筛选）。
  5. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `15909926`，未执行 `git commit`）
- 实际变更与偏差：无范围外改动，零偏差严格对齐总计划第 1 节锁定契约；涉及 12 个前端文件（含 2 个新建）：
  - `web/src/services/workspaceFilesApi.ts`：新增 `WorkspaceGitLogOrder`、`WORKSPACE_GIT_COMPARE_WORKING`、`WorkspaceGitCommitFileResponse`、`WorkspaceGitCompareResponse`、`WorkspaceGitCompareDiffResponse` 及对应 `fetchWorkspaceGitCommitFile`、`fetchWorkspaceGitCompare`、`fetchWorkspaceGitCompareDiff`；扩展 `fetchWorkspaceGitLog`（`branches` / `order` / `firstParent` / `author` / `path`，兼容旧 `branch`）、`fetchWorkspaceGitCommitDetail` & `fetchWorkspaceGitCommitDiff`（`parentIndex` 请求参数与向后兼容响应字段 `parentIndex` / `parentSha`），全部补齐 `ensureContract` 守卫与前置参数校验。
  - `web/src/domains/workspace/workspacePaths.ts`：扩展 `WorkspaceTabViewKind`（`+ "commit-file" | "commit-compare-diff"`），扩展 `makeCommitDiffTabKey` 兼容区分非 0 `parentIndex`，新增 `makeCommitFileTabKey` 与 `makeCommitCompareDiffTabKey`。
  - `web/src/domains/workspace/gitGraphLayout.ts`：新增 `GIT_GRAPH_UNCOMMITTED_SHA`、`GitGraphEdge.dashed`、`GitGraphRowLayout.isUncommitted` 与纯函数 `buildUncommittedGraphRowLayout(headLane, headColorIndex, maxLanes, options?)`，保持既有 DAG 分页续算零变化。
  - `web/src/domains/workspace/gitFileTree.ts`（新建）：零 Vue 依赖纯函数 `buildGitChangedFileTree` 与 `flattenGitChangedFileTree`，支持单目录链自动折叠、目录优先与大小写不敏感稳定排序、按路径与重命名 `oldPath` 过滤及统计汇总。
  - `web/src/domains/workspace/useWorkspaceGitGraph.ts`：升级多分支（保留向后兼容 `selectedBranch` / `setBranch`，新增 `selectedBranches` / `setBranches` / `toggleBranch` / `clearBranches`）、`commitOrder`、`firstParent`、防抖 `authorQuery`、`pathFilter` / `applyFileHistoryFilter`、`selectedParentIndex` / `selectCommitParentIndex`（按 `(room, root, sha, parentIndex)` 隔离缓存）、双提交/工作区对比状态机（`compareTarget` / `compareAnchorSha` / `startCompare` / `compareWithWorking` / `toggleCompareCommit` / `swapCompareDirection` / `clearCompare`，独立 `AbortController` + `compareRequestSeq` 防竞态）与互斥 `uncommittedSelected`。
  - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`：扩展 `WorkspaceTab` 可选字段（向后兼容既有测试构造），`openCommitDiff` 支持 `parentIndex`，新增 `openCommitFile`、`openCommitCompareDiff`、`openGitGraphForPath` 与 `gitGraphNavigationRequest` / `clearGitGraphNavigationRequest`。
  - `web/src/domains/workspace/index.ts`：补齐全部新增纯函数与类型导出。
  - 配套 Vitest 单测：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/gitGraphLayout.test.ts`、`web/tests/domains/workspace/gitFileTree.test.ts`（新建）、`web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`、`web/tests/domains/workspace/useWorkspaceMultiRoot.test.ts`。
- 检查结果（2027-01-02）：
  - `cd web && pnpm run typecheck`：通过（`vue-tsc --build`，0 错误）
  - `cd web && pnpm run lint`：通过（`eslint .`，0 错误）
  - `cd web && pnpm run format`：通过（`prettier --check .`，All matched files use Prettier code style）
  - `cd web && pnpm run test`：通过（`vitest run`，246 个测试文件 / 1633 个用例全绿，较基线净增 1 个测试文件、13 个单测用例）
- 风险与阻塞：无
