# Intent / 意图：unify-database-dsn

最后修改时间: 2026-12-03 19:52:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 当前配置体系中的 `DatabaseSettings` 并存 `backend`、`path`、`dsn` 三个字段（对应 `CONFLUA_DATABASE__BACKEND`、`CONFLUA_DATABASE__PATH`、`CONFLUA_DATABASE__DSN`），切换数据库需要联动修改多个配置项并维护多套校验逻辑。
- 本轮目标是将数据库配置合并为单一的 `database.url`（环境变量 `CONFLUA_DATABASE__URL`），在默认配置与示例中使用带显式驱动的完整 SQLAlchemy DSN 形式（如 `sqlite+pysqlite:///./data/conflua.db`、`postgresql+psycopg://...`）。
- 原则与约束：
  - **透传用户配置**：用户提供的 `url` 直接交由 SQLAlchemy 及数据库驱动使用，不做无驱动前缀的兼容改写（如不将 `postgresql://` 改写为 `postgresql+psycopg://`），也不在配置层提前校验、过滤或反向断言驱动/参数合法性。
  - **直接移除旧字段**：直接移除 `database.backend` 与 `database.path`，不保留向后兼容或旧字段专用的反向断言校验。
  - **保留既有运行时边界**：桌面端（`app` profile）SQLite 相对路径仍基于 `~/.conflua` 解析；`database.url` 以 `SecretStr` 管理并保持异常与日志脱敏；`data.directory` 继续独立控制房间附件、worktree 与文件锁路径；现有 SQL-first Alembic 双链迁移行为保持不变。

## Scope / 范围

- 纳入范围：
  - `config/conflua.yaml`、`.env.example`、`.env.dev` 更新为 `database.url` / `CONFLUA_DATABASE__URL`（采用完整有驱动 DSN 形式）。
  - `src/conflua/bootstrap/{settings.py,config.py,paths.py,storage.py}` 合并数据库配置模型与环境变量敏感字段处理，简化桌面端相对路径解析与存储/迁移分发逻辑。
  - `src/conflua/infrastructure/persistence/orm/dialect.py` 清理面向 `database.dsn` 的前置驱动/参数限制断言与相关文案，保持直接交由 SQLAlchemy/驱动建连及日志脱敏。
  - `migrations/README.md` 中的配置与迁移命令说明同步更新。
  - `tests/unit/bootstrap/` 及受影响单元测试同步更新，移除针对旧字段和提前驱动拦截的反向用例，覆盖桌面端相对路径与完整 DSN 行为。
- 不纳入范围：
  - 不修改业务表结构、ORM 映射及 `migrations/{sqlite,postgresql}` 迁移脚本。
  - 不修改桌面端打包范围（`packaging/conflua.spec` 不在本轮内置 PostgreSQL 驱动与 PG 迁移资源）。
  - 不改变 `dbtalk` 的 `DBTALK_DSN_*` 约定，不提供 SQLite 至 PostgreSQL 的自动数据迁移工具。

## Acceptance criteria / 验收标准

- A01：`DatabaseSettings` 与配置文件仅保留 `url`（`CONFLUA_DATABASE__URL`），`backend`、`path`、`dsn` 已移除；默认配置与示例均为带驱动的完整 SQLAlchemy DSN。
- A02：用户配置的 `CONFLUA_DATABASE__URL` 原样交给 SQLAlchemy 解析并创建引擎，不做兼容改写或前置驱动断言；`database.url` 作为 `SecretStr` 管理，配置及连接错误文本不泄露原始凭据。
- A03：桌面端 `load_app_settings()` 在 `CONFLUA_DATABASE__URL` 为 SQLite 相对路径时，仍基于 `~/.conflua` 解析为绝对路径 URI；`open_database()` 与 `migrate_database()` 正常完成 SQLite 与 PostgreSQL 的建库、迁移与启动流程。
- A04：`config/conflua.yaml`、`.env.example`、`.env.dev`、`migrations/README.md` 及相关单元测试完成同步更新，且全仓质量门禁（`make check`、`make test`）通过。

## Workload and decomposition / 工作量与拆分

- 变更集中在 `bootstrap` 配置与存储引导、`dialect.py` 连接入口、示例配置、文档与单元测试，边界清晰、无跨端协作或并行修改冲突，适合以单一计划推进，不拆分多子任务。

## Questions and decisions / 未决问题与决定

已确认以下决定：

1. **统一配置键名**：使用 `database.url`（环境变量 `CONFLUA_DATABASE__URL`）。
2. **有驱动 DSN 与校验策略**：默认配置和示例使用完整有驱动的 SQLAlchemy DSN（如 `sqlite+pysqlite:///...`、`postgresql+psycopg://...`）；对用户输入采取透传策略，直接交由 SQLAlchemy 与对应数据库驱动处理，不做兼容改写，也不提前校验或断言驱动与参数。
3. **旧字段处理**：直接移除 `database.backend` 与 `database.path`（以及旧 `database.dsn`），不做向后兼容或反向校验。

## Risks and review / 风险与审查记录

- 风险与注意：
  - 用户既有 `~/.conflua/.env` 中若残留 `CONFLUA_DATABASE__PATH` 等旧配置键，移除后将触发配置校验错误，需在文档与升级说明中明确替换为 `CONFLUA_DATABASE__URL`。
  - 由于不做前置驱动校验，若用户输入 `postgresql://...`（SQLAlchemy 默认尝试 `psycopg2`）或未安装的驱动，将在建连阶段由 SQLAlchemy/驱动直接报错；文档与示例中应明确给出 `postgresql+psycopg://...` 与 `sqlite+pysqlite:///...` 完整写法。
  - Windows 下带盘符与相对路径的 `sqlite+pysqlite:///...` 在 `paths.py` 解析与回写时需小心正反斜杠处理，需由单测覆盖。
- 审查记录：用户已确认配置键名（`CONFLUA_DATABASE__URL`）、透传无前置校验策略与移除旧字段决定，并更新 `.env.dev` 授权开始实施（`Accepted`）。
