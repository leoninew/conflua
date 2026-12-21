# Verification / 验证：pg-multitenant-and-storage-config

最后修改时间: 2026-12-21 11:32:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：严格按 [意图文档](../intent/20261221-pg-multitenant-and-storage-config.md)（`Accepted`）与 [总计划](../plan/20261221-pg-multitenant-and-storage-config.md)（`rev-1`）完成全部 4 个子任务交付，无范围外改动，SQLite 与默认 PostgreSQL `public` / `tsid_node=0` / `images.backend=local` 保持 100% 向后兼容。
- **额外发现与闭环修复**：主责审查迁移目录时发现 `migrations/postgresql/versions/0004_channel_base_branch.py` 第 17 行硬编码了 `ALTER TABLE public.alembic_version`，已在 `T02` 一并参数化为读取并校验 `version_table_schema`，消除非 `public` schema 迁移隐患；`PostgresDispatchLock` 明确采用 `isolation_level="AUTOCOMMIT"` 持有 session 级咨询锁，经真实 PostgreSQL `pg_stat_activity` 实测确认状态为 `idle`（无 `idle in transaction` 风险）。
- **子任务审查与集成核对**（基线 `develop@0b5d40b`，共享工作区 `D:/SourceCodes/mywork/conflua`，按 `T01 → T02 → T03 → T04` 顺序审查真实 diff 并独立复检）：
  - `T01`（频道 `T1` / `0SKGBYT7W00EG`，`T01-A1`，执行者 `后端开发` `0SKGD4DGW03SJ`）：`DatabaseSettings`（`postgresql_schema`、`tsid_node`）、`ImagesSettings` / `ImagesLocalSettings` / `ImageStorageConfig`、`paths.py` 解析、`config/conflua.yaml` 默认值与 `domain/identifiers.py` 线程安全 `configure_tsid_node` / `current_tsid_node` → 已审查 diff 并独立验证通过（`72 passed`），已置 `done`。
  - `T02`（频道 `T2` / `0SKGC038802YK`，`T02-A1`，执行者 `后端开发` `0SKGD4DGW03SJ`）：`01_schema.up.sql`、`0004_channel_base_branch.py`、`migrations/postgresql/env.py`、`orm/dialect.py`、`orm/transaction.py`、`orm/database.py`、`migrations.py`、`persistence/dependencies.py`、`bootstrap/storage.py` 与 `dispatch/lock.py`/`delivery.py`/`dependencies.py`（`DispatchLock` Protocol + `PostgresDispatchLock`） → 已审查 diff 并独立验证通过（`44 passed`），已置 `done`。
  - `T03`（频道 `T3` / `0SKGC03M4014R`，`T03-A1`，执行者 `后端开发` `0SKGD4DGW03SJ`）：`infrastructure/images/dependencies.py`（`resolve_local_image_directory` + `create_image_store`）、`bootstrap/dependencies.py` 透传 `config.images`、`application/images/ports.py` 本地缓存契约注释与单测 → 已审查 diff 并独立验证通过（`6 passed`），已置 `done`。
  - `T04`（频道 `T4` / `0SKGC16XW00KB`，`T04-A1`，执行者 `后端开发` `0SKGD4DGW03SJ` + 主责验收）：`bootstrap/http.py`（启动期调用 `configure_tsid_node`、校验自定义图片目录可写性、透传 `image_config` 至 `create_delivery_runner`）、`bootstrap/paths.py`（`ensure_writable_directory`）、`dispatch/dependencies.py`、`.env.example`、`migrations/README.md`、`docs/guide/tsid-primary-keys.md`、中英文 `help/content/.../settings-updates.md` 及单测 → 已审查 diff、完成全量门禁及真实 PostgreSQL 18.6 双 Schema 验收，已置 `done`。
- **工作区变更规模**：`34 files changed, 1131 insertions(+), 72 deletions(-)` + 新增 `tests/unit/infrastructure/test_image_storage.py` 及本次 SpecFlow 文档（未提交，待用户决定）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `DatabaseSettings.postgresql_schema` 与 `orm/dialect.py:validate_postgresql_schema` 严格校验 `^[a-z_][a-z0-9_]{0,62}$` 并拒绝 `pg_*` 系统前缀；`dialect.py`/`migrations.py`/`env.py`/`01_schema.up.sql`/`0004_channel_base_branch.py` 全面去除 `public` 硬编码；真实 PostgreSQL 18.6 双 schema（`conflua_mt_verify_a` / `conflua_mt_verify_b`）实测均独立创建 16 张表并升至 `postgresql_channel_base_branch_20261215`，相同 `workspace_path` 写入互不冲突且读写完全隔离。 |
| A02 | 通过 | `DatabaseSettings.tsid_node`（`0..1023`，默认 `0`）校验越界即 fail-fast；`bootstrap/http.py:create_app` 启动期调用线程安全的 `configure_tsid_node(configured.database.tsid_node)`；单测与真实 PG 实测均证实已导入 `new_tsid` 直接产出携带配置 node 位（如 `node=11` → `0SKGFVTSR1FK4`、`node=22` → `0SKGFVTXM2S16`、`node=42`）的 13 位规范 TSID。 |
| A03 | 通过 | `config/conflua.yaml`、`Settings.images`、`AppConfig.images` 与 `bootstrap/paths.py` 暴露并解析 `images.backend`（默认 `"local"`）与 `images.local.directory`（默认 `None` 回退 `<data.directory>/rooms`）；`create_http_dependencies` 与 `create_delivery_runner` 均统一经 `create_image_store` 装配；启动期对自定义图片目录做可写检查并在未知 backend（如 `s3`/`minio`）上明确 fail-fast；`ports.py` 已记录未来 S3/MinIO 本地缓存契约。 |
| A04 | 通过 | `postgresql_write_lock_key` 对 `"public"` 沿用既有固定 key，其余 schema 与 `postgresql_dispatch_lock_key` 分别基于 `blake2b` 派生独立 signed int64 key；真实 PostgreSQL 18.6 实测跨 schema 写事务可并发执行不互阻，同 schema 双 `PostgresDispatchLock` 互斥（第二实例 `acquire()` 返回 `False`，释放后可重获）、跨 schema 可并发获取，且 `pg_stat_activity.state` 为 `idle`；SQLite 保持 `SubmitterLock` 文件锁行为。 |
| A05 | 通过 | `make check` 全绿、`make test` 全绿（后端 `1563 passed`、前端 `178 files / 1155 passed`）；基于 `profile=dev` 与 `dbtalk` 在真实 PostgreSQL 18.6 完成 7 项双 schema 端到端实测并在 `finally` 执行 `DROP SCHEMA IF EXISTS conflua_mt_verify_a, conflua_mt_verify_b CASCADE`，经 `dbtalk` 复查确认 `verify_schemas=0` 无残留（全程未输出任何真实 DSN 或凭据）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（无空白字符或冲突标记错误） |
| `make check`（`mypy src tests` / `mypy migrations` / `mypy scripts/...` / `ruff check .` / `ruff format --check .` / `web` `vue-tsc` + `eslint` + `prettier`） | 全部通过（`506` + `10` + `6` source files 零错误，`1235 files already formatted`，前端 typecheck/lint/format 全绿） |
| `make test`（`pytest tests/unit scripts/test_agent.py` + `web` vitest） | 全部通过（后端 `1563 passed in 60.40s`，前端 `178 passed / 1155 tests passed`） |
| 真实 PostgreSQL 18.6 双 Schema 端到端实测（`profile=dev` + `dbtalk query --dsn-env DBTALK_DSN_CONFLUA_MERGE_TARGET`） | 7/7 项全部通过（1. 双 schema 独立及幂等 `migrate_database`；2. `dbtalk` 核对双 schema 各 16 张表且 `alembic_version` 为 `postgresql_channel_base_branch_20261215`；3. `open_database(auto_migrate=False)` 与 `SHOW search_path`；4. 同 `workspace_path` 写入隔离及 TSID node `11`/`22` 校验；5. 跨 schema 写事务并发无阻塞；6. `PostgresDispatchLock` 同 schema 互斥、跨 schema 并发、释放重获及 `pg_stat_activity.state='idle'`；7. `DROP SCHEMA ... CASCADE` 后 `dbtalk` 复查零残留） |

## Risks and conclusion / 风险与结论

- **结论**：A01–A05 全部验证通过，可交付用户验收。
- **使用与运维注意点**：
  - 当 `database.auto_migrate=true` 且目标为非 `public` schema 时，数据库账号需具备所在 database 的 `CREATE` 权限以便执行 `CREATE SCHEMA IF NOT EXISTS`；若采用迁移/运行分离账号，请由迁移账号或 DBA 预先建好 schema 并在运行侧设置 `CONFLUA_DATABASE__AUTO_MIGRATE=false`。
  - 未来扩展 S3/MinIO 图片后端时，需沿用 `application/images/ports.py` 中声明的本地缓存落盘契约，确保本机 Agent CLI 投递仍读取本地文件路径。
- **待用户决策事项**：
  1. 是否保留本次在频道 `1221` 拉起的临时开发成员 `后端开发`（`0SKGD4DGW03SJ`，`antigravity` / `gemini-helium`），或由主责移除并关闭其会话；
  2. 是否授权暂存并提交本轮全部变更（当前未执行 `git commit` 或 `git push`）。
