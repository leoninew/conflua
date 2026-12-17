# Verification / 验证：pc-keyboard-shortcuts

最后修改时间: 2026-12-17 15:43:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：
  - 严格对齐 `docs/intent/20261217-pc-keyboard-shortcuts.md`（`Accepted`）与 `docs/plan/20261217-pc-keyboard-shortcuts.md`（`rev2`，`Accepted`）；工作区 `D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `c3ff8022`（未自动 `git commit` / `git push`）。
  - 变更严格限定在纯前端 `web/`、中英文用户帮助文档 `help/content/` 与 SpecFlow 过程文档 `docs/`；未改动后端 `src/`、数据库迁移、`mobile/` 或 `gate/`。
- **各子任务有效交付、真 Diff 审查与集成核对**：
  - **`T01`（频道 `T1` / `0SJ8Q8QDC01A6`，`前端开发-1` / `D01`）**：`accepted`。已核对 `cacheKeys.ts`、`keyboardShortcuts.ts`（13 个 `ShortcutId`、`localStorage` 覆盖读写校验、冲突检测与替换、录制锁、`event.code` 匹配、IME/`repeat`/移动端/模态弹窗守卫）、`AppIcon.vue`、`AppTooltip.vue`、`ShortcutsHelpDialog.vue`、`appMenuPolicy.ts`、`AppMenu.vue`、`App.vue` 及全量中英文 i18n 文案。
  - **`T02`（频道 `T2` / `0SJ8Q9NNR006B`，`前端开发-1` / `D02`）**：`accepted`。已核对 `RoomSwitcher.vue`（移除裸 `window.keydown`，新增顶栏轻入口 `layout-grid` 按钮 + Tooltip 快捷键）、`RoomOverviewDialog.vue` & `RoomOverviewItem.vue`（`↑/↓` 循环高亮 + `Enter` 选择 + 保留 `Alt+↑/↓` 排序）、`DesktopPeerSwitcher.vue` 与 `ProjectDeviceShuttle.vue`（受控开关 + `loop` + `@open-auto-focus` 聚焦当前/首项 + `@close-auto-focus` 还原焦点 + 严禁 `AppTooltip` 包裹 `DropdownMenuTrigger` + 取消键位时不拼接 `()`）。注：因 Windows 文件系统大小写不敏感，新建组件测试命名为 `DesktopPeerSwitcherComponent.test.ts` 以完整保留既有 `desktopPeerSwitcher.test.ts`。
  - **`T03`（频道 `T3` / `0SJ8Q9QXW03RE`，`前端开发-2` / `D03`）**：`accepted`。已核对 `channelSelection.ts`（`stepActiveChannelId`）、`RoomComposer.vue` & `useComposerFocus.ts`（`focus()` / `focusEditorInChat()` + 归档只读守卫）、`RoomConversationHeader.vue` & `useRoomSearch.ts`（`focusSearchInput()` 全选 + 未改词 `Enter`/`Shift+Enter` 步进命中）、`RoomWorkbench.vue`（`toggleNavigation()` / `toggleDetails()` 兼容宽屏与紧凑抽屉）与 `RoomPage.vue`（全部 8 个工作台级快捷键绑定 `KeepAlive` `active.value && !mobile.value && Boolean(snapshot.value)` 守卫）。
  - **`T04`（频道 `T4` / `0SJ8QAFWR0259`，`前端开发-3` / `D04`）**：`accepted`。已核对 `ShortcutsSettingsCard.vue`（3 组平铺 13 项、按键录制暂停锁、`Esc` 退出录制、`Backspace`/`Delete` 停用、校验错误/冲突行内替换、单项取消与重置、恢复全部默认、卸载/失活释放录制锁）、`settingsNavigation.ts`（`#settings-shortcuts`）、`SettingsPage.vue` 与 `ClientSettingsPage.vue`（仅 PC 非 Android 视口展示并支持锚点滚动定位）。
  - **`T05`（频道 `T5` / `0SJ8RZ9TW02XN`，主责 `产品` 集成收口）**：`accepted`。跨任务真 Diff 联调期间顺手完成 2 处细节打磨并同步文档、复跑全量门禁与生产构建：
    1. `web/src/domains/room/RoomConversationHeader.vue`：聊天/任务文本 Tab 的 `AppTooltip` 改为仅在对应快捷键非空（`chatTabShortcutKeys.length > 0` / `tasksTabShortcutKeys.length > 0`）时提供 `:text`，确保用户在设置中取消该快捷键后悬停文本标签不会弹出冗余纯文本 Tooltip；
    2. `web/src/domains/settings/ShortcutsSettingsCard.vue`：在快捷键条目 `<li>` 增加 `@focusout="handleRecordBlur(item.id, $event)"`，确保键盘 `Tab` 从行内冲突「替换/取消」按钮移出整行时同样立即释放 `setShortcutRecording(false)`；
    3. 同步更新中英文帮助文档：`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`、`help/content/collaboration/projects-channels.md`、`help/content/en/collaboration/projects-channels.md`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `web/src/services/keyboardShortcuts.ts` 与 `web/src/services/cacheKeys.ts` 建立统一 13 项 PC 快捷键注册表、客户端 `localStorage` 覆盖存储与全局分发器，支持 Win/macOS 修饰键映射与物理 `event.code` 匹配，拦截 IME 组合（`isComposing`/`keyCode === 229`）、`repeat`、录制态锁、移动端/Android 壳、非自开关模态弹窗及 `KeepAlive` 失活态；`tests/services/keyboardShortcuts.test.ts`（6 用例）、`tests/services/cacheKeys.test.ts`（4 用例）及 `tests/domains/room/roomWorkbenchShortcuts.test.ts` 全通过。 |
| A02 | 通过 | `RoomSwitcher.vue` 迁至 `useKeyboardShortcut("switch-project")`（支持自开关），并在 `+` 旁新增轻量化 `layout-grid` 图标按钮及 `AppTooltip` 动态键帽；`RoomOverviewDialog.vue` 与 `RoomOverviewItem.vue` 支持搜索过滤后 `↑/↓` 循环高亮、`Enter` 切换、关闭还原焦点，并完整保留 `Alt+↑/↓` 项目排序；`tests/domains/room/RoomOverviewDialog.test.ts`（3 用例）全通过。 |
| A03 | 通过 | `DesktopPeerSwitcher.vue`（默认 `Ctrl/Cmd+J`）与 `ProjectDeviceShuttle.vue`（默认 `Ctrl/Cmd+Shift+K`，单设备静默忽略）均升级为受控下拉菜单并开启 `loop`，快捷键呼出时在 `@open-auto-focus` 自动聚焦当前/首项实现打开即高亮与 `↑/↓` 循环选行、`Enter` 切换、`Esc`/再次按键关闭还原焦点；两处均严禁 `AppTooltip` 包裹 `DropdownMenuTrigger`（`tooltipRenderCount === 0`），通过原生 `:title`（取消键位时不拼接空括号）与 `:aria-keyshortcuts` 展示；`tests/domains/remote/DesktopPeerSwitcherComponent.test.ts`（2 用例）、`tests/domains/remote/ProjectDeviceShuttle.test.ts`（6 用例）与 `tests/domains/remote/desktopPeerSwitcher.test.ts`（6 用例）全通过。 |
| A04 | 通过 | `RoomComposer.vue` 暴露 `focus()`、`useComposerFocus.ts` 导出 `focusEditorInChat()`（任务页切回聊天页聚焦，归档只读忽略）；`RoomConversationHeader.vue` 与 `useRoomSearch.ts` 支持 `Ctrl/Cmd+F` 切回聊天并全选搜索框、关键词未改且有结果时 `Enter`/`Shift+Enter` 步进命中、`Esc` 关闭；`tests/domains/room/useComposerFocus.test.ts`（4 用例）、`tests/domains/room/useRoomSearch.test.ts`（2 用例）与 `tests/domains/room/roomWorkbenchShortcuts.test.ts`（5 用例）全通过。 |
| A05 | 通过 | `stepActiveChannelId`（`Ctrl/Cmd+[/]`）实现活跃频道循环切换且不干扰频道树 `Alt+↑/↓` 排序；`Alt+1/2` 切换聊天/任务页；`RoomWorkbench.vue` `toggleNavigation()`/`toggleDetails()`（`Ctrl/Cmd+B` 与 `Ctrl/Cmd+\`）兼容宽屏持久化与紧凑桌面抽屉自关闭；`App.vue` `open-settings`（`Ctrl/Cmd+,`）支持工作台与设置页往返；`tests/domains/channel/channelSelection.test.ts`（5 用例）与 `tests/domains/room/roomWorkbenchShortcuts.test.ts`（5 用例）全通过。 |
| A06 | 通过 | 工作台无常驻 `<kbd>` 键帽堆叠；`AppTooltip.vue` 仅悬停展示轻键帽且在键位取消时自动隐藏；`AppMenu.vue` 新增「快捷键」入口并右侧弱化灰字展示当前键位；`ShortcutsHelpDialog.vue` 实时展示 3 组生效/未设置键位并提供直达设置 `#settings-shortcuts` 入口；`tests/components/AppTooltip.test.ts`（3 用例）、`tests/components/appMenuPolicy.test.ts`（4 用例）、`tests/components/ShortcutsHelpDialog.test.ts`（3 用例）全通过。 |
| A07 | 通过 | `ShortcutsSettingsCard.vue` 挂载于 `SettingsPage.vue` 通用分组（`#settings-shortcuts`）与 PC 远程 `ClientSettingsPage.vue`（移动端与 Android 壳自动隐藏），完整支持录制修改、暂停全局分发锁（含 `Esc`/失焦/`focusout`/卸载/失活安全释放）、校验错误提示、冲突行内替换、`Backspace`/`Delete` 与按钮停用、单项重置（含冲突处理）、恢复全部默认及 `localStorage` 持久化；`tests/domains/settings/ShortcutsSettingsCard.test.ts`（5 用例）、`tests/domains/settings/settingsNavigation.test.ts`（4 用例）、`tests/domains/settings/SettingsPage.test.ts`（2 用例）全通过。 |
| A08 | 通过 | `zh-CN.ts` 与 `en.ts` 文案完整无缺失（`tests/i18n.test.ts` 通过）；全量 `typecheck`、`lint`、`format`、`test`（141 文件 / 982 用例）、`build` 与 `git diff --check` 全绿；中英文帮助文档（`settings-updates.md` 与 `projects-channels.md`）已同步更新。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `pnpm --dir web typecheck` | 通过（`vue-tsc --build`，0 errors） |
| `pnpm --dir web lint` | 通过（`eslint .`，0 errors, 0 warnings） |
| `pnpm --dir web format` | 通过（`prettier --check .`，All matched files use Prettier code style!） |
| `pnpm --dir web test -- --reporter=basic` | 通过（`Test Files 141 passed (141)`，`Tests 982 passed (982)`，耗时 10.22s） |
| `pnpm --dir web build` | 通过（`vue-tsc --build && vite build --mode prod`，3255 modules transformed，built in 8.65s） |
| `git diff --check` | 通过（exit code 0，无尾随空格或冲突标记） |

## Risks and conclusion / 风险与结论

- **验收结论**：`A01`–`A08` 全部满足，代码与文档交付完整且所有前端质量门禁与生产构建一次通过。
- **残余注意项**：
  - 受限在无头单测环境运行，真机桌面壳（Windows PyWebView / macOS 浏览器）对系统输入法与 Reka UI 真实像素弹层定位可在发版前顺手点测一次；逻辑闭环与焦点/事件契约均已由 Vitest 覆盖。
  - 当前所有变更保留在工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`）未提交，待用户审查确认后再决定是否提交。
