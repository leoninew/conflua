# Task / 子任务 T01：android-localhub-in-place-refresh

最后修改时间: 2026-12-28 09:27:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-connection-refresh-ux.md](../../intent/20261228-connection-refresh-ux.md)（`Accepted`）
  - 总计划：[20261228-connection-refresh-ux.md](../../plan/20261228-connection-refresh-ux.md)（`Accepted`，Rev 1，对应频道任务 `T2`）
- **交付目标与验收**：完成 Android 移动端 `LocalHub` 连接管理原地刷新当前活跃设备、主界面框架屏就绪后再平滑淡出 `LocalHub`、以及 `ColdSplashOverlay` 过早撤幕治理；满足 `A01`、`A02`、`A06`。
- **可写范围与前置依赖**：
  - 仅可修改 `mobile/` 下文件与本任务文档，**禁止修改 `web/`、`src/`、`desktop/`**；
  - 无前置依赖，与 `T02` 并行。
  - 涉及文件参考：
    - `mobile/hub/src/i18n.ts`、`types.ts`、`state.ts`、`actions.ts`、`renderDevices.ts`、`main.ts`、`mobile/hub/styles/devices.css`
    - `mobile/www/index.html`（由 `build-hub.mjs` 重新构建）
    - `mobile/android/app/src/main/java/cn/preflite/conflua/LocalHubPage.java`、`LocalHubCoordinator.java`、`MainActivity.java`、`ColdSplashOverlay.java`（及可选新增纯 Java 可测状态跟踪器如 `BackgroundReloadTracker.java`）
    - `mobile/android/app/src/test/java/cn/preflite/conflua/LocalHubPageTest.java` 及新增单测
- **实施步骤与检查入口**：
  1. 在 `mobile/hub/` 中新增活跃设备刷新态（`refreshing: "正在刷新…"` / `"Refreshing…"`、`refreshingDeviceId`/`refreshingEndpointId`、`window.setDeviceRefreshing(deviceId, endpointId)`、卡片显示 spinner + 文案并禁用当前行重复点击/菜单，允许点击其他设备切换取消）；
  2. 在 `mobile/android/` 中改造活跃设备 `/refresh` 链路：
     - 不关闭 `LocalHub`、不弹 `ColdSplashOverlay` 过渡幕布；
     - 保持 `ServerWebView` `View.VISIBLE` 在不透明 `LocalHub` 之下执行 `clearCache(true)` + `reload()`（或 `loadUrl`），以单调递增 `generation` 防串扰；
     - `onMainPageStarted` / `onMainPageFinished` / `handleLoadTimeout` / `showWithError` 在后台刷新期正常生效（`onPageFinished` 仅设 `3000ms` 宽容兜底）；
     - 收到 `notifyAppReady()` 后经 `postVisualStateCallback` 确认首帧合成再清除刷新态并平滑 `localHubCoordinator.dismiss(true)`；
     - 出错/超时原地更新 `LocalHub` Notice（`canReturn = false`）不跳页；切其他设备或点返回/取消安全中止旧代次（返回取消时停留在 `LocalHub` 不露出半加载页面）；
  3. 调整 `ColdSplashOverlay.java`：`MAX_CURTAIN_MS = 10_500L`、`CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS = 2500L`；
  4. 补充 Android JUnit 单测（测试 `LocalHubPage` 刷新脚本构造、后台刷新状态机代次取消/就绪/失败流转、`ColdSplashOverlay` 常量契约等）；
  5. 检查命令：
     - 若 `mobile/node_modules` 未安装，先执行 `cd mobile && corepack pnpm install --frozen-lockfile`；
     - `cd mobile && corepack pnpm run typecheck:hub && corepack pnpm run build:hub`；
     - `git diff --check`（注意：本机 macOS 无 JDK/Android SDK，`make android-test` 无法在本机执行，请仔细人工静态核对 Java 语法、导入、访问修饰符与类型，并在交付中如实标注未运行项）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（分支 `docs/tauri-go-backend`，基线 `ea139b29`）
- 实际变更与偏差：
  - **LocalHub 前端（`mobile/hub/` + `mobile/www/index.html`）**：
    - `mobile/hub/src/i18n.ts`：中英对称新增 `refreshing`（`"正在刷新…"` / `"Refreshing…"`），两端各 113 个键 100% 对称。
    - `mobile/hub/src/types.ts`、`state.ts`、`main.ts`：新增 `refreshingDeviceId` / `refreshingEndpointId` 状态字段与 `window.setDeviceRefreshing(deviceId, endpointId)` 钩子；在 `applyHubPayload`、`showDeviceActionResult`、`setDeviceActionPending` 时清理刷新态。
    - `mobile/hub/src/actions.ts`：活跃且非错误态（`active && !state.notice && state.canReturn`）点击「刷新」时立即置刷新态、清 `switchError` 并防重入，立即渲染后发送 `/refresh`；非活跃或错误态沿用原 `checking` 探测逻辑；`connectEndpointAction` 切换其他设备时同步清除刷新态。
    - `mobile/hub/src/renderDevices.ts`、`mobile/hub/styles/devices.css`：卡片刷新态展示 `.device-spinner` + `.device-live-status-label`（`role="status"`、`aria-busy="true"`），仅禁用当前卡片自身点击、菜单按钮与刷新菜单项（保持 `.device-card.is-refreshing .device-select:disabled` 可读性），允许点击其他设备切换取消。
    - 通过 `corepack pnpm run build:hub` 重新构建 `mobile/www/index.html`（131572 bytes；CSS 22036 bytes，JS 89747 bytes），与 `mobile/hub/` 源码完全一致（`assets/` 由 Gradle `syncLocalHubAssets` 构建时同步，未入库）。
  - **Android 原生后台刷新与幕布治理（`mobile/android/app/src/main/java/cn/preflite/conflua/`）**：
    - 新增纯 Java 可测状态机 `BackgroundReloadTracker.java`（零 Android 依赖）：维护单调递增 `generation`、`pageStarted` / `pageFinished`（防旧页面残留 `notifyAppReady()` 误触发）、`PAGE_FINISHED_FALLBACK_MS = 3_000L` 宽容兜底与 `VISUAL_COMMIT_FALLBACK_MS = 350L` 首帧合成兜底；`completeVisualCommit` 与 `cancel` 均递增 `generation` 并清理定时器防并发/过期回调串扰。
    - `LocalHubPage.java`：新增 `showDeviceRefreshing(String, String)` 与静态可测脚本构造器 `buildSetDeviceRefreshingScript(String, String)`。
    - `LocalHubCoordinator.java`：`Host` 新增 `cancelBackgroundReload()` 与 `isBackgroundReloadActive()`；`case "/refresh"` 在活跃设备后台刷新进行中直接忽略防重入/误探测；`/connect-device`、`/connect-endpoint`、`/retry`、`/add-device` 与 `dismiss()` 先中止旧后台刷新；`/close` 与 `handleBack` 命中后台刷新进行中时安全中止并留在 `LocalHub`（若 `!host.isSessionLoaded()` 则更新 `canReturn = false` 避免二次返回露出半加载 WebView）；`showWithError` 支持原地刷新失败/超时原地更新 Notice（`canReturn = false`）。
    - `MainActivity.java`：沿用既有 `__confluaAndroidShell.notifyAppReady()` 契约（`AndroidShellBridge.java` 未改动）；`reloadActiveDevicePage()` 不关闭 `LocalHub`、不弹 `ColdSplashOverlay`，保持 `ServerWebView` 为 `View.VISIBLE` 在不透明 `LocalHub` 之下执行 `clearCache(true)` + 全量 `reload()`（空白/空 URL 回落 `loadUrl`）；`onMainPageStarted` / `onMainPageFinished` / `handleLoadTimeout` 在后台刷新期正常生效（`onPageFinished` 仅设 `3000ms` 兜底且不触碰 `coldSplash`）；收到 `notifyAppReady()` 后经 `postVisualStateCallback`（带 `350ms` 兜底）确认首帧合成再清除刷新态并平滑 `localHubCoordinator.dismiss(true)`；`onDestroy()` 清理 `backgroundReload`。
    - `ColdSplashOverlay.java`：将 `MAX_CURTAIN_MS` 调整为 `10_500L`（覆盖 `LoadTimeoutGuard.DEFAULT_TIMEOUT_MS = 10_000L`），`CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS` 调整为 `2_500L`；并将静态颜色字段从 `Color.parseColor("#...")` 改为等值 `0xFF...` 编译期常量（移除未使用 `android.graphics.Color` 导入），避免 JVM 单测类加载触发 Android stub 异常。
  - **Android JUnit 单测（`mobile/android/app/src/test/java/cn/preflite/conflua/`）**：
    - `LocalHubPageTest.java`：新增 `buildsSetDeviceRefreshingScriptSafely` 覆盖正常参数、引号/反斜杠转义与 `null`；
    - 新增 `BackgroundReloadTrackerTest.java`：覆盖旧页残留 `notifyAppReady()` 忽略、`onPageStarted` 后提前就绪、正常首帧完成并取消定时器、`3000ms` + `350ms` 双兜底、取消/新代次覆盖防串扰、重定向取消旧兜底、空白 ID 归一化与构造参数校验；
    - 新增 `ColdSplashOverlayTest.java`：覆盖 `MAX_CURTAIN_MS == 10_500L`（`>= LoadTimeoutGuard.DEFAULT_TIMEOUT_MS`）、`CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS == 2_500L` 与无 Android stub 下的 `surfaceColor` 行为。
  - **范围与偏差**：严格仅修改 `mobile/` 下文件与本任务文档，未改动 `web/`、`src/`、`desktop/`；除上述 `ColdSplashOverlay` 静态颜色常量纯化（支撑 JVM 单测）及 `cancelBackgroundReloadAndStay()` 在 `!isSessionLoaded()` 时置 `canReturn = false`（防止二次返回露出半加载页）外，无方案偏差。
- 检查结果：
  - `cd mobile && (test -d node_modules || corepack pnpm install --frozen-lockfile) && corepack pnpm run typecheck:hub && corepack pnpm run build:hub`：**通过**（exit 0；`pnpm install --frozen-lockfile` 首次完成 103 包安装，`tsc -p hub/tsconfig.json --noEmit` 零错误，`build-hub.mjs` 生成 `mobile/www/index.html` 131572 bytes）。
  - `git diff --check -- mobile/`：**通过**（exit 0）。
  - 3 个新增 Java 文件空白/LF/末尾换行校验：**通过**（exit 0）。
  - `mobile/hub/src/i18n.ts` 中英文键名对称校验：**通过**（`zhCount: 113, enCount: 113, missEn: [], missZh: []`）。
  - Java 静态审查（逐行核对 diff、导入、泛型、可见性、空安全、线程模型与单测）：**通过**（`MainActivity.java` 已补充 `import android.view.View;`；`ColdSplashOverlay.java` 已移除无用 `import android.graphics.Color;`；`BackgroundReloadTracker.java` 仅依赖 `java.util.function.LongConsumer`（API 24+，高于 `minSdkVersion 26`）；`WebView.postVisualStateCallback` 为 API 23+ 无需额外 guard）。
  - **未运行项（环境限制）**：`make android-test` / Gradle 编译与真机 APK 验收未运行——当前 macOS 环境无 JDK / Android SDK（`java -version` 返回 `Unable to locate a Java Runtime`）。
- 风险与阻塞：
  - 需在具备 JDK + Android SDK 的环境补跑 `make android-test`（验证新增 `BackgroundReloadTrackerTest`、`ColdSplashOverlayTest` 与更新后的 `LocalHubPageTest` 编译及通过）与真机手势/弱网/超时/切设备/取消回归验证；
  - 需与 `T02`（`web/`）联调确认 `App.vue` + `RoomPage.vue` 在首屏骨架挂载后触发既有 `notifyAppReady()` 契约时的实际平滑淡出时机。
