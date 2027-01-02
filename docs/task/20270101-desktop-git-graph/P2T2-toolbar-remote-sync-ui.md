# Task / 子任务 P2T2：toolbar-remote-sync-ui

最后修改时间: 2027-01-01 23:07:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（第 3 节，对应频道任务 `T8` / `0SQ6FXEBG04EC`，父任务 `T6`）
- **交付目标与验收**：完成 `A06`，在 PC 桌面端 Git Graph 工具栏落地 `Fetch / Pull / Push` 与 `↓N / ↑M` 徽标、忙碌 Agent 写前确认弹窗、原始 Git 错误透传与自动刷新。
- **可写范围与前置依赖**：
  - 前置依赖：`P2-T1`（`T7`）验收通过后启动（可与 `P2-T3` 后端部分并行）。
  - 可写文件范围（仅限前端，严禁触及 `crates/` 与 `MobileWorkspace*.vue`）：
    - `web/src/services/workspaceFilesApi.ts`（扩展 `WorkspaceGitRootChanges` / `WorkspaceGitRefsResponse` 新增字段守卫，新增 `postWorkspaceGitFetch`、`postWorkspaceGitPull`、`postWorkspaceGitPush` 与 `WorkspaceGitWriteResult` 守卫）
    - `web/src/domains/workspace/useWorkspaceGitGraph.ts`（维护 `upstream`、`ahead`、`behind`、`inProgressOp`、`busyAgents` 与同步执行状态）
    - `web/src/domains/workspace/WorkspaceGitActionConfirmDialog.vue`（新建：复用 `AppDialog`，通用忙碌 Agent 二次确认、非快进 Merge Pull 确认、首次 `-u` Push 确认与可展开 Git 错误详情弹窗）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`（工具栏右侧同步操作区：`Fetch`、`Pull` + `↓N`、`Push` + `↑M`、执行态禁用防双击、成功后联动 `gitGraph.refresh()` + `workspace.loadChanges()`）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 配套测试：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`、`web/tests/domains/workspace/workspaceGitGraphView.test.ts`
- **实施步骤与检查入口**：
  1. 补齐前端 API 契约守卫与 POST 同步方法（保留向后兼容，不破坏既有单测）。
  2. 实现通用写前确认弹窗组件 `WorkspaceGitActionConfirmDialog.vue`，封装忙碌 Agent 检测（展示频道名与 Agent 名称列表），复用于后续 `P2-T3` 与 `P2-T4`。
  3. 在 `WorkspaceGitGraphView.vue` 工具栏落地 `Fetch / Pull / Push` 与 `↓N / ↑M` 计数徽标：
     - `Pull` 默认发送 `{ mode: "ff-only" }`；后端返回 `workspace_git_non_fast_forward` 时弹窗提示分支已分叉，允许用户显式确认后发送 `{ mode: "merge" }`；
     - `Push` 在当前分支无 upstream 时提示并支持发送 `{ setUpstream: true }` 首次推送，绝不提供 `--force` 选项；
     - 任一同步失败保留并展示原始 Git stderr（不吞错），同步成功自动刷新当前 Graph 与左侧变更列表。
  4. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `1bca54a6`）
- 实际变更与偏差：
  - `web/src/services/api.ts`：扩展 `ApiClientError`（`gitStderr`、`conflictedFiles`），新增 `parseGitErrorDetails` 从 4xx 错误体 `details` 解析非空 `gitStderr` 与字符串数组 `conflictedFiles`（过滤非字符串项与空白 `gitStderr`）。
  - `web/src/services/workspaceFilesApi.ts`：新增 `WorkspaceGitInProgressOp`、`WorkspaceBusyAgent`、`WorkspaceGitWriteResult`、`PostWorkspaceGitFetchOptions`、`WorkspaceGitPullMode`、`PostWorkspaceGitPullOptions`、`PostWorkspaceGitPushOptions`；向后兼容扩展 `WorkspaceChangedFile`、`WorkspaceRootChanges`、`WorkspaceGitRefsResponse` 可选字段及严格运行时守卫；新增 `postWorkspaceGitFetch`、`postWorkspaceGitPull`（默认 `mode: "ff-only"`）、`postWorkspaceGitPush`（严禁 `force`），均显式传 `timeout: HTTP_TIMEOUT_MS.runtime`（60s）并经 `apiClient` 自动兼容远端 peer proxy。
  - `web/src/domains/workspace/useWorkspaceGitGraph.ts`：维护并暴露 `upstream`、`ahead`、`behind`、`inProgressOp`、`busyAgents`、`syncOperation`、`isSyncing`；新增 `applyWriteResultStatus`、`fetchRemote`、`pullRemote`、`pushRemote`（统一 `AbortController` 跟踪、串行防并发，切根/切房/销毁时中止清理并丢弃过期更新）。
  - `web/src/domains/workspace/WorkspaceGitActionConfirmDialog.vue`（新建，供 `P2-T2`/`P2-T3`/`P2-T4` 复用）：基于 `AppDialog`，支持忙碌 Agent 列表警告（名称 + 频道名）、冲突文件清单、可折叠/默认展开 `gitStderr` 原文、`requestId` 诊断行与 `type="button"` footer 按钮。
  - `web/src/domains/workspace/WorkspaceGitGraphView.vue`：工具栏右侧新增克制同步组（`Fetch`、`Pull` + `↓N`、`Push` + `↑M`，执行中禁用防连点，无任何 `--force` 或输密弹窗）；写前合并检查 `gitGraph.busyAgents` 与 `workspace.changesByRootId` 并在非空时弹窗确认；`Pull` 默认 `--ff-only`，遇 `workspace_git_non_fast_forward` 弹窗展示 `gitStderr` 并允许显式确认 `mode: "merge"`；`Push` 无 `upstream` 或遇 `workspace_git_no_upstream` 弹窗引导 `-u` 推送，遇 non-FF 拒绝提示先执行 Pull 并展示 `gitStderr`；同步成功或遇 `workspace_git_conflict` 均自动刷新 `gitGraph.refresh()` + `workspace.loadChanges()`。
  - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/workspace/index.ts`：补齐全部同步/弹窗 `workspace.gitGraph.*` 中英键与兜底文案并导出 `WorkspaceGitActionConfirmDialog`。
  - 测试：
    - `web/tests/services/api.test.ts`（64 passed）：新增 `details.gitStderr` 与 `details.conflictedFiles` 解析与脏值过滤用例。
    - `web/tests/services/workspaceFilesApi.test.ts`（9 passed）：新增 `P2-T1` 扩展字段守卫、`fetch/pull/push` POST 载荷、`timeout: HTTP_TIMEOUT_MS.runtime`、远端 proxy、`contract_mismatch` 与 `409` 错误细节透传用例。
    - `web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`（9 passed）：新增 `upstream/ahead/behind/inProgressOp/busyAgents` 状态与 `fetchRemote/pullRemote/pushRemote` 防并发与状态回写用例。
    - `web/tests/domains/workspace/workspaceGitGraphView.test.ts`（6 passed）：新增同步按钮/徽标/禁用态/无 `--force` 渲染断言，以及忙碌 Agent 确认、Pull 分叉转 `merge`、Push 首次 `-u`、冲突双向刷新交互测试；并为渲染 `AppDialog` 的视图测试补齐 `createAppI18n()`。
    - `web/tests/domains/workspace/workspaceComponents.test.ts`（12 passed）与 `workspaceGitCommitDetail.test.ts`（3 passed）：同步补齐 `createAppI18n()` / POST mock 并验证 `WorkspaceGitActionConfirmDialog` 挂载。
  - 边界遵循：未改动 `crates/` 与 `MobileWorkspace*.vue`；未执行 `git commit`。
  - 审查修复补丁（主责直接收口，对应消息 `#39`）：
    - `web/src/domains/workspace/useWorkspaceGitGraph.ts`：`watch(activeRoots)` 的 `!nextRoot`、`!isSelectedRootGitRepo`、同根上下文重载与 `watch(activeChannelId)` 自动切根 4 处分支统一补充 `abortSync()`，避免切根时旧同步请求锁死新根按钮；
    - `web/src/services/api.ts`：仅对 `status >= 400 && status < 500` 解析 `details`；
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`：`workspace_git_no_upstream` 弹窗保留 `activeBusyAgents.value` 提醒；
    - `web/tests/domains/workspace/useWorkspaceGitGraph.test.ts`：新增同步在途时自动切频道/根消失/退化非 Git/切房/销毁中止回归单测（共 10 passed）。
- 检查结果（均已实跑通过，零警告）：
  - `cd web && pnpm run typecheck` -> PASS（exit 0，零错误）
  - `cd web && pnpm run lint` -> PASS（exit 0，零错误/零警告）
  - `cd web && pnpm run format` -> PASS（`All matched files use Prettier code style!`）
  - `cd web && pnpm run test` -> PASS（`214 passed (214)`，`1465 passed (1465)`，零 warnings/stderr；含 `i18n.test.ts` 4、`mobileWorkspaceBrowser.test.ts` 9、`mobileWorkspaceViewer.test.ts` 13）
  - `git diff --check -- web/` -> PASS（exit 0）
- 风险与阻塞：无（待 `验收审查` 核验后与 `P2-T1` 联调收口）。
