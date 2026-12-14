# Task / 子任务 T03：MCP 与 skill 原子能力和组合

最后修改时间: 2026-11-26 10:46:48

## 审查状态

Accepted

## 统一添加成员修正

2026-11-26：新增 `member_add`，显式接收 `room_id`、`channel_id`、`name` 和 `session`。`session.kind = new` 只接收模型，`existing` 只接收会话 ID；原子 `session_create`、`member_create`、`member_bind` 仍保留供需要时组合。Skill 已将统一添加流程放在默认路径，并补充 partial 结果的会话复用规则。

`T03-20261126-main-02` 静态交付由主责复审接受：`session_models` 不接收频道参数；`member_add` 生成 schema 的 session 为互斥 oneOf，各分支拒绝额外字段。MCP 包装器先解析真实类型注解，修复嵌套 DTO 的 forward reference 无法注册问题。既有工具目录断言同步到新增工具，没有新增测试用例；Mypy、Ruff、格式及只读目录生成检查通过，未运行测试或真实 MCP 写操作。

## 统一移除成员修正

2026-11-26：主责接收并交付 `T03-20261126-main-03`，修订 3，沿用当前主目录差异及 T01/T02 已有原子能力。新增 `member_remove(room_id, channel_id, member_id, close_session=True, expected_session_id=None)`，与 Web 共用一个接口，false 保留会话。原子工具保留；partial 错误携带已删除成员和 close 结果，不重复移除。Skill 和帮助文档同步默认组合、保留会话及 partial/unknown 恢复规则。

MCP schema 核对 required、默认值、destructive/open-world 注解通过；Python client 保留 partial 字段。Cygwin `make check` 通过。仅同步既有工具目录断言，没有新增或运行测试，也未执行真实 MCP 写操作；无范围偏差，交付为当前主工作区差异。

## 父任务与权威记录

- 总意图：[20261125-member-session-operations](../../intent/20261125-member-session-operations.md)。
- 权威总计划：[20261125-member-session-operations](../../plan/20261125-member-session-operations.md)；任务 ID：T03。
- 方案修订：3。

## 交接依据

- 本次执行与授权来源：总计划 T03 行，用户要求主责自行推进，不再派发。
- 前置版本：T01 accepted 的 HTTP 契约；MCP 不复制业务逻辑。
- 代码工作区与基线：`D:/SourceCodes/mywork/conflua`。
- 回报方式：默认在执行会话输出可复制摘要，由主会话审查。

## 目标与验收

- MCP 暴露独立会话操作及频道成员操作，成员操作必须指定 room/channel，覆盖 A06；`member_update` 不接受会话字段。
- skill 给出“新建会话→新建成员→绑定”和“确认影响并记下会话 ID→删除成员→关闭原会话”的默认组合，以及绑定已有会话和删成员保留会话两个分支，覆盖 A08。
- 明确 close、unbind、delete、archive 和永久删除的区别；unknown 只查询原 ID，不盲目重试。

## 输入与可开始条件

- 依赖 T01 的稳定错误码和 T02 冻结的共享 client 命名/参数；若 T02 尚未接受，不单独发明 MCP 参数。
- 方案接受、分配登记和前置版本可访问后开始。

## 范围与文件

- 修改范围为 `src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/conflua/SKILL.md` 和相应公开文档。
- 不修改 driver、HTTP、数据库和 Web；不自动创建频道、话题或成员路由。

## 局部技术设计

- 成员工具显式指定 `room_id`、`channel_id`；bind 使用 `member_id` 与 `session_id`，unbind/update/delete 指定 `member_id`。会话创建指定 cwd/model，关闭指定目标 `session_id`。
- MCP 会话创建复用与 CLI 相同的共享 daemon 创建契约，转发指定 cwd/model；不使用当前 MCP 会话、独立 daemon 或 `codex exec` 代替创建，共享 daemon 不可用时不降级。
- MCP 的原子工具不隐式创建会话、不隐式绑定、不覆盖已有绑定、不因删除成员自动关闭会话；skill 只把这些工具按默认产品流程组合起来，并把换绑写成 unbind 后 bind。
- 发送给当前调用者的 session metadata 只用于 Conflua 身份校验，不能当作新建 Codex session ID。

## 实施安排

1. 将 T01/T02 契约注册为 MCP 工具并核对读写/上下文边界。
2. 对照 MCP schema、共享 client 和错误响应核对参数、冲突、unknown 及跨频道影响。
3. 更新 skill 命令矩阵、最短流程和恢复规则。

## 检查与交付

- 核对工具目录和文档示例，执行 Mypy、Ruff 和格式检查。
- 交付记录提供工具名、必填参数、原子副作用、默认组合示例和不支持项。

## 风险

- 工具过度组合会让调用者无法只解绑或只删除成员；工具说明必须保持粒度边界。
- 跨频道关闭影响必须由服务端结果提供，不能由 skill 根据本地缓存推断。

## 接收与进展

主责接手 `T03-20261125-main-01`，方案修订 1，使用 `6b96615` 及同工作区的 T01/T02 交付；根据当前用户要求自行实施。

## 交付与审查

2026-11-25 21:39:57：`T03-20261125-main-01` 交付待审查并由主责接受。

- 实际变更：MCP 注册 `session_create/get/close/bindings` 和 `member_create/bind/unbind/update/delete`；会话工具不接收频道作用域，成员工具必须显式接收 `room_id`、`channel_id`，不存在从当前调用者会话猜新目标的行为。工具目录与 OpenAPI 字段一致。
- skill：改为 session create → member create → member bind；明确已有会话、只建未绑定成员、解绑后改绑、删除后保留/关闭、跨频道阻止和 unknown 查询恢复。永久删除、attach/reconnect、强制关闭均不支持。
- 检查：MCP tool catalog、参数 required 集合、OpenAPI 装配、`mypy`、Ruff 和格式检查通过。
- 未运行：MCP 实际远端调用、单元/集成测试和真实 daemon 操作。
