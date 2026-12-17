# Task / 子任务 T04：deeplink-retry-export-room-wiring

最后修改时间: 2026-12-17 15:52:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-chat-reading-and-composer-polish.md`、`docs/plan/20261217-chat-reading-and-composer-polish.md`（`rev1`，频道子任务 `UX1-T04` / `0SJ94Z7R403SS`）
- 交付与验收：
  - 升级 `web/src/domains/room/useRoomDataSync.ts`：支持 `?seq=N` 路由解析、`aroundSeq` 首屏/同频道加载、`router.replace` 剥离 `?seq=`、瞬态 `jumpTargetMessageId` 脉冲、目标消息缺失时优雅回落 `loadLatest()` 与提示；
  - 升级 `web/src/domains/room/useRoomInteractions.ts`：管理 `sendFailure` / `retryFailedSend()` / `dismissSendFailure()`、实现 `copyMessageLink(message)` 与 `exportChannelMarkdown(channel)`（带防重入锁与 Toast 反馈）；
  - 升级 `web/src/domains/room/RoomPage.vue`：完成 `ChannelBar`、`MessageTimeline`、`RoomComposer` 全部属性与事件总装接线；
  - 补齐对应集成单测。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受）。
  - **可写文件范围**：
    - `web/src/domains/room/useRoomDataSync.ts`
    - `web/src/domains/room/useRoomInteractions.ts`
    - `web/src/domains/room/RoomPage.vue`
    - `web/tests/domains/room/messageDeepLinkIntegration.test.ts`（新增）
    - `web/tests/domains/room/useRoomInteractionsPolish.test.ts`（新增）
    - `docs/task/20261217-chat-reading-and-composer-polish/T04-deeplink-retry-export-room-wiring.md`
  - **禁止改动**：`web/src/i18n/*`、`T01`/`T02`/`T03` 文件。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX1-T04`（`0SJ94Z7R403SS`）；预分配 `前端开发-3`（`0SJ8Y234802Z9`），待 `T01` 验收后正式派发。
- 工作区、基线和前置版本：待 `T01` 验收后登记。
- 回报位置与渠道：写入本文件记录后在频道 `0SJ7226KM03SQ` 定向 `@产品` 汇报。
- 接收记录：已于 `2026-12-17 15:59` 由 `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `UX1-D04`）依据频道 `0SJ7226KM03SQ` 消息 `#34` 接收并置频道任务 `UX1-T04`（`0SJ94Z7R403SS`）为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部编码、接线与单元验证，无阻塞；频道任务 `UX1-T04`（`0SJ94Z7R403SS`）保持 `in_progress` 待验收。
- 交付：
  - `web/src/domains/room/useRoomDataSync.ts`：新增瞬态 `jumpTargetMessageId`（2.2s 自动脉冲清除，切频道/卸载/`pauseReads` 清理计时器）与 `triggerJumpHighlight(messageId)`；在 `openRoom` / `openChannel` 解析 `requestedSeq = readSeqQuery(currentRoute.query)`，按 `aroundSeq` 加载上下文并剥离 `?seq=`（保留 `device` 等查询参数），命中时自动切回 `chat`、选中并高亮定位，缺失时弹 `timeline.messageNotFound` 提示并回落 `loadLatest()`；监听同频道内 `currentRoute.query.seq` 变化触发定位与 URL 清理。
  - `web/src/domains/room/useRoomInteractions.ts`：扩展可选 `publication.getLastError`，维护 `sendFailure` 状态并在 `sendMessage` 失败时记录 `FailedSendState`（发送成功或切房间/频道清空），导出 `retryFailedSend()` 与 `dismissSendFailure()`；导出 `copyMessageLink(message)`（按 `remoteContext` 生成常规或 GATE `?device=` 深链并调用 `copyText` + Toast 反馈）；导出 `exportChannelMarkdown(channel)`（带 `exportingChannelId` 防重入锁、空消息提示、成员显示名解析、`formatChannelMarkdownExport` 与 `.md` 下载）。
  - `web/src/domains/room/RoomPage.vue`：完成桌面与移动端 `<ChannelBar @export="interactions.exportChannelMarkdown" />`、`<MessageTimeline :channel-key="requestScope" :jump-target-message-id="dataSync.jumpTargetMessageId.value" @copy-link="interactions.copyMessageLink" />` 及 `<RoomComposer :send-failure="interactions.sendFailure.value" @retry-send="interactions.retryFailedSend" @dismiss-send-failure="interactions.dismissSendFailure" />` 总装接线。
  - 新增单测：`web/tests/domains/room/messageDeepLinkIntegration.test.ts`、`web/tests/domains/room/useRoomInteractionsPolish.test.ts`。
- 版本和证据：基线 `db4ee9bb` + `UX1-T01` 工作区之上修改/新增上述 6 个边界内文件（未改动 `web/src/i18n/*` 及 `T01`/`T02`/`T03` 文件）。
- 检查和验收：
  - `pnpm --dir web exec vitest run tests/domains/room/messageDeepLinkIntegration.test.ts tests/domains/room/useRoomInteractionsPolish.test.ts tests/domains/room/roomRepoFallback.test.ts --reporter=default --silent=false --no-color`：3 文件 8 用例全部通过，无警告；
  - `pnpm --dir web exec eslint src/domains/room/useRoomDataSync.ts src/domains/room/useRoomInteractions.ts src/domains/room/RoomPage.vue tests/domains/room/messageDeepLinkIntegration.test.ts tests/domains/room/useRoomInteractionsPolish.test.ts`：0 errors, 0 warnings；
  - `pnpm --dir web exec prettier --check`（T04 全部 5 个前端/测试文件）与 `git diff --check`：均通过；
  - `pnpm --dir web typecheck`：T04 全部 5 个文件与 `RoomPage.vue` 接线 0 errors（工作区仅存并行 `T02` 文件 `tests/domains/room/MessageTimeline.test.ts(356,27)` 1 处待修复项）。
- 风险与未完成项：无阻塞风险；待三路并行合流后由 `UX1-T05` 统一跑全量前端门禁与构建验收。
