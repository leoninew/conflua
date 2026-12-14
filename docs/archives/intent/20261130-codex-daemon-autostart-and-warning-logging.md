# Intent / 意图：Codex 共享 daemon 懒启动与明确不可用异常降级告警

最后修改时间: 2026-11-30 20:16:00

## Review status / 审查状态

Accepted

## Background / 背景

在 Windows 通过 `cygwin.bat` 与 `make desktop` 启动桌面应用后，主界面与非 Codex 功能可正常工作；但当本机 Codex 共享 daemon 未启动时，前端打开频道请求 `GET /api/channel/<id>/skills`（默认路由到 `CodexDriver`）会触发：

1. `_ProxyTransport.open()` 启动 `codex app-server proxy` 时重定向 `stderr=subprocess.DEVNULL`，daemon 未运行导致 proxy 直接退出（`os error 10061` / `failed to connect to socket`），`websockets.sync.client.connect()` 读到 0 字节 EOF 并抛出 `websockets.exceptions.InvalidMessage` / `EOFError`。
2. `CapabilityService._catalog()` 将其包装为 `CapabilityUnavailableError`，随后 `session_unavailable_handler` 无条件调用 `logger.error(..., exc_info=exc)`，在控制台和日志中输出冗长堆栈，且未保留实际故障原因。

用户选定并授权同时实施 **策略 1 + 策略 2**：既对明确可预期的运行时不可用异常收敛分类并改用 `WARNING` 精简日志（不输出大段 stack），又在默认 `codex app-server proxy` 首次因 daemon 未运行连接失败时按需懒启动一次 `codex app-server daemon start`。

## Goals / 目标

- **策略 1（异常收敛与告警日志）**：
  - 捕获并识别 `codex app-server proxy` 握手阶段因共享 daemon 未启动或配置/进程异常导致的连接失败（结合有界 `stderr` 摘要与退出状态），转换为明确的 `RpcDisconnectedError` 子类异常，不再透传原始底层 `websockets` `EOFError`/`InvalidMessage` 堆栈。
  - HTTP `session_unavailable_handler`（及同类明确 `SessionUnavailableError` 处理）对已知外部/运行时不可用异常只打印单行 `WARNING` 日志（含 `request_id`、`code` 与简明 `reason`，不打印 `exc_info` 堆栈），仅对未知内部异常保留 `ERROR` 与完整 traceback；HTTP 503 响应体继续不泄露内部细节。
- **策略 2（按需懒启动共享 daemon）**：
  - 当 `CodexDriver` 使用默认 `("...", "app-server", "proxy")` 命令连接失败且原因为共享 daemon 未运行时，线程安全地尝试执行一次 `codex app-server daemon start`（复用 `CodexRuntimeConfig` 的可执行文件路径与 `https_proxy` 环境变量，带并发锁与失败冷却防抖），启动成功后立即重试建连一次；启动失败或不支持该子命令时快速降级并输出 `WARNING`，绝不阻塞非 Codex 功能。

## Non-goals / 非目标

- 不在应用启动时无条件预启动 Codex daemon（避免对纯 Antigravity 用户产生多余常驻后台进程）。
- 不在 Conflua 退出时关闭共享 Codex daemon，继续遵守既有生命周期边界。
- 不改变 `503` HTTP 状态码与业务错误码契约，也不向前端暴露底层进程/路径诊断细节。
- 不自动执行 Git 提交或推送。

## Scenarios / 场景

- **场景 1（本机已安装支持 `daemon start` 的 Codex，但未事先启动 daemon）**：`make desktop` 启动后进入频道，首次调用 `/skills`、`/sessions` 或 `/models` 时因 daemon 未运行失败，驱动线程安全地自动执行一次 `codex app-server daemon start` 并重试建连，请求无缝成功。
- **场景 2（本机未安装 Codex、版本不支持 `daemon start` 或 daemon 启动失败）**：首次尝试失败后记一条精简 `WARNING` 日志，HTTP 返回 `503`，随后冷却期内不再重复 spawn 失败进程；HTTP 日志中不再刷出大段 `websockets` `EOFError` traceback。
- **场景 3（非预期内部异常）**：若 `CapabilityService` 或 `MemberService` 内部发生 `KeyError` / `AttributeError` 等非预期程序缺陷，仍按 `ERROR` 记录完整堆栈，便于排查。

## Acceptance criteria / 验收标准

- **A01（传输层诊断与明确异常分类）**：`_ProxyTransport.open()` 安全收集有界 `stderr` 输出，在 proxy 握手失败/立即退出时抛出明确异常（如 `CodexDaemonNotRunningError(RpcDisconnectedError)`），保留简明原因且不泄露管道阻塞。
- **A02（懒启动共享 Codex daemon）**：`src/conflua/infrastructure/codex/rpc.py` 提供 `start_codex_daemon(config)`（仅作用于默认 `("...", "app-server", "proxy")` 命令）；`CodexDriver` 在建连遇 `CodexDaemonNotRunningError` 时在锁保护与失败冷却下尝试懒启动并重试建连一次，对非持久化与持久化 RPC 均生效，失败时优雅降级。
- **A03（明确不可用异常降级为 WARNING 日志）**：`src/conflua/interfaces/http/exception_handlers.py` 中对预期运行时/传输不可用引发的 `SessionUnavailableError` / `CapabilityUnavailableError` 仅打印单行 `WARNING`（无 `exc_info` 堆栈），未知内部原因保留 `ERROR` + traceback；HTTP 503 响应契约不变。
- **A04（自动化测试与质量门禁）**：新增并更新单测覆盖上述行为；项目静态检查（`mypy`、`ruff`）与 `pytest` 全部通过。

## Workload and decomposition / 工作量与拆分

- **交付范围**：仅涉及 Codex RPC/Driver（`errors.py`、`rpc.py`、`driver.py`）、HTTP 异常处理器（`exception_handlers.py`）及相关单测，内聚于单一后端边界。
- **结论**：不适用（单任务实施，不拆分 task）。

## Questions and decisions / 问题与决策

- 本轮讨论已确认采用 **策略 1 + 策略 2（按需懒启动方案）**，无未决事项。

## Risks / assumptions / 风险 / 假设

- `codex app-server daemon start` 在旧版 Codex 上可能不存在或返回非零退出码；通过命令形状校验、子进程超时控制、失败冷却与降级处理保证安全回退。
- `stderr` 收集线程需设上限并在 `close()` 中及时回收，避免长期运行的 `proxy` 子进程写满管道或泄漏线程。

## User review notes / 用户审查记录

- 用户在当前会话明确要求 `/specflow 记录任务和完成 策略 1 + 策略 2`，授权记录文档、实施修改并完成验证。
