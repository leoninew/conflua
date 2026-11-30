# Plan / 计划：Codex 共享 daemon 懒启动与明确不可用异常降级告警

最后修改时间: 2026-11-30 20:16:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 关联已接受意图：[20261130-codex-daemon-autostart-and-warning-logging.md](../intent/20261130-codex-daemon-autostart-and-warning-logging.md)
- 验收归属：`A01`（传输层 `stderr` 摘要与明确异常）、`A02`（懒启动共享 daemon）、`A03`（`WARNING` 精简日志）、`A04`（测试与静态检查）。

## Technical decisions / 技术设计与决策

1. **定义明确传输连接异常（`A01`）**：
   - 在 `src/conflua/infrastructure/codex/errors.py` 新增 `CodexDaemonNotRunningError(RpcDisconnectedError)`，保持对既有 `except RpcDisconnectedError` 调用方的向后兼容，同时允许上层准确识别“共享 daemon 未就绪 / proxy 握手失败”。
2. **`_ProxyTransport` 安全采集有界 `stderr` 并收敛握手异常（`A01`）**：
   - 在 `src/conflua/infrastructure/codex/rpc.py` 的 `_ProxyTransport.open()` 中将 `stderr` 改为 `subprocess.PIPE`，由守护线程 `conflua-proxy-err` 持续排空至多 `4096` 字节（防止长时间运行的 proxy 写满管道阻塞），并在 `close()` 中 join 线程及关闭 `stderr`。
   - 当 `connect(...)` 抛出 `(WebSocketException, EOFError, OSError, TimeoutError)`（排除已属于 `ProxyConfigurationError`/`FileNotFoundError`/`PermissionError` 的配置与文件错误）时：若进程已退出或等待极短时间（如 `0.5s`）内退出，汇总非空 `stderr` 首要诊断行；若表现为 daemon socket 连接被拒/未运行或握手 0 字节 EOF，则抛出 `CodexDaemonNotRunningError(...) from None`，消除冗余 `websockets` `EOFError -> InvalidMessage` 三层嵌套堆栈；其他情况抛出带诊断文本的 `RpcDisconnectedError`（保留 `from exc`）。
3. **新增 `start_codex_daemon(config)` 与按需懒启动机制（`A02`）**：
   - 在 `src/conflua/infrastructure/codex/rpc.py` 新增 `start_codex_daemon(config: CodexRuntimeConfig) -> bool`：仅当 `config.command[1:] == ("app-server", "proxy")` 时构造 `(config.command[0], "app-server", "daemon", "start")`，复用 `_launch_command`、`child_environment(https_proxy_overrides(config.https_proxy))`、`CREATE_NO_WINDOW` 与有界超时（例如 `min(max(config.timeout, 10.0), 30.0)`）执行；成功返回 `True`（`INFO` 日志），失败或异常返回 `False`（单行 `WARNING` 日志，不带堆栈）。
   - 在 `src/conflua/infrastructure/codex/driver.py` 的 `CodexDriver` 中增加可选 `daemon_starter` 注入点（默认 `start_codex_daemon`）、`_daemon_start_lock` 与按 `(command, https_proxy)` 键控的失败冷却时间（如 `60s`）及并发去重窗口（短时间内已尝试成功不再重复执行）。
   - 在 `_open_rpc()` / `_ensure_persistent()` 建连路径包裹重试逻辑：首次建连捕获 `CodexDaemonNotRunningError` 且命令为默认 `("...", "app-server", "proxy")` 时尝试懒启动；若本次（或并发中另一线程刚完成）成功启动，则重试建连一次；否则直接向上抛出原异常。不重试已进入 `yield` 后的业务 RPC 调用，避免对非幂等请求重复执行。
4. **HTTP 异常处理按异常类型分流 `WARNING` / `ERROR`（`A03`）**：
   - 在 `src/conflua/interfaces/http/exception_handlers.py` 新增轻量分类辅助函数：遍历异常 `__cause__` 链，判断是否为预期外部/运行时不可用异常（直接 `CodexUnavailableError` / 无意外 cause 的 `SessionUnavailableError`，或底层 cause 为 `SessionUnavailableError`、`ProxyConfigurationError`、`RpcDisconnectedError`、`AcpConfigurationError`、`AcpDisconnectedError`、`FileNotFoundError`、`PermissionError`、`ConnectionError`、`TimeoutError`、`OSError`、`EOFError`、`WebSocketException`）。
   - 在 `session_unavailable_handler`（以及 `member_update_partial_handler` 中的 `SessionUnavailableError` 分支）中，对预期不可用异常改用 `logger.warning("... request_id=%s code=%s reason=%s", ...)` 且**不传 `exc_info`**；仅对未知内部缺陷保留 `logger.error(..., exc_info=exc)`。HTTP 状态码与 JSON 响应体结构保持完全不变。

## Implementation steps / 实施步骤

1. 更新 `src/conflua/infrastructure/codex/errors.py`，新增 `CodexDaemonNotRunningError`。
2. 更新 `src/conflua/infrastructure/codex/rpc.py`：实现 `_ProxyTransport` 有界 `stderr` 采集、握手失败分类及 `start_codex_daemon()`。
3. 更新 `src/conflua/infrastructure/codex/driver.py`：在非持久与持久建连路径接入懒启动与并发锁/失败冷却。
4. 更新 `src/conflua/interfaces/http/exception_handlers.py`：对明确不可用异常输出精简 `WARNING` 日志，未知原因保留 `ERROR` + traceback。
5. 新增/更新单测：`tests/unit/infrastructure/codex/test_processes.py`（`start_codex_daemon`、transport stderr 收敛、driver 懒启动与冷却/并发控制）、`tests/unit/interfaces/test_business_error_codes.py`（expected `WARNING` vs unexpected `ERROR` 日志行为）。
6. 运行 `ruff`、`mypy`、`pytest`、`git diff --check` 完成质量门禁与真实环境检查，并记录验证文档。

## Files to change / 修改范围

- `src/conflua/infrastructure/codex/errors.py`
- `src/conflua/infrastructure/codex/rpc.py`
- `src/conflua/infrastructure/codex/driver.py`
- `src/conflua/interfaces/http/exception_handlers.py`
- `tests/unit/infrastructure/codex/test_processes.py`
- `tests/unit/interfaces/test_business_error_codes.py`

## Tasks and coordination / 子任务与协调

不适用（单任务实施）。

## Verification plan / 验证安排

- 静态检查：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked ruff format --check .`、`git diff --check`。
- 单元测试：`uv run --locked pytest tests/unit/infrastructure/codex tests/unit/interfaces tests/unit/application/test_capabilities.py` 以及全量 `uv run --locked pytest`。
- 真实行为校验：在当前 Windows 环境下核对未运行 daemon 时调用 `CodexDriver.list_skills` / HTTP handler 的日志与懒启动行为（确保无大段 traceback 且可按预期恢复或降级）。

## Risks and recovery / 风险与恢复

- 若本机存在不支持 `daemon start` 的旧版 Codex CLI，`start_codex_daemon` 会记录一条 `WARNING` 并进入 60s 冷却，业务行为退回现有 `503` 提示，可随时通过移除懒启动调用回退。

## User review notes / 用户审查记录

- 用户在本轮确认并授权记录 SpecFlow 任务及完成策略 1 + 策略 2。
