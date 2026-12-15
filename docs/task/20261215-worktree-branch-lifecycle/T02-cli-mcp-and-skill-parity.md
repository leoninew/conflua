# Task / 子任务 T02：cli-mcp-and-skill-parity

最后修改时间: 2026-12-15 21:15:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-worktree-branch-lifecycle.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-worktree-branch-lifecycle.md`（任务 `T02`，方案修订 `r1`，对应频道任务 `T2`=`0SHPPEDRR03XR`）
- 交付与验收：完成 Python 客户端、CLI、本机 `worktree` 辅助命令、MCP 工具暴露与注解以及 Conflua Skill 文档的全端同步透传，补齐接口单元测试（验收归属：`A06`、`A07`）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（需待 `T01` 验收通过，以复用其落地的 `normalize_worktree_base_branch`、`GitWorktrees.resolve_base` 与 HTTP 路由契约）。
  - **可写文件范围**（严禁修改 `web/`、`migrations/` 及 `T01` 已验收的核心后端服务）：
    - `src/conflua/interfaces/_client_rooms.py`
    - `src/conflua/interfaces/cmds/channel.py`
    - `src/conflua/interfaces/cmds/room.py`
    - `src/conflua/interfaces/cmds/worktree.py`
    - `src/conflua/interfaces/worktree_local.py`
    - `src/conflua/interfaces/mcp.py`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - 接口测试：`tests/unit/interfaces/test_worktree_local.py`、`tests/unit/interfaces/test_runtime_interfaces.py`、`tests/unit/interfaces/test_http_caller_validation.py`（及新增 `tests/unit/interfaces/test_channel_worktree_interfaces.py`）
  - **共享契约约束**：所有请求/查询参数名、默认值和超时档位严格对齐总计划第 3、4 节；严禁破坏现有 `channel_create` / `channel_delete` 的默认参数向后兼容性。
- 技术方案与检查：
  1. **`ConfluaClient`（`_client_rooms.py`）**：
     - 新增 `room_worktree_context(room_id: str) -> ApiResult`（`GET /api/room/{room_id}/worktree-context`）；
     - 新增 `channel_worktree_removal_preview(channel_id: str) -> ApiResult`（`GET /api/channel/{channel_id}/worktree-removal-preview`）；
     - `channel_create(..., base_branch: str | None = None)`：非空时在请求体附带 `"baseBranch"`；更新 docstring 说明基准分支语义；
     - `channel_delete(channel_id: str, close_session: bool = True, remove_worktree: bool = False, delete_branch: bool = False, force_delete_branch: bool = False)`：按需透传 query 参数（仅在非默认值时附带或显式传 `"true"`/`"false"`，保持既有 `close_session=False` 断言兼容），当 `close_session or remove_worktree` 时使用 `HttpTimeoutProfile.BATCH_RUNTIME`；更新 docstring 说明 `worktreeCleanupFailure` 恢复规则。
  2. **CLI 命令**：
     - `cmds/channel.py`：
       - `channel create` 新增 `--base-branch` 选项（默认 `None`）；
       - `channel delete` 新增 `--remove-worktree/--no-remove-worktree`（默认 `False`）、`--delete-branch/--no-delete-branch`（默认 `False`）、`--force-delete-branch`（flag，默认 `False`）；
       - 新增 `channel worktree-preview <channel_id>` 只读命令；
     - `cmds/room.py`：新增 `room worktree-context <room_id>` 只读命令；
     - `cmds/worktree.py` & `worktree_local.py`：`conflua worktree create` 新增可选 `--base-branch` 选项，接入 `normalize_worktree_base_branch` 与 `resolve_base`，返回体补充 `baseBranch` 字段（离线命令仍不连接服务端）。
  3. **MCP 工具（`mcp.py`）**：
     - 将 `room_worktree_context`、`channel_worktree_removal_preview` 加入 `READ_TOOLS`、`UNSCOPED_TOOLS`、`_STRICT_TOOLS`；
     - 确认 `channel_create`（含 `base_branch`）与 `channel_delete`（含 `remove_worktree`/`delete_branch`/`force_delete_branch`）经 `_tool_handler` 自动暴露完整 JSON Schema 且通过参数严格校验；
     - 更新 `_SERVER_INSTRUCTIONS`（如简明补充 `channel_delete` 清理与 `worktreeCleanupFailure` 提示，注意不破坏现有简洁长度）。
  4. **Skill 文档同步（`plugins/conflua/skills/conflua/SKILL.md`）**：
     - 补充 `channel_create(..., base_branch=...)`、`room_worktree_context`、`channel_worktree_removal_preview`、`channel_delete(..., remove_worktree=..., delete_branch=..., force_delete_branch=...)` 与 `conflua worktree create --base-branch` 用法；
     - 在“部分失败与未知结果统一规则”中补充 `channel_delete_partial` 下 `worktreeCleanupFailure` 核对规则（不重复删除，按返回路径与分支人工处理）。
  5. **检查入口**：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/interfaces/test_worktree_local.py tests/unit/interfaces/test_runtime_interfaces.py tests/unit/interfaces/test_http_caller_validation.py scripts/test_agent.py`
     - `uv run --locked --no-sync pytest tests/unit`
  6. **风险提示**：
     - 注意 `test_runtime_interfaces.py` 与 `scripts/test_agent.py` 可能对 MCP 工具集合、annotations 或 Skill 校验有严格断言，需跑通并同步更新测试断言；
     - 本任务不主动覆盖本机外部插件目录（留待 `T4` 整体验证阶段统一运行 `scripts/refresh_plugin.py`）。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-worktree-branch-lifecycle.md`（`r1`），频道任务 `T2`（`0SHPPEDRR03XR`），分配编号 `A01-T02`，执行者 `后端开发`（`0SHPQM4GM00BH`），授权依据频道 `0SHPEDF7G00FC` `seq: 9`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215-branch`，基线 `8b5c02f` + 已验收的 `T01` 工作区变更（`A01-T01`）
- 回报位置与渠道：写入本文档「进展与交付」章节，并在频道 `0SHPEDF7G00FC` 定向回报主责 `产品`（`0SHPEG7EM02CG`）
- 接收记录：2026-12-15 21:12:00，由 `后端开发`（`0SHPQM4GM00BH`）接收 `A01-T02`（频道任务 `T2`=`0SHPPEDRR03XR` 已设为 `in_progress`，工作区 `D:/SourceCodes/mywork/conflua-1215-branch`，基线 `8b5c02f` + 已验收 `T01`/`T03`），开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T02` 全部客户端、CLI、本机 worktree、MCP 与 Skill 同步透传及单测验证，无阻塞，提交主责验收（未执行 `git commit`，未改动 `web/`、`migrations/`、核心后端文件及外部已安装插件目录）。
- 交付：
  - **`ConfluaClient`（`src/conflua/interfaces/_client_rooms.py`）**：
    - 新增 `room_worktree_context(room_id)`（`GET /api/room/{room_id}/worktree-context`，`RUNTIME` 超时）与 `channel_worktree_removal_preview(channel_id)`（`GET /api/channel/{channel_id}/worktree-removal-preview`，`RUNTIME` 超时）；
    - 扩展 `channel_create(..., base_branch: str | None = None)`（非空时在 body 附带 `"baseBranch"`，保持默认向后兼容）；
    - 扩展 `channel_delete(channel_id, close_session=True, remove_worktree=False, delete_branch=False, force_delete_branch=False)`（按需附带 query 参数，`close_session or remove_worktree` 时走 `BATCH_RUNTIME` 超时，更新 docstring 覆盖 `worktreeCleanupFailure` 恢复规则）。
  - **CLI 与本机 Worktree 命令**：
    - `src/conflua/interfaces/cmds/channel.py`：`channel create` 新增 `--base-branch`；`channel delete` 新增 `--remove-worktree/--no-remove-worktree`、`--delete-branch/--no-delete-branch`、`--force-delete-branch`；新增 `channel worktree-preview <channel_id>`；
    - `src/conflua/interfaces/cmds/room.py`：新增 `room worktree-context <room_id>`；
    - `src/conflua/interfaces/cmds/worktree.py` & `src/conflua/interfaces/worktree_local.py`：`worktree create` 新增可选 `--base-branch`，接入 `normalize_worktree_base_branch` 与 `resolve_base`，返回体补充 `baseBranch`（离线命令不连服务）。
  - **MCP 工具注册（`src/conflua/interfaces/mcp.py`）**：
    - 将 `room_worktree_context` 与 `channel_worktree_removal_preview` 加入 `READ_TOOLS`、`UNSCOPED_TOOLS`、`_STRICT_TOOLS`（只读、非破坏、幂等、非开放世界注解）；
    - 核验 `channel_create`（含 `base_branch`）与 `channel_delete`（含 `remove_worktree` / `delete_branch` / `force_delete_branch`）完整暴露参数 Schema 且通过严格参数校验；
    - 精炼更新 `_SERVER_INSTRUCTIONS` 补充预检、二次确认及 `worktreeCleanupFailure` 提示。
  - **Skill 文档（`plugins/conflua/skills/conflua/SKILL.md`）**：
    - 补充 `room_worktree_context`、`channel_create(..., base_branch=...)`、`conflua worktree create --base-branch`、`channel_worktree_removal_preview`、`channel_delete` 清理参数及 `channel_delete_partial` 下 `worktreeCleanupFailure` 核对恢复规则。
  - **接口单元测试（A06、A07）**：
    - 更新 `tests/unit/interfaces/test_worktree_local.py`（覆盖 `resolve_base`、`baseBranch`、非法/缺失引用与 CLI `--base-branch`、客户端 `baseBranch`）；
    - 新增 `tests/unit/interfaces/test_channel_worktree_interfaces.py`（覆盖 `ConfluaClient`、CLI `channel`/`room` 命令与 MCP Schema/注解/严格校验/请求转发）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1215-branch`（基线 `8b5c02f` + 已验收 `T01`/`T03` + 本次 `T02` 未提交变更，全部修改严格位于 `T02` 可写清单内）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 451 source files`
  - `uv run --locked --no-sync ruff check .` → `All checks passed!`
  - `uv run --locked --no-sync ruff format --check .` → `1050 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` → `1180 passed in 30.32s`
  - `git diff --check`（`T02` 路径）→ 退出码 0，无空白/换行问题
- 风险与未完成项：
  - 无阻塞项；本机外部已安装插件目录未主动覆盖，留待 `T4` 整体验证阶段统一执行 `scripts/refresh_plugin.py`。
