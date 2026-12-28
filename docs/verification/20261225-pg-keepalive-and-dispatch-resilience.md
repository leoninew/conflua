# Verification / 验证：pg-keepalive-and-dispatch-resilience

最后修改时间: 2026-12-28 16:02:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线**：主工作区仓库根目录，分支 `develop @ 10cbae9b`（未提交工作区）；对照已 `Accepted` 的意图文档 [20261225-pg-keepalive-and-dispatch-resilience.md](../intent/20261225-pg-keepalive-and-dispatch-resilience.md)（`A01`–`A06`）与总计划 [20261225-pg-keepalive-and-dispatch-resilience.md](../plan/20261225-pg-keepalive-and-dispatch-resilience.md)（`C01`–`C05`）执行独立逐行 `git diff` 审查、边界对抗复核与全仓门禁复跑。
- **实际差异范围与边界核对**：`git diff --stat` 共修改 17 个文件（`781 insertions(+), 129 deletions(-)`），严格落入 `T01`/`T02` 授权边界且零重叠：
  - **T01（`T2`，持久化与配置，12 个文件）**：`src/conflua/infrastructure/persistence/orm/dialect.py`、`transaction.py`、`database.py`、`src/conflua/infrastructure/persistence/dependencies.py`、`src/conflua/bootstrap/settings.py`、`storage.py`、`config/conflua.yaml`、`.env.example`、`migrations/README.md`、`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/bootstrap/test_storage.py`、`tests/unit/bootstrap/test_config.py`。
  - **T02（`T3`，调度锁与后台 Runner，5 个文件）**：`src/conflua/infrastructure/dispatch/lock.py`、`delivery.py`、`presence.py`、`tests/unit/infrastructure/dispatch/test_delivery_runner.py`、`test_presence_runner.py`（`dispatch/dependencies.py` 按方案通过默认参数透传无需改动）。
  - **未触及禁改区确认**：`migrations/postgresql/env.py`、全部数据库迁移脚本、`web/`、`desktop/`、`mobile/`、`remote_access/` 均零变更。
  - **敏感信息与路径扫描**：全部 `git diff` 新增代码、配置与文档零私有域名、零本机绝对路径、零真实密码/DSN 泄露；Flow 文档中 `P2-1` 检出的 1 处非敏感本机绝对路径已由主责清理并复核通过。
- **子任务集成核对**：`T01` 与 `T02` 合并后全仓类型检查、代码规范、格式化与单元测试一次性全绿，无契约冲突与导入环。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/infrastructure/persistence/orm/dialect.py:15-24, 137-144` 默认注入 `keepalives=1`、`keepalives_idle=30`、`keepalives_interval=10`、`keepalives_count=3`、`tcp_user_timeout=30000`；`url.query.get("keepalives") == "0"` 时完全跳过 `keepalives_*` 默认注入；URL 显式传入任意单项时保留原值不覆盖；`private_options` 剥离、`pool_pre_ping=True`、`pool_recycle`、`hide_parameters=True` 及错误脱敏零回归。本地 `psycopg.conninfo.make_conninfo` 核验所有整型参数可正常生成 libpq 连接串；由 `test_create_postgresql_engine_configures_pool_and_checks_server_version`、`test_create_postgresql_engine_keepalive_url_overrides_and_disable` 覆盖。 |
| A02 | 通过 | `src/conflua/bootstrap/settings.py:80-81` 新增 `postgresql_statement_timeout_seconds`（默认 `60`，`1..600`）与 `postgresql_idle_in_transaction_timeout_seconds`（默认 `60`，`5..600`），经 `storage.py:72-97` → `persistence/dependencies.py:55-193` → `database.py:30-75` / `dialect.py:114-135` 完整透传（含 `migrate_database` 透传 `idle_in_transaction_timeout_seconds`）。`dialect.py:29-33, 127-134` 通过 `_IDLE_IN_TRANSACTION_OPTION_PATTERN` 忽略大小写去重并防范 `app.idle_in_transaction_session_timeout` / `my_idle_in_transaction_session_timeout` 子串误判，且始终将 `-c search_path=<schema>` 置于末尾。`transaction.py:15, 62-84` 对 PostgreSQL 读写事务均执行 `SET LOCAL statement_timeout = '<N>s'`，写事务在 `acquire_postgresql_write_lock` 之前执行，默认 `60s > lock_timeout 30s` 保留 `55P03` → `503 database_busy` 契约；`migrations/postgresql/env.py` 未经 `configure_transaction()`，DDL 迁移不受运行时 `statement_timeout` 限制。 |
| A03 | 通过 | `src/conflua/infrastructure/dispatch/lock.py:17-20, 49-50, 117-135` 为 `DispatchLock` 新增 `verify() -> bool`：`SubmitterLock.verify()` 返回 `self.file is not None`；`PostgresDispatchLock.verify()` 未持锁返回 `False`，持锁执行 `SELECT 1`，捕获 `(SQLAlchemyError, OSError)` 后先置空 `self._connection = None` 再调用 `_safe_close`，仅记录脱敏 `schema`/`error`/`sqlstate`。`src/conflua/infrastructure/dispatch/delivery.py:72-240` 外层持锁循环配合 `lock_held`/`lost_lock` 状态机：按 `lock_verify_interval=30.0s` 周期探活，失锁时记录 `WARNING`、停止继续 claim、收口当前 `active` futures 并在 `finally` 幂等释放锁，未停止时重新 `acquire()`（重获记录 `INFO`）并重新执行 `coordinator.recover()`；`stop.set()` 并发竞态与 `recover()` 瞬时异常均安全释放锁并退避重试，无死循环、无重复释放或连接泄漏。 |
| A04 | 通过 | `src/conflua/infrastructure/dispatch/delivery.py:34-42` 与 `presence.py:29-39` 均采用 `self.thread.join(timeout=self.close_timeout)`（默认 `5.0s`），超时仍存活记录含线程名与超时的 `WARNING` 后返回，避免阻塞 `http.py:_build_lifespan` 下游资源关闭。`delivery.py:51-70, 132-147` 在 `unconfirmed_inputs`、`claim_activation_work`、`claim_delivery` 三阶段使用 `try/finally` 记录单次耗时，超过 `slow_poll_warning_seconds`（默认 `10.0s`）输出含 `stage` 与 `duration_ms` 的 `WARNING`（异常路径同样覆盖）。 |
| A05 | 通过 | `config/conflua.yaml:28-29`、`.env.example:18-22`、`migrations/README.md:37-39` 与代码默认值、范围约束及 URL 覆盖/`keepalives=0` 语义完全一致；新增代码与日志零敏感信息（DSN/密码/敏感 query）泄露。 |
| A06 | 通过 | 新增与更新的 5 个单测文件共 112 用例在 `1.38s` 内全部通过（最慢单用例 `0.15s`），无真实外部 PostgreSQL 依赖、无真实长等待、零隐藏警告；全仓 7 项质量门禁独立复跑全部通过且零新增警告。 |

## Review findings / 独立审查分级结论

### 阻断项（P0 / P1）

- **无**（0 项 P0，0 项 P1）。全部验收标准 `A01`–`A06` 均已满足。

### 建议优化项（P2，非阻断）

1. **P2-1（已关闭：Task 文档残留本机绝对路径）** — `docs/task/20261225-pg-keepalive-and-dispatch-resilience/T01-pg-keepalive-and-timeouts.md:36`
   - **证据**：原第 36 行 `工作区与基线` 写入了开发者本机绝对路径，其余文档（`intent`、`plan`、`T02`、`T03`）均使用 `主工作区仓库根目录`。
   - **处置**：主责已将其替换为 `主工作区仓库根目录` 并复扫确认全量 Flow 文档与代码 diff 零本机绝对路径残留。
2. **P2-2（`statement_timeout` 与 `lock_timeout` 跨字段约束提示）** — `src/conflua/bootstrap/settings.py:79-81`、`src/conflua/infrastructure/persistence/orm/transaction.py:72-84`
   - **证据**：`postgresql_lock_timeout_seconds` 允许 `1..300`、`postgresql_statement_timeout_seconds` 允许 `1..600`，且写事务中 `SET LOCAL statement_timeout` 在 `acquire_postgresql_write_lock()` 之前执行。默认 `60s > 30s` 时完全正常；但若部署方把 `statement_timeout` 调至 `<= lock_timeout`（例如 `statement_timeout=10`、`lock_timeout=30`），写锁等待会先触发 SQLSTATE `57014 QueryCanceled` 而非 `55P03 LockNotAvailable`，绕过 `exception_handlers.py:211` 的 HTTP `503 database_busy` 映射。
   - **建议**：当前实现符合 `A02`/`C02`；后续迭代可在文档显式提示保持 `statement_timeout > lock_timeout`，或评估在写事务中将 `SET LOCAL statement_timeout` 放在 `acquire_postgresql_write_lock()` 之后（锁等待已由 `lock_timeout` 独立保护）。
3. **P2-3（`dialect.py` URL 边缘输入兼容）** — `src/conflua/infrastructure/persistence/orm/dialect.py:29-33, 137-144`
   - **证据**：
     - 重复 query 参数复现：`make_url("postgresql+psycopg://role@host:5432/db?keepalives=1&keepalives=0").query.get("keepalives")` 返回 `('1', '0')`（非 `"0"`），`dialect.py:139` 判定为 `True` 并注入 `keepalives_*` 默认项（尽管 psycopg 建连阶段本身也会因 tuple 值报错）；另按 `A01`/`C01`，`?keepalives=0` 仅跳过 `keepalives_*`，仍会注入 `tcp_user_timeout=30000`（Linux 如需一并禁用需同时传 `tcp_user_timeout=0`，与 `.env.example`、`migrations/README.md` 口径一致）。
     - PostgreSQL `options` 写法复现：`--idle-in-transaction-session-timeout=30s`（连字符）或 `--idle_in_transaction_session_timeout 30s`（空格分隔值）未被 `_IDLE_IN_TRANSACTION_OPTION_PATTERN` 匹配，后置追加的 `-c idle_in_transaction_session_timeout=60s` 会覆盖该显式值。
   - **建议**：属罕见边缘用法，不阻断本次交付；后续若需更宽容解析，可扩展正则支持 `[-_]` 与空格分隔值，并对重复 `keepalives` 键做单值校验。
4. **P2-4（单元测试边缘路径补充建议）** — `tests/unit/infrastructure/dispatch/test_delivery_runner.py:486-525, 567-616`、`tests/unit/bootstrap/test_storage.py:345-397`
   - **证据**：生产代码逻辑均已正确覆盖，但单测可进一步加固三处细节：（1）`test_delivery_runner_verifies_lock_and_recovers_after_lock_loss` 在失锁时 `active` 为空，未直接断言失锁瞬间存在在途 future 时的 drain 与停止 claim 顺序；（2）`test_delivery_runner_warns_on_slow_poll_stages` 未覆盖三阶段抛异常时 `finally` 仍打印慢轮询告警；（3）`test_open_and_migrate_database_postgresql_forwards_custom_schema` 对 `migrate_database` 仅验证默认 `60s`，可顺带传入非默认 `postgresql_idle_in_transaction_timeout_seconds` 断言透传。

## Check results / 检查结果

以下检查均在主工作区仓库根目录（macOS / Python `3.12.10` / `uv run --locked --no-sync`）独立实跑：

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过：`Success: no issues found in 522 source files`（exit 0） |
| `uv run --locked --no-sync mypy migrations` | 通过：`Success: no issues found in 10 source files`（exit 0） |
| `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py` | 通过：`Success: no issues found in 6 source files`（exit 0，仅输出既有的 `pyproject.toml: note: unused section(s): module = ['dynaconf']`） |
| `uv run --locked --no-sync ruff check .` | 通过：`All checks passed!`（exit 0） |
| `uv run --locked --no-sync ruff format --check .` | 通过：`1336 files already formatted`（exit 0） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过：`1630 passed, 2 skipped in 29.59s`，零 warnings（exit 0；2 个 skipped 为既有 `test_lan_listener.py` 本机无双回环地址环境跳过） |
| 定向慢耗与告警核查（`pytest -v --durations=10 -W default` 覆盖全部 5 个改动测试文件） | 通过：`112 passed in 1.38s`，最慢单用例 `0.15s`，零 warnings、零真实长等待 |
| `git diff --check` | 通过：无输出（exit 0） |
| `psycopg.conninfo.make_conninfo` 离线参数兼容核验 | 通过：完整接受默认 `connect_timeout`/`keepalives*`/`tcp_user_timeout`/`options` 整型与字符串参数，无报错 |
| 真实外部 PostgreSQL 跨 macOS Deep Idle Sleep 实机复测 | 未运行（遵循禁止连接外部数据库约束，以离线 `psycopg.conninfo` 核验与单元测试替代） |

## Risks and conclusion / 风险与结论

- **验收结论**：**审查通过（无 P0/P1 阻断项）**。`A01`–`A06` 全部达成，代码范围严格合规，全仓静态检查、格式化、单元测试与差异检查均一次通过。
- **剩余风险与待决策事项**：
  1. **未连接真实远端 PostgreSQL 执行跨 macOS Deep Idle Sleep / `DarkWake` 端到端实机演练**：当前已通过 `psycopg.conninfo.make_conninfo` 验证参数合法性及全量 mock 单元测试，建议在发布/本地自用环境按真实休眠场景抽查一次日志，确认 60s 内探活断连并自动重获派发锁。
  2. **Windows 平台 CI 校验**：`tcp_user_timeout` 在 macOS `psycopg/libpq` 下已确认安全接受，Windows 端仍需依赖 CI 跑通单测确认无平台差异。
  3. **提交前清理与授权**：`P2-1` 已由主责顺手清理完毕；当前工作区无未闭环阻断项，待用户明确授权后再按 `/conflua:commit` 执行 `git commit` / `git push`（本次验收未修改任何业务/测试/配置文件，未执行 Git 提交）。

## Revision 2 verification / 修订 2 验证补充（2026-12-28，T04）

- **补充范围**：对应修订 2（`D04` / `C01` / `C03` / `T04`），修复仅配客户端 Keepalive 导致断网丢 FIN 后 PostgreSQL 服务端沿用默认 `7200s` 持续占锁且客户端静默空转的问题；改动 `dialect.py`、`lock.py`、`.env.example`、`migrations/README.md`、`test_postgresql_persistence.py`、`test_delivery_runner.py` 及 `20261225-pg-keepalive-and-dispatch-resilience` 系列文档。
- **验收证据**：
  - `A01`（双向 Keepalive）：`dialect.py` 在 `url.query.get("keepalives") != "0"` 时默认向服务端 `options` 注入 `-c tcp_keepalives_idle=30 -c tcp_keepalives_interval=10 -c tcp_keepalives_count=3`，`keepalives=0` 时客户端与服务端同步跳过；URL `options` 显式声明任一项时保留用户值不覆盖，防 `app.tcp_keepalives_idle` 等子串误判；真实 PostgreSQL 会话实测 `SHOW tcp_keepalives_*` 生效为 `30 / 10 / 3`。
  - `A03`（占锁可观测性）：`PostgresDispatchLock.acquire()` 在 `pg_try_advisory_lock` 返回 `False` 时按默认 `30.0s` 限频记录脱敏 `WARNING`（仅含 `schema`），获锁或 `release()` 后重置节流计时。
  - `A05` / `A06`（文档与门禁）：`.env.example`、`migrations/README.md` 同步更新；`pytest` 覆盖全部 5 个关联单测文件共 `113 passed`（`43 passed` + `70 passed`），`ruff check src tests`、`ruff format --check src tests`、`mypy src tests`（`539 source files`）与 `git diff --check` 全部通过。
