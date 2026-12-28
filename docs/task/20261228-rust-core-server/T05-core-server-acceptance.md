# Task / 子任务 T05：core-server-acceptance

最后修改时间: 2026-12-28 11:46:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-core-server.md](../../intent/20261228-rust-core-server.md)、[20261228-rust-core-server.md](../../plan/20261228-rust-core-server.md)（修订 1）。
- 交付目标与验收：待 `T01`–`T04` 全部合流后，独立审查真实 diff、全仓门禁、旧库直开实测、Python vs Rust 核心服务端全量黑盒对拍（含 Rust CLI/MCP 直连 Rust 服务端！），落盘 `docs/verification/20261228-rust-core-server.md`（覆盖 `A01`–`A04`）。
- 可写范围与前置依赖：前置依赖 `T01`–`T04`。仅可写 `docs/verification/20261228-rust-core-server.md` 与本任务文档。
- 实施步骤与检查入口：
  1. 审查 `git diff 2bac52f1 --stat` 与安全关键点（`workspace_files` 路径穿越拦截、`/local/desktop/*` 四重守卫、SQLite/PG 迁移与旧库直开、零个人路径/凭据泄露、`src/conflua/**`/`web/**`/`desktop/src/**` 零业务改动）。
  2. 运行 `make check`、`cargo test --workspace --locked`、`cargo build --release -p conflua-server -p conflua-cli --locked`、`otool -L`、`cargo tree -d`、`git diff --check`。
  3. 三维黑盒对拍实测：
     - Python CLI/MCP → Python Server（基准全绿）
     - Rust CLI/MCP → Python Server（兼容全绿）
     - Rust CLI/MCP → **Rust Server (`conflua-server` / `conflua-cli desktop-host`)**（纯 Rust 端到端全绿！）
  4. 实测用 Python 创建的真实 SQLite `conflua.db`（含房间/频道/消息/任务数据）交给 Rust `conflua-server` 直接打开读写无损。
  5. 落盘 `docs/verification/20261228-rust-core-server.md` 并汇报 `@产品`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `2bac52f1`）；验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），`rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`；未修改代码，未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - 独立验收报告已完成二轮闭环并落盘：[20261228-rust-core-server.md](../../verification/20261228-rust-core-server.md)（结论：**Accepted**）。
  - **审查闭环**：首轮旧库直开实测检出 P1-1（`crates/conflua-http/src/routes/messages.rs` 原第 100 行 `rows.reverse()` 导致消息列表降序返回）及 P2-1/P2-3；主责已抽离 `paginate_ascending_window` 修复升序分页、补齐 `since`/`until` 透传、新增 `conflua-http` 回归单测与 `test_core_server_parity.py` 多消息 `limit=2` 升序契约断言，二轮独立复验全部闭环通过。剩余 1 项非阻塞 P2（`messages.rs` 并发 `seq` 跨事务竞态）已记入 Stage 4 前待优化项。
- 检查结果：
  - 真实 diff 审计与 4 项安全抽查（`conflua-workspace`、`conflua-http/desktop_routes.rs`、`conflua-storage/images.rs`、`conflua-desktop-host/update/archive.rs`）：全部通过；业务目录零改动，无私人路径/凭据泄露。
  - `git diff --check`、`make check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`（二轮 **133 passed, 0 failed**）全绿；`target/release/conflua-server` `12.94 MiB`（`13,564,192 bytes`）、`target/release/conflua-cli` `16.27 MiB`（`17,055,424 bytes`）；`otool -L` 零 OpenSSL/外部动态库；`cargo tree -d` 核心大依赖零冲突。
  - 三维黑盒契约对拍（19 条）：Py→Py `19 passed in 25.34s`（二轮 `test_core_server_parity.py` 6/6 `3.22s`）、Rust→Py `19 passed in 9.04s`、Rust→Rust 二轮 `19 passed in 5.47s`。
  - 旧库直开与无头 `conflua-server` 双向兼容 + 升序分页实测（Py → Rust → Py，二轮复验）：`limit=2` 升序 `[seq=2, seq=3]`、`hasMore=True`、`nextBeforeSeq=2`、翻页 `before_seq=2` 返回 `[seq=1]`、追加写入、SIGTERM `exit 0` 及切回 Python 无损读取全部通过，`alembic_version` 严守单行 `sqlite_channel_base_branch_20261215`。
- 风险与阻塞：无阻断项。Windows x64 实机与 PostgreSQL 在线实测列为环境受限待补验项。
