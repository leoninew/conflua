# T04｜验证三运行时共存与 Grok 实机投递
最后修改时间: 2026-12-01 15:48:52

## 审查状态

Accepted（方案修订 1）。依赖和分配查 [总计划](../../plan/20261201-grok-build-integration.md)，验收对应 [意图](../../intent/20261201-grok-build-integration.md) A05。

## 目标与范围

在 T02 与 T03 的集成版本上，验证 Codex、Antigravity 和 Grok 的会话与消息按运行时路由。使用隔离的测试工作目录和频道检查真实 Grok 的新建、恢复、定向投递、MCP 回帖、取消和退出。

## 检查与交付

- 优先扩展 `tests/integration/test_multi_runtime_coexistence.py`，沿用现有集成替身，另记录真实 Grok 版本、凭据前置和观察结果。
- 对照项目后端和 Web 检查入口，汇总结果和待验收项。认证不可用时记录具体失败步骤与可继续执行的检查。

## 接收、进展与交付

- `架构` 于 15:25:14 接收 `T04-20261201-01`，修订 1。已核对 `1dd909c` 加本工作区 T02、T03 差异，以及总计划引用的频道 `seq: 3` 授权。
- 交付为 `1dd909c` 上的本工作区差异。`tests/integration/test_multi_runtime_coexistence.py` 使用替身验证同频道三个运行时共存、清空路由缓存后按 SQLite 会话归属投递，以及 Grok 会话 ID 映射到原成员。`tests/unit/infrastructure/acp/test_acp_adapter.py` 覆盖 Grok 模型更新的字符串参数和服务退出时托管会话的 `session/close`。

### Windows 实机结果

- 使用已认证的 Grok Build `1.0.97`，在 loopback 上启动服务，使用临时工作目录、独立 SQLite 和隔离频道。模型枚举和切换、忙碌时延后投递、取消后恢复空闲均已实测。
- 用同一数据库重启服务后，经成员恢复接口恢复已有对话和空会话。两种情况均保留原会话 ID 和成员，并在收到定向消息后通过 `message_publish` 以原成员身份回帖。最终一次试跑同时通过新建回帖、有历史会话重启回帖和空会话重启回帖，分别约 11、50 和 20 秒。
- 此前有一次新建会话的投递已记为 `received`，但 45 秒内未生成回复，轮次在试跑服务退出时取消。后续重试通过。`received` 表示提示已写入 ACP。是否实际回帖以频道消息为准，模型超时的原因未确定。
- 共享 ACP 用例覆盖图片块编码。Grok 图片理解、真实断线注入和 macOS 尚无实机证据。

### 开发检查

- Windows 运行后端全量单测、19 项集成测试，以及 Makefile 中的 Mypy、Ruff lint 与格式检查。新增的 Grok 关停与模型参数回归通过。
- `web/` 中运行 `corepack.cmd pnpm run typecheck`、`lint`、`format` 和 `test`，均通过，含 361 项单测。
