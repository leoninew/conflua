# Task / 子任务 T01：pg-keepalive-and-timeouts

最后修改时间: 2026-12-25 10:16:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261225-pg-keepalive-and-dispatch-resilience.md](../../intent/20261225-pg-keepalive-and-dispatch-resilience.md)、[20261225-pg-keepalive-and-dispatch-resilience.md](../../plan/20261225-pg-keepalive-and-dispatch-resilience.md)（修订 1），对应频道任务 `T2`（父任务 `T1`）。
- 交付目标与验收：为 PostgreSQL 引擎补齐短周期 libpq TCP Keepalive 默认配置（支持 URL 覆盖与 `keepalives=0` 禁用）、运行时事务 `statement_timeout` 与连接级 `idle_in_transaction_session_timeout` 防护，同步配置模板、文档与单元测试；满足 `A01`、`A02`、`A05`、`A06`。
- 可写范围与前置依赖：无前置依赖。可写文件严格限定于：
  - `src/conflua/infrastructure/persistence/orm/dialect.py`
  - `src/conflua/infrastructure/persistence/orm/transaction.py`
  - `src/conflua/infrastructure/persistence/orm/database.py`
  - `src/conflua/infrastructure/persistence/dependencies.py`
  - `src/conflua/bootstrap/settings.py`
  - `src/conflua/bootstrap/storage.py`
  - `config/conflua.yaml`
  - `.env.example`
  - `migrations/README.md`
  - `tests/unit/infrastructure/test_postgresql_persistence.py`
  - `tests/unit/bootstrap/test_storage.py`
  - `tests/unit/bootstrap/test_config.py`
  - 本任务文档。
- 实施步骤与检查入口：
  1. 在 `dialect.py` 新增 Keepalive 默认常量（`keepalives=1`、`keepalives_idle=30`、`keepalives_interval=10`、`keepalives_count=3`、`tcp_user_timeout=30000`）与 `idle_in_transaction_timeout_seconds: int = 60` 参数；实现 URL 参数覆盖、`keepalives=0` 禁用分支以及 `options` 中 `idle_in_transaction_session_timeout` 去重追加逻辑（不覆盖用户显式值）。
  2. 在 `transaction.py` 新增 `POSTGRESQL_STATEMENT_TIMEOUT_SQL = "SET LOCAL statement_timeout = '60s'"`，在 `configure_transaction()` 中为 PostgreSQL 读/写事务统一设置 `SET LOCAL statement_timeout = '<N>s'`（位于写锁获取之前，默认 `60s` 高于默认 `lock_timeout=30s`），确保不触及 `migrations/postgresql/env.py` 迁移路径。
  3. 在 `database.py`、`persistence/dependencies.py`、`bootstrap/settings.py`（`DatabaseSettings`）与 `bootstrap/storage.py` 中新增并透传 `postgresql_statement_timeout_seconds`（默认 `60`，`1..600`）与 `postgresql_idle_in_transaction_timeout_seconds`（默认 `60`，`5..600`），保持默认参数向后兼容。
  4. 同步 `config/conflua.yaml`、`.env.example` 与 `migrations/README.md`。
  5. 更新并补充 `test_postgresql_persistence.py`、`test_storage.py`、`test_config.py` 单测（覆盖默认 Keepalive、`keepalives=0`、单项 URL 覆盖、`options` 含/不含 `idle_in_transaction_session_timeout`、读写事务 `statement_timeout`、配置范围校验与零密码泄露）。
  6. 必跑检查：
     - `uv run --locked --no-sync mypy src tests migrations`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/bootstrap/test_storage.py tests/unit/bootstrap/test_config.py`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，分支 `develop`，基线 `10cbae9b`（未执行 `git commit` / `git push`）。
- 实际变更（严格限定于可写范围，12 个业务/配置/文档/测试文件 + 本文档）：
  - `src/conflua/infrastructure/persistence/orm/dialect.py`：新增 `_DEFAULT_KEEPALIVES=1`、`_DEFAULT_KEEPALIVES_IDLE=30`、`_DEFAULT_KEEPALIVES_INTERVAL=10`、`_DEFAULT_KEEPALIVES_COUNT=3`、`_DEFAULT_TCP_USER_TIMEOUT_MS=30000`、`_DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS=60`；`create_postgresql_engine()` 新增 `idle_in_transaction_timeout_seconds: int = 60`，默认注入 Keepalive 与 `tcp_user_timeout`，`url.query.get("keepalives") == "0"` 时跳过全部 `keepalives_*` 默认注入，任意键已在 `url.query` 提供时保留原值不覆盖；按忽略大小写的 token 正则 `_IDLE_IN_TRANSACTION_OPTION_PATTERN` 检查 `options` 是否已含 `idle_in_transaction_session_timeout`，未含时追加 `-c idle_in_transaction_session_timeout=<N>s`，再追加 `-c search_path=<schema>`；原有敏感选项剥离、`pool_pre_ping=True` 与脱敏日志保持不变。
  - `src/conflua/infrastructure/persistence/orm/transaction.py`：新增 `POSTGRESQL_STATEMENT_TIMEOUT_SQL = "SET LOCAL statement_timeout = '60s'"`；`configure_transaction()` 新增 `postgresql_statement_timeout_seconds: int = 60`，对 PostgreSQL 读写事务均先执行 `SET LOCAL statement_timeout = '<N>s'`，写事务随后再调用 `acquire_postgresql_write_lock()`（默认 `60s > lock_timeout 30s`）；未触碰 `migrations/postgresql/env.py`。
  - `src/conflua/infrastructure/persistence/orm/database.py`、`src/conflua/infrastructure/persistence/dependencies.py`：新增并透传 `postgresql_statement_timeout_seconds: int = 60`（`Database`、`create_database`、`open_database_from_url`）与 `postgresql_idle_in_transaction_timeout_seconds: int = 60`（`open_database_from_url`、`migrate_database_from_url`），保持默认参数向后兼容。
  - `src/conflua/bootstrap/settings.py`、`src/conflua/bootstrap/storage.py`：`DatabaseSettings` 新增 `postgresql_statement_timeout_seconds: int = Field(default=60, ge=1, le=600)` 与 `postgresql_idle_in_transaction_timeout_seconds: int = Field(default=60, ge=5, le=600)`，并经 `open_database()` 与 `migrate_database()` 完整透传。
  - `config/conflua.yaml`、`.env.example`、`migrations/README.md`：同步新增两个超时配置默认值、Keepalive 默认值与 `database.url` query 覆盖/`keepalives=0` 禁用说明，以及 `statement_timeout` 不影响 DDL 迁移与 `55P03` / `503 database_busy` 语义说明。
  - `tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/bootstrap/test_storage.py`、`tests/unit/bootstrap/test_config.py`：补齐并更新默认 Keepalive、`keepalives=0` 禁用、单项 URL 覆盖、`options` 去重与子串防误判、读写事务 `statement_timeout` 顺序与 `Database` 透传、`storage` 透传及配置范围校验测试（共 85 用例，无外网依赖，无敏感信息或本机绝对路径）。
- 检查结果（定向针对 `T01` 范围，均通过）：
  - `uv run --locked --no-sync mypy src/conflua/infrastructure/persistence src/conflua/bootstrap/settings.py src/conflua/bootstrap/storage.py tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/bootstrap/test_storage.py tests/unit/bootstrap/test_config.py`：`Success: no issues found in 33 source files`
  - `uv run --locked --no-sync ruff check ...`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check ...`：`33 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/bootstrap/test_storage.py tests/unit/bootstrap/test_config.py`：`85 passed in 1.73s`
  - `git diff --check -- <T01 12 files>`：exit 0，无空白错误；`git diff --stat`：`12 files changed, 319 insertions(+), 7 deletions(-)`。
- 偏差：无。未触碰 `migrations/postgresql/env.py`、`src/conflua/infrastructure/dispatch/` 及 `tests/unit/infrastructure/dispatch/`。
- 风险与阻塞：无；全仓 `mypy`/`ruff`/`pytest` 待 `T02` 完成后由 `T03`（`T4`）统一复验。
