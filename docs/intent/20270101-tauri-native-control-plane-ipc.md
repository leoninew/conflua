# Intent / 意图：tauri-native-control-plane-ipc

最后修改时间: 2027-01-01 00:36:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段二 / Flow 2.2**（前置依赖：Flow 2.1）。
- **目标定位（对等实现）**：将桌面控制面（窗口/壳状态、关闭行为、便携迁移标记、退出关会话与离线通知、bridge 模式应用内更新、本地工作区打开资源管理器/终端/IDE、文件对话框初始目录解析，以及桌面更新/远程访问状态推送）100% 行为对等地迁至 Tauri 2 原生 `#[tauri::command]` + 原生事件通道，彻底拆除 `crates/conflua-http/src/desktop_routes.rs`（21 条 `/local/desktop/*` 路由）、`X-Conflua-Desktop-Token` 注入与前端 SSE 桥接胶水。
- **现状问题**：即便后端已进程内融合，WebView 前端仍通过 `tauriAdapter.ts` 携带 `X-Conflua-Desktop-Token` 请求 `/local/desktop/*` HTTP 接口，并维护 `desktopEvents.ts` 的 `SseParser` 消费 `GET /local/desktop/events`；这些源自 Python 双进程时代的回环胶水已无存在必要。

## Scope / 范围

- **纳入本轮范围**：
  1. **桌面控制面全面 Tauri `#[tauri::command]` 原生化**：
     - 在 `desktop/src/commands.rs` 补齐并与 `desktop/src/capabilities.rs` 精确 loopback origin 最小权限对齐以下原生命令（全部直调进程内 `DesktopHostService`）：
       - 壳与迁移：`desktop_shell_get_state`、`desktop_shell_set_close_behavior`、`desktop_shell_dismiss_portable_migration`；
       - 退出流：`desktop_exit_close_sessions`、`desktop_exit_notify_offline`（既有 `exit_app`、`cancel_exit` 保留）；
       - bridge 更新器：`desktop_update_get_state`、`desktop_update_check`、`desktop_update_download`、`desktop_update_cancel`、`desktop_update_install`、`desktop_update_open_download`（NSIS `tauri` 模式继续使用 `@tauri-apps/plugin-updater` + `prepare_update_install`）；
       - 工作区与路径选择：`desktop_open_workspace_explorer`、`desktop_open_workspace_terminal`、`desktop_open_workspace_editor`、`desktop_resolve_initial_directory`；
     - 保持 `capabilities/main.json` 为空，仅向精确 `http://127.0.0.1:<bound_port>/**` 动态授予明确列举的 `allow-*` 命令权限、`core:event:allow-listen`、`core:event:allow-unlisten` 及现有 dialog/updater/process 最小权限（严禁放开 `core:default` 或通配端口）。
  2. **桌面事件推送全面 Tauri 原生 Event 化**：
     - 将 `DesktopEventBus` 转发接入 Tauri `app.emit(...)`（推送 `conflua-app-update-state`、`conflua-remote-access-updated` 及关闭确认请求事件 `conflua-request-desktop-exit`），前端通过 `@tauri-apps/api/event` 监听并转发至既有 `window` CustomEvent/hook 契约（对业务页面透明）；
     - 关闭确认请求优先通过 Tauri 事件通知页面（无页面监听或未确认时保留原生弹窗兜底），移除不安全的 `window.eval` 拼字符串脚本。
  3. **前端桥接收敛与拆除 `/local/desktop/*` HTTP/SSE 路由**：
     - 收敛 `web/src/services/shell/{tauriAdapter,desktopEvents,shellKind}.ts`：移除 `LOCAL_DESKTOP_BASE`、`DESKTOP_TOKEN_HEADER`、`X-Conflua-Desktop-Token` 与 `SseParser`；`window.__confluaDesktopShell` 仅保留 `{ kind: "tauri", apiVersion: 2, updaterMode }`（不再注入敏感 HTTP token）；保留 `/local/remote-access/*` 供本机桌面与本机浏览器共享使用；独立浏览器模式（`make web` + `make webapi`）继续优雅降级；
     - 彻底删除 `crates/conflua-http/src/desktop_routes.rs` 中全部 `/local/desktop/*` 路由（保留 `notify_desktop_offline` 与 `resolve_git_worktree_path_with_channels` 作为纯 Rust 辅助函数供 `conflua-desktop-runtime` 调用），移除 `AppState` 上的 `desktop`/`desktop_token`/`activation_token` 字段与 4 层 HTTP desktop guard；
     - 同步更新前端 `web/tests/` 壳层测试、`desktop/` 权限安全单测与 `tests/contract/`（移除已淘汰的 `/local/desktop/*` HTTP 契约测试，保持业务 API 与远程访问契约全绿）。
- **明确不纳入范围**：
  - 不改动 `/local/remote-access/*` 路由（本机浏览器访问管理页同样依赖该路由）；
  - 不改动业务 `/api/*` 与 `/event/stream` 对外契约；
  - 不裁剪 `conflua-cli` 依赖树与打包脚本（留待 Flow 2.3）。

## Acceptance criteria / 验收标准

- **A01（`/local/desktop/*` HTTP/SSE 与 token 胶水彻底清零）**：全仓代码中零 `/local/desktop/` 路由挂载与 `X-Conflua-Desktop-Token` 鉴权逻辑；`window.__confluaDesktopShell` 不再暴露 token；动态能力仅向精确绑定的 loopback origin 授予显式最小权限，不含 `core:default` 或通配端口。
- **A02（桌面控制面 100% 行为对等）**：壳状态/关闭行为切换、便携迁移提示关闭、有活跃会话退出确认（含关闭会话/不关闭离线通知/强制退出/取消）、bridge 与 NSIS 双模式自动更新（检查/下载进度/取消/安装/打开下载页）、本地打开资源管理器/终端/IDE（含 worktree 与行号定位）、目录/文件选择器初始路径解析、远程访问变更实时刷新均通过 Tauri 原生 IPC + Event 100% 对等工作。
- **A03（独立浏览器与移动端零回归）**：非 Tauri 浏览器（`make web` + `make webapi`）与 Android 壳模式均优雅降级，零报错。
- **A04（全仓测试与门禁全绿）**：`make check`、`make test`（含 Rust 全量单测与 Web 1,400+ 全量单测）全绿。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 3 个串行步骤（可单计划或拆 2 个子任务）：① `desktop/` 新增 Tauri Commands + 原生事件发射 + 动态能力最小权限与单测；② `web/src/services/shell/` 切换至纯 Tauri IPC + Event 并更新前端单测；③ 删除 `desktop_routes.rs` HTTP 路由与 `AppState` 桌面 token 字段、清理失效契约测试并全量验收。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（保留 `/local/remote-access/*` 为 HTTP）**：本机独立浏览器打开管理端同样需要管理局域网/公网网关，因此 `/local/remote-access/*` 保持既有 loopback HTTP 路由不变，本轮仅拆除桌面壳专用的 `/local/desktop/*`。
- **D02（`DesktopShellMarker` 演进）**：`window.__confluaDesktopShell` 升级为 `{ kind: "tauri", apiVersion: 2, updaterMode }`，移除 `token` 字段；`DesktopShellBridge` 接口方法签名对业务层完全不变，确保 `web/src/domains/**` 业务组件零破坏性修改。
- **D03（`DesktopHostService` 阻塞操作异步隔离）**：所有可能涉及磁盘、进程拉起或网络 IO 的 Tauri Command（如关闭会话、更新检查/下载/安装、打开外部编辑器/终端）统一通过 `tauri::async_runtime::spawn_blocking` 或原生 `async fn` 执行，严禁阻塞 Tauri 主 UI 线程。
- **D04（`notify_desktop_offline` 与 worktree 解析保留为纯 Rust 函数）**：将其从 `crates/conflua-http/src/desktop_routes.rs` 迁入 `crates/conflua-desktop-runtime`（或保留在 `conflua-http` 非路由辅助模块），彻底移除 HTTP 路由层。

## Risks and review / 风险与审查记录

- **风险**：
  1. Tauri v2 `@tauri-apps/api/event` 监听权限需在 `build_dynamic_capability` 中显式授予 `core:event:allow-listen` / `core:event:allow-unlisten`，否则 WebView 侧静默拒绝事件订阅——须由 `capabilities.rs` 单测与实机端到端共同锁定；
  2. 页面尚未挂载完成前触发窗口关闭时，事件无前端响应须在固定短超时或 `page_loaded == false` 条件下立即回退原生确认弹窗，避免窗口点关闭无响应。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段二 Flow 2.2，前置 Flow 2.1，无待定项。
