# 验证 · PostgreSQL 持久化加固、移除向后兼容与测试边界收敛
最后修改时间: 2026-12-01 23:04:40

## 审查状态

Accepted（T01–T04 全部接受，A01–A04 及方案 B 修订全部满足；工作区未暂存、未提交）。

## 意图与计划对齐

依据[意图](../intent/20261201-postgres-hardening-and-cleanup.md)、[总计划修订 3](../plan/20261201-postgres-hardening-and-cleanup.md)及频道 `0SD6T3PJW037Q` `seq: 6`、`seq: 15`、`seq: 35`、`seq: 37` 授权，由 `高级开发2`（T01）、`中级开发`（T02）、`测试`（T03、T04）协作完成并在基线 `c77f326` 共享工作区联合验收（另有 `seq: 41` 授权的 `web/src/domains/room/room.css` 列表标号修复已独立审查接受）。

## 验收证据

| 标准 | 结论与证据 |
| --- | --- |
| A01 移除向后兼容 | `config/conflua.yaml` 显式配置 `data.directory: ./data`，`LocalStoragePaths.resolve(directory)` 统一解析并固定使用 `conflua.dispatch.lock`；移除 `create_operation_guard`；SQLite 合并 `0002_relax_session_runtime` 至单基线 `0001_baseline`（revision 保持 `relax_session_runtime_20261129`），删除 `0002` 与 `UPGRADEABLE_REVISIONS`；移除旧配置兼容测试。 |
| A02 测试边界收敛（方案 B） | 移除原有 6 个集成测试模块、全部 19 个 `tests/unit/interfaces/` 接口测试、`test_specflow_templates.py` 及 `tests/unit/` 中的 4 处应用真库用例与 2 个真库迁移函数。新建 `tests/README.md`、`tests/integration/README.md` 写明准入原则与禁止清单，并在 `tests/integration/` 仅保留 2 文件共 6 项极小持久层底线正向用例（纯 `:memory:` SQLite，校验无磁盘文件；覆盖 SQLite 迁移/ORM 对齐、PG DDL 表/列/`insertion_order` 静态对齐、核心仓储 SQL 与 `UPDATE ... RETURNING` 及事件游标）。`pyproject.toml`、`CONTRIBUTING.md`、`docs/design/backend-architecture.md` 已同步，默认 `pytest` 自动覆盖。 |
| A03 PG 持久化与迁移修复 | `schema/models.py:insertion_order()` 移除 `"messages"`，`_InsertionOrder` 对齐 `BigInteger`；`migrations/postgresql/env.py` 在线事务增加 `SET LOCAL lock_timeout = '30s'` 与事务级 `pg_advisory_xact_lock` 并支持离线 `--sql` 模式；`orm/dialect.py` 保留用户 `connect_timeout`、配置 `pool_recycle=1800`、拒绝未知/`< 16` 版本并输出脱敏诊断日志；`migrations.py` 排除 `pg_depend.deptype = 'e'` 扩展对象并在 `sys.frozen` 时优先 `resource_root()`。 |
| A04 错误契约与文档 | `exception_handlers.py`（零跨层导入）将 PG `55P03` 与 SQLite 锁忙映射为 `503/database_busy`；`domain/rooms/text.py` + 全请求 DTO + `api_router` 统一 `HTTPConnection` 依赖拦截路径参数、查询参数及 `X-Conflua-Session-Id` 中的 `\x00`（HTTP `422/validation_error`、WebSocket `1008`）；同步更新活跃文档。 |

## 检查命令与结果

在仓库根目录以现有锁定虚拟环境（`--no-sync`）完成架构独立复验：

| 命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（312 个文件） |
| `uv run --locked --no-sync mypy migrations` | 通过（4 个文件） |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 通过（664 个文件） |
| `uv run --locked --no-sync pytest -q tests/integration --durations=0` | 6 passed in 0.68s（纯 `:memory:` SQLite） |
| `uv run --locked --no-sync pytest -q` | 723 passed in 4.41s |
| `git diff --check` | 通过 |

## 边界说明与风险

- 遵守 `seq: 15` 与 `seq: 37`，仓库不做接口测试、不创建磁盘 SQLite 测试文件、不连接真实 PostgreSQL；HTTP `422`/`503`、WebSocket `1008` 及 PG 真库扩展对象过滤/在线锁行为以代码审查与静态/单元测试验证为准。
- 行为变更：仅自定义 `database.path` 而未配置 `data.directory` 的旧部署，本地资源与锁路径改为 `./data`（桌面端 `~/.conflua/data`），投递锁统一为 `conflua.dispatch.lock`；仍停留在 `baseline_20261128` 的旧 SQLite 库需重建。
- 工作区同时包含 `web/src/domains/room/room.css`（列表标号修复，已验收）及 `高级开发1` 的 3 个前端文件（`RoomComposer.vue`、`composerValidation.*`），提交时请按范围分别暂存。

## 建议提交信息

```text
refactor(persistence): remove legacy compat, enforce minimal persistence tests, and harden PostgreSQL

- Unify local storage paths on data.directory with conflua.dispatch.lock and squash SQLite baseline migrations
- Drop interface/E2E/disk-DB tests, add strict test admission rules, and retain 6 in-memory persistence baseline checks
- Harden PostgreSQL migrations, engine options, lock-timeout 503 mapping, and centralized NUL validation
```
