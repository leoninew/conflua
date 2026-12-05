# Plan / 计划：单域名公网 Gate 与移动端远程操控

最后修改时间: 2026-12-04 23:59:30

## Review status / 审查状态

Draft

基于频道 `0SDZVDPWM030V` 用户指令（`seq:3`、`seq:5`、`seq:7`）编制 `R1` 总计划与 `T01`–`T04` 子任务草案，待用户审查通过并授权后进入实施。

## Intent basis / 意图依据

- [意图](../intent/20261204-remote-mobile-access.md) A01–A08；工作基线 `develop@51cf6ff`。
- 本计划统一维护 Go Gate、Python PC 端与 Mobile Web 三端共用的 v1 契约，替代此前未实施的 `20261202-public-gate`、`20261202-desktop-device-grants` 与 `20261202-mobile-web-control`。

## Technical decisions / 技术设计与决策

### 1. 总体拓扑与项目结构

```text
[Phone Browser (PWA / web/dist-mobile/)]
        │  HTTPS / WSS  (SameSite=Lax Cookie, Origin 校验, 严格 CSP)
        ▼
[Public Gate (gate/, 独立 Go module 单二进制)]
  • 托管 web/dist-mobile/，提供 /i/{instanceID}/ 深链接回退与 CSP
  • 多 PC 出站 WSS 隧道注册、凭据认证与单调 generation 替换
  • 配对经纪（限流、短确认码、内存限时领取，明文零落盘零日志）
  • 第一层 API 白名单、头清洗、统一 Conflua JSON 错误体、直连/反代 TLS 双模式
        ▲
        │  单条出站 WSS 复用连接（v1 帧协议：控制 + HTTP 分块 + WS 事件流）
[Conflua PC (src/conflua/, 纯 Python 进程内模块)]
  • RemoteAccessTunnel：单跳 1-RTT 本地 SQLite 原子核验 → 第二层 API 白名单 → 进程内 ASGI 调用 FastAPI
  • RemoteAccessStore：~/.conflua/remote_access.db 独立本地 SQLite（POSIX 0600），与业务 database.url 解耦
  • 管理面隔离：仅通过 DesktopWindowBridge (pywebview 原生桥) 暴露，零 HTTP 管理路由
```

- **桌面打包零侵入**：不引入 Go sidecar 二进制，`packaging/conflua.spec`、`scripts/binary.py` 与 `.github/workflows/build-desktop.yml` 保持不变。

### 2. 单连接 WSS 复用协议（`gate/protocol/v1/`）

- **连接建立与代次**：PC 通过 `wss://<gate>/tunnel/v1` 建立单条出站 WebSocket 连接（支持 `Authorization: Bearer` 或首帧 `auth.hello` 携带 `(instanceID, instanceSecret)`，Gate 按常量时间校验摘要）。认证成功后 Gate 分配单调递增 `generation` 并返回 `auth.ok`；同一 `instanceID` 重连时原子替换旧隧道并关闭旧代次所有流。默认 25s ping / 10s pong 保活，PC 侧指数退避重连（1s → 30s，含抖动）。
- **二进制/JSON 复用帧**：帧头固定 `[version:1B][type:1B][streamID:4B][flags:2B][payload]`：
  - **控制帧（`streamID = 0`，JSON payload）**：`auth.hello`、`auth.ok`、`pair.request`（含 `requestID`、`deviceLabel`、`fingerprint`、`confirmCode`、`expiresAt`）、`pair.decision`（含 `requestID`、`approved`、`grantID`、`deviceToken`、`reason`）、`grant.revoked`（含 `grantID`）、`grant.revoked.ack`、`access.check` / `access.result`（用于 `/i/{instanceID}/access` 一次性返回授权态 + `appInfo` + 只读 `userName`）。
  - **HTTP 代理流（`streamID > 0`）**：`http.req.head`（含 `method`、`canonicalPath`、`query`、`headers`、`grantToken`、`requestId`）、`http.req.body`（64KB 分块 + `FIN`）、`http.resp.head`（含 `status`、`headers`、`grantID`）、`http.resp.body`（64KB 分块 + `FIN`）、`stream.reset`（携带取消/超时/撤销原因）。
  - **WS 代理流（`streamID > 0`）**：`ws.open`（`canonicalPath`、`query`、`grantToken`、`requestId`）、`ws.opened`（`grantID`）、`ws.msg`（text/binary 帧）、`ws.close`（`code`、`reason`）。
- **流控与背压**：Gate 边缘强制限制非图片请求体 ≤ 256KB、图片上传体 ≤ 10MB（对齐 `limits.image_max_bytes`）；单实例最大并发流 64，单流有界队列与超时（普通请求 30s、图片上传 60s），避免慢客户端耗尽内存或阻塞控制帧。
- **跨语言黄金夹具**：`gate/protocol/v1/fixtures/` 维护 `frames.json`、`routes.json`、`errors.json`、`pairing.json`，Go、Python、TypeScript 三端单测共同读取校验。

### 3. 鉴权、配对与撤销闭环

- **实例置备**：`gate instance add --name <label>` 生成 `(instanceID, instanceSecret)`，在 Gate 受保护配置/存储中仅保存 `(instanceID, secretHash)`，并打印单行接入配置串（含 `gateUrl`、`instanceId`、`instanceSecret`）；同步支持 `list` / `rotate` / `revoke`。桌面 `RemoteAccessCard.vue` 粘贴配置串（或分字段填写）后落盘至 `~/.conflua/remote_access.db`，并生成指向 `https://<gate>/i/{instanceID}/` 的**二维码与复制链接**（不含任何秘密）。
- **浏览器配对（`/i/{instanceID}/` 相对路径）**：
  - `GET access`：返回 `{ state: "authorized" | "unpaired" | "revoked" | "offline", instanceId, appInfo?, userDisplayName? }`；若携带已失效 Cookie，Gate 同步下发 `Max-Age=0` 清除 Cookie。
  - `POST pairing`：按来源 IP 与目标实例双维度限流（默认每 IP 10 次/分钟，单实例活跃待批队列上限 10 条），生成 `requestID`、6 位短确认码、默认 120s TTL 及绑定 `requestID + instanceID` 的短期 `HttpOnly` 领取 Cookie，经控制帧投递 `pair.request` 到 PC。
  - `GET pairing/{requestID}`：仅供持有匹配领取 Cookie 的原浏览器轮询 `pending | approved | rejected | expired | offline`。
  - `POST pairing/{requestID}/claim`：校验原领取 Cookie 后一次性消费 Gate 内存中的待领取 `deviceToken`（内存中最多保留 60s，过期/重启即销毁），设置持久 Cookie：`Secure; HttpOnly; SameSite=Lax; Path=/i/{instanceID}/; Max-Age=15552000`（180 天，可配置）。
- **1-RTT PC 侧原子鉴权与撤销**：
  - 业务请求到达 Gate `/i/{instanceID}/api/...` 时，Gate 先校验白名单、规范化路径、写请求/WS 同源 `Origin`，剥离客户端 `Cookie`/`Authorization`/`X-Conflua-*`，再将 HttpOnly Cookie 中的 `deviceToken` 填入内部帧 `grantToken` 发往 PC。
  - PC 隧道入口在单次调用内查 `~/.conflua/remote_access.db` 校验 `SHA-256(grantToken)`（常量时间比对）与 `revoked_at IS NULL` 与 `instance_id` 匹配，首次成功记录 `first_used_at` 并更新 `last_used_at`；核验通过后先校验第二层白名单，再通过进程内 ASGI（`await app(scope, receive, send)`）直接执行，并将 `grantID` 登记到进程内活跃流索引。
  - 撤销时 PC 先提交 `revoked_at` 事务（本地立刻生效，后续新帧 0ms 拒绝 `401 grant_revoked`），立即取消进程内属于该 `grantID` 的全部活动 HTTP/WS ASGI 任务，再异步向当前隧道发送 `grant.revoked(grantID)` 让 Gate 关闭浏览器侧连接；失联状态下撤销仍完全有效。

### 4. 双层 API 白名单与错误契约

以下以 `/i/{instanceID}/api` 对应后端 `/api`，`C` 表示 `/channel/{channelID}`。Gate 与 PC 共享同一规则矩阵（`fixtures/routes.json`），规范化路径（拒绝 `..`、编码斜杠、NUL）后逐项放行，其余默认拒绝（`403 route_forbidden`）：

| 分组 | 允许的方法与路径 | 代理与安全约束 |
| --- | --- | --- |
| 启动与导航 | `GET /app`、`GET /room`、`GET /room/{roomID}/channel`（支持 `status`/`keyword`/`limit`）、`GET /channel/message-heads`、`GET C` | 必须透传 `X-Conflua-Active-Agents` 与 `X-Conflua-Total-Count`；归档频道仅只读查看 |
| 工作台只读 | `GET C/snapshot`、`GET C/metadata`、`GET C/activity`、`GET C/member/tree`、`GET C/queue`、`GET C/message`、`GET C/message/{messageID}`、`GET C/message/by-seq/{seq}`、`POST C/message/updates` | `POST C/message/updates` 按现有只读批查询处理并受 `Origin` 校验 |
| 频道任务（首期只读） | `GET C/task`、`GET C/task/{taskID}`、`GET C/task/by-seq/{seq}` | 支撑任务列表与只读 DAG 视图；拒绝全部 `POST/PATCH/DELETE C/task*` |
| 远程派发、图片与中断 | `POST C/message`、`GET C/publication/{publicationID}`、`POST C/image`、`GET C/image/{imageID}`、`POST C/member/{memberID}/interrupt` | 写请求强制 `Origin` 校验；`GET C/image/{id}` 校验图片 MIME、强制 `X-Content-Type-Options: nosniff` 并覆写 `Cache-Control: private, max-age=0, must-revalidate` |
| 实时事件 | `GET C/event`、`WS C/event/stream` | 仅 `C/event/stream` 允许 WebSocket 升级且强制校验 `Origin` |
| 默认拒绝 | `/preferences*`、`/diagnostics*`、`/session*`、`/capability*`、房间/频道/成员/群组/任务写操作（含 `archive`/`unarchive`/`clear`）、`POST C/member/{id}/resume`、`DELETE C/queue*`、`/terminal*` | 响应 `403 route_forbidden`；前端对应 UI 全部隐藏且零业务请求 |

- **统一错误体契约（对齐 `web/src/services/api.ts`）**：Gate 自身生成的所有非 2xx 业务错误均返回 `Content-Type: application/json` 与 `{ "code": "...", "error": "...", "requestId": "..." }` 并带 `X-Request-Id` 响应头，固定错误码：`grant_missing`（401）、`grant_revoked`（401）、`route_forbidden`（403）、`origin_forbidden`（403）、`instance_not_found`（404）、`pairing_rate_limited`（429，带 `Retry-After`）、`pairing_expired`（410）、`instance_offline`（503）、`upstream_timeout`（504）。
- **静态资源安全头**：Gate 托管 `web/dist-mobile/` 时强制返回 `Content-Security-Policy`（禁止内联脚本与外域脚本、`frame-ancestors 'none'`、`base-uri 'none'`）、`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer`。

### 5. PC 端分层与桌面桥接（`src/conflua/`）

- `application/remote_access/`（`ports.py`、`allowlist.py`、`service.py`）与 `application/dto/remote_access.py`、`application/errors/remote_access.py`：遵循 `docs/design/backend-architecture.md`，不导入 SQLAlchemy/FastAPI/pywebview。
- `infrastructure/remote_access/`（`store.py`、`protocol.py`、`tunnel.py`、`asgi_dispatch.py`、`dependencies.py`）：
  - `store.py` 独立管理 `~/.conflua/remote_access.db`（WAL + `BEGIN IMMEDIATE`、启动自建表与版本校验、POSIX 文件权限 `0600`，与 `database.url` 隔离）。
  - `asgi_dispatch.py` 直接向 FastAPI `app` 派发 HTTP 与 WS scope，不依赖回环端口，天然免疫动态端口漂移。
  - `tunnel.py` 在 `LocalApiServer` 所在的 uvicorn 事件循环上运行，按 `grant_id` 索引在途 HTTP/WS 任务，撤销或关闭远程访问时立即 cancel 并等待收尾。
- `bootstrap/remote_access.py` + `bootstrap/desktop.py` + `bootstrap/settings.py` + `application/config.py`：新增 `RemoteAccessSettings`（校验超时、重连与限流上限，`extra="forbid"`）；扩展现有 `DesktopWindowBridge` 挂入 `DesktopRemoteAccessBridge`；与 `DesktopExitBridge` 关闭回调联动，退出桌面时优先优雅断开隧道。
- 桌面 UI：`web/src/services/remoteAccessBridge.ts`（对齐 `desktopPathPicker.ts` 模式）与 `web/src/domains/settings/RemoteAccessCard.vue`（挂入 `SettingsPage.vue`），仅在检测到原生桥时渲染。

### 6. 前端双构建与多实例隔离（`web/`）

- **双产物隔离**：`web/vite.config.ts` 新增 `--mode mobile`（`pnpm build:mobile`），入口 `web/mobile.html` → `src/mobileMain.ts`，`base: "/"`，输出 `web/dist-mobile/`，并配置独立 PWA 清单 `public/manifest.webmanifest`；通过能力条件边界与入口隔离确保 `@xterm/xterm` 不进入移动包。桌面 `pnpm build`（`base: "/static/"` → `web/dist/`）完全不变。
- **核心上下文（`web/src/services/runtimeContext.ts`）**：
  - 区分 `mode: "desktop" | "mobile"` 与响应式 `instanceId`，暴露能力配置表 `capabilities`（控制房间/频道/成员/群组/任务/队列/终端/设置/能力目录的操作开关）。
  - **路径严格拆分**：保留 `canonicalChannelPath(channelId, suffix)` 专供 `messageEditorCodec.ts` 与 `messageImageUploads.ts` 校验规范 Markdown 图片引用（`/api/channel/{id}/image/{imgId}`）；所有实际 HTTP/WS/图片预览请求统一经 `resolveApiUrl(canonicalPath)` / `resolveWsUrl(...)` 映射为 `/i/{instanceID}/api/...`。
- **多实例状态与缓存隔离**：
  - `cacheKeys.ts` 在移动模式下为实例级业务键统一加 `conflua:i:${encodeURIComponent(instanceId)}:` 前缀（涵盖 `rooms-order`、`message-dots-initialized`、房间频道列表/顺序/选中频道、草稿、`publication`、已读 `seen-seq`、`task-dag-positions`）；仅 `appearance` 与 `known-instances` 归属浏览器全局。
  - `MobileApp.vue` 的 `<KeepAlive>` key 绑定 `instanceId`；切换实例时统一取消在途请求与订阅，并显式调用各 Store 的 `resetForInstance()`（重点消除 `stores/navigationActivity.ts` 初始化闭包中的 `initializedKey` / `initialized` 残留）。
  - `mobileMain.ts` 跳过 `preferences.load()`，外观走本地存储，人类名称消费 `/access` 返回的只读 `userDisplayName`。
- **撤销与弱网处理**：`api.ts`、`roomEvents.ts` 与 `navigationActivity.ts` 识别 `grant_revoked` / `grant_missing` 时立即停止轮询与重连并跳转配对页；`instance_offline` 或网络异常进入可重试断线态；页面回到前台（`visibilitychange`）先校验 `/access` 再恢复补拉与 WS 订阅。

### 7. 回滚与恢复边界

- **Gate**：独立部署，回滚时停止入口流量并切回上一版本镜像/二进制，无需数据迁移；PC 重连后以 PC 本地授权库为准。
- **桌面端**：关闭远程访问开关即断开出站隧道并保留本地 `~/.conflua/remote_access.db` 授权与撤销记录；不改动业务数据库与打包链，回退提交零残留。
- **移动网页**：独立目录 `web/dist-mobile/`，回滚仅替换 Gate 静态包，不影响桌面 `web/dist/`。

## Implementation steps / 实施步骤

1. **T01（协议契约与公网 Gate）**：在 `gate/` 建立独立 Go module，冻结 v1 单连接 WSS 复用协议与 `fixtures/` 黄金夹具，实现完整 Gate 服务、`gate instance` CLI、白名单代理、配对经纪与安全头，通过 `go test -race ./...`。
2. **T02（PC 远程接入与桌面集成，与 T03 并行）**：在 `src/conflua/` 实现独立本地 SQLite 授权库、应用服务、双层白名单、Python WSS 隧道与 ASGI 分发；接入 `DesktopWindowBridge` 与 `RemoteAccessCard.vue`（含配对二维码/链接与并发审批）。
3. **T03（移动外壳、双构建与多实例上下文，与 T02 并行）**：配置 `web/dist-mobile/` 构建与 PWA 元数据，实现 `/i/{instanceID}/` 路由、实例选择/配对页、`runtimeContext.ts`（路径拆分与能力表）及多实例缓存/Store 隔离。
4. **T04（移动工作台裁剪、弱网恢复与全链路验收）**：按统一能力表裁剪 `RoomPage`、`MobileRoomPicker`、`RoomSwitcher`、`ChannelBar`、`MemberPanel`、`MessageDetails`、`MessageQueue`、`TaskPanel`/`TaskDetails`、`AppMenu`；完善相册选图、撤销停流与弱网恢复；执行双 PC + 双浏览器/真机全链路联调与桌面零回归检查。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`R1`，协调根 `D:/SourceCodes/mywork/conflua`（基线 `develop@51cf6ff`），主责 `架构（0SDZVJ3KM00S2）`。
- 阶段授权：频道 `0SDZVDPWM030V` 用户消息 `seq:7` 授权完成新 SpecFlow 意图与计划文档；实施派发待用户审查确认后启动。后续如启用频道 `Task`，动态执行状态维护在频道任务中并引用对应子任务文档。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [协议与公网 Gate](../task/20261204-remote-mobile-access/T01-protocol-and-gate.md) | 无；基线 `develop@51cf6ff` | `gate/` 完整 Go 服务、v1 协议与 `fixtures/` 黄金夹具、`gate instance` CLI；A01、A02、A03、A08 |
| T02 | [PC 隧道与本机授权](../task/20261204-remote-mobile-access/T02-pc-tunnel-and-grants.md) | T01 已验收的 `gate/protocol/v1/` 契约与夹具 | `src/conflua/` 纯 Python 授权库/隧道/ASGI 分发、`DesktopWindowBridge` 与 `RemoteAccessCard.vue`；A01–A04、A07、A08 |
| T03 | [移动外壳与配对路由](../task/20261204-remote-mobile-access/T03-mobile-shell-and-pairing.md) | T01 已验收的 `gate/protocol/v1/` 契约与夹具 | `web/dist-mobile/` 构建与 PWA、`/i/{instanceID}/` 路由、配对流、`runtimeContext.ts` 与缓存隔离；A02、A06、A07、A08 |
| T04 | [移动工作台与全链路验收](../task/20261204-remote-mobile-access/T04-mobile-workbench-and-e2e.md) | T02 已验收交付 + T03 已验收交付 | 工作台能力裁剪（含只读 Tasks）、相册选图、撤销停流与弱网恢复、双 PC + 真机端到端验收；A03–A08 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | unassigned | 无 | 无 | `develop@51cf6ff` | R1 草案完成，待用户评审与实施授权 |
| T02 | unassigned | 无 | 无 | `develop@51cf6ff` | 待 T01 冻结协议与夹具 |
| T03 | unassigned | 无 | 无 | `develop@51cf6ff` | 待 T01 冻结协议与夹具 |
| T04 | unassigned | 无 | 无 | `develop@51cf6ff` | 待 T02 与 T03 交付合入 |

- **集成顺序与共享文件归属**：
  - 依赖图：`T01 → {T02, T03} → T04`（无环、无自依赖）。
  - `T01` 独占 `gate/`（及 `Makefile` 新增的 `gate` 独立目标）。
  - `T02` 与 `T03` 并行期间可写范围严格隔离：`T02` 写 `src/conflua/`、`tests/unit/` 及 `web/src/domains/settings/{RemoteAccessCard.vue,SettingsPage.vue}`、`web/src/services/remoteAccessBridge.ts`；`T03` 写 `web/mobile.html`、`web/public/manifest.webmanifest`、`web/vite.config.ts`、`web/package.json`、`web/src/mobileMain.ts`、`web/src/mobile/`、`web/src/services/{runtimeContext,pairingApi,cacheKeys}.ts`、`web/tests/mobile/`。
  - 共享公共注册文件（`web/src/i18n/{zh-CN,en}.ts`、`gate/protocol/v1/fixtures/` 修订）由主责 `架构` 串行协调合并；`T04` 负责在 `T02` 与 `T03` 合入后统一收口 `web/src/domains/{room,channel}/`、`web/src/stores/`、`web/src/services/{api,roomEvents,channelApi,roomApi,taskApi}.ts` 与 `AppMenu.vue`。
- 分配历史：尚未派发。

## Checks and review / 检查与审查记录

- **检查入口**：
  - Go Gate：`cd gate && go test -race ./... && go vet ./...`
  - Python 后端：`make check`（`mypy` / `ruff`）与 `uv run --locked --no-sync pytest`
  - 前端双构建与门禁：`cd web && pnpm typecheck && pnpm lint && pnpm format && pnpm test && pnpm build && pnpm build:mobile`
  - 桌面发版无回归校验：确认 `packaging/conflua.spec`、`scripts/binary.py`、`.github/workflows/build-desktop.yml` 未引入 Go 依赖，且 `web/dist/` 完整可用。
- **专项联调与真机验证**：双 PC（同业务房间/频道/图片 ID）+ 双浏览器（含 iOS Safari / Android Chrome）验证扫码直达、外部 App 深链接、并发审批、1-RTT 代理、只读 Tasks/DAG、相册传图、Wi-Fi/蜂窝切换恢复、在线与离线撤销、禁用操作零请求。
- **审查状态**：当前为 `R1 Draft`，待用户评审确认后更新为 `Accepted` 并按授权派发。
