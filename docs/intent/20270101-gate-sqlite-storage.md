# Intent / 意图：gate-sqlite-storage

最后修改时间: 2027-01-01 13:55:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 当前 `conflua-gate` 的实例凭证与版本/上下线元数据全部持久化在单个 `instances.json` 中：每次实例上下线都会持全局写锁序列化整张表并同步 `fsync`，且隐藏只读总览接口 `/api/overview` 每次全表加载后在内存排序和全量下发给浏览器。
- 在实例数增长到千级及以上或遭遇网络抖动引发的重连风暴时，全量 JSON 写放大与全表内存渲染会成为明显瓶颈。
- 本次目标是将 `conflua-gate` 的设备持久化底层整体升级为**独立 SQLite（WAL 模式 + 读写分离连接池）**，同步将 Gate 内部与对外术语统一为 **Device / 设备**（表名 `gate_devices`、存储 `DeviceStore`、CLI `conflua-gate device`、管理页“设备与版本总览”与 `devices` 响应字段，保留老 `instance`/`instances.json` 兼容别名），实现 `O(1)` 单行上下线写入、SQL 查询下推（聚合/筛选/搜索/分页）与老 `instances.json` 零丢失自动导入，同时保持 Gate 零外部服务依赖、零 OpenSSL 链接与现有 CLI/Docker/契约测试无缝兼容。

## Scope / 范围

### 纳入范围
1. **Gate 独立 SQLite 存储与正向迁移**：
   - 在 `crates/conflua-gate` 接入工作区已有的 `sqlx`（SQLite WAL + 读写分离池，不引入新外部 crate，不耦合 `conflua-storage` 聊天室表）；
   - 新增版本化正向 SQL 迁移（`crates/conflua-gate/migrations/0001_initial.sql` + `gate_schema_migrations`）与 `gate_devices` 表（含 `revision` 整数并发列、审计时间列、版本/平台标量列及复合索引）。
2. **存量 `instances.json` 平滑升级兼容**：
   - 新增 `--db-file` / `CONFLUA_GATE_DB_FILE` / 配置 `dbFile`（默认 `./gate.db`）；
   - 继续兼容 `--instances-file` / `CONFLUA_GATE_INSTANCES_FILE` / 配置 `instancesFile`：仅传 `.json` 路径时自动派生同目录 `.db` 并在打开时幂等导入已有 `instances.json`；同时配置 `--db-file` 与已有 `instances.json` 时也会一次性幂等导入（不覆盖 SQLite 中已有较新记录），零数据丢失。
3. **热路径性能与异步化**：
   - `DeviceStore` 读写全面 `async` 化（杜绝阻塞 Tokio 工作线程）；
   - 保留内存写穿式活跃设备 ID 集合（`has_active_device` O(1) 纳秒级），保障 `/api/*` 代理热路径零 SQL 查询开销；
   - `authenticate_or_register`（含 TOFU 上限校验）、`add` / `rotate` / `revoke` 使用最小原子短事务；上下线元数据更新仅做单行 PK `UPDATE`。
4. **管理总览页 SQL 查询下推与分页**：
   - `GET <admin_path>/api/overview` 支持服务端筛选与分页参数（`status`、`version`、`platform`、`q`、`limit`、`offset`），版本/平台聚合通过 SQL `GROUP BY` 完成，列表分页通过 SQL `COUNT(*)` + 越界短路 + `LIMIT/OFFSET` 完成，返回 `pagination { total, limit, offset, hasMore }`；
   - 管理页 HTML/JS 接入服务端分页导航与 200ms 搜索防抖；`AdminHandler.failed_attempts` 增加全局过期清理与 IP 桶上限（防分布式探测占内存）。
5. **容器镜像、帮助文档与测试更新**：更新 `gate/Dockerfile`、`gate/Dockerfile.cn`、`help/content/*self-host-gate.md`、`tests/contract` 及 `conflua-gate` 单元/集成/千级数据量分页与并发测试。

### 明确不纳入范围
- 不引入 PostgreSQL 到 Gate（Gate 定位为轻量单二进制公网中继，单文件 SQLite WAL 即可支撑万级以上实例）。
- 不修改现有隧道协议、配对协议、设备信任协议与 `/api/*` 代理语义。
- 不执行未授权的 `git push`。

## Acceptance criteria / 验收标准

- A01：`conflua-gate` 使用独立 SQLite WAL 读写分离连接池（文件库写池 1 连接 + 读池多连接；内存测试库单池共享），通过版本化正向迁移建表（`gate_schema_migrations` + `gate_devices`），且零新增外部 crate 与零动态 OpenSSL 链接。
- A02：设备凭证生命周期（`add` / `rotate` / `revoke` / TOFU `auto_register` + `max_devices` 并发上限保护）与 `revision` 递增全部以原子 SQLite 短事务落库，磁盘永不落明文密钥；`has_active_device` 保持内存写穿 O(1) 强一致。
- A03：旧版 Go/Rust `instances.json`（含 `secretHash`、`revoked`、时间戳与元数据）在首次打开时幂等自动导入 SQLite，不覆盖已存在记录；同时支持 `--db-file` 与旧 `--instances-file` 传参，现有 `tests/contract` 与 Docker 部署平滑兼容。
- A04：隧道上下线元数据更新走单行 PK `UPDATE`（WAL `NORMAL` 模式），无全表序列化写放大；高并发连接/断连压测无 `SQLITE_BUSY` 失败。
- A05：`GET <admin_path>/api/overview` 支持 `status`/`version`/`platform`/`q`/`limit`/`offset` SQL 下推查询（`GROUP BY` 聚合 + `COUNT` 越界短路 + 分页切片），返回 `pagination` 元数据；前端管理页支持分页翻页与防抖搜索，并在千级实例下保持低响应体积与顺滑交互。
- A06：通过 `make check`、`make test`、契约测试 `tests/contract/test_remote_access_parity.py`、真实 Chrome DevTools MCP 浏览器分页/筛选验证及 `otool -L` 零 OpenSSL 检查。

## Workload and decomposition / 工作量与拆分

- 全部改动集中在 `crates/conflua-gate` 及关联 Dockerfile/文档，架构单一高内聚，采用单一 Flow 文档闭环推进。

## Questions and decisions / 未决问题与决定

- **数据库选型**：用户明确决策将 Gate 持久化接入 SQLite（承接上一步 `8a1ae853` 提交后的演进路线）。
- **术语统一**：按用户要求将 Gate 领域模型、SQLite 表名（`gate_devices`）、CLI（`conflua-gate device`，保留 `instance` 兼容别名）、管理总览 API（`devices` / `totalDevices` 等）与前端页面文案统一为 **Device / 设备**。

## Risks and review / 风险与审查记录

- **风险 1**：旧部署容器升级后 `/var/lib/conflua-gate/` 下已有 `instances.json` → Docker `CMD` 同时传入 `--db-file /var/lib/conflua-gate/gate.db --instances-file /var/lib/conflua-gate/instances.json`，升级首次启动即自动导入全部存量设备，零停机零丢数据。
- **风险 2**：在线实例列表在内存中、离线/历史实例在 SQLite 中，合并分页若用大 `IN (...)` 可能触及 SQLite 参数上限 → 使用 SQLite 内置 `json_each(?)` 单参数排除在线集合 + 两段式精准分页，支持万级在线隧道且永不超参。
- **风险 3**：`sqlx` SQLite 接入后是否引入动态链接库依赖 → `libsqlite3-sys` 静态编译内置 SQLite，验证阶段实测 `otool -L` 与 Dockerfile 离线编检。
- **授权来源**：本 CLI 会话用户明确指示（「我们提交当前变更，然后推进下一步：把Gate接入到SQLite。」）。
