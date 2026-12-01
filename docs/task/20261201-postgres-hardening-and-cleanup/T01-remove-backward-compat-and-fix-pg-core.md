# 任务 T01 · 移除向后兼容与修复 PostgreSQL 核心缺陷
最后修改时间: 2026-12-01 22:00:30

## 审查状态

Accepted

## 分配信息

- 分配编号：`PGH-T01-20261201-01`
- 执行者：`高级开发2`（`0SD6WBKKR01BT`）
- 权威计划：[总计划](../../plan/20261201-postgres-hardening-and-cleanup.md)（修订 `1`）
- 授权依据：频道 `0SD6T3PJW037Q` `seq: 6`
- 代码工作区与基线：`d:/sourcecodes/mywork/conflua`（基线 `c77f326`，严禁修改 `web/` 下其他成员正在变更的文件）

## 实施范围与要求

### 1. 移除向后兼容实现
1. `config/conflua.yaml`：显式增加 `data:\n  directory: ./data`。
2. `src/conflua/bootstrap/settings.py`：`DataSettings.directory` 改为 `Path = Path("data")`（不再可空）；`DatabaseSettings` 保持严格校验。
3. `src/conflua/bootstrap/paths.py`：`LocalStoragePaths.resolve(cls, directory: Path)` 移除 `sqlite_path` 参数、移除回退 `sqlite_path.parent` 和 `<db>.dispatch.lock` 历史锁文件名兼容，统一 `dispatch_target = root / "conflua"`；`load_app_settings()` 直接将 `settings.data.directory` 解析到 `active_user_root`。
4. `src/conflua/bootstrap/http.py`：改用 `LocalStoragePaths.resolve(configured.data.directory)`，不再依赖 `database.path`。
5. `src/conflua/infrastructure/persistence/dependencies.py`：移除 `create_operation_guard` 及不再需要的相关 import。
6. `migrations/sqlite/` 与 `src/conflua/infrastructure/persistence/migrations.py`：
   - 将 `0002_relax_session_runtime` 的 `sessions` 表最终定义（`CHECK(length(trim(runtime)) > 0)` 与 `model TEXT`）合并进 `migrations/sqlite/sql/0001_baseline/01_schema.up.sql`；
   - `migrations/sqlite/versions/0001_baseline.py` 设为 `revision = "relax_session_runtime_20261129"`、`down_revision = None`（确保现有本地开发库继续匹配 head）；
   - 删除 `migrations/sqlite/versions/0002_relax_session_runtime.py` 与 `migrations/sqlite/sql/0002_relax_session_runtime/`；
   - 删除 `migrations.py` 中的 `UPGRADEABLE_REVISIONS` 常量及在线升级兼容分支，`check_database_revision` 统一仅接受空库（`for_migration=True`）或精确匹配 `[head]`。

### 2. 修复 PostgreSQL 持久化与迁移核心问题
1. `src/conflua/infrastructure/persistence/schema/models.py`：`insertion_order()` 从类型 `Literal` 与白名单集合中移除 `"messages"`。
2. `src/conflua/infrastructure/persistence/orm/expressions.py`：`_InsertionOrder` 使用 `BigInteger().with_variant(Integer(), "sqlite")`，内部变量 `legacy_order` 改名为 `sqlite_order`。
3. `src/conflua/infrastructure/persistence/orm/transaction.py` 与 `migrations/postgresql/env.py`：
   - 导出 PG 写锁辅助函数或锁常量供迁移复用；
   - `migrations/postgresql/env.py` 支持 `context.is_offline_mode()`（离线渲染 SQL）；在线模式在 `with context.begin_transaction():` 内先执行 `SET LOCAL lock_timeout = '30s'` 并获取事务级 `pg_advisory_xact_lock`，再执行 `check_database_revision` 与 `context.run_migrations()`。
4. `src/conflua/infrastructure/persistence/orm/dialect.py`：
   - `create_postgresql_engine()` 仅当 `"connect_timeout" not in url.query` 时设置默认 `"connect_timeout": 5`；
   - 显式设置 `pool_recycle=1800`（保留 `pool_pre_ping=True` 与 `hide_parameters=True`）；
   - 服务端版本校验：若 `not isinstance(version_info, tuple) or version_info < (16, 0)` 均释放引擎并抛出 `RuntimeError`；
   - 连接探活失败时通过模块 logger 记录脱敏错误原因（仅异常类型名与 `getattr(getattr(exc, "orig", None), "sqlstate", None)`，绝不记录 DSN/凭据原文），并在抛出错误中给出可诊断的脱敏提示。
5. `src/conflua/infrastructure/persistence/migrations.py`：
   - `check_database_revision()` 在 PostgreSQL 下识别 `public` 对象时排除属于扩展的对象（通过查询 `pg_class`/`pg_namespace` 排除 `pg_depend` 中 `deptype = 'e'` 依赖的对象，或排除扩展拥有的表/视图/物化视图/序列），避免托管 PG 默认 `pg_stat_statements` 视图误判空库；
   - `_configuration()` 在 `getattr(sys, "frozen", False)` 时优先采用 `resource_root()`。

### 3. 同步更新所属单元测试
- `tests/unit/bootstrap/conftest.py`：同步隔离 `CONFLUA_DATA__DIRECTORY` 到 `tmp_path / "data"`。
- `tests/unit/bootstrap/test_config.py`：移除 `legacy.yaml` 兼容测试，改为标准 `config/conflua.yaml` 的 PG 覆盖测试。
- `tests/unit/bootstrap/test_paths.py`：更新为统一 `LocalStoragePaths.resolve(directory)` 契约与 `conflua.dispatch.lock` 断言。
- `tests/unit/interfaces/test_member_terminal_ws.py`、`tests/unit/interfaces/test_preferences.py`：移除 `Mock(path=...)` 兼容设置，使用隔离的 `CONFLUA_DATA__DIRECTORY`（确保测试不写入仓库根目录 `./data`）。
- `tests/unit/infrastructure/test_sqlite_database.py`：移除行 169–319 的真实 SQLite/Alembic 集成用例（保留纯 mock 单元测试）。
- `tests/unit/infrastructure/test_postgresql_persistence.py`：更新覆盖上述 `dialect.py`、`migrations.py`、`expressions.py` 与 `migrations/postgresql/env.py` 改动（注意遵守 `CONTRIBUTING.md` 单测风格，保持精简清晰）。

## 独占可写文件范围

- `config/conflua.yaml`
- `src/conflua/bootstrap/settings.py`
- `src/conflua/bootstrap/paths.py`
- `src/conflua/bootstrap/http.py`
- `src/conflua/infrastructure/persistence/dependencies.py`
- `src/conflua/infrastructure/persistence/migrations.py`
- `src/conflua/infrastructure/persistence/orm/dialect.py`
- `src/conflua/infrastructure/persistence/orm/expressions.py`
- `src/conflua/infrastructure/persistence/orm/transaction.py`
- `src/conflua/infrastructure/persistence/schema/models.py`
- `migrations/postgresql/env.py`
- `migrations/sqlite/versions/0001_baseline.py`
- `migrations/sqlite/sql/0001_baseline/01_schema.up.sql`
- 删除 `migrations/sqlite/versions/0002_relax_session_runtime.py`、`migrations/sqlite/sql/0002_relax_session_runtime/`
- `tests/unit/bootstrap/conftest.py`
- `tests/unit/bootstrap/test_config.py`
- `tests/unit/bootstrap/test_paths.py`
- `tests/unit/infrastructure/test_postgresql_persistence.py`
- `tests/unit/infrastructure/test_sqlite_database.py`
- `tests/unit/interfaces/test_member_terminal_ws.py`
- `tests/unit/interfaces/test_preferences.py`
- 本文档回报章节

## 接收与进展记录

- 2026-12-01 21:52 `高级开发2` 接收 `PGH-T01-20261201-01`（派发 `seq: 11`，引用授权 `seq: 6`）。已核对总计划修订 `1`、本任务文档 `Accepted`、工作区 `d:/sourcecodes/mywork/conflua` HEAD `c77f326`；工作区仅有 `web/` 下他人未提交变更，本任务不触碰 `web/`。开始实施。
- 2026-12-01 21:55 收到方案修订 `2`（`seq: 17`）：不再修改 `tests/unit/interfaces/test_member_terminal_ws.py`、`tests/unit/interfaces/test_preferences.py`（目录由 T03 删除），其余范围不变。已按新边界执行。
- 2026-12-01 22:00 实施完成，交付记录见下节。

## 交付与检查证据

### 实际变更（基线 `c77f326`，未提交，共享工作区 diff：20 个文件，+316/−324）

1. **路径与配置去兼容**
   - `config/conflua.yaml` 新增 `data.directory: ./data`；`DataSettings.directory: Path = Path("data")`。
   - `LocalStoragePaths.resolve(directory: Path)` 仅接收数据目录，`dispatch_target` 固定为 `<data>/conflua`（锁文件 `conflua.dispatch.lock`），删除 `sqlite_path` 回退与 `<db>.dispatch.lock` 旧锁名；`load_app_settings()` 直接把 `data.directory` 解析到用户目录下。
   - `bootstrap/http.py` 改为 `LocalStoragePaths.resolve(configured.data.directory)`。
   - `persistence/dependencies.py` 删除 `create_operation_guard` 及 `OperationGuard`/`FileOperationGuard` import。
2. **SQLite 迁移链合并**：`0001_baseline/01_schema.up.sql` 的 `sessions` 改为 `CHECK(length(trim(runtime)) > 0)` 并在末尾加 `model TEXT`（列序与旧 0002 重建结果一致）；`0001_baseline.py` 的 `revision = "relax_session_runtime_20261129"`、`down_revision = None`；删除 `0002_relax_session_runtime.py` 与 `sql/0002_relax_session_runtime/`；`migrations.py` 删除 `UPGRADEABLE_REVISIONS` 与升级分支，只接受空库（`for_migration=True`）或精确 `[head]`，错误提示去掉“支持的升级”措辞。
3. **PG 核心修复**
   - `schema/models.py:insertion_order()` 移除 `"messages"`。
   - `orm/expressions.py`：`_InsertionOrder` 及两侧列使用 `BigInteger().with_variant(Integer(), "sqlite")`，`legacy_order` → `sqlite_order`。
   - `orm/transaction.py`：导出 `POSTGRESQL_WRITE_LOCK`、`POSTGRESQL_LOCK_TIMEOUT_SQL`、`POSTGRESQL_WRITE_LOCK_SQL` 与 `acquire_postgresql_write_lock(connection)`，`configure_transaction` 复用该函数（私有 `_POSTGRESQL_WRITE_LOCK` 已改名）。
   - `migrations/postgresql/env.py`：离线模式用 `dialect_name="postgresql"` 渲染（不读取 DSN），事务内输出 `SET LOCAL lock_timeout` 与 `pg_advisory_xact_lock`；在线模式在 `begin_transaction()` 内先 `acquire_postgresql_write_lock`，再 `check_database_revision` 与 `run_migrations`；缺少 `connection` 时给出 `python -m conflua.migrate` 提示。与应用写事务共用同一 advisory lock 键，迁移与写请求互斥。
   - `orm/dialect.py`：仅在 URL 未指定 `connect_timeout` 时注入默认 5；`pool_recycle=1800`（保留 `pool_pre_ping`、`hide_parameters`）；`server_version_info` 非 tuple 或 `< (16, 0)` 均释放引擎并拒绝（未知版本显示 `unknown`）；探活失败通过模块 logger 记录 `error=<异常类型> sqlstate=<SQLSTATE>`，抛出的错误附带同样的脱敏信息，不含 DSN 与原始消息。
   - `migrations.py`：PG 空库识别改为查询 `pg_class`/`pg_namespace`（表/分区表/视图/物化视图/序列/外部表），排除 `pg_depend.deptype = 'e'` 的扩展对象；`_configuration()` 在 `sys.frozen` 时优先 `resource_root()`，否则沿用 `migration_resources` → `resource_root()`。
4. **单测**
   - `tests/unit/bootstrap/conftest.py` 隔离 `CONFLUA_DATA__DIRECTORY=tmp_path/data`。
   - `test_config.py`：删除 `legacy.yaml` 用例，改为标准配置的 PG 覆盖用例，并新增默认 `data.directory` 断言。
   - `test_paths.py`：改用 `resolve(directory)` 契约，断言 `conflua.dispatch.lock` 且不生成 `<db>.dispatch.lock`；`load_app_settings` 断言数据目录解析到用户目录。
   - `test_sqlite_database.py`：删除原第 169–319 行真实 SQLite/Alembic 用例及无用 import；版本校验改为 mock 参数化用例（旧 `baseline_20261128`、退役版本、无版本均被拒，空库与 head 可通过）。
   - `test_postgresql_persistence.py`：覆盖 `connect_timeout` 保留、`pool_recycle`、未知版本拒绝、脱敏日志与 SQLSTATE、`BigInteger` 类型、`insertion_order("messages")` 被拒、扩展对象过滤查询、frozen 资源优先级，以及 `env.py` 在线加锁顺序与离线渲染（用 mock 替换 `alembic.context` 后 `runpy` 执行，无真实数据库）。

### 检查结果

> `uv run --locked` 重新安装 `conflua.exe` 时因文件被占用失败（os error 32，疑为其他成员正在运行的进程），以下命令改用同一锁定环境 `.venv\Scripts\python -m ...` 执行。

| 命令 | 结果 |
| --- | --- |
| `python -m pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/test_sqlite_database.py tests/unit/bootstrap -q` | 170 passed |
| `python -m pytest tests/unit -q --ignore=tests/unit/interfaces` | 721 passed（当时 `tests/unit/interfaces/` 已由 T03 删除） |
| `python -m mypy src tests` | Success: no issues found in 310 source files |
| `python -m mypy migrations` | Success: no issues found in 4 source files |
| `python -m ruff check src/conflua/bootstrap src/conflua/infrastructure/persistence migrations tests/unit/bootstrap tests/unit/infrastructure` | All checks passed |
| `python -m ruff format --check`（同上范围） | 84 files already formatted |
| 一次性脚本（未入库）：临时目录执行 SQLite `run_migrations`，核对 `alembic_version == relax_session_runtime_20261129`、各表列与 ORM 元数据一致、空白 runtime 被 CHECK 拒绝、`grok` + `model` 可写、重复迁移幂等，`check_database_revision` 通过 | sqlite baseline OK |
| 一次性脚本（未入库）：`alembic upgrade head --sql`（PostgreSQL 离线） | 输出 `BEGIN; SET LOCAL lock_timeout = '30s'; SELECT pg_advisory_xact_lock(7165066918355099904); ...`，含 `postgresql_baseline_20261201` |

### 未运行项与风险

- 未连接真实 PostgreSQL，未验证扩展对象过滤 SQL、`lock_timeout` 与在线 advisory lock 的实际行为（按修订 `2` 不做集成测试）。
- 未运行全仓 `ruff check .`、`ruff format --check .`、全量 `pytest`，留给 T03 Phase 2 联合复验。
- 行为变化：未显式配置 `data.directory` 且自定义了 `database.path` 的部署，房间/锁目录不再跟随数据库目录，改为 `./data`（桌面端为 `~/.conflua/data`）；旧 `<db名>.dispatch.lock` 不再使用。仍停在 `baseline_20261128` 的 SQLite 库会被拒绝，需要重建。
- 残留（不在 T01 范围）：`migrations/README.md` 第 20、39、50 行仍描述 `0002_relax_session_runtime`、`baseline_20261128` 升级与 `UPGRADEABLE_REVISIONS`，需由 T02 同步。
