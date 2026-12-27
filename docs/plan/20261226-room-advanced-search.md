# Plan / 计划：room-advanced-search

最后修改时间: 2026-12-27 09:51:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261226-room-advanced-search.md](../intent/20261226-room-advanced-search.md)（`Accepted`，已确认决策 `D01`–`D04`，验收标准 `A01`–`A07`）。
- 工作区与基线：主工作区 `D:/SourceCodes/mywork/conflua`，分支 `develop`，起始基线 `41de43a3`。

## Technical decisions / 技术设计与决策

### C01：后端结构化筛选契约与双库表达式（解决 A01–A04）

1. **双库时间比较表达式（`src/conflua/infrastructure/persistence/orm/expressions.py`）**
   - 参照现有 `time_at_or_before`（SQLite `julianday(...) <= julianday(...)`，PostgreSQL 原生 `<=`），新增：
     - `time_at_or_after(value, cutoff)`：SQLite `julianday(value) >= julianday(cutoff)`，PostgreSQL `value >= cutoff`。
     - `time_before(value, cutoff)`：SQLite `julianday(value) < julianday(cutoff)`，PostgreSQL `value < cutoff`。
   - 保持对 `ISODateTime` 列（SQLite UTC ISO8601 TEXT / PostgreSQL `timestamptz`）的跨库一致语义。

2. **结构化筛选 DTO 与边界校验（`src/conflua/application/dto/messages.py`）**
   - 新增不可变数据结构 `MessageSearchFilter`（`@dataclass(frozen=True)`，避免 `RoomQueries.page` 与 `MessageRepository.select_window` 参数列表膨胀）：
     - `sender_ids: tuple[str, ...] = ()`
     - `exclude_sender_ids: tuple[str, ...] = ()`
     - `recipient_ids: tuple[str, ...] = ()`
     - `exclude_recipient_ids: tuple[str, ...] = ()`
     - `group_ids: tuple[str, ...] = ()`
     - `exclude_group_ids: tuple[str, ...] = ()`
     - `group_names: tuple[str, ...] = ()`
     - `exclude_group_names: tuple[str, ...] = ()`
     - `terms: tuple[str, ...] = ()`
     - `exclude_terms: tuple[str, ...] = ()`
     - `created_after: datetime | None = None`（UTC 含边界 `>=`）
     - `created_before: datetime | None = None`（UTC 不含边界 `<`）
     - `seq_min: int | None = None`（含边界 `>=`）
     - `seq_max: int | None = None`（含边界 `<=`）
     - `has_reply: bool | None = None`
     - `has_code: bool | None = None`
     - `has_image: bool | None = None`
   - 提供规范化构造/校验函数（或在 `queries.py` 校验）：
     - 对字符串元组去首尾空白、去重、过滤空串；单个列表最多 `20` 项、每项最多 `200` 字符，超限抛出 `RoomInputError(..., code="validation_error")`（HTTP `422`）。
     - 若 `seq_min is not None and seq_max is not None and seq_min > seq_max`，抛出 `RoomInputError(..., code="validation_error")`。
     - `created_after` / `created_before` 统一规整为 UTC（naive 视为 UTC，aware 转 `.astimezone(UTC)`）；若二者均非空且 `created_after >= created_before`，抛出 `RoomInputError(..., code="validation_error")`。

3. **HTTP 查询参数扩展（`src/conflua/interfaces/http/messages/routes.py`）**
   - 仅扩展 `GET /api/channel/{channel_id}/message`（不影响 `/snapshot`、`/message/updates`、CLI、MCP `member_context`），新增全部可选 Query 参数：
     - 可重复列表：`sender_id`、`exclude_sender_id`、`recipient_id`、`exclude_recipient_id`、`group_id`、`exclude_group_id`、`group_name`、`exclude_group_name`、`term`、`exclude_term`（`Annotated[list[NulFreeText] | None, Query()] = None`）
     - 范围与布尔：`after: Annotated[datetime | None, Query()] = None`、`before: Annotated[datetime | None, Query()] = None`、`seq_min: Annotated[int | None, Query(ge=1)] = None`、`seq_max: Annotated[int | None, Query(ge=1)] = None`、`has_reply: Annotated[bool | None, Query()] = None`、`has_code: Annotated[bool | None, Query()] = None`、`has_image: Annotated[bool | None, Query()] = None`
   - 既有参数 `member_id`、`keyword`、`before_seq`、`after_seq`、`around_seq`、`limit` 定义与语义 100% 保持不变。

4. **仓储查询条件拼接（`src/conflua/infrastructure/persistence/repositories/messages.py`）**
   - `MessageRepository.select_window` / `select_around_window`、`RoomQueries.page`、`RoomReader._page_in_scope` 新增可选参数 `search_filter: MessageSearchFilter | None = None`。
   - `_base_window_criteria` 在满足 `search_filter` 时追加：
     - **发送者**：`sender_ids` → `MessageRecord.publisher_id.in_(sender_ids)`（OR）；`exclude_sender_ids` → `~MessageRecord.publisher_id.in_(exclude_sender_ids)`（AND NOT）。
     - **正向接收者/分组（`recipient_ids` / `group_ids` / `group_names` 至少一项非空）**：在同组正向 `to:` 目标之间使用 `or_(...)`：
       - 若 `recipient_ids` 非空：`select(MessageRecipientRecord.message_id).where(room_id, channel_id, message_id == MessageRecord.id, member_id.in_(recipient_ids)).correlate(MessageRecord).exists()`；
       - 若 `group_ids` 或 `group_names` 非空：`select(MessageGroupMentionRecord.message_id).where(room_id, channel_id, message_id == MessageRecord.id, or_(group_id.in_(group_ids), func.lower(group_name).in_(lower_group_names))).correlate(MessageRecord).exists()`。
     - **否定接收者/分组**：
       - 若 `exclude_recipient_ids` 非空：`~EXISTS(MessageRecipientRecord WHERE member_id IN exclude_recipient_ids)`；
       - 若 `exclude_group_ids` 或 `exclude_group_names` 非空：`~EXISTS(MessageGroupMentionRecord WHERE group_id IN exclude_group_ids OR lower(group_name) IN lower_exclude_group_names)`。
     - **正文词项与排除词（大小写不敏感字面子串）**：
       - 对 `terms` 中每个 `t` 追加 `literal_contains(func.lower(MessageRecord.content.expression), func.lower(literal(t)))`（AND）；
       - 对 `exclude_terms` 中每个 `t` 追加 `~literal_contains(func.lower(MessageRecord.content.expression), func.lower(literal(t)))`（AND NOT）。
     - **时间与序号**：`created_after` → `time_at_or_after(MessageRecord.created_at, created_after)`；`created_before` → `time_before(MessageRecord.created_at, created_before)`；`seq_min` → `MessageRecord.seq >= seq_min`；`seq_max` → `MessageRecord.seq <= seq_max`。
     - **消息形态**：
       - `has_reply is True` → `MessageRecord.reply_to_message_id.is_not(None)`；`False` → `is_(None)`；
       - `has_code is True` → `literal_contains(MessageRecord.content.expression, "```")`；`False` → 取反；
       - `has_image is True` → `and_(literal_contains(MessageRecord.content.expression, "!["), literal_contains(MessageRecord.content.expression, "]("))`；`False` → 取反。
   - 既有 `keyword` 分支保持原实现不变，确保 `member_context` / CLI / 历史单测零回归。

### C02：前端查询语法解析、成员/时区解析与多词安全高亮（解决 A01–A05）

1. **纯查询解析模块（新建 `web/src/domains/room/roomSearchQuery.ts`）**
   - **词法切分（Tokenizer）**：
     - 按空白分隔 token；支持双引号包裹 `"..."`（内部支持 `\"` 与 `\\` 转义），支持前缀 `-` 修饰整个 token 或引号短语（如 `-"foo bar"`、`sender:"产品经理"`、`-"sender:x"`）；
     - 遇到未闭合双引号时，不抛异常，将其按字面文本保留。
   - **白名单修饰符解析（修饰符名大小写不敏感）**：
     - 仅识别：`sender` / `from`、`to` / `mention`、`after`、`before`、`on`、`seq`、`has`（其中 `sender`/`from`、`to`/`mention`、`has` 支持前导 `-` 否定）。
     - **降级规则**：
       - 引号整体包裹的 token（如 `"sender:foo"`）永不按修饰符解析，直接进入正向正文词 `terms`；
       - 未注册前缀（`http://...`、`error:500`、`foo:bar`）、空值修饰符（`sender:`、`-to:`）、非法日期（非严格 `YYYY-MM-DD` 或不存在日历日如 `2026-02-30`）、非法序号（非正整数或非 `M..N`）、未知 `has:` 值（非 `reply`/`code`/`image`）一律降级保留为正向正文词（带 `-` 且整体非有效修饰符的如 `-http://x` 按排除正文词或按规则稳定降级并写明单测）。
   - **日期换算（本地时区 → UTC ISO）**：
     - 校验 `YYYY-MM-DD` 构造本地时间 `new Date(year, month - 1, day, 0, 0, 0, 0)` 并回核年/月/日一致性（防 `2026-02-30` 溢出）；
     - `after:D` 收紧下界 `after = max(after, startOfLocalDay(D))`；
     - `before:D` 收紧上界 `before = min(before, startOfLocalDay(D))`；
     - `on:D` 同时收紧 `after = max(after, startOfLocalDay(D))` 与 `before = min(before, startOfNextLocalDay(D))`；
     - 序列化为 `.toISOString()`（UTC）；若最终 `after >= before`，标记 `unsatisfiable = true`。
   - **序号与 `has:` 合并**：
     - `seq:N` 等价于区间 `[N, N]`；`seq:M..N` 等价于区间 `[M, N]`；多次出现取交集 `[max(seqMin), min(seqMax)]`，若 `seqMin > seqMax` 则标记 `unsatisfiable = true`。
     - `has:X` 与 `-has:X` 冲突时标记 `unsatisfiable = true`。
   - **成员与分组解析（`resolveRoomSearchQuery(rawQuery, context)`）**：
     - 输入上下文：`members: readonly Member[]`（来自 `snapshot.members`，已包含活跃与历史软删除成员）、`groups: readonly MemberGroup[]`、`humanDisplayNames: readonly string[]`（包含 `preferences.userName`、当前语言 `t("member.you")`、`"用户"`、`"You"`、`"me"`、`"我"`）。
     - `matchMemberIds(value)`：先做精确 `member.id === value` 匹配，再做大小写不敏感 `member.name.toLowerCase() === value.toLowerCase()` 匹配，若 `value` 命中 `humanDisplayNames`（大小写不敏感）则纳入所有 `kind === "human"` 成员；返回去重后的全部匹配 `member.id` 列表（覆盖删后重建同名成员的历史记录）。
     - **不可满足判定**：
       - 正向 `sender:` 至少存在一项但合并后匹配到的 `senderIds` 为空 → `unsatisfiable = true`；
       - 正向 `senderIds` 全部被 `excludeSenderIds` 覆盖 → `unsatisfiable = true`；
       - 否定 `-sender:不存在` 匹配 0 个成员 → 仅忽略，**不**标记 `unsatisfiable`；
       - 正向 `to:` 除解析 `recipientIds` 与活跃 `groupIds` 外，始终携带原始 `groupNames` 交由后端查历史 `message_group_mentions.group_name`，因此仅当解析层面无矛盾时正常发往后端查询。
   - **输出结构**：
     - `rawQuery: string`
     - `filters: MessageSearchFilters`（与 `roomApi.ts` `MessageQuery` 对应）
     - `highlightTerms: string[]`（仅包含去重后的正向正文词与精确短语；纯过滤查询时为 `[]`）
     - `unsatisfiable: boolean`

2. **多词安全高亮与长消息折叠解耦**
   - `web/src/domains/room/roomSearchHighlight.ts`：
     - 统一接受 `keyword: string | readonly string[]`（向后兼容旧 `string` 调用方）；
     - 新增 `normalizeHighlightTerms(keyword)`：去空白、大小写不敏感去重、按长度降序排列后构建单一合并正则 `new RegExp(escaped.join("|"), "gi")`；
     - `buildSearchSnippet`：围绕全部高亮词中**最早命中位置**截取 120 字摘要并高亮其中全部命中词；当 `terms` 为空（纯过滤查询）时返回前 `maxLength` 字纯文本（超长加 `…`）且不带 `<mark>`。
   - `web/src/domains/room/codeHighlight.ts`、`web/src/domains/room/messageMarkdown.ts`、`web/src/domains/room/messageCollapse.ts`：
     - 将 `highlightKeyword?: string` 扩展为 `highlightKeyword?: string | readonly string[]`；
     - `isMessageCollapsible` 仅在存在非空高亮词项时禁用折叠（空数组 `[]` 允许长消息保持默认折叠能力）。

### C03：前端 API 序列化与右侧搜索无 UI 改动集成（解决 A05、A06）

1. **API 序列化（`web/src/services/roomApi.ts`）**
   - 扩展 `MessageQuery` 类型，补充上述全部结构化可选字段（保持 `memberId`、`keyword`、`beforeSeq`、`afterSeq`、`aroundSeq`、`limit` 完全不变）。
   - `fetchRoomMessages` 当存在任意可重复数组参数（或统一在 `buildMessageQueryParams` 中）使用 `URLSearchParams` 序列化，保证重复键以 `sender_id=a&sender_id=b` 形式发送（兼容 FastAPI，规避 Axios `[]` 后缀问题），无结构化参数时继续兼容现有单测预期。
2. **搜索状态与组件接线（`useRoomSearch.ts`、`RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue`）**
   - `useRoomSearch`：
     - 保持 `keyword` 字段存储「已提交的原始查询串 `rawQuery`」，确保 `RoomConversationHeader.vue` 的 `searchExpanded`、`searchActive`、`canStepOnEnter`（回车步进判定）无需任何修改；
     - `RoomSearchOptions` 新增可选上下文读取器 `members?: () => readonly Member[]`、`groups?: () => readonly MemberGroup[]`、`humanDisplayNames?: () => readonly string[]`（默认空数组，保证既有测试兼容）；
     - 维护 `highlightTerms = ref<string[]>([])` 与 `activeFilters = ref<MessageQuery | null>(null)`；
     - `submitSearch` 解析查询：若 `resolved.unsatisfiable` 为真，取消在途请求并将结果置空 `results = []`、`hasMore = false`、`error = null`（不发无意义 HTTP 请求、不弹错误提示）；否则以 `resolved.filters` 调用 `fetchRoomMessages` 并将 `activeFilters` 保存供 `loadMoreResults` 翻页复用；
     - `clearResults` / `resetSearch` / `closeSearch` 同步清空 `highlightTerms` 与 `activeFilters`。
   - `RoomPage.vue`、`RoomSearchPanel.vue`、`MessageTimeline.vue`：
     - `RoomPage.vue` 向 `useRoomSearch` 传入 `members: () => snapshot.value?.members ?? []`（完整含软删除成员）、`groups: () => orderedGroups.value`、`humanDisplayNames: () => [preferences.userName, t("member.you"), "用户", "You", "me", "我"].filter(Boolean)`；
     - `RoomSearchPanel.vue` 新增可选 prop `highlightTerms?: readonly string[]`，优先传给 `buildSearchSnippet`（缺省时回退 `props.keyword`）；
     - `MessageTimeline.vue` 将 `highlightKeyword` prop 类型放宽为 `string | readonly string[]`，`RoomPage.vue` 传入 `search.highlightTerms.value`；
     - **严禁改动** `RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`zh-CN.ts`、`en.ts`。

### C04：回退策略

- 零数据库表迁移、零持久化格式变更、既有 `keyword` 契约零改动；若需回退可直接按 Git 提交还原代码，不影响任何存量数据或在线服务兼容性。

## Implementation steps / 实施步骤

1. **T01（后端结构化消息筛选契约与双库查询）**：实现 `time_at_or_after`/`time_before`、`MessageSearchFilter`、`/channel/{channel_id}/message` 查询参数扩展及仓储筛选逻辑，补齐后端单测与双库方言测试。
2. **T02（前端搜索语法解析与多词安全高亮，与 T01 并行）**：新建 `roomSearchQuery.ts` 并升级 `roomSearchHighlight.ts`、`messageMarkdown.ts`、`codeHighlight.ts`、`messageCollapse.ts`，补齐纯逻辑单测。
3. **T03（前端接口序列化与右侧搜索无 UI 改动接入，依赖 T01、T02）**：更新 `roomApi.ts`、`useRoomSearch.ts`、`RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue`，补齐 API 与搜索状态单测，确认零 UI/CSS/i18n 改动。
4. **T04（独立审查、全仓门禁复验与验证收口，依赖 T03）**：审查 `T01`–`T03` 真实 diff，核验 `A01`–`A07`，运行全量前后端检查与测试，产出 `docs/verification/20261226-room-advanced-search.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `41de43a3`）；用户于频道 `0SN8JXMC407RY` `seq: 3` 要求按 `/conflua:flow` 落实任务文档并拆分。频道父任务 `T1`（`0SN8Q3HS4069Q`，主责 `产品`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SN8Q4HH4065V`） | [T01-backend-search-filters.md](../task/20261226-room-advanced-search/T01-backend-search-filters.md) | 无 | 后端 `MessageSearchFilter`、双库时间表达式、`/message` 结构化参数、仓储过滤与后端单测；`A01`、`A02`、`A03`、`A04`、`A07` |
| T02 | `T3`（`0SN8Q4MQ00507`） | [T02-frontend-query-parser-and-highlight.md](../task/20261226-room-advanced-search/T02-frontend-query-parser-and-highlight.md) | 无 | `roomSearchQuery.ts` 解析器（成员/分组/人类显示名/本地日期转 UTC/降级/不可满足判定）、多词安全高亮与折叠解耦及单测；`A01`、`A02`、`A03`、`A04`、`A05`、`A07` |
| T03 | `T4`（`0SN8Q5EBG0466`） | [T03-frontend-search-integration.md](../task/20261226-room-advanced-search/T03-frontend-search-integration.md) | `T2`、`T3` | `roomApi.ts` 参数序列化、`useRoomSearch.ts` / `RoomSearchPanel.vue` / `MessageTimeline.vue` / `RoomPage.vue` 零 UI 改动集成及单测；`A05`、`A06`、`A07` |
| T04 | `T5`（`0SN8Q7278064C`） | [T04-verification-and-review.md](../task/20261226-room-advanced-search/T04-verification-and-review.md) | `T4` | 独立 diff 审查、零 UI 改动核验、全仓质量门禁复验与验证报告；`A01`–`A07` |

- **集成顺序与责任**：
  - `T01`（`T2`）与 `T02`（`T3`）可写文件完全零重叠，授权后可立即并行实施；
  - `T03`（`T4`）在 `T01` 与 `T02` 均完成并核对契约一致后实施集成，并严格遵守不触碰 `RoomConversationHeader.vue`、CSS 与 i18n 的文件边界；
  - `T04`（`T5`）负责合流后的独立审查、全仓门禁复验与验证收口；未经用户明确授权不执行 `git commit` / `git push`。

## Checks and review / 检查与审查记录

- **后端全量检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync mypy migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit`
- **前端全量检查入口**：
  - `cd web && corepack pnpm format`
  - `cd web && corepack pnpm lint`
  - `cd web && corepack pnpm typecheck`
  - `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color`
- **仓库与边界核验**：
  - `git diff --check`
  - `git diff --name-only` 确认未修改 `RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`zh-CN.ts`、`en.ts` 与 `migrations/`。
- **审查状态**：`Accepted`（用户于 `seq: 5` 授权推进实施，进入 Implementation）。
