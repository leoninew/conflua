# Plan / 计划：rust-remote-access

最后修改时间: 2026-12-28 11:48:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 总蓝图：[20261228-pure-rust-evolution-assessment.md](../design/20261228-pure-rust-evolution-assessment.md)
- 意图文档：[20261228-rust-remote-access.md](../intent/20261228-rust-remote-access.md)（`Accepted`，Phase I Stage 3）
- 起始基线：`conflua/pure-rust @ a700f067`（Stage 2 已验收提交）
- 覆盖验收标准：`A01`（存量 `device.json` / `remote_access.db` 无缝续用）、`A02`（与现有 Go `gate/` 100% 协议互通）、`A03`（LAN 多网卡发现/6 位码配对/多机穿梭 `peer_proxy`）、`A04`（零 OpenSSL 依赖与安全门禁）。

## Technical decisions / 技术设计与决策

1. **纯 Rust 零 OpenSSL 密码学与 WebSocket 栈**：
   - 使用 `p256 0.13`（`ecdsa`、`pkcs8`、`pem`）100% 复刻 `device_crypto.py`（ECDSA P-256 + SHA-256 + PKCS#8 PEM + DER 签名/验签），无缝直开 Python 版生成的 `device.json`；
   - 使用 `tokio-tungstenite 0.26`（`rustls-tls-webpki-roots`）+ `rustls`（共享 `ring`）实现 Gate 出站 WebSocket 隧道客户端；严禁引入 OpenSSL。
2. **`remote_access.db` 存储与老授权续用**：
   - 在 `crates/conflua-remote` 完整复刻 `sqlite_db.py`、`config_store.py`、`grant_store.py`、`peer_store.py`、`store.py` 与 `device_identity.py`，使用 `sqlx` SQLite（WAL + foreign_keys）直接兼容 Python `remote_access.db` 全部表结构与老设备授权记录。
3. **多网卡 LAN、Gate 隧道与进程内转发**：
   - 使用 `if-addrs` 复刻多网卡 LAN 地址探测（过滤回环/链路本地/常见虚拟网卡）与 `lan_listener` / `lan_pairing` / `lan_gate`；
   - 完整复刻 `protocol.py`、`stream_mux.py`、`tunnel.py`、`tunnel_pool.py` 与进程内 `tower::Service` 直接分发（替代 `asgi_dispatch.py`，直接复用 `axum::Router` 零额外本地端口暴露）；
   - 完整复刻 `peer_client.py`、`peer_proxy.py` 与 HTTP 路由（`/local/remote-access/*`、`/api/remote-access/*`、`/api/peers/*`）。
4. **与现有 Go `gate/` 真实互通验收**：
   - 编译本仓既有 `gate/`（`make gate-build`），在隔离临时端口起真实 Go `gate` 二进制，用 Rust `conflua-remote` 建立真实出站 WebSocket 隧道，穿透访问 Rust `conflua-http` 接口并验证心跳、多流并发、大载荷与重连！

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1，工作目录 `conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `a700f067`），用户在频道 `0SNR3A7P40EW8` `seq: 11` 授权逐任务兑现与提交直至 Phase I 完成。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T18 | [T01-rust-remote-access-core.md](../task/20261228-rust-remote-access/T01-rust-remote-access-core.md) | 无 | `crates/conflua-remote` 全模块（ECDSA P-256、`remote_access.db`、6 位配对、LAN、Gate 隧道+`stream_mux`+`tower` 分发、`peer_client`/`peer_proxy`）与单测（`A01`–`A04`） |
| T02 | T21 | [T02-remote-http-wiring-and-gate-e2e.md](../task/20261228-rust-remote-access/T02-remote-http-wiring-and-gate-e2e.md) | `T01` | 挂载 `RemoteAccessPort` 与远程访问/多机穿梭 HTTP 路由至 `conflua-http`/`conflua-server`/`conflua-cli`，编写 `tests/contract/test_remote_access_parity.py` 含真实 Go `gate` 端到端互通实测（`A01`–`A04`） |
| T03 | T23 | [T03-remote-access-acceptance.md](../task/20261228-rust-remote-access/T03-remote-access-acceptance.md) | `T01`、`T02` | 独立 diff 审查、全仓门禁、老 `device.json`/`remote_access.db` 直开与真实 Go `gate` 互通验收，落盘 `docs/verification/20261228-rust-remote-access.md`（`A01`–`A04`） |

## Checks and review / 检查与审查记录

- 必跑门禁：`make check`、`cargo test --workspace --locked`、`make gate-build`、双端 `pytest tests/contract -v`（含真实 Go `gate` 互通实测）、`otool -L` 零 OpenSSL 核验、`git diff --check`。
