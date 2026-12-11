# Task / 任务：T02 web-and-offline-page-cleanup

最后修改时间: 2026-12-11 17:35:00

## Assignment / 分配与边界

- **所属特性**：`20261211-unified-connections-entropy-reduction`
- **计划与版本**：`docs/plan/20261211-unified-connections-entropy-reduction.md`（`rev1`）
- **分配编号**：`A03-T02-r1`（频道任务 `T15` / `0SGC0H4D802G5`）
- **执行者**：`前端开发（0SGAMC05801GT）`
- **验收标准覆盖**：`A04`（离线页）、`A05`、`A06`（Web + 离线页）
- **独占写入范围**：
  - 允许修改：`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`（双文件必须保持字节级完全一致）、`web/` 及本任务文档。
  - 严禁修改：`src/`、`tests/`、`mobile/android/app/src/main/java/`、`mobile/android/app/src/test/java/`、`mobile/README.md`、`help/`、`gate/`；严禁执行 `git commit` / `git push`；任务状态保持 `in_progress` 待主责验收后收口。

## Implementation notes / 实施要点

### 一、E02-离线页纯 V4 化（`mobile/www/index.html` + 同步 `assets/public/index.html`）
1. 严格对齐总计划 §1.3 的纯 V4 离线页双向协议：
   - 实现 7 个全局函数：`window.showDevicePanel(payload)`、`window.updateDeviceState(devices, activeDeviceId, activeEndpointId)`、`window.showDeviceActionResult(detail)`、`window.setDeviceActionPending(deviceId)`、`window.showInvalidDeviceAddress(missingInstanceId)`、`window.applyAppearance(theme, locale)`、`window.__confluaPanelBack()`；
   - 仅发送 9 个 V4 动作路径：`/retry`、`/refresh`、`/cancel`、`/add-device`、`/connect-device`、`/connect-endpoint`、`/rename-device`、`/delete-device`、`/delete-endpoint`。
2. 彻底删除全部 V3 网关死代码：`renderGatewayList`、`updateGatewayState`、`showGatewaySwitchError`、`setGatewaySwitching`、`showInvalidGateway`、`showGatewayPanel`、`hasDevicesPayload` 分支、`/add` `/select` `/rename` `/delete` `/restore` 动作及对应的死文案和无用 CSS。
3. 保持零 `innerHTML`/`outerHTML`/`insertAdjacentHTML`、完整 CSP、主题/语言/安全区支持，完成后将 `mobile/www/index.html` 精确复制至 `mobile/android/app/src/main/assets/public/index.html` 并核对 SHA-256 与内联 `<script>` 语法/DOM ID。

### 二、E03-Web 前端去死代码、单一解析源与单体拆解
1. **删除 3 个冗余/死亡模块并收口单一事实源**：
   - 将 `isLanHostname`（及其单元测试）移入 `web/src/domains/remote/deviceDirectory.ts` / `deviceDirectory.test.ts`，彻底删除 `web/src/domains/remote/desktopPeerAddress.ts` 与 `web/tests/domains/remote/desktopPeerAddress.test.ts`；
   - 将存活的 25 行 `normalizePcGatewayUrl` 收口至精简文件（如 `web/src/domains/settings/relayOrigin.ts` 并附对应单测，或内联于 `RemoteGatewaysCard.vue` 并保持单测覆盖），彻底删除 `web/src/domains/settings/remoteHostValidation.ts` 与 `web/tests/domains/settings/remoteHostValidation.test.ts`；
   - 彻底删除 `web/src/domains/settings/useAndroidGatewaySwitch.ts` 与 `web/tests/domains/settings/useAndroidGatewaySwitch.test.ts`。
2. **`web/src/services/capacitorShell.ts` 纯 V4 瘦身**：
   - 严格按总计划 §1.1/§1.2 移除 `AndroidShellInfo` 中全部旧字段（`defaultGatewayOrigin`、`activeGateway`、`gateways`、`gatewayCount`）与全部 V3 网关类型、常量、函数（`AndroidShellGatewayItem`、`ANDROID_GATEWAY_SWITCH_RESULT_EVENT`、`AndroidShellMutationResult`、`parseAndroidGatewaySwitchResult`、`canManageAndroidGateways`、`canManageAndroidGatewaysInline`、`addAndroidGateway`、`selectAndroidGateway`、`renameAndroidGateway`、`removeAndroidGateway`、`restoreDefaultAndroidGateway`、`reloadAndroidGateway`、`consumePendingAndroidConnectionsLanding`、`onAndroidGatewaySwitchResult`）；
   - 同步清理 `web/src/domains/remote/remoteNavigation.ts`、`web/src/router/index.ts`、`web/src/App.vue` 及单测（`capacitorShell.test.ts`、`remoteGuard.test.ts` 等）中任何残留 V3 字段/方法引用。
3. **拆解 1,470 行 `web/src/domains/settings/RemoteHostsSettingsCard.vue`**：
   - 移除残留的 V3 Android 降级分支（`legacyAndroidSwitch` / `submitLegacyAndroidGatewayAdd`）；
   - 抽离清晰、低耦合的三端数据源适配层（例如 `useLocalPeerDevices.ts`、`useAndroidShellDevices.ts`、`useWebClientDevices.ts` 或清晰分层的 composable，共享统一视图模型类型），使各端状态与动作边界一目了然；
   - 抽离设备管理弹窗（添加设备、重命名、删除确认），并与 `DesktopPeerDialog.vue` 复用统一地址解析/表单交互，避免两套重复的「添加设备」表单；
   - 将 `RemoteHostsSettingsCard.vue` 压缩为清晰的薄展示壳（目标 ≤ 450 行）。
4. **精准清理死 i18n Key**：
   - 逐项核实静态与动态模板引用（如 `` `peers.${status}` ``、错误码表等），从 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 中成对清理确认零引用的历史网关 Key，确保零破坏且 `i18n.test.ts` 全绿。

## Verification / 验收检查清单

- 离线页：
  - `mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` SHA-256 严格一致
  - 内联 `<script>` 语法校验 & DOM ID 校验通过
- Web（`web/` 目录下）：
  - `.\node_modules\.bin\vitest.cmd run`
  - `.\node_modules\.bin\vue-tsc.cmd --noEmit`
  - `.\node_modules\.bin\eslint.cmd .`
  - `.\node_modules\.bin\prettier.cmd --check .`
- 仓库：`git diff --check web/ mobile/www/`

## Delivery evidence / 交付证据

- **接收记录**：`2026-12-11 17:24`，`前端开发（0SGAMC05801GT）` 认领 `T15` / `0SGC0H4D802G5`（`A03-T02-r1`），严格在独占写入范围（`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`、`web/` 与本文档）内执行。
- **彻底删除的 6 个历史文件**：
  - `web/src/domains/remote/desktopPeerAddress.ts`（109 行，`isLanHostname` 移入 `deviceDirectory.ts`）
  - `web/tests/domains/remote/desktopPeerAddress.test.ts`（79 行，用例并入 `deviceDirectory.test.ts`）
  - `web/src/domains/settings/remoteHostValidation.ts`（170 行，`normalizePcGatewayUrl` 精简收口至 `relayOrigin.ts`）
  - `web/tests/domains/settings/remoteHostValidation.test.ts`（128 行，替换为 `relayOrigin.test.ts`）
  - `web/src/domains/settings/useAndroidGatewaySwitch.ts`（115 行）
  - `web/tests/domains/settings/useAndroidGatewaySwitch.test.ts`（90 行）
- **新增拆分模块**：
  - `web/src/domains/settings/relayOrigin.ts`（26 行）+ `web/tests/domains/settings/relayOrigin.test.ts`（21 行）
  - `web/src/domains/remote/DeviceAddressDialog.vue`（149 行，`DesktopPeerDialog.vue` 与 `RemoteHostsSettingsCard.vue` 共用单一设备地址表单）
  - `web/src/domains/settings/unifiedDeviceTypes.ts`（109 行，共享视图模型与菜单纯函数）
  - `web/src/domains/settings/DeviceRowCard.vue`（186 行，统一设备行展示与菜单）
  - `web/src/domains/settings/DeviceManageDialogs.vue`（134 行，重命名与移除设备/通道确认弹窗）
  - `web/src/domains/settings/useLocalPeerDevices.ts`（281 行，PC 本地 Peer 数据源与动作）
  - `web/src/domains/settings/useAndroidShellDevices.ts`（306 行，Android 纯 V4 数据源与动作）
  - `web/src/domains/settings/useWebClientDevices.ts`（220 行，H5 Gate/LAN 数据源与动作）
- **修改文件**：
  - `mobile/www/index.html` & `mobile/android/app/src/main/assets/public/index.html`
  - `web/src/services/capacitorShell.ts`、`web/src/domains/remote/deviceDirectory.ts`、`web/src/domains/remote/DesktopPeerDialog.vue`、`web/src/domains/remote/remoteNavigation.ts`、`web/src/domains/remote/RemoteInstanceButton.vue`、`web/src/router/index.ts`、`web/src/App.vue`、`web/src/domains/settings/RemoteGatewaysCard.vue`、`web/src/domains/settings/RemoteHostsSettingsCard.vue`
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（成对清理 54 个零引用历史网关死 Key：`33 gateways.*` + `21 peers.*`）
  - `web/tests/services/capacitorShell.test.ts`、`web/tests/domains/remote/deviceDirectory.test.ts`、`web/tests/router/remoteGuard.test.ts`、`web/tests/i18n.test.ts`
- **核心文件前后行数对比**：

| 文件 | 变更前 | 变更后 | 变化 |
| --- | ---: | ---: | ---: |
| `mobile/www/index.html` | 1,845 | 1,638 | -207 |
| `web/src/services/capacitorShell.ts` | 1,085 | 782 | -303 |
| `web/src/domains/settings/RemoteHostsSettingsCard.vue` | 1,470 | 407 | -1,063（≤ 450 目标达成） |
| `web/src/domains/remote/DesktopPeerDialog.vue` | 147 | 88 | -59 |
| `web/src/domains/remote/deviceDirectory.ts` | 272 | 326 | +54（吸收 `isLanHostname`） |
| `web/src/i18n/zh-CN.ts` | 1,141 | 1,084 | -57 |
| `web/src/i18n/en.ts` | 1,230 | 1,160 | -70 |

- **全量验证结果（全绿）**：
  - 离线页双文件 SHA-256 严格一致：`FD05CC0128F91D7CCAACF4573FEBFBFBC949DCA4F548D11FBE04D72B61F42058`；
  - 离线页契约与语法校验：`Script #0 syntax OK (34015 chars)`、`Missing DOM IDs: []`、`Unsafe HTML APIs: []`、`Legacy tokens: []`；7 个全局函数（`__confluaPanelBack`/`applyAppearance`/`setDeviceActionPending`/`showDeviceActionResult`/`showDevicePanel`/`showInvalidDeviceAddress`/`updateDeviceState`）与 9 个动作路径（`/add-device`/`/cancel`/`/connect-device`/`/connect-endpoint`/`/delete-device`/`/delete-endpoint`/`/refresh`/`/rename-device`/`/retry`）与总计划 §1.3 完全一致；
  - `web/` 下 `.\node_modules\.bin\vitest.cmd run`：104 个测试文件 / **769 条用例全部通过**；
  - `web/` 下 `.\node_modules\.bin\vue-tsc.cmd --noEmit`：0 错误；
  - `web/` 下 `.\node_modules\.bin\eslint.cmd .`：0 错误；
  - `web/` 下 `.\node_modules\.bin\prettier.cmd --check .`：全部通过；
  - `git diff --check web/ mobile/www/ mobile/android/app/src/main/assets/public/index.html`：通过；
  - Web 遗留符号全量递归扫描命中数为 `0`。
