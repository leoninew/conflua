# Plan / 计划：connection-resilience-and-alerts

最后修改时间: 2026-12-17 16:28:00

## Review status / 审查状态

Accepted

## Summary / 方案摘要

- **定位**：三端易用性改进第一波 SpecFlow #2（纯前端 `web/` + `help/content/`），打通 WebSocket 重连反馈、Web/PWA 离线与恢复补拉、动态 `document.title` 未读标、失焦系统通知与轻提示音，并沉淀统一提醒/未读信号总线供 SpecFlow #3（桌面托盘未读）与 SpecFlow #5（Android 原生通知）直接复用。
- **分工原则**：全部产品代码、单测与帮助文档均由专项开发成员落地，主责 `产品` 专注契约设计、并行派发、真实 Diff 审查与全量门禁验收。

## Interface and file plan / 接口与文件规划

### 1. 冻结核心服务、图标与中英文 i18n（`T01`）

- **`web/src/services/cacheKeys.ts`**：
  - `ClientResource` 新增 `"message-alerts"`（`conflua:client:message-alerts`）。
- **`web/src/components/AppIcon.vue`**：
  - 补充 `bell: Bell`、`wifi-off: WifiOff`（供 `T02`/`T03`/`T04` 共享，避免并行冲突）。
- **`web/src/services/networkStatus.ts`（新增）**：
  - 维护响应式单例 `isOnline = ref<boolean>(...)` 与 `reconnectedRecently = ref<boolean>(false)`（联网恢复后持续 2.5s 自动关闭）；
  - 监听 `window.online` / `window.offline`（无 DOM/SSR 安全兜底）；
  - 导出 `useNetworkStatus()`、`onNetworkReconnect(listener: () => void): () => void`、`resetNetworkStatusForTest()`。
- **`web/src/services/messageAlerts.ts`（新增）**：
  - 类型与持久化：
    ```ts
    export type AlertScope = "mentions" | "all";
    export interface AlertPreferences {
      desktopNotification: boolean;
      sound: boolean;
      scope: AlertScope;
    }
    export interface IncomingAlertPayload {
      roomId: string;
      roomName: string;
      channelId: string;
      channelName?: string;
      seq: number;
      messageId: string;
      senderName: string;
      preview: string;
      mentionsUser: boolean;
      createdAt: string;
    }
    export interface UnreadSummary {
      hasUnread: boolean;
      unreadRoomCount: number;
      unreadChannelCount: number;
    }
    ```
  - 默认偏好 `{ desktopNotification: false, sound: false, scope: "mentions" }`，持久化于 `localStorage` `clientCacheKey("message-alerts")`（严格校验非法值回退默认）；
  - 导出响应式读写：`useAlertPreferences()`（含 `preferences`、`setDesktopNotification`、`setSound`、`setScope`）；
  - 能力与权限：`isDesktopNotificationSupported()`（非 Android 壳且存在 `Notification`）、`getNotificationPermission()`、`requestNotificationPermission()`、`unlockAlertAudio()`、`playAlertChime()`（纯 Web Audio API 柔和双音提示，环境不支持时安全空操作）；
  - 统一总线（供 SpecFlow #3 / #5 订阅）：`subscribeIncomingAlerts(listener)`、`subscribeUnreadSummary(listener)`、`publishUnreadSummary(summary)`；
  - 触发入口：`notifyIncomingAgentMessage(payload, options?: { isAppVisible?: boolean; isViewingChannel?: boolean; onNavigate?: (channelId: string, seq: number) => void; formatTitle?: (p: IncomingAlertPayload) => string })`：
    - 始终向 `subscribeIncomingAlerts` 广播（满足 `scope` 过滤且去重 `messageId` 上限 200）；
    - 仅在失焦/隐藏或非当前查看频道时，按用户偏好触发浏览器 `Notification`（`onclick` 聚焦窗口并调用 `onNavigate`）及 `playAlertChime()`；
  - 导出 `resetMessageAlertsForTest()`。
- **`web/src/services/documentTitle.ts`（新增）**：
  - 纯函数 `formatDocumentTitle({ roomName?: string; pageTitle?: string; hasUnread: boolean; appName?: string }): string`：
    - 有 `roomName`：`roomName · Conflua`，有未读加 `(•) ` 前缀；
    - 有 `pageTitle`（设置/连接/配对页）：`pageTitle · Conflua`，有未读加 `(•) ` 前缀；
    - 兜底：`Conflua` / `(•) Conflua`。
  - 组合式 `useDocumentTitle(source: () => { roomName?: string; pageTitle?: string; hasUnread: boolean })` 自动同步 `document.title`（无 DOM 安全空操作）。
- **冻结全量中英文 i18n 文案（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：
  - `connection.offlineBanner` / `connection.reconnectingBanner` / `connection.reconnectedBanner` / `connection.reconnectNow` / `connection.retry`
  - `alerts.title` / `alerts.navLabel` / `alerts.description` / `alerts.desktopNotification` / `alerts.desktopNotificationHint` / `alerts.permissionDeniedHint` / `alerts.permissionUnsupportedHint` / `alerts.sound` / `alerts.soundHint` / `alerts.testSound` / `alerts.scopeLabel` / `alerts.scopeMentions` / `alerts.scopeAll` / `alerts.notificationTitle`（含 `{sender}`、`{room}`）

### 2. 工作区重连状态条、联网补拉与到达提醒接入（`T02`）

- **`web/src/domains/room/RoomConnectionBanner.vue`（新增）**：
  - 接收 `offline: boolean`、`reconnecting: boolean`、`reconnected: boolean`、`busy?: boolean`，事件 `reconnect`；
  - 优先级：`offline` > `reconnecting` > `reconnected`；无状态时不渲染（零占位闪烁）；样式克制单行（`role="status"`、`aria-live="polite"`）。
- **`web/src/domains/room/useRoomEventStream.ts`**：
  - 给 `subscribeRoomEvents` 传入真实 `status` 回调；当状态为 `"reconnecting"` 时启用 1500ms 防抖计时器后再置 `showReconnectBanner = true`，收到 `"connected"` 或 `stop()` 立刻清除计时器并隐藏；
  - 导出响应式 `syncState`、`showReconnectBanner`；
  - 收到新消息（`newest && newest.seq > previousSeq`）时，过滤出新增的非人类 Agent 消息（`sender.kind !== "human"`），判断是否提及人类成员（`mentionsUser`），调用 `notifyIncomingAgentMessage(...)`（传入 `isAppVisible`、`isViewingChannel`、`onNavigate` 跳转 `/channel/:channelId?seq=N`）。
- **`web/src/domains/room/useRoomDataSync.ts`**：
  - 导出 `syncState`、`showReconnectBanner` 与 `reconnectNow()`（`eventStream.stop()` 后执行 `loadRoom()` 完成即时补拉并重建 WebSocket）；
  - 订阅 `onNetworkReconnect`：当前工作区 `active.value` 时自动调用 `reconnectNow()` 补拉断网期间消息。
- **`web/src/domains/room/RoomPage.vue`**：
  - 在 `MessageTimeline` 上方挂载 `<RoomConnectionBanner :offline="!network.isOnline.value" :reconnecting="dataSync.showReconnectBanner.value" :reconnected="network.reconnectedRecently.value" :busy="dataSync.loading.value" @reconnect="dataSync.reconnectNow" />`。

### 3. 全局动态标题、非工作区离线横幅与未读摘要广播（`T03`）

- **`web/src/App.vue`**：
  - 接入 `useDocumentTitle(...)`：读取当前激活项目名（`roomsStore.rooms` 匹配当前路由/活跃项目）或二级页标题（设置/设备连接/配对），叠加 `navigationActivity.unread.size > 0`；
  - 监听 `navigationActivity.unread` 计算并调用 `publishUnreadSummary({ hasUnread, unreadRoomCount, unreadChannelCount })`；
  - 订阅 `onNetworkReconnect` 自动调用 `navigationActivity.wake({ minIntervalMs: 0 })`；
  - 在非工作区页面（`isSecondaryHeader` 或无活跃聊天页）当 `!network.isOnline.value` 时在顶栏下方展示轻量全局离线横幅（避免与工作区内的 `RoomConnectionBanner` 双重重复！）。

### 4. 设置页消息提醒卡片、导航锚点与帮助文档同步（`T04`）

- **`web/src/domains/settings/AlertSettingsCard.vue`（新增）**：
  - 参考 `AutoReadSettingsCard.vue` 视觉风格，基于 `SettingsCard`（`section-id="settings-alerts"`）：
    - 开关 1「失焦系统通知」：开启且权限为 `"default"` 时调用 `requestNotificationPermission()`，若返回 `"granted"` 生效，若 `"denied"` 保持关闭并展示引导提示；不支持环境禁用并提示；
    - 开关 2「消息到达轻提示音」：开启时调 `unlockAlertAudio()`，旁附克制「试听」轻按钮调用 `playAlertChime()`；
    - 触发范围二选一（「仅 `@我` 时提醒」/「全部智能体新回复」，在任一提醒方式开启时启用）。
- **`web/src/domains/settings/settingsNavigation.ts`**：`GENERAL_MAP` 新增 `"#settings-alerts": { sectionId: "alerts", elementId: "settings-alerts" }`。
- **`web/src/domains/settings/SettingsPage.vue` & `web/src/domains/remote/ClientSettingsPage.vue`**：在 `AutoReadSettingsCard` 下方挂载 `<AlertSettingsCard section-id="settings-alerts" />`（`SettingsPage.vue` 侧栏通用分组新增 `{ id: "alerts", label: "alerts.navLabel", icon: "bell" }`）。
- **中英文帮助文档同步**：更新 `help/content/reference/settings-updates.md`、`help/content/collaboration/messages-terminal.md` 及对应 `help/content/en/` 版本，补充消息提醒设置、动态标题与断网/重连恢复说明。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev1`；权威协调根 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `db4ee9bb` + 已验收 UX1）；主责 `产品`（`0SJ8J0KB003A2`，严格承担统筹/派发/审查/验收职责）

| ID | 任务文档 | 直接前置 | 执行者 | 分配编号 | 状态 |
| --- | --- | --- | --- | --- | --- |
| T01（`UX2-T01` / `0SJ9AAK6C007B`） | `docs/task/20261217-connection-resilience-and-alerts/T01-core-network-alerts-title-icons-i18n.md` | 无 | `前端开发-1`（`0SJ8TW59003CJ`） | `UX2-D01` | accepted |
| T02（`UX2-T02` / `0SJ9ABRNC00W7`） | `docs/task/20261217-connection-resilience-and-alerts/T02-room-connection-banner-and-stream-alerts.md` | `T01` | `前端开发-1`（`0SJ8TW59003CJ`） | `UX2-D02` | accepted |
| T03（`UX2-T03` / `0SJ9ABT8801FZ`） | `docs/task/20261217-connection-resilience-and-alerts/T03-app-title-offline-banner-and-unread-bus.md` | `T01` | `前端开发-2`（`0SJ8Y02QW0121`） | `UX2-D03` | accepted |
| T04（`UX2-T04` / `0SJ9ABVK000KZ`） | `docs/task/20261217-connection-resilience-and-alerts/T04-settings-alert-card-and-help-docs.md` | `T01` | `前端开发-3`（`0SJ8Y234802Z9`） | `UX2-D04` | accepted |
| T05（`UX2-T05` / `0SJ9AJ6NR03CR`） | `docs/task/20261217-connection-resilience-and-alerts/T05-lead-review-and-full-verification.md` | `T02`–`T04` | `产品`（Lead 纯审查验收） | `UX2-D05` | accepted |

## Checks and review / 检查与审查记录

- 全量门禁：`pnpm --dir web typecheck`、`lint`、`format`、`test`、`build`、`git diff --check`。
- 审查状态：`Accepted`。
