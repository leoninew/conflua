# Task / 子任务 T01：backend-search-filters

最后修改时间: 2026-12-27 09:51:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：[20261226-room-advanced-search.md](../../intent/20261226-room-advanced-search.md)、[20261226-room-advanced-search.md](../../plan/20261226-room-advanced-search.md)（修订 1），对应频道任务 `T2`（`0SN8Q4HH4065V`，父任务 `T1` `0SN8Q3HS4069Q`）。
- **交付目标与验收**：为 `GET /api/channel/{channel_id}/message` 扩展结构化筛选契约与 SQLite/PostgreSQL 双库仓储查询，同时保持既有 `keyword` 参数字面子串行为零变化；满足 `A01`、`A02`、`A03`、`A04`、`A07`（后端）。
- **可写范围与前置依赖**：无前置依赖（可与 `T02` 并行）。可写文件严格限定于：
  - `src/conflua/infrastructure/persistence/orm/expressions.py`
  - `src/conflua/application/dto/messages.py`
  - `src/conflua/application/messages/ports.py`
  - `src/conflua/application/rooms/ports.py`
  - `src/conflua/application/rooms/queries.py`
  - `src/conflua/infrastructure/persistence/repositories/messages.py`
  - `src/conflua/interfaces/http/messages/routes.py`
  - `tests/unit/infrastructure/test_message_window_repository.py`
  - `tests/unit/infrastructure/test_postgresql_persistence.py`
  - `tests/unit/interfaces/http/test_message_window_routes.py`
  - `tests/unit/application/test_room_reader.py`
  - 本任务文档。
- **共享约束**：严禁改动 `migrations/`、`src/conflua/application/context/`、`src/conflua/interfaces/http/channels/routes.py`、CLI/MCP 代码以及 `web/` 目录；严禁改变既有 `keyword` 参数语义。
- **实施步骤与检查入口**：
  1. 在 `expressions.py` 参照 `time_at_or_before` 新增双库时间比较函数 `time_at_or_after`（`>=`）与 `time_before`（`<`），确保 SQLite 使用 `julianday(...)`、PostgreSQL 使用原生时间比较。
  2. 在 `application/dto/messages.py` 定义不可变 `MessageSearchFilter` 及规整/校验逻辑（去空去重、每类列表上限 20、单项上限 200 字符、UTC 规整、`seq_min <= seq_max` 与 `created_after < created_before` 校验，非法时抛 `RoomInputError(..., code="validation_error")`）。
  3. 在 `application/messages/ports.py`、`application/rooms/ports.py`、`application/rooms/queries.py` 为 `page` / `_page_in_scope` / `select_window` / `select_around_window` 透传可选 `search_filter: MessageSearchFilter | None = None`。
  4. 在 `repositories/messages.py` 的 `_base_window_criteria` 中实现全部筛选条件拼接：
     - `sender_ids`（OR `IN`）、`exclude_sender_ids`（AND NOT `IN`）；
     - 正向 `recipient_ids` / `group_ids` / `group_names`（组内 `or_(EXISTS recipients, EXISTS group_mentions)`，其中 `group_names` 使用 `func.lower(MessageGroupMentionRecord.group_name).in_(...)`）；
     - 否定 `exclude_recipient_ids` 与 `exclude_group_ids`/`exclude_group_names`（各自 `~EXISTS`）；
     - `terms`（逐项 AND + `literal_contains(func.lower(content), func.lower(literal(t)))`）与 `exclude_terms`（逐项 AND NOT 大小写不敏感字面子串）；
     - `created_after` / `created_before`、`seq_min` / `seq_max`、`has_reply` / `has_code` / `has_image`；
     - 既有 `keyword` 分支保持原样不动。
  5. 在 `interfaces/http/messages/routes.py` 的 `list_messages` 暴露对应 Query 参数（`sender_id`、`exclude_sender_id`、`recipient_id`、`exclude_recipient_id`、`group_id`、`exclude_group_id`、`group_name`、`exclude_group_name`、`term`、`exclude_term`、`after`、`before`、`seq_min`、`seq_max`、`has_reply`、`has_code`、`has_image`）并组装 `MessageSearchFilter`。
  6. 补齐后端单元测试：
     - `test_postgresql_persistence.py`：`time_at_or_after` 与 `time_before` 在 SQLite / PostgreSQL 方言编译断言；
     - `test_message_window_repository.py`：各筛选维度单测与组合分页（`before_seq`）、大小写不敏感与 `%`/`_` 字面安全、分组历史 `group_name` 匹配、既有 `keyword` 回归；
     - `test_room_reader.py` 与 `test_message_window_routes.py`：重复查询参数绑定、范围边界校验 `422 validation_error`、游标互斥兼容。
  7. 必跑检查：
     - `uv run --locked --no-sync mypy src tests migrations`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_message_window_repository.py tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/interfaces/http/test_message_window_routes.py tests/unit/application/test_room_reader.py`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `41de43a3`，未执行 `git commit` / `git push`）。
- **实际变更与偏差**：无范围偏差，全部变更严格位于可写范围（7 个业务文件 + 4 个单测文件）：
  - `src/conflua/infrastructure/persistence/orm/expressions.py`：新增 `time_at_or_after`（`>=`）与 `time_before`（`<`）双库时间比较表达式（SQLite `julianday` / PostgreSQL 原生比较），并将 `time_at_or_before` 放宽以兼容非空 `datetime` 列。
  - `src/conflua/application/dto/messages.py`：新增不可变 `MessageSearchFilter`、`validate_message_search_filter`、`build_message_search_filter`（去空去重、单类上限 20 项/每项 200 字符、UTC 规整、`seq_min <= seq_max` 与 `created_after < created_before` 校验，违规抛 `RoomInputError(..., code="validation_error")`）。
  - `src/conflua/application/messages/ports.py`、`src/conflua/application/rooms/ports.py`、`src/conflua/application/rooms/queries.py`：为 `page` / `_page_in_scope` / `select_window` / `select_around_window` 透传可选 `search_filter`，为空时不改变既有调用签名以兼容历史单测。
  - `src/conflua/infrastructure/persistence/repositories/messages.py`：实现 `_search_filter_criteria`，支持发送者 OR/排除、接收者/分组 OR/排除（含 `message_group_mentions.group_name` 大小写不敏感匹配）、多词 AND/排除（`literal_contains(func.lower(...), func.lower(...))` 大小写不敏感且无 `%`/`_` 通配符风险）、时间区间、序号区间与 `has_reply`/`has_code`/`has_image` 正反筛选，保留原 `keyword` 分支零改动。
  - `src/conflua/interfaces/http/messages/routes.py`：`GET /api/channel/{channel_id}/message` 暴露全部可选结构化查询参数。
  - `tests/unit/infrastructure/test_postgresql_persistence.py`、`test_message_window_repository.py`、`tests/unit/application/test_room_reader.py`、`tests/unit/interfaces/http/test_message_window_routes.py`：补齐双库编译、仓储组合筛选/分页、Reader 校验与 HTTP 路由单测。
- **检查结果**：
  - `uv run --locked --no-sync mypy src tests`：通过（522 source files, 0 issues）
  - `uv run --locked --no-sync mypy migrations`：通过（10 source files, 0 issues）
  - `uv run --locked --no-sync ruff check .`：通过（All checks passed）
  - `uv run --locked --no-sync ruff format --check .`：通过（1343 files already formatted）
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_message_window_repository.py tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/interfaces/http/test_message_window_routes.py tests/unit/application/test_room_reader.py`：通过（42 passed in 2.44s）
- **风险与阻塞**：无。
