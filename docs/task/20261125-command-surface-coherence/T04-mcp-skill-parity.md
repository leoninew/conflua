# Task / 子任务 T04：MCP、skill 与集成验收

最后修改时间: 2026-11-25 09:44:47

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261125-command-surface-coherence.md`。
- 权威总计划：`docs/plan/20261125-command-surface-coherence.md`；任务 ID：T04。
- 方案修订：1；直接依赖 T01-T03 的方法和稳定错误。

## Handoff basis / 交接依据

本任务由当前主会话串行实施，授权来源为用户消息 `0SB3Q0YH002H7`。

## Goal and acceptance / 目标与验收

- MCP 工具覆盖 client/CLI 纳入范围，且全局角色/模板工具不要求 `channel_id`，频道工具显式要求 `channel_id`。
- skill 与仓库 help 给出命令矩阵和最短完整工作流，明确 publication、queue、delivery、未知结果和 attach/reconnect 非目标。
- 新增/调整测试覆盖工具发现、作用域、schema、前置错误和输出。

## Inputs and eligibility / 输入与可开始条件

依赖 T01-T03 已实现并通过定向检查；共享 MCP 动态 handler 和 skill 文档是本任务唯一写入重点。

## Scope and files / 范围

- 修改 `src/conflua/interfaces/mcp.py`、skill、help、CLI/MCP 单元测试和本轮 SpecFlow 验证记录。
- 不新增后端路由，不实现 Codex attach/reconnect。

## Technical decisions / 局部技术设计

- 对需要自定义参数或 multipart 的工具显式定义 handler；简单同名 client 方法继续动态注册。
- `READ_TOOLS`/`WRITE_TOOLS` 与 annotations 一起维护，破坏性提示覆盖 update/delete/clear/activation。
- MCP 调用仍通过 `ctx` 的 Codex threadId 解析成员身份，保留当前 session 边界。

## Implementation outline / 实施安排

1. 扩展 MCP 工具集合、作用域白名单和自定义 handler。
2. 更新 skill/help 的命令矩阵与错误语义。
3. 增加工具目录和 schema 测试，运行全量检查。

## Checks and delivery / 检查与交付

运行 `pytest -q`、mypy、Ruff、format check、`git diff --check`，并记录未运行的真实图片/daemon E2E。

## Risks / 风险

MCP SDK 版本可能限制 multipart schema；图片工具采用路径字符串上传并只返回 JSON 元数据。

## Reception and progress / 接收与进展

待 T01-T03 完成后由主会话填写。

## Delivery and review / 交付与审查

交付时间：2026-11-25 09:44；执行者：当前主会话；分配编号：`command-surface-T04-01`；方案修订：1。

- 实际变更：扩展 MCP read/write 工具目录、频道作用域与全局 role 白名单、破坏性/幂等/open-world 注解；更新 Conflua skill 与 `help/content/guide/agents.md` 的命令矩阵和完整工作流。
- 验收结果：A02、A06、A07 通过；MCP 工具目录测试覆盖新增工具，skill 明确 publication_id、queue/delivery、未知结果和 attach/reconnect 非目标。
- 检查：MCP catalog 定向测试与全量 518 项单元测试通过；mypy 191 files、Ruff check、format check、`git diff --check` 通过。
- 范围偏差：外部用户级 skill 缓存文件按请求同步更新，不属于仓库 Git diff；未创建分支或提交。
