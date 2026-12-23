# Task / 子任务 T01：local-desktop-api

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 2，D03 / D04）；频道任务不适用。
- 交付目标与验收：
  - 桌面宿主模式下挂载 `/local/desktop/*` 路由，供 Tauri 前端适配器调用；PyWebView `js_api` 改为委托同一服务函数，对外行为不变（A01 对等基础、A05）。
  - 新增 `DesktopUiEventSink` 端口与 SSE 事件流，替代后端对 `evaluate_js` 的直接依赖（承接前置计划 O01）。
- 可写范围与前置依赖：
  - 可写：`src/conflua/bootstrap/desktop/host/`（新增 `desktop_api.py`、`events.py`、`security.py` 等）、`src/conflua/bootstrap/desktop/pywebview/`（委托与 PyWebView 事件实现）、`src/conflua/bootstrap/desktop/host/update/manager.py` 与 `src/conflua/bootstrap/remote_access.py`（仅改为发布到事件端口）、`src/conflua/interfaces/http/local_remote_access.py`（`GET /state` 刷新参数）、对应 `tests/`。
  - 不可写：`web/`、`desktop/`、`packaging/`、`mobile/`。
  - 前置：`desktop-shell-source-layout` 全部任务。
- 实施步骤与检查入口：
  1. **安全依赖**：实现桌面接口守卫：loopback 客户端（复用 `_LOOPBACK_HOSTS` 约定）、loopback Origin（复用 `interfaces/http/dependencies.py` 的判断）、拒绝 `request.scope["conflua_remote"]`、`X-Conflua-Desktop-Token` 常量时间比较；令牌由宿主启动时 `secrets.token_urlsafe` 生成，不写日志、不写入 `runtime.json`。
  2. **接口清单**（JSON，错误沿用现有 HTTP 错误契约）：

     | 方法与路径 | 对应原 `js_api` / 能力 |
     | --- | --- |
     | `GET /local/desktop/shell` | `desktop_shell_get_state` + 托盘 / 原生文案、背景色、语言 |
     | `PUT /local/desktop/shell/close-behavior` | `desktop_shell_set_close_behavior` |
     | `PUT /local/desktop/window/geometry` | 窗口几何与最大化持久化（原 PyWebView 事件内实现） |
     | `GET /local/desktop/exit/active-sessions` | 活跃会话数（原 `_active_exit_session_ids`） |
     | `POST /local/desktop/exit/close-sessions` | `confirm_exit(close_sessions=True)` 的会话关闭部分，返回失败列表 |
     | `POST /local/desktop/exit/notify-offline` | 下线通知（原 `notify_offline`） |
     | `POST /local/desktop/shutdown` | 新增：优雅关闭（下线通知可选、关闭远程运行时与更新管理器、停止服务） |
     | `GET/POST /local/desktop/update/{state,check,download,cancel,install,open-download}` | `app_update_*` |
     | `POST /local/desktop/workspace/{explorer,terminal}` | `open_workspace_in_explorer` / `open_workspace_in_terminal`（保持 roomId / channelId 白名单校验） |
     | `POST /local/desktop/dialog/initial-directory` | `resolve_initial_directory`（`resolveCommand` 参数区分文件 / 目录） |
     | `GET /local/desktop/tray/icon?unread=0|1` | `render_tray_icon_bytes(..., image_format="PNG")` |
     | `GET /local/desktop/events` | SSE：`conflua-app-update-state`、远程访问更新等事件 |

     远程访问 13 个方法复用 `/local/remote-access/*`，仅为 `GET /state` 增加 `refresh=true` 以对应 `remote_access_refresh_state`。
  3. **事件端口**：`host/events.py` 定义 `DesktopUiEventSink`（`publish(event_name: str, detail: Mapping[str, Any]) -> None`）与进程内 SSE 广播实现；PyWebView 实现生成与现有完全相同的脚本字符串（以单测逐字比对）；`update/manager.py` 与 `remote_access.py` 的 `attach_window` 调整为接收事件端口。
  4. **PyWebView 委托**：`DesktopWindowBridge` 的业务方法改为调用与 HTTP 路由相同的服务函数（进程内调用，不走 HTTP），返回结构与现有一致。
  5. **测试**：每个路由覆盖成功路径与四类拒绝路径（非 loopback 客户端、非 loopback Origin、`conflua_remote`、缺失或错误令牌）；`lan_gate` 对 `/local/desktop/*` 的拦截用例；SSE 事件格式；PyWebView 脚本逐字一致；现有 `test_desktop*.py` 与 `test_remote_access.py` 全绿且断言不削弱。
  6. **检查**：`make check`、`make test`；PyWebView 源码启动冒烟（更新检查、远程访问设置、退出确认）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `945fe47c`（未提交，未动 `web/`、`desktop/`、`packaging/`、`mobile/`）。
- 实际变更与偏差：
  - 新增 `src/conflua/bootstrap/desktop/host/security.py`：`DESKTOP_TOKEN_HEADER = "X-Conflua-Desktop-Token"`、`generate_desktop_token()`（`secrets.token_urlsafe(32)`）、`verify_desktop_api_request()` / `build_desktop_api_guard()`，校验非 `conflua_remote`、loopback 客户端、loopback `Origin`（含 GET/SSE 全方法）与常量时间令牌比对；令牌不写日志、不落盘。
  - 新增 `src/conflua/bootstrap/desktop/host/events.py`：`DesktopUiEventSink`、`NullDesktopEventSink`、`SseDesktopEventBus`（有界队列 drop-oldest、15s `: ping` 心跳、`close()` 推送终止哨兵）、`format_desktop_sse_frame()` 及向后兼容的 `wrap_window_event_sink()`（纯鸭子类型 `evaluate_js`，零外壳依赖）。
  - 新增 `src/conflua/bootstrap/desktop/host/desktop_api.py`：`DesktopShellService` 与 `create_local_desktop_router` / `mount_local_desktop_routes`，实现全部 18 个 `/local/desktop/*` 路由（含 `GET /local/desktop/events` 仅接受请求头令牌，符合 C04；`GET /local/desktop/tray/icon?unread=0|1` 以 `Literal["0", "1"]` 校验字符串查询参数）。
  - 新增 `src/conflua/bootstrap/desktop/pywebview/events.py`：`format_pywebview_event_script()` 与 `PyWebViewEventSink`，逐字复用原有远程访问与更新事件脚本。
  - `src/conflua/bootstrap/desktop/host/messages.py`：新增 `shell_messages(language)`。
  - `src/conflua/bootstrap/desktop/host/update/manager.py`、`src/conflua/bootstrap/remote_access.py`：改为通过 `DesktopUiEventSink` 发布事件，新增 `attach_event_sink()`，保留 `attach_window()` 兼容现有测试调用方；`pywebview/window.py` 改为显式挂载 `PyWebViewEventSink(window)`。
  - `src/conflua/bootstrap/desktop/pywebview/bridge.py`：`DesktopWindowBridge` 的外壳状态、关闭行为、更新与工作区动作改为委托 `DesktopShellService`。
  - 偏差说明：`src/conflua/interfaces/http/local_remote_access.py` 在基线 `945fe47c` 已支持 `GET /state?refresh=true` 且已有单测覆盖，未再重复修改；`desktop/scripts/mock_sidecar.py`（并行外壳开发文件）存在 7 处 `ruff` E501 行宽提示，未越界修改。
- 检查结果：
  - `uv run --locked --no-sync ruff format --check src tests`：通过（524 files already formatted）。
  - `uv run --locked --no-sync ruff check src tests`：通过（All checks passed!）。
  - `uv run --locked --no-sync mypy src tests`：通过（Success: no issues found in 521 source files）。
  - `uv run --locked --no-sync mypy migrations scripts/*.py`：通过（Success: no issues found in 16 source files）。
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`：通过（1644 passed in 102.28s；含新增 `tests/unit/bootstrap/test_desktop_api.py` 43 项，覆盖全部 18 个路由成功路径、4 类拒绝路径、SSE 拒收查询参数令牌、`lan_gate` 拦截 `403 local_only`、SSE 流格式与关闭、503 依赖缺失、PyWebView 脚本逐字比对、`DesktopWindowBridge` 委托）。
- 风险与阻塞：无代码阻塞。全仓 `make check` 会被并行中的 `desktop/scripts/mock_sidecar.py` E501 影响，待外壳开发修正后在验收复跑；PyWebView 源码冒烟待与 T02 集成后一并执行。
