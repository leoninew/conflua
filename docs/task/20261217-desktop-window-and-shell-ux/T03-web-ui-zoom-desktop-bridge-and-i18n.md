# Task / 任务：T03-web-ui-zoom-desktop-bridge-and-i18n

最后修改时间: 2026-12-17 16:39:30

## Task status / 任务状态

In Progress（待 `@产品` 审查验收）

## Links / 关联文档

- Plan: [20261217-desktop-window-and-shell-ux.md](../../plan/20261217-desktop-window-and-shell-ux.md)
- Intent: [20261217-desktop-window-and-shell-ux.md](../../intent/20261217-desktop-window-and-shell-ux.md)

## Goal / 目标

完成 SpecFlow #3（`UX3`）前端基础服务层与全量 i18n 冻结：客户端缩放持久化与 `Ctrl/Cmd + +/-/0` 快捷键（`uiZoom.ts`）、桌面壳 Bridge 封装与未读托盘联动（`desktopShellUx.ts`）、桌面退出弹窗状态扩展（`desktopExit.ts`）、以及全量中英文文案冻结，供后续 `T04`/`T05` 直接并行复用。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `web/src/services/cacheKeys.ts`
  - `web/src/services/uiZoom.ts`（新增）
  - `web/src/services/desktopShellUx.ts`（新增）
  - `web/src/services/desktopExit.ts`
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/services/cacheKeys.test.ts`
  - `web/tests/services/uiZoom.test.ts`（新增）
  - `web/tests/services/desktopShellUx.test.ts`（新增）
  - `web/tests/services/desktopExit.test.ts`
  - 本任务单（回填交付证据）
- **禁止修改**：`src/`、`help/`、`mobile/`、`web/src/App.vue`、`web/src/domains/`、`web/src/components/`；禁止新增 npm 依赖；禁止运行全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`web/src/services/cacheKeys.ts`**：
   - `ClientResource` 新增 `"ui-zoom"`（键名 `conflua:client:ui-zoom`）。
2. **`web/src/services/uiZoom.ts`（新增）**：
   - `UI_ZOOM_STEPS = [85, 90, 95, 100, 105, 110, 115, 120, 125, 130] as const`、`UI_ZOOM_MIN = 85`、`UI_ZOOM_MAX = 130`、`UI_ZOOM_DEFAULT = 100`。
   - `normalizeUiZoom(value: unknown): number`：非法值回落 `100`，合法数值夹紧至 `[85, 130]` 并吸附到最近步进档位。
   - `applyUiZoomToDocument(percent: number): void`：在 `document?.documentElement` 可用时设置 `style.zoom = percent === 100 ? "" : `${percent}%`` 及 `--ui-zoom = String(percent / 100)`。
   - `useUiZoom()`：响应式 `zoom`、`canZoomIn`、`canZoomOut`、`isDefault`、`setZoom(percent)`、`zoomIn()`、`zoomOut()`、`resetZoom()`，变更同步持久化到 `localStorage` `clientCacheKey("ui-zoom")` 并立即应用到文档。
   - `initUiZoom(): () => void`：读取持久化档位并应用，监听 `window` `keydown`：
     - 匹配 `(event.ctrlKey || event.metaKey) && !event.altKey` 且 `!event.isComposing` 且 `!isShortcutRecording()`；
     - 忽略 `isAndroidShell()` 或 `(max-width: 720px)` 移动端视口；
     - 放大：`code === "Equal" || code === "NumpadAdd" || key === "+" || key === "="`；
     - 缩小：`code === "Minus" || code === "NumpadSubtract" || key === "-"`；
     - 重置：`code === "Digit0" || code === "Numpad0" || key === "0"`（要求 `!event.shiftKey`）；
     - 命中时 `event.preventDefault()` 并调用 `zoomIn()` / `zoomOut()` / `resetZoom()`；返回清理函数。
   - `resetUiZoomForTest(): void`。
3. **`web/src/services/desktopShellUx.ts`（新增）**：
   - 严格按 Plan §5 冻结 `DesktopCloseBehavior`、`DesktopShellState`、`DesktopWorkspaceOpenResult` 与 `declare global { interface PyWebViewApi { ... } }`。
   - `canOpenLocalDesktopWorkspace`（`ComputedRef<boolean>`）：仅在 `isDesktopShell() && !activePeer.value` 为真时为 `true`（控制远程 PC 或纯浏览器/Android 时为 `false`）。
   - `fetchDesktopShellState()`、`saveDesktopCloseBehavior(behavior)`、`syncDesktopUnreadState(hasUnread, unreadChannelCount)`、`openWorkspaceInExplorer(roomId, channelId?)`、`openWorkspaceInTerminal(roomId, channelId?)`：桥接不可用时安全返回 `null` 或 `{ status: "unsupported" }`，严格校验返回结构。
   - `initDesktopShellUnreadBridge(): () => void`：订阅 `subscribeUnreadSummary`（来自 `@/services/messageAlerts`），仅在 `isDesktopShell()` 时将变化后的 `(hasUnread, unreadChannelCount)` 推送给 `syncDesktopUnreadState`（去重避免重复桥接调用，吞吐异常）。
4. **`web/src/services/desktopExit.ts`**：
   - `DesktopExitRequest` 新增可选 `canMinimizeToTray?: boolean`。
   - 新增 `minimizeDesktopToTray(remember?: boolean): Promise<boolean>`。
   - `confirmDesktopExit(closeSessions: boolean, rememberExit?: boolean)`：**仅当 `rememberExit === true` 时传 2 个参数调用 `api.confirm_exit(closeSessions, true)`，否则保持单参 `api.confirm_exit(closeSessions)` 以 100% 兼容既有单测**。
   - `useDesktopExitDialog()` 新增 `canMinimizeToTray`、`rememberChoice`、`minimizing`（纳入 `busy`）及 `minimizeToTray()`（成功后关闭弹窗并重置状态，失败展示错误提示）。
5. **`web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`**：
   - 一次性补齐 Plan §5 列出的全部 `settings.zoom*`、`desktopShell.*`、`desktopExit.*` 中英文 key，确保 `tests/i18n.test.ts` 通过。

## Acceptance criteria / 验收标准

- 缩放档位持久化、`Ctrl/Cmd + +/-/0` 键盘响应、录制态避让、移动端/Android 壳禁控均有单测覆盖。
- `desktopShellUx` 的本地/远程守卫（`activePeer` 存在时禁止打开本地目录）、未读总线防重同步、状态读写与安全容错均有单测覆盖。
- `desktopExit` 的 `canMinimizeToTray`、`rememberChoice`、`minimizeToTray` 与既有单测全部通过。
- 以下门禁全部通过：
  - `pnpm --dir web typecheck`
  - `pnpm --dir web exec eslint <T03 文件>`
  - `pnpm --dir web exec prettier --check <T03 文件>`
  - `pnpm --dir web exec vitest run tests/services/cacheKeys.test.ts tests/services/uiZoom.test.ts tests/services/desktopShellUx.test.ts tests/services/desktopExit.test.ts tests/i18n.test.ts`
  - `git diff --check`

## Delivery log / 交付记录

- `2026-12-17 16:34:44` `前端开发-1`（`0SJ8TW59003CJ`）接收任务 `UX3-T03`（`0SJ9F0V4C01VE`，分配编号 `UX3-D03`），将频道任务更新为 `in_progress` 并开始并行实施。
- 交付清单（严格限于 T03 可写边界，未改动 `src/`、`help/`、`mobile/`、`web/src/App.vue`、`web/src/domains/`、`web/src/components/`，未新增 npm 依赖）：
  - `web/src/services/cacheKeys.ts`：`ClientResource` 新增 `"ui-zoom"`（`conflua:client:ui-zoom`）。
  - `web/src/services/uiZoom.ts`（新增）：`UI_ZOOM_STEPS = [85, 90, 95, 100, 105, 110, 115, 120, 125, 130]`（默认 `100`）、`normalizeUiZoom`、`applyUiZoomToDocument`（`100%` 清空 `document.documentElement.style.zoom` 并写入 `--ui-zoom`）、`useUiZoom`（持久化于 `localStorage` `clientCacheKey("ui-zoom")`）、`initUiZoom`（`Ctrl/Cmd + +/-/0` 与小键盘快捷键，避让 `isShortcutRecording()`、IME 组合态、`altKey`、Android 壳与移动端 `<=720px` 视口）及 `resetUiZoomForTest`。
  - `web/src/services/desktopShellUx.ts`（新增）：声明扩展全局 `PyWebViewApi`；导出 `DesktopCloseBehavior`、`DesktopShellState`、`DesktopWorkspaceOpenResult`、`canOpenLocalDesktopWorkspace`（严格校验 `isDesktopShell() && !activePeer.value`，并监听 `pywebviewready`）、`fetchDesktopShellState`、`saveDesktopCloseBehavior`、`syncDesktopUnreadState`、`openWorkspaceInExplorer`、`openWorkspaceInTerminal`、`initDesktopShellUnreadBridge`（订阅 `subscribeUnreadSummary` 去重同步 `desktop_shell_set_unread_state`）及 `resetDesktopShellUxForTest`。
  - `web/src/services/desktopExit.ts`：扩展 `DesktopExitRequest.canMinimizeToTray`、`minimizeDesktopToTray`、`confirmDesktopExit(closeSessions, rememberExit?)`（仅当 `rememberExit === true` 时传 2 个参数调用 `api.confirm_exit(closeSessions, true)`，保持单参既有单测 100% 兼容）与 `useDesktopExitDialog()`（`canMinimizeToTray`、`rememberChoice`、`minimizing`、`minimizeToTray()`）。
  - `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`：一次性冻结补齐 `settings.zoom*`、`desktopExit.closePrompt` / `minimizeToTray` / `rememberChoice` 与全部 `desktopShell.*` 中英文文案。
  - 单测：`web/tests/services/cacheKeys.test.ts`（补充 `ui-zoom`，4 条通过）、`web/tests/services/uiZoom.test.ts`（新增，3 条通过）、`web/tests/services/desktopShellUx.test.ts`（新增，4 条通过）、`web/tests/services/desktopExit.test.ts`（新增，3 条通过）。
- 验证结果：
  - `pnpm --dir web exec vitest run tests/services/cacheKeys.test.ts tests/services/uiZoom.test.ts tests/services/desktopShellUx.test.ts tests/services/desktopExit.test.ts tests/components/DesktopExitDialog.test.ts tests/i18n.test.ts`：**6 个测试文件、21 条用例全部通过**
  - `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 错误）**
  - `pnpm --dir web exec eslint src/services/cacheKeys.ts src/services/uiZoom.ts src/services/desktopShellUx.ts src/services/desktopExit.ts src/i18n/zh-CN.ts src/i18n/en.ts tests/services/cacheKeys.test.ts tests/services/uiZoom.test.ts tests/services/desktopShellUx.test.ts tests/services/desktopExit.test.ts`：**通过（0 警告/错误）**
  - `pnpm --dir web exec prettier --check`（上述全部 T03 文件）：**通过**
  - `git diff --check`：**通过**
- `2026-12-17 16:39:30` 按 `@产品` 审查意见（消息 `#53`）对齐 `DesktopWorkspaceOpenResult` 与 `parseWorkspaceOpenResult` 至 `{ status: "ok" | "not_found" | "missing_path" | "unsupported" | "error"; code?: string }`，并在 `desktopShellUx.test.ts` 补齐 `"ok"` 与 `"error"` 覆盖；复跑上述 `vitest`（6 文件 / 21 用例）、`typecheck`、`eslint`、`prettier --check` 与 `git diff --check` 全部通过。
