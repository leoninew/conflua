# Task / 子任务 T03：composer-retry-esc-draft-badges-export-menu

最后修改时间: 2026-12-17 16:05:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-chat-reading-and-composer-polish.md`、`docs/plan/20261217-chat-reading-and-composer-polish.md`（`rev1`，频道子任务 `UX1-T03` / `0SJ94Z5CW01J3`）
- 交付与验收：
  - 升级 `web/src/domains/room/messagePublication.ts`（向后兼容 `send`，补充失败错误描述符返回供重试条展示，非 4xx 保留幂等 `publicationId`）；
  - 升级 `web/src/domains/room/RoomComposer.vue` & `room-composer.css`（`Esc` 在补全关闭后取消引用回复；渲染 `sendFailure` 紧凑错误横幅并支持 `retrySend` / `dismissSendFailure`）；
  - 升级 `web/src/domains/channel/ChannelBar.vue`（非当前频道未发草稿轻标；默认/自定义/归档频道 `...` 菜单增加「导出 Markdown」emit `export`）；
  - 升级 `web/src/domains/room/RoomSwitcher.vue` & `RoomOverviewItem.vue`（非当前项目未发草稿轻标）；
  - 补齐/更新对应单测。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受）。
  - **可写文件范围**：
    - `web/src/domains/room/messagePublication.ts`
    - `web/src/domains/room/RoomComposer.vue`
    - `web/src/domains/room/room-composer.css`
    - `web/src/domains/channel/ChannelBar.vue`
    - `web/src/domains/room/RoomSwitcher.vue`
    - `web/src/domains/room/RoomOverviewItem.vue`
    - `web/tests/domains/room/messagePublication.test.ts`
    - `web/tests/domains/channel/ChannelBar.test.ts`
    - `web/tests/domains/room/RoomComposerPolish.test.ts`（新增）
    - `docs/task/20261217-chat-reading-and-composer-polish/T03-composer-retry-esc-draft-badges-export-menu.md`
  - **禁止改动**：`web/src/i18n/*`、`T01`/`T02`/`T04` 文件。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX1-T03`（`0SJ94Z5CW01J3`）；预分配 `前端开发-2`（`0SJ8Y02QW0121`），待 `T01` 验收后正式派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `db4ee9bb` + 已审查接受的 `UX1-T01` 未提交工作区交付）。
- 回报位置与渠道：写入本文件记录后在频道 `0SJ7226KM03SQ` 定向 `@产品` 汇报。
- 接收记录：2026-12-17 15:59 `前端开发-2`（`0SJ8Y02QW0121`）依据频道 `0SJ7226KM03SQ` 消息 `#33`（分配编号 `UX1-D03`，频道任务 `UX1-T03` / `0SJ94Z5CW01J3`）在工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`）接收任务并将任务置为 `in_progress`，基于已就绪的 `UX1-T01` 模块与 i18n 文案开展并行实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 `UX1-T03` 范围代码与单测交付，任务 `UX1-T03`（`0SJ94Z5CW01J3`）保持 `in_progress` 待 `@产品` 审查验收。
- 交付：
  - `web/src/domains/room/messagePublication.ts`：保持原有 `send(roomId, channelId, draft, snapshot)` 幂等发送与 4xx/非 4xx 缓存语义完全兼容；新增 `getLastError(): MessageDescriptor | null`（每次 `send()` 开始重置为 `null`，捕获异常时记录 `describeApiError(caught, "errors.publish")`）。
  - `web/src/domains/room/RoomComposer.vue` & `web/src/domains/room/room-composer.css`：
    - 新增可选 prop `sendFailure?: FailedSendState | null` 与 emits `retrySend`、`dismissSendFailure`；
    - `onKeydown` 在 `autocompletePopup.value?.handleKeydown(event)` 之后支持无修饰 `Escape` 取消引用（`emit("cancelReply")`，补全弹层打开时优先关闭补全）；取消引用 `×` 按钮补充 `:title="t('composer.cancelReplyHint')"`；
    - 在引用条下方渲染紧凑的 `.composer-send-failure`（`role="alert"`），展示本地化错误文案（含 `requestId` 与 `composer.sendFailed` fallback）+「重试」按钮（`:disabled="sending"`）+ 忽略 `×` 按钮；用户输入/修改正文（`updateContent`）时自动触发 `emit("dismissSendFailure")`。
  - `web/src/domains/channel/ChannelBar.vue`：新增 emit `export: [channel: Channel]`；非当前激活且非归档频道存在 `hasChannelDraft(roomId, channelId)` 时展示 12px 弱化 `edit` 草稿图标（`.channel-draft-badge`，`:title="t('channel.hasDraft')"`）；在 `default`、`custom`、`archived` 三类频道 `...` 菜单均增加「导出 Markdown」（`<AppIcon name="download" />{{ t("channel.exportMarkdown") }}`）。
  - `web/src/domains/room/RoomSwitcher.vue` & `web/src/domains/room/RoomOverviewItem.vue`：非当前激活项目且 `hasRoomDraft(room.id)` 为真时分别展示 12px 弱化 `edit` 草稿图标（`.project-tab-draft-badge` / `.project-overview-draft-badge`，`:title="t('navigation.hasDraft')"`）。
  - 单测：`web/tests/domains/room/messagePublication.test.ts`、`web/tests/domains/channel/ChannelBar.test.ts`、`web/tests/domains/room/RoomComposerPolish.test.ts`（新增）。
- 版本和证据：
  - 工作区基线：`develop`（基线 `db4ee9bb` + `UX1-T01` + 并行工作区），改动严格限定于 `UX1-T03` 可写文件边界内，未改动 `web/src/i18n/*` 及 `T01`/`T02`/`T04` 文件。
- 检查和验收：
  - `pnpm --dir web exec vitest run tests/domains/room/messagePublication.test.ts tests/domains/channel/ChannelBar.test.ts tests/domains/room/RoomComposerPolish.test.ts tests/domains/room/RoomOverviewDialog.test.ts tests/domains/room/roomWorkbenchShortcuts.test.ts`：**5 files / 21 tests 全部通过**；
  - `pnpm --dir web exec eslint`（针对本任务 8 个 JS/TS/Vue 文件）：**0 errors, 0 warnings**；
  - `pnpm --dir web exec prettier --check`（针对本任务全部 9 个代码与测试文件）：**通过**；
  - `pnpm --dir web typecheck`：**本任务（`UX1-T03`）全部文件 0 error**（全仓命令因并行的 `UX1-T02`/`UX1-T04` 在 `useRoomDataSync.ts`、`MessageTimeline.test.ts`、`messageDeepLinkIntegration.test.ts`、`useRoomInteractionsPolish.test.ts` 尚有未完成类型报错而退出码 1）；
  - `git diff --check`：**通过（exit code 0）**。
- 风险与未完成项：并行期间未运行全仓 `format:write` 及 `git commit`；`UX1-T03` 与 `UX1-T04` 联调及全仓门禁复跑留待 `UX1-T05` 集成验收阶段完成。
