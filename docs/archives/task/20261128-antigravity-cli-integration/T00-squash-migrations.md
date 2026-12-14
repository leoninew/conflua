# 子任务 T00：SQLite 迁移合并压缩为单一基线
最后修改时间: 2026-11-28 14:16:00

## 审查状态

Accepted（随总计划修订 2 一并接受；当前已获授权实施）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T00`；方案修订：`2`。

## 目标与验收

- 将 `migrations/sqlite/` 下全部历史迁移（`0001`–`0007`）合并压缩为单一 `0001_baseline`（revision `baseline_20261128`），直接完整表达当前 13 张正式表及多运行时所需列/约束（`sessions.runtime`、`deliveries.submission_method` 支持 `prompt`），不保留历史版本在线升级路径（既有数据离线处理，不体现在代码中）。
- 验收归属：`A01`。
- 完成条件：`alembic heads` 仅返回单一 head `baseline_20261128`；空库执行 `run_migrations` 后 `PRAGMA integrity_check` 与 `PRAGMA foreign_key_check` 干净，且与 ORM `Base.metadata` 表、列、约束、索引完全一致；全量 `mypy` / `ruff` / `pytest` 通过。

## 范围与文件

- 修改范围：
  - 重写：`migrations/sqlite/versions/0001_baseline.py`、`migrations/sqlite/sql/0001_baseline/01_schema.up.sql`
  - 删除：`migrations/sqlite/versions/0002_*` 至 `0007_*`、`migrations/sqlite/sql/0002_*` 至 `0007_*`、`scripts/migrate-schema-governance.py`
  - 更新：`src/conflua/infrastructure/persistence/migrations.py`（`MIGRATION_HEAD = "baseline_20261128"`、`UPGRADEABLE_REVISIONS: set[str] = set()`）、`src/conflua/infrastructure/persistence/schema/models.py`（`SessionRecord.runtime`、`DeliveryRecord.submission_method` 约束）、`src/conflua/infrastructure/persistence/schema/mappers.py`、`src/conflua/domain/rooms/models/rooms.py`（`AgentRuntime`、`Session.runtime`）、`src/conflua/domain/rooms/models/delivery.py`（`SubmissionMethod` 含 `"prompt"`）
  - 文档与测试：`migrations/README.md`、`tests/unit/infrastructure/test_sqlite_database.py`（清理已退役的 `0006 → 0007` 升级测试，改为核验单一基线初始化、表结构与约束校验、未知 revision 拒绝）
- 非目标：不编写任何旧库在线升级脚本；不修改 Preferences、驱动、HTTP、CLI、MCP 或前端代码（归 T01–T04）。

## 输入

- 现有 `src/conflua/infrastructure/persistence/schema/models.py` 与 `migrations/sqlite/sql/0001..0007`。

## 局部技术设计

1. **单一基线 DDL（`migrations/sqlite/sql/0001_baseline/01_schema.up.sql`）**：
   - 直接定义当前全部 13 张正式业务表（彻底移除历史曾创建又删除的 `topics`、`topic_templates`、`member_topics`、`message_topics`、`member_topic_positions`、`member_roles` 六张退役表）：
     - `rooms`、`channels`、`sessions`（含 `runtime TEXT NOT NULL DEFAULT 'codex' CHECK(runtime IN ('codex', 'antigravity'))`）、`member_groups`、`members`（含 `group_id`）、`messages`（`UNIQUE(room_id, channel_id, seq)`）、`message_mentions`、`message_group_mentions`、`message_recipients`、`deliveries`（`submission_method TEXT CHECK(submission_method IN ('queue', 'steer', 'prompt'))`）、`room_events`、`member_context_queries`、`member_context_messages`。
   - 严格保持与 ORM `schema/models.py` 的列类型、默认值、主键顺序、外键及唯一/查询索引一一对应。
2. **版本门禁简化（`infrastructure/persistence/migrations.py`）**：
   - `MIGRATION_HEAD = "baseline_20261128"`；
   - `UPGRADEABLE_REVISIONS: set[str] = set()`；
   - `check_database_revision` 保持 fail-fast：空库允许迁移初始化，已是 `baseline_20261128` 放行，任何不匹配的非空库直接报错提示（离线处理或新建空库），禁止 `stamp` 绕过。
3. **ORM 与基础类型同步**：
   - `SessionRecord` 增加 `runtime: Mapped[str] = mapped_column(Text, default="codex", server_default="codex")` 与 `CheckConstraint("runtime IN ('codex', 'antigravity')")`；
   - `DeliveryRecord` 的 `submission_method` 约束同步为 `CheckConstraint("submission_method IN ('queue', 'steer', 'prompt')")`；
   - `domain/rooms/models/rooms.py` 定义 `type AgentRuntime = Literal["codex", "antigravity"]`，`Session` 增加 `runtime: AgentRuntime = "codex"`；
   - `domain/rooms/models/delivery.py` 扩展 `type SubmissionMethod = Literal["queue", "steer", "prompt"]` 及 `validate_submission` 对 `prompt` 的不变量校验。

## 实施安排

1. 核对 `schema/models.py` 与 0001–0007 累计最终结构，重写 `0001_baseline`（Python revision + SQL）。
2. 删除 `0002`–`0007` 历史迁移与 `scripts/migrate-schema-governance.py`，更新 `migrations.py` 与 `migrations/README.md`。
3. 同步更新 `SessionRecord` / `DeliveryRecord` / `mappers.py` 与 `domain/rooms/models/{rooms,delivery}.py`。
4. 更新 `tests/unit/infrastructure/test_sqlite_database.py` 并验证 `alembic heads`、`alembic upgrade head --sql`、空库初始化、ORM 元数据一致性及全量后端单测。

## 检查与风险

- 检查命令：`uv run --locked alembic heads`、`uv run --locked alembic upgrade head --sql`、`uv run --locked mypy src tests migrations`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit`。
- 风险：需核对 `packaging/` 与 `tests/unit/packaging/test_binary.py` 是否引用具体迁移文件名（此前排查仅引用 `migrations/sqlite/env.py`）；实现时复核打包清单避免遗漏。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 及 `references/task-coordination.md`。
- 分配与授权：总计划修订 2 执行登记表 `T00-20261128-main-01`；用户 2026-11-28 指令授权实施 `T00` 迁移合并压缩，完成后暂存待用户提交（不自动提交）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，代码基线 `9b1df5c`，无前置任务。
- 可写回报位置：`docs/task/20261128-antigravity-cli-integration/T00-squash-migrations.md` 的“接收与进展”“交付与审查”章节。
- 回报渠道：主会话直接实施并向用户汇报交付与暂存状态。

## 接收与进展

- 接收：2026-11-28 14:12:00，执行者：主会话，编号 `T00-20261128-main-01`，方案修订 2，授权来源：用户指令（实施 T00 并暂存），基线 `9b1df5c`，无前置依赖，核对通过。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-28 14:12:00 | `T00-20261128-main-01` / 主会话 | 接收任务并开始实施单一基线迁移合并压缩。 | 本文 |
| 2026-11-28 14:16:00 | `T00-20261128-main-01` / 主会话 | 完成单一基线迁移压缩、ORM/领域同步、单测更新及全量检查，已暂存变更。 | 本文 |

## 交付与审查

- 交付：2026-11-28 14:16:00，执行者：主会话，编号 `T00-20261128-main-01`，方案修订 2。
- 实际变更与范围偏差：按方案完成，无范围偏差。重写 `migrations/sqlite/versions/0001_baseline.py` 与 `migrations/sqlite/sql/0001_baseline/01_schema.up.sql`（revision `baseline_20261128`）；删除 `0002`–`0007` 迁移与 `scripts/migrate-schema-governance.py`；更新 `migrations.py`、`migrations/README.md`、`schema/models.py`、`schema/mappers.py`、`domain/rooms/models/{rooms,delivery,__init__}.py` 与 `tests/unit/infrastructure/test_sqlite_database.py`。
- 验收：A01 通过（单一基线直接包含全部 13 张正式表及 `sessions.runtime`、`deliveries.submission_method='prompt'`，无历史在线升级链，与 ORM `Base.metadata` 表/列逐一核对一致）。
- 版本：基线 `9b1df5c` 上已暂存的 T00 工作区变更（未提交，待用户提交）。
- 检查与修复：
  - `uv run --locked alembic heads` → 仅 `baseline_20261128 (head)`；`alembic upgrade head --sql` 通过；
  - `uv run --locked ruff check .`（修复测试中 4 处 E501 后通过）与 `uv run --locked ruff format --check .`（502 files already formatted）；
  - `uv run --locked mypy src tests migrations` → `Success: no issues found in 258 source files`；
  - `uv run --locked pytest` → `549 passed`；
  - `uv run --locked pytest -m integration tests/integration` → `15 passed`。
- 未完成项与风险：无；本地已有旧 revision 开发库需按 `migrations/README.md` 离线处理或重建空库。
