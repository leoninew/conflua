# Verification / 验证：tauri-native-control-plane-ipc

最后修改时间: 2027-01-01 02:27:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `ce472b1a`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-tauri-native-control-plane-ipc.md)（`A01`–`A04`、`D01`–`D04`）与 [计划文档](../plan/20270101-tauri-native-control-plane-ipc.md) 逐文件审阅全部 29 个改动文件并独立执行全量质量门禁与契约套件。
- **实际差异范围**：
  - 后端事件桥接与 HTTP 桌面控制面拆除：`crates/conflua-desktop-runtime/src/lib.rs`、`crates/conflua-http/src/{desktop_routes,lib,state,error}.rs`、`crates/conflua-cli/src/desktop_host.rs`、`crates/conflua-cli/tests/desktop_host_logging.rs`、`crates/conflua-remote/tests/remote_access_core.rs`
  - Tauri 原生控制面命令、事件与最小权限：`desktop/build.rs`、`desktop/src/{commands,capabilities,close_flow,main,shell_scripts}.rs`（`desktop/capabilities/main.json` 保持空权限）
  - 前端壳层 IPC + 原生 Event 收敛：`web/src/services/shell/{desktopBridge,desktopEvents,shellKind,tauriAdapter}.ts` 及 `web/tests/services/shell/{appUpdateBridge,desktopEvents,shellKind,tauriAdapter}.test.ts`
  - 契约测试收敛：`tests/contract/{conftest,test_core_server_parity,test_desktop_host_d02,test_parity_remote_desktop,test_phase2_infra_tasks_parity,test_phase4_shuttle_skills_desktop_parity,test_upgrade_and_rollback}.py`
- **关键架构与安全边界核验（全部通过）**：
  - **事件桥接与 token 清零**：`crates/conflua-desktop-runtime/src/lib.rs` 新增 `ForwardingUiEventSink` 与 `on_ui_event`，先绑定至 `RemoteAccessManager::set_on_state_changed`（`conflua-remote-access-updated`），并在 `DesktopHostServiceBuilder::build()` 之后显式重新调用 `mgr.attach_event_sink(Some(Arc::clone(&ui_event_sink)))`（`DesktopUpdateManager` 通过共享 `Arc<Inner>` 持有 sink），确保 `conflua-app-update-state` 与 `conflua-remote-access-updated` 均经 Tauri `app_handle.emit` 转发；`DesktopLaunchInfo` 与 `runtime.json` 彻底移除 `desktop_token` 与 `activation_token`；`DesktopInstanceLock` 冲突时直接返回 `DesktopLaunchError::Failed { code: "already_running", ... }`。
  - **HTTP 桌面路由彻底拆除**：`crates/conflua-http/src/desktop_routes.rs` 已删除全部 21 条 `/local/desktop/*` 路由与 4 层 guard，完整保留 `notify_desktop_offline` 与 `resolve_git_worktree_path_with_channels` 纯函数及单测；`AppState` 已删除 `desktop` / `desktop_token` / `activation_token` 及对应 builder；`/local/remote-access/*`、`/local/remote-peers/*`、`/local/remote-proxy/*` 与 `/api/*` 零回归。
  - **Tauri 命令、并发与精确权限**：22 个 `#[tauri::command]` 在 `desktop/build.rs`、`desktop/src/commands.rs`、`desktop/src/main.rs`、`desktop/src/capabilities.rs` 四处 100% 严格同步（0 漂移、0 重复）；全部 33 项 `DYNAMIC_PERMISSIONS` 已对照编译产物 `desktop/gen/schemas/acl-manifests.json` 逐项验证合法，其中 `core:event:allow-listen` / `core:event:allow-unlisten` 精确匹配 `@tauri-apps/api/event` 的 `plugin:event|listen` / `plugin:event|unlisten`；`desktop/capabilities/main.json` 为空且不含 `core:default` / `opener:*` / 通配端口 `:*`；全部涉及磁盘/进程/网络/DB IO 的异步命令均走 `tauri::async_runtime::spawn_blocking`，不阻塞 UI 线程；工作区打开命令校验非空 `room_id` 及 `line`/`column` 在 `1..=u32::MAX` 范围。
  - **关闭确认无 `window.eval` 状态机**：`build_init_script` 注入冻结 `window.__confluaDesktopShell = { kind: "tauri", apiVersion: 2, updaterMode }`（零 token）；彻底移除 `window.eval` 与 `build_exit_request_script`；`CloseDecision::AskPage` 经 `app.emit("conflua-request-desktop-exit", ...)` 通知页面，结合 `desktop_exit_ack`、`cancel_exit({ fallbackNative: true })` 及带单调序号 `exit_request_seq` 的 600ms watchdog 回退 `prompt_native_confirm`，各竞态分支无卡死或重复弹窗。
  - **前端壳层与优雅降级**：`tauriAdapter.ts` 所有 22 项命令参数 camelCase 与 Rust snake_case 精确对齐，`LOCAL_DESKTOP_BASE` / `DESKTOP_TOKEN_HEADER` / `X-Conflua-Desktop-Token` / `getTauriDesktopToken` / `SseParser` 彻底清除；`/local/remote-access/*` 保持同源 HTTP 且不带桌面 token 头；独立浏览器与 Android 壳在 `shellKind.ts` / `desktopEvents.ts` / `desktopBridge.ts` 零副作用优雅降级。
  - **红线核查**：`crates/conflua-http/src`、`crates/conflua-desktop-runtime/src`、`desktop/src`、`web/src` 零 `/local/desktop/` 路由挂载与 `X-Conflua-Desktop-Token` 鉴权；主仓库工作区洁净；`git diff --check` 零告警；文档 0 断链、0 个人绝对路径泄露。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 全仓 `crates/conflua-http/src`、`crates/conflua-desktop-runtime/src`、`desktop/src`、`web/src` 零 `/local/desktop/` 路由挂载与 `X-Conflua-Desktop-Token` 鉴权；`window.__confluaDesktopShell` 升级为 `{ kind: "tauri", apiVersion: 2, updaterMode }` 且无 token；`desktop/capabilities/main.json` 为空，动态权限仅授予精确 `http://127.0.0.1:<port>/**` 的 33 项最小权限（经 `acl-manifests.json` 与 `capabilities.rs` 单测双验，无 `core:default`/`opener:*`/`:*`）；`conflua-http` 与 `tests/contract` 均实测 `/local/desktop/{shell,events,update/state,shutdown}` 返回 `404`。 |
| A02 | 通过 | 22 个原生 `#[tauri::command]` 四处严格同步、阻塞 IO 全部经 `spawn_blocking` 隔离；壳状态/关闭行为/便携迁移标记、退出流（`desktop_exit_close_sessions` / `desktop_exit_notify_offline` / `desktop_exit_ack` / `exit_app` / `cancel_exit` + 600ms watchdog 兜底）、bridge 与 NSIS 双模式更新、工作区打开（资源管理器/终端/IDE 含 worktree 与行列校验）、初始目录解析、`conflua-app-update-state` 与 `conflua-remote-access-updated` 原生事件转发均 100% 行为对等（`conflua-desktop` 47 passed、`conflua-desktop-runtime` 10 passed、`web` 壳层全套单测通过）。 |
| A03 | 通过 | `shellKind.ts`、`desktopEvents.ts`、`desktopBridge.ts` 仅在 `isTauriShell() && hasTauriInternals()` 时启用 Tauri IPC/Event 监听，非 Tauri 浏览器与 Android 壳零副作用优雅降级；`/local/remote-access/*`、`/local/remote-peers/*`、`/local/remote-proxy/*` 与 `/api/*` 完整保留并经 97 项黑盒契约测试验证零回归。 |
| A04 | 通过 | 独立复跑 `make check`、`make test`（pytest 213 passed、web 210 files / 1428 passed、cargo workspace 456 passed）、定向 `cargo test` 及 `cargo build -p conflua-cli --locked && pytest tests/contract -v`（97 passed）全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 红线与 4 处同步 / ACL 清单核验（`git grep`、`git diff --check`、主仓 `git status`、22 命令 4 处同步 + `desktop/gen/schemas/acl-manifests.json` 33 项权限核对） | 全部通过：主仓洁净；`git diff --check` 零告警；22 个命令在 `build.rs`/`commands.rs`/`main.rs`/`capabilities.rs` 精确一致；33 项 `DYNAMIC_PERMISSIONS` 在 `acl-manifests.json` 全部合法存在。 |
| `make check` | 通过（exit 0）：`mypy`（14 源文件）、`ruff check` / `ruff format --check`（980 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py`（213 passed in 5.15s）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 456 passed, 0 failed）。 |
| `cargo test -p conflua-desktop -p conflua-desktop-runtime -p conflua-http -p conflua-cli --locked` | 通过（exit 0）：`conflua-desktop` 47 passed、`conflua-desktop-runtime` 10 passed、`conflua-http` 74 passed、`conflua-cli` 44 unit + 1 `desktop_host_logging` + 1 `hook_claude_session_start` 全部通过。 |
| `cargo build -p conflua-cli --locked && uv run --locked --no-sync pytest tests/contract -v` | 通过（exit 0）：`97 passed in 48.85s`（含 `/local/desktop/*` 404 断言、全部 `/local/remote-*`、`/api/*`、升级回滚、worktree 与 MCP 契约）。 |
| T5 文档相对链接与个人绝对路径扫描 | 通过：`docs/{intent,plan,verification}/20270101-tauri-native-control-plane-ipc.md` 相对链接 0 断链、0 宿主机个人绝对路径泄露。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A04` 与 `D01`–`D04` 全部满足，无阻塞项；本验收未修改任何业务/脚本/测试源码，未触碰宿主机应用，未执行 `git commit` / `git push`）。
- **低优先级观察项与后续衔接（非阻塞，已明确归属 Flow 2.3 / 4.1）**：
  - `scripts/desktop_build.py` 的打包冒烟函数（`smoke_packaged_app`）仍按旧双进程 `conflua-cli desktop-host` 校验 `/local/desktop/shell` 与 `X-Conflua-Desktop-Token`，同时 `crates/conflua-cli/src/desktop_host.rs`、`crates/conflua-desktop-host/src/{security,runtime}.rs`、`scripts/bench_rust_poc.py`、`desktop/README.md` 与 `desktop/scripts/mock_sidecar.py` 仍有过渡期引用；这些均属于 Flow 2.3（单进程打包/冒烟适配与薄 CLI 瘦身）及 Flow 4.1（历史清债）既定收口范围，推进 Flow 2.3 时须同步更新 `desktop_build.py` 冒烟逻辑。
  - `crates/conflua-desktop-runtime` 单测已端到端覆盖 `on_ui_event` 接收 `conflua-remote-access-updated`，`conflua-app-update-state` 经真实 `handle.service()` 触发路径当前为静态代码走查验证（共享 `Arc<Inner>` 确认无误），后续可在 Flow 2.3 实机打包冒烟与三平台 CI 中一并实测 WebView2 / WKWebView / WebKitGTK 实时事件流与关闭确认弹窗交互。
