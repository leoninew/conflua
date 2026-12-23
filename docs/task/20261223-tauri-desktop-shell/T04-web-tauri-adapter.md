# Task / 子任务 T04：web-tauri-adapter

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 2，D03 / D04 / D06）；频道任务不适用。
- 交付目标与验收：
  - 在前置计划建立的 `DesktopShellBridge` 下新增 Tauri 实现，业务组件与现有服务文件无需改动即可在 Tauri 外壳中工作（A01、A06）。
- 可写范围与前置依赖：
  - 可写：`web/src/services/shell/`（新增 `tauriAdapter.ts`、`desktopEvents.ts` 等，调整 `desktopBridge.ts` 的实现选择）、`web/package.json` 与 `web/pnpm-lock.yaml`（新增 `@tauri-apps/api`、`@tauri-apps/plugin-dialog`）、`web/tests/services/shell/`。
  - 不可写：`src/`、`desktop/`、`mobile/`；除 `shell/` 外的 `web/src` 文件原则上不改，确需修改须在交付记录中说明理由。
  - 前置：T01（接口契约）、T03（命令名与注入标记，联调阶段）。修订 2：按计划 C01 以本文档与 T01 路由表、T03 命令清单为契约先行开发，T01 / T03 交付后联调校正。
- 实施步骤与检查入口：
  1. **实现选择**：`getDesktopShellBridge()` 在 `window.__confluaDesktopShell?.kind === "tauri"` 时返回 Tauri 适配器，否则保持 PyWebView 适配器；`onDesktopShellReady` 在 Tauri 下立即（微任务内）回调一次。
  2. **HTTP 能力**：退出、外壳设置、更新、工作区、对话框初始目录走 `/local/desktop/*`，统一附带 `X-Conflua-Desktop-Token`；远程访问走 `/local/remote-access/*`；返回结构映射为现有 `js_api` 的返回结构（如 `{status, path}`、`{status, failures}`），调用方无感知。
  3. **外壳命令**：`exit_app`、`shell_set_unread`、`shell_sync_language` 经 `@tauri-apps/api/core` 的 `invoke` 调用；文件 / 目录选择先请求初始目录，再调用 `@tauri-apps/plugin-dialog` 的 `open`（Windows 文件类型过滤与现有一致）。
  4. **退出联动**：`confirm_exit(closeSessions)` 依次调用关闭会话 / 下线通知接口，存在失败时返回 `partial` 与失败列表（与现有一致），否则调用 `exit_app`；`force_exit` 直接 `exit_app`；`cancel_exit` 调用外壳命令 `cancel_exit`（计划 C03）。
  5. **事件桥**：订阅 `GET /local/desktop/events`（SSE；`EventSource` 无法设置请求头，按计划 C04 使用 `fetch` + `ReadableStream` 解析 `text/event-stream` 并携带 `X-Conflua-Desktop-Token`，令牌不进 URL），按事件名派发与 PyWebView `evaluate_js` 相同的 `window` `CustomEvent`；断线指数退避重连；页面卸载时关闭。
  6. **语言同步**：偏好语言变化时调用 `shell_sync_language`，复用现有偏好变化钩子（如 `stores/preferences.ts` 已有的外壳同步点），仅在 Tauri 下生效。
  7. **测试**：模拟 `window.__TAURI_INTERNALS__` 与 `fetch` / `EventSource`，覆盖实现选择、令牌头、返回结构映射、退出 `partial` 路径、事件派发与重连；三态判定测试补充“Tauri 标记 → desktop”；现有 Web 测试全绿。
  8. **检查**：`cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`；确认浏览器远程与 Android 构建产物在无 Tauri 环境下不执行 Tauri 调用。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `945fe47c`。
- 实际变更与偏差：
  - 新增依赖（`web/package.json`、`web/pnpm-lock.yaml`，按计划 C07 对齐 Rust 外壳版本）：`@tauri-apps/api@^2.12.5`（锁 `2.12.5`，匹配 `tauri ~2.12.7`）、`@tauri-apps/plugin-dialog@^2.8.4`（锁 `2.8.4`，匹配 `tauri-plugin-dialog ~2.8.4`）。
  - 改造 `web/src/services/shell/`：
    - `shellKind.ts`：`DesktopShellMarker` 补充 `token?: string`，新增 `isTauriShell()`、`hasTauriInternals()`、`getTauriDesktopToken()`（仅读 `window.__confluaDesktopShell.token`，符合 C05）。
    - `desktopEvents.ts`（新增）：实现 `SseParser`（支持任意分块、UTF-8、`CRLF` 跨块、注释行 `: connected` / `: ping`、多行 `data:`、`id:`）与 `startDesktopEventStream()`（`fetch` + `ReadableStream` 携带请求头 `X-Conflua-Desktop-Token`，令牌不进 URL，符合 C04）；派发 `conflua-app-update-state` 等 `CustomEvent` 并在收到 `conflua-remote-access-updated`（含 `{}` 与通用 `{event, detail}` 信封）时调用 `window.__confluaRemoteAccessUpdated?.()`；支持指数退避重连、401/403 停重试、`beforeunload`/`pagehide` 自动关闭与单测重置。
    - `tauriAdapter.ts`（新增）：实现完整 `DesktopShellBridge`，`/local/desktop/*` 统一附带 `X-Conflua-Desktop-Token` 同源相对路径请求、远程访问复用 `/local/remote-access/*`（含 `GET /state?refresh=true`）；`@tauri-apps/api/core` 与 `@tauri-apps/plugin-dialog` 全部采用动态 `import()` 并前置 `isTauriShell() && hasTauriInternals()` 守卫，保证浏览器远程 / Android / 无 `__TAURI_INTERNALS__` 环境零 Tauri 调用。
    - `desktopBridge.ts`：`getDesktopShellBridge()` 在 `window.__confluaDesktopShell?.kind === "tauri"` 时启动事件桥并返回 Tauri 适配器，否则保持 PyWebView 适配器；`onDesktopShellReady()` 在 Tauri 下于微任务内回调一次（支持退订取消）；导出 `syncDesktopShellLanguage()`。
  - **额外最小化修改（说明理由）**：`web/src/stores/preferences.ts`（+3 行）在 `apply()` 的 `localBackend` 与 `isLocalTarget()` 分支调用 `void syncDesktopShellLanguage(preferences.resolvedLanguage)`，复用现有偏好更新入口，避免在 `reset()` 或 Android 分支误触发，且仅在 Tauri 运行时生效并带去重。
  - **按 T01 真实契约与初审意见（消息 #24 / #25 / #31 / #34）校正**：
    - `GET /local/desktop/shell` 超集仅映射 `{ trayAvailable, closeBehavior, platform }`。
    - `confirm_exit` 严格对齐 `DesktopExitBridge.confirm_exit`：`closeSessions=true` 仅调用 `POST /local/desktop/exit/close-sessions`（有失败或 `status === "partial"` 返回 `{ status: "partial", failures }` 不退出，无失败直接 `invoke("exit_app")`、**不调用 `notify-offline`**）；`closeSessions=false` 调用 `POST /local/desktop/exit/notify-offline` 后 `invoke("exit_app")`；`force_exit()` 直接 `exit_app`；`cancel_exit()` 调外壳命令 `cancel_exit` 并返回 `{ status: "cancelled" }`；全程不调用 `POST /local/desktop/shutdown`（由外壳 `exit_app` 调用）。已核对 `window.__confluaRequestDesktopExit` 现有契约在 Tauri 下直接可用。
    - `update/check` 传 `{"manual": bool}`，其余更新路由不带请求体。
    - `POST /local/desktop/dialog/initial-directory` 请求体为 `{"initialPath": "...", "resolveCommand": bool}`，响应解析 `{"path": "..."}`，文件选择传 `resolveCommand: true` 并在 Windows 下附带可执行文件过滤规则。
    - `fetchJson` 错误解析同时支持统一 HTTP 错误契约 `{ code, error, requestId }` 与 `{ detail }` / `{ message }`（经真实 sidecar 403 实测校正）。
  - 新增/扩展测试：`web/tests/services/shell/shellKind.test.ts`（4 用例）、`tauriAdapter.test.ts`（6 用例，含 `closeSessions=true` 不请求 `notify-offline` 与 403 `{ error }` 解析）、`desktopEvents.test.ts`（4 用例）；现有 178 个测试文件零修改。
  - 未触碰 `src/`、`desktop/`、`mobile/`；未执行 `git commit`。
- 检查结果：
  - **真实 sidecar HTTP + SSE 联调**（隔离临时 `USERPROFILE`，`uv run --locked --no-sync conflua desktop-host --shell tauri --parent-pid <pid>`，精确子进程 PID `43652`，不打印令牌，完成后经 `/local/desktop/shutdown` 优雅退出、退出码 `0`）：
    - 缺令牌 `GET /local/desktop/shell` → `403`（`{"code":"forbidden","error":"Desktop token is missing or invalid.","requestId":"..."}`）。
    - SSE 查询参数带令牌 `GET /local/desktop/events?token=...` → `403`（C04 拦截生效）。
    - `GET /local/desktop/shell` → `200`，包含预期超集字段（`backgroundColor`、`closeBehavior`、`language`、`messages`、`platform`、`trayAvailable`）。
    - `PUT /local/desktop/shell/close-behavior`（`{"behavior":"exit"}`）→ `200`，返回 `{"trayAvailable":true,"closeBehavior":"exit","platform":"win32"}`。
    - `POST /local/desktop/dialog/initial-directory`（`{"initialPath":"","resolveCommand":false}`）→ `200`，返回 `{"path":"..."}`。
    - `GET /local/desktop/update/state` → `200`（`platform: "desktop"`、`status: "idle"`）；`GET /local/desktop/exit/active-sessions` → `200`（`count: 0`）。
    - `GET /local/desktop/events`（仅请求头带令牌）→ `200`，`Content-Type: text/event-stream; charset=utf-8`，首帧收到 `: connected\n\n`。
    - `POST /local/desktop/shutdown`（`{"notifyOffline":false}`）→ `200`（`{"status":"stopping"}`），sidecar 退出码 `0`。
    - **实测发现（跨端提醒）**：`GET /local/remote-access/state?refresh=true` 在 `desktop-host --shell tauri` 下返回 **`404`**（排查 `LocalApiServer.start()` 调用 `build_app()` 时未传 `enable_local_remote_access=True`，未挂载 `local_remote_access_router`；属于后端侧，已同步主责）。
  - **全量 Web 门禁**（`cd web && corepack pnpm lint && corepack pnpm format && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`）：全部通过（退出码 0）：
    - `eslint .`：0 错
    - `prettier --check .`：`All matched files use Prettier code style!`
    - `vue-tsc --build`：0 错
    - `vitest run`：**181 passed (181) / 1171 passed (1171)**
    - `vite build --mode prod`：`✓ 3299 modules transformed`，动态 Tauri 模块独立拆包（`core-DV6XEvTN.js` 0.10 kB、`index-DVcdMhBM.js` 0.20 kB），`✓ built in 8.34s`。
- 风险与阻塞：
  - 后端 `desktop-host` 模式当前未挂载 `/local/remote-access/*`（实测 `404`），需后端在 T8/T12 前开启 `enable_local_remote_access=True`（否则 Tauri 下的远程访问设置页会报 404）；前端适配器本身无阻塞。
  - Tauri 原生 `invoke` 与文件对话框留待外壳 T9 交付后在 T12 端到端联调；既有 Vite 主 chunk > 500 kB 提示与本轮无关。
