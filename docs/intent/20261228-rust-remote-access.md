# Intent / 意图：rust-remote-access

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase I — 分界线之前（Stage 3：100% 业务复刻 — 远程访问、LAN 与 Gate 隧道）**。前置依赖：[20261228-rust-core-server.md](20261228-rust-core-server.md)（可与 Stage 4 并行）。
- **背景**：`remote_access`（应用层 2,742 行 + 设施层 6,865 行）负责设备 ECDSA P-256 身份、6 位配对码、授权管理、多网卡 LAN 监听与热切换、公网 Gate 出站 WebSocket 隧道、流多路复用（`stream_mux`）、设备穿梭代理（`peer_client` / `peer_proxy`）与独立 `remote_access.db`。
- **目标**：在 `crates/conflua-remote` 中 100% 对等复刻现有远程访问与多机协同能力，无缝直开存量 `device.json` 与 `remote_access.db`，并与**现有 Go 版 `gate/` 公网网关及现有 Android / Web 客户端 100% 协议互通**。

## Scope / 范围

- **纳入本轮范围**：
  1. **设备身份与密码学**：用纯 Rust `p256`/`ring` 100% 复刻 `device_crypto.py`（ECDSA P-256 + SHA-256 + PEM/DER）与 `device_identity.py`，无缝读取存量 `device.json` 并验签既有配对设备请求；
  2. **`remote_access.db` 与授权/对端存储**：完整复刻 `config_store`、`grant_store`、`peer_store` 与 6 位码配对状态机，老设备授权升级后免重配；
  3. **多网卡 LAN 监听与动态探测**：完整复刻 `lan_listener`、`lan_network`、`lan_watcher` 与 Windows 适配器枚举（`windows_adapters`）；
  4. **Gate 出站隧道与进程内转发**：用 `tokio-tungstenite` + `rustls` 完整复刻 `protocol`、`stream_mux`、`tunnel`、`tunnel_pool` 与进程内 `tower::Service` 直接分发（替代 Python `asgi_dispatch`，零额外本地端口暴露），以及 `peer_client` / `peer_proxy` 多机穿梭转发。
- **明确不纳入范围**：
  - 重写或改造现有 Go 版 `gate/`（保持现状 100% 协议互通；`gate/` 是否 Rust 化并共享协议 crate 严格留待 Phase II Stage 7）；
  - 修改既有隧道帧格式、配对接口或设备鉴权头。

## Acceptance criteria / 验收标准

- **A01（存量身份与授权无缝续用）**：直接加载 Python 版生成的 `device.json` 与 `remote_access.db`，既有已配对的 Web/Android 客户端与对端电脑无需重新配对即可正常访问与校验签名。
- **A02（与现有 Go `gate/` 100% 互通）**：Rust `conflua-remote` 连接现有 Go `gate/` 建立出站隧道、完成心跳、断线重连、多流复用、HTTP/SSE 透传与大图片上传下载，零协议错误。
- **A03（LAN 与多机穿梭端到端通过）**：多网卡 LAN 地址发现、6 位码新配对、局域网/公网自动切换与多机设备穿梭（`peer_proxy`）在 macOS 与 Windows 上实测通过。
- **A04（零 OpenSSL 依赖与安全门禁）**：全链路使用 `rustls` + `p256`/`ring`，不引入系统 OpenSSL 动态库；非法签名、过期令牌、未授权设备与配对限流单测全绿。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 3 条子任务：`T01` 设备身份/ECDSA 加密与 `remote_access.db` 存储、`T02` 多网卡 LAN 监听/配对与 Gate 隧道多路复用及 `peer_proxy`、`T03` 直连 Go `gate/` 与多端实测验收。

## Questions and decisions / 未决问题与决定

- **D01（Phase I 不动 `gate/`）**：严格保持与现有 Go `gate/` 二进制及线上部署的 100% 协议兼容，绝不在此阶段同步改协议。
- **Q01（Windows 网卡信息采集）**：确认使用 `windows-sys` IP Helper API 或成熟轻量 crate 复刻 `windows_adapters.py` 过滤虚拟网卡与链路本地地址的行为。

## Risks and review / 风险与审查记录

- **风险**：`stream_mux` 背压控制、SSE 长连接断流回收与隧道重连竞态最容易隐藏内存泄漏或死锁；需重点补充并发取消与超时压力单测。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
