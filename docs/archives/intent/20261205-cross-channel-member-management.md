# Intent / 意图：解除跨频道成员管理与能力发现的调用者入频拦截

最后修改时间: 2026-12-05 09:02:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 的消息 `seq:5` 授权记录任务并推进实现闭环。

## Background and goals / 背景与目标

- 当前 Conflua 在 [persistence.py](../../src/conflua/interfaces/http/persistence.py) 将 `validate_caller` 绑定到几乎所有 `/api/channel/{channel_id}/*` 路由的公共作用域依赖中。当已加入某频道的 Agent 会话通过 MCP 或 CLI（请求头自动携带 `X-Conflua-Session-Id`）向另一个新建或尚未加入的频道调用 `member_add`、`member_create`、`member_sessions`、`member_tree` 等接口时，会被 `session_member` 以 `404 session_not_joined` 拦截。
- 同时，`session_not_joined` 的错误文案仍写死为 `"该 Codex 会话尚未加入此频道"`，与多运行时（Antigravity / Grok / Claude Code / Codex）实际情况不符。
- 本轮目标是分层收敛 `validate_caller` 的适用边界：放开跨频道成员管理、分组管理、会话候选与能力发现端点的调用者入频校验，保留以频道成员身份执行协同操作的端点校验，并保持 `session.cwd == channel.working_path` 的目录一致性不变量。

## Scope / 范围

- **HTTP 依赖层解耦**：在 `src/conflua/interfaces/http/` 区分「需校验调用者已加入目标频道的协作作用域」与「频道管理与能力发现作用域」。
  - 放开跨频道调用：`member_sessions`、`member_tree`、`member_group_create/update/delete`、`member_add`、`member_create`、`member_update`、`member_interrupt`、`member_resume`、`member_model`、`member_model_update`、`member_delete`、`member_remove`、`member_bind`、`member_unbind`、`channel_skills`、`member_mcp`。
  - 保留调用者入频校验：`member/{id}/catalog`、`member/{id}/context`、`member/{id}/message`、`member/{id}/publication`、`session/{id}/member`、任务接口（含 `created_by_member_id` 解析）、消息/队列/图片/事件流/终端流与频道快照/清空接口。
- **错误文案修正**：将 `src/conflua/domain/rooms/members.py` 中 `session_not_joined` 错误消息由 `"该 Codex 会话尚未加入此频道"` 更新为 `"当前会话尚未加入此频道"`。
- **不变量保留与不在范围**：
  - 严格保留 `MemberService._validate_session_directory` 的 `session.cwd == channel.working_path` 校验（不放开跨目录 worktree 绑定旧会话）。
  - 不修改 `ConfluaClient` 携带 `X-Conflua-Session-Id` 的传输逻辑，不修改数据库 Schema，不改变前端 UI 或发布流程。

## Acceptance criteria / 验收标准

- A01：带有未加入目标频道 `X-Conflua-Session-Id` 的请求可以正常解析管理作用域并完成目标频道的成员树查询、成员/分组管理与会话管理依赖注入，不再触发 `session_not_joined`。
- A02：带有未加入目标频道 `X-Conflua-Session-Id` 的请求访问协作作用域依赖（如消息、上下文、任务等）时仍触发 `validate_caller` 并抛出 `session_not_joined`，且错误消息为 `"当前会话尚未加入此频道"`；已加入频道的会话可正常解析 `caller_member_id`。
- A03：`MemberService` 在绑定已有会话（`add_member(existing)` / `bind`）时继续强制校验 `session.cwd == channel.working_path`。
- A04：通过 `make check`（`mypy`、`ruff` 等项目质量门禁）和后端单元测试（符合 `tests/README.md` 准入原则）。

## Workload and decomposition / 工作量与拆分

- 变更集中在 `src/conflua/interfaces/http/` 的依赖装配、`src/conflua/domain/rooms/members.py` 一行错误文案及对应单元测试，工作量有限，采用单一计划闭环推进，不拆分子任务文档。

## Questions and decisions / 未决问题与决定

- **2026-12-05（频道 `0SEAGZ6R8008V` `seq:3`–`seq:5`）**：用户确认在保持工作目录隔离（不解除 `_validate_session_directory`）的前提下，解除跨频道成员管理与能力发现的 `session_not_joined` 拦截，并授权单人闭环实施与验证。

## Risks and review / 风险与审查记录

- **测试准入边界**：遵循 [tests/README.md](../../tests/README.md)，禁止使用 `TestClient` 或构造非法输入断言错误响应，单元测试直接针对 HTTP 依赖装配函数和领域/应用层正向路径编写局部替身用例。
