# Task / 子任务 P3T2：mobile-commit-detail-and-inline-diff

最后修改时间: 2027-01-01 22:30:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（第 4 节，对应频道任务 `T13` / `0SQ6GBRA00415`，父任务 `T11`）
- **交付目标与验收**：完成 `A10`（待阶段三排期启动，暂不立即实施），在移动端闭环点选 Commit 查看详情抽屉、点击 Parent 跳转以及点击历史变更文件打开全屏只读 Inline Diff（复用 `WorkspaceDiffView.vue` `mobile=true`），并完整接入 `mobileBack.ts` 返回栈（Android 物理返回键/浏览器返回逐层退出）。
- **可写范围与前置依赖**：
  - 前置依赖：`P3-T1`（`T12`）。
  - 可写文件范围：
    - `web/src/domains/workspace/MobileGitCommitSheet.vue`（新建：基于 `AppSheet` 展示提交元信息、完整 SHA 一键复制、Author/Committer/时间、完整 Commit Body、可点击 Parent SHA 跳转、变更文件清单及状态/增删统计）
    - `web/src/domains/workspace/MobileWorkspaceViewer.vue`（扩展 `MobileViewerEntry` 支持 `viewKind: "commit-diff"` 与 `commitSha`/`commitShortSha`/`oldPath`，调用 `fetchWorkspaceGitCommitDiff` 并复用现有 `WorkspaceDiffView.vue` `mobile=true` Inline 模式、hunk 上下跳转、自动换行切换、二进制/截断守卫）
    - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`、`web/src/domains/room/RoomPage.vue`（对接 `open-commit-diff` 事件到 `MobileWorkspaceViewer` 并维护 `mobileBack.ts` 逐层返回栈：全屏 Diff → Commit 详情 Sheet → 历史列表）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/workspace/index.ts`
    - 配套测试：`web/tests/domains/workspace/mobileWorkspaceViewer.test.ts`、`web/tests/domains/workspace/mobileGitGraph.test.ts`、`web/tests/domains/room/RoomPageMobileWorkspace.test.ts`
- **实施步骤与检查入口**：
  1. 实现 `MobileGitCommitSheet.vue`，支持触控友好的 SHA 复制、Parent SHA 跳转定位与变更文件行（含重命名 `oldPath → path` 与 `+ins/-del` / 二进制标签）。
  2. 扩展 `MobileWorkspaceViewer.vue` 处理 `commit-diff` 条目：标题栏副标题显示 `<parentShortSha> → <shortSha>`（根提交显示初始提交），复用既有 Inline Diff 工具栏（hunk 计数器与上下跳转、自动换行开关、刷新按钮），保持既有文件预览与工作区 Diff 零回归。
  3. 完整接入 `mobileBack.ts` 返回栈，确保在 Capacitor Android 与移动浏览器上按返回键先关全屏 Diff、再关 Commit 详情 Sheet、再返回频道导航。
  4. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`，并在实机/移动视口验证触控体验。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待阶段三排期启动时确认。
- 实际变更与偏差：未启动（待排期）。
- 检查结果：未启动（待排期）。
- 风险与阻塞：归属阶段三，待阶段一、二收口后再排期实施。
