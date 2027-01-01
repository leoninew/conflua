# Plan / 计划：ctxmenu-workspace-file-workbench

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-workspace-file-workbench.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段一 / Flow 1.4；前置 Flow 1.1 `69ebd7cc` 与 Flow 1.2 `160ae5ac` 均已合入）
- 验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **多根工作区 Store 能力补齐（`web/src/domains/workspace/useWorkspaceMultiRoot.ts`）**：
   - 新增标签批量管理方法（均正确中止被关闭标签页的 `tabAbortControllers` 请求并维护合法 `activeTabKey`）：
     - `closeOtherTabs(tabKey: string)`：仅保留目标 `tabKey`（若目标存在；若原激活标签被关则激活目标标签）；
     - `closeTabsToRight(tabKey: string)`：关闭 `tabKey` 右侧全部标签页（若当前激活标签在被关范围内则切至 `tabKey`）；
     - `closeAllTabs()`：中止全部标签请求、清空 `tabs` 并置 `activeTabKey = null`。
   - 新增目录管理辅助：
     - `collapseRootSubdirs(rootId: string)`：收起该 `rootId` 下所有已展开的子目录（清理 `expandedDirKeys` 中前缀为 `${rootId}\0` 的条目，保留根目录本身展开态）；
     - `refreshDir(rootId: string, path: string)`：调用 `loadDir(rootId, path, true)` 强制刷新该目录。

2. **工作区右键菜单纯函数真源（`web/src/domains/workspace/workspaceContextMenu.ts`）**：
   - 严格只读：零写盘、零文件重命名/删除、零 Git 写操作；
   - 导出路径引用格式化函数 `formatWorkspacePathReference(path: string): string`：规范化正斜杠路径（去前导 `./`），输出反引号包裹形式 `` `src/main.rs` ``，保证与现有聊天路径直达正则双向识别；
   - 导出 7 个纯函数菜单构造器（接收 `translate: WorkspaceTranslateFn` 与动作回调，统一复用 `ContextMenuItem`）：
     1. `buildWorkspaceTabContextMenuItems`：关闭、关闭其他标签页（仅 1 个标签时禁用）、关闭右侧标签页（右侧无标签时禁用）、关闭全部标签页 \| 刷新内容、查看源码 / 打开预览（Markdown/SVG）、查看源文件（Diff Tab 且 `modifiedExists !== false` 时启用，文件已删除时禁用） \| 复制相对路径、引用路径到聊天框（活跃非归档频道启用，归档只读态禁用） \|（仅本机桌面态）在外部 IDE 打开（删除态禁用）、在文件管理器中显示（文件 Reveal，删除态禁用）；
     2. `buildWorkspaceRootContextMenuItems`：刷新此根目录、折叠下级目录、复制目录路径 \|（仅本机桌面态）在外部 IDE 打开、在文件管理器中打开、在终端中打开；
     3. `buildWorkspaceDirContextMenuItems`：刷新此目录、复制相对路径 \|（仅本机桌面态）在文件管理器中打开、在终端中打开（调用 Flow 1.2 `rootId + relativePath`）；
     4. `buildWorkspaceFileContextMenuItems`（文件树文件节点 & 跨根搜索结果共用）：打开（Markdown/SVG 提供「打开预览」与「查看源码」）、查看变更 Diff（仅当该文件存在 Git 变更状态时） \| 复制相对路径、复制文件名、引用路径到聊天框（归档态禁用） \|（仅本机桌面态）在外部 IDE 打开、在文件管理器中显示（文件 Reveal）；
     5. `buildWorkspaceChangeFileContextMenuItems`：查看 Diff、查看源文件（文件状态非删除 `D` 时启用） \| 复制相对路径、引用路径到聊天框（归档态禁用） \|（仅本机桌面态）在外部 IDE 打开（非删除态启用）、在文件管理器中显示（非删除态启用）；
     6. `buildWorkspaceChangeRootContextMenuItems`：刷新变更 \|（仅本机桌面态）在外部 IDE 打开、在文件管理器中打开、在终端中打开；
     7. `buildWorkspaceMarkdownContextMenuItems`：命中非空文本选区 → 优先「复制选中内容」（缓存选区文本）；命中代码块（`.ws-md-code-block`）→ 优先「复制代码」；命中图片（`img`）→「查看大图」「复制图片地址」；常规区 → 查看源码、刷新 \|（仅本机桌面态）在外部 IDE 打开。

3. **工作区组件右键接线（不强切当前 Tab，移动端零介入）**：
   - `WorkspaceEditorStage.vue`：顶部 `.ws-tab` 挂载 `@contextmenu`，右键非当前 Tab 仅高亮 `.is-context-target` 并针对该 `tab` 执行关闭/刷新/切换/复制/引用/外部打开，**绝不调用 `selectTab`**；透传 `open-explorer`、`quote-path` 事件，支持 `canQuoteToChat` 与 `canOpenLocalActions` props。
   - `WorkspaceFileTree.vue`、`WorkspaceTreeBranch.vue`、`WorkspaceMultiRootSidebar.vue`：根目录行、子目录行、文件行、跨根搜索结果行均挂载 `@contextmenu`，透传 `open-explorer`、`open-terminal`、`open-external-file`、`quote-path`。
   - `WorkspaceChangesList.vue`：变更根分组头与变更文件行挂载 `@contextmenu`，准确识别删除状态（`D` / `deleted`）禁用源文件/Reveal/IDE 项。
   - `WorkspaceMarkdownView.vue`：仅 `!mobile` 时在 `.ws-markdown-scroll` 挂载 `@contextmenu`，按选区 / `.ws-md-code-block` / `img` / 空白区分流。

4. **「引用路径到聊天框」协作闭环（`RoomComposer.vue` + `RoomPage.vue`）**：
   - `RoomComposer.vue` 暴露 `insertText(text: string): boolean`（复用 `editor.value?.insertText(...)` 并在插入前展开折叠态、插入后聚焦编辑器；绝不触发发送）；
   - `RoomPage.vue` 响应工作区 `quote-path` 事件：当 `!isArchivedChannel.value` 时切换 `sidebarView.value = "channels"`、`activeMainTab.value = "chat"`，`await nextTick()` 后调用 `composerRef.value?.insertText(...)` 将规范化路径写入当前输入框并聚焦；
   - `RoomPage.vue` 响应工作区 `open-explorer` 与 `open-terminal` 事件，调用 Flow 1.2 扩展的 `openWorkspaceInExplorer(roomId, channelId, { rootId, relativePath })` 与 `openWorkspaceInTerminal(roomId, channelId, { rootId, relativePath })` 并统一 toast 报错处理。

5. **分两拍无冲突协作纪律（与 Flow 1.3 并行）**：
   - **Beat 1（与 Flow 1.3 零重叠并行）**：完成全部 `web/src/domains/workspace/*`、`web/src/domains/room/RoomComposer.vue` 与 `web/tests/domains/workspace/*` 的编码与单测（暂不修改 `RoomPage.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 与 `workspaceI18n.ts` 的 `WORKSPACE_DEFAULT_MESSAGES`，在 `workspaceContextMenu.ts` 内先保留完整默认英文回退以保持 `t04Integration.test.ts` 与 `i18n.test.ts` 全绿）；
   - **Beat 2（待 Flow 1.3 独立提交后即时合流）**：将 `workspace.contextMenu.*` 键对称落盘到 `workspaceI18n.ts`、`zh-CN.ts`、`en.ts`，并补齐 `RoomPage.vue` 工作区右键事件接线与全量验证。

## Implementation steps / 实施步骤

1. （Beat 1）更新 `web/src/domains/workspace/useWorkspaceMultiRoot.ts`：新增 `closeOtherTabs`、`closeTabsToRight`、`closeAllTabs`、`collapseRootSubdirs`、`refreshDir`，并补充单测。
2. （Beat 1）新建 `web/src/domains/workspace/workspaceContextMenu.ts`：实现 `formatWorkspacePathReference` 及 7 类纯函数右键菜单构造器，并编写 `web/tests/domains/workspace/workspaceContextMenu.test.ts`。
3. （Beat 1）更新 `WorkspaceEditorStage.vue`、`WorkspaceFileTree.vue`、`WorkspaceTreeBranch.vue`、`WorkspaceMultiRootSidebar.vue`、`WorkspaceChangesList.vue`、`WorkspaceMarkdownView.vue` 与 `RoomComposer.vue`：接入右键事件、目标高亮、剪贴板复制与 `insertText` 暴露，补充组件单测。
4. （Beat 2，Flow 1.3 提交后）同步 `workspace.contextMenu.*` 键至 `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`，在 `web/src/domains/room/RoomPage.vue` 完成 `open-explorer`、`open-terminal`、`open-external-file` 与 `quote-path` 闭环接线并补充集成测试。
5. 运行全量前端门禁（`typecheck`、`lint`、`format`、`test`、`build`）与 `git diff --check` 并回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：Diff Tab 删除文件态（`modifiedExists === false`）与 Git 变更列表删除行（`D`）必须禁用「查看源文件」「在文件管理器中显示」「在外部 IDE 打开」，防止触发 `file_not_found` 错误；所有改动严格只读，零文件系统或 Git 写操作。
