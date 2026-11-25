# Task / 子任务 T01：资源生命周期与作用域命名

最后修改时间: 2026-11-25 09:44:47

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261125-command-surface-coherence.md`。
- 权威总计划：`docs/plan/20261125-command-surface-coherence.md`；任务 ID：T01。
- 方案修订：1。

## Handoff basis / 交接依据

本任务由当前主会话直接实施，分配编号 `command-surface-T01-01`，授权来源为用户消息 `0SB3Q0YH002H7`。代码基线为 `d71ce80`，可写记录为本文与总计划。

## Goal and acceptance / 目标与验收

- 补齐 room update/delete/clear、channel update/delete、topic activation，并让 room snapshot/metadata 的命名反映频道作用域。
- `message publish` 缺少 topic 和 mention 时在 client 层以 `message_targets_required` 拒绝，不发送 HTTP。

## Inputs and eligibility / 输入与可开始条件

现有 HTTP 路由位于 `src/conflua/interfaces/http/rooms/routes.py` 与 `channels/routes.py`；现有 client 已有 room/channel/topic 基础方法。无前置 task。

## Scope and files / 范围与文件

- 修改 `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/room.py`、`channel.py`、`topic.py`、`message.py` 及定向 CLI/client 测试。
- 不修改 HTTP 业务路由、不实现 Codex attach/reconnect。

## Technical decisions / 局部技术设计

- room 清空调用频道 `POST /clear`，room update/delete 调无频道 `/api/room/{id}`；channel update/delete 调 `/api/room/{room}/channel/{channel}`。
- topic activation 使用 `PUT /topic/{topic}/activation`，请求体 `{isActive}`。
- `room snapshot` 直接调用既有 `room_get` 路径，`room get` 保留兼容。

## Implementation outline / 实施安排

1. 增加 client 方法和请求体。
2. 暴露 Click 命令和稳定参数。
3. 增加目标校验与路径/请求测试。

## Checks and delivery / 检查与交付

定向运行 client/CLI 测试、`ruff check`、`mypy`；结果回填总验证文档。

## Risks / 风险

room clear 只在显式频道作用域执行，命令文案必须提示该语义；兼容旧 room get/metadata 不可删除。

## Reception and progress / 接收与进展

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-25 09:25 | command-surface-T01-01 / 当前主会话 | 已接收用户授权和 HTTP 路由事实，开始实现 | 本文、总计划 |

## Delivery and review / 交付与审查

交付时间：2026-11-25 09:36；执行者：当前主会话；分配编号：`command-surface-T01-01`；方案修订：1。

- 实际变更：扩展 `ConfluaClient` 的 room/channel/topic 生命周期；增加 `room snapshot`、`room clear`、`room activity`、channel update/delete、topic activation；修正文案并在 `message_publish` client 层拒绝空目标。
- 验收结果：A01、A03、A04 的资源与作用域部分通过；所有频道请求仍经 `_channel_path` 要求显式 channel ID，空目标 publish 不发送 HTTP。
- 检查：相关定向测试、Ruff、mypy、format 和全量测试最终通过。
- 范围偏差：无；Codex attach/reconnect 未实现且属于非目标。
