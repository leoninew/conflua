# Task / 子任务 T03：tauri-shell-polish

最后修改时间: 2026-12-23 22:55:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-tauri-transition-and-macos-signing.md](../../intent/20261223-tauri-transition-and-macos-signing.md)
  - 总计划：[20261223-tauri-transition-and-macos-signing.md](../../plan/20261223-tauri-transition-and-macos-signing.md)（`rev-1`）
  - 对应频道任务：`T4`（`0SM9WZNJM0FT7`，父任务 `T1` / `0SM9WY8980DKM`）
- **交付目标与验收**：
  - 补齐 Tauri 外壳在 macOS 上的原生错误/确认弹窗与菜单/报错本地化、补齐跨平台 `on_new_window` 外链打开系统浏览器，以及修复 `tauriUpdater.ts` 打开下载页 URL 兜底。
  - 对应意图验收标准：`A04`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `2e7bdc0d`）。
  - **可写文件边界**：
    - `desktop/src/native_dialog.rs`
    - `desktop/src/main.rs`
    - `desktop/src/messages.rs`
    - `desktop/src/navigation.rs`
    - `desktop/src/tray.rs`
    - `desktop/Cargo.toml`（仅当 `native_dialog.rs` 需要显式引入已有依赖如 `rfd` 时调整，尽量不引入新外部 crate 并保持 `--locked`）
    - `web/src/services/shell/tauriUpdater.ts`
    - `web/tests/services/shell/tauriUpdater.test.ts`
  - **共享约束**：不得修改 `scripts/`、`src/`、`.github/`、`mobile/` 或 `desktop/capabilities/` 扩大权限边界；不得在日志打印任何令牌。
- **实施步骤与检查入口**：
  1. **macOS 原生错误框与确认框（`desktop/src/native_dialog.rs`）**：
     - 为 `#[cfg(target_os = "macos")]` 实现真实原生错误弹窗与确认弹窗（注意 macOS AppKit 主线程约束：启动期在主线程直接弹窗；运行期从后台线程触发确认框时切回主线程或通过 `tauri-plugin-dialog` / 安全子进程 `osascript` `display alert` 实现，避免崩溃且确保返回真实用户确认结果）。
  2. **启动前系统语言检测与 macOS 菜单本地化（`desktop/src/messages.rs`、`main.rs`、`tray.rs`）**：
     - `messages.rs` 新增系统默认语言探测（优先读取 `LC_ALL`/`LANG` 等环境，回退中文/英文合理默认），替换 `main.rs` 启动失败错误框中硬编码的 `Locale::ZhCn`；
     - macOS 顶部菜单的 `File`/`Edit`/`View`/`Window`/`Help` 及自定义项支持中英本地化，并与 `shell_sync_language` 同步。
  3. **外链新窗口拦截（`desktop/src/navigation.rs`、`main.rs`）**：
     - 在 `WebviewWindowBuilder` 接入 `.on_new_window(...)`，复用 `NavigationPolicy::evaluate`：外部 `http/https` 链接通过 `opener().open_url(...)` 拉起系统默认浏览器并返回 `NewWindowResponse::Deny`；非 `http/https` 协议（`javascript:`、`file:` 等）一律拦截拒绝；补齐对应单元测试。
  4. **前端更新下载页兜底（`web/src/services/shell/tauriUpdater.ts`、`tauriUpdater.test.ts`）**：
     - 当 `currentSnapshot.releaseUrl` 缺失时，`openTauriUpdateDownload()` 依次按 `currentSnapshot.releaseTag` 构造 `https://github.com/leoninew/conflua/releases/tag/<tag>` 或回退至 `https://github.com/leoninew/conflua/releases`，并补齐单测。
  5. 必跑检查：
     - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`
     - `cd web && corepack pnpm typecheck && corepack pnpm lint && corepack pnpm format && corepack pnpm test tests/services/shell/tauriUpdater.test.ts`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`conflua-tauri` worktree，分支 `conflua/tauri`，基线提交 `2e7bdc0d`（未执行 `git commit`）。
- **实际变更与偏差**：
  1. `desktop/src/native_dialog.rs`（`+201/-3`）：未改动 `desktop/Cargo.toml`/`Cargo.lock`，为 macOS 通过 `/usr/bin/osascript` 参数化 `on run argv`（前置 `--`、无字符串拼接）实现原生 `display alert` 错误框（`show_error_dialog` / `show_error_dialog_with_label`）与确认框（`show_confirm_dialog_with_labels`），仅当进程退出码为 `0` 且 stdout 严格为 `ok` 时返回 `true`；移除无调用点的旧 `show_confirm_dialog` 包装以避免 `dead_code` 警告；保留非 Windows/macOS 平台兜底逻辑。补齐参数安全构造、结果严格解析及 macOS 下 `/usr/bin/osacompile -o /dev/null` 无弹窗语法编译单测。
  2. `desktop/src/messages.rs`：新增 `Locale::parse_hint`、`Locale::from_locale_hints` 与 `Locale::detect_system`（优先 `LC_ALL` → `LC_MESSAGES` → `LANG`，跳过空值/`C`/`POSIX`/`C.*`/`POSIX.*`，macOS 回退 `/usr/bin/defaults read -g AppleLanguages` 首项与 `AppleLocale`）；`NativeMessages` 新增本地化 `dialog_ok`/`dialog_cancel`；新增 `MacosMenuLabels::for_locale` 覆盖 `About`/`Services`/`Hide`/`Hide Others`/`File`/`Close Window`/`Edit`/`Undo`/`Redo`/`Cut`/`Copy`/`Paste`/`Select All`/`View`/`Toggle Full Screen`/`Window`/`Minimize`/`Zoom`/`Help` 中英文案；补齐单测。
  3. `desktop/src/tray.rs` & `desktop/src/main.rs`：新增 `#[cfg(target_os = "macos")] MacosAppMenu` 统一持有顶部子菜单与菜单项句柄，并纳入 `TrayState` 随 `shell_sync_language` 同步刷新中英文案（替代原仅保存 `app_quit_item`）；`main.rs` 将 `ready` 前 `SidecarHandle::spawn` 与 `ReadyOutcome::Failed` 错误框从硬编码 `Locale::ZhCn` 改为 `Locale::detect_system()`（仅在错误分支按需探测），并将退出确认框与运行期错误框接入本地化按钮标签。
  4. `desktop/src/navigation.rs` & `desktop/src/main.rs`：新增 `NewWindowAction` 与 `NavigationPolicy::evaluate_new_window`；`WebviewWindowBuilder` 接入 `.on_new_window(...)`，仅将外部 `http`/`https` 链接交由 `opener().open_url(...)` 拉起系统默认浏览器，同源与非 `http`/`https`（如 `javascript:`、`file:`、`mailto:`、`data:`）一律返回 `NewWindowResponse::Deny`；补齐单测。
  5. `web/src/services/shell/tauriUpdater.ts` & `web/tests/services/shell/tauriUpdater.test.ts`：复用 `GITHUB_REPOSITORY_URL` 新增 `resolveReleaseUrl()`，使 `openTauriUpdateDownload()` 在 `releaseUrl` 缺失或非 `http/https` 时依次回退 `https://github.com/leoninew/conflua/releases/tag/<encodeURIComponent(tag)>` 与 `https://github.com/leoninew/conflua/releases`；补齐缺失/非法 `releaseUrl`、无 `rawJson` 派生 tag 与无 tag 回退单测。
  6. **偏差说明**：无功能性偏差。按派单约束未修改 `desktop/Cargo.toml`/`Cargo.lock`（维持 `--locked` 与并行隔离）；worktree 原缺失 `web/node_modules`，执行 `corepack pnpm install --frozen-lockfile --prefer-offline` 复原锁文件依赖（未改 `package.json`/`pnpm-lock.yaml`）。
- **检查结果**：
  - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`：通过（退出码 `0`；`cargo test --locked`：`45 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.22s`，含 `osascript_scripts_compile_cleanly_without_showing_dialogs`）。
  - `cd web && corepack pnpm typecheck && corepack pnpm lint && corepack pnpm format && corepack pnpm test tests/services/shell/tauriUpdater.test.ts`：通过（退出码 `0`；`vue-tsc --build`、`eslint .`、`prettier --check .` 全通过；`tauriUpdater.test.ts`：`Test Files 1 passed (1)`, `Tests 6 passed (6)`）。
  - `git diff --check -- <本任务 7 个源码/测试文件>`：通过（退出码 `0`，无空白/格式问题）。
- **风险与阻塞**：
  - 单元测试未弹出真实 GUI 弹窗，建议在 `T05` 桌面冒烟/人工验收中实测一次 macOS 原生退出确认框（确定/取消返回值）、切换中英文时顶部菜单栏实时刷新，以及聊天/帮助/关于外链拉起系统默认浏览器。
  - `osascript` `display alert` 在无 GUI 会话下不会挂起（非零退出并记录 warning、确认框返回 `false`）；弹窗图标为系统标准警告/提示图标，后续如需深度定制 `Conflua.app` 应用图标及全屏菜单动态“进入/退出”文案可考虑直接接入主线程 AppKit/`rfd`。
  - 未触碰 `desktop/Cargo.toml`/`Cargo.lock`、`scripts/`、`src/`、`.github/`、`mobile/`、`desktop/capabilities/`。无当前阻塞。
