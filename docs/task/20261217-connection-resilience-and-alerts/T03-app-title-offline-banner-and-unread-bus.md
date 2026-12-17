# Task / 子任务 T03：app-title-offline-banner-and-unread-bus

最后修改时间: 2026-12-17 16:25:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-connection-resilience-and-alerts.md`、`docs/plan/20261217-connection-resilience-and-alerts.md`（`rev1`，频道任务 `UX2-T03` / `0SJ9ABT8801FZ`）
- 直接前置：`T01`（已审查接受）。
- 可写文件范围：
  - `web/src/App.vue`
  - `web/tests/AppDocumentTitleAndOffline.test.ts`（新增）
  - `docs/task/20261217-connection-resilience-and-alerts/T03-app-title-offline-banner-and-unread-bus.md`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX2-T03`（`0SJ9ABT8801FZ`），分配编号 `UX2-D03`，执行者 `前端开发-2`（`0SJ8Y02QW0121`）；依据频道 `0SJ7226KM03SQ` 消息 `#44` 正式派发。
- 接收记录：2026-12-17 16:21 `前端开发-2`（`0SJ8Y02QW0121`）在工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`）接收任务并将任务 `UX2-T03`（`0SJ9ABT8801FZ`）状态置为 `in_progress`，基于已就绪的 `UX2-T01` 模块与文案开展并行实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 `UX2-T03` 范围代码与单测交付，任务 `UX2-T03`（`0SJ9ABT8801FZ`）保持 `in_progress` 待 `@产品` 审查验收。无阻塞。
- 交付：
  - `web/src/App.vue`：
    - 接入 `useDocumentTitle(...)`：二级页（`isSecondaryHeader.value`）传 `pageTitle: secondaryHeaderTitle.value`；工作台路由按 `currentRoute.params.roomId`、经 `channelsStore.channel(room.id, channelId)` 匹配的当前 `channelId` 所属项目或 `roomsStore.preferredRoomId()` 解析 `roomName`；`hasUnread` 绑定 `activity.unread.size > 0`；
    - 监听 `() => activity.unread`（`immediate: true`），聚合 `unreadRoomCount = unread.size` 与 `unreadChannelCount` 并调用 `publishUnreadSummary({ hasUnread: unreadChannelCount > 0, unreadRoomCount, unreadChannelCount })`；
    - 接入 `useNetworkStatus()`：在 `!showRoomNavigation.value || isSecondaryHeader.value` 且 `!network.isOnline.value` 或 `network.reconnectedRecently.value` 时，在 `app-header` 下方渲染 `.app-network-banner`（`role="status"`、`aria-live="polite"`，离线展示 `wifi-off` + `connection.offlineBanner`，恢复展示 `check` + `connection.reconnectedBanner`），避免与工作区 `RoomConnectionBanner` 双重重复；
    - 注册 `onNetworkReconnect(() => activity.wake({ minIntervalMs: 0 }))` 并在 `onBeforeUnmount` 注销，确保联网恢复立即触发跨频道未读摘要唤醒。
  - `web/tests/AppDocumentTitleAndOffline.test.ts`（新增）：覆盖动态 `document.title`（项目路由、频道反查项目、偏好项目兜底、二级页与未读 `(•) ` 前缀切换）、`publishUnreadSummary` 多房间多频道聚合广播、`onNetworkReconnect` 触发 `wake({ minIntervalMs: 0 })` 及卸载注销、以及工作台隐藏 / 非工作区（设置页）离线与重连横幅渲染与 2.5s 自动收起。
- 版本和证据：
  - 工作区基线：`develop`（`UX2-T01` 就绪工作区 + 并行实施），严格限定于 `UX2-T03` 可写文件边界，未改动 `i18n/`、`AppIcon.vue`、`RoomPage.vue`、`SettingsPage.vue`、`help/content/` 或 `T01`/`T02`/`T04` 文件。
- 检查和验收：
  - `pnpm --dir web exec vitest run tests/AppDocumentTitleAndOffline.test.ts tests/services/documentTitle.test.ts tests/services/networkStatus.test.ts tests/services/messageAlerts.test.ts`：**4 files / 12 tests 全部通过**；
  - `pnpm --dir web exec eslint src/App.vue tests/AppDocumentTitleAndOffline.test.ts`：**0 errors, 0 warnings**；
  - `pnpm --dir web exec prettier --check src/App.vue tests/AppDocumentTitleAndOffline.test.ts`：**通过**；
  - `pnpm --dir web typecheck`：**通过（exit code 0）**；
  - `git diff --check`：**通过（exit code 0）**。
- 风险与未完成项：并行期间未执行全仓 `format:write` 及 `git commit`；与 `UX2-T02`/`UX2-T04` 联调及全量门禁复跑留待 `UX2-T05` 集成验收阶段完成。
