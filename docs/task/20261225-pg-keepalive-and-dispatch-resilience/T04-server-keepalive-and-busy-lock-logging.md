# Task / 子任务 T04：server-keepalive-and-busy-lock-logging

最后修改时间: 2026-12-28 16:02:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261225-pg-keepalive-and-dispatch-resilience.md](../../intent/20261225-pg-keepalive-and-dispatch-resilience.md)、[20261225-pg-keepalive-and-dispatch-resilience.md](../../plan/20261225-pg-keepalive-and-dispatch-resilience.md)（修订 2，`D04` / `C01` / `C03`）。
- 背景与交付目标：针对 2026-12-28 实测暴露的“客户端断网丢 FIN 后，PostgreSQL 服务端因沿用默认 `tcp_keepalives_idle=7200s` 持续持有 `AUTOCOMMIT` 会话级咨询锁 `pg_try_advisory_lock` 长达约 2 小时、客户端恢复联网后反复抢锁返回 `False` 且静默空转”问题：
  1. 在 `src/conflua/infrastructure/persistence/orm/dialect.py` 的 `create_postgresql_engine()` 连接 `options` 中对称注入 PostgreSQL 服务端会话 GUC `-c tcp_keepalives_idle=30`、`-c tcp_keepalives_interval=10`、`-c tcp_keepalives_count=3`（仅当 `url.query.get("keepalives") != "0"` 且用户原始 `options` 未显式声明对应项时注入；不注入 Linux 专属服务端 `tcp_user_timeout`）。
  2. 在 `src/conflua/infrastructure/dispatch/lock.py` 的 `PostgresDispatchLock.acquire()` 中为 `pg_try_advisory_lock` 返回 `False` 增加按 `busy_log_interval`（默认 `30.0s`）限频的脱敏 `WARNING` 日志，并在获锁或 `release()` 时重置节流计时。
  3. 同步更新 `.env.example`、`migrations/README.md` 与对应单元测试，满足 `A01`、`A03`、`A05`、`A06`。
- 可写范围：
  - `src/conflua/infrastructure/persistence/orm/dialect.py`
  - `src/conflua/infrastructure/dispatch/lock.py`
  - `.env.example`
  - `migrations/README.md`
  - `tests/unit/infrastructure/test_postgresql_persistence.py`
  - `tests/unit/infrastructure/dispatch/test_delivery_runner.py`
  - `docs/intent/20261225-pg-keepalive-and-dispatch-resilience.md`
  - `docs/plan/20261225-pg-keepalive-and-dispatch-resilience.md`
  - `docs/verification/20261225-pg-keepalive-and-dispatch-resilience.md`
  - 本任务文档。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，分支 `develop`（未执行 `git commit` / `git push`）。
- 实际变更：
  - `src/conflua/infrastructure/persistence/orm/dialect.py`：新增 `_DEFAULT_SERVER_KEEPALIVE_OPTIONS`（`tcp_keepalives_idle=30`、`tcp_keepalives_interval=10`、`tcp_keepalives_count=3`）与统一 token 匹配辅助函数 `_has_pg_option()`；在 `create_postgresql_engine()` 的 `connect_args["options"]` 中（当 `url.query.get("keepalives") != "0"` 且用户原始 `options` 未显式声明对应项时）对称追加服务端 `-c tcp_keepalives_*` GUC，并继续保持 `-c search_path=<schema>` 在末尾。
  - `src/conflua/infrastructure/dispatch/lock.py`：`PostgresDispatchLock.__init__` 新增可选参数 `busy_log_interval: float = 30.0`；在 `acquire()` 遇 `pg_try_advisory_lock` 返回 `False` 时按 `busy_log_interval` 节流记录脱敏 `WARNING`（仅含 `schema`），并在成功获锁或 `release()` 时重置节流时间。
  - `.env.example`、`migrations/README.md`：同步补充服务端会话 `options` 中 `tcp_keepalives_*` 默认注入、`options` 覆盖与 `keepalives=0` 同步跳过说明。
  - `tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/infrastructure/dispatch/test_delivery_runner.py`：更新并新增服务端 `tcp_keepalives_*` 默认注入、`keepalives=0` 跳过、`options` 显式覆盖/防子串误判测试，以及 `PostgresDispatchLock` 占锁告警限频与获锁重置测试。
- 检查结果（均通过）：
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_postgresql_persistence.py tests/unit/infrastructure/dispatch/test_delivery_runner.py -v`：`43 passed in 7.58s`
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_storage.py tests/unit/bootstrap/test_config.py tests/unit/infrastructure/dispatch/test_presence_runner.py -v`：`70 passed in 4.97s`
  - `uv run --locked --no-sync ruff check src tests`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check src tests`：`542 files already formatted`
  - `uv run --locked --no-sync mypy src tests`：`Success: no issues found in 539 source files`
  - 真实 PostgreSQL 会话参数兼容性核验：传入 `options="-c tcp_keepalives_idle=30 -c tcp_keepalives_interval=10 -c tcp_keepalives_count=3 -c idle_in_transaction_session_timeout=60s"` 后 `SHOW tcp_keepalives_*` 返回 `30 / 10 / 3` 且零错误。
  - `git diff --check`：exit 0。
