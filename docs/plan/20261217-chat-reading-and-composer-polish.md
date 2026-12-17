# Plan / 计划：chat-reading-and-composer-polish

最后修改时间: 2026-12-17 16:12:00

## Review status / 审查状态

Accepted

## Summary / 方案摘要

- **定位**：三端易用性改进第一波 SpecFlow #1（纯前端 `web/` + `help/content/`），围绕聊天阅读体验、深链/导出、输入容错与草稿感知交付 8 项高感知打磨。
- **架构策略**：
  1. `T01` 先行冻结全部纯逻辑模块、响应式草稿感知存储、共享状态类型与中英文 i18n 文案；
  2. `T02`（时间线域）、`T03`（输入框/列表域）、`T04`（页面数据同步与交互编排域）严格按零文件重叠并行推进；
  3. `T05` 主责基于真实 Diff 审查联调、复跑全量门禁与生产构建、同步中英文帮助文档并落盘验证报告。

## Interface and file plan / 接口与文件规划

### 1. 冻结核心模块与共享契约（`T01`）

- **`web/src/domains/room/codeHighlight.ts`（新增）**：
  - `normalizeCodeLanguage(raw: string): string`：规范常见别名（如 `ts`/`typescript`、`js`/`javascript`、`py`/`python`、`sh`/`bash`/`zsh`/`shell`/`powershell`/`ps1`、`yml`/`yaml`、`md`/`markdown`、`cpp`/`c++` 等），原样保留合理短语言标识供展示；
  - `highlightCodeHtml(code: string, lang: string, options: { highlightKeyword?: string; escapeHtml: (s: string) => string }): string`：零依赖词法高亮器，支持注释、字符串、数字、关键字/类型、属性/键名、Shell 标志与 `diff`（`+`/`-`/`@@`）行染色；每个明文 token 先经 `highlightEscapedText(token.text, highlightKeyword, escapeHtml)` 再包裹 `<span class="code-tok-${kind}">`，保证与搜索高亮完全正交且零 XSS。
- **`web/src/domains/room/messageMarkdown.ts`（更新）**：
  - `renderMessage` 的 `options` 新增可选 `copyCodeLabel?: string`（默认 `"Copy"`）与 `copyCodeAriaLabel?: string`；
  - `fence` 规则输出带头部的语义容器：
    ```html
    <div class="message-code-block" data-code-lang="ts">
      <div class="message-code-header">
        <span class="message-code-lang">ts</span>
        <button type="button" class="message-code-copy" data-code-copy="true" aria-label="...">...</button>
      </div>
      <pre><code class="language-ts">...</code></pre>
    </div>
    ```
  - 当 `langName` 为空时，头部仍保留右侧复制按钮、左侧 `.message-code-lang` 为空串；缩进 `code_block` 也包裹同类可复制容器（无语言标签）。
- **`web/src/domains/room/messageCollapse.ts`（新增）**：
  - 常量：`MESSAGE_COLLAPSE_LINE_THRESHOLD = 22`、`MESSAGE_COLLAPSE_CHAR_THRESHOLD = 1600`；
  - `countMessageLines(content: string): number`；
  - `isMessageCollapsible(content: string, options?: { highlightKeyword?: string; forceExpanded?: boolean }): boolean`：当 `highlightKeyword` 非空或 `forceExpanded` 为真时返回 `false`；否则在 `lines >= 22 || content.length >= 1600` 时返回 `true`。
- **`web/src/domains/room/messageDeepLink.ts`（新增）**：
  - `readSeqQuery(query: LocationQuery): number | undefined`：解析正整数 `seq`；
  - `stripSeqQuery(query: LocationQuery): LocationQueryRaw`：剔除 `seq` 键，保留其余 query（如 `device`）；
  - `buildMessageDeepLink(options: { channelId: string; seq: number; origin?: string; baseUrl?: string; serverDeviceId?: string; isRemoteGate?: boolean }): string`：拼接 `/channel/${encodeURIComponent(channelId)}?seq=${seq}`（GATE 远程访问附带 `device=${encodeURIComponent(serverDeviceId)}`），存在 `origin` 时返回完整 URL。
- **`web/src/domains/room/channelExport.ts`（新增）**：
  - `EXPORT_MAX_PAGES = 50`、`EXPORT_PAGE_LIMIT = 100`；
  - `fetchAllChannelMessages(roomId, channelId, options?: { signal?: AbortSignal; fetcher?: typeof fetchRoomMessages; maxPages?: number; pageLimit?: number }): Promise<{ messages: RoomMessage[]; truncated: boolean }>`：向前翻页拉取并按 `seq` 升序去重排列；
  - `formatChannelMarkdownExport(options: { roomName: string; channelName: string; exportedAt?: Date; messages: readonly RoomMessage[]; members: readonly Member[]; truncated?: boolean; resolveMemberName?: (memberId: string) => string }): string`：生成规范 Markdown（头信息 + 截断注记 + 按条 `## #seq · 作者 (@接收者) · 时间` + 引用摘要 + 正文）；
  - `buildChannelExportFilename(roomName: string, channelName: string, date?: Date): string`（清洗非法文件名字符，形如 `conflua-default-20261217.md`）；
  - `downloadMarkdownFile(filename: string, content: string): boolean`：触发 UTF-8 `.md` Blob 下载并安全释放 ObjectURL。
- **`web/src/domains/room/messageSendState.ts`（新增）**：
  - 冻结共享类型，供 `T03` 与 `T04` 零歧义对齐：
    ```ts
    export interface FailedSendState {
      scope: string;
      draft: MessageDraft;
      snapshot: string;
      error: MessageDescriptor;
    }
    ```
- **`web/src/stores/messageDrafts.ts`（更新）**：
  - 保留原有 `createMessageDraftStorage(storage)` API 完全向后兼容；
  - 新增纯函数 `hasUnsentDraftContent(draft: ComposerDraft | undefined): boolean`（仅当 `draft.content.trim().length > 0 || Boolean(draft.replyToMessageId)` 为真）；
  - 新增响应式草稿索引（`draftScopes = ref<Set<string>>(new Set())`）：
    - `syncDraftPresenceFromStorage(storage?)`：扫描 `storage` 中符合当前 `deviceCachePrefix()` 的 `:room:<roomId>:channel:<channelId>:draft` 键并校验 `hasUnsentDraftContent`；
    - `createMessageDraftStorage` 的 `save`/`remove` 自动同步更新响应式集合；
    - 导出 `hasChannelDraft(roomId: string, channelId: string): boolean`、`hasRoomDraft(roomId: string): boolean`、`resetDraftPresenceForTest()`，并自动监听当前 `deviceCachePrefix()` 变化重扫。
- **一次性冻结中英文 i18n 文案（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：
  - `timeline.copyCode` / `timeline.codeCopied` / `timeline.copyCodeAria`
  - `timeline.expandMessage`（含 `{lines}`）/ `timeline.collapseMessage`
  - `timeline.scrollToBottom` / `timeline.scrollToBottomNew` / `timeline.scrollToBottomNewCount`（含 `{count}`）
  - `timeline.copyLink` / `timeline.copyLinkMessage`（含 `{seq}`）/ `timeline.messageNotFound`（含 `{seq}`）
  - `notice.linkCopied` / `notice.exportStarted` / `notice.exported` / `notice.exportEmpty` / `notice.exportFailed`
  - `channel.exportMarkdown` / `channel.hasDraft`
  - `navigation.hasDraft`
  - `composer.cancelReplyHint` / `composer.sendFailed` / `composer.retrySend` / `composer.dismissSendFailure`

### 2. 主时间线阅读增强（`T02`）

- **`web/src/domains/room/useTimelineStickyBottom.ts`**：
  - 将 `pinned` 与 `distanceFromBottom` 升级为响应式 `ref`（保持原 `isPinned()` 返回布尔值兼容旧调用）；导出 `pinned`、`distanceFromBottom`、`isScrolledAway(threshold = 120)`。
- **`web/src/domains/room/MessageTimeline.vue`**：
  - Props 新增可选：`channelKey?: string`（切换频道时重置展开集与未读计数）、`jumpTargetMessageId?: string`（触发瞬态脉冲高亮 `.is-jump-target` 且强制展开目标消息）；
  - Emits 新增：`copyLink: [message: RoomMessage]`；
  - 外层新增 `<div class="message-timeline-shell">` 承载滚动容器与右下角悬浮胶囊 `.timeline-scroll-bottom-btn`（当 `!sticky.pinned.value && sticky.distanceFromBottom.value > 120` 或 `props.hasNewer` 时出现；记录离开底部后新到达的消息数 `unreadCount`，点击时若 `props.hasNewer` 则 `$emit('latest')`，否则平滑/直接 `scrollToEnd()` 并清零；回底自动清零）；
  - 代码块一键复制：在 `onMessageContentClick` 优先拦截 `button[data-code-copy]`，`event.stopPropagation()`，提取同容器 `pre code` 的 `textContent`，调用 `copyText` 并短暂切换按钮 `data-copied="true"` 与「已复制」文案（1.8s 恢复，组件卸载清理 timer）+ Toast；
  - 超长消息折叠：基于 `isMessageCollapsible` 决定是否渲染 `.message-content-shell.is-collapsed` 及底部展开/收起按钮；当消息为 `jumpTargetMessageId` 或 `highlightKeyword` 非空时自动展开；
  - 消息操作栏 `.message-actions` 在复制钮旁新增「复制链接」轻按钮（`AppIcon name="link"`，点击 `$emit('copyLink', message)`）。
- **`web/src/domains/room/room-conversation.css`**：
  - 代码块容器 `.message-code-block`、紧凑顶部栏 `.message-code-header`、语言标签与复制钮、亮/暗主题 `.code-tok-*` 语法配色（兼容 `.dark`）；
  - 超长消息 `.message-content-shell.is-collapsed` 渐变遮罩与展开/收起轻按钮；
  - 悬浮「回到底部 / N 条新消息」胶囊 `.timeline-scroll-bottom-btn`（对齐 `MemberTerminalDrawer` 风格）及 `.message.is-jump-target` 瞬态强调动画（尊重 `prefers-reduced-motion`）。

### 3. 输入体验、草稿轻标与导出菜单（`T03`）

- **`web/src/domains/room/messagePublication.ts`**：
  - 保持现有 `send(roomId, channelId, draft, snapshot): Promise<RoomMessage | undefined>` 签名向后兼容；
  - 新增 `getLastError(): MessageDescriptor | null`（或同时暴露 `sendWithResult` 返回 `{ message?: RoomMessage; error?: MessageDescriptor }`），发送失败时返回具体 `describeApiError(caught, "errors.publish")` 供 `RoomComposer` 展示，且非 4xx 失败保留 `publicationId` 供幂等重试。
- **`web/src/domains/room/RoomComposer.vue` & `room-composer.css`**：
  - Props 新增可选：`sendFailure?: FailedSendState | null`；
  - Emits 新增：`retrySend: []`、`dismissSendFailure: []`；
  - `onKeydown` 中在 `autocompletePopup.value?.handleKeydown(event)` 之后增加无修饰 `Escape` 判断：存在 `props.replyTo` 时 `event.preventDefault()` 并 `emit("cancelReply")`；取消引用按钮 `:title="t('composer.cancelReplyHint')"`；
  - 在 `.composer-fields` 顶部（引用条下方、编辑区上方）渲染紧凑克制的发送失败提示条 `.composer-send-failure`（`role="alert"`）：展示错误文案 + 「重试」按钮（`disabled` 当 `sending`）+ 关闭 `×` 按钮；编辑内容变动时自动触发 `emit("dismissSendFailure")`。
- **`web/src/domains/channel/ChannelBar.vue`**：
  - Emits 新增：`export: [channel: Channel]`；
  - 仅在 `item.value.kind !== 'archived' && item.value.channel.id !== channelId && hasChannelDraft(roomId, item.value.channel.id)` 时展示极轻量的未发草稿标识（12px 弱化 `edit` 图标 + `title="有未发送草稿"`，与未读小黄点视觉区分）；
  - 在 `default`、`custom`、`archived` 三类频道的 `...` 菜单均增加「导出 Markdown」（`AppIcon name="download"`，`@select="$emit('export', item.value.channel)"`）。
- **`web/src/domains/room/RoomSwitcher.vue` & `RoomOverviewItem.vue`**：
  - 非当前激活项目且 `hasRoomDraft(room.id)` 时，在项目标签和总览项展示克制的弱化 `edit` 图标（`title="有未发送草稿"`）。

### 4. 深链路由、重试与导出编排（`T04`）

- **`web/src/domains/room/useRoomDataSync.ts`**：
  - 新增 `jumpTargetMessageId = ref<string>()` 及安全瞬态清除计时器（约 2.2s，卸载清理）；
  - 在 `openRoom` / `openChannel` 读入 `requestedSeq = readSeqQuery(currentRoute.query)`：
    - 存在合法 `requestedSeq` 时，首屏 `loadRoom({ aroundSeq: requestedSeq, initial: true, preservePosition: false })` 并 `router.replace` 剥离 `?seq=`（保留 `device` 等其他参数）；
    - 加载后匹配 `seq === requestedSeq` 的消息：选中、标记 `jumpTargetMessageId` 并调用 `timeline.value?.scrollToMessage(found.id)`；若未找到则弹提示 `timeline.messageNotFound` 并优雅回落 `loadLatest()`；
  - 监听同一频道内 `() => currentRoute.query.seq` 变更，复用 `aroundSeq` 跳转并剥离 `?seq=`。
- **`web/src/domains/room/useRoomInteractions.ts`**：
  - 维护 `sendFailure = ref<FailedSendState | null>(null)`：
    - `sendMessage` 失败时记录 `sendFailure`（使用 `publication` 提供的真实 `error`），成功或切频道/切项目时清空；
    - 新增 `retryFailedSend()`（若存在 `sendFailure` 且未发送中，直接以原 `draft` 重新发起幂等发送）与 `dismissSendFailure()`；
  - 新增 `copyMessageLink(message: RoomMessage)`：调用 `buildMessageDeepLink`（自动识别 `remoteContext` GATE `serverDeviceId`）并 `copyText`，成功弹 `notice.linkCopied`；
  - 新增 `exportChannelMarkdown(channel: Channel)`（带 `exportingChannelId` 防重入锁）：调用 `fetchAllChannelMessages` → 若空消息弹 `notice.exportEmpty` → `formatChannelMarkdownExport` → `downloadMarkdownFile` → 弹 `notice.exported`（异常弹 `notice.exportFailed`）。
- **`web/src/domains/room/RoomPage.vue`**：
  - `ChannelBar` 绑定 `@export="interactions.exportChannelMarkdown"`；
  - `MessageTimeline` 绑定 `:channel-key="requestScope"`、`:jump-target-message-id="dataSync.jumpTargetMessageId.value"`、`@copy-link="interactions.copyMessageLink"`；
  - `RoomComposer` 绑定 `:send-failure="interactions.sendFailure.value"`、`@retry-send="interactions.retryFailedSend"`、`@dismiss-send-failure="interactions.dismissSendFailure"`。

## Implementation steps / 实施步骤

1. **阶段 1（`T01` 基础冻结）**：落地纯逻辑、草稿感知、共享类型与中英文 i18n，审查通过后进入三路并行。
2. **阶段 2（`T02` / `T03` / `T04` 三路零冲突并行）**：同时推进时间线域、输入框/列表域与页面编排域。
3. **阶段 3（`T05` 集成验收与文档收口）**：主责完成真 Diff 联调、全量质量门禁/生产构建、中英文帮助文档同步与验证报告留痕。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev1`；权威协调根 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `db4ee9bb`）；主责 `产品`（`0SJ8J0KB003A2`）
- 阶段授权：频道 `0SJ7226KM03SQ` 消息 `#26` 授权「接受拆分，提交当前变更，然后逐个任务推进」（已提交 PC 快捷键为 `db4ee9bb`，正式启动 SpecFlow #1 实施与验收）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01（频道 `UX1-T01` / `0SJ94XTNC021Q`） | `docs/task/20261217-chat-reading-and-composer-polish/T01-core-markdown-collapse-deeplink-export-drafts.md` | 无 | `codeHighlight.ts`、`messageMarkdown.ts`、`messageCollapse.ts`、`messageDeepLink.ts`、`channelExport.ts`、`messageSendState.ts`、`stores/messageDrafts.ts`、全量 i18n 冻结与单测 |
| T02（频道 `UX1-T02` / `0SJ94YZDM00ZN`） | `docs/task/20261217-chat-reading-and-composer-polish/T02-timeline-reading-copy-collapse-jump-button.md` | `T01`（已审查接受） | `useTimelineStickyBottom.ts`、`MessageTimeline.vue`、`room-conversation.css` 与单测 |
| T03（频道 `UX1-T03` / `0SJ94Z5CW01J3`） | `docs/task/20261217-chat-reading-and-composer-polish/T03-composer-retry-esc-draft-badges-export-menu.md` | `T01`（已审查接受） | `messagePublication.ts`、`RoomComposer.vue`、`room-composer.css`、`ChannelBar.vue`、`RoomSwitcher.vue`、`RoomOverviewItem.vue` 与单测 |
| T04（频道 `UX1-T04` / `0SJ94Z7R403SS`） | `docs/task/20261217-chat-reading-and-composer-polish/T04-deeplink-retry-export-room-wiring.md` | `T01`（已审查接受） | `useRoomDataSync.ts`、`useRoomInteractions.ts`、`RoomPage.vue` 与单测 |
| T05（频道 `UX1-T05` / `0SJ950A7G02S4`） | `docs/task/20261217-chat-reading-and-composer-polish/T05-integration-verification-and-docs.md` | `T02`、`T03`、`T04`（均已审查接受） | 真 Diff 集成审查、全量前端门禁与生产构建、中英文帮助文档同步及 SpecFlow 验证报告 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | `前端开发-1`（`0SJ8TW59003CJ`） | `UX1-D01` | 基线 `db4ee9bb`（`web/` 16 文件新增/修改，未提交） | 已审查真 Diff 符合 `rev1` §1；复跑 `typecheck` 与单测全绿（146 文件 998 用例），`UX1-T01` 已置 `done` |
| T02 | accepted | `前端开发-1`（`0SJ8TW59003CJ`） | `UX1-D02` | 基于 `T01`（`web/` 5 文件新增/修改） | 已审查真 Diff 与单测（2 文件 11 用例全绿），`UX1-T02` 已置 `done` |
| T03 | accepted | `前端开发-2`（`0SJ8Y02QW0121`） | `UX1-D03` | 基于 `T01`（`web/` 9 文件新增/修改） | 已审查真 Diff 与单测（3 文件 13 用例全绿），`UX1-T03` 已置 `done` |
| T04 | accepted | `前端开发-3`（`0SJ8Y234802Z9`） | `UX1-D04` | 基于 `T01`（`web/` 5 文件新增/修改） | 已审查真 Diff 与单测（3 文件 8 用例全绿），`UX1-T04` 已置 `done` |
| T05 | accepted | `产品`（`0SJ8J0KB003A2`） | `UX1-D05` | 基于 `T01`–`T04`（含深链长消息持续展开微调 + 4 篇帮助文档 + 验证报告） | 全量 `typecheck`/`lint`/`format`/`test`(150 文件 1016 用例)/`build`/`git diff --check` 全绿，`UX1-T05` 与 `UX1` 已置 `done` |

- 分配历史：
  - `2026-12-17 15:52:00`：`T01` → `前端开发-1`（`0SJ8TW59003CJ`，分配编号 `UX1-D01`，`antigravity`/`gemini-4-hydrogen`/`high`），依据频道 `0SJ7226KM03SQ` 消息 `#26`；
  - `2026-12-17 16:00:00`：`T02` → `前端开发-1`（`0SJ8TW59003CJ`，分配编号 `UX1-D02`），前置 `T01` 已审查接受；
  - `2026-12-17 16:00:00`：`T03` → `前端开发-2`（`0SJ8Y02QW0121`，分配编号 `UX1-D03`），前置 `T01` 已审查接受；
  - `2026-12-17 16:00:00`：`T04` → `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `UX1-D04`），前置 `T01` 已审查接受。

## Checks and review / 检查与审查记录

- 计划检查入口：
  - `pnpm --dir web typecheck`
  - `pnpm --dir web lint`
  - `pnpm --dir web format`
  - `pnpm --dir web test`
  - `pnpm --dir web build`
  - `git diff --check`
- 审查状态：`Accepted`（`T01`–`T05` 全部完成验收，详见 `docs/verification/20261217-chat-reading-and-composer-polish.md`）。
