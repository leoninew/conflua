# Task / 子任务 P1T2：frontend-api-and-svg-layout

最后修改时间: 2027-01-01 22:13:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（Rev 1，对应频道任务 `T3` / `0SQ68SMG006WK`）
- **交付目标与验收**：完成 `A02`，在前端补齐 4 个只读 Git Graph API 的强类型与运行时契约守卫，实现纯 TS SVG 泳道布局引擎（支持增量分页续算）以及多根/筛选/分页/取消防竞态 composable，并补齐充分的 Vitest 单元测试。
- **可写范围与前置依赖**：
  - 前置依赖：无（严格遵循总计划第 1 节锁定契约，与 `P1-T1` 并行，零文件重叠）。
  - 可写文件范围（仅限前端 service、纯 TS 布局模块、composable 与对应单测；**本任务不改动 `WorkspaceEditorStage.vue`、`WorkspaceDiffView.vue`、`useWorkspaceMultiRoot.ts`、`workspacePaths.ts` 与 `i18n/`**，留给 `P1-T3`/`P1-T4`）：
    - `web/src/services/workspaceFilesApi.ts`
    - `web/src/domains/workspace/gitGraphLayout.ts`（新建）
    - `web/src/domains/workspace/useWorkspaceGitGraph.ts`（新建）
    - `web/src/domains/workspace/index.ts`（导出新增类型与函数）
    - `web/tests/services/workspaceFilesApi.test.ts`
    - `web/tests/domains/workspace/gitGraphLayout.test.ts`（新建）
    - `web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`（新建）
- **实施步骤与检查入口**：
  1. 在 `web/src/services/workspaceFilesApi.ts` 补齐强类型与运行时守卫：`fetchWorkspaceGitRefs`、`fetchWorkspaceGitLog`、`fetchWorkspaceGitCommitDetail`、`fetchWorkspaceGitCommitDiff`，查询参数名与 JSON 字段严格匹配总计划第 1.2 节（`root_id`、`branch`、`include_remotes`、`q`、`limit`、`skip`、`path`、`old_path`），并支持 `AbortSignal` 与远端 peer proxy 路由。
  2. 新建纯 TS 模块 `web/src/domains/workspace/gitGraphLayout.ts`（零 Vue/DOM 依赖）：
     - 提供 `GIT_GRAPH_PALETTE_SIZE`（>= 8 种高区分度轨道色槽位索引）、`createGitGraphLayoutState()`、`appendGitGraphLayout(state, commits)` 与 `computeGitGraphLayout(commits)`；
     - 为每一行计算：`sha`、`rowIndex`、`lane`、`colorIndex`、`isHead`、`isMerge`、`isRoot`、`laneCount`（含当前行与累计 `maxLanes`）、贯穿竖线（`passThroughRails`）、合入当前节点的曲线（`incomingCurves`）、连向各父节点的曲线/竖线（`outgoingEdges`）与可供 SVG 直接渲染的坐标/路径辅助函数；
     - 严格覆盖：线性提交、分叉与合流、Merge（含 2 父与 3+ Octopus Merge）、根提交、多根/孤儿无交集历史、HEAD 标记、空列表，以及分 2~3 页增量调用 `appendGitGraphLayout` 与一次性全量 `computeGitGraphLayout` 结果完全一致（已渲染行零抖动）。
  3. 新建 `web/src/domains/workspace/useWorkspaceGitGraph.ts`：
     - 接收 `{ roomId, roots, activeChannelId?, pageSize?, searchDebounceMs?, autoLoad? }`；
     - 管理多根默认选中（优先当前频道 Worktree，其次 `main`，若当前选中根消失自动回退）、refs 加载、branch 筛选、`includeRemotes`（默认 `true`）、防抖关键词搜索、增量分页 `loadMore()`、刷新 `refresh()`、选中提交与 `commitDetail` 懒加载/缓存；
     - 使用独立 `AbortController` + 单调 `requestSeq` 防竞态，确保切换房间/根/分支/关键词或组件销毁（`onScopeDispose`）时取消在途请求并丢弃过期响应。
  4. 补齐 Vitest 单测覆盖上述全部路径与边界用例。
  5. 必跑检查：
     - `cd web && pnpm run typecheck`
     - `cd web && pnpm run lint`
     - `cd web && pnpm run format`
     - `cd web && pnpm run test`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `d571d62c`）
- 实际变更与偏差：
  - `web/src/services/workspaceFilesApi.ts`：新增 `WorkspaceGitRefKind`、`WorkspaceGitRef`、`WorkspaceGitRefsResponse`、`WorkspaceGitCommitRef`、`WorkspaceGitCommit`、`WorkspaceGitLogResponse`、`WorkspaceGitCommitFile`、`WorkspaceGitCommitStats`、`WorkspaceGitCommitDetailResponse`、`WorkspaceGitCommitDiffResponse` 及请求选项类型；补齐运行时契约守卫（含 `isNonNegativeInteger`、`isGitRefKind`、`isNullableString`、`isNullableFiniteNumber`）与 4 个纯 `GET` 函数（`fetchWorkspaceGitRefs`、`fetchWorkspaceGitLog`、`fetchWorkspaceGitCommitDetail`、`fetchWorkspaceGitCommitDiff`），严格匹配总计划第 1.2 节查询参数（`root_id`、`branch`、`include_remotes`、`q`、`limit`、`skip`、`path`、`old_path`），复用 `workspaceBaseUrl` + `apiClient`（自动兼容远端 peer proxy）并透传 `AbortSignal`。注：`WorkspaceGitCommitFile.insertions/deletions` 设为 `number | null`（与现有 `WorkspaceChangedFile` 对齐，兼容二进制文件 numstat `-` 为 `null` 或 `0`）。
  - `web/src/domains/workspace/gitGraphLayout.ts`（新建）：纯 TypeScript 实现（零 Vue/DOM/三方图库依赖）；导出 `GIT_GRAPH_PALETTE_SIZE = 10`、`GIT_GRAPH_DEFAULT_GEOMETRY`、`createGitGraphLayoutState()`、`appendGitGraphLayout(state, commits)`、`computeGitGraphLayout(commits)` 以及 SVG 坐标/路径辅助函数（`gitGraphLaneCenterX`、`gitGraphNodeCenterY`、`gitGraphRowSvgWidth`、`buildGitGraphPassThroughPath`、`buildGitGraphIncomingPath`、`buildGitGraphOutgoingPath`）。单遍流式开放轨道表（`activeLanes`）保持行间 `(lane, colorIndex)` 无缝连续，支持分叉/合流平滑三次贝塞尔曲线、HEAD 空心标记、Merge（含 3+ Octopus Merge）与根提交区分、孤儿多根历史与重复父 SHA 去重；分页增量续算不修改已渲染行对象，与全量一次性计算完全一致。
  - `web/src/domains/workspace/useWorkspaceGitGraph.ts`（新建）：实现多根默认选中（优先当前频道 Worktree，其次 `main`，再首个 Git 仓库；当前根消失自动回退；手动 `selectRoot` 固定根直到切房或根消失；非 Git 根清空旧数据并跳过 Git 请求）、refs 分类加载（`localBranches`/`remoteBranches`/`tags`）、`branch` / `includeRemotes`（默认 `true`）/ 防抖关键词搜索、增量分页 `loadMore()`（SHA 去重、并发去重、保留既有行引用、失败保留已加载行）、`refresh()`、`selectCommit` / `loadCommitDetail`（按 `(roomId, rootId, sha)` 有界缓存 100 条并在 `refresh()` 失效重载），独立 `AbortController` + 单调 `requestSeq` 防竞态，并在 `onScopeDispose` 中清理定时器和所有在途请求。
  - `web/src/domains/workspace/index.ts`：统一导出 `gitGraphLayout.ts` 与 `useWorkspaceGitGraph.ts` 新增常量、函数与类型。
  - `web/tests/services/workspaceFilesApi.test.ts`：新增 3 个测试（共 8 个用例），覆盖 4 个 Git GET 契约、可选空参省略与默认 `root_id`、根提交 `parentSha: null`、远端 peer proxy 路由、空白 `sha`/畸形载荷 `contract_mismatch` 与后端 `422 workspace_git_invalid_ref` 透传。
  - `web/tests/domains/workspace/gitGraphLayout.test.ts`（新建，7 个用例）：覆盖调色板与空输入、线性/HEAD/Root、分叉合流（含两种拓扑流式顺序）与行间连续性不变量、Octopus Merge 与重复父去重、孤儿多根与色槽回绕、多页增量续算等价性及已渲染行不可变性、SVG 坐标与三次贝塞尔路径辅助函数。
  - `web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`（新建，8 个用例）：覆盖多根优先级/非 Git 根/消失回退/手动固定、refs 分类与筛选/防抖搜索、增量分页去重与并发/失败恢复、详情缓存与跨根隔离/刷新失效/切换竞态中止、切房与 `onScopeDispose` 清理、新 `loadLog()` 中止在途 `loadMore()`、防抖窗口内 `refresh()`/自动切根刷新及等价关键词跳过、同一 `rootId` 的 `isGitRepo`/`path` 变化清理与重载。
  - 复审修复（对应 `messageSeq: 10`）：
    1. `refresh()`、`watch(activeRoots)`（`!nextRoot` 回退与 `nextRoot` 上下文变更重载）及 `watch(activeChannelId)`（自动切根）统一补齐 `clearSearchTimer(); activeSearchQuery.value = searchQuery.value.trim();`，避免防抖窗口内切根/刷新仍使用旧关键词或延迟二次触发。
    2. `currentContextKey` 纳入 `root.isGitRepo` 与 `root.path`（`${roomId}\0${root.rootId}\0${root.isGitRepo ? "1" : "0"}\0${root.path}`），并在 `loadRefs()` / `loadLog()` 启动时同步记录 `lastLoadedContextKey`；`watch(activeRoots)` 检测到同一 `rootId` 变更时，非 Git 根立即清理 `detailState`/`detailCache`/`refs`/`log` 并更新 key（无视 `autoLoad`），恢复 Git 或 `path` 变化时清理旧数据并在 `autoLoad !== false` 时自动重载（否则置 `lastLoadedContextKey = null`）；`loadCurrentRootData()` 在非 Git 根时也同步 `clearDetailState()`。
    3. `setSearchQuery` 在 `clearSearchTimer()` 后若 `trimmed === activeSearchQuery.value` 直接返回，跳过等价关键词冗余请求（清空为 `""` 且原值非空时仍立即触发刷新）。
  - 边界遵循：未触及 `crates/`、`WorkspaceEditorStage.vue`、`WorkspaceDiffView.vue`、`useWorkspaceMultiRoot.ts`、`workspacePaths.ts`、`i18n/`；未执行 `git commit`。
  - 环境说明：新 Worktree 初始缺少 `web/node_modules`，执行 `pnpm install --frozen-lockfile`（复用本地 store 353 包，未改 `pnpm-lock.yaml`）后完成全部检查。
- 检查结果（均已实跑通过，零警告）：
  - `cd web && pnpm run typecheck` -> PASS（exit 0，零错误）
  - `cd web && pnpm run lint` -> PASS（exit 0，零错误/零警告）
  - `cd web && pnpm run format` -> PASS（`All matched files use Prettier code style!`）
  - `cd web && pnpm run test -- --reporter=default --silent=false --no-color` -> PASS（`212 passed (212)`，`1449 passed (1449)`，19.55s，零 warnings/stderr；其中 `workspaceFilesApi.test.ts` 8 passed、`gitGraphLayout.test.ts` 7 passed、`useWorkspaceGitGraph.test.ts` 8 passed）
  - `git diff --check -- web/` -> PASS（exit 0）
- 风险与阻塞：无。
