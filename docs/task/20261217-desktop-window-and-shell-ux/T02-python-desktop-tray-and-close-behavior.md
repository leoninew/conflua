# Task / 任务：T02-python-desktop-tray-and-close-behavior

最后修改时间: 2026-12-17 16:40:00

## Task status / 任务状态

In Review（频道任务 `0SJ9F2HQM03WM` 保持 `in_progress` 待审查验收）

## Links / 关联文档

- Plan: [20261217-desktop-window-and-shell-ux.md](../../plan/20261217-desktop-window-and-shell-ux.md)
- Depends on: [T01-python-window-state-single-instance-and-workspace-open.md](./T01-python-window-state-single-instance-and-workspace-open.md)

## Goal / 目标

在 `T01` 基础上实现 Python 桌面端系统托盘控制器（Windows WinForms `NotifyIcon` + Pillow 未读圆点图标 + 打开/退出菜单，macOS/无图形/单测环境优雅降级）以及「关闭窗口行为（询问 / 最小化到托盘 / 直接退出）」与未读同步 Bridge 接口。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `src/conflua/bootstrap/desktop_tray.py`（新增）
  - `src/conflua/bootstrap/desktop_messages.py`
  - `src/conflua/bootstrap/desktop_bridge.py`
  - `src/conflua/bootstrap/desktop.py`
  - `tests/unit/bootstrap/test_desktop_tray.py`（新增）
  - `tests/unit/bootstrap/test_desktop.py`
  - 本任务单（回填交付证据）
- **禁止修改**：`web/`、`help/`、`mobile/`、`pyproject.toml`；禁止新增第三方依赖；禁止运行 `git commit` / `git push`。

## Implementation details / 实施要求

1. **`src/conflua/bootstrap/desktop_messages.py`**：
   - 为 `zh-CN` 与 `en` 补齐 `trayOpen`、`trayQuit`、`trayTooltip`、`trayTooltipUnread`、`trayTooltipUnreadCount`。
2. **`src/conflua/bootstrap/desktop_tray.py`**：
   - 实现 `render_tray_icon_bytes(base_icon_path: Path | None, *, unread: bool) -> bytes`：使用已内置 `Pillow` 加载 `conflua.png`/`conflua.ico`（缺失时绘制简洁默认图标）并在 `unread=True` 时右下角绘制清晰橙色提示点，输出 `.ico`（Windows）或 `.png` 字节流。
   - 实现 `format_tray_tooltip(language, *, has_unread: bool, unread_channel_count: int = 0) -> str`（确保长度 `<= 63` 字符以适配 WinForms `NotifyIcon.Text` 限制）。
   - 定义 `DesktopTrayController` Protocol、`NullTrayController`（`available = False`）、`WinFormsTrayController`（在 WinForms UI 线程通过 `form.BeginInvoke`/`Invoke` 创建并更新 `NotifyIcon` + `ContextMenuStrip`，点击/双击调 `on_show`，退出项调 `on_quit`，`stop()` 务必置 `Visible = False` 并 `Dispose()` 清理资源）、及安全工厂 `create_desktop_tray(...)`（异常时记录 warning 并回落 `NullTrayController`）。
3. **`src/conflua/bootstrap/desktop.py` & `desktop_bridge.py`**：
   - `DesktopExitBridge` 支持可选 `window_state_store` 与 `tray_controller`：
     - 新增 `request_quit()`（由托盘「退出」触发，跳过最小化到托盘直走正常退出/确认流程）；
     - 新增 `minimize_to_tray(remember: bool = False)`（隐藏窗口、清理 `_exit_dialog_open`，若 `remember=True` 持久化 `close_behavior="minimize_to_tray"`）；
     - `confirm_exit(close_sessions: bool = False, remember_exit: bool = False)` 向后兼容，`remember_exit=True` 时持久化 `close_behavior="exit"`；
     - `_on_closing()` 按计划 §4 处理 `minimize_to_tray` / `ask` / `exit`，且 **`tray.available` 为 `False` 时保持 100% 既有行为与 `_exit_confirmation_script(active_count)` 精确输出**；
     - 退出清理（`handle_confirmed_close` 与 `run_desktop` `finally`）务必调用 `tray.stop()`。
   - `DesktopWindowBridge` 暴露：
     - `desktop_shell_get_state()`
     - `desktop_shell_set_close_behavior(behavior: str)`
     - `desktop_shell_set_unread_state(has_unread: bool, unread_channel_count: int = 0)`
     - `minimize_to_tray(remember: bool = False)`
     - `confirm_exit(close_sessions: bool = False, remember_exit: bool = False)`

## Acceptance criteria / 验收标准

- 托盘可用时：`minimize_to_tray` 隐藏窗口不退出后端；`ask` 触发 `canMinimizeToTray: true` 弹窗；`exit` 与托盘菜单「退出」走正常退出流程；未读状态同步更新托盘图标与截断安全的 Tooltip。
- 托盘不可用/无图形环境优雅降级 `NullTrayController`，`desktop_shell_get_state().trayAvailable` 为 `False`，既有 `test_desktop.py` 全量通过零回归。
- 质量门禁全部通过（`pytest`、`mypy src`、`ruff check`、`ruff format --check`、`git diff --check`）。

## Delivery log / 交付记录

- **执行角色**：`桌面端开发`（SpecFlow #3 分配编号 `UX3-D02`，频道任务 `0SJ9F2HQM03WM`）
- **新增文件**：
  - `src/conflua/bootstrap/desktop_tray.py`：实现 `DesktopTrayController`、`NullTrayController`（`available=False`）、`WinFormsTrayController`（WinForms UI 线程 `BeginInvoke`/`Invoke` 创建并更新 `NotifyIcon` + `ContextMenuStrip`，左键/双击与「打开 Conflua」唤起置前，「退出 Conflua」触发 `request_quit()`，`stop()` 置 `Visible=False` 并 `Dispose()`）、`render_tray_icon_bytes`（复用内置 `Pillow` 生成正常/未读橙点 `.ico`/`.png` 图标）、`format_tray_tooltip`（严格截断 `<= 63` 字符）与安全降级工厂 `create_desktop_tray`。
  - `tests/unit/bootstrap/test_desktop_tray.py`：覆盖图标渲染与未读橙点像素校验、Tooltip 截断、`NullTrayController`、`WinFormsTrayController` UI 线程生命周期/菜单/语言切换/未读图标替换与资源释放、以及 `create_desktop_tray` 不可用环境降级测试。
- **修改文件**：
  - `src/conflua/bootstrap/desktop_messages.py`：为 `zh-CN` / `en` 补齐 `trayOpen`、`trayQuit`、`trayTooltip`、`trayTooltipUnread`、`trayTooltipUnreadCount`。
  - `src/conflua/bootstrap/desktop_bridge.py`：`DesktopWindowBridge` 新增 `desktop_shell_get_state`、`desktop_shell_set_close_behavior`、`desktop_shell_set_unread_state`、`minimize_to_tray(remember=False)` 与 `confirm_exit(close_sessions=False, remember_exit=False)`；`_exit_confirmation_script` 在 `can_minimize_to_tray=False` 时精确保持原脚本字符串，仅在 `True` 时追加 `canMinimizeToTray: true`；`_mount_desktop_window`/`_attach_window_lifecycle` 挂接托盘启动。
  - `src/conflua/bootstrap/desktop.py`：`DesktopExitBridge` 支持 `window_state_store`、`tray_controller`、`request_quit()` 与 `minimize_to_tray()`，`_on_closing()` 按 `minimize_to_tray` / `ask` / `exit` 执行策略（`tray.available == False` 时 100% 保持既有行为）；`run_desktop()` 装配并在 `handle_confirmed_close()` 与 `finally` 清理 `tray.stop()`。
  - `tests/unit/bootstrap/test_desktop.py`：新增 Bridge 状态/未读/关闭行为持久化、最小化到托盘、`ask` 模式 `canMinimizeToTray: true`、`remember_exit` 与托盘菜单 `request_quit()` 覆盖测试。
- **实测验证结果**：见全量门禁回报（`uv run pytest`、`uv run mypy src`、`uv run ruff check`、`uv run ruff format --check`、`git diff --check` 均通过）。
