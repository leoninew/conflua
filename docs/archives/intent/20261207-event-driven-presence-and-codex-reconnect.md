# Intent / 意图：运行态事件驱动在线巡检、托管离线退出轮询与 Codex 重连自动补订

最后修改时间: 2026-12-07 17:15:30

## Review status / 审查状态

Accepted（依据 2026-12-07 频道 `#102` 评估请求、`#103` 架构分析与 `#105` 用户指令「`$conflua:specflow 采纳分析结论，记录任务，$conflua:lead 推进实现`」直接推进）。

## Background / 背景

`e84c56b` 已通过为 `AcpRuntimeAdapter` 引入 300s 离线摘要缓存与并发单飞锁止住了 `agy.exe` 每 5 秒冷启风暴。但从根架构看，上层 `MemberPresenceRunner` 仍每 5 秒盲目触发一次全量 `MemberService.refresh_presence()`，将所有运行时（含所有已离线的托管型 Antigravity / Grok / Claude 会话）一起送入 `inspect_sessions()`：

1. **事件推送底座早已就位**：`bootstrap/http.py:204` 已把 `runtime_router.set_activity_callback(presence_runner.request_refresh)` 接入全部 4 个运行时（ACP、Claude、Codex）以及投递层 `DeliveryService`，正常运行态变化本身就是毫秒级事件推送驱动。
2. **两类运行时的本质差异未在巡检层建模**：
   - **进程托管型运行时（Antigravity / Grok / Claude）**：由 Conflua 自身托管子进程，离线会话不可能在外部突然变为当前进程内的 `available` / `busy`。服务启动完成**首次全量对账**将历史状态收敛为 `offline` 后，后续周期扫描仍扫描离线会话既无业务收益，又迫使 ACP 每 5 分钟冷启一次 `agy.exe`、Claude 每 5 秒重复扫盘 JSONL；此外，若长期存活的 ACP worker 崩溃退出触发 `refresh_session_presence`，在摘要缓存已过期时 `find_session()` 还会额外冷启一次 `agy.exe`。
   - **共享外部 daemon 型运行时（Codex）**：线程可能在外部激活、归档或因 daemon 重启丢失订阅，需要保留订阅维护与低频兜底对账；但当前缺少 daemon 断连/重连主动补订回调，只能被动等待下一次轮询 tick。

## Goals / 目标

- **区分“启动全量对账”与“周期保活巡检”**：启动后仅执行一次全量扫描收敛历史状态与初始订阅；后续周期扫描对进程托管型运行时（ACP / Claude）只检查存活/失活 worker 内存状态，已离线的托管会话彻底退出周期轮询（运行期间 **0 次** 后台冷启 `agy.exe` 与 **0 次** 离线 JSONL 扫盘），同时对残留非 `offline` 的陈旧 DB 记录保留自动自愈能力。
- **消除托管 worker 崩溃瞬间的多余冷启**：ACP / Claude 托管 worker 失活退出时直接依据已知 worker 元数据收敛为 `offline` 并清理句柄，不再触发额外 `session/list` 子进程冷启。
- **补齐 Codex daemon 断连/重连自动全量补订并降低兜底轮询频率**：为 `PersistentProxyRpc` 与 `CodexDriver` / `RuntimeRouter` 接入非循环、锁外触发的重连补订回调，在意外断连或重建持久连接后立即唤醒 `MemberPresenceRunner.request_full_refresh()` 恢复线程订阅；同时将默认 `presence_interval_seconds` 从 `5s` 调整为 `30s`（保留配置覆盖），把周期扫描还原为真正的兜底对账器。

## Non-goals / 非目标

- 不修改数据库 Schema、前端（`web/`）、Android 客户端（`mobile/`）、Go Gate（`gate/`）或 PyInstaller 打包脚本。
- 不改变显式用户交互（`list_sessions`、`resume_session`、`close_session`）的权威查询语义。
- 不移除 `AcpRuntimeAdapter` 的 300s 离线摘要缓存与单飞锁（保留其对高频显式查询与单会话检查的并发保护）。
- 不自动执行 `git commit` 或 `git push`。

## User stories / scenarios / 用户故事 / 场景

- **场景 1（服务重启与长期静默运行）**：Conflua 启动后首次巡检（`full=True`）将所有未托管 Antigravity / Grok / Claude 成员收敛为 `offline`，并为所有绑定 Codex 线程建立订阅；随后数小时内即使存在大量离线 Antigravity / Claude 成员，周期巡检（`full=False`）对托管型离线成员零子进程启动、零磁盘扫盘、零假告警。
- **场景 2（托管 worker 正常运行与异常崩溃）**：托管 Antigravity / Grok / Claude 会话开始/结束轮次仍经事件回调毫秒级切换 `busy`/`available`；若 worker 进程意外崩溃，`_on_rpc_closed` 触发单会话刷新时直接依据已知 worker 元数据秒级回落 `offline`，不再冷启新 `agy.exe`；若极端情况下丢失退出事件导致 DB 仍残留 `available`/`busy`，周期巡检自动识别陈旧状态并自愈收敛。
- **场景 3（Codex daemon 意外断连与重连）**：Codex 共享 daemon 意外断开或被重启后，`PersistentProxyRpc` 意外断连通知与 `_ensure_persistent` 重连成功钩子自动触发一次 `request_full_refresh()` 立即恢复全部绑定线程订阅，无需苦等 30s 周期；若 daemon 持续不可用，则不发生重连死循环，平稳回落至 30s 兜底重试。
- **场景 4（显式按需查询）**：用户打开「绑定已有会话」、点击单成员「恢复」或「关闭会话」，依然直接向底层运行时发起权威核验。

## Acceptance criteria / 验收标准

- **A01（启动全量 vs 周期保活分层与托管离线退出轮询）**：
  - `AgentRuntimeAdapter.inspect_sessions` / `SessionDriver.inspect_sessions` / `RuntimeRouter.inspect_sessions` 支持 `include_offline: bool = True`；
  - `AcpRuntimeAdapter` 与 `ClaudeRuntimeAdapter` 在 `include_offline=False` 时仅返回存活 worker 快照及刚失活 worker 的内存 `offline` 收敛结果（并清理失效 worker），省略其余未托管会话（0 子进程、0 JSONL 扫盘）；`AcpRuntimeAdapter.find_session` 对已失活 worker 同样直接返回内存 `offline` 并清理，不冷启 `agy.exe`；
  - `CodexDriver.inspect_sessions` 接受 `include_offline` 参数并保持对全部 Codex 绑定的共享 daemon 核对与 `_ensure_subscribed(..., resume_unloaded=True)`；
  - `MemberService.refresh_presence(logger, cancelled, *, full: bool = True)` 在 `full=False` 时对被 adapter 省略且 DB 已处于 `offline` 的会话静默跳过（无 `session_metadata_unavailable` 假告警），对 DB 仍非 `offline` 的陈旧省略会话自动补发单次 `include_offline=True` 核对实现自愈；
  - `MemberPresenceRunner` 首次扫描使用 `full=True`，后续周期扫描使用 `full=False`，并提供 `request_full_refresh()` 供重连即时唤醒。
- **A02（Codex 断连/重连全量补订与 30s 兜底周期）**：
  - `PersistentProxyRpc` 新增 `on_disconnect` 回调，仅在已启动连接于 `_read_loop` 意外断开时触发一次（显式 `close()` 与 `start()` 失败期间绝不触发，严防重连死循环）；
  - `ports.py` 新增 `ReconnectCallbackSupport` 协议，`CodexDriver` 与 `RuntimeRouter` 实现 `set_reconnect_callback()`，`bootstrap/http.py` 接入 `presence_runner.request_full_refresh`；`CodexDriver` 在意外断连或 `_ensure_persistent()` 替换已有连接成功重连后（释放 `_persistent_lock` 之后）触发回调；
  - `presence_interval_seconds` 默认值统一由 `5.0` 调优为 `30.0`（`config/conflua.yaml`、`application/config.py`、`bootstrap/settings.py`、`infrastructure/dispatch/presence.py`），配置项范围与覆盖能力保持不变。
- **A03（全套质量门禁、独立审查与全量回归测试）**：
  - 新增/更新覆盖 `A01`–`A02` 全部边界与异常路径的单元测试；
  - `mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest`（含 `tests/unit`、`tests/integration`、`tests/thread`）与 `git diff --check` 全绿；
  - 独立审查（`E-R01`）与独立验收（`E-T02`）通过并产出 `docs/verification/20261207-event-driven-presence-and-codex-reconnect.md`。

## Workload assessment / 工作量评估

- **主要交付结果**：覆盖调度层、运行时端口/路由、ACP/Claude/Codex 三个驱动及默认配置（纯 Python 后端改动，约 10–14 个源码与测试文件）。
- **任务拆分结论**：拆分为 1 个后端实现任务（`T01`）+ 1 个独立只读审查（`R01`）+ 1 个独立全量回归验收（`T02`）。

## Candidate tasks and dependencies / 候选子任务与依赖

- **T01（后端实现：事件驱动在线巡检、托管离线退出轮询与 Codex 重连补订）**：覆盖 `A01`、`A02` 及对应单测。依赖：无。
- **R01（独立只读代码审查）**：核查锁边界、重连防风暴、陈旧状态自愈、既有测试与多运行时契约。依赖：`T01`。
- **T02（独立全量质量门禁与回归验收）**：覆盖 `A03`，产出 `docs/verification/20261207-event-driven-presence-and-codex-reconnect.md`。依赖：`R01`。

## Decisions / 决策

- 2026-12-07（`#103` → `#105`）：用户采纳「阶段 A + B」合并推进方案——区分进程托管型（ACP / Claude）与共享外部 daemon 型（Codex），在保持显式按需权威查询和既有 300s 摘要缓存保护的前提下，彻底移除托管型离线会话的周期轮询、接入 Codex 断连/重连补订并将默认兜底周期调为 30s。

## Risks / assumptions / 风险 / 假设

- **防重连死循环边界**：`PersistentProxyRpc.on_disconnect` 必须严格区分“已建立连接后意外断连”与“显式 `close()` / `start()` 握手失败”，且 `CodexDriver` 触发 `on_reconnect` 必须在释放 `_persistent_lock` 之后，避免死锁与重连风暴。
- **向后兼容测试桩**：`MemberService.refresh_presence` 的 `full` 参数及 `inspect_sessions` 的 `include_offline` 参数均保持默认 `True`，确保所有既有直接调用单测与外部调用方零破坏；`MemberPresenceRunner` 传参需同步兼容既有测试桩。
