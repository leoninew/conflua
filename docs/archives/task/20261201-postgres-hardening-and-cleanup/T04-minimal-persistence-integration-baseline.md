# 任务 T04 · 补齐极小持久层底线集成测试与测试目录准入原则
最后修改时间: 2026-12-01 22:55:42

## 审查状态

Accepted

## 分配信息

- 分配编号：`PGH-T04-20261201-01`
- 执行者：`测试`（`0SD6TRXRG01P8`）
- 权威计划：[总计划](../../plan/20261201-postgres-hardening-and-cleanup.md)（修订 `3`）
- 授权依据：频道 `0SD6T3PJW037Q` `seq: 35`（用户拍板采纳 `seq: 23` 方案 B，并在测试目录写明准入原则防止后续无序添加集成测试）
- 代码工作区与基线：`d:/sourcecodes/mywork/conflua`（基于当前已接受 T01–T03 的共享工作区，严禁触碰 `web/`）

## 实施范围与要求

### 1. 测试目录准入原则文档（防止无序添加集成测试）
1. 新建 `tests/README.md`：简明说明 `tests/unit/` 与 `tests/integration/` 的职责边界，明确仓库不做接口测试、端到端测试、子进程/打包测试，新增用例只测正向业务路径。
2. 新建 `tests/integration/README.md`：明确写死 `tests/integration/` 的**准入条件**与**禁止清单**：
   - **仅允许两类**：
     1. SQL-first Alembic 迁移建表与 ORM `Base.metadata` 一致性核对（含 PostgreSQL 基线 DDL 表/列/`insertion_order` 结构一致性核对）；
     2. 纯 mock 单测无法验证的 SQLAlchemy 仓储 SQL 查询与 `UPDATE ... RETURNING` 真实执行（复合键/频道作用域、软删除过滤、`literal_contains`、`time_at_or_before`、`insertion_order`、游标分页）。
   - **严禁放入**：任何 HTTP/WebSocket/CLI/MCP 接口测试（含 `TestClient`）、外部子进程/网络/Git/打包测试、可用 mock 在 `tests/unit/` 验证的领域规则或应用编排测试、以及专门构造非法输入/冲突/故障的负向断言用例。
   - **性能与运行约束**：**SQLite 测试只使用内存库（`:memory:`），禁止创建任何磁盘临时 SQLite 文件**（迁移对齐校验通过 `create_sqlite_engine(URL.create("sqlite", database=":memory:"))` 打开连接并传入 `run_migrations(..., connection=connection)`）；随默认 `pytest` / `make test` 自动运行，总耗时控制在 1 秒内。

### 2. 极小持久层底线集成测试（`tests/integration/`）
保持极致精简（建议 1–2 个测试文件 + 必要 fixture，不启 HTTP、不启子进程、不写磁盘 SQLite 文件、不引入重型脚手架，遵守 `CONTRIBUTING.md` 仅测正向场景）：
1. **迁移与 ORM 元数据一致性**：
   - 内存 SQLite（`:memory:`）连接传入 `run_migrations(..., connection=connection)`，断言 `alembic_version == MIGRATION_HEAD`、`PRAGMA integrity_check == [("ok",)]`、`PRAGMA foreign_key_check == []`，且所有表名与列名与 `Base.metadata.tables` 完全一致，同一内存连接重复执行 `run_migrations` 幂等且 `check_database_revision` 通过；
   - 静态解析 `migrations/postgresql/sql/0001_baseline/01_schema.up.sql`，校验其表集合与 `Base.metadata.tables` 一致、每个表的列集合包含 ORM 全部列，且支持 `insertion_order` 的 5 张表（`rooms`/`sessions`/`members`/`member_groups`/`deliveries`）均含 `insertion_order` 列（`messages` 不含），防止双端 DDL 与 ORM 再次漂移。
2. **核心 SQLAlchemy 仓储查询与 `UPDATE ... RETURNING` 真实执行**（内存 SQLite + `Base.metadata.create_all`）：
   - 频道/房间作用域查询与过滤：`list_sessions`（含历史但不跨频道）、`active_bindings_in_room` / `all_active_bindings`（排除已删/归档）、`latest_seqs_excluding_publishers`（`tuple_.in_` 与 `~tuple_.in_`）；
   - 消息检索与分页：`select_window`（可见性 `EXISTS`、`literal_contains` 含 `%`/`_` 字面匹配、`before_seq`/`after_seq`）与 `list_updates`（含 `retained_ids`）；
   - 投递与观测写路径：`claim_pending` / `confirm_input` / `queued_activation_candidates`（`UPDATE ... RETURNING`、`time_at_or_before`、`insertion_order`）与 `save_observation`（`COALESCE`、`is_distinct_from`、`RETURNING`）；
   - 事件游标分页：`events.events` 正常推进与 `clear` 触发 `resync_required`。

### 3. 配置与活跃文档对齐
1. `pyproject.toml`：
   - `[tool.pytest.ini_options]`：`testpaths = ["tests/unit", "tests/integration"]`，增加 `markers = ["integration: minimal persistence-only SQL and schema alignment checks"]`；
   - 确保 `pytest` 与 `make test` 默认覆盖这组极小底线用例。
2. 同步 `CONTRIBUTING.md` 与 `docs/design/backend-architecture.md` 的测试章节：准确反映 `tests/unit/`（纯单测）+ `tests/integration/`（仅极小持久层底线，见 `tests/integration/README.md`），继续明确**不做接口测试，不做端到端/子进程集成测试**。

### 4. 全量复验
在仓库根目录使用现有锁定环境（`--no-sync`）运行：
- `uv run --locked --no-sync mypy src tests`
- `uv run --locked --no-sync mypy migrations`
- `uv run --locked --no-sync ruff check .`
- `uv run --locked --no-sync ruff format --check .`
- `uv run --locked --no-sync pytest`（并记录 `tests/integration` 单独耗时）
- `git diff --check`

## 独占可写文件范围

- `tests/README.md`（新建）
- `tests/integration/README.md`（新建）
- `tests/integration/**`（仅新增极小持久层底线测试文件与必要 `conftest.py`）
- `pyproject.toml`（仅 `[tool.pytest.ini_options]`）
- `CONTRIBUTING.md`（仅测试说明段落）
- `docs/design/backend-architecture.md`（仅测试章节）
- 本文档回报章节

## 接收与进展记录

- 2026-12-01 22:30:10 接收 `PGH-T04-20261201-01`。核对频道 `seq: 36` 的派发、总计划的修订 `3` 授权及 T01–T03 接受记录。实际工作区为 `d:/sourcecodes/mywork/conflua`，基线为 `c77f326` 加已接受差异。依次补充迁移与 ORM 对齐用例、仓储 SQL 用例和测试准入文档，最后执行定向计时与全量复验。
- 按频道 `seq: 38` 的补充要求，仓储执行和迁移校验均使用 `:memory:`，迁移通过复用同一连接执行。四份准入与维护文档已同步内存库要求。

## 交付与检查证据

- 两个测试文件共 6 个正向用例。迁移测试复用一个 `:memory:` 连接，重复迁移后校验版本、原有记录、完整性、外键和 ORM 表列，并通过 `PRAGMA database_list` 核对无磁盘数据库。PostgreSQL 基线仅静态核对表列及 `insertion_order` 布局。
- 仓储测试使用内存 SQLite 和真实 SQL，覆盖绑定及频道作用域、消息头和分页、字面量字符串匹配与保留项、投递认领和回执、观测写入、事件分页和 `clear` 重同步。用例共享已提交的基础数据，每项用例使用独立会话和事务。
- `tests/README.md` 和 `tests/integration/README.md` 明确准入条件及禁止项。`CONTRIBUTING.md`、架构说明和 pytest 配置已同步。默认收集包括这 6 项持久层基线。

在仓库根目录使用锁定环境复验。结果对应 `c77f326` 加已接受的 T01–T03 差异和本次 T04 工作区差异。

| 命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 312 个文件通过 |
| `uv run --locked --no-sync mypy migrations` | 4 个文件通过 |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 664 个文件符合格式 |
| `uv run --locked --no-sync pytest -q` | 723 项通过，8.86 秒 |
| `uv run --locked --no-sync pytest -q tests/integration --durations=0` | 6 项通过，独立 pytest 会话含收集耗时 1.94 秒 |
| `git diff --check` | 通过 |

另用一次性 pytest 钩子统计准备、执行与清理，6 项用例合计 0.538 秒，同次 pytest 会话共 1.53 秒。按用例执行口径低于 1 秒。若验收按含导入与收集的独立 pytest 会话计时，本机结果超过 1 秒。计时钩子通过标准输入临时运行。
