# Task / 子任务 T01：core-network-alerts-title-icons-i18n

最后修改时间: 2026-12-17 16:19:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-connection-resilience-and-alerts.md`、`docs/plan/20261217-connection-resilience-and-alerts.md`（`rev1`，频道任务 `UX2-T01` / `0SJ9AAK6C007B`）
- 可写文件范围：
  - `web/src/services/cacheKeys.ts`
  - `web/src/components/AppIcon.vue`
  - `web/src/services/networkStatus.ts`（新增）
  - `web/src/services/messageAlerts.ts`（新增）
  - `web/src/services/documentTitle.ts`（新增）
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/services/cacheKeys.test.ts`
  - `web/tests/services/networkStatus.test.ts`（新增）
  - `web/tests/services/messageAlerts.test.ts`（新增）
  - `web/tests/services/documentTitle.test.ts`（新增）
  - `docs/task/20261217-connection-resilience-and-alerts/T01-core-network-alerts-title-icons-i18n.md`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX2-T01`（`0SJ9AAK6C007B`）；分配编号 `UX2-D01`；执行者 `前端开发-1`（`0SJ8TW59003CJ`）；授权依据：频道消息 `#26`。
- 接收记录：`2026-12-17 16:15:30` `前端开发-1`（`0SJ8TW59003CJ`）已接收任务 `UX2-T01`（`0SJ9AAK6C007B`，分配编号 `UX2-D01`），已将频道任务 `UX2-T01` 更新为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部基础模块、中英文 i18n 冻结与单测，无阻塞；频道任务 `UX2-T01`（`0SJ9AAK6C007B`）保持 `in_progress` 待 `@产品` 审查验收。
- 交付：
  - `web/src/services/cacheKeys.ts`：`ClientResource` 新增 `"message-alerts"`（`conflua:client:message-alerts`）。
  - `web/src/components/AppIcon.vue`：从 `@lucide/vue` 补充 `Bell`（`bell`）与 `WifiOff`（`wifi-off`）。
  - `web/src/services/networkStatus.ts`（新增）：维护单例响应式 `isOnline`（默认读取 `navigator.onLine ?? true`）与 `reconnectedRecently`（由离线恢复在线后持续 2500ms 自动复位），监听 `window` `online`/`offline`（无 DOM 安全兜底），导出 `useNetworkStatus`、`onNetworkReconnect`、`resetNetworkStatusForTest`。
  - `web/src/services/messageAlerts.ts`（新增）：导出 `AlertScope`、`AlertPreferences`、`IncomingAlertPayload`、`UnreadSummary`、`useAlertPreferences`（默认 `{ desktopNotification: false, sound: false, scope: "mentions" }`，持久化于 `localStorage` `clientCacheKey("message-alerts")` 并严格校验回落）、`isDesktopNotificationSupported`/`getNotificationPermission`/`requestNotificationPermission`、`unlockAlertAudio`/`playAlertChime`、`subscribeIncomingAlerts`/`subscribeUnreadSummary`/`publishUnreadSummary`、`notifyIncomingAgentMessage`（`messageId` LRU 200 去重、按 `scope` 过滤、始终广播总线、仅失焦/不可见或非当前频道按偏好触发桌面通知与轻提示音）及 `resetMessageAlertsForTest`。
  - `web/src/services/documentTitle.ts`（新增）：导出纯函数 `formatDocumentTitle` 与无 DOM 安全组合式 `useDocumentTitle`。
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：一次性冻结补齐全部 `connection.*`（`offlineBanner` / `reconnectingBanner` / `reconnectedBanner` / `reconnectNow` / `retry`）与 `alerts.*`（`title` / `navLabel` / `description` / `desktopNotification` / `desktopNotificationHint` / `permissionDeniedHint` / `permissionUnsupportedHint` / `sound` / `soundHint` / `testSound` / `scopeLabel` / `scopeMentions` / `scopeAll` / `notificationTitle`）中英文文案。
  - 单测：`web/tests/services/cacheKeys.test.ts`（补充 `message-alerts` 断言，4 条通过）、`web/tests/services/networkStatus.test.ts`（新增，2 条通过）、`web/tests/services/messageAlerts.test.ts`（新增，5 条通过）、`web/tests/services/documentTitle.test.ts`（新增，2 条通过）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`），未执行 `git commit` / `git push`；未改动 `App.vue`、`RoomPage.vue`、`useRoomEventStream.ts`、`SettingsPage.vue` 及 `UX1` 文件，未新增 npm 依赖。
- 检查和验收：
  - `pnpm --dir web typecheck`（`vue-tsc --build` 通过，0 错误）
  - `pnpm --dir web lint`（`eslint .` 通过，0 警告/错误）
  - `pnpm --dir web format`（`prettier --check .` 通过）
  - `pnpm --dir web test`（`vitest run`：153 个测试文件、1025 条用例全部通过，含 `i18n.test.ts`）
  - `git diff --check`（通过）
- 风险与未完成项：无。待 `@产品` 验收后可并行派发 `UX2-T02`/`UX2-T03`/`UX2-T04`。
