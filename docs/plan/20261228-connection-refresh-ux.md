# Plan / 计划：connection-refresh-ux

最后修改时间: 2026-12-28 09:47:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261228-connection-refresh-ux.md](../intent/20261228-connection-refresh-ux.md)（`Accepted`，验收 `A01`–`A07`）。
- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（分支 `docs/tauri-go-backend`，基线 `ea139b29`）。
- 授权来源：频道 `0SNQB4HYG0EAV` `seq:5`（用户批准 Intent 并授权按需拉起 `agy + gemini-helium` 实现、`agy + gemini-4-neon` 验收，由 `产品` 主责统筹）。

## Technical decisions / 技术设计与决策

### C01（跨端共享桥接与就绪契约 — `T01` 与 `T02` 共用）
- 沿用既有 `window.__confluaAndroidShell.notifyAppReady()` 桥接签名，零破坏性变更、向下兼容。
- **就绪语义（`T02` 保证，`T01` 消费）**：
  - Web 端仅在 `router.isReady()` 解析完成（包含 `ensureRemoteModeDetected` / `verifyRemoteAccess` 远程鉴权）**且**目标界面已完成可见首帧渲染后触发 `notifyAndroidAppReady()`：
    - 当路由为工作区路由（`room` / `room-entry` / `channel`）且 `canRunWorkspaceSession` 为真（或 `peerSwitcher.restoring` 仍在恢复）时：等待 `RoomPage` 完成挂载（其 `!snapshot && dataSync.loading.value` 首屏态已立即可见渲染 `<RoomLoadingSkeleton :visible="true" />`，或真实房间/空态/错误态已渲染），再经 `nextTick()` + 双 `requestAnimationFrame` 后调用 `notifyAndroidAppReady()`；
    - 当路由为非工作区路由（如 `remote-pair`、`connections`、`client-settings`、`preferences`）或 `peerBlocked` 时：经 `nextTick()` + 双 `requestAnimationFrame` 后调用；
    - 兜底超时（`3000ms`）：防止异常中间态死锁，确保每个页面生命周期幂等触发一次。

### C02（Android `LocalHub` 原地刷新与 `ColdSplashOverlay` 治理 — `T01`）
1. **LocalHub 前端刷新态（`mobile/hub/` + `mobile/www/index.html`）**：
   - `mobile/hub/src/i18n.ts`：中英对称新增 `refreshing: "正在刷新…"` / `refreshing: "Refreshing…"`。
   - `mobile/hub/src/types.ts` & `mobile/hub/src/state.ts`：新增 `refreshingDeviceId: string | null`、`refreshingEndpointId: string | null`，新增 `window.setDeviceRefreshing(deviceId, endpointId)` 钩子；在 `showHub`、`showDeviceActionResult`、`setDeviceActionPending` 时清理刷新态。
   - `mobile/hub/src/actions.ts`：
     - `refreshEndpointAction` 对当前活跃设备（`active && !state.notice && state.canReturn`）：立即置 `state.refreshingDeviceId = device.id`、`state.refreshingEndpointId = endpoint.id`、清 `state.switchError`，渲染后发送 `/refresh`（零延迟 UI 反馈）；
     - 对非活跃设备或错误态：沿用原 `endpointStatuses[endpoint.id] = "checking"` 逻辑。
   - `mobile/hub/src/renderDevices.ts` & `mobile/hub/styles/devices.css`：
     - 当卡片处于 `refreshing` 时，展示转圈（复用 `.device-spinner`）+ `t("refreshing")` 文本（如 `.device-status.is-refreshing`）；禁用当前卡片的重复刷新与菜单（或自身点击），**允许用户点击其他设备切换以中断后台刷新**。
   - 运行 `mobile/scripts/build-hub.mjs` 重新生成 `mobile/www/index.html` 并验证 `typecheck:hub`。
2. **Android 原生后台刷新状态机（`mobile/android/app/src/main/java/cn/preflite/conflua/`）**：
   - 建议抽离纯 Java 可测状态机/辅助类（如 `BackgroundReloadTracker` 或在 `LocalHubCoordinator` / `MainActivity` 拆分纯逻辑方法），支持完整 JUnit 单测：
     - `backgroundReloadActive`、`backgroundReloadGeneration`（单调递增防过期回调串扰）、`backgroundReloadDeviceId`、`backgroundReloadEndpointId`、`fallbackRunnable`。
   - `LocalHubPage.java`：新增 `showDeviceRefreshing(String deviceId, String endpointId)`（及静态可测脚本构造器 `buildSetDeviceRefreshingScript(...)`）。
   - `LocalHubCoordinator.java`：
     - `case "/refresh"` 命中当前活跃设备且 `failedUrl == null && isSessionLoaded() && isNetworkReady() && localHub.currentNotice() == null` 时，调用 `host.reloadActiveDevicePage()`（不再关闭 `LocalHub`）；
     - 在用户触发 `/connect-device`、`/connect-endpoint`、`/retry`、`/add-device` 时，先调用 `host.cancelBackgroundReload()` 清理旧代次与刷新态再执行切换；
     - 在 `/close` 或 `handleBack` 命中背景刷新进行中时，调用 `host.cancelBackgroundReload()` 中止后台加载并清除卡片刷新态，安全停留在 `LocalHub`（因为原页面可能已开始卸载，不露出半加载 WebView）；
     - `showWithError(...)` 在 `isVisible()` 且当前无 `failedUrl`（即原地刷新失败/超时）时，更新 `failedUrl`、清除刷新态并在当前 `LocalHub` 原地展示 Notice（`canReturn = false`），不跳过更新。
   - `MainActivity.java`：
     - `reloadActiveDevicePage()` 改为原地后台刷新：
       1. 递增 `backgroundReloadGeneration`，标记 `backgroundReloadActive = true`，通知 `localHubCoordinator.setDeviceRefreshing(deviceId, endpointId)`；
       2. **保持 `ServerWebView` 为 `View.VISIBLE`**（被不透明 `LocalHub` 全屏覆盖，防止 Chromium 因 `INVISIBLE` 节流绘制与 JS 挂载）；
       3. `lastRootBackAt = -1; pageLoadFailed = false; sessionLoaded = false;`；
       4. `webView.clearCache(true)` 后按 `target` 启动 `loadTimeout.start(target)` 并执行 `webView.reload()`（或 `loadUrl(target)`）；
     - `onMainPageStarted` / `onMainPageFinished` / `handleLoadTimeout` 在 `backgroundReloadActive` 为真时无视 `isLocalHubVisible()` 正常工作：
       - `onMainPageFinished`（GATE 导航且未失败）设 `sessionLoaded = true`，并仅安排宽容兜底定时器（`3000ms`）以应对极端非 SPA 异常页；
       - `ShellBridgeHost.notifyAppReady()` 命中 `backgroundReloadActive` 时：校验代次、清除后台刷新态与兜底定时器，通过 `webView.postVisualStateCallback(...)`（带短兜底）确认首帧视觉提交后，清除 LocalHub 刷新态并平滑调用 `localHubCoordinator.dismiss(true)`！
   - `ColdSplashOverlay.java`（切设备 / 重连 / 冷启动共用）：
     - `MAX_CURTAIN_MS` 从 `4500L` 调整为 `10_500L`（对齐 `LoadTimeoutGuard.DEFAULT_TIMEOUT_MS = 10_000L`）；
     - `CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS` 从 `260L` 调整为 `2500L`，防止路由守卫未完成即强撤幕布。

### C03（Web 首屏框架就绪、零延迟骨架与文档首屏占位 — `T02`）
1. **零延迟首屏骨架（`web/src/domains/room/RoomPage.vue`）**：
   - 将 `<RoomLoadingSkeleton v-if="!snapshot && dataSync.loading.value" :visible="skeletonVisible" />` 改为 `:visible="true"`，使无 `snapshot` 首次进入/刷新/切设备时骨架框架屏立即可见（零 150ms `visibility: hidden` 空白）；
   - `MessageTimeline` 在已有 `snapshot` 切频道/局部查询时仍继续使用 `:skeleton-visible="skeletonVisible"` 保留防闪延迟。
2. **工作区首屏就绪协调器（新增 `web/src/services/appFrameReadiness.ts` + `web/src/App.vue` + `web/src/domains/room/RoomPage.vue`）**：
   - 提供轻量的 `markWorkspaceFrameMounted()` 与 `waitForInitialAppFrameReady(...)`（支持单测重置）：
     - `RoomPage.vue` 在 `onMounted`（以及 `onActivated`）后调用 `markWorkspaceFrameMounted()`；
     - `App.vue` 在 `router.isReady()` 后调用协调器：若为工作区路由且非 `peerBlocked`（含 `canRunWorkspaceSession` 或 `peerSwitcher.restoring`），等待 `RoomPage` 挂载（或路由切离/被阻止，3000ms 安全超时），再经 `nextTick()` + 双 `requestAnimationFrame`（无 RAF 环境安全降级）触发 `notifyAndroidAppReady()`。
3. **文档级主题自适应首屏占位（`web/index.html`）**：
   - 在 `<div id="app">` 内放置极轻量纯 CSS 首屏壳占位（顶栏条 + 淡灰脉冲块，复用 `html` / `html.dark` 主题变量，遵循 `prefers-reduced-motion`），Vue `mount("#app")` 自动替换，彻底消除 H5/PC 硬重载期间的纯白/纯黑死白屏。
   - 在 `claimMobileWebColdSplash()`（`web/src/domains/remote/remoteNavigation.ts`）中支持一次性 `skip-splash` sessionStorage 标记：显式触发 H5 刷新硬重载回到主界面时跳过冷启动品牌遮罩，直落主界面框架屏。

### C04（H5 & PC 连接管理原地刷新与静态资源指纹探测 — `T02`）
1. **静态资源指纹探测工具（新增 `web/src/domains/remote/assetVersionProbe.ts`）**：
   - `extractEntryAssetFingerprint(html: string): string | null`：提取 HTML 中的 `<script type="module" src="...">` 与 `<link rel="stylesheet" href="...">` 规范化后排序拼接指纹；
   - `currentDocumentAssetFingerprint(doc?: Document): string | null`：读取当前文档同类入口脚本与样式表指纹；
   - `checkEntryAssetsChanged(entryUrl?: string, options?): Promise<boolean>`：`fetch(entryUrl, { cache: "no-store", credentials: "same-origin", headers: { Accept: "text/html" } })`（默认 4000ms 超时），仅当本地与远端指纹均非空且不同时返回 `true`；任何异常、非 2xx 或单测无 DOM 环境均安全降级返回 `false`；
   - `triggerServiceWorkerUpdate()`：非阻塞调用 `navigator.serviceWorker?.getRegistration?.()?.then(r => r?.update?.())`。
2. **中英文 i18n（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：
   - 新增 `peers.refreshing`: `"正在刷新…"` / `"Refreshing…"`。
3. **统一刷新态 UI（`SettingsDeviceGroupCard.vue`、`RemoteHostsSettingsCard.vue`、`unifiedDeviceTypes.ts`）**：
   - `SettingsDeviceGroupCard.vue` 新增 prop `activeRefreshingId?: string | null`：
     - 当卡片匹配 `activeRefreshingId` 时，在操作区展示 `<span class="device-live-status is-refreshing" role="status" aria-busy="true"><AppSpinner class="device-status-spinner" /><span class="device-live-status-label">{{ t("peers.refreshing") }}</span></span>`；
     - `group.kind === "local"` 在 `group.device.canRefresh` 为真时也渲染刷新状态指示与 `··· → 刷新` 菜单项（当 `canRefresh` 为假时保持现有一行简洁样式不变）；
     - 任一设备正在刷新或切换时（`busy`），禁用行切换与菜单防重入。
   - `App.vue` 通过轻量的 `provideWorkspaceReturnTarget`（`web/src/domains/remote/workspaceReturn.ts`）暴露当前作用域已记录的 `resolveWorkspaceReturnTarget()`，供 `RemoteHostsSettingsCard.vue` 在刷新就绪切回主界面时优先还原原房间/频道路由。
4. **H5 活跃设备刷新（`web/src/domains/settings/useWebClientDevices.ts`）**：
   - 新增 `refreshingDeviceId = ref<string | null>(null)` 与 `refreshActiveDevice(device, returnTarget?)`：
     - 置 `refreshingDeviceId = device.id`；
     - 并行执行连通与授权校验（Gate: `probeGateTarget`；LAN: `verifyRemoteAccess`）+ `checkEntryAssetsChanged("/")` + `triggerServiceWorkerUpdate()`；
     - 离线 / `not_found` / `error`：置 `liveStatus = "offline"`、弹出 `buildUnreachableToastMessage` Toast，留在 `/connections`；
     - `unpaired` / `revoked`：同步授权态并路由前往 `remote-pair`；
     - `authorized`：置 `liveStatus = "online"`，确定目标主界面路由（优先同作用域 `returnTarget`，否则 `buildAuthorizedTarget` / `{ name: "room" }`）：
       - 若 `assetsChanged === true`：写入跳过移动冷启动屏标记，并通过 `window.location.assign(router.resolve(target).href)` 重载加载新版静态资源（由 `index.html` 主题首屏占位托底直达主界面框架屏）；
       - 若 `assetsChanged === false`：调用 `resetInstanceStores()` 清空全部前端内存状态后 `await router.push(target)`，零白屏切回主界面与零延迟 `RoomLoadingSkeleton` 框架屏并全量重拉数据。
5. **PC 端活跃设备刷新（`web/src/domains/settings/useLocalPeerDevices.ts`）**：
   - 新增 `refreshingDeviceId = ref<string | null>(null)`；
   - `local-self`：`canRefresh: isCurrent`（仅独立 `/connections` 显示且当前为本机时为真）；
   - `refreshDevice(device, returnTarget?)`：
     - 若 `!device.isCurrent`（非活跃远端 Peer）：保持原 `probeSinglePeer` + `notifyPeersChanged()` 逻辑不变；
     - 若 `device.source === "local-peer" && device.isCurrent`（当前活跃远端 Peer）：置 `refreshingDeviceId = device.id`，清 `actionError`，调用 `checkPeerAccess(peer.targetId, signal)`：
       - `offline` 或异常（含 `peer_device_changed`）：标为 `offline`、更新 `actionError` 与 Toast，留在连接管理页；
       - `unpaired` / `revoked`：标为 `online` 并 `peerSwitcher.openPairing(target, false, { navigateOnSuccess: true })`；
       - `authorized`：同步 `targets` / `syncActiveDesktopPeer(target)` / `liveStatus = "online"` / `notifyPeersChanged()`，调用 `resetInstanceStores()` 清空该 Peer 前端状态缓存，平滑 `router.push(targetRoute)` 切回主界面（立即可见三栏主界面与零延迟 `RoomLoadingSkeleton` 并全量重拉数据）；
     - 若 `device.source === "local-self" && device.isCurrent`（独立页当前本机）：置 `refreshingDeviceId = "__local__"`，调用 `checkEntryAssetsChanged("/")` + `triggerServiceWorkerUpdate()`，资源变化则 `window.location.assign(router.resolve(target).href)`，未变化则 `resetInstanceStores()` + `router.push(target)`。

### C05（回退策略）
- 本轮零后端与零 Rust 改动；`mobile/` 与 `web/` 各自独立、无 DB 迁移，可按模块或提交完整回退。

## Implementation steps / 实施步骤

1. 并行执行 `T01`（`mobile/` Android 原生与 LocalHub）与 `T02`（`web/` 首屏框架就绪、文档占位与 PC/H5 原地刷新），两路可写文件零重叠。
2. `T01` 与 `T02` 交付后，主责（`产品`）先审查真实 `git diff` 并确认跨端契约与零冲突，随后派发 `T03`（`验收审查`）独立审查真实 diff、执行全量质量门禁并产出验收报告 `docs/verification/20261228-connection-refresh-ux.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `/Users/hui/Documents/SourceCodes/conflua`（基线 `ea139b29`），授权消息 `0SNQB4HYG0EAV` `seq:5`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2` | [T01-android-localhub-in-place-refresh.md](../task/20261228-connection-refresh-ux/T01-android-localhub-in-place-refresh.md) | 无 | Android LocalHub 原地刷新态、`MainActivity`/`LocalHubCoordinator`/`LocalHubPage`/`ColdSplashOverlay` 改造、`mobile/www/index.html` 重建与 Android 单测（`A01`、`A02`、`A06`） |
| T02 | `T3` | [T02-web-refresh-and-ready-skeleton.md](../task/20261228-connection-refresh-ux/T02-web-refresh-and-ready-skeleton.md) | 无 | `RoomPage`/`App.vue` 零延迟首屏框架屏与就绪上报、`web/index.html` 主题占位、静态资源指纹探测、H5/PC 连接管理原地刷新与 `web/tests/` 单测（`A03`、`A04`、`A05`、`A06`） |
| T03 | `T4` | [T03-verification-and-review.md](../task/20261228-connection-refresh-ux/T03-verification-and-review.md) | `T01`、`T02` | 真实 diff 独立审查、三端质量门禁实跑（如实注明无 JDK/Android SDK 环境限制）、验收报告 `docs/verification/20261228-connection-refresh-ux.md`（`A01`–`A07`） |

- 集成顺序与责任：`T01`（仅改 `mobile/` + `T01` 文档）与 `T02`（仅改 `web/` + `T02` 文档）完全并行无文件重叠；合流后由主责复核跨端桥接一致性，再由 `T03` 完成独立验收闭环。

## Checks and review / 检查与审查记录

- **独立验收报告**：[20261228-connection-refresh-ux.md](../verification/20261228-connection-refresh-ux.md)（状态：`Accepted`）。
- **合流与审查闭环**：
  - 主责初审补齐 `LocalHubCoordinator.java`（`openConnections`/`openConnectionsWithNotice`/`showStartupProbeFailure` 取消后台刷新 + `/close` 与 `handleBack` 的 `isSessionLoaded()` 守卫）与 `useWebClientDevices.ts`（无 `serverDeviceId` 的 LAN 探测恢复）；
  - 独立审查发现阻塞缺陷 **B1**（同设备 `resetInstanceStores()` 后 `navigationActivity` 订阅未自动重连）及加固项 **S1**/**S2**，已由主责修复、补全 2 条回归单测并通过二次独立复验。
- **质量门禁**：
  - `web/`：`typecheck`、`lint`、`format`、`build` 全通过；`test` 194/195 文件（1275/1276 用例）通过，本次全部新增/修改单测 100% 通过（唯一失败为基线 `ea139b29` 既有无关断言 `mobileWorkspaceViewer.test.ts:350`）；
  - `mobile/`：`typecheck:hub`、`build:hub` 通过且 `mobile/www/index.html` 无二次漂移，i18n 113/113 键对称；
  - `git diff --check`（范围路径）通过；
  - 本机 macOS 无 JDK/Android SDK，`make android-test` 与真机 APK 验收未运行，已如实写入验收报告待具备 Android 工具链环境补跑。
