# 纯 Rust 演进评估与两阶段分界线蓝图

最后修改时间: 2026-12-28 09:26:00

本文档基于最新主线 `develop @ 7165dca3`（`v0.239.2+`）的实测代码规模、依赖树与工程契约，记录 Conflua 朝**纯 Rust 方案**演进的技术评估、**「分界线前 100% 业务复刻 ══ 分界线 ══ 分界线后彻底 Tauri/Rust 原生化与清债」**的两阶段治理模型，以及 8 个细粒度 `/conflua:flow` 意图索引。

## 1. 基线实测与架构实证（`develop @ 7165dca3`）

### 1.1 现网代码规模与边界

| 组件 | 路径 | 文件数 | 物理行数 | 说明 |
| --- | --- | --- | --- | --- |
| Python 后端 | `src/conflua/` | `392` | `62,954` | 较 12/24 增长 ~4k 行：新增 `workspace_files`（1,984 行）、消息高级检索、Windows ZIP 原子更新与 PostgreSQL keepalive/dispatch 恢复 |
| └ 领域层 | `src/conflua/domain/` | `26` | `1,565` | 核心领域规则与值对象 |
| └ 应用层 | `src/conflua/application/` | `103` | `14,262` | DTO（2,964）、`remote_access`（2,742）、`members`（1,787）、`workspace_files`（904）等 |
| └ 设施层 | `src/conflua/infrastructure/` | `131` | `28,399` | 四大运行时+安装+终端（~13.4k）、`remote_access`（6,865）、`persistence`（4,336）、`git`（1,282）、`workspace_files`（1,080） |
| └ 接口层 | `src/conflua/interfaces/` | `88` | `8,934` | **114 条 HTTP/WS 路由**、CLI 命令树、**55 个 stdio MCP 工具** |
| └ 装配与桌面宿主 | `src/conflua/bootstrap/` | `39` | `9,600` | 含 `bootstrap/desktop/`（6,075 行、**21 条 `/local/desktop/*` 路由**） |
| Python 单测 | `tests/unit/` | `138` | `49,420` | 后端单元与并发测试 |
| 现有 Rust 外壳 | `desktop/src/` | `17` | `5,034` | Tauri 2 桌面壳（Rust `1.90`、`strip = "symbols"`、`lto = "thin"`） |
| 现有 Go 网关 | `gate/` | `29` | `8,773` | 独立公网中继二进制（仅依赖 `github.com/coder/websocket`） |
| 数据库迁移 | `migrations/` | `25` | `1,136` | **100% SQL-first**，`sqlite` 与 `postgresql` 各 4 个纯 SQL 迁移目录 |
| 前端 Web | `web/src/` | `347` | `97,875` | 严格通过 HTTP REST / SSE 与桌面契约解耦 |

### 1.2 纯 Rust 演进的 5 项实证利好

1. **Tauri 2 锁文件与后端依赖高度重合**：`desktop/Cargo.lock` 已经包含 `tokio`、`hyper`、`tower`、`reqwest`、`rustls`、`ring`、`serde`、`image`、`png`、`flate2`、`zip`，后端 Rust 化不会引入第二套异步运行时与 TLS/HTTP 栈。
2. **无 ConPTY / Unix PTY 跨平台坑**：`infrastructure/terminal/` 实际为内存环形缓冲（ring buffer）+ ANSI 格式化 + MCP 活动流摘要，不涉及交互式 PTY 终端模拟。
3. **重型三方依赖实际使用面极窄**：
   - `Pillow` 仅用于 2 处（托盘角标绘制与上传图片格式/尺寸校验），`image` crate 已在 `desktop/Cargo.lock` 中；
   - `cryptography` 仅用于 1 个文件（`application/remote_access/device_crypto.py` 的 ECDSA P-256），改用 `p256`/`ring` 可实现**零 OpenSSL 动态库依赖**，彻底消灭 macOS `x86_64` 静态 OpenSSL 打包痛点。
4. **SQL 迁移零重写成本**：`migrations/{sqlite,postgresql}/sql/` 均为纯 SQL，Rust 迁移器直接复用并读写既有 `alembic_version` 表即可实现旧库直开。
5. **前后端与移动端契约解耦**：`web/`、`mobile/` 与后端零进程内耦合，迁移对前端透明。

### 1.3 必须正视的成本与工程约束

| 风险 / 约束 | 真实影响 | 缓解设计 |
| --- | --- | --- |
| **编译耗时与 CI 时间** | 全量 `--release`（带 `lto = "thin"`）在三平台 CI 预计 3–6 min | 细粒度 Cargo Workspace 拆分（增量编译压在 3–8 s）+ `Swatinem/rust-cache` / `sccache` |
| **双数据库（SQLite + PostgreSQL）抽象** | Rust 无 SQLAlchemy 级动态 ORM；编译期宏 `sqlx::query!` 在双库方言下维护成本高 | 采用 `sqlx` 运行时查询或 `rusqlite` + `tokio-postgres`，沿用显式 SQL 与 Repository trait |
| **四家动态 Agent 协议频繁变化** | `codex`/`acp`/`antigravity`/`claude`/`grok` 协议半结构化、演进快 | 协议边界采用 `serde_json::Value` + 渐进强类型结构体，拒绝过度类型体操 |
| **Windows PE 子系统硬约束** | GUI（subsystem 2，无控制台黑框）与 CLI/stdio MCP（subsystem 3）无法合二为一 | Windows 终态仍需保留 `conflua.exe`（GUI+内嵌后端）+ 轻量 `conflua-cli.exe`（仅 CLI/MCP/离线命令，~4–6 MiB） |
| **主线持续演进漂移** | 主线仍在高速迭代（4 天新增 4.2k 行后端代码） | 黑盒契约套件先行 + 明确两阶段分界线 + 分阶段独立交付（Stage 1 即可率先落地 CLI/MCP） |

## 2. 纯 Rust vs Tauri + Go 路线对比

| 维度 | **纯 Rust（最终拍板方向）** | **Tauri + Go（已替代备选）** |
| --- | --- | --- |
| **终态桌面架构** | **单进程内嵌**（Tauri 2 直接内嵌 `axum` 后端，分界线后彻底拆除 D02 sidecar 与 `/local/desktop/*` 跨进程胶水） | 长期保持 Tauri + Go sidecar 双进程（保留 D02） |
| **预期包体（解压 / ZIP）** | **`~18–25 MiB` / `~8–12 MiB`**（对比当前 94 MiB / 43 MiB 瘦身 ~75%） | `~35 MiB` / `~15–20 MiB` |
| **预期冷启 / 后端 RSS** | **`< 15 ms` / `~12–25 MiB`**（无 GC 停顿） | `~15–30 ms` / `~20–35 MiB` |
| **长期语言栈与债务** | 桌面 + 服务端 + CLI 全 Rust；分界线后 `gate/` 可并入同一 Workspace 实现全栈单语言 | 长期维持 Rust + Go 双系统语言 |
| **开发/CI 摩擦** | 中–高（但 `cargo check` / `clippy` 编译期反馈对 AI 协作非常友好） | 低–中 |

## 3. 核心治理策略：两阶段分界线（M1 Parity Cutover Gate）

为避免“一边复刻业务、一边重构架构”导致的风险叠加与无法对拍，全演进周期设置一条**硬分界线**：

- **分界线之前（Phase I：100% 业务复刻与对等切流 — Parity Track，Stage 0–5）**：
  - **绝对红线**：**只复刻、不重构、不减功能、不改外部契约**。
  - 保留现有 Tauri 2 外壳边界（D02 JSON Lines 协议、`/local/desktop/*` 路由、114 HTTP/SSE 路由、55 MCP 工具、CLI 命令树、`conflua.db` / `remote_access.db` / `alembic_version` / `.env.{debug,release}` 与 Windows ZIP/NSIS + macOS 升级链），用纯 Rust 二进制 100% 对等替换 PyInstaller Python sidecar。
  - **收益**：每个阶段均可直接挂载既有前端、现有 Tauri 壳、现有 Go `gate/` 与同一套黑盒契约测试对拍验收；切流期保留一键回退 Python sidecar 的安全逃生舱。
- **═══ 分界线（M1 Parity Cutover Gate）═══**：
  - **过线准出条件**：Stage 5 已完成与 Python 版 100% 能力对等总验收、双平台发布上线并经过充分稳定运行期，确认**零功能回归、零数据风险、无需回退至 Python sidecar**。
- **分界线之后（Phase II：彻底 Tauri/Rust 原生化、合理架构与消除债务 — Native Rust Track，Stage 6–7）**：
  - **彻底释放纯 Rust 与 Tauri 2 原生红利**：
    1. **Stage 6（彻底 Tauri/Rust 单进程原生融合）**：将后端进程内并入 Tauri 2 共享 Tokio 运行时；彻底拆除 D02 sidecar 进程编排、Windows Job Object、`/local/desktop/*` HTTP 回环与启动 token 握手债；桌面控制面（窗口、托盘、退出确认、路径选择、应用内更新）全部切换为 Tauri 原生 Command + Rust 进程内 Trait/Channel；桌面端仅附带极薄 `conflua-cli`，服务端产出独立无头 `conflua-server`。
    2. **Stage 7（架构合理化、全栈收口与清债）**：退役 Python 后端（`src/conflua/`）与 PyInstaller 打包链；清理 Phase I 复刻期遗留的直译样板与经审批的旧兼容债；重构为纯正的 Rust 领域/并发/错误模型；将 `gate/`（8.8k 行 Go）评估并迁入同一 Cargo Workspace，与 `conflua-remote` 共享隧道/加密/配对 crate，达成全栈单语言与架构清零。

## 4. Cargo Workspace 目标分层（贯穿 Phase I → Phase II）

```text
Cargo.toml (workspace)
├── crates/
│   ├── conflua-domain/      # 领域模型、TSID、协议 DTO、统一错误契约
│   ├── conflua-storage/     # Repository trait、SQLite/PostgreSQL 实现、SQL-first 迁移器
│   ├── conflua-http/        # axum + tower-http、SSE、114 REST/WS、workspace_files
│   ├── conflua-remote/      # tokio-tungstenite + rustls + p256、LAN/Gate 隧道、remote_access.db
│   ├── conflua-runtimes/    # Codex/Antigravity/Claude/Grok 适配器、投递队列、终端缓冲、安装检测
│   ├── conflua-protocol/    # (Phase II) 与 Gate 共享的隧道帧、心跳与配对协议 crate
│   ├── conflua-cli/         # clap CLI、55 工具 stdio MCP、离线 migrate/worktree/诊断
│   └── conflua-server/      # 无头服务端二进制（Docker / Orbit / `make webapi`）
└── desktop/                 # Tauri 2 桌面壳（Phase I 挂接 Rust sidecar；Phase II 进程内直嵌后端）
```

## 5. 细粒度 `/conflua:flow` 意图索引（共 8 份）

```mermaid
flowchart TB
  subgraph P1["Phase I：分界线之前（100% 业务复刻与对等切流，零减法、零破坏性重构）"]
    S0["Stage 0: rust-backend-foundation-poc<br/>Workspace 骨架、黑盒契约与双平台 PoC"]
    S1["Stage 1: rust-cli-and-mcp<br/>CLI / 55 MCP / 离线工具"]
    S2["Stage 2: rust-core-server<br/>核心服务、双库、workspace_files 与检索"]
    S3["Stage 3: rust-remote-access<br/>LAN / Gate 隧道与配对（与 Go gate 互通）"]
    S4["Stage 4: rust-agent-runtimes<br/>四大运行时、投递队列与终端活动流"]
    S5["Stage 5: rust-parity-cutover<br/>100% Py 对等总验收与 Rust sidecar 切流"]

    S0 --> S1
    S0 --> S2
    S2 --> S3
    S2 --> S4
    S1 --> S5
    S3 --> S5
    S4 --> S5
  end

  GATE{"M1 分界线<br/>Rust 对等稳定上线<br/>确认无需回退 Python"}

  subgraph P2["Phase II：分界线之后（彻底 Tauri/Rust 原生化、合理架构与消除债务）"]
    S6["Stage 6: rust-native-tauri-fusion<br/>Tauri 单进程内嵌、拆除 D02/本地 HTTP 胶水"]
    S7["Stage 7: rust-architecture-and-debt-cleanup<br/>退役 Python/PyInstaller、架构重构与 gate 收编"]

    S6 --> S7
  end

  S5 --> GATE
  GATE --> S6
```

| 阶段 | 所属区间 | 意图文档 | 核心交付与独立验收边界 | 直接前置 |
| --- | --- | --- | --- | --- |
| Stage 0 | **Phase I（复刻）** | [20261228-rust-backend-foundation-poc.md](../intent/20261228-rust-backend-foundation-poc.md) | Cargo Workspace 骨架、跨语言黑盒契约基线、双平台体积/冷启/CI 编译耗时 PoC 与 Go/No-Go 门 | 无 |
| Stage 1 | **Phase I（复刻）** | [20261228-rust-cli-and-mcp.md](../intent/20261228-rust-cli-and-mcp.md) | Rust `conflua-cli`、55 工具 stdio MCP、离线 `migrate`/`worktree`/诊断（可直连现有 Python 服务端率先验证收益） | Stage 0 |
| Stage 2 | **Phase I（复刻）** | [20261228-rust-core-server.md](../intent/20261228-rust-core-server.md) | 核心领域、SQLite/PG 双库（旧库直开）、114 HTTP/SSE、`workspace_files`、消息高级检索、`/local/desktop/*` 守卫 | Stage 0 |
| Stage 3 | **Phase I（复刻）** | [20261228-rust-remote-access.md](../intent/20261228-rust-remote-access.md) | 多网卡 LAN、Gate 出站隧道、6 位码配对与 `remote_access.db` 兼容（与现有 Go `gate/` 100% 互通） | Stage 2 |
| Stage 4 | **Phase I（复刻）** | [20261228-rust-agent-runtimes.md](../intent/20261228-rust-agent-runtimes.md) | Codex / Antigravity / Claude / Grok 适配器、投递队列、内存终端活动流与一键安装检测（可与 Stage 3 并行） | Stage 2 |
| Stage 5 | **Phase I（分界线门）** | [20261228-rust-parity-cutover.md](../intent/20261228-rust-parity-cutover.md) | **100% Python 对等总验收**、桌面默认切至 Rust sidecar、无头 `conflua-server` 验证、双平台无感升级与回退逃生舱 | Stage 1、3、4 |
| Stage 6 | **Phase II（原生化）** | [20261228-rust-native-tauri-fusion.md](../intent/20261228-rust-native-tauri-fusion.md) | 后端进程内并入 Tauri 2 单进程、彻底拆除 D02 sidecar / Job Object / `/local/desktop/*` HTTP 回环、全 Tauri 原生控制面与极薄 `conflua-cli` | Stage 5（过 M1 分界线） |
| Stage 7 | **Phase II（清债统一）** | [20261228-rust-architecture-and-debt-cleanup.md](../intent/20261228-rust-architecture-and-debt-cleanup.md) | 彻底退役 Python 后端与 PyInstaller、清理复刻期直译样板与历史债务、合理化 Rust 架构、将 `gate/` 收编入 Workspace 实现全栈纯 Rust | Stage 6 |
