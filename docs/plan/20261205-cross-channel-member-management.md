# Plan / 计划：解除跨频道成员管理与能力发现的调用者入频拦截

最后修改时间: 2026-12-05 09:02:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 的消息 `seq:5` 授权记录任务并推进实现闭环。当前工作区基线：`51cf6ff`。

## Intent basis / 意图依据

- [意图](../intent/20261205-cross-channel-member-management.md) A01–A04；频道 `0SEAGZ6R8008V` 消息 `seq:5`。

## Technical decisions / 技术设计与决策

1. **HTTP 依赖层拆分为「协作作用域（校验入频）」与「管理作用域（不校验入频）」**：
   - 在 `src/conflua/interfaces/http/persistence.py` 中抽取不执行 `validate_caller` 的基础依赖：
     - `get_request_management_scope(request: Request) -> RepositoryScope[Repositories]` -> `RequestManagementScopeDependency`
     - `get_independent_management_scope(connection: HTTPConnection) -> RepositoryScope[Repositories]` -> `IndependentManagementScopeDependency`
     - `get_request_management_room_id` / `RequestManagementRoomIdDependency` 与 `get_independent_management_room_id` / `IndependentManagementRoomIdDependency`（复用 `resolve_channel_room_id`，不重复查询逻辑）。
   - 原 `get_request_scope` 与 `get_independent_scope` 复用上述管理作用域函数并调用 `validate_caller(...)`，保持 `RequestScopeDependency`、`IndependentScopeDependency`、`RequestRoomIdDependency`、`IndependentRoomIdDependency` 的既有签名与入频校验语义不变。
2. **精准切换管理与发现端点的依赖注入**：
   - `src/conflua/interfaces/http/members/dependencies.py`：
     - `get_member_service` 改用 `IndependentManagementScopeDependency`
     - `get_member_group_service` 改用 `RequestManagementScopeDependency`
   - `src/conflua/interfaces/http/rooms/dependencies.py`：
     - 新增 `get_management_room_queries` / `ManagementRoomQueriesDependency`（基于 `RequestManagementScopeDependency` 构造 `RoomReader`），专供管理查询 `get_member_tree` 使用，避免因注入 `RoomQueriesDependency` 间接拉起 `RequestScopeDependency` 触发 `validate_caller`。
   - `src/conflua/interfaces/http/members/routes.py`：
     - 管理类端点（`list_sessions`、`get_member_tree`、`create_member_group`、`update_member_group`、`delete_member_group`、`add_member`、`create_member`、`update_member`、`interrupt_member`、`resume_member`、`get_member_models`、`update_member_model`、`delete_member`、`remove_member`、`bind_member`、`unbind_member`）切换为 `IndependentManagementRoomIdDependency` / `RequestManagementRoomIdDependency` / `ManagementRoomQueriesDependency`。
     - 成员运行时端点（`get_session_member`、`get_catalog`、`query_context`、`publish_message`、`get_publication`）保持 `RequestRoomIdDependency` 不变。
   - `src/conflua/interfaces/http/capabilities/dependencies.py` 与 `capabilities/routes.py`：
     - `get_capability_service` 切换为 `IndependentManagementScopeDependency`，`list_skills` 与 `list_mcp_servers` 切换为 `IndependentManagementRoomIdDependency`，允许跨频道发现技能与 MCP 目录。
3. **错误文案修正**：
   - `src/conflua/domain/rooms/members.py:43` 的 `session_member` 异常消息改为 `"当前会话尚未加入此频道"`。
4. **测试策略（遵循 `tests/README.md`）**：
   - 在 `tests/unit/interfaces/` 新增单元测试，直接对 `persistence.py` 与路由依赖装配进行验证：
     - 携带未加入目标频道的 `X-Conflua-Session-Id` 解析 `RequestManagementScopeDependency` / `IndependentManagementScopeDependency` / `ManagementRoomQueriesDependency` / `MemberService` / `CapabilityService` 时正常解析目标房间与频道，不触发 `session_not_joined`。
     - 携带已加入目标频道的 `X-Conflua-Session-Id` 解析 `RequestScopeDependency` / `IndependentScopeDependency` 时正常填充 `state.caller_member_id`。
     - 不使用 `TestClient`、HTTP/CLI/MCP 驱动或否定性错误断言。

## Implementation steps / 实施步骤

1. 更新 `src/conflua/domain/rooms/members.py` 错误文案。
2. 更新 `src/conflua/interfaces/http/persistence.py`、`rooms/dependencies.py`、`members/dependencies.py`、`members/routes.py`、`capabilities/dependencies.py`、`capabilities/routes.py`。
3. 新增单元测试文件 `tests/unit/interfaces/test_http_caller_validation.py`。
4. 运行后台与前端检查及测试（`mypy`、`ruff`、`pytest`），并生成 `docs/verification/20261205-cross-channel-member-management.md` 完成闭环。

## Tasks and coordination / 子任务与协调

小变更在本计划记录实施与验证安排。

- 方案修订、权威协调根与主责：`D:/SourceCodes/mywork/conflua`，主责：高级开发（`0SEAH776803K0`）。
- 阶段授权：频道 `0SEAGZ6R8008V` 消息 `seq:5` 授权单人闭环实施。
- 频道任务登记（频道 `0SEAGZ6R8008V`）：见频道任务 `T1`（引用本计划与意图路径）。

## Checks and review / 检查与审查记录

2026-12-05，高级开发（`0SEAH776803K0`）在工作区 `D:\SourceCodes\mywork\conflua`（基线 `51cf6ff`）完成实施与回归验收，详见[验证记录](../verification/20261205-cross-channel-member-management.md)。

- 门禁检查：`mypy src tests`（338 文件）、`mypy migrations`（8 文件）、`ruff check .`、`ruff format --check .`（770 文件）、`pytest`（793 项）与 `git diff --check` 全部通过；未改动 `web/`，未运行前端检查。
- 遗留说明：运行中的 Conflua 服务需重启以加载新版后端依赖逻辑；未执行 Git 提交。
