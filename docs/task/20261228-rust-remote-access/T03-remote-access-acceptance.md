# Task / 子任务 T03：remote-access-acceptance

最后修改时间: 2026-12-28 12:17:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-remote-access.md](../../intent/20261228-rust-remote-access.md)、[20261228-rust-remote-access.md](../../plan/20261228-rust-remote-access.md)（修订 1）。
- 交付目标与验收：独立审查 Stage 3 真实 diff、全仓门禁、存量 `device.json`/`remote_access.db` 兼容与真实 Go `gate` 隧道端到端互通实测、`otool -L` 零 OpenSSL 核验，落盘 `docs/verification/20261228-rust-remote-access.md`（覆盖 `A01`–`A04`）。
- 可写范围与前置依赖：前置依赖 `T01`、`T02`。仅可写 `docs/verification/20261228-rust-remote-access.md` 与本任务文档。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `a700f067`）；验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），`rustc 1.98.1` / `cargo 1.98.1`，Go 工具链可用，Python `3.12.10`；未修改代码，未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - 独立落盘 Stage 3 验收报告：[20261228-rust-remote-access.md](../../verification/20261228-rust-remote-access.md)（结论：**Accepted**）。
  - 真实 diff 审计确认 `src/conflua/**`、`web/**`、`desktop/**`、`gate/**`、`migrations/**`、`packaging/**` 零改动，无私人路径或私钥/凭据泄露；独立抽查确认纯 Rust `p256` ECDSA、Go `gate` `!BBIH` 帧与 `stream_mux` 背压流控、`/local/*` 纵深 `reject_remote_local_access` 守卫与 `RemotePeerProxy` 防穿越/`401` 自动标撤权均符合契约。
- 检查结果：
  - `git diff --check`、`make check`、`cargo test --workspace --locked`（**171 passed, 0 failed**，含 `conflua-remote` 7/7）全绿。
  - `cargo build --release -p conflua-server -p conflua-cli --locked`：`conflua-server` `19.16 MiB`（`20,088,208 bytes`）、`conflua-cli` `21.56 MiB`（`22,611,472 bytes`）；`otool -L` 仅链接 5 个 macOS 系统库（零 OpenSSL/外部动态库）；`cargo tree -d --depth 0` 核心重型 crate 零多版本冲突且零 `openssl`/`aws-lc`。
  - `tests/contract/test_remote_access_parity.py` 双端对拍：**Python 3/3 passed**、**Rust→Rust 3/3 passed**（全量 Rust→Rust 25/25 `9.99s`），覆盖真实编译 Go `gate` 配对/代理/撤权及 Python 预置 `device.json`/`remote_access.db` 无缝直开；额外实测确认远端经 Go `gate` 访问 `/local/*` 不可触达后端管理面。
- 风险与阻塞：无阻塞项。Windows x64 实机多网卡发现与跨机穿梭实测列为环境受限待补验项。
