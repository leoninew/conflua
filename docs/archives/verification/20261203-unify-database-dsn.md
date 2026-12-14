# Verification / 验证：unify-database-dsn

最后修改时间: 2026-12-03 19:59:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [20261203-unify-database-dsn.md](file:///D:/SourceCodes/mywork/conflua/docs/intent/20261203-unify-database-dsn.md) 与 [20261203-unify-database-dsn.md](file:///D:/SourceCodes/mywork/conflua/docs/plan/20261203-unify-database-dsn.md) 核对本轮改动范围：
  - 配置与文档：`.env.dev`、`.env.example`、`config/conflua.yaml`、`migrations/README.md`。
  - 启动与持久化：`src/conflua/bootstrap/{settings.py,config.py,paths.py,storage.py}`、`src/conflua/migrate.py`、`src/conflua/infrastructure/persistence/{dependencies.py,migrations.py,orm/database.py,orm/dialect.py}`、`migrations/sqlite/env.py`。
  - 单元测试：`tests/unit/bootstrap/{conftest.py,test_config.py,test_paths.py,test_storage.py}`、`tests/unit/infrastructure/test_postgresql_persistence.py`。
  - 工作区中与本任务无关的既有未提交改动（如打包与插件安装脚本）保持原样，未介入。
- 全仓 `rg` 核对 `src/`、`tests/`、`config/`、`.env*`、`migrations/` 已无 `CONFLUA_DATABASE__BACKEND`、`CONFLUA_DATABASE__PATH`、`CONFLUA_DATABASE__DSN`、`database.backend`、`database.path`、`database.dsn` 或 `postgresql_url` 残留引用。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `DatabaseSettings` 仅保留 `url: SecretStr`（默认 `sqlite+pysqlite:///./data/conflua.db`），已移除 `backend`、`path`、`dsn`；`config/conflua.yaml` 与 `.env.example` 均已更新为完整有驱动 DSN 形式。 |
| A02 | 通过 | `test_database_url_preserves_configured_driver` 验证 `sqlite+pysqlite`、`postgresql+psycopg`、`postgresql+asyncpg` 均原样保留；`test_storage_configuration_errors_redact_input`、`test_create_postgresql_engine_redacts_driver_and_connection_errors` 验证非法 URL 与连接错误均脱敏；`dialect.py` 已移除 `postgresql+psycopg` 前置断言。 |
| A03 | 通过 | `test_app_settings_use_user_override_and_separate_path_roots` 与 `test_app_settings_keep_non_sqlite_database_url` 验证桌面端相对 SQLite URL 基于 `user_root` 解析且非 SQLite URL 原样保留；`test_storage.py`、SQLite `alembic upgrade head --sql` 离线渲染及 `.env.dev` 下 `conflua.migrate` 对新建 PostgreSQL `conflua` 库的首次建表与幂等重跑均通过。 |
| A04 | 通过 | 配置模板、迁移文档与单元测试同步完成；后端 `mypy`、`ruff` 与 `pytest`（769 passed）全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（337 个源文件无问题） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 个源文件无问题） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（739 files already formatted） |
| `uv run --locked --no-sync pytest -q` | 通过（769 passed，7.22s） |
| `uv run --locked --no-sync alembic upgrade head --sql` | 通过（成功渲染至 `sqlite_task_timing_20261203`） |
| `CONFLUA_PROFILE=dev uv run --no-sync --with "psycopg[binary]==3.3.4" python -m conflua.migrate` | 通过（首次完成 `postgresql_baseline_20261201 -> postgresql_tasks_20261202 -> postgresql_task_timing_20261203` 迁移，二次执行幂等通过） |
| `make check` / 前端 `web` 测试与打包 | 未单独重跑 `web` 端检查与 `make binary`（本轮未修改 `web/` 与 `packaging/`，且当前 PowerShell PATH 无 `make`）；另有本机运行中的 `.venv\Scripts\conflua.exe` 占用文件锁，导致不带 `--no-sync` 的 `uv run` 无法同步 `.venv`。 |

## Risks and conclusion / 风险与结论

- **`.env.dev` 与 `Makefile` 运行注意点**：`.env.dev` 当前已启用本地 PostgreSQL `conflua` 库连接串（含本地密码，勿直接提交进远程公共分支）。另外 [Makefile](file:///D:/SourceCodes/mywork/conflua/Makefile) 中的 `migrate` / `webapi` 目标未包含 `--extra postgres`，在缺少 `psycopg` 或同步 `.venv` 时直接执行 `uv run --locked` 会尝试按默认依赖同步并移除 `psycopg`；且在 Windows 上若有 `.venv\Scripts\conflua.exe` 正在运行，需使用 `--no-sync` 或先停止占用进程再运行 `uv run --locked --extra postgres`。
- **结论**：变更已按 SpecFlow 意图与计划完成实施及验证，可交付复核。若需提交，建议按变更范围分拆暂存（排除含本地开发凭据的 `.env.dev` 及与本任务无关的既有工作区改动），例如参考提交信息：`refactor(config): unify database settings into CONFLUA_DATABASE__URL`。
