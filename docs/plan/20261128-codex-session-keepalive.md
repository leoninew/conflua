# Plan / 计划：Codex 共享会话长连接订阅保活（Case B）
最后修改时间: 2026-11-28 17:09:00

## Review status / 审查状态

Accepted（已获用户按 Case B 形式开工授权；单轨后端变更，不拆分 task）。

## Intent reference / 意图依据

- 意图文档：[docs/intent/20261128-codex-session-keepalive.md](../intent/20261128-codex-session-keepalive.md)（`Accepted`）
- 覆盖验收：`A01`、`A02`、`A03`、`A04`。

## Technical design and analysis / 技术分析与架构设计

### 1. 问题分析与实验结论
- `codex 0.172.0` 共享 daemon（`app-server --managed-daemon`）不提供关闭空闲卸载的配置项；线程内存驻留完全由活跃订阅连接决定。
- 111.5s 对照实验表明：短连接 `ProxyRpc`（无论 0 轮还是跑完 1 轮）断开后约 55–60s 均被 daemon 卸载（0 轮直接丢失无 rollout，1 轮变为 `notLoaded`）；而保持 `ProxyRpc` 长连接并消费通知（Case B）全程 111.5s 稳态 `idle`。

### 2. 核心抽象与复用设计（零 Hack、零重复）
1. **抽取共享传输原语（[`src/conflua/infrastructure/codex/rpc.py`](../../src/conflua/infrastructure/codex/rpc.py)）**：
   - 定义协议 `CodexRpc(Protocol)`（`call(method, params) -> dict[str, Any]`），统一短连接 `ProxyRpc` 与长连接 `PersistentProxyRpc` 的调用契约。
   - 将子进程启动（`_launch_command`）、`socketpair` 桥接线程（`to_proxy` / `from_proxy`）、WebSocket 握手和清理逻辑收口为共享内部传输类 `_ProxyTransport`，供 `ProxyRpc` 与 `PersistentProxyRpc` 复用，杜绝复制粘贴。
2. **新增线程安全多路复用长连接 `PersistentProxyRpc`**：
   - 启动 `_ProxyTransport` 后立刻启动单一后台读线程 `_read_loop`（唯一 `ws.recv()` 调用方，消除并发 `recv` 竞争），经 `self.call("initialize", ...)` 与 `notify("initialized", {})` 完成握手。
   - `_write_lock` 保护所有 `ws.send()`；`_state_lock` 保护 `_counter`、`_pending: dict[int, Future[dict[str, Any]]]` 与 `_closed`。
   - 后台读线程按消息类型分发：
     - **服务端请求**（含 `method` 与 `id`）：立即在 `_write_lock` 下返回 `-32601` 错误响应，防止 `on-request` 等策略下阻塞 daemon 轮次；
     - **服务端通知**（含 `method` 无 `id`）：持续消费防止缓冲区堆积；收到 `thread/status/changed` 时如注册了 `on_activity_change(thread_id)` 则安全触发 presence 刷新；
     - **RPC 响应**（含 `id`）：按 `id` 唤醒对应 `Future`（解析 `result` / `RpcRejectedError` / `RpcDisconnectedError`）。
   - 断连/EOF 时置 `_closed = True`、以 `RpcDisconnectedError` 失败所有未决 `Future` 并释放传输资源；调用方在 `call()` 超时时仅清理自身 `_pending` 条目并抛出 `TimeoutError`。
3. **接入 [`CodexDriver`](../../src/conflua/infrastructure/codex/driver.py) 与 [`bootstrap/http.py`](../../src/conflua/bootstrap/http.py)**：
   - `CodexDriver.__init__` 增加 `*, persistent: bool = False, persistent_rpc_factory: Callable[..., PersistentProxyRpc] = PersistentProxyRpc, on_activity_change: Callable[[str], None] | None = None` 及 `set_activity_callback(...)`。
   - 统一封装 `@contextmanager def _rpc(self) -> Iterator[CodexRpc]`（同时消除 `create_session` 中此前单独直调 `ProxyRpc(...)` 的不一致）：
     - `persistent=False`（默认，供 `codex_local` 一次性 CLI 与现有短连接单测使用）：每次 `with ProxyRpc(...) as rpc: yield rpc`；
     - `persistent=True`（服务端生产模式）：在 `_persistent_lock` 下惰性获取或重建存活的 `PersistentProxyRpc`（若已断开或设置页修改了 `codex.path` 命令则关闭旧连接并重建），`yield` 给调用方且**退出 `with` 块时不关闭连接**。
   - **写入安全性不变量**：断连只触发状态失效（供下一次调用重连），**绝不**在写操作（`create_session`、`submit`、`close_session`）内部自动重试，严格保持 `SubmissionUnknownError` / `SessionCreationUnknownError` / `SessionCloseUnknownError` 契约。
   - `CodexDriver.close()` 统一关闭当前 `PersistentProxyRpc`（已挂接在 `RuntimeRouter.close()` → FastAPI `lifespan` 退出链上）。
    - `bootstrap/http.py` 构造 `create_codex_driver(..., persistent=True)` 并注册 `codex_driver.set_activity_callback(presence_runner.request_refresh)`。
4. **修订 2（2026-11-28 19:52）：热重载续订 + 未归档 `notLoaded` 自动恢复 + 导航轮询按需启停**：
   - **Codex 自动续订与按需拉起（[`src/conflua/infrastructure/codex/driver.py`](../../src/conflua/infrastructure/codex/driver.py)）**：
     - 在 `CodexDriver` 中按当前持久连接实例维护 `_subscribed_threads: set[str]`（重建持久连接或 `close()` 时清空，`create_session` 成功后登记，`close_session` 关闭后移除）。
     - 新增 `_ensure_subscribed(rpc, thread_id, session, *, resume_unloaded)`：仅在 `persistent=True` 生效——对仍处于 `idle`/`active` 但未在当前连接订阅的会话补发 `thread/resume({"threadId": thread_id, "excludeTurns": True})`；对 `notLoaded` 且不在 `archived=True` 历史中的已绑定会话按需调用 `thread/resume(excludeTurns=True)` 拉起并订阅（已归档或错误态绝不拉起）。
     - 在 `inspect_sessions()`（后台巡检）、`_target_session()`（投递/读模型/切模型/打断）与 `inspect()`（绑定已有会话时仅续订已加载会话）三处统一接入。
   - **方案 A：全站活跃会话驱动的 `channel-message-heads` 轮询启停**：
     - 后端 `MemberRepository.has_active_agent_sessions(pairs)` + `RoomReader.channel_message_heads_summary()` 在单次只读事务中统计全站活跃频道是否存在 `presence IN ('available', 'busy')` 的已绑定 Agent 成员，经响应头 `X-Conflua-Active-Agents: 1|0` 透出（JSON 主体完全向后兼容）。
     - 前端 `fetchChannelMessageHeadsSummary` 读取该响应头；`useNavigationActivity` 仅在 `hasActiveAgents === true` 时调度 5 秒定时器，否则静默暂停，并提供 `wake()` 供路由切换（`App.vue`）、成员/会话资源变更（`RoomPage.vue`）及切回前台时即时唤醒刷新。

## File scope and steps / 改动范围与实施步骤

1. `src/conflua/infrastructure/codex/rpc.py`：抽取 `CodexRpc`、`_ProxyTransport`，新增 `PersistentProxyRpc`，保留 `ProxyRpc` 兼容语义。
2. `src/conflua/infrastructure/codex/driver.py` 与 `dependencies.py`：接入 `persistent` 模式、统一 `_rpc()` 上下文管理、`set_activity_callback` 与 `close()` 清理。
3. `src/conflua/bootstrap/http.py`：启用 `persistent=True` 并连接 `codex_driver.set_activity_callback(presence_runner.request_refresh)`。
4. `tests/unit/infrastructure/codex/test_persistent_rpc.py`（新增）：使用真实本地 WebSocket 回环（或可控 fake ws）测试 `PersistentProxyRpc` 并发多路复用、通知持续消费、`thread/status/changed` 回调、服务端请求 `-32601` 响应、断连唤醒全部 pending futures、`CodexDriver(persistent=True)` 复用/命令变更重建/关闭清理。

## Coordination / 协调

不适用（单轨后端变更，由主会话直接实施与验证）。

## Verification plan / 验证方案

1. 静态检查与全仓测试：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked ruff format --check .`、`uv run --locked pytest -q`、`uv run --locked pytest -m integration -q tests/integration`。
2. 真实 75 秒端到端保活验证（隔离临时目录，结束后 `close_session` + `driver.close()` 并核验无残留 proxy 子进程）：
   - 使用 `CodexDriver(..., persistent=True)` 创建真实 Codex 会话，等待 75 秒后核验 `inspect()` 仍为 `idle` 且在 `thread/loaded/list` 中；
   - 发送一条真实消息验证投递成功；
   - 调用 `close_session()` 与 `driver.close()` 确认正常卸载且无残留进程。

## Risks and rollback / 风险与回滚

- **风险**：若共享 daemon 意外重启，常驻连接会断连并快速失败所有在途请求；下一次调用将自动建立新连接，不会进入死锁。
- **回滚**：将 `bootstrap/http.py` 中 `persistent=True` 改回 `False` 即可一键退回短连接行为，无任何数据库或接口契约变更。
