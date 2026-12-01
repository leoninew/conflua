# T01｜核验 Grok Build ACP 协议
最后修改时间: 2026-12-01 15:10:00

## 审查状态

Accepted（方案修订 1）。任务定义和状态以 [总计划](../../plan/20261201-grok-build-integration.md) 为准，验收对应 [意图](../../intent/20261201-grok-build-integration.md) A01–A03。

## 目标与范围

在安装版本上探测 stdio 握手、会话发现、模型发现和认证错误。用可访问的上游文档或源码核对创建、恢复、提示、取消、权限与 MCP。交付本文件中的协议记录，供 T02 使用。

## 接收与进展

- `架构` 已接收 `T01-20261201-01`。工作基线为 `1dd909c`，方案修订 1，授权为总计划引用的频道 `seq: 3`，执行记录写入本文。

## 交付与审查

`架构` 交付 `T01-20261201-01`，修订 1，工作基线 `1dd909c`。证据来自 Windows 安装的 `grok 1.0.97 (945b2101f8a1)` 和上游公开指南。交付位置为本文。

- `grok --no-auto-update models` 显示默认项及 `Available models` 列表，也包含用户配置的非 Grok 模型 ID。不能按前缀筛选，也不能为所有模型假定同样的推理档位。
- 在临时工作目录及当前用户配置下实测 `initialize → session/new → session/close`，重新启动 ACP 后 `session/list` 返回原 ID，`session/resume` 恢复成功。可复用现有 ACP 的分配和恢复流程。创建与恢复均报告 `models` 和 `configOptions`。
- 隔离 `GROK_HOME` 且无凭据时，`session/new` 返回认证错误 `-32000`。`initialize` 和 `session/list` 仍可用，因此握手不等于具备创建权限。
- [Grok ACP 指南](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/15-agent-mode.md) 记录 `session/set_config_option`，推理字段为 `reasoning_effort`，类别为 `thought_level`。安装版本以字符串 `value` 成功切换模型，指南中的选择值对象返回 `Invalid params`。
- 文档只为 `session/new` 保证 `_meta.rules`。恢复时由 MCP 暴露协作说明，并在定向提示中附上协作约定。真实回帖、恢复后的 MCP 身份和取消由 T04 检查，忙碌期间由 Conflua 延后投递，避免依赖未证实的 steering 语义。
