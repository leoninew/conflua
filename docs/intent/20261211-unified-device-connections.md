# Intent / 意图：unified-device-connections

最后修改时间: 2026-12-11 16:20:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状痛点**：
  - 当前连接管理暴露了「网关（Gateway）」与「已连接设备（Device）」两层概念，但「网关」在不同端语义冲突：PC 端指本机向外发布公网隧道的中继服务器，Android 端则把公网中继域名（1:N）和局域网单机地址（1:1）塞进同一列表，造成局域网电脑“既是网关又是设备”的割裂体验。
  - 用户从 PC 复制的是完整访问地址（`http://<LAN-IP>:<port>` 或 `https://<gate>/remote/pair?instance=<id>`），却容易在“添加网关”中被拒（`instance_not_allowed`），或在 Android 端跨公网域名粘贴时丢失 `instanceId`，且未完成配对或目标离线时不会留存在设备列表。
  - 同一台 PC 同时配置了局域网和公网地址时，设备会被隐藏在不同网关之后或重复展示，用户无法在一处看到全部设备并自然切换。
  - PC 端「已连接设备」还受本机激活的公网发布网关过滤（`filterLocalPeersByGateway`），导致“本机如何对外发布”与“本机要连哪些远端设备”错误耦合。
- **目标**：
  - 以**「设备（Device）」为唯一一级用户概念**，在所有端的「连接管理（`/connections`）」取消顶层「网关」区块，统一为单一设备列表与单一「+ 添加设备」地址输入框（随便粘贴局域网或公网完整地址即可自动识别，添加即留存为设备）。
  - 采用 **方案 B（按 `instanceId` 聚合多通道）**：同一台物理 PC（同 `instanceId`）的局域网与公网地址聚合为同一张设备卡片下的多条连接通道，展示 `局域网` / `公网` 通道标签；点击设备走智能选路（优先局域网、不可达自动回退公网），同时支持手动指定通道连接或单独移除某条通道，且对话过程中绝不无预警自动切源重载。
  - **收口「公网中继」概念**：仅在 PC 端「设置 → 连接」保留本机对外发布的「局域网访问」「公网中继（默认 `https://conflua.preflite.cn`）」与「已授权设备审批」，并彻底解除本机发布配置对 PC 端远端设备列表的过滤。
  - **保持 Android Thin-Shell 远程静态文件架构**：保留按 Origin 隔离的 `WebViewProfile` / Cookie / `WebViewEgress` 安全边界，把原生 `ServerProfiles` 从“纯网关表”升级为“统一设备+多通道表”，跨 Origin 切设备直达目标聊天室/配对页，且原生离线兜底页同步升级为统一设备列表（支持断公网时直接添加并连接局域网设备）。

## Scope / 范围

- **本轮交付范围**：
  1. **PC 后端（`src/conflua/`、`tests/`）**：远端设备通道添加时对 LAN 自动非阻塞探测 `instanceId`/主机名、离线不阻断保存、同地址幂等去重、按 `instanceId` 同步设备名、支持按设备/按单通道删除及优化 LAN 短超时探测。
  2. **Android 原生壳与离线页（`mobile/`）**：`ServerProfiles` 升级 V4 统一设备+多通道持久化与老数据平滑迁移；`GateUrlPolicy` 统一解析 LAN/Gate 完整设备地址；`GatewayReachabilityProbe` 支持 LAN `/lan/access` 身份探测与 Gate `/gate/access` 在线探测；`MainActivity` 提供 V4 设备桥接、并行智能选路（LAN 优先回退公网）、跨 Origin 直达目标 `entryUrl`、原生离线页（`GateOfflinePage` + `mobile/www/index.html` 与 `assets/public/index.html`）全面升级为统一设备管理。
  3. **Web 前端（`web/`）**：统一地址解析器与按 `instanceId` 设备聚合领域模块；`ConnectionsPage.vue` 移除网关卡片；`RemoteHostsSettingsCard.vue` 统一承载 PC/Android/H5 设备列表与多通道管理；`DesktopPeerDialog.vue` 改为单输入框自动识别且离线可保存；`DesktopPeerSwitcher.vue` 按设备聚合且管理入口统一指向 `/connections`；`SettingsPage.vue` 与 `RemoteGatewaysCard.vue` 收口为纯 PC 本机公网中继发布；接入 Android V4 桥接、老 `knownInstances` 迁移与授权状态回写；更新中英文 i18n。
  4. **文档与验收（`docs/`、`mobile/README.md`、`help/content/guide/remote-access.md`）**：同步架构文档、使用指南与 SpecFlow 验证报告。
- **不在本轮范围**：
  - 不改变 Android Thin-Shell 远程静态文件加载模式（不改为 APK 内置前端包）。
  - 不改动公网 `gate/` Go 服务端协议与现有配对 6 位确认码安全模型。
  - 不在聊天室对话中途引入后台定时切源自动重载。

## Acceptance criteria / 验收标准

- A01：所有端的「连接管理（`/connections`）」不再展示「网关」卡片，统一展示一份平铺的设备列表（PC 端置顶「本机」）与单一「+ 添加设备」入口。
- A02：用户在「+ 添加设备」单输入框粘贴局域网地址（`http://<LAN-IP|localhost|*.local>:<port>`，兼容 `/static/`）或公网完整配对/访问链接（`https://<gate>/...?instance=<id>`）均能自动识别；粘贴不含 `instance` 的纯 HTTPS 域名时给出清晰引导提示。
- A03：添加地址后无论目标当前在线、未配对还是离线，均立刻留存在设备列表中（不丢弃 `instanceId`，不因未完成配对而消失）；重复添加同一通道幂等复用。
- A04：同一台物理 PC（同 `instanceId`）同时添加了局域网与公网地址时，在 PC 端与 Android 端自动聚合为同一台设备（1 张卡片展示多条通道徽章）；LAN 通道离线添加后在首次连通获知 `instanceId` 时自动归并；重命名设备同步生效于其下全部通道；支持单独移除某条非活跃通道或移除整台设备。
- A05：多通道设备点击连接采用统一智能选路优先级：`LAN(可达且已授权) > Gate(可达且已授权) > LAN(可达) > Gate(可达) > 离线提示`；同时支持通过菜单显式选择指定通道（局域网或公网）连接或单独配对；聊天室对话中途不自动切源重载。
- A06：PC 端「设置 → 连接」仅聚焦本机对外访问（局域网直连、公网中继配置、已授权设备审批），且本机停用或切换公网中继不影响「连接管理」及设备切换器中已添加远端设备的展示与使用。
- A07：Android 原生壳保留按 Origin 隔离的 `WebViewProfile` / Cookie / `WebViewEgress` 与跨设备客户端偏好共享；跨 Origin 切换公网设备直达目标 `/?instance=<id>`（不再落回中间页或丢失 `instanceId`）；零设备冷启动落至连接管理空态引导；原生离线页展示同一份设备列表并支持直接添加/切换局域网或公网设备；老版本网关数据与已保存 `knownInstances` 平滑迁移不丢失。
- A08：后端（`pytest`、`mypy`、`ruff`）、Android（`gradlew testDebugUnitTest`）与前端（`vitest`、`vue-tsc`、`eslint`、`prettier`）全部检查通过且 `git diff --check` 无异常。

## Workload and decomposition / 工作量与拆分

- 本次变更横跨 Python 后端（`src/conflua/`）、Android 原生与离线页（`mobile/`）、Vue Web 前端（`web/`）三个互不重叠的目录，适合按目录与锁定契约拆分为 3 个并行实施子任务 + 1 个主责集成验收收口任务：
  - `T01`（`后端开发`）：PC 后端 `src/conflua/` + `tests/`（非阻塞 LAN 身份探测、幂等去重、同 `instanceId` 名称同步、按设备删除、短超时探测）。
  - `T02`（`打杂`）：Android 原生壳与离线页 `mobile/`（V4 统一设备+多通道存储与迁移、地址解析、并行智能探测、跨源直达、离线页升级与单测）。
  - `T03`（`前端开发`）：Web 前端 `web/`（统一地址解析与设备聚合、连接管理与添加弹窗重构、PC 设置页收口、Android V4 桥接与 H5 适配、i18n 与单测）。
  - `T04`（`产品` 主责）：跨端真 Diff 审查、必要集成胶水修平、全量前后端与 Android 复测、文档更新（`mobile/README.md`、`help/content/guide/remote-access.md`）及验证报告留痕。

## Questions and decisions / 未决问题与决定

- **Q1（多通道表达方式）**：同一台 PC 同时有局域网与公网地址时，按方案 A（两条记录）还是方案 B（按 `instanceId` 聚合多通道）？
  - **决定**：用户明确选定 **方案 B**（频道 `0SG9BE9AC00K9` 消息 `#40`）。
- **Q2（未配对/离线添加是否留存）**：添加地址但尚未完成 6 位码配对或目标离线时是否立刻留存在设备列表？
  - **决定**：采纳建议——**立刻留存**（消息 `#39` / `#40`）。
- **Q3（Android 静态文件加载架构）**：是否保持 Thin-Shell 加载远端静态文件 + 原生壳托管统一设备列表与偏好？
  - **决定**：采纳建议——**保持远端静态文件加载**，将原生存储升级为统一设备+多通道模型（消息 `#39` / `#40`）。
- **Q4（智能选路优先级）**：多通道设备点击连接时如何兼顾局域网优先与不打断已授权体验？
  - **决定**：主责锁定优先级 `LAN(reachable & authorized) > Gate(reachable & authorized) > LAN(reachable) > Gate(reachable) > offline`，并提供菜单手动选通道入口；仅在用户主动切换/连接或冷启动/离线重试时选路，绝不在聊天中途自动切源重载。

## Risks and review / 风险与审查记录

- **风险 1（旧版 Web 静态资源与新版 Android APK 短暂共存）**：公网 Gate 或未升级 PC 托管的旧 Web 包可能仍调用 V3 `getShellInfo().gateways` / `addGateway` 等方法。
  - **缓解**：Android `ServerProfiles.buildShellInfoJson()` 保留 `activeGateway` / `gateways` / `gatewayCount` / `defaultGatewayOrigin` 兼容字段，`MainActivity.ShellActions` 保留原有 V3 方法兼容转发，避免线上滚动升级期间白屏或报错。
- **风险 2（纯 H5 浏览器跨 Origin 同源隔离）**：普通手机浏览器无原生共享存储，跨 Origin 无法在前端共享设备列表。
  - **缓解**：H5 保持同一「+ 添加设备」入口，同 Origin 设备立刻入表留存，跨 Origin 地址自动识别并跳转过去，附轻量说明引导。
- **风险 3（离线添加 LAN 地址无法立即得知 `instanceId`）**：离线时无法请求 `/lan/access`。
  - **缓解**：允许先以 `instanceId = ""` 留存设备，后续点击连接或首次探测连通拿到 `instanceId` 时，后端与 Android 壳均自动补齐并触发同 `instanceId` 设备合并。
- **授权与确认记录**：频道 `0SG9BE9AC00K9` 消息 `#36`（发起审视）、`#39`（产品与架构方案）、`#40`（用户明确确认“方案b，其他采纳建议。$conflua:specflow 记录任务，$conflua:lead 统筹和验收”）。
