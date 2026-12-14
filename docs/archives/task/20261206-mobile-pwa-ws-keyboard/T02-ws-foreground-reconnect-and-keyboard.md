# Task / 子任务 T02：ws-foreground-reconnect-and-keyboard

最后修改时间: 2026-12-06 11:53:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-mobile-pwa-ws-keyboard.md`、`docs/plan/20261206-mobile-pwa-ws-keyboard.md`（T02 / 频道任务 `#19`，方案修订 `r1`）
- 交付与验收：完成前台切回 WS 秒重连与半开探活，以及移动端软键盘前置加固（对应 `A03`、`A04`）。
- 工作范围与直接依赖：
  - **可写文件（与 T01 严格互斥）**：
    - `web/src/services/roomEvents.ts`、`web/src/services/roomEvents.test.ts`（新建或补充）
    - `web/src/composables/useVisualViewport.ts`、`web/src/composables/useVisualViewport.test.ts`
    - `web/src/App.vue`
    - `web/src/domains/room/SkillMessageEditor.vue`
    - `web/src/domains/room/MessageTimeline.vue`（及对应单测如 `MessageTimeline.test.ts`）
    - `web/src/domains/room/room.css`
  - **禁止修改**：`web/index.html`、`web/public/*`、`web/src/style.css`、`web/src/theme/*`、`web/src/main.ts`、`gate/*`、`.env.dev`。
- 技术方案与检查：
  1. **`roomEvents.ts` 前台秒重连 + 半开探活**：
     - 给 `active.onopen`、`active.onclose`、`active.onerror` 加上 `currentGeneration === generation` 守卫，避免主动断开旧 socket 时误触发 `reconnect()` 或过时状态更新。
     - 追踪 `lastServerActivityAt`（`onopen` 及每次 `onmessage` 更新；后端 `events.py` 每 1s 推一帧）与 `hiddenAt`（`document.visibilityState === "hidden"` 记录）。
     - 监听 `document.visibilitychange`（变为 `visible`）、`window.pageshow`（`event.persisted`）与 `window.online`：
       - 若处于重连退避（`timer` 存在）或 `socket?.readyState !== WebSocket.OPEN`，立即清定时器并 0ms 调 `connect(true)`；
       - 若看似 `OPEN`，但 `hiddenAt` 超过 `3000ms` 或 `now - lastServerActivityAt > 3000ms`，递增 `generation`、关闭旧 socket 并 0ms 调 `connect(true)`（先 `fetchRoomEvents` 补齐事件，再建新 WS）。
     - 前台可见时轻量看门狗（每 3s 检查，连续 `> 6000ms` 无服务端帧且 socket 为 `OPEN` 则主动替换并 `connect(true)`）；`stop()` 清理所有 listener、interval 与 timer。
     - 补充 `roomEvents.test.ts` 覆盖上述核心场景与防幽灵回调。
  2. **软键盘视口与防缩放**：
     - `useVisualViewport.ts` 同步更新 `--app-viewport-height` 与 `--app-viewport-offset-top`（`Math.max(0, Math.round(viewport.offsetTop))px`），`onScopeDispose` 清理两者；更新 `useVisualViewport.test.ts`。
     - `App.vue` 为 `.app-shell` 补 `overflow: hidden` 并使用 `--app-viewport-offset-top`（不使用 `transform`，避免破坏子级 `position: fixed` 弹窗/抽屉）。
     - `SkillMessageEditor.vue` 与 `room.css` 在 `@media (max-width: 720px)` 下将编辑器与搜索输入框字号提到 `16px`。
  3. **键盘弹起保持消息流贴底**：
     - `MessageTimeline.vue` 记录滚动贴底状态，并通过 `ResizeObserver`（检查环境支持）在容器高度缩小且原本处于贴底状态时自动 `scrollToEnd()`。
  4. 必跑检查：`web/` 下相关 vitest、`typecheck`、`lint`、`format`。

## Handoff and reception / 交接与接收

- 分配与授权：权威登记见总计划，分配编号 `A-T02-01`，执行者 `主力开发（0SEAVHA34030F）`，授权来自频道 `0SDZVDPWM030V` `#244` / `#245`。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@aa71201`。
- 回报位置与渠道：更新本文件「进展与交付」章节，并通过 `message_publish` 在频道 `0SDZVDPWM030V` 定向汇报 `@架构`。
- 接收记录：已由 `主力开发（0SEAVHA34030F）` 接收并完成实施（分配编号 `A-T02-01`，频道任务 `#19`，基线 `develop@aa71201`），严格遵守与 T01 互斥的可写文件边界，未创建 `git commit` / `push`。

## Progress and submission / 进展与交付

- 进展与阻塞：T02 全部编码与自测已完成；仅 `pnpm run typecheck` 在并行的 T01 文件 `web/tests/services/pwa.test.ts(15,22)` 报 `Property 'toHaveBeenCalledExactlyOnceWith' does not exist`，T02 自身改动文件零报错（按互斥边界未改动 T01 文件）。
- 交付：
  1. **前台切回 WS 秒重连与半开探活**（`web/src/services/roomEvents.ts`、`web/tests/services/roomEvents.test.ts`）：
     - 为 `active.onopen` / `active.onmessage` / `active.onclose` / `active.onerror` 以及 `connect(recover)` 补齐 `currentGeneration === generation` 守卫，彻底消除替换旧 socket 后的幽灵回调；
     - 追踪 `lastServerActivityAt`（`onopen` 及每次 `onmessage` 更新）与 `hiddenAt`（`document.visibilityState === "hidden"` 记录）；
     - 监听 `document.visibilitychange`（`visible`）、`window.pageshow`（`event.persisted`）与 `window.online`：处于重连退避或非 `OPEN` 时清理退避定时器并在 `0ms` 调 `connect(true)`；看似 `OPEN` 但后台驻留 `>= 3000ms` 或距上次服务端帧 `> 3000ms` 时递增 `generation`、关闭旧 socket 并 `0ms` 调 `connect(true)`；
     - 新增前台可见轻量探活看门狗（每 `3000ms` 检查，`OPEN` 且超过 `6000ms` 无服务端帧主动替换重连）；`stop()` 清理全部事件监听、看门狗 `interval` 与重连 `timer`。
  2. **软键盘视口与防缩放**（`web/src/composables/useVisualViewport.ts`、`web/tests/composables/useVisualViewport.test.ts`、`web/src/App.vue`、`web/src/domains/room/SkillMessageEditor.vue`、`web/src/domains/room/room.css`）：
     - `useVisualViewport.ts` 同步维护 `--app-viewport-height` 与 `--app-viewport-offset-top`（`Math.max(0, Math.round(viewport.offsetTop ?? 0))px`），`onScopeDispose` 清理两个属性与监听；
     - `App.vue` 为 `.app-shell` 增加 `margin-top: var(--app-viewport-offset-top, 0px)` 与 `overflow: hidden`（未使用 `transform`，保持子级 `position: fixed` 弹窗/抽屉正常）；
     - `@media (max-width: 720px)` 下将 `SkillMessageEditor.vue` `.tiptap` 编辑器与 `room.css` `.conversation-search .app-input-control` 字号提至 `16px`。
  3. **高度缩小时贴底保持**（`web/src/domains/room/useTimelineStickyBottom.ts`、`web/src/domains/room/MessageTimeline.vue`、`web/tests/domains/room/MessageTimeline.test.ts`）：
     - 新增 `useTimelineStickyBottom` 跟踪滚动贴底状态并在 `@scroll`、程序化滚底/恢复/定位时同步；通过 `ResizeObserver`（已做环境判空，且忽略切 Tab 隐藏 `clientHeight <= 0`）在容器高度缩小且原本贴底时保持 `scrollToEnd()`。
- 版本和证据：
  - 修改/新增文件：`web/src/services/roomEvents.ts`、`web/tests/services/roomEvents.test.ts`、`web/src/composables/useVisualViewport.ts`、`web/tests/composables/useVisualViewport.test.ts`、`web/src/App.vue`、`web/src/domains/room/SkillMessageEditor.vue`、`web/src/domains/room/room.css`、`web/src/domains/room/useTimelineStickyBottom.ts`（新增）、`web/src/domains/room/MessageTimeline.vue`、`web/tests/domains/room/MessageTimeline.test.ts`（新增）、`docs/task/20261206-mobile-pwa-ws-keyboard/T02-ws-foreground-reconnect-and-keyboard.md`。
- 检查和验收（最后一次代码修改后实跑）：
  - `git diff --check -- web/src web/tests docs/task/20261206-mobile-pwa-ws-keyboard/T02-ws-foreground-reconnect-and-keyboard.md`：通过（0 问题）。
  - `corepack.cmd pnpm exec prettier --check`（T02 10 个源码与测试文件）：`All matched files use Prettier code style!`。
  - `corepack.cmd pnpm exec eslint`（T02 9 个 TS/Vue 文件）：通过（0 errors / 0 warnings）。
  - `corepack.cmd pnpm exec vitest run tests/services/roomEvents.test.ts tests/composables/useVisualViewport.test.ts tests/domains/room/MessageTimeline.test.ts`：通过（`Test Files 3 passed (3)`，`Tests 13 passed (13)`）。
  - `corepack.cmd pnpm run typecheck`（`vue-tsc --build`）：T02 全部文件零报错；整体因 T01 的 `tests/services/pwa.test.ts(15,22)` 存在 `toHaveBeenCalledExactlyOnceWith` 类型缺失（Vitest 2.1 类型未包含该方法）返回 exit code 1。
- 风险与未完成项：等待 `@架构` 协调 T01 修复 `tests/services/pwa.test.ts` 类型后统一复跑全仓 `typecheck` 并交由 T03 验收。
