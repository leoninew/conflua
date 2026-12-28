# Intent / 意图：channel-scoped-db-locks

最后修改时间: 2026-12-28 09:14:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **问题背景**：
  1. Conflua 在早期引入 PostgreSQL 时为低成本复刻 SQLite 的单写语义，在 `configure_transaction()` 中对所有 PG 写事务加了全 Schema 事务级咨询锁 `pg_advisory_xact_lock`，导致任意频道发消息、更新任务或状态观测都会阻塞同一 Schema 下其他频道的并发写入；同时随着所有核心实体主键均已采用无锁有序 TSID，系统真正需要串行的不变量（频道内 `messages.seq` / `tasks.seq` 发号、`room_events.event_id` 游标无空洞、`publication_id` 幂等、重名与 DAG 校验）实际上严格收口在**频道级**（及极少数项目/工作区级操作）。
  2. 后台投递调度器 `DeliveryRunner` 在 PostgreSQL 上通过 `PostgresDispatchLock` 占用一条独立长连接 `AUTOCOMMIT` 会话级咨询锁 `pg_try_advisory_lock`。在桌面笔记本休眠或 Wi-Fi/EasyTier 断网丢 TCP FIN 场景下，服务端僵尸连接会长期霸占该咨询锁，迫使引擎层注入双向 TCP Keepalive 与服务端 GUC `tcp_keepalives_*` 等复杂调优参数；此外空闲轮询 `claim_delivery()` / `claim_activation_work()` 每次都直接打开写事务，在 SQLite 和 PG 上产生无意义写锁争用。
  3. 默认配置模板 `config/conflua.yaml` 暴露了过多底层数据库连接超时旋钮，偏离常规客户端“一个 URL + 极简业务配置 + 合理内置默认值”的简洁心智。
- **目标**：
  1. **统一频道级锁契约并取消 PG 运行期全库单写锁**：去掉 `configure_transaction()` 中的全 Schema `pg_advisory_xact_lock`（仅保留给 Alembic DDL 迁移互斥），在持久层提供 SQLite/PG 统一的房间/频道锁原语（PG 使用 `SELECT ... FOR NO KEY UPDATE` 行锁实现多频道真正并发、零外键冲突死锁；SQLite 复用同一应用层契约并由短事务 `BEGIN IMMEDIATE` 兜底），全仓所有写路径严格遵循统一锁序。
  2. **以短事务租约表替换长连接会话咨询锁**：通过配对 SQL-first 迁移 `0005_dispatch_leases` 引入 `dispatch_leases` 表，以无长连接、基于 PG 服务端时钟的短事务 `PostgresDispatchLease` 替代 `PostgresDispatchLock`，彻底消除僵尸会话咨询锁与服务端 `tcp_keepalives_*` GUC 强耦合；同时将 `DeliveryService` 空闲轮询改为先只读探测、有待办才按频道加锁写入。
  3. **收口默认数据库配置表面且保持向后兼容**：精简 `config/conflua.yaml` 与 `.env.example` 中的默认 `database:` 配置暴露面（聚焦 `url`、`auto_migrate`、`postgresql_schema`、`tsid_node`），同时保留 `DatabaseSettings` 既有字段默认值与校验以兼容存量 `.env` 和部署配置。
- **约束**：
  - 严禁引入死锁风险：全仓跨实体写事务必须遵守严格全序加锁顺序（`Level 0 工作区路径` → `Level 1 rooms 行` → `Level 2 按 (room_id, channel_id) 升序 channels 行` → `Level 3 子表行`）。
  - 保持 SQLite 与 PostgreSQL Schema 对齐（配对迁移与 ORM `Base.metadata` 一致），历史迁移只前进不篡改；现有 HTTP/CLI/MCP 接口契约、错误码（含 `55P03` → HTTP `503 database_busy`）与脱敏日志规范保持无回归。
  - 零敏感信息泄露：所有新增租约与锁日志仅记录 `schema`、`scope`、`error` 类型与 `sqlstate`，严禁输出 DSN、密码或查询凭据。

## Scope / 范围

- **纳入范围**：
  - **迁移与 Schema**：新增配对 SQL-first 迁移 `migrations/sqlite/{sql,versions}/0005_dispatch_leases*` 与 `migrations/postgresql/{sql,versions}/0005_dispatch_leases*`、更新 `migrations.py` head/升级链、`schema/models.py` 增加 `DispatchLeaseRecord`。
  - **ORM 与仓储层**：改造 `orm/transaction.py`、`orm/database.py`、`orm/dialect.py`、`orm/repository.py` 及 `repositories/{rooms,channels,deliveries,members}.py`；补充 `application/{rooms,channels,delivery}/ports.py` 锁与定位端口。
  - **后台调度租约层**：改造 `infrastructure/dispatch/lock.py`（以 `PostgresDispatchLease` 替换 `PostgresDispatchLock`）与 `infrastructure/dispatch/dependencies.py`。
  - **应用层全写路径**：改造 `application/persistence.py` 及 `messages`、`tasks`、`rooms`、`channels`、`members`（含 `sessions`/`presence`/`groups`）、`delivery`、`desktop` 服务的所有写事务路径。
  - **配置模板、文档与测试**：更新 `config/conflua.yaml`、`.env.example`、`migrations/README.md`，更新并补充单元与内存 SQLite 集成测试。
- **明确不纳入范围**：
  - 不改动前端 Web UI、桌面端 Rust 壳（`desktop/`）、Android 移动端（`mobile/`）与远程隧道（`remote_access/`）。
  - 不变更 `room_events.event_id` 既有整型列类型或对外 API/MCP/CLI 协议字段（通过同频道行锁保证事件游标无空洞）。
  - 不移除 `DatabaseSettings` 中既有的可选超时字段（避免破坏存量 `.env` 的 `extra="forbid"` 启动校验），仅精简默认暴露模板与文档引导。

## Acceptance criteria / 验收标准

- **A01（取消 PG 运行期全局写锁且保留迁移互斥与超时语义）**：`configure_transaction()` 在 PostgreSQL 写事务中仅设置 `READ COMMITTED`、`SET LOCAL statement_timeout` 与 `SET LOCAL lock_timeout`，不再执行全库 `pg_advisory_xact_lock`；`migrations/postgresql/env.py` 在线/离线 DDL 迁移仍保留 `acquire_postgresql_write_lock`（按 `schema` 隔离）；行锁等待超时仍触发 `55P03` 并由 HTTP 异常处理器映射为 `503 database_busy`；已移除不再使用的 `postgresql_dispatch_lock_key`。
- **A02（双端统一频道/房间级锁原语与零外键死锁模式）**：`RoomRepository` 提供 `lock(room_id)`（PG `FOR NO KEY UPDATE`）与 `lock_workspace(workspace_identity)`（PG 仅针对单个归一化路径与 `current_schema()` 的事务级咨询锁）；`ChannelRepository` 提供 `lock(room_id, channel_id)`、`lock_many(targets)`（去重并按 `(room_id, channel_id)` 升序 `ORDER BY room_id, id FOR NO KEY UPDATE`）与 `lock_room_channels(room_id)`（按 `(room_id, id)` 升序 `FOR NO KEY UPDATE`）；SQLite 上上述原语均为轻量 no-op（由 `BEGIN IMMEDIATE` 短事务兜底）；`SQLAlchemyMemberRepository.save_observation()` 同步升级为 `FOR NO KEY UPDATE`（`with_for_update(key_share=True)`）。
- **A03（全仓写路径按统一锁序完成频道级加锁与投递空闲只读）**：
  - 所有频道内写操作（消息发布/删除/清队列、任务增删改清、分组增删改、成员增删改/绑定/解绑/迁移、状态观测与会话生命周期更新、投递状态流转与桌面退出清理）均在读取可变状态与写表/追加 `room_events` 之前，严格遵守 `Level 0 工作区 -> Level 1 rooms -> Level 2 升序 channels -> Level 3 子表` 锁序加锁；
  - 跨频道事件写入（目录事件、`record_session_changes`、成员迁移、会话重命名/恢复/关闭/状态刷新、投递恢复与批量回执确认）均按升序锁定所有受影响频道后再落库；
  - `DeliveryService.claim_delivery()`、`claim_activation_work()`、`recover()`、`_write_note()`、`observe()`、`_observe_queue()` 先只读探测目标，无待处理数据时不开启写事务、不加任何写锁，有目标时再在短写事务内锁对应频道并复核状态后执行原子更新；
  - `ContextService.provide()` 作为纯追加 TSID 审计记录不抢占频道排他写锁。
- **A04（短事务 `PostgresDispatchLease` 替代长连接会话咨询锁与配对迁移 `0005`）**：
  - 新增配对 SQL-first 迁移 `0005_dispatch_leases`（SQLite `sqlite_dispatch_leases_20261228` 与 PG `postgresql_dispatch_leases_20261228`），`migrations.py` 更新 head 与可升级历史 revision，`schema/models.py` 新增 `DispatchLeaseRecord(Base)` 且通过 `tests/integration/test_schema_alignment.py` 表列一致性校验；
  - `infrastructure/dispatch/lock.py` 移除长连接 `PostgresDispatchLock`，以短事务 `PostgresDispatchLease` 实现 `DispatchLock`（基于 PG 服务端 `statement_timestamp()` 与 `make_interval(secs => :ttl_seconds)` 的原子 `INSERT ... ON CONFLICT DO UPDATE` 获租、条件 `UPDATE` 续租、`DELETE` 幂等退租，每步设置 `SET LOCAL lock_timeout`/`statement_timeout` 并在短事务结束立即归还连接池）；占租冲突按 `busy_log_interval` 限频记录脱敏 `WARNING`，异常日志严禁泄露 DSN/密码；
  - `create_delivery_runner()` 在 PG 上装配 `PostgresDispatchLease` 并配置续租探活周期 `lock_verify_interval=10.0`（相对默认 `30.0s` 租约 TTL 留 3 倍容错余量），SQLite 保持 `SubmitterLock` 无回归。
- **A05（连接参数精简与配置向后兼容）**：`dialect.py` 移除不再必需的服务端 `-c tcp_keepalives_*` GUC 注入，仅保留轻量客户端 libpq keepalive（支持 `?keepalives=0` 及单项覆盖）、`connect_timeout`、`pool_pre_ping=True`、`pool_recycle`、`idle_in_transaction_session_timeout` 与 `search_path`；`config/conflua.yaml` 默认 `database:` 块精简为核心 4 项（`url`、`auto_migrate`、`postgresql_schema`、`tsid_node`），`DatabaseSettings` 保持既有可选超时字段与默认值向后兼容；`.env.example` 与 `migrations/README.md` 同步更新。
- **A06（质量门禁与全量测试通过）**：补充覆盖 PG `FOR NO KEY UPDATE` 编译与锁序、无全局写锁事务配置、工作区锁、短事务 `PostgresDispatchLease` 全生命周期与脱敏、应用层全写路径加锁顺序与空闲只读轮询的单元测试及内存 SQLite 集成测试；`mypy src tests`、`mypy migrations`、`mypy` 维护脚本、`ruff check .`、`ruff format --check .`、`pytest tests/unit scripts/test_agent.py`、`pytest tests/integration` 与 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 本次重构横跨**持久化锁原语/双端迁移/方言配置**、**后台短事务派发租约**与**应用层全写路径加锁改造**三个模块，最后需独立 diff 审查与防死锁审计。
- 拆分为 4 个子任务：
  - `T01`（持久化层、迁移、锁原语与配置精简）与 `T02`（短事务 `PostgresDispatchLease` 与调度器接线）文件边界完全零重叠，**并行推进**；
  - `T03`（应用层全写路径频道级加锁与投递空闲只读轮询）依赖 `T01` 提供的仓储锁与查询端口；
  - `T04`（独立 diff 审查、全路径锁序防死锁审计与全仓验收）依赖 `T01`、`T02`、`T03` 全部完成。

## Questions and decisions / 未决问题与决定

- **D01（行锁模式选择 `FOR NO KEY UPDATE`）**：PostgreSQL 子表写入（`messages`/`tasks`/`members`/`deliveries`/`room_events`）会对父表 `rooms`/`channels` 持有隐式外键锁 `FOR KEY SHARE`。使用 `SELECT ... FOR NO KEY UPDATE`（SQLAlchemy `with_for_update(key_share=True)`）既能 100% 互斥同频道/同房间写事务，又与外键 `FOR KEY SHARE` 兼容，彻底消除房间级操作与子表写入间的外键死锁。
- **D02（派发互斥方案选择 `dispatch_leases` 短事务租约表）**：因 `DeliveryService.recover()` 会中断 Schema 内全部 `submitting` 投递，跨主机误配同 Schema 时仍需 Schema 级单调度器互斥。相较长连接 `pg_try_advisory_lock`，短事务租约表零长连接依赖、无僵尸锁、断网休眠后 `<= 30s` 自动过期自愈且正常停机 `0s` 即时退租；按项目 Schema 对齐规范生成 SQLite + PostgreSQL 配对迁移 `0005_dispatch_leases`。
- **D03（配置表面向后兼容策略）**：精简 `config/conflua.yaml` 与 `.env.example` 的默认暴露项，但保留 `DatabaseSettings` 既有字段及默认值，确保已有 `.env` 或托管环境升级时不触发 Pydantic `extra="forbid"` 报错。
- **D04（移除服务端 `tcp_keepalives_*` GUC 注入）**：消除 `PostgresDispatchLock` 后不再存在持锁的 `idle` `AUTOCOMMIT` 长连接；移除 `dialect.py` 中对服务端 `tcp_keepalives_*` 的注入可简化连接选项解析并提升对 PgBouncer/托管 PG 的兼容性，客户端侧轻量 libpq keepalive 仍默认保留以防网络静默中断时同步查询长期卡死。

## Risks and review / 风险与审查记录

- **风险与注意事项**：
  1. 若遗漏任意写入 `room_events` 或依赖先查后写不变量的写路径未先加频道锁，高并发同频道写入可能出现事件游标空洞或唯一约束冲突；`T03` 实施与 `T04` 独立审查须逐一核对全仓 43 处 `scope.write()`（含 `update_member` 动态 scope）。
  2. 多频道加锁若未按 `(room_id, channel_id)` 严格升序或违反 `workspace -> room -> channels -> child` 顺序，在 PG 并发下会触发死锁；`lock_many` 与 `lock_room_channels` 必须在仓储层强制排序，且单事务内禁止乱序追加更低序号频道锁。
  3. 本机无真实 PostgreSQL 实机压测环境时，需通过 SQLAlchemy PG 方言编译断言、模拟驱动执行序列断言、内存 SQLite 集成测试与代码级锁序审计共同覆盖，并在验证报告如实说明未实测外部 PG 实机并发的边界。
- **授权来源**：频道 `0SNR6PM7009XH`（`1228`），用户于 `seq: 48, 50` 确认频道级锁与有序 ID 方向、于 `seq: 52` 要求 `/conflua:flow 记录和拆分任务`、于 `seq: 53` 授权 `/conflua:lead 拉起 agy+helium成员实现，agy+neon 成员验收`，文档置为 `Accepted` 进入 Implementation。
