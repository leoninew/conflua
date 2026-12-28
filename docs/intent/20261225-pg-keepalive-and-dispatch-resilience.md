# Intent / 意图：pg-keepalive-and-dispatch-resilience

最后修改时间: 2026-12-28 16:00:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **问题背景**：在 macOS 笔记本配合远端 PostgreSQL 后端运行的场景中，系统夜间进入 Deep Idle Sleep 并间歇性短促 `DarkWake`（5–6 秒）时，远端数据库 TCP 连接易出现静默半开（对端/中间网络丢弃连接状态且未返回 TCP RST）。由于当前 PostgreSQL 引擎仅配置了建连超时 `connect_timeout=5`，未启用短周期 libpq TCP Keepalive，也未设置语句超时和事务空闲超时，客户端 `libpq` 会沿用 macOS 默认 2 小时活跃时间的 `net.inet.tcp.keepidle`，导致同步查询在 `poll()`/`recv()` 处长时间挂起。
- **直接后果**：单线程轮询投递调度器 `DeliveryRunner`（`conflua-dispatch`）阻塞后，所有频道新消息均只入库停留在 `status="pending"` 无法投递，且既无退出日志也无后续错误日志，只能通过重启进程恢复；同时 `PostgresDispatchLock` 持有单一长连接且缺少周期探活，网络中断后存在锁静默失效却继续调度的隐患；`DeliveryRunner.close()` 与 `MemberPresenceRunner.close()` 使用无超时 `thread.join()`，后台线程阻塞时会拖慢甚至阻断优雅退出时的下游资源清理。
- **目标**：
  1. 为 PostgreSQL 连接默认开启短周期 TCP Keepalive 与有界服务端语句/事务空闲超时，将半开死连接探测与孤儿事务释放从数小时收敛到约 60 秒以内，同时完整保留用户通过 URL 参数或配置显式覆盖的能力。
  2. 为 `PostgresDispatchLock` 补齐周期存活探测与 `DeliveryRunner` 失锁自愈重连机制，防止网络抖动或休眠恢复后静默失锁。
  3. 为 `DeliveryRunner.close()` 与 `MemberPresenceRunner.close()` 增加有限退出超时，并补齐调度器慢轮询告警日志，提升可观测性与退出确定性。
- **约束**：
  - 不改变 SQLite 后端行为、PostgreSQL Schema 隔离语义与现有 Alembic 在线/离线迁移契约。
  - 所有新增日志与异常信息必须脱敏，严禁泄露 DSN、密码或敏感查询参数。
  - 跨平台兼容 macOS / Linux / Windows，不得引入仅单平台可用而导致其他平台建连报错的参数。

## Scope / 范围

- **纳入范围**：
  - `src/conflua/infrastructure/persistence/orm/dialect.py`：PostgreSQL 引擎默认注入 libpq TCP Keepalive 参数（支持 URL 覆盖与 `keepalives=0` 禁用）与连接级 `idle_in_transaction_session_timeout`（不覆盖用户显式 `options`）。
  - `src/conflua/infrastructure/persistence/orm/transaction.py`、`database.py`、`src/conflua/infrastructure/persistence/dependencies.py`、`src/conflua/bootstrap/settings.py`、`storage.py`：引入并透传 `postgresql_statement_timeout_seconds`（运行时事务 `SET LOCAL statement_timeout`）与 `postgresql_idle_in_transaction_timeout_seconds` 配置。
  - `src/conflua/infrastructure/dispatch/lock.py`、`delivery.py`、`presence.py`、`dependencies.py`：为 `DispatchLock` 增加 `verify()` 探活接口、`PostgresDispatchLock` 实现探活与失效清理、`DeliveryRunner` 增加周期锁校验与失锁重获自愈、慢轮询告警及 `DeliveryRunner`/`MemberPresenceRunner` 有限 `close()` 超时。
  - `config/conflua.yaml`、`.env.example`、`migrations/README.md` 与对应后端单元测试。
- **明确不纳入范围**：
  - 不改动前端 Web UI、桌面端 Rust 壳（`desktop/`）、Android 移动端（`mobile/`）与远程隧道（`remote_access/`）。
  - 不重构 `DeliveryRunner` 的单线程主循环架构或引入异步数据库驱动（`asyncpg`/`psycopg` async）。
  - 不改动现有数据库表结构与迁移脚本（零 Schema 变更）。

## Acceptance criteria / 验收标准

- **A01（PostgreSQL 双向 TCP Keepalive 默认值与 URL 覆盖）**：`create_postgresql_engine()` 在 `database.url` 未显式指定时默认通过 `connect_args` 注入客户端 libpq 参数 `keepalives=1`、`keepalives_idle=30`、`keepalives_interval=10`、`keepalives_count=3`、`tcp_user_timeout=30000`，并在 `connect_args["options"]` 中同步注入 PostgreSQL 服务端会话 GUC `-c tcp_keepalives_idle=30`、`-c tcp_keepalives_interval=10`、`-c tcp_keepalives_count=3`（保障客户端断网丢 FIN 后服务端同样在 ~60s 内探测死连接并释放会话级咨询锁）；当 URL 显式指定 `keepalives=0` 时同时跳过客户端 `keepalives_*` 与服务端 `tcp_keepalives_*` 默认注入；当 URL 显式指定任意单项客户端 query 参数或在 `options` 中显式指定任意 `tcp_keepalives_*` GUC 时保留用户值不覆盖；原有 `connect_timeout`、`pool_pre_ping=True`、`pool_recycle`、敏感选项剥离脱敏与 `search_path` 行为无回归。
- **A02（PostgreSQL 语句超时与事务空闲超时防护）**：
  - `DatabaseSettings` 新增 `postgresql_statement_timeout_seconds`（默认 `60`，校验范围 `1..600`）与 `postgresql_idle_in_transaction_timeout_seconds`（默认 `60`，校验范围 `5..600`），并经 `storage.py` → `persistence/dependencies.py` → `Database`/`create_postgresql_engine` 完整透传；
  - `configure_transaction()` 在 PostgreSQL 读写事务中设置 `SET LOCAL statement_timeout = '<N>s'`（默认 `60s`，高于默认 `lock_timeout=30s`，避免正常锁等待误触 `QueryCanceled`），且不干扰 `migrations/postgresql/env.py` 中的 DDL 迁移流程；
  - `create_postgresql_engine()` 在 URL `options` 未显式指定 `idle_in_transaction_session_timeout` 时自动追加 `-c idle_in_transaction_session_timeout=<N>s`，已显式指定时保持原值不重复追加。
- **A03（`PostgresDispatchLock` 周期探活、占锁可观测性与 `DeliveryRunner` 失锁自愈）**：`DispatchLock` 协议新增 `verify() -> bool`（`SubmitterLock` 检查文件句柄有效性，`PostgresDispatchLock` 通过 `SELECT 1` 探测锁连接，异常时安全关闭连接、清空 `self._connection`、脱敏记录 `WARNING` 并返回 `False`）；`PostgresDispatchLock.acquire()` 在 `pg_try_advisory_lock` 返回 `False`（锁被其他连接或尚未超时的僵尸连接占用）时，按节流周期（默认 `30.0s`）输出脱敏 `WARNING` 日志（仅含 `schema`），在成功获锁或 `release()` 时重置节流计时，避免静默空转；`DeliveryRunner._run()` 按固定周期（默认 `30.0s`，不随 `0.2s` 轮询放大打库）调用 `verify()`，检测到失锁后立即停止继续 claim、收口当前活跃 future、释放锁并回到外层循环重新执行 `acquire()` 与 `coordinator.recover()` 完成自愈。
- **A04（后台 Runner 有限退出超时与慢轮询可观测性）**：`DeliveryRunner.close()` 与 `MemberPresenceRunner.close()` 均采用有限超时 `self.thread.join(timeout=...)`（默认 `5.0s`），若超时线程仍存活则记录 `WARNING` 日志后返回，不无限阻塞下游资源关闭；`DeliveryRunner._run()` 单次数据库轮询或 claim 耗时超过阈值（默认 `10.0s`）时记录 `WARNING` 告警（含阶段名与耗时毫秒数）。
- **A05（配置模板、说明文档同步与零敏感信息泄露）**：`config/conflua.yaml`、`.env.example`、`migrations/README.md` 同步记录新增配置项、默认值与 URL 覆盖方式；所有新增日志与错误信息均不泄露 DSN、密码或敏感 query 参数。
- **A06（质量门禁与全量单元测试通过）**：补充覆盖 Keepalive 注入/覆盖、事务超时配置、锁探活失锁自愈、Runner 有限退出超时与慢轮询告警的轻量单元测试（无真实外部 PG 依赖、无真实长等待）；Python `mypy src tests`、`mypy migrations`、`mypy` 维护脚本、`ruff check .`、`ruff format --check .`、`pytest tests/unit scripts/test_agent.py` 与 `git diff --check` 全部通过且零新增警告。

## Workload and decomposition / 工作量与拆分

- 本次变更横跨**持久化引擎/配置装配层**与**后台投递调度/锁管理层**两个职责清晰且文件边界完全零重叠的模块，另需独立 diff 审查与全仓门禁复验。
- 拆分为 2 个可并行推进的实施子任务（`T01` 持久化层、`T02` 调度器与锁层）及 1 个独立验收子任务（`T03`），在 Conflua 频道建立对应父子任务 DAG。

## Questions and decisions / 未决问题与决定

- **D01（Keepalive 默认值与覆盖策略）**：默认启用 `keepalives=1`、`keepalives_idle=30`、`keepalives_interval=10`、`keepalives_count=3`、`tcp_user_timeout=30000`（最坏约 60s 发现死连接），不额外向 YAML 暴露 5 个底层 socket 键，统一沿用 libpq URL query 参数覆盖方式（含 `keepalives=0` 显式关闭）。用户于 `seq: 7` 授权实施，默认采纳。
- **D02（`statement_timeout` 作用范围）**：在 `configure_transaction()` 通过 `SET LOCAL statement_timeout` 仅作用于运行时读写事务（默认 `60s`，大于默认 `lock_timeout=30s`），不写入连接级 `options`，避免拦截长时间 DDL 迁移或覆盖用户在 URL 中设置的连接级 `options`。用户于 `seq: 7` 授权实施，默认采纳。
- **D03（`idle_in_transaction_session_timeout` 默认值）**：默认 `60s`（写事务中途休眠时，远端 PG 60s 后自动中断孤儿事务并释放 `pg_advisory_xact_lock`），通过 `DatabaseSettings.postgresql_idle_in_transaction_timeout_seconds` 配置并在 `create_postgresql_engine()` 的 `options` 中生效（不覆盖 URL 已显式声明的值）。用户于 `seq: 7` 授权实施，默认采纳。
- **D04（2026-12-28 修订 2：服务端会话 `tcp_keepalives_*` GUC 注入与占锁限频告警）**：2026-12-28 线上实测发现，仅配置客户端 libpq Keepalive 时，若客户端断网导致 TCP FIN 丢失，客户端 30s 发现失联并释放本地句柄，但 PostgreSQL 服务端仍沿用默认 `tcp_keepalives_idle=7200s`（约 2 小时）继续持有处于 `idle` 态的 `AUTOCOMMIT` 会话级咨询锁 `pg_try_advisory_lock`，导致客户端恢复联网后每 0.5s 静默抢锁失败、消息长期积压在 `pending`。鉴于 `tcp_keepalives_idle` / `tcp_keepalives_interval` / `tcp_keepalives_count` 均为 `USERSET`（`context='user'`）跨平台参数，决定在 `create_postgresql_engine()` 的 `options` 中对称注入默认 `30 / 10 / 3`（不注入非跨平台的服务端 `tcp_user_timeout`），`keepalives=0` 时同步跳过、URL `options` 显式声明时保留原值；同时为 `PostgresDispatchLock.acquire()` 被占锁路径补充默认 `30.0s` 限频 `WARNING` 日志。用户于频道 `0SNR6PM7009XH` `seq: 38` 授权更新文档并修复。

## Risks and review / 风险与审查记录

- **风险与注意事项**：
  1. `tcp_user_timeout` 在 Linux 生效、在 macOS/Windows 上由 libpq 静默忽略（已实测 macOS `psycopg 3.3.4` / `libpq 18` 正常接受无报错），但仍需在 Windows CI 单元测试中确保全绿。
  2. `DeliveryRunner.close()` 超时返回后，如后台 daemon 线程仍阻塞在尚未触发 keepalive 的系统调用上，后续 `database.close()` 会 `dispose()` 连接池，最终随进程退出回收；超时告警日志将明确记录该异常退出态。
  3. 仅依赖客户端 Keepalive 无法把死连接检测缩短到毫秒级，60s 是兼顾移动/弱网误断与休眠快速恢复的折中值；用户可通过 `database.url` 自行微调。
- **授权来源**：频道 `0SMRARWK00FXH`（`1225`），用户于 `seq: 3` 要求排查投递无回复根因、于 `seq: 5` 要求按 `/conflua:flow` 完成记录和任务拆分、于 `seq: 7` 授权拉起 `agy + gemini-helium` 成员实施并拉起 `agy + gemini-4-neon` 成员审查验收，文档置为 `Accepted` 进入 Implementation。
