# 总计划 · PostgreSQL 持久化支持
最后修改时间: 2026-12-01 18:40:00

## 审查状态

Accepted

## 意图依据

首期交付单实例 Conflua 服务端使用 PostgreSQL 专用空库的能力，SQLite 继续作为默认后端。主要验收是迁移可重复运行、查询行为一致、并发发布和事件游标正确、投递认领原子。MySQL 延后。参见 [已记录的意图与验收标准](../intent/20261201-postgresql-support.md)。

## 技术决策

| 边界 | 首版方案 |
| --- | --- |
| 配置 | `database.backend` 和 `database.dsn`，后端取 `sqlite` 或 `postgresql`，沿用 `CONFLUA_` 环境变量覆盖。PostgreSQL 通过 `postgresql+psycopg` 使用 SQLAlchemy 同步连接池，驱动作为 `postgres` 可选依赖。连接超时、凭据脱敏和启动错误集中处理。 |
| 本地存储 | `data.directory`。SQLite 未设置时沿用 `database.path` 的父目录及历史锁文件位置。PostgreSQL 未设置时使用服务端当前工作目录的 `data/`。图片、worktree、操作锁和调度锁使用同一套已解析的本地路径。 |
| 迁移 | PostgreSQL 使用独立的 SQL-first Alembic 链，配置指向专用数据库的 `public` schema。先运行现有显式迁移入口，服务启动只核对 PostgreSQL revision。SQLite 保留现有启动迁移。迁移与运行可分别使用具备所需权限的 DSN。 |
| 查询 | 共用 SQLAlchemy 仓储，集中处理排序、时间和字面子串匹配。PostgreSQL 用显式插入顺序列、UTC 原生时间、部分唯一索引及原生 `UPDATE … RETURNING` 保留业务语义。 |
| 事务 | 继续由 HTTP 请求切面管理请求写事务，由异步任务管理工作单元的短事务。会话开始时应用统一的后端事务策略。PostgreSQL 写事务用 `READ COMMITTED`，由事务级 advisory lock 保证现有串行写语义。独立读事务使用 `REPEATABLE READ` 保证多条查询共享快照。 |
| 交付 | 开发环境通过可选依赖运行。两套服务端 Docker 构建包含 PostgreSQL 驱动和迁移资源。桌面发行包继续交付 SQLite 配置和资源。 |

方言小模块承载连接与 SQL 表达式差异，SQLAlchemy 仓储承载业务查询，启动层组合运行依赖，应用层继续使用现有端口。全库写事务的串行化保证覆盖跨频道写入。锁绑定数据库事务，认领和回执各有短事务，Agent RPC 位于两者之间。

## 子任务与协调

### 协调信息

- 方案修订 `3`。
- 当前权威协调根为 `C:/Users/wangm25/.conflua/data/worktrees/0SCPZ3CQR03RZ/0SD4XZBBC03S7`。跨 worktree 分配前，确认执行者能读取此处的总计划并写入各自 task 的回报章节。
- `架构` 会话负责维护登记、审核直接前置版本、集成和组织整体验收。
- 频道 `seq: 3` 确定实施目标，`seq: 5` 给出分层和事务约束、临时真库验证和 Conflua Codex `group/gpt` 协作范围。接受修订 `2`，进入实现与验证。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [存储配置与引擎](../task/20261201-postgresql-support/T01-storage-bootstrap.md) | 无 | 校验后的后端配置、可连接的引擎工厂和兼容原布局的本地路径。以现有 SQLite 启动和真实 PostgreSQL 基本连接检查。 | A01（配置与路径） |
| T02 | [迁移与仓储方言](../task/20261201-postgresql-support/T02-schema-and-dialect.md) | 无，迁移使用 SQLAlchemy 已连接的 `Connection` | PostgreSQL 空库可迁移，真实约束、读写往返和查询语义通过检查，SQLite 现有迁移链保持可用。 | A02、A03（查询） |
| T03 | [事务与并发语义](../task/20261201-postgresql-support/T03-transaction-semantics.md) | T01 已交接并确认构造器，T02 migration head 及 ORM 方言适配已接受 | 双连接确定性验证同频道发号、发布幂等、事件游标、快照及投递认领和回滚。 | A03（事务） |
| T04 | [服务接入与交付验证](../task/20261201-postgresql-support/T04-server-rollout.md) | T01 配置及引擎最终交付和 T03 事务策略及双连接证据均已接受 | 服务端及 Docker 能迁移和启动，失败可诊断，关键往返、SQLite 回归和恢复演练附证据。 | A01（启动）、A04 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | PG开发 | PG-T01-20261201-01 | 当前频道 worktree 的 T01 交付，基于 `1dd909c` | 已审查配置、路径与引擎及 T01 交付证据 |
| T02 | accepted | 架构 | PG-T02-20261201-01 | 当前频道 worktree 的 T02 范围，PG head `postgresql_baseline_20261201` | 已核对 T02 迁移与查询证据及 SQLite 回归 |
| T03 | accepted | 架构 | PG-T03-20261201-01 | 当前频道 worktree 的事务策略及 T03 检查记录 | PostgreSQL 双连接检查通过 |
| T04 | accepted | 架构 | PG-T04-20261201-01 | 当前频道 worktree 含 T01–T03 交付，基于 `1dd909c` 的未提交 diff | PG16/18 服务入口、两镜像、配套恢复与质量检查通过；资源留存见验证报告 |

### DAG 与实施批次

`[T01 的构造器, T02] → T03`，`[T01 最终交付, T03] → T04`。`T01` 独占引擎、路径及现有 `orm/dialect.py`。`T02` 独占迁移、ORM 类型与模型、仓储模块，在独立 `orm/expressions.py` 实现查询表达式。`T03` 接管已交接的 `orm/database.py`，`T04` 装配迁移及服务入口。

### 分配历史

- 2026-12-01 17:39:01，`T01` / `PG-T01-20261201-01` 分配至 `PG开发`，`T02` / `PG-T02-20261201-01` 分配至 `架构`。实施依据为频道 `seq: 5`。执行者写入各自 task 的接收、进展与交付章节。
- 2026-12-01 17:43:26，核对 `T01` 和 `T02` 已落盘的接收记录，更新登记为 `running`。
- 2026-12-01 17:57:36，`T02` 提交后审查接受。SQL-first 迁移已在 PostgreSQL 18.6 验证，现有 HTTP 发布场景与 SQLite 回归通过。基线细节见 T02 交付记录。
- 2026-12-01 18:03:01，`T03` / `PG-T03-20261201-01` 分配给 `架构` 并接收。T01 在频道 `seq: 13` 交接 `orm/database.py`，配置层和引擎仍由 T01 独占。调整 T03 的前置边界，方案升至修订 `3`，T01 和 T02 的实施及验收范围保持原登记。
- 2026-12-01 18:07:40，`T01` 交付审查接受。频道 `seq: 14` 和 T01 交付记录包含 PostgreSQL 16.14、18.6 的引擎探针，以及配置和历史路径回归。
- 2026-12-01 18:13:52，接受 `T03` 的现有切面和工作单元适配及真库验证。将 `T04` / `PG-T04-20261201-01` 分配至 `架构` 并接收。
- 2026-12-01 18:40:00，核对 T04 交付及测试成员频道 `seq: 16` 的独立 PostgreSQL 16.14 入口证据，接受 `T04`。服务端实际安装包补齐迁移资源，两个 Dockerfile 均完成真实构建和 PostgreSQL、SQLite 启动检查。整体 A01–A04 的证据、限制和临时资源留存在[验证报告](../verification/20261201-postgresql-support.md)。任务交付均已集成，未暂存或提交。

## 验证计划

- 先运行仓库已有的后端单测和静态检查。使用 `uv run --locked pytest` 和 `make check`，并运行 `uv run --locked pytest -m integration tests/integration` 验证 SQLite 回归。
- PostgreSQL 优先通过 `dbtalk --dsn-env DBTALK_DSN_WANGM_POSTGRES` 管理本次专用临时库。以 Alembic 初始化，并验证约束、关键仓储行为和双连接事务。记录版本、命令和结果，在取证后移除本功能临时集成测试及夹具。已有 SQLite 测试属于回归入口。
- 以同一集成版本检查服务启动、两个 Docker 构建入口、备份恢复及 SQLite 迁移基线。`T04` 汇集证据，`架构` 会话按阶段授权核对 `A01`–`A04` 并形成验证报告。

## 风险与恢复

- PostgreSQL identity 负责发号。事件 ID 按提交可见的保证来自串行写事务。所有事件写路径都要覆盖双连接验收。
- 长写事务会延长写锁等待。检查请求提交点、后台重试，以及外部 Agent 调用和文件操作是否持有写事务。记录锁超时诊断和恢复行为。
- PostgreSQL 部署失败时先停止服务，保留数据库及本地目录以供核对并恢复上一个已知可用部署。已投入使用的 PostgreSQL 实例从配套的数据库备份和本地文件备份恢复。切回 SQLite 读取的是原 SQLite 数据，PG 新增记录和附件引用需要单独迁移。

## 用户审查记录

频道 `seq: 3` 确定 PostgreSQL 优先、MySQL 延后。单实例专用空库、服务端交付、显式迁移和验证版本均为本次拟定的首版方案。
