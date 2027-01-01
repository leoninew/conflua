# Plan / 计划：gate-sqlite-storage

最后修改时间: 2027-01-01 14:43:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[docs/intent/20270101-gate-sqlite-storage.md](../intent/20270101-gate-sqlite-storage.md)
- 覆盖验收标准：`A01` ~ `A06`

## Technical decisions / 技术设计与决策

### 1. SQLite 连接池与正向迁移
- `crates/conflua-gate/Cargo.toml`：引入 `sqlx.workspace = true`（工作区已有依赖，`Cargo.lock` 零新增外部依赖）。
- 新增 `crates/conflua-gate/migrations/0001_initial.sql`：创建 `gate_schema_migrations` 与 `gate_devices`（主键 `server_device_id`、`secret_hash`、`revoked`、`created_at`、`updated_at`、`revoked_at`、`last_connected_at`、`last_disconnected_at`、`last_app_version`、`last_platform`、`last_arch`、`revision` 及 3 组查询索引）。
- 连接配置：
  - 文件库：写池 `max_connections(1)` + `JournalMode::Wal` + `Synchronous::Normal` + `busy_timeout(5s)` + `create_if_missing(true)`；读池 `max_connections(8)` + `read_only(true)` + `busy_timeout(5s)`；Unix 权限目录 `0o700`、库文件 `0o600`。
  - 内存库（`DeviceStore::new_memory`）：共享 `sqlite::memory:` 单连接池（`min_connections(1)`, `max_connections(1)`）。

### 2. 配置解析与旧 `instances.json` 自动迁移
- `crates/conflua-gate/src/config.rs`：
  - `GateConfig` 新增 `db_file: String`（默认 `./gate.db`），保留 `instances_file: String`（默认空，仅显式提供时生效）。
  - 环境变量：`CONFLUA_GATE_DB_FILE`、`CONFLUA_GATE_INSTANCES_FILE`。
  - 辅助方法 `resolved_storage_paths(&self) -> (PathBuf, Option<PathBuf>)`：
    - 若显式指定 `db_file`：以 `db_file` 为 SQLite 路径，若同时指定 `instances_file` 则作为一次性导入源；
    - 若仅指定 `instances_file`（未显式指定非默认 `db_file`）：`.db`/`.sqlite`/`.sqlite3` 直接作 SQLite 路径；`.json` 派生同目录 `.db` 路径并把该 `.json` 作为一次性导入源；
    - 两者都未显式指定：使用默认 `./gate.db`，不自动导入。
- `DeviceStore::open`（接受单个路径，按扩展名同样兼容 `.db` / `.json`）与 `DeviceStore::open_with_legacy_json(db_path, legacy_json_path)`：
  - 若 `legacy_json_path` 存在且非空，在单次短事务内以 `INSERT OR IGNORE` 幂等导入，不覆盖已存在的 SQLite 记录，并更新内存活跃 ID 集合。

### 3. `DeviceStore` 异步接口与写穿式活跃索引
- 保留 `active_ids: RwLock<HashSet<String>>` 写穿缓存：`has_active_device(&self, id: &str) -> bool` 保持同步 O(1) 内存查询（零 SQL 开销，`/api/*` 代理热路径不受影响）。
- 模块与类型统一为 `crates/conflua-gate/src/devices/`（`DeviceStore` / `DeviceRecord` / `DeviceSummary` / `DevicePage` / `DeviceVerifier`）；CLI 主命令为 `conflua-gate device <add|list|rotate|revoke>`（保留 `instance` 与 `--max-instances` / `--instances-file` 兼容别名）。
- 所有持久化读写方法升级为 `async fn`：
  - `open`、`open_with_legacy_json`、`new_memory`、`reload`、`close`
  - `add`、`rotate`、`revoke`（单行短事务 + `revision = revision + 1` + 更新 `active_ids`）
  - `authenticate_or_register`（读池 PK 查单行 + 常量时间哈希校验；TOFU 路径使用 `BEGIN IMMEDIATE` 检查活跃数并单行 `INSERT` + 更新 `active_ids`）
  - `record_tunnel_connected` / `record_tunnel_disconnected`（写池单行 PK `UPDATE`）
  - `list`、`list_records`、`query_overview`（SQL 聚合与分页下推）
- `DeviceVerifier` trait 的 `authenticate_or_register`、`record_tunnel_connected`、`record_tunnel_disconnected` 改为返回 `Pin<Box<dyn Future<...> + Send>>`（与 `pairing/mod.rs` 的 `CheckAccessFuture` 风格一致，零额外 macro 依赖）。

### 4. 管理总览 SQL 下推与前端分页
- `GET <admin_path>/api/overview` 支持查询参数：`status`（`all`/`online`/`offline`/`unknown`/`revoked`）、`version`、`platform`、`arch`、`q`（设备 ID 模糊搜索，转义 `%`/`_`/`\`）、`limit`（默认 `100`，范围 `1..=500`）、`offset`（默认 `0`）。
- 聚合查询：
  - 总量/活跃/吊销/旧版计数由 SQL 单条 `SELECT COUNT(*), SUM(...) FROM gate_devices` 完成；
  - 版本分桶与平台分桶由 SQL `GROUP BY` 完成，再与内存活跃隧道快照合并在线数；
  - 设备明细采用两段式精准分页：在线段来自内存活跃快照（按需批量 `IN` 补齐 `created_at`/`updated_at` 消灭 N+1），离线/吊销段通过 SQL `WHERE` + `json_each(?)` 排除在线 ID + `COUNT(*)` 越界短路 + `ORDER BY revoked ASC, last_connected_at DESC, server_device_id ASC LIMIT ? OFFSET ?` 下推执行。
- 响应新增 `pagination: { total, limit, offset, hasMore }`；`page.html` 改为服务端查询驱动 + 200ms 搜索防抖 + 上下页翻页控件；`AdminHandler.failed_attempts` 增加全局过期清理与 4,096 IP 桶容量上限。

### 5. 回退策略
- 从 `instances.json` 自动导入时保留原 JSON 文件不删除；如遇异常需回退旧版二进制，原 `instances.json` 仍在磁盘可用。

## Implementation steps / 实施步骤

1. 更新 [crates/conflua-gate/Cargo.toml](../../crates/conflua-gate/Cargo.toml)，新增 [crates/conflua-gate/migrations/0001_initial.sql](../../crates/conflua-gate/migrations/0001_initial.sql) 与 SQLite WAL `DeviceStore` 实现（[crates/conflua-gate/src/devices/mod.rs](../../crates/conflua-gate/src/devices/mod.rs)、[crates/conflua-gate/src/devices/queries.rs](../../crates/conflua-gate/src/devices/queries.rs)）。
2. 更新 [crates/conflua-gate/src/config.rs](../../crates/conflua-gate/src/config.rs)、[crates/conflua-gate/src/registry/mod.rs](../../crates/conflua-gate/src/registry/mod.rs)、[crates/conflua-gate/src/server.rs](../../crates/conflua-gate/src/server.rs)、[crates/conflua-gate/src/main.rs](../../crates/conflua-gate/src/main.rs)、[crates/conflua-gate/src/lib.rs](../../crates/conflua-gate/src/lib.rs)，接入 `--db-file` / `CONFLUA_GATE_DB_FILE` 与异步 `DeviceVerifier`。
3. 更新 [crates/conflua-gate/src/admin/mod.rs](../../crates/conflua-gate/src/admin/mod.rs) 与 [crates/conflua-gate/src/admin/page.html](../../crates/conflua-gate/src/admin/page.html)，接入 SQL 下推分页/筛选接口、限流表容量上限与前端翻页/防抖搜索。
4. 更新 [gate/Dockerfile](../../gate/Dockerfile)、[gate/Dockerfile.cn](../../gate/Dockerfile.cn)、[help/content/multi-device/self-host-gate.md](../../help/content/multi-device/self-host-gate.md)、[help/content/en/multi-device/self-host-gate.md](../../help/content/en/multi-device/self-host-gate.md)，适配并扩充 `crates/conflua-gate` 测试（含 legacy JSON 迁移、WAL 并发写入、1,200+ 设备 SQL 分页筛选与越界短路）。
5. 运行 `make check`、`make test`、`make gate-build` + `otool -L build/gate` 零 OpenSSL 校验、契约测试 `tests/contract/test_remote_access_parity.py` 及真实 Chrome 浏览器分页实测，并完成 [docs/verification/20270101-gate-sqlite-storage.md](../verification/20270101-gate-sqlite-storage.md)。

## Checks and review / 检查与审查记录

- 命名统一审计：`git grep` 确认 `crates/conflua-gate/` 内零旧 `InstanceStore`/`InstanceVerifier`/`InstanceOffline`/`max_registered_instances`/`pair_max_pending_per_instance`/`gate_instances`/`AdminInstanceView`/`*Instances` 业务残留（仅保留显式兼容别名 `instance`、`--instances-file`、`--max-instances`、`maxRegisteredInstances`、`pairMaxPendingPerInstance`、`CONFLUA_GATE_INSTANCES_FILE`、`CONFLUA_GATE_MAX_INSTANCES` 与旧 `instances.json` 自动导入）。
- 全仓质量门禁：`make check`（mypy 14 files、ruff check/format 1002 files、web `vue-tsc`/`eslint`/`prettier`、workspace `cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings`）全部通过。
- 全仓单测：`make test` 与修复后回归全部通过（Python `217 passed`、Web `210` files / `1,434 passed`、Rust 全仓 `511+` 与 `conflua-gate` `51 passed, 0 failed` across 9 suites）。
- 独立 Agy 验收复审：由独立审查会话 `91286230-d6a1-44ea-87f7-00202310e46b` 完整对抗审查并闭环修复全部 4 项 Non-blocking（`BEGIN IMMEDIATE` 事务托管、降级重连元数据统一口径、越界页码自动回退与登出防抖取消、`import_legacy_json` 缓存同步）与 4 项观察优化（`count_all`、非 `.json` 防御、字面量 `unknown` 归一化、测试命名收口），终审结论 **`PASS`**。
- Release 构建与零 OpenSSL 校验：`make gate-build` 生成 `build/gate`（`10M`），`otool -L build/gate` 仅链接 macOS 系统库（零 `libssl`/`libcrypto`）。
- 端到端契约测试：`CONFLUA_GATE_BIN="$PWD/build/gate" CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-server" uv run --locked --no-sync pytest -v tests/contract/test_remote_access_parity.py` 3/3 通过。
- 真实浏览器实测（Chrome DevTools MCP）：125 台设备 SQLite WAL 数据库验证隐藏入口登录、第 1 页 `1–100 / 125`、翻页 `101–125 / 125`、200ms 防抖搜索（`10 / 125`）、版本分桶筛选（`40 / 125`）、桌面与 `390x844` 移动端 `0px` 横向溢出、退出登录及全程 `0` 条 Console 报错/警告。
- 详细验收记录见 [docs/verification/20270101-gate-sqlite-storage.md](../verification/20270101-gate-sqlite-storage.md)。
