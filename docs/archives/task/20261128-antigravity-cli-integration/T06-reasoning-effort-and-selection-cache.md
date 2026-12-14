# 子任务 T06：新建会话推理强度配置与统一选择缓存
最后修改时间: 2026-11-28 17:40:00

## 审查状态

Accepted（2026-11-28 应用户追加需求纳入总计划修订 3，直接由主会话实施与验证）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T06`；方案修订：`3`。

## 目标与验收

- 消除 Antigravity 平铺 `model × thought_level` 27 项噪声列表，使 Codex 与 Antigravity 在添加成员「新建会话」界面均以「干净基础模型 + 独立推理强度（`reasoningEffort`）」两级交互展示，并真实透传至对应运行时生效。
- 将用户在「添加成员 → 新建会话」中的运行时、模型与推理强度选择作为单一结构化缓存项持久化，严格沿用既有 `appCacheKey`（`conflua:app:<resource>`）缓存键设计。
- 验收归属：`A10`（新建会话推理强度与统一选择缓存）。
- 完成条件：
  1. `GET /api/session/models?runtime=codex|antigravity` 返回每个基础模型的 `defaultReasoningEffort` 与 `supportedReasoningEfforts`；Antigravity 自动合并多档位平铺变体为与 ACP `configOptions` 一致的基础模型，无多档位模型保持不拆分且 `supportedReasoningEfforts=[]`。
  2. `POST /api/session` 与 `POST .../member/add`（`kind: "new"`）支持可选 `reasoningEffort`：Codex 通过 `thread/start` 的 `config.model_reasoning_effort` 下发并校验回执；Antigravity 通过 ACP `session/set_config_option` 依次应用 `model` 与 `thought_level`（无 `configOptions` 或传入旧平铺 slug 时兼容回退 `session/set_model`）。
  3. Web `RoomSetupDialog.vue` 在 Codex 与 Antigravity 新建会话中均展示与所选模型联动的「推理强度」分段单选组；不支持调节推理强度的模型自动隐藏该控件。
  4. 对话框上方 `RoomModelPicker.vue`（单选/watch 单个活跃 Agent 成员时展示）与 `GET/PATCH .../member/{id}/model` 同步展示当前推理强度及当前模型支持的推理强度档位，并支持直接切换（Codex 经 `thread/settings/update`、Antigravity 经 ACP `session/set_config_option("thought_level", ...)`）。
  5. 用户在新建会话中的 `runtime` 及各运行时下的 `{ model, reasoningEffort }` 统一缓存于 `appCacheKey("member-new-session")`（`conflua:app:member-new-session`）这一份结构化 JSON 中；下次打开弹窗或切换运行时自动恢复上次选择（若已失效则回退模型默认强度）。
  6. 前后端静态检查与单元测试全通过。

## 范围与文件

- 后端契约与服务：
  - `src/conflua/application/dto/session_models.py`
  - `src/conflua/application/dto/members.py`
  - `src/conflua/application/runtimes/ports.py`
  - `src/conflua/application/members/sessions.py`
  - `src/conflua/application/members/service.py`
  - `src/conflua/infrastructure/runtimes/router.py`
- 运行时驱动与接口：
  - `src/conflua/infrastructure/codex/session_models.py`、`src/conflua/infrastructure/codex/driver.py`
  - `src/conflua/infrastructure/antigravity/models.py`、`session.py`、`driver.py`
  - `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/codex.py`
- 前端缓存、API 与 UI：
  - `web/src/services/cacheKeys.ts`
  - `web/src/services/roomApi.ts`
  - `web/src/domains/room/useSessionModels.ts`
  - `web/src/domains/room/RoomSetupDialog.vue`
  - `web/src/domains/room/RoomPage.vue`
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
- 单测与文档：
  - `tests/unit/infrastructure/codex/test_driver.py`
  - `tests/unit/infrastructure/antigravity/test_antigravity_driver.py`
  - `tests/unit/infrastructure/runtimes/test_router.py`
  - `web/tests/domains/room/useSessionModels.test.ts`

## 局部技术设计

1. **后端统一模型与推理强度契约**：
   - `SessionModelOption` 增加 `default_reasoning_effort: str | None = None` 与 `supported_reasoning_efforts: list[str] = []`。
   - `NewMemberSession` 与 `CreateSessionRequest` 增加可选 `reasoning_effort: str | None = None`（非空裁剪校验）。
   - `AgentRuntimeAdapter.create_session` / `SessionDriver.create_session` / `RuntimeRouter.create_session` 统一支持 `*, reasoning_effort: str | None = None`。
2. **双运行时底层映射**：
   - **Codex**：`public_options` 直接透出 `CodexModel.default_reasoning_effort` 与 `supported_reasoning_efforts`；`CodexDriver.create_session` 在指定 `reasoning_effort` 时传入 `thread/start` 的 `config: {"model_reasoning_effort": reasoning_effort}`，并校验返回 `reasoningEffort` 与请求一致。
   - **Antigravity**：`group_flat_models` 仅在某基础模型存在 2 个及以上推理强度变体时合并为单一基础模型（按 `none/minimal/low/medium/high/xhigh/max/ultra` 排序，保留首项为默认档位），确保与 ACP `configOptions` 的 11 个基础模型完全一致；`ManagedAcpSession.open` / `set_model` 优先使用 `session/set_config_option("model", ...)` 与 `session/set_config_option("thought_level", ...)`，对不支持的档位返回拒绝错误，并兼容旧平铺 slug 回退 `session/set_model`。
3. **单一缓存部分与缓存 Key 沿用**：
   - 在 `web/src/services/cacheKeys.ts` 的 `appCacheKey` 中注册 `"member-new-session"`，键名为 `conflua:app:member-new-session`。
   - `createNewSessionSelectionStorage` 将 `{ runtime, runtimes: { codex: { model, reasoningEffort }, antigravity: { model, reasoningEffort } } }` 作为单一结构化 JSON 存入该键，借助 `readJSON`/`writeJSON` 与容错边界安全读写。
   - `RoomPage.vue` 打开添加成员弹窗时同步读取缓存的 `runtime` 加载已有会话，`RoomSetupDialog.vue` 恢复缓存的 `runtime`、对应 `model` 与 `reasoningEffort`（切换模型时若原强度不受新模型支持则回退该模型默认值）。

## 检查与风险

- 后端：`uv run --locked mypy src tests migrations`、`uv run --locked ruff check .`、`uv run --locked ruff format --check .`、`uv run --locked pytest`。
- 前端：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`。
- 风险：打开弹窗与切换运行时触发 `watch` 竞态可能覆写已缓存选择；通过 `syncingSelection` 保护 programmatic reset，仅在用户操作和提交时更新缓存。
