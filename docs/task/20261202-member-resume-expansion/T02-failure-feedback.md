# Task / 子任务 T02：恢复失败提示

最后修改时间: 2026-12-02 14:48:00

## 审查状态

修订 3 已接受。中级开发已完成 `MRE-T02-20261202-01` 实施，待架构审查。

## 父任务与范围

- [意图](../../intent/20261202-member-resume-expansion.md)、[总计划](../../plan/20261202-member-resume-expansion.md)，方案修订 3；验收 A03、A04。
- 直接依赖 T01 accepted 的具体错误契约与工作区版本。可写范围：`web/src/domains/room/useMemberResume.ts`、`web/src/services/api.ts`、中英文 i18n（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）、必要的现有前端测试（`web/tests/domains/room/useMemberResume.test.ts`、`web/tests/services/api.test.ts`）及本任务记录；若需改后端先交主责协调。
- 前端解码契约与恢复专用错误映射：
  - 在 `web/src/services/api.ts` 扩展 `ApiErrorBody`、`ApiClientErrorOptions`、`ApiClientError.phase` 及 `normalizeApiError`，正确解码服务端返回的 `phase`（以及既有 `outcome`、`sessionId`、`recovery`、`requestId`）。
  - 在 `useMemberResume`（或专用恢复错误描述辅助函数，不改变其他调用方对 `describeApiError` 的既有测试预期）**先按 `outcome === "partial"` + `phase` + `code` 与 `outcome === "unknown"` 分派**，再处理 `describeApiError` 与安全回退，避免 `isUnknownWrite` 将 409 `partial` 当作普通失败或使 503 `partial` 丢失阶段信息。
  - 显式处理客户端 `ApiClientError` 的 `kind === "timeout"`、`kind === "network_error"` 及 `kind === "contract_mismatch"`（这些情况下 `code` 为 `undefined`）：统一走 `errors.memberResumeUnknown` 提示“操作结果待确认，请先刷新核查会话状态”，不得声称必然失败或自动重复恢复；也不向用户暴露后端原始内部异常文本。
- 分阶段文案与 i18n 中英文对齐：
  - 补齐后端已返回但当前缺失的码：`antigravity_unavailable`、`grok_unavailable`、`runtime_unavailable`。
  - 新增/完善恢复与部分成功文案：
    - `session_resume_unarchive_unsupported`（提示运行时版本不支持取消归档及下一步）；
    - `outcome === "partial"` 分阶段文案：`session_binding_changed`（`phase="binding_check"`，如实说明“原会话可能已恢复，但成员绑定的会话已变化，请刷新核查”）、`session_error`（说明已取消归档但会话处于异常状态，请刷新并在原会话排查，不误报为远端拒绝）、`session_identity_mismatch`（说明已取消归档但身份未核验，请刷新核查）、`session_resume_rejected`（`phase="thread_resume"`，说明已取消归档但加载未被接受）、`phase="observation_save"`（说明原会话已恢复但保存观测状态失败，请刷新同步）；
    - `outcome === "unknown"` 分阶段文案：只有后端明确证实已取消归档，才能提示“已取消归档，但加载结果待确认”；`phase="thread_resume"` 本身不能证明已取消归档，无明确证据时和客户端超时/断网均走 `memberResumeUnknown`；
    - 核对已有 `session_error`、`session_resume_rejected`、`session_resume_unavailable` 在恢复场景下原因与下一步清晰且中英文一致。
- 保留已有 `HTTP_TIMEOUT_MS.runtime`（60s）超时、频道切换的作用域保护、恢复中防重入和 `pending` 清理；保持恢复请求失败与 `finally` 刷新失败各自提示。新增测试仅覆盖必要用户行为。

## 交接与接收

- 中级开发接手 `MRE-T02-20261202-01`，基线 `fcdf580` 加共享工作区中已核对的 T01 HTTP 恢复响应。主责接受前端所需契约，T01 内部审查继续进行。仅 `unarchived === true` 是确认已取消归档的证据。
- 权威工作区：`D:/SourceCodes/mywork/conflua`；交付记录写本文件并按实际派发消息引用回报主责。

## 进展与交付

- 接收记录：中级开发按架构 `seq:62` 接收修订 3。基线为 `fcdf580` 加共享 T01 响应，核对时 `exception_handlers.py` 与成员 `service.py` 的工作区 Git blob 分别为 `78b898d4` 和 `082cd1fd`。
- 实际 diff 涉及 6 个前端文件（+197 / −24）及本任务记录。`services/api.ts` 解码 `phase`、布尔 `unarchived`。`domains/room/useMemberResume.ts` 区分绑定变化、观测状态保存失败、取消归档后的加载结果及客户端未知结果，沿用请求 ID、60 秒预算、防重入和最终刷新。`i18n/en.ts`、`i18n/zh-CN.ts` 补充对应原因及下一步。`tests/domains/room/useMemberResume.test.ts` 和 `tests/services/api.test.ts` 覆盖 Toast 分派、刷新失败单独报告，以及字符串 `"true"` 不构成取消归档证据。
- 在 `web/` 使用现有依赖执行 `corepack.cmd pnpm run test tests/domains/room/useMemberResume.test.ts tests/services/api.test.ts`，41/41 通过。全量 `corepack.cmd pnpm run test`，52 个文件、396/396 通过。`corepack.cmd pnpm run typecheck`、6 个改动文件的 ESLint 与 Prettier 检查及 `git diff --check -- web` 均通过。
- 验证覆盖 HTTP 拦截器、前端恢复操作与 Toast store。浏览器可视检查与真实 Codex、Antigravity、Grok 会话恢复留给 T03 集成验证。
