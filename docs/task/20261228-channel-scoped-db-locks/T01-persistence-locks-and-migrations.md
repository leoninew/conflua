# Task / 子任务 T01：persistence-locks-and-migrations

最后修改时间: 2026-12-28 09:14:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-channel-scoped-db-locks.md](../../intent/20261228-channel-scoped-db-locks.md)
  - 计划：[20261228-channel-scoped-db-locks.md](../../plan/20261228-channel-scoped-db-locks.md)（修订 1）
  - 频道任务：`T2`（负责人：`开发-持久化`）
- **交付目标与验收**：对应 `A01`、`A02`、`A04`（迁移与 Schema 部分）、`A05`、`A06`（持久层与集成测试部分）。
  1. 去掉 `configure_transaction()` 中 PG 运行期全库 `pg_advisory_xact_lock`，仅保留 `READ COMMITTED` + `SET LOCAL statement_timeout` + `SET LOCAL lock_timeout`；移除 `postgresql_dispatch_lock_key`；保留 `acquire_postgresql_write_lock` 等导出符号专供 `migrations/postgresql/env.py` DDL 迁移使用。
  2. 新增 SQLite + PostgreSQL 配对迁移 `0005_dispatch_leases`（revision：`sqlite_dispatch_leases_20261228` / `postgresql_dispatch_leases_20261228`，下接 `0004`），更新 `migrations.py` head 与可升级集合，在 `schema/models.py` 增加 `DispatchLeaseRecord(Base)`。
  3. 扩展端口与 SQLAlchemy 仓储实现：
     - `RoomRepository` / `SQLAlchemyRoomRepository`：`lock(room_id: str) -> None`（PG `FOR NO KEY UPDATE`）、`lock_workspace(workspace_identity: str) -> None`（PG 按 `current_schema()` + 路径 `pg_advisory_xact_lock(hashtextextended(...))`）；SQLite 为 no-op。
     - `ChannelRepository` / `SQLAlchemyChannelRepository`：`lock(room_id: str, channel_id: str) -> None`、`lock_many(targets: Sequence[tuple[str, str]]) -> None`（去重按 `(room_id, channel_id)` 升序 `ORDER BY room_id, id FOR NO KEY UPDATE`）、`lock_room_channels(room_id: str) -> None`（`is_deleted == false()` 且按 `(room_id, id)` 升序 `FOR NO KEY UPDATE`）；SQLite 为 no-op。
     - `DeliveryRepository` / `SQLAlchemyDeliveryRepository`：`has_submitting_for_session(session_id: str) -> bool`、`channels_by_client_messages(session_id: str, client_message_ids: Sequence[str]) -> list[tuple[str, str]]`、`recovery_channels(publication_prefix: str) -> list[tuple[str, str]]`。
     - `SQLAlchemyMemberRepository.save_observation()`：将两处 `.with_for_update()` 改为 `.with_for_update(key_share=True)`（`FOR NO KEY UPDATE`）。
  4. `dialect.py` 移除服务端 `-c tcp_keepalives_*` GUC 默认注入；精简 `config/conflua.yaml` 的 `database:` 块为 `url`/`auto_migrate`/`postgresql_schema`/`tsid_node`（不删除 `DatabaseSettings` 既有字段），同步 `.env.example` 与 `migrations/README.md`。
- **可写范围与前置依赖**：
  - 前置依赖：无（与 `T02` 并行实施）。
  - 严格可写文件边界（禁止修改 `infrastructure/dispatch/*` 及 `application/*` 业务服务实现）：
    - `migrations/sqlite/sql/0005_dispatch_leases/01_dispatch_leases.up.sql`（新建）
    - `migrations/sqlite/versions/0005_dispatch_leases.py`（新建）
    - `migrations/postgresql/sql/0005_dispatch_leases/01_dispatch_leases.up.sql`（新建）
    - `migrations/postgresql/versions/0005_dispatch_leases.py`（新建）
    - `src/conflua/infrastructure/persistence/migrations.py`
    - `src/conflua/infrastructure/persistence/schema/models.py`
    - `src/conflua/infrastructure/persistence/orm/transaction.py`
    - `src/conflua/infrastructure/persistence/orm/database.py`
    - `src/conflua/infrastructure/persistence/orm/dialect.py`
    - `src/conflua/infrastructure/persistence/orm/repository.py`
    - `src/conflua/infrastructure/persistence/repositories/rooms.py`
    - `src/conflua/infrastructure/persistence/repositories/channels.py`
    - `src/conflua/infrastructure/persistence/repositories/deliveries.py`
    - `src/conflua/infrastructure/persistence/repositories/members.py`
    - `src/conflua/application/rooms/ports.py`
    - `src/conflua/application/channels/ports.py`
    - `src/conflua/application/delivery/ports.py`
    - `config/conflua.yaml`、`.env.example`、`migrations/README.md`
    - `tests/unit/infrastructure/test_postgresql_persistence.py`
    - `tests/integration/test_schema_alignment.py`
    - `tests/integration/test_repository_sql.py`
    - 本任务文档 `docs/task/20261228-channel-scoped-db-locks/T01-persistence-locks-and-migrations.md`（交付证据段）
- **实施步骤与检查入口**：
  1. 编写 `0005_dispatch_leases` SQLite/PG 迁移与 `DispatchLeaseRecord`，确认 `0005` PG SQL 无任何硬编码 `public` schema，更新 `migrations.py`。
  2. 改造 `transaction.py`、`database.py`、`dialect.py`、`repository.py`（注意 `_is_postgresql()` 通过 `self._session.get_bind().dialect.name == "postgresql"` 判定），实现 `rooms.py`/`channels.py`/`deliveries.py`/`members.py` 及三份 `ports.py`。
  3. 同步 `config/conflua.yaml`、`.env.example`、`migrations/README.md` 并更新/补充测试（含 PG `FOR NO KEY UPDATE` 编译与升序断言、无全局写锁断言、工作区锁 SQL 断言、无服务端 `tcp_keepalives_*` 断言、SQLite 迁移对齐与新查询集成测试）。
  4. 定向检查（注意 `T02` 并行修改 `dispatch/lock.py`，期间暂不跑 `test_delivery_runner.py`）：
     - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/test_sqlite_database.py tests/unit/bootstrap/test_config.py tests/unit/bootstrap/test_storage.py tests/unit/interfaces/test_migrate_cli.py tests/integration`
     - `uv run --locked --no-sync ruff check src/conflua/infrastructure/persistence src/conflua/application/rooms/ports.py src/conflua/application/channels/ports.py src/conflua/application/delivery/ports.py migrations tests/unit/infrastructure/test_postgresql_persistence.py tests/integration`
     - `uv run --locked --no-sync mypy src/conflua/infrastructure/persistence migrations`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `dbcd7e66`；未执行 `git commit` / `git push`。未触碰 `infrastructure/dispatch/*`、`test_delivery_runner.py` 或 `application/*` 业务服务实现。
- 实际变更与偏差：
  - 新增配对 SQL-first 迁移 `migrations/{sqlite,postgresql}/sql/0005_dispatch_leases/01_dispatch_leases.up.sql` 与 `migrations/{sqlite,postgresql}/versions/0005_dispatch_leases.py`（revision：`sqlite_dispatch_leases_20261228` / `postgresql_dispatch_leases_20261228`，`down_revision` 为各自 `0004_channel_base_branch`；PG SQL 无硬编码 `public` schema；两端主键均显式声明 `scope TEXT NOT NULL PRIMARY KEY` 以对齐 SQLite `PRAGMA table_info` 与 ORM `nullable=False` 校验）。
  - 更新 `src/conflua/infrastructure/persistence/migrations.py`（head 与 `_SQLITE_UPGRADE_REVISIONS`/`_POSTGRESQL_UPGRADE_REVISIONS` 纳入 `0004`）及 `src/conflua/infrastructure/persistence/schema/models.py`（新增 `DispatchLeaseRecord(Base)`）。
  - 改造 `src/conflua/infrastructure/persistence/orm/transaction.py`（移除 `configure_transaction()` 中 `postgresql_schema` 参数及 `acquire_postgresql_write_lock` 调用，写事务保留 `READ COMMITTED` + `SET LOCAL statement_timeout` + `SET LOCAL lock_timeout`；移除 `postgresql_dispatch_lock_key`；`acquire_postgresql_write_lock` 等导出符号仅保留供 `migrations/postgresql/env.py` DDL 迁移使用）、`database.py`（不再传入 `postgresql_schema`）、`dialect.py`（移除服务端 `-c tcp_keepalives_*` GUC 注入，保留客户端 libpq keepalive、`idle_in_transaction_session_timeout` 与 `search_path`）、`repository.py`（新增 `_is_postgresql()`）。
  - 扩展端口 `src/conflua/application/{rooms,channels,delivery}/ports.py` 并实现仓储 `src/conflua/infrastructure/persistence/repositories/{rooms,channels,deliveries,members}.py`：
    - `RoomRepository`：`lock(room_id)`（PG `FOR NO KEY UPDATE`）、`lock_workspace(workspace_identity)`（PG `pg_advisory_xact_lock(hashtextextended('conflua:workspace:' || current_schema() || ':' || :workspace_identity, 0))`）；SQLite 为 no-op。
    - `ChannelRepository`：`lock(room_id, channel_id)`、`lock_many(targets)`（去重升序 `ORDER BY room_id, id FOR NO KEY UPDATE`，空列表直接跳过）、`lock_room_channels(room_id)`（`is_deleted = false` 且升序 `FOR NO KEY UPDATE`）；SQLite 为 no-op。
    - `DeliveryRepository`：`has_submitting_for_session(session_id)`、`channels_by_client_messages(session_id, client_message_ids)`、`recovery_channels(publication_prefix)`（忽略软删记录、对前缀做 `autoescape=True` 转义、去重并按 `(room_id, channel_id)` 升序）。
    - `SQLAlchemyMemberRepository.save_observation()`：两处 `.with_for_update()` 改为 `.with_for_update(key_share=True)`。
  - 精简 `config/conflua.yaml`（`database:` 保留 `url`/`auto_migrate`/`postgresql_schema`/`tsid_node` 4 项，未删减 `DatabaseSettings` 既有字段）、同步更新 `.env.example` 与 `migrations/README.md`。
  - 更新并补充测试：`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/integration/test_schema_alignment.py`（增加从 `0004` 升级及 `dispatch_leases` 列/可空性/主键对齐校验）、`tests/integration/test_repository_sql.py`（增加投递定位查询与 SQLite 锁原语 no-op 校验）。
  - 无规格偏差。
- 检查结果（均已通过，退出码 0）：
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/test_sqlite_database.py tests/unit/bootstrap/test_config.py tests/unit/bootstrap/test_storage.py tests/unit/interfaces/test_migrate_cli.py tests/integration` → `113 passed in 5.64s`
  - `uv run --locked --no-sync ruff check src/conflua/infrastructure/persistence src/conflua/application/rooms/ports.py src/conflua/application/channels/ports.py src/conflua/application/delivery/ports.py migrations tests/unit/infrastructure/test_postgresql_persistence.py tests/integration` → `All checks passed!`
  - `uv run --locked --no-sync ruff format --check src/conflua/infrastructure/persistence src/conflua/application/rooms/ports.py src/conflua/application/channels/ports.py src/conflua/application/delivery/ports.py migrations tests/unit/infrastructure/test_postgresql_persistence.py tests/integration` → `48 files already formatted`
  - `uv run --locked --no-sync mypy src/conflua/infrastructure/persistence migrations` → `Success: no issues found in 40 source files`
  - `git diff --check` → 通过（无空白/冲突问题）
- 风险与阻塞：无阻塞。本机未直连外部 PostgreSQL 实机执行 DDL/行锁并发压测，PG SQL 行为通过 SQLAlchemy PG 方言编译断言、模拟执行与迁移脚本校验覆盖（详见总体计划与后续 `T04` 验收边界）。
