# 计划 · PostgreSQL 持久化加固、移除向后兼容与集成测试清理
最后修改时间: 2026-12-01 22:28:00

## 审查状态

Accepted（方案修订 `3`：依据频道 `0SD6T3PJW037Q` `seq: 35` 授权，新增 T04 补齐方案 B 极小持久层底线集成测试及 `tests/` 准入原则文档）。

## 意图依据

见[意图文档](../intent/20261201-postgres-hardening-and-cleanup.md)。

## 技术决策

1. **存储路径去兼容**：`config/conflua.yaml` 增加 `data.directory: ./data`，`DataSettings.directory: Path = Path("data")`。`LocalStoragePaths.resolve(directory: Path)` 不再接收 `sqlite_path`，固定输出 `rooms`、`worktrees`、`locks`、`dispatch_target = root / "conflua"`。桌面端 `load_app_settings()` 直接解析 `data.directory` 到 `active_user_root`。
2. **迁移链去兼容与并发安全**：
   - SQLite 将 `0002_relax_session_runtime` 的最终 `sessions` 表结构合并回 `0001_baseline/01_schema.up.sql`，`0001_baseline.py` 保持 `revision = "relax_session_runtime_20261129"`、`down_revision = None`，删除 `0002` 及 `migrations.py` 中的 `UPGRADEABLE_REVISIONS`。
   - PostgreSQL 在 `migrations/postgresql/env.py` 在线事务内显式执行 `SET LOCAL lock_timeout = '30s'` 与事务级 `pg_advisory_xact_lock`（复用 `orm/transaction.py` 导出的锁常量或加锁函数），并补齐 `context.is_offline_mode()` 分支。
   - `check_database_revision()` 在 PostgreSQL 下识别 `public` 非空对象时排除 `pg_depend` 中 `deptype = 'e'`（扩展归属）的对象；`_configuration()` 在 `getattr(sys, "frozen", False)` 时优先使用 `resource_root()`。
3. **PG 引擎与 ORM 修正**：
   - `schema/models.py:insertion_order()` 移除 `"messages"`；`orm/expressions.py` 中 `_InsertionOrder` 使用 `BigInteger().with_variant(Integer(), "sqlite")`。
   - `orm/dialect.py:create_postgresql_engine()` 仅在 `"connect_timeout" not in url.query` 时注入 `"connect_timeout": 5`，显式设置 `pool_recycle=1800`；`not isinstance(version_info, tuple) or version_info < (16, 0)` 均拒绝；连接失败时通过模块 logger 输出脱敏错误类型与 `pgcode`/SQLSTATE（严禁输出 DSN 或凭据）。
4. **HTTP 错误契约与输入校验（严守分层边界）**：
   - `interfaces/http/exception_handlers.py` 不直接导入 `sqlalchemy` 或 `psycopg`；在 `unexpected_exception_handler` 中通过鸭子类型检查异常及 `orig`/`__cause__` 的 `sqlstate == "55P03"`（PG `lock_not_available`）或 SQLite `database is locked`，命中时返回 `503`（`code="database_busy"`）并记录告警日志。
   - 在输入/领域校验入口统一拦截文本字段中的 `\x00`（NUL 字节），返回 `422`（`RoomInputError` 或 `RequestValidationError`）。
5. **集成测试与接口测试彻底清理**：
   - 删除 `tests/integration/` 全部文件与 `pyproject.toml` 中的 `integration` marker。
   - 删除 `tests/unit/interfaces/` 全部接口测试文件，不再新增任何接口测试。
   - 清理 `tests/unit/` 中真实 SQLite/Alembic 与打包子进程集成用例：`test_desktop_exit.py` 真库用例（行 42/292/459，保留纯单测）、`test_delivery_actions.py:352` 真库用例、`test_sqlite_database.py` 行 169–319 真库 Alembic 用例（保留纯 mock 单测）、`tests/unit/packaging/test_specflow_templates.py`。

## 子任务与协调

### 协调信息

- 方案修订：`2`（`seq: 15` 追加“不做接口测试”，移除 `tests/unit/interfaces/` 并收回 T01/T02 对 `tests/unit/interfaces/` 的修改/新增权，交由 T03 统一删除）
- 权威协调根：`d:/sourcecodes/mywork/conflua`
- 代码工作区：`d:/sourcecodes/mywork/conflua`（基线 `c77f326`；注意工作区存在 `高级开发1` 对 `web/src/domains/room/RoomComposer.vue` 及 `composerValidation.*` 的独立未提交变更，所有子任务严禁触碰 `web/` 下这些文件）。
- 主责成员：`架构`（`0SD6T5S4C02P0`）。

### 任务定义表

| ID | 任务文档 | 直接前置任务 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [移除向后兼容与修复 PG 核心](../task/20261201-postgres-hardening-and-cleanup/T01-remove-backward-compat-and-fix-pg-core.md) | 无 | 完成路径/配置/依赖/SQLite 迁移去兼容，修复 `insertion_order`、PG 迁移锁与离线模式、`connect_timeout`/诊断日志/版本校验/扩展对象过滤，同步相关单测（并清理 `test_sqlite_database.py` 真库用例）。 | A01、A03、A02（部分） |
| T02 | [HTTP 错误契约与文档同步](../task/20261201-postgres-hardening-and-cleanup/T02-pg-http-errors-and-docs.md) | 无 | 补齐 `\x00` 输入校验（422）与数据库锁超时 `55P03` 映射（503），同步 `migrations/README.md`、`README.md`、`CONTRIBUTING.md`、`docs/design/backend-architecture.md`、`docs/guide/tsid-primary-keys.md` 与对应单测。 | A04、A02（文档） |
| T03 | [移除集成测试与联合复验](../task/20261201-postgres-hardening-and-cleanup/T03-remove-integration-tests-and-verify.md) | Phase 1 无；Phase 2 依赖 T01、T02 接受 | Phase 1 删除 `tests/integration/`、`pyproject.toml` marker 与 `tests/unit/` 隐藏集成用例；Phase 2 在 T01/T02 接受后执行全量静态检查与单测复验。 | A02、A04（复验） |
| T04 | [补齐极小持久层底线集成测试与准入原则](../task/20261201-postgres-hardening-and-cleanup/T04-minimal-persistence-integration-baseline.md) | T01–T03 全部接受 | 新建 `tests/README.md`、`tests/integration/README.md` 写死准入与禁止原则；仅补齐迁移/ORM 对齐（含 PG DDL 静态结构校验）与核心 SQLAlchemy 仓储真实执行底线测试；更新 `pyproject.toml`、`CONTRIBUTING.md`、`backend-architecture.md` 并全量复验。 | A02（方案 B 修订） |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 高级开发2（`0SD6WBKKR01BT`） | `PGH-T01-20261201-01` | `c77f326` 共享工作区 diff（20 文件，+316/-324） | 架构审查通过：去兼容、SQLite 单基线合并、PG 迁移锁/离线模式/扩展过滤/`connect_timeout`/诊断日志/`insertion_order` 对齐全部达标 |
| T02 | accepted | 中级开发（`0SD6TRCCC011Q`） | `PGH-T02-20261201-01` | `c77f326` 共享工作区 diff（含 `seq: 29` 返工） | 架构复审通过：55P03/SQLite 锁忙→503、全 DTO + `api_router` 集中路径/查询/`X-Conflua-Session-Id` NUL 校验（HTTP 422 / WS 1008）及 5 份活跃文档同步达标 |
| T03 | accepted | 测试（`0SD6TRXRG01P8`） | `PGH-T03-20261201-01` | `c77f326` 共享工作区 Phase 1+2 终验交付 | 架构终审通过：集成测试与接口测试全面清理无残留，首轮检出的路径/查询/请求头 NUL 缺口已闭环复验；全量 717 项后端单测、mypy（310/4）、ruff check/format 及 `git diff --check` 全绿 |
| T04 | accepted | 测试（`0SD6TRXRG01P8`） | `PGH-T04-20261201-01` | `c77f326` + T01–T04 共享工作区 | 架构终审通过：新建 `tests/README.md` 与 `tests/integration/README.md` 准入原则；6 项纯 `:memory:` 持久层底线用例（0.68s）覆盖 SQLite 迁移/ORM 对齐、PG DDL 静态核对与核心仓储 SQL/`RETURNING`；全量 723 项单测与静态检查全绿 |

### DAG 与并行隔离

`[T01, T02, T03-Phase1]` 完全并行且写入文件零重叠 → 主会话初审接受 T01、T02、T03-Phase1 → `T03-Phase2` 联合复验 → 架构终验并向用户汇报。

## 验证计划

- `uv run --locked mypy src tests`
- `uv run --locked mypy migrations`
- `uv run --locked ruff check .`
- `uv run --locked ruff format --check .`
- `uv run --locked pytest`
- 核对无 `tests/integration`、`pytest.mark.integration`、活跃文档集成测试入口及 `create_operation_guard` / `UPGRADEABLE_REVISIONS` 残留。
