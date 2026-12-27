# Task / 子任务 T01：mobile-browser-and-monaco-tuning

最后修改时间: 2026-12-27 18:00:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：[20261227-mobile-workspace-viewer.md](../../intent/20261227-mobile-workspace-viewer.md)、[20261227-mobile-workspace-viewer.md](../../plan/20261227-mobile-workspace-viewer.md)（修订 1，频道任务 `T2`）。
- **交付目标与验收**：完成 `C02`（Monaco / Diff / Markdown 移动端调优）与 `C03`（`MobileWorkspaceBrowser.vue`），满足 `A02`、`A04`（Monaco/Diff/Markdown 渲染层）、`A05`（浏览侧返回栈）。
- **可写范围与前置依赖**：
  - 无前置依赖；
  - 仅可修改/新增：
    - `web/src/domains/workspace/monacoLoader.ts`
    - `web/src/domains/workspace/WorkspaceMonacoEditor.vue`
    - `web/src/domains/workspace/WorkspaceDiffView.vue`
    - `web/src/domains/workspace/WorkspaceMarkdownView.vue`
    - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`（新增）
    - `web/tests/domains/workspace/mobileWorkspaceBrowser.test.ts`（新增）
    - `web/tests/domains/workspace/workspaceComponents.test.ts`
  - **禁止修改** `workspaceI18n.ts`、`index.ts`、`MobileWorkspaceViewer.vue`、`web/src/domains/room/*`、`web/src/i18n/*`（由 `T02`/`T03` 独占）。
- **实施步骤与检查入口**：
  1. 在 `monacoLoader.ts` 扩展 `MonacoReadOnlyViewOptions`（`mobile?: boolean; wordWrap?: "on" | "off"`），保持 PC 默认行为 100% 不变；
  2. 在 `WorkspaceMonacoEditor.vue` 与 `WorkspaceDiffView.vue` 增加可选 `mobile` / `wordWrap` props 及响应式 `updateOptions`；移动端 Diff 强制 `renderSideBySide: false`、`hideUnchangedRegions: { enabled: true }`、隐藏双栏表头；
  3. 在 `WorkspaceMarkdownView.vue` 增加 `mobile?: boolean` prop、移动端边距与表格横向滚动，以及点击正文图片发出 `preview-image` 事件；
  4. 实现 `MobileWorkspaceBrowser.vue`：单行工具条（左工作区根选择 + 右 `[Search]` `[FileDiff]` `[RefreshCw]` 图标按钮）、点击搜索向下展开搜索栏、单层文件夹钻取 + 可点击面包屑、多根 `AppSheet`、相对 `HEAD` 扁平变更清单、接入 `usePullToRefresh` 与 `useBackHandler`（受 `active` prop 门控）；使用总计划 `C05` 锁定的 `workspace.mobile.*` i18n 键；
  5. 补齐单测并运行：`cd web && corepack pnpm run test tests/domains/workspace/ && corepack pnpm run lint`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（`develop` `9b1b5b28`）
- 实际变更与偏差：
  - `web/src/domains/workspace/monacoLoader.ts`：新增 `MonacoReadOnlyViewOptions`（`mobile?: boolean; wordWrap?: "on" | "off"`）；`createReadOnlyEditorOptions` 与 `createReadOnlyDiffOptions` 保持 PC 默认值 100% 不变；`mobile: true` 生效 `domReadOnly: true`、`fontSize: 12`、`lineHeight: 20`、`lineNumbersMinChars: 3`、`glyphMargin: false`、`folding: false`、`overviewRulerLanes: 0`、`hideCursorInOverviewRuler: true`、`contextmenu: false`、`padding: { top: 8, bottom: 16 }`、细滚动条 `6px`，Diff 强制 `renderSideBySide: false`、`enableSplitViewResizing: false`、`hideUnchangedRegions: { enabled: true }`。
  - `web/src/domains/workspace/WorkspaceMonacoEditor.vue`：新增可选 props `mobile` / `wordWrap`（默认 `false`），初始化透传并响应式 `updateOptions`。
  - `web/src/domains/workspace/WorkspaceDiffView.vue`：新增可选 props `mobile` / `wordWrap`（默认 `false`），新增 `effectiveRenderSideBySide` 计算属性（`mobile: true` 时强制单列行内并隐藏 `.ws-diff-panes-header`），初始化与 watch 透传 `mobile` / `wordWrap`（PC 恢复时关闭 `hideUnchangedRegions`）。
  - `web/src/domains/workspace/WorkspaceMarkdownView.vue`：新增 `mobile?: boolean`（`.ws-markdown-scroll.is-mobile` 收紧内边距为 `16px 14px 32px` 并使表格 `display: block; overflow-x: auto; max-width: 100%;`）及 `preview-image` 事件 `{ src, alt }`（忽略锚点 `<a>` 内的图片，仅普通图片点击触发）。
  - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`（新增）：单行工具条（左单根静态/多根可点击打开 `AppSheet`；右严格 `[Search]`、`[FileDiff]`、`[RefreshCw]` 图标按钮）；按需展开搜索栏（点 `×` 或返回键清空并收起回单行，且不直接突变 `workspace.searchQuery` prop）；单层文件夹钻取 + 可点击面包屑（目录仅显示右箭头无伪造子项数，文件显示大小与 Git 状态徽章）；变更态按根扁平展示相对 `HEAD` 改动与 `+N/-M` 统计（含非 Git 根与无变更空态）；接入 `usePullToRefresh` 与受 `active` 门控的 `useBackHandler`（`rootSheetOpen` → `searchExpanded` → `currentDirPath !== ""`）；全部使用 `C05` 锁定的 `workspace.mobile.*` i18n 键；点击文件/变更仅 emit `open-file` / `open-diff`，不污染 PC `workspace.tabs`。
  - `web/tests/domains/workspace/workspaceComponents.test.ts`：补充 Monaco/Diff PC 默认值与移动端选项、`WorkspaceDiffView` 移动端隐藏双栏表头、`WorkspaceMarkdownView` `is-mobile` 类单测。
  - `web/tests/domains/workspace/mobileWorkspaceBrowser.test.ts`（新增）：覆盖单行工具条按钮顺序、单根静态/多根触发、默认定位 `activeChannelId`、变更态统计/非 Git 提示/空态、搜索收起与钻取 + `active` 门控返回栈。
  - 无偏差；未修改 `workspaceI18n.ts`、`index.ts`、`MobileWorkspaceViewer.vue`、`web/src/domains/room/*`、`web/src/i18n/*` 及任何后端文件；未执行 `git commit`。
- 检查结果：
  - `cd web && corepack pnpm run test tests/domains/workspace/mobileWorkspaceBrowser.test.ts tests/domains/workspace/workspaceComponents.test.ts`：PASS（2 个测试文件，15/15 用例通过）。
  - `T01` 独占 7 个文件 `eslint`：PASS（0 error, 0 warning）。
  - `T01` 独占 7 个文件 `prettier --check`：PASS。
  - `cd web && corepack pnpm run typecheck`：`T01` 独占 7 个文件 0 error（全局仅余并行 `T02` 文件 `tests/domains/workspace/mobileWorkspaceViewer.test.ts:313` 一处 WIP 报错，未越界修改）。
  - `git diff --check -- <T01 7 files>`：PASS（无空白/冲突问题）。
- 风险与阻塞：无；可进入 `T03` 集成（`RoomPage.vue` 中接入 `MobileWorkspaceBrowser` 时传入 `:active="mobile && activeMainTab === 'files'"` 并监听 `@open-file` / `@open-diff` 打开 `MobileWorkspaceViewer`）。
