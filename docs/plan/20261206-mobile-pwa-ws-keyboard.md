# Plan / 计划：mobile-pwa-ws-keyboard

最后修改时间: 2026-12-06 12:16:40

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261206-mobile-pwa-ws-keyboard.md`（Accepted）
- 已确认范围：PWA 主屏全屏壳 + Gate 静态托管头、前台切回 WS 秒重连、Android 主力软键盘前置加固、独立自动化验收与真机实测清单。
- 验收编号：`A01`–`A05`。

## Technical decisions / 技术设计与决策

1. **PWA 路径与多环境兼容（Vite dev `/`、本地 FastAPI `/static/`、Gate `/` + `/static/`）**：
   - `web/index.html` 使用 `%BASE_URL%manifest.webmanifest`、`%BASE_URL%apple-touch-icon.png` 引用。
   - `web/public/manifest.webmanifest` 内图标使用相对路径（`icon-192.png`、`icon-512.png`、`icon-maskable-512.png`），在 `/` 与 `/static/` 下均可正确解析；`id: "/"`、`start_url: "/"`、`scope: "/"`、`display: "standalone"` 配合现有 `router/index.ts`（访问 `/` 自动恢复上次 `instanceId` 或进入 `/remote`）。
   - 图标从 `assets/conflua.png`（1024×1024）高质量缩放生成；`icon-maskable-512.png` 留出安全内边距（约 80% 居中主体 + 纯色背景）适配 Android 自适应图标裁切。
   - Service Worker `web/public/sw.js` 仅包含 `install`（`skipWaiting()`）与 `activate`（`clients.claim()`），不缓存任何接口或页面；前端 `web/src/services/pwa.ts` 仅在 `!isDesktopNative()` 且 `window.isSecureContext` 且支持 `navigator.serviceWorker` 时尝试 `navigator.serviceWorker.register("/sw.js", { scope: "/" })`（静默忽略本地 `/static/` 无根路径时的注册失败，确保 Gate HTTPS 正常生效）。
2. **Gate 静态托管头（`gate/internal/static/static.go`）**：
   - `rel == "index.html" || rel == "sw.js" || rel == "manifest.webmanifest"` 统一返回 `Cache-Control: no-cache`。
   - `.webmanifest` 显式补齐 `Content-Type: application/manifest+json; charset=utf-8`，避免精简容器缺少 MIME 映射。
3. **主题色与顶部安全区**：
   - 首屏内联脚本与 `web/src/theme/index.ts` 统一维护 `<meta name="theme-color">`（亮色 `#ffffff`、暗色 `#171b21`，与 `--card` 顶栏色一致）。
   - `web/src/style.css` 移动端 `.app-header` 增加 `padding-top: env(safe-area-inset-top)` 与对应最小高度，保证全屏 standalone 模式不被状态栏/刘海压住。
4. **前台切回 WS 秒重连（`web/src/services/roomEvents.ts`）**：
   - 利用后端 `src/conflua/interfaces/http/events.py` 每秒主动推送一帧的特性，无需改动后端。
   - 为 `active.onopen` / `active.onclose` / `active.onerror` 补齐 `currentGeneration === generation` 守卫，彻底消除替换旧 socket 时的幽灵回调。
   - 监听 `document.visibilitychange`、`window.pageshow`（`event.persisted`）与 `window.online`：
     - 处于重连退避或 socket 非 `OPEN` 时，0ms 取消退避并触发 `connect(true)`；
     - socket 为 `OPEN` 但后台驻留 `>= 3000ms` 或距上次服务端活动 `> 3000ms` 时，推进 `generation`、关闭旧 socket 并 0ms 触发 `connect(true)`。
   - 前台可见时每 3s 轮询检查一次，若 socket 为 `OPEN` 且距上次收到帧 `> 6000ms`，主动替换重连，兜底弱网/切网假死。
5. **Android 主力软键盘前置加固**：
   - `web/index.html` viewport meta 增加 `interactive-widget=resizes-content`，让 Android Chrome 弹键盘直接流畅重算布局视口。
   - `useVisualViewport.ts` 同步写入 `--app-viewport-height` 与 `--app-viewport-offset-top` 兜底不支持 `interactive-widget` 的浏览器与 iOS。
   - `App.vue` 锁定 `.app-shell` 溢出并尊重 `--app-viewport-offset-top`（不使用 `transform`，避免破坏子级 `position: fixed` 抽屉/弹窗）。
   - 移动端 `<=720px` 将消息编辑器与搜索输入框字号提升到 `16px`。
   - `MessageTimeline.vue` 跟踪贴底状态并结合 `ResizeObserver` 在容器高度缩小时自动保持滚底。

## Implementation steps / 实施步骤

1. **T01（并行，#18）**：完成 PWA 图标、`manifest.webmanifest`、`sw.js`、`index.html`、`theme/index.ts`、`services/pwa.ts`、`main.ts`、`style.css` 与 `gate/internal/static/static.go` 及单测。
2. **T02（并行，#19）**：完成 `roomEvents.ts`（+单测）、`useVisualViewport.ts`（+单测）、`App.vue`、`SkillMessageEditor.vue`、`MessageTimeline.vue`、`room.css` 及单测。
3. **T03（合流验收，#20）**：依赖 T01 与 T02，独立审查全部 diff，实跑 `web` 与 `gate` 全量检查，完善 `docs/verification/20261206-mobile-pwa-ws-keyboard.md` 与 Android 真机 5 分钟实测清单。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1`，`D:\SourceCodes\mywork\conflua`（基线 `develop@aa71201`），主责 `架构（0SDZVJ3KM00S2）`
- 阶段授权：频道 `0SDZVDPWM030V` 用户 `#242` / `#244` / `#245`（Intent → Plan → Implementation → Verification 连续推进，不擅自提交/推送）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261206-mobile-pwa-ws-keyboard/T01-pwa-shell-and-gate-headers.md` | 无（基线 `develop@aa71201`） | PWA 图标/manifest/sw/theme-color/安全区 + Gate 静态头及单测（A01, A02） |
| T02 | `docs/task/20261206-mobile-pwa-ws-keyboard/T02-ws-foreground-reconnect-and-keyboard.md` | 无（基线 `develop@aa71201`） | WS 前后台秒重连与探活 + 软键盘视口/16px/贴底及单测（A03, A04） |
| T03 | 频道任务 `#20` + `docs/verification/20261206-mobile-pwa-ws-keyboard.md` | T01 (`#18`), T02 (`#19`) | 独立 diff 审查 + `web`/`gate` 全量门禁 + 真机实测清单（A01–A05） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | done (#18) | 协同开发 (`0SEAVHB9M0308`) | A-T01-01 | `develop@aa71201` 共享工作区 | 主责已审 diff 通过（合流顺手将 `apple-mobile-web-app-status-bar-style` 调为 `default` 避免 iOS 浅色模式状态栏字白底白） |
| T02 | done (#19) | 主力开发 (`0SEAVHA34030F`) | A-T02-01 | `develop@aa71201` 共享工作区 | 主责已审 diff 通过（合流顺手补充 `online` / `pageshow(persisted)` 强制 `force=true` 秒替换及对应单测） |
| T03 | done (#20) | 测试 (`0SEAVHCFG02MF`) | A-T03-01 | `develop@aa71201` 合流工作区 | A01–A05 全部通过复验（`#254`，含真实 Go Gate + Chrome 390×844 几何与抽屉复核），详见 `docs/verification/20261206-mobile-pwa-ws-keyboard.md` |

- 集成顺序与责任：T01、T02、T03 全部闭环，所有本地自动化门禁与真实浏览器模拟检查均通过；Android 真机 5 分钟实测留待 HTTPS Gate 部署后执行。
- 分配历史：
  - `2026-12-06 11:46` 创建频道任务 `#18`（T01）、`#19`（T02）、`#20`（T03）并建立 SpecFlow 文档。
  - `2026-12-06 11:47` 派发 T01（`#246` → `@协同开发`）与 T02（`#247` → `@主力开发`）。
  - `2026-12-06 11:53` 收到 T02 交付（`#249`）；`11:59` 收到 T01 交付（`#250`）；主责完成合流审查与两处细节加固。
  - `2026-12-06 12:01` 标记 `#18`、`#19` 为 `done`，派发 T03（`#20` → `@测试`）执行独立验收。
  - `2026-12-06 12:06` 收到 T03 阻塞回报（`#252`，A04 外层滚动）；`12:08` 主责完成 `style.css` + `App.vue` 修复与 `web/dist` 重建并派发复验（`#253`）。
  - `2026-12-06 12:16` 收到 T03 复验通过回报（`#254`），`#20` 标记 `done`，全轮闭环待用户授权提交与部署实测。

## Checks and review / 检查与审查记录

- 前端检查：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。
- Gate 检查：`gate/` 下 `go test ./...`。
- 卫生检查：`git diff --check -- web gate docs`（排除本地 `.env.dev`）。
