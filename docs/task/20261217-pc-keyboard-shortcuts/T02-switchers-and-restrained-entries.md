# Task / 子任务 T02：switchers-and-restrained-entries

最后修改时间: 2026-12-17 15:29:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-pc-keyboard-shortcuts.md`、`docs/plan/20261217-pc-keyboard-shortcuts.md`（任务 ID：`T02`，频道任务 `T2` / `0SJ8Q9NNR006B`，方案修订：`rev2`）
- 交付与验收：
  - **项目切换（默认 `Ctrl/Cmd + K`）**：`RoomSwitcher.vue` 迁移至 `useKeyboardShortcut("switch-project")`；PC 顶栏项目标签右侧 `+` 旁新增轻量化「切换项目」图标按钮（Hover `AppTooltip` 附当前生效快捷键）；`RoomOverviewDialog.vue` 与 `RoomOverviewItem.vue` 补齐 `↑ / ↓` 高亮移动 + `Enter` 选择当前高亮项的纯键盘闭环；
  - **全局设备切换（默认 `Ctrl/Cmd + J`）**：`DesktopPeerSwitcher.vue` 下拉菜单受控化并接入 `useKeyboardShortcut("switch-device")` 就地开关（左栏折叠时从 rail 弹出），**开启 `loop`、快捷键打开即自动高亮当前/首项、支持 `↑ / ↓` 循环选行 + `Enter` 切换 + `Esc` 关闭还原焦点**；原生 `title` 与 `aria-keyshortcuts` 响应式附带当前生效键位（取消时自动省略）；
  - **同仓库跨设备穿梭（默认 `Ctrl/Cmd + Shift + K`）**：`ProjectDeviceShuttle.vue` 桌面下拉菜单受控化并接入 `useKeyboardShortcut("shuttle-project-device")`（仅 `shuttle.visible` 时响应，单设备项目静默忽略），**同样开启 `loop`、快捷键打开即自动高亮当前/首项、支持 `↑ / ↓` 循环选行 + `Enter` 切换 + `Esc` 关闭还原焦点**；原生 `title` 与 `aria-keyshortcuts` 响应式附带当前生效键位；
  - 补齐/更新对应 Vitest 单元测试；
  - 验收覆盖：`A02`、`A03`、`A06`（切换类克制入口）、`A08`（切换域部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受），复用其冻结的 `keyboardShortcuts.ts`、`AppTooltip` `shortcut`、`AppIcon`（`layout-grid`）及 `zh-CN.ts`/`en.ts` 文案。
  - **可写文件范围（与 `T03`、`T04` 严格零重叠）**：
    - `web/src/domains/room/RoomSwitcher.vue`
    - `web/src/domains/room/RoomOverviewDialog.vue`
    - `web/src/domains/room/RoomOverviewItem.vue`
    - `web/src/domains/remote/DesktopPeerSwitcher.vue`
    - `web/src/domains/remote/ProjectDeviceShuttle.vue`
    - `web/tests/domains/remote/ProjectDeviceShuttle.test.ts`
    - `web/tests/domains/remote/DesktopPeerSwitcher.test.ts`（新增）
    - `web/tests/domains/room/RoomOverviewDialog.test.ts`（新增）
  - **共享约束**：禁止修改 `T01`、`T03`、`T04` 负责的文件（不得改动 `App.vue`、`RoomPage.vue`、`RoomWorkbench.vue`、`RoomConversationHeader.vue`、`SettingsPage.vue`、`i18n/`）；**严格遵守 Reka UI `PopperRoot` 红线**：`DesktopPeerSwitcher.vue` 与 `ProjectDeviceShuttle.vue` 的 `DropdownMenuTrigger` 禁止包裹 `AppTooltip`（确保 `ProjectDeviceShuttle.test.ts` 中 `expect(tooltipRenderCount).toBe(0)` 保持成立）；按钮表面不堆叠常驻 `<kbd>` 药丸。
- 技术方案与检查：
  1. **项目切换与顶栏轻入口（`RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`）**：
     - `RoomSwitcher.vue`：移除手动 `window.addEventListener("keydown", handleGlobalKeydown)`，改用 `useKeyboardShortcut("switch-project", ..., { enabled: () => !mobile.value && !loading.value && !loadFailed.value, allowWhenModalOpen: () => overviewOpen.value })`；
     - 在 `.project-tabs-bar` 的 `+` 按钮旁补充「切换项目」轻图标按钮（`AppIcon name="layout-grid"`，`30×30`，无常驻边框，hover 样式与 `.project-switcher-add` 一致），外层用 `AppTooltip` 展示 `t("navigation.projects")` + 响应式 `formatShortcutKeys("switch-project")`，同时绑定响应式 `aria-keyshortcuts`；
     - `RoomOverviewDialog.vue`：维护 `highlightedIndex`，打开或过滤列表变化时定位当前活跃项目（空搜索）或 `0`（有搜索词）；搜索框处理 `ArrowDown`/`ArrowUp`（循环移动并 `scrollIntoView({ block: "nearest" })`）与 `Enter`（选中高亮项），通过 `aria-activedescendant` 关联当前高亮的 `RoomOverviewItem`；鼠标 hover 同步更新 `highlightedIndex`；保留拖拽排序与 `Alt + ↑ / ↓` 行排序。
  2. **全局设备切换与 `↑ / ↓` 选行闭环（`DesktopPeerSwitcher.vue`）**：
     - `<DropdownMenuRoot :modal="false" :open="menuOpen" @update:open="handleMenuOpenChange">`；
     - `<DropdownMenuContent loop @open-auto-focus="handleOpenAutoFocus" @close-auto-focus="handleCloseAutoFocus">`：
       - 仅在 `!props.headerIcon` 时注册 `useKeyboardShortcut("switch-device", ...)`；触发打开前记录 `openedByShortcut = true` 与 `previousFocus = document.activeElement`；
       - `handleOpenAutoFocus(event)`：若 `openedByShortcut` 为真，调用 `event.preventDefault()` 并在菜单内容节点内优先聚焦 `[data-reka-collection-item][aria-current="true"]:not([data-disabled])`，无则聚焦首个 `[data-reka-collection-item]:not([data-disabled])`，立刻呈现 `[data-highlighted]` 选中态并允许用户直接 `↑ / ↓` 循环选行、`Enter` 切换；
       - `handleCloseAutoFocus(event)`：若通过快捷键呼出且未切走（如按 `Esc` 或再次按快捷键关闭），还原焦点至 `previousFocus`（避免焦点遗留在左下角按钮）；
     - 响应 `formatShortcutText("switch-device")`：非空时在 `triggerTitle` 末尾追加 ` (${shortcut})`，取消快捷键后自动不追加空括号；绑定响应式 `:aria-keyshortcuts`；不包裹 `AppTooltip`。
  3. **同仓库跨设备穿梭与 `↑ / ↓` 选行闭环（`ProjectDeviceShuttle.vue`）**：
     - 桌面 `<DropdownMenuRoot :modal="false" :open="desktopMenuOpen" @update:open="handleDesktopOpenChange">` 与 `<DropdownMenuContent loop @open-auto-focus="..." @close-auto-focus="...">`；
     - 仅在 `props.variant === "desktop"` 时注册 `useKeyboardShortcut("shuttle-project-device", ...)`（`enabled: () => Boolean(shuttle?.visible.value && !shuttle.switchingKey.value)`），复刻与 `DesktopPeerSwitcher` 一致的打开自动高亮当前/首项 + `↑ / ↓` 循环选行 + `Enter` 选择 + `Esc` 还原焦点逻辑；
     - 响应 `formatShortcutText("shuttle-project-device")`：仅桌面态且非空时在 `triggerTitle` 追加 ` (${shortcut})`，移动端保持原样；绑定响应式 `:aria-keyshortcuts`；更新 `ProjectDeviceShuttle.test.ts` 保持零 `AppTooltip` 断言并覆盖快捷键受控开关与单设备忽略逻辑。
  4. **检查入口**：
     - `pnpm --dir web typecheck`
     - `pnpm --dir web lint`
     - `pnpm --dir web format`
     - `pnpm --dir web test`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-pc-keyboard-shortcuts.md`（`rev2`）；频道任务 `T2`（`0SJ8Q9NNR006B`）；分配编号 `D02`；执行者 `前端开发-1`（`0SJ8TW59003CJ`，`antigravity`/`gemini-4-hydrogen`/`high`）；授权依据：频道 `0SJ7226KM03SQ` 消息 `#10`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022` + 已审查接受的 `T01` 未提交工作区交付）。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ7226KM03SQ` 定向 `@产品` 回报并引用派发消息。
- 接收记录：`2026-12-17 15:25:30` `前端开发-1`（`0SJ8TW59003CJ`）已接收任务 `T02`（`T2` / `0SJ8Q9NNR006B`，分配编号 `D02`），核对 `T01` 已在工作区就绪，已将频道任务 `T2` 更新为 `in_progress` 并开始并行实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T02` 全部实现与验证，无阻塞，等待主责审查验收（频道任务 `T2` 保持 `in_progress`）。
- 交付：
  - `web/src/domains/room/RoomSwitcher.vue`：移除裸 `window.addEventListener("keydown")`，迁移至 `useKeyboardShortcut("switch-project", ...)`（支持 `allowWhenModalOpen: () => overviewOpen.value` 自开关与空项目新建）；在 `.project-tabs-bar` 的 `+` 旁新增克制纯图标按钮 `.project-switcher-overview`（`AppIcon name="layout-grid"`、`30×30` 无边框，外层 `AppTooltip` 展示 `t("navigation.openProjectSwitcher")` 与响应式 `formatShortcutKeys("switch-project")`，取消时自动隐藏键帽，按钮绑定响应式 `:aria-keyshortcuts`）。
  - `web/src/domains/room/RoomOverviewDialog.vue` & `web/src/domains/room/RoomOverviewItem.vue`：维护 `highlightedIndex`（打开/空搜索定位当前活跃项目，有搜索词定位 `0`），搜索框支持 `ArrowDown`/`ArrowUp` 循环移动高亮并 `scrollIntoView({ block: "nearest" })`、`Enter` 选择当前高亮项、`aria-activedescendant` 关联与 `.is-highlighted` 视觉高亮，保留 `Alt + ↑ / ↓` 项目排序与关闭焦点还原。
  - `web/src/domains/remote/DesktopPeerSwitcher.vue`：升级 `DropdownMenuRoot` 为受控 `:open="menuOpen"`，给 `DropdownMenuContent` 开启 `loop`，接入 `useKeyboardShortcut("switch-device")`（仅 `!props.headerIcon`、KeepAlive 活跃、`(available?.value ?? true)` 且非连接中响应，支持 `allowWhenModalOpen: () => menuOpen.value` 自关闭）；经快捷键打开时在 `@open-auto-focus` 自动聚焦 `[data-reka-collection-item][aria-current="true"]:not([data-disabled])`（或首项），未触发切换关闭时在 `@close-auto-focus` 还原呼出前焦点；原生 `:title` 仅在快捷键非空时追加 ` (${shortcut})` 并绑定 `:aria-keyshortcuts`，不包裹 `AppTooltip`。
  - `web/src/domains/remote/ProjectDeviceShuttle.vue`：桌面 `DropdownMenuRoot` 升级为受控 `:open="desktopMenuOpen"`，开启 `loop`，接入 `useKeyboardShortcut("shuttle-project-device")`（仅 `variant === "desktop"`、KeepAlive 活跃、`shuttle.visible` 且非切换中响应，单设备项目静默忽略）；复刻打开即高亮当前/首项 + `↑/↓` 循环选行 + `Enter` 选择 + 关闭还原焦点逻辑；仅桌面态且快捷键非空时在 `:title` 追加 ` (${shortcut})` 并绑定 `:aria-keyshortcuts`，移动端保持原样；绝不包裹 `AppTooltip`。
  - 单测：
    - `web/tests/domains/remote/ProjectDeviceShuttle.test.ts`（更新：保持 `tooltipRenderCount === 0`、验证桌面 `:title` 附带快捷键/取消时省略空括号、移动端不含 PC 键位、`loop`、单设备忽略与快捷键受控开关/焦点闭环）；
    - `web/tests/domains/remote/DesktopPeerSwitcherComponent.test.ts`（新增：因 Windows 文件系统大小写不敏感，与既有 `desktopPeerSwitcher.test.ts` 同名冲突，已完整保留原 `desktopPeerSwitcher.test.ts` 并将组件测试独立落盘；验证无 `AppTooltip` 包裹、`loop`、`:title` 含/省略快捷键、`headerIcon`/不可用态屏蔽、受控开关与焦点闭环）；
    - `web/tests/domains/room/RoomOverviewDialog.test.ts`（新增：验证初始高亮定位、`↑/↓` 循环与 `Enter` 选中、不劫持 `Alt+↑/↓`、`RoomOverviewItem` `option`/`is-highlighted` 语义、`RoomSwitcher` 顶栏轻入口 Tooltip 与 `switch-project` 自开关）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基于 `c3ff8022` + `T01` 与并行中 `T03`/`T04` 工作区改动），严格仅改动上述 `T02` 授权文件（未改动 `i18n/*`、`keyboardShortcuts.ts`、`App.vue` 或 `T03`/`T04` 文件）。
- 检查和验收：
  - `pnpm --dir web exec vitest run tests/domains/remote/ProjectDeviceShuttle.test.ts tests/domains/remote/desktopPeerSwitcher.test.ts tests/domains/remote/DesktopPeerSwitcherComponent.test.ts tests/domains/room/RoomOverviewDialog.test.ts`：通过（4 个测试文件、17 条用例全部通过）
  - `pnpm --dir web typecheck`：通过（0 错误）
  - `pnpm --dir web exec eslint ...`（`T02` 全部 8 个修改/新增 `.vue`/`.ts` 文件）：通过（0 错误、0 警告）
  - `pnpm --dir web exec prettier --check ...`（`T02` 全部 8 个修改/新增 `.vue`/`.ts` 文件）：通过
  - `git diff --check`：通过
- 风险与未完成项：无阻塞；单测命名提示：`T02` 文档原登记 `DesktopPeerSwitcher.test.ts` 因 Windows 下与既有 `desktopPeerSwitcher.test.ts` 大小写冲突，已还原 `desktopPeerSwitcher.test.ts` 并以 `DesktopPeerSwitcherComponent.test.ts` 落盘。待 `T05` 全量集成阶段统一跑全仓 `test`/`lint`/`format`/`build`。
