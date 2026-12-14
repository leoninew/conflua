# Verification / 验证：room-search-context

最后修改时间: 2026-12-14 15:44:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 `docs/intent/20261214-room-search-context.md`（`Accepted`）与 `docs/plan/20261214-room-search-context.md`（`Accepted`），全部交付项均已落地并完成前后端合流审查：
  - **后端（频道任务 T1 `0SH9ZFXCM02QK`，执行者 `后端` / `antigravity` + `gemini-4-hydrogen`）**：
    - `src/conflua/application/dto/messages.py`：`MessagePage` 补充可选字段 `next_after_seq: int | None = None`（驼峰序列化 `nextAfterSeq`）。
    - `src/conflua/application/messages/ports.py`、`src/conflua/infrastructure/persistence/repositories/messages.py`：实现 `select_around_window`（居中前后配额与单侧不足自动回补）并完善 `select_window(..., after_seq=..., forward=True)` 的双向标志返回值。
    - `src/conflua/application/rooms/ports.py`、`src/conflua/application/rooms/queries.py`、`src/conflua/interfaces/http/messages/routes.py`、`src/conflua/interfaces/http/channels/routes.py`：`/channel/{channel_id}/message` 与 `/snapshot` 暴露 `after_seq` / `around_seq`，并校验 `before_seq`、`after_seq`、`around_seq` 互斥（冲突时按项目统一规则返回 `RoomInputError(..., code="validation_error")` -> HTTP `422`）。
    - **合流审查补正**：审查真实 diff 时发现 `src/conflua/application/context/service.py` 的 `ContextService.provide` 在 `after_seq`（`forward=True`）路径仍解包第 2 个返回值为 `more`；主责已顺手修正为 `more = has_newer if forward else has_older` 并同步更新 `tests/unit/application/test_context_provision.py`，避免 `member_context(after_seq=...)` 产生分页误判。
  - **前端（频道任务 T2 `0SH9ZG2FR011M`，执行者 `开发`）**：
    - `web/src/services/roomApi.ts`、`web/src/stores/rooms.ts`：补充 `afterSeq`、`aroundSeq`、`nextAfterSeq` 及 `appendPage`。
    - `web/src/domains/room/roomSearchHighlight.ts`、`web/src/domains/room/messageMarkdown.ts`：实现大小写不敏感纯文本摘要截取（围绕首个命中点前后留白与省略号）及基于 `markdown-it` 文本/代码 token 的无 XSS 安全高亮。
    - `web/src/domains/room/useRoomSearch.ts`、`web/src/domains/room/RoomSearchPanel.vue`、`web/src/domains/room/RoomConversationHeader.vue`、`web/src/domains/room/MessageTimeline.vue`、`web/src/domains/room/useRoomDataSync.ts`、`web/src/domains/room/RoomPage.vue`：解耦搜索状态与主时间线，顶部搜索栏采用纯文本位置计数（`current / total` / “无结果”）、`↑`/`↓` 切换、`≡` 列表开关与最右侧 `×` 关闭搜索，下方直接展示无冗余标题栏的缩略结果浮层与“查看上下文”居中定位（消息气泡复用既有 `.is-selected` 选中样式、正文关键词持续高亮，支持向下加载更新消息），引用跳转与任务来源消息跳转也统一复用居中上下文能力。
    - `web/src/domains/room/room-conversation.css`、`room-responsive.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：补齐桌面与移动端响应式样式及中英文文案。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `useRoomSearch.ts` 独立拉取命中记录（最新命中优先、分页 `loadMoreResults`），`RoomSearchPanel.vue` 展示发送者、`#seq`、时间、围绕命中点截取的 1–2 行缩略摘要、“查看上下文”按钮与空态；由 `web/tests/domains/room/useRoomSearch.test.ts` 与 `roomSearchHighlight.test.ts` 验证。 |
| A02 | 通过 | `roomSearchHighlight.ts` 使用纯文本切片配合 `<mark class="search-highlight">` 渲染；`messageMarkdown.ts` 在 `text`/`code_inline`/`code_block`/`fence` 规则中先切分再 `escapeHtml`，不破坏链接 URL、图片与 Skill chip，且转义 `<script>` 等危险标签；由 `roomSearchHighlight.test.ts` 验证。 |
| A03 | 通过 | 后端 `select_around_window` 与 `/channel/{channel_id}/snapshot`（`around_seq`）一次返回目标前后紧邻消息（`test_message_window_repository.py`、`test_message_window_routes.py`、`test_room_reader.py`）；前端 `jumpToMessageContext` 选中目标（复用既有 `.is-selected` 气泡选中样式）并居中滚动。 |
| A04 | 通过 | `MessageTimeline.vue` 在 `hasNewer` 时同时展示“加载更新消息”与“返回最新消息”，`useRoomDataSync.loadNewer` 调用 `afterSeq` + `roomsStore.appendPage`（`rooms.test.ts` 验证）并保持阅读位置；`applyMessages` 在 `hasNewer` 为真时不追加断层新消息；清空/关闭搜索即清除 `keyword` 与高亮。 |
| A05 | 通过 | 切换频道/房间时 `resetSearch` 重置搜索状态；切离 chat 标签自动收起结果浮层；移动端窄屏自适应宽度与返回手势优先收起结果面板再关闭搜索；归档频道支持只读搜索与上下文跳转。 |
| A06 | 通过 | 中英文文案同步补齐（`web/tests/i18n.test.ts` 通过）；前后端全部检查与单元测试全绿且零警告。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（447 个源文件无错误） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 个源文件无错误） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（1022 files already formatted） |
| `uv run --locked --no-sync pytest tests/unit tests/integration/test_repository_sql.py` | 通过（1087 passed in 20.85s） |
| `cd web && corepack pnpm format` | 通过（All matched files use Prettier code style） |
| `cd web && corepack pnpm lint` | 通过（0 errors / 0 warnings） |
| `cd web && corepack pnpm typecheck` | 通过（`vue-tsc --build` 退出码 0） |
| `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color` | 通过（107 个测试文件 / 796 项用例全部通过且无警告） |
| `git diff --check` | 通过（无空白/冲突标记问题） |

## Risks and conclusion / 风险与结论

- 风险核查：
  - 后端互斥参数错误沿用仓库统一契约 `RoomInputError(..., code="validation_error")`（HTTP `422`），未改动全局异常处理语义。
  - `ContextService.provide` 与 `select_window(..., after_seq=..., forward=True)` 的返回语义已在合流阶段同步对齐并通过单测。
  - 浏览器端视觉交互（实际点击搜索、滚动居中与移动端窄屏布局）建议用户在本地开发服上顺手体验确认；代码逻辑与全部自动检查均已通过。
- 结论：验收标准 `A01`–`A06` 全部满足，频道任务 T1、T2 已标记 `done`，所有变更保留在工作区未提交，待用户决定是否提交及是否移除临时助手成员 `后端`（`0SH9ZD4NM01DH`）。
- 建议提交信息：
  ```text
  feat(room): add search snippets, highlighting, and context jump

  - Extend channel message and snapshot queries with around_seq, after_seq, and next_after_seq while keeping ContextService forward pagination aligned
  - Decouple room search from the main timeline with a floating thumbnail results panel, snippet extraction, and quick match stepping
  - Add XSS-safe keyword highlighting for search snippets and rendered Markdown messages, plus centered context jump and bidirectional paging
  - Add backend and frontend unit tests and SpecFlow intent, plan, and verification records
  ```
