# Plan / 计划：扩大成员会话恢复范围

最后修改时间: 2026-12-02 14:55:00

## 审查状态

Accepted；用户频道 `seq:57` 授权开始实施，采用修订 3 及 `seq:49` 的证据边界。

## 意图依据

[意图](../intent/20261202-member-resume-expansion.md) A01–A06；频道 `0SDCNT68R03J2` 用户 `seq:35`（引用 `seq:16`）、评审 `seq:40`/`seq:45` 与确认 `seq:43`；原归档恢复实测见频道 `seq:13`。

## 技术决策与边界

1. **Codex 取消归档与可证明状态核验**：
   - `CodexDriver.resume_session` 仅在 `thread/read` 返回 `idle`/`active`（已加载且可证明未归档）时跳过归档历史检查；当 `thread/read` 返回 `notLoaded`（`unavailable`）或被拒绝时，`notLoaded` 本身不能区分已归档与未加载，必须通过可证明的归档查询（如共享 deadline 约束下的 `_has_thread_history(..., archived=True)`）确认确属归档后再调用 `thread/unarchive`，不得为提速假定未归档。
   - 取消归档后复核 `same_session_id` 与状态后再走 `thread/resume` / 订阅路径。`_subscribed_threads` 仅在最终确认加载可用（`idle`/`active`）后标记，异常或部分失败时保持清理；运行中轮次保持幂等，不中断。
2. **保持既有状态码与正交的部分成功/阶段契约（T01 → T02）**：
   - 保留现有 HTTP 状态码与既有 `code` 语义，不破坏外部调用方兼容性；通过组合 `code` + `outcome`（`"rejected"` | `"partial"` | `"unknown"`）+ `phase` + `sessionId` + `recovery` 表达已确认阶段：
     - **409 拒绝/部分成功**：
       - `member_resume_unsupported`、`session_not_found`、`session_resume_unarchive_unsupported`（`-32601` 不支持取消归档，`outcome: "rejected"`、`phase: "thread_unarchive"`）。
       - `session_error`（取消归档前：`outcome: "rejected"`；取消归档后发现 `systemError`：保留 `code: "session_error"` 409，附 `outcome: "partial"`、`phase: "session_state_check"`、`sessionId`、`recovery: "refresh_session"`，不误标为远端拒绝）。
       - `session_resume_rejected`（仅在远端 RPC 确有拒绝或返回非可用状态时使用；取消归档前 `outcome: "rejected"`，取消归档后附 `outcome: "partial"`、`phase: "thread_resume"`、`sessionId`、`recovery: "refresh_session"`）。
       - `session_binding_changed`（在 `driver.resume_session` 成功后校验发现绑定变化时：保留 `code: "session_binding_changed"` 409，附 `outcome: "partial"`、`phase: "binding_check"`、`sessionId`、`recovery: "refresh_session"`，文案须如实提示“原会话可能已恢复，但成员绑定已变化”而非“加载失败”）。
     - **503 不可用/部分成功/未知结果**：
       - `session_identity_mismatch`（**保留既有 `SessionUnavailableError` 503**，避免改变既有 HTTP 契约；取消归档后发生时附 `outcome: "partial"`、`phase: "session_state_check"` 或 `"thread_resume"`、`sessionId`、`recovery: "refresh_session"`）。
       - `codex_daemon_unavailable`、`antigravity_unavailable`、`grok_unavailable`、`runtime_unavailable`、`session_resume_unavailable`。
       - `session_resume_unknown`（503，`outcome: "unknown"`，`phase`，`sessionId`，`recovery: "refresh_session"`）：超时、断连、ACP 阶段未确认或 `thread/unarchive` 成功后加载/写库（`phase: "thread_resume"` / `"observation_save"`）结果未明；写库失败（`phase: "observation_save"`）需提示原会话可能已恢复、刷新同步状态。
   - 结果未知时不自动重复写入或重新归档；不要覆盖其他频道的会话绑定，保留 `MemberService.resume` 的会话锁、短事务、绑定复核和活跃绑定刷新。
3. **端到端总超时预算与并发安全**：
   - 前端 `resumeRoomMember` 沿用 `HTTP_TIMEOUT_MS.runtime`（60s）。后端 `CodexDriver.resume_session` 从入口建立单次恢复的共享 `deadline` 预算（参考 `timeouts.py` 中 `codex_daemon_restart_timeout` 留出 `<60s` 余量）：
     - 覆盖 `_try_start_daemon` 的启动等待（受剩余预算约束）、`_rpc()` 内 transport 连接与 `initialize` 握手、所有 `thread/list` 分页、`thread/read`、`thread/unarchive`、`thread/resume` 及最终状态检查；
     - 为 `CodexRpc` 协议及 `ProxyRpc.call` 补齐单次 `timeout` 参数，禁止在共享多路复用 `PersistentProxyRpc` 上修改实例级全局 `timeout` 属性，防止影响其他并发请求；
     - 显式记录不可中断边界：`MemberService.resume` 的会话锁等待、`self.scope.write()` 事务写入及阻塞系统调用无法在 60s 节点抢占中断；因此只要客户端先发生 60s 超时或断连，前端必须按结果未知处理。
4. **失败日志与 `request_id` 关联**：
   - 补齐 `MemberService.resume` 与 HTTP 异常层（不依赖无日志的 `room_exception_handler` 或误报 `"metadata unavailable"` 的 `session_unavailable_handler`）的恢复失败日志：统一记录 `request_id`、`channel_id`、`member_id`、`session_id`、`runtime`、`phase`、`outcome`、`code` 与脱敏原因。预期拒绝与预期运行时不可用记 `WARNING` 且不打重复堆栈；`unknown` 或非预期异常记 `ERROR`，并与 `RequestLoggingMiddleware` 去重。
5. **前端解码契约、Toast 与 i18n（T02）**：
   - 扩展 `web/src/services/api.ts` 中 `ApiErrorBody`、`ApiClientErrorOptions`、`ApiClientError.phase` 及 `normalizeApiError`，完整解码 `phase` 字段（同时保留 `outcome`、`sessionId`、`recovery`、`requestId`）。
   - 沿用 `useMemberResume`、既有防重入、频道切换作用域保护和 `finally` 刷新机制；在恢复专用错误映射中**先按 `outcome === "partial"` + `phase` + `code` 与 `outcome === "unknown"` 分派**，再走 `describeApiError` 或安全回退，避免 `isUnknownWrite` 将 409 `partial` 当作普通失败或将 503 `partial` 丢失阶段说明。
   - 显式处理 `ApiClientError` 的 `kind === "timeout"` / `"network_error"` / `"contract_mismatch"`（`code` 为 `undefined`），走 `errors.memberResumeUnknown` 提示先刷新核查，不声称必然失败或自动重试。仅 `phase=thread_resume` 不足以证明已取消归档；没有明确证据时不显示“已取消归档”。会话状态以最新协议结果为准，注意并发归档。
   - 补齐 `zh-CN.ts` 与 `en.ts` 中既有缺失码（`antigravity_unavailable`、`grok_unavailable`、`runtime_unavailable`）及分阶段部分成功/未知结果文案，确保原因、已确认阶段与下一步中英文一致。
6. **验证范围**：不额外建立集成测试体系；在现有后端、前端测试中选择能验证真实行为的用例，避免重造复杂 fake 和精确时间比较。真实运行时验证仅在后续验证授权及可控隔离会话条件下执行，不操作用户现有会话。

## 子任务与协调

- 方案修订：3；权威协调根和工作区：`D:/SourceCodes/mywork/conflua`；主责：架构（`0SDCNXR80034V`）。
- 授权：频道 `seq:57` 授权实施及完成必要的检查与验收；沿用 `seq:49` 的审查意见，不包含提交或推送。

| ID | 任务文档 | 直接前置任务与版本要求 | 交付与验收 |
| --- | --- | --- | --- |
| T01 | [恢复运行时](../task/20261202-member-resume-expansion/T01-resume-runtime.md) | 无；派发时登记实际基线 | 原会话恢复、错误契约、失败日志及超时边界；A01、A02、A04、A05 |
| T02 | [失败提示](../task/20261202-member-resume-expansion/T02-failure-feedback.md) | T01 的 HTTP 错误契约已审查接受，使用同一工作区的响应字段 | 中英文 Toast、超时及未知结果反馈；A03、A04 |
| T03 | [集成验证](../task/20261202-member-resume-expansion/T03-integration-verification.md) | T01、T02 accepted；使用已审查集成版本 | 对照意图检查、适用质量门禁和验证记录；A01–A06 |

| ID | 执行状态 | 执行者 | 分配编号 | 基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 高级开发（`0SDDBCJM000KP`） | `MRE-T01-20261202-01` | `fcdf580` 加后端工作区差异，交付 `seq:64` | 归档恢复、失败处理、预算及日志已复核 |
| T02 | accepted | 中级开发（`0SDCQ1W900026`） | `MRE-T02-20261202-01` | 同一错误契约与前端差异，交付 `seq:65` | 全量前端检查及可见 Toast 验证通过 |
| T03 | accepted | 架构（`0SDCNXR80034V`） | `MRE-T03-20261202-01` | T01、T02 集成工作区 | [验收证据](../verification/20261202-member-resume-expansion.md) |

主责于 14:37 核对 T01 实际响应，接受供 T02 消费的 `code/outcome/phase/sessionId/recovery/requestId` 与可选布尔字段 `unarchived`。T01 余下的内部实现与 T02 并行，T03 在两项均验收后开展。

## 检查与恢复安排

- 计划阶段检查文档链接、任务依赖与工作区差异；实现阶段按具体改动运行仓库现有相关后端测试、前端测试及 lint/typecheck，避免不必要或易随机失败的测试。
- T03 核对成功、不可恢复、部分成功/未知结果、日志与 Toast；隔离实测可用时记录运行时、操作及会话状态，不可用时明确限制，不伪造验证结果。
- 回滚时先核实实际外部会话状态；代码回滚不自动撤销已完成的取消归档，不用批量关闭或归档作为回滚手段。
