# Intent / 意图：lan-direct-access

最后修改时间: 2026-12-07 09:22:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：在「3 客户端（浏览器 / Android / PC 桌面）× 2 模式（Gate 网关 / LAN 局域网）」连接体系中，用户在无公网 Gate 或同局域网高频办公/调试时，希望直接通过局域网访问一台运行 Conflua 的 PC，免去公网中转与额外网关部署。
- **问题**：
  1. 桌面端 `src/conflua/bootstrap/desktop.py` 硬编码监听 `127.0.0.1`，局域网设备无法连接；`conflua-server` 即使绑定 `0.0.0.0`，`/api/*` 也没有任何鉴权与 CSRF/Origin 校验，直接暴露将导致同局域网设备可无授权操控本机高权限 Agent。
  2. `src/conflua/interfaces/http/static_files.py` 仅挂载 `/static`，直接访问 `http://<LAN_IP>:<port>/` 会返回 `404`。
  3. 现有远程访问（`remote_access.db`、`RemoteAccessService`、Web `remoteContext.ts`）强耦合公网 Gate（HTTPS、`Secure` Cookie、`/gate/*`、`X-Conflua-Instance` / `?instance=`），尚未提供无网关的局域网直连认证模式；且前端 `isDesktopNative()` 混用了「桌面壳」与「本机目标」两层语义。
- **目标**：作为三阶段演进的**阶段 1**，落地**被控端局域网直连基座 + 浏览器局域网直连全功能访问**：
  - 保留本机 `127.0.0.1` 回环服务零回归，以独立可热启停的 LAN Listener 对局域网提供带设备审批与持久鉴权的 HTTP/WS 访问；
  - 复用现有 `RemoteAccessService` 与 `~/.conflua/remote_access.db`，按 `access_mode`（`gate` / `lan`）各自独立配对、统一展示、独立撤销并即时踢断活动连接；
  - 对齐 Gate 配对协议语义，为阶段 2（Android 双模）与阶段 3（PC 桌面端方案 A 代理互联）提供稳定一致的被控端契约。

## Scope / 范围

### 本阶段包含

1. **被控端 LAN 存储、服务与热启停监听（后端）**：
   - `preferences.json` / `RemoteAccessConfig` 扩展局域网开关、监听端口（默认独立端口，如 `9082`，与本机回环解耦）；
   - `remote_device_grants` 幂等补充 `access_mode` 列（`gate` / `lan`，历史数据默认 `gate`），支持同设备分别通过 LAN 与 Gate 独立授权与撤销；
   - 独立可热启停的 `LanAccessListener`（绑定 `0.0.0.0:<lan_port>`），开关切换无需重启桌面端，且不改变 `127.0.0.1` 窗口、`runtime.json` 及 CLI/MCP 发现链路；
   - 枚举本机活跃私网 IPv4（过滤 loopback / link-local，虚拟网卡排序靠后），提供可切换的局域网访问 URL；
   - FastAPI 补齐根路径 `/` → `/static/` 重定向。
2. **LAN 配对、鉴权与安全边界（后端）**：
   - 在 LAN Listener 入口注入 ASGI scope 标记（`conflua_remote=True`、`conflua_access_mode="lan"`），确保 `/local/remote-access/*` 严格仅限本机回环、`/api/app` 返回 `remote_access_visible=false`；
   - 提供仅面向 LAN Listener 的轻量配对与接入端点（`/lan/access`、`/lan/pairing`、`/lan/pairing/{request_id}`、`/lan/pairing/{request_id}/claim`），语义与 `/gate/*` 对齐，审批通过后下发 `conflua_lan_grant` `HttpOnly; SameSite=Lax` Cookie（HTTP 下不带 `Secure`）；
   - LAN 入站 `/api/*` HTTP 与 WebSocket 请求强制执行 1-RTT Grant 校验（支持 `conflua_lan_grant` Cookie 及为阶段 3 预留的 `Authorization: Bearer` 提取），浏览器写请求与 WS 强校验同源 `Origin`；
   - 维护按 `grantId` 索引的 LAN 活动 WebSocket 登记表，撤销某设备时立即关闭该设备的活动 `event/stream` / `terminal` 连接。
3. **Web 端局域网直连壳与设置页 UI（前端）**：
   - 前端解耦接入上下文：识别 `local` / `gate` / `lan` 三种模式；`lan` 模式下复用配对页（`PairingView.vue`）与 `401 grant_revoked / grant_missing` 退回机制，不附加 `X-Conflua-Instance` / `?instance=`；
   - 设置页「连接」扩展「局域网访问」区域（开关、端口、网卡 IP 选择、直连链接与二维码、防火墙提示），与公网 Gate 共用「待审批」与「已授权设备」列表并标注 `LAN` / `Gate` 来源；
   - 保障明文 HTTP 非安全上下文（`isSecureContext === false`）下的剪贴板复制降级可用，且不误报 PWA 注册错误。

### 明确边界（不在本阶段）

- 不改写 Android Capacitor 壳（归属阶段 2：`20261207-android-dual-mode-access`）；
- 不实现 PC-A 桌面端连其他 PC 的客户端代理与切服 UI（归属阶段 3：`20261207-desktop-remote-peer-proxy`）；
- 首期不做局域网自签 HTTPS（避免移动端信任根证书成本）与 mDNS 自动发现（二期按需补齐）；
- 不改动 Go `gate/` 代理协议与桌面打包 CI 流水线。

## Acceptance criteria / 验收标准

- **A01（独立热启停与回环零回归）**：桌面端开启/关闭「局域网访问」时无需重启应用即可热启停独立 LAN Listener；关闭时局域网端口不可连接；本机 `127.0.0.1` 窗口、CLI `runtime.json`、MCP 与本机 Agent 回调全程免鉴权且无行为变化；访问 `http://<LAN_IP>:<lan_port>/` 自动进入 Web 应用。
- **A02（LAN 设备配对与独立授权粒度）**：局域网浏览器访问 `http://<LAN_IP>:<lan_port>` 未授权时进入配对页，发起申请后双端展示同一 6 位短确认码；桌面端非设置页亦可收到待审批提醒；批准后向原发起浏览器下发 `HttpOnly; SameSite=Lax` Cookie 并免重批持久访问；同一设备分别通过 LAN 与 Gate 配对产生两条独立 Grant 记录（明确标注 `lan` / `gate`），互不覆盖。
- **A03（全功能操控与安全边界）**：局域网获批浏览器可完整使用房间、频道、成员、群组、任务/DAG、消息、传图、技能、队列、终端与设置（自动隐藏桌面原生路径选择器与本机连接管理入口）；未带有效 Grant 的 LAN `/api/*` HTTP 返回 `401 grant_missing` / `grant_revoked`，WS 返回 `4401`；任何 LAN 请求访问 `/local/remote-access/*` 恒返回 `403`；跨源写请求与跨源 WS 握手被 `403 origin_forbidden` 拒绝。
- **A04（实时撤销与离线一致性）**：桌面端撤销某 LAN 设备后，先持久化失效状态并立即主动关闭该设备在 LAN 上的活动 `event/stream` 与 `terminal` WebSocket，已打开的浏览器页立刻停流停轮询退回配对页；撤销单个 LAN 设备不影响其他 LAN 设备或同设备的 Gate 授权。
- **A05（非安全上下文体验与多网卡展示）**：设置页自动列出活跃局域网 IPv4 并支持切换生成链接与二维码；明文 HTTP 下复制链接/消息具备降级路径且无未捕获异常；后端、前端质量门禁与自动化单测/集成测全部通过。

## Workload and decomposition / 工作量与拆分

- 本阶段横跨后端持久化/监听、后端配对鉴权安全面、以及前端连接壳与设置 UI，按目录与契约边界拆为 **3 个实施子任务 + 1 个独立验收子任务**：
  - `T01`：`lan-store-service-and-listener`（后端存储/配置/服务扩展、独立 LAN Listener、IP 枚举、`/` 重定向与桌面集成）；
  - `T02`：`lan-pairing-auth-and-ws-revocation`（后端 `/lan/*` 配对路由、LAN 鉴权与 Origin 中间件、活动 WS 踢断，依赖 T01）；
  - `T03`：`web-lan-client-and-settings-ui`（前端接入模式解耦、LAN 配对流、HTTP 剪贴板降级、设置页 LAN 区块与来源标注，总计划锁定接口契约后可与 T02 并行）；
  - `T04`：`lan-e2e-verification`（独立 diff 审查、全量门禁与局域网端到端安全复验，依赖 T01/T02/T03）。

## Questions and decisions / 未决问题与决定

1. **授权粒度**：已确认（频道 `0SEYT29PW0113` `#7`）——同一客户端通过 LAN 与 Gate 连接同一主机时，各自独立配对与授权、同表展示并标注来源、独立撤销。
2. **传输协议**：首期局域网直连采用明文 HTTP + 二维码/手动地址，不做自签 HTTPS 与 mDNS 自动发现。
3. **默认 LAN 端口策略**：建议独立默认端口（如 `9082`，支持设置修改与端口冲突报错提示），与本机回环默认端口解耦，防止端口冲突或重启迁移。

## Risks and review / 风险与审查记录

- **OS 防火墙拦截**：Windows Defender / macOS 防火墙首次监听 `0.0.0.0` 可能弹出放行确认或默认拦截，需要在设置页提示用户放行对应端口。
- **多网卡选错 IP**：开发机常见 WSL/Docker/VPN 虚拟网卡，需对物理局域网网段做合理排序并允许用户手动切换展示的局域网 IP。
- **阶段授权**：频道 `0SEYT29PW0113` `#7` 授权按 SpecFlow 为各阶段建档并拆分任务；当前状态 `Draft`，待用户审阅计划后授权转 `Accepted` 并启动阶段 1 实施。
