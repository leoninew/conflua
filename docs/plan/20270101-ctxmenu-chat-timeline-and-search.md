# Plan / 计划：ctxmenu-chat-timeline-and-search

最后修改时间: 2027-01-01 22:55:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-chat-timeline-and-search.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段二 / Flow 2.1；前置 Flow 1.1 `69ebd7cc` 与 Flow 1.2 `160ae5ac` 已合入）
- 验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **单层事件委托架构与 `MessageRow` `v-memo` 零退化**：
   - 在 `MessageTimeline.vue` 容器层（`.message-timeline-content`）挂载**唯一** `@contextmenu="handleTimelineContextMenu"`，通过 `target.closest("[data-message-id]")` 定位命中消息卡片，从 `rowsById` / `messagesById` O(1) 查找消息行状态；
   - **严格禁止**向 `MessageRow.vue` 逐行挂载 `<ContextMenuRoot>` 或修改 `MessageRow` 的 `v-memo` 依赖数组；
   - 仅在 `MemberActionMenuButton.vue` 按钮元素上补充轻量静态属性 `:data-member-action-id="interactiveMember?.id"`，供时间线单层委托准确识别消息头发送者/接收者成员右键（并订阅 `onContextMenuOpen` 同步关闭已有 `openMenuMessageId`）；
   - 乐观发送中消息（`row.isOptimistic === true`）严格过滤写操作与破坏性操作（可仅允许有非空文本选区时「复制选中内容」，无选区时直接跳过或仅提供安全只读项，不弹出引用/删除/导出）。

2. **精准 DOM 上下文分流与纯函数动作构造器（新建 `web/src/domains/room/messageContextMenu.ts`）**：
   - 实现 `resolveMessageContextHit(params)` 纯函数，按以下严格优先级判定命中上下文（先对 `event.target` 做 `#text` / `SVGElement` -> `Element` 归一化）：
     1. **命中消息头发送者/接收者成员按钮**（`[data-member-action-id]`，且不在选区拖选内）：复用 Flow 1.3 `memberSidebarAction.ts` 的 `buildAgentMemberMenuActions` / `buildSidebarContextMenuItems`（含复制会话 ID 与归档只读守卫）；
     2. **存在非空文本选区**（在 `contextmenu` 回调内**同步快照** `window.getSelection()?.toString().trim()`，且校验选区 `anchorNode`/`focusNode` 落在当前 `[data-message-id]` 卡片内，避免点击菜单时选区丢失或被其他卡片残留选区误判）：顶部优先「复制选中内容」 \| 核心消息操作（回复/引用[非归档]、查看详情、复制消息链接）；
     3. **命中代码块**（`.message-code-block`）：提取 `pre code` 文本，顶部优先「复制代码」 \| 核心消息操作；
     4. **命中工作区文件路径链接**（`[data-workspace-file-path]`）：提取 `path`、`line`、`column`，顶部展示「在文件视图中打开」、「复制路径」、（仅本机桌面态 `canOpenLocalActions`）「在外部 IDE 打开」 \| 核心消息操作；
     5. **命中外部链接**（`a[href]`，排除 `[data-workspace-file-path]` 且仅放行安全 `http:`/`https:`/`mailto:` 协议）：顶部展示「打开链接」、「复制链接」 \| 核心消息操作；
     6. **命中消息图片**（`.message-image-frame img` 且未处于 `hidden` 失败态）：顶部展示「查看大图」、「下载图片」、「复制图片链接」 \| 核心消息操作；
     7. **消息卡片常规正文/空白区（无选区）**：回复/引用（非归档）、复制全文、朗读/停止朗读（`speechSupported` 时） \| 查看详情、复制消息链接、导出 Markdown（非乐观且非忙碌）、折叠/展开（`showCollapseToggle` 时） \| 删除（非归档且非乐观，危险红字）。
   - 所有剪贴板写入统一安全捕获异常并给 toast 反馈，避免 Unhandled Promise Rejection；图片下载复用安全 `<a download>` 逻辑，外部链接使用 `window.open(url, "_blank", "noopener,noreferrer")`。

3. **工作区文件外链 IDE 跳转与搜索结果右键**：
   - `MessageTimeline.vue` 新增 prop `canOpenLocalActions?: boolean` 与 emit `openWorkspaceFileExternal: [payload: { path: string; line?: number; column?: number }]`；
   - `RoomPage.vue` 传入 `:can-open-local-actions="canOpenLocalDesktopWorkspace"`，处理 `@open-workspace-file-external`：复用既有 `resolveWorkspaceFileLink` 解析目标 `rootId` 与 `path` 后调用 `openExternalEditorTarget`（精确携带 `line` / `column`，未找到或存在歧义时按既有逻辑提示 toast）；
   - `RoomSearchPanel.vue`：在 `.room-search-result-item` 挂载 `@contextmenu`（调用 `openContextMenuFromEvent` 高亮 `.is-context-target`），提供纯函数构造的 3 项动作：「定位到上下文」（`emit("view-context", message)`）、「复制消息内容」（`copyText(messageText(...))` + toast）、「复制消息链接」（新增 `emit("copy-link", message)` 并在 `RoomPage.vue` 接至 `interactions.copyMessageLink`）。

4. **双语文案与并行文件边界**：
   - 在 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 新增对称的 `timeline` 上下文菜单键（如 `copySelection`、`copyCode`、`openInFileView`、`copyPath`、`openLink`、`copyUrl`、`viewFullImage`、`downloadImage`、`copyImageUrl`、`expandMessage`、`collapseMessage`、`copyMessageContent` 等，复用的既有键如 `reply`/`copy`/`view`/`copyLink`/`exportMarkdown`/`delete` 直接沿用）。
   - **并行避让边界**：本 Flow 禁止触碰 `TaskPanel.vue`、`TaskDagView.vue`、`useTaskDagViewport.ts`、`taskActions.ts` 及任务相关单测（归属并行 T9 Beat 1）。

## Implementation steps / 实施步骤

1. 新建 `web/src/domains/room/messageContextMenu.ts`：实现 `resolveMessageContextHit`、`buildMessageContextMenuItems`、`buildSearchResultContextMenuItems` 及安全链接/选区快照/图片下载辅助。
2. 更新 `web/src/domains/room/MemberActionMenuButton.vue`：增加 `:data-member-action-id="interactiveMember?.id"` 与 `onContextMenuOpen` 关闭自有菜单态。
3. 更新 `web/src/domains/room/MessageTimeline.vue`：在容器层挂载单层 `@contextmenu` 委托，保持 `MessageRow` 与 `v-memo` 零退化；接入 `canOpenLocalActions` 与 `openWorkspaceFileExternal`；订阅 `onContextMenuOpen` 同步关闭 `openMenuMessageId`。
4. 更新 `web/src/domains/room/RoomSearchPanel.vue`：为搜索结果行接入右键菜单（定位上下文、复制内容、复制链接）并新增 `copy-link` emit。
5. 更新 `web/src/domains/room/RoomPage.vue`：透传 `canOpenLocalActions`、接线 `@open-workspace-file-external`（复用 `resolveWorkspaceFileLink` + `openExternalEditorTarget`）与 `RoomSearchPanel` `@copy-link`。
6. 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补齐对称双语文案键。
7. 编写/补齐单元测试：
   - 新建 `web/tests/domains/room/messageContextMenu.test.ts`（覆盖 7 种命中上下文分流、选区即时快照、跨卡片残留选区隔离、安全协议过滤、乐观消息与归档只读守卫、本机 vs 远端显隐、搜索结果菜单）；
   - 补齐 `MessageTimeline`（验证单层委托且 `MessageRow` 不挂载菜单实例、不改 `v-memo`）与 `RoomSearchPanel` 右键单测。
8. 运行全量前端门禁与构建检查，完成后回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：选区文本必须在 `contextmenu` 同步阶段缓存并校验选区归属当前卡片；移动端（`<= 720px` / 触屏 / Android）由 `openContextMenuFromEvent` 直接放行，绝不干扰移动端长按选字。
