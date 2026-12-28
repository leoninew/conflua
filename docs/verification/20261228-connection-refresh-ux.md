# Verification / 验证：connection-refresh-ux

最后修改时间: 2026-12-28 09:46:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`/Users/hui/Documents/SourceCodes/conflua`（分支 `docs/tauri-go-backend`，基线 `ea139b29`）。未触碰工作区既有无关未追踪文档（`docs/design/20261228-pure-rust-*.md`、`docs/intent/20261228-rust-*.md`），未执行 `git commit` / `git push`。
- **范围核对**：实际改动严格限定在 `mobile/`、`web/` 及本次 Flow 工程文档（`docs/intent/`、`docs/plan/`、`docs/task/`、`docs/verification/`），**零后端（`src/`、`migrations/`、`gate/`）与零 Rust 桌面壳（`desktop/`）改动**，与 [意图](../intent/20261228-connection-refresh-ux.md) 及 [总计划](../plan/20261228-connection-refresh-ux.md)（`C01`–`C05`）完全对齐。
- **子任务交付审查与集成闭环**：
  - **T01（`mobile/`，Android 原生 + LocalHub）**：
    - 变更文件（13 修改 + 3 新增）：`mobile/hub/src/{actions,i18n,main,renderDevices,state,types}.ts`、`mobile/hub/styles/devices.css`、`mobile/www/index.html`、`ColdSplashOverlay.java`、`LocalHubCoordinator.java`、`LocalHubPage.java`、`MainActivity.java`、`BackgroundReloadTracker.java`（新增）、`LocalHubPageTest.java`、`BackgroundReloadTrackerTest.java`（新增）、`ColdSplashOverlayTest.java`（新增）。
    - 跨端与主责合流加固核验：沿用 `window.__confluaAndroidShell.notifyAppReady()` 契约；主责初审补齐 `LocalHubCoordinator` 在 `openConnections` / `openConnectionsWithNotice` / `showStartupProbeFailure` 中中止后台刷新及 `/close`、`handleBack` 的 `host.isSessionLoaded()` 守卫；本轮独立审查后进一步采纳 **S1**（`MainActivity.dismissLocalHubAfterBackgroundReload` 在 `!pageLoadFailed && failedUrl == null` 时同步置 `sessionLoaded = true`）与 **S2**（`LocalHubCoordinator.revealWhenPainted` 在 `coldSplash.isActive()` 与入场动画 `withEndAction` 补充 `!host.isBackgroundReloadActive()` 守卫）。
  - **T02（`web/`，三端首屏框架就绪、文档占位与 H5/PC 原地刷新）**：
    - 变更文件（19 修改 + 4 新增）：`web/index.html`、`web/src/App.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/services/appFrameReadiness.ts`（新增）、`web/src/domains/remote/{assetVersionProbe.ts(新增),remoteNavigation.ts,workspaceReturn.ts}`、`web/src/domains/settings/{RemoteHostsSettingsCard.vue,SettingsDeviceGroupCard.vue,useLocalPeerDevices.ts,useWebClientDevices.ts}`、`web/src/i18n/{zh-CN,en}.ts`、`web/src/services/cacheKeys.ts`、`web/src/stores/navigationActivity.ts`，以及对应 8 份测试文件（新增 `appFrameReadiness.test.ts`、`assetVersionProbe.test.ts`，更新 `workspaceReturn.test.ts`、`SettingsDeviceGroupCard.test.ts`、`useLocalPeerDevices.test.ts`、`useWebClientDevices.test.ts`、`navigationActivity.test.ts`、`AppDocumentTitleAndOffline.test.ts`）。
    - **审查闭环记录（B1 已修复复验通过）**：初轮独立审查发现 1 处阻塞缺陷（**B1**）——H5/PC 同版本原地刷新在不切换活跃设备的情况下调用 `resetInstanceStores()`，触发 `useNavigationActivity().reset()` 递增内部 `activeGeneration` 并停止轮询，而 `App.vue` 原 `watch([mounted, canRunWorkspaceSession, activePeerId], ...)` 不会重跑，导致回到主界面后未读红点与消息头轮询/目录同步永久失效。现已将 `navigationActivity.ts` 的 `activeGeneration` 改为响应式 `ref(0)` 并导出只读 `generation`，在 `App.vue` 监听源补入 `() => activity.generation` 自动触发 `onCleanup` 并重订阅，且补充了 store 层与挂载 `App` 层两条回归单测并全部复验通过。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过（JVM/真机待环境补跑） | 逐行核对 `mobile/hub/src/{actions,renderDevices,state,main,types}.ts`、`devices.css` 及 `BackgroundReloadTracker.java`、`LocalHubPage.java`、`LocalHubCoordinator.java`、`MainActivity.java`：活跃设备点击「刷新」留在 `LocalHub` 并即时展示转圈 +「正在刷新…」/「Refreshing…」，禁用重复操作并允许切换其他设备取消；底层 `ServerWebView` 保持 `View.VISIBLE` 执行 `clearCache(true)` + 全量 `reload()`；仅在收到 `notifyAppReady()` 且 `postVisualStateCallback`（带 350ms 兜底）确认首帧后清除刷新态并平滑淡出 `LocalHub`；超时/网络/HTTP/SSL/鉴权拒绝均原地留页展示 Notice，取消/切换递增代次使旧回调失效。受限于本机无 JDK/Android SDK，`make android-test` 与真机实测尚未执行，已列入剩余风险。 |
| A02 | 通过（JVM/真机待环境补跑） | 核对 `ColdSplashOverlay.java`：`MAX_CURTAIN_MS = 10_500L`（覆盖 `LoadTimeoutGuard.DEFAULT_TIMEOUT_MS = 10_000L`），`CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS = 2_500L`；静态颜色字段纯化为等值 `0xFF...` 编译期常量并移除无用 `Color` 导入；新增 `ColdSplashOverlayTest.java` 覆盖上述常量与主题色契约。 |
| A03 | 通过 | 核对 `RoomPage.vue:2` 在 `!snapshot && dataSync.loading.value` 下固定 `:visible="true"` 消除 150ms 空白空窗，已有 `snapshot` 下 `MessageTimeline`（`RoomPage.vue:325`）仍保留 `:skeleton-visible="skeletonVisible"`；`RoomPage.vue:1818,1823` 在 `onMounted`/`onActivated` 调用 `markWorkspaceFrameMounted()`；`appFrameReadiness.ts` + `App.vue:672-698` 在 `router.isReady()` + 工作区挂载/路由切换 + `nextTick()` + 双 `rAF`（含 3000ms 安全兜底与幂等控制）后触发 `notifyAndroidAppReady()`；`web/index.html` 提供跟随 `html`/`html.dark` 且遵循 `prefers-reduced-motion` 的纯 CSS `.app-boot-shell` 首屏占位，`remoteNavigation.ts` + `cacheKeys.ts` 新增一次性 `skip-splash` 标记；`appFrameReadiness.test.ts`（5 用例）与 `workspaceReturn.test.ts` 通过。 |
| A04 | 通过 | 核对 `useWebClientDevices.ts`、`RemoteHostsSettingsCard.vue`、`SettingsDeviceGroupCard.vue`、`assetVersionProbe.ts`、`navigationActivity.ts`、`App.vue`：H5 `/connections` 活跃设备（Gate / LAN，含无 `serverDeviceId` 的 LAN 探测）原地展示「正在刷新…」与转圈并禁用重入；离线/异常留页标离线并弹 Toast；`unpaired`/`revoked` 导至 `remote-pair`；静态资源指纹同源 `no-store` 探测（异常安全降级 `false`）+ 非阻塞 SW 更新；跨版本写 `skip-splash` 后 `location.assign` 带占位重载直达目标页；同版本 `resetInstanceStores()` 清缓存切回原工作区路由，并经 B1 修复自动重订阅 `navigationActivity` 与重拉 `preferences`/`uiOrder`。`assetVersionProbe.test.ts`、`SettingsDeviceGroupCard.test.ts`、`useWebClientDevices.test.ts`、`navigationActivity.test.ts`、`AppDocumentTitleAndOffline.test.ts` 全部通过。 |
| A05 | 通过 | 核对 `useLocalPeerDevices.ts`、`RemoteHostsSettingsCard.vue`、`SettingsDeviceGroupCard.vue`、`App.vue`：PC 端当前活跃远端设备（`local-peer`）及独立页当前本机（`local-self`，`canRefresh: standalone && !activePeer`）点击刷新原地显示「正在刷新…」与转圈；离线或 `peer_device_changed` 原地标离线并展示错误与 Toast；未配对/撤销唤起配对弹窗；校验通过后 `resetInstanceStores()` 并平滑切回主界面零延迟骨架屏且恢复 `preferences`、`uiOrder` 与 `navigationActivity` 订阅（独立页本机检测到资源变更走带占位硬重载）；非活跃远端设备保持原地探测不跳转。`useLocalPeerDevices.test.ts`（5 用例）与 `SettingsDeviceGroupCard.test.ts`（5 用例）全部通过。 |
| A06 | 通过 | `mobile/hub/src/i18n.ts` 经脚本校验中英各 113 键 100% 对称（新增 `refreshing: "正在刷新…"` / `"Refreshing…"`）；`web/src/i18n/{zh-CN,en}.ts` 对称新增 `peers.refreshing` 且 `web/tests/i18n.test.ts` 通过；重跑 `cd mobile && corepack pnpm run build:hub` 前后 `mobile/www/index.html` SHA-256 均为 `c71f02014b0351053a56d1f9be839d378508617aae6deb1659e1df6841eae7b0`，与源码完全一致无漂移。 |
| A07 | 通过（如实标注环境限制） | 全部可在本机运行的 `web/`、`mobile/hub/` 与 `git diff --check` 门禁已独立复跑并记录实测结果；基线既有无关测试失败与本机缺少 JDK/Android SDK 导致的未运行项均已核实并如实留痕。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run build` | **通过**（exit 0；`vue-tsc --build` 零错误、`eslint .` 零警告零错误、`prettier --check .` 全通过、`vite build` 34.71s 成功完成） |
| `cd web && corepack pnpm run test` | **194/195 文件通过（1275/1276 用例通过）**；本次新增与修改的全部单测（含 `appFrameReadiness`、`assetVersionProbe`、`workspaceReturn`、`SettingsDeviceGroupCard`、`useLocalPeerDevices`、`useWebClientDevices`、`navigationActivity`、`AppDocumentTitleAndOffline`、`i18n`）100% 通过。唯一失败为基线 `ea139b29` 既有无关断言 `tests/domains/workspace/mobileWorkspaceViewer.test.ts:350`（`expected 18 to be 20`，核实 `git diff -- web/src/domains/workspace/ web/tests/domains/workspace/` 为空） |
| `cd mobile && corepack pnpm run typecheck:hub && corepack pnpm run build:hub` | **通过**（exit 0；`tsc -p hub/tsconfig.json --noEmit` 零错误；`mobile/www/index.html` 构建输出 131572 bytes，重跑前后 SHA-256 一致无二次漂移） |
| `mobile/hub/src/i18n.ts` 键名对称校验 | **通过**（`zh: 113, en: 113, missEn: [], missZh: []`） |
| `git diff --check -- web/ mobile/ docs/intent/20261228-connection-refresh-ux.md docs/plan/20261228-connection-refresh-ux.md docs/task/20261228-connection-refresh-ux/` | **通过**（exit 0，无空白或行尾格式问题） |
| `make android-test`（Android Gradle 编译与 JUnit 单测）与真机 APK 端到端验收 | **未运行（环境限制）**：本机 macOS 无 JDK / Android SDK（`java -version` 返回 `Unable to locate a Java Runtime`）。已对所有变更与新增 Android Java 文件完成逐行人工静态审查（包名、导入、API Level 兼容性 `minSdkVersion=26`、可见性、UI 线程模型、代次防串扰与 `ColdSplashOverlay` 常量纯化），未发现语法或逻辑缺陷 |

## Risks and conclusion / 风险与结论

- **验收结论**：**Accepted（通过）**。所有已知阻塞缺陷（B1）及加固建议（S1、S2）均已修复并完成二次独立复验，全部可运行质量门禁与跨端契约核对满足 `A01`–`A07`。
- **剩余风险与待补跑项**：
  1. **Android 工具链补跑（必须于发版前执行）**：本机缺少 JDK / Android SDK，需在具备 Android 构建环境的主机或 CI 上执行 `make android-test` 验证 `LocalHubPageTest`、`BackgroundReloadTrackerTest`、`ColdSplashOverlayTest` 编译与全量通过，并在真机上实测 Android `LocalHub` 活跃设备原地刷新（弱网、超时、离线、鉴权失效、切其他设备取消、返回取消、切设备过渡幕布）。
  2. **基线既有无关单测**：`web/tests/domains/workspace/mobileWorkspaceViewer.test.ts:350`（基线 `ea139b29` 中 `workspaceI18n.ts` 为 18 个 `workspace.mobile.*` 键而测试断言 20）与本变更无关，建议后续在 workspace 模块独立修复。
  3. **Git 提交授权**：按本轮约束未执行 `git commit` / `git push`，待用户或主责确认后按 `/commit` 规范处理。
