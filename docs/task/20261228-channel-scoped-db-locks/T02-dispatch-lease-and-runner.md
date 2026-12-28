# Task / 子任务 T02：dispatch-lease-and-runner

最后修改时间: 2026-12-28 09:14:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-channel-scoped-db-locks.md](../../intent/20261228-channel-scoped-db-locks.md)
  - 计划：[20261228-channel-scoped-db-locks.md](../../plan/20261228-channel-scoped-db-locks.md)（修订 1）
  - 频道任务：`T3`（负责人：`开发-调度`）
- **交付目标与验收**：对应 `A04`（租约锁实现与调度器接线）、`A06`（调度器单测部分）。
  1. 在 `src/conflua/infrastructure/dispatch/lock.py` 移除基于长连接 `AUTOCOMMIT` 会话级咨询锁的 `PostgresDispatchLock`（及其对 `postgresql_dispatch_lock_key` 的导入），实现短事务租约类 `PostgresDispatchLease`（实现 `DispatchLock` 协议 `acquire() -> bool`、`verify() -> bool`、`release() -> None`）。
  2. `PostgresDispatchLease` 关键契约：
     - 签名：`__init__(self, engine: Engine, schema: str = POSTGRESQL_SCHEMA, *, scope: str = "dispatch", owner_id: str | None = None, lease_ttl_seconds: float = 30.0, logger: logging.Logger | None = None, busy_log_interval: float = 30.0)`；校验 `schema`（复用 `validate_postgresql_schema`）、非空 `scope`（strip 后非空）、`lease_ttl_seconds > 0`；默认 `owner_id = f"pid-{os.getpid()}-{uuid4().hex[:12]}"`。
     - 每次 `acquire()` / `verify()` / `release()` 均通过 `with self.engine.begin() as connection:` 在短事务内执行（开头设置 `SET LOCAL lock_timeout = '5s'` 与 `SET LOCAL statement_timeout = '10s'`），**绝不持有长连接**：
       - `acquire()`：执行 `INSERT INTO dispatch_leases (scope, owner_id, acquired_at, renewed_at, expires_at) VALUES (:scope, :owner_id, statement_timestamp(), statement_timestamp(), statement_timestamp() + make_interval(secs => :ttl_seconds)) ON CONFLICT (scope) DO UPDATE SET owner_id = EXCLUDED.owner_id, acquired_at = EXCLUDED.acquired_at, renewed_at = EXCLUDED.renewed_at, expires_at = EXCLUDED.expires_at, updated_at = statement_timestamp() WHERE dispatch_leases.owner_id = EXCLUDED.owner_id OR dispatch_leases.expires_at <= statement_timestamp() RETURNING owner_id`。成功时置 `self._held = True` 并清空 `_last_busy_log_at` 返回 `True`；被占租返回 `None` 时按 `busy_log_interval` 限频记录脱敏 `WARNING`（仅含 `schema`、`scope`）返回 `False`；异常记录脱敏 `WARNING`（仅含 `schema`、`scope`、`error`、`sqlstate`，绝不泄露 DSN/密码）返回 `False`。
       - `verify()`：若 `not self._held` 返回 `False`；否则执行 `UPDATE dispatch_leases SET renewed_at = statement_timestamp(), expires_at = statement_timestamp() + make_interval(secs => :ttl_seconds), updated_at = statement_timestamp() WHERE scope = :scope AND owner_id = :owner_id AND expires_at > statement_timestamp() RETURNING owner_id`。续租成功返回 `True`；返回 `None`（过期或易主）或异常时置 `self._held = False`、记录脱敏 `WARNING` 返回 `False`。
       - `release()`：先原子取出并清空 `self._held = False` 与 `_last_busy_log_at = None`；原 `held=True` 时执行 `DELETE FROM dispatch_leases WHERE scope = :scope AND owner_id = :owner_id`，异常仅记录脱敏 `WARNING` 不抛出（幂等安全）。
  3. 更新 `src/conflua/infrastructure/dispatch/dependencies.py`：PostgreSQL 后端实例化 `PostgresDispatchLease(database.engine, database.postgresql_schema, logger=logger)` 并向 `DeliveryRunner` 传入 `lock_verify_interval=10.0`；SQLite 保持 `SubmitterLock(dispatch_target)` 与默认 `lock_verify_interval=30.0`。
  4. 更新 `tests/unit/infrastructure/dispatch/test_delivery_runner.py`：完整覆盖 `PostgresDispatchLease` 的获租/幂等续获/占租冲突与限频日志/异常脱敏/续租成功与过期失租/幂等退租与异常脱敏、参数校验（非法 schema/空 scope/非正 ttl）、`create_delivery_runner` 双后端装配及 `lock_verify_interval` 选择、以及 `DeliveryRunner` 失租自愈循环。
- **可写范围与前置依赖**：
  - 前置依赖：无（与 `T01` 并行实施，使用原生 `text(...)` 操作 `dispatch_leases` 表，不依赖 `T01` 产出文件）。
  - 严格可写文件边界（禁止修改 `infrastructure/persistence/*`、`migrations/*`、`application/*`）：
    - `src/conflua/infrastructure/dispatch/lock.py`
    - `src/conflua/infrastructure/dispatch/dependencies.py`
    - `tests/unit/infrastructure/dispatch/test_delivery_runner.py`
    - 本任务文档 `docs/task/20261228-channel-scoped-db-locks/T02-dispatch-lease-and-runner.md`（交付证据段）
- **实施步骤与检查入口**：
  1. 改造 `lock.py` 与 `dependencies.py`（检查 `SubmitterLock` 仍被 `infrastructure/persistence/guards.py` 复用，必须保持 100% 兼容）。
  2. 更新 `tests/unit/infrastructure/dispatch/test_delivery_runner.py`（保持轻量纯单测，无真实外部 PG、无真实长等待）。
  3. 定向检查：
     - `uv run --locked --no-sync pytest tests/unit/infrastructure/dispatch/test_delivery_runner.py`
     - `uv run --locked --no-sync ruff check src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`
     - `uv run --locked --no-sync ruff format --check src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`
     - `uv run --locked --no-sync mypy src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `dbcd7e66`（未提交、未推送，仅修改 `T02` 授权边界内的 4 个文件）。
- 实际变更与偏差：
  - `src/conflua/infrastructure/dispatch/lock.py`：移除 `PostgresDispatchLock`、`_safe_close` 与 `postgresql_dispatch_lock_key` 导入；完整保留 `DispatchLock` 协议与 `SubmitterLock`；新增短事务 `PostgresDispatchLease`（校验 `schema`/`scope`/有限正数 `lease_ttl_seconds`，默认 `owner_id = f"pid-{os.getpid()}-{uuid4().hex[:12]}"`；`acquire`/`verify`/`release` 均使用 `with self.engine.begin() as connection:` 并先执行 `SET LOCAL lock_timeout = '5s'` 与 `SET LOCAL statement_timeout = '10s'`，基于 `statement_timestamp()` 与 `make_interval(secs => :ttl_seconds)` 操作 `dispatch_leases`；占租冲突按 `busy_log_interval` 限频记录脱敏 `WARNING`；失租/异常清空 `_held` 且仅记录 `schema`、`scope`、`error`、`sqlstate`；`release()` 幂等且异常不抛出）。
  - `src/conflua/infrastructure/dispatch/dependencies.py`：`create_delivery_runner()` 在 PostgreSQL 后端装配 `PostgresDispatchLease(database.engine, database.postgresql_schema, logger=logger)` 并传入 `lock_verify_interval=10.0`；SQLite 后端维持 `SubmitterLock(dispatch_target)` 与 `lock_verify_interval=30.0`。
  - `tests/unit/infrastructure/dispatch/test_delivery_runner.py`：移除对 `PostgresDispatchLock`/`postgresql_dispatch_lock_key` 的引用，新增 `_FakeLeaseEngine` 纯单测覆盖参数校验、获租/幂等续获/幂等退租（验证短事务退出与未调用 `engine.connect()`）、占租限频与获租重置、`OperationalError`/`OSError` 异常脱敏、`verify()` 未持租短路/续租/过期失租/异常清态，以及双后端装配与 `lock_verify_interval` 选择；保留既有 `DeliveryRunner`（含失租自愈）与 `SubmitterLock` 全部测试。
  - 偏差说明：无契约偏差。补充了对 `lease_ttl_seconds` 的 `math.isfinite()` 校验以防 `NaN`/`inf` 绕过 `<= 0` 判断；`dispatch_leases` 表名保持未限定以沿用连接 `search_path`。
- 检查结果：
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/dispatch/test_delivery_runner.py`：通过（`26 passed in 0.89s`）
  - `uv run --locked --no-sync ruff check src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`：通过（`6 files already formatted`）
  - `uv run --locked --no-sync mypy src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`：通过（`Success: no issues found in 6 source files`）
  - `git diff --check -- src/conflua/infrastructure/dispatch tests/unit/infrastructure/dispatch/test_delivery_runner.py`：通过（无空白错误）
  - `git diff --stat`（本任务代码与测试文件）：3 files changed, 366 insertions(+), 180 deletions(-)
- 风险与阻塞：本机无真实 PostgreSQL 实机环境，未实测真实 PG 跨进程抢租、时钟与 `search_path` 行为，待 `T01` 合入 `0005_dispatch_leases` 迁移及后续环境/验收阶段核对；当前任务无代码阻塞，未越界修改 `infrastructure/persistence/*`、`migrations/*` 或 `application/*`。
