# Task / 子任务 S2T3：frontend-ui-workflow-dialogs

最后修改时间: 2027-01-02 16:35:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-full-workflow.md](../../intent/20270102-git-graph-full-workflow.md)
  - 总计划：[20270102-git-graph-full-workflow.md](../../plan/20270102-git-graph-full-workflow.md)（Rev 1，对应频道任务 `T9` / `0SQE84XA804AM`，父任务 `T6`）
- **交付目标与验收**：完成 `A03` 与 `A04`——将 Stage 2 的 Stash / Tag / Commit / Branch / Amend / Reset / Rebase / Revert / Continue / `--force-with-lease` / 多 Remote 交互全面落地到 PC 桌面端组件与中英 i18n，保持移动端零改动、零回归。
- **可写范围与前置依赖**：
  - 前置依赖：`S2T2`（`T8` / `0SQE812J807NK`）。
  - 可写文件范围（严禁触碰 `crates/` 与 `MobileWorkspace*.vue`）：
    - `web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue`（渲染 `isStash` 专用方框节点）
    - `web/src/domains/workspace/WorkspaceGitStashDialog.vue`（新建：Create Stash 弹窗含备注与 `--include-untracked`；也可复用或拆分 Create Branch from Stash / Rename Branch 弹窗）
    - `web/src/domains/workspace/WorkspaceGitTagDialog.vue`（新建：Add Tag 弹窗含轻量/附注切换、Tag 名校验、说明与推送选项）
    - `web/src/domains/workspace/WorkspaceGitResetDialog.vue`（新建：Reset Current Branch 弹窗含 `Soft / Mixed / Hard` 单选、未提交改动计数、`Hard` 高危红框警告与 `busyAgents` 警示）
    - `web/src/domains/workspace/WorkspaceGitConflictBanner.vue`（在 `Abort` 旁新增 `Continue` 按钮，冲突文件清零时可用，未清零时禁用并提示）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`
    - `web/src/domains/workspace/WorkspaceChangesList.vue`（新增 `Amend` 勾选框，勾选时拉取/预填最新 HEAD 提交信息并允许无新暂存改动直接修改提交说明）
    - `web/src/domains/workspace/WorkspaceEditorStage.vue`（渲染 `stash-diff` Tab，复用 `WorkspaceDiffView.vue`，显示 `stash@{N}` 来源标签）
    - `web/src/domains/workspace/workspaceI18n.ts`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/src/domains/workspace/index.ts`
    - 配套测试：`web/tests/domains/workspace/workspaceGitGraphView.test.ts`、`web/tests/domains/workspace/workspaceGitGraphActions.test.ts`、`web/tests/domains/workspace/workspaceChangesActions.test.ts`、`web/tests/domains/workspace/workspaceComponents.test.ts`、`web/tests/i18n.test.ts`
- **实施步骤与检查入口**：
  1. **Stash 节点、详情与右键操作闭环**：
     - `WorkspaceGitGraphSvgCell.vue` 为 `row.isStash` 渲染方框节点（带内框或实心圆角方块），保留虚线边与上方 `passThroughRails`。
     - `WorkspaceGitGraphView.vue` 工具栏增加「显示 Stash」开关（`data-testid="ws-gg-show-stashes"`，有 Stash 时附数量徽标）；开启时将每个 Stash 插入其 `parentSha` 对应提交行的紧上方（父提交不在已加载列表时归至列表顶部，`data-testid="ws-gg-stash-row"`，含 `stash@{N}` 徽标与消息）。
     - 点击 Stash 行选中并在详情区展示 Stash 头部信息与变更文件清单（复用 `WorkspaceGitChangedFiles.vue`，点击文件调用 `workspace.openStashDiff` 打开 `stash-diff` Tab）。
     - Uncommitted Changes 行右键菜单新增 `Stash Changes...`（`data-testid="ws-gg-menu-stash-push"`）打开 `WorkspaceGitStashDialog.vue`。
     - Stash 行右键菜单提供：`Apply Stash`、`Pop Stash`、`Create Branch from Stash...`（复用 `WorkspaceGitBranchDialog.vue` 或名称弹窗）、`Drop Stash`（破坏性确认）、`Copy Stash SHA`。
  2. **Tag 完整管理**：
     - Commit 行右键新增 `Add Tag...`（`data-testid="ws-gg-menu-add-tag"`）打开 `WorkspaceGitTagDialog.vue`（支持轻量/附注、Tag 名称前端校验、可选创建后推送与多 Remote 选择）。
     - Tag 徽标右键（识别 `[data-ref-full-name]` 的 `kind === "tag"`）：`View Tag Details`（调用 `fetchWorkspaceGitTagDetail` 在 `AppDialog` 展示 tagger / taggedAt / targetSha / 附注消息）、`Push Tag`（支持多 Remote）、`Delete Tag`（确认弹窗含可选勾选「同时删除远端 Tag」）、`Copy Tag Name`。
  3. **Commit & Branch 右键动作补齐 + 分级确认**：
     - Commit 右键新增：`Revert Commit`（非 Merge 提交可用）、`Merge Commit into Current Branch`（非 detached HEAD 可用）、`Checkout Commit (Detached)`、`Reset Current Branch to this Commit...`（打开 `WorkspaceGitResetDialog.vue`，`Hard` 标红提示未提交改动数与不可逆丢弃风险）、`Copy Full Commit Message`（若详情未加载则按需拉取完整 `subject + body` 或拼接复制）。
     - Branch 右键补齐：
       - 本地分支：`Rename Branch...`（复用或小弹窗，含前端分支名校验）、`Push Branch`（支持 `-u` 与多 Remote）、`Rebase Current Branch onto ...`（非 detached 且非当前分支可用）、`Force Delete Branch (-D)`（破坏性二次确认；且当安全 `-d` 返回 `workspace_git_branch_unmerged` 时，弹窗提供破坏性确认按钮直接引导执行 `force: true`）、`Copy Branch Name`；
       - 远端分支：`Rebase Current Branch onto ...`、`Delete Remote Branch`（破坏性二次确认）、`Copy Branch Name`。
     - Push 非 fast-forward 失败（`workspace_git_non_fast_forward`）：在错误弹窗中提供破坏性二次确认按钮「使用 `--force-with-lease` 安全强推」（明确提醒仅使用 `--force-with-lease` 并在有远端新提交时仍会被拒绝）。
  4. **左侧 `WorkspaceChangesList.vue` 支持 `Amend`**：
     - 在提交表单区增加 `Amend` 勾选框（`data-testid="ws-changes-amend-checkbox"`）；勾选时若当前草稿为空则自动通过 `fetchWorkspaceGitCommitDetail(roomId, { rootId, sha: group.headSha })` 拉取并预填最近一次提交完整消息（`subject` + `\n\n` + `body`）；`canCommit(group)` 在 `amend === true` 且无冲突且有 `headSha` 且提交说明非空时允许直接提交（即使 `staged.length === 0`）；提交调用 `postWorkspaceGitCommit(roomId, { rootId, message, amend })` 并在成功后重置 `amend = false` 并刷新变更与 Git Graph。
  5. **冲突横幅 `Continue` 与多 Remote 选择**：
     - `WorkspaceGitConflictBanner.vue` 新增 `Continue` 按钮（`data-testid="ws-gg-conflict-continue"`），当 `inProgressOp !== null` 显示；`conflictedFiles.length > 0` 时禁用并带 tooltip 提示，清零后可点击调用 `postWorkspaceGitContinue` 并三连刷新；
     - 当 `gitGraph.remotes.value.length > 1` 时，在工具栏或确认弹窗中允许显式选择目标 Remote（Fetch / Push / Push Branch / Push Tag），单 Remote 仓库零多余步骤。
  6. **`WorkspaceEditorStage.vue` 渲染 `stash-diff` Tab & 中英 i18n**：
     - `WorkspaceEditorStage.vue` 识别 `viewKind === "stash-diff"`，sub-bar 显示 `stash@{N}` 范围标签，正文复用 `WorkspaceDiffView.vue`（`originalLabel: Base (<parentShortSha>)`, `modifiedLabel: stash@{N}`）；
     - 补齐 `workspaceI18n.ts`、`zh-CN.ts`、`en.ts` 双语键（含 `@` 字面量转义 `{'@'}`！）并通过 `i18n.test.ts` 与全部组件交互测试；不做 `git commit`。
  7. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `d9ffafbf`，承接已核验的 `S2T2`）
- 实际变更与偏差（严格限定前端 PC 工作区与测试文件，零触碰 `crates/`、`RoomPage.vue` 与移动端 `MobileWorkspace*.vue`）：
  1. **Stash 节点、详情、弹窗与右键闭环**：
     - `web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue`：为 `row.isStash` 渲染圆角方框+内芯专用节点（`ws-git-node-stash`），保留虚线出边与 `passThroughRails`。
     - `web/src/domains/workspace/WorkspaceGitStashDialog.vue`（新建）：储藏备注与 `--include-untracked` 表单弹窗，支持 `busyAgents` 警示与服务端错误展开。
     - `web/src/domains/workspace/WorkspaceGitGraphView.vue` & `WorkspaceGitChangedFiles.vue`：工具栏新增「储藏」开关（`ws-gg-show-stashes` + 数量徽标 `ws-gg-stash-count`）；开启时按 `parentSha` 插入对应提交正上方（未加载则置顶），点击进入 Stash 详情面板复用 `WorkspaceGitChangedFiles`（`mode="stash"`）并调用 `workspace.openStashDiff` 打开 `stash-diff` Tab；Uncommitted 行右键新增 `Stash Changes...`，Stash 行右键提供 `Apply`、`Pop`、`Create Branch from Stash...`（复用 `WorkspaceGitBranchDialog` `mode="stash-branch"`）、`Drop`（破坏性确认）与 `Copy Stash SHA`。
  2. **Tag 完整管理**：
     - `web/src/domains/workspace/WorkspaceGitTagDialog.vue`（新建）：轻量/附注标签切换、必填标签名与条件必填附注说明校验（红星标 + 字段级 12px 红字 + `aria-invalid` + `data-field` 聚焦定位）、可选创建后推送与多 Remote 选择。
     - `WorkspaceGitGraphView.vue`：Commit 右键新增 `Add Tag...`；Tag 徽标右键（识别 `[data-ref-full-name]` 且 `kind === "tag"`）提供 `View Tag Details`（独立 `AbortController` + seq 调用 `fetchWorkspaceGitTagDetail` 于 `AppDialog` 展示）、`Push Tag`、`Delete Tag`（含「同时删除远端 Tag」勾选与多 Remote 选择）与 `Copy Tag Name`。
  3. **Commit & Branch 右键补齐 + 分级确认 + 多 Remote**：
     - `web/src/domains/workspace/WorkspaceGitResetDialog.vue`（新建）：`Soft / Mixed / Hard` 单选弹窗，选 `Hard` 展示高危红色警告（标明未提交文件数与不可逆风险）并切换确认按钮为破坏性样式，叠加 `busyAgents` 警示。
     - `web/src/domains/workspace/WorkspaceGitBranchDialog.vue`：向后兼容扩展 `mode?: "create" | "rename" | "stash-branch"` 与 `initialName?`，支持 Rename Branch（校验新旧名称不同）与从 Stash 创建分支。
     - `web/src/domains/workspace/WorkspaceGitActionConfirmDialog.vue`：向后兼容扩展可选 `checkboxLabel/checkboxChecked` 与 `remoteOptions/selectedRemote` 下拉。
     - `WorkspaceGitGraphView.vue`：Commit 右键补齐 `Revert`（禁用 Merge）、`Merge Commit`、`Checkout (Detached)`、`Reset...`、`Copy Full Commit Message`；本地分支右键补齐 `Rename`、`Push Branch`（`-u` + 多 Remote + 非快进 `--force-with-lease` 强确认）、`Rebase`、`Force Delete (-D)`（含安全 `-d` 遇 `workspace_git_branch_unmerged` 弹窗引导强删）、`Copy Branch Name`（HEAD 分支额外支持 Rename/Push/Copy）；远端分支右键补齐 `Rebase`、`Delete Remote Branch`（解析 `remote`/`branch` + 破坏性确认）、`Copy Branch Name`；Push 非快进失败提供破坏性二次确认「使用 `--force-with-lease` 安全强推」（绝无裸 `--force`）；多 Remote（`remotes.length > 1`）在 Fetch / Push / Push Branch / Push Tag / Delete Remote Tag 时提供目标 Remote 选择，单 Remote 保持一键零打扰。
  4. **左侧 `WorkspaceChangesList.vue` `Amend` 闭环**：
     - 新增 `Amend` 勾选框（`ws-changes-amend-checkbox`）；勾选且草稿为空时按需拉取 HEAD 提交详情预填 `subject` / `subject\n\nbody`（不覆盖已有草稿）；`amend=true` 且存在 `headSha`、无冲突、消息非空时允许 0 暂存直接修订提交，提交后重置 `amend = false` 并刷新变更与 Git Graph。
  5. **冲突横幅 `Continue` + `stash-diff` Tab + 中英 i18n & 测试**：
     - `web/src/domains/workspace/WorkspaceGitConflictBanner.vue`：新增 `Continue` 按钮（`ws-gg-conflict-continue`），存在冲突文件时禁用并提示，清零后调用 `postWorkspaceGitContinue` 并三连刷新。
     - `web/src/domains/workspace/WorkspaceEditorStage.vue` & `workspaceContextMenu.ts`：渲染 `stash-diff` Tab（复用 `WorkspaceDiffView`，显示 `Base (<parentShortSha>) → stash@{N}`）及右键菜单兼容。
     - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/workspace/index.ts`：补齐全部双语键与导出。
     - 配套测试：`workspaceGitGraphView.test.ts`、`workspaceGitGraphActions.test.ts`、`workspaceChangesActions.test.ts`、`workspaceComponents.test.ts`、`i18n.test.ts`。
  - 偏差：额外向后兼容微调 `WorkspaceGitBranchDialog.vue`、`WorkspaceGitActionConfirmDialog.vue`、`WorkspaceGitChangedFiles.vue`、`workspaceContextMenu.ts` 以复用既有弹窗/文件列表/Tab 菜单并避免重复样式；均符合总计划第 2 节架构设计。
- 检查结果（均在 `D:/SourceCodes/mywork/conflua/web` 下实跑通过）：
  - `pnpm run typecheck`（`vue-tsc --build`）：通过（0 errors）
  - `pnpm run lint`（`eslint .`）：通过（0 errors, 0 warnings）
  - `pnpm run format`（`prettier --check .`）：通过
  - `pnpm run test`（`vitest run`）：通过，`246/246` 测试文件、`1650/1650` 用例全绿（其中 `workspaceGitGraphView.test.ts` 9、`workspaceGitGraphActions.test.ts` 6、`workspaceChangesActions.test.ts` 3、`workspaceComponents.test.ts` 14、`i18n.test.ts` 5）
- 风险与阻塞：无（尚未在真实浏览器 + 隔离后端执行 E2E 集成测试，留待 `S2T4` 联调验收）。
