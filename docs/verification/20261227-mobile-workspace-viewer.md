# Verification / 验证：mobile-workspace-viewer

最后修改时间: 2026-12-27 18:30:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据与基线**：
  - 意图：[20261227-mobile-workspace-viewer.md](../intent/20261227-mobile-workspace-viewer.md)（`Accepted`，验收 `A01`–`A06`）
  - 计划：[20261227-mobile-workspace-viewer.md](../plan/20261227-mobile-workspace-viewer.md)（`Accepted`，契约 `C01`–`C07`）
  - 原型：Ardot `Conflua 移动端文件查看`（8 块 390×844 定稿画板）
  - 仓库与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `9b1b5b28`，未执行 `git commit`）
- **实际差异范围（纯前端 `web/` + 工程文档，零后端/原生改动）**：
  - 修改（14 个）：
    - `web/src/domains/workspace/monacoLoader.ts`
    - `web/src/domains/workspace/WorkspaceMonacoEditor.vue`
    - `web/src/domains/workspace/WorkspaceDiffView.vue`
    - `web/src/domains/workspace/WorkspaceMarkdownView.vue`
    - `web/src/domains/workspace/workspaceI18n.ts`
    - `web/src/domains/workspace/index.ts`
    - `web/src/domains/room/useRoomPanel.ts`
    - `web/src/domains/room/RoomConversationHeader.vue`
    - `web/src/domains/room/room-responsive.css`
    - `web/src/domains/room/RoomPage.vue`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/tests/domains/room/useRoomPanel.test.ts`
    - `web/tests/domains/workspace/workspaceComponents.test.ts`
  - 新增代码与测试（5 个）：
    - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`
    - `web/src/domains/workspace/MobileWorkspaceViewer.vue`
    - `web/tests/domains/workspace/mobileWorkspaceBrowser.test.ts`
    - `web/tests/domains/workspace/mobileWorkspaceViewer.test.ts`
    - `web/tests/domains/room/RoomPageMobileWorkspace.test.ts`
  - 禁改边界核验：`src/`、`migrations/`、`desktop/`、`mobile/`、`web/src/App.vue`、`web/src/domains/room/RoomSwitcher.vue` 均 **零改动**。
- **子任务交付与两轮审查闭环**：
  - `T01`（`T2`）：Monaco/Diff/Markdown 移动端调优与 `MobileWorkspaceBrowser.vue`；
  - `T02`（`T3`）：`MobileWorkspaceViewer.vue`、5 页签头部/panel/样式及 22 项 `workspace.mobile.*` 中英对称文案；
  - `T03`（`T4`）：`workspace/index.ts` 与 `RoomPage.vue` 集成（按需懒加载、第 5 页签、消息路径直达全屏查看器、切宽屏归一化）；
  - `T04`（`T5`）独立审查两轮闭环：首轮检出 3 项 P1 与 2 项 P2 均已在第二轮完成定向修复、回归单测补齐并复验通过：
    1. `P1-1`（已闭环）：`MobileWorkspaceViewer.vue` `loadCurrentEntry` 在缓存命中返回前无条件执行 `abortActiveRequest()` 与 `requestSeq.value += 1`（并拆分 `imageRefreshTick` 仅在 `force` 时刷新图片缓存键），彻底消除 `a.md -> 慢 b.md -> Back` 时旧响应覆盖当前文件竞态；已增补双场景回归单测。
    2. `P1-2`（已闭环）：`RoomPage.vue` 为 `MobileWorkspaceBrowser :active` 与 `MobileWorkspaceViewer :open` 补齐 `active &&` `<KeepAlive>` 门控，并在 `onPauseReads`、`onBeforeOpenChannel`、`tryApplyPendingShare` 中调用 `closeMobileViewer()`；`MobileWorkspaceBrowser.vue` 失活时关闭并门控 `<AppSheet :open="active && rootSheetOpen">`；`MobileWorkspaceViewer.vue` 补充 `onDeactivated` 中止在途请求/关闭灯箱，并将 `useBackHandler` 收敛为 `props.open && Boolean(currentEntry.value)`；已增补失活释放返回键回归单测。
    3. `P1-3`（已闭环）：`MobileWorkspaceBrowser.vue` 在 `effectiveRootId` 自动切换时重置 `currentDirPath`、`toggleChangesMode` 切入变更态调用 `closeSearch()` 清理旧检索、`refreshCurrent` 覆盖非 `expandedRootIds` 次根根目录强刷与搜索态刷新；已增补对应回归单测。
    4. `P2-1`（已闭环）：`MobileWorkspaceViewer.vue` 状态栏改用 `statusBarRightItems` 数组拼接消除 SVG 预览缺分隔符、源码加载/报错前导孤点与守卫态显示“不换行”问题，并在二进制/超限态通过 `canTogglePreviewSource` 隐藏无效预览↔源码按钮；已增补回归单测。
    5. `P2-2`（已闭环）：`monacoLoader.ts` 移动端 Diff 追加 `renderOverviewRuler: false`（PC 显式保持 `true`），并在 `WorkspaceDiffView.vue` `applyDiffViewOptions` 同步更新，在 390px 窄屏上释放 30px 有效阅读宽度；已增补单测断言。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `useRoomPanel.ts` 扩展 `"files"` 并纳入 `isMobileOnlyMainTab`（桌面视口归一化回 `"chat"`）；`RoomConversationHeader.vue` 仅在 `mobile` 渲染第 5 页签 `文件`，`room-responsive.css` 窄屏 `gap: 12px`；`RoomPage.vue` 切桌面态自动 `closeMobileViewer()` 且 PC 三栏与左栏 `频道 \| 文件` 零回归。已由 `useRoomPanel.test.ts`（28/28）与 `RoomPageMobileWorkspace.test.ts`（6/6）验证。 |
| A02 | 通过 | `MobileWorkspaceBrowser.vue` 实现单行工具条（单根静态/多根触发 `AppSheet` 切换单根或全部根；右侧严格按 `[Search]` `[FileDiff]` `[RefreshCw]` 排序）、按需展开跨根/单根搜索框与根胶囊消歧、单层文件夹钻取 + 可点击面包屑、相对 `HEAD` 扁平变更清单与 `+N/-M` 统计（含非 Git 根与空态）、`usePullToRefresh` 下拉刷新及切根/刷新状态一致性。已由 `mobileWorkspaceBrowser.test.ts`（8/8）验证。 |
| A03 | 通过 | `RoomPage.vue` 对 `<MessageTimeline>` 启用 `:workspace-links-enabled="true"`；移动端 `handleOpenWorkspaceFile` 按活跃 worktree 频道（`channel:<id>`）/主根（`main`）解析根并直接弹出全屏 `MobileWorkspaceViewer`（`source: "chat"`，带行号进 `"source"`，无行号 Markdown/SVG 进 `"preview"`），不切换 `activeMainTab`，关闭后无缝回到原聊天上下文。已由 `RoomPageMobileWorkspace.test.ts` 与 `mobileWorkspaceViewer.test.ts` 验证。 |
| A04 | 通过 | `WorkspaceMarkdownView.vue` 移动端启用紧缩内边距、表格横滑与正文图片 `preview-image` 接入 `ImageLightbox`（忽略外链锚点内图片），相对链接经 `resolveRelativeAssetPath` 阻断 `..`/`.git`/非法协议并压入查看器返回栈；`monacoLoader.ts` / `WorkspaceMonacoEditor.vue` / `WorkspaceDiffView.vue` 移动端生效 `domReadOnly: true`、`lineNumbersMinChars: 3`、关闭 `glyphMargin`/`folding`/`minimap`/`overviewRulerLanes`/`renderOverviewRuler`/`contextmenu`，Diff 强制 `renderSideBySide: false` + `hideUnchangedRegions: { enabled: true }` 并隐藏双栏表头，支持自动换行切换、复制、上下处变更跳转与查看源文件（已删除文件 `modifiedExists === false` 禁用）；图片复用 `/workspace/raw` + `ImageLightbox`（SVG 支持预览/源码切换）；二进制与超限大文件走结构化守卫卡且零外部 IDE 入口；PC 默认值 100% 零回归。已由 `workspaceComponents.test.ts`（8/8）与 `mobileWorkspaceViewer.test.ts`（12/12）验证。 |
| A05 | 通过 | `RoomPage.vue` 通过 `mobileWorkspaceActivatedRoomId` 实现移动端纯聊天零 `/workspace/*` 请求，仅首次切入 `文件` 或点击聊天路径按需激活并在房内复用缓存；生产构建核验 `web/dist/index.html` 零 Monaco 引用、主入口 `index-CRKhLRW5.js` 零静态引入 Monaco（仅动态 `import("./monacoRuntime-O7Ds9b-d.js")`）、5 个离线 worker 完整且无外网 CDN；`useBackHandler` 严格遵循 `ImageLightbox` > `MobileWorkspaceViewer`（含内部链接栈）> `AppSheet` > `MobileWorkspaceBrowser` LIFO 顺序，并受 `<KeepAlive>` `active` 门控与 `onDeactivated` 保护无泄漏。 |
| A06 | 通过 | `workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 新增 22 个 `workspace.mobile.*` 键名与 `{param}` 占位符 100% 对称（`tests/i18n.test.ts` 与 `mobileWorkspaceViewer.test.ts` 均通过）；全量前端 `typecheck`、`lint`、`format`、`test`、`build` 与 `git diff --check` 全部绿灯。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack pnpm run typecheck` | 通过（0 errors） |
| `cd web && corepack pnpm run lint` | 通过（0 errors, 0 warnings） |
| `cd web && corepack pnpm run format` | 通过（All matched files use Prettier code style） |
| `cd web && corepack pnpm run test` | 通过（193/193 test files，1251/1251 tests；含 `mobileWorkspaceBrowser.test.ts` 8、`mobileWorkspaceViewer.test.ts` 12、`RoomPageMobileWorkspace.test.ts` 6、`workspaceComponents.test.ts` 8、`useRoomPanel.test.ts` 28、`i18n.test.ts` 3） |
| `cd web && corepack pnpm run build` | 通过（49.09s；主入口 `dist/assets/index-CRKhLRW5.js` 2,643.70 kB / gzip 787.20 kB，独立异步分包 `dist/assets/monacoRuntime-O7Ds9b-d.js` 4,237.03 kB / gzip 1,096.52 kB） |
| `web/dist` Monaco 分包与离线 Worker 核验 | 通过：`dist/index.html` 零 `monaco` 引用；主入口零静态导入 Monaco，仅动态 `import("./monacoRuntime-O7Ds9b-d.js")`；5 个离线 worker（`editor.worker`、`json.worker`、`html.worker`、`css.worker`、`ts.worker`）完整；全量 `web/dist` 零外网 CDN 引用 |
| `git diff --check` 与禁改边界检查 | 通过（0 空白/冲突问题；`src/`、`migrations/`、`desktop/`、`mobile/`、`web/src/App.vue`、`web/src/domains/room/RoomSwitcher.vue` 零改动） |

## Risks and conclusion / 风险与结论

- **验收结论**：**通过（Accepted）**。全部验收标准 `A01`–`A06` 与计划契约 `C01`–`C07` 均已满足，首轮审查检出的 3 项 P1 与 2 项 P2 全部闭环并经第二轮全量门禁、回归测试与构建产物独立复验通过。
- **剩余低风险提示**：
  1. 本轮自动化门禁在 Node/Vitest（SSR + Noop Renderer）与 Vite 生产构建环境完成，建议后续发布或打包 Android APK 前在真机（Android Capacitor WebView / iOS Safari 390px）上对 Monaco 触控滚动、软键盘抑制、下拉刷新手感与深浅色对比做一次目视点检；
  2. `useWorkspaceMultiRoot` 沿用既有 `onBeforeUnmount` 钩子，在非组件实例的单元测试上下文中会产生 Vue 控制台提示（存量模式，不影响运行时与测试断言）；
  3. 依据流程约束，本次未执行 `git commit` / `git push`，待用户审阅确认后由主责按需提交。
