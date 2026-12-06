# Task / 子任务 T01：pwa-shell-and-gate-headers

最后修改时间: 2026-12-06 11:56:39

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-mobile-pwa-ws-keyboard.md`、`docs/plan/20261206-mobile-pwa-ws-keyboard.md`（T01 / 频道任务 `#18`，方案修订 `r1`）
- 交付与验收：完成 PWA 主屏全屏壳、Android 自适应图标、状态栏主题色同步、顶栏顶部安全区与 Gate 静态托管头（对应 `A01`、`A02`）。
- 工作范围与直接依赖：
  - **可写文件（与 T02 严格互斥）**：
    - `web/public/icon-192.png`、`web/public/icon-512.png`、`web/public/icon-maskable-512.png`、`web/public/apple-touch-icon.png`（基于 `assets/conflua.png` 生成）
    - `web/public/manifest.webmanifest`
    - `web/public/sw.js`
    - `web/index.html`
    - `web/src/theme/index.ts`（及现有 theme 单测如 `web/src/theme/index.test.ts`）
    - `web/src/services/pwa.ts`（及对应单测 `web/src/services/pwa.test.ts`）
    - `web/src/main.ts`
    - `web/src/style.css`（仅移动端 `.app-header` 顶部安全区 `safe-area-inset-top`，勿改其他全局布局）
    - `gate/internal/static/static.go`、`gate/internal/static/static_test.go`
  - **禁止修改**：`web/src/services/roomEvents.ts`、`web/src/composables/useVisualViewport.ts`、`web/src/App.vue`、`web/src/domains/room/*`、`.env.dev`。
- 技术方案与检查：
  1. 用 Python Pillow（或可用图像库）从 `assets/conflua.png`（1024×1024）生成上述 4 张 PNG，`icon-maskable-512.png` 预留 ~20% 安全边距加纯色背景以适配 Android maskable 裁切。
  2. `manifest.webmanifest` 使用相对图标路径、`id: "/"`、`start_url: "/"`、`scope: "/"`、`display: "standalone"`。
  3. `sw.js` 极简透传（`install` 调 `skipWaiting()`，`activate` 调 `clients.claim()`，零缓存任何 API/WS/静态资源）；`pwa.ts` 仅在 `!isDesktopNative() && window.isSecureContext && "serviceWorker" in navigator` 时注册 `/sw.js`（`scope: "/"`），异常静默兜底。
  4. `index.html` viewport 增加 `interactive-widget=resizes-content`，加入 `manifest`、`apple-touch-icon`、`mobile-web-app-capable`、`apple-mobile-web-app-capable`、`apple-mobile-web-app-status-bar-style`、`theme-color` 并在首屏内联脚本及 `theme/index.ts` 中同步亮/暗色值（亮 `#ffffff`、暗 `#171b21`）。
  5. `gate/internal/static/static.go` 对 `sw.js` 与 `manifest.webmanifest` 设 `Cache-Control: no-cache`，对 `.webmanifest` 显式设置 `Content-Type: application/manifest+json; charset=utf-8`，并补充 `static_test.go`。
  6. 必跑检查：`gate/` 下 `go test ./...`；`web/` 下相关 vitest、`typecheck`、`lint`、`build` 验证 dist 含 manifest/sw/icons。

## Handoff and reception / 交接与接收

- 分配与授权：权威登记见总计划，分配编号 `A-T01-01`，执行者 `协同开发（0SEAVHB9M0308）`，授权来自频道 `0SDZVDPWM030V` `#244` / `#245`。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@aa71201`。
- 回报位置与渠道：更新本文件「进展与交付」章节，并通过 `message_publish` 在频道 `0SDZVDPWM030V` 定向汇报 `@架构`。
- 接收记录：2026-12-06 11:48 收到频道 `#246` 派发，已核对分配编号、`develop@aa71201` 与可写范围，频道任务 `#18` 已进入 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：T01 实现和自检已完成，待合流验收。
- 交付：增加 standalone manifest、4 张应用图标和仅处理安装及激活的 Service Worker。安全浏览器上下文注册根路径 `/sw.js`，请求由浏览器直接处理。首屏及运行时同步主题色，移动顶栏计入顶部安全区。Gate 在根路径与 `/static/` 为工作线程和清单返回 `Cache-Control: no-cache`，清单使用 `application/manifest+json; charset=utf-8`。
- 版本和证据：交付位于 `develop@aa71201` 上的共享工作区。已核对 `web/dist` 中 6 个 PWA 产物与来源逐字节一致。Android 图标使用纯蓝底，前景缩放后居中放置，两侧各预留 51 px。Apple touch 图标为 180×180。
- 检查和验收：`gate/` 下 `go test ./...` 的 8 个包通过，包含根路径与 `/static/` 的 PWA `GET` 和 `HEAD` 响应头测试。`web/` 下 `corepack.cmd pnpm run test tests/services/pwa.test.ts tests/theme.test.ts` 通过 2 个文件、13 项测试。`corepack.cmd pnpm run typecheck`、`lint`、`build`、改动前端文件的 Prettier 检查和 `git diff --check` 均通过。
- 风险与未完成项：Vite 构建输出应用入口 chunk 超过 500 kB 的提示。主屏安装、系统状态栏和 Android 真机软键盘效果由 T03 合流验收。
