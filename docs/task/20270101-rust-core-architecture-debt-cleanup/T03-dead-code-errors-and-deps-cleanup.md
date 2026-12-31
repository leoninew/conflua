# Task / 子任务 T03：dead-code-errors-and-deps-cleanup

最后修改时间: 2027-01-01 04:00:00

## Review status / 审查状态

Accepted

## Parent plan / 所属总计划

- 总计划：[20270101-rust-core-architecture-debt-cleanup.md](../../plan/20270101-rust-core-architecture-debt-cleanup.md)（`Accepted`）
- 直接前置依赖：`T02`
- 验收标准映射：`A02`、`D03`

## Goal and file boundaries / 目标与文件边界

清理 Phase I/II 过渡期遗留的废弃 `sidecar` 模块与冗余 `#[allow(...)]` 抑制项，核验错误边界一致性，并将工作区各子 crate 零散声明的直接依赖统一收口至根 `Cargo.toml` 的 `[workspace.dependencies]`，同时记录完整的 `cargo tree --workspace -d --depth 1 --locked` 依赖审计结论。

- **允许修改范围**：
  - `crates/conflua-domain/src/{lib.rs,sidecar.rs,desktop_shell.rs}`
  - `crates/conflua-desktop-runtime/src/**`（更新 import 路径及过期的 "flat sidecar layout" 注释）
  - `Cargo.toml`、`Cargo.lock`、`crates/conflua-gate/Cargo.toml`、`crates/conflua-cli/Cargo.toml`、`desktop/Cargo.toml`（以及经扫描确认存在冗余 `#[allow(...)]` 或可收敛错误转换的 `crates/**` 局部代码）
- **禁止修改**：对外 JSON 字段名（如 `WindowGeometry` 的 `camelCase` 字段）、`shell_messages` 的 8 个本地化键及中英文文案、上游传递依赖强行 patch/fork。

## Detailed execution items / 实施清单

1. **移除 `crates/conflua-domain/src/sidecar.rs` 并迁出活跃桌面壳定义**：
   - 新建 `crates/conflua-domain/src/desktop_shell.rs`，仅迁移仍在活跃使用的 5 项符号及其必需常量与单测：`WindowGeometry`（含 `DEFAULT_WINDOW_WIDTH`/`DEFAULT_WINDOW_HEIGHT`/`MIN_WINDOW_WIDTH`/`MIN_WINDOW_HEIGHT`）、`DEFAULT_BACKGROUND_COLOR`、`DEFAULT_LANGUAGE`、`DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS`、`shell_messages`；
   - 在 `crates/conflua-domain/src/lib.rs` 将 `pub mod sidecar;` 替换为 `pub mod desktop_shell;`；
   - 更新 `crates/conflua-desktop-runtime/src/lib.rs` 使用 `conflua_domain::desktop_shell::{...}`，清理 `crates/conflua-desktop-runtime/src/resources.rs` 等处陈旧的 "sidecar" 注释表述；
   - 彻底删除 `crates/conflua-domain/src/sidecar.rs`（同步清除已无调用者的 `SidecarEvent`、`ReadyPayload`、`ErrorPayload`、`DEFAULT_CLOSE_BEHAVIOR`）；
   - 全仓核验 `crates/` 与 `desktop/` 零 `conflua_domain::sidecar` / `SidecarEvent` / `ReadyPayload` / `ErrorPayload`（与 `conflua-protocol::AuthErrorPayload`、`WsErrorPayload` 区分）。
2. **清理冗余 `#[allow(...)]` 与错误收敛审计**：
   - 逐一复核 `crates/` 与 `desktop/` 中现存 `#[allow(...)]`（含 `conflua-remote`、`conflua-storage`、`conflua-gate`、`conflua-cli`、`conflua-runtimes`、`conflua-desktop-runtime`、`conflua-desktop-host`）：移除不再触发 lint 的过期属性；确需保留者（如平台条件分支或协议兼容参数）保持最小作用范围；
   - 核查各 crate 错误类型（`DomainError` / `StorageError` / `RuntimeError` / `GateError` 等）的 `From` / `thiserror` 边界转换，移除未使用的变体或死代码转换分支，确保对外 HTTP 状态码与 `error.code` 100% 不变。
3. **统一 Workspace 直接依赖与 `cargo tree -d` 审计（`D03`）**：
   - 根目录 `Cargo.toml` `[workspace.dependencies]` 新增并统一：
     - `http = "1"`
     - `http-body-util = "0.1"`
     - `hyper = { version = "1", features = ["server", "http1", "http2"] }`
     - `hyper-util = { version = "0.1", features = ["server-auto", "tokio", "http1", "http2"] }`
     - `ipnet = "2"`
     - `rustls-pki-types = "1"`
     - `subtle = "2"`
     - `tokio-rustls = { version = "0.26", default-features = false, features = ["ring", "logging", "tls12"] }`
     - `tower-service = "0.3"`
   - `crates/conflua-gate/Cargo.toml` 上述 9 项切为 `*.workspace = true`；
   - `crates/conflua-cli/Cargo.toml` 的 `tempfile = "3"` 切为 `tempfile.workspace = true`；
   - `desktop/Cargo.toml` 的 `serde`、`serde_json`、`url` 切为 `*.workspace = true`（`tauri*` 与 `windows-sys` 留在 `desktop/Cargo.toml`）；
   - 验证 `Cargo.lock` 保持锁定一致（如无锁文件变化则不引入额外版本变动）；模拟核验 `gate/Dockerfile*` 的 `desktop/Cargo.toml` stub 模式下 `cargo check -p conflua-gate --locked --offline` 仍通过；
   - 运行 `cargo tree --workspace -d --depth 1 --locked`，记录前后对比及上游传递依赖版本分叉说明（遵循 `D03` 不强行做破坏性主版本升级）。

## Checks / 验证命令

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo tree --workspace -d --depth 1 --locked
```

## Implementation record / 实施记录

- **废弃 `sidecar.rs` 清零与 `desktop_shell.rs` 迁出**：
  - 新增 `crates/conflua-domain/src/desktop_shell.rs`，迁移 5 项活跃桌面壳符号及必需常量与单测：`WindowGeometry`（含 4 项宽高默认值常量）、`DEFAULT_BACKGROUND_COLOR`、`DEFAULT_LANGUAGE`、`DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS`、`shell_messages`（完整保留 8 个中英本地化键与文案）；
  - 更新 `crates/conflua-domain/src/lib.rs`（`pub mod desktop_shell;` 替换 `pub mod sidecar;`）与 `crates/conflua-desktop-runtime/src/lib.rs` 导入路径，同步修正 `crates/conflua-desktop-runtime/src/resources.rs` 中过期的 `flat sidecar layout` 注释；
  - 彻底删除 `crates/conflua-domain/src/sidecar.rs`（同步清除已无调用者的 `SidecarEvent`、`ReadyPayload`、`ErrorPayload`、`DEFAULT_CLOSE_BEHAVIOR`），全仓核验零 `conflua_domain::sidecar` / `SidecarEvent` / `ReadyPayload` / `ErrorPayload` 残留。
- **冗余 `#[allow(...)]` 与错误边界审计**：
  - 删除 `crates/conflua-http/src/routes/members/tests.rs` 中失效的 `#[allow(unused_imports)] use super::sessions::*;`；
  - 为 `crates/conflua-cli/src/local/mod.rs::StdioRpcError` 补齐标准 `fmt::Display` 与 `std::error::Error` 实现，消除原 `#[allow(dead_code)]`；
  - 清理 `crates/conflua-runtimes/src/acp/adapter/worker.rs` 重复文档注释，并为通知写/测试读字段 `available_commands` 的 `#[allow(dead_code)]` 补充最小化原因说明；
  - 核查全仓 `thiserror::Error` 枚举与剩余 `#[allow(deprecated)]`（`rustls::crypto::ring::default_provider()` 锁定纯 Rust `ring` 所必需）及 `#[allow(clippy::too_many_arguments)]` / `#[allow(clippy::result_large_err)]`，确认无失效项且对外错误码/状态码 100% 不变。
- **Workspace 直接依赖统一与 Dockerfile Stub 核验**：
  - 根 `Cargo.toml` `[workspace.dependencies]` 新增统一 9 项共享依赖（`http`、`http-body-util`、`hyper`、`hyper-util`、`ipnet`、`rustls-pki-types`、`subtle`、`tokio-rustls`、`tower-service`），`crates/conflua-gate/Cargo.toml` 全部 9 项、`crates/conflua-cli/Cargo.toml` 的 `tempfile` 与 `desktop/Cargo.toml` 的 `serde`/`serde_json`/`url` 全部切换为 `*.workspace = true`（`tauri*` 与 `windows-sys` 按计划保留于 `desktop/Cargo.toml`）；
  - 全仓 12 个 `crates/*/Cargo.toml` 已实现 **0 处非 workspace 直接依赖**，且 `Cargo.lock` 保持零额外版本变动；
  - 独立临时目录模拟 `gate/Dockerfile*` 的 `desktop/Cargo.toml` + `desktop/src/main.rs` stub 模式执行 `cargo check -p conflua-gate --locked --offline` 通过（`STUB_CHECK_OK`）。
- **`cargo tree --workspace -d --depth 1 --locked` 审计明细（遵循 `D03` 不强行做上游破坏性升级）**：
  - **多主/次版本分叉（均由上游第三方传递依赖锁死）**：
    - `base64`（`0.21.7` / `0.22.1` / `0.23.1`：由 `sqlx` / workspace / `tauri` 系各自传递拉入）；
    - `getrandom`（`0.2.17` / `0.3.4` / `0.4.4`）、`rand`（`0.8.8` / `0.9.5`）、`rand_core`（`0.6.4` / `0.9.5`）、`rand_chacha`（`0.3.1` / `0.9.0`）；
    - `digest`（`0.10.7` / `0.11.3`）、`sha2`（`0.10.9` / `0.11.3`）、`crypto-common`（`0.1.7` / `0.2.2`）、`block-buffer`（`0.10.4` / `0.12.3`）、`cpufeatures`（`0.2.17` / `0.3.2`）、`const-oid`（`0.9.6` / `0.10.3`）；
    - `hashbrown`（`0.12.3` / `0.15.5` / `0.17.2`）、`indexmap`（`1.9.3` / `2.15.0`）、`foldhash`（`0.1.5` / `0.2.0`）、`miniz_oxide`（`0.8.9` / `0.9.1`）；
    - `syn`（`2.0.119` / `3.0.12`：`tauri-codegen`/`schemars` 依赖 `2.x`，`tokio-macros`/`serde_derive`/`thiserror-impl` 依赖 `3.x`）；
    - `webpki-roots`（`0.26.11` / `1.0.12`：`sqlx-core` 与 `tokio-tungstenite` 依赖 `0.26` 兼容桥接层至 `1.0`）。
  - **同版本因 host/target 或 feature 集合不同在树中出现两次**：`bitflags 2.13.2`、`byteorder 1.5.1`、`fastrand 2.5.0`、`libc 0.2.192`、`log 0.4.35`、`objc2 0.6.5`、`objc2-foundation 0.3.2`、`serde 1.0.230`、`serde_core 1.0.230`、`serde_json 1.0.157`、`smallvec 1.16.7`、`stable_deref_trait 1.2.1`、`tauri-utils 2.10.4`、`time 0.3.55`、`typenum 1.20.1`、`uuid 1.30.0`。
- **实跑验证**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`、stub `cargo check -p conflua-gate --locked --offline` 全绿通过。
