# 子任务 T03：前端消息框精简模型/推理强度选择器与新建会话联动
最后修改时间: 2026-11-29 12:06:00

## 审查状态

Accepted（方案修订 2，2026-11-29 依据频道 `seq: 107` 更新消息框 `...` 展示规则，已派发 `T03-20261129-dev2-02` 返工）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-agent-allowed-models.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-agent-allowed-models.md`；任务 ID：`T03`；方案修订：`2`。

## 目标与验收

- 按用户确认的精简交互重构消息框上方 `RoomModelPicker.vue`（修订 2 / `seq: 107`）：模型行默认仅展示当前会话模型（选中样式），`...` 展示设置页勾选好的完整可用模型列表（不再排除当前模型，使用中的模型保留选中样式）；推理强度行对称精简，默认仅展示当前会话推理强度（选中样式），`...` 展示当前模型支持的完整推理强度列表（不再排除当前强度，使用中的强度保留选中样式）。
- 确保「添加成员 -> 新建会话」按设置页白名单刷新模型列表、平滑回退失效缓存并提供清晰空态提示。
- 验收归属：`A04`、`A05`。

## 范围与文件

- **独占可写文件**：
  - `web/src/domains/room/useSessionModels.ts`
  - `web/src/domains/room/RoomModelPicker.vue`
  - `web/src/domains/room/RoomSetupDialog.vue`
  - `web/tests/domains/room/useSessionModels.test.ts`
  - `web/src/i18n/zh-CN.ts`（仅调整 `models.allEfforts` 文案）
  - `web/src/i18n/en.ts`（仅调整 `models.allEfforts` 文案）
- **非目标与隔离约束**：不修改后端文件；不修改 T02 已落地的 `roomApi.ts`/`preferences.ts`/`AgentSettingsCard.vue`；不执行 `git commit`/`git push`。

## 输入

- 直接前置任务：`T02` 达到 `accepted`（依赖其交付的 `SessionModelCatalog` 新字段、`invalidateAll()` 与冻结 `i18n` key）。

## 局部技术设计

1. **`useSessionModels.ts`**（遵循频道 `seq: 102` “不做向后兼容”原则，修订 2 按 `seq: 107` 简化）：
   - 保持复用 `@/services/runtimeRegistry` 的 `AGENT_RUNTIMES` 与 `isAgentRuntime`；
   - `currentModelEfforts(catalog)` 直接返回 `catalog?.currentModelReasoningEfforts ?? []`；
   - `describeMemberModel` 的 `title` 直接取 `catalog.currentModelDisplayName || currentModel`；
   - 直接删除已不再需要的 `otherModelOptions` 与 `otherReasoningEfforts`（以及此前已删除的 `MODEL_PREVIEW_LIMIT`、`modelPreview`、`selectionIsInMore`），不留死代码或冗余导出。
2. **`RoomModelPicker.vue`**（修订 2 按 `seq: 107` 更新）：
   - **模型行**：
     - 令 `modelOptions = computed(() => catalog.value?.models ?? [])`（即设置页勾选好的完整可用模型列表）；
     - 若 `catalog?.currentModel` 存在：主行仅展示 1 个当前模型按钮（`aria-pressed="true"`，`title` 为 `currentModelTitle`，保持选中样式）；
     - 若 `modelOptions.length > 0`：展示 `...` 触发按钮与 `PopoverContent`，面板内展示**完整的 `modelOptions`**（不再排除 `catalog.currentModel`），每个按钮绑定 `:aria-pressed="option.model === catalog?.currentModel"`，确保当前使用中的模型仍展示选中样式；点击任意项调用 `chooseModel(option.model)` 并关闭面板（点击当前模型时 `store.select` 已内置静默跳过，不发重复请求）；
     - 若 `catalog` 已加载且 `!catalog.currentModel && !modelOptions.length`：展示 `t("models.empty")`；
   - **推理强度行**（与模型行完全对称）：
     - 显示条件：`Boolean(catalog?.currentReasoningEffort || reasoningEfforts.length)`；
     - 若 `catalog?.currentReasoningEffort` 存在：主行仅展示 1 个当前推理强度按钮（`aria-pressed="true"`，保持选中样式）；
     - 若 `reasoningEfforts.length > 0`（`reasoningEfforts = computed(() => currentModelEfforts(catalog.value))`）：展示 `...` 触发按钮（`aria-label="t('models.allEfforts')"`）与 `PopoverContent`，面板内展示**完整的 `reasoningEfforts`**（不再排除 `catalog.currentReasoningEffort`），每个按钮绑定 `:aria-pressed="effort === catalog?.currentReasoningEffort"`，确保当前使用中的强度仍展示选中样式；点击任意项调用 `chooseEffort(effort)` 并关闭面板（点击当前强度时 `store.select` 已内置静默跳过）；
     - 模型与推理强度两套 Popover 保持各自独立的开关状态与计时器，互斥打开并在目标变化/禁用/卸载时统一清理。
3. **`RoomSetupDialog.vue`**（保持修订 1 已验收实现）：
   - 每次打开「添加成员」弹窗及 `preferences.agents[runtime].models` 变化时重新加载当前运行时的最新可用模型；
   - 白名单非空但返回空列表时展示 `t("setup.noAllowedModels")` 提示并阻止提交；缓存模型失效时经 `resolveSessionModel` 自动回退首项。
4. **`web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`**（修订 2 增补）：
   - 将 `models.allEfforts` 从「切换其他推理强度」/「Other reasoning efforts」调整为「全部推理强度」/「All reasoning efforts」，与 `models.all`（全部模型）保持一致。

## 实施安排

1. 更新 `useSessionModels.ts` 纯函数与 `runtimeRegistry` 复用。
2. 重构 `RoomModelPicker.vue` 为对称的「当前值 + `...` 其余项」双 Popover 交互。
3. 更新 `RoomSetupDialog.vue` 刷新策略与空态提示。
4. 扩充 `web/tests/domains/room/useSessionModels.test.ts` 覆盖 `otherModelOptions`、`otherReasoningEfforts`、当前模型不在白名单时的推理强度保留与摘要展示；运行前端全套门禁。

## 检查与风险

- `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险：删除 `modelPreview` / `selectionIsInMore` 前须全仓检索确认无其他组件或测试引用；两套 Popover 计时器须在 `onUnmounted` 全部清理。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-agent-allowed-models.md`（修订 2）；频道 `seq: 89` 授权、`seq: 102` 不做向后兼容原则与 `seq: 107` 用户新交互要求；执行者：`开发2`（`0SCCFNENW00DE`）；分配编号：`T03-20261129-dev2-02`（返工）；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `d715459` + 已接受的 T01/T02 及 `T03-20261129-dev2-01` 工作区差异。
- 修订 2 返工要点（严格对应 `seq: 107` 与 `seq: 102`）：
  1. `RoomModelPicker.vue`：模型 `...` 弹出层渲染完整 `catalog.models`（`modelOptions.length > 0` 时显示 `...`），不再排除 `currentModel`，并以 `:aria-pressed="option.model === catalog?.currentModel"` 保留使用中模型的选中样式；推理强度 `...` 弹出层渲染完整 `currentModelEfforts(catalog)`（`reasoningEfforts.length > 0` 时显示 `...`），不再排除 `currentReasoningEffort`，并以 `:aria-pressed="effort === catalog?.currentReasoningEffort"` 保留使用中强度的选中样式；
  2. `useSessionModels.ts` 与 `useSessionModels.test.ts`：直接删除不再使用的 `otherModelOptions` / `otherReasoningEfforts` 及对应断言，保留并验证 `currentModelEfforts`（含白名单外当前模型）与 `describeMemberModel`；
  3. `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：仅将 `models.allEfforts` 更新为「全部推理强度」/「All reasoning efforts」；
  4. `RoomSetupDialog.vue` 保持现有已验证实现不变。
- 可写回报位置：`docs/task/20261129-agent-allowed-models/T03-web-compact-model-picker-and-new-session.md` 的「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- 接收：已接收 `T03-20261129-dev2-01`（基线 `d715459` + 已接受 T01/T02 差异；严格遵守 T03 独占边界及 `seq: 102` “不做向后兼容”原则，不执行 `git commit`/`git push`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 11:55:00 | T03-20261129-dev2-01 / 开发2 | 已核对 T03 文档及现网 `useSessionModels.ts`/`RoomModelPicker.vue`/`RoomSetupDialog.vue`，确认零外部残留引用 `MODEL_PREVIEW_LIMIT`/`modelPreview`/`selectionIsInMore`，正式开始实施。 | 本文「接收与进展」 |
| 2026-11-29 11:58:30 | T03-20261129-dev2-01 / 开发2 | 完成 T03 全部实现与单元测试，前端 `typecheck`/`lint`/`format`/`vitest`（42 文件 297 用例）全绿，提交 `@架构` 审查。 | 本文「交付与审查」 |
| 2026-11-29 12:04:30 | T03-20261129-dev2-02 / 开发2 | 已接收修订 2 返工指令（`seq: 107`/`seq: 108`），立即更新 `RoomModelPicker.vue` 完整弹出层列表、删除 `otherModelOptions`/`otherReasoningEfforts` 死代码并同步 `models.allEfforts` 文案。 | 本文「接收与进展」 |
| 2026-11-29 12:06:00 | T03-20261129-dev2-02 / 开发2 | 完成修订 2 返工与前端全套门禁复验（`typecheck`/`lint`/`format`/`vitest` 42 文件 297 用例全绿），提交 `@架构` 复审。 | 本文「交付与审查」 |

## 交付与审查

- 交付：已完成 **`T03-20261129-dev2-02`（方案修订 2 返工）** 全部实现、测试与自检，满足验收标准 `A04`、`A05` 并严格遵循 `seq: 102` 与 `seq: 107` 约定，现提交 `@架构` 复审。
- 实际变更与范围偏差：无范围偏差，严格限定在修订 2 授权的独占文件内（`RoomSetupDialog.vue` 保持修订 1 已验收实现不变）：
  - `web/src/domains/room/RoomModelPicker.vue`：
    - 模型行：主行仅展示当前会话模型（`aria-pressed="true"`）；`...` 按钮在 `modelOptions.length > 0`（`catalog.models`）时显示，弹出层渲染**设置页勾选好的完整可用模型列表**（不再排除当前模型），使用中的模型通过 `:aria-pressed="option.model === catalog?.currentModel"` 保留选中样式；无 `currentModel` 且无 `modelOptions` 时展示 `models.empty`；
    - 推理强度行：主行仅展示当前推理强度（`aria-pressed="true"`）；`...` 按钮在 `reasoningEfforts.length > 0` 时显示，弹出层渲染**当前模型支持的完整推理强度列表**（不再排除当前强度），使用中的强度通过 `:aria-pressed="effort === catalog?.currentReasoningEffort"` 保留选中样式；两套 Popover 维持独立互斥与计时器卸载清理。
  - `web/src/domains/room/useSessionModels.ts`：直接删除不再使用的 `otherModelOptions` 与 `otherReasoningEfforts`（此前已删除 `MODEL_PREVIEW_LIMIT`、`modelPreview`、`selectionIsInMore`），保留 `runtimeRegistry.ts` 复用、`currentModelEfforts` 直接读取 `currentModelReasoningEfforts` 与 `describeMemberModel` 直接读取 `currentModelDisplayName`。
  - `web/tests/domains/room/useSessionModels.test.ts`：删除 `otherModelOptions`/`otherReasoningEfforts` 对应旧断言，保留并覆盖 `currentModelEfforts`（含白名单外当前模型、无当前模型、未加载态）与 `describeMemberModel`。
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：仅将 `models.allEfforts` 调整为「全部推理强度」/「All reasoning efforts」。
- 验收：`A04`、`A05`（修订 2）全部达成；严格遵守 `seq: 102` 无向后兼容或死代码残留。
- 版本：基线 `d715459` + 已接受 T01/T02 及 `T03-20261129-dev2-02` 工作区差异；未执行 `git commit` / `git push`。
- 检查与修复：
  - 废弃引用扫描：`Select-String -Path web/src/**/*, web/tests/**/* -Pattern 'otherModelOptions|otherReasoningEfforts|MODEL_PREVIEW_LIMIT|modelPreview|selectionIsInMore'` 为空（通过）。
  - `cd web && pnpm run typecheck`（`vue-tsc --build`）：通过（0 errors）。
  - `cd web && pnpm run lint`（`eslint .`）：通过（0 warnings/errors）。
  - `cd web && pnpm run format`（`prettier --check .`）：`All matched files use Prettier code style!`。
  - `cd web && pnpm run test`（`vitest run`）：**42 passed (42), 297 passed (297)**（含 `useSessionModels.test.ts` 24 项与 `i18n.test.ts` 4 项全绿）。
- 未完成项与风险：无。
