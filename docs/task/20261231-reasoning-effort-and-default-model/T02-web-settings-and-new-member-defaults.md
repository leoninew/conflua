# Task / 子任务 T02：web-settings-and-new-member-defaults

最后修改时间: 2026-12-31 22:38:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：`docs/intent/20261231-reasoning-effort-and-default-model.md`（`Accepted`）
  - 总计划：`docs/plan/20261231-reasoning-effort-and-default-model.md`（Rev 1，`Accepted`）
  - 对应频道任务：`T2`
- **交付目标与验收**：完成 Web 前端偏好模型扩展、设置页每个 Agent 的默认模型标记（仅多可选项时显示、单可选项隐式默认无须标记）及按模型默认推理强度配置（默认「高」）、新建成员弹窗优先联动设置页配置、中英文双语文案及完整单测；对应 `A01`–`A04` 前端侧与 `A07` Web 门禁。
- **可写范围与前置依赖**：
  - **可写目录/文件**：仅限 `web/` 目录内（`web/src/services/{preferencesApi.ts,roomApi.ts}`、`web/src/stores/preferences.ts`、`web/src/domains/settings/{agentModels.ts,AgentSettingsCard.vue}`、`web/src/domains/room/{useSessionModels.ts,useRoomSetupMemberState.ts,RoomSetupDialog.vue}`、`web/src/i18n/{zh-CN.ts,en.ts}` 及 `web/tests/**`）。
  - **严禁触碰**：`crates/`、`migrations/`、`plugins/`、`RELEASE.md`、`RELEASE.en.md`。
  - **前置依赖**：无（与 T01 按总计划约定 JSON 契约并行）。
- **核心契约对齐**：
  - `GET/PATCH /api/preferences` 中 `agents.<runtime>` 新增：
    - `defaultModel?: string`（空串 `""` 表示清空）
    - `modelReasoningEfforts?: Record<string, string>`（`modelId -> effort`，传 `{}` 清空）
  - `SessionModelOption` 新增可选字段：`isDefault?: boolean`、`configuredReasoningEffort?: string | null`、`effectiveReasoningEffort?: string | null`。
  - **有效默认推理强度规则**：`configured`（若在 `supportedReasoningEfforts` 中）→ `"high"`（若在 `supportedReasoningEfforts` 中）→ `option.defaultReasoningEffort`（若在 `supportedReasoningEfforts` 中）→ `supportedReasoningEfforts[0] ?? ""`。
  - **默认模型显示红线**：
    - 可选模型集合 `selectableModels`：若 `selectedModels.length > 0` 为已启用且可用的模型集合，否则为全部可用模型集合。
    - 当 `selectableModels.length <= 1` 时：**隐式默认，绝不渲染任何「默认」角标或「设为默认」按钮**。
    - 当 `selectableModels.length > 1` 时：在可选模型卡片上提供「默认」状态标识与「设为默认」按钮（禁止嵌套 `<button>`，使用卡片容器 + 主切换按钮 + 底部辅助控件行，保持触控与键盘无障碍规范）。
    - 取消勾选当前 `defaultModel` 或切换启用集合使原 `defaultModel` 失效时，在同次 `savePatch` 中发送 `defaultModel: ""` 清理。
  - **新建成员默认联动**：
    - 打开「添加成员」弹窗或切换 runtime/model 时，优先套用设置页默认模型（单可选自动选中，或 `preferences.agents[runtime].defaultModel`）与设置页该模型有效默认推理强度（覆盖旧 `localStorage` 残留强度）；弹窗内仍允许用户当次临时修改模型与强度，不回写设置页。
    - 消息框 `RoomModelPicker.vue` 切换推理强度仍仅影响当前成员，不回写设置页。
- **必跑检查**（在 `web/` 目录）：
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run test`
  - `corepack.cmd pnpm run build`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `c44941a0`；未触碰 `crates/`、`migrations/`、`plugins/`、`RELEASE.md`、`RELEASE.en.md`（并行 T01 的 `crates/` 与 `migrations/` 变更保持原样）。
- 实际变更与偏差：
  - `web/src/services/preferencesApi.ts`：四端 `agents.<runtime>` 类型与 `DEFAULT_AGENT_PREFERENCES` 新增 `defaultModel?: string`（默认 `""`）与 `modelReasoningEfforts?: Record<string, string>`（默认 `{}`）。
  - `web/src/services/roomApi.ts`：`SessionModelOption` 补齐可选字段 `isDefault?`、`configuredReasoningEffort?`、`effectiveReasoningEffort?`。
  - `web/src/stores/preferences.ts`：新增 `normalizeModelReasoningEfforts` 与 `sameStringRecord`；更新 `cloneDefaultAgents`、`apply`、`agentsMatchUpdate` 及 `saveAgents` 缓存联动（变更 `models` / `defaultModel` / `modelReasoningEfforts` 时调用 `useSessionModelsStore().invalidateAll()`；不失效 `runtimeModels` 以避免设置页点选强度/默认时闪烁重拉）。
  - `web/src/domains/settings/agentModels.ts`：新增共享纯函数 `resolveEffectiveDefaultModel`、`resolveEffectiveReasoningEffort`（`configured > "high" > upstream default > first`）、`shouldClearDefaultModel`、`getSelectableAgentModels`；扩展 `buildAgentModelItems` 输出 `selectable`、`isDefault`、`supportedReasoningEfforts`、`defaultReasoningEffort`、`configuredReasoningEffort`、`effectiveReasoningEffort`（传入实时 `defaultModel` / `modelReasoningEfforts` 时不回退可能过期的选项缓存字段）。
  - `web/src/domains/settings/AgentSettingsCard.vue`：将单按钮 `.agent-model-option` 拆分为无嵌套 `<button>` 的 `.agent-model-card` 容器 + 主切换按钮 `.agent-model-toggle-btn` + 辅助控制区 `.agent-model-controls`；仅在可选模型数量 `> 1` 时渲染「默认」角标 /「设为默认」按钮，数量 `<= 1` 时完全不渲染；仅对可选且可用且 `supportedReasoningEfforts.length > 0` 的模型渲染紧凑强度胶囊组（复用 `models.efforts.*`）；切换白名单导致原 `defaultModel` 失效时在同次 `savePatch` 中发送 `defaultModel: ""`；无偏差。
  - `web/src/domains/room/useSessionModels.ts`：`resolveReasoningEffort` 委托 `resolveEffectiveReasoningEffort` 以统一“默认高”规则。
  - `web/src/domains/room/useRoomSetupMemberState.ts`：加载/切换 runtime 或偏好变化时，默认模型按“当前仍有效的手动选择 → 设置页有效默认（单可选或 `defaultModel`）→ `localStorage` → 列表首项”解析；推理强度按“设置页 `modelReasoningEfforts[model]` → `"high"`（若支持）→ 模型 `defaultReasoningEffort` → 首项”解析，不再被旧 `localStorage` 残留强度覆盖；切换模型时联动刷新目标模型的设置页默认强度；弹窗内仍允许当次临时改选且不回写设置页。`RoomModelPicker.vue` 未修改，继续仅作用于当前成员会话。
  - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：新增 `settings.agentModelDefaultBadge`、`settings.agentModelSetDefault`、`settings.agentModelSetDefaultAria`、`settings.agentModelReasoningEffortLabel`。
  - 单测更新与补充（`web/tests/domains/settings/agentModels.test.ts`、`web/tests/domains/settings/AgentSettingsCard.test.ts`、`web/tests/stores/preferences.test.ts`、`web/tests/domains/room/useSessionModels.test.ts`、`web/tests/domains/room/RoomSetupDialog.test.ts`）：覆盖纯函数解析规则、单可选不渲染默认标记红线、多可选无嵌套 `<button>`、静态无枚举模型不渲染强度控件、偏好超时确认与缓存联动、新建成员优先采用设置页配置及切换模型刷新强度。
- 检查结果：
  - `corepack.cmd pnpm run typecheck`（`web/`）：exit 0（通过）。
  - `corepack.cmd pnpm run lint`（`web/`）：exit 0（通过）。
  - `corepack.cmd pnpm run format`（`web/`）：初跑提示 `src/stores/preferences.ts` 与 `tests/domains/settings/agentModels.test.ts` 需格式化；执行 `prettier --write` 后重跑 `corepack.cmd pnpm run format` exit 0（`All matched files use Prettier code style!`）。
  - `corepack.cmd pnpm run test`（`web/`）：exit 0，210 个测试文件 / 1428 条测试全部通过；格式化后对 6 个相关测试文件（`agentModels`、`AgentSettingsCard`、`preferences`、`useSessionModels`、`RoomSetupDialog`、`i18n`）显式执行 `vitest run --reporter=default --silent=false --no-color`，exit 0，6 文件 / 89 条测试通过，零警告。
  - `corepack.cmd pnpm run build`（`web/`）：exit 0（`built in 24.08s`）。
  - `git diff --check`：exit 0。
- 风险与阻塞：
  - 无阻塞。注：全量 `vitest` 中既有 `workspaceComponents.test.ts` 与 `mobileWorkspaceViewer.test.ts` 存在与 T02 无关的既有 Vue `onBeforeUnmount` 警告，本轮未跨边界修改。
  - 未执行真实浏览器端到端点击联调（待 T01 后端契约就绪后统一联调验收）。
