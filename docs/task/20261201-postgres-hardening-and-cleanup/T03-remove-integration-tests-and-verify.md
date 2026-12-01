# 任务 T03 · 移除全部集成测试与联合复验
最后修改时间: 2026-12-01 22:23:15

## 审查状态

Accepted

## 分配信息

- 分配编号：`PGH-T03-20261201-01`
- 执行者：`测试`（`0SD6TRXRG01P8`）
- 权威计划：[总计划](../../plan/20261201-postgres-hardening-and-cleanup.md)（修订 `1`）
- 授权依据：频道 `0SD6T3PJW037Q` `seq: 6`
- 代码工作区与基线：`d:/sourcecodes/mywork/conflua`（基线 `c77f326`，严禁修改 `web/` 下其他成员正在变更的文件）

## 实施范围与要求

### Phase 1（立即执行，与 T01/T02 并行）
1. 删除 `tests/integration/` 目录下全部文件（`conftest.py` 及 6 个测试模块）。
2. 修改 `pyproject.toml`：删除 `[tool.pytest.ini_options]` 中的 `markers = ["integration: ..."]`（不改动其他配置段）。
3. 清理 `tests/unit/` 中已确认的跨组件真实依赖/真库/子进程集成测试（不触碰 T01 负责的 `test_sqlite_database.py`）：
   - `tests/unit/application/test_desktop_exit.py`：移除 3 个使用 `create_database` / 真实 SQLite 的跨应用用例（行 42、292、459）及不再使用的数据库 import，保留纯单元测试（若移除后文件内全为纯单测则保留，若无剩余用例则说明）；
   - `tests/unit/application/test_delivery_actions.py`：移除行 352 使用 `create_database` 的真实 SQLite 用例（`test_recovery_discards_stale_desktop_offline_pending_deliveries`），保留其余纯单元测试；
   - `tests/unit/packaging/test_specflow_templates.py`：删除该打包子进程端到端测试文件（若 `tests/unit/packaging/` 仅剩空 `__init__.py` 一并核查清理）；
   - 复核 `tests/unit/` 与 `web/tests/` 中是否还有其他创建真实数据库或启动真实子进程的隐藏集成测试（保留 mock 支撑的 ASGI HTTP/WebSocket 契约单测与无真实网络的 Vitest 单测）；如发现新增漏网项，先回报 `@架构` 确认后再动。

### Phase 2（待 `@架构` 通知 T01、T02 审查通过后执行）
1. 在合并后的工作区执行全量后端静态检查与单测复验：
   - `uv run --locked mypy src tests`
   - `uv run --locked mypy migrations`
   - `uv run --locked ruff check .`
   - `uv run --locked ruff format --check .`
   - `uv run --locked pytest`
2. 专项核查：
   - 仓库中不再存在 `tests/integration`、`pytest.mark.integration`、`create_operation_guard`、`UPGRADEABLE_REVISIONS`、`0002_relax_session_runtime` 及活跃文档中的集成测试入口；
   - 核对 `LocalStoragePaths`、`insertion_order`、`migrations/postgresql/env.py`、`dialect.py`、`exception_handlers.py` 与 `\x00` 校验行为均符合验收标准 A01–A04。
3. 回报完整检查证据与结论给 `@架构`。

## 独占可写文件范围

- 删除 `tests/integration/**`
- `pyproject.toml`（仅 `markers` 行）
- `tests/unit/application/test_desktop_exit.py`
- `tests/unit/application/test_delivery_actions.py`
- 删除 `tests/unit/packaging/test_specflow_templates.py`
- 本文档回报章节

## 接收与进展记录

- 2026-12-01 21:52:42，`测试` 接收 `PGH-T03-20261201-01`。已核对频道 `seq: 13`、总计划修订 `1`、分配登记和共享工作区 `d:/sourcecodes/mywork/conflua`，`HEAD` 为 `c77f326`。按授权开始 Phase 1。Phase 2 等待架构通知 T01、T02 的接受结果。
- 2026-12-01 21:56:48，已核对用户 `seq: 15`、架构 `seq: 17` 和总计划修订 `2`。本次分配的 Phase 1 增加删除 `tests/unit/interfaces/` 全部测试源文件。修订 `2` 的授权边界覆盖上文修订 `1` 的测试保留条款。
- 2026-12-01 22:13:48，依据架构 `seq: 27` 和总计划接受记录启动 Phase 2。`seq: 28` 已向架构及 T02 提交 A04 的路径与查询参数校验缺口。
- 2026-12-01 22:23:15，依据架构 `seq: 31` 对 T02 修订的复审结果，完成 Phase 2 最终复验。

## 交付与检查证据

### Phase 1

- 删除 `tests/integration/` 的 6 个测试模块和 1 个夹具、`tests/unit/interfaces/` 的 19 个接口测试模块，以及 `pyproject.toml` 的 `integration` 标记。两套测试目录及生成的本地字节码缓存已移除。
- 删除 `test_desktop_exit.py` 的 3 个真库用例、`test_delivery_actions.py` 的 1 个真库用例，以及使用子进程调用真实生成器的 `test_specflow_templates.py`（14 个用例）。`tests/unit/packaging/` 仍含 3 个单测文件。
- 核对 `tests/` 中的数据库连接、迁移、子进程及 HTTP/WebSocket/CLI/MCP 测试入口。桌面入口测试通过替身验证桌面启动分派，Web 服务层 Vitest 通过替身验证客户端行为。本次扫描未发现其他执行真实依赖或调用服务端接口的用例。活跃维护文档及 CI 入口扫描也未发现已移除的测试入口。
- 在仓库根目录运行 `uv run --locked --no-sync pytest -q tests/unit/application/test_desktop_exit.py tests/unit/application/test_delivery_actions.py`，31 项通过。针对两文件运行 `uv run --locked --no-sync ruff check` 与 `ruff format --check` 均通过。`git diff --check` 检查本任务范围通过。
- `uv` 默认同步时遭遇 Windows 已运行的 `conflua.exe` 文件锁，定向验证复用了现有锁定环境并加 `--no-sync`。本阶段尚未运行合并后的全量检查。

### Phase 2 首轮

在仓库根目录执行，基线 `c77f326` 加已接受的 T01、T02 和 T03 Phase 1 工作区差异。

| 命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 310 个文件通过 |
| `uv run --locked --no-sync mypy migrations` | 4 个文件通过 |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 658 个文件符合格式 |
| `uv run --locked --no-sync pytest` | 717 项通过，耗时 10.22 秒 |
| `git diff --check` | 通过 |

| 验收 | 证据与结论 |
| --- | --- |
| A01 | `LocalStoragePaths` 统一从 `data.directory` 解析且使用 `conflua.dispatch.lock`。SQLite 只保留 `relax_session_runtime_20261129` 单基线。运行代码、迁移和活跃文档未发现 `create_operation_guard`、`UPGRADEABLE_REVISIONS` 或 `0002_relax_session_runtime`。 |
| A02 | 两个测试目录已移除。测试源码、pytest 配置、维护文档和 CI 入口中未发现已移除的测试入口。历史 SpecFlow 记录保留原执行证据。 |
| A03 | 核对 PostgreSQL 在线与离线迁移入口和锁、`insertion_order` 类型与表范围、用户 DSN 的 `connect_timeout`、连接池回收、版本检查、扩展对象过滤、冻结资源和脱敏日志。基础设施单测通过。 |
| A04 | 已核对 `55P03` 映射至 `503/database_busy`，以及 DTO 中的 NUL 校验与 422 映射。静态审查发现 `channel_id`、`message_id` 等原始路径标识符可进入 PostgreSQL 字符串绑定，三个 GET 的 `member_id` 查询参数也缺少 NUL 校验。等待 T02 修订后复验。 |

### Phase 2 最终复验

- 核对 `routes.py` 将 NUL 校验注册为 `/api` 路由的统一依赖，覆盖路径参数、查询参数的名称和所有值、`X-Conflua-Session-Id` 请求头。HTTP 通过 `RoomInputError` 返回 `422/validation_error`，WebSocket 以 `1008` 拒绝，持久化前即可拦截首轮发现的输入。DTO 校验及 `55P03` 到 `503/database_busy` 的映射均经代码审查。
- 使用现有锁定环境在仓库根目录复跑五项检查。`mypy src tests` 检查 310 个文件，`mypy migrations` 检查 4 个文件，`ruff check .` 和 `ruff format --check .` 均通过，658 个文件格式合规。`pytest -q` 通过 717 项，耗时 8.74 秒。
- `git diff --check` 通过。再次核查两个已删除测试目录、pytest 标记、旧兼容符号、迁移文件和活跃文档入口，均无残留。A01–A04 联合复验通过，接口行为以代码审查为依据。
