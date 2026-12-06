# Intent / 意图：mobile-pwa-ws-keyboard

最后修改时间: 2026-12-06 11:46:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：用户在手机（主力为 Android，兼顾 iOS 兼容）通过 HTTPS Public Gate 长期使用 Conflua 远程协作。
- **问题**：
  1. 手机浏览器访问仍有地址栏占用视口，缺少独立主屏 PWA 体验（图标、全屏 standalone、状态栏主题色与顶部安全区）。
  2. 手机锁屏或切到其他 App 返回后，移动端 OS 冻结 TCP socket 导致 WebSocket 处于半开/假连接状态，或者卡在重连退避里，无法秒级恢复并补齐消息。
  3. 真机软键盘弹起时，存在视口重算抖动、输入字号小于 16px 触发缩放、键盘遮挡消息流底部最新消息等风险。
- **目标**：以最小、零 API 缓存污染的方式完成 **PWA 主屏全屏壳 + 前台切回 WS 秒重连 + 软键盘前置加固**，并输出面向 Android 主力的 5 分钟真机实测清单。
- **约束**：
  - 不引入 Workbox 等重型 PWA 框架；Service Worker **严格禁止**缓存 `/api/*`、`/gate/*`、`/local/*` 或 WebSocket，防止多 PC 实例（`?instance=`）串数据或认证状态过期。
  - 仅在非桌面原生壳（`!isDesktopNative()`）的安全上下文中注册 `/sw.js`，不影响桌面 WebView 壳。
  - 不改动本机 `.env.dev`、不擅自提交或推送。

## Scope / 范围

- **本轮交付**：
  1. PWA 图标资产（192/512/maskable-512/apple-touch-icon）、`manifest.webmanifest`、极简透传 `sw.js`、`index.html` 元信息与 `interactive-widget=resizes-content`、状态栏 `theme-color` 跟随亮暗主题同步、移动端顶栏顶部安全区，以及 Gate 静态托管的 `no-cache` 与 `.webmanifest` MIME 头。
  2. `roomEvents.ts` 的 `generation` 守卫、前后台切回（`visibilitychange` / `pageshow` / `online`）0ms 重连与半开替换、前台 6s 无帧探活看门狗及单元测试。
  3. 软键盘前置加固：`useVisualViewport` 增加 `--app-viewport-offset-top`、`App.vue` 防外层滚动与偏移溢出、移动端 `<=720px` 输入框/搜索框 16px、`MessageTimeline.vue` 缩高时保持贴底。
  4. 自动化静态与单测独立验收 + Android 真机 5 分钟实测验收清单。
- **边界外**：离线只读缓存、Web Push 推送通知、原生移动端封装 App、Gate 云端部署操作（交付后由用户按需部署并执行真机实测）。

## Acceptance criteria / 验收标准

- A01：Web 构建产物与 Gate 静态服务正确输出 `manifest.webmanifest`（`display: "standalone"`、`start_url: "/"`、`scope: "/"`、含 192/512/maskable 图标）、`sw.js` 与图标资产；Gate 对 `manifest.webmanifest` 和 `sw.js` 返回 `Cache-Control: no-cache`，并对 `.webmanifest` 返回 `application/manifest+json`。
- A02：`index.html` 启用 `interactive-widget=resizes-content`、`manifest`、`apple-touch-icon` 与 `theme-color`；首屏脚本与运行时主题切换（`web/src/theme/index.ts`）同步更新 `<meta name="theme-color">`；非桌面安全上下文注册 `/sw.js` 且不缓存 API/WS；移动端 `.app-header` 补齐 `safe-area-inset-top`。
- A03：`roomEvents.ts` 在页面从后台切回前台（后台驻留 `>= 3s` 或距上次收到服务端帧 `> 3s`）、处于重连退避或触发 `online` / `pageshow(persisted)` 时，取消退避并干净替换旧 socket 立即执行 `connect(true)`（先 `fetchRoomEvents` 补齐再建新 WS），且旧 socket 关闭不触发幽灵重连；前台可见状态下连续 `> 6s` 未收到服务端帧自动触发重连；`stop()` 清理全部监听与定时器，且有对应单元测试覆盖。
- A04：`useVisualViewport.ts` 同步维护 `--app-viewport-height` 与 `--app-viewport-offset-top` 并有单测；`App.vue` 不产生外层滚动且不破坏 `position: fixed` 浮层；移动端 `<=720px` 编辑器与搜索框字号为 `16px`；`MessageTimeline.vue` 在原本贴底状态下因视口缩高（如软键盘弹起）自动保持滚底。
- A05：全量质量门禁（`web`: `format`/`lint`/`typecheck`/`vitest`；`gate`: `go test ./...`；`git diff --check`）通过；形成独立验收记录与 Android 真机 5 分钟实测清单。

## Workload and decomposition / 工作量与拆分

- 拆分为 2 个零文件冲突的并行实现子任务（T01 PWA 与 Gate 静态头、T02 WS 秒重连与软键盘加固）与 1 个独立验收任务（T03，依赖 T01 与 T02），通过 Conflua 频道任务 `#18`、`#19`、`#20` 协同推进。

## Questions and decisions / 未决问题与决定

- Q1（主测平台）：用户 `#244` 确认「主要是 Android」，因此新增 `interactive-widget=resizes-content` 与 `maskable` 512px 图标作为 Android 一等支持，同时保留 iOS `apple-touch-icon` / `offsetTop` 兼容。
- Q2（Service Worker 策略）：采用极简安装态透传 `sw.js`（`skipWaiting()` + `clients.claim()`，零缓存），规避多 PC 实例 `?instance=` 路由缓存污染。

## Risks and review / 风险与审查记录

- **授权来源**：频道 `0SDZVDPWM030V` 用户 `#242`（提出需求）、`#244`（确认 Android 主力）、`#245`（授权按 SpecFlow + Lead 记录、拆分、派发并验收）。
- **剩余风险**：真机 Android 主屏 WebAPK 安装、锁屏 30s 切回与搜狗/Gboard 中文 IME 组合输入发送需在部署到 HTTPS Gate 后由真机实测确认。
