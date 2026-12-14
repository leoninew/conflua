# 子任务 T01 · 存储配置与引擎
最后修改时间: 2026-12-01 18:05:17

## 审查状态

Accepted

## 父任务与权威记录

- 总意图 [PostgreSQL 持久化支持](../../intent/20261201-postgresql-support.md)。
- 权威总计划与协调根见 [总计划](../../plan/20261201-postgresql-support.md)。任务 `T01`，方案修订 `2`。

## 目标与验收

交付后端选择、引擎工厂和本地路径配置，作为迁移与事务适配的输入。覆盖 `A01` 的配置与路径部分。给定有效 DSN 可建立 PostgreSQL 连接并释放连接池。原 SQLite 配置应解析到原数据库、图片、工作树和锁文件位置，含自定义数据库文件名场景。

## 输入与开始条件

以总计划和分配登记为准。输入为当前 SQLite 配置装配与连接行为，评估基线 `1dd909c`。

## 范围与文件

主要涉及 `bootstrap/settings.py`、`bootstrap/paths.py`、`bootstrap/dependencies.py`、`infrastructure/persistence/orm/{database,dialect}.py`、`infrastructure/persistence/guards.py`、`infrastructure/dispatch/dependencies.py`、配置示例和依赖锁。检查 SQLite 注入引擎的测试入口。公开的 PostgreSQL 服务启动接入归 `T04`。

## 局部设计与实施

1. 集中校验后端、DSN 和本地数据目录。显式选用 PostgreSQL 时要求有效 DSN，凭据在配置校验及连接错误中脱敏。保留 SQLite 旧配置的读取方式。
2. 让图片、worktree 和锁使用解析后的本地路径。房间和会话锁目录可独立于数据库文件，调度锁保持与历史 SQLite 数据库文件名相对应。启动时验证本地目录可创建及可写。
3. 加入锁定版本的 `psycopg` 可选依赖和连接池配置，检查超时、失效连接和关闭。SQLite 保留现有连接选项及 `PRAGMA`。

## 检查与交付

运行配置与路径单测、SQLite 数据库单测。用隔离 PostgreSQL 验证 `SELECT 1`、缺驱动、连接失败和诊断脱敏。交付配置字段、路径兼容规则、引擎工厂及对应版本。引擎工厂供 `T02` 的 Alembic 环境使用。

## 风险

旧文件锁路径改变会使使用同一 SQLite 文件的进程失去原互斥。通过默认配置和自定义文件名两类路径检查核对。

## 交接、接收与交付记录

分配 `PG-T01-20261201-01`。代码和回报位置均为总计划的权威 worktree。依据频道 `seq: 5`，在产品修改前落盘接收记录，并用 Conflua 向 `架构` 回报接收和交付。

- 2026-12-01 17:41:46，`PG开发` 接收 `PG-T01-20261201-01`。已核对权威协调根的实际 HEAD `1dd909c`、方案修订 `2`、无直接前置。授权依据为用户频道 #5 与架构委派 #6。交付范围为配置、路径、引擎与可选依赖，使用独立测试环境。
- 2026-12-01 17:51:47，已在独立环境验证 192 项现有测试，并在一次性 PostgreSQL 16.14 / 18.6 容器上通过连接、池失效重连、释放及认证失败脱敏探针。依据 #9 补充 `public` 搜索路径与 TLS 检查，再复核历史文件锁位置。

### 交付待审查

2026-12-01 18:05:17，`PG-T01-20261201-01` 已交付到权威协调根，基于 `1dd909c` 的共享工作区 diff。直接前置无。T02 的并行改动也在同一工作区，回归检查覆盖当时可见的集成状态。

- `bootstrap/{config,settings,paths,dependencies,http}.py` 与 `config/conflua.yaml`、`.env.example` 负责集中校验和路径装配。`database.backend` 默认 `sqlite`，`database.dsn` 用 `SecretStr`，接受 `postgresql` 和 `postgresql+psycopg` URL。`data.directory` 可独立指定附件、工作树和锁目录。默认 SQLite 各目录仍在数据库文件的父目录，SQLite 调度锁保留 `<数据库文件名>.dispatch.lock`，房间和会话锁沿用原哈希文件名。PostgreSQL 默认使用服务端工作目录下的 `data/`，调度锁为 `conflua.dispatch.lock`。显式改动 `data.directory` 会迁移本地资源的查找位置，也会改变文件锁的协调位置。已有部署需要在切换目录前安排资源迁移。
- `orm/database.py` 支持给定引擎时省略文件路径，保留 SQLite 路径构造与事务行为。`orm/dialect.py` 的 `create_postgresql_engine(settings.database.postgresql_url())` 返回已通过 `SELECT 1` 的同步引擎。它设置 5 秒连接超时和池预检查，固定 `search_path=public`，保留额外启动选项及 TLS 参数。`pyproject.toml` 和 `uv.lock` 锁定 `psycopg[binary]==3.3.4`。
- `bootstrap/http.py` 仅接入本地资源路径和写入探针，路径同时传入 `dispatch/dependencies.py`、`persistence/guards.py` 和 HTTP 依赖；`persistence/dependencies.py` 保留 SQLite 兼容构造。已按 #8、#9 协调 HTTP 路径接入和引擎接口。`orm/database.py`、`orm/dialect.py` 均可交接。

| 检查命令 | 结果 |
| --- | --- |
| `uv lock --offline`、`uv lock --check --offline`、`uv sync --locked --extra postgres` | 通过。安装使用独立的 `UV_PROJECT_ENVIRONMENT=%TEMP%/conflua-pg-t01-20261201-01`。 |
| `python -m pytest -q tests/unit` | 1095 通过，含配置脱敏、默认和自定义 SQLite 锁文件名、PG 本地路径及不可写目录。 |
| `python -m pytest -q -m integration tests/integration` | 19 通过，覆盖 SQLite 业务路径。 |
| `ruff check <T01 Python 文件>`、`ruff format --check <T01 Python 文件>`、`mypy --cache-dir <独立目录> src tests`、`git diff --check` | 通过。Ruff 核对 13 个 T01 Python 文件，mypy 核对 330 个源文件。 |
| `docker run --rm -d -p 127.0.0.1::5432 … postgres:16` 与 `postgres:18`，独立环境的 `python -` 调用引擎工厂 | PostgreSQL 16.14、18.6 均通过 `SELECT 1`、池失效重连、释放及认证失败脱敏。追加探针通过 `SHOW search_path`、`SHOW statement_timeout`，验证 `sslmode=disable` 可连，`sslmode=require` 在无 TLS 的容器上按预期拒绝。一次追加探针早于容器完成初始化，等待就绪后通过。容器均已停止。 |
| `python -` 拦截 `psycopg` 导入并调用工厂 | 缺驱动时提示安装 `postgres` extra，异常文本不含哨兵凭据。 |

T01 配置、路径和引擎验收通过。独立探针未使用现有业务数据库或主仓库 DSN。未运行桌面发行包及服务镜像验证，归 T04；PostgreSQL 事务策略归 T03，启动及 revision、版本诊断归 T04。其余未完成项、范围偏差或待仲裁事项无。
