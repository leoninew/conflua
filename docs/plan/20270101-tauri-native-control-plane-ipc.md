# Plan / 计划：tauri-native-control-plane-ipc

最后修改时间: 2027-01-01 02:05:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-tauri-native-control-plane-ipc.md](../intent/20270101-tauri-native-control-plane-ipc.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T5`（`0SPX3VCWM0D9A`）
- 验收标准映射：`A01`–`A04`、`D01`–`D04`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `ce472b1a`）

## Technical decisions / 技术设计与决策

1. **后端事件总线直连 Tauri 原生 Event 并彻底拆除 `/local/desktop/*` HTTP 路由（`A01` / `D01` / `D04`）**：
   - `crates/conflua-desktop-runtime/src/lib.rs`：
     - `DesktopRuntimeOptions` 新增 `on_ui_event: Option<Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>>`（同时接入 `DesktopUiEventSink` 桥接），将 `DesktopUpdateManager`（`conflua-app-update-state`）与 `RemoteAccessManager`（`conflua-remote-access-updated`）的事件直接回调到宿主壳，由 Tauri 主进程调用 `app_handle.emit(event_name, detail)` 推送至 WebView；
     - 从 `DesktopLaunchInfo` 移除 `desktop_token` 与 `activation_token`，停止写入 `activation_token` 到 `runtime.json`；当 `DesktopInstanceLock::acquire()` 返回 `AlreadyRunning` 时直接返回 `DesktopLaunchError::Failed { code: "already_running", ... }`（正常同应用二次启动已由首位注册的 `tauri_plugin_single_instance` 经系统原生 IPC 激活主窗）；
     - 停止调用 `AppState::with_desktop` / `with_activation_token`。
   - `crates/conflua-http/src/desktop_routes.rs`、`crates/conflua-http/src/lib.rs`、`crates/conflua-http/src/state.rs`：
     - 彻底移除全部 21 条 `/local/desktop/*` HTTP/SSE 路由、`desktop_guard`、`activation_guard`、`desktop_router`、`desktop_router_with_activation` 与 `AppState.{desktop, desktop_token, activation_token}`（含 `with_desktop` / `with_activation_token`）；
     - 保留纯 Rust 辅助函数 `notify_desktop_offline` 与 `resolve_git_worktree_path_with_channels`（及其纯函数单测）供 `conflua-desktop-runtime` 进程内调用；
     - 保持 `/local/remote-access/*`、`/local/remote-peers/*`、`/local/remote-proxy/*` 与全部 `/api/*` 路由零变更（`D01`）。
   - `crates/conflua-cli/src/desktop_host.rs`（留待 Flow 2.3 整文件删除）：仅移除已删除的 `.with_desktop(...)` / `.with_activation_token(...)` 调用以保持当前工作区编译通过；`crates/conflua-cli/tests/desktop_host_logging.rs` 改用 `/healthz` + `/local/remote-access/state` + 标准输入 EOF 优雅退出进行验证。
2. **Tauri 2 桌面控制面全面 `#[tauri::command]` + 原生 Event + 最小精确权限（`A01` / `A02` / `D02` / `D03`）**：
   - 在 `desktop/build.rs`（`AppManifest::commands`）、`desktop/src/commands.rs`、`desktop/src/main.rs`（`generate_handler!`）与 `desktop/src/capabilities.rs`（`DYNAMIC_PERMISSIONS`）四处严格同步注册以下全部桌面控制面命令：
     - 既有保留：`exit_app`、`cancel_exit`、`shell_set_unread`、`shell_sync_language`、`shell_info`（`api_version: 2`）、`prepare_update_install`；
     - 壳与迁移：`desktop_shell_get_state`、`desktop_shell_set_close_behavior`、`desktop_shell_dismiss_portable_migration`；
     - 退出流：`desktop_exit_close_sessions`、`desktop_exit_notify_offline`、`desktop_exit_ack`；
     - bridge 更新器：`desktop_update_get_state`、`desktop_update_check`、`desktop_update_download`、`desktop_update_cancel`、`desktop_update_install`、`desktop_update_open_download`；
     - 工作区与对话框目录：`desktop_open_workspace_explorer`、`desktop_open_workspace_terminal`、`desktop_open_workspace_editor`、`desktop_resolve_initial_directory`；
   - 所有可能产生文件/进程/网络/DB 阻塞 IO 的命令统一通过 `tauri::async_runtime::spawn_blocking` 执行（`D03`），严禁阻塞 Tauri 主 UI 线程；工作区打开命令保留 `room_id` 非空与 `line`/`column >= 1` 校验；
   - `desktop/src/capabilities.rs`：向精确绑定 loopback origin（`http://127.0.0.1:<bound_port>/**`）授予上述显式 `allow-*` 命令权限以及 `"core:event:allow-listen"`、`"core:event:allow-unlisten"`（保留既有 `dialog`/`updater`/`process`/`core:resources:allow-close`）；`desktop/capabilities/main.json` 保持空权限，严禁出现 `core:default`、`opener:*` 或通配端口 `:*`；
   - `desktop/src/shell_scripts.rs` & `desktop/src/main.rs`：
     - `build_init_script(expected_origin, updater_mode)` 注入 `window.__confluaDesktopShell = Object.freeze({ kind: "tauri", apiVersion: 2, updaterMode })`，彻底移除 `token` 字段（`D02`）；
     - 彻底移除 `build_exit_request_script` 与 `window.eval(...)` 拼脚本逻辑；`CloseDecision::AskPage { active_session_count }` 改为通过 `app.emit("conflua-request-desktop-exit", json!({ "activeSessionCount": active_session_count }))` 通知页面，并配合 `desktop_exit_ack` + 短超时（如 600ms）与 `emit` 失败保护，在页面未挂载监听或拒绝处理时立即回退原生确认弹窗 `prompt_native_confirm`。
3. **前端桥接 `web/src/services/shell/` 纯 IPC + Event 收敛（`A01`–`A03` / `D01` / `D02`）**：
   - `web/src/services/shell/shellKind.ts`：移除 `DesktopShellMarker.token` 与 `getTauriDesktopToken()`；
   - `web/src/services/shell/desktopEvents.ts`：移除 `DESKTOP_TOKEN_HEADER`、`DESKTOP_EVENTS_PATH`、`SseParser` 与 `fetch` SSE 循环；改用 `@tauri-apps/api/event` `listen(...)` 订阅 `conflua-app-update-state`、`conflua-remote-access-updated` 与 `conflua-request-desktop-exit`：
     - 收到更新/远程访问事件时，保持原样触发 `window.__confluaRemoteAccessUpdated?.()` 与 `window.dispatchEvent(new CustomEvent(name, { detail }))`，对所有业务页面完全透明；
     - 收到 `conflua-request-desktop-exit` 时调用 `window.__confluaRequestDesktopExit?.(payload)`，返回 `true` 时调用 `invoke("desktop_exit_ack")`，否则调用 `invoke("cancel_exit", { fallbackNative: true })`；
     - 仅在 `isTauriShell() && hasTauriInternals()` 时启动监听，非 Tauri 浏览器与 Android 壳零副作用优雅降级；
   - `web/src/services/shell/tauriAdapter.ts`：彻底移除 `LOCAL_DESKTOP_BASE`、`requireDesktopToken`、`desktopRequest` 与 `includeDesktopToken`；所有桌面壳/退出/bridge 更新器/工作区/初始目录调用全部改走 `invokeTauri(...)`；保留 `/local/remote-access/*` HTTP 请求不动；`DesktopShellBridge` 保持既有方法签名向后兼容（并补充可选 `desktop_shell_dismiss_portable_migration`）。
4. **测试与契约收敛（`A04`）**：
   - 更新 `desktop/` 权限/命令/壳脚本单测与 `crates/conflua-desktop-runtime` 生命周期与事件回调单测；
   - 更新 `web/tests/services/shell/{tauriAdapter,desktopEvents,shellKind}.test.ts` 及受 `apiVersion`/token mock 影响的壳测试；
   - 更新 `tests/contract/`：移除已淘汰的 `/local/desktop/*` HTTP 路由与 `X-Conflua-Desktop-Token` 契约测试（并在契约测试中断言 `/local/desktop/shell` 返回 `404`），改用进程信号优雅终止测试服务，确保全部业务 API、远程访问、DB 升级回滚与技能契约测试保持全绿。

## Implementation steps / 实施步骤

1. 改造 `crates/conflua-desktop-runtime`（新增 UI 事件回调接入、移除 token）与 `crates/conflua-http`（删除 21 条 `/local/desktop/*` 路由、guard 与 `AppState` 桌面 token 字段，保留 `notify_desktop_offline` 与 `resolve_git_worktree_path_with_channels` 纯函数），同步最小适配 `crates/conflua-cli/src/desktop_host.rs` 及日志集成测试；
2. 改造 `desktop/`（`build.rs`、`commands.rs`、`capabilities.rs`、`shell_scripts.rs`、`main.rs`）补齐全部原生 `#[tauri::command]`（阻塞操作走 `spawn_blocking`）、原生 `app.emit` 事件通道、关闭确认 ack/超时原生兜底、`apiVersion: 2` 无 token 初始化脚本与精确 loopback 最小权限单测；
3. 改造 `web/src/services/shell/{shellKind,desktopEvents,tauriAdapter,desktopBridge}.ts` 全面切换至 Tauri IPC + `@tauri-apps/api/event`，更新 `web/tests/` 与 `tests/contract/` 并执行全量门禁验收。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `make check`
  - `make test`
  - `cargo test -p conflua-desktop -p conflua-desktop-runtime -p conflua-http -p conflua-cli --locked`
  - `uv run --locked --no-sync pytest tests/contract -v`（针对最新编译的 `target/debug/conflua-cli` 或 `target/release/conflua-cli`）
  - 红线检索：全仓 `crates/`、`desktop/`、`web/src/` 零 `/local/desktop/` 路由挂载与 `X-Conflua-Desktop-Token` 鉴权逻辑；`desktop/capabilities/main.json` 为空；`capabilities.rs` 零 `core:default`、零 `:*` 通配端口；主仓零改动；`git diff --check` 无输出。
