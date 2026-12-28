# Task / 子任务 T03：poc-acceptance-and-benchmark

最后修改时间: 2026-12-28 10:53:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-backend-foundation-poc.md](../../intent/20261228-rust-backend-foundation-poc.md)、[20261228-rust-backend-foundation-poc.md](../../plan/20261228-rust-backend-foundation-poc.md)（修订 1）。
- 交付目标与验收：待 `T01`、`T02` 全部交付合流后，独立审查真实 diff、双端运行黑盒契约测试与基准脚本、评估 `sqlx` 选型与依赖重复情况，落盘 `docs/verification/20261228-rust-backend-foundation-poc.md` 并给出明确 Go/No-Go 结论（覆盖 `A01`–`A04`）。
- 可写范围与前置依赖：前置依赖 `T01`、`T02`。可写路径限定为：`docs/verification/20261228-rust-backend-foundation-poc.md` 与本任务文档（不直接改代码，检出缺陷按 P0/P1/P2 分级回报主责）。
- 实施步骤与检查入口：
  1. 审查 `git diff c0309a96 --stat` 与关键源码，核对 `src/conflua/**`、`web/**`、`desktop/src/**`、`migrations/**` 零业务改动与边界合规。
  2. 运行全仓质量门禁：`make check`、`make test`、`git diff --check`。
  3. 双端实跑黑盒契约套件：`pytest tests/contract`（Python 后端）与 `CONFLUA_CONTRACT_CMD=.../target/release/conflua-cli pytest tests/contract`（Rust PoC）。
  4. 运行 `cargo build --release -p conflua-cli --locked`（记录冷/增量编译耗时）、`cargo tree -d`（检查大依赖重复）与 `uv run --locked --no-sync python scripts/bench_rust_poc.py`，记录量化基准对照数据与 WAL 并发压测结果。
  5. 落盘 `docs/verification/20261228-rust-backend-foundation-poc.md`（标清本机 macOS arm64 实测证据、Windows x64 待补验项与 Go/No-Go 结论）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `c0309a96`）；验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），`rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`；未修改任何代码，未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - 独立落盘完整验收与基准报告：[20261228-rust-backend-foundation-poc.md](../../verification/20261228-rust-backend-foundation-poc.md)（逐条覆盖 `A01`–`A04`，已明确 `Q01`–`Q03` 技术决议与 **Go** 结论）。
  - 真实 diff 审计确认 `src/conflua/**`、`web/**`、`desktop/src/**`、`migrations/**`、`packaging/**` 零变动，无私人绝对路径或凭据泄露；`migrations/{sqlite,postgresql}/versions/*.py` 全部 8 组 revision ID 与 `crates/conflua-storage/src/migrations.rs` 逐字对齐。
  - 检出 0 个 P0/P1，检出 2 个非阻塞 P2 改进项：`crates/conflua-domain/src/lib.rs:20` 硬编码版本号断言（升版时将导致 `cargo test` 失败）、`crates/conflua-cli/src/desktop_host.rs:301` 非 Unix 平台 `is_process_alive` 占位实现（Stage 5 切流前补齐 Win32 实现）。
- 检查结果：
  - `git diff --check`：通过（exit 0）。
  - `make check`：全绿（exit 0；含 Python `mypy`/`ruff`、Web `vue-tsc`/`eslint`/`prettier`、Rust `cargo fmt --all --check` & `cargo clippy --workspace --all-targets -- -D warnings`）。
  - `make test`：
    - Python `tests/unit` + `scripts/test_agent.py`：`1696 passed, 2 skipped, 1 failed`（唯一失败为基线既有无关用例 `tests/unit/bootstrap/desktop/host/test_shell_actions.py:466`）；`tests/unit/packaging` `144/144 passed`。
    - Web `pnpm run test`：`194/195 files passed (1275/1276 tests)`（唯一失败为基线既有无关用例 `web/tests/domains/workspace/mobileWorkspaceViewer.test.ts:350`）。
    - Rust `cargo test --workspace --locked`：`73/73 passed`（`conflua-desktop` 47、`conflua-storage` 11、`conflua-domain` 8、`conflua-cli` 7；SQLite WAL 16×25 并发写入 `0.17s` 通过）。
  - 双端黑盒契约对拍：Python `tests/contract` **7/7 passed**（`27.52s`）；Rust PoC（`CONFLUA_CONTRACT_CMD=$PWD/target/release/conflua-cli CONFLUA_CONTRACT_POC=1`）**7/7 passed**（`2.79s`）。
  - 编译、动态库与依赖树：`target/release/conflua-cli` 体积 `7.95 MiB`（`8,340,400 bytes`）；热缓存 `0.60s`、release 增量重编 `40.64s`（含 `lto="thin"`）、dev 增量重编 `1.21s`；`otool -L` 仅链接 4 个 macOS 系统库；`cargo tree -d` 确认全 workspace 核心重型依赖（`tokio`/`rustls`/`ring`/`hyper`/`http`/`sqlx`/`axum`/`url`/`tower`/`reqwest`）零版本冲突。
  - 双端量化基准实测（`scripts/bench_rust_poc.py --warmup 1 --runs 5`）：`--version` `557.43 ms` → **`6.64 ms`**（`83.95x`）、离线 `migrate` `1744.09 ms` → **`13.40 ms`**（`130.16x`）、`mcp` 握手 `949.13 ms` → **`6.46 ms`**（`146.92x`）、`desktop-host` 就绪 `1054.57 ms` → **`8.41 ms`**（`125.39x`）、空载 RSS `248.88 MiB` → **`7.95 MiB`**（`31.31x`）。
- 风险与阻塞：无阻断项（**Go**）。本机为 macOS arm64 且无本地 PostgreSQL 实例，Windows x64 实机验证与 PostgreSQL 在线迁移实测已在验证报告中明确标注为待补验项。
