# Verification / 验证：gate-sqlite-storage

最后修改时间: 2027-01-01 14:43:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [docs/intent/20270101-gate-sqlite-storage.md](../intent/20270101-gate-sqlite-storage.md) 与 [docs/plan/20270101-gate-sqlite-storage.md](../plan/20270101-gate-sqlite-storage.md) 核验工作区真实改动，变更全部收敛在 `crates/conflua-gate`、`Cargo.lock`、`gate/Dockerfile*`、`help/content/*self-host-gate.md` 及本 Flow 文档：
  - **独立 SQLite WAL 引擎**：[crates/conflua-gate/Cargo.toml](../../crates/conflua-gate/Cargo.toml) 复用工作区既有 `sqlx`（`Cargo.lock` 仅增加 1 行包内依赖引用，零新增外部 crate），新增正向迁移 [crates/conflua-gate/migrations/0001_initial.sql](../../crates/conflua-gate/migrations/0001_initial.sql)（`gate_schema_migrations` + `gate_devices` + 3 组索引）与读写分离存储 [crates/conflua-gate/src/devices/mod.rs](../../crates/conflua-gate/src/devices/mod.rs)、[crates/conflua-gate/src/devices/queries.rs](../../crates/conflua-gate/src/devices/queries.rs)。
  - **术语彻底统一为 Device / 设备**：删除旧 `crates/conflua-gate/src/instances.rs`，全仓 Gate 模块、结构体、错误枚举、CLI（主命令 `conflua-gate device`，配置 `--db-file`/`--max-devices`）、管理接口（`devices` / `*Devices`）与前端文案统一为 Device / 设备，并按计划保留 `instance`、`--instances-file`、`--max-instances`、`maxRegisteredInstances`、`pairMaxPendingPerInstance`、`CONFLUA_GATE_INSTANCES_FILE`、`CONFLUA_GATE_MAX_INSTANCES` 与旧 `instances.json` 自动导入兼容。
  - **SQL 查询下推与前端分页**：[crates/conflua-gate/src/admin/mod.rs](../../crates/conflua-gate/src/admin/mod.rs) 将聚合、搜索（转义 `LIKE ... ESCAPE '\'`）、筛选、在线集合单参数 `json_each(?)` 排除、越界 `COUNT(*)` 短路与 `LIMIT/OFFSET` 分页全部下推 SQLite，并增加 `failed_attempts` 全局过期清理与 4,096 IP 桶上限；[crates/conflua-gate/src/admin/page.html](../../crates/conflua-gate/src/admin/page.html) 接入服务端分页栏与 200ms 防抖搜索。
  - **部署与文档同步**：更新 [gate/Dockerfile](../../gate/Dockerfile)、[gate/Dockerfile.cn](../../gate/Dockerfile.cn)、[help/content/multi-device/self-host-gate.md](../../help/content/multi-device/self-host-gate.md) 与 [help/content/en/multi-device/self-host-gate.md](../../help/content/en/multi-device/self-host-gate.md)。
- 实施无偏差，未修改隧道协议、配对协议或 `/api/*` 代理契约。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `DeviceStore` 文件库使用写池 `max_connections(1)`（WAL + `Synchronous::Normal` + `busy_timeout(5s)`）+ 读池 `max_connections(8)`（`read_only(true)`），内存测试库共享单连接池；迁移建表 `gate_schema_migrations` + `gate_devices`；`Cargo.lock` 零新增外部 crate；`otool -L build/gate` 仅链接 macOS 系统库（零 `libssl`/`libcrypto`）。 |
| A02 | 通过 | `add`/`rotate`/`revoke` 及 TOFU `authenticate_or_register` 均通过短事务落库并递增 `revision`；`cli_instance_add_list_rotate_revoke` 与 `cli_device_add_list_rotate_revoke_with_db_file` 验证磁盘 SQLite 文件永不落明文密钥；`has_active_device` 保持内存写穿 `RwLock<HashSet<String>>` O(1) 强一致。 |
| A03 | 通过 | `config_and_devices` 6 项单测与 `admin_overview` 验证旧版 Go/Rust `instances.json` 自动幂等导入且不覆盖已有 SQLite 记录、`--db-file` 与 `--instances-file` 均可解析；`tests/contract/test_remote_access_parity.py` 使用真实 `build/gate`（传 `--instances-file`）与真实 `conflua-server` 3/3 全通过。 |
| A04 | 通过 | `record_tunnel_connected`/`record_tunnel_disconnected` 仅做单行 PK `UPDATE`；`stress_and_stability`（4 项压测）与 `admin_overview_sql_pagination_filters_and_1200_devices_scale`（1,250 台设备写入 + 并发连接）零 `SQLITE_BUSY` 失败。 |
| A05 | 通过 | `admin_overview_sql_pagination_filters_and_1200_devices_scale` 验证 1,250 台设备下全局 `GROUP BY` 聚合、`status`/`version`/`platform`/`arch`/`q` 组合筛选、在线段批量补齐无 N+1、越界 `offset=9999` 短路返回精确总数与空页；Chrome DevTools MCP 125 台设备实测第 1 页 `1–100 / 125`、翻页 `101–125 / 125`、防抖搜索 `10 / 125`、版本筛选 `40 / 125`、桌面与 `390x844` 移动端 `0px` 溢出、全程 `0` 条 Console 报错。 |
| A06 | 通过 | `make check`、`make test`、`make gate-build` + `otool -L build/gate`、`tests/contract/test_remote_access_parity.py` 与 Chrome DevTools MCP 浏览器端到端验证全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git grep` 遗留 `Instance` 业务符号审计（`crates/conflua-gate/`） | 通过：零业务符号残留（仅保留向后兼容 CLI/配置/旧 JSON 迁移别名） |
| `make check`（`/Users/hui/Documents/SourceCodes/conflua`） | 通过（exit 0）：mypy 14 files、ruff check/format 1002 files、web `vue-tsc`/`eslint`/`prettier`、`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全零错误 |
| `make test`（`/Users/hui/Documents/SourceCodes/conflua`）与修复后 `cargo test -p conflua-gate --locked` | 通过（exit 0）：Python `217 passed`；Web `210` files / `1,434 passed`；Rust 复跑 `conflua-gate` 9 suites / `51 passed, 0 failed`（含降级重连、字面量 `unknown` 归一化、并发冷初始化与 `BEGIN IMMEDIATE` 多句柄压测） |
| 独立 Agy 成员两轮对抗审查与终审（会话 `91286230-d6a1-44ea-87f7-00202310e46b`） | 终审 **`PASS`**：首轮发现 4 项 Non-blocking 与 4 项观察项全部修复闭环；二轮复验确认 `BEGIN IMMEDIATE` 事务托管、单参数 `json_each` 批量水合 + `EffectiveOnlineDevice` 统一口径、`page.html` 越界页码回退与登出防抖取消、CSP SHA-256 逐字节一致、`pc-on-downgraded` 与字面量 `unknown` 实机探针 100% 通过 |
| `make gate-build && otool -L build/gate` | 通过（exit 0）：`build/gate` `10M`，仅链接 `CoreFoundation`、`SystemConfiguration`、`libiconv`、`libSystem`（零 OpenSSL） |
| `CONFLUA_GATE_BIN="$PWD/build/gate" CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-server" uv run --locked --no-sync pytest -v tests/contract/test_remote_access_parity.py` | 通过（exit 0）：`3 passed in 3.23s` |
| Chrome DevTools MCP 真实浏览器分页与筛选验证（`http://127.0.0.1:18499/_ops/demo-panel`，125 台设备 SQLite WAL） | 通过：未登录 `0` Console 报错；登录后展示 `Gate Devices & Versions` 与零「Instance/实例」文案；分页 `1–100 / 125` → `101–125 / 125`、搜索 `pc-demo-11`（`10 / 125`）、版本桶 `0.279.0`（`40 / 125`）、桌面与 `390x844` 移动端 `0px` 溢出、退出登录后 `0` Console 报错 |
| Docker 镜像实机 `docker build` | 未运行（本机未启动远程/容器镜像构建流水线）；已静态核对 `gate/Dockerfile` 与 `gate/Dockerfile.cn` 中 `rust:1.90-slim-bookworm` 含 `gcc` 且 `COPY crates ./crates` 已覆盖 `migrations/0001_initial.sql` |

## Risks and conclusion / 风险与结论

- **结论**：全部验收标准（`A01`–`A06`）已满足，改动达到可提交状态。
- **剩余事项 / 待确认**：
  - 当前变更停留在本地 `develop` 工作区（尚未 `git commit` / `git push`），等待用户确认后按 `commit` 规范提交（以及是否一并推送本地领先 `gitee/develop` 的前序提交 `8a1ae853` 与本次提交）。
  - 仓库本地 `target/release/conflua-server` 为 12 月 28 日旧构建产物（已被 `CONFLUA_CONTRACT_SERVER_CMD` 显式绕过，未改动工作区），如需本地不带环境变量直接运行契约测试可按需清理或重编 `target/release/conflua-server`。
