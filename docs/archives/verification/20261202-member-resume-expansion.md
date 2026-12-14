# Verification / 验证：member-resume-expansion

最后修改时间: 2026-12-02 14:51:05

## Review status / 审查状态

Accepted。架构已核对 T01、T02 交付及集成工作区，完成 T03。

## Scope and integration / 范围与集成

- 基线 `fcdf580`。T01 交付见频道 `seq:64`，T02 交付见 `seq:65`。主责按实际 HTTP 错误体核对了前端分派，随后收紧了 RPC 发送后的剩余预算、响应缺失时的未知结果和失败后的订阅清理，并精简了预算测试。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 临时 SQLite、独立工作目录与真实 Codex daemon。绑定新建的验证会话并确认归档后，通过 `POST /api/channel/{channel_id}/member/{member_id}/resume` 恢复，返回 200、原成员 ID、原会话 ID 和 `available`。协议查询确认已移出归档列表。驱动实测还确认 `idle` 与订阅已建立。验证会话已重新归档。跨频道同步与忙碌幂等由已有测试覆盖。 |
| A02 | 通过现有回归 | 未加载 Codex、离线 Antigravity、ACP 与 Grok 适配器回归通过。临时数据库上对不存在的成员发起恢复，得到 404 `member_not_found`。 |
| A03 | 通过 | 通过两种受控 HTTP 响应在无头 Edge 挂载实际 `useMemberResume`、API 客户端与 `AppToasts`。可见中文 Toast 分别说明“会话已取消归档，但 Codex 拒绝加载”和“恢复结果待确认”，两者均显示测试请求 ID。中英文消息及其他错误分派已核对。 |
| A04 | 通过 | 客户端运行时预算 60s，Codex 每次恢复总预算至多 55s。启动、分页和每次调用都使用剩余时间，预算测试检查各次调用的预算单调不增，共享连接保留原超时设置。 |
| A05 | 通过 | 实测 404 的响应与失败日志使用同一 request ID，日志包含频道、成员、阶段、错误码与可用上下文。审查确认恢复日志只记录受控原因、异常类型与 RPC 数值码。 |
| A06 | 通过 | 复用脚本化 RPC 单独演练不支持取消归档、取消归档后加载拒绝、加载超时、取消归档本身超时及缺失响应元数据。五组结果均匹配预期错误码、阶段及归档标记，订阅已清理，每个写操作最多调用一次。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `.venv/Scripts/python -m pytest -q` | 724 通过 |
| `.venv/Scripts/mypy src tests migrations` | 316 个源文件通过 |
| `.venv/Scripts/ruff check .`、`.venv/Scripts/ruff format --check .` | 通过，685 个文件格式合规 |
| `web` 现有 `vitest run`、`vue-tsc --build`、`eslint .`、`prettier --check .` | 52 个测试文件、396 项通过，类型、静态及格式检查通过 |
| `git diff --check -- src tests web` | 通过 |

## Risks and conclusion / 风险与结论

- Antigravity 与 Grok 的验证证据来自现有自动化测试。本次真实进程的恢复实测覆盖 Codex。操作锁、数据库事务及阻塞系统调用可能超过客户端等待时间，此时先刷新核查原会话状态。
