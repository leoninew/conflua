# Plan / 计划：桌面端启动错误提示、单实例锁与端口自动发现

最后修改时间: 2026-11-30 11:48:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 关联已接受意图：[20261130-desktop-port-discovery-and-startup-feedback.md](../intent/20261130-desktop-port-discovery-and-startup-feedback.md)（`seq: 125` 用户明确接受意图并授权进入 Plan 与 Implementation）。
- 目标覆盖 `A01`（冻结态 GUI 启动报错必弹原生窗口与单入口保留）、`A02`（`user_root` 单实例互斥与开发服务隔离）与 `A03`（桌面端首选端口被占自动顺延、受管运行时端口透传及冻结态 CLI/MCP 自动发现）。

## Technical decisions / 技术设计与决策

1. **冻结态 GUI 启动报错必弹窗与人话提示（`A01`）**：
   - 保持 `packaging/conflua.spec` 单一 `conflua(.exe)` 构建不变，不加回 `conflua-gui.exe`。
   - 在 `src/conflua/bootstrap/desktop.py` 中，`_show_startup_error()` 当 `sys.stderr is not None` 时照常向控制台输出错误文本，但仅在**非冻结态**（`not getattr(sys, "frozen", False)`）提前 `return`；冻结态 GUI 启动路径下（Windows 与 macOS）无论 `sys.stderr` 是否被宿主控制台保留，均继续弹出原生提示框（Windows `MessageBoxW` / macOS `NSAlert`）。
   - 在 `src/conflua/bootstrap/desktop_messages.py` 增加 `alreadyRunning`、`alreadyRunningNoUrl` 与 `portBindFailed` 中英文文案；定义 `DesktopAlreadyRunningError(url)` 区分信息提示与错误告警。
2. **基于 `user_root` 的桌面端单实例锁与运行期发现（`A02`、`A03`）**：
   - 新增内聚模块 `src/conflua/bootstrap/desktop_runtime.py`，提供：
     - `DesktopInstanceLock(user_root / "desktop.lock")`：在 Windows 使用 `msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)`，在 POSIX 使用 `fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)`；文件描述符在整个 `run_desktop()` 生命周期内保持打开并在退出或崩溃时由 OS 自动释放，不删除锁文件自身以规避路径竞态。
     - `write_runtime_endpoint(user_root, url)` 与 `clear_runtime_endpoint(user_root)`：在 `LocalApiServer` 成功绑定后原子写入 `user_root / "runtime.json"`（`{"pid": os.getpid(), "url": url}`），正常退出清理时校验 `pid == os.getpid()`。
     - `read_runtime_endpoint(user_root)`：读取 `runtime.json` 并通过跨平台 `is_process_alive(pid)`（Windows `OpenProcess` + `GetExitCodeProcess == 259`，POSIX `os.kill(pid, 0)`）及 URL 格式检查过滤崩溃残留文件。
   - `conflua.server`（开发服务）完全不调用 `DesktopInstanceLock` 或写入 `runtime.json`，与桌面端严格隔离。
   - `run_desktop()` 在初始化日志后立即尝试获取 `DesktopInstanceLock`；若已被同目录其他活跃桌面实例占用，则读取 `read_runtime_endpoint(active_user_root)` 抛出 `DesktopAlreadyRunningError(url)` 并弹出清晰原生提示。
3. **桌面端端口自动顺延与实际端口透传（`A03`）**：
   - 改造 `src/conflua/bootstrap/desktop.py` 的 `LocalApiServer.start()`：
     - 当配置端口 `preferred > 0`（如默认 `9081`）且绑定失败为地址/端口占用错误（`errno.EADDRINUSE` 或 Windows `winerror in (10048, 10013)`）时，关闭失败 socket 并依次顺延尝试 `preferred + 1 .. preferred + 20`，若均不可用则兜底尝试系统分配端口 `0`，记录告警日志。
     - 当 `settings.server.port == 0` 或非占用类错误时，保持立即失败行为（兼容既有单测契约），并在无法绑定任何端口时抛出携带 `port` 与原因的 `PortBindError`。
     - 成功绑定获得真实 `port` 后，用 `self.settings.model_copy(update={"server": self.settings.server.model_copy(update={"port": port})})` 构造 `runtime_settings` 传给 `self.app_factory(...)`，确保 `src/conflua/bootstrap/http.py` 第 130 行构建的 `antigravity_adapter` 与受管 MCP 拿到真实监听端口。
4. **冻结态 CLI / MCP 自动发现默认端口（`A03`）**：
   - 修改 `src/conflua/interfaces/cli.py` 全局选项 `--base-url`：`default=None`、`envvar="CONFLUA_URL"`、`show_default="http://127.0.0.1:9081"`。
   - 当 `base_url is None`（既未传 `--base-url` 也未设 `CONFLUA_URL`）：
     - 若处于冻结态（`getattr(sys, "frozen", False)`），读取 `read_runtime_endpoint(user_data_root())`，命中活跃桌面实例则返回其 `url`；
     - 否则（包括源码/开发态及无活跃桌面实例时）回退至 `"http://127.0.0.1:9081"`。
   - 该规则同时覆盖 `conflua.exe` 所有 CLI 子命令与 `conflua.exe mcp`（外部宿主会话通过插件启动 MCP 时默认直连当前运行中的安装版桌面端，即使此时开发服务占着 `9081`）。

## Implementation steps / 实现步骤

1. 新增 `src/conflua/bootstrap/desktop_runtime.py`，实现跨平台 `DesktopInstanceLock`、`is_process_alive`、`write_runtime_endpoint`、`clear_runtime_endpoint` 与 `read_runtime_endpoint`。
2. 更新 `src/conflua/bootstrap/desktop_messages.py` 与 `src/conflua/bootstrap/desktop.py`，接入冻结态必弹窗逻辑、`DesktopAlreadyRunningError`、同目录锁校验、端口占用自动顺延、实际端口透传给 `app_factory` 与 `runtime.json` 生命周期管理。
3. 更新 `src/conflua/interfaces/cli.py`，在未显式传入 `--base-url`/`CONFLUA_URL` 且为冻结态时自动读取 `user_data_root()` 下的活跃发现地址。
4. 编写与更新单元测试：`tests/unit/bootstrap/test_desktop.py`、`tests/unit/bootstrap/test_desktop_runtime.py`、`tests/unit/interfaces/test_cli_client.py`。
5. 运行全量质量门禁（`pytest`、`mypy`、`ruff check/format`、`binary.py --check-version`、`plugin check`），并重打 Windows 桌面包后在隔离环境模拟 `9081` 被占用验证桌面端顺延端口启动与冻结态 `conflua.exe` CLI/MCP 自动发现及重复启动原生提示。

## Files to change / 需修改文件

- `src/conflua/bootstrap/desktop_runtime.py`（新增）
- `src/conflua/bootstrap/desktop_messages.py`
- `src/conflua/bootstrap/desktop.py`
- `src/conflua/interfaces/cli.py`
- `tests/unit/bootstrap/test_desktop_runtime.py`（新增）
- `tests/unit/bootstrap/test_desktop.py`
- `tests/unit/interfaces/test_cli_client.py`

## Tasks and coordination / 子任务与协调

不适用（单任务实施）。

## Verification plan / 验证计划

- 静态与测试门禁：`uv run --locked --no-sync pytest`、`uv run --locked --no-sync mypy src tests scripts/binary.py scripts/version-calc.py`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`git diff --check`。
- 单测覆盖：
  - 冻结态 `sys.stderr` 非空时启动异常仍调用原生 `MessageBoxW`；
  - `DesktopInstanceLock` 互斥拦截同 `user_root` 双开并读出已有运行地址；
  - 端口占用顺延绑定、实际 `port` 透传至 `app_factory`、`runtime.json` 写入/清理与死 PID 过滤；
  - 冻结态 CLI/MCP 在未指定 `--base-url`/`CONFLUA_URL` 时优先命中活跃 `runtime.json`，显式传参或非冻结开发态仍保持既有优先级。
- 真制品验证：重打 `dist/conflua` 后运行 `scripts/binary.py --smoke`，并在隔离 `USERPROFILE` 下模拟占用 `9081` 验证 `conflua.exe` 自动顺延至 `9082` 且 `conflua.exe room list` / `mcp` 自动命中新端口，重复启动识别已有实例。

## Risks / blockers / assumptions / 风险 / 阻塞项 / 假设

- 若桌面端被任务管理器强杀，残留的 `runtime.json` 通过 OS 文件锁自动释放及 `is_process_alive(pid)` 兜底识别；极短窗口内若操作系统恰好复用了完全相同的 PID 且端口仍在监听，存在理论极低误判概率（实际仅限同一本机用户目录下的短时强杀复用场景）。
- 若在桌面端启动成功后端口顺延至 `9082`，外部此前已启动且在启动期写死了不同 `CONFLUA_URL` 环境变量的旧会话不会热更新，新会话或使用默认发现的 `conflua.exe mcp` 可立即生效。

## Rollback / recovery / 回滚 / 恢复

- 回滚涉及的 5 个 Python 修改及 2 个新增文件即可恢复为固定 `9081` 端口绑定行为，无数据库结构或持久化兼容性变更。

## User review notes / 用户审查记录

- `seq: 125`：用户接受意图并授权直接按本计划完成实施（单任务，不包含 `help/` 修改与 Git 提交）。
