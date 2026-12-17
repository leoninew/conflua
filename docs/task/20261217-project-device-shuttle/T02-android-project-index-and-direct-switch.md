# Task / 子任务 T02：android-project-index-and-direct-switch

最后修改时间: 2026-12-17 09:26:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-project-device-shuttle.md`、`docs/plan/20261217-project-device-shuttle.md`（任务 ID：`T02`，方案修订：`rev1`）
- 交付与验收：
  - Android 本地设备项目索引存储（独立 SharedPreferences Key `device_projects_v1`，随设备合并自动迁移、随设备删除自动清理）；
  - `__confluaAndroidShell`（`AndroidShellBridge`）新增 `syncDeviceProjects`、`getDeviceProjectsIndex`、`connectDeviceProject` 三个向后兼容方法；
  - `DeviceConnectionController`、`ActivityTransitionExtras`、`MainActivity` 支持在既有智能选路（LAN 优先回退 Gate）基础上携带经严格校验的目标相对路径 `/room/<roomId>?repo=<key>` 实现同源直跳与跨源 `recreate()` 后直达目标项目，全部通道不可达时不离开当前 WebView 并派发 `conflua-device-project-switch-result` 事件；
  - 对应 JUnit 单测覆盖；
  - 验收覆盖：`A04`、`A06`、`A07`（Android 门禁部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（可与 `T01`、`T03` 并发执行）。
  - **可写文件范围（仅限 Android 原生壳与单测）**：
    - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceProjectIndexStore.java`（新增）
    - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceTargetRoutePolicy.java`（新增）
    - `mobile/android/app/src/main/java/cn/preflite/conflua/ServerProfiles.java`
    - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShellBridge.java`
    - `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceConnectionController.java`
    - `mobile/android/app/src/main/java/cn/preflite/conflua/ActivityTransitionExtras.java`
    - `mobile/android/app/src/main/java/cn/preflite/conflua/MainActivity.java`
    - `mobile/android/app/src/test/java/cn/preflite/conflua/` 下对应新增/更新单测
  - **共享约束**：禁止修改 `src/`、`web/`、`gate/`；严格维持按 Origin 隔离的 `WebViewProfile`、`HttpOnly` Cookie 与 `WebViewEgress` 安全边界，不得跨 Profile 读取 Cookie，不得破坏既有 V6 壳桥接兼容性。
- 技术方案与检查：
  1. **本地项目索引（`DeviceProjectIndexStore.java` + `ServerProfiles.java`）**：
     - `SharedPreferences` 存 `device_projects_v1` JSON Map（`deviceId -> ProjectSummary[]`），字段为 `{ id, name, workspacePath, repositoryKey }`；
     - 仅保留含非空 `repositoryKey` 的项目，每设备上限 128 条；对 `id`（匹配 `^[A-Za-z0-9_-]{1,64}$`）、`name`（截断 80）、`workspacePath`（截断 500）、`repositoryKey`（截断 256）严格去除控制字符；
     - `ServerProfiles` 在合并设备（`mergeStoredDevice` / `addOrMergeDeviceEndpoint` / `syncEndpointState` 合并同 `serverDeviceId`）时合并索引，在 `removeDevice` 时清理对应索引；线程安全延续 `synchronized`。
  2. **安全目标路径策略（`DeviceTargetRoutePolicy.java`）**：
     - `buildSafeProjectPath(String roomId, String repositoryKey)`：严格校验 `roomId` 符合 `^[A-Za-z0-9_-]{1,64}$`，构造 `/room/<roomId>` 及可选 `?repo=<UTF-8 URL encoded repositoryKey>`（若 `repositoryKey` 非空且合法）；
     - `sanitizeTargetEntryPath(String rawPath)`：二次校验仅接受 `/room/<safeId>` 及可选单参数 `repo=...`，拒绝任何协议、`//`、`..`、换行、额外未知参数或超长串；
     - `buildEntryUrl(DeviceRecords.EndpointRecord endpoint, String targetPath)`：LAN 返回 `origin + targetPath`；Gate 返回 `origin + targetPath + (targetPath.contains("?") ? "&device=" : "?device=") + endpoint.serverDeviceId`。
  3. **智能选路直达与失败回传（`DeviceConnectionController.java` + `ActivityTransitionExtras.java` + `MainActivity.java` + `AndroidShellBridge.java`）**：
     - `DeviceRequest` 扩展可选 `targetEntryPath` 与 `notifyWebViewOnFailure`（或独立动作 `"connect_project"`，不弹出 LocalHub 遮罩）；
     - `connectDeviceProject(deviceId, roomId, repositoryKey)` 校验参数后发起既有并发探活与智能选路；
     - 选路成功后：`DeviceSelection` 携带 `targetEntryPath`；同 Origin 调用 `beginSameOriginNavigation(buildEntryUrl(endpoint, targetEntryPath))`，跨 Origin 通过 `ActivityTransitionExtras.writeTargetEntryPath(intent, targetEntryPath)` 传给 `recreate()` 后由 `currentTargetEntryUrl()` 消费并加载；
     - 选路失败（离线 / 超时 / 缺局域网权限）时：停留在当前 WebView，向主 WebView 派发 `window.dispatchEvent(new CustomEvent("conflua-device-project-switch-result", { detail: { requestId, ok: false, deviceId, error, message } }))`。
  4. **检查入口**：
     - `cd mobile/android && ./gradlew testDebugUnitTest`（Windows 下 `.\gradlew.bat testDebugUnitTest`）
     - 按环境许可执行 `.\gradlew.bat compileDebugJavaWithJavac` / `assembleDebug`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-project-device-shuttle.md`（`rev1`）；频道任务 `T2`（`0SJ65MWA403Z0`）；分配编号 `D02`；执行者 `移动端开发`（`0SJ69D2WC00JK`）；授权依据：频道 `0SJ6011ZR03KF` 消息 `#8`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`，无前置交付依赖。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ6011ZR03KF` 定向 `@产品` 回报。
- 接收记录：2026-12-17 09:12 由 `移动端开发`（`0SJ69D2WC00JK`）接单，核对工作区 `D:/SourceCodes/mywork/conflua-1217`、分支 `conflua/1217`、基线 `ac95ef29` 与总计划 `rev1` §3 契约一致，已将频道任务 `T2` 更新为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T02` 全部实现与验证，无阻塞。
- 交付：
  - 新增 `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceTargetRoutePolicy.java`：实现 `isValidRoomId`、`isValidRepositoryKey`、`buildSafeProjectPath`、`sanitizeTargetEntryPath`（严格白名单校验 `/room/<safeId>` 及可选单参数 `repo=...`，拒绝协议、`//`、`..`、编码穿越、控制字符、空白字符、片段与未知参数）与 `buildEntryUrl`（LAN/Gate 入口 URL 拼接并复用 `GateUrlPolicy.classify` 复核）。
  - 新增 `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceProjectIndexStore.java`：使用独立 SharedPreferences key `device_projects_v1` 持久化 `{ "<deviceId>": [{ id, name, workspacePath, repositoryKey }] }`，仅保留含非空合法 `repositoryKey` 的项目，单设备上限 128 条、按 `id` 去重并对各字段去除控制字符与截断。
  - 修改 `mobile/android/app/src/main/java/cn/preflite/conflua/ServerProfiles.java`：接入 `DeviceProjectIndexStore`，保持 `synchronized` 线程安全；在设备合并/规范化（`mergeStoredDevice` / `addOrMergeDeviceEndpoint` / `mergeMatchingDevices`）时同步合并迁移项目索引，在 `removeDevice` 与末条 endpoint 删除时同步清理索引；新增 `syncDeviceProjects`、`getDeviceProjects`、`buildDeviceProjectsIndexJson`。
  - 修改 `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceRecords.java`：`DeviceSelection` 向后兼容扩展可选 `targetEntryPath` 字段与 `withTargetEntryPath(...)`。
  - 修改 `mobile/android/app/src/main/java/cn/preflite/conflua/ActivityTransitionExtras.java`：新增 `EXTRA_TARGET_ENTRY_PATH` 及 `writeTargetEntryPath` / `clearTargetEntryPath` / `consumeTargetEntryPath`（读写双向白名单净化、一次性消费）。
  - 修改 `mobile/android/app/src/main/java/cn/preflite/conflua/DeviceConnectionController.java`：`DeviceRequest` 扩展 `targetEntryPath` 与 `connect_project` 动作；新增 `connectDeviceProject(deviceId, roomId, repositoryKey)` 与 `Host.dispatchProjectSwitchResult`；复用并发探活与智能选路（LAN 优先回退 Gate），不触发 LocalHub 遮罩；全部通道不可达或缺少局域网权限时不切换活跃设备并回传 `conflua-device-project-switch-result` 事件载荷。
  - 修改 `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShellBridge.java`：在 V6 契约上向后兼容扩展 3 个 `@JavascriptInterface` 方法（共 20 个）：`syncDeviceProjects`、`getDeviceProjectsIndex`、`connectDeviceProject`。
  - 修改 `mobile/android/app/src/main/java/cn/preflite/conflua/MainActivity.java`：接入 `pendingTargetEntryPath` 一次性消费与清理，支持同 Origin `beginSameOriginNavigation(buildEntryUrl(...))` 与跨 Origin `flushCookies()` + `writeTargetEntryPath` + `beginCrossOriginRecreate` 后由 `currentTargetEntryUrl()` 直达目标项目，以及向主 WebView 派发 `conflua-device-project-switch-result` CustomEvent。
  - 新增/更新单测：`DeviceTargetRoutePolicyTest.java`、`DeviceProjectIndexStoreTest.java`、`AndroidShellBridgeTest.java`、`DeviceConnectionControllerTest.java`。
- 版本和证据：
  - 工作区 `D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`（未自动提交）；变更严格限定于 `mobile/` 与本任务文档。
  - 仅改动文件（12 个 `mobile/` 源码与单测文件 + 本任务文档），未改动 `src/`、`web/`、`gate/`、`docs/intent/`、`docs/plan/`。
- 检查和验收：
  - `mobile/android`: `.\gradlew.bat testDebugUnitTest compileDebugJavaWithJavac assembleDebug`（`JAVA_HOME=D:\ProgramFiles\Android\jdk-21`，`ANDROID_HOME=D:\ProgramFiles\Android\Sdk`）— **BUILD SUCCESSFUL**，13 个测试类共 **78 个 JUnit 单测全部通过**（`failures=0, errors=0, skipped=0`），Debug 编译与 APK 打包通过。
  - `git diff --check` — 通过（零格式/空白错误）。
  - 验收覆盖：`A04`（Android 本地索引持久化与直达通道）、`A06`（离线/缺权限失败停留原页并回传事件）、`A07`（Android 单测与编译门禁）。
- 风险与未完成项：
  - 无阻塞项；跨端真机/WebView 端到端联调待 `T03` 前端接入完成后在 `T04` 统一集成验证。
  - 本工作树 `mobile/node_modules` 由 `pnpm --dir mobile install --frozen-lockfile --prefer-offline` 还原（已由 `mobile/.gitignore` 忽略，不污染 git 状态）。
