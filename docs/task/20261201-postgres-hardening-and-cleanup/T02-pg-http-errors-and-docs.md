# 任务 T02 · HTTP 错误契约补齐与文档同步
最后修改时间: 2026-12-01 22:20:32

## 审查状态

Accepted

## 分配信息

- 分配编号：`PGH-T02-20261201-01`
- 执行者：`中级开发`（`0SD6TRCCC011Q`）
- 权威计划：[总计划](../../plan/20261201-postgres-hardening-and-cleanup.md)（修订 `1`）
- 授权依据：频道 `0SD6T3PJW037Q` `seq: 6`
- 代码工作区与基线：`d:/sourcecodes/mywork/conflua`（基线 `c77f326`，严禁修改 `web/` 下其他成员正在变更的文件）

## 实施范围与要求

### 1. HTTP 锁超时错误契约映射（不破坏分层导入）
- 修改 `src/conflua/interfaces/http/exception_handlers.py`：
  - 严守架构分层边界：`interfaces` 层**不得**导入 `sqlalchemy`、`psycopg` 或 `infrastructure/persistence`。
  - 新增轻量判断函数（如 `_is_database_lock_timeout(exc: BaseException) -> bool`），遍历异常及其 `orig` / `__cause__` 链，检测 PostgreSQL 锁超时 SQLSTATE `55P03`（`getattr(item, "sqlstate", None) == "55P03"`）或 SQLite 锁忙特征（`OperationalError` 且消息包含 `database is locked` / `lock timeout`）。
  - 在 `unexpected_exception_handler` 中命中时返回 `503` JSON 错误响应（`code="database_busy"`，文案清晰提示数据库正忙请稍后重试），并记录带 `request_id` 的告警日志。

### 2. 文本输入层前置拦截 NUL（`\x00`）字节
- 检查 `src/conflua/domain/rooms/`（`models/`、`rules.py`、`channels.py`、`members.py`、`names.py`、`groups.py`）与 `src/conflua/application/dto/` 中持久化到数据库 `TEXT` 列的外部文本输入（聊天室名称/工作区/描述、频道名称/描述、成员名称、分组名称、会话名称、消息正文、检索 keyword 等）：
  - 在现有集中校验入口（如 `domain/rooms/names.py`、`domain/rooms/rules.py`、`application/dto/` Pydantic validator）统一拒绝包含 `"\x00"` 的字符串，抛出 `RoomInputError` 或 `ValueError`（由 HTTP 统一映射为 `422`），避免打到 PostgreSQL `TEXT` 列触发 `500`。
  - 实现保持集中、最小侵入，避免逐字段重复粘贴逻辑。

### 3. 文档同步更新
1. `migrations/README.md`：
   - 更新 SQLite 基线说明（改为单基线 `relax_session_runtime_20261129`，移除 `baseline_20261128` 升级说明与 `UPGRADEABLE_REVISIONS` 引用）；
   - 修改结构步骤同步补充 `POSTGRESQL_MIGRATION_HEAD`；
   - PostgreSQL 章节补充：服务端已前置拦截 `\x00` 输入返回 422；说明默认使用直连或放行启动 `options` 的连接池（PgBouncer 事务模式需放行 `options` 或直连）；说明 `public` schema 空库检测会忽略扩展所属对象。
2. `README.md`：核对并同步最新 `data.directory` 与 PG/SQLite 配置说明（移除任何旧路径兼容表述）。
3. `CONTRIBUTING.md`：移除 `tests/integration` 与 `pytest -m integration` 相关段落，说明仓库仅保留单元测试。
4. `docs/design/backend-architecture.md`：
   - 更新第 109–111 行：移除“SQLite 默认沿用数据库文件的父目录和历史锁路径”；修正 `persistence/orm/` 描述（补充 `expressions.py`、`transaction.py`、`dialect.py` 的 SQLite/PostgreSQL 职责，移除过时的 `persistence/stores/` 表述）；
   - 更新第 113–130 行：移除 `tests/integration` 运行入口及集成测试段落。
5. `docs/guide/tsid-primary-keys.md`：移除 `[TSID 集成用例](../../tests/integration/test_tsid_primary_keys.py)` 与 `pytest -m integration` 段落及首段过时的集成用例表述。

### 4. 对应单元测试
- 在 `tests/unit/interfaces/` 与 `tests/unit/domain/` 补充精简单元测试验证 `55P03` 映射 `503` 与 NUL 字节校验入口（不触碰 T01 与 T03 负责的测试文件）。

## 独占可写文件范围

- `src/conflua/interfaces/http/exception_handlers.py`
- `src/conflua/interfaces/http/routes.py`（集中收口 `api_router` 路径/查询参数与 `X-Conflua-Session-Id` 头 NUL 校验）
- `src/conflua/interfaces/http/messages/routes.py`（仅 GET `keyword` 参数 NUL 校验）
- `src/conflua/interfaces/http/channels/routes.py`（仅 GET `keyword` 参数 NUL 校验）
- `src/conflua/domain/rooms/**`（仅 NUL 字节校验相关模块）
- `src/conflua/application/dto/**`（仅 NUL 字节校验相关模块）
- `migrations/README.md`
- `README.md`
- `CONTRIBUTING.md`
- `docs/design/backend-architecture.md`
- `docs/guide/tsid-primary-keys.md`
- 领域层单测（`tests/unit/domain/`，不触碰 `tests/unit/interfaces/`）
- 本文档回报章节

## 接收与进展记录

- 2026-12-01 21:52:48 接收 `PGH-T02-20261201-01`，核对方案修订 `1`、授权 `seq: 6`、派发 `seq: 12` 及共享工作区 `HEAD c77f326`。遵守 T02 独占文件范围。先核对异常处理链和文本输入，再同步活跃文档并运行定向单测、类型和格式检查。
- 按频道 `seq: 17` 的修订 `2` 保留领域正向单测。按 `seq: 19` 将消息列表和频道快照的 GET `keyword` 接入相同的 NUL 校验。
- 根据 T03 复验 `seq: 28` 和架构授权 `seq: 29` 补齐路由层集中校验。

## 交付与检查证据

- 交付为共享工作区 `c77f326` 上的 T02 差异。`unexpected_exception_handler` 沿 `orig` 和 `__cause__` 识别 PostgreSQL `55P03` 与 SQLite 锁忙，统一返回 `503/database_busy`。告警使用响应的 `X-Request-Id`，消息为固定文案。
- `domain/rooms/text.py` 提供共用校验，覆盖消息正文与引用、房间名称和工作区、频道名称和描述、成员和分组、会话文本、消息更新与上下文筛选。两处 GET 检索也使用该校验，并继续限制为 200 字符。Pydantic 将非法输入交给现有 `422/validation_error` 处理器。聊天室描述由服务填充。
- 五份活跃文档已同步 SQLite 单基线、统一本地数据目录与锁路径、PostgreSQL 版本及连接池要求、扩展所属对象和纯单测政策。

| 检查 | 结果 |
| --- | --- |
| `uv run --locked --no-sync pytest -q tests/unit/domain tests/unit/application/test_request_contracts.py tests/unit/application/test_context_provision.py tests/unit/application/test_message_service.py tests/unit/application/test_channel_service.py tests/unit/application/test_room_service.py tests/unit/application/test_member_binding.py tests/unit/application/test_member_groups.py tests/unit/application/test_member_models.py tests/unit/application/test_session_rename.py` | 149 项通过 |
| 定向 `uv run --locked --no-sync mypy`、`ruff check`、`ruff format --check` | 38 个文件通过 |
| `git diff --check`（T02 路径）和活跃文档旧入口搜索 | 通过 |
| Pydantic 请求 DTO schema 静态生成 | 房间、频道、消息字段原有长度约束保留 |

### `seq: 29` 复验修订

- `api_router` 注册 `HTTPConnection` 依赖，在各路由的数据库作用域和标识符查询之前检查路径参数值、所有查询参数键和值及 `X-Conflua-Session-Id` 请求头。命中 NUL 时，HTTP 走 `422/validation_error`，WebSocket 抛出策略违规异常 `1008`。
- 按锁定版本的 FastAPI 源码核对了依赖顺序。父路由依赖排在子路由依赖之前，并在处理函数的依赖之前执行。
- 针对 `src/conflua/interfaces/http/routes.py` 运行 `uv run --locked --no-sync mypy`、`ruff check`、`ruff format --check` 和 `git diff --check`，均通过。修订后的全量复验由 T03 承接。
