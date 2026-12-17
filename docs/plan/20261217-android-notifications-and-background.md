# Plan / 计划：android-notifications-and-background

最后修改时间: 2026-12-17 17:10:00

## Review status / 审查状态

Accepted (`rev1`)

## Links / 关联文档

- Intent: [20261217-android-notifications-and-background.md](../intent/20261217-android-notifications-and-background.md)
- Tasks:
  - [T01-web-android-notification-bridge-and-deeplink-receiver.md](../task/20261217-android-notifications-and-background/T01-web-android-notification-bridge-and-deeplink-receiver.md)
  - [T02-android-native-notifications-deeplink-and-keepalive-service.md](../task/20261217-android-notifications-and-background/T02-android-native-notifications-deeplink-and-keepalive-service.md)
  - [T03-android-notifications-help-docs-sync.md](../task/20261217-android-notifications-and-background/T03-android-notifications-help-docs-sync.md)
  - [T04-lead-review-and-full-verification.md](../task/20261217-android-notifications-and-background/T04-lead-review-and-full-verification.md)

## Architecture and frozen interfaces / 架构与冻结接口

### 1. 隐私、电量与安全边界（D01 + 路由白名单）

- **D01 默认关闭保活**：`backgroundKeepAlive` 持久化偏好默认必须为 `false`，仅由用户在 Android 设置中主动开启后才拉起前台保活服务；关闭开关或点击通知栏「停止」按钮后立即释放前台服务、清除常驻通知并将偏好落盘为 `false`。
- **Android 14+/15+/37 合规**：
  - `AndroidManifest.xml` 声明 `POST_NOTIFICATIONS`、`FOREGROUND_SERVICE` 与 `FOREGROUND_SERVICE_DATA_SYNC`；
  - `ConnectionKeepAliveService` 声明 `android:exported="false"` 与 `android:foregroundServiceType="dataSync"`，使用 `ServiceCompat.startForeground(..., ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)` 并覆盖 `onTimeout(int startId, int fgsType)` 优雅 `stopForeground` + `stopSelf()`，防止 API 35+/37 超时崩溃。
- **零第三方推送**：不接入 FCM/极光等云厂商推送，保持私有自托管零外网依赖。
- **通知点击路由白名单**：`DeviceTargetRoutePolicy` 扩展支持 `/channel/<channelId>` 与 `/channel/<channelId>?seq=<positiveLong>`（严格校验 `channelId` 匹配 `^[A-Za-z0-9_-]{1,64}$`、`seq` 匹配 `^[1-9][0-9]{0,17}$`，拒绝控制字符、`..`、`//`、`://`、额外 query 参数与 `#` fragment）。

### 2. JS ↔ Android 冻结桥接契约（`T01` ↔ `T02`）

在 `AndroidShellBridge.java` 与 `web/src/services/capacitorBridgeCore.ts` 冻结以下方法与事件名：

- **桥接方法（`window.__confluaAndroidShell`）**：
  1. `getNotificationPermissionState(): string`
     - 返回 `"granted" | "denied" | "prompt" | "unsupported"`（Android <13 按系统通知总开关返回 `"granted"`/`"denied"`；Android 13+ 按 `POST_NOTIFICATIONS` 返回 `"granted"`、已拒绝返回 `"denied"`、未询问返回 `"prompt"`）。
  2. `requestNotificationPermission(): string`
     - JSON：`{"ok":true,"permission":"granted"|"denied"|"prompt"|"unsupported","pending":boolean}`；若触发了 Android 13+ 运行期弹窗，结果回调后通过 `window` 派发 `CustomEvent("conflua-android-notification-permission", { detail: { permission: "granted" | "denied" } })`。
  3. `notifyIncomingMessage(payloadJson: string): boolean`
     - 载荷 JSON 字段：
       ```json
       {
         "deviceId": "optional-active-device-id",
         "roomId": "room-id",
         "roomName": "Project Name",
         "channelId": "channel-id",
         "channelName": "Channel Name",
         "seq": 42,
         "messageId": "msg-id",
         "senderName": "Agent Name",
         "preview": "truncated preview <= 240 chars"
       }
       ```
     - Android 侧校验载荷合法、有通知权限且 **App 当前不在前台** 时弹出系统通知并返回 `true`，否则静默返回 `false`。
  4. `isBackgroundKeepAliveEnabled(): boolean`
  5. `setBackgroundKeepAlive(enabled: boolean): boolean`（持久化偏好并启/停 `ConnectionKeepAliveService`，返回生效状态）。
- **热切换页内导航钩子（`window.__confluaNavigateTargetPath`）**：
  - 签名：`window.__confluaNavigateTargetPath?: (path: string) => boolean`
  - Android 收到通知点击且目标设备与当前已加载活跃设备一致时，校验 `safePath` 后优先调用该钩子平滑 `router.push(safePath)`（避免整页重载）；若未注册或返回 `false` 或跨设备，则走 `connectionController` 带 `targetEntryPath` 切换/加载。

### 3. 前端桥接与提醒集成（`T01`）

- `web/src/services/capacitorBridgeCore.ts`：`AndroidShellBridge` 接口新增上述 5 个可选方法签名，`Window` 新增 `__confluaNavigateTargetPath`。
- `web/src/services/capacitorShellNotifications.ts`（新增，由 `web/src/services/capacitorShell.ts` 统一 re-export）：
  - 导出 `ANDROID_NOTIFICATION_PERMISSION_EVENT = "conflua-android-notification-permission"`、`canUseAndroidNotifications()`、`getAndroidNotificationPermission()`、`requestAndroidNotificationPermission()`（15s 超时保护 + 事件监听）、`postAndroidMessageNotification(payload, deviceId?)`、`initAndroidAlertBridge()`（订阅 `subscribeIncomingAlerts`，仅当 `isAndroidShell()` 且 `useAlertPreferences().preferences.value.desktopNotification` 为真时推送至原生桥接，附带 `getAndroidShellInfo()?.activeDeviceId`）、`registerAndroidTargetNavigationHandler(handler)`。
- `web/src/services/messageAlerts.ts`：
  - 当 `isAndroidShell() && canUseAndroidNotifications()` 时：
    - `isDesktopNotificationSupported()` 返回 `true`；
    - `getNotificationPermission()` 将 `"prompt"` 映射为 `"default"`，透传 `"granted"`/`"denied"`/`"unsupported"`；
    - `requestNotificationPermission()` 委托 `requestAndroidNotificationPermission()`；
  - 从而让 `AlertSettingsCard.vue`（客户端设置页）零改动即可支持 Android 13+ 通知开关与运行期权限申请！
- `web/src/App.vue`：
  - `onMounted` 初始化 `initAndroidAlertBridge()` 并注册 `registerAndroidTargetNavigationHandler`（仅放行白名单 `/channel/<id>` 可选 `?seq=<posInt>` 与 `/room/<id>` 可选 `?repo=...`，调用 `router.push`）；`onBeforeUnmount` 清理。

### 4. Android 原生通知、点击直达与保活服务（`T02`）

- `DeviceTargetRoutePolicy.java`：新增 `isValidChannelId`、`buildSafeChannelMessagePath(channelId, seq)`，扩展 `sanitizeTargetEntryPath` 支持 `/channel/<id>` 与 `/channel/<id>?seq=<posInt>`（严格保留既有 `/room/` 规则）。
- `ClientPreferencesStore.java` & `ServerProfiles.java`：新增 `backgroundKeepAlive` 持久化字段（默认 `false`），输出到 `buildPreferencesJson()` / `buildEventJson()`。
- `AndroidNotificationHelper.java`（新增）：创建双通知渠道（`conflua_messages` 高优消息提醒 + `conflua_keep_alive` 低优静默保活）、严格校验/截断 `NotificationPayload`、构造带 `EXTRA_NOTIFICATION_DEVICE_ID` & `EXTRA_TARGET_ENTRY_PATH` 的 `PendingIntent`（`FLAG_IMMUTABLE | FLAG_UPDATE_CURRENT`）并按 `channelId` 归并通知 ID。
- `ConnectionKeepAliveService.java`（新增）：`foregroundServiceType="dataSync"`、`ServiceCompat.startForeground`、`ACTION_START` / `ACTION_STOP` / `ACTION_STOP_BY_USER`（通知栏「停止」按钮关闭服务并将偏好设为 `false`）、重写 `onTimeout` 防 Android 15+/37 崩溃。
- `AndroidShellBridge.java`、`MainActivity.java`、`DeviceConnectionController.java`、`LocalHubPage.java`、`LocalHubCoordinator.java`、`ActivityTransitionExtras.java`、`strings.xml` / `values-en/strings.xml`、`mobile/hub/*` + `mobile/www/index.html`：
  - 完整接线通知权限动态申请（API 33+ `POST_NOTIFICATIONS`）、前后台状态追踪（`onResume`/`onPause`）、冷/热启动 `onNewIntent` 通知点击直达对应设备与 `/channel/:channelId?seq=N`、以及 Local Hub 设置页「后台保持连接」开关（默认关闭）。

### 5. 帮助文档同步（`T03`）

- 同步更新 `help/content/multi-device/mobile.md`、`help/content/en/multi-device/mobile.md`、`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`，说明 Android 原生消息通知与点击直达、Android 13+ 通知权限、可选前台保活开关（默认关闭、可随时在通知栏或设置中关闭）及零第三方云推送原则。

## Parallelism and dependency waves / 并行与依赖波次

- **Wave A（三路并行，零文件重叠）**：
  - `UX5-T01`（`前端开发-1`）：`web/` 通知桥接、`messageAlerts.ts` 适配、`App.vue` 导航钩子 + 单测
  - `UX5-T02`（`移动端开发`）：`mobile/` Android 原生通知、点击直达、前台保活服务、Local Hub 开关 + JUnit 单测
  - `UX5-T03`（`前端开发-3`）：`help/` 4 篇中英文帮助文档同步
- **Wave B（Lead 独立验收）**：
  - `UX5-T04`（`产品`）：真实 diff 审查 + Web 全量门禁 + Mobile Hub 类型检查 + Android `--rerun-tasks` 无缓存全量测试编译 + 验收报告
