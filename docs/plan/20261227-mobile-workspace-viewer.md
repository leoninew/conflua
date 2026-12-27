# Plan / 计划：mobile-workspace-viewer

最后修改时间: 2026-12-27 18:00:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261227-mobile-workspace-viewer.md](../intent/20261227-mobile-workspace-viewer.md)（`Accepted`，验收 `A01`–`A06`）。
- 原型：Ardot **`Conflua 移动端文件查看`**（`cocraft://localhost/file/762547031821912?node_id=0%3A1`，8 块画板已定稿）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `9b1b5b28`）。

## Technical decisions / 技术设计与决策

### C01（零后端改动与按需懒加载策略）
- 直接复用现有 7 个只读端点 `/api/room/{room_id}/workspace/{roots,tree,search,file,raw,git/changes,git/diff}`，零后端代码与 Schema 改动。
- 在 `RoomPage.vue` 维护 `mobileWorkspaceActivatedRoomId = ref<string>("")`：
  - 切换 `currentRoomId` 时清空该标记；
  - 仅当 `!mobile.value` 或 `mobileWorkspaceActivatedRoomId.value === currentRoomId.value` 时，向 `useWorkspaceMultiRoot` 传入非空 `roomId`；
  - 当移动端用户首次切入 `activeMainTab === "files"` 或点击聊天消息文件路径时，将 `mobileWorkspaceActivatedRoomId.value = currentRoomId.value`，触发一次按需加载并在当前房间内复用缓存状态（切回聊天不销毁工作区状态）。

### C02（Monaco / Diff / Markdown 移动端适配契约 — T01 交付，T02 消费）
1. `web/src/domains/workspace/monacoLoader.ts`：
   - 新增选项类型 `export type MonacoReadOnlyViewOptions = { mobile?: boolean; wordWrap?: "on" | "off" };`
   - `createReadOnlyEditorOptions(theme?: ResolvedTheme, options?: MonacoReadOnlyViewOptions)`：
     - PC 默认值完全不变；
     - 当 `options?.mobile` 为 `true` 时覆写：`domReadOnly: true`、`fontSize: 12`、`lineHeight: 20`、`lineNumbersMinChars: 3`、`glyphMargin: false`、`folding: false`、`overviewRulerLanes: 0`、`hideCursorInOverviewRuler: true`、`contextmenu: false`、`padding: { top: 8, bottom: 16 }`、`scrollbar: { verticalScrollbarSize: 6, horizontalScrollbarSize: 6 }`；
     - `wordWrap: options?.wordWrap ?? "off"`。
   - `createReadOnlyDiffOptions(theme?: ResolvedTheme, renderSideBySide = true, options?: MonacoReadOnlyViewOptions)`：
     - PC 默认值完全不变；
     - 当 `options?.mobile` 为 `true` 时强制 `renderSideBySide: false`、`domReadOnly: true`、`hideUnchangedRegions: { enabled: true }`、`fontSize: 12`、`lineHeight: 20`、`lineNumbersMinChars: 3`、`glyphMargin: false`、`folding: false`、`overviewRulerLanes: 0`、`hideCursorInOverviewRuler: true`、`contextmenu: false`、`enableSplitViewResizing: false`、`scrollbar: { verticalScrollbarSize: 6, horizontalScrollbarSize: 6 }`；
     - `wordWrap: options?.wordWrap ?? "off"`。
2. `web/src/domains/workspace/WorkspaceMonacoEditor.vue`：
   - 新增可选 props：`mobile?: boolean`（默认 `false`）、`wordWrap?: boolean`（默认 `false`）；
   - 初始化时透传 `{ mobile: props.mobile, wordWrap: props.wordWrap ? "on" : "off" }`；监听 `props.wordWrap` / `props.mobile` 动态调用 `editor.updateOptions(...)`。
3. `web/src/domains/workspace/WorkspaceDiffView.vue`：
   - 新增可选 props：`mobile?: boolean`（默认 `false`）、`wordWrap?: boolean`（默认 `false`）；
   - 当 `props.mobile` 为 `true` 时强制单列行内模式（忽略外部 `renderSideBySide: true`）、隐藏双栏表头 `.ws-diff-panes-header`，初始化与 watch 透传 `mobile` / `wordWrap`。
4. `web/src/domains/workspace/WorkspaceMarkdownView.vue`：
   - 新增可选 prop `mobile?: boolean`（默认 `false`）与事件 `emit("preview-image", { src: string; alt: string })`；
   - 点击正文中的 `<img>` 且 `src` 非空时（不拦截外链锚点内跳转，优先处理普通图片点击），触发 `preview-image`；
   - 移动端样式（`.ws-markdown-scroll.is-mobile` 或 `@media (max-width: 720px)`）：内边距收紧为 `16px 14px 32px`，表格设置 `display: block; overflow-x: auto; max-width: 100%;` 防止宽表撑破 390px 视口。

### C03（`MobileWorkspaceBrowser.vue` 契约 — T01）
- Props：
  - `workspace: WorkspaceMultiRootStore`
  - `activeChannelId?: string | null`
  - `active?: boolean`（仅 `active` 为 `true` 时激活 `useBackHandler`）
- Emits：
  - `(e: "open-file", payload: { rootId: string; path: string }): void`
  - `(e: "open-diff", payload: { rootId: string; path: string }): void`
- 交互规格（严格对齐 Ardot `02` / `03` / `04` / `08`）：
  - **单行工具条**：左侧工作区根选择条（单根静态展示、多根点击打开 `AppSheet` 切换特定根或变更/搜索态的「全部工作区」）；右侧紧排 3 个 32×32 图标按钮，严格按 **`[Search]`、`[FileDiff]`、`[RefreshCw]`** 从左到右排列；
  - **按需展开搜索**：默认不显示搜索框；点 `[Search]` 激活软蓝态并在工具条下方展开搜索输入栏（自动聚焦），支持跨根/单根检索与根胶囊消歧；点 `×` 或按返回键清空并收起回单行；在变更态点 `[Search]` 自动切回文件搜索并展开输入框；
  - **目录钻取**：默认定位当前频道所属根（若无则 `main`），单层展示当前路径目录项（文件夹优先 + 右箭头；文件附体积与 Git 状态徽章），顶部在非根路径或始终显示可点击面包屑（`←` 返回上级 + 路径分段）；
  - **变更清单**：点 `[FileDiff]` 切换（按钮高亮软蓝），按根分组列出相对 `HEAD` 扁平变更文件（支持按当前选定根或全部根展示，保留非 Git 根与无变更空态）；
  - **下拉刷新 & 返回栈**：列表滚动容器接入 `usePullToRefresh`；`useBackHandler` 按 `rootSheetOpen` → `searchExpanded` → `currentDirPath !== ""` 逐层处理（确保 `active` 为 `true` 时生效）。

### C04（`MobileWorkspaceViewer.vue` 契约 — T02）
- 导出类型：
  ```ts
  export type MobileViewerEntry = {
    rootId: string;
    path: string;
    viewKind: WorkspaceTabViewKind;
    line?: number;
    column?: number;
    source?: "chat" | "browser" | "link";
  };
  ```
- Props：`open: boolean`、`workspace: WorkspaceMultiRootStore`、`initialEntry: MobileViewerEntry | null`
- Emits：`(e: "close"): void`
- 交互规格（严格对齐 Ardot `05` / `06` / `07` / `08`）：
  - 全屏固定覆盖层（`position: fixed; inset: 0; height: var(--app-viewport-height, 100dvh); padding-top: env(safe-area-inset-top); padding-bottom: env(safe-area-inset-bottom)`），彻底遮盖顶部 App Header 与 5 页签栏；
  - 维护内部浏览栈 `stack: MobileViewerEntry[]`：打开时重置为 `[initialEntry]`；点击 Markdown 相对链接压入新条目；切换 Markdown/SVG 源码↔预览或从 Diff 点击「查看源文件」直接更新或压入条目；点左上返回或 Android 返回键先弹栈、栈长度为 1 时 `emit("close")`；
  - 直接通过 `fetchWorkspaceFile` / `fetchWorkspaceGitDiff` 按当前栈顶条目加载数据（带 `AbortController` 与 `requestSeq` 防竞态，不污染 PC `workspace.tabs`）；
  - 若 `source === "chat"`，在顶栏下方展示轻提示条（如 `来自聊天室 · 已定位至第 698 行`）；
  - 图片文件或点击 Markdown 内工作区图片接入现有 `ImageLightbox`（支持缩放与 Android 保存相册/分享，且 `ImageLightbox` 自带 `useBackHandler` 优先出栈）；SVG 支持预览与源码切换；
  - 二进制与超限大文件展示守卫提示卡（无外部 IDE 按钮）；
  - 源码与 Diff 顶栏提供自动换行切换（`WrapText`）、复制内容（`Copy`，使用 `copyText`）、刷新（`RefreshCw`）；Diff 额外展示次级工具条（`+N/-M` 统计、`1 / N` 上下处变更跳转、查看源文件按钮且已删除文件禁用）；
  - 底部 `28px` 极简状态栏：左侧语言名（`formatLanguageLabel`），右侧只读状态（行号/换行态/变更进度/图片尺寸）。

### C05（锁定中英文 i18n 键表 — `T01` 与 `T02` 共用）
所有新增键挂在 `workspace.mobile.*` 下，同步写入 `workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：
- `workspace.mobile.allRoots`（`{count}`）
- `workspace.mobile.allRootsHint`
- `workspace.mobile.rootPickerTitle`
- `workspace.mobile.openSearch`
- `workspace.mobile.closeSearch`
- `workspace.mobile.searchMatchesCount`（`{count}`）
- `workspace.mobile.parentDir`
- `workspace.mobile.back`
- `workspace.mobile.fromChat`
- `workspace.mobile.fromChatLine`（`{line}`）
- `workspace.mobile.wordWrapOn`
- `workspace.mobile.wordWrapOff`
- `workspace.mobile.wordWrapStatusOn`
- `workspace.mobile.wordWrapStatusOff`
- `workspace.mobile.copyContent`
- `workspace.mobile.copiedContent`
- `workspace.mobile.binaryHint`（`{size}`）
- `workspace.mobile.truncatedHint`（`{size}`）
- `workspace.mobile.diffHeaderSubtitle`（`{sha}`）
- `workspace.mobile.diffHeaderNoHead`
- `workspace.mobile.inlineDiffLabel`
- `workspace.mobile.viewImageFullscreen`

### C06（移动端 5 页签与 `RoomPage.vue` 集成 — `T02` + `T03`）
- `useRoomPanel.ts`：`RoomMainTab = "channels" | "members" | "chat" | "tasks" | "files"`；`isMobileOnlyMainTab` 包含 `"files"`，PC 视口归一化时自动落回 `"chat"`。
- `RoomConversationHeader.vue` & `room-responsive.css`：移动端在 `tasks` 后新增 `<TabsTrigger value="files">{{ t("workspace.tabs.files") }}</TabsTrigger>`，`.conversation-tabs` 在 `<= 720px` 下 `gap: 12px`（既保证中文 5 页签单屏不挤，又保留横滑兜底）。
- `RoomPage.vue`：
  - `<MessageTimeline :workspace-links-enabled="true" ... />`；
  - 移动端 `handleOpenWorkspaceFile` 解析当前频道对应根（与 `messageWorkspaceImageContext` 一致：活跃 worktree 频道取 `channel:<id>`，其余取 `main`），设置 `mobileWorkspaceActivatedRoomId` 并直接打开 `MobileWorkspaceViewer`（不改变 `activeMainTab`）；
  - `<TabsContent v-if="mobile" value="files">` 承载 `<MobileWorkspaceBrowser>`，点击文件/变更打开 `MobileWorkspaceViewer`；
  - 视口从移动拉宽至桌面时，自动关闭移动端查看器，保持 PC 工作台 100% 零回归。

### C07（回退策略）
- 纯前端增量提交，零后端与 DB 改动；可按提交安全回退而不影响既有 PC 文件工作台与聊天协作。

## Implementation steps / 实施步骤

1. **阶段 1（并行零冲突实施：`T01`、`T02`）**：
   - **`T01`（`前端浏览开发`）**：完成 Monaco/Diff/Markdown 移动端调优与 `MobileWorkspaceBrowser.vue` 及对应单测。
   - **`T02`（`前端查看器开发`）**：完成 `MobileWorkspaceViewer.vue`、`useRoomPanel.ts`、`RoomConversationHeader.vue`、`room-responsive.css`、中英 `i18n` 及对应单测。
2. **阶段 2（集成联调：`T03`，依赖 `T01`、`T02`）**：
   - **`T03`（`前端查看器开发`）**：更新 `workspace/index.ts` 与 `RoomPage.vue`，补齐移动端集成测试并跑通 `web/` 全套检查与构建。
3. **阶段 3（独立验收：`T04`，依赖 `T03`）**：
   - **`T04`（`验收审查`）**：独立审查真实 diff、复跑全量 `web/` 门禁与 Monaco 分包核验，产出 `docs/verification/20261227-mobile-workspace-viewer.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1（`Accepted`，工作目录 `D:/SourceCodes/mywork/conflua`，分支 `develop` 基线 `9b1b5b28`，用户授权 `seq:11`、`seq:12`）；频道父任务 `T1`（`0SNH29PRG06G7`，主责 `产品`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SNH2ENZ405NJ`，`前端浏览开发`） | [T01-mobile-browser-and-monaco-tuning.md](../task/20261227-mobile-workspace-viewer/T01-mobile-browser-and-monaco-tuning.md) | 无 | Monaco/Diff/Markdown 移动端适配、`MobileWorkspaceBrowser.vue` 与单测；`A02`、`A04`、`A05` |
| T02 | `T3`（`0SNH2ET1405XF`，`前端查看器开发`） | [T02-mobile-viewer-and-i18n.md](../task/20261227-mobile-workspace-viewer/T02-mobile-viewer-and-i18n.md) | 无 | `MobileWorkspaceViewer.vue`、5 页签头部/panel/样式、中英 `i18n` 与单测；`A01`、`A04`、`A05`、`A06` |
| T03 | `T4`（`0SNH2GQEW0594`，`前端查看器开发`） | [T03-room-integration-and-tests.md](../task/20261227-mobile-workspace-viewer/T03-room-integration-and-tests.md) | `T2`、`T3` | `workspace/index.ts`、`RoomPage.vue` 集成（5 页签、按需懒加载、消息路径直达）与集成单测；`A01`、`A03`、`A05`、`A06` |
| T04 | `T5`（`0SNH2W4GR04FF`，`验收审查`） | [T04-verification-and-review.md](../task/20261227-mobile-workspace-viewer/T04-verification-and-review.md) | `T4` | 独立 diff 审查、全量 `web/` 门禁与 Monaco 异步分包核验、验证报告；`A01`–`A06` |

- 集成顺序与责任：`T01` 与 `T02` 可写文件完全隔离，可并行推进；两者交付后由 `T03` 统一集成收口并跑通完整构建测试；最终由 `T04` 独立验收。

## Checks and review / 检查与审查记录

- 前端检查入口（`web/`）：
  - `corepack pnpm run typecheck`
  - `corepack pnpm run lint`
  - `corepack pnpm run format`
  - `corepack pnpm run test`
  - `corepack pnpm run build`（并核验主入口零静态引入 Monaco、离线 worker 完好）
- 仓库基线检查：`git diff --check`（核验 `src/`、`migrations/`、`desktop/`、`mobile/` 零改动）。
