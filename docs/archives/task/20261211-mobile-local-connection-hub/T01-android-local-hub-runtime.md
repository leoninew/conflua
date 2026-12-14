# Task / 子任务 T01：android-local-hub-runtime

最后修改时间: 2026-12-11 20:20:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261211-mobile-local-connection-hub.md`
  - 总计划：`docs/plan/20261211-mobile-local-connection-hub.md`（`rev1`，任务 ID `T01`）
- **交付与验收**：覆盖 `A01`–`A04`、`A06`、`A07` 中 Android 原生运行时改造、冷启动零设备直开与有设备探活分流、`LocalHubPage` 宿主、V5 壳桥接、偏好与更新联动、文案清理及 JUnit 单元测试。
- **工作范围与直接依赖**：
  - 允许修改：`mobile/android/app/src/main/java/cn/preflite/conflua/`、`mobile/android/app/src/main/res/`、`mobile/android/app/src/test/java/cn/preflite/conflua/`，以及本子任务文档。
  - **禁止修改**：`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`、`web/`、`src/`、`tests/`、`gate/`。
  - 直接前置依赖：无（基线 `develop` @ `396d078`，与 `T02`、`T03` 按总计划契约 2.1 / 2.2 并行实施）。
- **技术方案与检查**：
  1. **废除零设备引导服联网路径（`ServerProfiles.java`、`MainActivity.java`）**：
     - `ServerProfiles` 新增 `hasDevices()` / `hasActiveEndpoint()` 辅助方法；保留 `activeOrigin()` / `activeEntryUrl()` 在有设备时的语义（以及无设备时供兼容测试的稳定兜底），但 `MainActivity.load()` 在 `!profiles.hasDevices()` 时不再调用 `startServer()` 加载 `https://conflua.preflite.cn/connections`，而是 0ms 直接收起开屏页展示本地 Hub（`view="connections", canReturn=false, notice=null`）。
     - `ServerProfiles.buildShellInfoJson(...)` 升级 `apiVersion` 为 `5`，保持全部 V4 字段兼容。
  2. **有已保存设备的冷启动并行探活分流（`DeviceConnectionController.java`、`MainActivity.java`）**：
     - 在 `DeviceConnectionController` 新增冷启动探活入口 `connectDeviceForStartup(String deviceId)`（复用既有并行探测与 `LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)` 选路及 Android 37 本地网络权限处理）：
       - 探测到在线通道：激活该通道；若与当前 Activity 配置的 `gateOrigin` 同源，直接配置 `WebViewEgress` 并加载 `entryUrl`；若跨源，持久化激活通道并携带跳过重复探活的 Intent extra 调用 `recreate()` 直达加载。
       - 全部通道离线/超时/SSL/HTTP/缺权限：立即收起开屏页，展示本地 Hub（`view="connections", canReturn=false`），并在 `notice` 中携带失败设备 `deviceId`、`deviceLabel`、`origin`、`errorCode`、`message` 与 `permissionDenied`。
     - 保留 `LoadTimeoutGuard` 与 `GateWebViewClient` 对已探测在线通道主文档加载失败的保护，失败后同样落回本地 Hub 的 `connections` 视图带紧凑 `notice`。
  3. **本地 Hub 宿主重构（`GateOfflinePage.java` → `LocalHubPage.java`）**：
     - 将 `GateOfflinePage` 升级/重命名为 `LocalHubPage`（封装 `file:///android_asset/public/index.html`，保留严苛安全配置与 `https://conflua-settings.invalid` 动作拦截）。
     - 实现总计划契约 2.2 的全部 Java → JS 推送方法：`showHub(payload)`、`updateDeviceState(...)`、`showDeviceActionResult(...)`、`setDeviceActionPending(...)`、`showInvalidDeviceAddress(...)`、`applyClientPreferences(...)`、`updateAppUpdateState(...)`、`handleBack(...)`。
     - 实现全部 JS → Java 动作路由：`/close`、`/retry`、`/refresh`、`/add-device`、`/connect-device`、`/connect-endpoint`、`/rename-device`、`/delete-device`、`/delete-endpoint`、`/save-preferences`、`/update-check`、`/update-download`、`/update-cancel`、`/update-install`、`/open-github`。
     - 注意：`LocalHubPage` 复用或按需创建时支持在聊天室之上叠起（`canReturn=true`，底层 `ServerWebView` 保持存活不销毁），关闭时仅隐藏/移除浮层恢复 WebView 可见性；当 `AppUpdateManager` 状态变更时，同时推送给 `LocalHubPage` 和底层 `ServerWebView`。
  4. **Android V5 壳桥接与偏好实时同步（`MainActivity.ShellActions`）**：
     - 新增 `@JavascriptInterface` 方法：`openConnections()`、`openConnectionsWithNotice(String deviceId, String errorCode, String message)`、`openClientSettings()`，并保留全部 V4 方法不变。
     - 当用户在本地 Hub 通过 `/save-preferences` 保存偏好时，写入 `ServerProfiles.syncClientPreferences(...)`，立即刷新系统栏主题，并向已加载的底层 WebView 派发 CustomEvent `conflua-client-preferences-changed`（契约 2.1）。
  5. **返回键与文案清理（`MainActivity.java`、`values/strings.xml`、`values-en/strings.xml`）**：
     - 返回键在 Hub 展示时先调 `hub.handleBack(...)`；未消费时若 `canReturn == true` 直接收起 Hub 回聊天室，否则执行根页双击退出（不再错误调用 `webView.goBack()` 回到失败页）。
     - 全面清理 `values/strings.xml` 与 `values-en/strings.xml` 中的旧词「网关 / gateway」（如 `gate_timeout_error` 等统一改为「设备 / device」表述）。
  6. **必跑检查**：
     - 加载 `D:\ProgramFiles\Android\use-android-env.ps1`，在 `mobile/android` 下执行 `.\gradlew.bat testDebugUnitTest --rerun-tasks`。
     - 更新并新增 JUnit 单测：覆盖 `LocalHubPage` payload 构建、`DeviceConnectionController` 冷启动探活选路与离线回退、`ServerProfiles` `apiVersion: 5` 与 `hasDevices()`、偏好同步与错误文案映射。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`，分配编号 `A01-T01-r1`，执行者 `agy (gemini-4-hydrogen-high)`，授权来源 2026-12-11 用户 `/lead` 指令。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，分支 `develop` @ `396d078`，无前置任务依赖。
- 回报位置与渠道：更新本文件「进展与交付」章节并向主会话汇报。
- 接收记录：2026-12-11 20:22 已接收子任务 T01（`A01-T01-r1`），确认工作区 `D:\SourceCodes\mywork\conflua`（`develop` @ `396d078`）及允许修改目录边界，开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部实施与单测验证，无阻塞，待 T04 跨端联调与真机/APK 集成验收。
- 交付：
  - `mobile/android/app/src/main/java/cn/preflite/conflua/ServerProfiles.java`：新增 `hasDevices()`、`hasActiveEndpoint()`、`findDeviceByIdOrInstance()`、`buildClientPreferencesEventJson()`、`resolveLocaleForLanguage()`；`buildShellInfoJson()` 升级 `apiVersion` 为 `5` 并完整保留全部 V4 字段。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceConnectionController.java`：新增冷启动探活入口 `connectDeviceForStartup(String deviceId)` 与 `Host.onStartupProbeFailed(...)`，复用既有并行探测与 `LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)` 选路、Android 37 本地网络权限回退公网及单通道超时/HTTP/SSL 失败映射。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/LocalHubPage.java`（替换移除 `GateOfflinePage.java`）：保留本地 `file:///android_asset/public/index.html`、`setBlockNetworkLoads(true)`、`setAllowFileAccess(false)` 与 `https://conflua-settings.invalid` 拦截；完整实现契约 2.2 的 Java → JS 方法（`showHub`、`updateDeviceState`、`showDeviceActionResult`、`setDeviceActionPending`、`showInvalidDeviceAddress`、`applyClientPreferences`、`updateAppUpdateState`、`__confluaPanelBack`）及 `Notice` 结构化载荷。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/GateWebViewClient.java`：扩展错误回调传递 `errorCode`（`network_error` / `http_error` / `ssl_error`），供本地 Hub 顶部错误条展示。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/MainActivity.java`：
    - 零设备或无活跃设备冷启动 0ms 直接收起开屏页展示 `LocalHubPage`（`view="connections"`, `canReturn=false`, `notice=null`），彻底废除加载 `bootstrapOrigin + "/connections"`；
    - 有活跃设备冷启动在开屏期调用 `connectDeviceForStartup`，同源在线直连 `startServer()`，跨源在线写入激活通道并携带 `EXTRA_SKIP_STARTUP_PROBE` 调用 `recreate()` 跳过二次探活，全通道失败则收起开屏页展示 `LocalHubPage` 带紧凑 `notice`；
    - `ShellActions` 升级 V5，保留全部 V4 方法并新增 `openConnections()`、`openConnectionsWithNotice(deviceId, errorCode, message)`、`openClientSettings()`；
    - 实现契约 2.2 全部 JS → Java 路由（`/close`、`/retry`、`/refresh`、`/add-device`、`/connect-device`、`/connect-endpoint`、`/rename-device`、`/delete-device`、`/delete-endpoint`、`/save-preferences`、`/update-check`、`/update-download`、`/update-cancel`、`/update-install`、`/open-github`）；
    - `/save-preferences` 持久化后刷新系统栏并同步推送 `LocalHubPage.applyClientPreferences` 与 WebView `CustomEvent("conflua-client-preferences-changed")`；`AppUpdateManager` 状态变更同步推送 `LocalHubPage` 与 WebView；聊天室之上叠起 Hub 保持 `ServerWebView` 存活，`/close` 或返回键未消费时 `canReturn=true` 直接收起 Hub 不重载、`canReturn=false` 执行双击退出。
  - `mobile/android/app/src/main/res/values/strings.xml`、`mobile/android/app/src/main/res/values-en/strings.xml`：清理全部文本中的「网关 / gateway」为「设备 / device」。
  - `mobile/android/app/src/test/java/cn/preflite/conflua/LocalHubPageTest.java`（新增）、`ServerProfilesTest.java`、`DeviceConnectionControllerTest.java`：覆盖 `LocalHubPage.buildShowHubPayload`、`apiVersion: 5`、`hasDevices()`/`hasActiveEndpoint()`、`findDeviceByIdOrInstance()`、`buildClientPreferencesEventJson()` 及冷启动探活选路、Android 37 权限回退、离线/超时 `Notice` 回调。
- 版本和证据：基线 `develop` @ `396d078`，未执行 `git commit` / `git push`，未触碰 `mobile/www/index.html`、`assets/public/index.html`、`web/`、`src/`、`tests/`、`gate/`、`screen/`。
- 检查和验收：
  - `. D:\ProgramFiles\Android\use-android-env.ps1; Set-Location mobile/android; .\gradlew.bat testDebugUnitTest --rerun-tasks`：`BUILD SUCCESSFUL`（71 actionable tasks: 71 executed），10 个测试套共 55 个用例全部通过（0 failures, 0 errors, 0 skipped）。
  - `git diff --check -- mobile/android/app/src/main/java/cn/preflite/conflua/ mobile/android/app/src/main/res/ mobile/android/app/src/test/java/cn/preflite/conflua/`：退出码 `0`。
  - `rg -i "gateway|网关" mobile/android/app/src/main/res/values/strings.xml mobile/android/app/src/main/res/values-en/strings.xml`：仅剩 XML 资源键名 `gateway_probe_*`，文案文本中已零残留。
- 风险与未完成项：
  - Android 端 `LocalHubPage` 与 `mobile/www/index.html`（T02）、`web/`（T03）尚未在本子任务内做端到端真机/WebView 联调，待 T04 汇总并行交付后统一验证。
  - 保留 `ServerProfiles.activeEntryUrl()` 在无设备时返回 `bootstrapOrigin + "/connections"` 供既有纯 JVM 单元测试兼容；`MainActivity.load()` 已在 `!profiles.hasDevices()` 与 `activeDevice() == null` 分支拦截，运行时绝不发起该请求。
