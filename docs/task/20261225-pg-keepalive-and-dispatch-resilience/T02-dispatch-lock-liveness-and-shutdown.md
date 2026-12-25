# Task / 子任务 T02：dispatch-lock-liveness-and-shutdown

最后修改时间: 2026-12-25 10:06:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261225-pg-keepalive-and-dispatch-resilience.md](../../intent/20261225-pg-keepalive-and-dispatch-resilience.md)、[20261225-pg-keepalive-and-dispatch-resilience.md](../../plan/20261225-pg-keepalive-and-dispatch-resilience.md)（修订 1），对应频道任务 `T3`（父任务 `T1`）。
- 交付目标与验收：为 `DispatchLock` / `PostgresDispatchLock` 补齐周期探活与 `DeliveryRunner` 失锁自愈重连机制、为 `DeliveryRunner`/`MemberPresenceRunner` 补齐有限 `close()` 超时与慢轮询告警日志，并补充轻量单元测试；满足 `A03`、`A04`、`A06`。
- 可写范围与前置依赖：无前置依赖。可写文件严格限定于：
  - `src/conflua/infrastructure/dispatch/lock.py`
  - `src/conflua/infrastructure/dispatch/delivery.py`
  - `src/conflua/infrastructure/dispatch/presence.py`
  - `src/conflua/infrastructure/dispatch/dependencies.py`
  - `tests/unit/infrastructure/dispatch/test_delivery_runner.py`
  - `tests/unit/infrastructure/dispatch/test_presence_runner.py`
  - 本任务文档。
- 实施步骤与检查入口：
  1. 在 `lock.py` 的 `DispatchLock` 协议新增 `verify(self) -> bool`：`SubmitterLock.verify()` 返回 `self.file is not None`；`PostgresDispatchLock.verify()` 在已持锁时执行 `SELECT 1`，遇到 `(SQLAlchemyError, OSError)` 时安全关闭并置空 `self._connection`、输出脱敏 `WARNING` 日志（仅含 `schema`/`error`/`sqlstate`，不泄露敏感信息）并返回 `False`。
  2. 在 `delivery.py` 为 `DeliveryRunner.__init__` 增加可选参数 `lock_verify_interval: float = 30.0`、`close_timeout: float = 5.0`、`slow_poll_warning_seconds: float = 10.0`：
     - 将 `_run()` 调整为外层持锁重试循环 + 内层 `ThreadPoolExecutor` 调度循环；按 `lock_verify_interval` 周期调用 `self.lock.verify()`，失锁时记录 `WARNING`、退出内层循环收口活跃 future 并释放锁，在 `not self.stop.is_set()` 时回到外层重新 `acquire()` + `recover()` 并记录重获锁 `INFO` 日志；
     - 若 `recover()` 偶发异常（如网络刚恢复时短暂抖动），记录异常、释放锁、退避后在外层循环重试，避免单次瞬时失败导致整个调度线程永久退出；
     - 对 `unconfirmed_inputs()`、`claim_activation_work()`、`claim_delivery()` 单次耗时超过 `slow_poll_warning_seconds` 记录 `WARNING` 告警；
     - `close()` 使用 `self.thread.join(timeout=self.close_timeout)`，超时线程仍存活时记录 `WARNING` 后返回。
  3. 在 `presence.py` 为 `MemberPresenceRunner.__init__` 增加 `close_timeout: float = 5.0`，`close()` 使用 `self.thread.join(timeout=self.close_timeout)` 并在超时未退出时记录 `WARNING` 后返回。
  4. 检查 `dependencies.py` 接线无需改动公共契约（保留默认参数清晰透传）。
  5. 在 `test_delivery_runner.py` 与 `test_presence_runner.py` 中补充轻量单元测试（mock 时钟/锁/线程事件，无真实长 sleep）：
     - `PostgresDispatchLock.verify()` 正常与断连清理（含脱敏断言）、`SubmitterLock.verify()`；
     - `DeliveryRunner` 周期探活、失锁后重新 `acquire()` + `recover()` 自愈、`recover()` 瞬时异常后重试、慢轮询 `WARNING` 告警；
     - `DeliveryRunner.close()` 与 `MemberPresenceRunner.close()` 线程阻塞时的有限超时返回与 `WARNING` 告警。
  6. 必跑检查：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/infrastructure/dispatch/test_delivery_runner.py tests/unit/infrastructure/dispatch/test_presence_runner.py`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，分支 `develop`，基线 `10cbae9b`（未提交，未 push）。
- 实际变更与偏差：
  - `src/conflua/infrastructure/dispatch/lock.py`：`DispatchLock` 协议新增 `verify(self) -> bool`；`SubmitterLock.verify()` 返回 `self.file is not None`；`PostgresDispatchLock.verify()` 在持锁时执行 `SELECT 1`，捕获 `(SQLAlchemyError, OSError)` 后先置空 `self._connection = None`、记录脱敏 `WARNING`（仅含 `schema`/`error`/`sqlstate`）并 `_safe_close` 后返回 `False`。
  - `src/conflua/infrastructure/dispatch/delivery.py`：`DeliveryRunner.__init__` 新增可选参数 `lock_verify_interval: float = 30.0`、`close_timeout: float = 5.0`、`slow_poll_warning_seconds: float = 10.0`；`_run()` 改为外层持锁重试循环 + 内层 `ThreadPoolExecutor` 调度循环，按 `lock_verify_interval` 调用 `lock.verify()`，失锁时记录 `WARNING`、退出内层循环收口活跃 future、释放锁（通过 `lock_held` 保证幂等且不重复释放），若未停止则重新 `acquire()`（重获后记录 `INFO`）并执行 `recover()`；对 `stop` 与 `acquire()` 并发竞争增加安全释放保护；`recover()` 抛异常时记录异常、释放锁并 `stop.wait(0.5)` 后在外层重试；对 `unconfirmed_inputs()`、`claim_activation_work()`、`claim_delivery()` 单次耗时超过 `slow_poll_warning_seconds` 时记录 `WARNING`（含 `stage` 与 `duration_ms`）；`close()` 改为 `self.thread.join(timeout=self.close_timeout)`，超时仍存活时记录 `WARNING` 后返回。
  - `src/conflua/infrastructure/dispatch/presence.py`：`MemberPresenceRunner.__init__` 新增可选参数 `close_timeout: float = 5.0`，`close()` 使用 `self.thread.join(timeout=self.close_timeout)`，超时仍存活时记录 `WARNING` 后返回。
  - `src/conflua/infrastructure/dispatch/dependencies.py`：无需改动，默认参数自然透传。
  - `tests/unit/infrastructure/dispatch/test_delivery_runner.py`：为既有 `Mock(spec=SubmitterLock)` 用例补齐 `lock.verify.return_value = True`；新增 `SubmitterLock.verify()`、`PostgresDispatchLock.verify()` 正常与断连清理脱敏、失锁重获自愈、`recover()` 瞬时异常重试、三阶段慢轮询 `WARNING` 告警及 `DeliveryRunner.close()` 超时告警单测。
  - `tests/unit/infrastructure/dispatch/test_presence_runner.py`：新增 `MemberPresenceRunner.close()` 超时返回与 `WARNING` 告警单测。
  - 偏差：无（严格限定在可写边界内，未触碰 `persistence/`、`bootstrap/`、`config/` 或 `.env.example`）。
- 检查结果：
  - `uv run --locked --no-sync mypy src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch`：`Success: no issues found in 7 source files`
  - `uv run --locked --no-sync ruff check src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch`：`7 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/dispatch/test_delivery_runner.py tests/unit/infrastructure/dispatch/test_presence_runner.py`：`27 passed in 0.98s`
  - `git diff --check -- src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch`：通过（exit 0，无空白问题）
- 风险与阻塞：无。待 `T01` 完成后交由 `T03` 执行全仓门禁与独立 diff 审查。
