# Plan / 计划：pc-keyboard-shortcuts

最后修改时间: 2026-12-17 15:43:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261217-pc-keyboard-shortcuts.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`、`A07`、`A08`
- 仓库基线：`c3ff8022`（工作区 `D:/SourceCodes/mywork/conflua`，分支 `develop`）

## Technical decisions / 技术设计与决策

### 1. 冻结的 PC 默认快捷键清单与键位表（`rev2`）

所有快捷键仅在 PC 桌面视口（`>720px` 且非 `isAndroidShell()`）下生效，支持 Windows/Linux 与 macOS 双平台修饰键映射（`mod` 在 macOS 匹配 `metaKey && !ctrlKey`，在 Windows/Linux 匹配 `ctrlKey && !metaKey`），且全部支持在设置中**修改、取消（禁用）、重置**：

| Shortcut ID | 分组（`group`） | 操作 | 默认 Win/Linux | 默认 macOS | 默认 `code` | 修饰键 | 生效范围与关键行为 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `switch-project` | `switch` | 切换项目（项目总览） | `Ctrl + K` | `⌘K` | `KeyK` | `mod` | 工作区路由；打开/关闭 `RoomOverviewDialog`（无项目时触发新建）；弹窗内支持 `↑/↓` + `Enter`；支持自关闭 |
| `switch-device` | `switch` | 切换设备（全局） | `Ctrl + J` | `⌘J` | `KeyJ` | `mod` | 工作区桌面侧栏可用时；就地开关左下角 `DesktopPeerSwitcher` 菜单（折叠态从 rail 弹出），**打开即高亮当前/首项并支持 `↑/↓` 循环选行 + `Enter` 切换 + `Esc` 还原焦点**；支持自关闭 |
| `shuttle-project-device` | `switch` | 同仓库跨设备穿梭 | `Ctrl + Shift + K` | `⌘⇧K` | `KeyK` | `mod + shift` | 工作区且 `shuttle.visible`（≥2 台设备拥有当前仓库）时；就地开关中栏顶部 `ProjectDeviceShuttle` 菜单，**同样支持打开即高亮、`↑/↓` 循环选行 + `Enter` 切换 + `Esc` 还原焦点**；单设备项目静默忽略 |
| `prev-channel` | `switch` | 上一个频道 | `Ctrl + [` | `⌘[` | `BracketLeft` | `mod` | 工作台活跃且活跃频道数 ≥ 2 时循环切换上一个活跃频道；若当前为归档频道则切至末位活跃频道 |
| `next-channel` | `switch` | 下一个频道 | `Ctrl + ]` | `⌘]` | `BracketRight` | `mod` | 工作台活跃且活跃频道数 ≥ 2 时循环切换下一个活跃频道；若当前为归档频道则切至首位活跃频道 |
| `focus-composer` | `chat` | 聚焦消息输入框 | `Ctrl + I` | `⌘I` | `KeyI` | `mod` | 工作台活跃且非归档频道；若在「任务」Tab 自动切回「聊天」Tab 并聚焦 `SkillMessageEditor` |
| `search-messages` | `chat` | 搜索聊天消息 | `Ctrl + F` | `⌘F` | `KeyF` | `mod` | 工作台活跃；若在「任务」Tab 自动切回「聊天」Tab；展开并聚焦搜索框（已展开时聚焦并全选关键词） |
| `switch-tab-chat` | `chat` | 切换到聊天室 | `Alt + 1` | `⌥1` | `Digit1` | `alt` | 工作台活跃；切换 `activeMainTab = "chat"` |
| `switch-tab-tasks` | `chat` | 切换到任务 | `Alt + 2` | `⌥2` | `Digit2` | `alt` | 工作台活跃；切换 `activeMainTab = "tasks"` |
| `toggle-left-sidebar` | `workspace` | 折叠 / 展开左侧栏 | `Ctrl + B` | `⌘B` | `KeyB` | `mod` | 工作台活跃；切换左侧导航面板折叠态并持久化到 `panelPreferences` |
| `toggle-right-panel` | `workspace` | 折叠 / 展开右侧详情栏 | `Ctrl + \` | `⌘\` | `Backslash` | `mod` | 工作台活跃；宽屏（`>1024px`）切换右侧面板折叠态并持久化，中屏（`721–1024px`）开关右侧详情抽屉 |
| `open-settings` | `workspace` | 打开 / 返回设置 | `Ctrl + ,` | `⌘,` | `Comma` | `mod` | 应用级（工作区 & 设置页均生效）；工作区进入 `preferences` / `client-settings`，设置页原路调用 `leaveSecondaryPage()` 返回 |
| `show-shortcuts` | `workspace` | 快捷键速查 | `Ctrl + /` | `⌘/` | `Slash` | `mod` | 应用级；开关 `ShortcutsHelpDialog`；支持自关闭 |

> **避坑核查依据**：
> - `Ctrl + Shift + J` 在 Windows/Linux Chrome & Edge 中为 **DevTools Console** 默认快捷键（且 macOS `Cmd + Option + J` 同为控制台），极易与开发者日常浏览器习惯冲突；将全局切换设备设为 `Ctrl/Cmd + J`、同仓库跨设备穿梭设为 `Ctrl/Cmd + Shift + K`（从项目切换 `K` 延伸），实现 Windows/macOS 全平台零 DevTools 冲突。
> - 右侧栏折叠采用 `Ctrl/Cmd + \`，彻底避开 Windows 微软拼音 `Ctrl + .`（中英文标点切换）与 Chrome `Ctrl + Shift + B`（书签栏）。
> - 频道切换采用 `Ctrl/Cmd + [` / `]`，避开频道树焦点下既有 `Alt + ↑ / ↓` 排序键。

### 2. 冻结的核心引擎、客户端自定义存储与 UI 基础设施契约（`T01`）

- **持久化键（`web/src/services/cacheKeys.ts`）**：
  - `ClientResource` 新增 `"keyboard-shortcuts"`，实际存储键为 `conflua:client:keyboard-shortcuts`（客户端本地 `localStorage`，不跨设备污染、零后端迁移）。
- **核心模块（`web/src/services/keyboardShortcuts.ts`）**：
  ```ts
  export type ShortcutGroupId = "switch" | "chat" | "workspace";

  export type ShortcutId =
    | "switch-project"
    | "switch-device"
    | "shuttle-project-device"
    | "prev-channel"
    | "next-channel"
    | "focus-composer"
    | "search-messages"
    | "switch-tab-chat"
    | "switch-tab-tasks"
    | "toggle-left-sidebar"
    | "toggle-right-panel"
    | "open-settings"
    | "show-shortcuts";

  export interface ShortcutKeyCombo {
    code: string;
    keyFallback: string;
    mod?: boolean;
    shift?: boolean;
    alt?: boolean;
  }

  export interface ShortcutDefinition extends ShortcutKeyCombo {
    id: ShortcutId;
    group: ShortcutGroupId;
    labelKey: string;
  }

  /** 仅持久化与默认值不同的覆盖：null = 已取消/禁用；Combo = 自定义键位；缺失 = 沿用默认。 */
  export type ShortcutOverrides = Partial<Record<ShortcutId, ShortcutKeyCombo | null>>;

  export type ShortcutValidationResult =
    | { ok: true; combo: ShortcutKeyCombo }
    | { ok: false; reason: "modifier_only" | "missing_modifier" | "reserved_browser" | "unsupported_key" };

  export interface ShortcutRegistrationOptions {
    enabled?: () => boolean;
    allowWhenModalOpen?: boolean | (() => boolean);
    priority?: number;
  }
  ```
- **响应式状态与读写 API（供所有组件与 `T04` 设置页共享单一真源）**：
  - 内部维护响应式 `overrides = ref<ShortcutOverrides>(loadStoredShortcutOverrides())`（读盘严格白名单校验，丢弃非法项防脏数据）；
  - 查询接口（全部响应式）：
    - `getDefaultShortcutBinding(id: ShortcutId): ShortcutKeyCombo`
    - `getEffectiveShortcutBinding(id: ShortcutId): ShortcutKeyCombo | null`（用户取消时返回 `null`）
    - `isShortcutCustomized(id: ShortcutId): boolean`（自定义或已取消均视为非默认，可供「重置」按钮状态判断）
    - `hasAnyShortcutOverrides(): boolean`（供「恢复全部默认」按钮状态判断）
    - `findShortcutConflict(combo: ShortcutKeyCombo, excludeId?: ShortcutId): ShortcutId | undefined`
  - 修改接口（立即更新响应式状态并写回 `localStorage`）：
    - `setShortcutBinding(id: ShortcutId, combo: ShortcutKeyCombo, options?: { replaceConflict?: boolean }): { ok: true; clearedConflictId?: ShortcutId } | { ok: false; conflictId: ShortcutId }`
      - 若与默认键位完全一致，自动删除该 `id` 的 override 条目（保持存储整洁）；
      - 若存在冲突且未传 `replaceConflict: true`，返回 `{ ok: false, conflictId }`；传 `replaceConflict: true` 时将 `conflictId` 设为 `null`（取消原占用项）并写入 `id` 新键位；
    - `clearShortcutBinding(id: ShortcutId): void`（置为 `null`，取消/禁用该快捷键）；
    - `resetShortcutBinding(id: ShortcutId, options?: { replaceConflict?: boolean })`（恢复该项默认键位；若该默认键当前正被另一项用户自定义键占用，同样走冲突检测返回 `conflictId` 或在确认后替换）；
    - `resetAllShortcuts(): void`（清空全部 override，恢复全量默认）。
  - 录制与按键解析校验（纯函数可单测）：
    - `setShortcutRecording(active: boolean): void` / `isShortcutRecording(): boolean`（录制期间全局分发器直接放行不触发任何应用快捷键）；
    - `captureShortcutFromEvent(event: KeyboardEvent, isMac: boolean): ShortcutValidationResult`：
      - 过滤纯修饰键（`ControlLeft/Right`、`MetaLeft/Right`、`ShiftLeft/Right`、`AltLeft/Right`）返回 `modifier_only`；
      - 过滤不支持主键（`Escape`、`Tab`、`Enter`、`Space`、`CapsLock`、`Backspace`、`Delete`、`Dead`、`Unidentified` 等）返回 `unsupported_key`；
      - 强制要求至少包含 `mod` 或 `alt`（防止纯字母、`Shift + 字母`、`Arrow*` 等破坏文本输入），否则返回 `missing_modifier`；
      - 拦截无法在浏览器可靠阻止的核心保留键（`mod + KeyW/KeyT/KeyN/KeyR/KeyQ/Tab`、`mod + shift + KeyT/KeyN/KeyW/KeyR`），返回 `reserved_browser`；
      - 合法按键归一化为 `{ code, keyFallback, mod, shift, alt }`；
    - `formatShortcutComboKeys(combo: ShortcutKeyCombo, isMac?: boolean): string[]`、`formatShortcutComboText(combo: ShortcutKeyCombo, isMac?: boolean): string`；
    - `formatShortcutKeys(id: ShortcutId, isMac?: boolean): string[]`（若当前绑定为 `null` 返回 `[]`）、`formatShortcutText(id: ShortcutId, isMac?: boolean): string`（若为 `null` 返回 `""`）、`formatAriaKeyshortcuts(id: ShortcutId, isMac?: boolean): string | undefined`（若为 `null` 返回 `undefined`）。
- **分发与守卫规则**：
  1. `matchesShortcutEvent(event, combo, isMac)`：拦截 `isComposing`、`keyCode === 229`、`repeat`；严格匹配 `mod`/`shift`/`alt`；主键优先按 `event.code` 匹配，空 `code` 回退 `keyFallback`。
  2. `hasBlockingModalOpen(doc?)`：检查 `[role="dialog"][data-state="open"]:not(.model-popover)`。
  3. 全局单例 `window.keydown` 监听器：首注册挂载、末注销卸载；触发前检查 `!isShortcutRecording() && !isMobileViewport() && !isAndroidShell()`；读取各注册项当前 `getEffectiveShortcutBinding(id)`（为 `null` 自动跳过）；按 `priority` 降序、后注册优先遍历，消费后 `preventDefault()` + `stopPropagation()`。
- **基础 UI 组件契约（`T01`）**：
  - `AppIcon.vue`：补充 `keyboard: Keyboard`、`layout-grid: LayoutGrid`、`ban: Ban`（或复用 `x-circle` / `close` 用于取消快捷键，以语义清晰克制为准）。
  - `AppTooltip.vue`：新增可选 prop `shortcut?: string | readonly string[]`；当数组非空或字符串非空时渲染极轻 `<kbd>` 键帽，为空/未传时零变化（因此快捷键被用户取消后 Tooltip 自动隐藏键帽）。
  - `ShortcutsHelpDialog.vue`：基于 `AppDialog.vue`，按三组展示所有快捷键的**当前生效绑定**（已取消项显示弱化「未设置」标签），底部左侧保留输入框既有交互提示，底部右侧提供一个克制的文本链接按钮「自定义快捷键 →」关闭弹窗并跳转至设置页 `#settings-shortcuts`（本地桌面/Web 跳 `{ name: "preferences", hash: "#settings-shortcuts" }`，PC 远程客户端跳 `{ name: "client-settings", hash: "#settings-shortcuts" }`）。
  - `App.vue` + `AppMenu.vue` + `appMenuPolicy.ts`：
    - `App.vue` 维护 `shortcutsHelpOpen` 并通过 `provide` 暴露给 `AppMenu.vue`；挂载 `<ShortcutsHelpDialog>` 与应用级 `show-shortcuts` / `open-settings` 快捷键；
    - `AppMenu.vue` 在桌面菜单中给「设置」项右侧展示响应式 `formatShortcutText("open-settings")`（若已取消则不显示），新增「快捷键」菜单项（PC `!mobile` 可见，右侧展示 `formatShortcutText("show-shortcuts")`）。
  - **一次性冻结全部中英文 i18n keys（`zh-CN.ts`、`en.ts`）**：包含 `shortcuts.title`、`shortcuts.groups.*`、`shortcuts.actions.*`、`shortcuts.composerNote`、`shortcuts.unset`、`shortcuts.manageInSettings`、`shortcuts.settings.*`（卡片说明、录制提示、冲突提示与替换按钮、校验错误、修改/取消/重置/恢复全部默认文案、Toast 反馈）及 `navigation.openProjectSwitcher`。

### 3. 切换类快捷键、`↑ / ↓` 选行闭环与克制入口契约（`T02`）

- **`RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`（项目切换）**：
  - `RoomSwitcher.vue` 移除裸 `window.addEventListener("keydown")`，迁移至 `useKeyboardShortcut("switch-project", ..., { enabled: () => !mobile.value && !loading.value && !loadFailed.value, allowWhenModalOpen: () => overviewOpen.value })`；
  - 在 `.project-tabs-bar` 的 `+` 按钮旁补一个极轻量的「切换项目」图标按钮（`AppIcon name="layout-grid"`，`30×30`，无边框，hover 样式与 `+` 一致），外层用 `AppTooltip` 展示 `t("navigation.projects")` 与响应式 `formatShortcutKeys("switch-project")`，按钮绑定响应式 `:aria-keyshortcuts="formatAriaKeyshortcuts('switch-project')"`；
  - `RoomOverviewDialog.vue` & `RoomOverviewItem.vue`：维护 `highlightedIndex`，打开或过滤变化时重置（空搜索定位当前活跃项目，有搜索词定位 `0`），搜索框支持 `ArrowDown` / `ArrowUp` 循环移动高亮并滚动入视、`Enter` 切换高亮项、`aria-activedescendant` 关联，保留 `Alt + ↑ / ↓` 行排序与 `Esc` 关闭还原焦点。
- **`DesktopPeerSwitcher.vue`（全局设备切换，默认 `Ctrl/Cmd + J`）**：
  - `DropdownMenuRoot` 升级为受控 `:open="menuOpen"` + `@update:open="handleMenuOpenChange"`；
  - `DropdownMenuContent` 显式开启 **`loop`**，并接入 `@open-auto-focus` 与 `@close-auto-focus`：
    - 记录 `openedByShortcut` 标志与打开前的 `previousFocus: HTMLElement | null`；
    - 当通过快捷键呼出时，`handleOpenAutoFocus(event)` 调用 `event.preventDefault()`，在当前菜单 DOM 中优先聚焦 `[data-reka-collection-item][aria-current="true"]:not([data-disabled])`，无则聚焦首个 `[data-reka-collection-item]:not([data-disabled])`（从而立即出现清晰的 `[data-highlighted]` 行高亮，随后 Reka UI 原生 `useArrowNavigation(..., { loop: true })` 无缝响应 `↑ / ↓` 循环选行与 `Enter` 选择；若异步列表刚拉取完成且焦点仍停在容器上，按 `↑ / ↓` 同样立即遍历全部新项）；
    - 当按 `Esc` 或再次按切换快捷键关闭且未触发设备切换时，`handleCloseAutoFocus(event)` 将焦点平滑还原到 `previousFocus`（若仍连接在 DOM 中）；
  - 仅在 `!props.headerIcon` 时注册 `useKeyboardShortcut("switch-device", ...)`；
  - **严守克制与 PopperRoot 红线**：禁止以 `AppTooltip` 包裹 `DropdownMenuTrigger`；保持按钮外观简洁无常驻键帽；在 `triggerTitle` 中仅当 `formatShortcutText("switch-device")` 非空时安静追加 ` (${shortcut})`，并设置响应式 `:aria-keyshortcuts`。
- **`ProjectDeviceShuttle.vue`（同仓库跨设备穿梭，默认 `Ctrl/Cmd + Shift + K`）**：
  - 桌面 `DropdownMenuRoot` 升级为受控 `:open="desktopMenuOpen"` + `@update:open="handleDesktopOpenChange"`；
  - `DropdownMenuContent` 同样开启 **`loop`**，并复刻与 `DesktopPeerSwitcher.vue` 一致的 `openedByShortcut` 自动高亮当前/首项 + `↑ / ↓` 循环选行 + `Enter` 选择 + `Esc` 还原焦点机制；
  - 仅在 `props.variant === "desktop"` 时注册 `useKeyboardShortcut("shuttle-project-device", ...)`（`enabled: () => Boolean(shuttle?.visible.value && !shuttle.switchingKey.value)`，单设备项目静默忽略）；
  - **严守克制与 `ProjectDeviceShuttle.test.ts` 约束**：禁止包裹 `AppTooltip`（保持 `expect(tooltipRenderCount).toBe(0)`）；仅在桌面 `triggerTitle` 且快捷键非空时附带 ` (${shortcut})`，移动端保持原样无 PC 键位文本；设置响应式 `:aria-keyshortcuts`。

### 4. 工作台高频操作快捷键契约（`T03`）

- **频道循环步进（`web/src/domains/channel/channelSelection.ts`）**：
  - 新增纯函数 `stepActiveChannelId(channels, currentChannelId, delta)`：活跃频道 ≤ 1 返回 `undefined`；在活跃频道中循环步进；若当前处于归档频道则切入首/末活跃频道。
- **输入框聚焦（`RoomComposer.vue` + `useComposerFocus.ts`）**：
  - `RoomComposer.vue` 暴露 `focus()`；`useComposerFocus.ts` 新增 `focusEditorInChat()`（任务页自动切回聊天页并等待挂载后聚焦编辑器）。
- **聊天搜索增强（`RoomConversationHeader.vue` + `useRoomSearch.ts`）**：
  - `focusSearchInput()` 聚焦并全选已有输入；搜索框内关键词未改动且有结果时 `Enter` 跳下一条、`Shift + Enter` 跳上一条；桌面搜索与窄屏详情抽屉按钮包裹 `AppTooltip` 传入响应式 `:shortcut`（已取消时自动隐藏键帽）与 `:aria-keyshortcuts`。
- **左右侧栏折叠/展开（`RoomWorkbench.vue`）**：
  - 暴露 `toggleNavigation()` 与 `toggleDetails()`（宽屏控 `SplitterPanel` 同步持久化 `panelPreferences`，中屏 `compact` 控 `drawerOpen`）；左右折叠/展开按钮 `AppTooltip` 传入响应式 `:shortcut` 与 `:aria-keyshortcuts`。
- **工作台快捷键总装（`RoomPage.vue`）**：
  - 全部以 `active.value && !mobile.value && Boolean(snapshot.value)` 守卫，注册 `focus-composer`、`search-messages`、`prev-channel`、`next-channel`、`switch-tab-chat`、`switch-tab-tasks`、`toggle-left-sidebar`、`toggle-right-panel`。

### 5. 设置页快捷键管理契约（`T04`）

- **组件与路由挂载**：
  - 新增 `web/src/domains/settings/ShortcutsSettingsCard.vue`（基于 `SettingsCard.vue`）：
    - 卡片头部 `#actions` 提供「恢复全部默认」次级按钮（仅 `hasAnyShortcutOverrides()` 为真时启用）；
    - 卡片正文按 `switch` / `chat` / `workspace` 三组平铺展示全部 13 个快捷键条目，每行采用清晰三列结构：`操作名称` | `当前键帽 / 录制态输入按钮（未设置时显示弱化灰字）` | `行内轻操作按钮（修改/录制、取消快捷键、单项重置）`；
    - 遵守项目既有 `SettingsCard` 与 `6px` 小圆角语义 Token，无冗余卡片嵌套。
  - **录制、冲突、取消、重置完整交互流**：
    1. **开始修改**：点击键帽按钮或「修改」按钮进入该行录制态（`recordingId = item.id`，同时调用 `setShortcutRecording(true)` 暂停全部全局快捷键；组件卸载或切换录制行时确保释放锁）；录制态按钮高亮边框显示「请按下组合键…」，支持点击外部/按 `Esc` 退出录制不改原值。
    2. **捕获与校验**：在录制按钮 `keydown` 中阻止默认行为并调用 `captureShortcutFromEvent(event, isMac)`：
       - 按 `Esc`（无修饰键）：退出录制态，清除内联提示；
       - 按 `Backspace` / `Delete`（无修饰键）：等价触发「取消该快捷键」（`clearShortcutBinding(id)`）并退出录制；
       - `modifier_only`：等待继续输入；
       - `missing_modifier` / `reserved_browser` / `unsupported_key`：在行下方显示清晰内联校验提示（`role="alert"`），保持录制态允许用户立刻重按；
       - 校验通过后调 `setShortcutBinding(id, combo)`：
         - 无冲突 → 立即保存生效，退出录制态，全应用 Tooltip/菜单/速查实时更新；
         - 命中冲突（`conflictId`）→ 在该行展示明确内联冲突提示（指出与哪项操作冲突）+「替换（清除原占用项）」与「取消」两个就地操作按钮，点击「替换」调 `setShortcutBinding(id, combo, { replaceConflict: true })` 并退出录制。
    3. **取消（禁用）**：点击行内「取消/禁用」按钮（仅当前绑定非 `null` 时可用），调用 `clearShortcutBinding(id)` 设为未设置；该项不再响应全局键，且工作台所有 Tooltip/`title`/菜单提示自动隐藏该键帽。
    4. **单项重置**：点击行内「重置」按钮（仅 `isShortcutCustomized(id)` 为真时可用），调用 `resetShortcutBinding(id)`（若默认键被另一项自定义键占用，沿用同款行内冲突确认，支持一键替换恢复）。
    5. **恢复全部默认**：点击头部「恢复全部默认」调用 `resetAllShortcuts()` 并弹轻提示 Toast。
  - **页面与导航集成**：
    - `web/src/domains/settings/settingsNavigation.ts`：`GENERAL_MAP` 新增 `"#settings-shortcuts": { sectionId: "shortcuts", elementId: "settings-shortcuts" }`；
    - `web/src/domains/settings/SettingsPage.vue`：在通用分组 `navGroups` 与 `<div id="settings-general">` 中（`user-name` 与 `about` 之间）新增 `ShortcutsSettingsCard`（PC `!mobile` 显示，窄屏移动端自动隐藏）；
    - `web/src/domains/remote/ClientSettingsPage.vue`：在 PC 远程访问（`!mobile && !isAndroidShell()`）时挂载 `<ShortcutsSettingsCard section-id="settings-shortcuts" />`（同样支持 `#settings-shortcuts` 跳转定位）。

## Implementation steps / 实施步骤

1. **阶段 1（基础设施先行）**：
   - `T01`：完成 `cacheKeys.ts`、`keyboardShortcuts.ts`（含持久化存储、冲突/录制校验、全局分发）、`AppIcon.vue`、`AppTooltip.vue`、`ShortcutsHelpDialog.vue`、`AppMenu.vue`、`appMenuPolicy.ts`、`App.vue` 及全量中英文 i18n 和单测；审查接受后作为后续三路并行基线。
2. **阶段 2（三线并行，严格零文件重叠）**：
   - `T02`：改造 `RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`、`DesktopPeerSwitcher.vue`（含打开即高亮 + `↑/↓` 循环选行 + 焦点恢复）、`ProjectDeviceShuttle.vue`（同上）及单测；
   - `T03`：改造 `channelSelection.ts`、`RoomComposer.vue`、`useComposerFocus.ts`、`RoomConversationHeader.vue`、`useRoomSearch.ts`、`RoomWorkbench.vue`、`RoomPage.vue` 及单测；
   - `T04`：新增 `ShortcutsSettingsCard.vue`，改造 `settingsNavigation.ts`、`SettingsPage.vue`、`ClientSettingsPage.vue` 及单测。
3. **阶段 3（串行集成验收与文档收口）**：
   - `T05`：主责基于真实 Diff 审查 `T01`–`T04` 与联调边界，复跑全量前端门禁，更新中英文用户帮助文档并产出 `docs/verification/20261217-pc-keyboard-shortcuts.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev2`；权威协调根 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022`）；主责 `产品`（`0SJ8J0KB003A2`）
- 阶段授权：频道 `0SJ7226KM03SQ` 消息 `#10` 明确授权「接受分析结果，拉起 agy+hydrogen 成员完成任务，本会话负责统筹协作验收」（覆盖 `T01`–`T05` 全流程实施与验收，不含自动 `git commit`/`push`）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01（频道 `T1` / `0SJ8Q8QDC01A6`） | `docs/task/20261217-pc-keyboard-shortcuts/T01-shortcut-engine-and-ui-primitives.md` | 无 | PC 快捷键注册表、客户端覆盖存储与校验/分发引擎、`AppTooltip` 轻键帽、`ShortcutsHelpDialog`（含前往设置入口）、`App.vue`/`AppMenu.vue` 应用级接入、全量中英文 i18n 与单测（覆盖 `A01`、`A05` 设置、`A06`、`A08` 基础部分） |
| T02（频道 `T2` / `0SJ8Q9NNR006B`） | `docs/task/20261217-pc-keyboard-shortcuts/T02-switchers-and-restrained-entries.md` | `T01`（已审查接受） | 项目切换（`Ctrl/Cmd+K` 迁移、顶栏轻入口、`RoomOverviewDialog` `↑/↓` 选行）、全局设备切换（`Ctrl/Cmd+J` 原地呼出 + 打开即高亮 + `↑/↓` 循环选行）、同仓库穿梭（`Ctrl/Cmd+Shift+K` 原地呼出 + `↑/↓` 循环选行）与单测（覆盖 `A02`、`A03`、`A06`、`A08` 部分） |
| T03（频道 `T3` / `0SJ8Q9QXW03RE`） | `docs/task/20261217-pc-keyboard-shortcuts/T03-workbench-chat-navigation-shortcuts.md` | `T01`（已审查接受） | 输入框聚焦（`Ctrl/Cmd+I`）、聊天搜索（`Ctrl/Cmd+F` 与 `Enter`/`Shift+Enter` 步进）、频道循环切换（`Ctrl/Cmd+[/]`）、聊天/任务切换（`Alt+1/2`）、左右侧栏折叠（`Ctrl/Cmd+B` 与 `Ctrl/Cmd+\`）与单测（覆盖 `A04`、`A05` 工作台、`A06`、`A08` 部分） |
| T04（频道 `T4` / `0SJ8QAFWR0259`） | `docs/task/20261217-pc-keyboard-shortcuts/T04-settings-shortcut-management.md` | `T01`（已审查接受） | 设置页快捷键管理卡片（`ShortcutsSettingsCard.vue` + `settingsNavigation.ts` + `SettingsPage.vue` + `ClientSettingsPage.vue`），支持录制修改、冲突检测替换、单项取消/禁用、单项重置、恢复全部默认与单测（覆盖 `A07`、`A08` 部分） |
| T05（频道 `T5` / `0SJ8RZ9TW02XN`） | `docs/task/20261217-pc-keyboard-shortcuts/T05-integration-verification-and-docs.md` | `T02`（已审查接受）、`T03`（已审查接受）、`T04`（已审查接受） | 跨子任务真 Diff 审查与交互联调、前端全量门禁复跑、中英文帮助文档同步及 SpecFlow 验证报告（覆盖 `A01`–`A08` 整体验收） |

```text
                ┌─→ T02 (切换类快捷键、↑/↓选行与克制入口) ─┐
T01 (引擎与基础) ├─→ T03 (工作台操作快捷键) ───────────────┼─→ T05 (集成审查、全量验收与文档)
                └─→ T04 (设置页快捷键管理：修改/重置/取消) ┘
```

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | `前端开发-1`（`0SJ8TW59003CJ`） | `D01` | 基线 `c3ff8022`（`web/` 15 文件新增/修改，未提交） | 已审查真 Diff 符合 `rev2` §1–§2；实跑 `typecheck`/`test`(136 文件 956 用例)全绿，`T1` 已置 `done` |
| T02 | accepted | `前端开发-1`（`0SJ8TW59003CJ`） | `D02` | 基线 `c3ff8022` + `T01`（`web/` 8 文件新增/修改，未提交） | 已审查真 Diff 与单测（`DesktopPeerSwitcherComponent`/`ProjectDeviceShuttle`/`RoomOverviewDialog`，`tooltipRenderCount===0` 与 `↑/↓` 闭环成立），`T2` 已置 `done` |
| T03 | accepted | `前端开发-2`（`0SJ8Y02QW0121`） | `D03` | 基线 `c3ff8022` + `T01`（`web/` 11 文件新增/修改，未提交） | 已审查真 Diff 与单测（4 文件 16 用例，`KeepAlive` 守卫与搜索步进完整），`T3` 已置 `done` |
| T04 | accepted | `前端开发-3`（`0SJ8Y234802Z9`） | `D04` | 基线 `c3ff8022` + `T01`（`web/` 7 文件新增/修改，未提交） | 已审查真 Diff 与单测（3 文件 11 用例，录制锁与双端设置挂载完整），`T4` 已置 `done` |
| T05 | accepted | `产品`（`0SJ8J0KB003A2`） | `D05` | 基线 `c3ff8022` + `T01`–`T04`（含 2 处微调 + 4 篇中英文帮助文档 + 验证报告） | 全量 `typecheck`/`lint`/`format`/`test`(141 文件 982 用例)/`build`/`git diff --check` 全部通过，`T5` 已置 `done` |

- 集成顺序与责任：
  - `T01` 一次性冻结 `cacheKeys.ts`、`keyboardShortcuts.ts` 全部 `ShortcutId` 与读写/校验接口、基础组件接口及 `zh-CN.ts`/`en.ts` 全部文案（含设置管理文案），确保 `T02`、`T03`、`T04` 三线可写范围严格互不重叠；
  - `T01` 审查通过后可三路并行执行 `T02`、`T03`、`T04`；
  - `T05` 由主责统筹整体验收，重点复验自定义修改/取消快捷键后全应用 Tooltip、原生 `title`、菜单、速查弹窗的实时同步，以及录制态暂停全局快捷键与菜单 `↑/↓` 键盘焦点闭环。
- 分配历史：
  - `2026-12-17 15:06:00`：`T01` → `前端开发-1`（`0SJ8TW59003CJ`，分配编号 `D01`，`antigravity`/`gemini-4-hydrogen`/`high`），依据频道 `0SJ7226KM03SQ` 消息 `#10`；
  - `2026-12-17 15:21:00`：`T02` → `前端开发-1`（`0SJ8TW59003CJ`，分配编号 `D02`，`antigravity`/`gemini-4-hydrogen`/`high`），前置 `T01` 已审查接受；
  - `2026-12-17 15:21:00`：`T03` → `前端开发-2`（`0SJ8Y02QW0121`，分配编号 `D03`，`antigravity`/`gemini-4-hydrogen`/`high`），前置 `T01` 已审查接受；
  - `2026-12-17 15:21:00`：`T04` → `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `D04`，`antigravity`/`gemini-4-hydrogen`/`high`），前置 `T01` 已审查接受；
  - `2026-12-17 15:38:00`：`T05` → `产品`（`0SJ8J0KB003A2`，分配编号 `D05`），前置 `T02`、`T03`、`T04` 全部已审查接受。

## Checks and review / 检查与审查记录

- 计划检查入口（依据 `web/package.json` 实际脚本）：
  - 类型检查：`pnpm --dir web typecheck` → 通过（0 errors）
  - 代码规范：`pnpm --dir web lint` → 通过（0 errors, 0 warnings）
  - 代码格式：`pnpm --dir web format`（`prettier --check .`） → 通过
  - 单元测试：`pnpm --dir web test` → 通过（141 files / 982 tests passed）
  - 生产构建：`pnpm --dir web build` → 通过（`vite build --mode prod`，built in 8.65s）
  - 仓库 hygiene：`git diff --check` → 通过
- 审查状态：`Accepted`（`T01`–`T05` 全部完成验收，详细验证记录见 `docs/verification/20261217-pc-keyboard-shortcuts.md`）。
