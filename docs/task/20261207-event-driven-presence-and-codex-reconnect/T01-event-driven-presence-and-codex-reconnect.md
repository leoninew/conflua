# Task T01 / 任务 T01：事件驱动在线巡检、托管离线退出轮询与 Codex 重连补订

最后修改时间: 2026-12-07 17:15:30

## References / 引用

- Intent: `docs/intent/20261207-event-driven-presence-and-codex-reconnect.md`
- Plan: `docs/plan/20261207-event-driven-presence-and-codex-reconnect.md`
- 基线：`develop@e84c56b`

## Scope and ownership / 范围与职责

- 负责人：`后端开发`
- 覆盖验收标准：`A01`、`A02`
- 修改范围（仅限后端、配置与对应单测）：
  - `config/conflua.yaml`
  - `src/conflua/application/config.py`
  - `src/conflua/bootstrap/settings.py`
  - `src/conflua/bootstrap/http.py`
  - `src/conflua/application/runtimes/ports.py`
  - `src/conflua/application/members/ports.py`
  - `src/conflua/application/members/sessions.py`
  - `src/conflua/application/members/service.py`
  - `src/conflua/infrastructure/persistence/repositories/members.py`
  - `src/conflua/infrastructure/dispatch/presence.py`
  - `src/conflua/infrastructure/runtimes/router.py`
  - `src/conflua/infrastructure/acp/adapter.py`
  - `src/conflua/infrastructure/claude/driver.py`
  - `src/conflua/infrastructure/codex/rpc.py`
  - `src/conflua/infrastructure/codex/driver.py`
  - 对应单元测试（`tests/unit/` 及受影响测试桩）
  - 本文档「进展与交付」小节
- 禁止事项：
  - 不改动 `web/`、`mobile/`、`gate/`、`packaging/`、`plugins/`、数据库迁移或版本号。
  - 不触碰运行中的 `dist/conflua/` 或用户主目录。
  - 不执行 `git commit` 或 `git push`。

## Detailed requirements / 详细要求

### 1. 启动全量对账 vs 周期保活巡检与托管离线退出轮询（A01）
1. **端口与路由**：
   - `AgentRuntimeAdapter.inspect_sessions`、`SessionDriver.inspect_sessions`、`RuntimeRouter.inspect_sessions` 增加可选关键字参数 `include_offline: bool = True` 并透传。
2. **ACP 与 Claude 托管型驱动**：
   - `AcpRuntimeAdapter.inspect_sessions(..., include_offline=False)`：存活 worker 返回 `worker.snapshot()`；已失活但仍在 `self._workers` 中的 worker 弹出并基于已知 `name`/`cwd` 返回内存 `SessionInfo(status="offline", ...)`（0 子进程）；未在 `self._workers` 中的离线会话省略返回（0 子进程）。
   - `AcpRuntimeAdapter.find_session(session_id)`：若 `session_id` 在 `self._workers` 中且已失活，同样直接弹出并返回内存 `offline` `SessionInfo`，避免 worker 崩溃触发 `_on_rpc_closed -> refresh_session_presence` 时冷启 `agy.exe`。
   - `ClaudeRuntimeAdapter.inspect_sessions(..., include_offline=False)`：存活 worker 返回 `worker.snapshot()`；已失活 worker 弹出并返回内存 `offline` `SessionInfo`；未在 `self._workers` 中的离线会话省略返回（不扫盘 JSONL）。
3. **Codex 共享 daemon 驱动**：
   - `CodexDriver.inspect_sessions(..., include_offline: bool = True)` 接受该参数并照常对全部 Codex 绑定执行共享 daemon 核对与 `_ensure_subscribed(..., resume_unloaded=True)`。
4. **`MemberService.refresh_presence(logger, cancelled, *, full: bool = True)`**：
   - `MemberRepository` 保持 `all_active_bindings()` 签名不变，新增只读方法 `active_binding_presences()`（或在已有查询上补齐），返回活跃未删绑定对应的 `presence` 状态（用于识别陈旧非 `offline` 绑定）。
   - `full=True` 时以 `include_offline=True` 全量核对（行为与既有完全一致）。
   - `full=False` 时以 `include_offline=False` 核对：对被 adapter 省略且所有活跃绑定均已是 `offline` 的会话静默跳过（无假告警、无空写）；对被省略但 DB 仍存在非 `offline`（如陈旧 `available`/`busy`）的会话，自动仅对该陈旧子集补发一次 `include_offline=True` 核对并落库自愈。
   - 若本次无任何 `sessions` 且无 `missing_sessions`，跳过空写事务循环。
5. **`MemberPresenceRunner`**：
   - 启动后首次扫描使用 `full=True`（成功且未取消后标记首扫完成）；后续定时 tick 使用 `full=False`；
   - 新增 `request_full_refresh()` 供重连立即唤醒一次 `full=True` 扫描（合并重复请求并覆盖 pending 单会话刷新）。

### 2. Codex daemon 断连/重连全量补订与 30s 兜底周期（A02）
1. **`PersistentProxyRpc`**：
   - 支持 `on_disconnect: Callable[[], None] | None = None` 及 `set_disconnect_callback(...)`。
   - 仅当连接已完成 `start()` 且非显式 `close()` 而在 `_read_loop` 中意外断开时，在释放 `_state_lock` 并关闭 transport 后调用一次 `on_disconnect()`（捕获异常不外泄）。`start()` 失败或显式 `close()` 绝不触发，严防断连死循环。
2. **`CodexDriver`、`ReconnectCallbackSupport`、`RuntimeRouter`、`bootstrap/http.py`**：
   - 在 `application/runtimes/ports.py` 定义 `@runtime_checkable class ReconnectCallbackSupport(Protocol)`，由 `CodexDriver` 与 `RuntimeRouter` 实现 `set_reconnect_callback()`，在 `bootstrap/http.py` 接线到 `presence_runner.request_full_refresh`。
   - `CodexDriver` 通过 `set_disconnect_callback`（注意兼容既有单测中的自定义 Fake persistent RPC）挂载意外断连通知，并在 `_ensure_persistent()` 成功重连并替换已有连接后（**必须在释放 `self._persistent_lock` 之后**）触发一次 `on_reconnect` 回调以立即补挂所有绑定线程订阅。
3. **默认兜底周期调优**：
   - 将 `presence_interval_seconds` 默认值统一调整为 `30` / `30.0`（`config/conflua.yaml`、`src/conflua/application/config.py`、`src/conflua/bootstrap/settings.py`、`src/conflua/infrastructure/dispatch/presence.py`），保持配置覆盖范围 `gt=0, le=300` 不变。

### 3. 单元测试补齐
- 覆盖 ACP/Claude `include_offline=False` 零冷启/零扫盘、失活 worker 零冷启收敛 `offline`、`MemberService.refresh_presence(full=False)` 静默跳过已离线 + 陈旧非离线自愈、`MemberPresenceRunner` 首扫 `full=True` / 周期 `full=False` / `request_full_refresh()` 唤醒、`PersistentProxyRpc` 意外断连触发 1 次（显式 `close()` 与 `start()` 失败不触发）、`CodexDriver` 锁外重连回调、`RuntimeRouter` 透传及默认 `presence_interval_seconds == 30.0`。

## Verification commands / 验证命令

- `uv run --locked --no-sync mypy src tests`
- `uv run --locked --no-sync mypy migrations`
- `uv run --locked --no-sync ruff check .`
- `uv run --locked --no-sync ruff format --check .`
- `uv run --locked --no-sync pytest`
- `uv run --locked --no-sync pytest tests/integration tests/thread`
- `git diff --check`

## Progress and delivery / 进展与交付

- 2026-12-07，后端开发在 `develop@e84c56b` 完成 `#26`（`E-T01`）。
- **A01**　启动首扫及显式唤醒执行全量核对，常规巡检默认每 30 秒执行一次。ACP 与 Claude 从内存读取 worker 快照，失活时回收句柄并返回最后的名称、工作目录及 `offline` 状态。已离线的未托管绑定在周期巡检中零冷启、零扫盘、零写入。若同一会话仍有任一活跃绑定残留非 `offline` 状态，仅补查该会话。批量写入限定到已核验的绑定，运行时错误按适配器隔离。
- **A02**　Codex 持久连接完成握手后，意外断连在状态锁释放和 transport 关闭后通知一次。重建连接清空订阅记录，在驱动锁外唤醒全量补订。Runner 合并重复全量请求，保留扫描期间新到达的事件。测试覆盖显式关闭、初始化失败、首扫失败后按周期重试及回调锁边界。
- **验证**　`uv run --locked --no-sync` 下，`mypy src tests`（388 个文件）、`mypy migrations`（8 个文件）、`ruff check .`、`ruff format --check .`（867 个文件）、`pytest`（936 项）和 `pytest tests/integration tests/thread`（24 项）均通过。`git diff --check` 通过。
- **补充核验**　内存 SQLite 实测覆盖同一会话跨房间的多种 presence，以及归档频道、已删除成员和已删除房间的筛除。Codex 断连、握手与补订使用内存传输测试。交由 E-R01 独立审查。
