# Intent / 意图：connection-refresh-ux

最后修改时间: 2026-12-28 09:26:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **背景与痛点**：
  - 在 Android 移动端连接管理页（`LocalHub`）点击当前活跃设备的「··· → 刷新」时，`LocalHubCoordinator` 会立刻调用 `MainActivity.reloadActiveDevicePage()`：110ms 内盖上纯底色过渡幕布（前 220ms 完全空白，220ms 后才淡入无文案的小灰圈）、立刻关闭连接管理页并清空 WebView 缓存（`clearCache(true)`）后全量 `reload()`。
  - 同时存在三处叠加缺陷，导致用户看到「**回到主界面 → 进入一片空白 → 等待一小会才开始加载**」的割裂体验：
    1. 过渡幕布 `ColdSplashOverlay` 的 `MAX_CURTAIN_MS = 4500ms` 早于 `LoadTimeoutGuard`（`10000ms`），清缓存慢网重载超过 4.5s 时幕布被强制撤离，露出旧主界面随后又在新文档提交时骤变空白；
    2. `onPageFinished` 后仅 `260ms`（`CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS`）就会兜底撤幕，此时前端路由守卫仍在执行远程访问/鉴权探测，`<RouterView>` 尚未挂载；
    3. Web 端在 `router.isReady()` 时即刻通知原生撤幕，而 `RoomPage` 无 `snapshot` 首次加载时 `RoomLoadingSkeleton` 受 `useDelayedSkeleton` 的 `150ms` `visibility: hidden` 延迟影响，幕布撤离后仍出现 150ms 纯空白空窗。
  - 类似体验割裂也存在于其他两端：
    - **H5 端（手机/远程 Web 浏览器 `/connections`）**：当前设备点「··· → 刷新」直接执行 `window.location.reload()`，无卡片刷新态、离线也盲刷、整页白屏且刷完仍停留在 `/connections` 不回主界面；
    - **PC 端（Tauri 桌面端 / 桌面浏览器 `设置 → 连接管理` 与 `/connections`）**：当前活跃远端设备点「··· → 刷新」仅探测在线状态而不刷新该设备工作区状态、不切回主界面；切设备与重进工作区时同样受 `RoomLoadingSkeleton` `150ms` 隐藏空窗影响，且文档硬重载期缺少首屏占位。
- **目标（方案 A + 主界面和框架屏就绪切回，覆盖移动端 / PC 端 / H5）**：
  1. **原地刷新、就绪后再切回（方案 A）**：在三端连接管理页点击当前活跃设备的「··· → 刷新」时，**不立刻关闭连接管理页、不跳入空白屏**；当前设备卡片即时展示清晰的「正在刷新…」状态（转圈 + 文案，禁用重复触发），底层执行完整刷新流程；刷新失败或超时直接留在连接管理页原地反馈错误，绝不来回跳转。
  2. **主界面和框架屏就绪标准**：三端统一以「**主界面外壳 + 可见骨架框架屏（或真实首屏内容）已完成渲染提交**」作为切回/撤幕条件，彻底消除 `RoomLoadingSkeleton` 首屏 `150ms` `visibility: hidden` 空白空窗与过早撤幕问题。
  3. **三端行为一致且保留既有语义**：
     - 非活跃设备的「··· → 刷新」在三端均保持「原地探测在线状态、留在连接管理页」不变；
     - 活跃设备的「··· → 刷新」在三端统一遵循下表契约：

| 平台 | 连接管理入口 | 活跃设备「··· → 刷新」行为 | 切回主界面时机与呈现 |
| --- | --- | --- | --- |
| **Android 移动端 App** | 原生 `LocalHub` 连接管理 | 留在 `LocalHub`，卡片显「正在刷新…」；`ServerWebView` 在覆盖层下保持 `VISIBLE` 静默执行 `clearCache(true)` + 全量 `reload()`；支持切其他设备或取消中断；失败/超时原地留页报 Notice | Web 路由鉴权通过且主界面框架屏（可见 `RoomLoadingSkeleton` 或内容）完成首帧绘制并上报 `notifyAppReady()` 后，原生等待视觉帧提交再平滑淡出 `LocalHub` |
| **H5（手机/远程浏览器）** | `/connections`（`ConnectionsPage` + `RemoteHostsSettingsCard`） | 留在 `/connections`，卡片显「正在刷新…」；原地预检连通/授权 + `no-store` 探测入口资源指纹（并触发 SW 更新检查）；离线/失败原地提示；授权失效导至配对页；静态资源有更新则跳转主界面执行全量重载，未更新则 `resetInstanceStores()` 后路由切回主界面 | 同版本零白屏切回主界面并立即可见 `RoomLoadingSkeleton` 框架屏重拉全量业务数据；跨版本硬重载由 `web/index.html` 内联主题首屏框架占位平滑过渡至主界面框架屏 |
| **PC 端（Tauri 桌面端 / 桌面浏览器）** | `设置 → 连接管理` / `/connections` | 当前活跃远端设备（`local-peer`）及独立页当前本机（`local-self`）：留在连接管理页，卡片显「正在刷新…」；原地校验连通/授权（本机同时探测资源指纹）；失败/离线原地提示；未配对唤起配对；成功后 `resetInstanceStores()` 并平滑切回主界面（本机若检测到新版静态资源则带首屏占位重载） | 切回主界面立即可见三栏主界面 + 零延迟 `RoomLoadingSkeleton` 框架屏并全量重拉业务数据；切换设备与硬刷新同步消除空白空窗 |

## Scope / 范围

- **纳入本轮范围**：
  1. **Android 壳与 LocalHub（`mobile/android/` + `mobile/hub/` + `mobile/www/index.html`）**：
     - `mobile/hub/`：新增活跃设备原地刷新状态（「正在刷新…」+ 转圈、菜单防重入、失败恢复、中英 i18n 对称）并重新构建 `mobile/www/index.html`；
     - `MainActivity.java` / `LocalHubCoordinator.java` / `LocalHubPage.java`：新增不关闭连接管理页的后台刷新链路（保持 `ServerWebView` `VISIBLE`、带代次防串扰、支持超时/错误处理、支持切其他设备或返回安全中止、通过 `postVisualStateCallback` 确认首帧后平滑淡出 `LocalHub`）；
     - `ColdSplashOverlay.java`：治理与切设备/重连共用的过渡幕布，将 `MAX_CURTAIN_MS` 与 `LoadTimeoutGuard`（10s）对齐，放宽 `CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS` 避免路由未就绪早撤；
     - 补充/更新 Android 单元测试（`LocalHubPageTest.java` 及新增刷新/幕布状态机单测）。
  2. **Web 三端共享层（`web/`）**：
     - **主界面和框架屏就绪**：`RoomPage.vue` 在 `!snapshot && dataSync.loading.value` 首屏空壳态立即可见渲染 `<RoomLoadingSkeleton :visible="true" />`（保留已有 `snapshot` 时时间线切频道/局部查询的 `150ms` 防闪延迟）；`App.vue` + 轻量首屏就绪协调器在 `router.isReady()` 且主界面框架屏（或非工作区目标页）完成渲染帧后上报 `notifyAndroidAppReady()`；
     - **文档级首屏占位**：`web/index.html` 在 `#app` 挂载前提供极轻量的主题自适应首屏加载占位（跟随当前明亮/暗色主题，Vue 挂载后自动无缝替换），覆盖 H5/PC 硬重载场景；
     - **H5 & PC 连接管理原地刷新**：抽离静态资源指纹探测与活跃设备刷新协调逻辑，更新 `RemoteHostsSettingsCard.vue`、`SettingsDeviceGroupCard.vue`、`useWebClientDevices.ts`、`useLocalPeerDevices.ts` 与中英文 i18n（`zh-CN.ts` / `en.ts`）；
     - 补充 `web/tests/` 单元测试覆盖首屏骨架零延迟、首屏就绪信号、静态资源指纹比对、H5 与 PC 原地刷新成功/离线/未配对/跨版本路径。
- **明确不纳入本轮范围**：
  - **零后端代码与 DB Schema 改动**（不修改 `src/`、`migrations/`、`gate/`）；
  - **不修改 `desktop/` Rust Tauri 壳代码**（PC 端连接管理与首屏框架完全由 `web/` 承载）；
  - 不改变非活跃设备的「刷新 = 原地探测在线状态」语义；
  - 不新增复杂的多阶段下载进度百分比协议；
  - 未经用户明确授权不执行 `git commit` / `git push`。

## Acceptance criteria / 验收标准

- **A01（Android 原地刷新与就绪切回）**：
  - 在 Android `LocalHub` 连接管理页点击当前活跃设备的「··· → 刷新」后，`LocalHub` 不立刻关闭、不弹出全屏空白过渡幕布，该设备卡片立即显示「正在刷新…」（en: `Refreshing…`）与转圈；
  - 底层 `ServerWebView` 在 `LocalHub` 下方保持 `VISIBLE` 执行 `clearCache(true)` 与全量 `reload()`；仅在收到 Web 上报的「主界面和框架屏就绪」信号并确认首帧视觉提交后，才清除卡片状态并平滑淡出 `LocalHub` 进入主界面；
  - 刷新期间发生超时、网络/HTTP/SSL 错误或鉴权被拒时，停留在 `LocalHub` 原地更新错误 Notice 与离线状态，不发生跳回主界面再弹回的闪跳；点击切换其他设备或取消时，旧刷新代次失效，不会误把新页面关掉。
- **A02（Android 过渡幕布早撤治理）**：
  - `ColdSplashOverlay` 的过渡幕布最大等待时长与 `LoadTimeoutGuard`（10s）对齐，不再在 `4.5s` 强撤露出旧主界面；`onPageFinished` 兜底不再于 `260ms` 抢跑撤幕，切换设备与重连同样平滑衔接至已就绪的主界面框架屏。
- **A03（三端统一主界面与框架屏零空白）**：
  - `RoomPage.vue` 在 `!snapshot && dataSync.loading.value` 首屏加载态下立即以 `:visible="true"` 渲染 `RoomLoadingSkeleton`（消除 `150ms` `visibility: hidden` 纯空白空窗），而已有 `snapshot` 切频道时的 `MessageTimelineSkeleton` 仍保持防闪延迟无回归；
  - `App.vue` 仅在 `router.isReady()` 且当前目标视图（工作区路由须等待 `RoomPage` 挂载出可见骨架/内容）完成渲染帧后才调用 `notifyAndroidAppReady()`（附安全兜底防死锁）；
  - `web/index.html` 在 Vue 挂载前提供跟随当前明暗主题的轻量首屏框架占位，挂载后自动清除，消除整页硬刷新白/黑死屏。
- **A04（H5 连接管理原地刷新与就绪切回）**：
  - 在 H5 `/connections` 点击当前活跃设备（`web-gate` / `web-lan`）的「··· → 刷新」后，卡片立即显示「正在刷新…」与转圈并留在连接管理页，不再盲目 `window.location.reload()`；
  - 离线/不可达时留在 `/connections` 标记离线并弹出错误 Toast；授权失效（`unpaired`/`revoked`）平滑进入配对页；
  - 校验通过且静态资源指纹未变时，原地执行 `resetInstanceStores()` 并切回主界面（优先恢复进入连接管理前的原工作区路由，立即可见主界面与 `RoomLoadingSkeleton` 并全量重拉数据）；检测到新版静态资源时，平滑跳转主界面执行全量文档重载（配合 `index.html` 主题首屏占位直达主界面框架屏）。
- **A05（PC 端连接管理原地刷新与就绪切回）**：
  - 在 PC 端（Tauri 桌面端及桌面浏览器）连接管理中，点击当前活跃远端设备（`local-peer`）或独立连接管理页当前本机（`local-self`）的「··· → 刷新」后，卡片立即显示「正在刷新…」与转圈并留在连接管理页；
  - 离线/异常（含 `peer_device_changed`）原地标离线并提示错误；未配对/撤销唤起配对流程；
  - 校验通过后原地清空该设备前端状态缓存（`resetInstanceStores()`）并平滑切回主界面，立即呈现三栏主界面与零延迟 `RoomLoadingSkeleton` 框架屏并全量重拉房间/频道/消息/偏好数据（独立页本机检测到新版静态资源时走带首屏占位重载）；非活跃远端设备「··· → 刷新」保持原地探测状态不变。
- **A06（中英文 i18n 对称与构建产物同步）**：
  - `mobile/hub/src/i18n.ts` 与 `web/src/i18n/zh-CN.ts` / `en.ts` 新增文案键名与插值参数 100% 对称；
  - `mobile/www/index.html` 由 `mobile/scripts/build-hub.mjs` 重新构建并与 `mobile/hub/` 源码完全一致。
- **A07（质量门禁与验证留痕）**：
  - `web/` `typecheck`、`lint`、`format`、`test`、`build`，`mobile/` `typecheck:hub`、`build:hub`，以及 `git diff --check` 全部通过；
  - 如实记录本机环境限制（当前 macOS 未安装 JDK / Android SDK，Android Gradle 单测与真机 APK 验证需在具备 JDK/Android SDK 的环境补跑）并产出独立验收报告 `docs/verification/20261228-connection-refresh-ux.md`。

## Workload and decomposition / 工作量与拆分

- 本次改动横跨 `mobile/`（Android Java + LocalHub TS/CSS）与 `web/`（Vue/TS/HTML），边界天然清晰、可写文件零重叠，建议拆分为 3 个子任务：
  - `T01`（Android 原生 + LocalHub）：`mobile/hub/` 刷新态与 i18n、`mobile/www/index.html` 构建、`LocalHubPage.java` / `LocalHubCoordinator.java` / `MainActivity.java` / `ColdSplashOverlay.java` 及 Android 单测；
  - `T02`（Web 三端共享层 + PC/H5 连接管理）：`web/index.html` 首屏主题占位、`App.vue` + `RoomPage.vue` 首屏框架就绪与零延迟骨架、静态资源指纹探测、`RemoteHostsSettingsCard.vue` / `SettingsDeviceGroupCard.vue` / `useWebClientDevices.ts` / `useLocalPeerDevices.ts` 与 `web/tests/` 单测；
  - `T03`（独立验收审查）：对照真实 `git diff` 与 `A01`–`A07` 逐条复核、全量门禁实跑与验收报告。
- 若用户希望轻快单线推进，也可由当前会话（`产品`）按同一计划顺序实施并自验；若希望并行提速与独立验收，则在频道内拉起对应角色会话推进。

## Questions and decisions / 未决问题与决定

- **D01（交互方案，已确认，`seq:3`）**：采用 **方案 A（原地留在连接管理页刷新，就绪后再平滑切回主界面）**。
- **D02（切回时机，已确认，`seq:3`）**：采用 **主界面和框架屏（骨架屏）就绪即切回**，无需等待房间/消息业务接口全部返回。
- **D03（覆盖范围，已确认，`seq:3`）**：完整覆盖 **移动端（Android 客户端）、PC 端（Tauri 桌面端与桌面浏览器）及 H5（手机/远程 Web 浏览器）**。
- **D04（授权与分工，已确认，`seq:5`）**：用户接受当前 Intent 并授权连续推进，由 `产品` 担任主责统筹，拉起 `antigravity + gemini-helium`（`high`）负责 `T01`（`移动开发`）与 `T02`（`前端开发`）并行实现，拉起 `antigravity + gemini-4-neon`（`high`）负责 `T03`（`验收审查`）独立验收。

## Risks and review / 风险与审查记录

- **风险与缓解**：
  1. **Android `ServerWebView` 在被 `LocalHub` 全屏遮挡时可能因 `View.INVISIBLE` 被节流绘制**：后台刷新期间显式保持 `ServerWebView` 为 `View.VISIBLE`（仅由不透明顶层 `LocalHub` 覆盖），并在收到 `notifyAppReady()` 后结合 `postVisualStateCallback` 确认首帧合成后再淡出 `LocalHub`。
  2. **Android 后台刷新期间用户点击「返回」或「切换其他设备」引发竞态**：维护单调递增的 `backgroundReloadGeneration`；切换其他设备或取消时递增代次并取消超时守卫，过期回调一律丢弃；用户取消后若旧页面已开始卸载，安全停留在连接管理页而非切回半加载页面。
  3. **H5 / 桌面浏览器静态资源探测受跨域或缓存代理影响**：静态资源指纹比对仅针对同源入口文档使用 `cache: "no-store"`，网络异常或解析失败时安全降级走 SPA `resetInstanceStores()` + 回主界面，绝不阻断刷新主流程。
  4. **本机验证环境限制**：当前 macOS 工作机已就绪 Node / pnpm / Python / uv / Rust，可完整运行 `web/` 与 `mobile/hub/` 全部检查、单测与构建；但未安装 JDK 与 Android SDK，Android Java 编译/单测（`make android-test`）与 APK 真机验证需在具备 Android 工具链的环境补跑。
- **授权来源**：频道 `0SNQB4HYG0EAV` `seq:1`、`seq:3`、`seq:5`。
