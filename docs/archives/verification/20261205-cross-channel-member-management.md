# Verification / 验证：解除跨频道成员管理与能力发现的调用者入频拦截

最后修改时间: 2026-12-05 09:05:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:5` 授权记录任务并推进实现闭环。

## Scope and integration / 范围与集成

- 与 [意图](../intent/20261205-cross-channel-member-management.md) 及 [计划](../plan/20261205-cross-channel-member-management.md) 完全对齐，无范围外改动。
- 实际变更文件：
  - `src/conflua/domain/rooms/members.py`：更新 `session_member` 的 `session_not_joined` 错误文案为 `"当前会话尚未加入此频道"`。
  - `src/conflua/interfaces/http/persistence.py`：拆出 `RequestManagementScopeDependency`、`IndependentManagementScopeDependency`、`RequestManagementRoomIdDependency`、`IndependentManagementRoomIdDependency`，共用 `_resolve_path_room_id`，并保留原协作作用域依赖对 `validate_caller` 的调用。
  - `src/conflua/interfaces/http/rooms/dependencies.py`：新增 `ManagementRoomQueriesDependency`。
  - `src/conflua/interfaces/http/members/dependencies.py`、`src/conflua/interfaces/http/members/routes.py`：将成员管理、分组管理、候选会话与成员树查询切换为管理作用域依赖；成员运行时端点（`get_session_member`、`get_catalog`、`query_context`、`publish_message`、`get_publication`）保持 `RequestRoomIdDependency`。
  - `src/conflua/interfaces/http/capabilities/dependencies.py`、`src/conflua/interfaces/http/capabilities/routes.py`：将 `list_skills` 与 `list_mcp_servers` 切换为管理作用域依赖。
  - `tests/unit/interfaces/test_http_caller_validation.py`：新增 3 条单元测试验证管理依赖放行未入频 `X-Conflua-Session-Id`、协作依赖解析已入频 `caller_member_id`，以及路由依赖注入接线矩阵。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_management_dependencies_allow_unjoined_session_headers` 与 `test_management_and_collaboration_routes_wire_expected_caller_scopes` 验证全部 18 个成员/能力管理路由均未挂载 `validate_caller` 依赖，可带其他频道 `X-Conflua-Session-Id` 正常解析目标 `room_id` 与成员树。 |
| A02 | 通过 | `test_collaboration_dependencies_resolve_joined_caller_member_id` 与路由接线测试验证 `get_session_member`、`get_catalog`、`query_context`、`publish_message`、`get_publication`、`create_message`、`create_task` 仍挂载 `get_request_scope` / `get_independent_scope` 并写入 `request.state.caller_member_id`；`src/conflua/domain/rooms/members.py:43` 已更新为 `"当前会话尚未加入此频道"`。 |
| A03 | 通过 | `src/conflua/application/members/service.py` 未修改 `_validate_session_directory`；现有 `tests/unit/application/test_member_binding.py`（25 项）全量通过。 |
| A04 | 通过 | 见下方检查结果；后端 `mypy`、`ruff` 与 `pytest`（793 项）全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（0 issues，检查 338 个源文件） |
| `uv run --locked --no-sync mypy migrations` | 通过（0 issues，检查 8 个源文件） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（770 files already formatted） |
| `uv run --locked --no-sync pytest` | 通过（793 passed in 5.86s，含新增 `test_http_caller_validation.py` 3 项） |
| `git diff --check` | 通过（无空白/行尾错误） |
| 前端检查与测试（`web/`） | 未运行（本次变更不涉及 `web/` 与前端构建） |

## Risks and conclusion / 风险与结论

- 符合预期，可交付。
- **部署提示**：运行中的 Conflua 服务进程需重启或重新加载后，新路由依赖边界才会对当前正在使用的桌面/Web API 生效；此外本次仅针对跨频道管理鉴权边界放行，跨 worktree 目录绑定已有会话仍受 `_validate_session_directory` 约束（需通过 `member_add(kind="new")` 在新 worktree 目录新建会话）。
- 建议提交信息：`fix(http): allow cross-channel member and capability management`
