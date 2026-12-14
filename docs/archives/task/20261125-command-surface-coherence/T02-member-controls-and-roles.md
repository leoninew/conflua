# Task / 子任务 T02：成员控制与角色

最后修改时间: 2026-11-25 09:44:47

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261125-command-surface-coherence.md`。
- 权威总计划：`docs/plan/20261125-command-surface-coherence.md`；任务 ID：T02。
- 方案修订：1；直接依赖 T01 的频道路径和错误约定。

## Handoff basis / 交接依据

本任务由当前主会话串行实施，授权来源为用户消息 `0SB3Q0YH002H7`，实际开始条件是 T01 client 路径已落地。

## Goal and acceptance / 目标与验收

- CLI/client 支持 member interrupt、model catalog/update。
- CLI/client 支持 member-role list/create/update/activation/delete，且角色作为全局服务资源可被发现。

## Inputs and eligibility / 输入与可开始条件

HTTP 路由位于 `rooms/routes.py` 和 `member_roles/routes.py`；DTO 为 `members.py`、`session_models.py`、`member_roles.py`。依赖 T01 的 `channel_id` 明确要求。

## Scope and files / 范围与文件

- 修改 `client.py`、`cmds/member.py`、新增 `cmds/member_role.py`、CLI 注册及测试。
- 不改变成员后端模型和 Codex driver，不处理 attach/reconnect。

## Technical decisions / 局部技术设计

- model 更新请求始终发送后端要求的 `sessionId` 和完整模型值。
- role activation 使用 `{isActive}`，角色 CRUD 使用 `{name,prompt,isActive}`。
- 成员 interrupt 是显式写操作，不自动重试；状态由服务返回 `interrupted` 或 `not_running`。

## Implementation outline / 实施安排

1. 增加 client 方法和全局 role path。
2. 增加成员与角色 Click 命令。
3. 补命令发现、路径和 body 测试。

## Checks and delivery / 检查与交付

运行相关 client/CLI 测试、Ruff 和 mypy；结果回填最终 Verification。

## Risks / 风险

role 删除可能被已有成员引用，沿用服务端错误；model 更新未知结果不得盲目重试。

## Reception and progress / 接收与进展

待 T01 完成后由主会话填写。

## Delivery and review / 交付与审查

交付时间：2026-11-25 09:39；执行者：当前主会话；分配编号：`command-surface-T02-01`；方案修订：1。

- 实际变更：新增 member interrupt/model/model-update client 与 CLI；新增全局 `member-role` CLI 及 role CRUD/activation client；MCP 暴露对应工具并将角色标为 unscoped。
- 验收结果：A04 成员控制与角色部分通过；model update 保留 `sessionId` 绑定，未知结果沿用 client 写入未知语义，不自动重试。
- 检查：MCP 目录和作用域断言、全量 518 项单元测试、mypy、Ruff、format 均通过。
- 范围偏差：无；后端模型和 Codex driver 未修改。
