# 子任务 T02：公共托管辅助与 ACP 协议底座抽离 + Antigravity 方言化
最后修改时间: 2026-11-29 11:17:00

## 审查状态

Accepted（随总计划修订 1 一并接受；方案 Accepted 不表示交付已接受）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-multi-runtime-foundation.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-multi-runtime-foundation.md`；任务 ID：`T02`；方案修订：`1`。

## 目标与验收

- 抽离公共托管运行时辅助（`infrastructure/runtimes/hosted.py`）与协议无关的 ACP 底座（`infrastructure/acp/`），并将 `infrastructure/antigravity/` 精简为纯 Antigravity 方言实现，使后续 Grok Build 接入可直接复用全部 ACP 传输、会话状态机与 Worker 池。
- 验收归属：`A02`、`A03`
  - `infrastructure/runtimes/hosted.py` 提供 `CONFLUA_SYSTEM_PROMPT_APPEND`、`resolve_conflua_mcp_command()`、`build_conflua_mcp_server()`；
  - `infrastructure/acp/`（`errors.py`、`rpc.py`、`models.py`、`dialect.py`、`session.py`、`adapter.py`）协议层无 `"Antigravity"` 硬编码字符串；
  - `infrastructure/antigravity/` 收敛为纯方言（`AntigravityDialect`、平铺模型分组与 `agy models` 解析、权限参数映射、`AntigravityRuntimeAdapter` 薄封装与 `dependencies.py`）；
  - 既有 `AntigravityRuntimeAdapter` 构造签名、`create_antigravity_adapter`、`interfaces/agy_local.py` 与全部 Antigravity 行为（含推理强度、`thought_level`/`set_model` 兜底、steering 计数、懒恢复）保持 100% 兼容；
  - 公共 ACP 层与 Antigravity 方言层均有完整单测且全部通过。

## 范围与文件

- **独占可写文件**：
  - `src/conflua/infrastructure/runtimes/hosted.py`（新建）
  - `src/conflua/infrastructure/acp/__init__.py`（新建）
  - `src/conflua/infrastructure/acp/errors.py`（新建）
  - `src/conflua/infrastructure/acp/rpc.py`（新建）
  - `src/conflua/infrastructure/acp/models.py`（新建）
  - `src/conflua/infrastructure/acp/dialect.py`（新建）
  - `src/conflua/infrastructure/acp/session.py`（新建）
  - `src/conflua/infrastructure/acp/adapter.py`（新建）
  - `src/conflua/infrastructure/antigravity/*`（重构精简，删除重复的 `rpc.py`/`errors.py`/`session.py`）
  - `src/conflua/interfaces/agy_local.py`（更新导入路径至 `infrastructure.acp`）
  - `tests/unit/infrastructure/acp/*`（新建）
  - `tests/unit/infrastructure/antigravity/*`（更新导入并保持/补强全部断言）
- **非目标与隔离约束**：
  - 不新增 `grok` 或 `claude` 驱动与配置；
  - 不修改 `bootstrap/http.py`、`infrastructure/runtimes/router.py`、`application/runtimes/ports.py`（属于 T03 独占）；
  - 不修改任何数据库迁移或前端文件；禁止执行 `git commit`/`git push`。

## 输入

- 前置任务：无。
- 基线版本：`c47a099`。
- 注意保持 `AntigravityRuntimeAdapter.set_activity_callback` 方法签名不变，确保与 T03（`ActivityCallbackSupport`）自然契合。

## 局部技术设计

1. **`src/conflua/infrastructure/runtimes/hosted.py`**：
   - `CONFLUA_SYSTEM_PROMPT_APPEND`（从原 `antigravity/session.py` 原样迁移）；
   - `resolve_conflua_mcp_command() -> tuple[str, list[str]]`；
   - `build_conflua_mcp_server(session_id: str, conflua_url: str) -> dict[str, Any]`。
2. **`src/conflua/infrastructure/acp/`**：
   - `errors.py`：`AcpConfigurationError`、`AcpDisconnectedError`、`AcpRejectedError`（通用说明，不含 Antigravity 字样）。
   - `rpc.py`：`resolve_acp_command(command, *, runtime_label="ACP")` 与 `AcpRpcClient`（日志与报错使用 `runtime_label` 而不是写死 `"Antigravity"`）。
   - `models.py`：`EFFORT_ORDER`、`sort_efforts`、`AcpModelOption`、`AcpConfigOptionsSnapshot`、`AcpSessionSummary`、`AcpCommandOption`、`AcpSessionOpenResult`、`parse_config_options`、`merge_model_options`、`parse_session_summary`、`parse_available_commands`。
   - `dialect.py`：定义不可变 `AcpOpenState`（`current_model_id`、`current_reasoning_effort`、`available_models`、`config_model_ids`、`thought_levels`）与 `AcpDialect` Protocol：
     - 属性：`runtime: AgentRuntime`、`display_name: str`、`unavailable_error_code: str`
     - `build_resume_params(session_id, cwd, mcp_server, *, system_prompt_append) -> dict[str, Any]`
     - `parse_open_state(init_result, resume_result) -> AcpOpenState`
     - `apply_mode(rpc, session_id, mode) -> None`
     - `apply_model_and_effort(rpc, session_id, state, *, model, reasoning_effort) -> AcpOpenState`
     - `load_cli_models(command, timeout) -> tuple[AcpModelOption, ...]`
   - `session.py`：`ManagedAcpSession` 接收 `dialect: AcpDialect`，统一执行 `initialize` → `session/resume` → `apply_mode` → `apply_model_and_effort`，并维护 `pending_prompts` steering 引用计数、`submit_prompt`、`set_model`、`cancel`、`close`、`_on_notification`、`_on_request`（拒绝非交互权限请求）。
   - `adapter.py`：`AcpRuntimeAdapter` 接收 `dialect: AcpDialect` + 运行时配置加载/启动命令构造回调，实现完整 `AgentRuntimeAdapter` 协议与 `set_activity_callback`。
3. **`src/conflua/infrastructure/antigravity/`**：
   - `models.py`：仅保留平铺模型分组（`group_flat_models`、`resolve_flat_model_variant`、`parse_models`、`parse_cli_models_output`）。
   - `dialect.py`：`AntigravityDialect`（实现 `AcpDialect`，包含 `permission_launch_options`、`_meta.antigravity.systemPrompt.append`、`thought_level`/`session/set_model`、`agy models` CLI 加载）。
   - `driver.py`：`AntigravityRuntimeAdapter(AcpRuntimeAdapter)` 保持既有构造签名（`command`, `timeout`, `conflua_url`, `permission`, `config_provider`, `rpc_factory`, `on_activity_change`）与 `permission_launch_options` 导出。
   - `interfaces/agy_local.py`：将 `AcpConfigurationError`/`AcpDisconnectedError`/`AcpRejectedError` 导入更新为 `conflua.infrastructure.acp.errors`。

## 实施安排

1. 建立 `infrastructure/runtimes/hosted.py` 与 `infrastructure/acp/{__init__,errors,rpc,models,dialect,session,adapter}.py`。
2. 重构 `infrastructure/antigravity/{models,dialect,driver,dependencies,__init__}.py`，移除重复文件并更新 `interfaces/agy_local.py`。
3. 拆分 `tests/unit/infrastructure/acp/`（测试通用 RPC、ManagedAcpSession steering 计数、中断、权限拒绝、通用 adapter 生命周期）与 `tests/unit/infrastructure/antigravity/`（测试 Antigravity 方言、平铺模型分组、权限映射与既有驱动场景）。
4. 运行检查命令（含 `test_runtime_interfaces.py` 与 `test_multi_runtime_coexistence.py` 回归），填写交付记录后 `@架构` 汇报。

## 检查与风险

- 检查命令：
  - `uv run --locked mypy src tests`
  - `uv run --locked ruff check .`
  - `uv run --locked pytest tests/unit/infrastructure/acp tests/unit/infrastructure/antigravity tests/unit/interfaces/test_runtime_interfaces.py tests/integration/test_multi_runtime_coexistence.py`
- 风险与注意：
  - 注意检查 `tests/unit/infrastructure/antigravity/test_antigravity_driver.py` 中对 `subprocess.run` / `resolve_acp_command` 的 monkeypatch 目标路径，迁移后保持测试清晰且真实覆盖 `AntigravityDialect.load_cli_models`。
  - 确保 `mypy --strict` 全通过，无 `# type: ignore` 滥用。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-multi-runtime-foundation.md`（修订 1）；频道 `seq: 57` 用户授权；执行者：`开发2`（`0SCCFNENW00DE`）；分配编号：`T02-20261129-dev2-01`；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `c47a099`（无前置依赖）。
- 可写回报位置：`docs/task/20261129-multi-runtime-foundation/T02-acp-foundation-and-antigravity-dialect.md` 的「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）回报交付摘要。

## 接收与进展

产品修改前填写接收记录；关键进展、阻塞或方案变化时更新记录。

- 接收：已接收 `T02-20261129-dev2-01`（基线 `c47a099`，严格按 T02 独占文件边界实施，不跨界修改其他任务文件，不执行 `git commit`/`git push`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 10:08:00 | T02-20261129-dev2-01 / 开发2 | 已阅读总计划与 T02 任务文档，核对现有 `infrastructure/antigravity/*` 与 `interfaces/agy_local.py` 引用，正式开始抽离 `hosted.py` 与 `infrastructure/acp/`。 | 本文「接收与进展」 |
| 2026-11-29 11:17:00 | T02-20261129-dev2-01 / 开发2 | 完成 `infrastructure/runtimes/hosted.py`、`infrastructure/acp/` 全部通用底座、`infrastructure/antigravity/` 纯方言瘦身、`interfaces/agy_local.py` 导入切换及 `acp`/`antigravity` 单元测试，全部检查通过，提交 `@架构` 审查。 | 本文「交付与审查」 |

## 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- 交付：已完成 `T02-20261129-dev2-01` 全部实现、测试与自检，满足验收标准 `A02`、`A03`，现提交 `@架构` 审查。
- 实际变更与范围偏差：无范围偏差，全部改动严格控制在 T02 独占文件清单内：
  - 新增 `src/conflua/infrastructure/runtimes/hosted.py`：抽离 `CONFLUA_SYSTEM_PROMPT_APPEND`、`resolve_conflua_mcp_command()`、`build_conflua_mcp_server()`。
  - 新增 `src/conflua/infrastructure/acp/`（`__init__.py`、`errors.py`、`rpc.py`、`models.py`、`dialect.py`、`session.py`、`adapter.py`）：建立完全协议无关的 ACP JSON-RPC 客户端、通用配置/会话/命令模型解析、`AcpOpenState`/`AcpDialect` 协议、`ManagedAcpSession`（含 mid-turn steering 计数、中断、非交互权限拒绝、动态回调）与 `AcpRuntimeAdapter`（完整实现 `AgentRuntimeAdapter` 及 `set_activity_callback`）；已核验 `infrastructure/acp/` 与 `hosted.py` 内零 `"antigravity"` 硬编码。
  - 重构 `src/conflua/infrastructure/antigravity/`：精简 `models.py`（仅保留平铺模型分组与 `agy models` CLI 解析）、新增 `dialect.py`（`permission_launch_options` 与 `AntigravityDialect`）、将 `driver.py` 瘦身为 `AntigravityRuntimeAdapter(AcpRuntimeAdapter)` 薄封装（保持全部既有构造参数与 `permission_launch_options` 导出兼容）、更新 `__init__.py` 导出 `AntigravityDialect`，并删除重复的 `errors.py`、`rpc.py`、`session.py`。
  - 更新 `src/conflua/interfaces/agy_local.py`：将 3 处 ACP 异常导入路径切换至 `conflua.infrastructure.acp.errors`。
  - 新增/更新单测：新增 `tests/unit/infrastructure/acp/{test_hosted.py,test_rpc_and_session.py,test_acp_adapter.py}` 与 `tests/unit/infrastructure/antigravity/test_dialect.py`；更新 `tests/unit/infrastructure/antigravity/test_antigravity_driver.py` 导入与 monkeypatch 路径，移除重复的 `tests/unit/infrastructure/antigravity/test_rpc_and_session.py`。
- 验收：
  - `A02`：`hosted.py` 与 `infrastructure/acp/` 已抽离，经 `Select-String` 扫描无任何 `antigravity` 字样残留；`ManagedAcpSession` 与 `AcpRuntimeAdapter` 通过自定义 `StubDialect` 独立验证。
  - `A03`：`infrastructure/antigravity/` 收敛为纯方言 + 薄封装，既有 `AntigravityRuntimeAdapter`、`create_antigravity_adapter`、`interfaces/agy_local.py`、推理强度、`thought_level`/`session/set_model` 兜底、steering 计数、懒恢复与 `set_activity_callback` 均保持 100% 兼容。
- 版本：基线 `c47a099`；未执行 `git commit` / `git push`。
- 检查与修复：
  - 静态扫描：`Select-String -Path src/conflua/infrastructure/acp/*.py, src/conflua/infrastructure/runtimes/hosted.py -Pattern 'antigravity' -SimpleMatch` 与全仓 `infrastructure\.antigravity\.(errors|rpc|session)` 残留检查均为空（通过）。
  - 类型检查：`uv run --no-sync mypy src tests` -> `Success: no issues found in 293 source files`。
  - 代码规范：`uv run --no-sync ruff check .` -> `All checks passed!`；`uv run --no-sync ruff format --check`（覆盖全部 19 个 T02 Python 文件）-> `19 files already formatted`（首轮 2 处测试超行长已通过 `ruff format` 修正）。
  - 单元与集成测试：`uv run --no-sync pytest tests/unit/infrastructure/acp tests/unit/infrastructure/antigravity tests/unit/interfaces/test_runtime_interfaces.py tests/integration/test_multi_runtime_coexistence.py` -> `34 passed in 6.13s`。
  - 注：当前 Windows 环境因 Conflua 服务正占用 `.venv/Scripts/conflua.exe`，`uv run --locked` 会触发文件锁错误（`os error 32`），故使用已有锁版本环境的 `uv run --no-sync` 执行全部校验。
- 未完成项与风险：无。
