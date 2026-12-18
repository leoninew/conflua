# Intent / 意图：multi-gateway-access

最后修改时间: 2026-12-18 13:00:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状与问题**：
  - 当前本机公网网关接入（GATE）采用「多条可保存、最多单条激活」模型（`config.enabled` + 单一 `config.gate_url` + 单实例 `RemoteAccessTunnelClient`）。
  - 交互上与「局域网多网卡按需监听」（每行独立 Switch 开关、支持多网卡并发监听）不对称：网关需要点击卡片主体互斥切换，且「停用」藏在 `...` 菜单内；同时无法在一台主机上并发接入多个网关（例如默认公网网关 + 公司内网/自建网关）。
- **目标**：
  - 支持本机同时启用 0～N 条公网网关隧道（按网关独立启停、各自维护连接状态与错误提示），并将「设置 → 连接 → 网关」的交互统一为与局域网网卡一致的每行 Switch 开关 + 各自二维码与复制地址入口。
- **约束**：
  - 公网 Go Gate（`gate/`）零协议改动、零重新部署；
  - 向后兼容现有单网关配置（`enabled` + `gate_url`）的无感迁移；
  - 遵循 D01–D04 已确认决策，按 `T01`–`T04` 推进实现与独立验收。

## Scope / 范围

- **包含（最小闭环）**：
  - **配置与向后兼容**：`src/conflua/application/dto/preferences.py`、`src/conflua/application/dto/remote_access.py`、`src/conflua/application/remote_access/ports.py`、`src/conflua/infrastructure/remote_access/config_store.py`、`src/conflua/infrastructure/remote_access/store.py` 支持按网关持久化启停状态（兼容读取旧 `enabled + gate_url`）；
  - **多隧道管理池**：`src/conflua/infrastructure/remote_access/tunnel.py` 与 `src/conflua/bootstrap/remote_access.py` 封装多路隧道池，按已启用网关集合增量启停与重连，分别上报每条网关的 `enabled`、`connectionStatus`、`lastError`、`connectedAt`、`pairingUrl`；
  - **配对审批回包路由**：`src/conflua/application/remote_access/pairing.py` 与 `src/conflua/application/remote_access/service.py` 在 `PendingPairing` 中记录来源 `gateway_id`，审批结果按 `gateway_id` 回发到对应隧道，停用单条网关仅清理该网关的待审批请求；
  - **本地 API 与桌面桥接**：`src/conflua/interfaces/http/local_remote_access.py`、`src/conflua/bootstrap/desktop_bridge.py` 暴露按网关启停接口并输出逐网关状态快照；
  - **前端设置与本机连接地址弹窗**：
    - `web/src/services/remoteAccessBridge.ts` 适配逐网关状态与启停接口；
    - `web/src/domains/settings/RemoteGatewaysCard.vue` 采用「思路 1」布局：取消卡片主体点击切换，`...` 贴最右边缘与下方卡片对齐、`Switch` 紧贴 `...` 左侧，每条网关下方独立展示各自报错（对齐 `RemoteLanAccessCard.vue`）；宽屏保留快捷入口，窄屏 / 触屏（`<= 640px` 或 `pointer: coarse`）行内收敛为 `[Switch] [...]`（2 槽），将「复制地址」「查看二维码（点击弹层/抽屉，不依赖 hover）」「刷新」「重命名」「删除」收入 `...`（已启用网关禁止删除）；
    - `web/src/domains/remote/localConnectionAddresses.ts` 与 `web/src/domains/remote/LocalConnectionAddressDialog.vue` 复用 `lanItems` 多行样式，将单一网关地址展示扩展为多条已启用网关列表；
  - 补齐对应前后端单元测试与双语文案。
- **可选增强（启动实现前再确认是否纳入首期）**：
  - `remote_device_grants` 补充来源网关字段（含 SQLite 迁移）并在「授权管理」按网关展示与细分撤销。
- **不包含**：
  - 不改动公网 Go Gate（`gate/`）服务端协议与部署；
  - 不拆分多套设备标识或设备凭据（各网关统一复用本机 `server_device_id` 与 `device_secret`）；
  - 不改动 Android 原生壳与 PC 远端代理（`peer_proxy` / `peer_store`）现有多 endpoint 模型。

## Acceptance criteria / 验收标准

- A01（并发与配置兼容）：本机可同时启用多条网关（0～N），单条网关开关、断线重连或报错互不影响；已有旧单网关配置升级后自动映射为对应单条已启用网关。
- A02（配对路由正确性）：经网关 A 发起的配对请求批准/拒绝时准确回包到网关 A 隧道，不串发到网关 B；停用网关 A 时仅清理网关 A 的待审批请求，不影响网关 B 与已有已授权设备。
- A03（前端交互与响应式一致）：「设置 → 连接 → 网关」每条记录均具备独立 `Switch`（紧贴最右 `...` 左侧）与逐行状态/报错，卡片主体不可点击；宽屏仅已启用行展示行内快捷入口，窄屏/触屏行内收敛为 `[Switch] [...]` 且支持通过菜单查看二维码与复制地址；「本机连接地址」弹窗可展示并复制所有已启用网关的配对地址。
- A04（质量门禁）：后端（`ruff` / `mypy` / `pytest`）与前端（`format` / `lint` / `typecheck` / `vitest`）全量通过，无新增警告。

## Workload and decomposition / 工作量与拆分

- **预估工作量**：
  - 最小闭环约 **1～2 天**（后端约 10～15 个源码文件 + 9 个测试文件；前端约 4 个核心源码文件 + i18n + 5～6 个测试文件）；
  - 若叠加 Grant 来源网关细分与数据库迁移约 **+0.5～1 天**。
- **任务拆分**（详见总计划 [20261218-multi-gateway-access.md](../plan/20261218-multi-gateway-access.md)）：
  - `T01`（[backend-multi-gateway-config-and-tunnel-pool](../task/20261218-multi-gateway-access/T01-backend-multi-gateway-config-and-tunnel-pool.md)）：后端配置兼容迁移、多隧道池、按 `gateway_id` 配对回包路由、本地 API / 桌面桥接与后端单测；
  - `T02`（[web-multi-gateway-settings-and-address-ui](../task/20261218-multi-gateway-access/T02-web-multi-gateway-settings-and-address-ui.md)）：前端桥接、思路 1 响应式网关卡片（含触屏二维码弹层）、多网关连接地址弹窗、双语文案与前端单测（按冻结契约可与 `T01` 并行）；
  - `T03`（[multi-gateway-help-docs-sync](../task/20261218-multi-gateway-access/T03-multi-gateway-help-docs-sync.md)）：中英文帮助文档同步（依赖 `T01`、`T02`）；
  - `T04`（[multi-gateway-integration-verification](../task/20261218-multi-gateway-access/T04-multi-gateway-integration-verification.md)）：独立 diff 审查、全量门禁与双网关并发/配对/迁移实测及验证报告（依赖 `T01`、`T02`、`T03`）。

## Questions and decisions / 未决问题与决定

- **D01（设备标识与凭据复用，已确认）**：多网关并发时，所有网关统一复用本机同一套设备标识（`server_device_id`）与设备凭据（`device_secret`），不做按网关拆分或派生，保持现有 `DeviceIdentityStore` 与客户端跨网关设备归并逻辑一致（用户于 2026-12-18 确认）。
- **D02（网关卡片与移动端 UI 交互，已确认采用思路 1 / 宽屏 1B）**：取消整行点击切换；`...` 贴卡片最右边缘与下方「连接管理 / 授权管理」垂直对齐，`Switch` 紧贴 `...` 左侧；逐行下方挂载各自报错（对齐 `RemoteLanAccessCard`）；宽屏（`> 640px` 且精确指针）已启用行保留 `[QR] [复制] [Switch] [...]`（1B），窄屏 / 触屏（`<= 640px` 或 `pointer: coarse`）行内收敛为 `[Switch] [...]`（2 槽），将「复制地址」「查看二维码（点按弹层展示大号二维码 + 复制地址，替代不可达 hover）」「刷新」「重命名」「删除」收进 `...`（用户授权 Lead 按理解拍板，2026-12-18 锁定）。
- **D03（授权管理粒度，已确认）**：首期维持现有 `remote_device_grants.access_mode = "gate"`，不新增 SQLite schema 迁移，各网关靠独立 Origin Cookie 与既有静默换证机制兼容（用户授权 Lead 按理解拍板，2026-12-18 锁定）。
- **D04（默认开关与数量上限，已确认）**：通过「添加网关」新增的网关默认关闭（`enabled = False`），不设硬性同时启用数量上限，由多隧道池按条目独立管理生命周期与优雅关闭（用户授权 Lead 按理解拍板，2026-12-18 锁定）。

## Risks and review / 风险与审查记录

- **风险**：
  - 多条出站隧道并存时需注意优雅关闭、应用退出清理及网络切换重连风暴控制；
  - `PendingPairing` 与 `device_auth` challenge 清理边界需严格按网关隔离，避免单网关波动误清其他网关进行中的配对；
  - 所有网关复用同一 `server_device_id` 与 `device_secret` 的前提是用户信任所添加的各网关（若接入不可信第三方网关存在凭据复用面，应在文档/提示中明确）。
- **当前状态**：2026-12-18 用户授权 Lead 按理解拍板 D02（1B）/D03/D04，拉起 Antigravity + Gemini 4 Neon 会话推进实施与验收。
