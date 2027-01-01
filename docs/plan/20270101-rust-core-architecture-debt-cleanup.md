# Plan / 计划：rust-core-architecture-debt-cleanup

最后修改时间: 2027-01-01 04:00:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-rust-core-architecture-debt-cleanup.md](../intent/20270101-rust-core-architecture-debt-cleanup.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T10`（`0SPX3VW0C0FYF`）
- 验收标准映射：`A01`–`A04`、`D01`–`D03`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `d837406c`）

## Technical decisions / 技术设计与决策

1. **严格纯结构拆解铁律（`D01` / `D02`）**：
   - `T01` 与 `T02` 仅执行模块结构重组与测试剥离，**零业务逻辑变更、零 SQL 语句/事务语义变更、零对外 HTTP/WS/SSE/CLI/MCP 契约变更、零错误码或错误文案变更**；
   - 所有被拆解文件统一转为同名目录模块（如 `foo.rs` → `foo/mod.rs` + 高内聚子域文件 + `foo/tests.rs`），并在 `mod.rs` 保留全部既有公开与 `pub(crate)` 符号的 `pub use` 再导出，避免波及下游调用点；
   - 目标将全部 10 处超长 Rust 源码（基线合计 `44,224` 行，其中生产代码 `27,895` 行、内联测试 `16,329` 行）拆解至**每个生产子文件不超过 `1,200` 行**，单向无环分层严格保持 `conflua-domain` ← `conflua-storage`/`conflua-workspace`/`conflua-protocol` ← `conflua-remote`/`conflua-runtimes`/`conflua-desktop-host` ← `conflua-http` ← `conflua-desktop-runtime`/`conflua-server`/`conflua-desktop`/`conflua-gate`。
2. **废弃过渡代码清零、错误收敛与依赖去重（`A02` / `D03`）**：
   - **彻底移除 `crates/conflua-domain/src/sidecar.rs`**：经全仓实查，该文件仅存 1 处活跃引用（`crates/conflua-desktop-runtime/src/lib.rs` 导入 `shell_messages`、`WindowGeometry`、`DEFAULT_BACKGROUND_COLOR`、`DEFAULT_LANGUAGE`、`DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS`）。将这 5 项纯桌面壳通用模型与常量迁移至新模块 `crates/conflua-domain/src/desktop_shell.rs`，彻底删除 `crates/conflua-domain/src/sidecar.rs` 及其已废弃的 D02 sidecar 握手结构体（`SidecarEvent`、`ReadyPayload`、`ErrorPayload`、`DEFAULT_CLOSE_BEHAVIOR`）与陈旧注释；
   - **冗余 `#[allow(...)]` 与错误边界收敛**：审计各 crate 现存 `#[allow(...)]` 属性（基线重点在 `conflua-remote`、`conflua-storage`、`conflua-gate`、`conflua-cli`、`conflua-runtimes`、`conflua-desktop-runtime`），删除已失效的 `dead_code` / `clippy::*` 抑制项，仅保留存在明确合理理由的声明并附简短说明；核查跨层错误映射是否清晰使用 `thiserror` / `DomainError` 且无重复冗余转换；
   - **Workspace 依赖统一与 `cargo tree -d` 审计（`D03`）**：将目前散落在子 crate 中重复/独立声明的直接依赖统一收口到根目录 `Cargo.toml` 的 `[workspace.dependencies]`，包括：
     - `crates/conflua-gate/Cargo.toml` 的 9 项非 workspace 依赖（`http`、`http-body-util`、`hyper`、`hyper-util`、`ipnet`、`rustls-pki-types`、`subtle`、`tokio-rustls`、`tower-service`）；
     - `crates/conflua-cli/Cargo.toml` 的 `tempfile = "3"` → `tempfile.workspace = true`；
     - `desktop/Cargo.toml` 中与根工作区重合的 `serde`、`serde_json`、`url` → `*.workspace = true`（保留 `tauri*` 与 `windows-sys` 在 `desktop/Cargo.toml` 内，确保 `gate/Dockerfile*` 的 `desktop/Cargo.toml` stub 工作区解析不受影响）；
     - 不强行破坏性升级上游传递依赖锁死的分叉（如 `base64`/`getrandom`/`sha2`/`syn`/`webpki-roots`），在 `T03` 与验证文档中如实记录 `cargo tree --workspace -d --depth 1 --locked` 审计明细。
3. **全仓文档终版收敛与全栈终局验收（`A03` / `A04`）**：
   - 将所有仍停留在 Python / sidecar / Go 口径的活跃工程与用户文档统一收敛为 **100% 纯 Rust 核心业务 + Tauri 2 单进程原生架构**：
     - `docs/design/backend-architecture.md`：按当前 12 个 Rust crate + `desktop/` Workspace 实际结构与调用链完整重写（保留原文档定位：聚焦本项目真实结构边界与调用链，不复制通用教条）；
     - `docs/guide/tsid-primary-keys.md`：更新运行形态为 Rust `conflua-domain::tsid`、`conflua-server`（`make webapi`）与单进程 Tauri 2 桌面端（历史 SQLite 压力测试数据明确标注为历史基准样本，不虚构新压测数字）；
     - `docs/guide/macos-signing-release.md`：更新原 `src/conflua/bootstrap/config.py` 引用为 Rust `crates/conflua-domain/src/config.rs`；
     - `help/content/getting-started/install.md` 与 `help/content/en/getting-started/install.md`：更新 Windows x64 描述，去除过期的 “Python sidecar”，改为单进程内置 Rust 后端；
     - `docs/design/20270101-rust-tauri-phase2-roadmap.md`：增补完工状态总览与实测终局指标（不编造未测数字）；
     - 核查 `README.md`、`README.en.md`、`desktop/README.md`、`docs/guide/` 与本轮全部文档的 Markdown 相对链接 0 断链、0 宿主机个人绝对路径泄露。

## Task decomposition / 子任务拆分与依赖

按 `T01` → `T02` → `T03` → `T04` 顺序串联推进（每步完成后立即跑通全工作区编译、单测与 `clippy -D warnings` 再进入下一步）：

| 子任务 ID | 子任务文档 | 直接前置 | 可写文件边界 | 核心验收焦点 |
| --- | --- | --- | --- | --- |
| `T01` | [T01-storage-repo-decomposition.md](../task/20270101-rust-core-architecture-debt-cleanup/T01-storage-repo-decomposition.md) | 无 | `crates/conflua-storage/src/repo/**` | 拆解 `messages.rs`（7,843 行）、`rooms.rs`（3,876 行）、`member_ops.rs`（3,417 行）；生产子文件均 ≤ 1,200 行；零 SQL/事务/签名变更 |
| `T02` | [T02-http-and-runtimes-decomposition.md](../task/20270101-rust-core-architecture-debt-cleanup/T02-http-and-runtimes-decomposition.md) | `T01` | `crates/conflua-http/src/routes/**`、`crates/conflua-http/src/runtime_adapter*`、`crates/conflua-runtimes/src/{codex,acp,manager}*` | 拆解 `routes/members/mod.rs`（5,985）、`routes/rooms.rs`（4,972）、`routes/messages.rs`（3,222）、`runtime_adapter.rs`（3,904）、`codex/adapter.rs`（4,409）、`manager.rs`（3,501）、`acp/adapter.rs`（3,095）；生产子文件均 ≤ 1,200 行；零契约/并发行为变更 |
| `T03` | [T03-dead-code-errors-and-deps-cleanup.md](../task/20270101-rust-core-architecture-debt-cleanup/T03-dead-code-errors-and-deps-cleanup.md) | `T02` | `Cargo.toml`、`Cargo.lock`、`crates/*/Cargo.toml`、`desktop/Cargo.toml`、`crates/conflua-domain/src/{lib.rs,sidecar.rs,desktop_shell.rs}`、`crates/conflua-desktop-runtime/src/**`、少量冗余 `#[allow]` 清理点 | 删除 `sidecar.rs` 并迁出 5 项桌面壳模型至 `desktop_shell.rs`；清理无用 `#[allow]`；统一直接依赖至 `[workspace.dependencies]` 并记录 `cargo tree -d` 审计 |
| `T04` | [T04-docs-convergence-and-final-acceptance.md](../task/20270101-rust-core-architecture-debt-cleanup/T04-docs-convergence-and-final-acceptance.md) | `T03` | `docs/design/backend-architecture.md`、`docs/design/20270101-rust-tauri-phase2-roadmap.md`、`docs/guide/{tsid-primary-keys,macos-signing-release}.md`、`help/content/{,en/}getting-started/install.md`、`README*.md`、`desktop/README.md` | 架构/用户文档 100% 统一为纯 Rust + Tauri 2 单进程口径；0 断链、0 个人路径；全栈终局门禁与隔离 `HOME` 打包冒烟全绿 |

## Checks and review / 检查与审查记录

- **阶段性检查（每完成一个子任务必跑）**：
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --locked`
- **终局全栈检查（`T04` 完成且合流后必跑，均在 `conflua-rust-phase2` worktree 根目录执行）**：
  - `make check`
  - `make test`
  - `make gate-test`
  - `make gate-build` + `otool -L build/gate`
  - `cargo build -p conflua-cli -p conflua-server -p conflua-gate --locked && uv run --locked --no-sync pytest tests/contract -v`
  - 隔离 `HOME` / `USERPROFILE` 下执行 `make desktop-build` 与 `make desktop-smoke`（**严禁传入 `restart=1` / `--restart` 或触碰系统已安装 `/Applications/Conflua.app`**）
  - 核查：全部 10 处目标模块拆解前后行数对照、生产子文件均 ≤ 1,200 行、零 `sidecar.rs` 引用、`cargo tree --workspace -d --depth 1 --locked` 如实归档、修改文档 0 断链与 0 个人绝对路径泄露、主仓洁净、`git diff --check` 零告警。

## Risks and rollback / 风险与回退

- **条件编译遗漏风险**：`conflua-runtimes` 与 `conflua-desktop-runtime` 含 `#[cfg(windows)]` / `#[cfg(unix)]` 分支，拆解后须通过 `cargo clippy --workspace --all-targets -- -D warnings` 与全量测试核对平台条件编译代码路径完整性；
- **容器 stub 回归风险**：`desktop/Cargo.toml` 改为继承 `serde`/`serde_json`/`url` 后，需保持 `desktop/Cargo.toml` 可被根目录 `Dockerfile*` 与 `gate/Dockerfile*` 的 stub 模式无误解析；
- **回退策略**：本 Flow 严格位于独立 worktree 分支 `conflua/rust-phase2` 且按单任务提交，若某子任务出现契约回归可直接回退该子任务改动而不影响已提交的 `Flow 1.1`–`3.3`。
