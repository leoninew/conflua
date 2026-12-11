# Plan / 计划：unified-connections-entropy-reduction

最后修改时间: 2026-12-11 17:37:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261211-unified-connections-entropy-reduction.md`（`Accepted`）
- 覆盖验收标准：`A01`–`A06`
- 授权来源：频道 `0SG9BE9AC00K9` 消息 `#57`（用户拍板：E01 + E02 + E03 全部处理，零历史兼容字段）

## Technical decisions / 技术设计与决策

### 1. 锁定纯 V4 跨端契约（零历史 V3 兼容字段，T01 与 T02 字节级对齐）

#### 1.1 `window.__confluaAndroidShell.getShellInfo()` 返回 JSON（纯 V4）

```json
{
  "apiVersion": 4,
  "platform": "android",
  "appVersion": "<string>",
  "deviceLabel": "<string>",
  "defaultBootstrapOrigin": "https://conflua.preflite.cn",
  "activeDeviceId": "<string | null>",
  "activeEndpointId": "<string | null>",
  "devices": [
    {
      "id": "<string>",
      "instanceId": "<string>",
      "label": "<string>",
      "labelCustomized": false,
      "lastUsedAt": 0,
      "endpoints": [
        {
          "id": "<string>",
          "mode": "lan",
          "origin": "http://192.168.1.20:9082",
          "instanceId": "",
          "lastUsedAt": 0,
          "authState": "unknown"
        }
      ]
    }
  ],
  "deviceCount": 0,
  "canScanQr": false,
  "clientPreferences": {
    "synced": false,
    "theme": "system",
    "language": "system",
    "autoReadAloud": false,
    "deviceLabel": ""
  }
}
```

- **彻底移除的旧字段**：`defaultGatewayOrigin`、`activeGateway`、`gateways`、`gatewayCount`。

#### 1.2 `window.__confluaAndroidShell` 暴露方法（纯 V4）

- **保留**：
  - `getShellInfo(): string`
  - `addDeviceAddress(rawAddress: string, label: string, connectNow: boolean): string`
  - `connectDevice(deviceId: string): string`
  - `connectDeviceEndpoint(deviceId: string, endpointId: string): string`
  - `renameDevice(deviceId: string, label: string): string`
  - `removeDevice(deviceId: string): string`
  - `removeDeviceEndpoint(deviceId: string, endpointId: string): string`
  - `syncDeviceEndpointState(mode: string, origin: string, instanceId: string, label: string, authState: string): string`
  - `reloadActiveDevice(): void`
  - `syncAppearance(theme: string, locale: string): void`
  - `syncClientPreferences(theme: string, language: string, locale: string, autoReadAloud: boolean, deviceLabel: string): void`
  - `notifyAppReady(): void`
  - `speakText(utteranceId: string, text: string, lang: string): boolean`
  - `stopSpeaking(): void`
  - `getAppUpdateState(): string`
  - `checkForAppUpdate(manual: boolean): string`
  - `downloadAppUpdate(): string`
  - `cancelAppUpdateDownload(): string`
  - `installAppUpdate(): string`
- **彻底移除的旧方法与事件**：`addGateway`、`addGatewayAndStayOnConnections`、`selectGateway`、`selectGatewayAndStayOnConnections`、`renameGateway`、`removeGateway`、`restoreDefaultGateway`、`reloadGateway`、`consumePendingConnectionsLanding`、`conflua-gateway-switch-result`。
- **异步事件（唯一）**：`conflua-device-action-result`，detail 结构不变：
  `{ requestId, action, ok, reachable, sameOrigin, error, message, device, endpoint, shellInfo }`。

#### 1.3 Android 离线页双向契约（`GateOfflinePage.java` ↔ `mobile/www/index.html`，纯 V4）

- **Java → JS 全局函数**（共 7 个，彻底清除 `showGatewayPanel`/`updateGatewayState`/`setGatewaySwitching`/`showGatewaySwitchError`/`showInvalidGateway`）：
  1. `window.showDevicePanel(payload)`：
     ```json
     {
       "mode": "offline",
       "reason": "<string>",
       "permissionDenied": false,
       "appVersion": "<string>",
       "theme": "system",
       "locale": "zh-CN",
       "activeOrigin": "<string>",
       "activeLabel": "<string>",
       "devices": [],
       "activeDeviceId": null,
       "activeEndpointId": null
     }
     ```
  2. `window.updateDeviceState(devices, activeDeviceId, activeEndpointId)`
  3. `window.showDeviceActionResult(detail)`
  4. `window.setDeviceActionPending(deviceId)`
  5. `window.showInvalidDeviceAddress(missingInstanceId)`
  6. `window.applyAppearance(theme, locale)`
  7. `window.__confluaPanelBack(): boolean`
- **JS → Java 拦截路径**（`https://conflua-settings.invalid<path>?...`，彻底移除 `/add` `/select` `/rename` `/delete` `/restore`）：
  - `/retry`
  - `/refresh`
  - `/cancel`
  - `/add-device?address=...&label=...&connect=1`
  - `/connect-device?id=...`
  - `/connect-endpoint?id=...&endpointId=...`
  - `/rename-device?id=...&label=...`
  - `/delete-device?id=...`
  - `/delete-endpoint?id=...&endpointId=...`

### 2. 分模块减熵设计

#### 2.1 E01 — Python 后端（`T01`）
- `PeerStore` Protocol 显式声明 `delete_peer_scope(target_id, scope)` 及统一的原子 `upsert_peer_target(...)`（或 `upsert_peer`）方法；`PeerClient` Protocol 显式声明 `probe_access(target, *, timeout_seconds=None)`。
- 删除 `peer_service.py` 全部 3 处 `getattr` / `try-except TypeError` 运行时反射兜底；收敛 `LAN_CREATE_PROBE_TIMEOUT_SECONDS = 2.5` 为单一常量定义；`_create_or_update_target_sync` 统一走单事务 upsert，消除重复 sibling 查表与两事务窗口。
- 同步精简并更新 `tests/unit/application/remote_access/test_peer_service.py` 等单测。

#### 2.2 E02-Java — Android 原生（`T01`）
- **`ServerProfiles.java`（SSOT）**：
  - 持久化键仅保留：`devices`、`active_device_id`、`active_endpoint_id`、`bootstrap_origin`、`ui_theme`、`ui_locale`、`ui_language`、`auto_read_aloud`、`client_device_label`、`client_prefs_synced`。
  - 首次启动迁移：仅当 `devices` 键不存在且旧 `gateways` 键存在时，解析旧数组将 `http://` 条目迁移为 LAN 设备（保持顺序与自定义名）、保留指向 `http://` 的活跃 LAN 选中态、保留自定义 `https://` 活跃网关到 `bootstrap_origin`；`persist()` 统一清除全部旧键 `LEGACY_KEYS = { "gateways", "active_gateway_id", "gate_origin", "hosts", "active_host_id" }`。
  - 删除 `GatewayRecord`、`ActivationResult`、`gateways` Map、`activeGatewayId`、`syncLegacySelection` 与全部 V3 gateway CRUD 方法。
- **`DeviceConnectionController.java`（新增，从 `MainActivity.java` 抽离）**：
  - 承载 `DeviceRequest`、`switchGeneration`、`probeExecutor`、并行探测与总超时保护、选路排序（`endpointRouteRank` / `chooseEndpoint`）、错误归因（`resolveDeviceFailureError`）、Android 37 权限回退判定（`canFallbackWithoutLocalNetwork`）、异步详情构建（`buildDeviceResultDetailJson`）与通过精简 `Host` 回调接口通知 Activity 激活/派发事件。
  - 为其补充独立 JUnit 单元测试 `DeviceConnectionControllerTest.java`（并更新 `ServerProfilesTest.java` 移除纯 V3 网关方法测试、保留并加强 V3→V4 迁移与 V4 设备全量覆盖）。
- **`MainActivity.java` & `GateOfflinePage.java` & `GateUrlPolicy.java`**：
  - `MainActivity.java` 删除全套 V3 网关切换代码（`ConnectionsLandingState`、`PendingSwitch`、`GatewayDispatchResult`、`performAddGateway`/`SelectGateway`/`RestoreDefaultGateway`、`runGatewaySwitch`、`applyActivation`、`deliverGatewaySwitchResult`、所有 V3 `@JavascriptInterface` 方法与 V3 `panelAction` 分支），仅保留简洁宿主逻辑并委托 `DeviceConnectionController`。
  - `GateOfflinePage.java` 严格对齐 §1.3 的 7 个 JS 函数与零旧字段 `buildInitPayload`，移除 `showSwitchError` 等死方法。
  - `GateUrlPolicy.java` 清理不再被任何代码引用的 V3 网关专用辅助函数（核实 `GateWebViewClient` / `WebViewEgress` 引用后安全删除）。

#### 2.3 E02-离线页 & E03-Web（`T02`）
- **`mobile/www/index.html`（及 `assets/public/index.html`）**：
  - 彻底删除 `renderGatewayList`、`updateGatewayState`、`showGatewaySwitchError`、`hasDevicesPayload` 分支、旧 `/add /select /rename /delete /restore` 动作路径及对应死文案/死 CSS，严格实现 §1.3 的 7 个全局函数与 9 个动作路径，保持双文件 SHA-256 一致与零 `innerHTML`。
- **Web 死模块与解析源收口**：
  - 删除 `web/src/domains/remote/desktopPeerAddress.ts`（`isLanHostname` 移入 `deviceDirectory.ts`）与 `web/tests/domains/remote/desktopPeerAddress.test.ts`（测试并入 `deviceDirectory.test.ts`）。
  - 删除 `web/src/domains/settings/remoteHostValidation.ts` 与 `web/tests/domains/settings/remoteHostValidation.test.ts`（将存活的 `normalizePcGatewayUrl` 收口至 `web/src/domains/settings/relayOrigin.ts` 或 `RemoteGatewaysCard.vue` 并保留针对性单测）。
  - 删除 `web/src/domains/settings/useAndroidGatewaySwitch.ts` 与 `web/tests/domains/settings/useAndroidGatewaySwitch.test.ts`。
  - `web/src/services/capacitorShell.ts` 严格按 §1.1/§1.2 纯 V4 化，清除全部 V3 网关类型、常量、函数与 `consumePendingAndroidConnectionsLanding`；同步清理 `remoteNavigation.ts`、`router/index.ts` 及对应单测。
- **拆解 `RemoteHostsSettingsCard.vue`（1,470 行 → 目标展示壳 ≤ 450 行）**：
  - 抽出清晰的三端数据源适配 composable（例如 `useLocalPeerDevices.ts`、`useAndroidShellDevices.ts`、`useWebClientDevices.ts`，共享统一视图模型 `UnifiedDeviceItem`），删除残留的 V3 `legacyAndroidSwitch` 分支；
  - 抽出独立的设备操作弹窗（添加设备、重命名设备、删除确认），并与 `DesktopPeerDialog.vue` 共享统一地址输入校验/提交交互逻辑，消除重复表单代码。
- **精准清理死 i18n Key**：
  - 逐项核查（含动态拼接 `` `peers.${...}` ``、`errors.*` 与所有错误码映射），同步清理 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 中确认零引用的历史网关 Key，确保 `i18n.test.ts` 通过。

## Implementation steps / 实施步骤

1. **并行实施（零目录重叠）**：
   - `T01`（`后端开发`）：执行 `E01` + `E02-Java`，跑通 Python 与 Android 全量门禁。
   - `T02`（`前端开发`）：执行 `E02-离线页` + `E03-Web`，跑通离线页校验与 Web 全量门禁。
2. **合流审查与收口（主责 `T03`）**：
   - 审查 `T01`、`T02` 真实 diff，逐项核对 §1 纯 V4 契约与代码规模减熵效果；
   - 更新 `mobile/README.md`（去除 V3 兼容描述，同步纯 V4 契约）；
   - 独立复跑 Python + Android + Web 全量质量门禁与 `git diff --check`，落盘 `docs/verification/20261211-unified-connections-entropy-reduction.md` 并向用户汇报验收。

## Tasks and coordination / 子任务与协调

- **方案修订、权威协调根与主责**：`rev1`，工作区 `D:\SourceCodes\mywork\conflua`（分支 `develop`，叠加在已验收的 `20261211-unified-device-connections` 工作区改动之上），主责 `产品（0SG9BHGN401ES）`。
- **阶段授权**：频道 `0SG9BE9AC00K9` 消息 `#57`；Git commit/push 须待验收后由用户确认。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261211-unified-connections-entropy-reduction/T01-backend-and-android-java-cleanup.md` | 无 | E01 Python 后端收口 + E02 Android Java 纯 V4 SSOT、`DeviceConnectionController` 拆解与 `GateOfflinePage` 清理（A01–A04、A06） |
| T02 | `docs/task/20261211-unified-connections-entropy-reduction/T02-web-and-offline-page-cleanup.md` | 无（按 §1 锁定纯 V4 契约） | E02 离线页纯 V4 化 + E03 Web 去死代码/三合一解析器/`RemoteHostsSettingsCard` 拆解与死 i18n 清理（A04–A06） |
| T03 | 总计划与 `docs/verification/20261211-unified-connections-entropy-reduction.md` | `T01`、`T02`（`rev1`） | 真实 diff 审查、契约核验、`mobile/README.md` 更新、全量复测与验收报告（A01–A06） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（0SGAMJSPM02DP） | A03-T01-r1 | `develop` 工作区（`src/conflua/`、`tests/`、`mobile/android/app/src/`） | 已审查接受：`peer_service.py` 288→193、`MainActivity.java` 1928→974、`ServerProfiles.java` 1145→943、新增 `DeviceConnectionController.java`；Python 1007 passed、Android 9 suites / 49 tests 全绿 |
| T02 | accepted | 前端开发（0SGAMC05801GT） | A03-T02-r1 | `develop` 工作区（`mobile/www/index.html`、`assets/public/index.html`、`web/`） | 已审查接受：`RemoteHostsSettingsCard.vue` 1470→407、`capacitorShell.ts` 1085→782、`mobile/www/index.html` 1845→1638、删 6 个冗余文件与 54 个死 i18n Key；Web 104/769 + vue-tsc/eslint/prettier 全绿 |
| T03 | accepted | 产品（0SG9BHGN401ES） | A03-T03-r1 | 跨端纯 V4 契约审计、`mobile/README.md` 更新、`docs/verification/20261211-unified-connections-entropy-reduction.md` 与全量复测 | 三端全量门禁与纯 V4 契约 100% 通过 |

- **分配历史**：
  - `2026-12-11 17:22`：`T01`（`A03-T01-r1` → `后端开发`，频道任务 `0SGC0H0FR005F`）、`T02`（`A03-T02-r1` → `前端开发`，频道任务 `0SGC0H4D802G5`）、`T03`（`A03-T03-r1` → `产品`），依据消息 `#57`。

## Checks and review / 检查与审查记录

- **必跑质量门禁（2026-12-11 合流后全量实测通过）**：
  - Python：`pytest tests/unit`（`1007 passed`）、`mypy src tests`（`402 files` 0 错）、`ruff check .`（通过）、`ruff format --check .`（`915 files formatted`）
  - Android：`gradlew testDebugUnitTest --rerun-tasks`（`9 suites / 49 tests / 0 failures`）；离线页双文件 SHA-256 均为 `FD05CC0128F91D7CCAACF4573FEBFBFBC949DCA4F548D11FBE04D72B61F42058`，内联 JS 语法 OK
  - Web：`vitest run`（`104 files / 769 passed`）、`vue-tsc --noEmit`（0 错）、`eslint .`（0 错 0 警告）、`prettier --check .`（全通过）
  - 仓库与契约：纯 V4 跨端契约 100% 匹配，Android V3 残留 0 命中，`git diff --check` 通过
- **完整验收记录**：见 `docs/verification/20261211-unified-connections-entropy-reduction.md`。
