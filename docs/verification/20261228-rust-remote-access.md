# Verification / 验证：rust-remote-access

最后修改时间: 2026-12-28 12:17:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `a700f067`），验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），Rust 工具链 `rustc 1.98.1` / `cargo 1.98.1`，Go 工具链可用，Python `3.12.10`。按约束未修改代码，未执行 `git commit` / `git push`。
- **真实 Diff 与红线审计（通过）**：
  - 业务与既有目录 `git status --porcelain -- src/conflua web desktop gate migrations packaging` 返回空，确认 Python 生产代码、Web 前端、Tauri 外壳、Go `gate/`、SQL 迁移与打包定义**零改动**（严格遵守 `D01` 不动 `gate/` 红线）。
  - 全量文本扫描零私人绝对路径、零私钥/口令泄露（仅 `crates/conflua-remote/tests/remote_access_core.rs:32` 含 PEM 头部格式断言）。
  - `scripts/version_calc.py` 已同步注册 `conflua-remote`；`Cargo.toml` 使用纯 Rust `p256 0.13`（`ecdsa`/`pkcs8`/`pem`）、`tokio-tungstenite 0.29`（`rustls-tls-webpki-roots`）与 `if-addrs 0.13`，零 OpenSSL。
- **关键安全与协议实现独立抽查（通过）**：
  - **密码学与存量兼容**（[`crates/conflua-remote/src/crypto.rs`](../../crates/conflua-remote/src/crypto.rs)、[`device_identity.rs`](../../crates/conflua-remote/src/device_identity.rs)、[`store.rs`](../../crates/conflua-remote/src/store.rs)）：纯 Rust `p256` ECDSA P-256 + SHA-256 + unpadded base64url SPKI/PKCS#8 DER/PEM 编解码、常量时间比对、`±300s` 配对 proof 时间窗口校验、`device.json` 原子写入（`0600`）与 `remote_access.db` SQLite v1→v2 迁移直开。
  - **Go `gate` 协议与多路复用**（[`crates/conflua-remote/src/protocol.rs`](../../crates/conflua-remote/src/protocol.rs)、[`stream_mux.rs`](../../crates/conflua-remote/src/stream_mux.rs)）：8 字节大端 `!BBIH` 帧头对齐 Go `gate/protocol/v1/frames.go`；`StreamFlowWindow` 背压流控、`MAX_CONCURRENT_STREAMS` 并发上限、进程内 `TowerHttpHandler` 零额外本地端口暴露、撤权即时中止关联流并下发 `STREAM_RESET` + `GRANT_REVOKED`。
  - **`/local/*` 防远端绕过纵深防御**（[`crates/conflua-http/src/remote_routes.rs:327-357`](../../crates/conflua-http/src/remote_routes.rs)、[`crates/conflua-http/src/lib.rs:50-71`](../../crates/conflua-http/src/lib.rs)、[`crates/conflua-remote/src/lan.rs:868,892`](../../crates/conflua-remote/src/lan.rs)）：Gate 隧道（`stream_mux.rs:393`）与 LAN 监听入口均注入 `RemoteRequestContext`，所有 `/local/desktop/*`、`/local/remote-access/*`、`/local/remote-peers/*`、`/local/remote-proxy/*` 均挂载 `reject_remote_local_access`（拒绝携带 `RemoteRequestContext`、非 loopback IP 与非 loopback Origin，返回 `403`）；且 Go `gate` 网关层本身仅代理 `/api/*`，实测远端访问 `/local/*` 不会穿透至后端管理面。
  - **`RemotePeerProxy` 安全边界**（[`crates/conflua-remote/src/peer.rs:84-130,780-810`](../../crates/conflua-remote/src/peer.rs)）：`peer_url` 严格拦截空段、`.`、`..`、`local`/`lan`/`gate` 前缀及 `%`/`\`/`?`/`#`/`:`/`;`/控制字符；禁重定向与请求/响应头白名单过滤；上游返回 `401` + `grant_missing`/`grant_revoked` 自动调用 `store.save_peer_access(..., PeerStatus::Revoked, ...)` 标撤权；`/local/remote-proxy/*` 路由拦截 `service-worker` 与危险 `sec-fetch-dest` 并附 `CSP sandbox` 响应头。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | **通过** | `test_remote_access_parity.py::test_python_seeded_identity_and_db_continue_working_through_gate` 双端均通过：Python `DeviceIdentityStore` 与 `SqliteRemoteAccessStore` 预置的真实 `device.json` 与 `remote_access.db`（含既有 `grant_py_seeded`）交由 Rust 服务端直开，免重配通过真实 Go `gate` 完成 `/gate/access`（`authorized`）与 `/api/app` 透传，且 `device.json` 公钥指纹完整保留；`crates/conflua-remote/tests/remote_access_core.rs` 同步验证 v1→v2 SQLite 迁移。 |
| A02 | **通过** | 实时编译本仓 `gate/cmd/gate` 并启动真实 Go `gate` 二进制，`test_remote_access_parity.py::test_real_go_gate_pairing_proxy_and_revocation` 在 Python 与 Rust 双端均 100% 通过：完成出站 WebSocket 隧道连接（`connectionStatus=connected`）、6 位配对码创建/本地审批/认领 cookie、`/api/app` 代理透传、本地撤权后立即返回 `revoked` + `401`；额外安全实测确认通过 Go `gate` 访问 `/local/remote-access/state` 与 `/local/desktop/shell` 无法触达后端管理面。 |
| A03 | **通过（macOS 实测；Windows 网卡/实机待补验）** | `conflua-remote` 7 项集成测试覆盖多网卡私有 IPv4 发现与虚拟网卡过滤、`LanPairingBroker` 6 位码限流、`LanAccessGate` 鉴权、真实 loopback 隧道与 `RemotePeerProxy` 转发及 `401` 自动撤权；`/local/remote-access/*`（含 ETag `304`）、`/local/remote-peers/*`、`/local/remote-proxy/*` 全量挂载。Windows 实机多网卡枚举与跨机穿梭列为待补验项。 |
| A04 | **通过** | `otool -L target/release/conflua-server target/release/conflua-cli` 两者均仅链接 5 个 macOS 系统库（零 OpenSSL/外部动态库）；`cargo tree -d --depth 0` 确认核心重型 crate 零版本冲突且零 `openssl`/`aws-lc`；非法签名、过期时间窗、限流与远端 `/local/*` 403 守卫均经测试与源码审计通过。 |

## Check results & build evidence / 检查结果与构建证据

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0） |
| `make check` | **通过**（exit 0：`mypy` 549+10+6 文件、`ruff check/format` 1429 文件、`web` `vue-tsc`/`eslint`/`prettier`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿） |
| `cargo test --workspace --locked` | **通过**（exit 0：**171 passed, 0 failed**，其中 `conflua-remote` 集成测试 **7/7 passed**） |
| `cargo build --release -p conflua-server -p conflua-cli --locked` | **通过**（`target/release/conflua-server` = **`19.16 MiB`** / `20,088,208 bytes`；`target/release/conflua-cli` = **`21.56 MiB`** / `22,611,472 bytes`） |
| `otool -L target/release/conflua-server target/release/conflua-cli` | **通过**（仅链接 5 个 macOS 系统库：`CoreFoundation`、`SystemConfiguration`、`Security`、`libiconv.2.dylib`、`libSystem.B.dylib`，零 OpenSSL/外部动态库） |
| `cargo tree -d --depth 0` | **通过**（核心重型 crate `tokio`/`rustls`/`ring`/`hyper`/`http`/`sqlx`/`axum`/`url`/`tower`/`reqwest`/`image`/`zip`/`p256`/`tungstenite` 零版本冲突且零 `openssl`/`aws-lc`） |
| Python 端 `tests/contract/test_remote_access_parity.py`（全量 25 条中 Stage 3 专项） | **通过**（**3/3 passed**，全套 25 条中唯一失败位于 Stage 4 `test_runtimes_parity.py`，与 Stage 3 无关） |
| Rust → Rust 全量 `tests/contract`（含 `test_remote_access_parity.py` 3 条） | **通过**（**25/25 passed in 9.99s**） |
| 真实 Go `gate` 远端 `/local/*` 绕过专项检查 | **通过**（`/api/app` 返回 `200`，Go `gate` 层直接拦截 `/local/*` 不转发至后端，且后端 `reject_remote_local_access` 提供纵深 403 防御） |
| Windows x64 实机多网卡发现与跨机穿梭 | **未运行（环境限制）**：本机为 macOS arm64，待 Windows 环境/CI 补验 |

## Findings & Conclusion / 检出项与结论

- **P0 / P1 / P2**：Stage 3 范围内无 P0/P1 缺陷。
- **验收结论**：**Accepted（通过，Stage 3 `T23` 可收口）**。存量 `device.json`/`remote_access.db` 无缝续用、真实 Go `gate` 隧道端到端互通、多机穿梭安全守卫与零 OpenSSL 约束在 macOS arm64 全部实测通过；Windows x64 实机多网卡与跨机实测已如实列入待补验项。
