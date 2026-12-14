# Task / 任务：T01 backend-and-android-java-cleanup

最后修改时间: 2026-12-11 17:22:00

## Assignment / 分配与边界

- **所属特性**：`20261211-unified-connections-entropy-reduction`
- **计划与版本**：`docs/plan/20261211-unified-connections-entropy-reduction.md`（`rev1`）
- **分配编号**：`A03-T01-r1`（频道任务 `T14` / `0SGC0H0FR005F`）
- **执行者**：`后端开发（0SGAMJSPM02DP）`
- **验收标准覆盖**：`A01`、`A02`、`A03`、`A04`（Java 侧）、`A06`（Python + Android）
- **独占写入范围**：
  - 允许修改：`src/conflua/`、`tests/`、`mobile/android/app/src/main/java/cn/preflite/conflua/`、`mobile/android/app/src/test/java/cn/preflite/conflua/` 及本任务文档。
  - 严禁修改：`mobile/www/`、`mobile/android/app/src/main/assets/public/`、`web/`、`mobile/README.md`、`help/`、`gate/`；严禁执行 `git commit` / `git push`；任务状态保持 `in_progress` 待主责验收后收口。

## Implementation notes / 实施要点

### 一、E01 Python 后端收口
1. 补齐 `src/conflua/application/remote_access/peer_service.py` 中的 `PeerStore` 与 `PeerClient` `Protocol` 签名（显式声明 `probe_access(self, target: RemotePeerTarget, *, timeout_seconds: float | None = None)`、`delete_peer_scope(self, target_id: str, scope: Literal["endpoint", "device"]) -> list[str]` 以及单事务 upsert 方法）。
2. 彻底删除 `peer_service.py` 中所有 `getattr(self._client, ...)`、`getattr(self._store, ...)` 与 `try ... except TypeError` 反射胶水。
3. 消除 `LAN_CREATE_PROBE_TIMEOUT_SECONDS = 2.5` 在 `peer_service.py` 与 `peer_client.py` 中的重复定义（单一来源）。
4. 将 `_create_or_update_target_sync` 的重复分支（已有通道 / 新建通道）与两步 SQLite 写入收敛为单写事务原子 upsert + `instance_id` 名称继承/同步（`store.py` + `peer_service.py`）。
5. 同步更新 `tests/unit/application/remote_access/test_peer_service.py` 等单测假实现，确保所有既有行为测试与边界覆盖保持通过。

### 二、E02-Java Android 原生纯 V4 零兼容重构
1. **`ServerProfiles.java`（单一真实数据源 SSOT）**：
   - 仅持久化 `devices`、`active_device_id`、`active_endpoint_id`、`bootstrap_origin` 及外观/客户端偏好键（`ui_theme`、`ui_locale`、`ui_language`、`auto_read_aloud`、`client_device_label`、`client_prefs_synced`）。
   - 保留启动一次性迁移：当 `devices` 键不存在且旧 `gateways` 键存在时，迁移全部 `http://` 条目为 LAN 设备（保持原序、自定义标签与活跃 LAN 选中态），并保留自定义 `https://` 活跃网关到 `bootstrap_origin`；`persist()` 统一清除全部旧键 `LEGACY_KEYS = { "gateways", "active_gateway_id", "gate_origin", "hosts", "active_host_id" }`。
   - 彻底删除 `GatewayRecord`、`ActivationResult`、`gateways` Map、`activeGatewayId`、`syncLegacySelection`、`addGateway`、`selectGateway`、`renameGateway`、`removeGateway`、`restoreDefaultGateway`、`listRecords`、`listJson`、`count`、`containsId`、`getById`、`decodeRecord`、`defaultGatewayRecord`。
   - `buildShellInfoJson()` 严格按总计划 §1.1 输出纯 V4 JSON（**彻底移除** `defaultGatewayOrigin`、`activeGateway`、`gateways`、`gatewayCount`；`clientPreferences` 保持 `{ synced, theme, language, autoReadAloud, deviceLabel }` 不变）。
2. **新增 `DeviceConnectionController.java` + 瘦身 `MainActivity.java`**：
   - 将 V4 设备添加/连接/并行探测/超时保护/选路优先级（`LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)`）/错误归因/Android 37 权限回退/异步结果 JSON 构造完整抽离至 `DeviceConnectionController.java`，通过精简 `Host` 回调接口与 `MainActivity` 协作，便于脱离 Activity 独立单测。
   - 从 `MainActivity.java` 彻底删除 V3 网关切换全套代码：`ConnectionsLandingState`、`STATE_PENDING_CONNECTIONS_LANDING`、`PendingSwitch`、`GatewayDispatchResult`、`shouldConnectPreflight`、`shouldAddPreflight`、`performAddGateway`/`SelectGateway`/`RestoreDefaultGateway`、`runGatewaySwitch`、`applyActivation`、`deliverGatewaySwitchResult`、`pendingPermissionSwitch`，以及 `ShellActions` 全部 V3 `@JavascriptInterface` 方法（`addGateway*`、`selectGateway*`、`renameGateway`、`removeGateway`、`restoreDefaultGateway`、`reloadGateway`、`consumePendingConnectionsLanding`）和 `panelAction` 中的 V3 `/add` `/select` `/rename` `/delete` `/restore` 分支。
   - 保留 `MainActivity.java` 的 WebView/Profile/Cookie/Egress 隔离、V4 `ShellActions`（总计划 §1.2 清单）、TTS、AppUpdate、冷启动 `activeEntryUrl()` 直达、离线页托管与返回键处理。
3. **`GateOfflinePage.java` & `GateUrlPolicy.java`**：
   - `GateOfflinePage.java` 严格对齐总计划 §1.3：初始化调用 `window.showDevicePanel(payload)`（payload 仅含 `mode`, `reason`, `permissionDenied`, `appVersion`, `theme`, `locale`, `activeOrigin`, `activeLabel`, `devices`, `activeDeviceId`, `activeEndpointId`，**零 `gateways`/`activeGatewayId`/`defaultGatewayOrigin`**）；方法对齐为 `showProfiles`（`window.updateDeviceState`）、`showActionResult`（`window.showDeviceActionResult`）、`showDevicePending`（`window.setDeviceActionPending`）、`showInvalidDeviceAddress`（`window.showInvalidDeviceAddress`）、`applyAppearance`、`handleBack`；移除 `showSwitchError`、`showInvalidGateway`、`showSwitchPending` 等旧名称/死方法。
   - `GateUrlPolicy.java` 清理所有不再被任何文件调用的 V3 网关死方法（保留被 `GateWebViewClient`/`WebViewEgress`/`ServerProfiles` 使用的方法）。
4. **单元测试**：
   - 新增 `DeviceConnectionControllerTest.java` 覆盖并发 `requestId` 取消、并行探测选路、总超时兜底、Android 37 拒权回退 Gate、单通道详细错误码保留与离线页失败回传；
   - 更新 `ServerProfilesTest.java` / `GateUrlPolicyTest.java` / `MainActivityTest.java`（如有）：清理纯 V3 网关 CRUD 废弃断言，完整保留并加强 V3→V4 一次性迁移、旧键清除、纯 V4 `getShellInfo` 零旧字段断言。

## Verification / 验收检查清单

- Python：
  - `.\.venv\Scripts\pytest.exe tests/unit`
  - `.\.venv\Scripts\mypy.exe src tests`
  - `.\.venv\Scripts\ruff.exe check .`
  - `.\.venv\Scripts\ruff.exe format --check .`
- Android：
  - `. D:\ProgramFiles\Android\use-android-env.ps1; Set-Location mobile\android; .\gradlew.bat testDebugUnitTest --rerun-tasks`
- 仓库：`git diff --check src/ tests/ mobile/android/app/src/`

## Delivery evidence / 交付证据

- **交付时间与范围**：2026-12-11 17:33，严格限定修改 `src/conflua/`、`tests/`、`mobile/android/app/src/main/java/cn/preflite/conflua/`、`mobile/android/app/src/test/java/cn/preflite/conflua/` 与本任务文档；未触碰 `mobile/www/`、`assets/public/`、`web/`、`mobile/README.md`、`help/`、`gate/`，未执行 `git commit` / `git push`。
- **核心改动与行数对比**：
  - `src/conflua/application/dto/remote_peers.py`（154 → 169 行）：抽取共享 `resolve_existing_device_label(...)` 供 `store.upsert_peer` 与 `peer_service.check_access` 复用。
  - `src/conflua/application/remote_access/peer_service.py`（288 → 193 行，-95 行）：补全 `PeerStore`（`upsert_peer`、`delete_peer_scope`、`list_peers_by_instance`）与 `PeerClient`（`probe_access`）`Protocol` 签名；删除全部 3 处 `getattr` / `try ... except TypeError` 反射胶水；保留单一 `LAN_CREATE_PROBE_TIMEOUT_SECONDS = 2.5` 定义。
  - `src/conflua/infrastructure/remote_access/peer_client.py`（272 → 271 行）：删除重复 `LAN_CREATE_PROBE_TIMEOUT_SECONDS` 常量。
  - `src/conflua/infrastructure/remote_access/store.py`（688 → 736 行）：将多步查询+更新+标签同步收敛为单写事务 `upsert_peer(...)`（`create_peer` 复用之），删除废弃的 `find_peer_by_endpoint`、`sync_instance_label`、`delete_peer`、`delete_peers_by_instance`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ServerProfiles.java`（1145 → 943 行，-202 行）：纯 V4 SSOT（`devices`、`activeDeviceId`、`activeEndpointId`、`bootstrapOrigin` + `clientPreferences`/外观），彻底移除 `GatewayRecord`、`ActivationResult`、`gateways`、`activeGatewayId`、`syncLegacySelection` 及全部 V3 gateway CRUD；保留启动一次性 `migrateLegacyGateways(...)`（迁入全部 `http://` 为 LAN 设备、保留自定义活跃 `https://` 至 `bootstrap_origin`）并在 `persist()` 清除全部 `LEGACY_KEYS`；`buildShellInfoJson()` 严格按总计划 §1.1 输出纯 V4 JSON（零 `defaultGatewayOrigin`/`activeGateway`/`gateways`/`gatewayCount`）；抽取公共 `sanitizeText(...)`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceConnectionController.java`（新建 605 行）& `MainActivity.java`（1928 → 974 行，-954 行）：抽离 V4 设备连接、并行探测、10s 屏障超时、`endpointRouteRank`/`chooseEndpoint`、`resolveDeviceFailureError`、Android 37 拒权回退 Gate 与结果 JSON 构造；彻底移除 `MainActivity` 中全部 V3 网关切换类、方法、JS 接口及 `panelAction` 分支（包括 `ConnectionsLandingState`、`PendingSwitch`、`GatewayDispatchResult`、`performAddGateway`/`SelectGateway`/`RestoreDefaultGateway` 等）。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/GateOfflinePage.java`（140 → 133 行）：严格对齐 §1.3 的 7 个 JS 函数与零旧字段 `buildInitPayload`，移除 `showInvalidGateway`/`showSwitchPending`/`showSwitchError`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/GateUrlPolicy.java`（307 → 294 行）：清理死方法 `looksLikePairingLink`、`configuredOrigin`。
- **单元测试变更**：
  - 新增 `DeviceConnectionControllerTest.java`（4 组并发取消、选路排序/错误码、Android 37 拒权回退 Gate、离线添加与纯 V4 `GateOfflinePage.buildInitPayload` 用例）；
  - 删除废弃 V3 测试 `ConnectionsLandingStateTest.java`；
  - 更新 `ServerProfilesTest.java`、`GateUrlPolicyTest.java`、`GatewayReachabilityProbeTest.java`（保留并验证一次性 V3→V4 迁移、旧键清除、纯 V4 `getShellInfo` 零旧字段与分块读取）。
- **全量门禁结果**（全部最后一次代码修改后运行）：
  - Python：`.\.venv\Scripts\pytest.exe tests/unit` → `1007 passed in 71.13s`；`.\.venv\Scripts\mypy.exe src tests` → `Success: no issues found in 402 source files`；`.\.venv\Scripts\ruff.exe check .` → `All checks passed!`；`.\.venv\Scripts\ruff.exe format --check .` → `914 files already formatted`。
  - Android：`.\gradlew.bat testDebugUnitTest --rerun-tasks` → `BUILD SUCCESSFUL in 11s`（`suites: 9 tests: 49 failures: 0 errors: 0 skipped: 0`）。
  - 仓库：`git diff --check src/ tests/ mobile/android/app/src/` 无输出。
