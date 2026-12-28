# Plan / 计划：channel-scoped-db-locks

最后修改时间: 2026-12-28 09:14:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261228-channel-scoped-db-locks.md](../intent/20261228-channel-scoped-db-locks.md)（`Accepted`，验收 `A01`–`A06`）。
- 工作区与基线：主工作区仓库根目录（`D:/SourceCodes/mywork/conflua`），分支 `develop`，起始基线 `dbcd7e66`（工作区干净）。

## Technical decisions / 技术设计与决策

### C01：严格全序锁层次（防死锁不变量）

全仓所有数据库写事务在 PostgreSQL 上严格遵守如下全序层级，绝不逆序加锁：

1. **Level 0（工作区路径注册锁，仅路径新建/变更时）**：`repos.rooms.lock_workspace(normalize_workspace_identity(path))`
   - PostgreSQL：`SELECT pg_advisory_xact_lock(hashtextextended('conflua:workspace:' || current_schema() || ':' || :workspace_identity, 0))`（仅锁定当前 schema 下的单一规范化路径，不同路径零竞争）。
   - SQLite：no-op。
2. **Level 1（房间行锁，仅房间/频道目录级变更或成员跨频道迁移时）**：`repos.rooms.lock(room_id)`
   - PostgreSQL：`SELECT rooms.id FROM rooms WHERE rooms.id = :room_id FOR NO KEY UPDATE`（SQLAlchemy `.with_for_update(key_share=True)`）。
   - SQLite：no-op。
3. **Level 2（频道行锁，所有频道内或跨频道写操作）**：
   - `repos.channels.lock(room_id, channel_id)`：单频道 `FOR NO KEY UPDATE`。
   - `repos.channels.lock_many(targets)`：去重并按 `(room_id, channel_id)` 升序排列后，单条 `SELECT channels.room_id, channels.id FROM channels WHERE (channels.room_id, channels.id) IN (...) ORDER BY channels.room_id, channels.id FOR NO KEY UPDATE`。
   - `repos.channels.lock_room_channels(room_id)`：单条 `SELECT channels.id FROM channels WHERE channels.room_id = :room_id AND channels.is_deleted = false ORDER BY channels.room_id, channels.id FOR NO KEY UPDATE`。
   - SQLite：均为 no-op（依赖写事务 `BEGIN IMMEDIATE`）。
4. **Level 3（子表行变更）**：`sessions` / `members` / `member_groups` / `messages` / `tasks` / `deliveries` / `room_events` 读写与更新；`SQLAlchemyMemberRepository.save_observation()` 同步将 `.with_for_update()` 改为 `.with_for_update(key_share=True)`，避免阻塞 `deliveries` 插入时的外键 `FOR KEY SHARE`。

- **外键无死锁证明**：所有父表行锁采用 `FOR NO KEY UPDATE`，与子表插入产生的父表 `FOR KEY SHARE` 兼容；同一事务内绝不先锁频道再锁房间，也绝不先锁高序号频道再追加锁低序号频道。

### C02：去除 PG 运行期全库写锁与方言连接精简

- `src/conflua/infrastructure/persistence/orm/transaction.py`：
  - `configure_transaction(session, dialect, *, write, postgresql_lock_timeout_seconds=30, postgresql_statement_timeout_seconds=60)`：
    - 移除 `postgresql_schema` 参数及对 `acquire_postgresql_write_lock()` 的调用。
    - PostgreSQL 读事务：`REPEATABLE READ` + `postgresql_readonly=True` + `SET LOCAL statement_timeout`。
    - PostgreSQL 写事务：`READ COMMITTED` + `postgresql_readonly=False` + `SET LOCAL statement_timeout` + `SET LOCAL lock_timeout`（确保频道/房间行锁等待超时仍抛出 `55P03` → HTTP `503 database_busy`）。
  - 删除 `postgresql_dispatch_lock_key()`。
  - 保留 `POSTGRESQL_WRITE_LOCK`、`POSTGRESQL_WRITE_LOCK_SQL`、`postgresql_write_lock_key()`、`acquire_postgresql_write_lock()` 仅用于 `migrations/postgresql/env.py` DDL 迁移互斥，并更新注释说明。
- `src/conflua/infrastructure/persistence/orm/database.py`：`_open_session()` 同步调整 `configure_transaction()` 调用参数（不再传入 `postgresql_schema`）；保留 `self.postgresql_schema` 供 `DeliveryRunner` 租约日志与迁移/校验使用。
- `src/conflua/infrastructure/persistence/orm/dialect.py`：
  - 移除 `_DEFAULT_SERVER_KEEPALIVE_OPTIONS` 及向 `options` 注入 `-c tcp_keepalives_idle/interval/count` 的逻辑；`_PG_OPTION_PATTERNS` 收敛回仅检测 `idle_in_transaction_session_timeout`。
  - 保留轻量客户端 libpq keepalive 默认值（`keepalives=1`、`keepalives_idle=30`、`keepalives_interval=10`、`keepalives_count=3`、`tcp_user_timeout=30000`，`keepalives=0` 时跳过 `keepalives_*`）、`connect_timeout`、`pool_pre_ping=True`、`pool_recycle`、`idle_in_transaction_session_timeout` 与 `search_path`。
- `config/conflua.yaml` & `.env.example` & `migrations/README.md`：
  - `config/conflua.yaml` 的 `database:` 块精简为 `url`、`auto_migrate`、`postgresql_schema`、`tsid_node` 4 项（`DatabaseSettings` 保留既有字段和默认值，100% 兼容存量配置）。
  - `.env.example` 与 `migrations/README.md` 同步更新为频道级行锁、`0005_dispatch_leases` 短事务租约及标准 URL 覆盖说明。

### C03：配对迁移 `0005_dispatch_leases` 与短事务 `PostgresDispatchLease`

- **配对 SQL-first 迁移**：
  - `migrations/sqlite/sql/0005_dispatch_leases/01_dispatch_leases.up.sql` & `migrations/sqlite/versions/0005_dispatch_leases.py`：revision `sqlite_dispatch_leases_20261228`，`down_revision = "sqlite_channel_base_branch_20261215"`。
  - `migrations/postgresql/sql/0005_dispatch_leases/01_dispatch_leases.up.sql` & `migrations/postgresql/versions/0005_dispatch_leases.py`：revision `postgresql_dispatch_leases_20261228`，`down_revision = "postgresql_channel_base_branch_20261215"`（严禁硬编码 `public` schema）。
  - 表结构：`dispatch_leases(scope TEXT PRIMARY KEY, owner_id TEXT NOT NULL, acquired_at, renewed_at, expires_at, created_at, updated_at)`。
  - `src/conflua/infrastructure/persistence/migrations.py`：更新 `MIGRATION_HEAD`、`POSTGRESQL_MIGRATION_HEAD`，将 `sqlite_channel_base_branch_20261215` / `postgresql_channel_base_branch_20261215` 加入各自 `_UPGRADE_REVISIONS`。
  - `src/conflua/infrastructure/persistence/schema/models.py`：新增 `DispatchLeaseRecord(Base)` 与迁移表列完全对齐。
- **`PostgresDispatchLease`（替换 `PostgresDispatchLock`）**：
  - 位于 `src/conflua/infrastructure/dispatch/lock.py`，实现既有 `DispatchLock` 协议（`acquire() -> bool`、`verify() -> bool`、`release() -> None`）。
  - 构造参数：`(engine: Engine, schema: str = POSTGRESQL_SCHEMA, *, scope: str = "dispatch", owner_id: str | None = None, lease_ttl_seconds: float = 30.0, logger: logging.Logger | None = None, busy_log_interval: float = 30.0)`；校验 `schema`、非空 `scope` 及 `lease_ttl_seconds > 0`；默认 `owner_id = f"pid-{os.getpid()}-{uuid4().hex[:12]}"`。
  - 所有操作均使用 `with self.engine.begin() as connection:` 短事务（开头设置 `SET LOCAL lock_timeout = '5s'` 与 `SET LOCAL statement_timeout = '10s'`），执行完毕立即提交并归还连接到池，**绝不持有长连接**：
    - `acquire()`：执行原子 UPSERT `INSERT INTO dispatch_leases (scope, owner_id, acquired_at, renewed_at, expires_at) VALUES (:scope, :owner_id, statement_timestamp(), statement_timestamp(), statement_timestamp() + make_interval(secs => :ttl_seconds)) ON CONFLICT (scope) DO UPDATE SET owner_id = EXCLUDED.owner_id, acquired_at = EXCLUDED.acquired_at, renewed_at = EXCLUDED.renewed_at, expires_at = EXCLUDED.expires_at, updated_at = statement_timestamp() WHERE dispatch_leases.owner_id = EXCLUDED.owner_id OR dispatch_leases.expires_at <= statement_timestamp() RETURNING owner_id`。返回非空时置 `self._held = True` 并重置限频计时；返回 `None`（被其他活跃实例占租）时按 `busy_log_interval` 限频记录脱敏 `WARNING`；捕获 `(SQLAlchemyError, OSError)` 时记录脱敏 `WARNING`（仅 `schema`、`scope`、`error`、`sqlstate`）返回 `False`。
    - `verify()`：若 `not self._held` 直接返回 `False`；否则执行原子续租 `UPDATE dispatch_leases SET renewed_at = statement_timestamp(), expires_at = statement_timestamp() + make_interval(secs => :ttl_seconds), updated_at = statement_timestamp() WHERE scope = :scope AND owner_id = :owner_id AND expires_at > statement_timestamp() RETURNING owner_id`。返回非空则 `True`，否则置 `self._held = False`、记录脱敏 `WARNING` 并返回 `False`。
    - `release()`：先置 `self._held = False`、清空 `_last_busy_log_at`；仅原 `held=True` 时执行 `DELETE FROM dispatch_leases WHERE scope = :scope AND owner_id = :owner_id`，异常仅记脱敏 `WARNING` 不抛出（幂等安全）。
  - `src/conflua/infrastructure/dispatch/dependencies.py`：PostgreSQL 分支创建 `PostgresDispatchLease(database.engine, database.postgresql_schema, logger=logger)` 并向 `DeliveryRunner` 传入 `lock_verify_interval=10.0`；SQLite 分支保持 `SubmitterLock(dispatch_target)` 与默认 `lock_verify_interval=30.0`。

### C04：应用层全写路径加锁改造与投递空闲只读轮询

- **端口扩展**（`T01` 在端口与 SQLAlchemy 仓储双侧落地，`T03` 在应用服务层调用）：
  - `RoomRepository`: `lock(room_id: str) -> None`、`lock_workspace(workspace_identity: str) -> None`
  - `ChannelRepository`: `lock(room_id: str, channel_id: str) -> None`、`lock_many(targets: Sequence[tuple[str, str]]) -> None`、`lock_room_channels(room_id: str) -> None`
  - `DeliveryRepository`: `has_submitting_for_session(session_id: str) -> bool`、`channels_by_client_messages(session_id: str, client_message_ids: Sequence[str]) -> list[tuple[str, str]]`、`recovery_channels(publication_prefix: str) -> list[tuple[str, str]]`
- **公共持久编排助手**（`src/conflua/application/persistence.py`）：
  - `resolve_channel(..., lock: bool = False)`、`resolve_active_channel(..., lock: bool = False)`、`load_room_state(..., lock: bool = False)`：`lock=True` 时在读取可变 `channel`/`members`/`sessions` 前先解析 `target_id` 并调用 `repos.channels.lock(room_id, target_id)`。
  - 新增 `lock_room_session_channels(repos, room_id, session_ids, *, include_channel_ids=()) -> None`（按升序锁定目标频道及同房间内绑定了 `session_ids` 的全部活跃频道）与 `lock_active_session_channels(repos, session_ids, *, include_targets=()) -> None`（跨房间按升序锁定所有受影响活跃频道），保证 `save_room_state` / `record_session_changes` / `save_observation_and_emit` 永不写入未锁频道且永不逆序加锁。
- **逐服务写路径映射（覆盖全部写事务）**：
  1. `MessageService`（`post_in_scope`/`delete_message`/`_clear_scoped_queue`）：单频道 `resolve_active_channel(..., lock=True)`。
  2. `TaskService`（`create`/`update`/`delete`/`clear`）：单频道 `_tasks(..., active_only=True, lock=True)`。
  3. `MemberGroupService`（`create`/`update` 单频道 `lock=True`；`delete` 若待删分组含绑定会话成员则先按升序锁目标频道 + 受影响会话关联频道后再 `load_room_state` 与写库）。
  4. `RoomService`：
     - `create_room`：`lock_workspace(normalize_workspace_identity(workspace_path))` 后查重并插入新房间/默认频道。
     - `update_room`：若变更 `workspace_path` 先 `lock_workspace(...)`，再 `rooms.lock(room_id)`，再 `channels.lock(room_id, target_channel_id)` 后读改。
     - `delete_room`：`rooms.lock(room_id)` → `channels.lock_room_channels(room_id)` → 校验 `has_submitting` 并软删。
     - `clear_room`：根据预检出的 `unavailable` 成员对应 `session_id` 集合，先 `lock_room_session_channels(repos, room_id, affected_sessions, include_channel_ids=[target_channel_id])` 再 `load_room_state` 并清空。
  5. `ChannelService`：
     - `create`：worktree 场景先 `lock_workspace(normalize_workspace_identity(channel.working_path))`，再 `rooms.lock(room_id)` → `channels.lock_room_channels(room_id)` → 复核路径与频道名可用性后插入并写目录事件。
     - `update`/`delete`/`unarchive`/`archive`：`rooms.lock(room_id)` → `channels.lock_room_channels(room_id)` 后读改并写目录事件。
  6. `MemberService` / `MemberSessionService` / `MemberPresenceService`：
     - `update_member`（迁移走 `rooms.lock(room_id)` → `channels.lock_room_channels(room_id)`；非迁移改名/改分组走单频道 `lock=True`）；
     - `_create_member`（有 `info` 时按 `info.id` 调 `lock_room_session_channels`，无 `info` 仅锁单频道）、`_bind`（按 `info.id` 调 `lock_room_session_channels`）、`unbind`/`delete_member`（先读取当前成员绑定 `session_id` 再 `lock_room_session_channels` + `load_room_state`）；
     - `_record_closed_sessions_offline`、`rename_session`、`resume`、`close_member_session`、`_sync_session_model`、`record_observations`、`refresh_session_presence`：均在写库前通过 `lock_room_session_channels` / `lock_active_session_channels` 升序锁定全部受影响 `(room_id, channel_id)` 频道后再修改 `members`/`sessions` 与追加事件。
  7. `DesktopExitSessionService._mark_closed_sessions_offline` & `DesktopExitNotificationService.discard_pending`：按升序锁定全部受影响 `(room_id, channel_id)` 后再写库与追加事件。
  8. `DeliveryService`：
     - `claim_delivery` / `claim_activation_work`：先在 `scope.read()` 扫描候选，无候选直接返回 `None`（**零写事务零锁**）；找到候选后对单个候选开短 `scope.write()`，`channels.lock(room_id, channel_id)` 后复核 `can_dispatch_delivery` 与 `not repos.deliveries.has_submitting_for_session(target_session_id)` 再执行 `claim_pending` / `bump_activation_attempt` 与追加事件（若失效则跳过尝试下一候选，有界重试防死循环）。
     - `complete`：写事务开头 `channels.lock(work.room_id, work.channel_id)`。
     - `_claim_activation_if_dispatchable`：已知 `(room_id, channel_id)` 直接锁；未知时先 `scope.read()` 定位目标 `(cand_room_id, cand_channel_id)`，再开 `scope.write()` 锁该频道复核并 `claim_activation`。
     - `_write_note`、`observe`、`_observe_queue`、`recover`：先只读通过 `channels_by_client_messages` / `recovery_channels` 定位受影响 `(room_id, channel_id)`；为空则直接跳过写事务，非空则开 `scope.write()` 调 `channels.lock_many(targets)` 后执行更新与追加事件。
  9. `ContextService.provide`：纯追加 TSID 审计记录，不追加 `room_events`、不改 `seq`/频道状态，不抢占频道写锁。

### C05：回退策略

- `0005_dispatch_leases` 为纯增量建表迁移（零破坏性 DDL、零存量数据修改），业务语义与 API 契约完全兼容；如发现线上异常可直接回滚代码分支（存量库中多余的空 `dispatch_leases` 表不影响旧版运行，按迁移规范回退库需恢复迁移前备份）。

## Implementation steps / 实施步骤

1. **T01（持久化频道锁原语、双端迁移与配置精简）**：新增 `0005_dispatch_leases` 双端迁移与 `DispatchLeaseRecord`，改造 `transaction.py` / `database.py` / `dialect.py` / `repository.py`、仓储实现与端口定义，精简 `config/conflua.yaml` / `.env.example` / `migrations/README.md`，更新持久层与集成测试。
2. **T02（短事务 `PostgresDispatchLease` 与调度器接线）**：并行实施，替换 `dispatch/lock.py` 中的 `PostgresDispatchLock` 为 `PostgresDispatchLease`，更新 `dispatch/dependencies.py` 与 `tests/unit/infrastructure/dispatch/test_delivery_runner.py`。
3. **T03（应用层全写路径频道级加锁与投递空闲只读轮询）**：待 `T01` 完成后，改造 `application/persistence.py` 与 9 个应用写服务模块，更新 `tests/unit/application/` 夹具与测试并新增锁序/空闲只读单测。
4. **T04（独立 diff 审查、防死锁审计与全仓验收）**：待 `T01`、`T02`、`T03` 全部完成，由 `审查`（`agy + gemini-4-neon`）逐条核对 `A01`–`A06`、审计全部写路径锁序与脱敏、独立运行全仓门禁与集成测试并产出 `docs/verification/20261228-channel-scoped-db-locks.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `dbcd7e66`）；用户于频道 `0SNR6PM7009XH` `seq: 52, 53` 授权记录拆分并拉起 `agy + gemini-helium` 实施、`agy + gemini-4-neon` 验收。频道父任务 `T1`（`0SNV1JEJM0A79`，主责 `产品`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`开发-持久化`） | [T01-persistence-locks-and-migrations.md](../task/20261228-channel-scoped-db-locks/T01-persistence-locks-and-migrations.md) | 无 | 取消 PG 运行期全局写锁、双端 `0005_dispatch_leases` 迁移、统一房间/频道锁与投递定位端口实现、dialect 服务端 keepalive 精简、配置/迁移文档与持久层单测/集成测试；`A01`、`A02`、`A04`、`A05`、`A06` |
| T02 | `T3`（`开发-调度`） | [T02-dispatch-lease-and-runner.md](../task/20261228-channel-scoped-db-locks/T02-dispatch-lease-and-runner.md) | 无 | 以短事务 `PostgresDispatchLease` 替换 `PostgresDispatchLock`、`create_delivery_runner` PG 10s 续租接线与完整调度器单测；`A04`、`A06` |
| T03 | `T4`（`开发-持久化`） | [T03-application-channel-locking.md](../task/20261228-channel-scoped-db-locks/T03-application-channel-locking.md) | `T2` | `application/persistence.py` 与全部应用写服务按全序锁序完成频道/房间加锁、`DeliveryService` 空闲只读轮询与并发/锁序单测；`A03`、`A06` |
| T04 | `T5`（`审查`） | [T04-verification-and-review.md](../task/20261228-channel-scoped-db-locks/T04-verification-and-review.md) | `T2`、`T3`、`T4` | 独立 diff 审查、43 处写路径全序防死锁审计、全仓门禁复验与验证报告；`A01`–`A06` |

- 集成顺序与责任：`T01`（`T2`）与 `T02`（`T3`）可写文件完全零重叠，并行开工；`T01` 完成后立即推进 `T03`（`T4`）；`T01`/`T02`/`T03` 全部经主责查看真实 diff 并验收后，派发 `T04`（`T5`）独立审查与全仓复验；未经用户明确授权不执行 `git commit` / `git push`。

## Checks and review / 检查与审查记录

- 检查入口：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync mypy migrations`
  - `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
  - `uv run --locked --no-sync pytest tests/integration`
  - `git diff --check`
- 审查状态：`Accepted`（用户已于 `seq: 52, 53` 授权记录拆分并拉起实施与验收团队）。
