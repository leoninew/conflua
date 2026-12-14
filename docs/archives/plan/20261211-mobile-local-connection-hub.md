# Plan / 计划：mobile-local-connection-hub

最后修改时间: 2026-12-11 20:34:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261211-mobile-local-connection-hub.md`（状态 `Accepted`）
- 覆盖验收标准：`A01`–`A07`
- 授权来源：2026-12-11 用户确认方案 B 并授权 `/lead 拉起 agy + hydrogen 模型来实现，统筹和验收`（覆盖 Intent → Plan → Implementation → Verification；Git commit/push 待验收后确认）

## Technical decisions / 技术设计与决策

### 1. 总体架构与状态机收敛

将移动端所有设备入口与异常状态收敛为 3 个清晰边界，彻底消除“原生离线页 + Web 连接管理 + 离线塞进配对页”三套界面横跳：

1. **Android 唯一本地 Hub（`LocalHubPage` + `mobile/www/index.html`）**：
   - 唯一承载 Android 端的 **「连接管理」** 与 **「客户端设置」**，从 `file:///android_asset/public/index.html` 0ms 加载，零网络依赖，不再依赖 `bootstrapOrigin`（`https://conflua.preflite.cn`）加载空白页面。
   - 不再存在单独的「无法连接设备」异形页面：所有离线/超时/SSL/HTTP/缺权限/找不到实例的失败都落回同一个「连接管理」视图，仅在列表顶部显示一条紧凑错误条（含具体设备名、原因、重试按钮与关闭按钮）。
2. **Android 冷启动状态机**：
   - **零设备（`profiles.devices().isEmpty()`）**：不配置远端加载、不启动 10s 加载超时，`ServerWebView` 保持隐藏闲置，立即收起开屏页展示本地 Hub（`view: "connections"`, `canReturn: false`, `notice: null`）。
   - **有已保存设备（`activeDevice != null`）**：保持开屏页显示，启动时直接调用 `DeviceConnectionController.probeAndActivateStartup(activeDeviceId)` 并行探测该设备的所有通道（LAN 2.5s / Gate 4.0s，支持 Android 37 `ACCESS_LOCAL_NETWORK` 权限及无权限时自动回退公网）：
     - 选出最优在线通道（`LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)`）→ 如 `origin` 与当前 `gateOrigin` 不同则写入激活通道并 `recreate()`，同源则配置 `WebViewEgress` 并加载 `activeEntryUrl()`；若主文档加载中途仍触发网络/HTTP/SSL/10s 超时错误 → 展示本地 Hub（`view: "connections"`, `canReturn: false`, `notice` 携带具体设备与原因）。
     - 全部通道均离线/超时/不可达/缺权限 → 立即收起开屏页，展示本地 Hub（`view: "connections"`, `canReturn: false`, `notice` 携带具体设备、原因与 `permissionDenied` 标志），不再白等 10s WebView 超时。
   - **避免重启死循环**：当因 `originChanged` 触发 `recreate()` 且刚完成探活确认该通道在线时，通过 Intent extra 或内存标记跳过二次重复探活，直接加载刚选中的在线通道 `entryUrl`（仍受 `LoadTimeoutGuard` 与 `GateWebViewClient` 保护）。
3. **Android 聊天室运行中与本地 Hub 的叠层切换**：
   - WebView 已承载有效在线会话（`sessionLoaded == true` 且当前非失败态）时，前端点击「连接管理」或「设置齿轮」直接调用本地桥接，以 `canReturn: true` 叠起本地 Hub（不销毁底层 WebView）。
   - 用户点击「← 返回」或按系统返回键：先关闭 Hub 内弹窗/菜单 → 若从连接管理进入设置则退回连接管理 → 否则直接关闭 Hub 浮层，瞬间回到原聊天室状态不重载。
   - 用户在 Hub 中切换设备：
     - 目标离线 → 原地展示错误提示条/反馈，**不破坏底层聊天室**；
     - 目标在线且同源 → 隐藏 Hub 并通知 WebView 导航到目标通道（或直接加载新 `entryUrl`）；
     - 目标在线且跨源 → 持久化新激活通道，清理浮层并 `recreate()` 切换隔离的 `WebViewProfile` 与 `WebViewEgress`。
4. **全端 `/remote/pair` 边界收口（Android + H5 一致）**：
   - `verifyRemoteAccess` 细化返回值，明确区分 `"authorized" | "unpaired" | "revoked" | "offline" | "not_found" | "error"`。
   - 路由守卫仅在 `unpaired` 或 `revoked` 时跳转 `/remote/pair`；遇 `offline` / `not_found` / `error` 时：
     - Android 壳（支持 `openConnectionsWithNotice`）→ 调用本地 Hub 展示错误条与重试；
     - H5 浏览器 → 重定向至 `/connections?error=<code|offline>&failedInstance=<id>`，由 `ConnectionsPage.vue` 在顶部展示错误条与「重试连接」按钮。
   - `/remote/pair` 顶栏改为无 Logo 的简洁二级页风格（左侧「配对此设备」，右侧「连接管理」入口 + 设置入口）；若配对等待审批中途设备下线或不存在，展示原因并同时提供「重试」和「返回连接管理」按钮。

---

### 2. 锁定跨端契约

#### 2.1 Android 原生壳 V5 桥接契约（`window.__confluaAndroidShell`，`T01` 与 `T03` 共享）

- 保留全部现有 V4 字段与方法（向后兼容旧版远端 Web 包），`getShellInfo()` 升级 `apiVersion: 5`（保留 `devices`、`activeDeviceId`、`activeEndpointId`、`clientPreferences` 等全部 V4 字段）。
- 新增桥接方法：
  - `openConnections(): void` — 在当前页面之上叠起本地 Hub 的 `"connections"` 视图（`canReturn` 由原生根据当前是否有已加载 WebView 会话决定）。
  - `openConnectionsWithNotice(deviceId: string, errorCode: string, message: string): void` — 展示本地 Hub 的 `"connections"` 视图并附带顶部错误条（`deviceId` 可为空或传入 `instanceId`，由原生优先按 `deviceId` / `instanceId` / `activeDeviceId` 匹配设备名）。
  - `openClientSettings(): void` — 在当前页面之上叠起本地 Hub 的 `"settings"` 视图（`canReturn` 同上）。
- 新增 Android → WebView 异步事件：
  - 事件名：`conflua-client-preferences-changed`
  - `event.detail` 结构：
    ```json
    {
      "theme": "system | light | dark",
      "language": "system | zh-CN | en",
      "locale": "zh-CN | en",
      "autoReadAloud": false,
      "deviceLabel": ""
    }
    ```
  - 触发时机：用户在本地 Hub「客户端设置」中修改外观、语言、自动朗读或默认设备名后，原生持久化至 `ServerProfiles`、更新系统栏样式，并向底层 WebView 派发该事件。

#### 2.2 Android `LocalHubPage` ↔ `mobile/www/index.html` 协议（`T01` 与 `T02` 共享）

- **页面安全策略**：保持 `file:///android_asset/public/index.html`、`setBlockNetworkLoads(true)`、`setAllowFileAccess(false)` 与 CSP `default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'`。
- **Java → JS 方法**：
  - `window.showHub(payload)`：初始化或切换展示本地 Hub。`payload` 字段：
    - `view`: `"connections" | "settings"`
    - `canReturn`: `boolean`（为 `true` 时顶栏右侧显示 `← 返回`，为 `false` 时在 `connections` 视图显示设置齿轮、在 `settings` 视图显示 `← 返回` 退回 `connections`）
    - `notice`: `null | { deviceId: string, deviceLabel: string, origin: string, errorCode: string, message: string, permissionDenied: boolean, retryable: boolean }`
    - `appVersion`: `string`
    - `defaultDeviceLabel`: `string`（系统默认设备名占位符，如 `Conflua Android from Pixel`）
    - `theme`: `"system" | "light" | "dark"`
    - `language`: `"system" | "zh-CN" | "en"`
    - `locale`: `"zh-CN" | "en"`
    - `autoReadAloud`: `boolean`
    - `deviceLabel`: `string`（用户自定义设备名，未设置为空串）
    - `devices`: `AndroidShellDeviceItem[]`
    - `activeDeviceId`: `string | null`
    - `activeEndpointId`: `string | null`
    - `appUpdate`: `AppUpdateSnapshot | null`
  - `window.updateDeviceState(devices, activeDeviceId, activeEndpointId)`
  - `window.showDeviceActionResult(detail)`
  - `window.setDeviceActionPending(deviceId)`
  - `window.showInvalidDeviceAddress(missingInstanceId)`
  - `window.applyClientPreferences(prefs)`（`{ theme, language, locale, autoReadAloud, deviceLabel }`）
  - `window.updateAppUpdateState(snapshot)`（与 `AppUpdateManager.getStateJson()` 同构）
  - `window.__confluaPanelBack(): boolean`（优先级：关闭弹窗/下拉菜单 → 若处于 `settings` 且是从 `connections` 进入则切回 `connections` → 返回 `false` 交给 `MainActivity` 收起 Hub 或双击退出）
- **JS → Java 动作路由**（统一走 `https://conflua-settings.invalid/<action>?...` 拦截）：
  - `/close`：当 `canReturn` 为真时关闭本地 Hub 浮层回到 WebView
  - `/retry`：按当前 `notice` 对应设备（或 `activeDeviceId`）重新探活/申请权限并连接
  - `/refresh`：刷新当前活跃设备页面
  - `/add-device?address=...&label=...&connect=0|1`
  - `/connect-device?id=...`
  - `/connect-endpoint?id=...&endpointId=...`
  - `/rename-device?id=...&label=...`
  - `/delete-device?id=...`
  - `/delete-endpoint?id=...&endpointId=...`
  - `/save-preferences?theme=...&language=...&locale=...&autoReadAloud=0|1&deviceLabel=...`
  - `/update-check`、`/update-download`、`/update-cancel`、`/update-install`
  - `/open-github`（原生通过 `openExternal` 打开 `https://github.com/leoninew/conflua`）

#### 2.3 Web 前端路由与错误码约定（`T03`）

- `verifyRemoteAccess` 返回值扩展为 `"authorized" | "unpaired" | "revoked" | "offline" | "not_found" | "error"`（将 HTTP 错误码 `instance_not_found` 显式映射为 `"not_found"`，不再混入 `"error"` 落去配对页）。
- H5 `/connections` 支持查询参数：
  - `error`: `"invalid_instance_routing" | "instance_offline" | "instance_not_found" | "upstream_timeout" | "network_error"`
  - `failedInstance`: 可选，对应失败的 `instanceId`（用于在顶部错误条显示设备名称并驱动「重试连接」按钮）。
- `App.vue` 顶栏规则：
  - `isConnectionsRoute`、`isClientSettingsRoute`、`isSettingsRoute`、`isPairingRoute` 均采用无 Logo 的简洁二级页顶栏（注：基线工作区中 `web/src/App.vue` 已先移除了 `/connections` 的 Logo，`T03` 在此基础上统一 `/remote/pair` 顶栏并接通本地 Hub 入口）。

---

## Implementation steps / 实施步骤

1. **并行实施阶段（Batch 1 — 三个任务写入目录完全隔离）**：
   - `T01`（Android 原生运行时）：修改 `mobile/android/app/src/main/java/cn/preflite/conflua/`、`mobile/android/app/src/main/res/`、`mobile/android/app/src/test/java/cn/preflite/conflua/`，实现冷启动零设备直开与有设备探活、`LocalHubPage` 宿主、V5 桥接、更新与偏好事件分发、清理残留「网关」文案及全套 JUnit 单测。
   - `T02`（Android 本地 Hub UI）：重写 `mobile/www/index.html` 并同步至 `mobile/android/app/src/main/assets/public/index.html`，按契约 2.2 实现唯一「连接管理」与「客户端设置」双视图、紧凑错误条、设备多通道操作、应用更新状态条及深浅色/中英双语。
   - `T03`（Web 端桥接与配对边界收口）：修改 `web/src/` 与 `web/tests/`，接入 V5 桥接与 `conflua-client-preferences-changed` 事件、收口 `/remote/pair` 路由守卫与页面回退、补充 H5 `/connections` 错误条重试及 Vitest 单元测试。
2. **集成联调与验收阶段（Batch 2 — `T04`）**：
   - 核对 `T01`、`T02`、`T03` 真实 `git diff` 与契约 2.1 / 2.2 / 2.3 的逐字段一致性（特别是 `LocalHubPage` 与 `index.html` 的回调名、参数名与 URL query 编码）。
   - 更新 `mobile/README.md` 与 `help/content/guide/remote-access.md` 中的 Android 架构、冷启动和连接管理/客户端设置说明。
   - 执行全量自动化检查（Web `vitest` / `vue-tsc` / `eslint` / `prettier`、Android `gradlew testDebugUnitTest` 与 `assembleDebug`、`mobile/www/index.html` 与 `assets/public/index.html` SHA-256 核对、`git diff --check`），产出 `docs/verification/20261211-mobile-local-connection-hub.md`。

## Tasks and coordination / 子任务与协调

- **方案修订、权威协调根与主责**：`rev1`，工作区与权威协调根 `D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `396d078` + 当前工作区已完成的 `web/src/App.vue` 移除连接管理顶栏 Logo 改动），主会话统筹与审查。
- **阶段授权**：2026-12-11 用户授权 `/lead 拉起 agy + hydrogen 模型来实现，统筹和验收`（覆盖 Implementation 与 Verification；Git commit/push 须待验收后由用户确认）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261211-mobile-local-connection-hub/T01-android-local-hub-runtime.md` | 无（基线 `develop` @ `396d078`） | Android 原生冷启动探活、零设备直开、`LocalHubPage` 宿主、V5 桥接与偏好/更新联动、资源文案清理及 JUnit 单测（A01–A04、A06、A07） |
| T02 | `docs/task/20261211-mobile-local-connection-hub/T02-android-local-hub-ui.md` | 无（基线 `develop` @ `396d078`；按本计划契约 2.2 实施） | Android 唯一本地 Hub 页面（连接管理 + 客户端设置 + 错误条 + 应用更新 + 双语主题）及双份 `index.html` 哈希一致（A01–A03、A06、A07） |
| T03 | `docs/task/20261211-mobile-local-connection-hub/T03-web-shell-bridge-and-pairing-boundary.md` | 无（基线 `develop` @ `396d078` + `App.vue` 去 Logo 改动；按本计划契约 2.1/2.3 实施） | Web 端 Android V5 桥接与偏好同步、全端 `/remote/pair` 边界与顶栏收口、H5 `/connections` 错误条重试及 Vitest 单测（A03–A07） |
| T04 | 总计划与 `docs/verification/20261211-mobile-local-connection-hub.md` | `T01`、`T02`、`T03`（`rev1`） | 跨端真 Diff 审查、契约联调修平、文档同步、全量门禁与 APK 编译验收（A01–A07） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | agy (`gemini-4-hydrogen-high`) | A01-T01-r1 | `develop` @ `396d078`（`mobile/android/` Java、资源与 JUnit 测试） | 真实 Diff 已审查接受；主责补齐 `/retry?id=` 参数透传，Gradle 10 suites / 55 tests 全绿 |
| T02 | accepted | agy (`gemini-4-hydrogen-high`) | A01-T02-r1 | `develop` @ `396d078`（`mobile/www/index.html` 与 `assets/public/index.html`） | 真实 Diff 已审查接受；主责修平重试防双错误条与 `settings` 返回栈一致性，双文件 SHA-256 一致且 JS 语法校验通过 |
| T03 | accepted | agy (`gemini-4-hydrogen-high`) | A01-T03-r1 | `develop` @ `396d078`（`web/src/` 与 `web/tests/`） | 真实 Diff 已审查接受；Vitest 106 files / 778 tests + `vue-tsc` + `eslint` + `prettier` 全绿 |
| T04 | accepted | 主会话（Lead） | A01-T04-r1 | 跨端集成修平、`mobile/README.md`、`help/content/guide/remote-access.md` 与 `docs/verification/20261211-mobile-local-connection-hub.md` | 全量 Web/Android 门禁与 `assembleDebug` APK 编译复验通过 |

- **集成顺序与责任**：`T01`（`mobile/android/.../java` + `res` + `test`）、`T02`（`mobile/www/index.html` + `assets/public/index.html`）、`T03`（`web/`）三者可写目录完全隔离，并行实施；主会话在 `T04` 完成跨端真 Diff 审查、联调修平、文档更新与全量检查。
- **分配历史**：
  - `2026-12-11 20:20`：`T01`（`A01-T01-r1`）、`T02`（`A01-T02-r1`）、`T03`（`A01-T03-r1`）均派发给 `agy` (`gemini-4-hydrogen-high`) 并行实施，依据用户 `/lead` 授权。
  - `2026-12-11 20:34`：`T01`–`T03` 全部审查接受，主会话完成 `T04` 联调修平、文档更新与全量复验，验证报告已归档。

## Checks and review / 检查与审查记录

- **全量复验结果（2026-12-11 最终集成修平后实跑通过）**：
  - Web：`pnpm --dir web typecheck`（0 错）、`pnpm --dir web lint`（0 错 0 警告）、`pnpm --dir web format`（全通过）、`pnpm --dir web test`（106 files / 778 passed）
  - Android：`.\gradlew.bat testDebugUnitTest --rerun-tasks assembleDebug`（`BUILD SUCCESSFUL in 11s`，10 suites / 55 tests passed，产出 `mobile/android/app/build/outputs/apk/debug/app-debug.apk`）
  - 本地 Hub 资源：`mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` SHA-256 均为 `85EF085F535E67578AB7629DCFA1E0709B667A9E0E81D08C72F805F711FAC07A`，Node `vm.Script` 语法校验通过
  - 仓库：`git diff --check` 通过
- **完整验收记录**：见 `docs/verification/20261211-mobile-local-connection-hub.md`。
