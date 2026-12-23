# Task / 子任务 T02：web-shell-adapter

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-desktop-shell-source-layout.md)、[计划](../../plan/20261223-desktop-shell-source-layout.md)（修订 1，D03）；频道任务不适用。
- 交付目标与验收：
  - 新增 `web/src/services/shell/`：`shellKind.ts`、`desktopBridge.ts`、`pywebviewAdapter.ts`，成为唯一平台判断与桌面桥接入口（A03）。
  - 桌面服务与组件改走适配层，对外导出与行为不变；Android 与浏览器路径零回归（A04）。
  - Web 门禁全绿（A06）。
- 可写范围与前置依赖：
  - 可写：`web/src/services/shell/`（新增）、`web/src/services/remoteContext.ts`、`desktopExit.ts`、`desktopPathPicker.ts`、`desktopShellUx.ts`、`desktopUpdate.ts`、`remoteAccessBridge.ts`、`appUpdate.ts`、`capacitorBridgeCore.ts`、`pwa.ts`、`web/src/components/AppMenu.vue`、`web/src/domains/settings/SettingsPage.vue`、`web/src/App.vue`（2026-12-23 11:36 主责补充授权：第 630 / 671 行 `pywebviewready` 监听改用 `onDesktopShellReady()`）、`web/tests/services/shell/`（新增）。
  - 现有 `web/tests/**` 原则上不修改；若因类型或导入路径必须调整，只允许改导入，不得改动断言，并在交付记录中逐条列出。
  - 不可写：`src/`、`mobile/`、`packaging/`。
  - 无前置依赖。
- 实施步骤与检查入口：
  1. **`shellKind.ts`**：导出 `ShellKind` 类型与 `shellKind()`。判定顺序：`window` 不存在 → `"browser"`；存在 `window.__confluaDesktopShell` 或 `window.pywebview` → `"desktop"`；存在 `window.__confluaAndroidShell` → `"android"`；否则 `"browser"`。每次调用实时读取，不做模块级缓存。声明 `Window.__confluaDesktopShell?: { kind: string; apiVersion: number }` 全局类型（为 Tauri 预留）。
  2. **`pywebviewAdapter.ts`**：集中 `Window.pywebview` 全局类型声明（合并 `desktopExit.ts`、`desktopPathPicker.ts` 中的重复声明）、读取 `window.pywebview?.api`、订阅与退订 `"pywebviewready"`。
  3. **`desktopBridge.ts`**：按能力域定义 `DesktopShellBridge`（方法名与参数与现有 `js_api` 一致：`confirm_exit`、`force_exit`、`cancel_exit`、`pick_directory`、`pick_file`、`desktop_shell_*`、`app_update_*`、`remote_access_*`、`open_workspace_in_*`），导出 `getDesktopShellBridge()`（当前委托 PyWebView 适配器）与 `onDesktopShellReady(listener): () => void`。
  4. **服务与组件改造**：
     - `remoteContext.isDesktopShell()` 改为委托 `shellKind() === "desktop"`，保留导出名与签名。
     - `desktopExit.ts`、`desktopPathPicker.ts`、`desktopShellUx.ts`、`desktopUpdate.ts`、`remoteAccessBridge.ts` 内部改用 `getDesktopShellBridge()`；保留全部命名导出（含 `PyWebView*Api` 类型，改为 `DesktopShellBridge` 子集的别名）。
     - `appUpdate.ts`、`AppMenu.vue`、`SettingsPage.vue`、`App.vue`、`desktopPathPicker.ts`、`desktopShellUx.ts`、`remoteAccessBridge.ts` 中的 `"pywebviewready"` 监听改用 `onDesktopShellReady()`，注册 / 注销时机与现有 `onMounted` / `onUnmounted` 一致。
     - `capacitorBridgeCore.getAndroidShell()` 与 `pwa.ts` 原生壳识别改用 `shellKind()`；`window.__confluaAndroidShell` 只在 `shell/` 与 `capacitorBridgeCore.ts` 中出现。
  5. **新增测试** `web/tests/services/shell/shellKind.test.ts`：覆盖桌面（`pywebview` / 显式标记）、Android、浏览器三态；反向用例包括“同时存在 `__confluaAndroidShell` 与桌面标记时判定为桌面且 `getAndroidShell()` 返回 `undefined`”（与现状一致）、“仅存在 `__confluaAndroidShell` 时不得判定为桌面”；以及 `onDesktopShellReady` 退订后不再回调。
  6. **静态核对**：`rg "window\.pywebview|pywebviewready" web/src` 仅命中 `services/shell/`；`rg "__confluaAndroidShell" web/src` 仅命中 `services/shell/` 与 `capacitorBridgeCore.ts`；`shell/` 内不导入 `remoteContext` 或 `capacitor*`。
  7. **检查**：`cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`；`corepack pnpm format` 校验格式。
  - 注意：
    - `remoteContext.ts` 在模块加载时执行 `initializeRemoteContextFromLocation()`，`shellKind()` 必须保持同步、无副作用，避免改变冷启动判定。
    - `remoteAccessBridge.ts` 在 `initRemoteAccessBridge()` 内注册 `pywebviewready`、`desktopShellUx.ts` 在模块顶层经 `ensurePyWebViewReadyListener()` 注册，两者各自保持原有注册时机（2026-12-23 11:36 按实施核对更正）。
    - 现有 18 个相关测试通过直接设置 `window.pywebview` 模拟桌面，改造后应无需修改即可通过，这是验收零行为变更的主要证据。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `1baca124`。
- 实际变更与偏差：
  - 新增 `web/src/services/shell/shellKind.ts`、`desktopBridge.ts`、`pywebviewAdapter.ts`：`shellKind()` 每次调用实时读取（无缓存、同步、无副作用），声明 `Window.__confluaDesktopShell`；`pywebviewAdapter.ts` 集中 `Window.pywebview` 声明、`window.pywebview?.api` 访问与 `"pywebviewready"` 订阅/退订；`desktopBridge.ts` 定义完整 `DesktopShellBridge` 接口（按退出、路径选择、外壳状态与未读、应用更新、远程访问、工作区动作分组，自包含输入类型，不反向导入 `remoteContext` / `capacitor*` / `remoteAccessBridge`）。
  - 改造授权范围内的 12 个文件：`remoteContext.ts`（`isDesktopShell()` 委托 `shellKind() === "desktop"`，门面与签名不变）、`desktopExit.ts` / `desktopPathPicker.ts` / `desktopShellUx.ts` / `desktopUpdate.ts` / `remoteAccessBridge.ts`（内部改走 `getDesktopShellBridge()` / `onDesktopShellReady()`，移除分散的全局 `PyWebViewApi` / `Window.pywebview` 声明，保留全部命名导出且 `PyWebView*Api` 改为 `Pick<DesktopShellBridge, ...>` 别名）、`appUpdate.ts` / `AppMenu.vue` / `SettingsPage.vue` / `App.vue`（仅改 `"pywebviewready"` 监听为 `onDesktopShellReady()` 并保持原有注册/注销时机）、`capacitorBridgeCore.ts`（`getAndroidShell()` 改用 `shellKind() !== "android"` 判定）、`pwa.ts`（`registerServiceWorker()` 改用 `shellKind() === "desktop"`，`isCapacitorNative()` 保留不变）。
  - 主责审查修正（2026-12-23 11:48）：`pwa.ts` 初版写作 `shellKind() !== "browser"`，会在仅存在 `__confluaAndroidShell` 时额外跳过 Service Worker 注册，偏离基线仅排除桌面的行为；已改为 `shellKind() === "desktop"` 并复跑 prettier / eslint / typecheck / vitest（1160 passed）。
  - 新增 `web/tests/services/shell/shellKind.test.ts`（3 个用例：三态与无缓存、双标记桌面优先且 `getAndroidShell()` 返回 `undefined`、`onDesktopShellReady` 退订后不回调及无 `window` 安全 noop）。
  - 现有 `web/tests/**` 零修改；`src/`、`tests/`、`packaging/`、`mobile/` 未触碰；未执行 `git commit`。
- 检查结果：
  - 静态核对（`rg`）：
    - `rg -n "window\.pywebview|pywebviewready" web/src` 仅命中 `web/src/services/shell/pywebviewAdapter.ts`（3 行）。
    - `rg -n "__confluaAndroidShell" web/src` 仅命中 `web/src/services/capacitorBridgeCore.ts` 与 `web/src/services/shell/shellKind.ts`。
    - `rg -n "remoteContext|capacitor" web/src/services/shell`：0 命中。
    - `rg -n "interface PyWebViewApi" web/src`：0 命中。
  - `cd web && corepack pnpm install --frozen-lockfile`：通过（`node_modules` 初始缺失，安装耗时 7m33s）。
  - `cd web && corepack pnpm exec prettier --write src/services/remoteAccessBridge.ts`：修复 1 处换行格式后通过全量检查。
  - `cd web && corepack pnpm lint && corepack pnpm format && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`：全部通过（`eslint .` 0 错、`prettier --check .` 全通过、`vue-tsc --build` 0 错、`vitest run` **179 files / 1160 tests passed**、`vite build --mode prod` 3291 modules built in 9.76s）。
- 风险与阻塞：无阻塞。构建期存在既有 Vite chunk 体积 > 500 kB 提示（`index-DVpOw10v.js` 2,474.02 kB），与本次结构调整无关。
