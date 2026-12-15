# 数据库迁移指南

使用 SQL-first Alembic，配置入口为仓库根目录的 `alembic.ini`。

## SQLite 初始化或升级

在仓库根目录运行，默认使用 `dev`，可追加 `profile=<名称>` 覆盖。目标数据库取自对应环境的 `database.url`：

```bash
make migrate
```

PowerShell 等价命令：

```powershell
$env:CONFLUA_PROFILE = 'dev'
uv run --locked python -m conflua.migrate
```

默认数据库为 `sqlite+pysqlite:///./data/conflua.db`（对应工作目录下的 `data/conflua.db`）。服务启动和显式迁移都可将空库，以及处于 `relax_session_runtime_20261129`、`sqlite_channel_tasks_20261202` 或 `sqlite_task_timing_20261203` 的数据库升级到 `sqlite_channel_base_branch_20261215`。升级前备份。不要用 `alembic stamp` 绕过版本检查。

## PostgreSQL 服务端

单个 Conflua 服务进程使用一个专用 PostgreSQL 库的 `public` schema。要求 PostgreSQL 16 及以上版本，已在 PostgreSQL 16.14 和 18.6 验证。桌面版默认使用 SQLite。首次部署使用空库，`public` 的空库检查会忽略扩展所属对象，例如 `pg_stat_statements` 扩展创建的视图。切换配置会连接新的数据集，已有 SQLite 数据的搬迁需要单独安排。服务会在输入校验时拦截消息正文、实体名称、描述及检索词中的 `NUL`（`\x00`）字节并返回 HTTP `422`。数据库写入锁等待超时时返回 HTTP `503`，错误码为 `database_busy`。

1. 创建专用库。迁移账号需要连接数据库、在 `public` 中创建并管理表、约束、索引及序列。运行账号需要连接数据库、使用 `public`、读取 `alembic_version`、读写业务表并使用序列。迁移和运行可以使用不同账号。
2. 通过部署环境的机密配置传入 `CONFLUA_DATABASE__URL`，使用带驱动前缀和数据库名的完整 SQLAlchemy URL（`postgresql+psycopg://user:password@host:5432/dbname`），按部署需要设置 `sslmode`。默认使用 PostgreSQL 直连。经过 PgBouncer 等连接池时，确认池能够接收并应用连接启动参数 `options`，其中包含 `-c search_path=public`。PgBouncer 事务模式下若无法保留这一设置，请使用直连。设置 `CONFLUA_DATA__DIRECTORY` 为服务进程可写的持久目录，默认使用当前工作目录的 `data/`。
3. 从仓库根目录运行 `uv run --locked --extra postgres python -m conflua.migrate`。可重复执行。运行 `uv run --locked --extra postgres python -m conflua.server` 启动。服务在启动后台任务前检查 revision。遇到未知 revision 时，核对目标库、服务版本和备份，再决定升级或恢复。
4. `Dockerfile` 和 `Dockerfile.cn` 的镜像都带驱动和迁移资源。先用相同的网络、环境变量和卷执行镜像命令 `python -m conflua.migrate`，再以默认命令启动服务。将本地数据持久卷挂至 `/app/data` 并允许容器用户 UID `10001` 写入。房间工作区和 Agent CLI、登录凭据及运行时连接仍需在服务进程内可用。

### 配套备份与恢复

1. 停止服务并等后台任务结束，使用 `pg_dump --format=custom` 或 `dbtalk postgres dump` 备份业务库。同时备份 `data.directory`、房间引用的 Git 仓库和外部工作区，记录各自的绝对路径。
2. 将归档恢复到另一专用空库。用同批文件备份恢复图片、worktree 和源仓库，保持原挂载路径及访问权限。使用独立的运行账号时，核对其对恢复后对象的授权。
3. 指向恢复库并启动服务，按序号读取已知消息，读取其引用的图片并核对文件内容。在对应频道核对 worktree 路径和 `git rev-parse HEAD` 后再接入业务流量。

## 已有数据库升级

PostgreSQL 支持从 `postgresql_baseline_20261201`、`postgresql_tasks_20261202` 或 `postgresql_task_timing_20261203` 升级到 `postgresql_channel_base_branch_20261215`。迁移保留已有业务数据。若需回滚，停服并恢复迁移前备份。

两条迁移链均在 `0002_channel_tasks` 创建 `tasks` 与 `task_dependencies`，在 `0003_task_timing` 为 `tasks` 增加可空列 `started_at` 和 `finished_at`（已有任务这两列初始为空），随后在 `0004_channel_base_branch` 为 `channels` 增加可空列 `base_branch`（已有记录与普通频道初始为空）。

对于早于上述基线的 SQLite：

- **新环境或重建**。备份旧文件后指向新的空数据库与数据目录，服务启动或 `make migrate` 会应用当前迁移链。
- **保留历史数据**。停机备份既有数据库、SQLite 的 WAL 等伴随文件及本地数据目录，按当前结构进行离线转换，再切换至新版本。

## 修改结构

1. 在相应后端的 `sqlite/sql/<批次>/` 或 `postgresql/sql/<批次>/` 编写 `.up.sql`，显式定义表、约束和索引。
2. 在该后端的 `versions/` 添加 revision，以 `down_revision` 连接该链的当前 head，并在 `upgrade()` 中通过 `execute_sql_file()` 显式调用 SQL 文件。
3. 同步更新 `src/conflua/infrastructure/persistence/migrations.py` 中的当前版本常量（SQLite 使用 `MIGRATION_HEAD`，PostgreSQL 使用 `POSTGRESQL_MIGRATION_HEAD`），并更新 `persistence/schema/` 的 ORM 映射和 `persistence/repositories/` 的读写实现。

主外键、查询和索引字段使用列或关联表；消息能力引用等附属值数组使用 JSON。不从业务模型自动生成 DDL。实体表先定义自身 `id`（事件表为 `event_id`），随后是外键。

## 离线核对 SQL

从仓库根目录查看默认 SQLite 链及其初始化 SQL：

```bash
uv run --locked alembic history
uv run --locked alembic heads
uv run --locked alembic upgrade head --sql
```
