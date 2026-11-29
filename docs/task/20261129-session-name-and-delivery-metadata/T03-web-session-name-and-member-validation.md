# Task / 子任务 T03：前端成员编辑会话名称控件、禁空白校验与 60 字符截断统一
最后修改时间: 2026-11-29 22:36:50

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-session-name-and-delivery-metadata.md](../../intent/20261129-session-name-and-delivery-metadata.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`；任务 ID：`T03`；方案修订：`2`。

## Goal and acceptance / 目标与验收

- 在 `MemberEditDialog.vue` 暴露「会话名称」表单控件：回显当前关联会话名称，支持改名的运行时（Codex / `canRename: true`）可编辑保存，不支持改名的运行时（Antigravity / `canRename: false`）呈只读展示；
- 消费 `GET /api/app` 返回的 `sessionNameMaxLength`（兜底默认 `60`）作为会话名称长度限制单一事实源；
- 在成员新建（`RoomSetupDialog.vue`）与编辑（`MemberEditDialog.vue`）表单统一落地「成员名称禁止包含空格」本地校验与双语报错；
- 统一前端 60 字符成员名称截断工具（前端常规展示不带 `（<id>）`）并补齐全部双语 i18n 与前端单元测试。
- 对应意图验收：`A03`。
- 完成条件：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test && pnpm run build` 全绿零告警。

## Scope and files / 范围与文件

- **独占修改/新增文件**：
  - 修改 `web/src/components/AppInput.vue`（支持 `readonly?: boolean` 属性，只读态隐藏清空按钮、保持清晰只读样式与可选中复制）
  - 修改 `web/src/services/appInfoApi.ts`（`fetchAppInfo()` 返回 `{ version: string | null; sessionNameMaxLength?: number }`）
  - 修改 `web/src/services/roomApi.ts`（`Session` 新增可选 `canRename?: boolean`；`UpdateMember` 新增可选 `sessionName?: string`）
  - 修改 `web/src/domains/room/memberDisplayName.ts`（新增 `MEMBER_NAME_DISPLAY_MAX_LENGTH = 60`、`truncateMemberName`、`hasWhitespace`）
  - 修改 `web/src/domains/room/MemberTreeTooltip.vue`（复用 `truncateMemberName`）
  - 修改 `web/src/domains/room/MemberEditDialog.vue`（新增会话名称表单控件、可编辑/只读判定、仅修改时传 `sessionName`、成员名禁空白与会话名非空/长度本地校验）
  - 修改 `web/src/domains/room/RoomSetupDialog.vue`（新增成员名禁空白本地校验）
  - 修改 `web/src/domains/room/RoomPage.vue`（加载/传递 `sessionNameMaxLength` 与完整 `linkedSession` 含 `runtime`/`canRename` 给 `MemberEditDialog`，保存遇 `member_update_partial` 时同步刷新房间元数据并提示错误）
  - 修改 `web/src/domains/room/member-session.css`（如有需要补充只读提示样式，遵循现有设计系统 Token 与排版规范）
  - 修改 `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（写入总计划第 5 节冻结的双语表单/校验/错误码文案）
  - 新增/更新前端单元测试（如 `web/tests/domains/room/memberDisplayName.test.ts`、`web/tests/domains/room/memberEditValidation.test.ts`、`web/tests/services/appInfoApi.test.ts` 等）
- **非目标**：严禁修改任何后端文件、`config/*`、`plugins/*` 或 `.env.dev`；前端常规 UI 成员名展示**不附加 `（<id>）`**；严禁 `git commit`/`git push`。

## Inputs / 输入

- 无上游前置任务（可与 `T01` 完全并行）；冻结的 HTTP 契约与双语 i18n Key 见总计划第 4、5 节。

## Technical decisions / 局部技术设计

1. **`AppInput.vue` 只读态**：
   - 增加可选 prop `readonly?: boolean`（默认 `false`），透传到内部 `<input>`/`<textarea>` 的 `:readonly="readonly"`；
   - 只读态隐藏清空按钮（`!readonly && !disabled`），并在样式上用轻量只读底色（如 `hsl(var(--muted) / 0.5)`）与 `cursor: default` 区分可编辑输入框，同时允许用户选中复制。
2. **会话名称可编辑性判定与提交策略（`MemberEditDialog.vue`）**：
   - Props：`linkedSession?: Pick<Session, "id" | "name" | "runtime" | "canRename">`、`sessionNameMaxLength?: number`（默认 `60`）；
   - `canEditSessionName`：`Boolean(props.member?.sessionId && props.linkedSession && (props.linkedSession.canRename ?? props.linkedSession.runtime === "codex"))`；
   - 仅当 `canEditSessionName` 为真且用户修改后的 `sessionName.trim()` 与初始 `originalSessionName` 不同时，才在 `UpdateMember` 中附带 `sessionName`；未改动时不传 `sessionName`，避免触发多余后端 RPC；
   - 当 `canEditSessionName` 为真且用户修改会话名时，校验非空（`validation.sessionName`）且按 `Array.from(trimmed).length <= maxLen`（`validation.sessionNameTooLong`）；
   - 当 `canEditSessionName` 为假时，控件呈 `readonly` 回显当前会话名称（缺失时显示 `forms.noSessionName`），删除输入框下方的常驻说明行与会话 ID 文本，改为通过 `AppTooltip` 在文本框悬停 tip 展示 `forms.sessionNameReadonly`（「当前智能体不支持修改会话名称」）。
3. **成员名称禁空白与 60 字符统一截断**：
   - `hasWhitespace(value: string): boolean` 使用 `/\s/.test(value)`；
   - `MemberEditDialog.vue` 与 `RoomSetupDialog.vue` 均在本地校验中检查成员名非空且 `!hasWhitespace(trimmed)`，不通过时直接在成员名字段下方显示 `validation.memberNameNoWhitespace`（遵循 `frontend-form-validation` 原则）；
   - `truncateMemberName(name: string, maxLength = 60): string` 按 `Array.from(name)` 计字符截断超长部分并拼 `…`，`MemberTreeTooltip.vue` 直接复用该函数。
4. **`RoomPage.vue` `sessionNameMaxLength` 读取与部分失败刷新**：
   - 复用 `fetchAppInfo()`（或共享缓存）读取 `sessionNameMaxLength`（失败或缺失时兜底 `50`）传入 `MemberEditDialog`；
   - `saveMember` 调用 `updateRoomMember` 若捕获 `ApiClientError` 且 `code === "member_update_partial"`，触发一次静默 metadata 刷新以同步已保存的成员名/分组，同时在对话框显示明确错误文案。
5. **Antigravity 添加成员「已有会话」可用/不可用分组（方案 B，依据用户 `seq: 129`/`seq: 134`）**：
   - 新增纯函数辅助模块（或扩展 `memberDisplayName.ts` / `sessionCandidates.ts`）导出 `partitionExistingSessions(sessions, activeRuntime)` / `isSelectableExistingSession(session, activeRuntime)`：
     - Codex 行为不变：`session.usable === true` 为可用，否则归入底部默认折叠的「不可用会话」；
     - Antigravity 按方案 B：仅当前在线托管（`session.usable && session.presence !== "offline"`）的会话归入顶部「可用会话」（可选）；`presence === "offline"` 或 `!session.usable` 的会话全部归入底部默认折叠的「不可用会话」（不可选）；
   - 状态与悬停提示（`RoomSetupDialog.vue` + `i18n/{zh-CN,en}.ts`）：
     - Antigravity 离线不可用会话状态显示 `t("sidebar.offline")`（「离线」/「Offline」），悬停 tip 显示 `session.antigravityOffline`（「此 Antigravity 会话当前离线，未在当前服务中托管运行。」/「This Antigravity session is offline and not currently hosted by this server.」）；
     - Antigravity 其他 `session_not_connected` 不可用态显示 `session.antigravityNotConnected`（「此 Antigravity 托管会话当前不可用，请检查 Antigravity CLI 配置后刷新。」/「This hosted Antigravity session is currently unavailable. Check Antigravity CLI configuration and refresh.」），避免误展示 Codex 专属的“共享 daemon”文案；
   - **重要并发隔离说明**：后端 `SessionInfo.usable` 保持对 `offline` 返回 `True`，以保护已绑定离线 Antigravity 成员的 `clear_room` 与恢复/自动接管能力；同时因 `测试` 当前正使用 `web/dist` 执行 `T04` 实测，本轮先跑通 `pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`，**暂勿执行 `pnpm run build`**（避免构建中途清空 `web/dist` 影响 `测试`），待 `T04` 取证结束后由架构统一触发构建与复验。

## Implementation outline / 实施安排

1. 更新 `AppInput.vue` 支持 `readonly`，更新 `appInfoApi.ts`、`roomApi.ts` 与 `i18n/{zh-CN,en}.ts`。
2. 扩展 `memberDisplayName.ts` 并接入 `MemberTreeTooltip.vue`。
3. 改造 `MemberEditDialog.vue`（会话名称可编辑/只读控件 + 禁空白校验）、`RoomSetupDialog.vue`（禁空白校验）与 `RoomPage.vue`（`sessionNameMaxLength`、`linkedSession`、`partial` 刷新）。
4. 编写前端单元测试，运行 `typecheck`、`lint`、`format`、`test`、`build` 全绿。

## Checks and risks / 检查与风险

- 检查命令（在 `web/` 下）：
  - `pnpm run typecheck`
  - `pnpm run lint`
  - `pnpm run format`
  - `pnpm run test`
  - `pnpm run build`
- 风险：核对既有 `web/tests/` 中是否有测试夹具依赖 `fetchAppInfo()` 返回结构或成员名含空格；如有需同步更新测试断言。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`（方案修订 `2`，Accepted）；分配编号 `T03-20261129-snm-dev3-02`（取代被用户打断的 `01`，前端范围与契约无变化）；执行者 `开发3（0SCG7650C00X0）`；授权来源：频道 `0SCED2HR4037M` `seq: 94`、`seq: 98` 用户授权；阶段范围：仅限 `T03` 独占前端 `web/` 文件，**严禁触碰任何后端文件、`config/*`、`plugins/*` 或 `.env.dev`，严禁 `git commit`/`git push`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `913bc58`（无前置任务，与 `T01` 后端并行）。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-session-name-and-delivery-metadata/T03-web-session-name-and-member-validation.md` 的 `Reception and progress` 与 `Delivery and review` 章节（更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与交付摘要。

## Reception and progress / 接收与进展

- 接收：已核对分配编号 `T03-20261129-snm-dev3-02`（方案修订 `2`，Accepted）、执行者 `开发3（0SCG7650C00X0）`、频道 `seq: 94`/`seq: 98`/`seq: 100` 授权、基线 `913bc58` 及 `web/` 独占范围（无前置依赖），正式接收并开工。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 21:14:00 | `T03-20261129-snm-dev3-02` / 开发3（`0SCG7650C00X0`） | 核对基线 `913bc58`、方案修订 `2` 与授权无误，正式接收并开始实施 `T03` 前端会话名称控件、禁空白校验与 60 字符截断统一。 | `docs/task/20261129-session-name-and-delivery-metadata/T03-web-session-name-and-member-validation.md` |
| 2026-11-29 21:21:00 | `T03-20261129-snm-dev3-02` / 开发3（`0SCG7650C00X0`） | 完成 `T03` 全部实现、单测与前端全套门禁（`typecheck`/`lint`/`format`/`test`/`build` 全绿、46 文件 / 340 用例零告警），补齐交付记录待架构审查验收。 | `docs/task/20261129-session-name-and-delivery-metadata/T03-web-session-name-and-member-validation.md` |
| 2026-11-29 21:26:30 | `T03-20261129-snm-dev3-03` / 开发3（`0SCG7650C00X0`） | 响应用户 `seq: 108` 反馈完成界面微调：移除 `MemberEditDialog.vue` 会话名称下方常驻只读提示与会话 ID 文本并清理 `member-session.css` 无用样式，改用 `AppTooltip` 包裹只读文本框悬停提示，更新双语 `forms.sessionNameReadonly` 文案；全套门禁与构建复验全绿。 | `web/src/domains/room/MemberEditDialog.vue`、`web/src/domains/room/member-session.css`、`web/src/i18n/{zh-CN,en}.ts` |
| 2026-11-29 22:26:50 | `T03-20261129-snm-dev3-04` / 开发3（`0SCG7650C00X0`） | 正式接收扩展任务 `T03-20261129-snm-dev3-04`（含 `seq: 136` Antigravity 方案 B 与 `seq: 139` 「刷新会话」按钮上移至 tab 右侧及解锁生产构建），仅限 `web/` 实施。 | `docs/task/20261129-session-name-and-delivery-metadata/T03-web-session-name-and-member-validation.md` |
| 2026-11-29 22:36:50 | `T03-20261129-snm-dev3-04` / 开发3（`0SCG7650C00X0`） | 完成 Antigravity 已有会话可用/不可用分离展示（方案 B）与「刷新会话」按钮上移至 tab 右侧，新增 `sessionCandidates.ts` 及其 5 个单测；本任务范围文件的 `typecheck`/`eslint`/`prettier` 及全量 `vitest`（47 文件 / 345 用例）与 `pnpm run build` 全部通过（严守文件隔离，未触碰 `开发2` 并行编辑中的 `MemberPanel.vue`）。 | `web/src/domains/room/sessionCandidates.ts`、`web/src/domains/room/RoomSetupDialog.vue`、`web/src/domains/room/member-session.css`、`web/src/i18n/{zh-CN,en}.ts`、`web/tests/domains/room/sessionCandidates.test.ts` |

## Delivery and review / 交付与审查

- 交付：已由 `开发3（0SCG7650C00X0）` 按当前分配编号 `T03-20261129-snm-dev3-04`（合并 `seq: 136` Antigravity 方案 B 与 `seq: 139` 「刷新会话」按钮上移及解锁生产构建）完成全部实施与验证，等待主会话 `架构` 审查验收。
- 实际变更与范围偏差：严格限定在 `T03-20261129-snm-dev3-04` 独占前端文件范围内，**零范围偏差**，未触碰任何后端文件、`config/*`、`plugins/*`、`.env.dev` 或 `开发2` 并行编辑中的 `MemberPanel.vue`，未执行 `git commit` / `git push`。
  - **本次扩展交付（`T03-20261129-snm-dev3-04`）**：
    - `web/src/domains/room/sessionCandidates.ts`（新增）：抽离纯函数 `resolveSessionCandidateRuntime`、`isSelectableExistingSession`、`partitionExistingSessions`、`existingSessionStatusKey`、`existingSessionUnavailableReasonKey`；Antigravity 仅在线托管（`usable && presence !== "offline"`）归入可选列表，离线及 `!usable` 全部归入不可用列表；Codex 行为保持不变。
    - `web/src/domains/room/RoomSetupDialog.vue`：接入上述分组、状态及不可用原因判定；将 `TabsList` 与「刷新会话」按钮并入同一行 `.member-session-tabs-bar`（仅 `sessionSource === "existing" && !sessionsLoading` 时显示在最右侧），移除 `TabsContent value="existing"` 内原有重复按钮。
    - `web/src/domains/room/member-session.css`：新增 `.member-session-tabs-bar` 承接底边框并做两端对齐，`.member-session-tabs` 使用 `margin-bottom: -1px` 使激活 tab 下划线与整行底边齐平，`.member-session-tabs-bar .session-reload` 设置 `flex-shrink: 0`。
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：在 `session` 节点补充 `antigravityOffline` 与 `antigravityNotConnected` 双语文案，避免向 Antigravity 展示 Codex 共享 daemon 提示。
    - `web/tests/domains/room/sessionCandidates.test.ts`（新增，5 用例）：覆盖 Codex 不变性、Antigravity 在线/离线/不可用分组、`runtime` 缺省回退 `activeRuntime`、状态键与 Antigravity 专属不可用原因键判定。
  - **既有交付（`T03-20261129-snm-dev3-02` / `03`）**：
    - `web/src/components/AppInput.vue`、`web/src/services/{appInfoApi.ts,roomApi.ts}`、`web/src/domains/room/{memberDisplayName.ts,MemberTreeTooltip.vue,MemberEditDialog.vue,RoomSetupDialog.vue,RoomPage.vue,member-session.css}`、`web/src/i18n/{zh-CN,en}.ts` 及对应单测。
- 验收：对应 `A03` 与用户 `seq: 129`/`seq: 134`/`seq: 138` 要求均已满足——Antigravity 添加成员「已有会话」仅在线托管会话可选，离线历史与不可用会话归入底部默认折叠「不可用会话」并展示「离线」与专属原因提示；「刷新会话」按钮位于 tab 行右侧并与激活下划线对齐。
- 版本：基于基线提交 `913bc58` 的工作区未提交快照（无提交操作）。
- 检查与修复：
  - `cd web && pnpm run typecheck`（`vue-tsc --build`）：通过。
  - 本次修改/新增文件 `eslint`（`sessionCandidates.ts`、`RoomSetupDialog.vue`、`zh-CN.ts`、`en.ts`、`sessionCandidates.test.ts`）：通过（0 errors, 0 warnings）；全仓 `pnpm run lint` 当前仅在 `开发2` 并行编辑中的 `MemberPanel.vue:379-380` 报 2 处 `curly` 错误（严守文件隔离未代改）。
  - 本次修改/新增文件 `prettier --check`（含 `member-session.css`）：通过。
  - `cd web && pnpm run test`（`vitest run`）：47 个测试文件、345 个用例全部通过，零控制台/Vue 告警（含全量 i18n key/插值核验）。
  - `cd web && pnpm run build`（`vue-tsc --build && vite build --mode prod`）：生产构建通过（`web/dist` 已更新）。
- 未完成项与风险：
  - 未完成项：无 `T03-20261129-snm-dev3-04` 范围内未完成项；待 `开发2` 完成 `MemberPanel.vue` 后全仓 `pnpm run lint` 即可整体全绿。
  - 残余风险：无新增回归风险；后端 `SessionInfo.usable` 仍保持离线返回 `True`，不影响已绑定离线成员的恢复/清空逻辑。
