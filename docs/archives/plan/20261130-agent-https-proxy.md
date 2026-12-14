# Plan / 计划：智能体 HTTPS 代理
最后修改时间: 2026-11-30 09:12:01

## Review status / 审查状态

Draft。本计划为实现后的事实补记，不代表用户曾审查或接受该方案。

## Intent basis / 意图依据

参见 [意图](../intent/20261130-agent-https-proxy.md) A01–A05。用户提出实现和大写命名要求后已开展开发，本次补记不改变此前授权范围。

## Technical decisions / 技术设计与决策

- 使用各运行时独立的 `HTTPS_PROXY` 偏好；空值继承服务进程环境。校验接受仅含主机和可选端口的 HTTP(S) 地址，不支持凭据。
- agy 的 ACP 元数据进程、会话 worker 和模型查询子进程通过启动环境接收配置；现存进程不被强制重启。
- Codex 会话由共享 daemon 执行；保存偏好后，在设置页通过单独确认调用应用接口，将代理环境传给 `codex app-server daemon restart`。仅支持默认 daemon 连接命令，操作结果无法确认时提示检查状态。
- 页面沿用现有设置卡、自动保存和字段反馈，用户帮助记录继承语义及生效时机。
- 按用户反馈移除输入框的常驻说明；Codex 重启按钮同行，使用前端运行会话内记录的已保存修改状态控制启用，确认重启成功后禁用。

## Implementation steps / 实现步骤

1. 扩展偏好模型、持久化和运行时配置，兼容缺少新字段的已有设置。
2. 为 agy 子进程传递代理环境，为 Codex 增加用户确认后的 daemon 重启入口。
3. 添加设置页输入、格式校验、确认交互及中英文文案，更新用户帮助。
4. 运行相关自动检查并记录未实测的真实代理链路。

## Files to change / 需修改文件

- `src/conflua/application/`、`src/conflua/bootstrap/`、`src/conflua/infrastructure/`：偏好、配置和运行时进程启动。
- `src/conflua/interfaces/http/`：代理应用接口与请求事务边界。
- `web/src/domains/settings/`、`web/src/services/`、`web/src/stores/`、`web/src/i18n/`：输入和反馈。
- `tests/unit/`、`web/tests/` 与 `help/content/reference/troubleshooting.md`：相关检查与使用说明。

## Tasks and coordination / 子任务与协调

不适用。由架构会话完成实现和本次补记；没有派发子任务。

## Verification plan / 验证计划

- 已执行的开发检查及结果见 [验证记录草稿](../verification/20261130-agent-https-proxy.md)。
- 后续整体验收需核对当前 diff，并在隔离环境中分别观察 Codex 和 agy 的真实模型请求及代理流量；不得以模拟进程环境测试替代真实转发验证。

## Risks / blockers / assumptions / 风险 / 阻塞项 / 假设

- 共享 daemon 重启影响其他会话，必须由用户在界面明确触发；本次开发未重启当前共享 daemon 做真实验证。
- 真实转发受本机代理、系统代理优先级及客户端行为影响，现阶段未确认。
- 浏览器整页刷新后待应用状态不会保留，当前实现不读取 daemon 实际使用的代理值。

## Rollback / recovery / 回滚 / 恢复

- 使用者可清空对应代理设置以恢复继承环境；Codex 仍需重新应用或在管理 daemon 的环境中重新启动。
- 如果重启结果无法确认，先检查共享 daemon 状态，再决定后续操作，不盲目重复重启。

## User review notes / 用户审查记录

- 用户要求实现后补记；本计划和整体交付尚无单独审查结论。
