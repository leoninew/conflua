# Intent / 意图：单域名公网 Gate 与移动端全功能远程操控

最后修改时间: 2026-12-05 09:12:30

## Review status / 审查状态

Accepted

频道 `0SDZVDPWM030V` 用户在 `seq:25` 授权于独立 worktree（`D:/SourceCodes/mywork/conflua-remote-access`）推进实施。原 `0c19510` 提交的 12 份未实施 `20261202-*` 文档已删除。

## Background and goals / 背景与目标

- 用户在一台或多台 PC 上运行 Conflua 与本地 Agent Team，离开电脑后希望用手机浏览器打开唯一公网域名，选定目标 PC，**像在 PC 端一样全功能操作 Conflua**（房间、频道、成员、群组、任务/DAG、消息、图文/技能、队列、中断/恢复、终端与设置全部可用）。
- 整体方案追求**聚焦、轻量、可落地**：
  - PC 端内置纯 Python 进程内出站隧道，免配置每台 PC 的子域名、免安装第三方隧道软件、免改动现有桌面打包与 CI 链；
  - 复用现有同一套前端（`web/dist/`），不拆第二套移动前端、不裁剪业务功能；
  - 公网 Gate 做成极简通用 L7 反向代理，后续前后端新增普通业务接口无需改动和重部署 Gate；
  - 设备审批与撤销严格隔离在本机桌面原生桥，支持持久授权免重批及在线/离线即时撤销。

## Scope / 范围

### 本轮交付范围

1. **Web 端远程接入壳（`web/`，复用现有 `web/dist/`）**：
   - 在现有前端内增加远程模式入口：已知实例选择、输入/扫码直达实例、配对申请、短确认码展示、等待审批与 Cookie 领取、撤销/离线回退。
   - 保持全部 `/api/*` 路径与完整业务功能不变：Axios 请求统一附带 `X-Conflua-Instance` 头，原生 `WebSocket`（`event/stream`、`terminal`）与渲染后的 `<img src>` 以及页面地址栏深链接附带 `?instance=<id>`。
   - 单域名多实例隔离：为实例级 `localStorage` 缓存键加 `instanceID` 前缀，切换实例时重置关联 Pinia Store；收到 `grant_revoked` 立即停流停轮询退回配对页；补充移动端相册选图入口。
   - 提供 Vite 本地模拟中间件，无需公网 Gate 即可直连本机 Conflua 完成阶段一开发与测试。
2. **PC 端内置隧道与本机审批（`src/conflua/` + 桌面设置卡片）**：
   - 使用项目已内置的 `websockets` 建立单条出站 WSS 复用隧道，收到请求后在本地完成 **1-RTT 原子鉴权**，直接通过进程内 **ASGI** 派发给本机 FastAPI（所有 `/api/*` HTTP 与 WS 通用透传，免疫动态回环端口变化）。
   - 使用独立本地 SQLite（`~/.conflua/remote_access.db`，与业务 `database.url`/PostgreSQL 与 Alembic 迁移链解耦）保存实例配置与已授权设备摘要（256-bit 随机不透明 Token 的 SHA-256 摘要，明文不落盘不入日志）。
   - 扩展现有 `DesktopWindowBridge`（pywebview 原生桥）承载全部远程管理操作（配置接入、启停隧道、查看待批请求、批准/拒绝、设备列表与撤销），严禁暴露到 HTTP 路由；桌面端提供 `RemoteAccessCard.vue`（含配对二维码/链接）及全局待审批提示。
   - 提供轻量本地 Mock Gate 测试脚本，无需公网部署即可在本地完成 `web/dist/` ↔ 真实桌面端全链路端到端闭环验收。
3. **极简公网 Go Gate（`gate/`，独立 Go module 单二进制）**：
   - 托管同一份 `web/dist/` 静态资源（`/static/` + SPA 回退，附严格 CSP）。
   - 接收多台 PC 出站 WSS 隧道（实例凭据校验与单调代次替换），提供 `gate instance` CLI 管理预置实例摘要。
   - 提供 `/gate/access`、`/gate/pairing*` 配对经纪（限流、短确认码、内存限时领取、下发按实例命名的 `conflua_grant_<instanceID>` `Secure; HttpOnly; SameSite=Lax; Path=/` Cookie）。
   - 提供通用 HTTP/WS 反向代理（按 `X-Conflua-Instance` / `?instance=` 路由、精准提取目标 Cookie 并剥离其余全部 Cookie 与外部 `X-Conflua-*` 头、写请求与 WS 强校验同源 `Origin`、支持直连 TLS 或反代 TLS）。

### 明确边界（首期不做）

- 不做移动端功能裁剪能力表，不拆分独立 `web/dist-mobile/` 产物，不维护逐条业务 API 白名单/黑名单（管理面仅限本机桌面 `DesktopWindowBridge`，已授权手机代表本机用户本人操作 Conflua）。
- 首期不做 PWA 离线壳、前端大图压缩、Gate 实例热加载、配对锁定开关等边角增强；后续按需迭代。
- 不改动 `packaging/conflua.spec`、`scripts/binary.py` 与 `.github/workflows/build-desktop.yml`。

## Acceptance criteria / 验收标准

- **A01（多 PC 接入与通用代理）**：两台 PC 经各自 `(instanceID, instanceSecret)` 通过纯 Python 进程内出站 WSS 隧道接入同一公网 Gate；仅知晓 `instanceID` 无法接管隧道；同实例合法重连以单调代次（generation）原子替换旧隧道并关闭旧流；重启 Gate 后 PC 自动重连；Gate 通用透传全部 `/api/*` HTTP 与 WebSocket 请求及业务响应头，新增普通业务接口无需修改 Gate。
- **A02（本机审批与持久 Cookie）**：桌面生成配对链接与二维码（不含秘密），手机扫码或输入 `instanceID` 发起申请，双端核对同一 6 位短确认码；两部手机同时申请可区分并独立处理，重复批准不增发，拒绝或超时后再批准无效；桌面非设置页亦能收到待批提示；仅原发起浏览器可领取结果，Gate 下发 `conflua_grant_<instanceID>`（`Secure; HttpOnly; SameSite=Lax; Path=/`）持久 Cookie，待领取明文仅内存限时保存，不落盘不入日志；外部 App 点击深链接首跳可直接携带 Cookie 访问。
- **A03（全功能操控与安全边界）**：手机端复用同一套 `web/dist/`，获批后可完整使用房间、频道（含已归档）、成员、群组、任务/DAG、消息、图文/相册选图、技能、队列、中断/恢复、终端与设置，桌面原生桥入口自动隐藏；Axios 统一带 `X-Conflua-Instance`（`/api/*` 路径不改），WS 与 `<img>` 带 `?instance=`（Header 与 Query 冲突时 Gate 返回 `400`）；Gate 剥离其余 Cookie 与客户端 `X-Conflua-*` 头，写请求与 WS 强制校验同源 `Origin`，且任何远程 HTTP 请求均无法执行设备审批、撤销或连接器配置。
- **A04（1-RTT 鉴权与在线/离线撤销）**：PC 隧道入口在 `~/.conflua/remote_access.db` 原子校验 `SHA-256(grantToken)` 与实例绑定后，直接经进程内 ASGI 调用本机 FastAPI；桌面撤销某设备时先持久化失效状态，立即终止该设备在 PC 进程内的活动 HTTP/WS 流并通知 Gate 清理浏览器连接；与 Gate 失联时仍可本地撤销且重连后立即生效；撤销单设备不影响同 PC 其他设备或另一台 PC。
- **A05（多实例隔离与恢复）**：使用含相同 `roomId`、`channelId`、`imageId` 的两台 PC 验证深链接、刷新、图片加载、草稿、未读点、已读序号与本地缓存均按 `instanceID` 完全隔离，Markdown 正文始终保留规范图片路径 `/api/channel/{id}/image/{imgId}`；授权被撤销后已打开页面收到 `401 grant_revoked` 立即停流停轮询并退回配对页，与临时断线（`instance_offline`）明确区分；关页重开或弱网恢复后持有效 Cookie 免审批继续使用。
- **A06（零打包侵入与分阶段可测）**：不新增桌面端 Go 依赖与外部隧道工具，桌面打包链与本地桌面功能零回归；`T01`（Web）可通过 Vite 本地中间件直连本机 Conflua 独立测通，`T02`（PC）可通过轻量本地 Mock Gate 完成 Web ↔ 真实 PC 闭环测通，`T03`（Gate）替换 Mock Gate 完成真实公网 HTTPS 终验。

## Workload and decomposition / 工作量与拆分

- 按用户确认的交付节奏收口为 **3 个顺序阶段**（先定极简协议夹具，再依次交付并独立验收）：
  - `T01`：极简 v1 协议夹具 + Web 端远程接入壳与 Vite 本地模拟测试；
  - `T02`：PC 端纯 Python 授权库/WSS 隧道/ASGI 转发 + 桌面审批 UI + 本地 Mock Gate 闭环联调；
  - `T03`：公网独立 Go Gate 通用代理服务与真实公网终验。

## Questions and decisions / 未决问题与决定

1. **为什么保留完整功能而非裁剪移动端？** — 手机端核心价值就是随时像 PC 端一样完整掌控 Agent Team，去掉功能裁剪与 API 白名单后工作量减半且避免两套前端漂移；唯一需要隔离在本机的设备授权管理面本身就在 `DesktopWindowBridge` 原生桥上。
2. **为什么选「256-bit 不透明 Token + `HttpOnly` Cookie」而非 JWT + `Bearer`？** — 每次请求都直达 PC 本地 SQLite（`<0.2ms`），无需 JWT 无状态验签，不透明 Token 天然支持 0 延迟撤销且无 Refresh 轮换复杂度；`HttpOnly` Cookie 抗 XSS 窃取，并原生兼容 Axios、`<img>` 与 `WebSocket`。
3. **为什么采用 `X-Conflua-Instance` Header + 2 处 `?instance=` 兜底？** — 单域名下免去子域名运维和 `/i/{id}/` 路径改写，保留全部 `/api/*` 与前端业务路由原样不变，仅在浏览器不支持自定义头的原生 `WebSocket` 与 `<img>`（及深链接锚点）附带 `?instance=`，冲突直接 `400` 拒绝。
4. **旧文档处置**：按用户消息 `seq:21` 指令，已直接删除原 `0c19510` 提交的 12 份 `20261202-*` 远程接入文档。

## Risks and review / 风险与审查记录

- **单域名同源 XSS 放大风险**：多台 PC 共用同一公网 Origin，缓解措施为 Gate 托管静态页强制严格 CSP（禁内联与外域脚本、`frame-ancestors 'none'`）、响应附加 `Cross-Origin-Resource-Policy: same-origin`、Markdown 保持 `html: false`，且 Gate 仅向目标 PC 转发其对应的单个 `grantToken`。
- **单 WSS 复用流控与休眠恢复**：需在 v1 帧协议中保证控制帧（心跳、撤销、配对、reset）绝对优先于大块数据帧，并对单流做有界流控与双向心跳看门狗，防止 10MB 传图阻塞心跳或 PC 休眠后连接僵死。
- **审查记录**：频道 `0SDZVDPWM030V` `seq:19`–`seq:21` 确认聚焦方向并授权重写，当前状态为 `Draft`，待用户确认后推进为 `Accepted` 并授权启动 `T01`。
