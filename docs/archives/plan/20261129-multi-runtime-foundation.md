# 计划：多运行时基础架构优化（任务 1：基本功）
最后修改时间: 2026-11-29 11:25:30

## 审查状态

Accepted（2026-11-29 频道 `seq: 57` 用户批准并授权分工实施：`架构` 负责审查/验收/协作，`开发1`/`开发2` 负责领取并实施 `T01`–`T03`，`测试` 负责 `T04` 验收验证）。

## 意图依据

- 意图文档：[docs/intent/20261129-multi-runtime-foundation.md](../intent/20261129-multi-runtime-foundation.md)（Accepted）
- 总体路线边界：本次仅实施 **任务 1（多运行时基础架构优化）**；**任务 2（Grok Build 接入）** 与 **任务 3（Claude Code 接入）** 暂不实施。
- 核心目标与验收：`A01`–`A06`（零功能变更、零契约破坏、现有数据库平滑升级）。

## 技术设计与决策

### 1. 数据库平滑迁移：`sessions.runtime` 约束放宽（A01）

- **现状问题**：`migrations/sqlite/sql/0001_baseline/01_schema.up.sql:44` 与 `SessionRecord` 均定义 `CHECK(runtime IN ('codex', 'antigravity'))`，导致每次新增智能体运行时都必须做 SQLite 重建表迁移。
- **方案设计**：
  - 新增迁移 `migrations/sqlite/versions/0002_relax_session_runtime.py`：
    - `revision = "relax_session_runtime_20261129"`
    - `down_revision = "baseline_20261128"`
    - SQL 文件 `migrations/sqlite/sql/0002_relax_session_runtime/01_relax_runtime_check.up.sql`：
      - 在关闭外键检查（`PRAGMA foreign_keys = OFF`）下创建 `sessions_new`（将 `runtime` 约束改为 `CHECK(length(trim(runtime)) > 0)`，其余列、主键、外键 `REFERENCES rooms(id)`、`presence` CHECK 与默认值完全一致）；
      - 显式列顺序复制 `sessions` 全部数据至 `sessions_new`，删除旧表并重命名为 `sessions`；
      - 恢复 `PRAGMA foreign_keys = ON`。
  - 更新 `src/conflua/infrastructure/persistence/migrations.py`：
    - `MIGRATION_HEAD = "relax_session_runtime_20261129"`
    - `UPGRADEABLE_REVISIONS = {"baseline_20261128"}`
  - 更新 `src/conflua/infrastructure/persistence/schema/models.py`：`SessionRecord.__table_args__` 中的 `CheckConstraint` 同步改为 `CheckConstraint("length(trim(runtime)) > 0")`。
  - 更新 `migrations/README.md` 与 `tests/unit/infrastructure/test_sqlite_database.py`。

### 2. 公共托管辅助与 ACP 协议底座抽离（A02、A03）

#### 2.1 公共托管辅助：`src/conflua/infrastructure/runtimes/hosted.py`
供所有 Conflua 托管子进程型运行时（Antigravity、未来 Grok、未来 Claude Code）共用：
- `CONFLUA_SYSTEM_PROMPT_APPEND`；
- `resolve_conflua_mcp_command() -> tuple[str, list[str]]`；
- `build_conflua_mcp_server(session_id: str, conflua_url: str) -> dict[str, Any]`。

#### 2.2 通用 ACP 协议层：`src/conflua/infrastructure/acp/`
按单一职责拆分为 6 个模块，全部去除对 `"Antigravity"` 的硬编码引用：
1. **`errors.py`**：`AcpConfigurationError`、`AcpDisconnectedError`、`AcpRejectedError`。
2. **`rpc.py`**：`resolve_acp_command(command, *, runtime_label="ACP")` 与 `AcpRpcClient`。
3. **`models.py`**：`AcpModelOption`、`AcpConfigOptionsSnapshot`、`AcpSessionSummary`、`AcpCommandOption`、`AcpSessionOpenResult`、`EFFORT_ORDER`、`sort_efforts`、`parse_config_options`、`merge_model_options`、`parse_session_summary`、`parse_available_commands`。
4. **`dialect.py`**：`AcpOpenState` 与 `AcpDialect` 协议，精准封装方言差异（`runtime`、`display_name`、`unavailable_error_code`、`build_resume_params`、`parse_open_state`、`apply_mode`、`apply_model_and_effort`、`load_cli_models`）。
5. **`session.py`**：通用 `ManagedAcpSession`，委托 `AcpDialect` 处理方言差异，保留 `pending_prompts` steering 计数、中断、通知处理与非交互权限拒绝。
6. **`adapter.py`**：通用 `AcpRuntimeAdapter`，实现完整 `AgentRuntimeAdapter` 协议与 Worker 池、懒恢复、图片/能力块拼装、模型缓存。

#### 2.3 Antigravity 方言层精简：`src/conflua/infrastructure/antigravity/`
- `models.py`：仅保留 Antigravity 特有的平铺模型变体分组（`group_flat_models`、`resolve_flat_model_variant`、`parse_models`、`parse_cli_models_output`），复用 `infrastructure/acp/models.py` 通用类型；
- `dialect.py`：`AntigravityDialect`（权限参数映射、`_meta.antigravity.systemPrompt.append`、`thought_level`/`session/set_model` 切换、`agy models` CLI 兜底）；
- `driver.py`：`AntigravityRuntimeAdapter` 基于 `AcpRuntimeAdapter` 特化封装，保持既有构造签名、`dependencies.py` 与 `interfaces/agy_local.py` 完全兼容；
- 清理 `infrastructure/antigravity/{rpc,errors,session}.py` 重复实现，统一引用 `infrastructure/acp/` 与 `infrastructure/runtimes/hosted.py`。

### 3. 后端 `RuntimeRouter` 活跃回调收口（A04）

- 在 `src/conflua/application/runtimes/ports.py` 定义 `@runtime_checkable` 协议 `ActivityCallbackSupport`（`set_activity_callback(callback: Callable[[str], None] | None) -> None`）。
- 在 `src/conflua/infrastructure/runtimes/router.py` 新增 `RuntimeRouter.set_activity_callback(callback)`，遍历 `self._adapters.values()` 统一注入。
- 简化 `src/conflua/bootstrap/http.py`：移除逐个驱动判空绑定，改为 `runtime_router.set_activity_callback(presence_runner.request_refresh)`。

### 4. 前端 Runtime 元数据注册表化（A05）

- 新增 `web/src/services/runtimeRegistry.ts`：定义 `RuntimeDescriptor`、`AGENT_RUNTIMES`、`RUNTIME_REGISTRY`、`isAgentRuntime`（当前仅注册 `codex` 与 `antigravity`，展示顺序与文案完全不变）。
- 重构 `SettingsPage.vue`、`AgentSettingsCard.vue`、`RoomSetupDialog.vue`、`memberSessionName.ts`，消除散落的 `runtime === "codex" ? ... : ...` 二元三目硬编码。

## 实施步骤

1. **T01**（`开发1`）：SQLite `0002_relax_session_runtime` 平滑迁移、ORM/migrations 同步与数据库单测（`A01`）。
2. **T02**（`开发2`）：公共托管辅助与 `infrastructure/acp/` 底座抽离、Antigravity 方言化重构与单测（`A02`、`A03`）。
3. **T03**（`开发1`）：`RuntimeRouter` 回调广播、`bootstrap/http.py` 收口、前端 `runtimeRegistry.ts` 重构与前后端单测（`A04`、`A05`）。
4. **T04**（`测试`，前置等待 T01–T03 全部 `accepted`）：全仓集成回归、前后端质量门禁与整体验收（`A06`）。

## 修改范围与共享写入约束

各并行子任务物理文件严格隔离，零共享写入冲突：

- **T01 独占（`开发1`）**：
  - `migrations/sqlite/versions/0002_relax_session_runtime.py`（新建）
  - `migrations/sqlite/sql/0002_relax_session_runtime/01_relax_runtime_check.up.sql`（新建）
  - `migrations/README.md`
  - `src/conflua/infrastructure/persistence/migrations.py`
  - `src/conflua/infrastructure/persistence/schema/models.py`
  - `tests/unit/infrastructure/test_sqlite_database.py`
- **T02 独占（`开发2`）**：
  - `src/conflua/infrastructure/runtimes/hosted.py`（新建）
  - `src/conflua/infrastructure/acp/*`（新建）
  - `src/conflua/infrastructure/antigravity/*`
  - `src/conflua/interfaces/agy_local.py`
  - `tests/unit/infrastructure/acp/*`（新建）
  - `tests/unit/infrastructure/antigravity/*`
- **T03 独占（`开发1`）**：
  - `src/conflua/application/runtimes/ports.py`
  - `src/conflua/infrastructure/runtimes/router.py`
  - `src/conflua/bootstrap/http.py`
  - `tests/unit/infrastructure/runtimes/test_router.py`
  - `web/src/services/runtimeRegistry.ts`（新建）
  - `web/src/domains/settings/{SettingsPage,AgentSettingsCard}.vue`
  - `web/src/domains/room/{RoomSetupDialog.vue,memberSessionName.ts}`
  - `web/tests/services/runtimeRegistry.test.ts`（新建）及 `web/tests/domains/room/memberSessionName.test.ts`
- **T04 职责（`测试`）**：只读验证与全仓门禁执行，产出验收记录 `docs/verification/20261129-multi-runtime-foundation.md`；如发现缺陷回报 `架构` 安排对应开发返工。

## 子任务与协调

### 协调信息

- 方案修订：1（Accepted）。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：`架构`（`0SCCZAP1M01ZR`）。
- 阶段授权：频道 `seq: 57` 用户指令授权任务 1 进入 Implementation 与 Verification；`架构` 负责派发/审查/验收，`开发1` 实施 `T03` 与 `T01`，`开发2` 实施 `T02`，`测试` 在 `T01`–`T03` 全部 `accepted` 后实施 `T04` 验收。**所有执行者禁止擅自执行 `git commit`/`git push`**。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [T01-relax-session-runtime-migration.md](../task/20261129-multi-runtime-foundation/T01-relax-session-runtime-migration.md) | 无 | `0002_relax_session_runtime` 平滑迁移、ORM/migrations 同步与数据库单测通过 | A01 |
| T02 | [T02-acp-foundation-and-antigravity-dialect.md](../task/20261129-multi-runtime-foundation/T02-acp-foundation-and-antigravity-dialect.md) | 无 | `infrastructure/runtimes/hosted.py`、`infrastructure/acp/*`、Antigravity 方言化重构与单测通过 | A02、A03 |
| T03 | [T03-router-callback-and-web-runtime-registry.md](../task/20261129-multi-runtime-foundation/T03-router-callback-and-web-runtime-registry.md) | 无 | `RuntimeRouter` 回调广播、`bootstrap/http.py` 收口、前端 `runtimeRegistry.ts` 重构与前后端单测通过 | A04、A05 |
| T04 | [T04-integration-and-verification.md](../task/20261129-multi-runtime-foundation/T04-integration-and-verification.md) | T01、T02、T03 全部 accepted | 全仓 `make check`、`make test`、`mypy migrations`、前端全套检查与验证记录 | A06 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发1（`0SCCFQ5M400X4`） | `T01-20261129-dev1-01` | 基线 `c47a099` + 工作区差异；[T01](../task/20261129-multi-runtime-foundation/T01-relax-session-runtime-migration.md) | 2026-11-29 10:53 架构审查通过：原事务 `defer_foreign_keys` + `pragma_foreign_key_check` 断言、`SessionRecord`/migrations 同步，复验 `alembic heads` 与 11 项数据库单测全绿 |
| T02 | accepted | 开发2（`0SCCFNENW00DE`） | `T02-20261129-dev2-01` | 基线 `c47a099` + 工作区差异；[T02](../task/20261129-multi-runtime-foundation/T02-acp-foundation-and-antigravity-dialect.md) | 2026-11-29 11:19 架构审查通过：`hosted.py` 与 `infrastructure/acp/*` 零硬编码，`antigravity` 纯方言瘦身无越界，复验 `mypy src tests migrations`、`ruff check .` 与 34 项单测/集成测试全绿 |
| T03 | accepted | 开发1（`0SCCFQ5M400X4`） | `T03-20261129-dev1-01` | 基线 `c47a099` + 工作区差异；[T03](../task/20261129-multi-runtime-foundation/T03-router-callback-and-web-runtime-registry.md) | 2026-11-29 10:53 架构审查通过：回调广播、`bootstrap/http.py` 收口与前端 `runtimeRegistry.ts`（`satisfies` + `Object.hasOwn`）无越界，复验 4 项路由单测与前端 typecheck/lint/292 项 Vitest 全绿 |
| T04 | accepted | 测试（`0SCDT9N4803SA`） | `T04-20261129-qa-01` | 基线 `c47a099` + T01/T02/T03 已接受差异；[验证记录](../../verification/20261129-multi-runtime-foundation.md) | 2026-11-29 11:25 架构审查通过：A01–A06 全部通过，后端 611 单测 + 15 集成、前端 292 单测与全套静态门禁全绿 |

### DAG 与集成

```mermaid
flowchart LR
    T01["T01 数据库 runtime 约束平滑迁移（开发1）"] --> T04["T04 全仓集成与门禁验收（测试）"]
    T02["T02 公共托管与 ACP 底座抽离（开发2）"] --> T04
    T03["T03 后端回调收口与前端注册表化（开发1）"] --> T04
```

- 合法执行顺序：`T01`、`T02`、`T03` 物理文件零重叠，并行实施；每项交付经 `架构` 核验实际代码与检查结果后置为 `accepted`，三项全部 `accepted` 后正式派发 `T04` 给 `测试`。

### 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-29 09:35:00 | — | — | 架构 | 起草意图与总计划修订 1（Draft）。 |
| 2026-11-29 10:05:00 | T03 | `T03-20261129-dev1-01` | 开发1（`0SCCFQ5M400X4`） | 依据频道 `seq: 57` 授权及 `seq: 60` 认领申请，正式派发 T03（基线 `c47a099`）。 |
| 2026-11-29 10:05:00 | T01 | `T01-20261129-dev1-01` | 开发1（`0SCCFQ5M400X4`） | 依据频道 `seq: 57` 授权，配合工作量均衡一并派发 T01（基线 `c47a099`）。 |
| 2026-11-29 10:05:00 | T02 | `T02-20261129-dev2-01` | 开发2（`0SCCFNENW00DE`） | 依据频道 `seq: 57` 授权及 `seq: 59` 就位回报，正式派发 T02（基线 `c47a099`）。 |
| 2026-11-29 11:19:00 | T04 | `T04-20261129-qa-01` | 测试（`0SCDT9N4803SA`） | 前置 T01/T02/T03 全部经架构审查 accepted，正式派发 T04 全仓集成回归与验收。 |

## 检查与验证安排

- **T01**：`uv run --locked alembic heads`、`uv run --locked mypy src tests migrations`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit/infrastructure/test_sqlite_database.py`。
- **T02**：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit/infrastructure/acp tests/unit/infrastructure/antigravity tests/unit/interfaces/test_runtime_interfaces.py`。
- **T03**：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit/infrastructure/runtimes`；`cd web && pnpm run typecheck && pnpm run lint && pnpm run format:check && pnpm run test`。
- **T04**：全仓 `make check`、`make test`、`uv run --locked mypy migrations`、`tests/integration/test_multi_runtime_coexistence.py` 及前端全套检查。

## 风险与恢复

- **SQLite 重建表外键风险**：迁移脚本执行期间关闭 `foreign_keys`，采用显式列名拷贝数据，并在单测中验证含 `members` 外键记录的 `baseline_20261128` 库升级后 `PRAGMA foreign_key_check` 为空。
- **Antigravity 推理强度回归风险**：抽离 `AcpDialect` 须完整保留 `thought_level`、`session/set_model` 与平铺模型变体分组逻辑，确保 `test_antigravity_driver.py` 与 `test_rpc_and_session.py` 全部断言通过。
- **并行工作区约定**：`T01`/`T02`/`T03` 共享同一工作区 `D:/SourceCodes/mywork/conflua`，务必严格遵守各自文件独占边界，禁止跨界修改其他任务文件，禁止擅自执行 Git 写操作。

## 用户审查记录

- 2026-11-29（修订 1，频道 `seq: 57`）：用户批准任务 1 方案并授权分工（架构审查/验收/协作，开发1/开发2实施，测试验收）；总计划及 T01–T04 方案转为 Accepted 并启动 T01–T03 派发。
