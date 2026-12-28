# Task / 子任务 T01：rust-remote-access-core

最后修改时间: 2026-12-28 11:48:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-remote-access.md](../../intent/20261228-rust-remote-access.md)、[20261228-rust-remote-access.md](../../plan/20261228-rust-remote-access.md)（修订 1）。
- 交付目标与验收：在 `crates/conflua-remote` 中 100% 复刻设备身份/ECDSA P-256、`remote_access.db` 存储、6 位码配对、多网卡 LAN 发现与监听、Gate 出站 WebSocket 隧道 + `stream_mux` + `tower::Service` 进程内分发与 `peer_client`/`peer_proxy`，满足 `A01`–`A04`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `crates/conflua-remote/**`（依赖已全部预置锁定在根 `Cargo.toml`/`Cargo.lock`，**严禁修改根 `Cargo.toml` 与 `Cargo.lock`**）
  - 本任务文档。
  - **严禁触碰**：`crates/conflua-{domain,storage,workspace,desktop-host,runtimes,http,server,cli}/**`、`src/conflua/**`、`gate/**`、`tests/**`。
- 实施步骤与检查入口：
  1. 逐文件对照 `src/conflua/application/remote_access/**` 与 `src/conflua/infrastructure/remote_access/**`：
     - `crypto.rs` & `device_identity.rs`：`p256` ECDSA P-256 + SHA-256 + PKCS#8 PEM + DER 签名验签、`device.json` 读写（与 Python 版 100% 互认）；
     - `store.rs`：`remote_access.db` SQLite 建表与老库直开（`config_store`、`grant_store`、`peer_store`、6 位配对码状态机、限流与过期清理）；
     - `lan.rs`：多网卡 LAN 地址发现（`if-addrs`，过滤 loopback/link-local/虚拟网卡）、LAN HTTP 监听、局域网配对与设备鉴权中间件；
     - `protocol.rs`、`stream_mux.rs`、`tunnel.rs`、`tunnel_pool.rs`：严格对照 `protocol.py`/`stream_mux.py`/`tunnel.py` 与 `gate/` Go 协议帧实现 WebSocket 出站隧道、心跳、重连、流多路复用与进程内 `tower::Service` HTTP/SSE 分发；
     - `peer.rs`：`peer_client` 与 `peer_proxy` 多机设备穿梭转发；
     - `service.rs`：导出清晰的 `RemoteAccessService` / `RemoteAccessManager` 供 `T02` 直接挂载到 `conflua-http` 与 `conflua-cli`/`conflua-server`。
  2. 编写完整单元测试：覆盖 Python 格式 `device.json` 互验签名、ECDSA 非法签名/过期令牌/配对限流、`remote_access.db` 授权续用、`stream_mux` 并发多流与断流取消、`tower` 进程内分发与 `peer_proxy` mock 转发。
  3. 必跑检查：`cargo fmt -p conflua-remote --check`、`cargo clippy -p conflua-remote --all-targets -- -D warnings`、`cargo test -p conflua-remote --locked`、`git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`，分支 `conflua/pure-rust`，基线 `a700f067`（未修改根 `Cargo.toml`/`Cargo.lock`/其他 crates/`src/conflua/**`/`gate/**`/`tests/**`，未提交）。
- 实际变更与偏差：
  - 新增 `crates/conflua-remote/src/` 全套模块并导出至 `lib.rs`：
    - `types.rs`：`AccessMode`/`ConnectionStatus`/`GrantStatus`/`PeerStatus`/`RemoteAccessError`、网关/LAN/Peer DTO 及 URL/ID/Label 校验（`validate_gate_url`、`ws_tunnel_url`、`normalize_peer_origin`、`lan_ipv4_subnet_key`）；
    - `crypto.rs`：纯 Rust `p256` ECDSA P-256 + SHA-256 + unpadded base64url SPKI/PKCS#8 DER + PKCS#8 PEM 导入导出、16 位 hex 指纹、配对 proof（±300s 偏差校验）与静默 challenge 签名/验签、`constant_time_eq` 与 `getrandom` 随机 ID/token 生成；
    - `device_identity.rs`：`DeviceIdentity` / `DeviceIdentityStore`（原子写入 + POSIX `0600`），100% 兼容 Python `device.json` 字段与密钥不匹配自动修复（保留 `deviceId`/`deviceSecret`）；
    - `store.rs`：`RemoteAccessStore`（`sqlx` SQLite WAL + `foreign_keys` + `PRAGMA user_version = 2`，含 v1→v2 `instance_id`→`server_device_id` 及缺失列自动迁移）、复用 `conflua_storage::files::preferences::PreferencesStore` 的配置/网关/LAN 存取、grant/trusted device 授权与 `last_seen` 节流、`revoke_grant_and_device`、peer 目标 CRUD（DHCP `/24` 合并、重命名传播、乐观锁冲突检测），以及 `PairingCoordinator`（6 位确认码、3 分钟 TTL、防重放历史）与 `DeviceAuthCoordinator`（30s 挑战 TTL、单次消费）；
    - `protocol.rs`：字节级对齐 Python `protocol.py` 与 Go `gate/protocol/v1/frames.go` 的 `!BBIH` 8 字节大端帧头、全部 `FrameType` 与构造器；
    - `stream_mux.rs`：`StreamFlowWindow` 流量控制窗口、`RemoteRequestContext` 请求扩展、`TowerHttpHandler`（直连进程内 `axum::Router`）与 `TunnelStreamMux`（并发 HTTP 流复用、请求体流式写入、剥离敏感响应头、撤销时即时中止并下发 `STREAM_RESET` + `GRANT_REVOKED`）；
    - `tunnel.rs` & `tunnel_pool.rs`：`tokio-tungstenite 0.29` + `rustls`（`ring`）出站 WebSocket 隧道客户端（`AUTH_HELLO`/`AUTH_OK`/`AUTH_ERROR`、控制队列优先、心跳 `PING`/`PONG`、指数退避抖动重连、多网关独立连接池）；
    - `lan.rs`：`if-addrs` 多网卡私有 IPv4 发现与虚拟网卡过滤、`SlidingWindowRateLimiter`、`LanPairingBroker`（6 位码、10次/60s 限流、单次认领 cookie/header）、`LanAccessGate` `axum::Router`（`/lan/access`、`/lan/pairing*`、`/lan/auth/*`、`/local/*` 403、`/api/*` 鉴权与去 `x-conflua-*` 头）与 `LanListener`；
    - `peer.rs`：`relay_headers`（去 hop-by-hop）、`peer_url`（防穿越/禁 `local`/`lan`/`gate`、Gate 模式自动注入 `device=`）、`RemotePeerClient` 与 `RemotePeerProxy`（HTTP 转发并在 `401 grant_revoked` 时自动将 peer 标为 `revoked`）；
    - `service.rs`：导出 `RemoteAccessManager` 门面（含 `attach_router`、`lan_router`、`lan_broker`、`store`、`peer_client`、`peer_proxy` 及全量配置/网关/LAN/配对/授权/peer 方法），供 `T21` 直接挂载 `/local/remote-access/*`、`/api/remote-access/*`、`/api/peers/*`。
  - 新增 `crates/conflua-remote/tests/remote_access_core.rs`（7 条集成测试覆盖上述全部核心链路，含真实 loopback `tokio-tungstenite` 隧道直连 Axum、v1→v2 SQLite 迁移与 mock peer HTTP 转发）。
  - 偏差说明：
    - 根 `Cargo.toml` 中 `uuid` 未启用 `v4` feature，改用 `getrandom` + `hex` 实现 `random_hex_32()`，避免触碰锁文件；
    - `rustls 0.23.49` 对 `ring::default_provider()` 标记 deprecated，调用点标注 `#[allow(deprecated)]` 复用既有 `ring`。
- 检查结果：
  - `cargo fmt -p conflua-remote --check`：通过（exit 0）；
  - `cargo clippy -p conflua-remote --all-targets -- -D warnings`：通过（0 warnings）；
  - `cargo test -p conflua-remote --locked`：通过（7 passed，0 failed，0 ignored，耗时 0.20s）；
  - `cargo tree -p conflua-remote --locked | grep -i openssl`：零命中（`ZERO_OPENSSL_OK`）；
  - `git diff --check`：通过（exit 0）。
- 风险与阻塞：无；待 `T21` 挂载远程访问/多机穿梭 HTTP 路由并用真实 Go `gate` 二进制做端到端互通验证。
