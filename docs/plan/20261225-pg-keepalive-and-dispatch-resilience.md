# Plan / 计划：pg-keepalive-and-dispatch-resilience

最后修改时间: 2026-12-28 16:00:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261225-pg-keepalive-and-dispatch-resilience.md](../intent/20261225-pg-keepalive-and-dispatch-resilience.md)（`Accepted`，验收 `A01`–`A06`）。
- 工作区与基线：主工作区仓库根目录，分支 `develop`，起始基线 `10cbae9b`。

## Technical decisions / 技术设计与决策

- **C01（PostgreSQL 引擎默认双向 TCP Keepalive 与 URL 覆盖规则）**：
  - 在 `src/conflua/infrastructure/persistence/orm/dialect.py` 定义默认常量：
    - `_DEFAULT_KEEPALIVES = 1`
    - `_DEFAULT_KEEPALIVES_IDLE = 30`
    - `_DEFAULT_KEEPALIVES_INTERVAL = 10`
    - `_DEFAULT_KEEPALIVES_COUNT = 3`
    - `_DEFAULT_TCP_USER_TIMEOUT_MS = 30000`
    - `_DEFAULT_SERVER_KEEPALIVE_OPTIONS = (("tcp_keepalives_idle", 30), ("tcp_keepalives_interval", 10), ("tcp_keepalives_count", 3))`
  - 在 `create_postgresql_engine()` 组装 `connect_args` 时：
    - 若 `"keepalives"` 不在 `url.query` 中，设置 `connect_args["keepalives"] = 1`。
    - 仅当 `url.query.get("keepalives") != "0"` 时：
      - 客户端侧：对 `keepalives_idle`、`keepalives_interval`、`keepalives_count` 逐项检查，未在 `url.query` 中显式提供时注入默认值；
      - 服务端侧（2026-12-28 修订 2）：对 `tcp_keepalives_idle`、`tcp_keepalives_interval`、`tcp_keepalives_count` 逐项检查用户原始 `options` 是否已显式声明（按统一 token 正则匹配 `-c <name>=` / `--<name>=`，忽略大小写并防子串误判），未声明时在 `connect_args["options"]` 中追加 `-c <name>=<default>`（置于 `idle_in_transaction_session_timeout` 之后、`search_path` 之前；不注入 Linux 专属的服务端 `tcp_user_timeout` 以兼容非 Linux PG 服务端）。
    - 若 `"tcp_user_timeout"` 不在 `url.query` 中，设置 `connect_args["tcp_user_timeout"] = 30000`（Linux 内核生效，macOS/Windows 由 libpq 安全忽略，已实测 `psycopg 3.3.4 / libpq 18` 接受无报错）。
  - 保留既有 `private_options` 剥离逻辑与敏感信息脱敏逻辑不变。
- **C02（PostgreSQL 语句超时与事务空闲超时配置）**：
  - `src/conflua/bootstrap/settings.py`（`DatabaseSettings`）新增两个强类型字段：
    - `postgresql_statement_timeout_seconds: int = Field(default=60, ge=1, le=600)`
    - `postgresql_idle_in_transaction_timeout_seconds: int = Field(default=60, ge=5, le=600)`
  - `config/conflua.yaml` 与 `.env.example` 同步增加对应默认值与注释说明（同时补充 `database.url` Keepalive 参数覆盖说明）；`migrations/README.md` 简要补充连接 Keepalive 与运行时超时说明。
  - `src/conflua/bootstrap/storage.py` 与 `src/conflua/infrastructure/persistence/dependencies.py` 将两个配置字段显式透传至 `create_postgresql_engine()` 与 `Database(...)`（保留向后兼容的函数默认参数值 `60`，避免破坏直接调用单测）。
  - `create_postgresql_engine()` 拼接 `connect_args["options"]` 时：检测用户原始 `options` 中是否已包含 `idle_in_transaction_session_timeout`（按 token/正则匹配，避免子串误判）；未包含时追加 `-c idle_in_transaction_session_timeout={int(idle_in_transaction_timeout_seconds)}s`，再追加 `-c search_path={validated_schema}`。
  - `src/conflua/infrastructure/persistence/orm/transaction.py`：新增 `POSTGRESQL_STATEMENT_TIMEOUT_SQL = "SET LOCAL statement_timeout = '60s'"`；在 `configure_transaction()` 中，对 PostgreSQL 的读/写事务均执行 `SET LOCAL statement_timeout = '<N>s'`（先设 `statement_timeout`，写事务再执行 `acquire_postgresql_write_lock`，确保 `statement_timeout=60s > lock_timeout=30s` 时锁超时仍准确抛出 `55P03` `LockNotAvailable` 并由 HTTP 异常处理器映射为 `503 database_busy`）。`migrations/postgresql/env.py` 不经过 `configure_transaction()`，因此 DDL 迁移不受运行时 `statement_timeout` 限制。
- **C03（`DispatchLock` 探活与 `DeliveryRunner` 失锁自愈）**：
  - `src/conflua/infrastructure/dispatch/lock.py`：
    - `DispatchLock` 协议新增 `def verify(self) -> bool: ...`。
    - `SubmitterLock.verify()` 返回 `self.file is not None`。
    - `PostgresDispatchLock.verify()`：若 `self._connection is None` 返回 `False`；否则在 `self._connection` 上执行 `SELECT 1`。捕获 `(SQLAlchemyError, OSError)` 时，记录脱敏 `WARNING`（仅含 `schema`、`error=type(exc).__name__`、`sqlstate`），安全关闭并清空 `self._connection = None` 后返回 `False`。
    - `PostgresDispatchLock.acquire()`（2026-12-28 修订 2）：新增可选参数 `busy_log_interval: float = 30.0`；当 `pg_try_advisory_lock` 返回 `False` 时，在关闭临时连接后按 `busy_log_interval` 节流记录脱敏 `WARNING`（仅包含 `schema`），在成功获锁或 `release()` 时重置节流时间，避免僵尸锁或多实例占锁期间静默空转。
  - `src/conflua/infrastructure/dispatch/delivery.py`：
    - `DeliveryRunner.__init__` 新增可选参数：`lock_verify_interval: float = 30.0`、`close_timeout: float = 5.0`、`slow_poll_warning_seconds: float = 10.0`。
    - 将 `_run()` 调整为外层 `while not self.stop.is_set():` 持锁生命周期循环：
      1. 循环尝试 `self.lock.acquire()`（每 `0.5s` 重试），若此前曾发生失锁则重获后记录 `INFO` 日志；
      2. 调用 `self.coordinator.recover()`；
      3. 进入内层 `ThreadPoolExecutor` 调度循环，维护 `next_lock_verify = monotonic() + self.lock_verify_interval`；到期调用 `self.lock.verify()`，若返回 `False` 则记录 `WARNING` 并 `break` 跳出内层循环；
      4. 跳出内层循环后正常收口当前 `active` futures，在 `finally` 块中调用 `self.lock.release()`；若 `not self.stop.is_set()`，则继续外层循环重新抢锁与恢复，实现无重启自愈；若 `self.stop.is_set()` 则退出线程。
    - 保留 `except Exception: self.logger.exception("Queue dispatcher stopped")` 兜底，但 `recover()` 偶发异常若需避免直接杀掉整个线程，也改为捕获记录后在失锁/退避后重试（待 `T02` 实现时一并覆盖测试，注意保持 `self.lock.release()` 幂等）。
- **C04（有限 `close()` 超时与慢轮询可观测性）**：
  - `DeliveryRunner.close()` 调用 `self.thread.join(timeout=self.close_timeout)`；若超时后 `self.thread.is_alive()` 仍为 `True`，记录 `WARNING` 日志（注明线程名与等待秒数）后返回，不阻塞后续 `runtime_router.close()` 与 `database.close()`。
  - `MemberPresenceRunner.__init__` 新增可选参数 `close_timeout: float = 5.0`，`MemberPresenceRunner.close()` 采用同等有限 `thread.join(timeout=self.close_timeout)` 与超时 `WARNING` 日志。
  - `DeliveryRunner._run()` 对 `unconfirmed_inputs()`、`claim_activation_work()`、`claim_delivery()` 记录单次调用耗时（基于 `monotonic()`），当单次耗时超过 `self.slow_poll_warning_seconds`（默认 `10.0s`）时记录 `WARNING`（含 `stage` 与 `duration_ms`）。
- **C05（回退策略）**：
  - 全部改动集中在连接参数、事务超时与后台调度器线程管理，零数据库 Schema 变更，无持久化格式变动，可直接按 Git 提交整体回退；运行期亦可通过 `database.url` 传 `?keepalives=0` 或调整 `database.postgresql_*_timeout_seconds` 临时覆写参数。

## Implementation steps / 实施步骤

1. **T01（PostgreSQL Keepalive、超时配置与持久化单测）**：改造 `dialect.py`、`transaction.py`、`database.py`、`persistence/dependencies.py`、`bootstrap/settings.py`、`bootstrap/storage.py`，同步 `config/conflua.yaml`、`.env.example`、`migrations/README.md`，补齐并更新持久化与配置单测。
2. **T02（分布式调度锁探活自愈与后台 Runner 韧性加固）**：改造 `dispatch/lock.py`、`dispatch/delivery.py`、`dispatch/presence.py`、`dispatch/dependencies.py`，补齐锁探活、失锁重获自愈、慢轮询告警与有限退出超时单元测试。
3. **T03（独立审查、全仓门禁复验与验证收口）**：待 `T01`、`T02` 完成后，对照 `A01`–`A06` 审查真实 diff、核验零文件冲突与零敏感信息泄露、独立运行全仓 `mypy`/`ruff`/`pytest`/`git diff --check`，产出 `docs/verification/20261225-pg-keepalive-and-dispatch-resilience.md`。
4. **T04（2026-12-28 修订 2：服务端 `tcp_keepalives_*` GUC 注入与占锁限频告警）**：补齐 `dialect.py` 服务端会话 `tcp_keepalives_idle/interval/count` 默认 `options` 注入（尊重 `keepalives=0` 与显式 `options` 覆盖）及 `lock.py` 占锁限频 `WARNING`，同步 `.env.example`、`migrations/README.md`、单测与验证报告。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录为主工作区仓库根目录（分支 `develop`，基线 `10cbae9b`）；用户于频道 `0SMRARWK00FXH` `seq: 5` 授权记录与拆分、于 `seq: 7` 授权拉起 `agy + gemini-helium` 实施与 `agy + gemini-4-neon` 审查验收。频道父任务 `T1`（`0SMRYE7080CMC`，主责 `产品`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`开发-持久化`） | [T01-pg-keepalive-and-timeouts.md](../task/20261225-pg-keepalive-and-dispatch-resilience/T01-pg-keepalive-and-timeouts.md) | 无 | PostgreSQL Keepalive 默认注入与 URL 覆盖、语句/事务空闲超时配置透传、配置模板/文档同步及对应单测；`A01`、`A02`、`A05`、`A06` |
| T02 | `T3`（`开发-调度`） | [T02-dispatch-lock-liveness-and-shutdown.md](../task/20261225-pg-keepalive-and-dispatch-resilience/T02-dispatch-lock-liveness-and-shutdown.md) | 无 | `DispatchLock.verify()` / `PostgresDispatchLock` 探活、`DeliveryRunner` 失锁自愈与慢轮询告警、`DeliveryRunner`/`MemberPresenceRunner` 有限退出超时及对应单测；`A03`、`A04`、`A06` |
| T03 | `T4`（`审查`） | [T03-verification-and-review.md](../task/20261225-pg-keepalive-and-dispatch-resilience/T03-verification-and-review.md) | `T2`、`T3` | 独立 diff 审查、全仓门禁复验、零泄露复核与验证报告；`A01`–`A06` |
| T04 | 修订 2（`产品`） | [T04-server-keepalive-and-busy-lock-logging.md](../task/20261225-pg-keepalive-and-dispatch-resilience/T04-server-keepalive-and-busy-lock-logging.md) | `T03` | PostgreSQL 服务端 `tcp_keepalives_*` GUC 默认注入、`PostgresDispatchLock` 占锁限频告警、文档同步与全仓门禁验证；`A01`、`A03`、`A05`、`A06` |

- 集成顺序与责任：`T01`（`T2`）与 `T02`（`T3`）可写文件完全零重叠，支持并行或顺序实施；二者均完成并通过各自定向测试与静态检查后，再执行 `T03`（`T4`）独立审查与全仓验收；未经用户明确授权不执行 `git commit` / `git push`。

## Checks and review / 检查与审查记录

- 检查入口：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync mypy migrations`
  - `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
  - `git diff --check`
- 审查状态：`Accepted`（用户于 `seq: 7` 授权拉起实施与验收团队，已并行派发 `T01`/`T02` 进入 Implementation）。
