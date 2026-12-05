# Intent / 意图：单域名公网 Gate 与移动端远程操控

最后修改时间: 2026-12-04 23:59:30

## Review status / 审查状态

Draft

基于频道 `0SDZVDPWM030V` 审查评估与重新规划讨论（`seq:1`–`seq:7`）起草，待用户确认后进入 `Accepted`。

## Background and goals / 背景与目标

- 用户在一台或多台 PC 上运行 Conflua 与本地 Agent Team（Codex / Antigravity / Claude Code / Grok），离开电脑后希望通过手机浏览器访问唯一公网域名（HTTPS），选择目标 PC，**查看进展（房间、频道、消息、投递状态、队列与只读任务进度/DAG）、向 Agent 派发图文任务，并在必要时紧急中断成员当前轮次**。
- 全链路需满足：**PC 无需暴露公网端口、单域名托管可信移动静态页、本机桌面窗口显式审批设备、持久授权跨重启免重批、单设备随时（含离线）可撤销、最小权限隔离且不破坏现有桌面发版链**。
- 本意图以当前仓库基线（`51cf6ff`）统一收口并替代此前未实施的 3 套共 12 份分散草稿（`20261202-public-gate`、`20261202-desktop-device-grants`、`20261202-mobile-web-control`）。

## Scope / 范围

### 本轮交付范围

1. **独立公网 Gate 服务（`gate/`，独立 Go module）**：
   - 在单一公网域名下接收多台 PC 的出站 WSS 复用连接，支持直连 TLS 及挂在可信反代（Caddy/Nginx）后的 TLS 终结模式。
   - 托管 `web/dist-mobile/` 受信任移动静态资源（附严格 CSP 与 `frame-ancestors 'none'`），负责 `/i/{instanceID}/` 深链接与业务代理路由；避免各 PC 实例在同一浏览器 Origin 下提供可执行页面。
   - 提供配对经纪（限流、短确认码、内存限时领取，明文凭据绝不落盘或入日志）、边缘第一层 API 白名单、Cookie/Origin 校验、头清洗与统一 Conflua JSON 错误响应。
   - 提供 `gate instance` CLI 管理预置实例凭据摘要（新增、列表、轮换、吊销）并输出一键接入配置串。
2. **PC 端远程接入与设备授权（`src/conflua/`，纯 Python 进程内实现）**：
   - 使用项目现有 `websockets` 依赖建立单条出站 WSS 复用隧道，在隧道入口对每次请求/WS 握手执行 **1-RTT 本地原子鉴权**与**第二层 API 白名单校验**，通过进程内 ASGI 直接调用本机 FastAPI，不引入 Go sidecar 子进程，不改动桌面打包与现有 3 平台 CI。
   - 在 `~/.conflua/remote_access.db`（独立本地 SQLite，POSIX `0600`）持久化稳定实例身份、受保护连接凭据与设备授权摘要，与业务 `database.url`（SQLite/PostgreSQL）及 Alembic 迁移链解耦。
   - 首期管理入口仅通过现有 `DesktopWindowBridge`（pywebview 原生桥）向本机桌面窗口暴露，与业务 HTTP 路由彻底隔离；在桌面设置页新增 `RemoteAccessCard.vue`，支持配置接入、查看状态、展示 `/i/{instanceID}/` 配对二维码与链接、处理并发审批和单独撤销设备。
3. **移动网页与双构建工作台（`web/`）**：
   - 新增独立移动构建产物 `web/dist-mobile/`（`base: "/"`、基础 PWA 清单、剔除 `@xterm/xterm`），不改变桌面端 `web/dist/` 构建与运行行为。
   - 新增实例选择（本浏览器历史已知实例 + 手动输入/扫码直达）、配对审批等待与领取、断线重连与撤销回退状态；复用现有响应式工作台（`RoomWorkbench`、`MobileRoomPicker`、`RoomPage`、`TaskPanel`/`TaskDagView`），通过统一能力配置表裁剪写操作与管理入口。
   - 完整实现多实例隔离（传输 URL 与规范 Markdown 图片路径拆分、实例级缓存键与 Pinia Store 重置、离开实例即关流）。

### 明确边界（首期不做）

- 移动端默认拒绝并隐藏：全局偏好读写（`/api/preferences*`）、房间/频道/成员/群组/任务的增删改与归档/取消归档/清空、成员恢复（`POST C/member/{id}/resume`）、删除或清空排队消息（`DELETE C/queue*`）、会话终端（`/terminal*`）、诊断（`/diagnostics*`）、技能/MCP 目录管理（`/capability*`、`session*`）以及任何设备审批/撤销/连接器管理操作。
- 首期仅由桌面端（`conflua.desktop`）提供原生桥管理 UI；核心服务层放在与 `pywebview` 解耦的 `application/remote_access/` 中，为未来无头 `conflua.server` / CLI 管理留出扩展位，但本轮不交付 CLI 审批命令。
- 移动浏览器主题与语言仅保存在本地站点存储；人类成员自定义显示名通过 `/i/{instanceID}/access` 附带只读元数据获取，不开放 `/api/preferences`。

## Acceptance criteria / 验收标准

- **A01（多 PC 接入与隧道安全）**：两台 PC 经各自 `(instanceID, instanceSecret)` 接入同一 Gate 域名，手机选中 A 仅向 A 投递审批和业务流量；仅知晓 `instanceID` 无法接管隧道；同实例合法重连以单调代次（generation）原子替换旧隧道并关闭旧流；重启 Gate 后 PC 自动重连，不改变已授权设备状态。
- **A02（配对审批与 Cookie 领取）**：桌面生成 `/i/{instanceID}/` 配对二维码与链接，手机扫码或输入标识即可发起申请；双端展示同一短确认码，桌面同时显示设备标签、标识摘要与有效期；两部手机同时申请可区分并独立处理；批准一次只产生一条授权，重复批准不增发，拒绝或超时后再批准无效；只有原发起浏览器可领取结果，领取后写入 `Secure; HttpOnly; SameSite=Lax; Path=/i/{instanceID}/` 持久 Cookie；外部 App 点击深链接首跳可直接携带 Cookie 恢复访问；待领取明文仅内存限时保存，不落盘、不入日志。
- **A03（1-RTT 原子鉴权与双层白名单）**：每次业务 HTTP 请求与 WebSocket 握手由 Gate 清洗客户端 Cookie/内部头并注入验证凭据后单跳转发，PC 隧道入口原子校验授权与实例绑定，校验失败立即返回统一 JSON 错误而不触达 FastAPI 业务层；写请求与 WS 握手强制校验同源 `Origin`；两端白名单放行范围严格一致，支持房间/频道列表（含已归档频道只读列表，透传 `X-Conflua-Total-Count` 与 `X-Conflua-Active-Agents`）、频道深链接 `GET C`、快照/元数据/活动/成员树/只读队列/消息读取与批量更新、只读任务列表与只读 DAG（`GET C/task*`）、发布消息与 `publicationId` 查询、图片上传与读取、成员中断及 `C/event` / `C/event/stream`；上述范围外所有接口（含偏好、诊断、终端、各类写管理接口及原生桥操作）均被拒绝且移动 UI 禁用项产生零业务请求。
- **A04（即时撤销与离线撤销）**：桌面撤销某设备授权时先持久化失效状态至 `~/.conflua/remote_access.db`，随即在进程内立刻终止该 `grantID` 的全部活动流并拒绝新请求，同时通知 Gate 清理浏览器侧连接；PC 与 Gate 失联时仍可在桌面撤销，重连后旧凭据立即失效；撤销一台设备不影响同一 PC 上其他已授权设备或另一台 PC 的正常服务。
- **A05（移动工作台操控与体验）**：手机浏览器获批后可进入房间/频道、切换活跃与已归档频道（已归档只读）、查看消息与投递状态、选择接收成员发送文字和相册图片消息、中断成员当前轮次、查看只读队列与只读任务列表/依赖图；关页重开或 Gate 重启后持有效 Cookie 免审批恢复；支持基础 PWA 清单添加到主屏幕。
- **A06（多实例隔离与弱网恢复）**：使用具有相同 `roomId`、`channelId`、`imageId` 的 A/B 两台 PC 验证深链接、刷新、图片预览、消息引用/编辑、草稿、未读点、已读序号与任务 DAG 坐标均按实例完全隔离；正文始终保持规范路径 `/api/channel/{channelID}/image/{imageID}`，渲染和预览按当前实例地址解析；断网或切网后重连先核验授权再按原实例与频道游标补拉，响应丢失重试沿用原 `publicationId`；授权被撤销后，已打开页面立即停止事件流与轮询并回到配对入口，与临时断线（`instance_offline`）明确区分。
- **A07（双构建与桌面发版零侵入）**：交替执行桌面构建（`web/dist/`）与移动构建（`web/dist-mobile/`）互不覆盖且各自资源可加载，移动产物不含 `@xterm/xterm`；PC 端无任何外部连接器二进制，`make desktop`、`make binary`、`scripts/binary.py` 与 `.github/workflows/build-desktop.yml` 不新增 Go 工具链依赖且桌面端功能零回归。
- **A08（协议、安全头与部署契约）**：Go、Python、TypeScript 三端共同消费同一组跨语言协议黄金夹具（帧、路由矩阵、错误码、配对状态）；Gate 全部错误响应符合 Conflua `{ code, error, requestId }` JSON 契约；静态托管响应强制启用严格 CSP 与 `frame-ancestors 'none'`；Gate 同时通过直连 TLS 与反代 TLS 两种配置验证。

## Workload and decomposition / 工作量与拆分

- 相比旧规划拆成 3 套 12 份文档带来的同步漂移，本变更收口为 **1 套统一 Intent + 1 份总 Plan + 4 个垂直子任务（T01–T04）**：
  - `T01`（协议契约与公网 Gate，`gate/`）先行冻结跨语言黄金夹具与单连接 WSS 复用协议，并交付可独立运行的 Go Gate 服务。
  - `T01` 验收后，`T02`（PC 远程接入与桌面集成）与 `T03`（移动外壳、双构建与多实例上下文）写入范围互不重叠，可并行实施。
  - `T04`（移动工作台裁剪、弱网恢复与全链路验收）依赖 `T02` 与 `T03`，完成能力裁剪、状态隔离收口与双 PC/真机联调。

## Questions and decisions / 未决问题与决定

1. **为什么移除桌面端 Go sidecar 连接器？** — Conflua 已内置 `websockets>=17.4` 与进程内 FastAPI，纯 Python 进程内 WSS + ASGI 分发消除了跨平台 Go 编译、PyInstaller 打包、IPC 管道、孤儿进程和 3 平台 CI 装 Go 的高昂维护成本。
2. **为什么采用单连接复用与 1-RTT 随帧鉴权？** — Conflua 移动流量为低 QPS JSON、≤10MB 图片与单条事件 WS；合并控制与数据为单条出站 WSS 并由 PC 在请求入口原子核验，消除双连接半开态、将公网 RTT 减半，并从根源消除 Gate/PC 跨网 `verify` 与 `revoked` 竞态。
3. **为什么采用 `SameSite=Lax` 而非 `Strict`？** — 手机从微信/短信/备忘录等外部 App 点击深链接属于跨站顶层导航，`Strict` 会导致首跳不带 Cookie 误判未授权；`Lax` 配合写请求/WS 强制 `Origin` 校验与严格 CSP 兼顾安全与深链接可用性。
4. **首期移动端是否纳入频道任务（Tasks）？** — 纳入**只读 Tasks**（列表与 DAG 视图共用 `GET C/task*`），满足离机盯进度刚需且零写面风险；暂不开放移动端创建/编辑/删除任务。
5. **原 `0c19510` 提交的 12 份 `20261202-*` 文档如何处置？** — 待用户在审阅本方案时确认是直接删除还是移入 `docs/archives/`，本轮先保留原样不擅自删除。

## Risks and review / 风险与审查记录

- **同源多实例 XSS 放大风险**：单域名下各实例 Cookie 靠 `Path=/i/{instanceID}/` 隔离，但同源静态页一旦存在 XSS 即可跨路径 `fetch`。缓解措施：Gate 托管静态页强制严格 CSP + `frame-ancestors 'none'`，Markdown 保持 `html: false`，所有渲染链接与图片 URL 经白名单形态校验。
- **已缓存图片的撤销后可见性**：后端 `images/routes.py` 默认返回 `Cache-Control: private, max-age=31536000, immutable`。Gate 代理图片响应时可按策略覆写为 `private, no-store`（或明确记录浏览器内存/磁盘缓存边界），计划阶段固定为 Gate 对移动端图片响应覆写 `Cache-Control: private, max-age=0, must-revalidate` 并在撤销后拒绝 304 复验，确保撤销后刷新不再复用旧图。
- **手机端相册图片格式与休眠恢复**：iOS Safari HEIC 转换、中文输入法合成态、后台冻结后 WS 1006 静默断开需在 `T04` 真机（iOS Safari / Android Chrome）专项核验。
- **频道记录**：本意图依据频道 `0SDZVDPWM030V` 消息 `seq:1`–`seq:7` 编写，当前状态为 `Draft`，待用户审查确认后标记为 `Accepted` 并授权启动 `T01`。
