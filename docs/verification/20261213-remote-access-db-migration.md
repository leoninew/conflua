# Verification / 验证：remote-access-db-migration

最后修改时间: 2026-12-13 12:22:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对齐意图文档 `docs/intent/20261213-remote-access-db-migration.md` 与计划文档 `docs/plan/20261213-remote-access-db-migration.md`（均已标为 `Accepted`），按方案 A 完成实现与单测覆盖，无范围偏差。
- 实际变更文件：
  - `src/conflua/infrastructure/remote_access/store.py`：新增 `REMOTE_ACCESS_SCHEMA_VERSION = 2`、`_create_latest_schema`、`_migrate_to_v2`、`_MIGRATIONS` 顺序迁移调度、`PRAGMA user_version` 校验与高版本防降级保护，并在 `__init__` 失败路径确保关闭连接句柄。
  - `tests/unit/infrastructure/remote_access/test_store.py`：新增 5 条迁移、降级保护与回滚单测。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_fresh_db_initializes_latest_schema_version_and_reopens_idempotently` 验证全新空库建齐 3 表 4 索引且 `PRAGMA user_version == 2`，重复打开幂等。 |
| A02 | 通过 | `test_migrates_earliest_legacy_db_missing_access_mode_and_tables` 验证最早无版本号旧库（缺 `access_mode`/`client_device_id`/`remote_peer_targets`/`remote_trusted_devices`，使用 `instance_id`）自动升级至 v2 且保留历史 grant。 |
| A03 | 通过 | `test_migrates_v0163_legacy_instance_id_schema_and_indexes_losslessly` 验证 `v0.163.x` 旧库无损重命名 `instance_id -> server_device_id`，清理旧索引并重建新索引，历史 peer 与 grant 读写、验证、新增均正常。 |
| A04 | 通过 | `test_rejects_future_schema_version_and_closes_connection` 验证 `PRAGMA user_version = 99` 时抛出 `RuntimeError`、不修改文件且正确释放连接句柄（Windows 下可直接删除）。 |
| A05 | 通过 | `test_migration_failure_rolls_back_atomically` 模拟迁移中途失败，确认事务完整回滚（`user_version` 仍为 0、列名未部分修改）；`caplog` 验证迁移日志正常输出。 |
| A06 | 通过 | 见下方检查结果，`pytest`、`mypy`、`ruff check`、`ruff format --check` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `.\.venv\Scripts\pytest.exe tests/unit/infrastructure/remote_access/ tests/unit/bootstrap/test_remote_access.py tests/unit/application/remote_access/ tests/thread/test_remote_access_thread.py tests/thread/test_lan_access_thread.py tests/thread/test_peer_proxy_thread.py` | 126 passed in 6.81s |
| `.\.venv\Scripts\mypy.exe src/conflua/infrastructure/remote_access/store.py tests/unit/infrastructure/remote_access/test_store.py` | Success: no issues found in 2 source files |
| `.\.venv\Scripts\ruff.exe check src/conflua/infrastructure/remote_access/store.py tests/unit/infrastructure/remote_access/test_store.py` | All checks passed! |
| `.\.venv\Scripts\ruff.exe format --check src/conflua/infrastructure/remote_access/store.py tests/unit/infrastructure/remote_access/test_store.py` | 2 files already formatted |

## Risks and conclusion / 风险与结论

- 结论：本轮所有验收标准（`A01`–`A06`）均已满足，老版本 `remote_access.db` 可安全无损升级至 v2，未来新增表结构变更只需在 `_MIGRATIONS` 追加版本函数并递增 `REMOTE_ACCESS_SCHEMA_VERSION`。
- 剩余风险：旧库升级仅保证 schema 与本地数据兼容；跨协议大版本（如旧 `?instance=` 与新 `?device=`）的远端授权若服务端已变更仍可能需重新配对，属于预期协议行为。
- 建议提交信息：`fix(remote): add versioned SQLite schema migration for remote_access.db`
