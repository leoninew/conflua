# Task / 子任务 T01：backend-read-cursors

最后修改时间: 2026-12-28 23:59:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：`docs/intent/20261228-read-cursors-sync.md`、`docs/plan/20261228-read-cursors-sync.md`（Rev 1，频道任务 `T1` / `0SNXXEEK40FR6`）
- 交付目标与验收：
  - `A01`：`read-cursors.json` 独立轻量存储（与 `ui-order.json` / `preferences.json` 同目录）、线程安全原子读写、单调递增合并、坏文件容错且不覆写损坏原文件、磁盘 I/O 错误返回 503 `read_cursors_read_failed` / `read_cursors_save_failed`。
  - `A02`：`GET /api/channel/message-heads` 为每条活跃频道返回 `seenSeq`（首次缺失文件自动以当前 `latestSeq` 建基线并持久化 `initialized: true`，损坏原文件不覆写且降级返 `latestSeq`）；新增 `PATCH /api/channel/read-cursors` 绕过 `RequestTransactionMiddleware` 并返回合并结果。
- 可写范围与前置依赖：
  - 仅修改 Python 后端与后端测试（`src/conflua/**`、`tests/**`）及本任务文档的交付章节；严禁修改 `web/**` 文件。
  - 模仿现有 `ui_order` 分层布局新增：
    - `src/conflua/application/dto/read_cursors.py`
    - `src/conflua/application/errors/read_cursors.py`
    - `src/conflua/application/read_cursors/{__init__.py,ports.py,service.py}`
    - `src/conflua/infrastructure/read_cursors/{__init__.py,dependencies.py,store.py}`
    - `src/conflua/bootstrap/read_cursors.py`
    - `src/conflua/interfaces/http/read_cursors/{__init__.py,dependencies.py,routes.py}`
  - 接线修改：
    - `src/conflua/application/dto/rooms.py`（`ChannelMessageHead` 新增 `seen_seq: int = 0`）
    - `src/conflua/interfaces/http/channels/routes.py`（`channel_message_heads` 注入 `ReadCursorsDependency` 合并 `seen_seq` + 首次基线）
    - `src/conflua/interfaces/http/dto.py`、`dependencies.py`、`routes.py`、`middleware.py`（豁免 `/api/channel/read-cursors`）、`exception_handlers.py`
    - `src/conflua/bootstrap/http.py`（初始化并注入 `read_cursors`，与 `ui_order_root` 保持一致）
  - 新增/更新测试：
    - `tests/unit/interfaces/test_read_cursors.py`（参照 `test_ui_order.py` 全面覆盖路径、缺失、坏 JSON/UTF-8 不覆写、部分损坏、首次基线、新建频道默认 `0`、单调递增不回退、重复无实质增长不落盘、事务中间件豁免、503/422 错误）
    - 确认并按需适配 `tests/unit/application/test_room_reader.py`、`tests/unit/interfaces/http/test_room_metadata_resilience.py` 等现有测试。
- 实施步骤与检查入口：
  1. 实现 `read_cursors` DTO、异常、文件存储（区分 `missing` / `corrupt` / `valid` 状态，防止损坏文件被 `ensure_initialized` 覆写）与服务层。
  2. 完成 HTTP 路由、异常映射、中间件豁免与 `build_app` / `channel_message_heads` 接线。
  3. 编写完备单测并运行：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check src tests`
     - `uv run --locked --no-sync ruff format --check src tests`
     - `uv run --locked --no-sync pytest tests/unit`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，分支 `develop`（基线 `cbf5189e`），未触碰 `web/**` 及未跟踪目录 `target/`。
- 实际变更与偏差：
  - 新增 `read_cursors` 分层模块（对齐 `ui_order` 结构）：
    - `src/conflua/application/dto/read_cursors.py`（`ReadCursors`、`ReadCursorUpdate`、`UpdateReadCursors`、`UpdatedReadCursors`、`parse_stored_read_cursors`；严格校验 `roomId`/`channelId` 1..256 字符无控制字符与 `seenSeq` 严格非负整数拒绝 `bool`）
    - `src/conflua/application/errors/read_cursors.py`（`ReadCursorsReadError`、`ReadCursorsWriteError`，并在 `src/conflua/application/errors/__init__.py` 导出）
    - `src/conflua/application/read_cursors/{__init__.py,ports.py,service.py}`（`ReadCursorsLoadState`、`ReadCursorsSnapshot`、`ReadCursorsStore`、`ReadCursorsService`）
    - `src/conflua/infrastructure/read_cursors/{__init__.py,dependencies.py,store.py}`（`FileReadCursorsStore`：区分 `missing` / `corrupt` / `valid`、线程锁 + 临时文件 `fsync` + `os.replace` 原子写盘、损坏文件不覆写、单调递增合并且无实质增长不写盘、首次初始化失败记 warning 降级返回 `latestSeq`）
    - `src/conflua/bootstrap/read_cursors.py`（`READ_CURSORS_FILENAME = "read-cursors.json"`、`resolve_read_cursors_path`、`create_read_cursors_service`）
    - `src/conflua/interfaces/http/read_cursors/{__init__.py,dependencies.py,routes.py}`（`PATCH /api/channel/read-cursors` 与 `ReadCursorsDependency`）
  - 接线修改：
    - `src/conflua/application/dto/rooms.py`：`ChannelMessageHead` 新增 `seen_seq: int = 0`（序列化 `seenSeq`）。
    - `src/conflua/interfaces/http/channels/routes.py`：`GET /api/channel/message-heads` 注入 `ReadCursorsDependency` 合并 `seenSeq` 与首次自动基线，保留 `X-Conflua-Active-Agents`。
    - `src/conflua/interfaces/http/routes.py`：在 `channel_router` 之前注册 `read_cursors_router`，避免与 `PATCH /api/channel/{channel_id}` 路由冲突。
    - `src/conflua/interfaces/http/middleware.py`：仅豁免 `/api/channel/read-cursors`，保留 `/api/channel/message-heads` 事务包裹。
    - `src/conflua/interfaces/http/exception_handlers.py`：映射 `ReadCursorsReadError` / `ReadCursorsWriteError` 为 503 `read_cursors_read_failed` / `read_cursors_save_failed`。
    - `src/conflua/interfaces/http/dto.py`、`src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`：将 `read_cursors` 装配进 `HttpDependencies`、`app.state`、`create_app` / `build_app`，路径根目录与 `ui_order_root` 保持一致。
  - 测试新增与适配：
    - 新增 `tests/unit/interfaces/test_read_cursors.py`（19 项单测，覆盖路径解析、缺失不建文件、坏 JSON/坏 UTF-8/非对象根不覆写且降级返 `latestSeq`、部分损坏过滤、首次基线及空列表初始化、首次落盘失败 warning 降级、单调递增合并与按序去重、无增长不落盘、422 校验含拒绝 `bool`/负数/控制字符/超限、503 读写错误映射、事务中间件豁免与非豁免验证，以及 `build_app` 端到端闭环）。
    - 适配 `tests/unit/interfaces/http/test_room_metadata_resilience.py`：手动构造 `create_http_dependencies` 时注入 `tmp_path` 隔离的 `read_cursors`。
  - 偏差：无。
- 检查结果：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 553 source files`）。
  - `uv run --locked --no-sync ruff check src tests`：通过（`All checks passed!`）。
  - `uv run --locked --no-sync ruff format --check src tests`：通过（`556 files already formatted`）。
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1682 passed, 2 skipped`，其中 `tests/unit/interfaces/test_read_cursors.py` 19/19 通过）。
- 风险与阻塞：无。
