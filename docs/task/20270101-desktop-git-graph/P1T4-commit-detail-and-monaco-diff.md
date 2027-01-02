# Task / 子任务 P1T4：commit-detail-and-monaco-diff

最后修改时间: 2027-01-01 22:32:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（Rev 1，对应频道任务 `T5` / `0SQ68VAJR06ST`）
- **交付目标与验收**：完成 `A04` 及第一阶段全链路验收收口——点选 Commit 行展示完整详情面板（完整消息、作者/提交者与时间、Parent SHA 跳转定位、变更文件清单与增删统计），点选文件以独立 Commit Diff Tab 打开并直接复用现有 `WorkspaceDiffView.vue`（Monaco `DiffEditor`）；完成阶段一全链路审查、质量门禁复验与验证文档归档。
- **可写范围与前置依赖**：
  - 前置依赖：`P1-T1`（`T2`）与 `P1-T3`（`T4`）均经 `验收审查` 通过后启动。
  - 可写文件范围：
    - `web/src/domains/workspace/workspacePaths.ts`（扩展 `WorkspaceTabViewKind` 支持 `"commit-diff"` 及对应 Tab Key 构造）
    - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`（新增 `openCommitDiff(...)` 与 Commit Diff 加载/刷新/缓存/取消逻辑）
    - `web/src/domains/workspace/WorkspaceDiffView.vue`（扩展可选 `originalLabel` / `modifiedLabel` props，缺省行为 100% 保持现网兼容）
    - `web/src/domains/workspace/WorkspaceEditorStage.vue`（接入 `commit-diff` Tab 渲染、顶部子栏统计/Side-by-side & Inline 切换/变更块跳转/二进制与截断守卫，复用 `WorkspaceDiffView.vue`）
    - `web/src/domains/workspace/WorkspaceGitCommitDetail.vue`（新建：Commit 详情面板，含可关闭头部、完整 SHA 复制、作者/提交者、时间、完整 body、Parent SHA 点击跳转、变更文件树/列表及状态/增删数/重命名展示）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`（集成行选中态、详情面板联动、Parent 跳转滚动定位、点击变更文件触发 `open-commit-diff`）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/src/domains/workspace/index.ts`
    - 配套测试：`web/tests/domains/workspace/` 下 Commit 详情与 Commit Diff Tab 集成测试
- **实施步骤与检查入口**：
  1. 在 `useWorkspaceMultiRoot.ts` 与 `workspacePaths.ts` 新增 `commit-diff` Tab 类型（携带 `commitSha`、`commitShortSha`、`oldPath` 与 `commitDiffData`），调用 `fetchWorkspaceGitCommitDiff` 加载并复用现有 Tab 取消/防竞态/刷新生命周期。
  2. 在 `WorkspaceDiffView.vue` 增加向后兼容的可选 `originalLabel` / `modifiedLabel` props，在 `WorkspaceEditorStage.vue` 中为 `commit-diff` Tab 复用 `WorkspaceDiffView.vue`（左侧展示 `Parent (<parentShortSha>)` 或无父态，右侧展示 `Commit (<shortSha>)`；支持查看当前工作区对应源文件若仍存在、支持二进制与截断守卫）。
  3. 实现 `WorkspaceGitCommitDetail.vue` 并与 `WorkspaceGitGraphView.vue` 联动：点选任意 Commit 行即展开详情，点击 Parent SHA 若已在已加载列表中则高亮选中并滚动定位（未加载时给出清晰提示或加载对应提交详情），点击文件项即打开独立 Commit Diff Tab。
  4. 补齐 Vitest 单元测试与集成测试，确保移动端工作区测试零回归。
  5. 必跑检查：
     - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
     - 阶段一全链路收口：`make check`、`make test`、`git diff --check`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`）
- 实际变更与偏差：
  - `web/src/domains/workspace/workspacePaths.ts`：扩展 `WorkspaceTabViewKind` 支持 `"commit-diff"`，新增 `makeCommitDiffTabKey(rootId, commitSha, path)`，使同一文件的多个历史提交 Diff Tab 可并存且不与工作区 `diff` Tab 冲突。
  - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`：扩展 `WorkspaceTab`（`commitSha`、`commitShortSha`、`oldPath`、`commitDiffData`），新增 `WorkspaceOpenCommitDiffOptions` 与 `openCommitDiff(rootId, commitSha, path, { oldPath?, shortSha? })`，在 `loadTabContent` 中接入 `fetchWorkspaceGitCommitDiff`（复用完整 `AbortController` + `requestSeq` 防竞态与刷新生命周期，不破坏既有文件/Diff/Git Graph Tab）。
  - `web/src/domains/workspace/WorkspaceDiffView.vue`：新增向后兼容可选 props `originalLabel?: string`、`modifiedLabel?: string`（缺省仍显示 `Original · HEAD` / `Working Tree`，移动端 `MobileWorkspaceViewer` 零变化）。
  - `web/src/domains/workspace/WorkspaceEditorStage.vue`：接入 `commit-diff` Tab 渲染——Tab 标题 `name @ shortSha`、子栏展示状态字母与 `parentShortSha → shortSha`（或根提交 `Empty (Root commit)`）及重命名 `oldPath → path`、复用 Side-by-side / Inline 切换、上下 hunk 跳转、查看工作区源文件按钮（文件不存在时禁用）、二进制/截断空体守卫、截断横幅与 `<WorkspaceDiffView>`（传入 `Parent (<parentShortSha>)` / `Empty (Root commit)` 与 `Commit (<shortSha>)`）；保留 `@keydown.enter.self.prevent` / `@keydown.space.self.prevent`。
  - `web/src/domains/workspace/WorkspaceGitCommitDetail.vue`（新建）：底部可关闭 Commit 详情面板，展示主题、ref 徽标、短/完整 SHA 一键复制（`copyText` + 1.6s 已复制反馈 + `onScopeDispose` 清理）、关闭按钮、完整 SHA/Author（姓名/邮箱/完整时间）/Committer（与 Author 不同时展示）、可点击 Parent SHA 按钮（根提交显示无父提交标记，未在已加载列表中时显示提示）、完整 Commit Body、变更文件清单（`totalFiles`、总 `+ins/-del`、`truncated` 提示、状态徽标、重命名 `oldPath → path`、二进制标记或单文件 `+ins/-del`，原生 `<button type="button">` 触发 `open-commit-diff`）；覆盖加载中与失败重试态。
  - `web/src/domains/workspace/WorkspaceGitGraphView.vue`：选中 Commit 行时在底部停靠渲染 `WorkspaceGitCommitDetail`；点击 Parent SHA 时调用 `selectCommit(parentSha)`，若在已加载表中则高亮并安全 `scrollIntoView({ block: 'nearest' })`，不在已加载列表中则仍拉取详情并展示 `parentOutOfViewHint`；点击文件调用 `workspace.openCommitDiff(...)`。
  - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：补齐全部 `commit-diff` 与详情面板 `workspace.gitGraph.*` 中英键与默认兜底文案。
  - `web/src/domains/workspace/index.ts`：统一补齐导出 `WorkspaceGitGraphView`、`WorkspaceGitGraphSvgCell`、`WorkspaceGitCommitDetail`、`GIT_GRAPH_TAB_KEY`、`makeCommitDiffTabKey` 与 `WorkspaceOpenCommitDiffOptions`。
  - 测试更新：
    - `web/tests/domains/workspace/useWorkspaceMultiRoot.test.ts`（6 passed）：新增多提交同文件 `openCommitDiff` 不冲突/复用/强刷/关闭用例。
    - `web/tests/domains/workspace/workspaceComponents.test.ts`（12 passed）：新增 `WorkspaceDiffView` 缺省与自定义标签兼容测试、`WorkspaceEditorStage` `commit-diff` Tab（重命名/截断横幅/根提交 `parentSha: null`/二进制守卫/错误重试）测试，并同步既有字面量 `WorkspaceTab` 补齐 `commitDiffData: null`。
    - `web/tests/domains/workspace/t04Integration.test.ts`（5 passed）：同步既有字面量 `WorkspaceTab` 补齐 `commitDiffData: null`。
    - `web/tests/domains/workspace/workspaceGitCommitDetail.test.ts`（新建，3 passed）：覆盖详情面板加载/错误重试、完整元数据/Distinct Committer/Parent/Body/截断文件列表/重命名/二进制/根提交无父与 `WorkspaceGitGraphView` 联动显隐。
  - 边界遵循：未改动 `crates/` 与 `MobileWorkspace*.vue`；未执行 `git commit`。
- 检查结果（均已实跑通过，零警告）：
  - `cd web && pnpm run typecheck` -> PASS（exit 0，零错误）
  - `cd web && pnpm run lint` -> PASS（exit 0，零错误/零警告）
  - `cd web && pnpm run format` -> PASS（`All matched files use Prettier code style!`）
  - `cd web && pnpm run test -- --reporter=default --silent=false --no-color` -> PASS（`214 passed (214)`，`1459 passed (1459)`，9.41s，零 warnings/stderr；含 `mobileWorkspaceBrowser.test.ts` 9 passed、`mobileWorkspaceViewer.test.ts` 13 passed、`i18n.test.ts` 4 passed）
  - `git diff --check -- web/` -> PASS（exit 0）
- 风险与阻塞：无（待 `验收审查` 完成 `P1-T4` 审查及阶段一全仓 `make check` / `make test` 收口验收）。
