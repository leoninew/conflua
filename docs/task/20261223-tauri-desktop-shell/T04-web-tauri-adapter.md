# Task / 子任务 T04：web-tauri-adapter

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 1，D03 / D04 / D06）；频道任务不适用。
- 交付目标与验收：
  - 在前置计划建立的 `DesktopShellBridge` 下新增 Tauri 实现，业务组件与现有服务文件无需改动即可在 Tauri 外壳中工作（A01、A06）。
- 可写范围与前置依赖：
  - 可写：`web/src/services/shell/`（新增 `tauriAdapter.ts`、`desktopEvents.ts` 等，调整 `desktopBridge.ts` 的实现选择）、`web/package.json` 与 `web/pnpm-lock.yaml`（新增 `@tauri-apps/api`、`@tauri-apps/plugin-dialog`）、`web/tests/services/shell/`。
  - 不可写：`src/`、`desktop/`、`mobile/`；除 `shell/` 外的 `web/src` 文件原则上不改，确需修改须在交付记录中说明理由。
  - 前置：T01（接口契约）、T03（命令名与注入标记，联调阶段）。
- 实施步骤与检查入口：
  1. **实现选择**：`getDesktopShellBridge()` 在 `window.__confluaDesktopShell?.kind === "tauri"` 时返回 Tauri 适配器，否则保持 PyWebView 适配器；`onDesktopShellReady` 在 Tauri 下立即（微任务内）回调一次。
  2. **HTTP 能力**：退出、外壳设置、更新、工作区、对话框初始目录走 `/local/desktop/*`，统一附带 `X-Conflua-Desktop-Token`；远程访问走 `/local/remote-access/*`；返回结构映射为现有 `js_api` 的返回结构（如 `{status, path}`、`{status, failures}`），调用方无感知。
  3. **外壳命令**：`exit_app`、`shell_set_unread`、`shell_sync_language` 经 `@tauri-apps/api/core` 的 `invoke` 调用；文件 / 目录选择先请求初始目录，再调用 `@tauri-apps/plugin-dialog` 的 `open`（Windows 文件类型过滤与现有一致）。
  4. **退出联动**：`confirm_exit(closeSessions)` 依次调用关闭会话 / 下线通知接口，存在失败时返回 `partial` 与失败列表（与现有一致），否则调用 `exit_app`；`force_exit` 直接 `exit_app`；`cancel_exit` 通知外壳取消（命令或本地状态，按 T03 约定）。
  5. **事件桥**：订阅 `GET /local/desktop/events`（SSE，携带令牌），按事件名派发与 PyWebView `evaluate_js` 相同的 `window` `CustomEvent`；断线指数退避重连；页面卸载时关闭。
  6. **语言同步**：偏好语言变化时调用 `shell_sync_language`，复用现有偏好变化钩子（如 `stores/preferences.ts` 已有的外壳同步点），仅在 Tauri 下生效。
  7. **测试**：模拟 `window.__TAURI_INTERNALS__` 与 `fetch` / `EventSource`，覆盖实现选择、令牌头、返回结构映射、退出 `partial` 路径、事件派发与重连；三态判定测试补充“Tauri 标记 → desktop”；现有 Web 测试全绿。
  8. **检查**：`cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`；确认浏览器远程与 Android 构建产物在无 Tauri 环境下不执行 Tauri 调用。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
