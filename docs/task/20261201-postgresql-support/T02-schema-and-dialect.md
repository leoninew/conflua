# 子任务 T02 · 迁移与仓储方言
最后修改时间: 2026-12-01 17:57:36

## 审查状态

Accepted

## 父任务与权威记录

- 总意图 [PostgreSQL 持久化支持](../../intent/20261201-postgresql-support.md)。
- 权威总计划与协调根见 [总计划](../../plan/20261201-postgresql-support.md)。任务 `T02`，方案修订 `2`。

## 目标与验收

交付 PostgreSQL SQL-first 基线与可在两种数据库运行的仓储，覆盖 `A02` 与 `A03` 的查询部分。用 Alembic 初始化真库后，检查 ORM 读写、查询范围、排序、时间和约束。

## 输入与开始条件

迁移输入为已连接的 SQLAlchemy `Connection`，由后续服务装配组装。评估基线 `1dd909c`。

## 范围与文件

新增 `migrations/postgresql/`，调整 `src/conflua/infrastructure/persistence/` 的迁移及查询实现，新增 `orm/expressions.py` 集中表达式。迁移命令和服务装配由 `T04` 接入，事务策略由 `T03` 接入。

## 局部设计与实施

1. 从当前 SQLite head 的 13 张业务表核对 PostgreSQL 基线。为布尔默认值、审计时间、identity、部分唯一索引及复合外键写显式 DDL。覆盖软删重建、同级名称、默认频道、人类成员、发布幂等和投递客户端标识约束。
2. 用 SQLAlchemy inspection 和 Alembic revision 校验专用 schema。空库可迁移，重复执行保持在 head。无 revision 的非空库、未知 revision 和缺少权限输出明确错误。保留 SQLite 现有迁移资源和兼容升级。
3. 为现有 `rowid` 调用点保留确定的插入顺序，覆盖房间、会话、成员、分组和投递。SQLite 继续读 `rowid`，PostgreSQL 读取显式生成的顺序列。消息仍按频道 `seq` 分页。
4. PostgreSQL 用 `TIMESTAMPTZ` 保存 UTC 时间并验证载入时的时区语义。用字面子串搜索保持大小写规则，验证中文、`%`、`_` 和截止值边界。核对 PostgreSQL `TEXT` 的 NUL 字符限制，记录输入契约差异供总计划审查。

## 检查与交付

在隔离 PostgreSQL 上运行空库迁移和重复迁移，核对实际约束及失败诊断，并运行房间、成员、消息、投递仓储的关键往返。SQLite 运行现有数据库和查询作用域回归。交付中附 migration head、实际表与约束检查、仓储契约和命令结果。

## 风险

使用 Alembic 初始化验收库，并检查实际迁移生成的表、索引与约束。

## 交接、接收与交付记录

2026-12-01 17:39:01，`架构` 接收 `PG-T02-20261201-01`。方案修订 `2`，当前频道 worktree 基于 `1dd909c`，无前置交付。执行依据为频道 `seq: 5` 和总计划实施范围，进展及交付写本节。

2026-12-01 17:57:36，提交当前权威工作区的迁移、ORM 类型、方言表达式、模型和仓储改动供审查。PostgreSQL migration head 为 `postgresql_baseline_20261201`。在 PostgreSQL 18.6 专用临时库运行 Alembic 初始化与重复升级，核对 13 张业务表、版本、部分唯一约束、外键、插入顺序、Unicode 字面查询和 UTC 截止值。复用 `test_channel_publication` 的完整 HTTP 发布场景，涵盖房间、成员绑定、发布、队列、频道序号和引用。SQLite 集成 19 项及数据库和 schema 单测 14 项通过，持久化目录和 PostgreSQL 迁移的 Ruff、mypy 检查通过。探针通过标准输入运行，工作区无新增集成测试文件。

运行时 DSN 和服务启动交由 T04。PostgreSQL 原生文本列对 NUL 的限制交由 T04 纳入部署边界。当前临时库保留供 T03、T04 使用。
