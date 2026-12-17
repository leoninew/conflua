# Plan / 计划：desktop-window-and-shell-ux

最后修改时间: 2026-12-17 16:40:00

## Review status / 审查状态

Accepted (`rev1`)

## Links / 关联文档

- Intent: [20261217-desktop-window-and-shell-ux.md](../intent/20261217-desktop-window-and-shell-ux.md)
- Tasks:
  - [T01-python-window-state-single-instance-and-workspace-open.md](../task/20261217-desktop-window-and-shell-ux/T01-python-window-state-single-instance-and-workspace-open.md)
  - [T02-python-desktop-tray-and-close-behavior.md](../task/20261217-desktop-window-and-shell-ux/T02-python-desktop-tray-and-close-behavior.md)
  - [T03-web-ui-zoom-desktop-bridge-and-i18n.md](../task/20261217-desktop-window-and-shell-ux/T03-web-ui-zoom-desktop-bridge-and-i18n.md)
  - [T04-web-desktop-settings-workspace-menus-and-help-docs.md](../task/20261217-desktop-window-and-shell-ux/T04-web-desktop-settings-workspace-menus-and-help-docs.md)（本轮负责设置页、退出弹窗与 App 总装）
  - [T05-web-workspace-open-menus-and-help-docs.md](../task/20261217-desktop-window-and-shell-ux/T05-web-workspace-open-menus-and-help-docs.md)（本轮负责项目/频道目录快捷打开入口与中英文帮助文档）
  - [T06-lead-review-and-full-verification.md](../task/20261217-desktop-window-and-shell-ux/T06-lead-review-and-full-verification.md)

## Architecture and frozen interfaces / 架构与冻结接口

### 1. 窗口几何持久化与多屏可视边界保护（`T01`）

- 新增 `src/conflua/bootstrap/desktop_window_state.py`：
  - 持久化路径：`user_root / "desktop-window.json"`（原子写 `NamedTemporaryFile` + `os.replace`，损坏或缺失安全回落默认态）。
  - `CloseBehavior = Literal["ask", "minimize_to_tray", "exit"]`。
  - `DesktopWindowState(width: int = 1200, height: int = 800, x: int | None = None, y: int | None = None, maximized: bool = False, close_behavior: CloseBehavior = "ask")`。
  - `ScreenRect(x: int, y: int, width: int, height: int)`、`RestoredWindowGeometry(width: int, height: int, x: int | None, y: int | None, maximized: bool)`。
  - `extract_screen_rects(webview_api: Any) -> list[ScreenRect]`：读取 `getattr(webview_api, "screens", None)`（非列表/空/非法尺寸安全忽略）。
  - `resolve_restored_window_geometry(state, screens, *, default_width=1200, default_height=800, min_width=900, min_height=600) -> RestoredWindowGeometry`：
    - 强制 `width >= min_width`、`height >= min_height`；
    - `screens` 非空且 `x/y` 均非空时，要求标题栏矩形 `(x, y, width, min(height, 80))` 与至少一块屏幕存在 `>= 120px` 水平重叠与 `>= 40px` 垂直重叠且 `y >= screen.y - 20`；若全部越界（外接屏拔出），安全回落到主屏 `screens[0]` 居中（宽高不超过主屏尺寸，且 `maximized=False`）；命中屏幕时夹紧宽高并保留 `maximized`；
    - `screens` 为空（单测/无屏环境）时，校验合理坐标范围（`-10000 < x < 30000`）并回落默认居中。
  - `DesktopWindowStateStore(user_root: Path)`：线程安全 `load()`、`save()`、`update_geometry(...)`（最大化期间不覆盖普通窗口宽高坐标，且忽略最小化离屏坐标 `<= -10000`）、`set_close_behavior(behavior)`。
- 窗口创建与事件追踪（`desktop_bridge.py`）：
  - 创建窗口时传入恢复的 `width`/`height`（以及非空时的 `x`/`y`），`min_size=(900, 600)`；
  - `reveal_window()` 调用 `window.show()` 后若 `restored.maximized` 为真，安全调用 `window.maximize()`；
  - 挂载 `window.events.resized`、`window.events.moved`（及若存在的 `maximized`/`restored`），通过 300ms 防抖保存，并在关闭/隐藏前 flush。

### 2. 单实例重复启动唤起置前（`T01`）

- `src/conflua/bootstrap/desktop_runtime.py`：
  - `write_runtime_endpoint(user_root, url, *, pid=None, activation_token=None)`：向后兼容，传入 `activation_token` 时写入 `"activationToken"` 字段（POSIX `0o600`）。
  - 新增 `RuntimeEndpoint(pid: int, url: str, activation_token: str | None = None)` 与 `read_runtime_endpoint_info(user_root: Path) -> RuntimeEndpoint | None`（保留 `read_runtime_endpoint()` 签名和行为不变）。
  - 新增 `ACTIVATION_TOKEN_HEADER = "X-Conflua-Activation-Token"` 与 `request_existing_instance_activation(user_root: Path, *, timeout_seconds: float = 2.0) -> bool`：
    - 仅向环回地址（`127.0.0.1`/`localhost`/`::1`）的 `POST {url}/local/desktop/activate` 发送带 `X-Conflua-Activation-Token` 头的请求，使用 `urllib.request.build_opener(urllib.request.ProxyHandler({}))` 绕过系统代理；HTTP 200 返回 `True`，其余错误/超时返回 `False`。
- `src/conflua/bootstrap/desktop_server.py`：
  - 新增 `mount_desktop_activation_route(app: FastAPI, *, activation_token: str, on_activate: Callable[[], None]) -> None`：校验 `request.client.host in {"127.0.0.1", "::1", "localhost", "testclient"}` 与 `hmac.compare_digest(header, activation_token)`，通过后调用 `on_activate()` 并返回 `{"status": "activated"}`，否则返回 HTTP 403。
- `src/conflua/bootstrap/desktop.py`：
  - `run_desktop()` 生成 `secrets.token_hex(24)` 写入 `runtime.json` 并在 `isinstance(app, FastAPI)` 时挂载 `/local/desktop/activate`，激活回调负责显示、还原并置前主窗口（Windows 支持 `restore()`/`show()` + 安全前台激活，macOS 支持 `AppKit` 激活，异常吞吐记日志）。
  - `main()` 捕获 `DesktopInstanceAlreadyRunningError` 时先调用 `request_existing_instance_activation(active_user_root)`，成功则记录信息日志并直接返回（进程退出码 `0`，不弹错误框）；失败再回落原有 `_show_startup_error` + `SystemExit(1)`。

### 3. 安全白名单目录打开（`T01` + `T03` + `T05`，安全红线 D01）

- **禁止前端传入任意路径字符串**：Bridge 方法仅接受 `room_id: str` 与可选 `channel_id: str | None = None`。
- 新增 `src/conflua/bootstrap/desktop_shell_actions.py`：
  - `DesktopWorkspaceActionService(app: FastAPI | None)`：
    - `open_in_explorer(room_id: str, channel_id: str | None = None) -> dict[str, Any]`
    - `open_in_terminal(room_id: str, channel_id: str | None = None) -> dict[str, Any]`
  - 通过 `DesktopAppServices.from_app(app).database` → `create_repository_scope(database)` 查询已登记的 `Room`（及可选 `Channel` via `resolve_channel`）：目标路径为 `channel.working_path or room.workspace_path`（仅传 `room_id` 时取 `room.workspace_path`）。
  - 校验路径非空、`Path(target).expanduser().resolve().is_dir()` 为真；否则返回 `{"status": "missing_path", "code": "workspace_path_not_found"}`。房间/频道不存在返回 `{"status": "not_found", "code": "room_not_found" | "channel_not_found"}`。
  - 启动系统进程严格 `shell=False`：
    - Explorer：Windows `os.startfile(str(resolved))`；macOS `subprocess.Popen(["open", str(resolved)], close_fds=True)`；Linux `subprocess.Popen(["xdg-open", str(resolved)], close_fds=True)`。
    - Terminal：Windows 优先 `wt.exe -d <dir>`（若 `shutil.which("wt.exe")` 存在），否则 `pwsh` / `powershell.exe`（`["powershell.exe", "-NoExit"]`）或 `cmd.exe`（`["cmd.exe", "/K"]`）并通过 `cwd=str(resolved)` 与 `creationflags=CREATE_NEW_CONSOLE` 启动（绝不向命令行字符串拼接用户路径！）；macOS `["open", "-a", "Terminal", str(resolved)]`；Linux 依次检测 `x-terminal-emulator`/`gnome-terminal`/`konsole`/`xfce4-terminal`/`xterm` 并传 `cwd=str(resolved)`，均缺失返回 `{"status": "unsupported", "code": "terminal_unavailable"}`。
  - 前端入口守卫：`isDesktopShell() && !activePeer.value`（纯浏览器、Android、以及桌面端控制远程 PC 时均绝不显示）。

### 4. 系统托盘、未读指示与关闭行为（`T02` + `T03` + `T04`）

- 新增 `src/conflua/bootstrap/desktop_tray.py`：
  - 不引入新第三方依赖（直接复用 PyWebView WinForms `System.Windows.Forms.NotifyIcon` + 已内置 `Pillow` 生成正常/未读带点 `.ico`；macOS 若 `AppKit` 可用可通过主线程调度构建状态栏菜单，不可用或无图形/单测环境自动回落 `NullTrayController` 且 `available=False`）。
  - `DesktopTrayController` Protocol：
    - `available: bool`
    - `start(window: Any) -> None`
    - `set_unread(has_unread: bool, unread_channel_count: int = 0) -> None`
    - `stop() -> None`
  - 托盘菜单与交互：点击/双击恢复置前主窗口；右键菜单包含「打开 Conflua / Open Conflua」与「退出 Conflua / Quit Conflua」；退出前务必销毁 `NotifyIcon` 防残留；`desktop_messages.py` 补齐 `trayOpen`、`trayQuit`、`trayTooltip`、`trayTooltipUnread`、`trayTooltipUnreadCount`（Tooltip 严格截断 `<= 63` 字符）。
- `DesktopExitBridge` 与 `DesktopWindowBridge` 扩展（`T02`）：
  - `DesktopWindowBridge` 新增：
    - `desktop_shell_get_state() -> {"trayAvailable": bool, "closeBehavior": CloseBehavior, "platform": str}`
    - `desktop_shell_set_close_behavior(behavior: str) -> {"trayAvailable": bool, "closeBehavior": CloseBehavior, "platform": str}`
    - `desktop_shell_set_unread_state(has_unread: bool, unread_channel_count: int = 0) -> {"status": "ok"}`
    - `minimize_to_tray(remember: bool = False) -> {"status": "minimized" | "unsupported"}`
    - `open_workspace_in_explorer(room_id: str, channel_id: str | None = None) -> dict[str, Any]`（`T01` 注册）
    - `open_workspace_in_terminal(room_id: str, channel_id: str | None = None) -> dict[str, Any]`（`T01` 注册）
  - `confirm_exit(close_sessions: bool = False, remember_exit: bool = False)`：向后兼容；`remember_exit=True` 时先保存 `close_behavior="exit"`。
  - `_on_closing()` 关闭策略：
    - 若从托盘菜单「退出」触发（`request_quit()`）：忽略最小化策略，按正常退出逻辑执行（无活跃会话直接退出，有活跃会话弹退出确认弹窗且 `canMinimizeToTray=False`）。
    - 若点击窗口 `×` 且 `tray.available` 为真：
      - `close_behavior == "minimize_to_tray"`：flush 窗口几何并 `window.hide()`，返回 `False`；
      - `close_behavior == "ask"`：触发 `window.__confluaRequestDesktopExit({activeSessionCount: N, canMinimizeToTray: true})`（即使 `active_count == 0` 也展示轻量询问弹窗）；
      - `close_behavior == "exit"`：走既有退出逻辑（`active_count == 0` 直接退，否则弹 `canMinimizeToTray=False` 的退出确认弹窗）。
    - 若 `tray.available` 为假（含所有既有单元测试 mock）：**100% 保持既有行为与精确脚本字符串**（`active_count == 0` 直接退，`active_count > 0` 调用 `window.__confluaRequestDesktopExit({activeSessionCount: N})`）。

### 5. 前端界面缩放、桌面桥接与 i18n 冻结（`T03` + `T04` + `T05`）

- `web/src/services/cacheKeys.ts`：`ClientResource` 新增 `"ui-zoom"`（`conflua:client:ui-zoom`）。
- `web/src/services/uiZoom.ts`（新增）：
  - `UI_ZOOM_STEPS = [85, 90, 95, 100, 105, 110, 115, 120, 125, 130] as const`（默认 `100`）；
  - 写入 `document.documentElement.style.zoom = percent === 100 ? "" : `${percent}%`` 及 CSS 变量 `--ui-zoom`；
  - `initUiZoom()` 恢复本地档位并监听 `Ctrl/Cmd + +/=`, `Ctrl/Cmd + -`, `Ctrl/Cmd + 0`（含小键盘 `NumpadAdd`/`NumpadSubtract`/`Numpad0`），避让 `isShortcutRecording()`、IME 组合态、`altKey`、移动端视口与 Android 壳，命中时 `preventDefault()`。
- `web/src/services/desktopShellUx.ts`（新增）：
  - 声明全局 `PyWebViewApi` 新方法签名；
  - 导出 `DesktopCloseBehavior`、`DesktopShellState`、`DesktopWorkspaceOpenResult`、`canOpenLocalDesktopWorkspace`（响应式判定 `isDesktopShell() && !activePeer.value`）、`fetchDesktopShellState`、`saveDesktopCloseBehavior`、`syncDesktopUnreadState`、`openWorkspaceInExplorer`、`openWorkspaceInTerminal`、`initDesktopShellUnreadBridge`（订阅 `subscribeUnreadSummary` 自动推送托盘未读状态）。
- `web/src/services/desktopExit.ts`（扩展）：
  - 支持 `canMinimizeToTray?: boolean`、`rememberChoice`、`minimizing`、`minimizeToTray()`；仅当 `rememberChoice === true` 时才向 `api.confirm_exit(closeSessions, true)` 传第二个参数，保持既有单参调用 100% 兼容。
- `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`（`T03` 一次性冻结全部 key）：
  - `settings.zoomTitle`、`settings.zoomHint`、`settings.zoomOut`、`settings.zoomIn`、`settings.zoomReset`
  - `desktopShell.title`、`desktopShell.navLabel`、`desktopShell.closeBehaviorLabel`、`desktopShell.closeBehaviorHint`、`desktopShell.closeBehaviorAsk`、`desktopShell.closeBehaviorMinimize`、`desktopShell.closeBehaviorExit`、`desktopShell.trayUnavailableHint`、`desktopShell.closeBehaviorSaved`、`desktopShell.openInExplorer`、`desktopShell.openInTerminal`、`desktopShell.openPathMissing`、`desktopShell.openTerminalUnavailable`、`desktopShell.openFailed`
  - `desktopExit.closePrompt`、`desktopExit.minimizeToTray`、`desktopExit.rememberChoice`

## Parallelism and dependency waves / 并行与依赖波次

- **Wave A（立即并行，零文件重叠）**：
  - `UX3-T01`（`桌面端开发`）：Python 窗口几何持久化 + 单实例激活 + 安全白名单目录打开 + 单测
  - `UX3-T03`（`前端开发-1`）：前端 `cacheKeys` + `uiZoom` + `desktopShellUx` + `desktopExit` 扩展 + 全量中英文 i18n 冻结 + 单测
- **Wave B（`T01`/`T03` 审查通过后并行，零文件重叠）**：
  - `UX3-T02`（`桌面端开发`，依赖 `T01`）：Python 系统托盘控制器 + 未读图标 + 关闭行为与 `DesktopExitBridge`/`DesktopWindowBridge` 集成 + 单测
  - `UX3-T04`（`前端开发-2`，依赖 `T03`）：`AppearanceSettingsCard` PC 缩放控件、`DesktopShellSettingsCard`、`settingsNavigation`、`SettingsPage`、`DesktopExitDialog`、`App.vue` 总装 + 单测
  - `UX3-T05`（`前端开发-3`，依赖 `T03`）：`RoomSwitcher`、`RoomOverviewDialog`、`RoomOverviewItem`、`ChannelBar`、`RoomPage` 目录打开入口 + 单测 + 4 篇中英文帮助文档
- **Wave C（Lead 独立审查验收）**：
  - `UX3-T06`（`产品`）：真实 diff 审查 + Python 全量门禁（`pytest`/`mypy`/`ruff`）+ Web 全量门禁（`typecheck`/`lint`/`format`/`test`/`build`）+ `git diff --check` + 验收报告

## Verification plan / 验证计划

1. Python 门禁：`uv run pytest`、`uv run mypy src`、`uv run ruff check src tests`、`uv run ruff format --check src tests`
2. Web 门禁：`pnpm --dir web typecheck`、`pnpm --dir web lint`、`pnpm --dir web format`、`pnpm --dir web test`、`pnpm --dir web build`
3. 仓库卫生：`git diff --check`
4. 逐项核对 Intent A01–A06 与安全红线 D01。
