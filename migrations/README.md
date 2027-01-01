# 数据库迁移指南

Conflua 采用纯 SQL 迁移文件（`migrations/sqlite/sql/**` 与 `migrations/postgresql/sql/**`），由 Rust `conflua-storage` 在编译期通过 `include_str!` 嵌入并执行，运行期与开发期均不再依赖 Python Alembic。

## 启动自动迁移与手工入口

- **启动自动迁移（默认开启）**：`CONFLUA_DATABASE__AUTO_MIGRATE` 默认为 `true`。无论是 SQLite 还是 PostgreSQL，`conflua-server` 或桌面端启动时都会自动将空库或受支持的旧 revision 升级到当前 head，并在迁移完成后复核 revision。PostgreSQL 迁移在事务级写锁 `pg_advisory_xact_lock` 约束下执行，幂等且防并发。
- **关闭自动迁移（运维分离模式）**：若需要将迁移账号与运行账号分离，或在上线前手工管控 schema 变更，可设置环境变量 `CONFLUA_DATABASE__AUTO_MIGRATE=false`。关闭后启动不再执行迁移，仅校验 revision。
- **手工迁移 CLI 入口**：
  - 仓库开发态：`make migrate`（等价于 `cargo run --locked -p conflua-cli -- migrate`，默认 `CONFLUA_PROFILE=debug`，可传 `profile=<名称>`）。
  - 桌面端与安装态：`conflua migrate`（支持 `-o json` / `text`；Windows 桌面版位于安装目录 `conflua-cli.exe migrate`，macOS 位于 `Conflua.app/Contents/Resources/backend/conflua-cli migrate`）。

## 迁移链与版本管理

- **SQLite**：`migrations/sqlite/sql/0001_baseline/` 至 `0008_session_reasoning_effort/`，对应 `crates/conflua-storage/src/migrations.rs` 中的 `SQLITE_MIGRATIONS`。
- **PostgreSQL**：`migrations/postgresql/sql/0001_baseline/` 至 `0008_session_reasoning_effort/`，对应 `crates/conflua-storage/src/migrations.rs` 中的 `POSTGRESQL_MIGRATIONS`。
- 两端保留原有 `alembic_version` 表及历史 revision ID 以 100% 兼容存量数据库原地升级；升级前建议备份。

## PostgreSQL 服务端要点

- 要求 PostgreSQL 16 及以上版本。默认使用 `public` schema；多设备共享同一库时，采用一设备一 Schema 隔离（配置独立 `CONFLUA_DATABASE__POSTGRESQL_SCHEMA` 与唯一 `CONFLUA_DATABASE__TSID_NODE` `0..1023`）。
- 通过 `CONFLUA_DATABASE__URL` 注入连接串，支持标准 `postgresql://` 及历史 `postgresql+psycopg://` 前缀归一化。
- 如需自定义数据目录或图片目录，可设置 `CONFLUA_DATA__DIRECTORY` 与 `CONFLUA_IMAGES__LOCAL__DIRECTORY`（留空回退 `<data.directory>/rooms`）。

## 新增迁移步骤

1. 在 `migrations/sqlite/sql/<批次>/` 与 `migrations/postgresql/sql/<批次>/` 编写 `.up.sql`，显式定义表、约束和索引。
2. 在 `crates/conflua-storage/src/migrations.rs` 的 `SQLITE_MIGRATIONS` 与 `POSTGRESQL_MIGRATIONS` 末尾追加对应 `MigrationStep`（`down_revision` 指向当前 head，并通过 `include_str!` 引入 SQL）。
3. 更新并运行 `cargo test -p conflua-storage --locked`（含全量迁移与增量升级校验）以及 `cargo test -p conflua-cli --test cli_and_mcp_contract --locked`。
