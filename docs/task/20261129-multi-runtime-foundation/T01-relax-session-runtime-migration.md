# 子任务 T01：SQLite `sessions.runtime` 约束放宽与平滑迁移
最后修改时间: 2026-11-29 10:16:16

## 审查状态

Accepted（随总计划修订 1 一并接受；方案 Accepted 不表示交付已接受）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-multi-runtime-foundation.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-multi-runtime-foundation.md`；任务 ID：`T01`；方案修订：`1`。

## 目标与验收

- 交付 `0002_relax_session_runtime` Alembic 平滑迁移与同步 ORM/迁移元数据，将 `sessions.runtime` 的硬编码枚举约束放宽为非空文本约束，使后续新增智能体运行时无需再次重建 SQLite 表。
- 验收归属：`A01`
  - 空库执行迁移一步到达 `relax_session_runtime_20261129`；
  - 已有 `baseline_20261128` 数据库（含 `rooms`/`channels`/`sessions`/`members` 外键关联数据）可无损升级，`PRAGMA foreign_key_check` 为空；
  - `sessions.runtime` 拒绝空字符串/纯空白字符串，接受非空 runtime 文本（具体合法值仍由应用层强校验守门）；
  - `SessionRecord` ORM、`migrations.py`（`MIGRATION_HEAD`、`UPGRADEABLE_REVISIONS`）、`migrations/README.md` 与 `test_sqlite_database.py` 全部同步并通过门禁。

## 范围与文件

- **独占可写文件**：
  - `migrations/sqlite/versions/0002_relax_session_runtime.py`（新建）
  - `migrations/sqlite/sql/0002_relax_session_runtime/01_relax_runtime_check.up.sql`（新建）
  - `migrations/README.md`
  - `src/conflua/infrastructure/persistence/migrations.py`
  - `src/conflua/infrastructure/persistence/schema/models.py`
  - `tests/unit/infrastructure/test_sqlite_database.py`
- **非目标与隔离约束**：
  - 不修改 `0001_baseline` 历史基线文件（保留从 `baseline_20261128` 平滑升级路径）；
  - 不修改 `AgentRuntime` 领域枚举（暂不新增 `grok`/`claude`）；
  - 严禁修改 T02/T03 独占文件；禁止执行 `git commit`/`git push`。

## 输入

- 前置任务：无。
- 基线版本：`c47a099`（当前基线迁移头为 `baseline_20261128`）。

## 局部技术设计

1. **迁移版本**：
   - `revision = "relax_session_runtime_20261129"`
   - `down_revision = "baseline_20261128"`
   - `downgrade()` 沿用项目惯例抛出 `NotImplementedError`。
2. **SQL 重建策略**（`01_relax_runtime_check.up.sql`）：
   - 执行 `PRAGMA foreign_keys = OFF;`；
   - 创建 `sessions_new`，列定义、默认值、主键 `PRIMARY KEY(room_id, id)`、外键 `REFERENCES rooms(id)` 及 `presence` CHECK 与 `0001_baseline` 完全一致，仅将 `runtime` 列改为：
     `runtime TEXT NOT NULL DEFAULT 'codex' CHECK(length(trim(runtime)) > 0)`；
   - 显式列名拷贝：`INSERT INTO sessions_new (id, room_id, name, provider, runtime, presence, observed_at, created_at, updated_at) SELECT id, room_id, name, provider, runtime, presence, observed_at, created_at, updated_at FROM sessions;`；
   - `DROP TABLE sessions; ALTER TABLE sessions_new RENAME TO sessions;`；
   - 执行 `PRAGMA foreign_keys = ON;`（注意确认 `execute_sql_file` 与 Alembic 事务下 `PRAGMA foreign_keys` 的实际生效行为——若 SQLite 事务内 `PRAGMA foreign_keys = OFF` 被忽略，必须在 `upgrade()` 中于事务边界或 Alembic `batch_alter_table` / 连接级正确处理并实测含 `members` 外键引用的升级路径！）。
3. **迁移元数据同步**：
   - `src/conflua/infrastructure/persistence/migrations.py`：`MIGRATION_HEAD = "relax_session_runtime_20261129"`，`UPGRADEABLE_REVISIONS = {"baseline_20261128"}`。
   - `src/conflua/infrastructure/persistence/schema/models.py`：`SessionRecord.__table_args__` 的 `CheckConstraint` 改为 `CheckConstraint("length(trim(runtime)) > 0")`。

## 实施安排

1. 检查 `migration_sql.py` 与 `migrations/sqlite/env.py` 对 `PRAGMA foreign_keys` 及事务的处理，确保含 `members` 外键引用的 `sessions` 表重建不会触发外键异常。
2. 编写 `0002_relax_session_runtime.py` 与 `01_relax_runtime_check.up.sql`，更新 `migrations.py`、`schema/models.py`、`migrations/README.md`。
3. 扩充 `tests/unit/infrastructure/test_sqlite_database.py`，覆盖空库迁移、从 `baseline_20261128` 含 `members` 外键数据的平滑升级、`PRAGMA foreign_key_check`、空白 runtime 拒绝与扩展 runtime 文本写入。
4. 运行检查命令并将完整交付证据写入本文 `Delivery and review` 章节后向 `@架构` 汇报。

## 检查与风险

- 检查命令：
  - `uv run --locked alembic heads`
  - `uv run --locked alembic upgrade head --sql`
  - `uv run --locked mypy src tests migrations`
  - `uv run --locked ruff check .`
  - `uv run --locked pytest tests/unit/infrastructure/test_sqlite_database.py`
- 关键风险：SQLite 在已开启事务内部执行 `PRAGMA foreign_keys = OFF` 是空操作（no-op）；务必在 `test_sqlite_database.py` 中构造真实 `rooms` + `channels` + `sessions` + `members(session_id)` 外键记录并升级至 `head` 实测通过！

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-multi-runtime-foundation.md`（修订 1）；频道 `seq: 57` 用户授权；执行者：`开发1`（`0SCCFQ5M400X4`）；分配编号：`T01-20261129-dev1-01`；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `c47a099`（无前置依赖）。
- 可写回报位置：`docs/task/20261129-multi-runtime-foundation/T01-relax-session-runtime-migration.md` 的「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）回报交付摘要。

## 接收与进展

产品修改前填写接收记录；关键进展、阻塞或方案变化时更新记录。

- 开发1已接收 `T01-20261129-dev1-01`，核对总计划修订 1、频道第 57 条授权和第 61 条任务派发消息，以及工作区基线 `c47a099`。无前置依赖。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 10:07:11 | `T01-20261129-dev1-01` / 开发1 | 接收 SQLite 迁移与验证 | 当前工作区 `HEAD` 为 `c47a099` |
| 2026-11-29 10:16:16 | `T01-20261129-dev1-01` / 开发1 | 完成迁移和数据库单测，申请审查 | 本节下方交付记录 |

## 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- `0002_relax_session_runtime` 重建 `sessions`，保留列、默认值、主外键及既有记录。`SessionRecord`、迁移入口与迁移指南同步更新。文件范围与分配一致。
- 连接已在 Alembic 事务内，`PRAGMA foreign_keys = OFF` 在此处无效。实际使用 `defer_foreign_keys`，重建后用 `pragma_foreign_key_check` 和临时表约束拒绝外键异常，再解除延迟模式。整个过程和版本更新使用原迁移事务。
- A01 开发验证通过。空库到达新 head，含双运行时会话、成员绑定、消息与投递的 `baseline_20261128` 临时库升级后逐行一致，`foreign_key_check` 无记录且仍拒绝删除被引用的会话。外键异常用例验证回滚保留旧版本和原表。新约束按 SQLite `trim()` 语义拒绝空串及纯空格，接受非空扩展值。
- 验证版本为基线 `c47a099` 加权威工作区内本任务文件差异。
- `alembic heads`、`alembic upgrade head --sql`、`pytest tests/unit/infrastructure/test_sqlite_database.py`（11 项）、`mypy src tests migrations`、`ruff check .`、改动文件的 Ruff 格式检查和 `git diff --check` 均通过。Python 检查使用 `uv run --locked --no-sync`，因为运行中的 `conflua.exe` 占用了同步所需文件。
- 实际开发库与全仓集成验收由 T04 核验，本次迁移验证使用临时数据库。
