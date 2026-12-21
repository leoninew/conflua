# Task / 子任务 T02：pg-schema-and-advisory-locks

最后修改时间: 2026-12-21 11:22:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261221-pg-multitenant-and-storage-config.md`、`docs/plan/20261221-pg-multitenant-and-storage-config.md`（`T02`、`rev-1`）
- 交付与验收：实现 PostgreSQL Schema-per-Tenant 持久化/迁移、按 schema 隔离的 PG 写锁与 `DeliveryRunner` PG session 级咨询锁护栏，对应 A01、A04。
- 工作范围与直接依赖：
  - 直接前置任务：`T01`（需 `DatabaseSettings.postgresql_schema` 契约与校验已审查接受）。
  - 可写文件：`migrations/postgresql/env.py`、`migrations/postgresql/sql/0001_baseline/01_schema.up.sql`、`migrations/postgresql/versions/0004_channel_base_branch.py`、`src/conflua/infrastructure/persistence/orm/dialect.py`、`src/conflua/infrastructure/persistence/orm/transaction.py`、`src/conflua/infrastructure/persistence/orm/database.py`、`src/conflua/infrastructure/persistence/migrations.py`、`src/conflua/infrastructure/persistence/dependencies.py`、`src/conflua/bootstrap/storage.py`、`src/conflua/infrastructure/dispatch/lock.py`、`src/conflua/infrastructure/dispatch/delivery.py`、`src/conflua/infrastructure/dispatch/dependencies.py`、`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/infrastructure/dispatch/test_delivery_runner.py`、`tests/unit/bootstrap/test_storage.py`。
  - 共享约束：不触碰 `infrastructure/images/`、`bootstrap/dependencies.py`（归 T03）与 `bootstrap/http.py`（归 T04）；保持 `schema="public"` 默认兼容。
- 技术方案与检查：
  1. 移除 `migrations/postgresql/sql/0001_baseline/01_schema.up.sql` 首行 `SET LOCAL search_path TO public;`；同步修复 `migrations/postgresql/versions/0004_channel_base_branch.py` 硬编码 `public.alembic_version`（读取并校验 `op.get_context().opts.get("version_table_schema") or POSTGRESQL_SCHEMA`，执行 `ALTER TABLE "{schema}".alembic_version ALTER COLUMN version_num TYPE varchar(255)`，兼容在线与离线模式）。
  2. 在 `orm/dialect.py` 提供 `POSTGRESQL_SCHEMA = "public"` 与 `validate_postgresql_schema(schema)`（校验 `^[a-z_][a-z0-9_]{0,62}$` 且拒绝 `pg_` 前缀，严守 `infrastructure/` 不导入 `bootstrap/`），参数化 `create_postgresql_engine(..., schema=POSTGRESQL_SCHEMA)` 拼接 `-c search_path={schema}`；参数化 `migrations.py`、`migrations/postgresql/env.py`（在线模式锁后按需 `CREATE SCHEMA IF NOT EXISTS "{schema}"`、执行 `SET LOCAL search_path TO "{schema}"`、设置 `version_table_schema=schema` 与 `check_database_revision(..., schema=schema, for_migration=True)`；离线模式同步支持 `postgresql_schema`）、`persistence/dependencies.py`、`bootstrap/storage.py`。
  3. 在 `orm/transaction.py` / `orm/database.py` 实现按 schema 派生的 signed int64 写锁 key（`"public"` 保留原 `POSTGRESQL_WRITE_LOCK`，其余用 `blake2b(f"conflua:write:{schema}", digest_size=8)` signed int64）与独立派发锁 key（`blake2b(f"conflua:dispatch:{schema}", digest_size=8)` signed int64）；`Database` 记录 `self.postgresql_schema` 并在 `_open_session(write=True)` 透传。
  4. 在 `dispatch/lock.py` 抽离 `DispatchLock` Protocol 并实现 `PostgresDispatchLock(engine, schema, *, logger=None)`：使用独立连接 `engine.connect().execution_options(isolation_level="AUTOCOMMIT")`（禁止留在 `idle in transaction`）执行 `pg_try_advisory_lock` / `pg_advisory_unlock`，获取失败或 `SQLAlchemyError`/`OSError` 时关闭连接并记录不含 DSN 的告警日志返回 `False`，`release()` 幂等且在 `finally` 释放连接；`create_delivery_runner` 对 PG 后端使用 `PostgresDispatchLock`、SQLite 保持 `SubmitterLock`。
  5. 检查入口：`uv run --locked --no-sync mypy src tests migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/dispatch/test_delivery_runner.py tests/unit/bootstrap/test_storage.py`。

## Handoff and reception / 交接与接收

- 分配与授权：已获频道 `1221`（`seq: 2`）授权，`T01` 已审查接受；分配编号 `T02-A1`，主责 `产品`（`0SKGBWX1803A4`）→ 执行者 `后端开发`（`0SKGD4DGW03SJ`）。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`、`develop@0b5d40b` + 已接受的 `T01` 变更。
- 回报位置与渠道：写入本文件“进展与交付”节，并在 Conflua 频道 `1221` 定向回报主责 `产品`（`0SKGBWX1803A4`）。
- 接收记录：已于 2026-12-21 11:22 派发给 `后端开发`（`0SKGD4DGW03SJ`）。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部实现与单测，无阻塞；待主责 `产品` 审查 diff 后收口（未将 `T2` 改 `done`，未执行 `git commit`）。
- 交付：
  - `src/conflua/infrastructure/persistence/orm/dialect.py`：定义 `POSTGRESQL_SCHEMA = "public"` 与 `validate_postgresql_schema(schema)`（校验 `^[a-z_][a-z0-9_]{0,62}$` 且拒绝 `pg_` 系统前缀，`infrastructure/` 不导入 `bootstrap/`）；`create_postgresql_engine(..., schema=POSTGRESQL_SCHEMA)` 动态设置 `-c search_path={schema}`。
  - `src/conflua/infrastructure/persistence/orm/transaction.py`：新增 `postgresql_write_lock_key(schema)`（`"public"` 沿用 `POSTGRESQL_WRITE_LOCK`，其余用 `blake2b(f"conflua:write:{schema}", digest_size=8)` signed int64）与 `postgresql_dispatch_lock_key(schema)`（`blake2b(f"conflua:dispatch:{schema}", digest_size=8)` signed int64）；`acquire_postgresql_write_lock` 与 `configure_transaction` 支持 `schema`/`postgresql_schema`。
  - `src/conflua/infrastructure/persistence/orm/database.py`：`Database` 新增并校验 `self.postgresql_schema`，在 `_open_session` 中透传至 `configure_transaction`。
  - `src/conflua/infrastructure/persistence/migrations.py`：复用 `orm.dialect` 的 `POSTGRESQL_SCHEMA` 与 `validate_postgresql_schema`；`check_database_revision(..., schema=POSTGRESQL_SCHEMA)` 与 `run_postgresql_migrations(..., schema=POSTGRESQL_SCHEMA)` 全链路参数化。
  - `migrations/postgresql/sql/0001_baseline/01_schema.up.sql`：移除首行硬编码 `SET LOCAL search_path TO public;`。
  - `migrations/postgresql/versions/0004_channel_base_branch.py`：读取并校验 `op.get_context().opts.get("version_table_schema") or POSTGRESQL_SCHEMA`，执行 `ALTER TABLE "{schema}".alembic_version ALTER COLUMN version_num TYPE varchar(255)`。
  - `migrations/postgresql/env.py`：新增 `_resolve_postgresql_schema()`（`None` 默认 `"public"`，空串/非法值报错）；在线模式事务内顺序为：目标 schema 写锁 → 非 `public` 时 `CREATE SCHEMA IF NOT EXISTS "{schema}"` → `SET LOCAL search_path TO "{schema}"` → `check_database_revision(..., schema=schema, for_migration=True)` → `run_migrations()`；离线模式同步支持 `postgresql_schema`（`version_table_schema`、锁 SQL、按需建 schema 与 `SET LOCAL search_path`）。
  - `src/conflua/infrastructure/persistence/dependencies.py` 与 `src/conflua/bootstrap/storage.py`：`open_database_from_url`、`migrate_database_from_url`、`open_database`、`migrate_database` 全链路透传 `postgresql_schema`，`schema="public"` 保持 `check_database_revision` 引用兼容，非 `public` 使用 `partial(check_database_revision, schema=schema)`。
  - `src/conflua/infrastructure/dispatch/lock.py`、`delivery.py`、`dependencies.py`：抽离 `DispatchLock` Protocol，实现 `PostgresDispatchLock`（独立 `AUTOCOMMIT` 连接持有 `pg_try_advisory_lock`，获取失败/异常立即关闭连接并记不含 DSN 告警返回 `False`，`release()` 幂等且 `finally` 关闭连接）；`create_delivery_runner` 对 PG 启用 `PostgresDispatchLock`、SQLite 保持 `SubmitterLock`。
  - 单测：`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/infrastructure/dispatch/test_delivery_runner.py`、`tests/unit/bootstrap/test_storage.py`。
- 版本和证据：基线 `develop@0b5d40b` + 已接受 `T01` 变更，未改动 `T01`、`infrastructure/images/`、`bootstrap/dependencies.py`、`bootstrap/http.py`。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests migrations` → 通过（`Success: no issues found in 515 source files`）
  - `uv run --locked --no-sync ruff check .` → 通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .` → 通过（`1234 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/dispatch/test_delivery_runner.py tests/unit/bootstrap/test_storage.py` → 通过（`44 passed in 1.40s`）
- 风险与未完成项：真实 PG 双 schema 迁移、读写隔离与锁互斥实测待 `T04` 使用 `dbtalk`（`profile=dev`）完成。
