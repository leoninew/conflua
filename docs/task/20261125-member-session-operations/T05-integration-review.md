# Task / 子任务 T05：跨入口集成与整体验收

最后修改时间: 2026-11-26 10:46:48

## 审查状态

Accepted

## 复审范围

2026-11-26：先前关于 Web 三步创建和“按 session 路由添加”的交付结论失效，改按统一 `member_add` 组合契约复审。CLI 原子操作继续保留；MCP、skill 和 Web 共享一个添加入口。静态检查在实现完成后重新执行，单元/集成测试、开发库和现有会话按用户约束不运行。

`T05-20261126-main-02` 已复审当前差异和 T01–T04 修正记录，接受静态交付。Python Mypy、Ruff、格式，Web typecheck、lint、format，OpenAPI/MCP schema 装配、CLI help 和 diff 空白检查均通过。实际边界与未运行项见同名验证文档；不将历史静态检查结论当作真实数据库约束或外部会话验收。

## 移除组合复审

2026-11-26：主责接收并完成 `T05-20261126-main-03` 修订 3 静态复审，基线为当前主目录和 T01/T03/T04 修正。CLI 仍为 `member delete`、`codex session close` 两个原子动作；MCP/Skill/Web 使用 `member_remove`，默认关闭原绑定会话，false 保留。关闭 partial 同时返回已删除成员 metadata 和 close 状态，Web 不重复删除，跨频道绑定继续受原子 close 保护。

Cygwin `make check`、OpenAPI/MCP schema 装配、CLI help 和 diff 空白检查通过。未运行测试、浏览器、开发库或真实 daemon；不据静态通过宣称运行态完成。完整证据及限制写入同名验证文档，无范围偏差。

## 父任务与权威记录

- 总意图：[20261125-member-session-operations](../../intent/20261125-member-session-operations.md)。
- 权威总计划：[20261125-member-session-operations](../../plan/20261125-member-session-operations.md)；任务 ID：T05。
- 方案修订：3。

## 交接依据

- 本次执行与授权来源：总计划 T05 行，用户要求主责自行推进；仅进行静态和接口核对。
- 前置版本：T01-T04 的当前 accepted 交付及其可访问检查证据。
- 代码工作区与基线：`D:/SourceCodes/mywork/conflua`。
- 回报方式：默认在执行会话输出可复制摘要，由主会话审查。

## 目标与验收

- 统一 CLI、MCP、Web、skill 的命令名、字段、作用域、错误码和 close/keep 语义，覆盖 A09 和整体验收。
- 核对 `member update` 在所有入口都只更新成员资料；换绑只能通过 unbind 后 bind，直接 bind 到已有成员时不覆盖原绑定。
- 对照实际 diff 和 task 交付记录完成受控组合验证，不把单节点通过当作整体通过。

## 输入与可开始条件

- 依赖 T01-T04 accepted；任一前置交付过时或契约变更时，先退回受影响 task，不直接验收。
- 进入 Verification 需要用户明确授权；本 task 当前只记录验收范围和证据要求。

## 范围与文件

- 审查实际代码、文档、测试和验证记录；必要时提出返工。
- 不新增独立业务实现，不清理无关用户改动，不操作已有真实 Codex 会话或生产数据库。

## 局部技术设计

- 组合场景：create session → create member → bind → update name → unbind → bind another session → delete member while keeping session；Web 另验证默认 create-and-bind 与 delete-and-close。
- 失败场景：同频道重复绑定、跨频道关闭、close rejected/unknown、replacement unavailable/unknown、删除成功但 close unknown。
- 验收证据必须区分本地成员状态、daemon session 状态、消息投递状态和 UI 显示，不以收到一条消息替代生命周期操作成功。

## 实施安排

1. 审查 T01-T04 交付记录和实际 diff。
2. 核对公共字段、错误码、CLI/MCP 帮助和 Web 请求顺序。
3. 在临时资源中执行受控组合场景，记录未运行项和剩余风险。
4. 生成 Verification 文档和最终 Git commit message 建议；不自动写 Git 历史。

## 检查与交付

- 使用项目既有 Python/TypeScript 检查入口；按用户约束记录不运行的测试或外部验证。
- 交付包括整体验收清单、实际/预期差异、task 集成状态、失败与未知结果证据、范围偏差和剩余风险。

## 风险

- 任务之间共享 client、DTO 和文档，局部交付可能在集成时产生命名冲突。
- 关闭操作有外部副作用；验证必须使用临时会话或明确授权的受控资源，不触碰用户已有会话。

## 接收与进展

主责接手 `T05-20261125-main-01`，方案修订 1，核对 `6b96615` 上同一工作区中的 T01–T04 交付，不派发其他会话。

## 交付与审查

2026-11-25 21:39:57：完成跨入口静态集成审查。实际 diff、检查结果及未做的浏览器、daemon 和数据库运行态场景见[验证记录](../../verification/20261125-member-session-operations.md)。旧组合入口已移除，未改动其他任务的迁移或实现，未提交。主责接受本节点的静态交付，不视为真实链路验收。
