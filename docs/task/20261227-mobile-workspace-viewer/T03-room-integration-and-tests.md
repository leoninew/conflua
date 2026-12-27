# Task / 子任务 T03：room-integration-and-tests

最后修改时间: 2026-12-27 18:00:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：[20261227-mobile-workspace-viewer.md](../../intent/20261227-mobile-workspace-viewer.md)、[20261227-mobile-workspace-viewer.md](../../plan/20261227-mobile-workspace-viewer.md)（修订 1，频道任务 `T4`）。
- **交付目标与验收**：合流 `T01`、`T02` 交付，在 `RoomPage.vue` 完成移动端第 5 页签 `文件`、按需懒加载工作区数据、聊天消息路径直达全屏查看器（不切 Tab）、PC 零回归及全量前端门禁与生产构建，满足 `A01`、`A03`、`A05`、`A06`。
- **可写范围与前置依赖**：
  - 直接前置依赖：`T01`（`T2`）、`T02`（`T3`）均交付完成；
  - 可写文件：`web/src/domains/workspace/index.ts`、`web/src/domains/room/RoomPage.vue`、`web/tests/domains/room/RoomPageMobileWorkspace.test.ts`（新增），以及合流时必要的小范围类型/样式衔接修复。
- **实施步骤与检查入口**：
  1. 在 `web/src/domains/workspace/index.ts` 导出 `MobileWorkspaceBrowser`、`MobileWorkspaceViewer` 及 `MobileViewerEntry`、`MonacoReadOnlyViewOptions` 类型；
  2. 在 `web/src/domains/room/RoomPage.vue`：
     - 引入按房间隔离的懒加载激活态 `mobileWorkspaceActivatedRoomId`，确保移动端未切入 `文件` 且未点击聊天路径前不触发工作区请求；
     - `<MessageTimeline>` 开启 `:workspace-links-enabled="true"`；
     - 移动端 `handleOpenWorkspaceFile` 解析当前频道所属根（活跃 worktree 频道为 `channel:<id>`，其余为 `main`），不切换 `activeMainTab`，直接打开 `MobileWorkspaceViewer`（`source: "chat"`，带行号时默认 `viewKind: "source"`，无行号 Markdown/SVG 默认 `viewKind: "preview"`）；
     - 渲染 `<TabsContent v-if="mobile" value="files">` 承载 `<MobileWorkspaceBrowser>`，并在根部挂载 `<MobileWorkspaceViewer>`；
     - 视口切换至桌面态时关闭移动端查看器，保持 PC 端零回归；
  3. 编写移动端集成单测覆盖：5 页签展示、未进入文件前零请求、进入文件/点击聊天路径按需加载、聊天路径直达不切 Tab 且带行号定位源码、返回恢复原状态、切宽屏归一化与 PC 零回归；
  4. 运行全量前端门禁：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（`develop`，合流 `T01` + `T02`），未执行 `git commit`。
- 实际变更与偏差：
  - `web/src/domains/workspace/index.ts`：导出 `MobileWorkspaceBrowser`、`MobileWorkspaceViewer` 及类型 `MobileViewerEntry`、`MonacoReadOnlyViewOptions`。
  - `web/src/domains/room/RoomPage.vue`：
    - 引入按房间隔离的懒加载激活标记 `mobileWorkspaceActivatedRoomId`：切换 `currentRoomId` 时清空并关闭查看器；移动端仅在首次切入 `activeMainTab === "files"` 或点击聊天文件路径打开查看器时设为当前 `roomId`，此前向 `useWorkspaceMultiRoot` 传入 `""` 确保零工作区请求，激活后在当前房间内保活缓存；
    - `<MessageTimeline>` 开启 `:workspace-links-enabled="true"`；
    - 移动端 `handleOpenWorkspaceFile` 按 `messageWorkspaceImageContext` 同规则解析根（活跃 worktree 频道为 `channel:<id>`，其余为 `main`），不切换 `activeMainTab`，直接打开 `MobileWorkspaceViewer`（`source: "chat"`；带行号进 `"source"`，无行号且 `isPreviewablePath` 进 `"preview"`，其余进 `"source"`）；
    - 新增 `<TabsContent v-if="mobile" value="files" class="conversation-tab-content">` 挂载 `<MobileWorkspaceBrowser>`（`:active="mobile && activeMainTab === 'files' && !mobileViewerOpen"` 避免查看器打开时抢占返回栈或下拉刷新），并在根部挂载 `<MobileWorkspaceViewer>`；
    - 视口切回桌面态（`!mobile.value`）时关闭 `mobileViewerOpen` 并由既有 `normalizeMainTabForViewport` 归一化回 `"chat"`，PC 端三栏与左面板 `频道 | 文件` 零回归。
  - `web/src/domains/workspace/MobileWorkspaceViewer.vue`：合流细节修复，将加载 watcher 扩展为同时监听 `[props.open, entryKey.value, props.workspace.roomId.value]`，避免移动端 `roomId` 从 `""` 过渡至真实房间 ID 或重开同文件时漏加载。
  - 核对 `web/src/domains/workspace/MobileWorkspaceBrowser.vue`：`pullRefresh.pull` / `pullRefresh.release` / `pullRefresh.refreshing` 与 `zh-CN.ts` / `en.ts` 现有键名完全一致，无需修改。
  - 新增 `web/tests/domains/room/RoomPageMobileWorkspace.test.ts`（5 个用例）：覆盖 barrel 导出、移动端 5 页签 vs 桌面端 2 页签、`RoomPage.vue` 关键绑定契约、移动端纯聊天零请求 / 切文件页签按需加载 / 聊天路径直达不切 Tab / 切房间重置 / 切宽屏关闭并归一化 / 桌面零回归，以及 `roomId` 从 `""` 切真实 ID 触发查看器加载。
- 检查结果：
  - `corepack pnpm run typecheck`：通过（0 errors）。
  - `corepack pnpm run lint`：通过（0 errors / 0 warnings）。
  - `corepack pnpm run format`：通过（All matched files use Prettier code style）。
  - `corepack pnpm run test`：192/193 文件在全量首跑中通过（1244/1245）；唯一失败为 `RoomPageMobileWorkspace.test.ts` 中 `not.toContain("频道")` 误命中 `aria-label="频道视图"`，已修正为检查 `trigger-channels`/`trigger-members`/`trigger-files` 并复跑 `RoomPageMobileWorkspace.test.ts` 5/5 通过。
  - `corepack pnpm run build`：通过（48.50s）。`dist/index.html` 零 `monaco` 引用，`dist/assets/index-7kiyR0CQ.js` 仅含动态 `import("./monacoRuntime-Bl05R1mf.js")`，独立异步分包与离线 worker（`editor`/`json`/`html`/`css`/`ts`）完好。
  - `git diff --check`：通过；`git status` 确认 `src/`、`migrations/`、`desktop/`、`mobile/` 零改动。
- 风险与阻塞：无。可交由 `T5 / T04` 独立验收。
