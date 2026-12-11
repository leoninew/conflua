# Verification / 验证：mobile-local-connection-hub

最后修改时间: 2026-12-11 20:34:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：对照 `docs/intent/20261211-mobile-local-connection-hub.md`（`Accepted`）与 `docs/plan/20261211-mobile-local-connection-hub.md`（`rev1`，`Accepted`）核对全部实际变更，所有改动均在授权范围（`mobile/`、`web/`、`help/`、`docs/`）内，未触碰 `src/`、`tests/`、`gate/` 与未跟踪的 `screen/`，未执行 `git commit` 或 `git push`。
- **子任务真实 Diff 审查与集成修平**：
  - `T01`（`A01-T01-r1`，`agy` / `gemini-4-hydrogen-high`）：交付 `LocalHubPage.java`（替换 `GateOfflinePage.java`）、`MainActivity.java`、`DeviceConnectionController.java`、`ServerProfiles.java`、`GateWebViewClient.java`、双语 `strings.xml` 及 3 个 JUnit 测试套件更新。真实 Diff 审查通过；主责补齐 `retryHubDevice(url.getQueryParameter("id"))` 对接 `index.html` 传入的 `?id=` 参数，并通过 `findDeviceByIdOrInstance` 兼容 `deviceId` 与 `instanceId`。
  - `T02`（`A01-T02-r1`，`agy` / `gemini-4-hydrogen-high`）：交付重构后的 `mobile/www/index.html` 及同步副本 `mobile/android/app/src/main/assets/public/index.html`。真实 Diff 审查通过；主责补齐两点体验微调：（1）在已有 `notice` 时重试同设备失败改为就地更新 `notice` 并清空 `switchError`，避免顶部同时叠出两条错误横幅；（2）`__confluaPanelBack()` 在 `view === "settings" && !state.canReturn` 时同步退回 `connections`，与顶栏返回按钮一致；修改后已重新同步双文件并复验 SHA-256 与 JS 语法。
  - `T03`（`A01-T03-r1`，`agy` / `gemini-4-hydrogen-high`）：交付 `capacitorShell.ts`、`clientPreferences.ts`、`speechPlayback.ts`、`preferences.ts`、`remoteNavigation.ts`、`router/index.ts`、`RemoteInstanceButton.vue`、`AppMenu.vue`、`useWebClientDevices.ts`、`connectionsError.ts`、`ConnectionsPage.vue`、`PairingView.vue`、`App.vue`、双语 i18n 与 4 个 Vitest 测试文件。真实 Diff 审查通过，保留了既有 `App.vue` 连接管理去 Logo 改动并统一了 `/remote/pair` 顶栏与路由边界。
  - `T04`（主责集成验收）：同步更新 `mobile/README.md` 与 `help/content/guide/remote-access.md`，并在全部集成修平后独立复跑 Web 全量门禁、Android 单元测试、Debug APK 构建与 `git diff --check`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `MainActivity.load()` 在 `!profiles.hasDevices() \|\| profiles.activeDevice() == null` 时 0ms 直接调用 `showLocalHub("connections", false, null)`，不再向 `bootstrapOrigin/connections` 发起请求；`mobile/www/index.html` 标题恒为「连接管理 / Connections」、无重复「添加设备」按钮、无「网关」残留，零设备与断网状态可直接打开右上角「客户端设置」。 |
| A02 | 通过 | `DeviceConnectionController.connectDeviceForStartup` 与 `DeviceConnectionControllerTest`（7/7）验证了开屏期并行探测、多通道选路优先级、Android 37 本地网络权限回退及全通道失败回调 `onStartupProbeFailed` 落回本地 Hub 紧凑错误条；跨源切换通过 `EXTRA_SKIP_STARTUP_PROBE` 避免二次探活。 |
| A03 | 通过 | `ShellActions` 新增 `openConnections`、`openConnectionsWithNotice`、`openClientSettings` 且 `apiVersion: 5`；`RemoteInstanceButton.vue` 与 `AppMenu.vue` 在 Android V5 下直调本地 Hub；`LocalHubPage` 叠起时保持底层 WebView 存活，`/close` 与系统返回键直接收起回聊天室；`/save-preferences` 持久化后实时刷新系统栏并向 WebView 派发 `conflua-client-preferences-changed`，`preferences.test.ts`（27/27）与 `capacitorShell.test.ts`（11/11）验证通过；本地设置视图完整对接 `AppUpdateManager` 全状态与动作路由。 |
| A04 | 通过 | `verifyRemoteAccess` 细化区分 `authorized` / `unpaired` / `revoked` / `offline` / `not_found` / `error`；`router/index.ts` 与 `remoteGuard.test.ts`（19/19）验证仅 `unpaired`/`revoked` 进入 `/remote/pair`，`offline`/`not_found`/`error` 在 Android 下调 `openAndroidConnectionsWithNotice`，在 H5 下重定向 `/connections?error=...&failedInstance=...` 展示错误条与重试（`connectionsError.test.ts` 2/2）。 |
| A05 | 通过 | `App.vue` 将 `remote-pair` 纳入无 Logo 的简洁二级页顶栏（标题「配对此设备」，右侧提供连接管理与设置入口）；`PairingView.vue` 在 `offline` / `not_found` 状态同时展示「重试连接」与「返回连接管理」动作，消除死胡同。 |
| A06 | 通过 | `values/strings.xml`、`values-en/strings.xml`、`mobile/www/index.html` 全部清除「网关 / gateway」展示残留，标题与列表文案统一对齐 Web；`mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` SHA-256 均为 `85EF085F535E67578AB7629DCFA1E0709B667A9E0E81D08C72F805F711FAC07A`，Node `vm.Script` 语法校验通过。 |
| A07 | 通过 | Web 全量 `typecheck` / `lint` / `format` / `vitest`（106 文件 778 用例）、Android `testDebugUnitTest --rerun-tasks assembleDebug`（10 测试套 55 用例 + Debug APK `5,420,553` bytes）与 `git diff --check` 全部零错误通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `pnpm --dir web typecheck` | 通过（`vue-tsc --build`，0 errors） |
| `pnpm --dir web lint` | 通过（`eslint .`，0 errors / 0 warnings） |
| `pnpm --dir web format` | 通过（`prettier --check .`，全部匹配文件符合规范） |
| `pnpm --dir web test` | 通过（`vitest run`，106 test files / 778 tests passed） |
| `.\gradlew.bat testDebugUnitTest --rerun-tasks assembleDebug`（加载 `D:\ProgramFiles\Android\use-android-env.ps1`） | 通过（`BUILD SUCCESSFUL in 11s`，132 actionable tasks，10 suites / 55 unit tests passed，产出 `mobile/android/app/build/outputs/apk/debug/app-debug.apk`） |
| 双份 `index.html` SHA-256 与 Node `vm.Script` 语法检查 | 通过（两文件哈希同为 `85EF085F535E67578AB7629DCFA1E0709B667A9E0E81D08C72F805F711FAC07A`，内联脚本 66,144 字符无语法错误） |
| `git diff --check` | 通过（退出码 0，无空白/冲突标记异常） |

## Risks and conclusion / 风险与结论

- **验收结论**：全部 7 项验收标准（`A01`–`A07`）与全量自动化质量门禁通过，可进入用户真机冒烟确认与提交阶段。
- **未在自动化环境覆盖的实测项**：Android 真机上的 WebView 叠层显隐动效、系统手势返回键、Android 37 `ACCESS_LOCAL_NETWORK` 系统弹窗及远端实网切源体验需在真机安装刚编译的 `mobile/android/app/build/outputs/apk/debug/app-debug.apk` 复测确认。
- **建议提交信息（未自动提交，待用户确认）**：
  - `feat(mobile): unify Android local connection hub and tighten remote pairing routing`
