# Task / 子任务 T02：android-webview-bridge-and-navigation

最后修改时间: 2026-12-06 18:11:19

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-capacitor-android-app.md`、`docs/plan/20261206-capacitor-android-app.md`（T02，方案修订 `r1`）
- 交付与验收：完成 Android WebView 核心体验适配（Cookie 持久化、文件/相册图片上传、分层系统返回键、非 Gate 外链拉起系统浏览器、离线兜底页与自定义 Gate 地址切换），对应 `A02`、`A03`、`A04`。
- 工作范围与直接依赖：
  - **直接前置**：T01（`mobile/android/` 脚手架与构建已跑通）。
  - **可写范围**：
    - `mobile/android/app/src/main/**`（`MainActivity`、WebViewClient/WebChromeClient 定制、权限声明与主题样式）
    - `mobile/android/app/src/test/java/cn/preflite/conflua/**`（Gate URL 策略 JUnit 单测）
    - `mobile/www/**`（离线/加载失败兜底页与自定义 Gate URL 配置入口）
    - `mobile/capacitor.config.ts`（如需微调导航与插件配置）
  - **禁止修改**：`web/**`（由 T03 独占）、`gate/**`、`src/**`、`.env.dev`。
- 技术方案与检查：
  1. **Cookie 持久化**：显式启用 `CookieManager.getInstance().setAcceptCookie(true)` 并在前后台切换时 `flush()`，保障 `conflua_grant_*` HttpOnly Cookie 冷重启持久保留。
  2. **相册与文件上传**：核验 Capacitor WebView 的 `onShowFileChooser` 在 Android 10–15（含 Photo Picker）下可正常选择图片并回传给网页消息输入框，补充必要的最小权限与 `FileProvider`（如需拍照）。
  3. **分层返回键**：监听 `OnBackPressedCallback`，先调 `webView.evaluateJavascript("window.__confluaHandleBack?.()")`；若返回 `true` 则已由前端关闭抽屉/弹窗；否则若 `webView.canGoBack()` 则回退历史；否则根页 Toast 提示“再按一次退出 Conflua”。
  4. **外链与离线兜底**：非当前 Gate Origin 链接自动用 `Intent.ACTION_VIEW` / Custom Tabs 打开；主文档加载失败时切至本地兜底页，支持一键重试与修改 Gate 地址（持久化到 `SharedPreferences`）。
  5. **沉浸式状态栏**：配置 Edge-to-Edge 与状态栏图标深浅跟随主题，配合软键盘 `adjustResize`。
  6. 必跑检查：`.\gradlew.bat assembleDebug`（与可选 `.\gradlew.bat testDebugUnitTest`）通过，`aapt2 dump badging` 核对权限与配置。

## Handoff and reception / 交接与接收

- 分配与授权：频道 `#322` 派发 `C-T02-01`（任务 `#24`），实施授权见 `#316`。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，`develop@1191edf`，包含共享工作区内已审查的 T01 Android 工程与 T03 前端返回钩子。
- 回报位置与渠道：更新本文件「进展与交付」并通过 `message_publish` 向 `@架构` 汇报。
- 接收记录：协同开发已核对分配、基线、前置产物和写入范围，开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：实现、构建及本机检查完成，提交主责审查。
- 交付：
  - 启动时启用 WebView Cookie 接收，`onPause()` / `onStop()` 调用 `flush()`。继续使用 T01 的 Edge-to-Edge、`SystemBars` 与 `adjustResize` 配置。
  - 返回键依次询问 `window.__confluaHandleBack()`、回退 WebView 历史、在根页两秒内再次按下时退出。离线页独立于 Gate 的浏览历史，返回时优先恢复上一页。
  - 从 `SharedPreferences` 加载 Gate HTTPS Origin 并配置 Capacitor 桥，默认 `https://conflua.preflite.cn`。导航按协议、主机与端口判定同源，外部 HTTP(S) 链接通过 `ACTION_VIEW` 打开。
  - 主文档网络、证书或 HTTP 错误时显示随 APK 打包的离线页，支持重试、保存 Gate 地址及恢复默认值。离线页使用独立的 WebView 并禁用网络，原生只接受来自本地页主框架的操作；切换 Origin 时重建 Activity 和 Capacitor 桥。
  - 查验 Capacitor 9 `BridgeWebChromeClient.onShowFileChooser()`，普通图片上传走 Android 系统选择 Intent，按 MIME 类型过滤，多选经 `ClipData` 返回，取消经 `parseResult()` 回传 `null`。继续使用该实现，APK 未新增相机或存储权限。
- 版本和证据：`develop@1191edf` 共享工作区改动。`mobile/android/app/build/outputs/apk/debug/app-debug.apk` 大小为 5,618,120 字节，SHA-256 为 `A32E09D1BB9B0D59ADAC422E9130FD032D64482F4986A96B19542C275FC7B5AC`。
- 检查和验收：
  - `mobile/` 执行 `corepack.cmd pnpm exec cap sync android` 通过。`www/index.html`、同步后的 `assets/public/index.html` 与 APK 内同名资源的 SHA-256 一致。
  - `mobile/android/` 执行 `./gradlew.bat testDebugUnitTest assembleDebug --no-daemon` 通过，`GateUrlPolicyTest` 共 5 项，失败、错误、跳过均为 0。
  - `aapt2 dump badging` 通过，包名 `cn.preflite.conflua`，启动 Activity 为 `cn.preflite.conflua.MainActivity`，minSdk 26，targetSdk 37，无相机或存储权限。
  - `git diff --check -- mobile docs/task/20261206-capacitor-android-app/T02-android-webview-bridge-and-navigation.md` 通过，另逐文件检查未跟踪的 T02 文件。
- 风险与未完成项：当前环境未连接 Android 设备且未安装模拟器。Android 10–15 系统选择器、取消与上传、配对后冷启动 Cookie、外链和返回行为留待 T04 真机复验。
