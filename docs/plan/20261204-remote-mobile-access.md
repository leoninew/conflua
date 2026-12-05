# Plan / 计划：单域名公网 Gate 与移动端全功能远程操控

最后修改时间: 2026-12-05 09:12:30

## Review status / 审查状态

Accepted

按频道 `0SDZVDPWM030V` 用户指令（`seq:19`–`seq:25`）确认为 `R2 Accepted`，于独立 worktree `D:/SourceCodes/mywork/conflua-remote-access`（分支 `feat/20261204-remote-mobile-access`，基线 `703e57e`）推进 3 阶段交付，动态执行状态维护在频道 `0SDZVDPWM030V` 的任务面板（`T1`–`T9`）。

## Intent basis / 意图依据

- [意图](../intent/20261204-remote-mobile-access.md) A01–A06；工作基线 `develop@ce6ae2e`。
- 原 `0c19510` 的 12 份未实施 `20261202-*` 文档已删除，由本计划统一收口维护三端共用的极简 v1 契约。

## Technical decisions / 技术设计与决策

### 1. 总体架构（零外部隧道工具、单一前端构建、通用代理）

```text
[Phone Browser (同一套 web/dist/)]
        │  HTTPS / WSS
        │  Axios: X-Conflua-Instance Header | WS & <img> & 深链接: ?instance=
        │  Cookie: conflua_grant_<instanceID> (Secure; HttpOnly; SameSite=Lax; Path=/)
        ▼
[Public Gate (gate/, 独立 Go 单二进制通用 L7 Proxy)]
  • 托管同一份 web/dist/（/static/ + SPA 回退，严格 CSP + CORP）
  • 多 PC 出站 WSS 隧道注册、凭据认证与单调 generation 替换
  • /gate/* 配对经纪（限流、短确认码、内存限时领取，明文零落盘零日志）
  • /api/* 通用 HTTP + WebSocket 反向代理（零业务路由硬编码，新增普通接口直接透传）
        ▲
        │  单条出站 WSS 复用连接（v1 帧协议：控制帧优先 + 分块 HTTP + WS 流）
[Conflua PC (src/conflua/, 纯 Python 进程内模块)]
  • RemoteAccessTunnel：1-RTT 本地 SQLite 原子核验 → 进程内 ASGI 通用派发给 FastAPI
  • RemoteAccessStore：~/.conflua/remote_access.db 独立本地 SQLite（与业务 database.url 解耦）
  • 管理面隔离：审批、撤销与连接配置仅暴露于 DesktopWindowBridge (pywebview 原生桥)
```

- **打包零侵入**：不引入 Go sidecar，`packaging/conflua.spec`、`scripts/binary.py`、`.github/workflows/build-desktop.yml` 与现有桌面构建完全不变。

### 2. 极简 v1 契约夹具（`gate/protocol/v1/fixtures/`，仅 3 份 JSON）

不再维护庞大的业务路由白名单夹具，三端仅共享 3 份极简协议夹具（由 `T01` 先行落盘冻结）：
1. **`errors.json`（对齐 `web/src/services/api.ts`）**：Gate 与 PC 隧道入口生成的所有非 2xx 错误统一返回 `application/json` 与 `{ "code": "...", "error": "...", "requestId": "..." }` + `X-Request-Id` 响应头，固定错误码：`invalid_instance_routing`（400）、`grant_missing`（401）、`grant_revoked`（401）、`origin_forbidden`（403）、`instance_not_found`（404）、`pairing_expired`（410）、`pairing_rate_limited`（429，带 `Retry-After`）、`instance_offline`（503）、`upstream_timeout`（504）。
2. **`pairing.json`（Gate 控制面 `/gate/*`）**：
   - `GET /gate/access`（按 `X-Conflua-Instance` 或 `?instance=` 路由）：返回 `{ state: "authorized" | "unpaired" | "revoked" | "offline", instanceId }`；若 Cookie 已失效，Gate 同步下发 `Max-Age=0` 清除。
   - `POST /gate/pairing`：IP + 实例双维度限流（默认每 IP 10 次/分钟、单实例待批上限 5 条），生成 `requestID`、6 位短确认码、120s TTL 与短期 `HttpOnly` 领取 Cookie，经控制帧送达 PC。
   - `GET /gate/pairing/{requestID}`：原浏览器轮询 `pending | approved | rejected | expired | offline`。
   - `POST /gate/pairing/{requestID}/claim`：原浏览器一次性领取 Gate 内存中限时（60s）保存的 `deviceToken`，Gate 下发持久 Cookie `conflua_grant_<instanceID>`（`Secure; HttpOnly; SameSite=Lax; Path=/; Max-Age=15552000`）并立即销毁内存明文。
3. **`frames.json`（单连接 WSS 复用帧协议）**：
   - 帧头固定 `[version:1B][type:1B][streamID:4B][flags:2B][payload]`；
   - 控制帧（`streamID = 0`，发送队列绝对优先于数据帧）：`auth.hello`、`auth.ok`、`pair.request`、`pair.decision`、`grant.revoked`、`grant.revoked.ack`、`access.check`、`access.result`、`ping`/`pong`（双向 20s 心跳 / 10s 超时看门狗）；
   - HTTP 代理流（`streamID > 0`）：`http.req.head`（含 `method`、`path`、`query`、`headers`、`grantToken`、`requestId`）、`http.req.body`（64KB 分块 + 512KB 单流窗口流控）、`http.resp.head`（含 `status`、`headers`、`grantID`）、`http.resp.body`、`stream.reset`（透传至 ASGI `http.disconnect`）；
   - WS 代理流（`streamID > 0`）：`ws.open`、`ws.opened`（`grantID`）、`ws.msg`、`ws.close`。

### 3. 单域名路由与通用代理规则

- **路由传递**：`instanceID` 严格限定 `^[a-zA-Z0-9_-]{4,32}$`。
  - 所有 Axios `/api/*` 请求携带 `X-Conflua-Instance: <instanceID>`（原 `/api/*` 路径与后端路由一字不改）；
  - 浏览器受限的 2 处（原生 `WebSocket` 与 Markdown 渲染后的 `<img src>`，以及页面深链接地址栏）附带 `?instance=<instanceID>`（Markdown 源码保持 `/api/channel/{id}/image/{imgId}` 不变）；
  - Gate 优先读 `X-Conflua-Instance`，无头时回退读 `?instance=`（转发 PC 前剥离 `instance` 参数）；**Header 与 Query 同时存在且不一致时直接返回 `400 invalid_instance_routing`**。
- **通用边缘防护（与具体业务路由解耦）**：
  - 规范化路径，拦截 `..`、编码斜杠与 NUL；
  - 仅提取与目标 `instanceID` 匹配的 `conflua_grant_<instanceID>` 注入内部帧 `grantToken`，**剥离浏览器发来的全部 `Cookie`、`Authorization` 与 `X-Conflua-*` 头**（防止伪造 `X-Conflua-Session-Id`）；
  - 禁止上游响应透传 `Set-Cookie`，自动透传普通业务响应头（如 `X-Conflua-Active-Agents`、`X-Conflua-Total-Count`）；
  - 非 `GET/HEAD/OPTIONS` 写请求与所有 WS 升级强制校验同源 `Origin`；
  - 对响应 `Content-Type: image/*` 自动补 `X-Content-Type-Options: nosniff` 并覆写 `Cache-Control: private, max-age=0, must-revalidate`；
  - 静态托管响应强制严格 `Content-Security-Policy`、`frame-ancestors 'none'` 与 `Cross-Origin-Resource-Policy: same-origin`；边缘限制非上传请求体 ≤ 256KB、上传请求体 ≤ 10MB、单实例并发流 ≤ 64。

### 4. Web 端极简改造（`web/`，单一 `web/dist/` 产物）

- **远程模式自动识别**：前端仅在非桌面原生环境且存在远程入口标记（如 `/gate/access` 或 `?instance=` / 远程路由）时启用实例上下文与配对守卫；本地桌面窗口与本地 `make web` 开发行为零变化。
- **核心改动边界**：
  1. `web/src/services/remoteContext.ts`（轻量实例上下文：当前 `instanceId`、已知历史实例列表、授权态与切换回调）与 `web/src/services/pairingApi.ts`（`/gate/access`、`/gate/pairing*`）；
  2. `web/src/services/api.ts`：请求拦截器在远程模式下自动注入 `X-Conflua-Instance`，响应拦截器识别 `grant_revoked` / `grant_missing` 触发统一撤销回调；
  3. `web/src/services/roomEvents.ts`、`web/src/services/memberTerminal.ts`、`web/src/domains/room/messageMarkdown.ts`：远程模式下仅为 WS URL 与渲染后的 `<img src>` 附带 `?instance=<id>`，收到撤销立即停止重连与轮询；
  4. `web/src/services/cacheKeys.ts` + `web/src/stores/`：远程模式下为实例级缓存键注入 `conflua:i:<instanceID>:` 前缀；切实例时重建 `<KeepAlive>` key 并重置关联 Pinia Store（尤其消除 `stores/navigationActivity.ts` 的初始化闭包残留）；
  5. `web/src/domains/remote/`（`InstancePickerView.vue`、`PairingView.vue`）+ 顶栏轻量实例切换入口 + 编辑器补一个相册选图 `<input type="file" accept="image/png,image/jpeg,image/webp">`；
  6. `web/vite.config.ts` 增加开发态轻量 `/gate/*` 模拟中间件（仅 `dev` 模式启用），支持阶段一直接连接本机 `127.0.0.1:9081` 完成单机与局域网真机测试。

### 5. PC 端分层与桌面桥接（`src/conflua/`）

- `application/dto/remote_access.py`、`application/errors/remote_access.py`、`application/remote_access/{ports,service}.py`：纯业务用例（实例配置、并发审批与防重放、256-bit 随机 Token 签发、SHA-256 核验、在线/离线撤销），不依赖 FastAPI/SQLAlchemy/pywebview。
- `infrastructure/remote_access/`:
  - `store.py`：独立本地 SQLite（`~/.conflua/remote_access.db`，WAL + `BEGIN IMMEDIATE`，POSIX `0600` / Windows 用户目录 ACL，线程安全短事务）；
  - `protocol.py`：v1 帧编解码（与 `fixtures/frames.json` 对齐）；
  - `tunnel.py`：基于 `websockets` 的出站 WSS 客户端、双向心跳、指数退避重连、按 `grant_id` 索引在途流并在撤销时立即 cancel；
  - `asgi_dispatch.py`：进程内 ASGI 通用派发（支持 HTTP 与 WebSocket，直接调用本机 FastAPI `app`）；
  - `dependencies.py`：工厂装配。
- `bootstrap/remote_access.py` + `bootstrap/desktop.py` + `bootstrap/settings.py` + `application/config.py`：
  - 新增 `RemoteAccessSettings` 并映射至 `AppConfig`；
  - 扩展现有 `DesktopWindowBridge` 挂入 `DesktopRemoteAccessBridge`（pywebview 线程经 `asyncio.run_coroutine_threadsafe` 投递控制指令至 uvicorn 循环）；退出桌面时随 `DesktopExitBridge` 回调优先断开隧道。
- 桌面 UI：`web/src/services/remoteAccessBridge.ts`、`web/src/domains/settings/RemoteAccessCard.vue`（挂入 `SettingsPage.vue`，含配置导入、连接状态、二维码/配对链接、待批列表与已授权设备撤销）以及 `App.vue` 全局待审批提示。
- 本地闭环测试工具：`tests/helpers/mock_gate.py`（极简本地模拟 Gate，仅用于阶段二端到端联调）。

### 6. 回滚与恢复边界

- **Web**：单套构建，远程路由仅在远程入口激活；回滚提交即可无损恢复桌面前端。
- **PC**：关闭远程访问开关即断开出站隧道并保留本地 `~/.conflua/remote_access.db`；不改动业务数据库与打包链。
- **Gate**：独立无状态代理部署（仅含受保护实例摘要表），回滚直接切回上一版本二进制/镜像。

## Implementation steps / 实施步骤

1. **T01（协议夹具 + Web 端远程接入壳）**：冻结 `gate/protocol/v1/fixtures/{errors,pairing,frames}.json`；实现远程上下文、配对页、Header/Query 路由、多实例缓存/Store 隔离、撤销停流、相册选图与 Vite 本地模拟中间件；直连本机 Conflua 完成阶段一验收。
2. **T02（PC 端内置隧道与本机审批）**：实现独立本地授权库、纯 Python WSS 隧道与进程内 ASGI 通用转发、`DesktopWindowBridge`、`RemoteAccessCard.vue` 与全局审批提示；配合轻量本地 Mock Gate 完成 `web/dist/` ↔ 真实桌面端全链路闭环验收（含在线/离线撤销）。
3. **T03（公网极简 Go Gate 与公网终验）**：实现独立 Go Gate 服务（静态托管 `web/dist/`、多 PC 隧道认证与代次、配对与 Cookie、通用 HTTP/WS 反向代理、`gate instance` CLI、`Dockerfile`、直连/反代 TLS）；替换 Mock Gate 完成真实公网 HTTPS 双 PC + 真机全量验收。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`R2`，协调根 `D:/SourceCodes/mywork/conflua`（基线 `develop@ce6ae2e`），主责 `架构（0SDZVJ3KM00S2）`。
- 阶段授权：频道 `0SDZVDPWM030V` 用户消息 `seq:21` 授权重写聚焦计划并删除原 12 份 `20261202-*` 文档；实施派发待用户确认 `R2` 后启动。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [Web 端远程接入壳](../task/20261204-remote-mobile-access/T01-web-remote-shell.md) | 无；基线 `develop@ce6ae2e` | `gate/protocol/v1/fixtures/`（3 份 JSON）、`web/` 远程配对/路由/多实例隔离/相册选图与 Vite 模拟中间件；A02、A03、A05、A06 |
| T02 | [PC 端隧道与本机审批](../task/20261204-remote-mobile-access/T02-pc-tunnel-and-approval.md) | T01 已验收的协议夹具与 Web 远程壳 | `src/conflua/` 本地授权库/WSS 隧道/ASGI 转发、`DesktopWindowBridge`、`RemoteAccessCard.vue`、全局审批提示与本地 Mock Gate 闭环；A01–A06 |
| T03 | [公网极简 Go Gate](../task/20261204-remote-mobile-access/T03-public-gate-proxy.md) | T02 已验收的 PC 端与 Web 端交付 | `gate/` 独立 Go 服务、`gate instance` CLI、`Dockerfile` 与真实公网双 PC/真机终验；A01–A06 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | unassigned | 无 | 无 | `develop@ce6ae2e` | R2 聚焦重写完成，待用户确认与实施授权 |
| T02 | unassigned | 无 | 无 | `develop@ce6ae2e` | 待 T01 验收交付 |
| T03 | unassigned | 无 | 无 | `develop@ce6ae2e` | 待 T02 验收交付 |

- **集成顺序**：严格串行 `T01 → T02 → T03`（无环、无并行共享文件冲突），每个阶段出口即可独立测试验证。
- 分配历史：尚未派发。

## Checks and review / 检查与审查记录

- **T01 检查入口**：`cd web && pnpm typecheck && pnpm lint && pnpm format && pnpm test && pnpm build` + Vite 本地模拟直连本机 Conflua 验收。
- **T02 检查入口**：`make check`、`make test` + 本地 Mock Gate 驱动 `web/dist/` ↔ 真实 PC 桌面端闭环验收（配对、审批、全功能操作、在线与离线撤销）。
- **T03 检查入口**：`cd gate && go test -race ./... && go vet ./...` + 真实公网 HTTPS Gate 下双 PC（同 ID 房间/频道/图片）+ 真机（iOS Safari / Android Chrome）终验 A01–A06，完成后出具 `docs/verification/20261204-remote-mobile-access.md`。
- **审查状态**：当前为 `R2 Draft`，待用户确认后推进为 `Accepted` 并启动 `T01`。
