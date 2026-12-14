# Intent / 意图：desktop-remote-peer-proxy

最后修改时间: 2026-12-07 11:15:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：在「3 客户端（浏览器 / Android / PC 桌面）× 2 模式（Gate 网关 / LAN 局域网）」连接体系中，用户在多台 PC 上运行 Conflua（例如家里台式机 + 公司开发机 + 笔记本），希望在当前电脑的 **Conflua 桌面端（PC-A）** 里直接连接并操控其他 PC（PC-B/PC-C）上的 Conflua 与 Agent Team，同时支持**局域网直连（LAN）**与**公网网关（Gate）**两种模式。
- **问题**：
  1. 当前 PC 桌面端（`src/conflua/bootstrap/desktop.py`）锁定加载 `http://127.0.0.1:<local_port>/static/`，且主窗口绑定了本机 `js_api=window_bridge`（退出确认、文件/目录选择器、本机远程审批管理）；若直接把主窗口跳转到远端页面，会导致严重原生桥泄露漏洞，同时丢失本机待审批提醒与退出拦截。
  2. 前端 `isDesktopNative()` 将「运行在桌面壳中」与「正在操作本机实例」混为一谈，导致无法在桌面壳内安全切换到远端目标并隔离缓存、隐藏本机文件选择器。
- **目标**：作为三阶段演进的**阶段 3**（前置依赖阶段 1 `20261207-lan-direct-access`），按用户选定的 **方案 A（本机后端代理 + 单窗口目标切换）** 补齐「PC 端 × (Gate + LAN)」互联闭环：
  - PC-A 桌面主窗口始终停留在受信任的本机 `127.0.0.1` 页面，彻底杜绝原生桥泄露与跨源 Cookie/WS 兼容问题；
  - PC-A 后端作为安全客户端代理，本地持久化已配对远端 PC 目标（支持 LAN 直连与 Gate 网关两种模式，独立配对与授权、零改动公网 Go Gate），并仅向本机回环暴露流式 HTTP 与双向 WebSocket 转发入口；
  - 用户可在 PC-A 单窗口内于「本机 / 局域网 PC / 网关 PC」间无缝切换，全功能操控目标机（房间、频道、消息、传图、任务/DAG、终端、设置），同时 PC-A 本机的待审批通知、局域网/网关被控服务与退出拦截始终在线。

## Scope / 范围

### 本阶段包含

1. **PC-A 远端目标存储、双模配对客户端与本机管理面（后端）**：
   - 在 `~/.conflua/remote_access.db`（权限 `0600`）中新增 `remote_peer_targets` 表，保存远端 PC 目标配置（`target_id`、`label`、`mode: "lan" | "gate"`、`base_url`、`instance_id`、`grant_id`、`grant_token`、状态与时间）；`grant_token` 严禁下发给前端或写入日志；
   - 实现 `RemotePeerClient`：面向 LAN 目标通过阶段 1 的 `/lan/pairing*`（`X-Conflua-Claim-Format: token`）完成配对领证；面向 Gate 目标以标准 HTTP 客户端 Cookie Jar 走现有 `/gate/pairing*` 完成配对并从 `Set-Cookie` 提取 `conflua_grant_<instanceId>`（**零改动公网 Go Gate**）；
   - 暴露仅限本机回环（且拒绝经隧道/LAN 远端访问的跳板请求）的 `/local/remote-peers/*` 与 `DesktopWindowBridge` 接口，用于管理目标列表、发起/轮询/领取配对与探测目标连通状态。
2. **仅限本机回环的流式 HTTP + 双向 WebSocket 代理（后端）**：
   - 暴露 `/local/remote-proxy/{target_id}/api/{path:path}`（HTTP 与 WebSocket），严格校验本机回环且 `not scope.get("conflua_remote")`（严禁跳板 SSRF）；仅允许代理 `/api/*`，禁止代理远端 `/local/*`；
   - 自动按目标模式注入鉴权 Cookie、同源 `Origin` 与 Gate 模式的 `X-Conflua-Instance` / `?instance=`，支持大图片流式转发、WS 双向帧转发与 `401` / `4401 grant_revoked` 准确透传；目标为 LAN 时强制校验地址属私网/回环/`.local`，目标为 Gate 时强制 `https://`。
3. **前端壳/目标彻底解耦与桌面目标切换器（前端）**：
   - 将 `isDesktopNative()` 清晰拆分为 `isDesktopShell()`（宿主壳能力：退出拦截、不注册 SW、本机设置管理）与 `isLocalTarget()`（目标能力：本机文件/目录选择器、直连本机 `/api/*`）；
   - 选中远端目标时，`apiClient`、`roomEvents.ts`、`memberTerminal.ts` 与图片渲染 URL 自动经 `/local/remote-proxy/{targetId}/api/...` 转发（Markdown 原文图片路径保持规范 `/api/channel/.../image/...` 不改写）；
   - 扩展 `cacheKeys.ts` 为每个远端目标分配独立命名空间（`conflua:p:<targetId>:`），切换目标时调用 `resetInstanceStores()` 完整重置业务 Store；
   - 在桌面端工作区侧栏/页脚提供「切换主机（本机 + 已保存远端 PC）」入口及「添加远端 PC（支持 LAN 地址与 Gate + 实例 ID）与 6 位确认码配对」弹窗。

### 明确边界（不在本阶段）

- 不改动公网 Go `gate/` 二进制协议与部署；
- 不实现「方案 B（多开无桥独立子窗口）」（如后续需要可作为独立小迭代补充）；
- 不支持把多台 PC 的聊天室/消息合并进同一时间线（仍按单次聚焦一台目标 PC 协作）；
- 不开放经远端访问 PC-A 再二次跳板代理访问 PC-B（严格禁止多跳代理）。

## Acceptance criteria / 验收标准

- **A01（零原生桥泄露与安全边界）**：PC-A 主窗口全程停留在 `127.0.0.1` Origin，从未导航至任何远端页面；远端 PC-B 无法触达 PC-A 的 `window.pywebview.api`；通过 Gate 或 LAN 远端访问 PC-A 时请求 `/local/remote-peers/*` 或 `/local/remote-proxy/*` 恒返回 `403`（零跳板 SSRF）；代理拒绝非 `/api/*` 路径及非法公网明文 LAN 地址。
- **A02（PC-A × LAN 配对与全功能互通）**：PC-A 桌面端添加同局域网 PC-B 的 LAN 地址，展示 6 位短确认码并在 PC-B 审批通过后，PC-A 在单窗口内切换至 PC-B 并完整使用房间、频道、消息、传图、任务/DAG、队列、终端与设置（自动隐藏本机目录选择器，改为输入远端路径）。
- **A03（PC-A × Gate 配对与全功能互通）**：PC-A 桌面端添加经公网 Gate 接入的 PC-C（Gate URL + `instanceId`），完成 6 位短确认码配对（零改动 Go Gate）并在单窗口内全功能操控 PC-C；同一台 PC 分别以 LAN 和 Gate 两种方式添加到 PC-A 时各自独立配对与授权、互不干扰。
- **A04（无缝切换、隔离与撤销恢复）**：PC-A 在「本机 / LAN PC-B / Gate PC-C」之间快速切换时，草稿、未读点、已读序号、面板状态与房间缓存按目标完全隔离且无串数据；切换到远端目标期间，PC-A 本机收到其他设备配对申请仍能弹出本机待审批提醒，点击关闭窗口仍触发本机退出确认；远端撤销 PC-A 授权后，PC-A 立刻断流提示重新配对，且可一键切回「本机」。
- **A05（工程质量门禁）**：后端（`ruff`/`mypy`/`pytest`）与前端（`format`/`lint`/`typecheck`/`test`/`build`）全量通过，双进程端到端实测通过并记录于验证文档。

## Workload and decomposition / 工作量与拆分

- 按后端数据/配对层、后端流式代理层与前端桌面切服层拆为 **3 个实施子任务 + 1 个独立验收子任务**：
  - `T01`：`peer-store-pairing-client-and-local-api`（`remote_peer_targets` 持久化、双模 `RemotePeerClient`、仅限回环 `/local/remote-peers/*` 与桥接）；
  - `T02`：`local-http-and-ws-peer-proxy`（仅限回环 `/local/remote-proxy/{target_id}/api/*` 流式 HTTP 与双向 WS 代理及防跳板守卫，依赖 T01）；
  - `T03`：`web-desktop-target-switcher-and-isolation`（前端 `isDesktopShell` / `isLocalTarget` 解耦、代理 URL 重写、缓存/Store 隔离、目标切换器与添加配对弹窗，契约锁定后可与 T02 并行）；
  - `T04`：`desktop-peer-e2e-verification`（双进程 PC-A ↔ PC-B 的 LAN + Gate 端到端闭环验收与安全边界核验，依赖 T01/T02/T03）。

## Questions and decisions / 未决问题与决定

1. **架构路线**：已确认采用 **方案 A（PC-A 本机后端代理 + 单窗口目标切换）**（频道 `0SEYT29PW0113` `#7`）。
2. **授权粒度**：已确认同一主机分别以 LAN 和 Gate 接入时各自独立配对、独立存 Token、独立撤销（频道 `#7`）。
3. **不改动 Go Gate**：PC-A 后端作为标准 HTTP 客户端使用独立 Cookie Jar 与现有 Gate `/gate/pairing*` 交互，领取 `conflua_grant_<instanceId>` 后存入本地 `0600` SQLite，免去改造和重新部署公网 Gate。

## Risks and review / 风险与审查记录

- **大文件与流式代理稳定性**：需确保图片上传/下载（最大 `image_max_bytes`）采用异步流式传输而非整包缓冲，避免内存尖峰；WebSocket 双向泵需妥善处理任一侧先断连时的任务取消与关闭码透传。
- **SSRF 与多跳风险**：必须严格限制代理目标地址协议（LAN 仅私网/回环/`.local`、Gate 仅 HTTPS）、禁用自动跟随 HTTP 3xx 重定向、仅代理 `/api/*` 且拒绝 `scope.get("conflua_remote") == True` 的入站请求。
- **阶段授权**：频道 `0SEYT29PW0113` `#7` 授权建档并拆分任务；当前状态 `Draft`，待前置阶段完成且用户授权后进入实施。
