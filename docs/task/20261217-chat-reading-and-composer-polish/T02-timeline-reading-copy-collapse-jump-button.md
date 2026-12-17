# Task / 子任务 T02：timeline-reading-copy-collapse-jump-button

最后修改时间: 2026-12-17 16:08:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-chat-reading-and-composer-polish.md`、`docs/plan/20261217-chat-reading-and-composer-polish.md`（`rev1`，频道子任务 `UX1-T02` / `0SJ94YZDM00ZN`）
- 交付与验收：
  - 升级 `web/src/domains/room/useTimelineStickyBottom.ts` 暴露响应式 `pinned` 与 `distanceFromBottom`；
  - 升级 `web/src/domains/room/MessageTimeline.vue` 实现代码块一键复制委托、超长消息折叠/展开、右下角「回到底部 / 新消息提醒」悬浮胶囊、消息操作栏复制定位链接钮（emit `copyLink`）与 `jumpTargetMessageId` 瞬态脉冲高亮；
  - 更新 `web/src/domains/room/room-conversation.css` 完成代码块亮/暗语法高亮配色、折叠渐变遮罩、悬浮回底胶囊与深链脉冲样式；
  - 补齐/更新对应单测。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受）。
  - **可写文件范围**：
    - `web/src/domains/room/useTimelineStickyBottom.ts`
    - `web/src/domains/room/MessageTimeline.vue`
    - `web/src/domains/room/room-conversation.css`
    - `web/tests/domains/room/MessageTimeline.test.ts`
    - `web/tests/domains/room/useTimelineStickyBottom.test.ts`（新增）
    - `docs/task/20261217-chat-reading-and-composer-polish/T02-timeline-reading-copy-collapse-jump-button.md`
  - **禁止改动**：`web/src/i18n/*`、`T01`/`T03`/`T04` 文件。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX1-T02`（`0SJ94YZDM00ZN`）；预分配 `前端开发-1`（`0SJ8TW59003CJ`），待 `T01` 验收后正式派发。
- 工作区、基线和前置版本：待 `T01` 验收后登记。
- 回报位置与渠道：写入本文件记录后在频道 `0SJ7226KM03SQ` 定向 `@产品` 汇报。
- 接收记录：`2026-12-17 16:01:00` `前端开发-1`（`0SJ8TW59003CJ`）已接收任务 `UX1-T02`（`0SJ94YZDM00ZN`，分配编号 `UX1-D02`），核对 `UX1-T01` 已就绪，已将频道任务 `UX1-T02` 更新为 `in_progress` 并开始并行实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部编码、样式与单测，无阻塞；频道任务 `UX1-T02`（`0SJ94YZDM00ZN`）保持 `in_progress` 待 `@产品` 审查验收。
- 交付：
  - `web/src/domains/room/useTimelineStickyBottom.ts`：保留 `isPinned()` 兼容接口，新增响应式 `pinned: Ref<boolean>`、`distanceFromBottom: Ref<number>`、辅助函数 `computeDistanceFromBottom` 与 `isScrolledAway(threshold = 120): boolean`；
  - `web/src/domains/room/MessageTimeline.vue`：新增可选 Props `channelKey?: string`、`jumpTargetMessageId?: string` 与 Emit `copyLink: [message: RoomMessage]`；向 `renderMessage` 传入 `copyCodeLabel`/`copyCodeAriaLabel`；在 `onMessageContentClick` 优先委托处理 `button[data-code-copy]`（阻止冒泡、复制纯文本、1.8s `已复制` 状态并卸载清理 timer、弹 `notice.copied`/`notice.copyFailed`）；基于 `isMessageCollapsible`/`countMessageLines` 实现超长消息折叠/展开（搜索及跳转目标自动展开，切换 `channelKey` 清空展开集合）；外包 `.message-timeline-shell` 并在离开底部 `> 120px` 或 `hasNewer` 时展示 `.timeline-scroll-bottom-btn` 悬浮胶囊与未读新增计数 `unreadCount`；操作栏新增 `link` 图标钮触发 `copyLink`；`<article>` 增加 `is-jump-target` 类；
  - `web/src/domains/room/room-conversation.css`：补充 `.message-timeline-shell`、`.message-code-block`/`.message-code-header`/`.message-code-lang`/`.message-code-copy`、`:root` 与 `.dark` 语义 `.code-tok-*` 配色、`.message-content-shell.is-collapsed` 渐变遮罩与 `.message-collapse-toggle`、`.timeline-scroll-bottom-btn`（含 `.has-new` 与 `.timeline-scroll-bottom-dot`）及 `.message.is-jump-target` 脉冲强调（兼容 `prefers-reduced-motion`）；
  - `web/tests/domains/room/useTimelineStickyBottom.test.ts`（新增）：4 条用例覆盖响应式 `pinned`/`distanceFromBottom`/`isScrolledAway`、高度缩窄贴底与 `observe`/`disconnect`；
  - `web/tests/domains/room/MessageTimeline.test.ts`（扩展）：保留 4 条既有语音朗读测试并新增 3 条覆盖代码块复制委托与 1.8s 状态重置及卸载清 timer、长消息折叠/搜索/跳转目标/切换 `channelKey` 重置、复制链接 `copyLink`、回到底部悬浮胶囊与 `unreadCount` 的用例。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`），未执行 `git commit`；未改动 `web/src/i18n/*` 及 `T01`/`T03`/`T04` 范围文件。
- 检查和验收：
  - `pnpm --dir web exec prettier --write src/domains/room/useTimelineStickyBottom.ts src/domains/room/MessageTimeline.vue src/domains/room/room-conversation.css tests/domains/room/MessageTimeline.test.ts tests/domains/room/useTimelineStickyBottom.test.ts`（通过）
  - `pnpm --dir web exec vitest run tests/domains/room/MessageTimeline.test.ts tests/domains/room/useTimelineStickyBottom.test.ts`（通过：2 个测试文件，11 条用例全部通过）
  - `pnpm --dir web typecheck`（`vue-tsc --build` 通过，0 错误）
  - `pnpm --dir web exec eslint src/domains/room/useTimelineStickyBottom.ts src/domains/room/MessageTimeline.vue tests/domains/room/MessageTimeline.test.ts tests/domains/room/useTimelineStickyBottom.test.ts`（通过，0 警告/错误）
  - `pnpm --dir web exec prettier --check src/domains/room/useTimelineStickyBottom.ts src/domains/room/MessageTimeline.vue src/domains/room/room-conversation.css tests/domains/room/MessageTimeline.test.ts tests/domains/room/useTimelineStickyBottom.test.ts`（通过）
  - `git diff --check`（通过）
- 风险与未完成项：无。待 `UX1-T04` 集成完成后联合跑全量测试与构建验证。
