# Task / 子任务 T02：web-refresh-and-ready-skeleton

最后修改时间: 2026-12-28 09:35:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-connection-refresh-ux.md](../../intent/20261228-connection-refresh-ux.md)（`Accepted`）
  - 总计划：[20261228-connection-refresh-ux.md](../../plan/20261228-connection-refresh-ux.md)（`Accepted`，Rev 1，对应频道任务 `T3`）
- **交付目标与验收**：完成 Web 三端共享的零延迟首屏骨架与主界面框架屏就绪上报、`web/index.html` 主题自适应首屏占位、静态资源指纹探测，以及 H5/PC 连接管理页当前活跃设备原地刷新与就绪切回；满足 `A03`、`A04`、`A05`、`A06`。
- **可写范围与前置依赖**：
  - 仅可修改 `web/` 下文件与本任务文档，**禁止修改 `mobile/`、`src/`、`desktop/`**；
  - 无前置依赖，与 `T01` 并行。
  - 涉及文件参考：
    - `web/index.html`
    - `web/src/services/appFrameReadiness.ts`（新增）、`web/src/App.vue`、`web/src/domains/room/RoomPage.vue`
    - `web/src/domains/remote/assetVersionProbe.ts`（新增）、`web/src/domains/remote/remoteNavigation.ts`、`web/src/domains/remote/workspaceReturn.ts`
    - `web/src/domains/settings/RemoteHostsSettingsCard.vue`、`SettingsDeviceGroupCard.vue`、`useWebClientDevices.ts`、`useLocalPeerDevices.ts`、`unifiedDeviceTypes.ts`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/tests/**` 新增与更新单元测试
- **实施步骤与检查入口**：
  1. `RoomPage.vue`：将无 `snapshot` 首次加载时的 `<RoomLoadingSkeleton>` 改为 `:visible="true"`（立即可见，零 150ms 空白空窗），保留已有 `snapshot` 下 `MessageTimeline` 的 `:skeleton-visible="skeletonVisible"` 延迟防闪；在 `onMounted` / `onActivated` 通知 `markWorkspaceFrameMounted()`；
  2. `appFrameReadiness.ts` & `App.vue`：在 `router.isReady()` 后，工作区路由等待 `RoomPage` 挂载出可见框架屏（或路由切离/被阻，含 3000ms 安全兜底），经 `nextTick()` + 双 `requestAnimationFrame`（无 RAF 降级）后幂等触发 `notifyAndroidAppReady()`；同时通过 `workspaceReturn.ts` 提供当前作用域的 `resolveWorkspaceReturnTarget()` 供连接管理页切回使用；
  3. `web/index.html` & `remoteNavigation.ts`：在 `#app` 中放置极轻量跟随明暗主题的首屏占位（Vue 挂载后自动替换，遵循 `prefers-reduced-motion`）；为 `claimMobileWebColdSplash()` 增加一次性跳过标记（供 H5 显式刷新硬重载使用）；
  4. `assetVersionProbe.ts`：实现同源入口文档 `no-store` 静态资源指纹比对（提取 module script & stylesheet）与非阻塞 `triggerServiceWorkerUpdate()`，任意异常安全降级返回 `false`；
  5. `useWebClientDevices.ts`、`useLocalPeerDevices.ts`、`RemoteHostsSettingsCard.vue`、`SettingsDeviceGroupCard.vue`、`zh-CN.ts`、`en.ts`：
     - 新增对称文案 `peers.refreshing`（`"正在刷新…"` / `"Refreshing…"`）；
     - 卡片新增 `activeRefreshingId` 展示转圈 +「正在刷新…」文案并在刷新/切换期间禁用重复操作；独立页当前本机（`local-self` 且 `isCurrent`）亦支持 `canRefresh`；
     - H5 当前设备与 PC 当前远端 Peer / 独立页当前本机按总计划 `C04` 实现原地刷新（离线留页提示、未授权导配对、版本变更带占位硬重载直达主界面、同版本 `resetInstanceStores()` 零白屏切回主界面框架屏）；非活跃设备保持原地探测不变；
  6. 补充单元测试并运行全部前端门禁：
     - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build`
     - `git diff --check`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`（分支 `docs/tauri-go-backend`，基线 `ea139b29`）
- **实际变更与范围核验**（严格限定在 `web/` 与本任务文档，未触碰 `mobile/`、`src/`、`desktop/`）：
  - **零延迟首屏骨架与就绪上报（`C01`、`C03`）**：
    - `web/src/domains/room/RoomPage.vue`：`!snapshot && dataSync.loading.value` 首屏空壳态改用 `:visible="true"` 立即可见渲染 `RoomLoadingSkeleton`，已有 `snapshot` 下 `MessageTimeline` 的 `:skeleton-visible="skeletonVisible"` 保持不变；在 `onMounted`（`dataSync.initialize()` 之后）与 `onActivated` 调用 `markWorkspaceFrameMounted()`。
    - `web/src/services/appFrameReadiness.ts`（新增）：提供 `markWorkspaceFrameMounted()`、`isWorkspaceFrameMounted()`、`notifyAppFrameReadinessChanged()`、`scheduleInitialAppFrameReady()`（`router.isReady()` + `nextTick()` + 工作区挂载/条件变化等待 + 双 `requestAnimationFrame`，无 RAF 安全降级，3000ms 安全超时与幂等触发）。
    - `web/src/App.vue`：接入 `scheduleInitialAppFrameReady()` 延后幂等触发 `notifyAndroidAppReady()`；通过 `provideWorkspaceReturnTarget()` 暴露当前作用域原工作区路由；监听路由/阻塞态变化通知 `notifyAppFrameReadinessChanged()`；在从非工作区返回工作区且 `!uiOrder.loaded`（即 `resetInstanceStores()` 重置后）时重新触发 `preferences.load()` 与 `uiOrder.load()`。
  - **文档级主题占位与冷启动跳过标记（`C03`）**：
    - `web/index.html`：在 `#app` 内增加纯 CSS 轻量首屏框架占位（`app-boot-shell`），跟随 `html` / `html.dark` 主题并遵循 `prefers-reduced-motion`，Vue 挂载后自动替换。
    - `web/src/services/cacheKeys.ts` & `web/src/domains/remote/remoteNavigation.ts`：`MobileSessionResource` 增加 `"skip-splash"`；新增 `markSkipMobileWebColdSplash()` 并在 `claimMobileWebColdSplash()` 中一次性消费跳过标记（供 H5 显式刷新硬重载使用）。
  - **静态资源指纹探测（`C04`）**：
    - `web/src/domains/remote/assetVersionProbe.ts`（新增）：实现 `extractEntryAssetFingerprint()`、`currentDocumentAssetFingerprint()`、`checkEntryAssetsChanged()`（同源、`cache: "no-store"`、`credentials: "same-origin"`、`Accept: text/html`、4000ms 超时、非 2xx/非 HTML/跨域/异常一律降级返回 `false`）与非阻塞 `triggerServiceWorkerUpdate()`。
  - **H5 / PC 连接管理原地刷新与中英对称文案（`C04`、`A06`）**：
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：对称新增 `peers.refreshing`（`"正在刷新…"` / `"Refreshing…"`）。
    - `web/src/domains/remote/workspaceReturn.ts`：新增 `provideWorkspaceReturnTarget()` / `useWorkspaceReturnTarget()`。
    - `web/src/domains/settings/SettingsDeviceGroupCard.vue`：新增可选 prop `activeRefreshingId`，刷新中显示 `AppSpinner` + `t("peers.refreshing")`（`role="status"`、`aria-busy="true"`），并在 `busy` / 刷新 / 切换期间禁用行与菜单防重入；`local-self` 仅在 `canRefresh` 为真时展示刷新状态与 `··· → 刷新` 菜单。
    - `web/src/domains/settings/RemoteHostsSettingsCard.vue`：透传 `activeRefreshingId` 并纳入 `isSwitchingBusy` 防重入；刷新前先捕获 `resolveWorkspaceReturnTarget()`，分派至 `localPeers.refreshDevice` / `webClient.refreshActiveDevice` / `webClient.probeRow`。
    - `web/src/domains/settings/useWebClientDevices.ts`：新增 `refreshingDeviceId` 与 `refreshActiveDevice(device, returnTarget?)`，覆盖 H5 Gate/LAN 的离线留页提示、未授权导配对、版本变更带 `skip-splash` 硬重载及同版本 `resetInstanceStores()` 切回主界面。
    - `web/src/domains/settings/useLocalPeerDevices.ts`：新增 `refreshingDeviceId` 与 `useRouter()`；`local-self` 设 `canRefresh: options.standalone.value && !activePeer.value`；当前活跃 `local-peer` 原地校验并处理离线/`peer_device_changed` 留页错误、未授权拉起配对、已授权 `resetInstanceStores()` + 切回主界面；独立页当前 `local-self` 探测资源指纹后走带占位硬重载或 SPA 重置切回；非活跃设备保持原地探测不变。
  - **单元测试（新增 2 文件、更新 4 文件）**：
    - 新增：`web/tests/services/appFrameReadiness.test.ts`（5 用例）、`web/tests/domains/remote/assetVersionProbe.test.ts`（4 用例）
    - 更新：`web/tests/domains/remote/workspaceReturn.test.ts`、`web/tests/domains/settings/SettingsDeviceGroupCard.test.ts`、`web/tests/domains/settings/useWebClientDevices.test.ts`、`web/tests/domains/settings/useLocalPeerDevices.test.ts`
- **实际偏差与补充细节**：
  - `web/src/services/cacheKeys.ts` 的 `MobileSessionResource` 类型同步增加 `"skip-splash"` 以满足类型安全约束；
  - `web/src/App.vue` 在监听 `preferences.load()` / `uiOrder.load()` 时补齐「从非工作区返回工作区且 `!uiOrder.loaded`」重拉条件，避免从 `/connections`（非 `/preferences`）执行 `resetInstanceStores()` 切回主界面后偏好与排序未重新加载。
- **检查结果**：
  - `cd web && corepack pnpm run typecheck`：**通过**（0 error）
  - `cd web && corepack pnpm run lint`：**通过**（0 error / 0 warning）
  - `cd web && corepack pnpm run format`：**通过**（`All matched files use Prettier code style!`）
  - `cd web && corepack pnpm run test`：193/195 文件通过（1270/1273 用例）；首次运行暴露 2 处新增测试微任务断言遗漏（`appFrameReadiness.test.ts` 双 rAF 后补 `flushMicrotasks()`，已修复重跑通过）；**另 1 处失败为基线既有无关问题**：`tests/domains/workspace/mobileWorkspaceViewer.test.ts`（`expected 18 to be 20`，`ea139b29` 基线中 `workspaceI18n.ts` 本身即有 18 个 `workspace.mobile.*` 键，本任务未修改该文件）
  - 目标及关联单测复跑（8 文件 / 41 用例，含 `appFrameReadiness`、`assetVersionProbe`、`workspaceReturn`、`SettingsDeviceGroupCard`、`useWebClientDevices`、`useLocalPeerDevices`、`AppDocumentTitleAndOffline`、`i18n`）：**全部通过**
  - `cd web && corepack pnpm run build`：**通过**（`built in 31.65s`）
  - `git diff --check -- web/`：**通过**（无空白或格式错误）
- **风险与阻塞**：
  - 无任务内阻塞；
  - 基线 `ea139b29` 既有 `tests/domains/workspace/mobileWorkspaceViewer.test.ts` 键数断言（18 vs 20）与本任务无关，未擅自修改，交由验收/主责知悉；
  - 未执行 `git commit` / `git push`。
