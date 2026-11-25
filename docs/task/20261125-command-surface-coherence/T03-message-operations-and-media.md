# Task / 子任务 T03：消息操作与媒体

最后修改时间: 2026-11-25 09:44:47

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261125-command-surface-coherence.md`。
- 权威总计划：`docs/plan/20261125-command-surface-coherence.md`；任务 ID：T03。
- 方案修订：1；直接依赖 T01 的 client/频道路径。

## Handoff basis / 交接依据

本任务由当前主会话串行实施，授权来源为用户消息 `0SB3Q0YH002H7`。

## Goal and acceptance / 目标与验收

- CLI/client 支持 activity、message updates 和按 message 删除队列。
- CLI/client 支持本地图片路径上传并返回 `UploadedImage`；图片读取提供服务 URL/元数据说明，不在 JSON client 中伪造二进制响应。

## Inputs and eligibility / 输入与可开始条件

HTTP 路由和 DTO 已存在：`GET /activity`、`POST /message/updates`、`DELETE /queue/{messageId}`、`POST/GET /image`。依赖 T01 的频道路径。

## Scope and files / 范围

- 修改 `client.py`、`cmds/message.py`、`cmds/queue.py`，必要时增加图片命令模块和 CLI 注册。
- 不修改图片存储、Markdown 输出或 Codex 原生图片投递协议。

## Technical decisions / 局部技术设计

- message updates 请求体使用 camelCase：`messageIds`、`retainedIds`、`topicId`、`memberId`、`keyword`。
- 图片上传通过 multipart `file`，沿用 HTTP 错误解析和 request ID；上传路径必须是本机可读文件。
- `message updates` 的消息 ID 至多 200，keyword 至多 200，空列表和非法游标在本地拒绝。

## Implementation outline / 实施安排

1. 扩展 client JSON/multipart 请求。
2. 增加 Click 命令及参数。
3. 增加请求编码、边界和默认输出测试。

## Checks and delivery / 检查与交付

运行定向接口测试、Ruff、mypy；图片真实服务验证若环境未配置则记录未运行。

## Risks / 风险

图片响应是二进制读取路径，CLI 不应把二进制内容打印到 stdout；MCP 只返回上传元数据和 URL。

## Reception and progress / 接收与进展

待 T02 完成后由主会话填写。

## Delivery and review / 交付与审查

交付时间：2026-11-25 09:39；执行者：当前主会话；分配编号：`command-surface-T03-01`；方案修订：1。

- 实际变更：新增 activity、message updates、按消息 queue delete、image upload/read 的 client/CLI；client 新增 multipart 请求编码，图片读取命令只返回服务 URL。
- 验收结果：A03、A05 通过；message updates 在本地限制 ID/关键词边界，图片行为测试验证字段、媒体类型和 multipart boundary。
- 检查：`test_cli_client.py` 新增目标校验、路径/body 和图片 multipart 测试；相关定向测试及全量单元测试通过。
- 未运行项：未做真实图片存储 E2E，原因是本轮环境未要求启动配置图片存储的服务；HTTP 二进制读取端点沿用后端实现。
