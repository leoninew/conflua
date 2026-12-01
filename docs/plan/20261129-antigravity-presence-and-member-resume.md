# Plan / 计划：Antigravity 离线状态诚实化与成员会话恢复能力
最后修改时间: 2026-11-29 15:58:00

## Review status / 审查状态

Accepted（修订 1；`T01`、`T02` 均已通过架构复核并标记 `accepted`，`A01`–`A05` 整体验收完成，待用户确认是否提交）。

## Intent basis / 意图依据

- 意图文档：[docs/intent/20261129-antigravity-presence-and-member-resume.md](../intent/20261129-antigravity-presence-and-member-resume.md)（已接受）。
- 已确认目标与约束：
  - 未建立当前进程托管 worker 的 Antigravity 会话使用 `offline`（「离线」）诚实展示，不再硬编码 `idle`，并补齐 `ManagedAcpSession.submit_prompt` `became_active` 回调；
  - 合并为单个实现任务（`T01`）闭环实现前后端，覆盖双运行时（Antigravity + Codex）单成员显式恢复能力（HTTP / Client / CLI / MCP + Web）；
  - 前端仅针对单个成员提供恢复，在成员列表行 hover（兼 `:focus-within`）操作区提供「恢复」入口；
  - 不改 SQLite Schema、不新增频道级批量恢复、不改热重载策略、不触碰其他频道 `20261129-member-session-terminal*` 文档。

## Technical decisions / 技术设计与决策

### 1. 领域与 DTO 状态语义（零 Schema 变更）

- **`SessionStatus`（`src/conflua/application/dto/members.py`）**：
  - 扩展为 `Literal["unavailable", "offline", "idle", "active", "error"]`。
  - **`SessionInfo.usable`**：`return not self.archived and self.status in {"idle", "active", "offline"}`。
    - 磁盘上存在且未归档的离线 Antigravity 会话属于 `usable=True`，因此「添加成员 → 绑定已有会话」与 `_binding_info` 校验继续畅通无阻。
  - **`SessionInfo.presence`**：
    - `self.archived or self.status in {"unavailable", "error"}` → `"unknown"`
    - `self.status == "offline"` → `"offline"`
    - `self.status == "idle"` → `"available"`
    - `self.status == "active"` → `"busy"`
  - **`SessionInfo.unavailable_reason` / `unavailable_reason_code`**：仅在 `not self.usable`（即 `archived`/`error`/`unavailable`）时返回非空，`offline` 返回 `None`。
- **`MemberService.activity(info)`（`src/conflua/application/members/service.py`）**：
  - `antigravity`：`offline` → `"Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管"`；
  - `codex`：`offline` → `"共享 Codex 会话离线"`。
- **新增业务错误 `SessionResumeRejectedError`（`src/conflua/application/errors/members.py`）**：
  - 与 `SessionInterruptRejectedError`、`SessionModelRejectedError` 对称，携带 `code: str`（如 `session_not_found`、`session_archived`、`session_error`、`session_resume_rejected`）；
  - `MemberService.resume()` 将其映射为 `RoomConflictError(str(exc), code=exc.code)`（HTTP `409`）；传输/配置/超时不可用统一抛出 `SessionUnavailableError`（HTTP `503`）。

### 2. 双运行时 `resume_session` 驱动设计

- **端口扩展**：
  - `AgentRuntimeAdapter`（`src/conflua/application/runtimes/ports.py`）、`SessionDriver`（`src/conflua/application/members/sessions.py`）、`RuntimeRouter`（`src/conflua/infrastructure/runtimes/router.py`）新增：
    ```python
    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo: ...
    ```
  - `RuntimeRouter.resume_session` 经 `_adapter_for_session(session_id).resume_session(session_id, cwd=cwd)` 分发并调用 `self.register(info.id, info.runtime)`。
- **Antigravity / ACP（`src/conflua/infrastructure/acp/adapter.py` & `session.py`）**：
  - `list_sessions`（L247）、`find_session`（L278）、`inspect_sessions`（L411）：当 `session_id` 在 `session/list` 中存在但当前不在活跃 `self._workers` 时，统一返回 `status="offline"`（不再硬编码 `status="idle"`）。
  - `ManagedAcpSession.submit_prompt`（L191–218）：插入 `self._pending_prompts[req_id] = future` 前记录 `became_active = not self._pending_prompts`；若 `became_active` 且 `self._on_activity_change is not None`，立即安全触发 `self._on_activity_change(self.session_id)`（与 `became_idle` 对称）。
  - `AcpRuntimeAdapter.resume_session(session_id, *, cwd=None) -> SessionInfo`：
    1. 加锁检查 `worker = self._workers.get(session_id)`，若 `worker is not None and worker.is_alive`，**幂等直接返回 `worker.snapshot()`**（绝不打断运行中轮次）；
    2. 调用 `summary = self._find_summary(session_id)` 核验历史会话确实存在：若 `summary is None`，抛出 `SessionResumeRejectedError(f"{self._dialect.display_name} 中不存在该会话或会话已失效", code="session_not_found")`（绝不静默新建或复活不存在的会话）；
    3. 解析 `resolved_cwd = cwd or summary.cwd`（若仍为 `None` 抛出 `SessionResumeRejectedError(..., code="session_not_found")`）；
    4. 调用 `worker = self._open_worker(session_id, resolved_cwd)` 并返回 `worker.snapshot()`（返回实时 `status="idle"` 与当前 `model`）；
    5. 异常映射：`AcpRejectedError` → `SessionResumeRejectedError(..., code="session_resume_rejected")`；`(AcpConfigurationError, FileNotFoundError, PermissionError)` → `SessionUnavailableError(..., code=self._dialect.unavailable_error_code)`；其余传输/超时异常 → `SessionUnavailableError(..., code="session_resume_unavailable")`。
- **Codex（`src/conflua/infrastructure/codex/driver.py`）**：
  - `CodexDriver.resume_session(session_id, *, cwd=None) -> SessionInfo`（`del cwd`）：
    1. 经 `with self._rpc() as rpc:` 读取 `info = self._read_thread_summary(rpc, session_id)`；若 `RpcRejectedError` 且线程不存在，抛出 `SessionResumeRejectedError("Codex 中不存在该会话或会话已失效", code="session_not_found")`；
    2. 核对 `info.id == session_id`（不匹配抛 `SessionUnavailableError(..., code="session_identity_mismatch")`）；
    3. 若 `self._has_thread_history(rpc, session_id, archived=True)`，抛出 `SessionResumeRejectedError("会话已归档，无法恢复", code="session_archived")`；
    4. 若 `info.status == "error"`，抛出 `SessionResumeRejectedError("会话状态异常，无法恢复", code="session_error")`；
    5. 若 `info.status in {"idle", "active"}`（已加载），调用 `self._ensure_subscribed(rpc, session_id, info, resume_unloaded=False)` 并幂等返回（不打断运行中轮次）；
    6. 否则调用 `resumed = rpc.call("thread/resume", {"threadId": session_id, "excludeTurns": True})`：
       - 若 `RpcRejectedError` → `SessionResumeRejectedError("Codex 拒绝恢复该会话", code="session_resume_rejected")`；
       - 解析 `updated = self._session_from_resume(resumed)`，校验 `updated is not None and updated.id == session_id and updated.status in {"idle", "active"}`（否则抛 `SessionResumeRejectedError(..., code="session_resume_rejected")`），若 `self._persistent` 则 `self._mark_subscribed(session_id)` 并返回 `updated`；
    7. 配置/权限异常 → `SessionUnavailableError(..., code="codex_daemon_unavailable")`；连接/超时异常 → `SessionUnavailableError(..., code="session_resume_unavailable")`。

### 3. 应用层服务与锁/事务边界（`src/conflua/application/members/service.py`）

- **`MemberService.resume(room_id: str, member_id: str) -> ChangedMember`**：
  1. **短读事务**：解析 `(room, channel)` 与活跃 `member`；若 `member.kind != "agent" or not member.session_id`，抛出 `RoomConflictError("该成员不支持恢复会话", code="member_resume_unsupported")`；记录 `session_id = member.session_id` 与 `working_path = repos.channels.working_path(room.id, channel.id, workspace_path=room.workspace_path)`；
  2. **退出数据库事务，进入 `with self.guard.session(session_id):`**：
     - 调用 `info = self.driver.resume_session(session_id, cwd=working_path)`；
     - 捕获 `SessionResumeRejectedError` 转抛 `RoomConflictError(str(exc), code=exc.code)`；
  3. **短写事务**：
     - 重新加载当前频道成员校验该成员仍活跃且仍绑定同一 `session_id`（若已解绑/换绑/删除，抛 `RoomConflictError("成员会话已变化，请刷新后重试", code="session_binding_changed")`）；
     - 计算 `observed_at = datetime.now(UTC)`、`cutoff = observation_cutoff(observed_at)`、`activity = self.activity(info)`；
     - 遍历 `self._active_bindings(repos)` 中所有绑定了 `session_id` 的活跃频道成员，调用 `repos.members.save_observation(...)` 并按 `member_changed` / `session_changed` 追加 `"member"` / `"session"` 事件（保证跨频道共享同一会话同步上线）；
     - 读取当前频道更新后的 `member` 与 `build_metadata(repos, room.id, channel.id)`，返回 `ChangedMember`。

### 4. 对外接口对齐（HTTP / Client / CLI / MCP）

- **HTTP（`src/conflua/interfaces/http/members/routes.py`）**：
  - 新增 `POST /api/channel/{channel_id}/member/{member_id}/resume`（状态码 `200`，响应模型 `ChangedMember`），与 `/member/{member_id}/interrupt` 对称。
- **Client（`src/conflua/interfaces/client.py`）**：
  - 新增 `member_resume(member_id: str) -> ApiResult`（`POST {self._member_path(member_id)}/resume`）。
- **CLI（`src/conflua/interfaces/cmds/member.py` & `cli.py`）**：
  - 新增 `conflua member resume <member_id>` 子命令（与 `conflua member interrupt <member_id>` 对称）。
- **MCP（`src/conflua/interfaces/mcp.py`）**：
  - 注册 `member_resume(channel_id: str, member_id: str)` 工具、加入 `strict_tools`（或对应工具清单，核对 `member_interrupt` 位置保持完全一致）并更新 MCP instructions 说明。

### 5. 前端交互与状态边界（仅单成员 hover 入口）

- **API（`web/src/services/roomApi.ts`）**：
  - 新增 `resumeRoomMember(roomId: string, memberId: string, channelId?: string): Promise<ChangedMember>`（调用 `POST /api/channel/{channelId}/member/{memberId}/resume`）。
- **侧边栏 hover 动作映射（`web/src/domains/room/memberSidebarAction.ts`）**：
  - 扩展 `MemberSidebarAction = "interrupt" | "edit-delete" | "resume-delete" | "delete" | undefined`：
    - `member.presence === "busy" && member.sessionId` → `"interrupt"`；
    - `(member.presence === "offline" || member.presence === "unknown") && member.sessionId` → `"resume-delete"`；
    - `member.presence === "offline" || member.presence === "unknown" || !member.sessionId` → `"delete"`；
    - `member.presence === "available"` → `"edit-delete"`。
- **单成员恢复 Composable（`web/src/domains/room/useMemberResume.ts`，参照 `useMemberInterrupt.ts`）**：
  - 维护按 `[roomId, channelId, memberId]` 维度的并发防重入集合 `resumingMemberIds`；
  - 仅在 `member.kind === "agent" && !member.deletedAt && member.sessionId && (member.presence === "offline" || member.presence === "unknown")` 时允许触发；
  - 成功时弹 `toasts.success({ key: "notice.memberResumed", params: { name: member.name } })`；失败时弹 `toasts.error(describeApiError(caught, "errors.memberResume"))`；
  - `finally` 中在同频道作用域下调用 `refresh(currentRoom, currentChannel)`（或同步返回 `metadata` 并刷新模型目录）后释放 `pending`。
- **`MemberPanel.vue` & `room.css` & `RoomPage.vue`**：
  - `MemberPanel.vue` 新增 prop `resumingMemberIds: string[]` 与 emit `resume: [member: Member]`；
  - 当 `memberSidebarAction(member) === "resume-delete"` 时，在 `.sidebar-member-actions`（hover / `:focus-within` 展示）渲染「恢复」（主色 `.sidebar-member-resume-button`，`:disabled="busy || resumingMemberIds.includes(member.id)"`）+「删除」两个按钮；
  - `RoomPage.vue` 接入 `useMemberResume` 并传递 `:resuming-member-ids` 与 `@resume="resumeMember"`；
  - `RoomSetupDialog.vue:477`：候选会话状态文案补齐 `offline` 分支（`session.presence === "offline"` 返回 `t("sidebar.offline")`），避免把离线 Antigravity 候选显示为「空闲」；
  - `useSessionModels.ts` 保持 `isModelEligibleMember` 仅允许 `available | busy`，防止页面自动拉模型时静默唤醒离线 Antigravity worker。
- **i18n（`web/src/i18n/zh-CN.ts` & `en.ts`）**：
  - 中英文成对新增：`sidebar.resume`（「恢复」/「Resume」）、`sidebar.resumeMember`（「恢复 {name}」/「Resume {name}」）、`notice.memberResumed`（「已恢复 {name} 的会话」/「Resumed {name}'s session」）、`errors.memberResume`（「恢复成员会话失败」/「Failed to resume member session」），以及后端新增错误码映射（`errors.member_resume_unsupported`、`errors.session_resume_rejected`、`errors.session_resume_unavailable`）。

## Implementation steps / 实施步骤

1. **T01（前后端统一实现 → `开发2`）**：
   - 后端完成 `SessionStatus`/`SessionInfo` 扩展、`ManagedAcpSession` `became_active` 回调、`AcpRuntimeAdapter` `offline` 语义与 `resume_session`、`CodexDriver.resume_session`、`RuntimeRouter`、`MemberService.resume`、HTTP/Client/CLI/MCP 对齐及完整后端单测（对应 `A01`、`A02` 后端、`A03`）。
   - 前端完成 `resumeRoomMember`、`memberSidebarAction` `"resume-delete"`、`useMemberResume`、`MemberPanel` hover 按钮、`RoomPage` 集成、`RoomSetupDialog` 离线标签、i18n 中英对齐及完整前端单测（对应 `A02` 前端、`A04`）。
   - 跑通前后端全量门禁，经 `@架构` 独立代码与门禁复审后标记 `accepted`。
2. **T02（独立回归测试与页面终验 → `测试`）**：
   - 在 `T01` `accepted` 后执行独立全仓静态检查、单测与集成测试、`git diff --check`，并在 Chromium 浏览器复验离线状态展示、hover 恢复交互、错误提示及已有会话绑定，写入 `docs/verification/20261129-antigravity-presence-and-member-resume.md`（对应 `A05`）。

## Files to change / 修改范围

- **T01 修改范围（后端）**：
  - `src/conflua/application/dto/members.py`
  - `src/conflua/application/errors/members.py`
  - `src/conflua/application/members/sessions.py`
  - `src/conflua/application/members/service.py`
  - `src/conflua/application/runtimes/ports.py`
  - `src/conflua/infrastructure/acp/session.py`
  - `src/conflua/infrastructure/acp/adapter.py`
  - `src/conflua/infrastructure/codex/driver.py`
  - `src/conflua/infrastructure/runtimes/router.py`
  - `src/conflua/interfaces/http/members/routes.py`
  - `src/conflua/interfaces/client.py`
  - `src/conflua/interfaces/cmds/member.py`
  - `src/conflua/interfaces/mcp.py`
  - 后端单测：`tests/unit/infrastructure/test_acp_*.py` / `test_antigravity_*.py`、`tests/unit/infrastructure/test_codex_driver.py`、`tests/unit/infrastructure/test_runtime_router.py`、`tests/unit/application/test_member_service.py`（或对应成员测试文件）、`tests/unit/interfaces/test_members.py`、`test_cli_client.py`、`test_mcp_catalog.py`（按仓库实际测试文件名对齐更新/新增）。
- **T01 修改范围（前端）**：
  - `web/src/services/roomApi.ts`
  - `web/src/domains/room/memberSidebarAction.ts`
  - `web/src/domains/room/useMemberResume.ts`（新建）
  - `web/src/domains/room/MemberPanel.vue`
  - `web/src/domains/room/RoomPage.vue`
  - `web/src/domains/room/RoomSetupDialog.vue`
  - `web/src/domains/room/room.css`
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 前端单测：`web/tests/services/roomApi.test.ts`、`web/tests/domains/room/memberSidebarAction.test.ts`、`web/tests/domains/room/useMemberResume.test.ts`（新建）、`web/tests/i18n.test.ts`。
- **共享写入与隔离约束**：
  - 不修改 SQLite Schema / Alembic 迁移；
  - 禁止触碰其他频道未跟踪的 `docs/*/20261129-member-session-terminal*` 文件；
  - 未获用户明确授权前禁止执行 `git add` / `git commit` / `git push`。

## Tasks and coordination / 子任务与协调

### Coordination / 协调信息

- 方案修订：1。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：`架构`（`0SCCZAP1M01ZR`，会话 `dbcd3029-aafc-4a2e-b8c3-c01ce1bfa737`）。
- 阶段授权：用户已于 2026-11-29 频道 `seq: 201` 与 `seq: 209` 授权完成意图、计划、派发并实施合并后的单个任务与整体验收（不含未授权 Git 提交/推送）；执行者在各自 task 文档的「接收与进展」「交付与审查」章节回报事实并通过 Conflua 频道 `@架构` 汇报。

### Task definitions / 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [T01-antigravity-offline-and-member-resume.md](../task/20261129-antigravity-presence-and-member-resume/T01-antigravity-offline-and-member-resume.md) | 无（基线 `ecd0040`） | Antigravity 未托管 `offline` 语义与 `became_active` 回调、双运行时 `resume_session` 驱动/服务/HTTP/Client/CLI/MCP、Web 单成员 hover 恢复交互与文案，以及前后端全量门禁通过 | A01、A02、A03、A04 |
| T02 | [T02-integration-and-verification.md](../task/20261129-antigravity-presence-and-member-resume/T02-integration-and-verification.md) | T01 accepted（架构复审通过后的工作区版本） | 独立全仓后端/前端门禁、`git diff --check`、Chromium 浏览器复验（离线态展示、hover 恢复、防重入/错误提示、绑定已有会话）与验证报告 `docs/verification/20261129-antigravity-presence-and-member-resume.md` | A05 |

### Execution registry / 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发2（`0SCCFNENW00DE`） | `MR01-20261129-dev2-01` | 基线 `ecd0040` 工作区快照（含 `seq: 218` `room.css` 返工）；[T01](../task/20261129-antigravity-presence-and-member-resume/T01-antigravity-offline-and-member-resume.md) | 2026-11-29 15:51 返工复审通过：`room.css` 补齐 `.sidebar-tree-item:focus-within` 显隐与状态隐藏，`eslint`/`prettier`/`git diff --check` 全绿，重新标记 `accepted` |
| T02 | accepted | 测试（`0SCDT9N4803SA`） | `MR02-20261129-qa-01` | 基线 `ecd0040` + `T01 accepted`（含 `seq: 218`）；[验收报告](../verification/20261129-antigravity-presence-and-member-resume.md) | 2026-11-29 15:58 终验复核通过：`A01`–`A05` 全部达成，后端 679 项 / 前端 318 项测试与门禁全绿，Chromium 悬浮与键盘焦点复验通过 |

### DAG and integration / DAG 与集成

```mermaid
flowchart LR
    T01["T01 Antigravity 离线态与双运行时单成员恢复（前后端）"] --> T02["T02 独立回归测试与页面终验"]
```

- 合法执行顺序：`T01`（`开发2` 闭环实现前后端并交付）→ `架构` 独立复审并标记 `T01 accepted` → 派发 `T02`（`测试` 独立全仓检查与 Chromium 终验）→ `架构` 复核验证证据并向 `@用户` 汇报验收结论与建议 commit message。

### Assignment history / 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-29 15:18:00 | T01 | `MR01-20261129-dev2-01` | 开发2（`0SCCFNENW00DE`） | 依据 `seq: 201`、`seq: 209` 用户授权与基线 `ecd0040`，派发前后端合并单任务实现。 |
| 2026-11-29 15:40:30 | T01 | `MR01-20261129-dev2-01` | 架构（`0SCCZAP1M01ZR`） | 读取 `seq: 214` 交付与完整 diff，独立复跑前后端门禁全绿，标记 `T01` 为 `accepted`。 |
| 2026-11-29 15:40:30 | T02 | `MR02-20261129-qa-01` | 测试（`0SCDT9N4803SA`） | 前置 `T01` 已 `accepted`，依据 `seq: 201` 验收授权派发独立终验与页面复验。 |
| 2026-11-29 15:47:10 | T01 | `MR01-20261129-dev2-01` | 架构（`0SCCZAP1M01ZR`） | 依据 `seq: 216` QA 证据将 `T01` 置为 `running`，安排 `开发2` 沿用验证授权定向修复 `web/src/domains/room/room.css` 成员行 `:focus-within` 展示逻辑。 |
| 2026-11-29 15:51:00 | T01 | `MR01-20261129-dev2-01` | 架构（`0SCCZAP1M01ZR`） | 核对 `seq: 218` `room.css` 返工 diff 并独立复跑 `eslint`/`prettier`/`git diff --check` 全绿，重新标记 `T01` 为 `accepted`，放行 `@测试` 复验。 |
| 2026-11-29 15:58:00 | T02 | `MR02-20261129-qa-01` | 架构（`0SCCZAP1M01ZR`） | 复核 `seq: 222` 终验回报与验证报告，确认 `A01`–`A05` 全部达成，标记 `T02` 为 `accepted`，整体验收闭环。 |

## Verification plan / 检查与验证安排

- **T01 开发门禁（Windows 统一加 `--no-sync`）**：
  - 后端：`uv run --locked --no-sync mypy src tests migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest`
  - 前端：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- **T01 架构复审**：核对全部变更 diff（确认零越界、锁/事务边界、不静默新建会话、不静默唤醒离线 worker）并独立复跑关键门禁。
- **T02 独立终验（`测试`）**：全仓前后端静态检查与测试、`git diff --check`、FastAPI/SQLite 或实时接口冒烟、Chromium 浏览器复验（离线态展示、hover「恢复」按钮展示与点击恢复流程、绑定已有 Antigravity 候选「离线」标签、错误提示）。

## Risks and recovery / 风险与恢复

- **测试替身兼容性**：已有后端单元测试中的假 `SessionDriver` / `AgentRuntimeAdapter` 若未实现 `resume_session`，`mypy` 与单测会立即暴露，由 `T01` 同步补齐协议实现与用例。
- **既有断言调整**：原测试中若断言 Antigravity 未托管 `list_sessions`/`find_session`/`inspect_sessions` 返回 `status="idle"` 或 `presence="available"`，需对照本计划 `A01` 语义更新为 `status="offline"` / `presence="offline"`，并新增回归断言覆盖。
- **回滚安排**：无数据库迁移变更；如验收发现重大回归，可直接通过工作区还原回滚至基线 `ecd0040`。

## User review notes / 用户审查记录

- 2026-11-29（`seq: 201`、`seq: 209`）：用户授权记录意图、制定计划、合并为单个任务推进实现并完成验收，明确采用 `offline` 离线态、仅针对单个成员在 hover 时提供恢复入口。本总计划修订 1 与 `T01`、`T02` 方案标记 `Accepted` 并立即派发 `T01`。
