# 数据库迁移指南

使用 SQL-first Alembic，配置入口为仓库根目录的 `alembic.ini`。

## 初始化或升级数据库

在仓库根目录运行，默认使用 `dev`，可追加 `profile=<名称>` 覆盖。目标数据库取自对应环境的 `database.path`：

```bash
make migrate
```

PowerShell 等价命令：

```powershell
$env:CONFLUA_PROFILE = 'dev'
uv run --locked python -m conflua.migrate
```

默认数据库为 `data/conflua.db`。服务启动和显式迁移命令都会执行当前 Alembic 链。`baseline_20261128` 数据库可直接升级，已在 `relax_session_runtime_20261129` 且包含 `sessions.model` 列的数据库无需迁移。不要用 `alembic stamp` 绕过版本检查。

## 当前基线与历史数据

空库依次执行 `0001_baseline`（`baseline_20261128`）和 `0002_relax_session_runtime`（`relax_session_runtime_20261129`）。第二步在现有事务内延迟外键检查，重建 `sessions` 并校验外键完整性。新约束 `length(trim(runtime)) > 0` 保留运行时非空校验，支持的运行时由应用层决定。重建时新增可空 `model TEXT` 列，用于持久化会话当前模型，既有记录的初始值为 `NULL`。

代码中不维护早期历史 revision 的在线升级路径：

- **新环境 / 清空重建**：备份旧文件后指向新的空数据库与图片目录，服务启动或 `make migrate` 会执行完整迁移链。
- **保留历史数据**：停机备份现有 `conflua.db`（确保无伴随 `-wal`/`-shm`/`-journal`）与同级 `rooms/` 图片目录后，按当前基线 DDL 进行离线转换，再切换至新版本。

## 修改结构

1. 在 `sqlite/sql/<批次>/` 编写 `.up.sql`，显式定义表、约束和索引。
2. 在 `sqlite/versions/` 添加 revision，以 `down_revision` 连接当前 head，并在 `upgrade()` 中通过 `execute_sql_file()` 显式调用 SQL 文件。
3. 同步更新 `src/conflua/infrastructure/persistence/migrations.py` 中的 `MIGRATION_HEAD`、`UPGRADEABLE_REVISIONS`（如支持在线升级），以及 `src/conflua/infrastructure/persistence/schema/` 下的 ORM 映射与读写实现。

主外键、查询和索引字段使用列或关联表；消息能力引用等附属值数组使用 JSON。不从业务模型自动生成 DDL。实体表先定义自身 `id`（事件表为 `event_id`），随后是外键。

## 离线核对 SQL

查看迁移链及从空库初始化的 SQL，不连接数据库：

```bash
uv run --locked alembic history
uv run --locked alembic heads
uv run --locked alembic upgrade head --sql
```
