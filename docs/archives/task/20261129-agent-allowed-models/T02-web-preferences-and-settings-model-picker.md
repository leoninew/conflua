# 子任务 T02：前端偏好服务、i18n 与设置页可用模型选择
最后修改时间: 2026-11-29 12:17:30

## 审查状态

Accepted（随总计划修订 1 一并接受；方案 Accepted 不表示交付已接受）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-agent-allowed-models.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-agent-allowed-models.md`；任务 ID：`T02`；方案修订：`1`。

## 目标与验收

- 扩展前端 `preferencesApi`、`roomApi`、`preferences` store 与 `sessionModels` store 契约；
- 一次性补齐总计划冻结的全部中英文 `i18n` 文案；
- 在设置页 `AgentSettingsCard.vue` 为每个智能体提供独立的「可用模型」异步加载、搜索、多选、清空限制（恢复全部可用）、错误重试与自动保存能力，保存后触发房间 `sessionModels` 缓存刷新。
- 验收归属：`A03`（并为 `T03` 提供类型、API 与 `i18n` 基础）。

## 范围与文件

- **独占可写文件**：
  - `web/src/services/preferencesApi.ts`
  - `web/src/services/roomApi.ts`
  - `web/src/stores/preferences.ts`
  - `web/src/stores/sessionModels.ts`
  - `web/src/domains/settings/AgentSettingsCard.vue`
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/stores/preferences.test.ts`
  - `web/tests/services/roomApi.test.ts`
  - （可选新增）`web/tests/domains/settings/agentModels.test.ts`
- **非目标与隔离约束**：不修改后端文件；不修改 `useSessionModels.ts`、`RoomModelPicker.vue`、`RoomSetupDialog.vue`（属于 T03 独占）；不执行 `git commit`/`git push`。

## 输入

- 前置任务：无（可与 T01 并行，前后端 HTTP 契约已在总计划冻结）。
- 基线版本：`d715459`。

## 局部技术设计

1. **`preferencesApi.ts` & `roomApi.ts`**：
   - `CodexAgentPreferences` / `AntigravityAgentPreferences` 新增 `models: string[]`（`DEFAULT_AGENT_PREFERENCES` 中为 `models: []`）；
   - `SessionModelCatalog` 新增 `currentModelDisplayName?: string | null`、`currentModelReasoningEfforts?: string[]`；
   - `fetchSessionModels(signal, runtime = "codex", options?: { all?: boolean })`：当 `options?.all` 为 `true` 时附带 `all: true` 查询参数。
2. **`sessionModels.ts` & `preferences.ts`**：
   - `useSessionModelsStore` 新增 `invalidateAll(): void`：遍历 `entries` 将非 `updating` 条目的 `catalog` 置空，并对所有当前 `subscribers > 0` 的 `targets` 调用 `void refresh(target)`；
   - `usePreferencesStore`：深拷贝 `models`，`agentsMatchUpdate` 补齐 `models` 逐项比较，`saveAgents(next)` 成功后若 `next.codex?.models !== undefined || next.antigravity?.models !== undefined` 则调用 `useSessionModelsStore().invalidateAll()`。
3. **`AgentSettingsCard.vue`**：
   - 在权限模式下方新增「可用模型」区块，通过 `fetchSessionModels(signal, props.runtime, { all: true })` 异步拉取该运行时全量模型；
   - 监听 `currentConfig.value.path` 变化（路径保存成功后自动刷新全量模型）；卸载或重试时用 `AbortController` 取消前次请求；
   - 顶部显示当前状态（未限制 / 已选 N 个）+ 刷新按钮 + 恢复全部可用按钮（`models: []`）；
   - 搜索框 + 多选复选框列表（若 `currentConfig.models` 中含已下线模型 ID，标注 `settings.agentModelsUnavailableTag` 允许用户取消勾选清理）；
   - 勾选/取消/恢复全部时立即调用 `savePatch({ models: nextModels })` 自动保存（保存期间遵循 `controlsDisabled` 避免并发丢写）。
4. **`i18n/zh-CN.ts` & `i18n/en.ts`**：按总计划冻结的 12 个 key 一次性完整补齐中英文文案。

## 实施安排

1. 扩展 `preferencesApi.ts`、`roomApi.ts`、`sessionModels.ts`、`preferences.ts` 及中英文 `i18n`。
2. 实现 `AgentSettingsCard.vue` 可用模型多选与独立容错交互。
3. 更新 `preferences.test.ts`、`roomApi.test.ts` 并新增设置页模型列表逻辑单测；运行前端全套检查。

## 检查与风险

- `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险：`AgentSettingsCard.vue` 拉取模型失败时绝对不能污染 `saveError` 或阻塞路径/权限保存，须完全隔离错误状态。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-agent-allowed-models.md`（修订 2）；依据 T04 验收（`seq: 116`）发现的 A05 并发缓存一致性缺陷派发返工；执行者：`开发2`（`0SCCFNENW00DE`）；分配编号：`T02-20261129-dev2-02`（返工）；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `d715459` + 当前工作区已接受的 T01/T02/T03 差异。
- 返工范围（严格限定）：仅修改 `web/src/stores/sessionModels.ts` 与测试文件（`web/tests/stores/preferences.test.ts` 或新增 `web/tests/stores/sessionModels.test.ts`）；**禁止触碰 `i18n`、T01 后端或 T03 文件**。
- 缺陷根因与修复要点：
  1. 复现路径：保持活跃成员订阅 -> 发起成员模型 `PATCH`（`select()` 进入 `updating = true`）并延迟响应 -> 期间 `saveAgents` 将白名单从 `[alpha, beta]` 改为 `[beta]` 并调用 `invalidateAll()` -> 随后旧 `PATCH` 返回保存前的目录 `[alpha, beta]`；因为 `invalidateAll()` 与 `refresh()` 跳过了 `updating` 条目且未推进 `generations`，导致旧 `PATCH` 响应覆写 `entry.catalog` 且未补发 `GET`；
  2. 修复方案：`invalidateAll()` 遍历 `new Set([...Object.keys(entries.value), ...targets.keys()])`，对每个 `key` 推进 `generations.set(key, (generations.get(key) ?? 0) + 1)`，对非 `updating` 条目置空 `entry.catalog = undefined`，再对所有活跃订阅触发 `void refresh(target)`；利用 `select()` 既有的 `generations !== version` 守卫丢弃过期 `PATCH` 返回值，并在 `finally` 中 `entry.updating = false` 后自动补发 `await refresh(target)` 拉取最新目录（同时兼顾在途 `GET` 过期响应丢弃；若 `finally` 时已无活跃订阅则置空 `entry.catalog = undefined`）；
  3. 回归测试：补充交错时序单测，精准复现「活跃订阅 + 延迟 `PATCH` + 期间 `saveAgents` 变更白名单 + `PATCH` 返回旧目录 -> 断言补发第 2 次 `GET` 且最终 `catalog.models` 更新为 `[beta]`」，并覆盖「在途 `GET` 期间 `saveAgents` 触发失效」场景。
- 可写回报位置：`docs/task/20261129-agent-allowed-models/T02-web-preferences-and-settings-model-picker.md` 的「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录并完成前端全套门禁后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- 接收：已接收 `T02-20261129-dev2-01`（总计划修订 1，频道 `seq: 91`/`seq: 93`/`seq: 94` 确认无文件碰撞，基线 `d715459`；严守 T02 独占文件边界，不执行 `git commit`/`git push`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 11:39:00 | T02-20261129-dev2-01 / 开发2 | 确认与开发1（T01）零重叠后正式接收 T02，开始实施 `preferencesApi`/`roomApi`/`preferences`/`sessionModels`、`i18n` 与 `AgentSettingsCard.vue`。 | 本文「接收与进展」 |
| 2026-11-29 11:52:00 | T02-20261129-dev2-01 / 开发2 | 完成 T02 全部实现与单元测试，前端 `typecheck`/`lint`/`format`/`vitest`（42 文件 297 用例）全绿，提交 `@架构` 审查。 | 本文「交付与审查」 |
| 2026-11-29 12:16:00 | T02-20261129-dev2-02 / 开发2 | 已接收 A05 并发缓存一致性缺陷返工（`seq: 117`），严格限定修改 `sessionModels.ts` 与 store 回归单测。 | 本文「接收与进展」 |
| 2026-11-29 12:17:30 | T02-20261129-dev2-02 / 开发2 | 完成 `sessionModels.ts` 并发失效 `generations` 推进与无订阅清理，补齐 3 项交错时序回归单测，前端 `typecheck`/`lint`/`format`/`vitest`（42 文件 300 用例）全绿，提交 `@架构` 复审。 | 本文「交付与审查」 |

## 交付与审查

- 交付：已完成 **`T02-20261129-dev2-02`（A05 并发缓存一致性缺陷返工）** 全部修复、回归测试与自检，现提交 `@架构` 复审以恢复 T04 验收。
- 实际变更与范围偏差：无范围偏差；本轮返工仅修改以下 2 个文件（未触碰 `i18n`、T01 后端或 T03 文件；首轮 `T02-20261129-dev2-01` 已验收文件均原样保留）：
  - `web/src/stores/sessionModels.ts`：
    - `invalidateAll()` 改为遍历 `new Set([...Object.keys(entries.value), ...targets.keys()])`，对每个 `key` 推进 `generations.set(key, (generations.get(key) ?? 0) + 1)`，对非 `updating` 条目置空 `entry.catalog = undefined`，并对活跃订阅调用 `void refresh(target)`；
    - 复用 `select()` 既有 `(generations.get(key) ?? 0) !== version` 守卫丢弃过期 `PATCH` 返回值并在 `finally` 中 `entry.updating = false` 后自动 `await refresh(target)` 补发 `GET`；同时在 `select()` 的 `finally` 中补充 `(subscribers.get(key) ?? 0) <= 0` 分支置空 `entry.catalog = undefined`，避免退订后保留过期缓存。
  - `web/tests/stores/preferences.test.ts`：新增 3 项交错时序回归单测：
    1. 活跃订阅 + 延迟 `PATCH` + 期间 `saveAgents` 将 `[alpha, beta]` 改为 `[beta]` + `PATCH` 返回旧目录 -> 断言补发第 2 次 `GET` 且最终 `catalog.models` 更新为 `["beta"]`；
    2. 在途 `GET #1` 期间 `saveAgents` 触发失效发起 `GET #2`，随后乱序返回旧 `GET #1` -> 断言旧响应被丢弃、最终目录为 `["beta"]`；
    3. 延迟 `PATCH` 期间退订所有订阅者 -> 断言 `PATCH` 结束后 `entry.catalog` 清空为 `undefined`。
- 验收：`A03` 及 `A05` 并发缓存一致性缺陷闭环。
- 版本：基线 `d715459` + T01/T02/T03 及本次 `T02-20261129-dev2-02` 工作区差异；未执行 `git commit` / `git push`。
- 检查与修复：
  - `cd web && pnpm run typecheck`（`vue-tsc --build`）：通过（0 errors）。
  - `cd web && pnpm run lint`（`eslint .`）：通过（0 warnings/errors）。
  - `cd web && pnpm run format`（`prettier --check .`）：`All matched files use Prettier code style!`。
  - `cd web && pnpm run test`（`vitest run`）：**42 passed (42), 300 passed (300)**（`preferences.test.ts` 14 项全绿）。
- 未完成项与风险：无。
