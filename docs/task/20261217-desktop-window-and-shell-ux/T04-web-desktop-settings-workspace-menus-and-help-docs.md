# Task / 任务：T04-web-desktop-settings-workspace-menus-and-help-docs

最后修改时间: 2026-12-17 16:49:00

## Task status / 任务状态

In Progress（已完成开发与自测，保持 `in_progress` 待 `@产品` 审查验收）

## Links / 关联文档

- Plan: [20261217-desktop-window-and-shell-ux.md](../../plan/20261217-desktop-window-and-shell-ux.md)
- Depends on: [T03-web-ui-zoom-desktop-bridge-and-i18n.md](./T03-web-ui-zoom-desktop-bridge-and-i18n.md)

## Goal / 目标

完成前端界面缩放设置控件、桌面壳关闭行为设置卡片、`DesktopExitDialog` 托盘询问增强以及 `App.vue` 生命周期总装（`initUiZoom` 与 `initDesktopShellUnreadBridge`），并补充对应单测。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `web/src/domains/settings/AppearanceSettingsCard.vue`
  - `web/src/domains/settings/DesktopShellSettingsCard.vue`（新增）
  - `web/src/domains/settings/settingsNavigation.ts`
  - `web/src/domains/settings/SettingsPage.vue`
  - `web/src/components/DesktopExitDialog.vue`
  - `web/src/App.vue`
  - `web/tests/domains/settings/DesktopShellSettingsCard.test.ts`（新增）
  - `web/tests/domains/settings/AppearanceSettingsCard.test.ts`（新增）
  - `web/tests/domains/settings/settingsNavigation.test.ts`
  - `web/tests/domains/settings/SettingsPage.test.ts`
  - `web/tests/components/DesktopExitDialog.test.ts`（若不存在则新增，存在则更新）
  - 本任务单（回填交付证据）
- **禁止修改**：`src/`、`help/`、`mobile/`、`web/src/i18n/*`、`web/src/services/*`、`web/src/domains/room/*`、`web/src/domains/channel/*`；禁止运行全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`web/src/domains/settings/AppearanceSettingsCard.vue`**：
   - 在主题分段选择器下方，仅在 PC 非 Android 视口（`!mobile && !isAndroidShell()`，监听 `(max-width: 720px)`）渲染紧凑的界面缩放行：标签 `settings.zoomTitle`、快捷键说明 `settings.zoomHint`、缩小按钮（`zoom-out`，达到最小禁用）、当前百分比显示、放大按钮（`zoom-in`，达到最大禁用）与重置按钮（`rotate-ccw`，默认 100% 时禁用）。
2. **`web/src/domains/settings/DesktopShellSettingsCard.vue`（新增）**：
   - 基于 `SettingsCard`（`section-id="settings-desktop-shell"`、`title="desktopShell.title"`），挂载时调用 `fetchDesktopShellState()`；
   - 使用 `RadioGroupRoot`/`RadioGroupItem` 提供「关闭窗口行为」三选项（`ask` / `minimize_to_tray` / `exit`），切换时调用 `saveDesktopCloseBehavior` 并弹 `desktopShell.closeBehaviorSaved` Toast；
   - 若 `trayAvailable === false`，禁用 `minimize_to_tray` 选项并显示 `desktopShell.trayUnavailableHint` 弱化提示；加载失败或保存失败展示行内 `role="alert"` 错误。
3. **`web/src/domains/settings/settingsNavigation.ts` & `SettingsPage.vue`**：
   - `GENERAL_MAP` 新增 `"#settings-desktop-shell": { sectionId: "desktop-shell", elementId: "settings-desktop-shell" }`。
   - `SettingsPage.vue` 仅在 `isDesktopShell() && !mobile` 时于 `general` 分组（`shortcuts` 与 `about` 之间）显示 `desktop-shell` 导航项（`label: "desktopShell.navLabel"`, `icon: "monitor"`）并挂载 `<DesktopShellSettingsCard section-id="settings-desktop-shell" />`（纯浏览器/远程/移动端均不显示）。
4. **`web/src/components/DesktopExitDialog.vue`**：
   - 接入 `canMinimizeToTray`、`rememberChoice`、`minimizing`、`minimizeToTray`：
     - `activeSessionCount === 0` 且 `canMinimizeToTray` 时展示 `desktopExit.closePrompt`；
     - `activeSessionCount > 0` 保留原有活跃会话文案与 `closeSessions` 复选框；
     - `canMinimizeToTray && !allowForceExit` 时提供 `rememberChoice` 复选框及「最小化到托盘」按钮（调用 `minimizeToTray`），同时保留取消与退出按钮。
5. **`web/src/App.vue`**：
   - 在 `onMounted` 中调用 `initUiZoom()` 与 `initDesktopShellUnreadBridge()`，并在 `onBeforeUnmount` 中释放返回的清理函数。

## Acceptance criteria / 验收标准

- PC 端外观设置卡片可调节与重置界面缩放，移动端/Android 壳隐藏。
- 桌面端本机设置页可切换关闭窗口行为且托盘不可用时优雅禁选并提示；非桌面壳环境不展示该卡片。
- `DesktopExitDialog` 在 `canMinimizeToTray` 为 `true`/`false` 与 `activeSessionCount` 为 `0`/`>0` 下均交互清晰。
- `App.vue` 正确挂载与清理缩放快捷键和托盘未读同步。
- 对应单测、`typecheck`、文件范围 `eslint`/`prettier --check`、`git diff --check` 全部通过。

## Delivery log / 交付记录

- 2026-12-17 16:40（`前端开发-2` / `UX3-D04`）：已接收任务 `UX3-T04`，并将频道任务 `0SJ9F2MYW009E` 更新为 `in_progress`。
- 2026-12-17 16:49（`前端开发-2` / `UX3-D04`）：完成全部实现与自测验证（保持任务状态 `in_progress` 待验收）：
  - `web/src/domains/settings/AppearanceSettingsCard.vue`：仅在非移动端且非 Android 壳（`!mobile && !isAndroidShell()`，监听 `(max-width: 720px)`）渲染紧凑界面缩放行（`settings.zoomTitle`、`settings.zoomHint`、`zoom-out`、`zoom%`、`zoom-in`、`rotate-ccw` 重置及上下限禁用态）。
  - `web/src/domains/settings/DesktopShellSettingsCard.vue`（新增）：基于 `SettingsCard`（`#settings-desktop-shell`），挂载调用 `fetchDesktopShellState()`，`RadioGroupRoot`/`RadioGroupItem` 提供 `ask`/`minimize_to_tray`/`exit`，切换调用 `saveDesktopCloseBehavior()` 并弹 `desktopShell.closeBehaviorSaved` Toast；`trayAvailable === false` 时禁用 `minimize_to_tray` 并显示 `desktopShell.trayUnavailableHint`；读写异常展示 `role="alert"` 行内错误。
  - `web/src/domains/settings/settingsNavigation.ts` & `web/src/domains/settings/SettingsPage.vue`：`GENERAL_MAP` 新增 `#settings-desktop-shell`；仅在 `(desktopShell || isDesktopShell()) && !mobile` 时展示 `#settings-desktop-shell` 导航项（位于 `shortcuts` 与 `about` 之间，图标 `monitor`）与卡片。
  - `web/src/components/DesktopExitDialog.vue`：接入 `canMinimizeToTray`、`rememberChoice`、`minimizing`、`minimizeToTray`；无活跃会话且允许托盘时展示 `desktopExit.closePrompt`，有活跃会话保留原确认文案与 `closeSessions`；`canMinimizeToTray && !allowForceExit` 时提供 `rememberChoice` 复选框及「最小化到托盘」按钮。
  - `web/src/App.vue`：在 `onMounted` 初始化 `initUiZoom()` 与 `initDesktopShellUnreadBridge()`，并在 `onBeforeUnmount` 释放清理函数。
  - 验证结果：
    - `pnpm --dir web exec vitest run tests/domains/settings/AppearanceSettingsCard.test.ts tests/domains/settings/DesktopShellSettingsCard.test.ts tests/domains/settings/settingsNavigation.test.ts tests/domains/settings/SettingsPage.test.ts tests/components/DesktopExitDialog.test.ts tests/AppDocumentTitleAndOffline.test.ts tests/services/uiZoom.test.ts tests/services/desktopShellUx.test.ts`：8 个测试文件 / 27 条用例全部通过（新增 `AppearanceSettingsCard.test.ts`、`DesktopShellSettingsCard.test.ts`，更新 `settingsNavigation.test.ts`、`SettingsPage.test.ts`、`DesktopExitDialog.test.ts`）。
    - `pnpm --dir web typecheck`（`vue-tsc --build`）：通过。
    - 本任务 11 个代码/测试文件 `eslint`：0 error / 0 warning；`prettier --check`：通过。
    - `git diff --check`：通过。
