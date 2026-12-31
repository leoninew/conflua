# Task / 子任务 T04：cli-mcp-acceptance

最后修改时间: 2026-12-28 11:14:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-cli-and-mcp.md](../../intent/20261228-rust-cli-and-mcp.md)、[20261228-rust-cli-and-mcp.md](../../plan/20261228-rust-cli-and-mcp.md)（修订 1）。
- 交付目标与验收：待 `T01`–`T03` 全部合流后，独立审查真实 diff、全仓门禁、双端全量 CLI + 55 MCP 黑盒对拍与冷启/体积基准，落盘 `docs/verification/20261228-rust-cli-and-mcp.md`（覆盖 `A01`–`A04`）。
- 可写范围与前置依赖：前置依赖 `T01`、`T02`、`T03`。仅可写 `docs/verification/20261228-rust-cli-and-mcp.md` 与本任务文档。
- 实施步骤与检查入口：
  1. 审查 `git diff 386e3ada --stat` 与关键源码，确认 `src/conflua/**`、`web/**`、`desktop/src/**`、`migrations/**` 零业务改动、零个人路径/凭据泄露；
  2. 跑通 `make check`、`cargo test --workspace --locked`、`cargo build --release -p conflua-cli --locked`、`cargo tree -d`、`git diff --check`；
  3. 双端实跑全量 `tests/contract/`（不设 `CONFLUA_CONTRACT_POC`）：Python CLI 与 Rust `target/release/conflua-cli` 均 100% 全绿；
  4. 实跑 `scripts/bench_rust_poc.py --rust-bin "$PWD/target/release/conflua-cli" --warmup 1 --runs 5`，核验 `--version` 与全量 55 工具 `mcp` 握手均 `< 20 ms` 及二进制体积可控；
  5. 落盘 `docs/verification/20261228-rust-cli-and-mcp.md` 并汇报 `@产品`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `386e3ada`）；验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），`rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`；未修改代码，未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - 独立落盘完整验收报告：[20261228-rust-cli-and-mcp.md](../../verification/20261228-rust-cli-and-mcp.md)（逐条核验 `A01`–`A04`，结论 **Accepted**）。
  - 真实 diff 审计确认 `src/conflua/**`、`web/**`、`desktop/src/**`、`migrations/**`、`packaging/**` 零变动，无私人绝对路径或凭据泄露；抽查确认 `reqwest` 零 OpenSSL、`ConfluaClient` URL/防重定向/超时/退出码映射、`local/worktree` 校验及 55 工具 MCP `dispatch` / `stdout` 纯净度均符合契约。
  - 检出 0 个 P0/P1；记录 2 项非阻塞 P2 建议（`tests/contract/test_mcp_stdio.py:113-117` 升级深层 `inputSchema` 校验防静态 `catalog.json` 漂移；后续阶段逐步扩充其余 40 工具端到端 `tools/call` 用例）。
- 检查结果：
  - `git diff --check`：通过（exit 0）。
  - `make check`：全绿（exit 0；Python `mypy`/`ruff`、Web `vue-tsc`/`eslint`/`prettier`、Rust `fmt`/`clippy -D warnings` 全部通过）。
  - `cargo test --workspace --locked`：通过（exit 0：**90 passed, 0 failed**：`conflua-cli` 24、`conflua-desktop` 47、`conflua-domain` 8、`conflua-storage` 11）。
  - 双端全量黑盒契约测试（**不设 `CONFLUA_CONTRACT_POC`**）：Python CLI **13/13 passed**（`16.55s`）；Rust CLI **13/13 passed**（`5.04s`）。
  - Python vs Rust 实时全量 55 工具 `initialize` + `tools/list` 深度 JSON diff：**0 diffs**（`instructions`、`capabilities` 及 55 工具完整定义字节级一致）。
  - 体积、动态库与依赖树：`target/release/conflua-cli` 体积 **`10.70 MiB`**（`11,216,736 bytes`）；`otool -L` 仅链接 5 个 macOS 系统库（零 OpenSSL/外部动态库）；`cargo tree -d` 确认全 workspace 核心重型 crate 零版本冲突且零 `openssl`/`aws-lc`。
  - 量化基准（`scripts/bench_rust_poc.py --warmup 1 --runs 5`，`Darwin arm64`）：`--version` `176.59 ms` → **`5.71 ms`**（`30.93x`，`< 20 ms`）、离线 `migrate` `557.17 ms` → **`10.75 ms`**（`51.83x`）、全量 55 工具 `mcp` 握手 `463.91 ms` → **`6.89 ms`**（`67.33x`，`< 20 ms`）、`desktop-host` 就绪 `1015.78 ms` → **`8.84 ms`**（`114.91x`）、空载 RSS `248.41 MiB` → **`9.14 MiB`**（`27.18x`）。
- 风险与阻塞：无阻断项。Windows x64 实机验证（含 PE subsystem = 3、`worktree`/`codex`/`agy` 与冷启体积基准）与 PostgreSQL 在线迁移实测因本机环境限制列为待补验项。
