# 子任务 T01：后端偏好扩展、全量/过滤模型契约与 CLI/MCP 对齐
最后修改时间: 2026-11-29 11:47:04

## 审查状态

Accepted（随总计划修订 1 一并接受；方案 Accepted 不表示交付已接受）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-agent-allowed-models.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-agent-allowed-models.md`；任务 ID：`T01`；方案修订：`1`。

## 目标与验收

- 扩展后端 `Preferences.agents.<runtime>.models` 持久化、校验与读写能力；
- 落地全量模型（`all=true`）与白名单过滤模型的统一接口契约，并确保成员模型目录在当前模型不在白名单时仍保留 `currentModelDisplayName` 与 `currentModelReasoningEfforts`。
- 验收归属：`A01`、`A02`。

## 范围与文件

- **独占可写文件**：
  - `src/conflua/application/dto/preferences.py`
  - `src/conflua/application/dto/session_models.py`
  - `src/conflua/application/preferences/service.py`
  - `src/conflua/infrastructure/preferences/store.py`
  - `src/conflua/application/members/service.py`
  - `src/conflua/bootstrap/dependencies.py`
  - `src/conflua/bootstrap/http.py`
  - `src/conflua/interfaces/http/dto.py`
  - `src/conflua/interfaces/http/members/dependencies.py`
  - `src/conflua/interfaces/http/sessions/routes.py`
  - `src/conflua/interfaces/client.py`
  - `src/conflua/interfaces/cmds/preferences.py`
  - `src/conflua/interfaces/cmds/session.py`
  - `src/conflua/interfaces/mcp.py`
  - `tests/unit/bootstrap/test_preferences.py`
  - `tests/unit/interfaces/test_preferences.py`
  - `tests/unit/interfaces/test_member_models.py`
  - `tests/unit/interfaces/test_runtime_interfaces.py`
- **非目标与隔离约束**：不修改任何 `web/` 文件与数据库迁移；不执行 `git commit`/`git push`。

## 输入

- 前置任务：无。
- 基线版本：`d715459`。

## 局部技术设计

1. **Preferences DTO / Store / Service**：
   - 新增 `_validate_agent_models(values: Sequence[str]) -> list[str]`：最多 200 项，每项 `strip()` 后非空、`len <= 256`、不含 `\x00`/`\r`/`\n`，按原顺序去重；
   - `CodexAgentPreferences` / `AntigravityAgentPreferences` 新增 `models: list[str] = Field(default_factory=list)`；
   - `StoredCodexAgentPreferences` / `StoredAntigravityAgentPreferences` / `UpdateCodexAgentPreferences` / `UpdateAntigravityAgentPreferences` 新增 `models: list[str] | None = None`（`require_update` 允许单独更新 `models`，传 `models: []` 表示清空限制，仍禁止显式传 `null`）；
   - `FilePreferencesStore._merge_agents` 保留并合并 `models` 字段；
   - `PreferencesService` 在 `_resolve()` 中将 `None` 归一为 `[]`，并新增 `allowed_models(runtime: AgentRuntime) -> tuple[str, ...]`。
2. **模型过滤与 `SessionModelCatalog` 扩展**：
   - `SessionModelCatalog` 新增 `current_model_display_name: str | None = None`、`current_model_reasoning_efforts: list[str] = Field(default_factory=list)`；
   - 提供纯函数 `filter_allowed_models(options, allowed)` 与 `apply_allowed_models_to_catalog(catalog, allowed)`：先从全量 `catalog.models` 提取 `current_model` 对应的显示名与推理强度列表，再按 `allowed` 顺序取交集过滤 `models`；
   - `GET /api/session/models` 增加 `all: Annotated[bool, Query()] = False`（注入 `PreferencesDependency`，`all=False` 时过滤，`all=True` 时原样返回全量）；
   - `MemberService` 新增可选参数 `allowed_models_provider: Callable[[AgentRuntime], Sequence[str]] | None = None`（在 `HttpDependencies` / `bootstrap/dependencies.py` / `bootstrap/http.py` 注入 `preferences.allowed_models`）；`model_catalog()` 与 `update_model()` 解析会话对应的 `runtime` 并调用 `apply_allowed_models_to_catalog` 返回。
3. **Client / CLI / MCP 对齐**：
   - `ConfluaClient.preferences_update` 与 MCP `preferences_update` 增加 `codex_models` / `antigravity_models`；CLI `conflua preferences update` 增加 `--codex-models` / `--antigravity-models`（逗号分隔，空串表示清空为 `[]`）；
   - `ConfluaClient.session_models`、CLI `conflua session models` 与 MCP `session_models` 增加 `include_all` / `--all`。

## 实施安排

1. 扩展 `preferences.py`、`store.py`、`preferences/service.py` 与 `session_models.py` 过滤辅助函数。
2. 贯通 `sessions/routes.py`、`members/service.py`、`bootstrap/{dependencies,http}.py`、`interfaces/http/{dto,members/dependencies}.py`。
3. 对齐 `client.py`、`cmds/{preferences,session}.py`、`mcp.py`。
4. 补齐并运行全部后端单测、mypy 与 ruff 检查。

## 检查与风险

- `uv run --locked --no-sync mypy src tests migrations`
- `uv run --locked --no-sync ruff check .`
- `uv run --locked --no-sync ruff format --check .`
- `uv run --locked --no-sync pytest tests/unit/bootstrap/test_preferences.py tests/unit/interfaces/test_preferences.py tests/unit/interfaces/test_member_models.py tests/unit/interfaces/test_runtime_interfaces.py`
- 风险：`MemberService` 未传 `allowed_models_provider` 时必须默认不限制，避免影响大量现有单元测试夹具。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-agent-allowed-models.md`（修订 1）；频道 `seq: 89` 用户授权；执行者：`开发1`（`0SCCFQ5M400X4`）；分配编号：`T01-20261129-dev1-01`；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `d715459`（无前置依赖）。
- 环境提示：Python 校验请使用 `uv run --locked --no-sync ...`，避免运行中 `conflua.exe` 触发 `.venv` 文件锁。
- 可写回报位置：`docs/task/20261129-agent-allowed-models/T01-backend-allowed-models-and-filtering.md` 的「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- 开发1已接收 `T01-20261129-dev1-01`，核对总计划修订 1、频道第 89 条授权、第 91 条任务派发消息与基线 `d715459`。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 11:37:02 | `T01-20261129-dev1-01` / 开发1 | 接收后端模型偏好、目录过滤与接口开发 | 权威工作区 `HEAD` 为 `d715459` |
| 2026-11-29 11:47:04 | `T01-20261129-dev1-01` / 开发1 | 实施与后端单测完成，申请架构审查 | 权威工作区，后端单测 633 项通过 |

## 交付与审查

- 交付为权威工作区中基于 `d715459` 的补丁。开发1修改了 T01 独占的 14 个后端源码文件、4 个单测文件及本文。
- 两个运行时的 `models` 偏好分别保存，旧配置默认允许所有模型，显式空列表清除限制。模型 ID 校验包含长度、数量、控制字符和保序去重。
- 会话目录默认按白名单顺序过滤，`all=true` 返回全量。成员模型目录在过滤前提取当前模型显示名和推理强度，显式模型切换继续由驱动校验。MCP 从客户端签名同步参数，CLI 支持逗号分隔的模型列表和 `--all`。
- 在仓库根目录执行 `uv run --locked --no-sync mypy src tests migrations`（296 个源文件通过）、`uv run --locked --no-sync ruff check .` 及 `uv run --locked --no-sync ruff format --check .`（560 个文件通过）。`git diff --check` 通过。
- 计划内四个定向测试文件共 85 项通过，`uv run --locked --no-sync pytest tests/unit` 共 633 项通过。覆盖旧配置读取、按运行时持久化及清空、全量接口与白名单顺序、无交集、当前模型元数据以及 CLI/MCP 参数。
- 验收归属 `A01`、`A02`，等待架构独立审查。真实运行时演练及全仓集成验收由后续阶段覆盖。
