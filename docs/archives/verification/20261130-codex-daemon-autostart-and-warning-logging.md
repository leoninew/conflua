# Verification / 验证：Codex 共享 daemon 懒启动与明确不可用异常降级告警

最后修改时间: 2026-11-30 20:20:00

## Review status / 审查状态

Accepted

## Intent alignment / 意图对齐

- 已完成已接受意图中的 **策略 1（异常收敛与告警日志）** 与 **策略 2（按需懒启动共享 daemon）** 全部目标与验收项（`A01`–`A04`）。[意图](../intent/20261130-codex-daemon-autostart-and-warning-logging.md)
- 非目标边界得到遵守：未在应用启动时无条件预拉起 Codex daemon，未在退出时关闭用户共享 daemon，HTTP `503` 响应契约继续不暴露底层诊断细节。

## Plan alignment / 计划对齐

- 实施内容与已接受计划完全对齐。[计划](../plan/20261130-codex-daemon-autostart-and-warning-logging.md)
- 未发生计划外文件修改或范围扩张。

## Task deliveries and integration / 子任务交付与集成

不适用（单任务实施）。

## Corrections and scope / 修复与范围

| 对齐依据 | 发现的偏差 | 实际修复 | 复验结果与证据 |
| --- | --- | --- | --- |
| 计划步骤 2–3（静态检查） | 首次运行 `mypy` 报 `ProxyRpc.__exit__` 返回 `None` 不可用于布尔判断，`ruff` 报 `subprocess.run` 建议 `capture_output=True` 及 3 处格式/行长问题 | 调整 `_rpc` 上下文退出路径、改用 `capture_output=True` 并运行 `ruff format` | `mypy` 324 个文件、`ruff check .`、`ruff format --check .` 与 `git diff --check` 全部通过 |

- 实际修改文件与计划完全一致（6 个代码与测试文件，3 份 SpecFlow 文档）：
  - `src/conflua/infrastructure/codex/errors.py`
  - `src/conflua/infrastructure/codex/rpc.py`
  - `src/conflua/infrastructure/codex/driver.py`
  - `src/conflua/interfaces/http/exception_handlers.py`
  - `tests/unit/infrastructure/codex/test_processes.py`
  - `tests/unit/interfaces/test_business_error_codes.py`

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 传输层诊断与明确异常分类 | 通过 | `_ProxyTransport.open()` 通过守护线程有界采集 `stderr`（上限 4096 字节），在 proxy 握手失败/连接被拒时抛出 `CodexDaemonNotRunningError` 并附带精简诊断摘要；`test_proxy_transport_classifies_daemon_socket_failure_with_stderr_summary` 实测通过 |
| A02 懒启动共享 Codex daemon | 通过 | `start_codex_daemon(config)` 仅对 `("...", "app-server", "proxy")` 执行 `daemon start`；`CodexDriver` 在非持久与持久建连路径均接入并发锁保护、60s 失败冷却与单次重连；单测 `test_start_codex_daemon_runs_start_command_and_handles_failures`、`test_codex_driver_lazy_starts_daemon_and_applies_failure_cooldown` 通过，且本机 `codex-cli 0.172.0` 实测未运行 daemon 时调用 `CodexDriver.list_skills` 自动拉起 daemon 并返回 90 个 skills（测完已 `daemon stop` 还原） |
| A03 明确不可用异常降级为 WARNING 日志 | 通过 | `session_unavailable_handler` 与 `member_update_partial_handler` 对预期外部/运行时不可用链输出单行 `WARNING`（含 `request_id`、`code`、`reason`，无 `exc_info` 堆栈），未知内部异常保留 `ERROR` + traceback；`test_expected_runtime_unavailable_logs_warning_without_stack_and_unexpected_logs_error` 与本地冒烟实测 `WARNING conflua.http: Runtime metadata unavailable ...` + `503` 均通过 |
| A04 自动化测试与质量门禁 | 通过 | `mypy`、`ruff check`、`ruff format --check`、`git diff --check` 与 `pytest` 818 项全量通过 |

## Check results / 检查结果

| 命令 / 检查 | 实际结果 | 未运行原因 |
| --- | --- | --- |
| `uv run --locked mypy src tests` | 通过（324 个源文件无报错） | — |
| `uv run --locked ruff check .` | 通过（All checks passed） | — |
| `uv run --locked ruff format --check .` | 通过（626 个文件格式一致） | — |
| `git diff --check` | 通过（无空白字符问题） | — |
| `uv run --locked pytest` | 通过（818 passed in 17.58s） | — |
| 本机真实验证脚本（无效命令告警日志 + 真实 `codex` 懒启动拉取 `list_skills` 后停止 daemon） | 通过（输出单行 `WARNING` + `503`；真实 `CodexDriver.list_skills` 自动拉起 `codex-cli 0.172.0` daemon 并返回 90 个 skills，随后 `codex app-server daemon stop` 确认关闭） | — |
| 前端检查与 `make desktop` 全包重测 | — | 本次仅改动后端 Codex RPC/Driver 与 HTTP 异常日志路径，未修改 `web/` 前端或打包配置 |

## Risks / incomplete items / 风险与未完成项

- 未直接运行 `make desktop` GUI 交互端到端点击频道，但已通过真实 `CodexDriver.list_skills` + `session_unavailable_handler` 覆盖了桌面端打开频道报错的完整后端链路。
- 若本机安装的旧版 Codex 不支持 `app-server daemon start`，首次连接失败后会记录一条 `WARNING` 并进入 60s 冷却，随后继续快速降级为 `503` 离线提示。

## Conclusion / 结论

策略 1 与策略 2 已按 SpecFlow 意图与计划完整实现，所有后端静态检查、818 项单元测试及本机真实 `codex-cli 0.172.0` 懒启动与降级告警验证均通过，可交付审查。
