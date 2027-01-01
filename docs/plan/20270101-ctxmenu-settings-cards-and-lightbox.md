# Plan / 计划：ctxmenu-settings-cards-and-lightbox

最后修改时间: 2027-01-01 23:18:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-settings-cards-and-lightbox.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段三 / Flow 3.1；前置 1.1 `69ebd7cc`、1.2 `160ae5ac`、1.4 `1383a052`、2.1 `390d8ca8` 均已合入）
- 验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **设置页实体卡片右键复用既有 `...` 动作（新建 `web/src/domains/settings/settingsCardContextMenu.ts`）**：
   - 抽取三类设置实体卡片的纯函数动作构造器，确保与各自既有 `...` 菜单 100% 动作一致并严格遵守禁用与只读边界：
     - **已连接设备卡片**（`SettingsDeviceGroupCard.vue`）：
       - 本机设备卡片（`group.kind === "local"`）：仅当 `group.device.canRefresh` 时提供「刷新」（遵守 `isEndpointMenuDisabled(group.device.id)`）；
       - 远端设备卡片（`group.kind !== "local"`）：仅当 `hasDeviceRowMenu(device) || Boolean(shareUrl)` 时弹出，完整复用既有 `...` 动作（刷新、复制访问地址、重命名、移除[红字危险]，遵守 `isEndpointMenuDisabled` 与权限标志）；订阅 `onContextMenuOpen` 关闭自有下拉态（若受控）；
     - **公网网关卡片**（`RemoteGatewaysCard.vue`）：
       - 复用既有 `...` 动作：刷新（仅 `isGatewayEnabled(gw)` 时显示）、重命名 \| 删除（危险红字，**启用中 `isGatewayEnabled(gw)` 或 `busy` 时严格禁用**）；右键 `.gateway-card` 高亮 `.is-context-target`；
     - **已授权设备卡片**（`RemoteAuthGrantCard.vue`）：
       - 仅 `isActive`（`device.status === "active"`）卡片支持右键「撤销授权」（危险红字，`busy` 禁用）；**已撤销只读卡片（`!isActive`）绝不弹出写菜单**。

2. **图片灯箱右键与模态弹窗协同（`web/src/components/ImageLightbox.vue`）**：
   - 在 `<img class="image-lightbox-img">`（及按需图片舞台）挂载 `@contextmenu`（PC 桌面指针端启用，移动端/Android 零介入）：
     - 提供纯函数构造器 `buildImageLightboxContextMenuItems`（置于 `imageLightboxState.ts` 或同域 helper）：
       1. 下载图片（仅 `showBrowserDownload && !mediaBusy` 或可用下载入口时启用，复调 `handleBrowserDownload`）；
       2. 1:1 实际尺寸 / 适应窗口切换（与顶栏 `toggleZoomPreset` 一致，标签根据 `zoom === 1` 动态展示 `lightbox.actualSize` / `lightbox.resetZoom`）；
       3. 在新窗口打开原图（仅 `showExternalLink && currentImage` 合法链接时显示，通过 `window.open(currentImage.src, "_blank", "noopener,noreferrer")` 安全打开）。
   - **Reka-UI `DialogContent` 协同（关键）**：
     - `ImageLightbox.vue` 直接使用 `reka-ui` 的 `<DialogContent>`（z-index `75`，低于全局右键宿主 `95`），须对称接入 `@escape-key-down` 与 `@interact-outside` 守卫（`isContextMenuOpen() || isContextMenuDismissEvent(event) || isInteractionInContextMenuHost(event)` 时 `event.preventDefault()`），且在 `handleKeydown` 顶部遇到 `isContextMenuOpen()` 直接返回，防止右键灯箱图片后点外部/点菜单项/按 `Escape` 误关灯箱！

3. **Monaco 只读编辑器 & Diff 编辑器协作动作注入（新建 `web/src/domains/workspace/monacoContextActions.ts`）**：
   - **坚持通过官方 `editor.addAction` 扩展而非替换 Monaco 内置右键**，完整保留复制、查找、命令面板等原生能力；
   - 实现纯函数路径行号格式化与注册器：
     - `formatMonacoLocationReference(path: string, selection?: MonacoSelectionLike | null, position?: MonacoPositionLike | null): string`：
       - 规范化相对路径（正斜杠、去前导 `./`）；
       - 多行选区（`startLineNumber !== endLineNumber`，若选区末尾列为 1 则归并至 `endLineNumber - 1` 若仍大于起始行）：输出 `${path}#L${start}-L${end}`；
       - 单行或无选区（取当前光标 `lineNumber >= 1`）：输出 `${path}:${line}`；
       - 无有效行号时退化为 `${path}`。
     - `registerMonacoContextActions(editor, options): Monaco.IDisposable[]`：
       - 在 `contextMenuGroupId: "9_conflua"`（独立协作分组，紧邻内置导航/编辑项）注册最多 3 个动作（且只注册启用的项，绝不引入任何写/格式化/保存类动作）：
         1. `conflua.copyPathAndLine`：「复制路径与行号」→ 格式化 `path:line` / `path#Lstart-Lend`，经 `copyWorkspaceText` 安全写入剪贴板；
         2. `conflua.quoteLocationToChat`（仅 `canQuoteToChat` 为真时注册）：「引用位置到聊天框」→ 格式化为反引号引用（如 `` `src/main.rs:42` `` 或 `` `src/main.rs#L10-L20` ``）触发 `onQuoteLocation`（复用 Flow 1.4 的 `RoomPage.vue` `handleQuoteWorkspacePath` 闭环，注意 `formatWorkspacePathReference` 需兼容保留 `:line` 与 `#Lstart-Lend` 后缀！）；
         3. `conflua.openInExternalIde`（仅 `canOpenExternalIde` 为真时注册，即本机桌面态且非删除文件）：「在外部 IDE 打开当前行」→ 读取当前光标 `line` 与 `column` 调用 `onOpenExternalIde({ line, column })`，精确跳转至目标行号。
       - **严格生命周期管理**：每次 props（`path` / `canQuoteToChat` / `canOpenExternalIde` / `externalIdeLabel` / locale）变更或 `onBeforeUnmount` 时先调用所有已存 `IDisposable.dispose()` 再重新注册，防止复用编辑器实例时重复注册相同 action ID 报错。
   - **接入点**：
     - `WorkspaceMonacoEditor.vue`：新增可选 props `canQuoteToChat`、`canOpenExternalIde`、`externalIdeLabel`，新增 emits `quote-location`、`open-external-at-line`；
     - `WorkspaceDiffView.vue`：向 `diffEditor.getModifiedEditor()` 注册 3 项动作（仅当 `modifiedExists !== false` 时允许外部 IDE 打开当前行；对 `getOriginalEditor()` 亦注册复制路径与行号 / 引用位置），同样完整跟踪并 `dispose()` 全部 `IDisposable`；
     - `WorkspaceEditorStage.vue`：向 `WorkspaceMonacoEditor` 与 `WorkspaceDiffView` 透传 `canQuoteToChat`、`canOpenExternalIde`、`externalIdeLabel`、`modifiedExists` 并转发 `quote-location`（经既有 `quote-path` 上报 `RoomPage.vue`）与 `open-external-at-line`（带精确 `line` / `column` 经既有 `open-external` 上报 `RoomPage.vue`）；
     - 核查 `formatWorkspacePathReference`（`web/src/domains/workspace/workspaceContextMenu.ts`）确保传入 `src/main.rs:42` 或 `src/main.rs#L10-L20` 时不破坏行号/选区后缀且仍被反引号规范化包裹！

4. **分两拍无冲突协作纪律（与 Flow 2.3 Beat 2 并行）**：
   - **Beat 1（与 Flow 2.3 Beat 2 零重叠并行）**：完成上述全部组件、纯函数模块与单测（暂不触碰 `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 与 `web/src/domains/workspace/workspaceI18n.ts` 的 `WORKSPACE_DEFAULT_MESSAGES`，新增的 3 个 Monaco 动作键先在 `monacoContextActions.ts` 内建回退以保 `i18n.test.ts` 与 `t04Integration.test.ts` 100% 全绿）；
   - **Beat 2（待 Flow 2.3 独立提交后即时收口）**：将新增 Monaco 协作动作双语键对称写入 `workspaceI18n.ts`、`zh-CN.ts` 与 `en.ts`，运行全量前端门禁与构建后交独立验收。

## Implementation steps / 实施步骤

1. （Beat 1）新建 `web/src/domains/settings/settingsCardContextMenu.ts` 并接入 `SettingsDeviceGroupCard.vue`、`RemoteGatewaysCard.vue`、`RemoteAuthGrantCard.vue`（严格复用既有 `...` 动作与禁用/已撤销守卫）。
2. （Beat 1）更新 `web/src/components/imageLightboxState.ts` 与 `web/src/components/ImageLightbox.vue`：为灯箱预览图接入右键菜单（下载/缩放切换/打开原图）并补齐 `DialogContent` 的 `@escape-key-down` / `@interact-outside` / `handleKeydown` 协同守卫。
3. （Beat 1）新建 `web/src/domains/workspace/monacoContextActions.ts`，更新 `WorkspaceMonacoEditor.vue`、`WorkspaceDiffView.vue`、`WorkspaceEditorStage.vue`（及确认 `formatWorkspacePathReference` 保留行号/选区后缀），完成 `addAction` 注入与 `IDisposable` 释放闭环。
4. （Beat 1）编写/补齐单元测试：`web/tests/domains/settings/settingsCardContextMenu.test.ts`、`web/tests/components/ImageLightbox.test.ts`、`web/tests/domains/workspace/monacoContextActions.test.ts` 及 `workspaceContextMenu.test.ts`（行号/选区引用格式化）。
5. （Beat 2，Flow 2.3 提交后）将新增 Monaco 协作动作双语键对称写入 `workspaceI18n.ts`、`zh-CN.ts`、`en.ts`，补齐 `t04Integration.test.ts`，运行全量前端门禁与构建并回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：Monaco 实例复用（切换标签页或语言/主题）时必须先 `dispose()` 旧 action `IDisposable` 数组再重新注册，单测须显式验证重复更新无重复注册、卸载时 100% 释放。
