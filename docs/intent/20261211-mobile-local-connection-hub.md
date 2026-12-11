# Intent / 意图：mobile-local-connection-hub

最后修改时间: 2026-12-11 20:20:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状痛点**：
  1. **Android 存在两套割裂的「连接管理」界面（原生离线兜底页 vs 远端 Web `/connections`）**：Android 壳目前在零设备冷启动时仍强制向写死的公网引导地址 `https://conflua.preflite.cn/connections` 发起远程加载。一旦网络慢、断网或超时（>10s），原生层会弹出标题为「无法连接设备」的本地页面（`mobile/www/index.html`），甚至在零设备时把 `conflua.preflite.cn` 误报为「当前设备暂时无法连接」「连接网关超时」，且同屏出现两个「添加设备」按钮、残留旧词「网关」、文案与 Web 版不一致；而退出重开应用连上引导服后又切到 Web `/connections`，上一轮失败状态完全消失，显得“无事发生”。
  2. **「配对此设备」（`/remote/pair`）职责越界，形成第三套混乱路径**：路由守卫在 `verifyRemoteAccess` 返回非 `authorized` 时，不论原因是「未配对/被撤销」还是「目标设备离线/不存在/超时」，一律强制跳转 `/remote/pair`。结果用户已有已保存连接却无法配对（如电脑离线或实例不存在）时，会被扔进标题为「配对此设备」的页面，且同一“设备离线”在 LAN 下进原生「无法连接设备」、在公网下进 Web「配对此设备」、顶栏又混用带 Logo 的主顶栏，界面和路径割裂严重。
  3. **冷启动体验与容错链条过长**：双通道设备（同时配置局域网与公网）在冷启动时如果上次活跃的局域网地址不可达，当前直接用 WebView 加载并苦等 10 秒超时才弹离线页，未利用已有的多通道并行探活能力自动回退公网。
- **目标（方案 B：Android 本地唯一连接管理中心 + 全端配对边界收口）**：
  1. **Android 端彻底消灭两套「连接管理」**：将「连接管理」与「客户端设置」收归 Android 本地壳（`mobile/www/index.html` + `LocalHubPage`）作为**唯一**入口，零网络依赖、0ms 打开；彻底废除 Android 端零设备联网加载 `bootstrapOrigin/connections` 的路径，也废除独立的「无法连接设备」异形页。
  2. **保留多源隔离安全架构**：远端 WebView 仅用于承载**已确认在线**的目标设备会话（聊天室与在线配对 `/remote/pair`），继续保留按 Origin 隔离的 `WebViewProfile`、`HttpOnly` Cookie 与 `WebViewEgress` 出站策略，不把聊天室 SPA 打入 APK。
  3. **统一冷启动探活与异常落点**：Android 冷启动有已保存设备时，在开屏期直接并行探活活跃设备的全部通道（复用 `LAN(已授权) > Gate(已授权) > LAN(在线) > Gate(在线)` 选路）；有在线通道则直达聊天室或在线配对，全部不可达则直接落到本地「连接管理」并在顶部展示紧凑错误条与「重试」按钮。
  4. **严格收口 `/remote/pair` 边界（Android + H5 全端一致）**：`/remote/pair` 仅处理「目标设备在线且处于 `unpaired` / `revoked` 需要配对」的场景；任何 `offline` / `instance_not_found` / 超时等无法配对状态一律回到「连接管理」展示错误条与重试，不再把离线设备塞进配对页。

## Scope / 范围

- **本轮交付范围**：
  1. **Android 原生运行时与桥接（`mobile/android/`）**：重构 `GateOfflinePage` 为 `LocalHubPage`；改造 `MainActivity` 启动流（零设备 0ms 直开本地 Hub、有设备冷启动并行探活选路、全通道失败落本地 Hub 带错误条）；新增 `openConnections` / `openConnectionsWithNotice` / `openClientSettings` 桥接与本地偏好保存/应用更新桥接；偏好变更通过事件实时回推远端 WebView；清理 `strings.xml` 中所有残留「网关」文案；补齐 JUnit 单测。
  2. **Android 本地 Hub 页面（`mobile/www/index.html` 及同步产物 `assets/public/index.html`）**：统一为 Android 唯一「连接管理 + 客户端设置」本地页，视觉规范、深浅色、中英文与 Web 端对齐；顶栏统一无 Logo、恒为「连接管理」（切入设置时为「设置」）；移除重复「添加设备」按钮；顶部紧凑错误条支持展示具体设备/原因与重试；完整实现本地客户端设置视图（外观、语言、自动朗读、默认设备名、应用更新检查/下载/安装、GitHub、关于）。
  3. **Web 前端适配与全端配对边界收口（`web/`）**：扩展 `capacitorShell.ts` 接入本地 Hub 桥接与 `conflua-client-preferences-changed` 事件；Android 壳下顶栏「连接管理」与「设置齿轮」直接唤起本地 Hub，路由兜底拦截 `/connections` 与 `/client-settings`；收口 `router/index.ts` 与 `remoteNavigation.ts`，仅 `unpaired`/`revoked` 进 `/remote/pair`，`offline`/`not_found`/`error` 统一回落「连接管理」（Android 走本地 Hub、H5 走 `/connections` 顶部错误条 + 重试）；收口 `PairingView.vue` 与 `App.vue` 的配对页顶栏及中途断线回退入口；补齐 Vitest 单测。
  4. **文档与整体验证（`mobile/README.md`、`help/content/guide/remote-access.md`、`docs/verification/`）**：同步 Android 架构说明与远程访问指南，完成全量自动化检查与 Debug APK 编译校验。
- **不在本轮范围**：
  - 不将聊天室 Vue SPA 全量静态打包进 Android APK，不改变 WebView 按 Origin 隔离 Cookie 与代理的既有安全模型。
  - 不改动 Python PC 后端（`src/conflua/`）与 Go 公网中继（`gate/`）接口协议。
  - 不移除 H5 浏览器与桌面端使用的 Web `/connections` 及 `/client-settings` 页面（仅增强 H5 `/connections` 错误条重试与收口 `/remote/pair` 路由）。

## Acceptance criteria / 验收标准

- A01：Android 零设备冷启动时不向 `https://conflua.preflite.cn` 发起网络请求，0ms 直接进入本地「连接管理」页；无「无法连接设备」标题、无「网关超时」误报、无重复「添加设备」按钮；断网状态下可正常查看空态、添加局域网设备或打开右上角「客户端设置」。
- A02：Android 有已保存设备冷启动时，在开屏期并行探测活跃设备的全部通道：存在在线通道时按既有选路优先级直达聊天室（已授权）或 `/remote/pair`（在线且未配对/被撤销）；双通道设备在 LAN 不可达时自动切公网直达，无需等待 10s WebView 加载超时；所有通道均离线/超时/不可达/缺权限时，直接进入本地「连接管理」并在顶部展示具体设备、失败原因与「重试连接」按钮，退出重开表现一致。
- A03：Android 聊天室顶栏点击「连接管理」或「设置齿轮」直接叠起同一个本地 Hub（不跳转远端 `/connections` 或 `/client-settings`）；点「← 返回」或系统返回键秒回聊天室原状态不重载；在本地「客户端设置」修改外观、语言、自动朗读或默认设备名后立即持久化并实时同步至系统状态栏与底层聊天室 WebView；支持本地触发应用更新检查/下载/安装。
- A04：全端（Android 与 H5）路由守卫严格区分在线配对与不可达状态：仅 `unpaired` / `revoked` 进入 `/remote/pair`；当目标设备为 `offline` / `instance_not_found` / `upstream_timeout` 等无法配对状态时，绝不进入 `/remote/pair`，而是回到「连接管理」（Android 唤起本地 Hub 错误条，H5 落至 `/connections` 顶部错误条 + 重试）。
- A05：`/remote/pair` 顶栏样式统一为无 Logo 的简洁二级页顶栏，且在配对中途目标下线或失效时明确提供「重试」与「返回连接管理」操作，不存在操作死胡同。
- A06：Android 与 Web 所有「连接管理」页视觉与文案统一（标题「连接管理」、无 Logo、列表「已连接设备」、清除残留「网关」文案）；`mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` 字节一致且内联脚本无语法错误。
- A07：Web 前端（`vitest`、`vue-tsc`、`eslint`、`prettier`）与 Android（`gradlew testDebugUnitTest`、`assembleDebug` 或无网络依赖下的完整编译校验）全部通过，且 `git diff --check` 无异常。

## Workload and decomposition / 工作量与拆分

- 本次变更横跨 Android Java 运行时（`mobile/android/app/src/...`）、Android 本地 Hub HTML/CSS/JS（`mobile/www/index.html` 与 `assets/public/index.html`）以及 Web Vue 前端（`web/`）三个互不重叠的可写边界，按目录与锁定契约拆分为 3 个并行实施子任务 + 1 个主责集成验收任务：
  - `T01`（`android-local-hub-runtime`）：Android 原生 Java 运行时、冷启动探活分流、`LocalHubPage` 宿主、V5 壳桥接、资源文案清理与 JUnit 单测。
  - `T02`（`android-local-hub-ui`）：Android 本地 Hub 单页 UI（唯一「连接管理」+「客户端设置」视图、错误条、弹窗、更新卡片、深浅色与中英文）及双文件同步校验。
  - `T03`（`web-shell-bridge-and-pairing-boundary`）：Web 端 Android Hub 桥接接入、实时偏好同步、全端 `/remote/pair` 路由与页面边界收口、H5 `/connections` 错误条重试及 Vitest 单测。
  - `T04`（集成与验收，登记于总计划）：跨端真 Diff 核对、文档同步（`mobile/README.md`、`help/content/guide/remote-access.md`）、全量门禁复测与验收报告。

## Questions and decisions / 未决问题与决定

- **Q1（Android 本地化边界选择）**：在“方案 A（仅对齐原生离线页外观与文案）”与“方案 B（Android 本地承载唯一连接管理中心，不再联网加载引导服连接管理）”之间如何选择？
  - **决定**：用户明确选择 **方案 B**（2026-12-11 对话确认）。
- **Q2（连接管理顶栏 Logo）**：连接管理页顶栏是否统一移除 Logo？
  - **决定**：用户已确认统一移除 Logo（[App.vue](file:///d:/SourceCodes/mywork/conflua/web/src/App.vue) 已先完成移除，本轮本地 Hub 与 `/remote/pair` 同步保持无 Logo 的统一二级页风格）。
- **Q3（客户端设置是否随连接管理一起本地化到 Android Hub）**：零设备或离线时用户点击右上角设置齿轮如何处理？
  - **决定**：纳入本地 Hub 统一承载（外观、语言、自动朗读、默认设备名、应用更新、GitHub、关于均为纯本地状态，无需远端服务即可闭环使用）。

## Risks and review / 风险与审查记录

- **风险 1（旧版远端 Web 包与新版 Android APK 短期混跑）**：未升级 PC 或公网中继托管的旧 Web 包不会调用新的 `openConnections()` / `openClientSettings()`，仍可能导航到 `/connections` 或 `/client-settings`。
  - **缓解**：Android `ShellActions` 保留全部 V4 方法向后兼容；同时 `MainActivity` 保留旧桥接兼容并在必要时仅由新 Web 包显式调用新接口，确保旧远端页面不白屏不报错。
- **风险 2（Java 原生探活不携带 WebView Cookie）**：`GatewayReachabilityProbe` 探测 `/lan/access` 与 `/gate/access` 时不附带 WebView 的 `HttpOnly` Cookie，因此探活结果只能区分「在线可达」与「离线/不可达」，无法替代 WebView 自身的 `authorized` 鉴权。
  - **缓解**：延续现有设计，探活成功时仅更新可达性、`instanceId` 与设备名，不覆盖持久化的 `authState`；选路优先参考本地已记录的 `authState`（`LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)`），最终是否进聊天室或 `/remote/pair` 由 WebView 携 Cookie 访问目标后判定。
- **风险 3（Android 本地 Hub 与远端 WebView 的生命周期与返回栈同步）**：从聊天室叠起本地 Hub 后，用户可能切设备（需切换/重建 WebView）、改主题/语言（需实时同步底层 WebView）或按系统返回键（需先关闭弹窗/子页再关闭 Hub 回到聊天室）。
  - **缓解**：在总计划中严格锁定 `LocalHubPage` 显隐状态、`canReturn` 语义、`__confluaPanelBack()` 返回栈顺序及 `conflua-client-preferences-changed` 同步事件，并在 `T01` 与 `T03` 单测中覆盖。
- **授权与状态**：用户已确认采用方案 B 并授权 `/lead 拉起 agy + hydrogen 模型来实现，统筹和验收`（2026-12-11 20:18）；意图已进入 `Accepted`。
