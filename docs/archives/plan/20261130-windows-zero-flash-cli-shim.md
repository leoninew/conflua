# Plan / 计划：Windows 无黑窗闪动 GUI 与同步 CLI 转发垫片

最后修改时间: 2026-11-30 12:58:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 关联已接受意图：[20261130-windows-zero-flash-cli-shim.md](../intent/20261130-windows-zero-flash-cli-shim.md)（`seq: 140` 选定方案 2 并授权记录后实施）。
- 验收归属：`A01`（`console=False` 零闪窗 GUI）、`A02`（`conflua.com` 垫片与标准流/父控制台处理）、`A03`（单测、全量检查与真制品实测）、`A04`（桌面延后显窗与前端首屏去白屏）。

## Technical decisions / 技术设计与决策

1. **Windows `conflua.exe` 切换 `console=False`（`A01`）**：
   - 更新 `packaging/conflua.spec`，将 `EXE(..., console=True, ...)` 改为 `console=False`（macOS `.app` bundle 不受影响）。
   - 移除 `src/conflua/desktop.py` 中不再需要的 `_detach_private_console()`，保证无参 GUI 启动时不分配任何控制台窗口。
2. **新增极薄原生 Windows `conflua.com` 垫片（`A02`）**：
   - 新增 `packaging/conflua_com.cs`：通过 P/Invoke `GetCommandLineW` 保留原始命令行参数（跳过自身 `argv[0]` 避免二次转义破坏引号），设置 `SetConsoleCtrlHandler` 避免 Ctrl+C 提前杀死垫片，调用 `CreateProcessW`（`bInheritHandles=true`、`dwCreationFlags=0`）启动同目录 `conflua.exe`，`WaitForSingleObject` 同步等待并透传 `GetExitCodeProcess` 退出码。
   - 在 `scripts/binary.py` 新增 `build_windows_cli_shim(package: Path)`：定位 Windows 系统内置 `Framework64\v4.0.30319\csc.exe`（或 `Framework` / `PATH` 中的 `csc.exe`），将 `packaging/conflua_com.cs` 以 `/target:exe /platform:x64 /optimize+` 编译输出至 `package / "conflua.com"`。
3. **Windows 冻结态 CLI 父控制台按需附着（`A02`）**：
   - 在 `src/conflua/desktop.py` 新增 `_attach_parent_console()`：当冻结态 Windows 启动收到非空 CLI 参数且 `sys.stdin`/`sys.stdout`/`sys.stderr` 中任一为 `None`（即从无管道重定向的交互终端通过 `conflua.com` 或 `conflua.exe` 启动）时，调用 `kernel32.AttachConsole(ATTACH_PARENT_PROCESS)`，并仅针对仍为 `None` 的流打开 `CONIN$`/`CONOUT$`（不覆盖已继承的管道重定向句柄，随后调用 `configure_console_encoding()`）。
4. **打包校验与冒烟扩展（`A02`, `A03`）**：
   - `scripts/binary.py` 在 Windows 下先确保编译最新 `conflua.com`（在打包流程及 `--smoke` 时若缺失或源码更新则自动生成），`validate_package()` 强制校验 `conflua.com` 存在且拒绝 `conflua-gui.exe` 等额外 `.exe`/`.com` 文件；`smoke_cli()` 同时覆盖 `conflua.exe` 与 `conflua.com`。
   - 同步更新 `tests/unit/packaging/test_binary.py` 与 `tests/unit/packaging/test_desktop_entrypoint.py`。
5. **桌面延后显窗与前端首屏去白屏（`A04`）**：
   - `src/conflua/bootstrap/desktop.py`：`create_window` 传入与初始主题匹配的 `background_color`（暗色 `#101216` / 亮色 `#f5f7fa`）和 `hidden=True`，绑定 `window.events.loaded`（并配 3 秒超时兜底定时器）在页面加载完成后单次调用 `window.show()`。
   - `web/src/services/cacheKeys.ts` 与 `web/src/stores/preferences.ts`：新增 `conflua:app:appearance` 缓存键记录最近确认的 `theme` 与 `resolvedLanguage`，Store 初始化即同步读取。
   - `web/index.html`：首帧内联脚本优先读取 `conflua:app:appearance` 的 `theme`（无缓存再回退 `prefers-color-scheme`），避免系统主题与偏好相反时发生亮暗跳变。
   - `web/src/main.ts`：不再等待 `await preferences.load()` 才挂载 `#app`，改为立即挂载外壳并后台异步刷新偏好。

## Implementation steps / 实现步骤

1. 新增 `packaging/conflua_com.cs` 垫片源码。
2. 修改 `packaging/conflua.spec`（`console=False`）与 `src/conflua/desktop.py`（`_attach_parent_console` 替代 `_detach_private_console`）。
3. 更新 `scripts/binary.py` 编译并校验/冒烟 `conflua.com`。
4. 更新并补充 `tests/unit/packaging/test_binary.py` 与 `tests/unit/packaging/test_desktop_entrypoint.py` 单测。
5. 运行全套静态检查、单测、重新执行 PyInstaller 构建与 `--smoke`，并在真实交互式 `cmd.exe`、无参 GUI、及 stdio MCP 下实测验证。

## Files to change / 需修改文件

- `packaging/conflua_com.cs`（新增）
- `packaging/conflua.spec`
- `src/conflua/desktop.py`
- `scripts/binary.py`
- `tests/unit/packaging/test_binary.py`
- `tests/unit/packaging/test_desktop_entrypoint.py`
- `src/conflua/bootstrap/desktop.py`
- `tests/unit/bootstrap/test_desktop.py`
- `web/index.html`
- `web/src/main.ts`
- `web/src/style.css`
- `web/src/services/cacheKeys.ts`
- `web/src/stores/preferences.ts`
- `web/tests/stores/preferences.test.ts`

## Tasks and coordination / 子任务与协调

不适用（单任务实施）。

## Verification plan / 验证计划

- `uv run --locked --no-sync ruff format --check .`、`ruff check .`、`mypy src tests scripts/binary.py scripts/version-calc.py`、`pytest`、`git diff --check`。
- 重建 Windows 桌面包后执行 `uv run --locked --no-sync python scripts/binary.py --smoke`（覆盖 `conflua.exe` CLI/MCP 与 `conflua.com` CLI）。
- 实测无参启动 `dist\conflua\conflua.exe` 确认 `GetConsoleWindow() == 0` 且 GUI 窗口正常显示；在 `cmd.exe` 调用 `conflua --help` 验证 `conflua.com` 同步输出、参数引号保真与退出码。

## Risks / blockers / assumptions / 风险 / 阻塞项 / 假设

- 依赖目标构建机存在 `.NET Framework 4.x` `csc.exe`；当前环境与 `windows-latest` CI 均预装可用。
- 本计划实施内容应在当前已暂存的 `20261130-desktop-port-discovery-and-startup-feedback` 变更之上增量落盘，提交策略留待后续整体整理。

## Rollback / recovery / 回滚 / 恢复

- 回滚 `packaging/conflua.spec` 至 `console=True`、删除 `packaging/conflua_com.cs` 并恢复 `src/conflua/desktop.py` 与 `scripts/binary.py` 即可退回单文件 `console=True` 模式。

## User review notes / 用户审查记录

- `seq: 140`：用户批准方案 2 并要求记录 4 类方案后直接实施。
- `seq: 149`：用户授权在当前任务上继续实施首屏去白屏与显窗同步调整（`A04`），不另行立项。
