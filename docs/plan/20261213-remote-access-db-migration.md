# Plan / 计划：remote-access-db-migration

最后修改时间: 2026-12-13 12:20:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261213-remote-access-db-migration.md`
- 范围：`remote_access.db`（`SqliteRemoteAccessStore`）基于 `PRAGMA user_version` 的自动迁移与降级保护
- 验收编号：`A01`–`A06`

## Technical decisions / 技术设计与决策

1. **版本常量与注册表**
   - 在 `src/conflua/infrastructure/remote_access/store.py` 定义 `REMOTE_ACCESS_SCHEMA_VERSION = 2`。
   - 版本语义：
     - `0`：全新空库，或历史未引入 `PRAGMA user_version` 的旧版数据库。
     - `1`：历史 `instance_id` schema 语义基线（无 `client_device_id`、`remote_trusted_devices`）。
     - `2`：当前 schema（`remote_peer_targets` 与 `remote_device_grants` 使用 `server_device_id`、`remote_device_grants` 含 `access_mode` 与 `client_device_id`、新增 `remote_trusted_devices` 与对应索引）。
   - 定义按目标版本索引的顺序迁移表 `_MIGRATIONS: tuple[tuple[int, Callable[[sqlite3.Connection], None]], ...]`（当前包含 `(2, _migrate_to_v2)`），未来新增 v3/v4 只需追加迁移函数并递增 `REMOTE_ACCESS_SCHEMA_VERSION`。

2. **迁移执行流（单事务 `BEGIN IMMEDIATE` 原子执行）**
   - 读取 `current_version = int(conn.execute("PRAGMA user_version").fetchone()[0])`。
   - **降级保护**：若 `current_version > REMOTE_ACCESS_SCHEMA_VERSION`，抛出 `RuntimeError(f"Unsupported remote_access.db schema version {current_version} (max supported: {REMOTE_ACCESS_SCHEMA_VERSION})")`。
   - **已是最新**：若 `current_version == REMOTE_ACCESS_SCHEMA_VERSION`，直接返回（零 DDL 开销）。
   - **空库快路径**：若 `current_version == 0` 且 `sqlite_master` 中不存在任何 `remote_%` 表，直接调用 `_create_latest_schema(conn)` 并设置 `PRAGMA user_version = 2`。
   - **已有库顺序升级**：按 `_MIGRATIONS` 依次执行 `target_version > current_version` 的迁移函数，记录 info 日志（`Migrating remote_access.db schema from v%d to v%d`），并更新 `PRAGMA user_version = target_version`。

3. **`_migrate_to_v2(conn)` 具体操作（幂等兼容所有历史形态）**
   - 若存在 `remote_peer_targets`：
     - 查 `PRAGMA table_info(remote_peer_targets)`，若含 `instance_id` 且不含 `server_device_id`，执行 `ALTER TABLE remote_peer_targets RENAME COLUMN instance_id TO server_device_id`。
   - 若存在 `remote_device_grants`：
     - 先清理历史索引：`DROP INDEX IF EXISTS ix_remote_device_grants_instance_created`、`DROP INDEX IF EXISTS ix_remote_device_grants_token_hash`。
     - 查 `PRAGMA table_info(remote_device_grants)`：
       - 缺少 `access_mode` → `ALTER TABLE remote_device_grants ADD COLUMN access_mode TEXT NOT NULL DEFAULT 'gate' CHECK(access_mode IN ('gate','lan'))`；
       - 缺少 `client_device_id` → `ALTER TABLE remote_device_grants ADD COLUMN client_device_id TEXT`；
       - 含 `instance_id` 且不含 `server_device_id` → `ALTER TABLE remote_device_grants RENAME COLUMN instance_id TO server_device_id`。
   - 最后统一调用 `_create_latest_schema(conn)`（全部 `CREATE TABLE IF NOT EXISTS` 与 `CREATE [UNIQUE] INDEX IF NOT EXISTS`）补齐缺失的表（如旧库尚无 `remote_peer_targets` 或 `remote_trusted_devices`）以及全部 4 个最新索引。

4. **错误恢复与原子性**
   - 整个迁移运行在 `with self._write() as conn:`（`BEGIN IMMEDIATE` / `COMMIT` / `ROLLBACK`）内，SQLite 对本方案中所有 `CREATE` / `ALTER` / `DROP INDEX` 均支持事务回滚；任意步骤失败将完整回滚并向上抛出异常，避免静默进入损坏状态。
   - 若 `__init__` 中 `_init_schema()` 抛异常，确保先关闭 `self._conn` 再向上抛出，避免文件句柄泄漏（尤其在 Windows 上导致后续无法删除/备份文件）。

## Implementation steps / 实施步骤

1. 修改 `src/conflua/infrastructure/remote_access/store.py`：
   - 引入 `logger`、`REMOTE_ACCESS_SCHEMA_VERSION = 2`、`_create_latest_schema`、`_migrate_to_v2` 与 `_MIGRATIONS` 调度逻辑；
   - 在 `__init__` 中保护 `_init_schema()` 失败时关闭 `self._conn`。
2. 扩展 `tests/unit/infrastructure/remote_access/test_store.py`：
   - 验证全新建库 `PRAGMA user_version == 2` 且重复打开幂等（A01）；
   - 构造最初版旧库（缺 `access_mode`、`client_device_id`、`remote_peer_targets`、`remote_trusted_devices`，列名为 `instance_id`）验证无损升级与读写（A02）；
   - 构造 `v0.163.x` 旧库（`remote_peer_targets` 与 `remote_device_grants` 均用 `instance_id` + 旧索引）验证无损升级、旧索引清理、新索引建立与全量读写（A03）；
   - 构造 `PRAGMA user_version = 99` 的高版本库验证抛出明确异常且不修改文件（A04）；
   - 构造中途失败的迁移步骤验证事务回滚，`user_version` 与表结构保持原状（A05）。
3. 运行全量质量门禁并记录验证文档 `docs/verification/20261213-remote-access-db-migration.md`（A06）。

## Tasks and coordination / 子任务与协调

本变更为单模块小变更，不拆分子任务，按本计划顺序实施与验证。

- 方案修订、权威协调根与主责：当前会话
- 阶段授权：用户已确认按方案 A 更新文档并实施与验证（2026-12-13）

## Checks and review / 检查与审查记录

- 计划检查入口：
  - `.\.venv\Scripts\pytest.exe tests/unit/infrastructure/remote_access/ tests/unit/bootstrap/test_remote_access.py tests/unit/application/remote_access/`
  - `.\.venv\Scripts\pytest.exe tests/thread/test_remote_access_thread.py tests/thread/test_lan_access_thread.py tests/thread/test_peer_proxy_thread.py`
  - `.\.venv\Scripts\mypy.exe src/conflua/infrastructure/remote_access/store.py tests/unit/infrastructure/remote_access/test_store.py`
  - `.\.venv\Scripts\ruff.exe check src/conflua/infrastructure/remote_access/store.py tests/unit/infrastructure/remote_access/test_store.py`
  - `.\.venv\Scripts\ruff.exe format --check src/conflua/infrastructure/remote_access/store.py tests/unit/infrastructure/remote_access/test_store.py`
- 审查结论：用户已确认方案 A 并授权实施，状态更新为 `Accepted`。
