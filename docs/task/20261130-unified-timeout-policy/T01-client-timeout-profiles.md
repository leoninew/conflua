# Task / 子任务 T01：后端客户端超时分档、`ConfluaClient` 与 CLI 方案 B

最后修改时间: 2026-11-30 22:40:23

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-unified-timeout-policy.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-unified-timeout-policy.md`；任务 ID：`T01`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A01`。
- 交付结果：
  1. 新增 `src/conflua/interfaces/timeouts.py` 作为客户端 HTTP 超时分档的唯一权威模块：`HttpTimeoutProfile`（`FAST = 15.0`、`RUNTIME = 60.0`、`BATCH_RUNTIME = 120.0`）与 `resolve_http_timeout(profile, override)`。
  2. 升级 `ConfluaClient`（`src/conflua/interfaces/client.py`）：
     - `timeout: float | None = None`（`None` 表示未显式指定，按每个方法声明的 `timeout_profile` 取默认分档；显式传有限正数时按**方案 B**覆盖全部请求的超时）。
     - 移除 `preferences_apply_codex_proxy` 的单点硬编码 `65.0`，全部 HTTP 方法（含 `request` 与 `request_multipart`）均通过 `timeout_profile` 归属正确分档。
  3. 升级 `src/conflua/interfaces/cli.py`：`--timeout`（`CONFLUA_HTTP_TIMEOUT`）默认值改为 `None`，更新 help 说明（未指定时按操作类型自动分档 `15s/60s/120s`，显式指定时覆盖单次请求超时）。
  4. 补齐并更新单测（含分档表覆盖测试与方案 B 显式覆盖测试），通过静态检查与定向测试。

## Scope and files / 范围与文件

- **允许修改范围**（严格禁止修改 `T02` 文件 `infrastructure/*`、`T03` 文件 `web/` 及用户未提交的 `bootstrap/desktop.py`、`tests/unit/bootstrap/test_desktop.py`）：
  - `src/conflua/interfaces/timeouts.py`（新增）
  - `src/conflua/interfaces/client.py`
  - `src/conflua/interfaces/cli.py`
  - `tests/unit/interfaces/test_cli_client.py`
  - `tests/unit/interfaces/test_timeouts.py`（新增）
- **非目标**：不修改 `infrastructure/`、`bootstrap/`、`web/`；不执行 `git commit`/`git push`。

## Inputs / 输入

- 前置任务：无。
- 须严格遵守总计划三档基准（`15.0 / 60.0 / 120.0`）与方案 B 覆盖规则。

## Technical decisions / 局部技术设计

1. **`src/conflua/interfaces/timeouts.py`**：
   ```python
   class HttpTimeoutProfile(StrEnum):
       FAST = "fast"
       RUNTIME = "runtime"
       BATCH_RUNTIME = "batch_runtime"


   HTTP_TIMEOUT_SECONDS: Final[dict[HttpTimeoutProfile, float]] = {
       HttpTimeoutProfile.FAST: 15.0,
       HttpTimeoutProfile.RUNTIME: 60.0,
       HttpTimeoutProfile.BATCH_RUNTIME: 120.0,
   }


   def resolve_http_timeout(profile: HttpTimeoutProfile, override: float | None = None) -> float:
       return HTTP_TIMEOUT_SECONDS[profile] if override is None else override
   ```
2. **`ConfluaClient` 全部方法分档映射**：
   - **`FAST` (`15.0s`)**（`request` 默认值）：`preferences_get`、`preferences_update`、`room_list`、`room_create`、`room_update`、`channel_list`、`channel_get`、`channel_update`、`channel_delete`、`channel_snapshot`、`channel_metadata`、`channel_activity`、`channel_events`、`channel_create(use_worktree=False)`（含 `issue-id`）、`channel_archive(close_session=False)`、`room_delete(close_session=False)`、`member_list`、`member_tree`、`member_group_create`、`member_group_update`、`member_group_delete(close_session=False)`、`session_bindings`、`member_create`、`member_add(session=None)`、`member_unbind`、`member_update(session_name=None)`、`member_delete`、`member_remove(close_session=False)`、`member_catalog`、`member_context`、`message_list`、`message_updates`、`message_get`、`message_publish`、`message_publication_get`、`queue_list`、`queue_delete`、`queue_clear(clear_codex=False)`、`delivery_list`、`delivery_get`、`image_read`。
   - **`RUNTIME` (`60.0s`)**：`preferences_apply_codex_proxy`、`channel_skills`、`member_mcp`、`channel_create(use_worktree=True)`（创建频道 POST 请求）、`channel_clear`、`member_sessions`、`session_create`、`session_get`、`session_models`、`session_rename`、`session_close`、`member_add(session!=None)`、`member_bind`、`member_update(session_name!=None)`、`member_remove(close_session=True)`、`member_interrupt`、`member_resume`、`member_model`、`member_model_update`、`queue_clear(clear_codex=True)`、`image_upload`。
   - **`BATCH_RUNTIME` (`120.0s`)**：`member_group_delete(close_session=True)`、`channel_archive(close_session=True)`、`room_delete(close_session=True)`。
3. **方案 B 实现要点**：
   - `ConfluaClient.__init__(..., timeout: float | None = None, ...)`：当 `timeout is not None` 时继续校验 `math.isfinite(timeout) and timeout > 0`；`for_session` / `for_channel` 原样保留 `self.timeout`。
   - `_request_encoded` 使用 `effective_timeout = resolve_http_timeout(timeout_profile, self.timeout)`（如果调用点额外传了显式 `timeout` 参数则优先，但正常所有业务方法仅传 `timeout_profile` 不再硬编码数字）。
   - `cli.py` 的 `--timeout`：`default=None`、`show_default=False`（help 写明默认自动分档 `15s/60s/120s`）；校验保持 `FloatRange(min=0, min_open=True)`。

## Implementation outline / 实施安排

1. 新增 `src/conflua/interfaces/timeouts.py`。
2. 重构 `src/conflua/interfaces/client.py` 与 `src/conflua/interfaces/cli.py` 接入分档与方案 B。
3. 更新 `tests/unit/interfaces/test_cli_client.py` 并新增 `tests/unit/interfaces/test_timeouts.py` 验证所有代表性方法分档、动态分档条件（如 `close_session`、`use_worktree`、`session_name`、`clear_codex`）及 CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` 显式覆盖（放大与缩小）行为。
4. 运行静态检查与定向测试，填写交付记录并 `@架构` 汇报。

## Checks and risks / 检查与风险

- 检查命令（Windows 统一 `--no-sync`）：
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_timeouts.py tests/unit/interfaces/test_cli_client.py tests/unit/interfaces/test_mcp_catalog.py`
- 风险注意：不要修改 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-unified-timeout-policy.md`（修订 1）；用户频道 `seq: 43` 授权 Verification 修复；当前有效分配编号 `UTP-20261130-T01-02`（修复 `T04-01` 全量 pytest 捕获的 `tests/unit/interfaces/test_runtime_interfaces.py:541` 旧 `timeout >= 65.0` 断言，对齐方案 B）；执行者：`开发-Codex-1（0SCW4B08M0190）`。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `6af78f0`；无前置依赖。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报交付摘要（接收无需单独发空消息）。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：开发-Codex-1（0SCW4B08M0190）接收 `UTP-20261130-T01-01`（修订 `1`）。用户频道 `seq: 43` 授权 Implementation，架构在 `seq: 45` 派发任务。工作区 `d:/sourcecodes/mywork/conflua`，Git 基线 `6af78f0`，无前置依赖。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 22:21:08 +08:00 | `UTP-20261130-T01-01` / 开发-Codex-1 | 已核对意图、总计划、任务文档和实施范围。按方案 B 实施客户端和 CLI 超时分档并验证。 | 频道 `0SCW24SD8000D` `seq: 43`、`seq: 45`，Git 基线 `6af78f0`。 |
| 2026-11-30 22:26:33 +08:00 | `UTP-20261130-T01-01` / 开发-Codex-1 | 客户端、CLI 与测试已完成，四项检查均通过。 | 见本文「交付与审查」。 |
| 2026-11-30 22:37:14 +08:00 | `UTP-20261130-T01-02` / 开发-Codex-1（0SCW4B08M0190） | 已接收修订 `1` 的验证修复。按方案 B 更新 MCP 测试对显式 `5.0s` 的断言，并覆盖自动 `60.0s` 分档。 | 用户授权 `seq: 43`，架构派发 `seq: 54`，基线 `6af78f0` 加共享工作区快照。前置证据为 `UTP-20261130-T04-01` 全量 pytest 发现的旧断言失败。 |
| 2026-11-30 22:40:23 +08:00 | `UTP-20261130-T01-02` / 开发-Codex-1 | 验证修复完成，全量单测 1082 项通过。 | 见本文 `UTP-20261130-T01-02` 交付记录。 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- 交付：`T01` / `UTP-20261130-T01-01` / 修订 `1`，由开发-Codex-1（0SCW4B08M0190）于 2026-11-30 22:26:33 +08:00 提交工作区交付，待架构审查。前置输入为 Git 基线 `6af78f0` 与频道 `seq: 43` 授权，前置任务为无。
- 实际变更与范围偏差：`interfaces/timeouts.py` 定义 `15.0 / 60.0 / 120.0` 秒三档与解析函数。`client.py` 按任务表选择分档，移除代理应用的 `65.0` 秒特例，保留 `request` 既有的单次 `timeout` 参数优先级。`cli.py` 的 `--timeout` 默认自动分档，帮助文本说明显式覆盖。两处定向测试文件覆盖超时契约，本文示例同步了 Ruff 格式。无产品范围偏差。
- 验收：`A01` 测试在模拟 HTTP opener 上验证全量方法清单、动态条件的正反分支，以及派生客户端对默认值和显式覆盖的透传。带 worktree 创建频道时领号为 `15.0s`、创建为 `60.0s`。图片上传为 `60.0s`，图片读取返回资源 URL。CLI 三档均验证默认值、环境变量缩短和命令行参数放大，MCP 工具目录回归通过。
- 版本：`d:/sourcecodes/mywork/conflua` 工作区，基线 `6af78f0`，未暂存或提交。依次对下列文件执行 `git hash-object -- <路径>` 可复核交付内容。
  - `src/conflua/interfaces/timeouts.py` `96c9b1cc16ac9f13a4d0dc381e1484ffe8252cde`
  - `src/conflua/interfaces/client.py` `e0492ad1e5b4f4dd7b74c1c8352e81f77df6f3ed`
  - `src/conflua/interfaces/cli.py` `59fa462be83481bf4f2c5dc3976e64bef76cf43c`
  - `tests/unit/interfaces/test_cli_client.py` `e57e7c8a7dfde95a5f7bf70a7d77a19862cf2a7b`
  - `tests/unit/interfaces/test_timeouts.py` `3cd24381c15d9cbf882d8cc94b8db9da3f7e3cb0`
- 检查与修复：首轮修复了长行、本文代码块格式和测试中 `Content-Type` 可空值的类型收窄。Windows 下使用 `--no-sync` 复跑通过。
  - `uv run --locked --no-sync ruff check .`：通过。
  - `uv run --locked --no-sync ruff format --check .`：通过，645 个文件已格式化。
  - `uv run --locked --no-sync mypy src tests migrations`：通过，检查 332 个源文件。
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_timeouts.py tests/unit/interfaces/test_cli_client.py tests/unit/interfaces/test_mcp_catalog.py`：267 项通过。
- 未完成项与风险：无 T01 未完成项。显式缩短超时时，写操作超时仍可能返回 `outcome: unknown`，调用方需先核对原操作结果。跨端一致性和全量回归由 `T04` 负责。

### `UTP-20261130-T01-02` 验证修复

- 开发-Codex-1（0SCW4B08M0190）于 2026-11-30 22:40:23 +08:00 交付修订 `1` 的验证修复，待架构审查。依据为 `T04-01` 全量 pytest 的 1 项失败及频道 `seq: 54` 的任务派发消息。
- 变更范围为 `tests/unit/interfaces/test_runtime_interfaces.py` 与本文。`A01` 验收覆盖 MCP `preferences_apply_codex_proxy` 的两种请求超时：显式 `5.0s` 精确覆盖，未指定时使用运行时分档 `60.0s`。新测试使用固定会话来满足 MCP 会话要求，并检查模拟 HTTP opener 收到的超时。
- 工作区基线为 `6af78f0` 加共享工作区快照。测试文件的 `git hash-object` 为 `30ca3733ebbf0996f20bc0c67011c91bfc360ada`。
- Windows 复验全部通过。
  - `uv run --locked --no-sync ruff check .` 通过。
  - `uv run --locked --no-sync ruff format --check .` 通过，645 个文件已格式化。
  - `uv run --locked --no-sync mypy src tests migrations` 通过，检查 332 个源文件。
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_runtime_interfaces.py` 通过，11 项通过。
  - `uv run --locked --no-sync pytest` 通过，默认 `tests/unit` 全量 1082 项通过，0 失败。
- 未完成项与风险均为无。下游 `T04` 终验由架构协调。
