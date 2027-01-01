# Task / 子任务 T01：config-instances-cli

最后修改时间: 2027-01-01 03:05:00

## Review status / 审查状态

Accepted

## Parent plan / 所属计划

- 总计划：[20270101-rust-conflua-gate-service.md](../../plan/20270101-rust-conflua-gate-service.md)
- 意图文档：[20270101-rust-conflua-gate-service.md](../../intent/20270101-rust-conflua-gate-service.md)
- 直接前置依赖：无

## Scope / 范围与可写文件

- `Cargo.toml`、`Cargo.lock`、`scripts/version_calc.py`
- `crates/conflua-gate/Cargo.toml`
- `crates/conflua-gate/src/{lib,main,config,instances,http_error}.rs`

## Implementation requirements / 实施要点

1. 将 `crates/conflua-gate` 纳入 workspace 与 `scripts/version_calc.py` `WORKSPACE_PACKAGE_NAMES`，确保零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`tauri`/`openssl` 依赖；
2. 对标 `gate/internal/config/config.go` 实现 `GateConfig`、`TlsConfig`、默认值、`LoadFile`（兼容 Go `time.Duration` 纳秒整数）、`ApplyEnv`（全部 `CONFLUA_GATE_*`）、`Validate`（`direct_tls`/`trusted_proxy`/`http` 三模式与 `PairingTTL <= 180s`）、`is_trusted_peer`（CIDR/单 IP）、`is_secure_request`、`origin_allowed`（含 `X-Forwarded-Proto: wss, https`）、`client_ip`（`X-Real-Ip` 与反向遍历 `X-Forwarded-For`）；
3. 对标 `gate/internal/config/instances.go` 实现 `InstanceStore`（`OpenInstanceStore`/`NewMemoryInstanceStore`/`Reload`/`Add`/`Rotate`/`Revoke`/`List`/`HasActiveInstance`/`AuthenticateOrRegister`），100% 兼容 Go `instances.json` 格式、SHA-256 哈希、常时间比较、0600 原子落盘、TOFU 最小 16 字节密钥与 `maxInstances` 上限、结构化脱敏日志；
4. 对标 `gate/cmd/gate/main.go` 实现 `serve`（13 个参数，含 `:8443` 监听地址归一化）与 `instance <add|list|rotate|revoke>` CLI 及 JSON/TSV 输出、一致退出码（0/1/2）；实现标准 `http_error` 响应辅助（13 种 `ErrorCode` + `X-Request-Id` + `Cache-Control: no-store`）。

## Checks / 验收检查

- `cargo test -p conflua-gate --locked` 覆盖 `config_test.go` 与 `main_test.go` 全部用例（含与 Go `instances.json` 格式互操作断言）。
