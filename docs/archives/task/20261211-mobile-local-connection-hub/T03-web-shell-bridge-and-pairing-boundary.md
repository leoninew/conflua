# Task / 子任务 T03：web-shell-bridge-and-pairing-boundary

最后修改时间: 2026-12-11 20:20:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261211-mobile-local-connection-hub.md`
  - 总计划：`docs/plan/20261211-mobile-local-connection-hub.md`（`rev1`，任务 ID `T03`）
- **交付与验收**：覆盖 `A03`–`A07` 中 Web 端 Android V5 桥接接入、本地偏好变更实时同步、全端 `/remote/pair` 路由守卫与页面边界收口、H5 `/connections` 顶部错误条重试及 Vitest 单元测试。
- **工作范围与直接依赖**：
  - 允许修改：`web/src/`、`web/tests/`，以及本子任务文档。
  - **禁止修改**：`mobile/`、`src/`、`tests/`、`gate/`。
  - 直接前置依赖：无（基线 `develop` @ `396d078` + 工作区既有 `web/src/App.vue` 移除连接管理 Logo 改动；按总计划契约 2.1 / 2.3 与 `T01`、`T02` 并行实施）。
- **技术方案与检查**：
  1. **Android V5 桥接与偏好实时同步（`web/src/services/capacitorShell.ts`、`web/src/services/clientPreferences.ts`、`web/src/stores/preferences.ts`、`web/src/App.vue`）**：
     - 在 `capacitorShell.ts` 扩展 `AndroidShellBridge` 类型与封装函数：
       - `canOpenAndroidLocalHub()`（探测 `openConnections` / `openClientSettings` 可用性，兼容旧版仅 V4 的 APK 不报错）；
       - `openAndroidConnections()`、`openAndroidConnectionsWithNotice(deviceId, errorCode, message)`、`openAndroidClientSettings()`；
       - 订阅 `conflua-client-preferences-changed` 事件的辅助方法 `onAndroidClientPreferencesChanged(listener)`。
     - 在 `App.vue` / `preferences.ts` 接入该事件监听：当 Android 本地 Hub 修改外观、语言、自动朗读或默认设备名时，即时写入客户端本地存储并刷新当前 WebView 的主题、i18n 语言与朗读开关（不重载页面、绝不写回被控 PC）。
  2. **Android 壳内入口收口到本地 Hub（`RemoteInstanceButton.vue`、`AppMenu.vue`、`router/index.ts`）**：
     - `RemoteInstanceButton.vue` 点击时：若 `canOpenAndroidLocalHub()` 为真，直接调用 `openAndroidConnections()`，不再路由至 Web `/connections`。
     - `AppMenu.vue` 打开移动端客户端设置时：若 `canOpenAndroidLocalHub()` 为真，直接调用 `openAndroidClientSettings()`，不再路由至 Web `/client-settings`。
     - `router/index.ts` 中若在 Android V5 壳下因历史 URL/重定向命中 `/connections` 或 `/client-settings`，自动调用对应的本地 Hub 桥接（同时保留纯 H5 与桌面端的 Web 路由不变）。
  3. **全端 `/remote/pair` 路由边界收口（`web/src/domains/remote/remoteNavigation.ts`、`web/src/router/index.ts`）**：
     - 细化 `verifyRemoteAccess` 返回类型为 `"authorized" | "unpaired" | "revoked" | "offline" | "not_found" | "error"`，明确区分 `instance_not_found` 与 `instance_offline` / `upstream_timeout`。
     - 路由守卫在 `remote.authState.value !== "authorized"` 时：
       - 仅当 `access === "unpaired" || access === "revoked"` 时重定向到 `/remote/pair`；
       - 当 `access === "offline" || access === "not_found" || access === "error"` 时，**禁止进入 `/remote/pair`**：
         - Android 壳（`canOpenAndroidLocalHub()`）：直接调用 `openConnectionsWithNotice(targetInstanceId, errorCode, localizedMessage)` 落回本地连接管理；
         - H5 浏览器：重定向到 `{ name: "connections", query: { error: errorCode, failedInstance: targetInstanceId }, replace: true }`。
     - 同样检查直达 `/remote/pair` 时若 `verifyRemoteAccess` 返回 `offline` / `not_found` / `error`，按上述一致规则回落「连接管理」，避免旧链接把用户直接丢进不可配对的配对页。
  4. **H5 `/connections` 错误条重试与 `/remote/pair` 顶栏/回退收口（`ConnectionsPage.vue`、`PairingView.vue`、`App.vue`、`web/src/i18n/`）**：
     - `ConnectionsPage.vue`：扩展顶部错误条支持 `instance_offline`、`instance_not_found`、`upstream_timeout`、`network_error` 及既有 `invalid_instance_routing`；携带 `failedInstance` 时展示具体设备名称并提供「重试连接」与关闭按钮（重试直接探测对应设备并进入或提示）。
     - `App.vue`：将 `remote-pair` 纳入简洁无 Logo 的二级页顶栏风格（左侧标题「配对此设备」，右侧提供「连接管理」按钮——Android 调 `openConnections()`、H5 跳 `/connections`——及设置入口，移除主顶栏 Logo 混用）。
     - `PairingView.vue`：当配对等待审批中途目标设备下线（`offline`）或不存在（`not_found`）时，在操作区同时展示「重试」与「返回连接管理」按钮（Android 调 `openConnections()`，H5 跳 `/connections`），彻底消除死胡同。
  5. **必跑检查**：
     - 更新并补充 Vitest 单元测试：`web/tests/router/remoteGuard.test.ts`、`web/tests/services/capacitorShell.test.ts`、`web/tests/domains/remote/workspaceReturn.test.ts`、`web/tests/components/appMenuPolicy.test.ts` 等，覆盖 `offline`/`not_found` 不进 `/remote/pair`、Android 本地 Hub 桥接调用与偏好同步。
     - 执行 `pnpm --dir web typecheck`、`pnpm --dir web lint`、`pnpm --dir web format`、`pnpm --dir web test`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`，分配编号 `A01-T03-r1`，执行者 `agy (gemini-4-hydrogen-high)`，授权来源 2026-12-11 用户 `/lead` 指令。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，分支 `develop` @ `396d078`（含 `web/src/App.vue` 已完成的连接管理去 Logo 改动），无前置任务依赖。
- 回报位置与渠道：更新本文件「进展与交付」章节并向主会话汇报。
- 接收记录：2026-12-11 已接收任务 `A01-T03-r1`（基线 `develop` @ `396d078`，保留工作区 `web/src/App.vue` 已有去 Logo 改动），开始核对代码并实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成（无阻塞）。
- 交付：
  - **Android V5 桥接与偏好实时同步**：
    - `web/src/services/capacitorShell.ts`：扩展 `AndroidShellBridge`（`openConnections`、`openConnectionsWithNotice`、`openClientSettings`），新增 `canOpenAndroidLocalHub()`、`openAndroidConnections()`、`openAndroidConnectionsWithNotice()`、`openAndroidClientSettings()`、`ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT`、`parseAndroidClientPreferencesChanged()`、`onAndroidClientPreferencesChanged()`。
    - `web/src/services/clientPreferences.ts`、`web/src/services/speechPlayback.ts`、`web/src/stores/preferences.ts`、`web/src/App.vue`、`web/src/domains/remote/PairingView.vue`：新增 `applyAndroidClientPreferencesSnapshot()`、`syncAutoReadPreference()`、`preferences.applyAndroidClientPreferences()` 并在 `App.vue` 订阅 `conflua-client-preferences-changed` 事件；实时刷新本地存储、主题、i18n 语言、自动朗读与默认设备名（绝不写回被控 PC）。
  - **Android 壳内入口收口到本地 Hub**：
    - `web/src/domains/remote/RemoteInstanceButton.vue`、`web/src/components/AppMenu.vue`、`web/src/router/index.ts`：当 `canOpenAndroidLocalHub()` 为真时，点击连接管理/设置图标直接唤起原生 `openConnections()` / `openClientSettings()`；路由守卫命中 `/connections` 或 `/client-settings` 时自动桥接拉起本地 Hub 并中止 Web 路由渲染，纯 H5 与桌面端保持原有 Web 路由不变。
  - **全端 `/remote/pair` 路由边界收口**：
    - `web/src/domains/remote/remoteNavigation.ts`、`web/src/router/index.ts`、`web/src/domains/settings/useWebClientDevices.ts`：将 `verifyRemoteAccess` 返回类型细化为 `"authorized" | "unpaired" | "revoked" | "offline" | "not_found" | "error"`（显式映射 `instance_not_found` → `"not_found"`、`upstream_timeout` / `network_error` → `"offline"`）；路由守卫（含直达 `/remote/pair`）仅允许 `unpaired` / `revoked` 进入 `/remote/pair`，其余不可达状态统一回落「连接管理」（Android V5 调用 `openAndroidConnectionsWithNotice`、H5 重定向 `/connections?error=...&failedInstance=...`）。
  - **H5 `/connections` 错误条重试与 `/remote/pair` 顶栏/回退收口**：
    - `web/src/domains/remote/connectionsError.ts`、`web/src/domains/remote/ConnectionsPage.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：扩展顶部错误条支持 `instance_offline`、`instance_not_found`、`upstream_timeout`、`network_error`、`invalid_instance_routing`；携带 `failedInstance` 时展示设备名并提供「重试连接」与关闭按钮。
    - `web/src/App.vue`、`web/src/domains/remote/PairingView.vue`：将 `remote-pair` 纳入无 Logo 简洁二级页顶栏（左侧「配对此设备」，右侧「连接管理」按钮与设置入口）；`PairingView.vue` 在 `offline` / `not_found` 时同时提供「重试连接」与「返回连接管理」按钮。
  - **Vitest 单元测试补充**：
    - 更新 `web/tests/services/capacitorShell.test.ts`、`web/tests/stores/preferences.test.ts`、`web/tests/router/remoteGuard.test.ts`，新增 `web/tests/domains/remote/connectionsError.test.ts`。
- 版本和证据：工作区基线 `develop` @ `396d078`（保留原 `web/src/App.vue` 移除连接管理顶栏 Logo 改动），未执行 `git commit` / `git push`。
- 检查和验收：
  - `pnpm --dir web format:write`（通过）
  - `pnpm --dir web typecheck`（通过）
  - `pnpm --dir web lint`（通过）
  - `pnpm --dir web format`（通过）
  - `pnpm --dir web test`（通过：106 个测试文件、778 个测试用例全部通过）
  - `git diff --check web/ docs/task/20261211-mobile-local-connection-hub/T03-web-shell-bridge-and-pairing-boundary.md`（通过）
- 风险与未完成项：
  - `ConnectionsPage.vue` 与 `PairingView.vue` 的 DOM 交互在纯 Node Vitest 环境中主要通过拆分纯逻辑模块（`connectionsError.ts`）、路由守卫与桥接单测验证；与 Android `MainActivity`/`LocalHubPage` 实机联调及跨端契约核对需在 `T04` 集成阶段确认。
