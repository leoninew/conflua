# Task / 子任务 T01：core-markdown-collapse-deeplink-export-drafts

最后修改时间: 2026-12-17 15:58:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-chat-reading-and-composer-polish.md`、`docs/plan/20261217-chat-reading-and-composer-polish.md`（`rev1`，频道父任务 `UX1` / `0SJ94X1BW016Z`，子任务 `UX1-T01` / `0SJ94XTNC021Q`）
- 交付与验收：
  - 新增 `web/src/domains/room/codeHighlight.ts`（零依赖多语言语法高亮器，支持与搜索词 `<mark class="search-highlight">` 安全正交组合）；
  - 升级 `web/src/domains/room/messageMarkdown.ts`（围栏代码块与缩进代码块输出 `.message-code-block` + `.message-code-header` 语言标签与 `data-code-copy` 复制钮）；
  - 新增 `web/src/domains/room/messageCollapse.ts`（超长消息行数/字数阈值判定）；
  - 新增 `web/src/domains/room/messageDeepLink.ts`（`readSeqQuery`、`stripSeqQuery`、`buildMessageDeepLink`）；
  - 新增 `web/src/domains/room/channelExport.ts`（分页拉取、Markdown 格式化、文件名生成与 Blob 下载）；
  - 新增 `web/src/domains/room/messageSendState.ts`（冻结 `FailedSendState` 类型）；
  - 扩展 `web/src/stores/messageDrafts.ts`（`hasUnsentDraftContent` 与按 `deviceCachePrefix()` 隔离的响应式 `hasChannelDraft` / `hasRoomDraft` / `syncDraftPresenceFromStorage`）；
  - 一次性冻结 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 全部中英文文案，供 `T02`–`T04` 直接复用；
  - 补齐对应 Vitest 单元测试并保证全量前端门禁通过。
- 工作范围与直接依赖：
  - **直接前置任务**：无（阶段 1 基础设施任务）。
  - **可写文件范围**：
    - `web/src/domains/room/codeHighlight.ts`（新增）
    - `web/src/domains/room/messageMarkdown.ts`
    - `web/src/domains/room/messageCollapse.ts`（新增）
    - `web/src/domains/room/messageDeepLink.ts`（新增）
    - `web/src/domains/room/channelExport.ts`（新增）
    - `web/src/domains/room/messageSendState.ts`（新增）
    - `web/src/stores/messageDrafts.ts`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/tests/domains/room/codeHighlight.test.ts`（新增）
    - `web/tests/domains/room/messageMarkdown.test.ts`（新增或扩展）
    - `web/tests/domains/room/messageCollapse.test.ts`（新增）
    - `web/tests/domains/room/messageDeepLink.test.ts`（新增）
    - `web/tests/domains/room/channelExport.test.ts`（新增）
    - `web/tests/domains/room/roomSearchHighlight.test.ts`（适配词法高亮与搜索 `<mark>` 正交输出）
    - `web/tests/stores/messageDrafts.test.ts`
    - `docs/task/20261217-chat-reading-and-composer-polish/T01-core-markdown-collapse-deeplink-export-drafts.md`
  - **禁止改动**：`MessageTimeline.vue`、`RoomComposer.vue`、`RoomPage.vue`、`ChannelBar.vue`、后端及移动端文件；不新增第三方 npm 依赖。
- 技术方案与检查：
  - 严格对齐总计划 `rev1` §1 接口契约；
  - `pnpm --dir web typecheck`、`pnpm --dir web lint`、`pnpm --dir web format`、`pnpm --dir web test`、`git diff --check`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX1-T01`（`0SJ94XTNC021Q`）；分配编号 `UX1-D01`；执行者 `前端开发-1`（`0SJ8TW59003CJ`）；授权依据：频道消息 `#26`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `db4ee9bb`）。
- 回报位置与渠道：写入本文件接收与交付记录后，在频道 `0SJ7226KM03SQ` 定向 `@产品` 汇报并引用派发消息。
- 接收记录：`2026-12-17 15:54:00` `前端开发-1`（`0SJ8TW59003CJ`）已接收任务 `UX1-T01`（`0SJ94XTNC021Q`，分配编号 `UX1-D01`），核对工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `db4ee9bb`），已将频道任务 `UX1-T01` 状态更新为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `UX1-T01` 全部实现与全量前端门禁检查，无阻塞，等待主责审查验收（频道任务 `UX1-T01` 保持 `in_progress`）。
- 交付：
  - `web/src/domains/room/codeHighlight.ts`（新增）：实现 `normalizeCodeLanguage` 与零依赖词法高亮 `highlightCodeHtml`（覆盖 JS/TS、Python、Go、Rust、Java/Kotlin、C/C++、SQL、Shell/Bash/PowerShell、JSON、YAML、HTML/XML、CSS、Diff），所有明文 token 先经 `highlightEscapedText` 再包 `<span class="code-tok-*">`，与搜索 `<mark class="search-highlight">` 完全正交且零 XSS。
  - `web/src/domains/room/messageMarkdown.ts`：`renderMessage` 扩展 `copyCodeLabel` / `copyCodeAriaLabel`，将 `fence` 与缩进 `code_block` 输出包裹 `.message-code-block` + `.message-code-header`（语言标签 + `data-code-copy="true"` 复制钮，无语言时保留复制钮与空语言标签）。
  - `web/src/domains/room/messageCollapse.ts`（新增）：导出 `MESSAGE_COLLAPSE_LINE_THRESHOLD = 22`、`MESSAGE_COLLAPSE_CHAR_THRESHOLD = 1600`、`countMessageLines`、`isMessageCollapsible`（搜索词非空或 `forceExpanded` 为真时返回 `false`）。
  - `web/src/domains/room/messageDeepLink.ts`（新增）：导出 `readSeqQuery`（仅接受正整数）、`stripSeqQuery`、`buildMessageDeepLink`（GATE 远程模式自动附带 `device=`）。
  - `web/src/domains/room/channelExport.ts`（新增）：导出 `EXPORT_MAX_PAGES = 50`、`EXPORT_PAGE_LIMIT = 100`、`fetchAllChannelMessages`（向前翻页、去重、按 `seq` 升序并标记截断）、`formatChannelMarkdownExport`（头信息、截断注记、引用摘要与 `messageText` 技能还原）、`buildChannelExportFilename`、`downloadMarkdownFile`。
  - `web/src/domains/room/messageSendState.ts`（新增）：冻结共享类型 `FailedSendState`（`scope`、`draft`、`snapshot`、`error`）。
  - `web/src/stores/messageDrafts.ts`：保持 `createMessageDraftStorage` 向后兼容；新增 `hasUnsentDraftContent`（仅 `content.trim().length > 0 || Boolean(replyToMessageId)` 为真，发送后保留的接收人不触发假阳性）；按 `deviceCachePrefix()` 隔离维护响应式 `hasChannelDraft` / `hasRoomDraft` / `syncDraftPresenceFromStorage` / `resetDraftPresenceForTest`，并监听 `deviceCachePrefix()` 切换自动重扫。
  - `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`：一次性冻结补齐全部 `timeline.*`、`notice.*`、`channel.*`、`navigation.hasDraft`、`composer.*` 中英文文案。
  - 单元测试：新增 `codeHighlight.test.ts`、`messageMarkdown.test.ts`、`messageCollapse.test.ts`、`messageDeepLink.test.ts`、`channelExport.test.ts`，扩展 `messageDrafts.test.ts`，并依频道消息 `#30` 授权同步更新 `roomSearchHighlight.test.ts`（同时断言 `code-tok-*`、`<mark class="search-highlight">token</mark>` 与 HTML 安全转义 `&lt;tag&gt;`）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基于 `db4ee9bb`）；未新增第三方 npm 依赖，未改动 `MessageTimeline.vue`、`RoomComposer.vue`、`RoomPage.vue`、`ChannelBar.vue`、后端及移动端文件。
- 检查和验收：
  - `pnpm --dir web typecheck`：通过（0 错误）
  - `pnpm --dir web lint`：通过（0 错误、0 警告）
  - `pnpm --dir web format`：通过（`All matched files use Prettier code style!`）
  - `pnpm --dir web test`：通过（146 个测试文件、998 条用例全部通过）
  - `git diff --check`：通过
- 风险与未完成项：无阻塞；`UX1-T02`/`T03`/`T04` 所需的纯逻辑契约与 i18n 文案已冻结就绪，待主责审查通过后可进入三路并行阶段。
