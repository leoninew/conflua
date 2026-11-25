# Task / 子任务 T04：MCP 与 skill 的创建工作流

最后修改时间: 2026-11-25 00:41:29

## 审查状态

Accepted

## 父任务与权威记录

- 总意图：[20261124-codex-session-creation](../../intent/20261124-codex-session-creation.md)。
- 权威总计划：[20261124-codex-session-creation](../../plan/20261124-codex-session-creation.md)；任务 ID：T04。
- 方案修订：1。

## 交接依据

- 分配编号：`T04-20261125-main-01`。
- 执行者：主责会话（`0SAZC617G03KV`）。
- 接收时间：2026-11-25 00:22:14；方案修订：1。
- 前置版本：`T02-20261125-main-01`、`T03-20261125-main-01` accepted；用户授权来源为消息 `0SAZJ4VH000PZ`（seq 673）。

## 目标与验收

- 增加显式 `room_id`、`channel_id`、cwd、model、name 和 topic 参数的 MCP 创建并入会工具；覆盖 A05。
- 更新 Conflua skill，让模型能按最短流程创建副手、读取返回身份、处理加入失败和未知结果。
- MCP 调用者的当前 thread 只作为调用身份/服务上下文，不得被误认为新建 session；新 session 的 session ID 必须来自 daemon 返回。

## 输入与可开始条件

- 依赖 T02 的服务端接口和 T03 冻结后的 `ConfluaClient` 方法/错误模型。
- 需读取当前 `src/conflua/interfaces/mcp.py` 的显式频道参数、caller/session metadata 和工具读写分类规则，以及 `plugins/conflua/skills/conflua/SKILL.md`。

## 范围与文件

- 允许修改 `src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/conflua/SKILL.md`、MCP/契约测试和必要的公开文档。
- 不修改 Codex RPC、HTTP 路由、数据库和成员投递实现；不增加自动创建频道/话题行为。

## 局部技术设计

- MCP 高层工具优先调用 T03/T02 的 `member_create` client 方法，并将 `channel_id` 作为不可省略参数；返回 session/member/channel 结构和恢复提示。
- 如保留只创建工具，调用者必须明确这是本机共享 daemon 操作，不携带聊天室绑定；工具描述需说明随后使用 `member_add`。
- skill 的规则包括：先 `channel_list`/`member_catalog` 获取真实 ID，创建时显式传 channel，成功后保存 session/member ID，部分成功只用原 session ID 恢复，unknown 不重试。

## 实施安排

1. 将共享 client 方法接入 MCP tool 注册、读写标记和工具注释。
2. 编写 MCP 参数/上下文/错误契约测试。
3. 更新 skill 的推荐流程、两步恢复流程和结果语义。
4. 交付前检查文案是否仍把 session 创建、成员绑定、消息 received 混为一个成功状态。

## 检查与交付

- 运行 MCP 接口测试、skill 文档检查和定向 Python 格式/type/lint 检查。
- 交付记录提供工具名称、必填参数、响应字段、错误恢复方式及对最终集成验证的影响。

## 风险

- MCP 当前要求调用上下文提供 Codex threadId；创建新 session 后不能自动切换当前 MCP 调用者身份，skill 必须明确这一点。
- 过度简化工具参数会导致错误频道或错误目录绑定；显式频道要求不能为了易用性删除。

## 接收与进展

尚无接收记录。

## 交付与审查

2026-11-25 00:22:14：当前分配 `T04-20261125-main-01` 提交并接受。

- 实际变更：MCP 新增 `member_create`，显式要求 `room_id`、`channel_id`、`name`、`model`，支持 cwd/topic/role；工具说明加入创建成功、partial、unknown 和查询恢复语义。
- skill：补充从 `channel_list`/`member_catalog` 获取真实目录和频道、创建指定模型副手、只创建会话、用原 sessionId 恢复 member add、unknown 禁止盲重试的最短流程。
- 检查：MCP tool catalog 测试通过；全量单测 515 passed、集成测试 26 passed；mypy/Ruff/格式检查通过。
- 未完成与风险：MCP 只创建工具未单独暴露，低层只创建由 CLI 提供；真实受控 E2E 验证了共享 daemon 和频道加入的底层契约，未另行重复执行 MCP-only 调用。无范围偏差。
