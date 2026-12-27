# Task / 子任务 T02：mobile-viewer-and-i18n

最后修改时间: 2026-12-27 18:00:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：[20261227-mobile-workspace-viewer.md](../../intent/20261227-mobile-workspace-viewer.md)、[20261227-mobile-workspace-viewer.md](../../plan/20261227-mobile-workspace-viewer.md)（修订 1，频道任务 `T3`）。
- **交付目标与验收**：完成 `C04`（`MobileWorkspaceViewer.vue`）、`C05`（中英文 i18n）及 `C06` 中的 5 页签头部/panel/样式改造，满足 `A01`、`A04`、`A05`、`A06`。
- **可写范围与前置依赖**：
  - 无前置依赖（严格按总计划 `C02`/`C04`/`C05` 锁定契约编写）；
  - 仅可修改/新增：
    - `web/src/domains/workspace/MobileWorkspaceViewer.vue`（新增）
    - `web/src/domains/workspace/workspaceI18n.ts`
    - `web/src/domains/room/useRoomPanel.ts`
    - `web/src/domains/room/RoomConversationHeader.vue`
    - `web/src/domains/room/room-responsive.css`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/tests/domains/workspace/mobileWorkspaceViewer.test.ts`（新增）
    - `web/tests/domains/room/useRoomPanel.test.ts`
  - **禁止修改** `monacoLoader.ts`、`WorkspaceMonacoEditor.vue`、`WorkspaceDiffView.vue`、`WorkspaceMarkdownView.vue`、`MobileWorkspaceBrowser.vue`（由 `T01` 独占）及 `index.ts`、`RoomPage.vue`（留待 `T03` 集成）。
- **实施步骤与检查入口**：
  1. 在 `workspaceI18n.ts`、`zh-CN.ts`、`en.ts` 补齐 `C05` 锁定的全部 `workspace.mobile.*` 键（中英对称、插值参数一致）；
  2. 在 `useRoomPanel.ts` 扩展 `RoomMainTab` 支持 `"files"` 且纳入 `isMobileOnlyMainTab`，同步更新 `useRoomPanel.test.ts`；
  3. 在 `RoomConversationHeader.vue` 与 `room-responsive.css` 移动端追加第 5 页签 `文件` 并微调窄屏 tab 间距；
  4. 实现 `MobileWorkspaceViewer.vue`：全屏固定覆盖层（适配 `--app-viewport-height` 与 safe-area）、内部浏览栈（Markdown 相对链接压栈、返回键逐层出栈）、按当前条目通过 `fetchWorkspaceFile` / `fetchWorkspaceGitDiff` 加载（带 `AbortController`）、聊天气泡直达提示条、Markdown（接入 `ImageLightbox`）与源码切换、延迟加载只读 Monaco（传 `:mobile="true"` 与 `:word-wrap`）、行内 Diff（传 `:mobile="true"`、`:render-side-by-side="false"`、`:word-wrap`、上下处差异跳转、查看源文件且已删除文件禁用）、图片文件预览与 `ImageLightbox`（SVG 支持切源码）、二进制/超限守卫卡（无外部 IDE）、顶栏复制与自动换行开关、底部极简状态栏、`useBackHandler` 集成；
  5. 补齐单测并运行：`cd web && corepack pnpm run test tests/domains/workspace/mobileWorkspaceViewer.test.ts tests/domains/room/useRoomPanel.test.ts && corepack pnpm run lint`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（`develop` `9b1b5b28`），未执行 `git commit`。
- 实际变更与偏差：
  - 新增 `web/src/domains/workspace/MobileWorkspaceViewer.vue`：实现 `C04` 全屏只读查看器（适配 `--app-viewport-height` 与 safe-area、`z-index: 60` 低于 `ImageLightbox`），导出 `MobileViewerEntry` 类型；维护内部浏览栈（Markdown 相对链接压栈、预览↔源码原位替换、Diff 查看源文件压栈且已删除文件禁用、`useBackHandler` + `ImageLightbox` LIFO 逐层回退）；通过 `fetchWorkspaceFile` / `fetchWorkspaceGitDiff` + `AbortController` + `requestSeq` 独立加载且不污染 `workspace.tabs`；支持聊天直达轻提示条、Markdown/SVG 预览↔源码切换、延迟加载只读 Monaco（`:mobile="true"`、`:word-wrap`）、行内 Diff（`:mobile="true"`、`:render-side-by-side="false"`、`:word-wrap`、上下处差异跳转与 `+N/-M` 统计）、工作区图片与 Markdown 图片点击接入 `ImageLightbox`、二进制与超限大文件守卫卡（无外部 IDE 按钮）、复制内容与自动换行开关、28px 极简底部状态栏。
  - 修改 `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：完整补齐 `C05` 锁定的全部 22 个 `workspace.mobile.*` 键，键名与 `{param}` 占位符 100% 对称。
  - 修改 `web/src/domains/room/useRoomPanel.ts`：扩展 `RoomMainTab` 支持 `"files"`，纳入 `isRoomMainTab` 与 `isMobileOnlyMainTab`（桌面视口归一化落回 `"chat"`）。
  - 修改 `web/src/domains/room/RoomConversationHeader.vue` 与 `web/src/domains/room/room-responsive.css`：移动端在 `流程` 后新增 `文件` 页签，并将窄屏 `<= 720px` 下 `.conversation-tabs` `gap` 收紧为 `12px`。
  - 新增 `web/tests/domains/workspace/mobileWorkspaceViewer.test.ts` 并更新 `web/tests/domains/room/useRoomPanel.test.ts`。
  - 无跨范围修改：严格未触碰 `T01` 独占文件及 `index.ts`、`RoomPage.vue`。
- 检查结果：
  - `cd web && corepack pnpm run test tests/domains/workspace/mobileWorkspaceViewer.test.ts tests/domains/room/useRoomPanel.test.ts tests/i18n.test.ts`：通过（3/3 文件，39/39 用例）。
  - `cd web && corepack pnpm run test tests/domains/workspace/t04Integration.test.ts`：通过（1/1 文件，5/5 用例）。
  - `cd web && corepack pnpm run lint`：通过（0 errors，0 warnings）。
  - `prettier --check`（9 个改动/新增文件）：全部符合 Prettier 格式。
  - `git diff --check`（9 个改动/新增文件）：通过。
- 风险与阻塞：无；全量 `typecheck` / `build` 留待 `T4/T03` 集成阶段与 `T01` 改动合流验证。
