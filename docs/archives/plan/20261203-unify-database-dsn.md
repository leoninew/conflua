# Plan / 计划：unify-database-dsn

最后修改时间: 2026-12-03 19:54:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261203-unify-database-dsn.md](file:///D:/SourceCodes/mywork/conflua/docs/intent/20261203-unify-database-dsn.md)（`Accepted`）
- 覆盖验收标准：`A01`–`A04`
- 已确认范围：将 `database.backend`、`database.path`、`database.dsn` 合并为单一 `database.url`（`CONFLUA_DATABASE__URL`），默认与示例采用完整有驱动 SQLAlchemy DSN 形式；用户输入透传给 SQLAlchemy 与数据库驱动，不提前做驱动/参数校验或兼容改写，直接移除旧字段且不加反向断言。

## Technical decisions / 技术设计与决策

1. **配置模型与敏感字段（`bootstrap/settings.py`、`bootstrap/config.py`）**
   - `DatabaseSettings` 仅保留 `url: SecretStr`，默认值为 `sqlite+pysqlite:///./data/conflua.db`。
   - `sqlalchemy_url()` 仅通过 `sqlalchemy.engine.make_url()` 解析 URL 语法，语法错误时抛出脱敏 `ValueError("Invalid database.url") from None`；不校验或限制 `drivername`、后端名称、数据库名或端口，也不做无驱动前缀改写。
   - `config.py` 将敏感环境变量拦截键由 `database__dsn` 改为 `database__url`。

2. **桌面端相对路径解析（`bootstrap/paths.py`）**
   - `load_app_settings()` 解析 `settings.database.sqlalchemy_url()`：当 `url.get_backend_name() == "sqlite"` 且 `url.database` 为非空非 `:memory:` 路径时，使用 `resolve_path(Path(url.database), root=active_user_root)` 解析为基于 `~/.conflua` 的绝对路径，并通过 `url.set(database=resolved.as_posix())` 回写为 `SecretStr`；其他方言（如 PostgreSQL）原样保留。

3. **存储与迁移分发（`bootstrap/storage.py`、`migrate.py`、`infrastructure/persistence/*`）**
   - `open_database()` 与 `migrate_database()` 根据 `url.get_backend_name()` 分发：
     - `sqlite`：提取文件系统路径并透传用户 `URL`（保留驱动名与查询参数）到 `run_migrations` / `create_database` / `Database` / `create_sqlite_engine`。
     - `postgresql`：调用 `create_postgresql_engine(url)`。
     - 其他后端：直接调用 `create_engine(url, hide_parameters=True)`，交由 SQLAlchemy 与驱动处理。
   - `dialect.py` 的 `create_postgresql_engine()` 移除 `if url.drivername != "postgresql+psycopg"` 前置断言，并将报错中的 `database.dsn` 更新为 `database.url`；保留凭据剥离至 `connect_args`、`search_path=public`、`connect_timeout`、服务端版本 >= 16 校验与错误脱敏。
   - `migrate.py` 改为记录 `settings.sqlalchemy_url().get_backend_name()`。

4. **配置模板、文档与测试**
   - 更新 `config/conflua.yaml`、`.env.example`、`.env.dev`（`.env.dev` 已指向本地 PostgreSQL `conflua` 库）和 `migrations/README.md`。
   - 更新 `tests/unit/bootstrap/*` 与 `tests/unit/infrastructure/test_postgresql_persistence.py`，移除旧字段及前置驱动拒绝断言，补充桌面端 SQLite 相对路径解析与透传测试。

## Implementation steps / 实施步骤

1. 更新 `src/conflua/bootstrap/{settings.py,config.py,paths.py,storage.py}` 与 `src/conflua/migrate.py`。
2. 更新 `src/conflua/infrastructure/persistence/{dependencies.py,migrations.py,orm/database.py,orm/dialect.py}` 与 `migrations/sqlite/env.py` 以透传 SQLite `URL`、移除 PG 驱动前置断言并保持 Alembic 离线/直连行为一致。
3. 更新 `config/conflua.yaml`、`.env.example` 与 `migrations/README.md`（`.env.dev` 已于启动实施前同步更新）。
4. 更新 `tests/unit/bootstrap/{conftest.py,test_config.py,test_paths.py,test_storage.py}` 与 `tests/unit/infrastructure/test_postgresql_persistence.py`。
5. 运行 `make migrate`（验证 `.env.dev` 指向的 PostgreSQL 库）、`make check` 与 `make test`，并在 `docs/verification/20261203-unify-database-dsn.md` 记录验收结果。

## Tasks and coordination / 子任务与协调

小变更在本计划直接记录实施与验证安排，不拆分多子任务。

- 方案修订、权威协调根与主责：`r1` / `D:\SourceCodes\mywork\conflua` / 当前主会话
- 阶段授权：用户指令“更新 .env.dev，然后start实现 docs/intent/20261203-unify-database-dsn.md”连续授权 Plan → Implementation → Verification。

## Checks and review / 检查与审查记录

- 计划检查门禁：`make check`、`make test`、以及本地 `make migrate`（`CONFLUA_PROFILE=dev` 对新建 PostgreSQL `conflua` 库执行迁移）。
