# Task / 子任务 T03：web-unified-connections

最后修改时间: 2026-12-11 16:31:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261211-unified-device-connections.md`
  - 总计划：`docs/plan/20261211-unified-device-connections.md`（`rev1`，任务 ID `T03`）
- **交付与验收**：覆盖 `A01`–`A08` 中 Web 前端全部界面、领域模型、PC/Android/H5 适配、i18n 与前端单元测试。
- **工作范围与直接依赖**：
  - 允许修改：`web/` 下源码、测试与样式文件，以及本子任务文档。
  - **禁止修改**：`src/`、`tests/`、`mobile/`、`gate/`。
  - 直接前置依赖：无（基于 `develop` @ `827d705`，严格遵循总计划 2.1、2.2 锁定的 PC HTTP 与 Android V4 桥接契约实施）。
- **技术方案与检查**：
  1. **统一地址解析与设备聚合纯函数（新增 `web/src/domains/remote/deviceDirectory.ts` + 调整 `remoteHostValidation.ts` / `desktopPeerAddress.ts`）**：
     - `parseDeviceAddress(raw: string)`：统一识别 `lan`（`http://<private-lan-host>[:port][/static[/]]`）与 `gate`（`https://<host>[:port][/(remote/pair[/])]?instance=<id>`）；对纯 HTTPS 域名无 `instance` 参数返回 `{ ok: false, reason: "missing_instance_id" }`。
     - `aggregatePeerDevices(targets, activePeerId)`：将 PC 后端返回的 `RemotePeerTargetView[]` 按非空 `instanceId` 聚合成 `AggregatedPeerDevice[]`（合并多条通道、记录 `isCurrent`、`activeEndpoint` 与汇总状态），空 `instanceId` 保留为独立设备条目。
     - `resolvePreferredChannel(probes)`：实现锁定优先级 `LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online) > null`。
  2. **API 与 Android V4 桥接封装**：
     - `web/src/services/remotePeersApi.ts`：`deletePeer(id, options?: { scope?: "endpoint" | "device" })` 支持向 `DELETE /local/remote-peers/{id}?scope=device` 传递 `scope`。
     - `web/src/services/capacitorShell.ts`：
       - 新增 V4 类型 `AndroidShellEndpointItem`、`AndroidShellDeviceItem`、`AndroidDeviceActionResult`、`AndroidDeviceActionResultDetail` 与常量 `ANDROID_DEVICE_ACTION_RESULT_EVENT = "conflua-device-action-result"`；
       - `parseShellInfoValue` 解析 `defaultBootstrapOrigin`、`activeDeviceId`、`activeEndpointId`、`devices`、`deviceCount`（保持向后兼容旧字段）；
       - 暴露封装函数：`canManageAndroidDevices()`、`addAndroidDeviceAddress(...)`、`connectAndroidDevice(...)`、`connectAndroidDeviceEndpoint(...)`、`renameAndroidDevice(...)`、`removeAndroidDevice(...)`、`removeAndroidDeviceEndpoint(...)`、`syncAndroidDeviceEndpointState(...)`、`reloadAndroidActiveDevice()`、`onAndroidDeviceActionResult(...)`；
       - 新增 composable（或更新 `useAndroidGatewaySwitch.ts` 为 `useAndroidDeviceAction.ts`）处理挂起请求与超时兜底。
  3. **连接管理页与设备列表重构**：
     - `web/src/domains/remote/ConnectionsPage.vue`：**彻底移除 `<RemoteGatewaysCard>`**，仅渲染统一设备列表 `<RemoteHostsSettingsCard standalone section-id="connections-devices" />`。
     - `web/src/domains/remote/RemoteHostsSettingsCard.vue`（重构或保持路径避免大面积断链）：
       - **PC 桌面端**：移除 `filterLocalPeersByGateway` 过滤；按 `aggregatePeerDevices` 将同 `instanceId` 设备合并为单张卡片（展示所有通道徽章 `局域网` / `公网` 及当前通道状态）；点击行并行调用各通道 `checkPeerAccess` 并按 `resolvePreferredChannel` 智能连接；行菜单支持按具体通道连接/配对（「通过局域网连接」/「通过公网连接」）、重命名（一次改整台设备）、移除单条非活跃通道（多通道时）、移除设备（`scope: "device"`）。
       - **Android 端**：消费 `shellInfo.devices`；单张卡片展示设备与全部通道徽章（标明当前设备与当前通道）；点击行调 `connectAndroidDevice(device.id)`（处理 `sameOrigin: true` 直接 SPA 切换、跨源重载、离线提示）；行菜单支持刷新当前设备、显式按具体通道连接（`connectAndroidDeviceEndpoint`）、重命名、移除单条非活跃通道、移除整台设备；「+ 添加设备」单输入框调 `addAndroidDeviceAddress(raw, label, true)`，离线时同样留在列表并给轻提示。
       - **H5 浏览器**：统一单输入框「+ 添加设备」；同 Origin Gate 链接提交后立刻 `remote.rememberInstance(instanceId, label)` 留存列表再探测并跳转聊天室/配对页；跨 Origin 地址（LAN 或其他公网域名）探测可达后 `window.location.assign(...)`，弹窗附轻量同源边界说明。
  4. **PC 添加弹窗、左下角切换器与设置页收口**：
     - `web/src/domains/remote/DesktopPeerDialog.vue`：移除连接方式下拉框，改为单地址输入框自动识别；不再因目标离线阻止添加——直接调用 `createPeer` 保存，保存后若在线且未配对则打开配对弹窗，若已授权直接进入，若离线则提示“已添加设备，当前离线”并关闭弹窗展示在列表中。
     - `web/src/domains/remote/DesktopPeerSwitcher.vue`：使用 `aggregatePeerDevices` 按设备聚合展示（1 台设备 1 行，带通道徽章），点击走智能选路；`manageHosts()` 统一跳转 `{ name: "connections" }`。
     - `web/src/domains/settings/SettingsPage.vue` & `settingsNavigation.ts`：PC「设置 → 连接」仅保留 `RemoteLanAccessCard`、`RemoteGatewaysCard`（公网中继）、`RemoteAuthSettingsCard`，移除重复的 `RemoteHostsSettingsCard` 与对应导航项。
     - `web/src/domains/settings/RemoteGatewaysCard.vue`：清理不再使用的 Android/H5 网关管理分支，聚焦 PC 本机公网中继发布配置（更新标题/空态文案为「公网中继」语义）。
  5. **路由、状态同步与 i18n**：
     - `web/src/domains/remote/remoteNavigation.ts`、`web/src/router/index.ts`、`web/src/App.vue`、`web/src/domains/remote/PairingView.vue`：
       - 在 Android V4 下：`enableLanMode`、`applyAccessState`、`markAuthorized`、`PairingView` 配对成功后主动调用 `syncAndroidDeviceEndpointState(...)` 向原生壳同步 `instanceId`、主机名与 `authState`；
       - 启动时将当前 Gate Origin 下旧 `localStorage` 中 `knownInstances` 尚未同步进 `shellInfo.devices` 的记录一次性同步到原生壳；
       - 零设备时（`devices.length === 0` 且无有效 `instance`）自然停在 `/connections` 空态引导；移除旧 `shouldLandOnConnectionsAfterGatewaySwitch` 强停限制（保留兼容防老壳报错）。
     - 同步补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 文案并确保 `i18n.test.ts` 中英文键完全对齐。
  6. **必跑检查（在 `web/` 目录）**：
     - `.\node_modules\.bin\vitest.cmd run`
     - `.\node_modules\.bin\vue-tsc.cmd --noEmit`
     - `.\node_modules\.bin\eslint.cmd .`
     - `.\node_modules\.bin\prettier.cmd --check .`

## Handoff and reception / 交接与接收

- **分配与授权**：总计划 `rev1`，分配编号 `A02-T03-r1`，执行者 `前端开发（0SGAMC05801GT）`，授权来源频道 `0SG9BE9AC00K9` 消息 `#40`。
- **工作区、基线和前置版本**：`D:\SourceCodes\mywork\conflua`，分支 `develop`，基线 `827d705`，无前置代码依赖（按总计划锁定契约实施）。
- **回报位置与渠道**：更新本文件「进展与交付」章节后，通过 Conflua `message_publish` 定向回报 `@产品`，并更新名下频道任务状态。
- **接收记录**：2026-12-11 16:21 `前端开发（0SGAMC05801GT）` 已接收 `A02-T03-r1`（基线 `827d705`），频道任务 `T9`（`0SGBJ95F8013G`）已置为 `in_progress`，开始实施。

## Progress and submission / 进展与交付

- **进展与阻塞**：2026-12-11 16:31 已完成全部 Web 前端统一设备连接管理改造、Android V4 桥接、PC 设置页收口、i18n 与单元测试，无阻塞。
- **交付**：
  1. **统一地址解析与按 `instanceId` 聚合多通道**：
     - 新增 `web/src/domains/remote/deviceDirectory.ts`：实现 `parseDeviceAddress`（自动识别 LAN 含 `/static` 与 Gate 含 `instance`，纯 HTTPS 无 `instance` 返回 `missing_instance_id`）、`aggregatePeerDevices`（按非空 `instanceId` 聚合并保留空 `instanceId` 独立条目）、`resolvePreferredChannel`（严格优先级 `LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online) > null`）及并行探测辅助 `probePreferredPeerTarget`。
     - 更新 `web/src/domains/remote/desktopPeerAddress.ts`（导出 `isLanHostname`）与 `web/src/domains/settings/remoteHostValidation.ts`（`parseClientHostInput` 委托 `parseDeviceAddress`，保留旧导出兼容）。
  2. **API 与 Android V4 桥接**：
     - `web/src/services/remotePeersApi.ts`：`deletePeer(id, { scope?: "endpoint" | "device" })` 支持按单通道/整设备删除。
     - `web/src/services/capacitorShell.ts`：新增 V4 类型 `AndroidShellEndpointItem`、`AndroidShellDeviceItem`、`AndroidDeviceActionResult`、`AndroidDeviceActionResultDetail` 与常量 `ANDROID_DEVICE_ACTION_RESULT_EVENT = "conflua-device-action-result"`；扩展 `parseShellInfoValue` 解析 V4 字段（保留 V2/V3 字段向后兼容）；新增 `canManageAndroidDevices`、`addAndroidDeviceAddress`、`connectAndroidDevice`、`connectAndroidDeviceEndpoint`、`renameAndroidDevice`、`removeAndroidDevice`、`removeAndroidDeviceEndpoint`、`syncAndroidDeviceEndpointState`、`reloadAndroidActiveDevice`、`onAndroidDeviceActionResult`。
     - 新增 `web/src/domains/settings/useAndroidDeviceAction.ts` 处理 V4 异步事件与超时兜底（保留 `useAndroidGatewaySwitch.ts` 兼容）。
  3. **连接管理页与三端统一设备列表**：
     - `web/src/domains/remote/ConnectionsPage.vue`：彻底移除 `<RemoteGatewaysCard>`，仅渲染统一设备列表。
     - `web/src/domains/settings/RemoteHostsSettingsCard.vue` & `web/src/style.css`：
       - PC 端移除 `filterLocalPeersByGateway`，按 `aggregatePeerDevices` 聚合多通道卡片，展示所有通道徽章并标明活跃通道；点击智能选路；菜单支持显式按通道连接/配对、整设备重命名、移除单条非活跃通道（`scope: "endpoint"`）与移除整台设备（`scope: "device"`）。
       - Android V4 消费 `shellInfo.devices`，支持单输入框添加（离线同样留存列表并轻提示）、智能连接与同源 SPA 切换、刷新、手动指定通道连接、重命名、删单通道与删整台设备。
       - H5 保持统一单输入框与同源边界提示，同 Origin Gate 添加立即 `rememberInstance` 留存列表，跨 Origin 探测可达后跳转。
  4. **PC 添加弹窗、切换器与设置页收口**：
     - `web/src/domains/remote/DesktopPeerDialog.vue` & `DesktopPeerModals.vue`：移除 LAN/Gate 下拉改为单输入框自动识别；取消离线前置阻断，直接 `createPeer` 保存后探测状态（已授权直接进入、未配对打开配对弹窗、离线轻提示并留在列表）。
     - `web/src/domains/remote/DesktopPeerSwitcher.vue`：按设备聚合展示多通道徽章、点击智能选路、`manageHosts` 统一跳转 `/connections`。
     - `web/src/domains/settings/SettingsPage.vue`、`settingsNavigation.ts` & `RemoteGatewaysCard.vue`：PC「设置 → 连接」收口为「局域网访问」「公网中继」「已授权设备审批」，移除重复的 `RemoteHostsSettingsCard` 与 `RemoteGatewaysCard` 中废弃的 Android/H5 分支。
  5. **路由、Android V4 同步/迁移与 i18n**：
     - `web/src/domains/remote/remoteNavigation.ts`、`web/src/router/index.ts`、`web/src/App.vue`、`web/src/domains/remote/PairingView.vue`、`web/src/domains/remote/RemoteInstanceButton.vue`：接入 `syncCurrentEndpointToAndroid`（在探测/鉴权/配对成功后同步 `instanceId`/`label`/`authState`）、`migrateLegacyKnownInstancesToAndroid`（启动一次性迁移旧 `knownInstances`）、零设备冷启动落 `/connections`、V4 跨源直达不再受旧 `consumePendingConnectionsLanding` 阻断；`App.vue` 与 `RemoteInstanceButton.vue` 优先展示 V4 设备名。
     - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：补齐全部中英文案与公网中继文案。
  6. **单元测试**：新增 `web/tests/domains/remote/deviceDirectory.test.ts`、`web/tests/domains/settings/useAndroidDeviceAction.test.ts`，扩充 `remotePeersApi.test.ts`、`capacitorShell.test.ts`、`settingsNavigation.test.ts`、`remoteGuard.test.ts`。
- **版本和证据**：基线 `develop` @ `827d705`，变更严格限定在 `web/`（修改 24 个文件 `+1803 / -738`，新增 4 个源码/测试文件）与本 `T03` 文档，未修改 `src/`、`tests/`、`mobile/`、`gate/`，未执行 `git commit`/`push`。
- **检查和验收**（均在 `web/` 下通过 `.\node_modules\.bin\` 执行）：
  - `.\node_modules\.bin\vitest.cmd run`：通过（106 test files / 782 tests passed，含 `i18n.test.ts`、新增 `deviceDirectory.test.ts`、`useAndroidDeviceAction.test.ts` 及扩充的 `capacitorShell.test.ts`、`remoteGuard.test.ts`、`remotePeersApi.test.ts`、`settingsNavigation.test.ts`）。
  - `.\node_modules\.bin\vue-tsc.cmd --noEmit`：通过（0 errors）。
  - `.\node_modules\.bin\eslint.cmd .`（全量 + 最终修复后对 `remoteNavigation.ts` 复核）：通过（0 errors, 0 warnings）。
  - `.\node_modules\.bin\prettier.cmd --check .`：通过（All matched files use Prettier code style!）。
  - `git diff --check web/`：通过（0 异常）。
- **风险与未完成项**：本子任务已完成 Web 静态检查与 Vitest 单测验证；PC 后端（T01）与 Android 原生壳（T02）的跨端真机/浏览器端到端联调待 T04 集成验收阶段统一验证。
