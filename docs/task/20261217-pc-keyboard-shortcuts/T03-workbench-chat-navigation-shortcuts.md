# Task / 子任务 T03：workbench-chat-navigation-shortcuts

最后修改时间: 2026-12-17 15:37:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-pc-keyboard-shortcuts.md`、`docs/plan/20261217-pc-keyboard-shortcuts.md`（任务 ID：`T03`，频道任务 `T3` / `0SJ8Q9QXW03RE`，方案修订：`rev2`）
- 交付与验收：
  - **聚焦消息输入框（默认 `Ctrl/Cmd + I`）**：聊天页直接聚焦消息编辑器，任务页自动切回聊天页并聚焦编辑器（归档只读频道无动作）；
  - **搜索聊天消息（默认 `Ctrl/Cmd + F`）**：聊天页展开并聚焦搜索框（若在任务页自动切回聊天页；已展开时聚焦并全选文字）；搜索激活且输入未改动时 `Enter` / `Shift + Enter` 步进下一条/上一条结果；搜索按钮接入 `AppTooltip` 响应式轻量快捷键提示；
  - **频道循环切换（默认 `Ctrl/Cmd + [` / `]`）**：在当前项目活跃频道间循环切换，不与频道树焦点下 `Alt + ↑ / ↓` 排序冲突；
  - **主视图切换（默认 `Alt + 1` / `Alt + 2`）**：在「聊天」与「任务」标签间快速切换；
  - **左右侧栏折叠/展开（默认 `Ctrl/Cmd + B` / `Ctrl/Cmd + \`）**：宽屏同步折叠/展开并持久化 `panelPreferences`，中屏（721–1024px）右侧键同步开关详情抽屉；侧栏折叠/展开按钮 Tooltip 附带响应式快捷键提示（取消快捷键时自动隐藏键帽）；
  - 所有工作台快捷键严格受 `RoomPage` `active.value`（`KeepAlive`）与 `!mobile.value` 守卫，并补齐 Vitest 单元测试；
  - 验收覆盖：`A04`、`A05`（工作台部分）、`A06`（工作台 Tooltip）、`A08`（工作台部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受），复用其冻结的 `keyboardShortcuts.ts`、`AppTooltip` `shortcut` 及 `zh-CN.ts`/`en.ts` 文案。
  - **可写文件范围（与 `T02`、`T04` 严格零重叠）**：
    - `web/src/domains/channel/channelSelection.ts`
    - `web/src/domains/room/RoomComposer.vue`
    - `web/src/domains/room/useComposerFocus.ts`
    - `web/src/domains/room/RoomConversationHeader.vue`
    - `web/src/domains/room/useRoomSearch.ts`
    - `web/src/domains/room/RoomWorkbench.vue`
    - `web/src/domains/room/RoomPage.vue`
    - `web/tests/domains/channel/channelSelection.test.ts`
    - `web/tests/domains/room/useRoomSearch.test.ts`
    - `web/tests/domains/room/useComposerFocus.test.ts`（新增）
    - `web/tests/domains/room/roomWorkbenchShortcuts.test.ts`（新增）
  - **共享约束**：禁止修改 `T01`、`T02`、`T04` 负责的文件（不得改动 `App.vue`、`RoomSwitcher.vue`、`DesktopPeerSwitcher.vue`、`ProjectDeviceShuttle.vue`、`SettingsPage.vue`、`i18n/`）；不得破坏 `SkillMessageEditor` 既有 `Enter`/`Shift+Enter`/`↑↓`/`/@` 补全交互与 `ChannelBar` 频道树 `Alt + ↑ / ↓` 排序。
- 技术方案与检查：
  1. **频道步进纯函数（`web/src/domains/channel/channelSelection.ts`）**：
     - 新增纯函数 `stepActiveChannelId(channels, currentChannelId, delta)`：活跃频道 `<= 1` 返回 `undefined`；当前频道在活跃列表内按 `(index + delta + length) % length` 循环返回；若当前处于已归档频道，`delta > 0` 返回首个活跃频道、`delta < 0` 返回末个活跃频道。
  2. **输入框聚焦（`RoomComposer.vue` + `useComposerFocus.ts`）**：
     - `RoomComposer.vue` 暴露 `focus: () => editor.value?.focus()`；
     - `useComposerFocus.ts` 扩展支持 `{ kind: "editor" }` 并导出 `focusEditorInChat(): Promise<void>`（复用既有 `TabsContent` 延迟挂载 post-flush watcher）。
  3. **聊天搜索增强与克制提示（`RoomConversationHeader.vue` + `useRoomSearch.ts`）**：
     - `focusSearchInput()` 聚焦 `input[type='search']` 后若已有文本调用 `input.select()`；
     - 搜索 `AppInput` 支持：当 `searchActive && searchText.trim() === searchKeyword && searchResultCount > 0` 时，`Enter` 步进下一条、`Shift + Enter` 步进上一条；其余情况走既有提交/刷新逻辑；
     - 桌面搜索按钮与窄屏详情抽屉按钮包裹 `AppTooltip`，传入响应式 `:shortcut="formatShortcutKeys(...)"`（用户取消时为空数组不显示键帽）与 `:aria-keyshortcuts`。
  4. **左右侧栏切换（`RoomWorkbench.vue`）**：
     - 新增并暴露 `toggleNavigation()` 与 `toggleDetails()`（宽屏控 `SplitterPanel` 自动持久化 `panelPreferences`，中屏 `compact` 控 `emit("toggleDetails")` 开关抽屉）；
     - 左右面板折叠/展开按钮 `AppTooltip` 传入响应式 `:shortcut` 与 `:aria-keyshortcuts`。
  5. **工作台快捷键总装（`RoomPage.vue`）**：
     - 绑定 `ref="workbench"` 到 `RoomWorkbench` 并处理 `@toggle-details="drawerOpen = !drawerOpen"`；
     - 用 `useKeyboardShortcut` 注册 8 个工作台级快捷键（全部前置 `active.value && !mobile.value && Boolean(snapshot.value)`）：`focus-composer`、`search-messages`（任务页先切 `chat` 再展开搜索）、`prev-channel`、`next-channel`、`switch-tab-chat`、`switch-tab-tasks`、`toggle-left-sidebar`、`toggle-right-panel`。
  6. **检查入口**：
     - `pnpm --dir web typecheck`
     - `pnpm --dir web lint`
     - `pnpm --dir web format`
     - `pnpm --dir web test`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-pc-keyboard-shortcuts.md`（`rev2`）；频道任务 `T3`（`0SJ8Q9QXW03RE`）；分配编号 `D03`；执行者 `前端开发-2`（`0SJ8Y02QW0121`，`antigravity`/`gemini-4-hydrogen`/`high`）；授权依据：频道 `0SJ7226KM03SQ` 消息 `#10`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022` + 已审查接受的 `T01` 未提交工作区交付）。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ7226KM03SQ` 定向 `@产品` 回报并引用派发消息。
- 接收记录：2026-12-17 15:23 `前端开发-2`（`0SJ8Y02QW0121`）依据频道 `0SJ7226KM03SQ` 消息 `#17`（分配编号 `D03`，频道任务 `T3` / `0SJ8Q9QXW03RE`）在工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`）接收任务并将任务 `T3` 状态置为 `in_progress`；已核对工作区存在 `T01` 引擎与文案基础后启动并行实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 `T03` 范围代码与单测交付，任务 `T3`（`0SJ8Q9QXW03RE`）保持 `in_progress` 待 `@产品` 审查验收。无阻塞。
- 交付：
  - `web/src/domains/channel/channelSelection.ts`：新增纯函数 `stepActiveChannelId(channels, currentChannelId, delta)`（与 `ActiveChannelCandidate` 类型），支持活跃频道循环切换、仅 `<= 1` 个活跃频道时返回 `undefined`、当前处于归档/未知频道时 `delta > 0` 切至首个活跃频道、`delta < 0` 切至末个活跃频道，不干扰 `ChannelBar.vue` 频道树 `Alt + ↑/↓` 排序；
  - `web/src/domains/room/RoomComposer.vue` & `web/src/domains/room/useComposerFocus.ts`：`RoomComposer.vue` 新增并暴露 `focus()`（非折叠态直接调用 `editor.value?.focus()`，折叠态展开后聚焦）；`useComposerFocus.ts` 扩展 `ComposerFocusTarget` 支持 `{ kind: "editor" }`、可选 `readonly` 守卫，并导出 `focusEditorInChat()`（`tasks` Tab 自动切回 `chat` 并通过既有 post-flush watcher 等待延迟挂载后聚焦，只读/归档频道或无可用编辑器时安全空操作）；
  - `web/src/domains/room/RoomConversationHeader.vue` & `web/src/domains/room/useRoomSearch.ts`：`focusSearchInput()`（及别名 `focusSearch()`）聚焦 `input[type="search"]` 并在已有文本时调用 `select()`；`useRoomSearch.ts` 的 `openSearch()` 支持从非 `chat` Tab 自动切回 `chat` 后再聚焦，并新增 `canStepOnEnter` 与 `submitOrStepSearch(delta)`；搜索 `AppInput` 接入 `onSearchKeydown`（`searchActive && searchText.trim() === searchKeyword && searchResultCount > 0` 时 `Enter`/`Shift+Enter` 分别步进下一条/上一条命中，忽略 IME 组合态 `isComposing`/`keyCode === 229`，关键词变更走原表单提交）；聊天/任务 Tab、搜索按钮与窄屏详情抽屉按钮包裹 `AppTooltip` 并接入响应式 `:shortcut="formatShortcutKeys(...)"`（移动端或已取消时自动隐藏键帽）与 `:aria-keyshortcuts="formatAriaKeyshortcuts(...)"`；
  - `web/src/domains/room/RoomWorkbench.vue`：新增 `toggleDetails` emit 并暴露 `toggleNavigation()` 与 `toggleDetails()`（宽屏控制 `SplitterPanel` 折叠/展开并同步持久化 `panelPreferences`，紧凑桌面 `compact` 控 `emit("toggleDetails")` 开关详情抽屉）；左右面板折叠与展开按钮 `AppTooltip` 接入响应式 `:shortcut` 与 `:aria-keyshortcuts`；
  - `web/src/domains/room/RoomPage.vue`：绑定 `ref="workbench"`、`@toggle-details="drawerOpen = !drawerOpen"` 及 `RoomConversationHeader` `:search-keyword="search.keyword.value"`，传入 `readonly: isArchivedChannel` 至 `useComposerFocus`；以 `active.value && !mobile.value && Boolean(snapshot.value)`（`focus-composer` 额外前置 `!isArchivedChannel.value`、`prev-channel`/`next-channel` 额外前置 `orderedActiveChannels.value.length >= 2`、`toggle-right-panel` 补充紧凑详情抽屉自关闭 `allowWhenModalOpen`）注册全部 8 个工作台级快捷键；
  - 单测：`web/tests/domains/channel/channelSelection.test.ts`、`web/tests/domains/room/useRoomSearch.test.ts`、`web/tests/domains/room/useComposerFocus.test.ts`（新增）、`web/tests/domains/room/roomWorkbenchShortcuts.test.ts`（新增）。
- 版本和证据：
  - 工作区基线：`develop`（基线 `c3ff8022` + `T01` 引擎 + 并行工作区），所有改动严格限定于 `T03` 可写文件边界内，未改动 `i18n/`、`keyboardShortcuts.ts`、`App.vue` 或 `T02`/`T04` 文件。
- 检查和验收：
  - `pnpm --dir web exec prettier --check src/domains/channel/channelSelection.ts src/domains/room/RoomComposer.vue src/domains/room/useComposerFocus.ts src/domains/room/RoomConversationHeader.vue src/domains/room/useRoomSearch.ts src/domains/room/RoomWorkbench.vue src/domains/room/RoomPage.vue tests/domains/channel/channelSelection.test.ts tests/domains/room/useRoomSearch.test.ts tests/domains/room/useComposerFocus.test.ts tests/domains/room/roomWorkbenchShortcuts.test.ts`：通过（All matched files use Prettier code style!）；
  - `pnpm --dir web typecheck`：通过（`vue-tsc --build` exit code 0）；
  - `pnpm --dir web exec eslint ...`（针对本任务全部 11 个新增/修改文件）：通过（0 errors, 0 warnings）；
  - `pnpm --dir web exec vitest run tests/domains/channel/channelSelection.test.ts tests/domains/room/useRoomSearch.test.ts tests/domains/room/useComposerFocus.test.ts tests/domains/room/roomWorkbenchShortcuts.test.ts`：通过（4 test files, 16 tests passed）；
  - `git diff --check`：通过（exit code 0）。
- 风险与未完成项：并行期间未执行全仓 `format:write` 及 `git commit`；`T03` 与 `T02`/`T04` 联调及全量 `pnpm --dir web test` / `build` 留待 `T05` 集成验收阶段执行。
