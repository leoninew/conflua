# Task / 任务：T01-python-window-state-single-instance-and-workspace-open

最后修改时间: 2026-12-17 16:40:00

## Task status / 任务状态

In Review（频道任务 `0SJ9F0SXM01ZZ` 保持 `in_progress` 待审查验收）

## Links / 关联文档

- Plan: [20261217-desktop-window-and-shell-ux.md](../../plan/20261217-desktop-window-and-shell-ux.md)
- Intent: [20261217-desktop-window-and-shell-ux.md](../../intent/20261217-desktop-window-and-shell-ux.md)

## Goal / 目标

完成 PC 桌面壳 Python 侧基础能力：窗口几何/最大化持久化与多屏可视边界回落、单实例重复启动环回激活置前、以及严格遵守安全红线 D01 的数据库白名单目录打开服务与 `DesktopWindowBridge` 接线，并补充完整单元测试。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `src/conflua/bootstrap/desktop_window_state.py`（新增）
  - `src/conflua/bootstrap/desktop_shell_actions.py`（新增）
  - `src/conflua/bootstrap/desktop_runtime.py`
  - `src/conflua/bootstrap/desktop_server.py`
  - `src/conflua/bootstrap/desktop_bridge.py`
  - `src/conflua/bootstrap/desktop.py`
  - `tests/unit/bootstrap/test_desktop_window_state.py`（新增）
  - `tests/unit/bootstrap/test_desktop_shell_actions.py`（新增）
  - `tests/unit/bootstrap/test_desktop_runtime.py`
  - `tests/unit/bootstrap/test_desktop.py`
  - 本任务单（回填交付证据）
- **禁止修改**：`web/`、`help/`、`mobile/`、其他 `src/` 目录及 `desktop_tray.py`（留待 `T02`）；禁止新增第三方依赖；禁止运行 `git commit` / `git push`。

## Implementation details / 实施要求

1. **`src/conflua/bootstrap/desktop_window_state.py`**：
   - 实现 `WINDOW_STATE_FILENAME = "desktop-window.json"`、`CloseBehavior = Literal["ask", "minimize_to_tray", "exit"]`、`DesktopWindowState`、`ScreenRect`、`RestoredWindowGeometry`、`extract_screen_rects`、`resolve_restored_window_geometry`、`DesktopWindowStateStore`（原子写、防损坏回落、最大化不覆盖普通尺寸/坐标、忽略 `<= -10000` 最小化离屏坐标）。
2. **`src/conflua/bootstrap/desktop_runtime.py` & `desktop_server.py` & `desktop.py`**：
   - `write_runtime_endpoint` 增加可选 `activation_token: str | None = None`（写入 `"activationToken"`，POSIX `0o600`）；新增 `RuntimeEndpoint`、`read_runtime_endpoint_info`、`ACTIVATION_TOKEN_HEADER = "X-Conflua-Activation-Token"`、`request_existing_instance_activation`（校验环回 host + `ProxyHandler({})` 绕过系统代理，200 返回 `True`）。
   - `desktop_server.py` 新增 `mount_desktop_activation_route(app, *, activation_token, on_activate)` 暴露 `POST /local/desktop/activate`（校验环回客户端 host 与 `hmac.compare_digest`）。
   - `desktop.py` 在 `run_desktop()` 中生成随机 `activation_token`、创建 `DesktopWindowStateStore(active_user_root)` 与 `DesktopWorkspaceActionService(app)`、挂载激活路由并实现 `activate_window()`（先 `show()`/`restore()`，再按平台安全置前）；`main()` 遇到 `DesktopInstanceAlreadyRunningError` 先尝试 `request_existing_instance_activation(active_user_root)`，成功直接 `return`（退出码 `0`，不弹错误框）。
3. **`src/conflua/bootstrap/desktop_shell_actions.py`**：
   - 实现 `DesktopWorkspaceActionService(app: FastAPI | None)` 的 `open_in_explorer(room_id, channel_id=None)` 与 `open_in_terminal(room_id, channel_id=None)`：
     - 严禁接受任意路径参数，必须通过 `Database` 查询已登记 `Room`/`Channel` 解析路径，校验 `resolved.is_dir()`；
     - `shell=False` 启动系统文件管理器或终端（Windows Terminal 优先 `wt.exe -d`，回退 `pwsh`/`powershell.exe`/`cmd.exe` 使用 `cwd=str(resolved)` 杜绝命令注入）。
4. **`src/conflua/bootstrap/desktop_bridge.py`**：
   - `DesktopWindowBridge` 接入可选 `workspace_actions: DesktopWorkspaceActionService | None = None`，暴露 `open_workspace_in_explorer` 与 `open_workspace_in_terminal`（与既有单测构造兼容）。
   - `_mount_desktop_window` 接入可选 `window_state_store: DesktopWindowStateStore | None = None`：从存储恢复并校验几何传入 `create_window`（无存储或无保存坐标时保持 `width=1200, height=800` 不传 `x`/`y`）；若 `maximized=True` 在 `reveal_window()` 显示后安全调用 `window.maximize()`；监听 `resized`/`moved`（防抖落盘）并提供窗口激活/刷新落盘辅助，确保 `test_desktop.py` 全部既有断言 100% 保持通过。

## Acceptance criteria / 验收标准

- 窗口尺寸/位置/最大化可持久化并在重启时恢复；外接屏坐标越界时安全回落主屏居中且不越界；损坏 JSON 安全回落默认态。
- 二次启动在有效 `runtime.json` + `activationToken` 时触发 `POST /local/desktop/activate` 唤起已有窗口并静默以退出码 `0` 退出；非法 token 或非环回请求被 HTTP 403 拒绝；激活失败时回落既有提示弹窗。
- 目录打开严格按 `room_id`/`channel_id` 白名单查库并校验目录存在，拒绝不存在房间/频道/目录，所有子进程 `shell=False` 且无命令拼接注入。
- 以下检查全部通过（`0 errors`）：
  - `uv run pytest tests/unit/bootstrap/test_desktop_window_state.py tests/unit/bootstrap/test_desktop_shell_actions.py tests/unit/bootstrap/test_desktop_runtime.py tests/unit/bootstrap/test_desktop.py`
  - `uv run mypy src`
  - `uv run ruff check src/conflua/bootstrap/desktop_window_state.py src/conflua/bootstrap/desktop_shell_actions.py src/conflua/bootstrap/desktop_runtime.py src/conflua/bootstrap/desktop_server.py src/conflua/bootstrap/desktop_bridge.py src/conflua/bootstrap/desktop.py tests/unit/bootstrap/test_desktop_window_state.py tests/unit/bootstrap/test_desktop_shell_actions.py tests/unit/bootstrap/test_desktop_runtime.py tests/unit/bootstrap/test_desktop.py`
  - `uv run ruff format --check <上述文件>`
  - `git diff --check`

## Delivery log / 交付记录

- **执行角色**：`桌面端开发`（SpecFlow #3 分配编号 `UX3-D01`，频道任务 `0SJ9F0SXM01ZZ`）
- **新增文件**：
  - `src/conflua/bootstrap/desktop_window_state.py`：实现 `DesktopWindowState`、`ScreenRect`、`RestoredWindowGeometry`、`extract_screen_rects`、`resolve_restored_window_geometry` 与线程安全原子持久化 `DesktopWindowStateStore`（`desktop-window.json`，多屏标题栏可见性校验与主屏居中回落、最大化期间保留普通几何、忽略 `<= -10000` 最小化离屏坐标、损坏 JSON 安全回落默认态）。
  - `src/conflua/bootstrap/desktop_shell_actions.py`：实现严格遵守 D01 白名单安全边界的 `DesktopWorkspaceActionService`（仅接受 `room_id` / 可选 `channel_id` 查库校验 `is_dir()`，全平台 `shell=False` 打开资源管理器与终端，终端通过 `cwd=str(resolved)` 启动杜绝命令注入；已按前端 `desktopShellUx.ts` 契约将成功返回对齐为 `{"status": "ok"}`）。
  - `tests/unit/bootstrap/test_desktop_window_state.py`：覆盖多屏提取、越界回落、最小尺寸夹紧、损坏 JSON、最大化与离屏坐标保护及关闭行为持久化测试。
  - `tests/unit/bootstrap/test_desktop_shell_actions.py`：覆盖真实 SQLite 查库、缺失房间/频道/目录拒绝、任意路径拒绝、`shell=False` 与 `cwd` 注入防护测试。
- **修改文件**：
  - `src/conflua/bootstrap/desktop_runtime.py`：扩展 `write_runtime_endpoint(..., activation_token=...)`（POSIX `0o600`），新增 `RuntimeEndpoint`、`read_runtime_endpoint_info`、`ACTIVATION_TOKEN_HEADER` 与 `request_existing_instance_activation`（仅允许环回地址并通过 `ProxyHandler({})` 绕过系统代理）。
  - `src/conflua/bootstrap/desktop_server.py`：新增 `mount_desktop_activation_route` 暴露 `POST /local/desktop/activate`（校验环回客户端与 `hmac.compare_digest`）。
  - `src/conflua/bootstrap/desktop_bridge.py`：为 `DesktopWindowBridge` 接入 `open_workspace_in_explorer` / `open_workspace_in_terminal`；新增 `activate_desktop_window`；扩展 `_mount_desktop_window` / `_attach_window_lifecycle` 恢复几何并在 `reveal_window()` 后安全 `maximize()`，挂载 `resized`/`moved`/`maximized`/`minimized`/`restored` 300ms 防抖保存与 flush，保持既有参数与 `_exit_confirmation_script` 100% 兼容。
  - `src/conflua/bootstrap/desktop.py`：在 `run_desktop()` 中生成 `activation_token`、装配 `DesktopWindowStateStore` 与 `DesktopWorkspaceActionService`、挂载激活路由并发布含 token 的 `runtime.json`；`main()` 在捕获 `DesktopInstanceAlreadyRunningError` 时先请求唤醒已有实例，成功静默返回（退出码 `0`），失败再回落既有错误提示框。
  - `tests/unit/bootstrap/test_desktop_runtime.py` & `tests/unit/bootstrap/test_desktop.py`：补充端点 token 读写、环回校验、代理绕过、`/local/desktop/activate` 鉴权、二次启动静默唤醒、窗口恢复与事件落盘、以及 Bridge 目录打开代理测试。
- **实测验证结果**：
  - `uv run pytest`：1367 passed in 62.91s
  - `uv run mypy src`：Success: no issues found in 354 source files
  - `uv run ruff check`：All checks passed!
  - `uv run ruff format --check`：1162 files already formatted
  - `git diff --check`：通过（exit code 0）
