# Verification / 验证：channel-scoped-db-locks

最后修改时间: 2026-12-28 17:46:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：基于主工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `dbcd7e66`，工作区全部变更未提交），逐文件通读 `git status --short`、`git diff --stat` 与全量 `git diff`，**完全满足意图 `A01`–`A06` 与总计划 `C01`–`C05`**。针对 `T04` 独立审查提出的 P2 观察项（`SQLAlchemyDeliveryRepository.bump_activation_attempt()` 状态守卫），主责已当场改为条件 `UPDATE ... RETURNING`（校验 `status='queued'`、`submission_method='queue'`、`attempt_count>0`、`queued_submission_id/receipt_metadata IS NOT NULL`、`activation_attempted_at IS NULL`、`is_deleted=false`）并在 `tests/integration/test_repository_sql.py` 补充回归断言后完成全仓复验。
- **范围与清理核查**：
  - 零遗留死代码：全仓 `src/`、`migrations/`、`config/`、`.env.example`、`tests/` 检索确认 `PostgresDispatchLock`、`postgresql_dispatch_lock_key`、`pg_try_advisory_lock` 与服务端 `-c tcp_keepalives_*` GUC 注入逻辑均已彻底清理；`acquire_postgresql_write_lock` / `pg_advisory_xact_lock` 仅保留于 `migrations/postgresql/env.py`（DDL 迁移互斥）与 `SQLAlchemyRoomRepository.lock_workspace()`（单工作区路径互斥）。
  - 零越界误改与零历史迁移篡改：未触碰前端 Web UI、`desktop/`、`mobile/`、`remote_access/` 或历史迁移 `0001`–`0004`；`DatabaseSettings` 未删减任何既有超时字段，100% 兼容存量 `.env` 配置。
- **各子任务交付审查与集成核对**：
  - **T01（频道任务 `T2`）**：双端配对迁移 `0005_dispatch_leases`、`DispatchLeaseRecord`、`migrations.py` head/升级链、`transaction.py` 去全局写锁、`dialect.py` 去服务端 keepalive GUC、`rooms`/`channels`/`deliveries`/`members` 锁原语与定位查询及配置/文档精简均与设计一致，集成后与 `T02`/`T03` 端口及测试完全匹配。
  - **T02（频道任务 `T3`）**：`PostgresDispatchLease` 以短事务 `engine.begin()` + `SET LOCAL` 超时 + PG 服务端时钟 `statement_timestamp()` / `make_interval(secs => :ttl_seconds)` 完整替换 `PostgresDispatchLock`；`create_delivery_runner()` 在 PG 上正确注入 `lock_verify_interval=10.0`（SQLite 保持 `SubmitterLock` 与 `30.0`）；日志严格脱敏。
  - **T03（频道任务 `T4`）**：`application/persistence.py` 与全部应用写服务完成频道级/房间级/工作区级加锁改造及 `DeliveryService` 空闲只读轮询；范围外同步 1 处测试断言（`tests/unit/application/test_member_binding.py:306`）经核实合理（`candidates()` 中 `record_observations()` 与 `session_joined_channels()` 各查询一次房间活跃绑定）。
  - **T04（频道任务 `T5`，本验证报告）**：独立完成全量 diff 审查、全仓 46 处 `scope.write` 写路径防死锁审计（含 `MemberService.update_member` 动态 scope 与 HTTP 请求事务边界核查）、租约/迁移/配置安全审计及全部 8 项质量门禁独立复验。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/infrastructure/persistence/orm/transaction.py:51-83` 在 PG 写事务中仅设置 `READ COMMITTED`、`postgresql_readonly=False`、`SET LOCAL statement_timeout` 与 `SET LOCAL lock_timeout`，已移除全库 `pg_advisory_xact_lock` 与 `postgresql_dispatch_lock_key`；`orm/database.py:66-72` 同步去除了 `postgresql_schema` 传参；`migrations/postgresql/env.py:34-37,59-65` 保留在线/离线 DDL 迁移互斥锁；`interfaces/http/exception_handlers.py:219,236` 保持 `55P03` → HTTP `503 database_busy` 映射。由 `test_postgresql_persistence.py` 与 `test_migrate_cli.py` 覆盖通过。 |
| A02 | 通过 | `SQLAlchemyRoomRepository.lock()`（PG `FOR NO KEY UPDATE`）与 `lock_workspace()`（PG `pg_advisory_xact_lock(hashtextextended('conflua:workspace:' || current_schema() || ':' || :workspace_identity, 0))`）、`SQLAlchemyChannelRepository.lock()` / `lock_many()`（去重并按 `(room_id, id)` 升序 `ORDER BY room_id, id FOR NO KEY UPDATE`，空列表短路） / `lock_room_channels()`（`is_deleted = false` 且升序 `FOR NO KEY UPDATE`）均在 SQLite 通过 `_is_postgresql()` 短路为 no-op；`SQLAlchemyMemberRepository.save_observation()` 两处 `.with_for_update()` 已统一升级为 `.with_for_update(key_share=True)`。由 `test_repository_lock_primitives_compile_for_postgresql_and_noop_for_sqlite` 与 `test_delivery_channel_locators_and_sqlite_lock_noops` 覆盖通过。 |
| A03 | 通过 | 逐一审计 `src/conflua/application/` 全部 46 处 `scope.write`（45 处显式 `scope.write()` + 1 处 `MemberService.update_member` 动态 `scope`）：45 处业务写路径均严格遵守 `Level 0 工作区 -> Level 1 rooms -> Level 2 升序 channels -> Level 3 子表` 锁序，无逆序加锁、无单事务内二次追加低序频道锁；HTTP 依赖层对多阶段写服务（`MemberService`、`ChannelService.delete/archive`、`RoomService.delete_room/clear_room`）均注入独立短事务 scope，避免跨 `scope.write()` 复用单事务引发锁序反转；`DeliveryService.claim_delivery` / `claim_activation_work` / `recover` / `_write_note` / `observe` / `_observe_queue` 均实现空闲只读探测、无待办零写事务零锁；`ContextService.provide()` 保持纯追加 TSID 审计记录、不抢占频道排他写锁。由 `tests/unit/application/test_channel_locking.py`（8 条）及应用层全量单测覆盖通过。 |
| A04 | 通过 | 配对迁移 `migrations/{sqlite,postgresql}/{sql,versions}/0005_dispatch_leases*` 已新增且列/可空性/主键与 `DispatchLeaseRecord(Base)` 对齐，PG SQL 无硬编码 `public` schema，`migrations.py` 更新 head 为 `sqlite_dispatch_leases_20261228` / `postgresql_dispatch_leases_20261228` 并纳入 `0004` 升级链；`test_schema_alignment.py` 与 `test_schema_audit.py`（16 张表）全绿。`infrastructure/dispatch/lock.py` 已移除 `PostgresDispatchLock`，`PostgresDispatchLease` 全操作走 `with self.engine.begin()` 短事务（`SET LOCAL lock_timeout = '5s'` / `statement_timeout = '10s'`、PG 服务端 `statement_timestamp()` + `make_interval`）、占租限频 `WARNING`、错误日志仅含 `schema`/`scope`/`error`/`sqlstate`（零 DSN/密码泄露）；`dispatch/dependencies.py` 在 PG 上装配 `PostgresDispatchLease` + `lock_verify_interval=10.0`。由 `test_delivery_runner.py`（26 条）覆盖通过。 |
| A05 | 通过 | `orm/dialect.py` 已移除 `_DEFAULT_SERVER_KEEPALIVE_OPTIONS` 及 `-c tcp_keepalives_*` GUC 注入，保留客户端 libpq keepalive（支持 `?keepalives=0` 及逐项覆盖）、`connect_timeout`、`pool_pre_ping=True`、`pool_recycle`、`idle_in_transaction_session_timeout` 与 `search_path`；`config/conflua.yaml` 的 `database:` 块精简为核心 4 项（`url`/`auto_migrate`/`postgresql_schema`/`tsid_node`）；`bootstrap/settings.py` 中 `DatabaseSettings` 保留全部既有可选超时字段与默认值以兼容存量 `.env`；`.env.example` 与 `migrations/README.md` 已同步更新。 |
| A06 | 通过 | 独立运行全部 8 项质量门禁与单元/集成测试命令，全部退出码 0 通过（详见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`EXIT=0`：`Success: no issues found in 540 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`EXIT=0`：`Success: no issues found in 12 source files`） |
| `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py` | 通过（`EXIT=0`：`Success: no issues found in 6 source files`；附带既有的 `pyproject.toml: note: unused section(s): module = ['dynaconf']` 提示） |
| `uv run --locked --no-sync ruff check .` | 通过（`EXIT=0`：`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`EXIT=0`：`1393 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过（`EXIT=0`：`1711 passed in 150.06s (0:02:30)`） |
| `uv run --locked --no-sync pytest tests/integration` | 通过（`EXIT=0`：`12 passed in 0.88s`） |
| `git diff --check` | 通过（`EXIT=0`，无空白/冲突标记问题） |
| 外部真实 PostgreSQL 16+ 实机多进程并发压测与 DDL 实跑 | **未运行**：本机验证环境未配置外部 PostgreSQL 实机服务；PG 侧行为由 SQLAlchemy PG 方言编译断言、模拟驱动执行序列断言、迁移脚本静态与在线/离线 mock 测试以及代码级全序锁审计覆盖。 |

## Risks and conclusion / 风险与结论

- **审查结论**：**通过（无 P0/P1 阻断性缺陷）**。全部验收标准 `A01`–`A06` 与技术设计 `C01`–`C05` 均已落实并通过全仓门禁与测试复验。
- **剩余风险与验证边界**：
  1. **外部 PostgreSQL 实机并发验证边界**：本机未直连真实 PostgreSQL 16+ 实例实测高并发同频道/跨频道行锁竞争、`55P03` 超时返回、`dispatch_leases` 多实例抢租/过期切换及自定义非 `public` schema 下 `0005_dispatch_leases` 实跑；建议在首次部署至测试/预发 PostgreSQL 环境时补充一轮实机冒烟（空库/从 `0004` 升级 + 多频道并发写入 + 调度器租约过期接管）。
  2. **非阻断观察项与已闭环微调**：
     - ~~`bump_activation_attempt()` 状态守卫~~：**已闭环**（主责已将 `src/conflua/infrastructure/persistence/repositories/deliveries.py` 中 `bump_activation_attempt()` 升级为条件 `UPDATE ... RETURNING` 并补充集成回归断言，复验全绿）。
     - **`READ COMMITTED` 下动态会话绑定频道的极窄窗口**：`lock_room_session_channels()` / `lock_active_session_channels()` 在 `MemberGroupService.delete`、`MemberService.delete_member`/`unbind`、`MemberPresenceService.record_observations`、`DesktopExitSessionService._mark_closed_sessions_offline` 等路径中，先查当前绑定关系再按升序一次锁定受影响频道（避免升级为房间/全库大锁，符合 `Plan C04` 权衡）；若并发进程恰好在查询绑定与加锁之间把同一 `session_id` 新绑定到另一活跃频道，后续 `record_session_changes` 向该新频道写 `room_events` 时可能未持有其行锁（无死锁风险，仅在极端并发下存在极低概率的事件游标顺序窗口）。同理，`DeliveryService.recover()` 在 `scope.read()` 后对 `desktop-offline-` 的前缀清理若恰逢旧进程并发写入新频道，可能触及 `targets` 外的新频道（实际仅发生于双进程启停重叠瞬间）。
- **待用户决策事项**：
  - 当前工作区所有改动均保持未提交状态，未执行 `git commit` / `git push`；待主责验收并获用户明确授权后再执行提交或发布。
