# Intent / 意图：pg-multitenant-and-storage-config

最后修改时间: 2026-12-21 11:12:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- Conflua 已支持 PostgreSQL 作为外部数据库，但当前 PG 实现把所有连接、迁移和写锁硬编码在单一 `public` schema 与全局咨询锁上（`dialect.py`、`migrations.py`、`01_schema.up.sql`、`transaction.py`），且 TSID 主键节点固定为 `node=0`、图片存储缺少显式后端配置项。
- 目标：支持**一库多租户（1 设备 = 1 租户，PG Schema-per-Tenant）**，让多台设备安全共用同一个 PostgreSQL database 托管与备份数据，同时补齐配置化 `tsid_node`、租户级 PG 写锁/派发锁护栏，以及显式化的图片存储配置（当前落地 `local`，为将来扩展 S3/MinIO 预留清晰边界）。
- 跨设备协作与查看仍由既有 Remote Access（LAN / 多 Gate Peer Proxy）承担；各设备的本机环境与凭据（`preferences.json`、`ui-order.json`、`device.json`、`remote_access.db`）保持本机隔离。

## Scope / 范围

- **纳入范围**：
  1. **PG Schema-per-Tenant 多租户**：新增 `database.postgresql_schema` 配置（默认 `"public"`，100% 兼容既有单租户部署），校验合法 PG 标识符，解除 `dialect.py`、`migrations.py`、`migrations/postgresql/env.py`、`01_schema.up.sql` 中对 `public` 的硬编码，并在迁移时支持非 `public` schema 初始化。
  2. **租户级 PG 写锁与派发锁护栏**：
     - 将 `pg_advisory_xact_lock` 的写锁 key 改为按 `postgresql_schema` 稳定哈希派生，消除不同设备间的写锁互阻；
     - 在 PG 后端为 `DeliveryRunner` 提供按 `postgresql_schema` 隔离的 PG session 级咨询锁（`pg_try_advisory_lock`），防止两台设备误配同一个 schema 时并发抢单或相互打断 `recover()`。
  3. **可配置 TSID 节点**：新增 `database.tsid_node`（`0..1023`，默认 `0`）并在启动入口加载配置后统一生效，避免多设备跨租户主键碰撞。
  4. **图片存储配置化（当前为 `local`）**：新增 `images` 配置段（`images.backend: local`、`images.local.directory` 可选覆盖默认 `<data.directory>/rooms`），通过统一工厂创建 `ImageStore`，对未实现后端（如未来预留的 `s3`/`minio`）启动期 fail-fast 报错，并保留清晰的扩展边界。
  5. **测试、文档与真实 PG 双 Schema 验证**：补齐单测，更新迁移/TSID/配置文档，并利用本机 `dbtalk`（`profile=dev`）在真实 PG 实例中用临时双 schema 验证端到端隔离与独立迁移后清理现场。
- **明确不纳入**：
  - 不实现跨设备共享同一套表的 Row-Level `tenant_id` 多活协作。
  - 本轮不实现 S3 / MinIO 上传下载与本地缓存后端代码，仅暴露并固化 `images` 配置契约与 `local` 实现工厂。
  - 不改变 SQLite 后端默认行为与现有 `public` schema 默认配置兼容。

## Acceptance criteria / 验收标准

- A01：**PG Schema-per-Tenant 隔离与兼容**：配置 `database.postgresql_schema`（默认 `public`；合法标识符 `^[a-z_][a-z0-9_]{0,62}$`，非法值启动期 fail-fast）后，连接 `search_path`、Alembic `alembic_version` 所在 schema、`check_database_revision` 与所有迁移 SQL 均严格作用于目标 schema；两个不同 schema 在同一 PG 库内可独立迁移、独立读写、互不干扰。
- A02：**可配置 TSID 节点**：配置 `database.tsid_node`（`0..1023`，默认 `0`，越界 fail-fast）后，启动时自动调用 `configure_tsid_node()`，所有已导入 `new_tsid` 的业务模块生成的 13 位 TSID 均编码该节点号；不同设备配置不同 `tsid_node` 生成的主键全局无冲突。
- A03：**图片存储配置化**：`config/conflua.yaml` 与 `Settings` 暴露 `images.backend`（默认 `"local"`）与 `images.local.directory`（默认 `None`，回退 `<data.directory>/rooms`，支持相对/绝对路径解析）；HTTP 依赖与 `DeliveryRunner` 统一通过配置工厂装配 `ImageStore`；配置未支持后端时启动期明确 fail-fast。
- A04：**租户级 PG 锁隔离与防误配护栏**：不同 `postgresql_schema` 派生互不冲突的 64-bit PG 写锁 key（`pg_advisory_xact_lock`）与派发锁 key；PG 后端 `DeliveryRunner` 持有本租户 session 级咨询锁（`pg_try_advisory_lock`），同一 schema 若误起两个后端实例，第二个实例不会抢单也不会触发 `recover()` 打断第一个实例；SQLite 保持原 `SubmitterLock` 文件锁行为。
- A05：**质量门禁与真实 PG 复核**：`make check`、`make test` 全绿；通过 `dbtalk`（`profile=dev`）在真实 PG 实例建立两个临时测试 schema 验证独立迁移、隔离读写与派发锁互斥，验证完成后彻底清理临时 schema。

## Workload and decomposition / 工作量与拆分

- 涉及配置与 TSID 底座、PG Schema/迁移/双锁机制、图片存储配置工厂以及入口装配/文档/真实 PG 复核 4 个清晰模块；按依赖关系拆分为 `T01 → (T02 || T03) → T04` 四个正交子任务，`T02` 与 `T03` 可写文件完全无交集，支持并行推进与独立审查。

## Questions and decisions / 未决问题与决定

- D01（频道 `0SK6ASA2M019W` `seq: 43`–`45`）：采用 PG **Schema-per-Tenant**（方案 A）而非共享表 `tenant_id`；`tsid_node` 收入配置；图片存储先显式化 `local` 配置与工厂边界，预留将来 S3/MinIO 扩展；同步纳入租户级 PG 写锁与派发 session 咨询锁。
- D02（频道 `0SK6ASA2M019W` `seq: 46`）：确认 `dbtalk`（`profile=dev`）可用，纳入 `T04` 真实 PG 双 schema 验收环节（操作隔离临时 schema 并在验证后清理，不触碰生产/现有业务表）。

## Risks and review / 风险与审查记录

- 风险 1：PG 用户权限若不含 `CREATE SCHEMA`，启动自动创建非 `public` schema 会失败——需在失败时给出清晰可执行错误提示（提示提前建 schema 或授权），且不泄露 DSN 凭据。
- 风险 2：PG session 咨询锁依赖独立持久连接，需处理连接断线重连与 `DeliveryRunner.close()` 释放，避免连接泄漏。
- 风险 3：将来接 S3/MinIO 时，本地 Agent 投递仍依赖 `ImageMessageText` 本地可读文件路径，需在文档与端口注释中明确未来缓存层边界。
- 授权来源：频道 `0SK6ASA2M019W` `seq: 45`（采纳各项建议并按 SpecFlow 拆任务、迁移至新频道 `1221`）、`seq: 46`（确认 `dbtalk` `profile=dev` 可用）。
