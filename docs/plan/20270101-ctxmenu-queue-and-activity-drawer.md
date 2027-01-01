# Plan / 计划：ctxmenu-queue-and-activity-drawer

最后修改时间: 2027-01-01 23:04:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-queue-and-activity-drawer.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段二 / Flow 2.3；前置 Flow 1.1 `69ebd7cc` 已合入）
- 验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **投递队列行右键（`web/src/domains/room/MessageQueue.vue`）**：
   - 在 `<tr v-for="row in rows">` 挂载 `@contextmenu` 与 `@keydown`（经 `openContextMenuFromEvent` / `openContextMenuFromKeyboard`，高亮 `.is-context-target`）；
   - 提供纯函数构造器 `buildMessageQueueContextMenuItems`（置于新建 `web/src/domains/room/activityDrawerContextMenu.ts`）：
     - 查看消息详情（`emit("select", row.message.id)`）；
     - 移出队列（`tone: "destructive"`，严格沿用既有 `loading || loadingMore || removingId !== null` 禁用守卫，点击触发 `emit("remove", row.message.id)`）。

2. **成员活动抽屉三视图右键与外点关闭防误伤（`MemberActivityDrawer.vue`、`ActivityRawLogView.vue`、`readonlyTerminalViewport.ts`、`useMemberTerminalDrawer.ts`）**：
   - **关键防误关风险收口（Intent 风险项）**：
     - 在 `MemberActivityDrawer.vue` 的 `OUTSIDE_DISMISS_IGNORE_SELECTOR` 增补 `[data-context-menu-host]`（或复用 `CONTEXT_MENU_HOST_SELECTOR`）；
     - 在 `shouldDismissActivityDrawerOnPointerDown` 中纳入 `isContextMenuDismissEvent(event)` 与 `isContextMenuOpen()` / `[data-context-menu-host]` 判定，确保在抽屉内打开全局 `AppContextMenuHost` 后点击菜单项或点外部仅关闭菜单、绝不误关抽屉！
     - 同步更新 `web/tests/stores/memberActivity.test.ts` 补齐防误关单测。
   - **Xterm 只读终端选区能力补齐**：
     - `web/src/services/terminal/readonlyTerminalViewport.ts`：为 `ReadonlyTerminalLike` 增加可选 `getSelection?: () => string`，在 `ReadonlyTerminalViewport` 暴露 `getSelection(): string`（销毁或未提供时返回 `""`）；
     - `web/src/services/terminal/useMemberTerminalDrawer.ts`：暴露 `getTerminalSelection(): string`（调用 `viewport?.getSelection() ?? ""`）。
   - **三视图上下文菜单纯函数构造器（`web/src/domains/room/activityDrawerContextMenu.ts`）**：
     1. **结构化活动流视图**（`protocol === "events" && viewMode === "activity"`，挂载于 `.activity-scroll-viewport`）：
        - 同步快照容器内非空文本选区（校验选区归属该容器），有选区时顶部显示「复制选中内容」 \| 「全部展开」、「全部折叠」、「切换至原始日志」、「清空视图」（抽屉顶部标题区/状态栏不叠菜单）；
     2. **原始日志视图**（`protocol === "events" && viewMode === "raw"`，挂载于 `ActivityRawLogView.vue` 或 `.activity-scroll-viewport`）：
        - 有容器内非空选区时顶部显示「复制选中内容」；提供「复制全部日志」（`!rawLogText` 时禁用） \| 「切换至活动视图」、「清空视图」；
     3. **Xterm 只读终端画布**（`protocol !== "events"`，挂载于 `.member-activity-canvas`）：
        - 优先读取 `getTerminalSelection()`，为空时回退容器内 `window.getSelection()`；提供「复制选中内容」（无选区时置灰 `disabled: true`） \| 「清空终端」；彻底取代 Xterm 区域弹出的浏览器默认菜单。
   - 所有剪贴板写入安全捕获拒绝（`.catch(() => undefined)`）并按需反馈 toast，绝不产生 Unhandled Promise Rejection。

3. **输入区与编辑区原生右键放行回归锁定**：
   - 在 `web/tests/services/desktopContextMenuGuard.test.ts`（或专用回归单测）中显式覆盖：
     - `SkillMessageEditor`（TipTap `.ProseMirror` / `[contenteditable="true"]` 及其内部 `#text` 子节点）；
     - 搜索框（`RoomConversationHeader` / `WorkspaceMultiRootSidebar` 的 `<input type="search">`）；
     - 表单 `<input>` 与 `<textarea>`；
     - 确认在 Tauri 桌面壳 Release 态下 `desktopContextMenuGuard` 100% 放行原生编辑菜单（绝不调用 `preventDefault()`）。

4. **分两拍无冲突协作纪律（与 Flow 2.2 Beat 2 并行）**：
   - **Beat 1（与 Flow 2.2 Beat 2 零重叠并行）**：完成 `activityDrawerContextMenu.ts`、`MessageQueue.vue`、`MemberActivityDrawer.vue`、`ActivityRawLogView.vue`、`readonlyTerminalViewport.ts`、`useMemberTerminalDrawer.ts` 及全部单测（不触碰 `RoomPage.vue`、`zh-CN.ts`、`en.ts`，新增键暂通过 `translate` 参数与内建回退渲染以保持 `i18n.test.ts` 全绿）；
   - **Beat 2（待 Flow 2.2 独立提交后即时收口）**：将新增键对称写入 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`，跑全量前端门禁与构建后交独立验收。

## Implementation steps / 实施步骤

1. （Beat 1）扩展 `web/src/services/terminal/readonlyTerminalViewport.ts` 与 `web/src/services/terminal/useMemberTerminalDrawer.ts` 暴露 `getSelection` / `getTerminalSelection`。
2. （Beat 1）新建 `web/src/domains/room/activityDrawerContextMenu.ts`：实现投递队列行与活动抽屉三视图右键菜单纯函数构造器及安全复制/选区快照辅助。
3. （Beat 1）更新 `web/src/domains/room/MessageQueue.vue` 接入队列行右键与忙碌禁用守卫。
4. （Beat 1）更新 `web/src/domains/room/MemberActivityDrawer.vue`（及按需 `ActivityRawLogView.vue`）：加固 `shouldDismissActivityDrawerOnPointerDown` 防菜单误关抽屉，接入活动流 / 原始日志 / Xterm 三视图右键。
5. （Beat 1）编写/补齐单测：`web/tests/domains/room/activityDrawerContextMenu.test.ts`、`web/tests/domains/room/MessageQueue.test.ts`、`web/tests/stores/memberActivity.test.ts`、`web/tests/services/terminal/readonlyTerminalViewport.test.ts` 及 `web/tests/services/desktopContextMenuGuard.test.ts`（锁死 `SkillMessageEditor` `.ProseMirror`、搜索框、`<input>`/`<textarea>` 放行回归）。
6. （Beat 2，Flow 2.2 提交后）补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 新增对称键，运行全量前端门禁与构建并回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：`MemberActivityDrawer` 打开期间点击全局右键菜单绝不可误关抽屉；本方案不替换 TipTap/输入框原生右键，严格守住编辑区基本盘。
