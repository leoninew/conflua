# Plan / 计划：pg-multitenant-and-storage-config

最后修改时间: 2026-12-21 11:32:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261221-pg-multitenant-and-storage-config.md](../intent/20261221-pg-multitenant-and-storage-config.md)（`Accepted`）
- 覆盖验收标准：A01、A02、A03、A04、A05

## Technical decisions / 技术设计与决策

1. **配置契约与启动期 Fail-Fast（`T01`）**：
   - `DatabaseSettings` 新增：
     - `postgresql_schema: str = "public"`：去空白校验 `^[a-z_][a-z0-9_]{0,62}$`（不接受大写、特殊字符或 `pg_*` 系统保留前缀，防止 SQL 注入与引用歧义）。
     - `tsid_node: int = Field(default=0, ge=0, le=1023)`。
   - 新增 `ImagesLocalSettings`（`directory: Path | None = None`）与 `ImagesSettings`（`backend: Literal["local"] = "local"`、`local: ImagesLocalSettings`），挂到 `Settings.images` 与 `AppConfig.images`（`ImageStorageConfig`）；在 `bootstrap/paths.py` 中对相对 `images.local.directory` 基于 `path_root` 解析，`None` 时回退 `LocalStoragePaths.rooms`（`<data.directory>/rooms`）；`limits.image_max_bytes` 保持原位兼容。
   - `domain/identifiers.py`：`TsidSource` 保留默认实例 `_DEFAULT_TSID_SOURCE`，提供线程安全 `configure_tsid_node(node: int) -> None` 替换底层 `TSIDGenerator(node=node, node_bits=10)`，使全仓已导入的 `new_tsid` 引用自动切到配置节点，且不影响现有单测（默认 `0`）。

2. **PG Schema-per-Tenant 与租户级咨询锁（`T02`）**：
   - `migrations/postgresql/sql/0001_baseline/01_schema.up.sql`：移除首行硬编码 `SET LOCAL search_path TO public;`，使基线及后续所有增量迁移 SQL 均作用于当前连接的 `search_path`。
   - `infrastructure/persistence/orm/dialect.py`：`create_postgresql_engine(..., schema: str = "public")` 校验 schema 标识符，动态设置 `-c search_path=<schema>`。
   - `infrastructure/persistence/orm/transaction.py`：提供 `postgresql_write_lock_key(schema: str) -> int`（`schema == "public"` 可保持原 `POSTGRESQL_WRITE_LOCK` 或统一按 `blake2b(f"conflua:write:{schema}")` 生成 signed int64——为最大兼容既有 `public` 锁值，保持 `"public"` 沿用原 `POSTGRESQL_WRITE_LOCK`，其余 schema 用稳定 64-bit 哈希，且单独命名空间派生 `postgresql_dispatch_lock_key(schema: str) -> int`）。
   - `infrastructure/persistence/orm/database.py`：`Database` 记录 `postgresql_schema: str = "public"`，并在 `_open_session(write=True)` 传入对应写锁 key。
   - `infrastructure/persistence/migrations.py` & `migrations/postgresql/env.py`：
     - `check_database_revision(connection, *, schema: str = "public", for_migration: bool = False)` 按目标 schema 查对象与 `alembic_version`；
     - `run_postgresql_migrations(connection, *, schema: str = "public", ...)` 先在事务内确保 schema 存在（非 `public` 时执行 `CREATE SCHEMA IF NOT EXISTS "<schema>"`）并 `SET LOCAL search_path TO "<schema>"`，Alembic `version_table_schema=schema` 与 `acquire_postgresql_write_lock(connection, schema=schema)` 全部按目标 schema 执行。
   - `infrastructure/dispatch/lock.py` & `delivery.py` & `dependencies.py`：
     - 抽出 `DispatchLock` Protocol（`acquire() -> bool`, `release() -> None`），SQLite 继续用 `SubmitterLock` 文件锁；
     - PG 新增 `PostgresDispatchLock(engine, schema)`：在专用 raw connection 上执行 `SELECT pg_try_advisory_lock(:key)`（session 级锁），成功则持有该连接直到 `release()` 执行 `pg_advisory_unlock` 并关闭连接；断线自动释放，彻底防止两台机器误配同 schema 时并发跑两个 `DeliveryRunner` 或误触发 `recover()`。

3. **图片存储工厂与本地目录装配（`T03`）**：
   - `infrastructure/images/dependencies.py`：`create_image_store(root, *, config: ImageStorageConfig | None = None, max_bytes: int | None = None)` 按 `backend == "local"` 解析目标目录（`config.local_directory or root`）并构造 `FileImageStore`，对未知 backend 明确抛出 `ValueError`；`bootstrap/dependencies.py` 接入 `config.images`。
   - 在 `application/images/ports.py` 注释记录将来接入 S3/MinIO 时 `StoredImage` 与本地 Agent 投递缓存契约边界，本轮不破坏现有 `ImageStore` 接口。

4. **入口装配、文档与真实 PG 验收（`T04`）**：
   - `bootstrap/http.py`、`migrate.py`、`desktop` 启动链路在配置加载后统一调用 `configure_tsid_node(configured.database.tsid_node)`，并将 `configured.database.postgresql_schema` 透传至 `open_database`、`migrate_database` 与 `create_delivery_runner`（PG 时启用 `PostgresDispatchLock`），同时把 `configured.images` 透传给 `DeliveryRunner` 与 HTTP 依赖并确保自定义本地图片目录可写。
   - 同步更新 `migrations/README.md`、`docs/guide/tsid-primary-keys.md` 与 `help/content/` 配置说明。
   - 端到端验证：全量 `make check`、`make test`，并用 `dbtalk`（`profile=dev`）在真实 PG 中创建两个临时 schema（如 `conflua_mt_verify_a`、`conflua_mt_verify_b`）验证独立迁移、独立读写、写锁与派发锁互斥，验证完毕后 `DROP SCHEMA ... CASCADE` 彻底清理。

## Implementation steps / 实施步骤

1. **T01**：配置模型（`postgresql_schema`、`tsid_node`、`images`）、`config/conflua.yaml`、`paths.py` 与 `domain/identifiers.py`（`configure_tsid_node`）及单测。
2. **T02**（依赖 T01，与 T03 并行）：PG schema 参数化、基线 SQL/Alembic/连接 `search_path`、按 schema 派生的 PG 写锁与 `PostgresDispatchLock` 及单测。
3. **T03**（依赖 T01，与 T02 并行）：`ImageStore` 配置工厂、`bootstrap/dependencies.py` 接入与单测。
4. **T04**（依赖 T02、T03）：`bootstrap/http.py` / `migrate.py` 装配、文档更新、全量门禁与真实 PG（`dbtalk` `profile=dev`）双 schema 实测验收。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev-1`、`D:/SourceCodes/mywork/conflua`（普通频道 `1221` / `0SKGBTQS002JE`，共享工作区 `D:/SourceCodes/mywork/conflua`）、主责 `产品`（`0SKGBWX1803A4`）
- 阶段授权：原频道 `1220 skill`（`0SK6ASA2M019W`）`seq: 45`（立项与任务拆分、迁入频道 `1221`）、`seq: 46`（确认 `dbtalk` `profile=dev` 可用）；频道 `1221`（`0SKGBTQS002JE`）`seq: 2`（授权主责统筹拉起 `agy+helium` 开发并协作验收）。

### 任务定义表（直接依赖权威来源）

| ID | 频道 Task | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T1` (`0SKGBYT7W00EG`) | `docs/task/20261221-pg-multitenant-and-storage-config/T01-settings-and-tsid-node.md` | 无（基线 `develop@0b5d40b`） | 配置模型、`config/conflua.yaml`、`paths.py`、`configure_tsid_node` 与单测（A01/A02/A03 配置契约） |
| T02 | `T2` (`0SKGC038802YK`) | `docs/task/20261221-pg-multitenant-and-storage-config/T02-pg-schema-and-advisory-locks.md` | `T01`（已审查接受） | PG Schema-per-Tenant 迁移/连接/Revision 校验、按 schema PG 写锁与 `PostgresDispatchLock` 及单测（A01、A04） |
| T03 | `T3` (`0SKGC03M4014R`) | `docs/task/20261221-pg-multitenant-and-storage-config/T03-image-storage-config-and-local-factory.md` | `T01`（已审查接受） | `create_image_store` 配置工厂、`bootstrap/dependencies.py` 接入与单测（A03） |
| T04 | `T4` (`0SKGC16XW00KB`) | `docs/task/20261221-pg-multitenant-and-storage-config/T04-wiring-docs-and-pg-verification.md` | `T02`、`T03`（均已审查接受） | `bootstrap/http.py`/`migrate.py` 总装配、文档更新、全量门禁与 `dbtalk`（`profile=dev`）真实 PG 双 schema 验收（A01–A05） |

### 依赖图与可写范围隔离

- 依赖图：`T01 → T02 → T04`、`T01 → T03 → T04`（无环、`T02` 与 `T03` 可写文件零重叠，可并行执行）。
- 频道任务同步：动态执行状态、负责人与依赖维护在频道 `1221` 的 Conflua `Task`（`T1`–`T4` 对应 `T01`–`T04`），交付基线与审查证据同步沉淀在各子任务文档与 `docs/verification/20261221-pg-multitenant-and-storage-config.md`。

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发 (`0SKGD4DGW03SJ`) | `T01-A1` | `develop@0b5d40b` + T01 变更 | 已审查 diff 并独立复检通过（`mypy`/`ruff`/`72 passed`），`T1` 已置 `done` |
| T02 | accepted | 后端开发 (`0SKGD4DGW03SJ`) | `T02-A1` | 基于 T01 接受基线 | 已审查全部源码/迁移/单测 diff 并独立复检通过（`mypy src tests migrations`/`ruff`/`44 passed`），`T2` 已置 `done` |
| T03 | accepted | 后端开发 (`0SKGD4DGW03SJ`) | `T03-A1` | 基于 T01+T02 接受基线 | 已审查全部 diff 并独立复检通过（`mypy`/`ruff`/`6 passed`），`T3` 已置 `done` |
| T04 | accepted | 后端开发 (`0SKGD4DGW03SJ`) + 主责 | `T04-A1` | 基于 T01+T02+T03 接受基线 | 已审查全部 diff、完成全量 `make check`/`make test` 及 PostgreSQL 18.6 双 Schema 实测验收，`T4` 已置 `done` |

- 集成顺序与责任：主会话按 `T01 → T02 → T03 → T04` 依次审查 diff 与检查结果后集成收口。
- 分配历史：2026-12-21 `rev-1` 建档初始化；`T01-A1`、`T02-A1`、`T03-A1`、`T04-A1` 全部审查接受并收口。

## Checks and review / 检查与审查记录

- 全量门禁：`git diff --check`、`make check`、`make test` 全部通过（后端 `1563 passed`，前端 `178 files / 1155 passed`）。
- 真实 PG 验收：通过 `profile=dev` 与 `dbtalk` 在 PostgreSQL 18.6 完成双临时 schema（`conflua_mt_verify_a`、`conflua_mt_verify_b`）7 项端到端实测并清理确认零残留，完整证据见 [验证文档](../verification/20261221-pg-multitenant-and-storage-config.md)。
