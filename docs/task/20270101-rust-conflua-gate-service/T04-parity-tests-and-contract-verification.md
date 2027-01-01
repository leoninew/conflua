# Task / 子任务 T04：parity-tests-and-contract-verification

最后修改时间: 2027-01-01 03:05:00

## Review status / 审查状态

Accepted

## Parent plan / 所属计划

- 总计划：[20270101-rust-conflua-gate-service.md](../../plan/20270101-rust-conflua-gate-service.md)
- 意图文档：[20270101-rust-conflua-gate-service.md](../../intent/20270101-rust-conflua-gate-service.md)
- 直接前置依赖：`T03`

## Scope / 范围与可写文件

- `crates/conflua-gate/tests/*.rs`
- `tests/contract/test_remote_access_parity.py`

## Implementation requirements / 实施要点

1. 对标 `gate/internal/server/integration_test.go` 在 `crates/conflua-gate/tests/` 补全端到端集成与并发竞态测试（覆盖全部 37 项 Go 测试场景，包含慢消费者窗口背压、多代接管、设备认证全流程、WS 双向流与吊销 4401、直连 TLS 自签证书握手以及与 Go 格式 `instances.json` 跨读写兼容）；
2. 扩展 `tests/contract/test_remote_access_parity.py` 的 `gate_binary` fixture：当设置 `CONFLUA_GATE_BIN` 环境变量时直接使用指定网关二进制（无需 Go 工具链），未设置时保持原样编译运行 Go `gate`；
3. 分别以 Go `gate` 与 Rust `conflua-gate` 执行黑盒端到端对拍，并跑通全仓门禁、依赖树洁净核验与原 Go `make gate-test`。

## Checks / 验收检查

- `cargo tree -p conflua-gate --locked`（零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`tauri`/`openssl`）
- `cargo test -p conflua-gate --locked`
- `make check`、`make test`、`make gate-test`
- 双实现 `pytest tests/contract/test_remote_access_parity.py -v`（Go 与 Rust 均 100% 全绿）
- `git status --short gate/` 为空，主仓洁净，`git diff --check` 零告警。
