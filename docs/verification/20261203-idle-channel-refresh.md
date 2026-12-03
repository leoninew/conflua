# Verification / 验证：idle-channel-refresh

最后修改时间: 2026-12-03 18:07:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照基线 `e371f26` 审查 T1 工作区 diff。观测仓储返回成员和会话各自的字段变化标志，应用层向相关频道发事件，导航 store 依据前后两次摘要安排下一次请求。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_observation_checkpoints_only_signal_resource_changes` 在 SQLite 中每 5 秒观测一次，覆盖 0–300 秒。每次都断言成员和会话的事件标志为假，同时核对两者的观测时间每 30 秒前进。旧观测写入后忙碌状态仍有效。 |
| A02 | 通过 | 仓储测试覆盖忙闲、活动、会话名称与模型。`test_resume_uses_session_guard_outside_tx_and_syncs_all_active_channel_bindings` 核对一次共享会话变更通知两个绑定频道。 |
| A03 | 通过 | `navigationActivity.test.ts` 用模拟时钟核对 5、10、20、30、30 秒请求间隔，断言到期前不会提前请求。摘要变化及显式唤醒均恢复 5 秒。原有隐藏、无活跃 Agent、目录与未读测试通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync pytest -q` | 768 项通过 |
| `vitest run`（web） | 57 个文件，430 项通过 |
| `mypy src tests`、`vue-tsc --build` | 通过 |
| 改动文件的 `ruff check`、`eslint` 及 `git diff --check` | 通过 |

## Risks and conclusion / 风险与结论

- 以自动化回放核验事件与请求调度。真实部署的数据库耗时、浏览器 Network 流量和 PostgreSQL 并发写入均未实测。前台静置时，跨频道提示最多等待约 30 秒加网络与服务端处理时间。
