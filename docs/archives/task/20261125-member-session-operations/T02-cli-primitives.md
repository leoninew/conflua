# Task / 子任务 T02：CLI 最小操作面

最后修改时间: 2026-11-26 09:55:47

## 审查状态

Accepted

## 模型目录补齐

2026-11-26：新增只读命令 `conflua codex session models`，复用服务端既有 `/api/session/models`；不创建会话，不要求先有成员。现有七个原子写操作保持不变，不为 CLI 增加组合添加命令。共享 client 同时为 MCP 的 `session_models` 和统一 `member_add` 提供调用。Mypy、Ruff、格式与命令帮助检查通过，未运行单元/集成测试。

## 父任务与权威记录

- 总意图：[20261125-member-session-operations](../../intent/20261125-member-session-operations.md)。
- 权威总计划：[20261125-member-session-operations](../../plan/20261125-member-session-operations.md)；任务 ID：T02。
- 方案修订：1。

## 交接依据

- 本次执行与授权来源：总计划 T02 行，用户要求主责自行推进，不再派发。
- 前置版本：T01 accepted 的 HTTP/client 字段、错误码和 close 影响契约。
- 代码工作区与基线：`D:/SourceCodes/mywork/conflua`。
- 回报方式：默认在执行会话输出可复制摘要，由主会话审查。

## 目标与验收

- 提供最小粒度的 `codex session create/close` 与 `member create/bind/unbind/update/delete` 命令，覆盖 A05。
- `member update` 只支持名称更新，不提供 `--session-id`；换会话必须显式执行 `member unbind` 后再执行 `member bind`。
- 文本和 JSON 输出能区分成功、冲突、部分成功和未知结果，不自动组合或重试破坏性动作。

## 输入与可开始条件

- 依赖 T01 accepted 的服务端契约；需要先核对 CLI 全局 `--channel-id`、client 错误处理和现有 `member create` 高层语义。
- 总计划和 task 方案接受并完成唯一分配登记后开始。

## 范围与文件

- 修改范围为 `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/codex.py`、`src/conflua/interfaces/cmds/member.py` 和帮助文案。
- 不在 CLI 内实现 Codex RPC、成员事务或 Web/MCP 组合。

## 局部技术设计

- 推荐命令：`codex session create --cwd PATH -m MODEL`、`codex session close SESSION_ID`、`member create ROOM --name NAME`、`member bind ROOM MEMBER --session-id SESSION`、`member unbind ROOM MEMBER`、`member update ROOM MEMBER --name NAME`、`member delete ROOM MEMBER`。
- 会话创建复用 T01 的共享 daemon 契约，原样传递指定模型及工作目录语义；共享 daemon 不可用或创建结果未知时沿用其错误，不启动独立 daemon 或执行 `codex exec`。
- 所有频道成员动作显式使用 `--channel-id`；close 是否需要显式影响确认以 T01 契约为准，不预先添加 `--force`。
- 旧 `member create --model` 和 `member add` 已移除；调用者改用 session create → member create → bind，旧参数不会静默降级为其他写操作。

## 实施安排

1. 冻结 client 方法和 URL/body 映射。
2. 拆分 Click 命令并统一文本/JSON 结果。
3. 核对帮助和参数拒绝路径，包括 update 不接受会话参数、创建或关闭结果未知时不重试。
4. 将兼容决策及可复制命令示例写入交付记录。

## 检查与交付

- 核对 CLI 帮助输出、Mypy、Ruff 和格式检查。
- 交付记录说明旧 `member create` 的最终处理、各命令参数、结果字段及 T03/T04 可复用的 client 方法。

## 风险

- 旧脚本可能依赖 `member create` 的组合行为；任何行为变化必须显式报出，不静默改变。
- close 未知时不能用 list 结果自动断言已关闭。

## 接收与进展

2026-11-25 20:51:02：主责接手 `T02-20261125-main-01`，方案修订 1，基线 `6b96615` 及已接受的 T01 工作区差异。授权为当前用户“自行推进，不用分派”。

## 交付与审查

2026-11-25 21:39:57：`T02-20261125-main-01` 交付待审查并由主责接受。

- 实际变更：`ConfluaClient` 增加 `session_create/get/close/bindings` 和 `member_create/bind/unbind`，严格映射独立 HTTP 路由；CLI 提供 `codex session create/close/bindings` 及 `member create/bind/unbind/update/delete`。旧 `member add` 和 `member create --model/--cwd` 已移除，不做隐式兼容组合。
- 结果语义：创建/关闭回执、未知结果、恢复 ID 和跨频道绑定错误保留在文本/JSON 输出；`member update` 只发送名称；关闭由服务端再次检查绑定并保留历史。
- 检查：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked ruff format --check .`、`git diff --check` 通过；CLI help 和旧参数拒绝路径已核对。
- 未运行：单元测试、集成测试、真实 Codex daemon 和开发库操作，遵循用户约束。
- 风险：CLI 的 session create/close 需要可用的 Conflua HTTP 服务；本机 `codex session list/get` 仍是 daemon 诊断入口。
