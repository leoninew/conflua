# Task / 子任务 T04：frontend-room-integration-and-ide-links

最后修改时间: 2026-12-26 21:22:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261225-workspace-file-workbench.md](../../intent/20261225-workspace-file-workbench.md)
  - 总计划：[20261225-workspace-file-workbench.md](../../plan/20261225-workspace-file-workbench.md)（修订 5 · 全量只读工作台）
  - 频道任务：`T5`（ID `0SMXZ516C063D`，父任务 `T1` / `0SMXZ0Z4M05P7`）
- **交付目标与验收**：
  - 将 `T03` 交付的独立多根只读侧边栏与右侧纯文件 Tab 舞台无缝整合进现网 Conflua 界面：保持顶栏 `App.vue` 与横向 `RoomSwitcher` 完全不动，在左侧面板顶部落地 **`频道 | 文件 (N)`** 一级切换；切至 `文件` 时右侧彻底不展示 `聊天室`、`流程` 与 `详情 | 队列`，直接渲染以文件/预览/Diff Tab 置顶的全宽全高只读舞台；同时接入聊天消息文件路径点击直达、本机外部 IDE 桌面桥接与设置项、Monaco 聚焦快捷键隔离以及中英文 `i18n` 收口，覆盖验收 **`A03`、`A04`、`A05`、`A06`、`A07`**。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（`T2`）、`T02`（`T3`）、`T03`（`T4`）。
  - 可写文件边界：
    - 修改 `web/src/domains/room/`（`RoomPage.vue`、`RoomWorkbench.vue`、`RoomConversationHeader.vue`、`useRoomPanel.ts`、`messageMarkdown.ts`、`MessageTimeline.vue`、`MessageDetails.vue`、`TaskDetails.vue` 及对应 CSS）
    - 修改 `web/src/domains/settings/`（常规设置区增加外部编辑器选择与自定义命令输入，仅本机目标态可见）
    - 修改 `web/src/services/shell/{desktopBridge,tauriAdapter}.ts`、`web/src/services/desktopShellUx.ts`、`web/src/services/preferencesApi.ts`、`web/src/services/keyboardShortcuts.ts`
    - 修改 `web/src/i18n/{zh-CN,en}.ts`（收口全部 `workspace.*` 与外部编辑器设置文案）
    - 新增/更新前端集成与路径解析单测
  - 共享约束：**不修改 `web/src/App.vue` 与顶部横向项目切页结构**；`频道` 视图下保持既有 `聊天室 | 流程`（不混入 `文件` 页签）与 `详情 | 队列` 零回归；外部 IDE 入口严格仅在 `canOpenLocalDesktopWorkspace`（本机桌面态且非远程主机）可见。
- **实施步骤与检查入口**：
  1. 在 `useRoomPanel.ts`、`RoomWorkbench.vue` 与 `RoomPage.vue` 落地左面板 `频道 | 文件 (N)` 一级切换（左栏收起为窄轨时支持窄轨快捷图标与 `Alt+1`/`Alt+2`）：
     - 桌面宽屏处于 `频道` 视图时，左栏展示 `频道 + 成员`，中栏保持原样 `聊天室 | 流程`，右栏保持原样 `详情 | 队列`；
     - 桌面宽屏切至 `文件` 视图时，左栏切换为 `WorkspaceMultiRootSidebar`（保留底部主机切换器与折叠按钮），右侧隐藏 `聊天室`/`流程` 与 `详情 | 队列`，直接渲染顶部为文件/Diff Tab 栏的全宽 `WorkspaceEditorStage`；
     - 移动窄屏（`<= 720px`）按 `seq:36` 本期不做：保持现网 4 页签（`频道 | 成员 | 聊天室 | 流程`）零回归，不展示桌面工作区入口且不加载 Monaco。
  2. 在 `messageMarkdown.ts` 与 `MessageTimeline.vue` 实现项目内相对路径与行号（`:line` / `#L10-L20`）安全识别与点击事件委派：点击路径自动切至左面板 `文件` 视图并锚定当前频道所属根定位目标文件与行号。
  3. 扩展 `desktopBridge.ts`、`tauriAdapter.ts`、`desktopShellUx.ts` 与 `preferencesApi.ts`，在多根文件工具栏、根节点操作、本地频道菜单与设置页「常规」接入外部 IDE 配置与「在外部 IDE 打开」（传递 `roomId` + `rootId` / `channelId` + 可选 `relativePath`/`line`）。
  4. 在 `keyboardShortcuts.ts` 增加 `.monaco-editor` 焦点豁免保护（防止全局 `Ctrl/Cmd+F`、`Ctrl/Cmd+K` 等劫持编辑器内操作），并补齐中英 `i18n` 文案。
  5. 补齐集成单元测试并运行：
     - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-file-workbench`（分支 `conflua/file-workbench`，基线 `41de43a3`）
- 实际变更与偏差：
  - **T03 复核 3 处细节修复**：
    - `web/src/domains/workspace/WorkspaceMultiRootSidebar.vue`：`focusSearch()` 改为 `async`，在 `changes` 切回 `files` 后 `await nextTick()` 再调用 `focus()` / `select()`。
    - `web/src/domains/workspace/WorkspaceEditorStage.vue`：新增 `isDiffBodyTruncatedEmpty`，当 `diffData.truncated` 且双侧内容均为空（而 `originalExists || modifiedExists`）时直接渲染保护卡片（含外部 IDE 按钮）；仅 `unifiedDiff` 超限截断且双侧文本仍在时展示顶部提示条 + 完整 Diff。
    - `web/src/domains/workspace/WorkspaceMarkdownView.vue`：补齐 `:global(.dark) .ws-markdown-body :deep(.code-tok-*)` 暗色语法高亮配色（对齐 `room-conversation.css:790`）。
  - **左面板「频道 | 文件」一级切换与纯净舞台**：
    - `web/src/domains/room/RoomWorkbench.vue`：新增 `filesMode` prop 与 `#rail-switcher` 窄轨插槽；`filesMode=true` 时隐藏右侧 `detailsPanel`、resize handle 与 compact details drawer，`频道` 态 100% 保持原样。
    - `web/src/domains/room/RoomPage.vue`：桌面端（`> 720px`）左侧顶部落地 `频道 | 文件 (N)` 一级切换（保留底部主机切换器与收起按钮，窄轨显示 `hash`/`folder-open` 图标切换）；`文件` 视图渲染 `WorkspaceMultiRootSidebar` 与全宽 `WorkspaceEditorStage`，使用 `v-show` 保留 `conversation-panel` 实例确保切回 `频道` 零重挂载、保留滚动/草稿/流程状态；移动窄屏（`<= 720px`）向 `useWorkspaceMultiRoot` 传空 `roomId` 且强制 `sidebarView="channels"`，零请求、零 Monaco、现网 4 页签零回归；**未修改 `web/src/App.vue` 与 `RoomSwitcher.vue`**。
    - `web/src/domains/room/room-sidebar.css`：新增 `50px` `.sidebar-mode-header`、`2px` 蓝色下划线激活样式、角标及窄轨切换器样式（通过 `.room-sidebar-has-switcher` 隐藏 `ChannelBar` 重复标题，零改动 `ChannelBar.vue`）。
  - **消息文件路径识别与直达**：
    - `web/src/domains/room/messageMarkdown.ts`：新增并导出 `parseWorkspaceFileReference(raw)`（支持 `:line`、`:line:col`、`#L10`、`#L10-L20` 与相对 Markdown 链接，拒绝 URL、`..`、`.git/`、绝对路径、命令与非法字符），在 `enableWorkspaceFileLinks: true` 时输出 `data-workspace-file-path` / `data-workspace-file-line` / `data-workspace-file-column`。
    - `web/src/domains/room/MessageTimeline.vue` & `room-conversation.css`：新增 `workspaceLinksEnabled` prop、`openWorkspaceFile` emit 与点击事件委派（`RoomPage` 仅桌面端启用），点击后切至 `文件` 视图并按当前频道对应根（`channel:<id>` 优先，否则 `main`）打开定位高亮行号；补充 `.message-workspace-file-link` 样式。
  - **外部 IDE 偏好、桌面桥接与设置页「常规」**：
    - `web/src/services/preferencesApi.ts` & `web/src/stores/preferences.ts`：扩展 `ExternalEditorPreference`（`"auto" | "vscode" | "cursor" | "windsurf" | "custom"`）、`externalEditor`、`externalEditorCommand` 与 `saveExternalEditor`。
    - `web/src/services/shell/desktopBridge.ts`、`web/src/services/shell/tauriAdapter.ts`、`web/src/services/desktopShellUx.ts`：接入 `POST /local/desktop/workspace/editor`，导出 `openWorkspaceInEditor` 与 `formatExternalEditorLabel`（严格受 `canOpenLocalDesktopWorkspace` 门控，解析 `status`/`code`/`editor`/`message`）。
    - `web/src/domains/settings/ExternalEditorSettingsCard.vue`（新建）、`settingsNavigation.ts`、`SettingsPage.vue`：仅在 `canOpenLocalDesktopWorkspace && !mobile` 时于「常规」挂载外部编辑器卡片，支持 5 档模式切换、自定义可执行路径校验与本地 `pickDesktopFile` 浏览。
    - `web/src/domains/room/MessageDetails.vue`：在全部 3 处本地频道菜单（默认/归档/普通）补充「在外部 IDE 打开」并处理 `editor_unavailable` 提示。
  - **快捷键隔离与中英 i18n 收口**：
    - `web/src/services/keyboardShortcuts.ts`：新增并导出 `isEventInMonacoEditor()`，焦点位于 `.monaco-editor` 内时豁免带 `mod` 修饰键的全局快捷键（防止 `Ctrl/Cmd+F`、`Ctrl/Cmd+K` 等劫持 Monaco），保留 `Alt+*` 导航；`PC_SHORTCUTS` 保持 13 项不变以零回归通过既有快捷键测试。
    - `web/src/i18n/{zh-CN,en}.ts`：补齐全部 70 项 `workspace.*` key、`workspace.tabs.*`（3 项）及 `externalEditor.*`（15 项），两语言 key 与插值参数完全对称；`RoomPage.vue` 通过 `provide(WORKSPACE_TRANSLATE_KEY, ...)` 注入真实 `t()`。
  - **快捷键偏差说明（需 `@产品` 确认）**：现网 `PC_SHORTCUTS` 中 `Alt+2` 已固定绑定为 `switch-tab-tasks`（流程），且 `tests/services/keyboardShortcuts.test.ts` 与 `tests/domains/room/roomWorkbenchShortcuts.test.ts` 均明确断言 `Alt+2 → tasks` 与 `PC_SHORTCUTS` 长度为 `13`。为保证零回归，本次保留 `Alt+1`（切回频道+聊天室）与 `Alt+2`（切回频道+流程），在 `RoomPage.vue` 额外绑定 `Ctrl/Cmd+P`（切至文件并聚焦跨根搜索框）与 `Alt+3`（切至文件）。如后续需将 `Alt+2` 重映射为「文件」、流程改用 `Alt+3`，可单开小变更调整。
  - **单测**：扩展 `web/tests/domains/room/messageMarkdown.test.ts`，新增 `web/tests/domains/workspace/t04Integration.test.ts`（i18n 70 项完整对称、Monaco 焦点豁免、`openWorkspaceInEditor` 守卫、截断空 Diff 保护卡与部分截断横幅、`ExternalEditorSettingsCard` 渲染）。
  - **边界确认**：未修改 `web/src/App.vue`、`RoomSwitcher.vue`、`ChannelBar.vue` 与主仓 `D:/SourceCodes/mywork/conflua`；未执行 `git commit`/`git push`。
- 检查结果（均在 `D:/SourceCodes/mywork/conflua-file-workbench/web` 实跑）：
  - `corepack pnpm run typecheck`：通过（0 errors）
  - `corepack pnpm run lint`：通过（0 errors）
  - `corepack pnpm run format`：通过（All matched files use Prettier code style）
  - `corepack pnpm run test`：通过（**189 test files / 1207 tests passed**）
  - `corepack pnpm run build`：通过（`vite v6.4.3`, `dist/index.html` 仅引用 `/static/assets/index-wXaq39S4.js` 与 `/static/assets/index-NtuyKBuM.css`）
  - **真实 `web/dist/assets/` 产物核验**：
    - 独立异步 chunk：`monacoRuntime-DgGAzvqI.js`（4,237.03 kB / gzip 1,096.52 kB）、`monacoRuntime-DEiXf3CR.css`（191.54 kB / gzip 28.53 kB）、`codicon-MIjLT6Vj.ttf`（154.52 kB）
    - 5 个离线 worker 已改写为 `/static/assets/*`：`editor.worker-Dmi6ECmB.js`、`css.worker-CyawC0NT.js`、`html.worker-CnkCuvt5.js`、`json.worker-D3GCTToh.js`、`ts.worker-ZsO55BPK.js`
    - 主入口 `index-wXaq39S4.js` 核验：`MonacoEnvironment=false`、`editor.worker=false`、`Static import check=false`（仅含动态 `import("./monacoRuntime-DgGAzvqI.js")`）
    - 外网 CDN（`jsdelivr` / `unpkg` / `cdnjs`）扫描：0 命中
  - `git diff --check -- web/`：通过
- 风险与阻塞：真实浏览器内多根文件树交互、Monaco Worker 执行、明暗主题切换与桌面壳唤起外部 IDE 实机联调待 `T05` 独立验收确认；`Alt+2` 与现网「流程」快捷键存在约定冲突，已在上方说明供产品确认。
