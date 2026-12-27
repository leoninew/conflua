# Task / 子任务 T02：frontend-query-parser-and-highlight

最后修改时间: 2026-12-27 09:51:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：[20261226-room-advanced-search.md](../../intent/20261226-room-advanced-search.md)、[20261226-room-advanced-search.md](../../plan/20261226-room-advanced-search.md)（修订 1），对应频道任务 `T3`（`0SN8Q4MQ00507`，父任务 `T1` `0SN8Q3HS4069Q`）。
- **交付目标与验收**：实现聊天室高级搜索纯查询语法解析与上下文映射模块 `roomSearchQuery.ts`，并将摘要、Markdown、代码块与长消息折叠判断升级为支持多关键词且兼容纯过滤空高亮；满足 `A01`、`A02`、`A03`、`A04`、`A05`、`A07`（前端纯逻辑）。
- **可写范围与前置依赖**：无前置依赖（可与 `T01` 并行）。可写文件严格限定于：
  - `web/src/domains/room/roomSearchQuery.ts`（新建）
  - `web/src/domains/room/roomSearchHighlight.ts`
  - `web/src/domains/room/messageMarkdown.ts`
  - `web/src/domains/room/codeHighlight.ts`
  - `web/src/domains/room/messageCollapse.ts`
  - `web/tests/domains/room/roomSearchQuery.test.ts`（新建）
  - `web/tests/domains/room/roomSearchHighlight.test.ts`
  - `web/tests/domains/room/codeHighlight.test.ts`
  - `web/tests/domains/room/messageCollapse.test.ts`
  - 本任务文档。
- **共享约束**：严禁改动 `RoomConversationHeader.vue`、CSS、i18n、`roomApi.ts`、`useRoomSearch.ts`、`RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue` 与后端文件；现有以单个 `string` 调用 `splitHighlightSegments` / `buildSearchSnippet` / `highlightEscapedText` / `renderMessage` / `highlightCodeHtml` / `isMessageCollapsible` 的接口必须 100% 向后兼容。
- **实施步骤与检查入口**：
  1. 新建 `web/src/domains/room/roomSearchQuery.ts`：
     - 定义清晰类型 `ParsedRoomSearchQuery`、`RoomSearchResolveContext`、`ResolvedRoomSearchQuery` 与结构化过滤输出（字段与总计划 `C01`/`C02` 对齐：`senderIds`、`excludeSenderIds`、`recipientIds`、`excludeRecipientIds`、`groupIds`、`excludeGroupIds`、`groupNames`、`excludeGroupNames`、`terms`、`excludeTerms`、`after`、`before`、`seqMin`、`seqMax`、`hasReply`、`hasCode`、`hasImage`）；
     - 实现词法切分：空白分词、双引号精确短语（支持 `\"` 与 `\\` 转义）、前导 `-` 否定、未闭合引号降级为字面词；
     - 实现白名单修饰符（大小写不敏感）：`sender`/`from`、`-sender`/`-from`、`to`/`mention`、`-to`/`-mention`、`after`/`before`/`on`（严格校验日历日期合法性并按本地时区边界换算 UTC ISO）、`seq`（`N` 或 `M..N`）、`has`/`-has`（`reply`/`code`/`image`）；
     - 实现降级策略：整体引号包裹的 `"sender:xxx"` 直接作正向正文词；未注册 `k:v`（如 `http://...`、`error:500`）、空值、非法日期/序号/未知 `has:` 值一律安全降级保留；
     - 实现 `resolveRoomSearchQuery(rawQuery, context)`：支持成员名大小写不敏感匹配全部活跃与软删除同名 `member.id`、支持精确 `member.id`、支持人类显示名（`humanDisplayNames` 映射到 `kind === "human"` 成员）、支持分组 ID/名称解析（同时保留 `groupNames` 供后端查历史已删分组）、计算 `highlightTerms`（仅正向正文词）与 `unsatisfiable`（正向 `sender:` 零匹配 / 全被排除、`after >= before`、`seqMin > seqMax`、`has:X` 与 `-has:X` 冲突；注意 `-sender:不存在` 不置 `unsatisfiable`）。
  2. 升级 `roomSearchHighlight.ts`：
     - `normalizeHighlightTerms(keyword: string | readonly string[] | undefined): string[]`（去空、大小写不敏感去重、长度降序防短词截断长词）；
     - `splitHighlightSegments`、`buildSearchSnippet`、`highlightEscapedText` 支持 `string | readonly string[]`；`buildSearchSnippet` 围绕全部词项中最早命中位置截取摘要并高亮所有词项；空高亮词时直接截取前 `maxLength` 字符且不加 `<mark>`。
  3. 升级 `codeHighlight.ts`、`messageMarkdown.ts`、`messageCollapse.ts`：
     - `highlightKeyword` 放宽为 `string | readonly string[]`；
     - `isMessageCollapsible` 仅在存在至少一个非空高亮词时返回 `false`（纯过滤 `[]` 不禁用长消息折叠）。
  4. 补齐单元测试：
     - `roomSearchQuery.test.ts`：覆盖全部操作符、别名、重复 OR / 否定、引号与转义、未闭合引号、白名单外降级（URL/日志/非法日期/非法序号）、人类自定义显示名、软删同名多 `member.id`、本地日期转 UTC 边界、矛盾条件 `unsatisfiable` 与 `-sender:不存在` 非短路；
     - `roomSearchHighlight.test.ts`、`codeHighlight.test.ts`、`messageCollapse.test.ts`：多词高亮、长短词重叠、纯过滤无 `<mark>`、XSS 防护、代码块多词高亮、空数组 `[]` 不禁用折叠。
  5. 必跑检查：
     - `cd web && corepack pnpm typecheck`
     - `cd web && corepack pnpm lint`
     - `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color tests/domains/room/roomSearchQuery.test.ts tests/domains/room/roomSearchHighlight.test.ts tests/domains/room/codeHighlight.test.ts tests/domains/room/messageCollapse.test.ts`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `41de43a3`）。
- **实际变更与偏差**：无范围偏差，全部变更严格位于可写范围（5 个源码文件 + 4 个单测文件）：
  - `web/src/domains/room/roomSearchQuery.ts`（新建）：实现词法切分（空白分词、双引号短语与 `\"`/`\\` 转义、前导 `-` 否定、未闭合引号降级）、白名单操作符（`sender`/`from`、`to`/`mention`、`after`/`before`/`on`、`seq`、`has`）与非法格式自动降级、本地日期边界转 UTC ISO、活跃/软删同名全部成员 ID 匹配、人类显示名映射（含 `preferences.userName`、`member.you`、`用户`/`You`/`me`/`我`）、分组匹配与 `unsatisfiable` 判定（确保 `-sender:不存在` 不误判不可满足）。
  - `web/src/domains/room/roomSearchHighlight.ts`：新增 `HighlightKeywordInput` 与 `normalizeHighlightTerms`（大小写不敏感去重、长词优先），升级 `splitHighlightSegments`、`buildSearchSnippet`、`highlightEscapedText` 支持多词与空数组纯过滤摘要。
  - `web/src/domains/room/messageMarkdown.ts`、`codeHighlight.ts`、`messageCollapse.ts`：兼容 `string | readonly string[]` 多词安全高亮，且 `highlightKeyword: []` 时保持长消息正常折叠。
  - `web/tests/domains/room/roomSearchQuery.test.ts`（新建）、`roomSearchHighlight.test.ts`、`codeHighlight.test.ts`、`messageCollapse.test.ts`：补齐全面单测。
- **检查结果**：
  - 随前端全量门禁复验通过：`prettier --check .`、`eslint .`（0 errors / 0 warnings）、`vue-tsc --build`（exit 0）、`vitest` 全量 185 文件 / 1192 用例全部通过。
- **风险与阻塞**：无。
