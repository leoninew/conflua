# Verification / 验证：事件驱动在线巡检与 Codex 重连补订

最后修改时间: 2026-12-07 17:33:34

## Review status / 审查状态

Accepted（主责架构终验审定通过，2026-12-07）

## Scope and integration / 范围与集成

- `#28`（`E-T02`）按频道 `#110` 验收 `develop@e84c56b` 上 `#26` 的工作区交付，前置审查为 `#27`。核对同名意图的 A01–A03 及 T02 验收清单。
- Windows、Python 3.12.12、pytest 9.2.0。通过锁定的仓库环境运行测试，测试子进程的用户目录指向临时目录。运行时场景使用测试进程、内存传输和模拟时钟验证。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据 |
| --- | --- | --- |
| A01 | 通过 | ACP 和 Claude 的轻量巡检仅使用 worker 内存状态并收敛失活 worker。成员服务只补查陈旧状态，跳过同频道已离线成员。调度器验证了首扫失败重试、周期轻量扫描及显式全量唤醒。 |
| A02 | 通过 | 已启动的 Codex RPC 意外断连仅回调一次，主动关闭与初始化异常均不回调。重连成功回调在锁外执行，轻量巡检仍负责订阅 Codex 会话。应用配置、设置模型、YAML 和调度器的默认周期均为 30 秒。 |
| A03 | 通过 | 两组 mypy、两项 Ruff、Git 差异检查、936 项单测及 24 项集成和线程测试通过。另逐项复跑 16 项专项用例。 |

## Check results / 检查结果

| 实跑命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 388 个源文件，零错误。 |
| `uv run --locked --no-sync mypy migrations` | 8 个文件，零错误。 |
| `uv run --locked --no-sync ruff check .` | 退出 `0`。 |
| `uv run --locked --no-sync ruff format --check .` | 867 个文件符合格式。 |
| `uv run --locked --no-sync pytest` | `tests/unit` 936 项通过，29.36 秒。 |
| `uv run --locked --no-sync pytest tests/integration tests/thread` | 24 项通过，3.95 秒。 |
| `uv run --locked --no-sync pytest -v` 加下列专项测试节点 | 16 项通过，0.70 秒。 |
| `git diff --check` | 退出 `0`，`git status` 中无测试临时文件。 |

### 专项断言

| 范围 | 测试节点与实测结果 |
| --- | --- |
| A01 · ACP / Antigravity | `test_antigravity_driver.py::test_presence_cache_tracks_create_close_and_authoritative_lookup` 两组通过。轻量巡检只返回存活 worker，省略未托管会话。分别通过 `find_session` 和批量巡检观察失活 worker，均保留名称、工作路径并返回 `offline`，模拟 RPC 启动计数始终为 3，后续轻量巡检省略已清理 worker。显式列表、恢复及关闭仍走权威核验。Grok 共用 `AcpRuntimeAdapter`，其回归由全量单测覆盖。 |
| A01 · Claude | `test_runtime.py::test_periodic_worker_presence_uses_memory_and_reaps_dead_worker` 通过。将 `_store` 调用设为测试失败条件后，轻量巡检仍能返回活 worker、收敛已结束 worker 为 `offline`，随后省略它和未托管会话。 |
| A01 · 成员服务与运行时路由 | `test_member_binding.py::test_periodic_presence_only_repairs_stale_omissions` 两组通过。同频道两个成员皆离线时无写入、无告警。有陈旧 `busy` 绑定时只对该会话补发一次 `include_offline=True`，只保存其 `offline` 观测，无告警。`test_router.py::test_light_inspection_keeps_omissions_when_another_runtime_fails` 通过，Codex 查询异常时仍保留托管运行时的省略语义。 |
| A01 · 巡检调度 | `test_presence_runner.py` 两项通过。首扫抛错后下次仍以 `full=True` 重试，成功后周期使用 `full=False`。重复 `request_full_refresh()` 合并为一次全量扫描，观测序列为 `[True, True, False, True]`。单会话通知唤醒也通过。 |
| A02 · Codex RPC 与重连 | `test_persistent_rpc.py` 五项通过。断连时待处理 RPC 失败，传输已关闭且客户端离线，回调恰好一次。显式 `close()` 或 `start()` 初始化失败时回调为零。Driver 首次连接不补订，传输断开和两次连接替换的回调均观察到 `_persistent_lock` 处于释放状态。`include_offline=False` 仍补订已加载和未归档的未加载线程。 |
| A02 · 回调接线与默认值 | `test_router.py::test_runtime_router_sets_and_clears_activity_callback_on_supporting_adapters` 两组通过，核对注册与注销。源码中 `bootstrap/http.py` 将重连回调接到 `presence_runner.request_full_refresh`。`test_config.py::test_presence_interval_defaults` 与调度器测试确认 30 秒默认值。 |

## Risks and conclusion / 风险与结论

- 全量与专项测试结束后均确认隔离用户目录已移除。A01–A03 在本次测试范围内通过，报告交主责审定。
