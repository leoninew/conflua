# Task / 子任务 T02：desktop-host-sidecar

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 2，D02 / D09）；频道任务不适用。
- 交付目标与验收：
  - 提供无窗口桌面宿主模式 `conflua desktop-host`，供 Tauri 外壳以 sidecar 方式拉起，完成握手、单实例协作、看门狗与优雅关闭（A07）。
- 可写范围与前置依赖：
  - 可写：`src/conflua/bootstrap/desktop/host/sidecar.py`（新增）、`src/conflua/interfaces/cli.py`（注册隐藏子命令）、`src/conflua/bootstrap/desktop/host/` 内与宿主启动编排相关的模块（从 `pywebview/app.py` 抽出可复用的启动 / 收尾编排时同步调整 PyWebView 调用方）、对应 `tests/`。
  - 不可写：`web/`、`desktop/`、`packaging/`、`host/update/`（版本区分归 T05）。
  - 前置：T01（令牌、事件端口与 `/local/desktop/*` 路由）。
- 实施步骤与检查入口：
  1. **宿主编排复用**：把 `run_desktop` 中与窗口无关的启动 / 收尾步骤（日志、macOS shell 环境补全、设置加载、`DesktopInstanceLock`、`LocalApiServer`、远程运行时、更新管理器、插件同步、`runtime.json` 写入与清理、激活路由）抽到 `host` 层的宿主上下文，PyWebView 与 sidecar 共用；PyWebView 行为不变。
  2. **CLI 子命令**：`conflua desktop-host --shell tauri --parent-pid <pid>`，在帮助中隐藏；参数校验失败以非零退出。
  3. **握手协议**：stdout 每行一个 JSON 对象，`ready` / `error` / `activate` / `stopped` 四类事件，字段按计划 D02；日志只写文件，不写 stdout，避免污染协议；stdout 使用 UTF-8 且逐行 flush。
  4. **单实例协作**：获取 `desktop.lock` 失败时调用 `request_existing_instance_activation`，成功则以退出码 `3` 退出，失败则输出 `error`（复用 `_format_startup_notice` 的本地化文案）。
  5. **激活转发**：`/local/desktop/activate` 在 sidecar 模式下改为输出 `activate` 事件，由外壳负责窗口置前。
  6. **看门狗与关闭**：后台线程每秒检查父进程存活（复用 `is_process_alive`）；父进程消失、stdin EOF 或收到 `POST /local/desktop/shutdown` 时执行同一优雅关闭路径（可选下线通知 → 关闭远程运行时与更新管理器 → 停止服务 → 清理 `runtime.json` → 输出 `stopped`）。
  7. **测试**：协议序列化与字段完整性；锁冲突退出码 `3`；看门狗触发关闭；stdin EOF 关闭；关闭路径幂等；`error` 事件文案本地化。以子进程方式运行 `python -m conflua desktop-host` 的线程 / 集成测试，标注合适的 pytest marker。
  8. **检查**：`make check`、`make test`；手动运行 `uv run conflua desktop-host --shell tauri --parent-pid <当前 shell PID>` 观察握手输出，并用浏览器访问 `ready.url` 验证页面可用。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `945fe47c`（未提交，未动 `web/`、`desktop/`、`packaging/`、`host/update/`）。
- 实际变更与偏差：
  - 新增 `src/conflua/bootstrap/desktop/host/lifecycle.py`：抽出 `DesktopHostContext`、`prepare_desktop_host()`、`notify_desktop_offline()`、`register_runtime_host()`、`cleanup_runtime_endpoint()`，供 PyWebView 与 sidecar 共用；`src/conflua/bootstrap/desktop/pywebview/app.py` 改为复用上述辅助函数并保留既有单测 monkeypatch 入口，PyWebView 行为不变且**不挂载 `/local/desktop/*` 业务路由**（仅保留 `/local/desktop/activate`）。
  - 新增 `src/conflua/bootstrap/desktop/host/sidecar.py`：
    - `run_desktop_host(shell, parent_pid, ...)`：仅文件日志（临时置空 `sys.stdout` 规避 `console` handler 污染 JSON Lines，随后恢复并 `configure_console_encoding()`），UTF-8 逐行 flush 输出 `ready` / `error` / `activate` / `stopped`。
    - 接线 `mount_local_desktop_routes`：`generate_desktop_token()` 仅经 `ready.desktopToken` 交付；`SseDesktopEventBus` 通过 `attach_event_sink()` 同时挂载到 `DesktopUpdateManager` 与 `DesktopRemoteAccessRuntime`；`DesktopShellService` 注入真实 `app`、`notify_offline`、`on_shutdown`（统一幂等关闭路径）、托盘图标路径、语言、背景色与 `tray_available=True`。
    - 单实例协作：锁冲突且 `request_existing_instance_activation` 成功时静默以退出码 `3` 退出，失败则输出本地化 `error` 并退出码 `1`；`/local/desktop/activate` 在 sidecar 模式转发 `{"event":"activate"}`。
    - 幂等优雅关闭（`SidecarController`）：覆盖 `POST /local/desktop/shutdown`、父进程看门狗（`is_process_alive` 每秒轮询）与 stdin EOF；关闭顺序为可选下线通知 → `event_bus.close()` → 关闭更新管理器与远程运行时 → 停止 `LocalApiServer` → 清理 `runtime.json` → 输出唯一一次 `{"event":"stopped"}`。
  - 修改 `src/conflua/interfaces/cli.py`：注册隐藏子命令 `desktop-host --shell tauri --parent-pid <pid>`（在 `--help` 中隐藏，非法参数返回退出码 `2`）。
  - 新增 `tests/unit/bootstrap/test_desktop_sidecar.py`（9 项用例）：覆盖协议序列化、D02 `ready`/`error` 字段与本地化、`SidecarController` 并发幂等、CLI 隐藏与参数校验、锁冲突退出码 `3`/失败 `error`、启动失败 `error`、看门狗关闭、PyWebView 不挂载 `/local/desktop/*` 守卫，以及 2 项 `@pytest.mark.thread` 子进程集成测试（握手、`/static/` 200、`/local/desktop/shell` 403/200、令牌不写入 `runtime.json` 与 `logs/conflua.log`、二次启动退出码 `3` 触发 `activate`、stdin EOF 与父进程终止看门狗退出码 `0`）。
  - 偏差说明：`desktop/scripts/mock_sidecar.py`（并行外壳开发文件）此前报告的 7 处 E501 未越界修改；已与 `desktop/src/protocol.rs` 只读核对，D02 全部字段名完全对齐。
  - **第一阶段验收与跨端联调修正（2026-12-23 13:42 主责收口）**：
    - `host/sidecar.py`：新增 `ready_emitted` 标志，确保 `LocalApiServer.start()` 等 `ready` 发出前失败时 `finally` 不先输出 `{"event":"stopped"}` 再输出 `error`（修复验收 P1 协议缺陷）；挂载 `local_remote_access_router` 并绑定 `app.state.local_remote_access = remote_runtime.bridge`（修复前端实测 Tauri 模式下 `GET /local/remote-access/state?refresh=true` 返回 404 的缺陷，PyWebView 模式仍保持不挂载）。
    - `host/security.py`：校验全部 `Origin` 头（`request.headers.getlist("origin")`），补强多头防御。
    - 补充单测：`test_desktop_sidecar.py` 新增启动失败 `PortBindError` 仅输出 1 条 `error` 用例并在子进程集成测试中验证 `/local/remote-access/state?refresh=true` 返回 `200`；`test_desktop_api.py` 新增多 `Origin` 头拒绝用例。`ruff`、`mypy` 与 55 项定向 pytest 全部通过。
- 检查结果：
  - `uv run --locked --no-sync ruff format --check src tests`：通过（527 files already formatted）。
  - `uv run --locked --no-sync ruff check src tests`：通过（All checks passed!）。
  - `uv run --locked --no-sync mypy src tests`：通过（Success: no issues found in 524 source files）。
  - `uv run --locked --no-sync mypy migrations scripts/*.py`：通过（Success: no issues found in 16 source files）。
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`：通过（1653 passed in 154.30s）。
  - 手动冒烟（隔离临时 `HOME`/`USERPROFILE`，真实 `web/dist`）：`uv run --locked --no-sync conflua desktop-host --shell tauri --parent-pid <pid>` 输出合法 `ready` JSON 行，`/static/` 返回 `200`（3839 字节），带令牌 `GET /local/desktop/shell` 返回 `200`（`trayAvailable: true`），关闭 stdin 后输出 `{"event":"stopped"}`，退出码 `0`，日志中不含 `desktopToken`。
- 风险与阻塞：无代码阻塞；待 T03 外壳与 T04 前端联调及 T05 打包（`conflua-cli.exe desktop-host`）。
