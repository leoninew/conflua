# Task / 子任务 S2T2：frontend-api-stash-state

最后修改时间: 2027-01-02 16:34:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-full-workflow.md](../../intent/20270102-git-graph-full-workflow.md)
  - 总计划：[20270102-git-graph-full-workflow.md](../../plan/20270102-git-graph-full-workflow.md)（Rev 1，对应频道任务 `T8` / `0SQE812J807NK`，父任务 `T6`）
- **交付目标与验收**：完成 `A02`——按总计划锁定契约补齐 Stage 2 全部前端 API 强类型与守卫、Stash 泳道几何模型、`useWorkspaceGitGraph.ts` Stash/Remotes 状态机、`useWorkspaceMultiRoot.ts` `stash-diff` Tab 及配套 Vitest 单测。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `S2T1` 并行实施）。
  - 可写文件范围（仅限前端非视图底座与测试，严禁触碰 `crates/` 与移动端组件）：
    - `web/src/services/workspaceFilesApi.ts`
    - `web/src/domains/workspace/workspacePaths.ts`
    - `web/src/domains/workspace/gitGraphLayout.ts`
    - `web/src/domains/workspace/useWorkspaceGitGraph.ts`
    - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`
    - `web/src/domains/workspace/index.ts`
    - 配套测试：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/gitGraphLayout.test.ts`、`web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`、`web/tests/domains/workspace/useWorkspaceMultiRoot.test.ts`
- **实施步骤与检查入口**：
  1. **扩展 `workspaceFilesApi.ts`**：
     - 只读接口与运行时守卫：`fetchWorkspaceGitRemotes`、`fetchWorkspaceGitStashes`、`fetchWorkspaceGitStashDetail`、`fetchWorkspaceGitStashDiff`、`fetchWorkspaceGitTagDetail`（`GET /git/tag?root_id=&name=`）。
     - 写接口扩展（向后兼容）：`postWorkspaceGitCommit`（`amend?: boolean`）、`postWorkspaceGitCheckout`（`detach?: boolean`）、`postWorkspaceGitDeleteBranch`（`force?: boolean`）、`postWorkspaceGitPush`（`forceWithLease?: boolean`）。
     - 新增写接口：`postWorkspaceGitStashPush`、`postWorkspaceGitStashApply`、`postWorkspaceGitStashPop`、`postWorkspaceGitStashDrop`、`postWorkspaceGitStashBranch`、`postWorkspaceGitCreateTag`、`postWorkspaceGitDeleteTag`、`postWorkspaceGitPushTag`、`postWorkspaceGitRenameBranch`、`postWorkspaceGitPushBranch`、`postWorkspaceGitDeleteRemoteBranch`、`postWorkspaceGitRevert`、`postWorkspaceGitRebase`、`postWorkspaceGitReset`（`mode: "soft" | "mixed" | "hard"`）、`postWorkspaceGitContinue`。
     - 凡可能访问远端的接口（`postWorkspaceGitCreateTag`、`postWorkspaceGitDeleteTag`、`postWorkspaceGitPushTag`、`postWorkspaceGitPushBranch`、`postWorkspaceGitDeleteRemoteBranch` 以及既有 `fetch`/`pull`/`push`）均传 `timeout: HTTP_TIMEOUT_MS.runtime`（60s）。
  2. **扩展 `gitGraphLayout.ts`**：
     - 扩展 `GitGraphRowLayout` 可选字段 `isStash?: boolean`；
     - 新增纯函数 `buildStashGraphRowLayout(parentLane, parentColorIndex, maxLanes, options?: { sha?: string; parentSha?: string; passThroughRails?: readonly GitGraphRail[] })`：生成带虚线出边连至父提交泳道的 Stash 行布局（保留上方穿过的 `passThroughRails` 避免折断经过父提交上方的其他分支线！）。
  3. **升级 `useWorkspaceGitGraph.ts`**：
     - 新增状态：`remotes`、`remotesLoading`、`stashes`、`stashesLoading`、`showStashes`（默认 `true`）、`selectedStashIndex`、`stashDetail`、`stashDetailLoading`、`stashDetailError`；
     - 加载与防竞态：`loadRemotes()`、`loadStashes()`（在 `loadCurrentRootData` 与 `refresh` 中并行拉取，失败不阻塞主 log 显示）、`selectStash(index | null)`、`loadStashDetail(index, force?)`（独立 `AbortController` + `stashDetailRequestSeq`，与 `selectedCommitSha` / `compareTarget` / `uncommittedSelected` 互斥切换）、`setShowStashes(bool)`；
     - 切房/切根时统一中止并重置 remotes / stashes / stashDetail 状态；
     - 保留既有全部导出 100% 向后兼容。
  4. **扩展 `workspacePaths.ts` & `useWorkspaceMultiRoot.ts`**：
     - `WorkspaceTabViewKind` 扩展 `"stash-diff"`；新增 `makeStashDiffTabKey(rootId, stashIndex, path)`；
     - `WorkspaceTab` 扩展 `stashIndex?: number`、`stashSelector?: string`、`stashDiffData?: WorkspaceGitStashDiffResponse | null`；
     - 新增 `openStashDiff(rootId, stashIndex, path, options?: { oldPath?: string | null; selector?: string })` 并在 `loadTabContent` 中调用 `fetchWorkspaceGitStashDiff`。
  5. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `d9ffafbf`）
- 实际变更与偏差（严格限定于 S2T2 10 个前端文件，零触碰 `crates/` 与移动端 `MobileWorkspace*.vue`）：
  1. `web/src/services/workspaceFilesApi.ts`：
     - 新增 5 个只读 GET 接口及严格运行时守卫（`ensureContract`）：`fetchWorkspaceGitRemotes`、`fetchWorkspaceGitStashes`、`fetchWorkspaceGitStashDetail`（客户端校验 `index` 为 `0..=999` 整数）、`fetchWorkspaceGitStashDiff`、`fetchWorkspaceGitTagDetail`（`GET /git/tag?root_id=&name=` 支持含 `/` 的 Tag 名）。
     - 向后兼容扩展 4 个写 POST 接口：`postWorkspaceGitCommit`（`amend?: boolean`）、`postWorkspaceGitCheckout`（`detach?: boolean`）、`postWorkspaceGitDeleteBranch`（`force?: boolean`）、`postWorkspaceGitPush`（`forceWithLease?: boolean`，不提供裸 `force`）。
     - 新增 15 个写 POST 接口：`postWorkspaceGitStashPush` / `Apply` / `Pop` / `Drop` / `Branch`、`postWorkspaceGitCreateTag`（`annotated: true` 校验非空 `message`）/ `DeleteTag` / `PushTag`、`postWorkspaceGitRenameBranch` / `PushBranch` / `DeleteRemoteBranch`、`postWorkspaceGitRevert` / `Rebase` / `Reset`（校验 `"soft" | "mixed" | "hard"`）/ `Continue`；全部可能访问远端的 POST（`CreateTag`、`DeleteTag`、`PushTag`、`PushBranch`、`DeleteRemoteBranch` 及既有 `Fetch`/`Pull`/`Push`）均显式传 `timeout: HTTP_TIMEOUT_MS.runtime`。
  2. `web/src/domains/workspace/workspacePaths.ts`：`WorkspaceTabViewKind` 扩展 `"stash-diff"`；新增 `makeStashDiffTabKey(rootId, stashIndex, path)`。
  3. `web/src/domains/workspace/gitGraphLayout.ts`：新增 `GIT_GRAPH_STASH_PREFIX`、`GitGraphRowLayout.isStash?: boolean`、`collectIncomingRailsForRow` 与 `buildStashGraphRowLayout`（保留传入 `passThroughRails` 不折断其他分支线，父泳道被占时自动分配空泳道并以虚线贝塞尔边连回父泳道；既有 `appendGitGraphLayout` 零回归）。
  4. `web/src/domains/workspace/useWorkspaceGitGraph.ts`：接入 `remotes` / `remotesLoading` / `remotesError`、`stashes` / `stashesLoading` / `stashesError`、`showStashes`（默认 `true`）、`selectedStashIndex` / `selectedStash` / `stashDetail` / `stashDetailLoading` / `stashDetailError` 与 `loadRemotes` / `loadStashes` / `loadStashDetail` / `selectStash` / `setShowStashes`；独立 `AbortController` + seq 防竞态，`remotes`/`stashes` 失败不阻塞主图谱，与 Commit/Compare/Uncommitted 选中态互斥，刷新丢弃已消失 Stash，切根/切房/销毁统一中止并重置；保留全部既有导出 100% 向后兼容。
  5. `web/src/domains/workspace/useWorkspaceMultiRoot.ts` & `web/src/domains/workspace/index.ts`：`WorkspaceTab` 扩展 `stashIndex?` / `stashSelector?` / `stashDiffData?`，新增 `openStashDiff` 并在 `loadTabContent` 接入 `fetchWorkspaceGitStashDiff`（含取消与去重防竞态）；`index.ts` 补齐对应导出。
  6. 配套 Vitest 单测：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/gitGraphLayout.test.ts`、`web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`、`web/tests/domains/workspace/useWorkspaceMultiRoot.test.ts`。
  - 偏差：无。
- 检查结果（均在 `D:/SourceCodes/mywork/conflua/web` 下实跑通过）：
  - `pnpm run typecheck`（`vue-tsc --build`）：通过（0 errors）
  - `pnpm run lint`（`eslint .`）：通过（0 errors, 0 warnings）
  - `pnpm run format`（`prettier --check .`）：通过
  - `pnpm run test`（`vitest run`）：通过，`246/246` 测试文件、`1646/1646` 用例全绿（其中 `workspaceFilesApi.test.ts` 16、`gitGraphLayout.test.ts` 9、`useWorkspaceGitGraph.test.ts` 16、`useWorkspaceMultiRoot.test.ts` 12）
- 风险与阻塞：无（已就绪，待主责验收放行后推进 `S2T3`）。
