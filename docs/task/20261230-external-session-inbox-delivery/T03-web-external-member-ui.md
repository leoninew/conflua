# Task / 子任务 T03：web-external-member-ui

最后修改时间: 2026-12-30 23:02:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261230-external-session-inbox-delivery.md`（`Accepted`）、`docs/plan/20261230-external-session-inbox-delivery.md`（`rev1`）；频道任务：`T3`（`0SPJ2CSGG0C8P`）。
- **交付目标与验收**：在 Web 前端清晰呈现 `external` 非托管外部会话状态、提供接入与切换入口、禁用不适用托管操作并补齐双语 i18n 与单测，满足 `A05`、`A07`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（契约字段已在总计划锁定，可与 `T02` 并行实施）。
  - 可写文件边界：
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/{MemberIdentity,MemberPanel,MemberActionMenuButton,MemberEditDialog,MemberExistingSessionTab,MemberTreeTooltip}.vue`
    - `web/src/domains/room/useMemberMutations.ts`
    - `web/src/i18n/{zh-CN,en}.ts`
    - `web/tests/domains/room/` 相关单测文件
- **实施步骤与检查入口**：
  1. 扩展 `roomApi.ts` 的 `Member`（`hostingMode?: "managed" | "external"`、`lastExternalSeenAt?: string | null`）、`Delivery`（`deliveryMode?: "push" | "pull"`）及 `add`/`bind`/`update` 请求载荷类型。
  2. 在 `MemberIdentity.vue` / `MemberTreeTooltip.vue` 为 `external` 成员渲染明确语义标签（如「外部会话」+ 最近活跃时间，区别于异常离线），避免用户误以为故障。
  3. 在 `MemberActionMenuButton.vue` 对 `external` 成员隐藏或禁用「恢复会话 / 关闭会话 / 中断轮次 / 活动终端」托管控制项，并提供切换「设为外部会话 / 转为 Conflua 托管」入口（对接 `PATCH /member/{mid}`）。
  4. 在 `MemberExistingSessionTab.vue` 添加已有会话时提供「以非托管外部会话接入（不接管终端进程）」可选项。
  5. 补齐 `zh-CN.ts` 与 `en.ts` 对称翻译键（含 `external_session_active`、`external_member_operation_unsupported` 错误文案）及 Vitest 单测。
  6. 必跑检查：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`，分支 `conflua/pure-rust`，基线 `28858435`（仅改动 `web/` 与本任务文档，未触碰 Rust/Python 后端，未执行 `git commit`/`git push`）。
- **实际变更与偏差**：
  - API 契约与类型（`web/src/services/roomApi.ts`）：新增 `MemberHostingMode`、`DeliveryMode`、`BindMember` 与 `bindRoomMember`；扩展 `Member`（`hostingMode?: "managed" | "external"`、`lastExternalSeenAt?: string | null`）、`Delivery`（`deliveryMode?: "push" | "pull"`）、`UpdateMember`（`hostingMode?`）与 `NewMember`（`session.kind === "existing"` 支持 `hostingMode?`）。
  - 外部会话状态展示与提示（`MemberIdentity.vue`、`MemberPanel.vue`、`MemberTreeTooltip.vue`、`MessageDetails.vue`、`memberStatusHint.ts`、`room-sidebar.css`、`room-details.css`）：为 `hostingMode === "external"` 成员展示「外部 / External」徽标、「外部会话 / External」状态（主色区分于异常离线）、`lastExternalSeenAt` 最近活跃时间与收件箱投递提示文案。
  - 托管操作守卫与模式切换（`memberSidebarAction.ts`、`MemberActionMenuButton.vue`、`MemberEditDialog.vue`、`memberDisplayName.ts`、`useMemberMutations.ts`、`useRoomResourceMutations.ts`、`useRoomSidebarBindings.ts`、`useMemberResume.ts`、`useMemberSessionClose.ts`、`MessageTimeline.vue`、`RoomPage.vue`、`RoomDialogsHost.vue`）：对 `external` 成员隐藏/屏蔽活动终端、恢复会话、关闭会话、中断轮次（含目录级批量恢复/批量关闭过滤与终端抽屉守卫）；在成员菜单与 `MemberEditDialog` 提供「设为外部会话 / 转为托管会话」切换入口（对接 `PATCH /member/{mid}`，切至 `external` 时自动关闭已打开终端，忙碌托管成员切外部时禁用并提示）。
  - 已有会话外部接入开关（`MemberExistingSessionTab.vue`、`useRoomSetupMemberState.ts`、`RoomSetupDialog.vue`、`member-session.css`）：在「已有会话」页签新增「以非托管外部会话接入（不接管终端进程）」复选框，勾选后提交 `session.hostingMode: "external"`。
  - 双语 i18n 与错误映射（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）：100% 对称补齐状态/徽标/开关/菜单/详情/提示文案，以及 `errors.external_session_active` 与 `errors.external_member_operation_unsupported`（由 `describeApiError` 自动解析）。
  - 单测（`web/tests/domains/room/{ExternalMemberUi,MemberActionMenuButton,MessageDetails,memberEditValidation,memberSidebarAction,memberStatusHint}.test.ts`）：新增并更新外部会话展示、操作守卫、模式切换、已有会话开关与 409 错误码映射用例。
  - 偏差说明：为确保成员时间线/详情/侧边栏/终端抽屉全链路贯通且不越界修改 `web/src/services/terminal/`，在 `web/src/domains/room/` 内同步接入 `toggleHostingMode` 事件转发、`MessageDetails.vue` 外部字段渲染与 `RoomDialogsHost.vue` 终端入口守卫，严格保持在 `web/` 边界内。
- **检查结果**：
  - `cd web && corepack pnpm run typecheck`：通过（0 errors）
  - `cd web && corepack pnpm run lint`：通过（0 errors, 0 warnings）
  - `cd web && corepack pnpm run format`：通过（Prettier 全量通过）
  - `cd web && corepack pnpm run test`：通过（207 个测试文件 / 1,361 个用例全绿，含 `tests/i18n.test.ts` 中英键对称性校验与新增 `ExternalMemberUi.test.ts`）
  - `git diff --check -- web/`：通过（0 空白/冲突标记问题）
- **风险与阻塞**：无阻塞；前端按已锁定 JSON 契约完成并经单测验证，待 T01/T02 后端合流后由 T05 进行实机浏览器端到端联调验收。
