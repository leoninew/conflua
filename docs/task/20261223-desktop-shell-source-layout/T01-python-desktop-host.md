# Task / 子任务 T01：python-desktop-host

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-desktop-shell-source-layout.md)、[计划](../../plan/20261223-desktop-shell-source-layout.md)（修订 1，D01 / D02 / D06）；频道任务不适用。
- 交付目标与验收：
  - 将 `conflua.bootstrap.desktop*` 重组为 `conflua.bootstrap.desktop.host` 与 `conflua.bootstrap.desktop.pywebview` 两个子包，行为零变更（A01）。
  - 新增依赖方向守护测试，证明 `host` 不导入外壳依赖、不反向导入 `pywebview`（A02）。
  - Python 门禁全绿（A06）。
- 可写范围与前置依赖：
  - 可写：`src/conflua/bootstrap/desktop*.py`、`src/conflua/bootstrap/desktop_update/`、新建 `src/conflua/bootstrap/desktop/`、`src/conflua/desktop.py`（仅导入）、`src/conflua/bootstrap/http.py`、`src/conflua/interfaces/cli.py`、`src/conflua/interfaces/client.py`（仅导入）、`tests/`（导入与 patch 目标字符串、新增守护测试）。
  - 不可写：`web/`、`packaging/`、`scripts/`、`mobile/`、`src/conflua/bootstrap/remote_access.py` 的逻辑（如需改导入可改导入行）。
  - 无前置依赖。
- 实施步骤与检查入口：
  1. **整包移动**：`git mv src/conflua/bootstrap/desktop_update src/conflua/bootstrap/desktop/host/update`，并把包内 `conflua.bootstrap.desktop_update.*` 导入改为新路径。
  2. **一对一移动**：`desktop_server.py → host/server.py`、`desktop_runtime.py → host/runtime.py`、`desktop_shell_actions.py → host/shell_actions.py`、`desktop_messages.py → host/messages.py`、`desktop_window_state.py → host/window_state.py`（先 `git mv` 保留历史，再拆分）。
  3. **按归属拆分**（逐字搬移函数体，不改实现）：

     | 原位置 | 符号 | 目标 |
     | --- | --- | --- |
     | `desktop.py` | `_active_exit_session_ids`、`_desktop_exit_session_service`、`_publish_exit_notifications`、`EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS` | `host/exit_flow.py` |
     | `desktop.py` | `DesktopExitBridge`、`run_desktop`、`main`、`EXIT_BRIDGE_REPLY_GRACE_SECONDS`、`WINDOW_REVEAL_TIMEOUT_SECONDS` | `pywebview/app.py` |
     | `desktop_bridge.py` | `_serialize_exit_failures` | `host/exit_flow.py` |
     | `desktop_bridge.py` | `resolve_initial_directory` | `host/dialog_paths.py` |
     | `desktop_bridge.py` | `DesktopPathBridge`、`DesktopWindowBridge`、文件对话框协议类型 | `pywebview/bridge.py` |
     | `desktop_bridge.py` | `_enable_windows_context_menu`、`_exit_confirmation_script`、`_show_window_and_blur_brand`、Win32 / AppKit 激活、`activate_desktop_window`、`_coerce_window_metric`、`_mount_desktop_window`、`_attach_window_lifecycle`、`_attach_geometry_persistence` | `pywebview/window.py` |
     | `desktop_window_state.py` | `extract_screen_rects` | `pywebview/window.py` |
     | `desktop_startup.py` | `_is_frozen`、`_resolve_state_root`、`_initial_background_color`、`_desktop_language`、`_configured_language`、`_startup_language`、`_format_startup_notice`、背景色常量 | `host/startup.py` |
     | `desktop_startup.py` | `_load_webview_api`、`_prepare_desktop_launch`、`_start_webview`、`_show_startup_error` | `pywebview/launch.py` |
     | `desktop_tray.py` | `format_tray_tooltip`、`render_tray_icon_bytes`、`_build_fallback_icon`、`_resolve_tray_icon_path`、`DesktopTrayController`、`NullTrayController`、图标常量 | `host/tray.py` |
     | `desktop_tray.py` | `_WinFormsBindings`、`_load_winforms_bindings`、`WinFormsTrayController`、`create_desktop_tray` | `pywebview/tray.py` |

  4. **导入迁移**：更新 `src/` 内全部导入；`src/conflua/desktop.py` 改为 `from conflua.bootstrap.desktop.pywebview.app import main as desktop_main`；不保留旧路径门面。原 `desktop.py` 的 `__all__` 若仅服务测试导入，迁移后删除并让测试直接从新模块导入。
  5. **测试迁移**：更新 21 个测试文件的 `import` 与 11 个文件中的字符串 patch 目标；patch 目标必须指向**被调用方查找名称的模块**（例如 `run_desktop` 使用的名称应 patch `pywebview.app` 中的引用），不得削弱或删除断言。
  6. **守护测试**：新增 `tests/unit/bootstrap/test_desktop_layering.py`，以 AST 扫描 `conflua/bootstrap/desktop/host/**/*.py`，断言不存在对 `webview`、`clr`、`System`、`AppKit` 的 `import` / `from` 导入或 `importlib.import_module` 字符串调用，且不导入 `conflua.bootstrap.desktop.pywebview`。
  7. **检查**：`uv run ruff check`、`uv run ruff format --check`、`uv run mypy`、`uv run pytest`（或 `make check` + `make test`）；`git diff -M --stat` 确认移动识别为重命名；`python -m conflua.desktop` 源码启动人工冒烟（窗口、托盘、退出确认）。
  - 注意：
    - 循环导入风险：`pywebview/bridge.py` 原通过 `TYPE_CHECKING` 引用 `DesktopExitBridge`，迁移后改为引用 `pywebview.app`，保持仅类型期导入。
    - `host/shell_actions.py` 依赖 `host/server.DesktopAppServices`，属于 `host` 内部依赖，允许。
    - PyInstaller 依据静态导入收集模块，新路径均为静态导入；若存在仅运行时字符串导入的桌面模块需在 T03 同步 `hiddenimports`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `1baca124`（未提交，未动 `web/`）。
- 实际变更与偏差：
  - 先执行 `git mv` 保留 15 个文件移动历史（`desktop_update/` → `desktop/host/update/`、`desktop_server.py` / `desktop_runtime.py` / `desktop_shell_actions.py` / `desktop_messages.py` / `desktop_window_state.py` / `desktop_startup.py` / `desktop_tray.py` → `desktop/host/`、`desktop.py` / `desktop_bridge.py` → `desktop/pywebview/`），再按 T01 表格逐字拆分新建 `host/exit_flow.py`、`host/dialog_paths.py`、`pywebview/launch.py`、`pywebview/tray.py`、`pywebview/window.py` 及三个仅含包说明的 `__init__.py`（无旧路径门面，删除原 `desktop.py` 的 `__all__`）。
  - 保留全部符号名（含 `_` 前缀）与 logger 名 `conflua.desktop`；仅更新 `src/conflua/desktop.py`、`src/conflua/interfaces/cli.py`、`src/conflua/interfaces/client.py` 与 `desktop/` 包内导入。
  - 更新 11 个受影响测试文件的导入与字符串 patch 目标（`test_desktop.py`、`test_desktop_runtime.py`、`test_desktop_shell_actions.py`、`test_desktop_tray.py`、`test_desktop_update.py`、`test_desktop_window_state.py`、`test_remote_access.py`、`test_desktop_exit.py`、`test_agent_setup_routes.py`、`test_desktop_build.py`、`test_desktop_entrypoint.py`），未削弱或删除断言。
  - 新增 AST 依赖方向守护测试 `tests/unit/bootstrap/test_desktop_layering.py`，断言 `host/**/*.py` 不导入 `webview`、`clr`、`System`、`AppKit` 与 `conflua.bootstrap.desktop.pywebview`（含 `import_module` 字符串调用与相对导入越界）。
  - 偏差说明：`tests/unit/bootstrap/test_desktop.py` 原先通过 `"conflua.bootstrap.desktop.socket.socket"` / `uvicorn.Server` / `threading.Thread` 间接触及共享模块对象，迁移后改为精准 patch `conflua.bootstrap.desktop.host.server.*`（及 `host.exit_flow.time.*`）；经 `ruff format` 折行修正 4 个测试文件的导入排序与超长 patch 行。
  - `git diff -M --stat HEAD -- src/ tests/` 显示 12 个文件识别为重命名；`desktop_bridge.py`、`desktop_startup.py`、`desktop_tray.py` 因按设计大幅拆出到 `pywebview/window.py`、`pywebview/launch.py`、`pywebview/tray.py`，工作区 diff 相似度低于默认阈值，`git status --short src/ tests/` 中全部 15 个 `git mv` 仍标记为 `R`/`RM`。
- 检查结果：
  - `uv run --locked --no-sync ruff check`：通过（All checks passed!）。
  - `uv run --locked --no-sync ruff format --check`：通过（1273 files already formatted）。
  - `uv run --locked --no-sync mypy src tests`：通过（Success: no issues found in 516 source files）。
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`：通过（1601 passed in 85.66s）。
  - 旧路径静态核对（`rg -n "bootstrap\.desktop_(bridge|messages|runtime|server|shell_actions|startup|tray|update|window_state)|bootstrap\.desktop[\"'\s:]|from conflua\.bootstrap import desktop\b" src/ tests/`）：零残留。
- 风险与阻塞：无代码阻塞；源码窗口手工冒烟（`python -m conflua.desktop`）待集成验收或人工确认。
