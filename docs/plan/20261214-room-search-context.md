# Plan / 计划：room-search-context

最后修改时间: 2026-12-14 15:44:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261214-room-search-context.md`（`Accepted`）
- 已确认决策：`D01`（方案 A：独立缩略搜索结果面板/浮层）、`D02`（后端向后兼容支持 `around_seq` 与 `after_seq`）、`D03`（消息气泡复用既有选中态 `.is-selected`，不新增气泡样式；正文关键词文字高亮随搜索关闭/清空清除）
- 验收编号：`A01`–`A06`

## Technical decisions / 技术设计与决策

1. **后端居中上下文与向后翻页窗口（解决 A03 / A04 / D02）**
   - **DTO 扩展（`src/conflua/application/dto/messages.py`）**：
     - `MessagePage` 新增可选字段 `next_after_seq: int | None = None`（当 `has_newer` 为真且 `messages` 非空时等于 `messages[-1].seq`，否则 `None`），对既有字段与序列化完全向后兼容。
   - **仓储窗口查询（`src/conflua/infrastructure/persistence/repositories/messages.py`）**：
     - 保持现有 `select_window(..., before_seq=...)` 行为不变。
     - 完善 `after_seq` + `forward=True` 路径：查询 `seq > after_seq` 升序 `limit + 1` 条，`has_newer = len(records) > limit`，`has_more = self.exists(base, seq <= after_seq)`。
     - 新增 `select_around_window(room_id, channel_id, *, around_seq, visible_to_member_id=None, keyword=None, limit=50)`：以 `around_seq` 为锚点，分配前后配额（默认前半含目标 `older_limit = (limit + 1) // 2`、后半 `newer_limit = limit - older_limit`），若一侧记录数不足则将剩余配额补给另一侧，合并后按 `seq` 升序返回 `(messages, has_more, has_newer)`。
   - **应用查询与 HTTP 路由（`src/conflua/application/rooms/ports.py`、`queries.py`、`interfaces/http/messages/routes.py`、`interfaces/http/channels/routes.py`）**：
     - `GET /api/channel/{channel_id}/message` 与 `GET /api/channel/{channel_id}/snapshot` 新增可选参数 `after_seq: int | None = Query(default=None, ge=1)` 与 `around_seq: int | None = Query(default=None, ge=1)`。
     - 若同时传入 `before_seq`、`after_seq`、`around_seq` 中超过一个，返回 `400`（`RoomInputError(..., code="validation_error")`）。
     - 保持 `member_id`、`keyword`、`before_seq`、`limit` 默认行为不变。

2. **前端独立搜索状态与缩略搜索结果面板（解决 A01 / A02 / A05 / D01）**
   - **解耦主时间线过滤与搜索查询（`web/src/domains/room/useRoomSearch.ts`、`web/src/services/roomApi.ts`）**：
     - `MessageQuery` 新增可选 `afterSeq?: number`、`aroundSeq?: number`，`MessagePage` 新增 `nextAfterSeq?: number | null`。
     - `useRoomSearch` 不再通过修改主时间线 `filters()` 替换聊天流，而是独立调用 `fetchRoomMessages(roomId, { keyword, beforeSeq, limit: 30 }, signal, channelId)` 维护搜索状态：`results`（按 `seq` 倒序呈现最新命中优先）、`loading`、`loadingMore`、`error`、`hasMore`、`nextBeforeSeq`、`resultsOpen`、`activeResultId`。
     - 保留顶部搜索框展开/提交/ESC 关闭/清空逻辑：输入关键词提交后展开缩略结果面板；支持分页“加载更多”更早命中；切换频道、切换聊天室或移动端返回手势时取消在途请求并重置状态。
   - **安全摘要截取与纯文本高亮模块（新增 `web/src/domains/room/roomSearchHighlight.ts`）**：
     - `buildSearchSnippet(content, capabilities, keyword, options)`：基于 `messageText` 将 Skill / 图片引用整理为简洁可读纯文本，折叠多余空白，围绕首个大小写不敏感命中点前后截取摘要（带前后 `…`），并输出 `{ text: string; match: boolean }[]` 片段数组，在结果面板中通过 Vue 模板 `<mark class="search-highlight">` 渲染，不拼接 HTML。
     - `splitHighlightSegments(text, keyword)`：大小写不敏感切分纯文本，供摘要与 Markdown 高亮复用。
   - **缩略结果面板组件（新增 `web/src/domains/room/RoomSearchPanel.vue`，接入 `RoomPage.vue` / `RoomConversationHeader.vue`）**：
     - 定位在 `RoomConversationHeader` 下方（桌面端为贴齐头部右侧或铺宽的紧凑浮层，带阴影与内部滚动；移动端宽度自适应铺满主栏区域），不破坏聊天输入区与主时间线结构。
     - 面板内直接展示缩略结果列表与“加载更多”入口（无冗余标题栏）；顶部搜索栏参照 VS Code 搜索条布局，以纯文本展示 `current / total`（或“无结果”），紧接上/下条切换（`↑`/`↓`）、列表展开收起图标按钮（`≡`）与最右侧关闭搜索按钮（`×`）。
     - 每条缩略项展示：发送者名称、`#seq` 与时间、1–2 行带 `<mark>` 高亮的缩略摘要、以及明确的**“查看上下文”**操作按钮（点击整项或按钮均触发定位，同时高亮当前已定位的结果项）。
     - 处理加载中、加载失败重试、无匹配结果及底部“加载更多”状态。

3. **“查看上下文”定位、双向翻页与正文安全高亮（解决 A02 / A03 / A04 / D03）**
   - **上下文定位与向下翻页（`web/src/domains/room/useRoomDataSync.ts`、`web/src/stores/rooms.ts`、`web/src/domains/room/MessageTimeline.vue`）**：
     - `roomsStore` 新增 `appendPage(roomId, page, channelId)`，用于向下合并更新消息页并更新 `hasNewer` / `nextAfterSeq`。
     - `useRoomDataSync` 新增 `jumpToMessageContext(messageOrId)` 与 `loadNewer()`：
       - 若目标消息已在当前 `visibleMessages` 中，直接选中、居中滚动并触发定位脉冲高亮；
       - 否则调用 `loadRoom({ aroundSeq: targetSeq, preservePosition: false })` 拉取以目标消息为中心的完整上下文窗口，随后 `nextTick` + `timeline.value?.scrollToMessage(messageId)` 居中滚动；
       - 既有引用跳转 `showReference(messageId)` 也统一复用 `aroundSeq` 上下文定位能力。
     - `MessageTimeline.vue` 底部 `v-if="hasNewer"` 区域同时提供“加载更新消息”（`loadNewer`）与“返回最新消息”（`latest`）；加载更新页时保留当前滚动位置，直至接回最新消息流（`hasNewer === false`）。
   - **Markdown 正文安全关键词高亮（`web/src/domains/room/messageMarkdown.ts`、`MessageTimeline.vue`）**：
     - `renderMessage(content, capabilities, { ..., highlightKeyword })` 在 `markdown-it` 渲染阶段仅对安全文本内容进行关键词拆分高亮：
       - 行内 `text` token：拆分为普通文本与 `<mark class="search-highlight">` 包裹的转义文本，绝不修改链接 `href`、图片 `src`、标签属性或 Skill chip 结构；
       - `code_inline` 与 `fence`/`code_block`：先按关键词切分原始代码文本，各段经 `markdown.utils.escapeHtml` 转义后再用 `<mark class="search-highlight">` 包裹。
     - `MessageTimeline.vue` 接收 `highlightKeyword?: string`：
       - `highlightKeyword` 绑定当前生效的 `search.keyword`，关闭或清空搜索即清除所有正文高亮；
       - 目标消息定位后直接通过 `selectMessage` 复用既有 `.is-selected` 消息气泡选中样式，不额外新增气泡样式或脉冲动画。

## Implementation steps / 实施步骤

1. **后端上下文窗口与向后翻页**：
   - 修改 `src/conflua/application/dto/messages.py`、`src/conflua/application/rooms/ports.py`、`src/conflua/infrastructure/persistence/repositories/messages.py`、`src/conflua/application/rooms/queries.py`、`src/conflua/interfaces/http/messages/routes.py`、`src/conflua/interfaces/http/channels/routes.py`。
   - 在后端单元测试中补充 `around_seq`、`after_seq`、边界配额回补及互斥参数校验测试。
2. **前端 API、Store 与高亮纯逻辑**：
   - 更新 `web/src/services/roomApi.ts`（`MessageQuery` / `MessagePage`）与 `web/src/stores/rooms.ts`（`appendPage`）。
   - 新增 `web/src/domains/room/roomSearchHighlight.ts`（摘要截取与纯文本切分高亮）并扩展 `web/src/domains/room/messageMarkdown.ts` 支持 `highlightKeyword` 安全高亮。
3. **前端搜索状态、结果面板与时间线定位**：
   - 重构 `web/src/domains/room/useRoomSearch.ts` 为独立搜索状态与分页查询。
   - 新增 `web/src/domains/room/RoomSearchPanel.vue` 并更新 `RoomConversationHeader.vue`、`MessageTimeline.vue`、`useRoomDataSync.ts`、`RoomPage.vue`。
   - 补充 `web/src/domains/room/room-conversation.css`、`room-responsive.css` 与 `web/src/i18n/zh-CN.ts` / `en.ts` 中英文文案。
4. **前端单元测试与全量检查**：
   - 新增/更新 `roomSearchHighlight`、`messageMarkdown` 高亮、`useRoomSearch`、`rooms` Store（`appendPage`）及 `roomApi` 参数序列化单测。
   - 运行后端 `mypy` / `ruff` / `pytest` 与前端 `format` / `lint` / `typecheck` / `test`（显式日志无警告），并记录验证报告。

## Tasks and coordination / 子任务与协调

小变更不拆分子任务，由当前主会话按单计划顺序实施与验证：

- 方案修订、权威协调根与主责：`D:/SourceCodes/mywork/conflua` / `开发`（`0SH9J7YK002RN`）
- 阶段授权：用户于 2026-12-14 确认 Intent 决策（Q01 方案 A、Q02/Q03 采纳），随后通过 `/conflua:lead 推进实现，可使用助手 agy + hydrogen` 授权推进实现并允许拉起 `antigravity` + `gemini-4-hydrogen`（推理强度 `high`）助手并行实施后端。
- 并行分工：
  - 后端助手（`后端`，`antigravity` / `gemini-4-hydrogen` / `high`）：负责后端 `around_seq`、`after_seq`、`next_after_seq` 契约与后端单测（仅写 `src/conflua/` 与 `tests/unit/`）。
  - 主责（`开发`）：并行负责前端搜索状态解耦、缩略结果面板、安全高亮、上下文定位与双向翻页及前端单测（仅写 `web/`），随后审查后端真实 diff 并完成全量合流验收。

## Checks and review / 检查与审查记录

- 后端检查：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`
- 前端检查：`cd web && corepack pnpm format && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test -- --reporter=default --silent=false --no-color`
- 重点核查项：HTML/XSS 安全转义、Markdown 链接/代码块/图片/Skill chip 高亮不破坏布局、历史上下文内实时消息不断层、频道/房间切换与归档频道兼容、移动端窄屏与返回手势体验。
