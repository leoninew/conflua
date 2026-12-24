# Task / 子任务 T02：frontend-pywebview-retirement

最后修改时间: 2026-12-24 08:57:18

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261224-pure-tauri-release.md`、`docs/plan/20261224-pure-tauri-release.md`（修订 1），对应频道任务 `T3`（负责人：`前端开发`）。
- **交付目标与验收**：彻底清除 `web/` 源码、HTML 首屏脚本与测试中的 PyWebView 适配与引用，并确保 Web 全量质量门禁与生产构建通过（归属 `A01`、`A05`）。
- **可写范围与前置依赖**：
  - 无前置依赖，基线 `develop` @ `a49d3cf0`。
  - 可写文件边界：仅限 `web/**` 与本任务文档（禁止触碰 `src/**`、`desktop/**`、`packaging/**`、`scripts/**`、`Makefile`、`.github/**`、`docs/guide/**`、`help/**`、`mobile/**`）。
- **实施步骤与关键约束**：
  1. 删除 `web/src/services/shell/pywebviewAdapter.ts`；
  2. 更新 `web/index.html`：将首屏防闪烁内联脚本中的 `Boolean(window.pywebview)` 替换为 `Boolean(window.__confluaDesktopShell)`；
  3. 清理 `web/src/services/shell/shellKind.ts`、`desktopBridge.ts`、`desktopEvents.ts`：
     - `shellKind()` 仅检测 `window.__confluaDesktopShell`（不再检测 `window.pywebview`）；
     - `getDesktopShellBridge()` 与 `onDesktopShellReady()` 仅走 Tauri 路径，移除 `pywebviewAdapter` 导入与 `pywebviewready` 监听，非 Tauri 环境下返回 `undefined` / 空取消函数；
     - 清理 `desktopEvents.ts` 中过时的 PyWebView 注释；
  4. 清理 `web/src/services/desktopExit.ts`、`web/src/services/desktopPathPicker.ts`、`web/src/services/desktopUpdate.ts` 中残留的 `PyWebViewExitApi` / `PyWebViewPathApi` / `PyWebViewUpdateApi` / `getPyWebViewApi` / `getPyWebViewPathApi` 等命名，统一改名为 `Desktop*` 语义命名（保持导出 API 行为不变，并同步更新任何内部导入）；
  5. 迁移全部 18 份 `web/tests/` 中仍使用 `window.pywebview` / `pywebviewready` 的测试文件至 Tauri shell 契约（`window.__confluaDesktopShell = { kind: "tauri", apiVersion: 1, token: "..." }`、mock `getDesktopShellBridge` 或 mock `fetch` / Tauri IPC 等，按各测试真实意图保持覆盖完整且零 `pywebview` 残留）；
  6. 确认 `git grep -i pywebview web/` 为空。
- **必跑检查**：
  - `cd web && corepack pnpm run typecheck`
  - `cd web && corepack pnpm run lint`
  - `cd web && corepack pnpm run format`
  - `cd web && corepack pnpm run test`
  - `cd web && corepack pnpm run build`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，分支 `develop`，基线 `a49d3cf0`。严格仅修改 `web/**` 与本任务文档，未触碰 `src/**`、`tests/**`、`desktop/**`、`packaging/**`、`scripts/**`、`Makefile`、`.github/**`、`docs/guide/**`、`help/**`、`mobile/**`。
- 实际变更与偏差：
  - 删除 `web/src/services/shell/pywebviewAdapter.ts`（`git rm`，已暂存删除）。
  - 更新 `web/index.html:23`：`Boolean(window.pywebview)` → `Boolean(window.__confluaDesktopShell)`。
  - 清理 `web/src/services/shell/shellKind.ts`（移除 `pywebview` 探测字段与分支）、`web/src/services/shell/desktopBridge.ts`（移除 `pywebviewAdapter` 导入与回退，非 Tauri 环境返回 `undefined` / 空取消函数）、`web/src/services/shell/desktopEvents.ts`（更新第 164 行过时注释）。
  - 重命名 `web/src/services/desktopExit.ts`（`PyWebViewExitApi` / `getPyWebViewApi` → `DesktopExitApi` / `getDesktopExitApi`）、`web/src/services/desktopPathPicker.ts`（`PyWebViewPathApi` / `getPyWebViewPathApi` → `DesktopPathApi` / `getDesktopPathApi`）、`web/src/services/desktopUpdate.ts`（`PyWebViewUpdateApi` → `DesktopUpdateApi`），对外导出行为不变。
  - 迁移全部 18 份 `web/tests/` 单测至 Tauri `window.__confluaDesktopShell = { kind: "tauri", apiVersion: 1 }` 契约（含 8 份仅需 shell 标记的测试、1 份 `shellKind.test.ts` 移除 PyWebView 探测并改为非 Tauri 空取消函数契约、1 份 `ChannelBar.test.ts` 仅保留 Tauri 标记、8 份需调用 bridge 方法的测试通过 `vi.mock("@/services/shell/desktopBridge")` 仅在 Tauri 标记下注入轻量替身；其中 `desktopPathPicker.test.ts` 改为验证 Tauri microtask 就绪刷新与释放取消，`remoteAccessBridge.test.ts` 改为标志位控制 `older` 响应避免 microtask 就绪刷新提前消耗一次性 mock）。
  - 变更规模：除删除 `pywebviewAdapter.ts` 外，25 个文件变更（`+334 / -242`）；与方案无偏差。
- 检查结果：
  - `git grep -in pywebview web/`：空（`PYWEBVIEW_MATCHES=[]`）。
  - `git diff --check -- web/`：通过（无空白/冲突标记问题）。
  - `cd web && corepack pnpm run typecheck`：通过。
  - `cd web && corepack pnpm run lint`：通过（0 errors，0 warnings；首轮修复 9 处 `@typescript-eslint/consistent-type-imports` 后复跑通过）。
  - `cd web && corepack pnpm run format`：通过（`All matched files use Prettier code style!`）。
  - `cd web && corepack pnpm run test --reporter=default --silent=false --no-color`：通过（`183 passed (183)`，`1181 passed (1181)`，耗时 `18.35s`，日志无 `[Vue warn]` / `stderr` / `unhandled` / `console.` 告警）。
  - `cd web && corepack pnpm run build`：通过（`vite build --mode prod`，`built in 5.21s`；仅保留既有 Vite 单 chunk > 500 kB 体积提示）。
- 测试合规核对：未新增反向断言旧行为测试，未引入依赖真实设施/并发/覆盖率门槛的测试，无跳过或弱化断言；全部单测保留原业务覆盖并无告警。
- 风险与阻塞：无。说明：`web/src/services/shell/pywebviewAdapter.ts` 经 `git rm` 处于暂存删除态，其余改动位于工作区，等待主责统一合流审查与提交授权。
