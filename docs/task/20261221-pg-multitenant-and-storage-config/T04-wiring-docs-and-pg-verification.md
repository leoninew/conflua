# Task / 子任务 T04：wiring-docs-and-pg-verification

最后修改时间: 2026-12-21 11:32:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261221-pg-multitenant-and-storage-config.md`、`docs/plan/20261221-pg-multitenant-and-storage-config.md`（`T04`、`rev-1`）
- 交付与验收：完成应用入口总装配、配置与多租户文档更新、全量质量门禁，以及基于 `dbtalk`（`profile=dev`）的真实 PostgreSQL 双 schema 端到端验收，对应 A01–A05。
- 工作范围与直接依赖：
  - 直接前置任务：`T02`、`T03`（均已审查接受）。
  - 可写文件：`src/conflua/infrastructure/dispatch/dependencies.py`、`src/conflua/bootstrap/paths.py`、`src/conflua/bootstrap/http.py`、`.env.example`、`migrations/README.md`、`docs/guide/tsid-primary-keys.md`、`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`、`tests/unit/bootstrap/test_server.py`、`tests/unit/interfaces/test_migrate_cli.py`、`docs/verification/20261221-pg-multitenant-and-storage-config.md`。
- 技术方案与检查：
  1. 在 `bootstrap/http.py`（`create_app`）与 CLI/桌面启动配置处调用 `configure_tsid_node(configured.database.tsid_node)`，确保 `create_delivery_runner` 同时接收 `image_config=app_config.images` 与 PG 租户锁能力，并对自定义 `images.local.directory` 做启动期目录可写检查。
  2. 更新 `migrations/README.md`、`docs/guide/tsid-primary-keys.md` 与 `help/content/`，说明 `CONFLUA_DATABASE__POSTGRESQL_SCHEMA`、`CONFLUA_DATABASE__TSID_NODE` 与 `CONFLUA_IMAGES__BACKEND` / `CONFLUA_IMAGES__LOCAL__DIRECTORY` 配置方法及多设备一库多租户用法。
  3. 真实 PG 双 schema 验收（利用用户确认可用的 `dbtalk` `profile=dev`）：
     - 在 dev PG 中使用两个隔离临时测试 schema（如 `conflua_mt_verify_a` / `conflua_mt_verify_b`，绝不触碰现有业务 schema），分别执行 `migrate_database` 与 `open_database`；
     - 验证两个 schema 独立生成全套表与 `alembic_version`、写入各自房间/消息互不可见、不同 `tsid_node` 生成不同节点 TSID、同 schema 双 `PostgresDispatchLock` 互斥而不同 schema 可并发获取；
     - 验收完成后 `DROP SCHEMA IF EXISTS conflua_mt_verify_a, conflua_mt_verify_b CASCADE` 并复查确认无残留（严禁在日志或文档中输出真实 DSN/密码）。
  4. 检查入口：`make check`、`make test`、以及将全部实测证据回填至 `docs/verification/20261221-pg-multitenant-and-storage-config.md`。

## Handoff and reception / 交接与接收

- 分配与授权：已获频道 `1221`（`seq: 2`）授权，`T01`、`T02`、`T03` 均已审查接受；分配编号 `T04-A1`，主责 `产品`（`0SKGBWX1803A4`）→ 执行者 `后端开发`（`0SKGD4DGW03SJ`）负责入口总装配、文档与单测，主责随后执行全量门禁与 `dbtalk`（`profile=dev`）真实 PG 双 Schema 验收并填写验证文档。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`、`develop@0b5d40b` + 已接受的 `T01`/`T02`/`T03` 变更。
- 回报位置与渠道：写入本文件“进展与交付”节，并在 Conflua 频道 `1221` 定向回报主责 `产品`（`0SKGBWX1803A4`）。
- 接收记录：已于 2026-12-21 11:28 派发给 `后端开发`（`0SKGD4DGW03SJ`）。

## Progress and submission / 进展与交付

- 进展与阻塞：`T04-A1` 全部实现、全量 `make check` / `make test` 及 PostgreSQL 18.6 双 Schema 端到端实测验收均已完成，无阻塞；主责已审查接受并将 `T4` 置为 `done`。
- 交付：
  - `src/conflua/infrastructure/dispatch/dependencies.py`：`create_delivery_runner` 新增可选 `image_config: ImageStorageConfig | None = None`，透传给 `create_image_store(rooms_directory, config=image_config, max_bytes=image_max_bytes)`。
  - `src/conflua/bootstrap/paths.py`：抽出 `ensure_writable_directory(path, *, label="Local data directory") -> None`，`LocalStoragePaths.prepare()` 复用该函数并保持原有错误文案 100% 兼容。
  - `src/conflua/bootstrap/http.py`：`create_app` 在获取 `configured` 后立即调用 `configure_tsid_node(configured.database.tsid_node)`；`_configure_app` 在 `paths.prepare()` 后解析 `resolve_local_image_directory(paths.rooms, app_config.images)`，非默认 `paths.rooms` 时调用 `ensure_writable_directory(..., label="Local image directory")`；调用 `create_delivery_runner` 时透传 `image_config=app_config.images`。
  - `.env.example`：补充 `CONFLUA_DATABASE__POSTGRESQL_SCHEMA=public`、`CONFLUA_DATABASE__TSID_NODE=0`、`CONFLUA_IMAGES__BACKEND=local`、`CONFLUA_IMAGES__LOCAL__DIRECTORY=./data/rooms` 注释示例。
  - `migrations/README.md`、`docs/guide/tsid-primary-keys.md`、`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`：同步 PG Schema-per-Tenant 隔离、自动建 schema 与账号分离提示、PgBouncer `-c search_path=<schema>`、写锁与派发咨询锁、`database.tsid_node`（`0..1023`）配置生效及本地图片存储目录说明（无真实 DSN/凭据）。
  - `tests/unit/bootstrap/test_server.py`：验证 `build_app` 配置 `tsid_node` 生效（`finally` 恢复 `0`）、HTTP 依赖与 `DeliveryRunner` 均使用自定义图片目录、自定义图片目录不可写时 fail-fast。
  - `tests/unit/interfaces/test_migrate_cli.py`：验证非法 `CONFLUA_DATABASE__POSTGRESQL_SCHEMA` 返回退出码 `2`（`migration_config_invalid`），合法自定义 schema 正确透传至 `migrate_database` 且不改变 CLI 输出结构。
- 版本和证据：基线 `develop@0b5d40b` + 已接受 `T01`/`T02`/`T03` 变更，未改动 `conflua migrate` CLI 输出结构，未执行 `git commit`。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests migrations` → 通过（`Success: no issues found in 516 source files`）
  - `make check` → 全绿（后端 `mypy`/`ruff` 与前端 `vue-tsc`/`eslint`/`prettier` 全过）
  - `make test` → 全绿（后端 `1563 passed in 60.40s`，前端 `178 files / 1155 tests passed`）
  - 真实 PostgreSQL 18.6 双 Schema 验收（`profile=dev` + `dbtalk`）→ 7/7 项全部通过并确认临时 schema 已彻底清理无残留（详见 `docs/verification/20261221-pg-multitenant-and-storage-config.md`）
- 风险与未完成项：无（工作区变更未提交，待用户确认是否提交及是否清理临时开发成员）。
