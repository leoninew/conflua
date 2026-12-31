# Intent / 意图：rust-backend-foundation-poc

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase I — 分界线之前（Stage 0：纯 Rust 底座与 PoC 验证）**。评估与两阶段分界线总蓝图见 [20261228-pure-rust-evolution-assessment.md](../design/20261228-pure-rust-evolution-assessment.md)。
- **背景**：当前纯 Tauri 2 桌面版仍通过 D02 协议拉起 PyInstaller 打包的 Python sidecar（解压约 `94 MiB`，CLI `--version` `183 ms`，MCP 握手 `547 ms`）。用户已确认朝纯 Rust 演进，并在“分界线前 100% 复刻业务、分界线后彻底 Tauri/Rust 原生化与清债”的治理模型下推进。
- **目标**：在不改动任何现有 Python 生产代码与发布链的前提下，用最小成本完成四件事并输出可量化的 Go/No-Go 结论：
  1. 搭建根级 Cargo Workspace（纳入现有 `desktop/` 与首批后端 crates），接入统一 `cargo fmt` / `cargo clippy -D warnings` / `cargo test` 门禁与 CI 缓存策略；
  2. 固化语言无关的黑盒契约测试基线（针对当前 Python 后端 `develop @ 7165dca3` 先跑通），作为 Phase I 全程对拍的唯一裁判；
  3. 交付最小可运行 Rust 后端 PoC（`--version`、SQL-first `migrate` 兼容 `alembic_version`、`mcp` stdio 最小握手、`desktop-host --shell tauri` D02 最小空壳与 `axum` 健康检查）；
  4. 在 macOS arm64 与 Windows x64 实测二进制体积、冷启耗时、空载 RSS、增量/全量编译时长及双数据库（SQLite + PostgreSQL）选型表现。

## Scope / 范围

- **纳入本轮范围**：
  1. **Cargo Workspace 与门禁**：建立根级 `Cargo.toml` workspace（不破坏 `desktop/` 现有构建与 `make check`/`make test`），确立 crates 分层与共享依赖配置；
  2. **跨语言黑盒契约测试套件**：覆盖 D02 `desktop-host` JSON Lines 握手/退出、`/local/desktop/*` 四重守卫、SQLite/PostgreSQL `alembic_version` 迁移一致性及核心 HTTP 错误信封格式；
  3. **最小 Rust PoC 二进制**：实现 `--version`、复用 `migrations/{sqlite,postgresql}/sql/` 的 `migrate`、最小 stdio MCP 握手与最小 D02 `desktop-host`；
  4. **双平台基准与数据库驱动实测**：对比 `sqlx` 运行时查询 vs `rusqlite` + `tokio-postgres` 在 WAL 并发、交叉编译、体积和编译时间上的实测数据，落盘 Go/No-Go 报告。
- **明确不纳入范围**：
  - 完整 CLI 命令树、55 个 MCP 工具、业务 HTTP/SSE 路由、远程访问或 Agent 运行时（分属 Stage 1–4）；
  - 修改现有桌面打包默认产物、CI 发布资产、Tauri 架构融合或清理 Python 代码（融合与清债严格位于 M1 分界线后的 Phase II）。

## Acceptance criteria / 验收标准

- **A01（Workspace 与既有门禁共存）**：根级 Cargo Workspace 与现有 `desktop/` 协同构建无冲突，`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 以及现有 Python/Web `make check` / `make test` 全绿。
- **A02（黑盒契约基线双端通过）**：语言无关黑盒契约基线在现有 Python 后端全绿，且 Rust PoC 在 `--version`、`migrate`（SQLite/PG）、D02 握手与退出码子集上与 Python 100% 一致。
- **A03（双数据库方案定型）**：完成 SQLite（bundled）+ PostgreSQL 驱动选型实测（WAL 并发、锁超时、零外部动态库依赖、旧库 `alembic_version` 兼容），形成明确落盘决议。
- **A04（双平台量化基准与 Go/No-Go 结论）**：在 macOS arm64 与 Windows x64 给出对比基线的实测数据（参考过线门槛：CLI/MCP 冷启 `< 30 ms`、空载 RSS `< 30 MiB`、预计整包 ZIP 降幅 `>= 50%`、CI 缓存后全量 `--release` 编译耗时可控），明确给出 Go/No-Go 结论。

## Workload and decomposition / 工作量与拆分

- 预计拆分为 3 条子任务：`T01` Cargo Workspace 骨架与质量门禁、`T02` 黑盒契约套件与最小 Rust PoC、`T03` 双平台基准实测与驱动选型报告。若 PoC 发现不可接受的编译/生态暗坑，可在此零沉没成本止损。

## Questions and decisions / 未决问题与决定

- **Q01（双数据库访问层）**：`sqlx`（运行时查询 + bundled SQLite + Postgres，避免编译期连库宏）vs `rusqlite`（bundled）+ `tokio-postgres`，由本阶段实测拍板。
- **Q02（stdio MCP 协议层）**：评估官方/主流 Rust MCP SDK（如 `rmcp`）vs 轻量自研 JSON-RPC 2.0 stdio 分发器（控制依赖体积与协议精确可控性）。
- **Q03（Workspace 根目录组织）**：仓库根 `Cargo.toml` 统管 `crates/*` 与 `desktop/`，确认对现有 `desktop/Cargo.lock` 与 `make check` 命令路径的影响最小。

## Risks and review / 风险与审查记录

- **风险**：Rust `sqlx`/异步驱动与 Tauri 2 依赖树若产生 `tokio` / `rustls` / `ring` 多版本重复编译，会拉长 CI 时间与增大体积；需在 PoC 期用 `cargo tree -d` 提前治理依赖去重。
- **用户授权与来源**：2026-12-28，用户在 Conflua 频道 `0SMDYGNJM0E67` `seq: 72` 提出朝纯 Rust 方案演进评估，`seq: 74` 认可细粒度阶段并指示设置「分界线前复刻现有业务逻辑、分界线后彻底 Tauri/Rust 化并消除债务」的分界线；2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
