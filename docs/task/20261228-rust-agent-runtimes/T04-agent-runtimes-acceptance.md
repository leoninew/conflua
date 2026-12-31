# Task / 子任务 T04：agent-runtimes-acceptance

最后修改时间: 2026-12-28 12:24:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-agent-runtimes.md](../../intent/20261228-rust-agent-runtimes.md)、[20261228-rust-agent-runtimes.md](../../plan/20261228-rust-agent-runtimes.md)（修订 1）。
- 交付目标与验收：独立审查 Stage 4 真实 diff、全仓门禁、桩进程多 Agent 协作回合、活动流/终端缓冲、安装检测、无孤儿进程与并发 `seq` 原子性实测，落盘 `docs/verification/20261228-rust-agent-runtimes.md`（覆盖 `A01`–`A04`）。
- 可写范围与前置依赖：前置依赖 `T01`–`T03`。仅可写 `docs/verification/20261228-rust-agent-runtimes.md` 与本任务文档。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `a700f067`）；验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），`rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`；未修改代码，未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - 独立验收报告已完成二轮闭环并落盘：[20261228-rust-agent-runtimes.md](../../verification/20261228-rust-agent-runtimes.md)（结论：**Accepted**）。
  - **审查闭环**：首轮检出的 P1-1（`crates/conflua-runtimes/src/agent_setup/runner.rs` 阻塞式读管道与进程组缺失）与 P1-2（`crates/conflua-http/src/routes/messages.rs` 未过滤未绑定 Agent 接收成员 + `tests/contract/test_runtimes_parity.py` Python 端 422 失败）均已由 `Rust开发-1` 修复并经本轮独立复验闭环通过。
- 检查结果：
  - 真实 diff 审计确认 `src/conflua/**`、`web/**`、`desktop/**`、`gate/**`、`migrations/**`、`packaging/**` 持续零改动；`git diff --check`、`ruff`/`format`/`mypy`（`tests/contract` 10 文件）、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。
  - `cargo test --workspace --locked`：**172 passed, 0 failed**（`conflua-runtimes` 增至 31 passed，含新增超时流式日志与孙进程终止单测）。
  - `cargo build --release -p conflua-server -p conflua-cli --locked`：`conflua-server` `19.17 MiB`（`20,105,136 bytes`）、`conflua-cli` `21.56 MiB`（`22,611,840 bytes`）；`otool -L` 零 OpenSSL/外部动态库，`cargo tree -d` 核心大依赖零冲突。
  - 双端全量 25 条契约测试（零 ignore）：Python 端 **25/25 passed（25.84s）**、Rust → Rust 端 **25/25 passed（9.15s）**。
- 风险与阻塞：无阻塞项。剩余 2 项非阻塞 P2 观察项（`test_runtimes_parity.py:331-342` Python 端跳过 Rust 扩展 SSE 别名、`PresenceRunner` 待 Stage 5 前接入真实刷新器）及 Windows x64 / 真实 4 家在线 CLI 联调已留痕。
