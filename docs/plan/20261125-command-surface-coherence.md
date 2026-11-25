# Plan / 计划：CLI/MCP 命令面自洽与完整性

最后修改时间: 2026-11-25 09:44:47

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

关联 `docs/intent/20261125-command-surface-coherence.md`。用户已授权连续实现与验证；本计划接受前置意图并按 T01-T04 串行集成。

## Technical decisions / 技术设计与决策

- 扩展 `ConfluaClient`，所有 JSON 调用继续复用 `{requestId, data/error}`、HTTP 错误和未知写入结果处理；multipart 图片上传只新增受控上传 helper。
- Click 命令按 HTTP 资源分组，使用 `room snapshot`/`room metadata` 作为明确入口，保留旧命令以兼容但修正文案；删除、清空、激活和切换均直映射 HTTP。
- MCP 继续复用 client 方法，动态 `_tool_handler` 只处理同名简单方法；需要自定义参数、multipart 或全局作用域的工具显式注册。
- MCP 全局白名单扩展角色和模板工具；频道工具显式接收 `channel_id`，调用上下文仍要求 Codex session 以保持现有身份边界。
- `message_publish` 在 client 中拒绝空目标，错误码为 `message_targets_required`，不产生网络请求。

## Implementation steps / 实现步骤

1. 完成 T01：client/CLI 的 room、channel、topic 生命周期和作用域命名。
2. 完成 T02：client/CLI 的 member interrupt/model、role 管理和 activation。
3. 完成 T03：client/CLI 的 activity、updates、queue message、图片上传读取。
4. 完成 T04：MCP 工具、skill 命令矩阵、定向测试和验证文档。
5. 运行现有测试、mypy、Ruff、格式检查和差异检查，记录真实结果。

## Files to change / 需修改文件

- `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/*.py`、`src/conflua/interfaces/mcp.py`。
- `C:/Users/wangm25/.codex/plugins/cache/conflua-local/conflua/0.1.0/skills/conflua/SKILL.md` 与仓库 help 中相关命令矩阵。
- `tests/unit/interfaces/` 下 client/CLI/MCP 定向测试。
- `docs/task/20261125-command-surface-coherence/` 与最终 `docs/verification/20261125-command-surface-coherence.md`。

## Tasks and coordination / 子任务与协调

### Coordination / 协调信息

- 方案修订：1。
- 权威协调根：`docs/plan/20261125-command-surface-coherence.md`。
- 仲裁会话：当前主会话。
- 阶段授权：用户消息 `0SB3Q0YH002H7`，授权 CLI/MCP 完整性实现和问题修复；attach/reconnect 非目标。

### Task definitions / 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `docs/task/20261125-command-surface-coherence/T01-resource-lifecycle.md` | 无；需复用现有 HTTP 路由 | client/CLI room/channel/topic 生命周期、明确 snapshot/metadata、publish 目标校验 | A01、A03、A04 |
| T02 | `docs/task/20261125-command-surface-coherence/T02-member-controls-and-roles.md` | T01 的 client/频道路径约定 | member interrupt/model 与 member-role CRUD/activation 的 client/CLI | A04 |
| T03 | `docs/task/20261125-command-surface-coherence/T03-message-operations-and-media.md` | T01 的 client/频道路径约定 | activity、message updates、queue message、image upload/read 的 client/CLI | A03、A05 |
| T04 | `docs/task/20261125-command-surface-coherence/T04-mcp-skill-parity.md` | T01-T03 方法和错误稳定 | MCP 注册、全局/频道作用域、skill 矩阵、定向测试和集成记录 | A02、A06、A07 |

### Execution registry / 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 当前主会话 | command-surface-T01-01 | 共享工作区当前 diff | client/CLI 资源生命周期、作用域和 publish 校验已审查，定向测试通过 |
| T02 | accepted | 当前主会话 | command-surface-T02-01 | T01 当前工作区 diff | member interrupt/model 与 member-role CRUD/activation 已集成并通过全量测试 |
| T03 | accepted | 当前主会话 | command-surface-T03-01 | T02 当前工作区 diff | activity/updates/queue message/image client/CLI 已集成，multipart 有行为测试 |
| T04 | accepted | 当前主会话 | command-surface-T04-01 | T01-T03 当前工作区 diff | MCP 工具目录、作用域、skill/help 和最终检查已完成 |

### DAG and parallelism / DAG 与并行安排

`T01 -> T02 -> T03 -> T04`。虽然 T02/T03 的业务边界独立，但均写入共享 `client.py`、CLI 入口和同一套测试/错误契约，故本会话串行实施；T04 只能在前三项稳定后接入 MCP 和 skill。

### Assignment history / 分配历史

- 2026-11-25 09:25：用户授权后当前主会话接收 T01，分配编号 `command-surface-T01-01`。
- 2026-11-25 09:36：T01 交付并接受，转入 T02，编号 `command-surface-T02-01`。
- 2026-11-25 09:39：T02/T03 交付并接受，编号分别为 `command-surface-T02-01`、`command-surface-T03-01`。
- 2026-11-25 09:44：T04 集成、全量检查和验证记录完成，编号 `command-surface-T04-01`。

## Verification plan / 验证计划

- 定向执行 `pytest -q tests/unit/interfaces/test_cli_client.py tests/unit/interfaces/test_mcp_catalog.py` 及新增测试。
- 执行 `uv run --locked --no-sync pytest -q`、`uv run --locked --no-sync mypy src`、`uv run --locked --no-sync ruff check src tests`、`uv run --locked --no-sync ruff format --check src tests`。
- 执行 `git diff --check`，并审查 CLI help、MCP tool list、HTTP 路径和返回错误。
- 不运行 Codex attach/reconnect；真实图片上传仅在配置图片存储的集成环境可验证。

## Risks / blockers / assumptions / 风险 / 阻塞项 / 假设

- 现有 MCP SDK 对 multipart 没有二进制参数约定，图片工具按本地路径读取后上传并返回元数据。
- 角色和模板 HTTP 资源为全局 scope，必须加入 MCP unscoped 白名单；其余 room/channel 资源继续显式频道。

## Rollback / recovery / 回滚 / 恢复

保留既有 HTTP 路由和兼容 client 方法；出现单项失败时仅撤销对应 CLI/MCP 映射，不删除数据库资源，不重试未知写操作。

## User review notes / 用户审查记录

- 2026-11-25：用户要求“cli/mcp 能力要完整，codex attach/reconnect 可以先不处理”，作为实现授权。
