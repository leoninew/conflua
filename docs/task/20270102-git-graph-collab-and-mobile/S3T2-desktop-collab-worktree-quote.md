# Task / 子任务 S3T2：desktop-collab-worktree-quote

最后修改时间: 2027-01-02 17:39:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-collab-and-mobile.md](../../intent/20270102-git-graph-collab-and-mobile.md)
  - 总计划：[20270102-git-graph-collab-and-mobile.md](../../plan/20270102-git-graph-collab-and-mobile.md)（频道任务 `T13` / `0SQEQ763005BR`，父任务 `T11`，与 `T12` 并行）
- **交付目标与验收**：完成 `A02` 与 `A03`，扩展前端 API 契约守卫以支持 `checkedOutWorktree`，并在桌面端 Git Graph 交付 Worktree 频道占用徽标、一键跳转 Worktree 频道/切换图谱根、基于分支/提交预填打开 `ChannelCreateDialog` 创建 Worktree 频道，以及提交右键与详情头「引用提交到聊天」完整闭环。
- **可写文件边界**（严禁触碰 `crates/`、`MobileWorkspaceBrowser.vue`、`MobileWorkspaceViewer.vue` 与执行 `git commit`）：
  - `web/src/services/workspaceFilesApi.ts`
  - `web/src/domains/channel/useChannelCreation.ts`、`web/src/domains/channel/ChannelCreateDialog.vue`
  - `web/src/domains/room/useChannelMutations.ts`、`web/src/domains/room/useRoomResourceMutations.ts`、`web/src/domains/room/RoomDialogsHost.vue`、`web/src/domains/room/RoomPage.vue`（仅桌面端 `WorkspaceEditorStage` 回调绑定，暂不修改移动端区块）
  - `web/src/domains/workspace/workspaceContextMenu.ts`、`web/src/domains/workspace/WorkspaceEditorStage.vue`、`web/src/domains/workspace/WorkspaceGitGraphView.vue`、`web/src/domains/workspace/WorkspaceGitCommitDetail.vue`、`web/src/domains/workspace/workspaceI18n.ts`、`web/src/domains/workspace/index.ts`
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 配套 Vitest 单测：`workspaceFilesApi.test.ts`、`ChannelCreateDialog.test.ts`（或既有 channel 测试）、`workspaceGitGraphView.test.ts`、`workspaceGitGraphActions.test.ts`、`workspaceGitCommitDetail.test.ts`、`workspaceContextMenu.test.ts`、`i18n.test.ts`
- **精确契约与实施要求**：
  1. **API 契约与守卫（`web/src/services/workspaceFilesApi.ts`）**：
     - 新增 `WorkspaceGitCheckedOutWorktree` 类型：
       ```ts
       export interface WorkspaceGitCheckedOutWorktree {
         rootId: string | null;
         channelId: string | null;
         channelName: string | null;
         label: string;
         isMain: boolean;
         isCurrentRoot: boolean;
       }
       ```
     - 在 `WorkspaceGitRefItem` 与 `WorkspaceGitCommitRef` 新增可选字段 `checkedOutWorktree?: WorkspaceGitCheckedOutWorktree | null`；
     - 在 `fetchWorkspaceGitRefs`、`fetchWorkspaceGitLog`、`fetchWorkspaceGitCommitDetail` 的 `ensureContract` 中对非 null/undefined 的 `checkedOutWorktree` 做完整字段类型校验（缺失/undefined 时兼容通过）。
  2. **新建 Worktree 频道预填链路**：
     - 在 `useChannelCreation.ts` 导出 `ChannelCreatePrefill = { useWorktree?: boolean; baseBranch?: string; worktreeName?: string }`；
     - `useChannelMutations.ts`：`openChannelCreate(prefill?: ChannelCreatePrefill)` 保存 `channelCreatePrefill` ref 并打开弹窗；`closeChannelCreate` 与 `openCreatedChannel` 清理 `channelCreatePrefill`；并在 `useRoomResourceMutations.ts` 透出 `channelCreatePrefill` 与更新后的 `openChannelCreate`；
     - `RoomDialogsHost.vue` 将 `:prefill="mutations.channelCreatePrefill.value"` 传给 `ChannelCreateDialog.vue`；
     - `ChannelCreateDialog.vue` 在 `props.open` 打开且 `reset()` 后，仅当 `step.value === "form"` 且 `worktreeSupported.value` 为真且传入 `props.prefill` 时，应用 `useWorktree`、`baseBranch`、`worktreeName`（不破坏挂起恢复 `unknown` 态，也不破坏直聊房间禁止 worktree 的守卫与无 prefill 时的默认行为）。
  3. **桌面端 Git Graph Worktree 协同与引用 Commit 到聊天**：
     - `workspaceContextMenu.ts` 新增 `formatWorkspaceCommitReference({ shortSha, subject })` 纯函数：折叠换行与多余空格，超长 subject 截断至 120 字加 `…`，输出 `` `<shortSha>` <subject> ``（若 shortSha 异常包含反引号则安全围栏）；注意保持既有 `workspace.contextMenu.*` 键数守卫不被破坏（新增文案放 `workspace.gitGraph.*`）。
     - `WorkspaceGitGraphView.vue`：
       - 新增可选 props：`canQuoteToChat?: boolean`、`canCreateWorktreeChannel?: boolean`；
       - 新增事件：`quote-commit: [text: string]`、`switch-channel: [channelId: string]`、`create-worktree-channel: [payload: { baseBranch: string }]`；
       - 在提交行的本地分支徽标与 `WorkspaceGitCommitDetail.vue` 的引用徽标上，若 `ref.checkedOutWorktree && !ref.checkedOutWorktree.isCurrentRoot`，渲染清晰的 Worktree 占用指示图标/徽标（`data-testid="ws-gg-worktree-badge"`，含准确 Tooltip 说明占用的频道名 / 主工作区 / 外部 Worktree）；
       - 本地分支右键菜单：
         - 当 `ref.checkedOutWorktree && !ref.checkedOutWorktree.isCurrentRoot && ref.checkedOutWorktree.channelId`：新增「切换到 Worktree 频道」（触发 `switch-channel`）；
         - 当 `ref.checkedOutWorktree && !ref.checkedOutWorktree.isCurrentRoot && ref.checkedOutWorktree.rootId`：新增「在 Git Graph 中查看此 Worktree」（调用 `gitGraph.setRoot(rootId)`）；
         - 当 `canCreateWorktreeChannel`：在本地/远端分支右键新增「基于此分支创建 Worktree 频道...」（触发 `create-worktree-channel({ baseBranch: ref.name })`）；
       - Commit 行右键菜单：
         - 当 `canQuoteToChat`：新增「引用提交到聊天」（触发 `quote-commit(formatWorkspaceCommitReference(commit))`）；
         - 当 `canCreateWorktreeChannel`：新增「基于此提交创建 Worktree 频道...」（触发 `create-worktree-channel({ baseBranch: commit.shortSha })`）；
     - `WorkspaceGitCommitDetail.vue`：新增可选 `:can-quote-to-chat` 与 `@quote-commit` 事件，在提交头部操作区（复制 SHA 旁）提供「引用提交到聊天」按钮（`data-testid="ws-git-detail-quote-commit"`），并透传给 `WorkspaceGitGraphView.vue`；
     - `WorkspaceEditorStage.vue` & `RoomPage.vue`：透传 `:can-quote-to-chat="!isArchivedChannel"`、`:can-create-worktree-channel="!isDirectCurrentRoom"`，并在 `RoomPage.vue` 对接：
       - `@quote-commit` → 若非归档且非空，切回 `sidebarView = "channels"` 并 `composerFocus.focusInChat({ kind: "insertText", text })`；
       - `@switch-channel` → `void dataSync.selectChannel(channelId)` 并切回 `sidebarView = "channels"`；
       - `@create-worktree-channel` → `mutations.openChannelCreate({ useWorktree: true, baseBranch: payload.baseBranch })`。
  4. 补齐 `zh-CN.ts` / `en.ts` 双语键（literal `@` 使用 `{'@'}`）与完整单元/组件测试。
- **必跑检查入口**：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`

## Delivery and evidence / 交付与验证证据

- **交付时间**：2027-01-02 17:49（基线 `86e3bdfd`，未执行 `git commit`，未修改 `crates/` 与 `MobileWorkspace*.vue`）
- **变更文件清单（22 个文件）**：
  - API 契约与守卫：`web/src/services/workspaceFilesApi.ts`（新增 `WorkspaceGitCheckedOutWorktree` 接口与 `WorkspaceGitRefItem` 别名，扩展 `WorkspaceGitRef` / `WorkspaceGitCommitRef` 的可选 `checkedOutWorktree?: WorkspaceGitCheckedOutWorktree | null`，并在 `fetchWorkspaceGitRefs` / `fetchWorkspaceGitLog` / `fetchWorkspaceGitCommitDetail` 的 `ensureContract` 中补齐完整字段校验与缺失/null 兼容）
  - Worktree 频道预填链路：`web/src/domains/channel/useChannelCreation.ts`（导出 `ChannelCreatePrefill`）、`web/src/domains/channel/ChannelCreateDialog.vue`（支持可选 `prefill` prop，仅在 `step === "form"` 且 `worktreeSupported` 为真时应用 `baseBranch` / `worktreeName` / `useWorktree`，不破坏 `unknown` 挂起恢复态与直聊房间守卫）、`web/src/domains/room/useChannelMutations.ts`、`web/src/domains/room/useRoomResourceMutations.ts`、`web/src/domains/room/RoomDialogsHost.vue`、`web/src/domains/room/RoomPage.vue`（仅桌面端 `WorkspaceEditorStage` 回调对接及创建频道后刷新 roots / Git Graph，未触碰移动端区块）
  - 桌面端 Git Graph 协同与引用：`web/src/domains/workspace/workspaceContextMenu.ts`（新增 `formatWorkspaceCommitReference` 纯函数）、`web/src/domains/workspace/index.ts`、`web/src/domains/workspace/WorkspaceEditorStage.vue`、`web/src/domains/workspace/WorkspaceGitGraphView.vue`（本地分支 `ws-gg-worktree-badge` 占用徽标与 Tooltip、分支右键「切换到 Worktree 频道 / 在 Git Graph 中查看此 Worktree / 基于此分支创建 Worktree 频道...」、Commit 右键「引用提交到聊天 / 基于此提交创建 Worktree 频道...」）、`web/src/domains/workspace/WorkspaceGitCommitDetail.vue`（引用徽标 Worktree 占用指示 + 头部 `ws-git-detail-quote-commit` 按钮）
  - 双语文案：`web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（全部归入 `workspace.gitGraph.*`，未改动 `workspace.contextMenu.*` 精确键数）
  - 配套单测（7 个文件）：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/workspaceContextMenu.test.ts`、`web/tests/domains/channel/ChannelCreateDialog.test.ts`、`web/tests/domains/workspace/workspaceGitCommitDetail.test.ts`、`web/tests/domains/workspace/workspaceGitGraphView.test.ts`、`web/tests/domains/workspace/workspaceGitGraphActions.test.ts`、`web/tests/i18n.test.ts`
- **质量门禁验证结果**（`D:/SourceCodes/mywork/conflua/web`）：
  - `pnpm run typecheck`（`vue-tsc --build`）：通过
  - `pnpm run lint`（`eslint .`）：通过
  - `pnpm run format`（`prettier --check .`）：通过
  - `pnpm run test`（`vitest run`）：**246/246 测试文件、1657/1657 用例全部通过**（含本次新增 `checkedOutWorktree` 契约守卫、`formatWorkspaceCommitReference`、`ChannelCreateDialog` prefill + 直聊守卫 + `unknown` 挂起恢复保护、`WorkspaceGitCommitDetail` / `WorkspaceGitGraphView` 渲染与交互、i18n 键对齐测试）
