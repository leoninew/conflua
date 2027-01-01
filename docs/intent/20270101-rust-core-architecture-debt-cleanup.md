# Intent / 意图：rust-core-architecture-debt-cleanup

最后修改时间: 2027-01-01 00:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段四 / Flow 4.1**（前置依赖：Flow 3.3，全流程终局清债收口）。
- **目标定位（严格行为对等的架构合理化与清债）**：在核心业务 100% 纯 Rust 化与 Tauri 单进程原生融合全部稳定后，执行一次**零外部行为变更、可逐项审计**的 Rust 架构合理化与清债——拆解 Phase I 急行军复刻期膨胀出的巨型单文件、清零过期过渡样板（如已无引用的 `sidecar.rs`）、收敛分层错误与重复直接依赖、完成全仓架构/用户文档终版收口。
- **现状问题**：
  1. Phase I 为快速达成 100% 对等复刻，部分核心文件膨胀严重，影响可读性与增量编译速度：`conflua-storage/src/repo/messages.rs`（7,843 行）、`conflua-http/src/routes/members/mod.rs`（5,985 行）、`conflua-http/src/routes/rooms.rs`（4,972 行）、`conflua-runtimes/src/codex/adapter.rs`（4,409 行）、`conflua-storage/src/repo/rooms.rs`（3,876 行）、`conflua-http/src/runtime_adapter.rs`（3,826 行）、`conflua-storage/src/repo/member_ops.rs`（3,417 行）、`conflua-runtimes/src/manager.rs`（3,383 行）、`conflua-http/src/routes/messages.rs`（3,222 行）、`conflua-runtimes/src/acp/adapter.rs`（3,095 行）；
  2. Workspace 依赖树存在可由顶层 `Cargo.toml` 统一版本消除的重复直接依赖，以及 Phase I/II 过渡期遗留的死代码与旧文档表述。

## Scope / 范围

- **纳入本轮范围（严格零业务行为/API/Schema 变更）**：
  1. **存储层巨型文件纯结构拆解**：
     - 将 `conflua-storage/src/repo/messages.rs`、`rooms.rs`、`member_ops.rs` 按查询/写入/检索/投递/收件箱/成员会话职责拆为高内聚子模块（单生产文件目标 ≤ 1,200 行，测试按模块就近归属），保持全部对外公开方法签名、SQL 语句与事务语义 100% 不变；
  2. **HTTP 路由与运行时层巨型文件纯结构拆解**：
     - 按业务子域拆分 `conflua-http/src/routes/{members/mod.rs,rooms.rs,messages.rs}` 与 `runtime_adapter.rs`；
     - 按协议/会话生命周期/模型/投递/测试职责拆分 `conflua-runtimes/src/{codex/adapter.rs,manager.rs,acp/adapter.rs}`；
     - 严格遵守单向无环分层（`domain` ← `storage`/`workspace`/`protocol` ← `remote`/`runtimes`/`desktop-host` ← `http` ← `desktop-runtime`/`server`/`desktop`/`gate`）；
  3. **过期样板清零、错误收敛与依赖去重**：
     - 删除全仓已无引用的过渡模块与死代码（如 `conflua-domain/src/sidecar.rs` 及旧 D02 协议残留结构体/常量）；
     - 清理跨层直译样板与冗余 `#[allow(...)]`、统一核心边界的 `thiserror` 错误转换路径；
     - 基于 `cargo tree --workspace -d` 审计并收敛工作区直接依赖的版本统一（在零破坏升级范围内减少重复编译的同族 crate）；
  4. **全仓工程与架构文档终版收口**：
     - 更新 `docs/design/backend-architecture.md`（从历史 Python 分层更新为纯 Rust Workspace 架构实景）、`README.md`、`README.en.md`、`desktop/README.md`、`help/content/` 与 [20270101-rust-tauri-phase2-roadmap.md](../design/20270101-rust-tauri-phase2-roadmap.md) 完工状态。
- **明确不纳入范围**：
  - 任何对外 HTTP/WS/SSE API、CLI 参数/输出、MCP 工具 Schema、数据库表结构或用户本地文件格式（`preferences.json`/`ui-order.json`/`read-cursors.json`/`remote_access.db`/`instances.json`）变更；
  - 新增任何产品功能；
  - 迁移 `scripts/` 为 Cargo `xtask` 或重写 `tests/contract/`（已拍板列为远期可选）。

## Acceptance criteria / 验收标准

- **A01（核心巨型生产文件结构拆解达标）**：目标 10 处超长 Rust 源码均拆分为职责单一、单向无环的子模块，主生产实现文件清晰精简（拆出内联巨型测试与子域模块），公开契约与业务行为 100% 对等零漂移。
- **A02（过渡死代码与依赖清债可审计）**：废弃 `sidecar` 过渡残留清零，`cargo tree --workspace -d` 审计结果与直接依赖统一变化如实记录在验证报告，无新增编译告警（`cargo clippy --workspace --all-targets -- -D warnings` 全绿）。
- **A03（全栈终局验证 100% 全绿）**：全仓 `make check`、`make test`、`make gate-test`、`make gate-build`、全量 `pytest tests/contract -v`、本机 `make desktop-build` 与隔离 `HOME` 下 `make desktop-smoke` 一次通过。
- **A04（文档终版收敛零断链）**：全部架构与使用文档统一为纯 Rust + Tauri 2 单进程唯一口径，Markdown 相对链接 0 断链、0 个人路径/敏感信息泄露。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时按 4 条边界清晰的独立子任务推进（写入 `docs/task/20270101-rust-core-architecture-debt-cleanup/`，遵循纯结构拆解纪律，每步均可独立编译验证）：
  - `T01-storage-repo-decomposition`：`conflua-storage` 巨型仓储模块拆解；
  - `T02-http-and-runtimes-decomposition`：`conflua-http` 与 `conflua-runtimes` 巨型模块拆解；
  - `T03-dead-code-errors-and-deps-cleanup`：废弃 `sidecar` 清理、错误收敛与 `cargo tree -d` 依赖去重；
  - `T04-docs-convergence-and-final-acceptance`：架构/用户文档终版收敛与全栈终局验收。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（严格纯结构拆解红线）**：`T01`/`T02` 严禁混入业务逻辑改动、SQL 语义改动或错误码调整；所有对外 API/CLI/MCP 行为与 `tests/contract/` 契约保持 100% 对等。
- **D02（模块拆解不破坏 `use` 契约）**：拆为目录模块（`foo/mod.rs` + 子文件）时在 `mod.rs` 保留必要的 `pub use` 再导出，避免波及下游无谓改动。
- **D03（依赖去重保守原则）**：仅升级或统一 workspace 中可直接对齐、不触发破坏性 API 重写的依赖版本；第三方传递依赖的版本分叉如实记录为上游约束，不强行 fork 或 patch。

## Risks and review / 风险与审查记录

- **风险**：大文件拆解涉及较多文件移动与 `mod` 重组，须在每完成一个子任务后立即执行 `cargo test --workspace --locked` 与 `cargo clippy --workspace --all-targets -- -D warnings`，防止遗漏条件编译（`#[cfg(windows)]` / `#[cfg(unix)]`）测试模块。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段四 Flow 4.1，前置 Flow 3.3，无待定项。
