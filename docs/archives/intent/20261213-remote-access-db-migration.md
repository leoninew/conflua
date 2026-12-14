# Intent / 意图：remote-access-db-migration

最后修改时间: 2026-12-13 12:20:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **问题背景**：远程连接本地 SQLite 库（`remote_access.db`，由 `src/conflua/infrastructure/remote_access/store.py` 管理）目前仅靠 `_init_schema()` 中的静态 `CREATE TABLE IF NOT EXISTS` / `CREATE INDEX IF NOT EXISTS` 初始化，没有版本标记与自动迁移机制。`v0.170.0`（commit `3dbcb17`）将 `remote_peer_targets`、`remote_device_grants` 的 `instance_id` 重命名为 `server_device_id`，新增 `client_device_id` 列与 `remote_trusted_devices` 表并移除了旧 `access_mode` 补丁，导致携带旧版 `remote_access.db` 的用户升级启动时直接抛出 `sqlite3.OperationalError: no such column: server_device_id`。
- **预期目标**：
  1. 为 `remote_access.db` 建立基于 SQLite 原生 `PRAGMA user_version` 的版本化自动迁移框架，零新增外部依赖、在事务内原子执行。
  2. 支持从任意历史无版本号旧库（最初版缺 `access_mode`、`instance_id` 旧列名版、缺 `client_device_id` / `remote_trusted_devices` 版）无损平滑升级到当前 schema（`SCHEMA_VERSION = 2`），保留已有设备与授权记录且不崩溃。
  3. 对高版本数据库（`user_version > SCHEMA_VERSION`）提供显式防降级保护，避免低版本程序静默破坏高版本结构。
  4. 为后续远程库表结构变更建立清晰的递增版本迁移约定与单测基线。

## Scope / 范围

- **包含范围**：
  - `src/conflua/infrastructure/remote_access/store.py`：引入 `SCHEMA_VERSION`、`PRAGMA user_version` 检查、空库初始化、历史无版本号库无损升级、顺序迁移调度与降级保护。
  - `tests/unit/infrastructure/remote_access/test_store.py`：补齐全新建库、各历史 schema 升级、幂等重复打开、以及高于当前版本的降级保护单测。
- **不包含范围**：
  - 不改动主业务数据库（`conflua.db` / PostgreSQL）的 Alembic 迁移体系。
  - 不改动 `preferences.json` / `device.json` 的存储契约与设备身份生成策略（旧版 `preferences.json` 未知字段兼容性已单独处理）。
  - 不引入 Alembic 或 SQLAlchemy 依赖到 `remote_access.db`。

## Acceptance criteria / 验收标准

- A01：全新空库初始化后创建全部 3 张表与 4 个索引，且 `PRAGMA user_version == 2`；重复打开幂等无副作用。
- A02：最早历史库（`user_version == 0`、`remote_device_grants` 使用 `instance_id` 且缺少 `access_mode` 与 `client_device_id`、无 `remote_peer_targets` 与 `remote_trusted_devices`）打开后自动升级至 `user_version == 2`，历史 grant 记录完整保留且默认 `access_mode='gate'`、`client_device_id=None`。
- A03：`v0.163.x` 历史库（`user_version == 0`、`remote_peer_targets` 与 `remote_device_grants` 均使用 `instance_id`、旧索引 `ix_remote_device_grants_instance_created` 与绑定 `instance_id` 的 `ix_remote_device_grants_token_hash` 存在、无 `client_device_id` 与 `remote_trusted_devices`）打开后自动升级至 `user_version == 2`：旧列无损重命名为 `server_device_id`，旧索引被清理并重建为新索引，已有 peer 与 grant 数据读写、验证、增删改均正常。
- A04：当数据库 `PRAGMA user_version > SCHEMA_VERSION` 时，打开库显式抛出清晰异常并拒绝降级写入。
- A05：迁移全程在单个 `BEGIN IMMEDIATE` 事务中执行，失败时自动回滚不留下半迁移状态；触发跨版本迁移时记录清晰的 info 日志。
- A06：Python 单测（`pytest`）、类型检查（`mypy`）与代码规范（`ruff check` / `ruff format --check`）全部通过。

## Workload and decomposition / 工作量与拆分

- 本变更聚焦于 `remote_access.db` 存储层单一模块（1 个实现文件 + 1 个单测文件），无跨端协议或并行修改冲突，采用单一计划（Intent + Plan + Verification），不拆分子任务。

## Questions and decisions / 未决问题与决定

- **迁移机制选择**：用户已确认采用**方案 A**（SQLite 原生 `PRAGMA user_version` 内置顺序迁移），不引入独立 Alembic 目录。
- **旧库数据策略**：默认采用无损列重命名 + 补列保留已有设备与授权记录（保证升级零崩溃且已保存的远端设备清单不丢失）。

## Risks and review / 风险与审查记录

- **风险**：SQLite `RENAME COLUMN` 在存在引用该列的旧索引时，旧索引定义虽可能自动跟随改名但旧索引名（如 `ix_remote_device_grants_instance_created`）仍会残留；需在重命名列前显式 `DROP INDEX IF EXISTS` 清理旧索引，再按最新定义重建。
- **审查记录**：用户已确认采用方案 A 并授权实施（2026-12-13），状态更新为 `Accepted`。
