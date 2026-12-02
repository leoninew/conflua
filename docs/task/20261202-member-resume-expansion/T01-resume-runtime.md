# Task / 子任务 T01：恢复运行时与失败日志

最后修改时间: 2026-12-02 14:40:30

## 审查状态

Accepted；频道 `seq:57` 已授权实施，分配 `MRE-T01-20261202-01` 给高级开发。

## 父任务与范围

- [意图](../../intent/20261202-member-resume-expansion.md)、[总计划](../../plan/20261202-member-resume-expansion.md)，方案修订 3；验收 A01、A02、A04、A05。
- 可写范围：`src/conflua/infrastructure/codex/driver.py`、`src/conflua/infrastructure/codex/rpc.py`、`src/conflua/infrastructure/timeouts.py`、`src/conflua/application/errors/members.py`、`src/conflua/application/members/service.py`、`src/conflua/interfaces/http/exception_handlers.py`、确有需要的运行时/路由相关文件、相邻现有单元测试和本任务记录；修改其他范围先协调。注意当前工作区已有 `tests/unit/infrastructure/test_timeouts.py` 等并行未提交修改，派发时核对基线并避免覆盖他人改动。
- Codex 恢复流程与可证明状态核验：
  - 仅当 `thread/read` 返回 `idle`/`active`（已加载且可证明未归档）时跳过归档列表扫描；当 `thread/read` 返回 `notLoaded`（`unavailable`）或被拒绝时，必须通过可证明的归档查询（在共享 deadline 约束下检查 `archived=True`）核实是否归档，不得假设 `notLoaded` 即未归档。
  - 确属已归档时调用 `thread/unarchive`，复核 `same_session_id` 与状态后再走 `thread/resume` 与订阅；若取消归档后发现 `systemError`，保留 `code="session_error"` 并附带部分成功元信息。仅在确认加载为 `idle`/`active` 后写入 `_subscribed_threads`，失败或部分成功保持清理；运行中轮次保持幂等不打断。
  - 保留 ACP（Antigravity/Grok）原有离线恢复、`RuntimeRouter` 路由及成员绑定跨频道同步。
- 端到端超时预算（沿用已有超时治理与并发安全）：
  - 在 `timeouts.py` 与 `CodexDriver.resume_session` 入口设立单次恢复共享 `deadline` 预算（留出 `<60s` 余量配合前端 `HTTP_TIMEOUT_MS.runtime`），覆盖 `_try_start_daemon` 启动等待、`_rpc()` transport 连接与 `initialize` 握手、`thread/list` 分页、`thread/read`、`thread/unarchive`、`thread/resume` 与最终状态检查。
  - 为 `CodexRpc` 协议及 `ProxyRpc.call` 补齐单次 `timeout` 参数支持；禁止在共享多路复用 `PersistentProxyRpc` 上修改全局 `timeout` 属性，统一通过 `rpc.call(..., timeout=remaining)` 传递剩余预算，并写明锁等待与写库事务等不可抢占边界。
- 错误契约（保持既有状态码与 `code` 语义，新增 `outcome`/`phase`/`sessionId`/`recovery` 供 T02 消费）：
  - **409**：`member_resume_unsupported`（`rejected`）、`session_not_found`（`rejected`）、`session_resume_unarchive_unsupported`（`-32601`，`rejected`，`phase="thread_unarchive"`）、`session_error`（取消归档前 `rejected`；取消归档后 `outcome="partial"`、`phase="session_state_check"`，不误标为远端拒绝）、`session_resume_rejected`（仅确有远端拒绝或非可用返回时使用；取消归档前 `rejected`，取消归档后 `outcome="partial"`、`phase="thread_resume"`）、`session_binding_changed`（`driver.resume_session` 成功后发生时保留 409 与该 `code`，附 `outcome="partial"`、`phase="binding_check"`、`sessionId`、`recovery="refresh_session"`）。
  - **503**：`session_identity_mismatch`（**保留既有 `SessionUnavailableError` 503**；取消归档后发生时附 `outcome="partial"`、`phase="session_state_check"` 或 `"thread_resume"`、`sessionId`、`recovery="refresh_session"`）、`codex_daemon_unavailable`、`antigravity_unavailable`、`grok_unavailable`、`runtime_unavailable`、`session_resume_unavailable`、`session_resume_unknown`（超时/断连/ACP 未确认或取消归档后加载/写库失败：`outcome="unknown"` 或 `"partial"`，`phase="thread_read"|"thread_history"|"thread_unarchive"|"thread_resume"|"observation_save"|"acp_open"`，`sessionId`，`recovery="refresh_session"`）。
- 失败日志：
  - 在 `MemberService.resume` / HTTP 专用恢复异常处理路径记录结构化上下文：`request_id`、`channel_id`、`member_id`、`session_id`、`runtime`、`phase`、`outcome`、`code` 与脱敏原因（替代当前无日志的 `room_exception_handler` 与信息不匹配的 `"metadata unavailable"` 日志）。
  - 预期拒绝与预期运行时不可用记 `WARNING`（不打印噪音堆栈），`unknown` 与非预期异常记 `ERROR`，避免与 `RequestLoggingMiddleware` 重复堆栈，不记录消息正文、凭据或敏感原始参数。
  - 只添加必要行为验证，避免精确计时断言或重复集成测试。

## 交接与接收

- 有效分配 `MRE-T01-20261202-01`，执行者高级开发（`0SDDBCJM000KP`），基线 `fcdf580` 与派发时工作区，依据频道 `seq:57`；接收记录写在本节。
- 接收记录（2026-12-02 14:26:00）：`高级开发（0SDDBCJM000KP）` 已接收 `MRE-T01-20261202-01`（引用 `seq:58` / `seq:57`），确认工作区 `D:/SourceCodes/mywork/conflua`、基线 `fcdf580` 及修订 3 与 `seq:49` 证据边界，开始按 T01 范围实施。
- 权威工作区：`D:/SourceCodes/mywork/conflua`；交付记录写本文件并按实际派发消息引用回报主责。

## 进展与交付

已完成分配 `MRE-T01-20261202-01`（基线 `fcdf580`），已合并自检及 `seq:60`/`seq:63` 审查整改：

1. **实际变更（9 个文件，未触碰前端及并行文件）**
   - `src/conflua/infrastructure/timeouts.py`：新增 `CODEX_RESUME_MAX_TIMEOUT_SECONDS = 55.0` 与 `codex_resume_timeout(rpc_timeout)`，将单次 Codex 恢复总预算限制在 `<60s`（配合客户端 `HTTP_TIMEOUT_MS.runtime`）。
   - `src/conflua/infrastructure/codex/rpc.py`：为 `CodexRpc.call` 与 `ProxyRpc.call` 补齐单次 `timeout` 参数；`ProxyRpc.__enter__` 与 `PersistentProxyRpc.start(timeout=...)` 将握手与连接纳入传入预算且不改写实例默认 `self.timeout`；`start_codex_daemon(config, *, timeout=...)` 支持受剩余预算约束。
   - `src/conflua/infrastructure/codex/driver.py`：`CodexDriver._rpc(config, *, deadline=...)` 统一传播预算（不改动共享 `PersistentProxyRpc` 全局 `timeout`）；`resume_session` 引入 `_ResumeProgress` 与统一 `_unarchive_and_load` / `_resume_unarchive` / `_resume_load` 路径：仅 `idle`/`active` 跳过归档扫描，并在 `thread/resume` 遇并发归档拒绝时按最新归档历史转入取消归档；`notLoaded` 或 `thread/read` 拒绝时先核实 `archived=True` 后再执行 `thread/unarchive`；`thread/unarchive` 一旦返回即置 `progress.unarchived = True` 与 `progress.phase = "session_state_check"`，核验 `same_session_id` 与状态后再 `thread/resume`，仅确认 `idle`/`active` 后标记 `_subscribed_threads`。
   - `src/conflua/infrastructure/acp/adapter.py`：`AcpAdapter.resume_session` 改为静态拒绝文案（不再拼接原始 `{exc}`），透传 `phase`、`session_id`、`runtime` 与未知结果 `session_resume_unknown`。
   - `src/conflua/infrastructure/runtimes/router.py`：`RuntimeRouter.resume_session` 为未填充的 `SessionUnavailableError` 补齐 `phase="resolve_runtime"`、`session_id`、`runtime`。
   - `src/conflua/application/errors/members.py` & `src/conflua/application/members/service.py`：扩展 `SessionUnavailableError`、`SessionResumeRejectedError` 元数据，新增 `MemberResumeNotFoundError`（404）、`MemberResumeConflictError`（409）、`MemberResumeUnavailableError`（503）子类；`MemberService.resume` 保留会话锁、短事务、跨频道绑定刷新，在 `driver.resume_session` 成功后的 `binding_check` 与 `observation_save` 异常分别返回 `outcome="partial"` 及对应 `phase`。
   - `src/conflua/interfaces/http/exception_handlers.py`：注册专用 `member_resume_not_found_handler` / `member_resume_conflict_handler` / `member_resume_unavailable_handler`，使用统一 `_log_member_resume_failure` 与 `_resume_cause_summary` 输出静态 `reason`、根因类型名 `cause`、数值 `rpc_code` 与完整上下文（`request_id`、`status`、`channel_id`、`member_id`、`session_id`、`runtime`、`phase`、`outcome`、`code`、`unarchived`，缺失字段以 `"-"` 占位，无堆栈/原始异常正文泄漏）。
   - `tests/unit/infrastructure/codex/test_resume.py`：更新 scripted RPC 签名与 `_rpc(deadline=...)` 适配，覆盖已归档 Codex 会话取消归档后恢复及 `PersistentProxyRpc` 共享预算传递且不改写 `client.timeout`。

2. **供 T02 使用的错误契约**
   - 响应体在既有 `{code, error, requestId}` 基础上按需附带：`outcome`（`"rejected"` | `"partial"` | `"unknown"`）、`phase`（`"resolve_member"` | `"resolve_runtime"` | `"daemon_start"` | `"connect"` | `"initialize"` | `"thread_read"` | `"thread_history"` | `"thread_unarchive"` | `"session_state_check"` | `"thread_resume"` | `"acp_lookup"` | `"acp_open"` | `"driver_resume"` | `"binding_check"` | `"observation_save"`）、`sessionId`、`recovery`（`"refresh_session"`）及 **`unarchived: true`（仅当 `thread/unarchive` 确已返回成功时输出，供 T02 作为“已取消归档”的直接证据，不得仅凭 `phase="thread_resume"` 推断）**。
   - **404**：`room_not_found` / `channel_not_found` / `member_not_found`。
   - **409**：`member_resume_unsupported`（`rejected`）、`session_not_found`（`rejected`）、`session_resume_unarchive_unsupported`（`-32601`，`rejected`，`phase="thread_unarchive"`）、`session_error`（取消归档前 `rejected`；取消归档后 `outcome="partial"`, `unarchived=True`, `phase="session_state_check"|"thread_resume"`）、`session_resume_rejected`（仅确有远端拒绝或非可用返回；取消归档前 `rejected`；取消归档后 `outcome="partial"`, `unarchived=True`, `phase="thread_resume"`）、`session_binding_changed`（`driver.resume_session` 成功后校验失败：`outcome="partial"`, `phase="binding_check"`, `recovery="refresh_session"`）。
   - **503**：`session_identity_mismatch`（保留 503；取消归档后 `outcome="partial"`, `unarchived=True`, `phase="session_state_check"|"thread_resume"`, `recovery="refresh_session"`）、`codex_daemon_unavailable`、`antigravity_unavailable`、`grok_unavailable`、`runtime_unavailable`、`session_resume_unknown`（超时/断连/ACP 未确认或写库失败：`outcome="unknown"` 或 `"partial"`，`phase` 精确标注，`unarchived=True` 仅在取消归档成功后附带，`recovery="refresh_session"`）。

3. **部分成功与未知结果处理**
   - 取消归档成功后的状态异常、身份不一致、加载拒绝或超时均保留 `unarchived=True` 与阶段信息，并清理 `_subscribed_threads`，不自动重新归档或重复调用写操作。
   - 不可抢占边界：`MemberService.resume` 会话锁等待、`self.scope.write()` 事务与阻塞系统调用/子进程回收无法在 60s 边界精确抢占，客户端先超时仍按结果未知处理。

4. **运行命令与结果**（本机运行时正在运行 `conflua.exe` 导致 `uv run --locked` 无法覆盖可执行文件，故按 `--no-sync` 使用锁定环境运行）
   - `uv run --locked --no-sync pytest`：**724 passed in 15.54s**（含更新后的 `test_resume.py` 7 项、`test_member_resume.py` 6 项、`test_timeouts.py` 14 项、`test_acp_adapter.py` 9 项、`test_antigravity_driver.py` 10 项、`test_router.py` 5 项、`test_persistent_rpc.py` 4 项、`test_processes.py` 13 项）。
   - `uv run --locked --no-sync mypy src tests`：**Success: no issues found in 312 source files**。
   - `uv run --locked --no-sync mypy migrations`：**Success: no issues found in 4 source files**。
   - `uv run --locked --no-sync ruff check .`：**All checks passed!**
   - `uv run --locked --no-sync ruff format --check .`：**685 files already formatted**。
   - `git diff --check -- src tests`：通过（退出码 0）。

5. **未运行项与风险**
   - 未运行真实 Codex daemon / Antigravity / Grok 进程及 HTTP 接口联调（依 `tests/README.md` 准入原则不在单元/集成测试中使用 `TestClient` 或故障注入断言，待 T02 完成及 T03 验证阶段隔离实测）。
   - 前端未改动（属于 T02 范围），`pnpm` 前端检查未运行。
