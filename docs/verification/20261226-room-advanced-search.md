# Verification / 验证：room-advanced-search

最后修改时间: 2026-12-27 10:00:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [20261226-room-advanced-search.md](../intent/20261226-room-advanced-search.md)（`Accepted`）与 [20261226-room-advanced-search.md](../plan/20261226-room-advanced-search.md)（`Accepted`，修订 1），全部子任务 `T01`–`T04` 均已实施并完成合流审查（工作区 `D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `41de43a3`）：
  - **T01（频道 `T2`，后端结构化筛选与双库查询）**：
    - `src/conflua/infrastructure/persistence/orm/expressions.py`：新增 `time_at_or_after`、`time_before`（SQLite `julianday` / PostgreSQL 原生比较）。
    - `src/conflua/application/dto/messages.py`、`application/messages/ports.py`、`application/rooms/ports.py`、`application/rooms/queries.py`、`infrastructure/persistence/repositories/messages.py`、`interfaces/http/messages/routes.py`：在 `GET /api/channel/{channel_id}/message` 扩展 `sender_id`、`exclude_sender_id`、`recipient_id`、`exclude_recipient_id`、`group_id`、`exclude_group_id`、`group_name`、`exclude_group_name`、`term`、`exclude_term`、`after`、`before`、`seq_min`、`seq_max`、`has_reply`、`has_code`、`has_image`，保留既有 `keyword` 参数字面语义零改动。
  - **T02（频道 `T3`，前端查询语法解析与多词安全高亮）**：
    - `web/src/domains/room/roomSearchQuery.ts`（新建）：白名单操作符解析（`sender`/`from`、`to`/`mention`、`after`/`before`/`on`、`seq`、`has` 及否定）、双引号短语与转义、未注册 `k:v`/非法值/未闭合引号自动降级、活跃与软删同名全部成员解析、人类自定义显示名映射、本地日期转 UTC 区间及不可满足判定。
    - `web/src/domains/room/roomSearchHighlight.ts`、`messageMarkdown.ts`、`codeHighlight.ts`、`messageCollapse.ts`：升级为支持多关键词长词优先安全高亮，纯过滤（`highlightTerms = []`）不加 `<mark>` 且不禁用长消息折叠。
  - **T03（频道 `T4`，前端接口序列化与无 UI 改动接入）**：
    - `web/src/services/roomApi.ts`：结构化查询通过 `URLSearchParams` 重复 `append` 序列化（无 `[]` 后缀，兼容 FastAPI），标量查询保持原契约。
    - `web/src/domains/room/useRoomSearch.ts`、`RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue`：保持 `search.keyword` 为已提交原始查询串以兼容顶栏步进逻辑，新增 `highlightTerms` 与 `activeFilters`，支持不可满足查询本地空态短路及分页保持全部筛选条件。
  - **零 UI/交互改动边界核验**：经 `git status -sb` 与 `git diff --name-only` 复核，`RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`migrations/`、CLI/MCP 与 `ContextService` 全部零改动。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 后端 `test_message_window_repository.py` 与 `test_message_window_routes.py` 验证 `sender_id` OR / `exclude_sender_id` AND NOT、`recipient_id` / `group_id` / 大小写不敏感 `group_name` 组合筛选与排除；前端 `roomSearchQuery.test.ts` 与 `useRoomSearch.test.ts` 验证软删同名全部 `member_id` 解析、人类显示名（`preferences.userName`/`member.you`/`用户`/`You`/`me`/`我`）映射、正向 `sender:` 零匹配本地空态短路及 `-sender:不存在` 不误伤。 |
| A02 | 通过 | 后端验证多 `term` AND（大小写不敏感、`100%_ERROR` 字面无 LIKE 通配符风险）、`exclude_term` 与纯过滤分页；前端 `roomSearchQuery.test.ts` 验证双引号精确短语、转义、`"sender:literal"` / `"-dash"` 强制正文匹配及纯过滤 `highlightTerms === []`。 |
| A03 | 通过 | `test_postgresql_persistence.py` 验证 `time_at_or_after`/`time_before` 双库方言编译；`roomSearchQuery.test.ts` 验证本地日期 `after:`/`before:`/`on:` 转 UTC 左闭右开区间、`seq:N`/`seq:M..N` 交集、`has:reply\|code\|image` 正反与矛盾条件本地短路；`test_message_window_routes.py` 与 `test_room_reader.py` 验证后端非法范围/超限返回 `422 validation_error`。 |
| A04 | 通过 | `roomSearchQuery.test.ts` 验证 `http://example.com:8080/a`、`error:500`、`sender:`、`after:2026-02-30`、`seq:abc`、`has:unknown`、未闭合引号均安全降级为普通正文词；`test_message_window_repository.py` 与既有全量后端单测验证旧 `keyword` 字面语义零回归。 |
| A05 | 通过 | `roomSearchHighlight.test.ts`、`codeHighlight.test.ts`、`messageCollapse.test.ts` 与 `useRoomSearch.test.ts` 验证多词长词优先高亮、XSS 转义安全、纯过滤无 `<mark>` 且不禁用长消息折叠、`loadMoreResults` 完整透传 `activeFilters`。 |
| A06 | 通过 | `git diff --name-only` 确认 `RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`zh-CN.ts`、`en.ts` 零修改；`roomWorkbenchShortcuts.test.ts`、`useRoomSearch.test.ts`、`MessageTimeline.test.ts` 全部通过。 |
| A07 | 通过 | 前后端新增/更新单测全部通过；Python `mypy`/`ruff` 与前端 `format`/`lint`/`typecheck`/`test` 全绿零警告；`pytest tests/unit` 1590 passed（仅 1 项与本需求无关的 Windows 符号链接权限前置环境用例失败，见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 522 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`Success: no issues found in 10 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1343 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit/infrastructure/test_message_window_repository.py tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/interfaces/http/test_message_window_routes.py tests/unit/application/test_room_reader.py` | 通过（`42 passed in 2.44s`） |
| `uv run --locked --no-sync pytest tests/unit` | `1590 passed, 1 failed`；唯一失败为无关用例 `tests/unit/packaging/test_desktop_build.py::test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc`（`OSError: [WinError 1314] A required privilege is not held by the client`，Windows 未授予 symlink 权限所致） |
| `cd web && corepack pnpm format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && corepack pnpm lint` | 通过（0 errors / 0 warnings） |
| `cd web && corepack pnpm typecheck` | 通过（`vue-tsc --build` exit 0） |
| `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color` | 通过（`185 passed (185)` / `1192 passed (1192)`，零警告） |
| `git diff --check` | 通过（exit 0，无空白或冲突标记） |

## Risks and conclusion / 风险与结论

- **剩余风险与说明**：
  1. 本机 Windows 环境下 `tests/unit/packaging/test_desktop_build.py::test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc` 因缺少创建符号链接权限报 `WinError 1314`，与本次搜索变更完全无关。
  2. 严格遵循「零 UI 与交互改动」，未新增语法提示或自动补全 UI；如后续使用需要引导提示，可在独立小需求中补充轻量 placeholder 或帮助提示。
  3. 实际浏览器中组合输入语法、结果浮层与上下文高亮建议用户在本地服务顺手体验复核。
- **结论**：验收标准 `A01`–`A07` 全部满足，频道任务 `T1`–`T5` 均已收口置为 `done`。全部变更保留在工作区未提交，待用户确认是否提交。
- **建议提交信息**：
  ```text
  feat(room): add advanced query filter syntax for channel message search

  - Extend GET /api/channel/{channel_id}/message with structured filters (sender, recipient, group, multi-term case-insensitive substring, exclusions, UTC date range, seq range, reply/code/image flags) and dual SQLite/PostgreSQL expressions while keeping legacy keyword semantics intact
  - Add roomSearchQuery parser with whitelist degradation, human display name and soft-deleted member resolution, local-to-UTC date conversion, and unsatisfiable query short-circuiting
  - Upgrade search snippet, Markdown, code block highlighting, and message collapse rules to support multi-term highlighting and pure-filter searches without changing search UI or interactions
  - Add backend/frontend unit tests and Flow intent, plan, task, and verification docs
  ```
