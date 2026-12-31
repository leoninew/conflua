# Conflua 后端结构与边界

最后修改时间: 2027-01-01 04:28:00

本文档描述 Conflua 当前 **100% 纯 Rust 核心业务 + Tauri 2 单进程原生架构** 的实际 Workspace 目录结构、依赖方向、事务/锁边界、调用链与测试入口（不复制通用架构准则）。Phase II 演进蓝图与清债背景见 [20270101-rust-tauri-phase2-roadmap.md](./20270101-rust-tauri-phase2-roadmap.md)。

## Workspace 目录与职责归属

根 `Cargo.toml` 管理 13 个成员（12 个核心业务与服务 crate + `desktop/` Tauri 2 桌面外壳），统一通过 `[workspace.package].version` 维护全仓唯一版本真源，通过 `[workspace.dependencies]` 集中声明共享直接依赖：

```text
crates/
  conflua-domain/           # 零 I/O 纯领域层：实体/值对象、DomainError、TSID、配置与路径解析、
                            # preferences/ui-order/read-cursors、Markdown 行内引用、desktop_shell（窗口几何与壳层文案）
  conflua-protocol/         # 零重依赖公网中继 v1 线协议、13 种网关错误码、设备路由与黄金向量（fixtures/v1/）
  conflua-storage/          # SQLite / PostgreSQL 双后端 SQLx 持久化、SQL-first 迁移与单事务 UoW：
    src/repo/
      locks.rs              # SQLite BEGIN IMMEDIATE 与 PostgreSQL 行锁/advisory lock
      messages/             # 按职责拆解：mod/filter/helpers/publish/queries/deliveries/queue/codex_confirm/context_inbox/tests
      rooms/                # 按职责拆解：mod/crud/channels/members/events/lifecycle/tests
      member_ops/           # 按职责拆解：mod/helpers/lifecycle/sessions/presence/tests
      tasks.rs / leases.rs  # 任务 DAG 原子发号与 PostgreSQL 投递租约
  conflua-workspace/        # 本地工作区目录安全策略（防路径穿越/符号链接逃逸）、文件浏览与 Git worktree 管理
  conflua-desktop-host/     # 无 GUI 桌面宿主领域服务：单实例锁、runtime.json、窗口状态、托盘图标渲染、桥接更新器与归档校验
  conflua-remote/           # PC 侧远程接入（消费 conflua-protocol）：隧道客户端、ECDSA P-256 设备认证、LAN 直连与对等端管理
  conflua-runtimes/         # 智能体运行时适配与后台调度：
    src/codex/adapter/      # Codex app-server（mod/session/queue_skills/resume/trait_impl/tests）
    src/acp/adapter/        # Antigravity / Grok ACP 适配器（mod/worker/session/tests）
    src/claude/             # Claude Code 适配器与会话生命周期
    src/manager/            # 多运行时总控（mod/config/capabilities/lifecycle/skills/tests）
    src/dispatch/           # 投递调度器、在线状态观测器、单库文件锁与租约
  conflua-http/             # Axum HTTP / WebSocket / SSE 接口层与运行时桥接：
    src/routes/
      members/              # 成员/分组/绑定/会话路由（mod/helpers/groups/lifecycle/binding/context/sessions/tests）
      rooms/                # 房间/频道/事件流/worktree 路由（mod/crud/channels/events_ws/tests）
      messages/             # 消息发布/查询/队列/外联收件箱路由（mod/query/publish/inbox_queue/tests）
      tasks.rs / runtimes.rs / misc.rs
    src/remote_routes.rs    # 远程接入、对等端管理与代理路由（/local/remote-{access,peers,proxy}/*）
    src/desktop_routes.rs   # 桌面退出离线通知等纯业务辅助函数（不再挂载 /local/desktop/* HTTP/SSE 路由）
    src/runtime_adapter/    # LiveRuntimeAdapter、投递协调器与后台引导（mod/port/delivery_images/delivery/bootstrap/tests）
  conflua-desktop-runtime/  # 无 GUI 嵌入式桌面后端装配层：供 Tauri 进程内直启 axum、调度器、远程接入与无头 --smoke-embedded
  conflua-server/           # 无头 HTTP/WS 服务端二进制（make webapi 与根 Dockerfile* 入口）
  conflua-cli/              # 极薄 CLI 二进制（零 axum/conflua-http 依赖）：14 组命令、57 项 stdio MCP、离线 migrate 与 Claude hook
  conflua-gate/             # 纯 Rust 公网中继网关（axum + rustls + conflua-protocol，零 OpenSSL/sqlx/tauri，gate/Dockerfile* 入口）
desktop/                    # Tauri 2 单进程桌面壳（conflua-desktop）：进程内直嵌 conflua-desktop-runtime，原生命名 IPC/Event 控制面
```

## 单向无环分层依赖

```mermaid
flowchart LR
  D[conflua-domain]
  P[conflua-protocol]
  S[conflua-storage]
  W[conflua-workspace]
  DH[conflua-desktop-host]
  RM[conflua-remote]
  RT[conflua-runtimes]
  H[conflua-http]
  DR[conflua-desktop-runtime]
  SRV[conflua-server]
  CLI[conflua-cli]
  GATE[conflua-gate]
  DESK[desktop / conflua-desktop]

  S --> D
  W --> D
  DH --> D
  RM --> D & P & S
  RT --> D & S
  H --> D & S & W & DH & RM & RT
  DR --> D & S & W & DH & RM & RT & H
  SRV --> D & S & W & DH & H
  CLI --> D & S
  GATE --> P
  DESK --> D & DH & DR
```

- `conflua-domain` 与 `conflua-protocol` 处于最底层，不依赖网络、数据库、HTTP 或 GUI 框架。
- `conflua-cli` 仅依赖 `conflua-domain` 与 `conflua-storage`（供离线 `migrate`），不依赖 `axum`/`conflua-http`/`conflua-runtimes`/`conflua-remote`/`conflua-desktop-host`。
- `conflua-gate` 仅依赖 `conflua-protocol` 与纯 Rust TLS/HTTP 栈（`axum` + `rustls`/`ring`），零业务存储、零 GUI、零 OpenSSL 动态库依赖。
- `conflua-desktop-runtime` 无 GUI 依赖，既可被 `desktop/` 进程内直嵌，也可在无桌面环境的 CI/容器下编译测试与执行 `--smoke-embedded` 校验。

## 关键边界与调用链

### 1. 桌面单进程融合与原生控制面 IPC

- **运行形态**：`desktop/`（`conflua`）在 Tauri 2 主进程的共享 Tokio 运行时内直接调用 `conflua_desktop_runtime::start_embedded_desktop`，同进程运行 loopback `axum` 业务 API、调度器、远程接入与桥接更新器，无子进程 sidecar。
- **控制面隔离**：桌面壳控制面全部走 Tauri 2 原生 `#[tauri::command]` + 原生 Event（`conflua-app-update-state`、`conflua-remote-access-updated`、`conflua-request-desktop-exit`），动态能力策略严格限定到实际绑定的 loopback origin 与最小命令白名单；`conflua-http` 不再挂载 `/local/desktop/*` HTTP/SSE 路由，仅保留业务 `/api/*` 与 `/local/remote-{access,peers,proxy}/*`。
- **阻塞隔离**：桌面壳内所有涉及文件、进程、网络或数据库的 Tauri 命令均通过 `tauri::async_runtime::spawn_blocking` 执行，避免阻塞主 UI 线程。
- **升级兼容布局**：Windows 保留 `conflua/{conflua.exe,conflua-cli.exe,_internal/resources/...}`，macOS 保留 `Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/{conflua-cli,_internal/resources/...}}`，与存量桌面更新器校验契约 100% 兼容。

### 2. 存储、事务与锁边界

- **SQL-first 迁移**：SQLite 与 PostgreSQL 各自维护 `migrations/{sqlite,postgresql}/sql/` 纯 SQL 迁移脚本，经 `conflua-storage` 内置迁移器执行并校验 `alembic_version` 版本号（与历史数据库无缝兼容）。
- **读写分离与并发写控制**：
  - 文件态 SQLite 自动拆分为写池与只读并发池（默认 `max_connections = 8`），写事务使用 `BEGIN IMMEDIATE` + WAL + `busy_timeout`，避免并发写阻塞读查询；内存 SQLite 共享单池。
  - PostgreSQL 在写事务开始时应用 `lock_timeout = '30s'` / `statement_timeout = '60s'`，并按层级顺序获取行级/工作区锁（`workspace` → `room` → 按升序排列的 `channel`），保证发号、幂等与事件游标无死锁且顺序一致。
- **外部副作用隔离**：所有外部智能体 RPC、Git worktree 命令、图片远端传输与队列清理均在数据库写事务之外执行；仓储完成写入并提交后再广播 `room_events` 频道唤醒通知，WebSocket 事件流按需短读补取，不长期持有连接。
- **投递状态机与单库互斥**：投递遵循 `pending → submitting → queued/rejected/unknown → received` 状态流转；本地 SQLite 通过 `<db_path>.dispatch.lock` 文件锁（默认库为 `conflua.db.dispatch.lock`）协调单库投递，PostgreSQL 通过 `dispatch_leases` 表租约实现跨实例互斥。

### 3. 核心业务调用链

- **消息发布**：`conflua-http::routes::messages::publish` → 参数与 `publication_id` 校验 → `Storage::publish_message_active_atomic`（单事务完成发号、幂等重放核验、显式成员与分组子树路由、消息/投递/`room_events` 写入）→ 提交后触发事件流广播并唤醒投递调度器。
- **消息投递与观测**：`DeliveryRunner` 持有单库锁/租约 → `StorageDeliveryCoordinator::recover` 处理中断 `submitting` → `claim_delivery` 短事务原子认领 → 事务外调用 `RuntimeManager::deliver` → 短事务保存回执与条件触发首项队列激活 → `observe` 独立核验原会话接收状态。
- **外联会话收件箱与 CLI/MCP**：独立终端或外联 Agent 通过极薄 `conflua-cli`（CLI 子命令或 57 项 stdio MCP 工具）调用本地 HTTP API，按 `CONFLUA_SESSION_ID` / 环境变量定位会话身份，共享同一份持久化事实；Claude Code `SessionStart` Hook 通过 `conflua hook claude-session-start` 无 Python 依赖直接写入 `$CLAUDE_ENV_FILE`。
- **公网中继访问**：浏览器/移动端连接纯 Rust `conflua-gate`（支持直连 `rustls` TLS 或可信反向代理模式），经 `/gate/pairing` 或 ECDSA P-256 `/gate/auth/{challenge,exchange}` 完成授权后，由 `conflua-gate` 通过 `/tunnel/v1` 二进制多路复用帧（64 并发流、512 KiB 窗口背压、控制帧抢占与多代接管）反向代理至 PC 侧 `conflua-remote`。

## 运行与验证入口

- **质量门禁**：`make check`（维护脚本 mypy / ruff、Web vue-tsc / eslint / prettier、Rust `cargo fmt --check` / `cargo clippy --workspace --all-targets -- -D warnings`）。
- **单元与集成测试**：`make test`（Python packaging 与 agent 布局单测、Web Vitest 单测、Rust `cargo test --workspace --locked`）。
- **公网网关测试与构建**：`make gate-test`（`conflua-protocol` + `conflua-gate` 单测/集成/压测）、`make gate-build`（产出零 OpenSSL 依赖的 `build/gate`）。
- **本地开发与打包**：`make webapi`（`conflua-server`）、`make web`（Vite）、`make desktop`（单进程 Tauri 2 开发态）、`make migrate`（`conflua-cli migrate`）、`make desktop-build` 与 `make desktop-smoke`（打包校验与无头 `--smoke-embedded` 实测）。
- **黑盒契约测试**：`uv run --locked --no-sync pytest tests/contract -v`（覆盖 SQLite 迁移、HTTP/WS/SSE、CLI/MCP 57 工具、运行时生命周期、worktree、原地升级回滚与纯 Rust `conflua-gate` 端到端远程接入）。
