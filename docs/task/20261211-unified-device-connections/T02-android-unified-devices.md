# Task / 子任务 T02：android-unified-devices

最后修改时间: 2026-12-11 16:46:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261211-unified-device-connections.md`
  - 总计划：`docs/plan/20261211-unified-device-connections.md`（`rev1`，任务 ID `T02`）
- **交付与验收**：覆盖 `A01`–`A05`、`A07`、`A08` 中 Android 原生壳 V4 统一设备多通道存储、地址解析、并行智能选路、直达启动、原生离线页升级及单元测试。
- **工作范围与直接依赖**：
  - 允许修改：`mobile/android/app/src/main/java/cn/preflite/conflua/`、`mobile/android/app/src/main/res/`（如需增补字符串资源）、`mobile/android/app/src/test/java/cn/preflite/conflua/`、`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`（须与 `mobile/www/index.html` 字节一致），以及本子任务文档。
  - **禁止修改**：`src/`、`tests/`、`web/`、`gate/`。
  - 直接前置依赖：无（基于 `develop` @ `827d705`）。
- **技术方案与检查**：
  1. **地址解析（`GateUrlPolicy.java`）**：
     - 新增 `ParsedDeviceAddress`（`mode: "lan" | "gate"`, `origin`, `instanceId`）与 `parseDeviceAddress(String raw)`：
       - LAN：仅允许私网/回环/`.local` 的 `http://`（或按既有策略），路径允许 `""` / `"/"` / `"/static"` / `"/static/"`，无 query/fragment → `mode="lan", origin, instanceId=""`。
       - Gate：`https://` 且 query 仅含合法 `instance` 参数（正则 `^[a-zA-Z0-9_-]{4,32}$`），路径允许 `""` / `"/"` / `"/remote/pair"` / `"/remote/pair/"` → `mode="gate", origin, instanceId`。
       - 纯 `https://` 无 `instance` 参数 → 明确区分 `isPureHttpsOrigin(raw)` 供上层返回 `missing_instance_id`。
     - 保留原有 `normalize` / `normalizeGatewayInput` / `classify` 安全规则不降级。
  2. **探测能力（`GatewayReachabilityProbe.java`）**：
     - 保留原 `probe(origin)` 兼容。
     - 新增 `probeLanAccess(String origin)`（短超时 `2500ms`，`GET <origin>/lan/access`，解析 JSON `mode=="lan"`, `instanceId`, `label`；注意不走系统代理 `Proxy.NO_PROXY`）。
     - 新增 `probeGateAccess(String origin, String instanceId)`（超时 `4000ms`，`GET <origin>/gate/access` 带请求头 `X-Conflua-Instance: <instanceId>`，HTTP 200 且 `state != "offline"` 判定设备在线可达，`state == "offline"` 判定目标 PC 隧道离线，同时返回 `gateReachable` 与 `deviceOnline` 语义区分）。
  3. **统一设备+多通道持久化与迁移（`ServerProfiles.java`）**：
     - 新增持久化键 `devices`、`active_device_id`、`active_endpoint_id`；保留 `clientPreferences` 持久化逻辑完全不受影响！
     - 数据模型：`DeviceRecord(id, instanceId, label, labelCustomized, lastUsedAt, List<EndpointRecord>)` 与 `EndpointRecord(id, mode, origin, instanceId, lastUsedAt, authState)`（`authState` 归一化为 `"unknown" | "authorized" | "unpaired" | "revoked"`）。
     - 老数据平滑迁移：首次无 `devices` 键时读取旧 `gateways`：凡 `http://`（LAN）记录迁移为独立 `DeviceRecord`（含 1 条 `lan` endpoint）；默认公网 `https://conflua.preflite.cn` 不伪造设备（仅作引导源 `GateUrlPolicy.DEFAULT_ORIGIN`）。
     - 核心聚合与合并方法（方案 B）：
       - `addOrMergeDeviceEndpoint(mode, origin, instanceId, rawLabel, explicitLabel, activate)`：先按通道精确去重；其次若 `instanceId` 非空则合并进同 `instanceId` 的既有设备；否则新建设备。保留/同步自定义名称与 `lastUsedAt`。
       - `syncEndpointState(mode, origin, instanceId, remoteLabel, authState)`：补齐 `instanceId`、更新 `authState` 与非自定义设备名；**若补齐 `instanceId` 后与另一台既有设备 `instanceId` 冲突，自动合并两台设备（合并去重 endpoints，保留自定义名称并修正 `activeDeviceId`/`activeEndpointId`）**！
       - `selectEndpoint(deviceId, endpointId)`、`renameDevice(deviceId, rawLabel)`、`removeDevice(deviceId)`、`removeDeviceEndpoint(deviceId, endpointId)`。
       - `activeOrigin()`：有激活通道时返回其 `origin`，无设备时返回 `GateUrlPolicy.DEFAULT_ORIGIN`。
       - `activeEntryUrl()`：无设备时返回 `GateUrlPolicy.DEFAULT_ORIGIN + "/connections"`；LAN 返回 `origin`；Gate 返回 `origin + "/?instance=" + instanceId`。
     - `buildShellInfoJson(...)` 升级为 `apiVersion: 4`，输出计划 2.2 锁定的全部新字段（`defaultBootstrapOrigin`、`activeDeviceId`、`activeEndpointId`、`devices`、`deviceCount`、`clientPreferences`）并保留 V3 兼容字段（`defaultGatewayOrigin`、`activeGateway`、`gateways`、`gatewayCount`）。
  4. **`MainActivity.java` 桥接与并行选路**：
     - `startServer()` 改用 `webView.start(gateOrigin, profiles.activeEntryUrl())`；保持 `WebViewCompat.setProfile(webView, profiles.webViewProfile())` 与 `WebViewEgress.configure(gateOrigin, ...)` 隔离策略不变。
     - `ShellActions` 实现计划 2.2 锁定的 V4 全部方法：`addDeviceAddress`、`connectDevice`、`connectDeviceEndpoint`、`renameDevice`、`removeDevice`、`removeDeviceEndpoint`、`syncDeviceEndpointState`、`reloadActiveDevice`，并保留旧 V3 方法兼容（防止线上旧静态包崩溃）。
     - `connectDevice(deviceId)` 实现多通道并行探测与锁定优先级：`LAN(reachable & authorized) > Gate(reachable & authorized) > LAN(reachable) > Gate(reachable)`；同源返回/派发 `sameOrigin: true`，跨源激活并 `recreate()` 直达 `activeEntryUrl()`；所有异步操作通过 CustomEvent `conflua-device-action-result` 回传前端。
     - `addDeviceAddress`：无论目标在线还是离线均保存/归并设备；LAN 需兼容 Android 37 本地网络权限申请流。
  5. **原生离线兜底页（`GateOfflinePage.java`、`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`）**：
     - 初始化与更新 payload 改为传递 `devices`、`activeDeviceId`、`activeEndpointId`（标题/文案升级为「连接管理 / 我的设备 / 当前设备暂时无法连接」，保留中英双语与深浅色主题同步）。
     - 支持展示所有设备及其 `局域网` / `公网` 通道标签、点击切换设备（走 `connectDevice` 智能选路）、统一「+ 添加设备」（接受 LAN 和 Gate 完整地址，不再拒绝 `instance=`）、重命名、删除与重试连接。
     - 同步确保 `mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` 内容完全一致。
  6. **必跑检查**：
     - 加载 Android 工具链后在 `mobile/android` 下执行 `.\gradlew.bat testDebugUnitTest`（补充覆盖 `GateUrlPolicyTest`、`GatewayReachabilityProbeTest`、`ServerProfilesTest` 的 V4 设备归并、老数据迁移、智能选路与地址解析用例）。
     - 校验 `mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` 哈希一致。

## Handoff and reception / 交接与接收

- **分配与授权**：总计划 `rev1`，分配编号 `A02-T02-r1`，执行者 `打杂（0SGA2912803P3）`，授权来源频道 `0SG9BE9AC00K9` 消息 `#40`。
- **工作区、基线和前置版本**：`D:\SourceCodes\mywork\conflua`，分支 `develop`，基线 `827d705`，无前置依赖。
- **回报位置与渠道**：更新本文件「进展与交付」章节后，通过 Conflua `message_publish` 定向回报 `@产品`，并更新名下频道任务状态。
- **接收记录**：`2026-12-11 16:21`，执行者 `打杂（0SGA2912803P3）` 已核对频道消息 `#42`、总计划 `rev1`、分配编号 `A02-T02-r1` 与频道任务 `T8 / 0SGBJ944R034P`；工作目录 `D:\SourceCodes\mywork\conflua`，分支 `develop` @ `827d705`，已跟踪文件无改动，现有未跟踪文件仅为本变更的意图、总计划和子任务文档。任务已更新为 `in_progress`，按锁定契约实施，不修改禁止目录，不提交或推送。

## Progress and submission / 进展与交付

- **进展与阻塞**：无阻塞。已按锁定契约完成地址解析、LAN/Gate 身份探测、V4 统一设备持久化与迁移、同 `instanceId` 自动归并、并行选路、跨源直达启动、V4 桥接与原生离线页升级；工作区其他成员的 `src/`、`tests/`、`web/` 改动未触碰。
- **交付**：
  - `GateUrlPolicy`：新增 `ParsedDeviceAddress` / `parseDeviceAddress`，同时接受 LAN 与带 `instance` 的 Gate 完整地址；纯 HTTPS 不含 `instance` 由调用方返回 `missing_instance_id`；原有网关安全校验保持不变。
  - `GatewayReachabilityProbe`：新增 `probeLanAccess`（2.5s、`/lan/access`、解析 `instanceId`/`label`/授权态）与 `probeGateAccess`（4.0s、`X-Conflua-Instance`、区分 `gateReachable` 与 `deviceOnline`）。
  - `ServerProfiles`：升级 `devices` / `active_device_id` / `active_endpoint_id` 持久化，老 `gateways` 仅将 LAN 迁移为设备，默认公网只作引导源；支持按通道去重、按 `instanceId` 归并与自定义名称同步；`activeEntryUrl()` 按无设备、LAN、Gate 分别返回 `/connections`、`origin`、`origin/?instance=id`；`buildShellInfoJson` 输出 `apiVersion: 4` 新字段并保留 V3 兼容字段与 `clientPreferences`。
  - `MainActivity`：启动改用 `activeEntryUrl()`；新增 `addDeviceAddress`、`connectDevice`、`connectDeviceEndpoint`、`renameDevice`、`removeDevice`、`removeDeviceEndpoint`、`syncDeviceEndpointState`、`reloadActiveDevice`，保留 V3 方法；多通道并行探测并按 `LAN(可达且授权) > Gate(可达且授权) > LAN(可达) > Gate(可达)` 选路，异步结果通过 `conflua-device-action-result` 派发。
  - `GateOfflinePage` 与离线页：升级为「连接管理 / 我的设备」，展示设备与多通道标签，支持统一添加 LAN/Gate 完整地址、点击智能连接、显式选通道、重命名、删除设备/通道与刷新；`mobile/www/index.html` 已同步到 `assets/public/index.html`。
- **版本和证据**：基线 `develop` @ `827d705`；只修改 `mobile/` 与本 T02 文档；`node` 脚本语法检查通过；两份离线页 SHA-256 完全一致；`git diff --check` 无输出。
- **检查和验收**：已加载 `D:\ProgramFiles\Android\use-android-env.ps1`，在 `mobile/android` 执行 `.\gradlew.bat testDebugUnitTest`，`BUILD SUCCESSFUL`，51 个 JUnit 测试通过；新增覆盖地址解析、LAN/Gate 探测语义、老网关迁移、同 `instanceId` 归并、自定义名称/激活通道保留、删除保护、选路优先级与安全事件 JSON。
- **风险与未完成项**：未在真机验证 Android 37 本地网络授权弹窗及实际 WebView 跨源重载，建议 T04 阶段做一次设备联调；LAN 探测仍通过注入的 `UrlOpener` 创建连接（默认实现在 `http://` 上强制 `Proxy.NO_PROXY`），测试使用桩连接，未额外模拟系统代理环境。
