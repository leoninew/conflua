# Verification / 验证：rust-conflua-gate-service

最后修改时间: 2027-01-01 03:33:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `61ed83d8`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-rust-conflua-gate-service.md)（`A01`–`A04`、`D01`–`D03`）、[总计划](../plan/20270101-rust-conflua-gate-service.md) 及 4 份子任务文档（`T01`–`T04`），逐文件对比 `crates/conflua-gate/` 与 Go `gate/` 源码并独立完成二轮全量门禁与双实现契约对拍。
- **子任务核对摘要**：
  - `T01`（`config.rs`、`instances.rs`、`main.rs`、`http_error.rs`、`tls.rs`）：**通过**。`serve` 13 参数、`:8443` 归一化、`CONFLUA_GATE_*` 覆盖、Go 纳秒 `time.Duration`、CIDR / `X-Forwarded-Proto: wss, https` / `X-Forwarded-For` 反向遍历、`instances.json` 哈希/hint/常时间比较/0600 原子写盘/TOFU/吊销锁死、纯 Rust PEM + `tokio-rustls` + `hyper-util` 直连 TLS 与 `ConnectInfo`/`DirectTlsMarker` 注入均与 Go `gate` 100% 对等。
  - `T02`（`registry/{mod,session,stream}.rs`）：**通过**。`/tunnel/v1` 握手、多代接管 4001、控制帧严格抢占数据帧、心跳超时、64 并发流、1024 收件箱溢出重置、512 KiB 窗口背压（`Notify::notified().enable()` 无丢失唤醒）与 `EarlyResponse`、`GrantRevoked` + `GrantRevokedAck` 均与 Go 100% 对等。
  - `T03`（`pairing/*`、`static_files.rs`、`server.rs`、`proxy.rs`）：**通过**。配对/设备认证、三桶限流、Unicode 128 字符截断、常时间 claim 校验与擦除、SHA-256 CSP 缓存 + Cloudflare beacon、5 安全头、`/docs/` 与门户 301/404 均与 Go 精确对等；首轮审查在 `proxy.rs` 检出的 3 项并发取消/流释放缺陷已于二轮全部闭环（见下方回归表）。
  - `T04`（41 项 Rust 测试与 `CONFLUA_GATE_BIN` 双实现对拍）：**通过**。完整覆盖原 Go `gate/` 37 项核心行为并补充 3 项并发取消/流回收回归单测；Go `gate` 与 Rust `conflua-gate` 黑盒端到端对拍全绿。
- **红线核查（全部通过）**：
  - `cargo tree -p conflua-gate --locked` 零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`conflua-http`/`conflua-desktop`/`tauri`/`openssl`/`aws-lc` 依赖；
  - `git status --short gate/` 为空，主仓库洁净，`git diff --check` 零告警；
  - `scripts/version_calc.py` 已纳入 `conflua-gate`；T8 全部文档 0 断链、0 宿主机个人绝对路径泄露。

## Round-1 Findings Closure / 首轮缺陷二轮闭环核验

| 编号 | 原级别 | 位置 | 二轮核验结果与回归证据 |
| --- | --- | --- | --- |
| #1 | Blocker | [crates/conflua-gate/src/proxy.rs](../../crates/conflua-gate/src/proxy.rs#L533-L698) | **已闭环**：`pump_proxied_ws` 已改用状态锁存型 `tokio::sync::watch::channel(false)`，双向读/写（`browser_rx.next`、`tunnel_b2p.send_data`、`stream_p2b.next`、`browser_tx.send`、`tunnel_p2b.send_data` 窗口补充）均以 `biased; _ = cancel_rx.wait_for(\|v\| *v) => break` 响应取消且退出时锁存 `cancel_tx.send(true)`；新增单测 `ws_proxy_immediate_close_releases_stream_slots_with_latched_cancel` 在 `max_concurrent_streams=2` 下连续 10 轮 `WsOpened + WsClose` 无挂起、双槽位完全释放。 |
| #2 | Major | [crates/conflua-gate/src/proxy.rs](../../crates/conflua-gate/src/proxy.rs#L298-L355) | **已闭环**：`proxy_http` 响应体流式泵循环已改用 `tokio::select! { biased; _ = tx.closed() => break, res = pump_stream.next_timeout(upstream_timeout) => ... }`（`StreamHandle::next` 保持取消安全），下游断开空闲长流/SSE 时立即发 `StreamReset` 并调用 `pump_stream.close()`；新增单测 `idle_streaming_response_drop_sends_stream_reset_immediately_and_frees_slot` 在 10s 超时配置下 drop 响应体 < 2s 即收到 `StreamReset` 且 64 并发槽位全回收。 |
| #3 | Minor | [crates/conflua-gate/src/proxy.rs](../../crates/conflua-gate/src/proxy.rs#L433-L530) | **已闭环**：`proxy_ws` 握手期 `stream` 已由 `StreamResetOnDrop` 守护，所有失败路径均按语义 `disarm_close_only()` / `fire_now()`，仅在交接至 `ws.on_upgrade(...)` 前 `disarm_keep_open()`；新增单测 `ws_open_client_cancel_sends_stream_reset_and_frees_slot` 验证客户端握手期中止自动发 `StreamReset` 且 64 并发槽位无泄漏。 |

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `conflua-gate serve` 13 参数与 `instance <add\|list\|rotate\|revoke>` 参数/环境变量/退出码/JSON 与 TSV 输出、`instances.json` 哈希格式（含直接读取 Go 格式单测）全部与 Go `gate` 100% 对等（`config_and_instances` 6 passed、`instance_logging` 1 passed、`main` 2 passed、`binary_cli_instance_subcommands_work_end_to_end` passed）。 |
| A02 | 通过 | 41 项 `conflua-gate` 单测与集成测试全部通过（覆盖 Go `gate/` 全量行为及二轮新增 3 项流取消/WS 锁存取消回归单测），静态并发审查零遗留缺陷。 |
| A03 | 通过 | 真实 `conflua-remote` + `conflua-server` 双实现黑盒对拍全绿：Go `gate`（`3 passed in 3.50s`）、Rust `conflua-gate`（`3 passed in 1.41s`）；原 Go `make gate-test`（`go test -race` + `go vet`）零改动全绿。 |
| A04 | 通过 | `cargo tree -p conflua-gate --locked` 零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`conflua-http`/`conflua-desktop`/`tauri`/`openssl` 依赖；`scripts/desktop_build.py --check-version`（`0.251.0`）、`make check` 与 `make test`（`pytest` 214、`web` 210 files / 1428、Cargo workspace `500 passed, 0 failed`）全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cargo tree -p conflua-gate --locked` & 红线检查 | 通过：零禁止业务/GUI/OpenSSL 依赖；`gate/` 与主仓零改动；`git diff --check` 零告警；T8 全部 7 份文档 0 断链、0 个人绝对路径。 |
| `uv run --locked --no-sync python scripts/desktop_build.py --check-version` | 通过（exit 0，输出 `0.251.0`）。 |
| `cargo test -p conflua-gate --locked` | 通过（exit 0）：41 passed, 0 failed（`lib` 8、`main` 2、`config_and_instances` 6、`instance_logging` 1、`integration_and_tls` 4、`pairing_and_static` 9、`registry_and_proxy` 11）。 |
| `make check` | 通过（exit 0）：`mypy`（14 源文件）、`ruff check` / `ruff format --check`、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest` 214 passed in 4.87s、`web` Vitest 210 files / 1428 passed、`cargo test --workspace --locked` 500 passed, 0 failed。 |
| `make gate-test` | 通过（exit 0）：Go 8 个包 `go test -race ./...` 与 `go vet ./...` 全绿。 |
| 双实现黑盒契约对拍（`tests/contract/test_remote_access_parity.py -v`） | 全部通过：默认 Go `gate` `3 passed in 3.50s`；Rust `CONFLUA_GATE_BIN=.../target/debug/conflua-gate` `3 passed in 1.41s`。 |

## Risks and conclusion / 风险与结论

- **最终结论**：**`Accepted`** — T8（Flow 3.2 `rust-conflua-gate-service`）`A01`–`A04` 验收项与 `D01`–`D03` 技术决策全部满足；首轮检出的 3 项 `proxy.rs` 并发取消与流槽位回收问题已彻底闭环并经独立回归单测与全量门禁验证，无遗留阻塞风险，可安全进入提交收口与下游 Flow 3.3（Gate 容器切 Rust 并下线 Go `gate/`）。
