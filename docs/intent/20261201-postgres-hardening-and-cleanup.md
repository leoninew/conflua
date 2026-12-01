# 意图 · PostgreSQL 持久化加固、移除向后兼容与集成测试清理
最后修改时间: 2026-12-01 21:54:30

## 审查状态

Accepted（频道 `0SD6T3PJW037Q` `seq: 6` 授权实施，并按 `seq: 15` 追加明确边界：**不做集成测试，不做接口测试**）。

## 背景

变更 `263fd6dc` 完成了单实例服务端 PostgreSQL 持久化支持。经 `seq: 3` 架构质量评估，代码分层和凭据安全整体达标，但存在三类需收口的问题：

1. 当前保留了多处面向历史配置、历史 SQLite 锁路径与历史迁移版本的向后兼容实现；用户明确要求不做向后/向下兼容，直接移除相关实现。
2. 仓库仍保留 `tests/integration/` 及混入 `tests/unit/` 中的真实数据库/子进程跨组件集成用例；用户明确要求检查并移除所有集成测试。
3. 评估暴露了若干 PostgreSQL 实现瑕疵、HTTP 错误契约缺口与文档漂移，需一并修正。

## 目标与范围

1. **移除向后兼容实现**：
   - 本地存储路径统一由 `data.directory` 决定，移除 `LocalStoragePaths` 面向 SQLite 的父目录回退与 `<db>.dispatch.lock` 历史锁文件名兼容，统一使用 `<data.directory>/conflua.dispatch.lock`；在 `config/conflua.yaml` 显式配置 `data.directory`。
   - 移除 `persistence/dependencies.py` 中仅遗留给旧调用方的 `create_operation_guard(database)`。
   - 移除配置单测中针对缺 `backend` 旧配置的兼容用例。
   - 移除 SQLite 历史版本在线升级兼容链（合并 `0002_relax_session_runtime` 的 `sessions` 最终表定义至 `0001_baseline`，保持唯一 revision `relax_session_runtime_20261129` 以避免破坏当前运行中的开发库，删除 `0002` 与 `UPGRADEABLE_REVISIONS`）。
2. **检查并移除所有集成测试与接口测试**：
   - 删除 `tests/integration/` 全部文件及 `pyproject.toml` 中的 `integration` marker。
   - 删除 `tests/unit/interfaces/` 全部接口测试文件，不再新增任何接口测试。
   - 清理 `tests/unit/` 中实际创建真实 SQLite 数据库或启动真实子进程的跨组件集成用例（`test_desktop_exit.py` 真库用例、`test_delivery_actions.py:352` 真库用例、`test_sqlite_database.py` 真库 Alembic 用例、`tests/unit/packaging/test_specflow_templates.py` 打包子进程端到端用例），仅保留领域/应用/基础设施/启动层纯单元测试与前端纯单元测试。
   - 清理活跃文档（`CONTRIBUTING.md`、`docs/design/backend-architecture.md`、`docs/guide/tsid-primary-keys.md`）中的集成测试与接口测试入口及说明。
3. **修正评估发现的其他问题**：
   - 对齐 `schema/models.py:insertion_order()` 与 PG `messages` 表定义（移除 `"messages"`），并将 `_InsertionOrder` 类型与 PG `BIGINT` 对齐。
   - 为 `migrations/postgresql/env.py` 增加事务级 advisory lock 防止并发迁移竞态，并补齐离线 `--sql` 模式。
   - 修复 `orm/dialect.py` 硬编码覆盖 DSN `connect_timeout`、服务端版本 `None` 静默放行及连接失败完全无脱敏诊断日志的问题，补充连接池 `pool_recycle`。
   - 改进 `migrations.py:check_database_revision()` 在 PostgreSQL 下对扩展所属对象（如托管 PG `public` 下的 `pg_stat_statements`）的误判，并修正冻结桌面包 `migration_resources` 优先级。
   - 将 PG `lock_timeout`（SQLSTATE `55P03`）纳入 HTTP 错误契约映射为 `503`，在输入校验层统一拦截 `\x00`（NUL 字节）返回 `422`。
   - 同步更新 `migrations/README.md`、`README.md`、`docs/design/backend-architecture.md`（说明 PgBouncer/连接池约束、`POSTGRESQL_MIGRATION_HEAD`、统一锁路径及 `orm/` 模块最新职责）。

## 验收标准

| ID | 验收条件 |
| --- | --- |
| A01 | 本地路径、配置、依赖工厂与 SQLite 迁移链均不再保留历史向后兼容分支；`LocalStoragePaths` 统一按 `data.directory` 解析并固定使用 `conflua.dispatch.lock`；SQLite 仅保留单基线 revision `relax_session_runtime_20261129`。 |
| A02 | `tests/integration/`、`pyproject.toml` 的 `integration` marker、活跃文档中的集成测试说明，以及 `tests/unit/` 中已确认的真实数据库/真实子进程集成测试均已移除；纯单元测试完整保留。 |
| A03 | `insertion_order` 与 PG schema 一致；PG 迁移具备 advisory lock 并发互斥与离线模式；`connect_timeout` 不再覆写用户 DSN；连接失败记录脱敏 SQLSTATE/异常类名；PG 空库校验排除扩展所属对象；版本校验拒绝缺失版本信息。 |
| A04 | HTTP 层将数据库锁超时（`55P03`）映射为 `503`（不破坏分层导入约束）；文本输入层拦截 `\x00` 返回 `422`；相关文档与单测同步更新并通过 `mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .` 与 `pytest`。 |
