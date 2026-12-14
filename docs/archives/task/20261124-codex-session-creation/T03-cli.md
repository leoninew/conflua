# Task / 子任务 T03：CLI 创建与加入流程

最后修改时间: 2026-11-25 00:41:29

## 审查状态

Accepted

## 父任务与权威记录

- 总意图：[20261124-codex-session-creation](../../intent/20261124-codex-session-creation.md)。
- 权威总计划：[20261124-codex-session-creation](../../plan/20261124-codex-session-creation.md)；任务 ID：T03。
- 方案修订：1。

## 交接依据

- 分配编号：`T03-20261125-main-01`。
- 执行者：主责会话（`0SAZC617G03KV`）。
- 接收时间：2026-11-25 00:22:14；方案修订：1。
- 前置版本：`T02-20261125-main-01` accepted；用户授权来源为消息 `0SAZJ4VH000PZ`（seq 673）。

## 目标与验收

- 提供 `conflua member create` 作为常用的“创建会话并加入当前频道”入口；覆盖 A04。
- 提供 `conflua codex session create` 作为只创建会话/恢复用入口，返回真实 session ID，保留 `member add` 的已有会话绑定语义。
- 文本输出面向人快速执行，`-o json` 输出稳定的 session/member/channel 字段和可恢复错误；不解析 TUI 输出、不自动重试未知创建。

## 输入与可开始条件

- 依赖 T02 的 HTTP 路由、请求/响应 DTO 和错误码；需确认 `--channel-id` 为必需全局参数的现有规则。
- 只创建入口复用 T01 driver，不复制 RPC 协议逻辑。

## 范围与文件

- 允许修改 `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/codex.py`、`src/conflua/interfaces/cmds/member.py` 及 CLI 测试/帮助文案。
- 不修改服务端业务语义、MCP 工具或 skill；共享 client 方法命名需为 T04 预留稳定入口。

## 局部技术设计

- `member create` 显式接受 room、name、model、可选 cwd/topic IDs，并要求 `--channel-id`；cwd 省略时遵循服务端频道目录默认值。
- `codex session create` 显式接受 cwd/model，输出 session ID、provider、model、cwd、status；创建成功后不会隐式加入任意聊天室。
- 失败输出区分 rejected/unknown；unknown 只提示用 session list/get 或 member sessions 查询，不再次调用 create。

## 实施安排

1. 在 HTTP client 增加创建并入会方法和结果解析。
2. 增加 `member create` Click 命令及参数校验。
3. 增加 `codex session create` 只创建命令，复用本机共享 proxy driver。
4. 补齐默认文本、JSON、目录/频道缺失、部分成功和未知错误测试。

## 检查与交付

- 运行 CLI 相关单测、帮助输出检查和定向 Ruff/Mypy。
- 交付记录说明命令示例、JSON 字段、T02 错误码映射及 T04 可复用的 client 方法。

## 风险

- `codex` 命令组当前绕过 Conflua HTTP client；新建命令需保持这一只读/本机 RPC 边界，不误把 room/channel 绑定写入本地 CLI 状态。
- 两个入口都可能产生外部 thread，unknown 结果必须在帮助文案和测试中明确禁止盲目重试。

## 接收与进展

尚无接收记录。

## 交付与审查

2026-11-25 00:22:14：当前分配 `T03-20261125-main-01` 提交并接受。

- 实际变更：HTTP client 增加 `member_create`；CLI 增加 `member create ROOM --name NAME -m MODEL [--cwd CWD] [--topic-id TOPIC]` 和 `codex session create --cwd CWD -m MODEL`；低层创建只调用共享 proxy，不绑定聊天室。
- 输出：两条 CLI 均支持默认文本和显式 `-o json`；创建拒绝/未知分别输出稳定 code 和 outcome，unknown 提示查询而不重试；成员 partial 错误保留 sessionId/recovery。
- 检查：CLI/client 测试通过；全量单测 515 passed；mypy/Ruff/格式检查通过。
- 未完成与风险：真实受控 E2E 已验证共享 daemon 创建和频道加入结果；本次未另行重复执行 CLI-only 创建路径，自动化 CLI 契约已覆盖。既有 `member add` 语义保持不变，无范围偏差。
