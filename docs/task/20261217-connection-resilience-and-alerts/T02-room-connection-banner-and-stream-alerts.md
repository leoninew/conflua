# Task / 子任务 T02：room-connection-banner-and-stream-alerts

最后修改时间: 2026-12-17 16:25:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-connection-resilience-and-alerts.md`、`docs/plan/20261217-connection-resilience-and-alerts.md`（`rev1`，频道任务 `UX2-T02` / `0SJ9ABRNC00W7`）
- 直接前置：`T01`（已审查接受）。
- 可写文件范围：
  - `web/src/domains/room/RoomConnectionBanner.vue`（新增）
  - `web/src/domains/room/useRoomEventStream.ts`
  - `web/src/domains/room/useRoomDataSync.ts`
  - `web/src/domains/room/RoomPage.vue`
  - `web/tests/domains/room/RoomConnectionBanner.test.ts`（新增）
  - `web/tests/domains/room/useRoomEventStream.test.ts`
  - `docs/task/20261217-connection-resilience-and-alerts/T02-room-connection-banner-and-stream-alerts.md`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX2-T02`（`0SJ9ABRNC00W7`）；分配编号 `UX2-D02`；执行者 `前端开发-1`（`0SJ8TW59003CJ`）；授权依据：频道消息 `#43`。
- 接收记录：`2026-12-17 16:20:44` `前端开发-1`（`0SJ8TW59003CJ`）已接收并行任务 `UX2-T02`（`0SJ9ABRNC00W7`，分配编号 `UX2-D02`），已将频道任务 `UX2-T02` 置为 `in_progress` 并完成实施与验证。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部编码、样式与单测，无阻塞；频道任务 `UX2-T02`（`0SJ9ABRNC00W7`）保持 `in_progress` 待 `@产品` 审查验收。
- 交付：
  - `web/src/domains/room/RoomConnectionBanner.vue`（新增）：接收 `offline`、`reconnecting`、`reconnected`、`busy?` 并 emit `reconnect`；按 `offline > reconnecting > reconnected` 优先级渲染（全假不占位），`role="status"`、`aria-live="polite"`、克制单行样式。
  - `web/src/domains/room/useRoomEventStream.ts`：向 `subscribeRoomEvents` 传入真实 `status` 回调；维护 `syncState` 与 `showReconnectBanner`（`reconnecting` 1500ms 防抖，收到 `connected` / `stop()` / 新 `start()` 立即清除）；当新消息 `newest.seq > previousSeq` 到达时筛选非人类 Agent 消息，判定是否命中人类 `recipientIds`/`mentionedMemberIds`（`mentionsUser`），以 `normalizeSearchPreviewText` 截取 `<=120` 字预览调用 `notifyIncomingAgentMessage`（传入 `isAppVisible`、`isViewingChannel`、`formatTitle` 与 `onNavigate`）。
  - `web/src/domains/room/useRoomDataSync.ts`：传入 `getChannelName`、`formatAlertTitle`、`onAlertNavigate`（跳转 `/channel/:channelId?seq=N`），导出 `syncState`、`showReconnectBanner` 与 `reconnectNow()`（`eventStream.stop()` + `loadRoom()`），并订阅 `onNetworkReconnect` 在工作区活跃且房间/频道有效时自动 `reconnectNow()`（`onBeforeUnmount` 取消订阅）。
  - `web/src/domains/room/RoomPage.vue`：在 `MessageTimeline` 上方挂载 `<RoomConnectionBanner :offline="!network.isOnline.value" :reconnecting="dataSync.showReconnectBanner.value && !isArchivedChannel" :reconnected="network.reconnectedRecently.value" :busy="dataSync.loading.value" @reconnect="dataSync.reconnectNow" />`（归档频道兼容不展示 WS 重连条）。
  - 单测：`web/tests/domains/room/RoomConnectionBanner.test.ts`（新增，2 条用例）、`web/tests/domains/room/useRoomEventStream.test.ts`（保留既有 1 条删除用例并新增 2 条覆盖 1500ms 防抖与到达提醒）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`），未执行 `git commit`；未运行全仓 `format:write`；严格限于 `T02` 可写边界。
- 检查和验收：
  - `pnpm --dir web exec prettier --write`（仅 `T02` 6 个文件）：通过
  - `pnpm --dir web exec vitest run tests/domains/room/RoomConnectionBanner.test.ts tests/domains/room/useRoomEventStream.test.ts tests/domains/room/messageDeepLinkIntegration.test.ts`：**3 个测试文件、8 条用例全部通过**
  - `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 错误）**
  - `pnpm --dir web exec eslint src/domains/room/RoomConnectionBanner.vue src/domains/room/useRoomEventStream.ts src/domains/room/useRoomDataSync.ts src/domains/room/RoomPage.vue tests/domains/room/RoomConnectionBanner.test.ts tests/domains/room/useRoomEventStream.test.ts`：**通过（0 警告/错误）**
  - `pnpm --dir web exec prettier --check`（`T02` 6 个文件）：**通过**
  - `git diff --check`：**通过**
- 风险与未完成项：无。待 `UX2-T03`/`UX2-T04` 并行收口后由 `Lead` 跑全量回归验收。
