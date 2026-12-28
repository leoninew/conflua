# 数据库迁移指南

使用 SQL-first Alembic，配置入口为仓库根目录的 `alembic.ini`。

## 启动自动迁移与手工入口

- **启动自动迁移（默认开启）**：`config/conflua.yaml` 中 `database.auto_migrate` 默认为 `true`。无论是 SQLite 还是 PostgreSQL，服务或桌面端启动时都会自动将空库或受支持的旧 revision 升级到当前 head，并在迁移完成后复核 revision。PostgreSQL 自动迁移在事务级写锁 `pg_advisory_xact_lock` 与 `database.postgresql_lock_timeout_seconds` 约束下执行，幂等且防并发。
- **关闭自动迁移（运维分离模式）**：若需要将迁移账号与运行账号分离，或在上线前手工管控 schema 变更，可设置环境变量 `CONFLUA_DATABASE__AUTO_MIGRATE=false`（或配置 `database.auto_migrate: false`）。关闭后，服务和桌面端启动不再执行迁移，仅校验 revision；遇到空库、缺库或低版本库时会拒绝启动且不修改库结构。
- **手工迁移 CLI 入口**：
  - `conflua migrate`（支持 `-o json` / `text`，仅输出后端与状态，不泄露凭据）：同时兼容桌面端打包制品与开发态。Windows 桌面版可使用安装目录中的 `conflua-cli.exe migrate`（macOS 使用 `Conflua.app/Contents/Resources/backend/conflua-cli migrate`），冻结态自动读取 `~/.conflua/.env` 与打包内 `resources/config/conflua.yaml`；开发态可设置 `CONFLUA_PROFILE` 选择对应 `.env.<profile>`。
  - `python -m conflua.migrate`（仓库内可用 `make migrate`）：源码与容器镜像入口，沿用当前工作目录的 `config/conflua.yaml` 与 `.env.<profile>`。

## SQLite 初始化或升级

在仓库根目录运行，默认使用 `debug`，可追加 `profile=<名称>` 覆盖。目标数据库取自对应环境的 `database.url`：

```bash
make migrate
```

PowerShell 等价命令：

```powershell
$env:CONFLUA_PROFILE = 'debug'
uv run --locked python -m conflua.migrate
# 或使用 CLI 入口：
conflua migrate
```

默认数据库为 `sqlite+pysqlite:///./data/conflua.db`（对应工作目录下的 `data/conflua.db`）。开启 `database.auto_migrate` 时的启动流程和显式迁移都可将空库，以及处于 `relax_session_runtime_20261129`、`sqlite_channel_tasks_20261202`、`sqlite_task_timing_20261203` 或 `sqlite_channel_base_branch_20261215` 的数据库升级到 `sqlite_dispatch_leases_20261228`。升级前备份。不要用 `alembic stamp` 绕过版本检查。

## PostgreSQL 服务端

要求 PostgreSQL 16 及以上版本，已在 PostgreSQL 16.14 和 18.6 验证。默认使用 `public` schema；多设备共享同一个 PostgreSQL 库时，采用**一设备一 Schema**（schema-per-tenant）隔离模式：每台设备配置独立 `CONFLUA_DATABASE__POSTGRESQL_SCHEMA`（仅允许小写字母、数字和下划线，匹配 `^[a-z_][a-z0-9_]{0,62}$` 且不能以 `pg_` 开头）以及互不重复的 `CONFLUA_DATABASE__TSID_NODE`（`0..1023`），即可安全复用同一数据库实例。桌面版默认使用 SQLite，也可通过 `~/.conflua/.env` 配置 PostgreSQL DSN。空库检查会忽略扩展所属对象，例如 `pg_stat_statements` 扩展创建的视图。切换配置会连接新的数据集，已有 SQLite 数据的搬迁需要单独安排。服务会在输入校验时拦截消息正文、实体名称、描述及检索词中的 `NUL`（`\x00`）字节并返回 HTTP `422`。数据库写入锁等待超时时返回 HTTP `503`，错误码为 `database_busy`。

1. 创建专用库。默认 `database.auto_migrate=true` 且目标不是 `public` 时，迁移事务会按需执行 `CREATE SCHEMA IF NOT EXISTS "<schema>"`；若运行与迁移账号分离，请提前由迁移账号或 DBA 建好目标 schema 并授权（运行环境设置 `CONFLUA_DATABASE__AUTO_MIGRATE=false`）。迁移账号需要连接数据库、在目标 schema 中创建并管理表、约束、索引及序列（需要自动建 schema 时还需具备库的 `CREATE` 权限）。运行账号需要连接数据库、使用目标 schema、读取 `alembic_version`、读写业务表并使用序列。
2. 通过部署环境的机密配置传入 `CONFLUA_DATABASE__URL`，使用带驱动前缀和数据库名的完整 SQLAlchemy URL（`postgresql+psycopg://user:password@host:5432/dbname`），按部署需要设置 `sslmode`。同时按需设置 `CONFLUA_DATABASE__POSTGRESQL_SCHEMA`（默认 `public`）和 `CONFLUA_DATABASE__TSID_NODE`（默认 `0`）。默认使用 PostgreSQL 直连。经过 PgBouncer 等连接池时，确认池能够接收并应用连接启动参数 `options`，其中包含 `-c search_path=<schema>` 以及（当 URL `options` 未显式指定时）`-c idle_in_transaction_session_timeout=<N>s`。PgBouncer 事务模式下若无法保留这一设置，请使用直连。设置 `CONFLUA_DATA__DIRECTORY` 为服务进程可写的持久目录，默认使用当前工作目录的 `data/`；如需单独指定本地图片目录，可设置 `CONFLUA_IMAGES__BACKEND=local` 与 `CONFLUA_IMAGES__LOCAL__DIRECTORY`（留空回退 `<data.directory>/rooms`）。
   - **连接保活与运行时超时**：引擎默认在客户端 libpq 注入轻量 TCP Keepalive 参数（`keepalives=1`、`keepalives_idle=30`、`keepalives_interval=10`、`keepalives_count=3`、`tcp_user_timeout=30000`；`tcp_user_timeout` 在 Linux 生效，macOS/Windows 由 libpq 安全忽略），不再向连接 `options` 注入服务端 `-c tcp_keepalives_*` GUC，以便更好兼容 PgBouncer/托管 PostgreSQL。如需调整，可在 `database.url` query 参数中逐项覆盖，或传入 `keepalives=0` 跳过客户端 `keepalives_*` 默认注入。运行时读写事务通过 `SET LOCAL statement_timeout` 应用 `database.postgresql_statement_timeout_seconds`（默认 `60`，校验范围 `1..600`），写事务同时设置 `SET LOCAL lock_timeout`（`database.postgresql_lock_timeout_seconds`，默认 `30`，行锁等待超时返回 `55P03` / HTTP `503 database_busy`），不影响 `migrations/postgresql/env.py` 中的 DDL 迁移；连接级空闲事务超时由 `database.postgresql_idle_in_transaction_timeout_seconds`（默认 `60`，校验范围 `5..600`）控制，且不会覆盖 URL `options` 中已显式声明的 `idle_in_transaction_session_timeout`。默认 `config/conflua.yaml` 的 `database:` 块仅暴露 `url`、`auto_migrate`、`postgresql_schema`、`tsid_node` 四项，其余超时字段仍保留内置默认值并兼容存量环境变量覆盖。
3. **频道级行锁与短事务派发租约**：PostgreSQL 运行期写事务不再获取全 Schema `pg_advisory_xact_lock`（该咨询锁仅保留给 `migrations/postgresql/env.py` DDL 迁移按 `schema` 互斥），改为按统一锁序（工作区路径 → `rooms` 行 → 升序 `channels` 行 → 子表行）使用 `FOR NO KEY UPDATE` 行锁实现多频道并发写入。后台 `DeliveryRunner` 通过 `dispatch_leases` 表执行短事务租约获租、续租与退租（无长连接、断网休眠后随 TTL 过期自动自愈），防止两台实例误配同一 schema 时并发派发或误触发恢复，同时允许不同 schema 并发运行。
4. 默认情况下（`database.auto_migrate=true`），直接运行 `uv run --locked --extra postgres python -m conflua.server` 或启动桌面端即会自动升级并复核 revision。若关闭自动迁移，先使用迁移账号运行 `uv run --locked --extra postgres python -m conflua.migrate`（或 `conflua migrate`，可重复执行），再启动服务。遇到未知 revision 时，核对目标库、服务版本和备份，再决定升级或恢复。
5. `Dockerfile` 和 `Dockerfile.cn` 的镜像都带驱动和迁移资源。账号分离或需独立发布步骤时，可先设置 `CONFLUA_DATABASE__AUTO_MIGRATE=false` 并用相同的网络、环境变量和卷执行镜像命令 `python -m conflua.migrate`，再以默认命令启动服务。将本地数据持久卷挂至 `/app/data` 并允许容器用户 UID `10001` 写入。房间工作区和 Agent CLI、登录凭据及运行时连接仍需在服务进程内可用。

### 配套备份与恢复

1. 停止服务并等后台任务结束，使用 `pg_dump --format=custom` 或 `dbtalk postgres dump` 备份业务库。同时备份 `data.directory`、房间引用的 Git 仓库和外部工作区，记录各自的绝对路径。
2. 将归档恢复到另一专用空库。用同批文件备份恢复图片、worktree 和源仓库，保持原挂载路径及访问权限。使用独立的运行账号时，核对其对恢复后对象的授权。
3. 指向恢复库并启动服务，按序号读取已知消息，读取其引用的图片并核对文件内容。在对应频道核对 worktree 路径和 `git rev-parse HEAD` 后再接入业务流量。

## 已有数据库升级

PostgreSQL 支持从 `postgresql_baseline_20261201`、`postgresql_tasks_20261202`、`postgresql_task_timing_20261203` 或 `postgresql_channel_base_branch_20261215` 升级到 `postgresql_dispatch_leases_20261228`。迁移保留已有业务数据。若需回滚，停服并恢复迁移前备份。

两条迁移链均在 `0002_channel_tasks` 创建 `tasks` 与 `task_dependencies`，在 `0003_task_timing` 为 `tasks` 增加可空列 `started_at` 和 `finished_at`（已有任务这两列初始为空），在 `0004_channel_base_branch` 为 `channels` 增加可空列 `base_branch`（已有记录与普通频道初始为空），随后在 `0005_dispatch_leases` 创建 `dispatch_leases` 短事务派发租约表。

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
