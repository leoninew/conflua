# Plan / 计划：运行态事件驱动在线巡检、托管离线退出轮询与 Codex 重连自动补订

最后修改时间: 2026-12-07 17:15:30

## Intent reference / 意图引用

- `docs/intent/20261207-event-driven-presence-and-codex-reconnect.md`（Status: `Accepted`）
- 基线提交：`develop@e84c56b`

## Overview / 架构与模块改动设计

### 1. 端口与路由扩展（`A01`、`A02`）
- **`src/conflua/application/runtimes/ports.py`**：
  - 新增协议：
    ```python
    @runtime_checkable
    class ReconnectCallbackSupport(Protocol):
        def set_reconnect_callback(self, callback: Callable[[], None] | None) -> None: ...
    ```
  - `AgentRuntimeAdapter.inspect_sessions` 扩展可选关键字参数 `include_offline: bool = True`。
- **`src/conflua/application/members/sessions.py`**：
  - `SessionDriver.inspect_sessions` 同步扩展可选关键字参数 `include_offline: bool = True`。
- **`src/conflua/infrastructure/runtimes/router.py`**：
  - `RuntimeRouter.inspect_sessions(..., include_offline: bool = True)` 将 `include_offline` 透传给各 runtime adapter。
  - 新增 `set_reconnect_callback(callback: Callable[[], None] | None) -> None`，向所有实现 `ReconnectCallbackSupport` 的 adapter 转发回调。
- **`src/conflua/bootstrap/http.py`**：
  - 在 `runtime_router.set_activity_callback(presence_runner.request_refresh)` 旁追加 `runtime_router.set_reconnect_callback(presence_runner.request_full_refresh)`。

### 2. 进程托管型运行时离线退出周期轮询 & 失活 worker 零冷启收敛（`A01`）
- **`src/conflua/infrastructure/acp/adapter.py`**：
  - 新增辅助方法 `_offline_from_dead_worker(session_id: str, worker: ManagedAcpSession) -> SessionInfo`：当 `worker` 在 `self._workers` 中但已失活（`not worker.is_alive`）时，从 `self._workers` 弹出该失效对象（若仍指向同一实例），依据 `worker.snapshot().name` / `self._known_names` 与 `worker.cwd` / `self._known_cwds` 直接构造 `SessionInfo(id=session_id, provider=self.runtime, name=..., status="offline", archived=False, cwd=..., runtime=self.runtime)`，**0 子进程冷启**。
  - `find_session(session_id)`：若 `worker` 存在但已失活，直接返回 `_offline_from_dead_worker(session_id, worker)`（避免 worker 崩溃触发 `_on_rpc_closed -> refresh_session_presence -> find_session` 时在缓存过期场景下反而冷启 `agy.exe`）。
  - `inspect_sessions(session_ids, *, cancelled=None, include_offline: bool = True)`：
    - 存活 worker：照常返回 `worker.snapshot()`；
    - 失活 worker（仍在 `self._workers` 中）：直接返回 `_offline_from_dead_worker(sid, worker)`（纯内存收敛 `offline`）；
    - 未在 `self._workers` 中的 `missing`：当 `not include_offline` 时直接返回当前 `results`（省略未托管离线会话，0 子进程）；当 `include_offline=True` 时走既有 `_get_all_summaries(cancelled=cancelled)` 逻辑。
- **`src/conflua/infrastructure/claude/driver.py`**：
  - `inspect_sessions(session_ids, *, cancelled=None, include_offline: bool = True)`：
    - 先检查 `self._workers`：存活 worker 返回 `worker.snapshot()`；已失活 worker 弹出并返回内存 `SessionInfo(..., status="offline", ...)`（不扫磁盘）；
    - 当 `not include_offline` 时，未在 `self._workers` 中的离线会话直接省略，**不调用 `self._store().path_for()` / `summary()` 扫盘 JSONL**；
    - 当 `include_offline=True` 时，沿用既有逐会话 `self.inspect(session_id)` 逻辑。

### 3. 持久层绑定状态读取 & `MemberService.refresh_presence` 分层自愈（`A01`）
- **`src/conflua/application/members/ports.py` & `src/conflua/infrastructure/persistence/repositories/members.py`**：
  - 保持 `all_active_bindings()` 原有 5 元组签名不变（零破坏既有调用方与单测）。
  - 新增只读方法 `active_binding_presences(self) -> dict[str, set[str]]`（或 `all_active_binding_presences()`）：返回每个活跃未删 Agent 绑定 `session_id -> set[presence]`（用于 `full=False` 周期扫描时判断被 adapter 省略的会话是否已收敛为 `offline`）。
- **`src/conflua/application/members/service.py`**：
  - `_inspect_sessions_presence(session_ids, logger, cancelled, *, include_offline: bool = True, allow_omitted: frozenset[str] = frozenset())`：
    - 当 `include_offline=True` 或 `session_id not in allow_omitted` 时，若 `outcomes` 缺少该 `session_id` 仍按既有逻辑记录 `SessionUnavailableError`；
    - 当 `include_offline=False` 且 `session_id in allow_omitted` 且不在 `outcomes` 中时，静默跳过（既不告警也不覆盖 DB）。
  - `refresh_presence(self, logger, cancelled, *, full: bool = True)`：
    - 读取活跃绑定（含每个 `session_id` 在活跃房间/频道中当前存储的 `presence` 集合）；
    - 当 `full=True`：调用 `driver.inspect_sessions(session_ids, cancelled=cancelled, include_offline=True)`，全部落库（与既有行为一致）；
    - 当 `full=False`：
      1. 调用 `driver.inspect_sessions(session_ids, cancelled=cancelled, include_offline=False)`；
      2. 对未出现在 `outcomes` 中的 `omitted` 会话分两类：
         - 所有活跃绑定均已为 `"offline"`：静默跳过；
         - 存在任一活跃绑定当前 DB `presence != "offline"`（例如启动首扫失败或极端丢事件遗留的陈旧 `available`/`busy`）：仅对该 `stale_ids` 子集补发一次 `driver.inspect_sessions(stale_ids, cancelled=cancelled, include_offline=True)` 并并入本次观测，实现自动自愈！
      3. 仅当本次确实收集到 `sessions` 或 `missing_sessions` 时才执行写入循环（零无意义空写事务）。

### 4. `MemberPresenceRunner` 首次全量 + 周期保活 + 重连唤醒（`A01`、`A02`）
- **`src/conflua/infrastructure/dispatch/presence.py`**：
  - 默认 `interval: float = 30`。
  - 维护 `self._initial_full_done = False` 与 `self._full_refresh_requested = False`。
  - 新增 `request_full_refresh(self) -> None`：在 `self.condition` 下将 `self._full_refresh_requested = True` 并 `notify()`（停机中忽略）。
  - `_run()` 调度优先级：
    1. 若 `not self._initial_full_done` 或 `self._full_refresh_requested`：清除 `self._full_refresh_requested = False`、清空已覆盖的 `self.pending`，执行 `self.refresh(full=True)`，执行成功后（未抛未捕获异常且未取消）置 `self._initial_full_done = True`，并重置 `next_scan = monotonic() + self.interval`；
    2. 否则若 `monotonic() >= next_scan`：清空 `self.pending`，执行 `self.refresh(full=False)`，并重置 `next_scan = monotonic() + self.interval`；
    3. 否则若 `self.pending` 非空：弹出单个 `session_id` 执行 `refresh_session_presence(session_id, self.logger)`。
  - `refresh(self, *, full: bool = True)`：调用 `self.members.refresh_presence(self.logger, self.stop.is_set, full=full)`。

### 5. Codex 断连/重连回调与默认兜底周期调优（`A02`）
- **`src/conflua/infrastructure/codex/rpc.py`（`PersistentProxyRpc`）**：
  - `__init__` 增加可选 `on_disconnect: Callable[[], None] | None = None`，新增 `set_disconnect_callback(...)`。
  - 增加内部状态 `self._started = False` 与 `self._closing = False`：
    - `start()` 完成 `initialize` 握手后置 `self._started = True`；
    - `close()` 先置 `self._closing = True` 再调用 `_mark_disconnected(..., notify_disconnect=False)`；
    - `_read_loop()` `finally` 调用 `_mark_disconnected(reason, notify_disconnect=True)`：仅当 `was_started and not was_closing and not already_closed` 时，在**释放 `_state_lock` 且关闭 transport 之后**调用一次 `on_disconnect()`（`with suppress(Exception)`）。
    - 严守不变量：`start()` 失败或显式 `close()` 绝不触发 `on_disconnect`，杜绝死循环。
- **`src/conflua/infrastructure/codex/driver.py`（`CodexDriver`）**：
  - 新增 `self._on_reconnect: Callable[[], None] | None = None` 与 `set_reconnect_callback(callback)`，同步给当前已有 `self._persistent_client` 的 `set_disconnect_callback`；并记录 `self._has_connected_once: bool = False`。
  - `_ensure_persistent()`：
    - 构造 `candidate` 时挂载 `on_disconnect=self._handle_persistent_disconnect`（若 `candidate` 签名支持或统一透传，注意兼容单测自定义 `FakePersistentRpc` — 检查 `test_persistent_rpc.py` 构造签名，必要时通过 `candidate.set_disconnect_callback(...)` 方法注入或在 `hasattr` 守卫下调用，防止破坏既有单测 mock！）；
    - 当 `candidate.start()` 成功且更新 `self._persistent_client = client`、`self._subscribed_threads.clear()` 时：若 `self._has_connected_once` 为 `True`（说明是断线/换配置后的真实重连），记 `notify_reconnect = True`；置 `self._has_connected_once = True`；
    - **在退出 `with self._persistent_lock:` 之后**，若 `notify_reconnect` 为 `True`，调用 `self._notify_reconnect()`！
  - `inspect_sessions(..., include_offline: bool = True)`：显式接受 `include_offline` 参数（`del include_offline`），继续全量核对并维护共享 daemon 订阅。
- **默认周期调优**：
  - `config/conflua.yaml`：`presence_interval_seconds: 30`
  - `src/conflua/application/config.py`：`presence_interval_seconds: float = 30.0`
  - `src/conflua/bootstrap/settings.py`：`presence_interval_seconds: float = Field(default=30.0, gt=0, le=300)`
  - `src/conflua/infrastructure/dispatch/presence.py`：`interval: float = 30`

## Verification strategy / 验证策略

- 单测全覆盖 `A01`–`A02`：ACP/Claude/Codex 驱动、`RuntimeRouter`、`MemberService`、`MemberPresenceRunner`、`PersistentProxyRpc` 与配置默认值。
- 全量门禁：`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest`（unit + integration + thread）与 `git diff --check`。

## Task breakdown / 任务拆分

- **T01**：`docs/task/20261207-event-driven-presence-and-codex-reconnect/T01-event-driven-presence-and-codex-reconnect.md` — 后端开发实现 `A01`、`A02` 与单测。
- **R01**：审查对 `T01` 执行独立只读审查。
- **T02**：`docs/task/20261207-event-driven-presence-and-codex-reconnect/T02-verification-and-regression.md` — 测试执行全量质量门禁与回归验收，产出 `docs/verification/20261207-event-driven-presence-and-codex-reconnect.md`。
