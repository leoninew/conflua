# Task / 任务：T01-web-android-notification-bridge-and-deeplink-receiver

最后修改时间: 2026-12-17 17:12:00

## Task status / 任务状态

In Progress（待 `@产品` 审查验收）

## Links / 关联文档

- Plan: [20261217-android-notifications-and-background.md](../../plan/20261217-android-notifications-and-background.md)
- Intent: [20261217-android-notifications-and-background.md](../../intent/20261217-android-notifications-and-background.md)

## Goal / 目标

完成 Web 前端与 Android 原生壳的通知桥接、权限委托及热切换深链导航接收器，实现复用既有 `messageAlerts.ts` 事件总线与 `AlertSettingsCard.vue` 的 Android 原生提醒闭环。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `web/src/services/capacitorBridgeCore.ts`
  - `web/src/services/capacitorShellNotifications.ts`（新增）
  - `web/src/services/capacitorShell.ts`
  - `web/src/services/messageAlerts.ts`
  - `web/src/App.vue`
  - `web/tests/services/capacitorShellNotifications.test.ts`（新增）
  - `web/tests/services/messageAlerts.test.ts`
  - `web/tests/AppDocumentTitleAndOffline.test.ts`（按需补充或保留原用例通过）
  - 本任务单（回填交付证据）
- **禁止修改**：`mobile/`、`src/`、`help/`、`web/src/domains/`、`web/src/i18n/`；禁止新增 npm 依赖；禁止全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`web/src/services/capacitorBridgeCore.ts`**：
   - `AndroidShellBridge` 新增可选签名：`getNotificationPermissionState`、`requestNotificationPermission`、`notifyIncomingMessage`、`isBackgroundKeepAliveEnabled`、`setBackgroundKeepAlive`；
   - `Window` 新增 `__confluaNavigateTargetPath?: (path: string) => boolean`。
2. **`web/src/services/capacitorShellNotifications.ts`（新增，由 `capacitorShell.ts` re-export）**：
   - 导出 `ANDROID_NOTIFICATION_PERMISSION_EVENT = "conflua-android-notification-permission"`、`AndroidNotificationPermissionState`、`canUseAndroidNotifications()`、`getAndroidNotificationPermission()`、`requestAndroidNotificationPermission()`（优先解析同步返回，若 `pending: true` 监听一次 `ANDROID_NOTIFICATION_PERMISSION_EVENT` 并带 15s 超时防泄漏）、`postAndroidMessageNotification(payload, deviceId?)`、`initAndroidAlertBridge()`（订阅 `subscribeIncomingAlerts`，仅当 `isAndroidShell()` 且 `useAlertPreferences().preferences.value.desktopNotification` 为真时调用 `postAndroidMessageNotification`）、`sanitizeAndroidTargetPath(rawPath)` 与 `registerAndroidTargetNavigationHandler(handler)`。
   - `sanitizeAndroidTargetPath` 严格白名单放行 `/channel/<safeId>`（可选 `?seq=<posInt>`）与 `/room/<safeId>`（可选 `?repo=<safe>`），拒绝 `..`、`//`、`://`、`#`、控制字符与其他路径。
3. **`web/src/services/messageAlerts.ts`**：
   - 在 `isAndroidShell() && canUseAndroidNotifications()` 分支下：`isDesktopNotificationSupported()` 返回 `true`；`getNotificationPermission()` 映射 Android `"prompt"` → `"default"`；`requestNotificationPermission()` 调用 `requestAndroidNotificationPermission()`；保持非 Android 浏览器与既有全部单测 100% 兼容！
   - 注意：在 `notifyIncomingAgentMessage()` 中，Android 原生通知由 `initAndroidAlertBridge()` 通过 `subscribeIncomingAlerts` 统一接管（并在 Android 壳中不误调浏览器的 `new Notification(...)`）。
4. **`web/src/App.vue`**：
   - 在 `onMounted` 中初始化 `initAndroidAlertBridge()` 并注册 `registerAndroidTargetNavigationHandler((safePath) => { void router.push(safePath); return true; })`；在 `onBeforeUnmount` 中释放。

## Acceptance criteria / 验收标准

- 单测覆盖：Android 权限读取与异步弹窗事件解析、超时兜底、来消息总线按开关转发原生桥接、白名单深链校验与非法路径拒绝、`messageAlerts` 在 Android 壳下自动支持原生权限委托且不破坏浏览器行为。
- `pnpm --dir web typecheck`、文件范围 `eslint`/`prettier --check`、`vitest`（含 `capacitorShellNotifications.test.ts`、`messageAlerts.test.ts`、`capacitorShell.test.ts`、`AlertSettingsCard.test.ts`、`AppDocumentTitleAndOffline.test.ts`）、`git diff --check` 全通过。

## Delivery log / 交付记录

- `2026-12-17 17:09:00` `前端开发-1`（`0SJ8TW59003CJ`）接收并行任务 `UX5-T01`（`0SJ9PWSWG03NQ`，分配编号 `UX5-D01`），将频道任务置为 `in_progress` 并完成开发与验证。
- 交付清单（严格限于 `UX5-T01` 可写边界，未改动 `mobile/`、`src/`、`help/`、`web/src/domains/`、`web/src/i18n/`，未新增 npm 依赖）：
  - `web/src/services/capacitorBridgeCore.ts`：`AndroidShellBridge` 新增 `getNotificationPermissionState`、`requestNotificationPermission`、`notifyIncomingMessage`、`isBackgroundKeepAliveEnabled`、`setBackgroundKeepAlive` 签名；`Window` 新增 `__confluaNavigateTargetPath?: (path: string) => boolean`。
  - `web/src/services/capacitorShellNotifications.ts`（新增）：导出 `ANDROID_NOTIFICATION_PERMISSION_EVENT = "conflua-android-notification-permission"`、`AndroidNotificationPermissionState`、`canUseAndroidNotifications()`、`getAndroidNotificationPermission()`、`requestAndroidNotificationPermission()`（同步解析 + `pending: true` 时监听事件并带 15s 超时清理）、`isAndroidBackgroundKeepAliveEnabled()`、`setAndroidBackgroundKeepAlive()`、`postAndroidMessageNotification()`（截取预览 `<= 240` 字符）、`initAndroidAlertBridge()`（订阅 `subscribeIncomingAlerts` 且仅在 `isAndroidShell() && canUseAndroidNotifications() && desktopNotification` 为真时推送原生通知）、`sanitizeAndroidTargetPath()`（仅白名单放行 `/channel/<safeId>` 可选 `?seq=<posInt>` 与 `/room/<safeId>` 可选 `?repo=...`，在 trim 前先拒绝控制字符与 `..`、`//`、`://`、`#`）及 `registerAndroidTargetNavigationHandler()`。
  - `web/src/services/capacitorShell.ts`：统一 re-export `capacitorShellNotifications.ts` 的全部接口与类型。
  - `web/src/services/messageAlerts.ts`：在 `isAndroidShell() && canUseAndroidNotifications()` 时委托 Android 权限查询（`"prompt"` → `"default"`）与申请，并在 `isAndroidShell()` 时跳过浏览器 `new Notification(...)`，保持非 Android 浏览器单测 100% 兼容。
  - `web/src/App.vue`：在 `onMounted` 初始化 `initAndroidAlertBridge()` 与 `registerAndroidTargetNavigationHandler((safePath) => { void router.push(safePath); return true; })`，并在 `onBeforeUnmount` 释放。
  - 单测：`web/tests/services/capacitorShellNotifications.test.ts`（新增，4 条）、`web/tests/services/messageAlerts.test.ts`（扩展 Android 原生委托用例，共 6 条）、`web/tests/AppDocumentTitleAndOffline.test.ts`（扩展 `__confluaNavigateTargetPath` 白名单导航与卸载清理用例，共 4 条）。
- 验证结果：
  - `pnpm --dir web exec vitest run tests/services/capacitorShellNotifications.test.ts tests/services/messageAlerts.test.ts tests/services/capacitorShell.test.ts tests/domains/settings/AlertSettingsCard.test.ts tests/AppDocumentTitleAndOffline.test.ts`：**5 个测试文件、30 条用例全部通过**
  - `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 错误）**
  - `pnpm --dir web exec eslint src/services/capacitorBridgeCore.ts src/services/capacitorShellNotifications.ts src/services/capacitorShell.ts src/services/messageAlerts.ts src/App.vue tests/services/capacitorShellNotifications.test.ts tests/services/messageAlerts.test.ts tests/AppDocumentTitleAndOffline.test.ts`：**通过（0 警告/错误）**
  - `pnpm --dir web exec prettier --check`（上述 8 个 T01 文件）：**通过**
  - `git diff --check`：**通过**
