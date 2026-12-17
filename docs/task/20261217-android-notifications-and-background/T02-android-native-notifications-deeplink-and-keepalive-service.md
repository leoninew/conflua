# Task / 任务：T02-android-native-notifications-deeplink-and-keepalive-service

最后修改时间: 2026-12-17 17:10:00

## Task status / 任务状态

In Progress（待验收）

## Links / 关联文档

- Plan: [20261217-android-notifications-and-background.md](../../plan/20261217-android-notifications-and-background.md)
- Intent: [20261217-android-notifications-and-background.md](../../intent/20261217-android-notifications-and-background.md)

## Goal / 目标

在 Android 原生壳与 Local Hub 中落地：Android 13+ `POST_NOTIFICATIONS` 动态权限、双通知渠道、JS→Android 消息通知展示与点击安全直达 `/channel/:channelId?seq=N`（冷/热启动均支持）、以及默认关闭的可选合规 `dataSync` 前台保活服务与设置开关。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `mobile/android/app/src/main/AndroidManifest.xml`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceTargetRoutePolicy.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ClientPreferencesStore.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ServerProfiles.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ActivityTransitionExtras.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidNotificationHelper.java`（新增）
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ConnectionKeepAliveService.java`（新增）
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShellBridge.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceConnectionController.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/LocalHubPage.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/LocalHubCoordinator.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/MainActivity.java`
  - `mobile/android/app/src/main/res/values/strings.xml`
  - `mobile/android/app/src/main/res/values-en/strings.xml`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/DeviceTargetRoutePolicyTest.java`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/AndroidNotificationHelperTest.java`（新增）
  - `mobile/android/app/src/test/java/cn/preflite/conflua/AndroidShellBridgeTest.java`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/ServerProfilesTest.java`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/LocalHubPageTest.java`
  - `mobile/hub/*` 与 `pnpm --dir mobile build:hub` 生成的 `mobile/www/index.html`
  - 本任务单（回填交付证据）
- **禁止修改**：`web/`、`src/`、`help/`；禁止新增第三方云推送依赖；禁止 `git commit`/`git push`。

## Implementation details / 实施要求

1. **Manifest 与权限**：
   - 新增 `POST_NOTIFICATIONS`、`FOREGROUND_SERVICE`、`FOREGROUND_SERVICE_DATA_SYNC`；
   - 注册 `<service android:name=".ConnectionKeepAliveService" android:exported="false" android:foregroundServiceType="dataSync" />`。
2. **`DeviceTargetRoutePolicy.java`**：
   - 新增 `isValidChannelId(String)`、`buildSafeChannelMessagePath(String channelId, long seq)`；
   - 扩展 `sanitizeTargetEntryPath` 白名单放行 `/channel/<channelId>` 与 `/channel/<channelId>?seq=<posInt>`（严格拒绝 `seq<=0`、非数字、多参数、fragment、控制字符、`..`、`//`），同时 100% 保持 `/room/<roomId>` 与 `?repo=` 既有规则。
3. **`ClientPreferencesStore.java` & `ServerProfiles.java`**：
   - 新增 `backgroundKeepAlive` 字段（默认 `false` 严守 D01），持久化至 SharedPreferences 并提供 `backgroundKeepAlive()`、`setBackgroundKeepAlive(boolean)`；同步输出至 `buildPreferencesJson()` 与 `buildEventJson()`（保持既有 `sync(...)` 5 参数签名兼容）。
4. **`AndroidNotificationHelper.java`（新增）**：
   - 定义 `CHANNEL_ID_MESSAGES = "conflua_messages"` 与 `CHANNEL_ID_KEEP_ALIVE = "conflua_keep_alive"`；
   - 实现 `ensureChannels(Context)`、`hasNotificationPermission(Context)`、`parseIncomingPayload(String rawJson)`（严格校验 `channelId`、清洗文本与长度上限、构造 `safeTargetPath`）与 `showMessageNotification(Context, NotificationPayload, String fallbackDeviceId)`（`PendingIntent` `FLAG_IMMUTABLE | FLAG_UPDATE_CURRENT` + `setAutoCancel(true)` + 按 `channelId` 归并稳定通知 ID）。
5. **`ConnectionKeepAliveService.java`（新增）**：
   - `ACTION_START`、`ACTION_STOP`、`ACTION_STOP_BY_USER`、`ACTION_KEEP_ALIVE_STOPPED`（包内广播）；
   - 使用 `ServiceCompat.startForeground(..., ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)` 展示低优静默通知（含「打开 Conflua」内容跳转与「停止」按钮）；捕获 `SecurityException` / `IllegalStateException` 优雅停止；覆盖 `onTimeout(int startId, int fgsType)` 清理前台状态并 `stopSelf()`；`ACTION_STOP_BY_USER` 时将 `ServerProfiles` 的 `backgroundKeepAlive` 置 `false` 并广播通知 UI 刷新。
6. **桥接、生命周期与 Local Hub 开关**：
   - `AndroidShellBridge.java` 按 Plan §2 暴露 5 个 `@JavascriptInterface` 方法；
   - `MainActivity.java` 追踪 `appInForeground`（`onResume`/`onPause`）、处理 API 33+ `POST_NOTIFICATIONS` 动态申请并向 WebView 派发 `conflua-android-notification-permission` 事件、在 `onCreate`/`load` 与 `onNewIntent` 处理通知点击直达（热态同设备优先调 `window.__confluaNavigateTargetPath(safePath)`，跨设备或冷启动经 `DeviceConnectionController` 带 `targetEntryPath` 跳转）；按偏好启停 `ConnectionKeepAliveService` 并监听用户从通知栏停止事件同步更新 UI；
   - `mobile/hub/` 设置页新增「后台保持连接 / Keep connection in background」开关（默认关闭，走 `/set-background-keep-alive`），并执行 `pnpm --dir mobile build:hub`。

## Acceptance criteria / 验收标准

- 新增/扩展 JUnit 单测覆盖 `/channel/:id?seq=N` 路由白名单与注入拒绝、`NotificationPayload` 解析与边界、`backgroundKeepAlive` 默认关闭与持久化、`AndroidShellBridge` 5 个新方法校验。
- `pnpm --dir mobile typecheck:hub`、`pnpm --dir mobile build:hub`、`uv run --locked --no-sync python scripts/android_run.py test --profile dev`、`git diff --check` 全通过。

## Delivery log / 交付记录

- **已完成实现（2026-12-17）**：
  - `mobile/android/app/src/main/AndroidManifest.xml`：新增 `POST_NOTIFICATIONS`、`FOREGROUND_SERVICE`、`FOREGROUND_SERVICE_DATA_SYNC` 权限，并注册 `ConnectionKeepAliveService`（`exported="false"`、`foregroundServiceType="dataSync"`）。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceTargetRoutePolicy.java`：新增 `isValidChannelId`、`buildSafeChannelMessagePath(channelId, seq)`，扩展 `sanitizeTargetEntryPath` 支持 `/channel/<id>` 与 `/channel/<id>?seq=<posInt>`（严格拒绝 `seq<=0`、前导零、多参数、fragment、控制字符、`..`、`//`、`://`），并 100% 保持 `/room/` 既有规则。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ClientPreferencesStore.java` & `ServerProfiles.java`：新增 `backgroundKeepAlive` 持久化字段（默认 `false` 严守 D01），独立于 WebView `syncClientPreferences`，提供 `backgroundKeepAlive()`、`setBackgroundKeepAlive(boolean)` 与 `reloadBackgroundKeepAliveFromStore()`，同步输出到 `buildPreferencesJson()` / `buildEventJson()`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ActivityTransitionExtras.java`：新增 `EXTRA_NOTIFICATION_DEVICE_ID`、`writeNotificationTarget` 与 `consumeNotificationDeviceId`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidNotificationHelper.java`：创建双通知渠道（`conflua_messages` 高优消息提醒 + `conflua_keep_alive` 低优静默保活）、实现 `hasNotificationPermission`、`parseIncomingPayload`（严格校验 `channelId`、文本清洗与截断 `<=120/<=240`、生成 `safeTargetPath`）与 `showMessageNotification`（`FLAG_IMMUTABLE | FLAG_UPDATE_CURRENT`、`setAutoCancel(true)`、按 `channelId` 归并稳定通知 ID）。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ConnectionKeepAliveService.java`：实现 `ACTION_START` / `ACTION_STOP` / `ACTION_STOP_BY_USER` / `ACTION_KEEP_ALIVE_STOPPED`、`ServiceCompat.startForeground(..., FOREGROUND_SERVICE_TYPE_DATA_SYNC)`、通知栏「打开/停止」操作（点击停止立即停服清通知、落盘 `backgroundKeepAlive=false` 并广播刷新 UI），以及 `onTimeout(int startId)` / `onTimeout(int startId, int fgsType)` 优雅停止防止 Android 15+/37 超时崩溃。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShellBridge.java`、`DeviceConnectionController.java`、`LocalHubPage.java`、`LocalHubCoordinator.java`、`MainActivity.java`、`strings.xml`、`values-en/strings.xml`：完整接通 Plan §2 全部 5 个 `@JavascriptInterface` 方法、`conflua-android-notification-permission` 权限结果事件、`appInForeground` 前后台抑制、冷/热启动 `onNewIntent` 点击直达（同活跃设备优先调用 `window.__confluaNavigateTargetPath(safePath)`，跨设备/未加载走 `DeviceConnectionController` 带 `targetEntryPath` 探测切换）以及 `backgroundKeepAlive` 启停同步。
  - `mobile/hub/`（`template.html`、`src/types.ts`、`src/state.ts`、`src/i18n.ts`、`src/actions.ts`、`src/renderSettings.ts`、`src/main.ts`）及 `mobile/www/index.html`：Local Hub 设置页新增默认关闭的「后台保持连接 / Keep connection in background」开关（走 `/set-background-keep-alive`）。
  - 单测：`DeviceTargetRoutePolicyTest.java`（`/channel/` 白名单与注入拒绝）、`AndroidNotificationHelperTest.java`（4 用例）、`AndroidShellBridgeTest.java`（25 个桥接方法校验与新方法测试）、`ServerProfilesTest.java`（`backgroundKeepAlive` 默认关闭与跨重载持久化）、`LocalHubPageTest.java`（payload 字段断言）。
- **验证结果**：
  - `pnpm --dir mobile typecheck:hub`：通过。
  - `pnpm --dir mobile build:hub`：通过（生成 `mobile/www/index.html`，128286 bytes）。
  - `uv run --locked --no-sync python scripts/android_run.py test --profile dev`：通过（`15` 个测试套件、`92` 个用例、`0` 失败、`0` 跳过）。
  - `git diff --check`：通过。
