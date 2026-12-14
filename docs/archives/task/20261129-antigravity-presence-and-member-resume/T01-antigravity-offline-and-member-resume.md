# Task / 子任务 T01：Antigravity 离线状态诚实化与双运行时单成员会话恢复
最后修改时间: 2026-11-29 15:38:30

## Review status / 审查状态

Accepted（随总计划修订 1 一并接受；当前已正式派发给 `开发2`，分配编号 `MR01-20261129-dev2-01`）。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-antigravity-presence-and-member-resume.md](../../intent/20261129-antigravity-presence-and-member-resume.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261129-antigravity-presence-and-member-resume.md](../../plan/20261129-antigravity-presence-and-member-resume.md)；任务 ID：`T01`；方案修订：`1`。

## Goal and acceptance / 目标与验收

- 端到端交付前后端实现与单元测试，覆盖意图验收 **`A01`、`A02`、`A03`、`A04`**：
  - `A01`：Antigravity 未在当前进程 `_workers` 托管时诚实返回 `status="offline"` → `presence="offline"`（不再硬编码 `idle`），并补齐 `ManagedAcpSession.submit_prompt` 的 `became_active` 对称回调；
  - `A02`：「添加成员 → 绑定已有 Antigravity 会话」继续可用且候选状态显示「离线」；离线成员可直接 `@` 投递自动接管并切 `busy`；`useSessionModels` 不对 `offline` 成员自动发起 `GET /model`（避免静默拉起 worker）；
  - `A03`：双运行时（Antigravity + Codex）`resume_session` 驱动、`MemberService.resume()`（短事务 + 锁外 RPC + 跨频道同步观测）、HTTP `POST /api/channel/{channel_id}/member/{member_id}/resume`、Client、CLI（`conflua member resume`）与 MCP（`member_resume`）完整对齐；
  - `A04`：前端仅针对单个成员在左侧 `MemberPanel` 行 **hover / focus-within** 提供「恢复」入口（对已绑定 `sessionId` 且 `presence` 为 `offline`/`unknown` 的成员展示「恢复」+「删除」，未绑定成员仅展示「删除」），支持防重入、成功/失败 Toast 与刷新元数据，中英 i18n 完整对齐。

## Scope and files / 范围与文件

- **后端范围**：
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
  - 对应后端单元测试文件（含现有测试中受 `offline` 语义或 `SessionDriver` 协议新增方法影响的替身与断言更新）。
- **前端范围**：
  - `web/src/services/roomApi.ts`
  - `web/src/domains/room/memberSidebarAction.ts`
  - `web/src/domains/room/useMemberResume.ts`（新建）
  - `web/src/domains/room/MemberPanel.vue`
  - `web/src/domains/room/RoomPage.vue`
  - `web/src/domains/room/RoomSetupDialog.vue`
  - `web/src/domains/room/room.css`
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 对应前端单元测试文件（`roomApi.test.ts`、`memberSidebarAction.test.ts`、`useMemberResume.test.ts`、`i18n.test.ts` 等）。
- **非目标与隔离约束**：
  - 不修改 SQLite Schema / Alembic 迁移；
  - 不新增频道级批量恢复按钮，也不在 `MessageDetails` 额外堆砌恢复入口（仅成员列表行 hover 入口）；
  - 不改动 `uvicorn --reload` 热重载机制；
  - **严禁触碰**其他频道未跟踪的 `docs/intent/20261129-member-session-terminal.md`、`docs/plan/20261129-member-session-terminal.md`、`docs/task/20261129-member-session-terminal/`；
  - **严禁执行** `git add` / `git commit` / `git push`。

## Inputs / 输入

- 前置任务：无。
- 代码基线：`ecd0040`（`feat(channel): close unbound sessions on archive`）。
- 权威设计细则：详见总计划 [docs/plan/20261129-antigravity-presence-and-member-resume.md](../../plan/20261129-antigravity-presence-and-member-resume.md)「技术设计与决策」第 1–5 节。

## Technical decisions / 局部技术设计

1. **`SessionStatus` 与 `SessionInfo`**：
   - `SessionStatus = Literal["unavailable", "offline", "idle", "active", "error"]`；
   - `usable` 包含 `"offline"`（`not self.archived and self.status in {"idle", "active", "offline"}`）；
   - `presence`：`"offline"` → `"offline"`，`"idle"` → `"available"`，`"active"` → `"busy"`，其余（`archived` / `unavailable` / `error`）→ `"unknown"`；
   - `MemberService.activity(info)` 为 `antigravity` / `codex` 补齐 `"offline"` 文案。
2. **ACP `offline` 语义与 `resume_session`**：
   - `AcpRuntimeAdapter.list_sessions` / `find_session` / `inspect_sessions` 对存在摘要但无存活 worker 的会话统一返回 `status="offline"`；
   - `AcpRuntimeAdapter.resume_session(session_id, *, cwd=None)`：存活 worker 幂等返回 `worker.snapshot()`；否则先经 `_find_summary(session_id)` 确认会话存在（不存在抛 `SessionResumeRejectedError(..., code="session_not_found")`），再 `_open_worker(session_id, cwd or summary.cwd)` 返回 `worker.snapshot()`；
   - `ManagedAcpSession.submit_prompt` 在 `became_active`（原本无 `_pending_prompts`）时立即安全回调 `_on_activity_change(self.session_id)`。
3. **Codex `resume_session`**：
   - 核验线程存在、未归档、非 `error`；若已加载则补齐订阅并幂等返回（不打断运行中轮次）；若未加载则调用 `thread/resume(excludeTurns=True)` 并标记订阅；失败分别映射 `SessionResumeRejectedError`（`session_not_found` / `session_archived` / `session_error` / `session_resume_rejected`）与 `SessionUnavailableError`（`codex_daemon_unavailable` / `session_resume_unavailable`）。
4. **`MemberService.resume(room_id, member_id)`**：
   - 短读事务校验活跃 Agent 成员及 `session_id` / `working_path` → 退出事务并加 `self.guard.session(session_id)` 调用 `self.driver.resume_session(session_id, cwd=working_path)` → 短写事务校验绑定未变化，遍历 `_active_bindings(repos)` 为该 `session_id` 的所有活跃频道绑定落库 `save_observation()` 并推送 `"member"`/`"session"` 事件，返回 `ChangedMember`（含最新 `metadata`）。
5. **接口与前端 hover 交互**：
   - HTTP：`POST /api/channel/{channel_id}/member/{member_id}/resume` → `ChangedMember`；
   - Client：`member_resume(member_id)`；CLI：`conflua member resume <member_id>`；MCP：`member_resume(channel_id, member_id)`（与 `member_interrupt` 对齐注册）；
   - 前端：`memberSidebarAction` 对 `(offline | unknown) && sessionId` 返回 `"resume-delete"`；`MemberPanel.vue` 在 hover / `:focus-within` 的 `.sidebar-member-actions` 展示主色「恢复」按钮 + 「删除」按钮；`useMemberResume.ts` 参照 `useMemberInterrupt.ts` 处理防重入、Toast 与刷新；`RoomSetupDialog.vue` 离线候选显示 `t("sidebar.offline")`；`useSessionModels.ts` 保持 `isModelEligibleMember` 仅 `available | busy`。

## Implementation outline / 实施安排

1. 核对现有测试替身与代码位置，写入本文「接收与进展」接收记录。
2. 实施后端 DTO / 错误 / 端口 / ACP & Codex 适配器 / `RuntimeRouter` / `MemberService.resume` / HTTP / Client / CLI / MCP 改动并补齐后端单测。
3. 实施前端 `roomApi` / `memberSidebarAction` / `useMemberResume` / `MemberPanel` / `RoomPage` / `RoomSetupDialog` / `room.css` / i18n 改动并补齐前端单测。
4. 运行前后端全量质量门禁，修复所有静态检查或测试问题。
5. 完整填写本文「交付与审查」章节，并通过 Conflua `message_publish` `@架构` 汇报交付摘要。

## Checks and risks / 检查与风险

- 后端门禁（Windows 统一加 `--no-sync`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest`
- 前端门禁：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险注意：确保不会因为 `offline` 改动破坏「绑定已有 Antigravity 会话」与既有 `RoomSetupDialog` / `MemberPanel` 单测；确保恢复失败不会误改本地缓存状态。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md` 及 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-antigravity-presence-and-member-resume.md`（修订 1）执行登记表已登记 `T01` → `开发2`（`0SCCFNENW00DE`），分配编号 `MR01-20261129-dev2-01`；用户授权依据为频道 `seq: 201`、`seq: 209`；阶段与范围：Implementation（禁止 Git 提交/推送）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `ecd0040`。
- 可写回报位置：本文 `docs/task/20261129-antigravity-presence-and-member-resume/T01-antigravity-offline-and-member-resume.md` 的「接收与进展」「交付与审查」章节，主会话（`@架构`）直接读取该文件核对。
- 回报渠道：通过 Conflua 频道 `0SCCF2HWM02MZ` 的 `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## Reception and progress / 接收与进展

- 接收：`MR01-20261129-dev2-01`（方案修订 `1`，基线 `ecd0040`，频道 `seq: 210`）已接收；严守边界（不改 SQLite Schema、不新增批量恢复或详情页重复入口、不触碰 `20261129-member-session-terminal*`、不执行 `git add`/`git commit`/`git push`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 15:21:00 | MR01-20261129-dev2-01 / 开发2 | 已核对总计划修订 1、任务文档与前后端受影响文件，正式开工实施。 | 本文「接收与进展」 |
| 2026-11-29 15:38:00 | MR01-20261129-dev2-01 / 开发2 | 完成前后端全部开发、单元测试补齐与全量质量门禁验证，已向 `@架构` 汇报交付申请复审。 | 本文「交付与审查」与 Conflua 频道交付消息 |
| 2026-11-29 15:49:30 | MR01-20261129-dev2-01 / 开发2 | 按 `seq: 217` 仲裁完成 `web/src/domains/room/room.css` 成员行 `:focus-within` 键盘焦点定向修复并复跑前端全量门禁全绿，提交 `@架构` 复审。 | 本文「交付与审查」、频道定向返工汇报 |

## Delivery and review / 交付与审查

- 交付：`MR01-20261129-dev2-01`（方案修订 1，基线 `ecd0040`）已于 2026-11-29 15:38 完成初次交付，并于 2026-11-29 15:49 按 `seq: 217` 完成 `room.css` 成员行 `:focus-within` 键盘焦点定向返工，提请 `@架构` 复审。
- 实际变更与范围偏差：严格遵守 `T01` 范围与隔离约束（零 SQLite Schema 改动、无频道级批量恢复、无详情页重复入口、未触碰 `20261129-member-session-terminal*` 文档与 `.env.dev`、未执行 `git add`/`git commit`/`git push`）。额外同步增强 `web/src/services/roomApi.ts` 的 `CodexSession`/`fetchCodexSession` 与 `session.lookupStatus.offline` 兼容 `status="offline"` 查询回执，防止查询离线 Antigravity 会话时触发 `contract_mismatch`。
  - 后端生产代码（13 文件）：`src/conflua/application/dto/members.py`、`src/conflua/application/errors/members.py`、`src/conflua/application/members/sessions.py`、`src/conflua/application/members/service.py`、`src/conflua/application/runtimes/ports.py`、`src/conflua/infrastructure/acp/session.py`、`src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/codex/driver.py`、`src/conflua/infrastructure/runtimes/router.py`、`src/conflua/interfaces/http/members/routes.py`、`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/member.py`、`src/conflua/interfaces/mcp.py`。
  - 后端单测与替身（10 文件）：新增 `tests/unit/application/test_member_resume.py`、`tests/unit/infrastructure/codex/test_resume.py`、`tests/unit/interfaces/test_member_resume.py`；更新 `tests/unit/infrastructure/acp/test_acp_adapter.py`、`tests/unit/infrastructure/acp/test_rpc_and_session.py`、`tests/unit/infrastructure/antigravity/test_antigravity_driver.py`、`tests/unit/infrastructure/runtimes/test_router.py`、`tests/integration/test_multi_runtime_coexistence.py`、`tests/unit/interfaces/test_cli_client.py`、`tests/unit/interfaces/test_mcp_catalog.py`。
  - 前端生产代码（9 文件）：`web/src/services/roomApi.ts`、`web/src/domains/room/memberSidebarAction.ts`、`web/src/domains/room/useMemberResume.ts`（新建）、`web/src/domains/room/MemberPanel.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/RoomSetupDialog.vue`、`web/src/domains/room/room.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`。
  - 前端单测（3 文件）：新增 `web/tests/domains/room/useMemberResume.test.ts`；更新 `web/tests/domains/room/memberSidebarAction.test.ts`、`web/tests/services/roomApi.test.ts`（并经 `web/tests/i18n.test.ts` 验证中英键一致）。
- 验收：初版于 2026-11-29 15:40 经架构复审通过；`seq: 217`/`seq: 218` 成员行 `:focus-within` 返工修复于 2026-11-29 15:51 经架构核对 `room.css` diff 并独立复跑 `eslint`/`prettier`/`git diff --check` 全绿，重新标记 `accepted`，放行 `@测试` 复验。
- 版本：基线 `ecd0040` 上未提交工作区变更（按约束禁止暂存/提交/推送）。
- 检查与修复：
  - 后端（均加 `--locked --no-sync`）：`ruff check .` 全绿、`ruff format --check .` 全绿（579 files）、`mypy src tests migrations` 全绿（299 files, 0 issues）、`pytest` 全绿（**664 passed**）及 `tests/integration/test_multi_runtime_coexistence.py` 通过。
  - 前端（返工后复跑）：`pnpm run typecheck`（`vue-tsc --build`）、`pnpm run lint`（`eslint .`）、`pnpm run format`（`prettier --check .`）、`pnpm run test`（`vitest run` **43 files / 318 tests passed**）全绿。
  - 修复记录：
    - 初次交付：同步更新 `test_acp_adapter.py` / `test_rpc_and_session.py` 对 `became_active` + `became_idle` 对称活动回调的新断言，补齐 `test_router.py` / `test_multi_runtime_coexistence.py` 测试替身的 `resume_session` 实现，修正 `mcp.py` 行宽与新增单测类型标注；
    - 定向返工（`seq: 217`）：仅修改 `web/src/domains/room/room.css:1335-1349`，将状态文本隐藏与操作区显隐扩展为 `.sidebar-tree-item:is(:hover, :focus-within) .sidebar-member-controls:has(.sidebar-member-actions) .sidebar-member-status` 与 `.sidebar-tree-item:focus-within .sidebar-member-actions`，保持 `.sidebar-group-add-button` 原有 `:hover`/`:focus-visible` 行为不变。
- 未完成项与风险：无未完成项；待 `@架构` 复审后放行 `@测试` 完成 `T02` 键盘焦点复验与终验报告。
