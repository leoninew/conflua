# 计划：智能体可用模型白名单与消息框精简模型/推理强度选择器
最后修改时间: 2026-11-29 14:20:30

## 审查状态

Accepted（2026-11-29 频道 `seq: 89` 用户批准并授权推进实施：开发1/开发2实施开发任务，测试负责 T04 验收，架构负责协调、审查与最终验收）。

## 意图依据

- 意图文档：[docs/intent/20261129-agent-allowed-models.md](../intent/20261129-agent-allowed-models.md)（Accepted）
- 核心验收：`A01`–`A06`
  - 设置页按智能体（`codex` / `antigravity`）从全量模型中勾选可用模型列表并持久化至 `preferences.json`；
  - 添加成员「新建会话」按设置页可用模型白名单过滤（未配置/空列表 = 不限制、展示全部）；
  - 消息框上方模型行默认仅展示**当前会话模型**（选中样式），`...` 弹出层展示设置页勾选好的**完整可用模型列表**（不再排除当前模型，当前使用中的模型仍展示选中样式）；
  - 消息框上方推理强度行对称精简：默认仅展示**当前会话推理强度**（选中样式），`...` 弹出层展示当前模型支持的**完整推理强度列表**（不再排除当前强度，当前使用中的强度仍展示选中样式；即使当前模型不在白名单内仍完整保留其推理强度选项）。

## 技术设计与决策

### 1. 偏好配置契约扩展（A01，零破坏兼容现有 `preferences.json`）

- **字段命名与空列表语义**：
  - 在 `CodexAgentPreferences` 与 `AntigravityAgentPreferences` 新增 `models: list[str] = Field(default_factory=list)`：
    - `[]`（默认空列表）= **不限制（全部模型可用）**；
    - 非空 `list[str]` = **用户选取的可用模型 ID 列表（保留顺序、去首尾空白、去重）**。
  - 在 `StoredCodexAgentPreferences` 与 `StoredAntigravityAgentPreferences` 新增 `models: list[str] | None = None`（兼容旧 `preferences.json` 无 `models` 键的场景，读取时 `None` 归一为 `[]`）。
  - 在 `UpdateCodexAgentPreferences` 与 `UpdateAntigravityAgentPreferences` 新增 `models: list[str] | None = None`：
    - 省略该字段：不修改既有 `models`；
    - 传入 `models: []`：清空限制（恢复全部模型可用），**无需突破现有“禁止显式传 `null`”的校验不变量**；
    - 校验规则（共用 `_validate_agent_models`）：列表最多 200 项，每项 `strip()` 后非空、`len <= 256`、不含 `\x00`/`\r`/`\n`，按原顺序去重。
- **`PreferencesService` 扩展**：
  - 新增只读查询方法 `allowed_models(runtime: AgentRuntime) -> tuple[str, ...]`（返回 `tuple(agent.models)`，空元组表示不限制）。
- **HTTP / CLI / MCP 三端对齐**：
  - `GET/PATCH /api/preferences`：直接由扩展后的 `Preferences` / `UpdatePreferences` 承接嵌套 `agents.<runtime>.models`；
  - `ConfluaClient.preferences_update` & `mcp.py` `preferences_update`：新增可选参数 `codex_models: list[str] | None = None`、`antigravity_models: list[str] | None = None`；
  - `conflua preferences update`：新增 `--codex-models` / `--antigravity-models`（支持逗号分隔字符串，传空串 `""` 表示清空限制为 `[]`）。

### 2. 全量模型 vs 过滤模型契约（A02）

- **统一过滤纯函数**（位于 `src/conflua/application/dto/session_models.py` 或同模块辅助函数）：
  - `filter_allowed_models(options: Sequence[SessionModelOption], allowed: Sequence[str]) -> list[SessionModelOption]`：
    - `allowed` 为空：返回 `list(options)`；
    - `allowed` 非空：构建 `{option.model: option}` 映射，按 `allowed` 顺序取出存在的项（自动跳过底层已不存在的旧模型 ID）；若交集为空则返回 `[]`。
  - `apply_allowed_models_to_catalog(catalog: SessionModelCatalog, allowed: Sequence[str]) -> SessionModelCatalog`：
    - 先从**全量** `catalog.models` 中按 `catalog.current_model` 匹配 `current_option`；
    - 填充 `current_model_display_name = current_option.display_name if current_option else catalog.current_model_display_name`；
    - 填充 `current_model_reasoning_efforts = list(current_option.supported_reasoning_efforts) if current_option else list(catalog.current_model_reasoning_efforts)`；
    - 将 `models` 替换为 `filter_allowed_models(catalog.models, allowed)`。
- **`SessionModelCatalog` 新增字段（向后兼容默认空值）**：
  - `current_model_display_name: str | None = None`（JSON alias: `currentModelDisplayName`）
  - `current_model_reasoning_efforts: list[str] = Field(default_factory=list)`（JSON alias: `currentModelReasoningEfforts`）
- **HTTP / Client / CLI / MCP 模型接口**：
  - `GET /api/session/models?runtime=codex|antigravity&all=false`：
    - `all=True`（供设置页拉取全量可选模型）：直接返回 `driver.list_models(runtime=runtime)`；
    - `all=False`（默认，供新建会话/CLI/MCP）：经 `PreferencesDependency.allowed_models(runtime)` 调用 `filter_allowed_models` 后返回；
    - `ConfluaClient.session_models(runtime="codex", *, include_all: bool = False)`、`conflua session models --all` 与 MCP `session_models(runtime=..., include_all=False)` 同步对齐。
  - `GET /api/channel/{channel_id}/member/{member_id}/model` 与 `PATCH /api/channel/{channel_id}/member/{member_id}/model`：
    - `MemberService` 新增可选构造函数参数 `allowed_models_provider: Callable[[AgentRuntime], Sequence[str]] | None = None`（默认 `None`，零破坏既有单测）；
    - `bootstrap/dependencies.py` 与 `bootstrap/http.py` 注入 `preferences.allowed_models`；
    - `MemberService._model_target` 所在读查询同时返回 `(session_id, runtime)`，`model_catalog()` 与 `update_model()` 在拿到 driver 返回的全量 `SessionModelCatalog` 后，统一调用 `apply_allowed_models_to_catalog(catalog, allowed)` 返回。
    - `create_session` 与 `update_model` 本身不因白名单硬拦截底层已支持的模型（不破坏历史会话或 CLI 显式指定）。

### 3. 前端偏好服务、缓存联动与设置页交互（A03）

- **API 与 Store 契约**：
  - `web/src/services/preferencesApi.ts`：`CodexAgentPreferences` / `AntigravityAgentPreferences` 增加 `models: string[]`（默认 `[]`）；
  - `web/src/services/roomApi.ts`：
    - `SessionModelCatalog` 增加 `currentModelDisplayName?: string | null`、`currentModelReasoningEfforts?: string[]`；
    - `fetchSessionModels(signal, runtime = "codex", options?: { all?: boolean })` 支持 `all: true` 查询参数。
  - `web/src/stores/sessionModels.ts`：新增 `invalidateAll(): void`，对所有非 `updating` 条目清空旧 `catalog`，并对所有当前存在活跃订阅的 `targets` 触发 `refresh(target)`。
  - `web/src/stores/preferences.ts`：
    - `cloneDefaultAgents()` 与 `apply()` 均深拷贝 `models: [...(agent.models ?? [])]`；
    - `agentsMatchUpdate()` 补齐 `models` 数组逐项比较；
    - `saveAgents(next)` 保存成功后，若 `next` 中任一运行时包含 `models` 字段，调用 `useSessionModelsStore().invalidateAll()` 使房间内所有活跃模型选择器即时刷新。
- **设置页 `AgentSettingsCard.vue`**：
  - 在「权限模式」下方新增「可用模型」区块：
    - 挂载时及该智能体 `path` 保存成功后，异步调用 `fetchSessionModels(signal, props.runtime, { all: true })`（组件卸载或重新拉取时通过 `AbortController` 取消旧请求）；
    - 独立状态管理：`modelsLoading`、`modelsError`、`allModels`、`modelSearch`，拉取失败时仅展示本区块错误提示与「重试」按钮，不影响路径/权限编辑与其他智能体；
    - 顶部状态行：展示当前限制状态（「未限制，默认全部可用」或「已选 N 个模型」），右侧提供「刷新」按钮及（当已选非空时）「恢复全部可用」按钮（保存 `models: []`）；
    - 搜索过滤 + 勾选列表（复选框展示 `option.model` 与 `option.displayName`，勾选顺序按全量模型顺序或已选顺序稳定保存；若已保存 `currentConfig.models` 中存在当前全量列表里找不到的失效模型 ID，以标记项展示便于用户取消勾选清理）；
    - 每次勾选/取消勾选或点击「恢复全部可用」直接自动保存（`savePatch({ models: nextModels })`）。
- **冻结全部新增 i18n Key**（统一由 T02 写入 `web/src/i18n/{zh-CN,en}.ts`，T03 直接引用）：
  - `settings.agentModels`（「可用模型」/「Available models」）
  - `settings.agentModelsAllEnabled`（「当前未限制，默认全部可用」/「All models enabled by default」）
  - `settings.agentModelsSelectedCount`（「已选 {count} 个模型」/「{count} models selected」）
  - `settings.agentModelsResetAll`（「全部可用」/「Allow all」）
  - `settings.agentModelsRefresh`（「刷新模型」/「Refresh models」）
  - `settings.agentModelsSearchPlaceholder`（「筛选模型...」/「Filter models...」）
  - `settings.agentModelsClearSearch`（「清空模型筛选」/「Clear model filter」）
  - `settings.agentModelsLoadFailed`（「无法加载可用模型列表」/「Unable to load models」）
  - `settings.agentModelsEmpty`（「暂无可选模型」/「No models available」）
  - `settings.agentModelsUnavailableTag`（「当前不可用」/「Unavailable」）
  - `models.allEfforts`（「全部推理强度」/「All reasoning efforts」，随 `seq: 107` 修订同步由 T03 更新）
  - `setup.noAllowedModels`（「当前智能体在设置页未匹配到可用模型，请前往设置页调整」/「No configured models match this agent. Update allowed models in Settings.」）

### 4. 前端消息框精简选择器与新建会话联动（A04、A05，修订 2 按 `seq: 107` 更新）

- **`web/src/domains/room/useSessionModels.ts`**（遵循频道 `seq: 102` “不做向后兼容”原则）：
  - 移除本地重复的 `isAgentRuntime` 与 `["codex", "antigravity"]`，复用 `runtimeRegistry.ts` 的 `AGENT_RUNTIMES` 与 `isAgentRuntime`；
  - 更新 `currentModelEfforts(catalog)`：直接读取 `catalog?.currentModelReasoningEfforts ?? []`，不再写回退扫描 `catalog.models` 的旧兼容分支；
  - 更新 `describeMemberModel`：`title` 直接读取 `catalog.currentModelDisplayName || currentModel`；
  - 直接删除已废弃的 `MODEL_PREVIEW_LIMIT`、`modelPreview`、`selectionIsInMore` 以及修订 1 曾引入的排除函数 `otherModelOptions`、`otherReasoningEfforts`，不留无用导出。
- **`web/src/domains/room/RoomModelPicker.vue`**：
  - **模型行**：
    - 当 `catalog?.currentModel` 存在：主行仅渲染 1 个当前模型按钮（`aria-pressed="true"`，`title` 为 `currentModelTitle`，保持选中样式）；
    - 当 `modelOptions.length > 0`（`modelOptions = catalog?.models ?? []`，即设置页勾选好的完整可用模型列表）：渲染 `...` 触发按钮与 `PopoverContent`，面板内渲染**完整的 `modelOptions`**（不再排除当前模型），其中当前使用中的模型保持 `:aria-pressed="option.model === catalog?.currentModel"` 选中样式；点击任意项触发切换（点击当前已选模型由 `store.select` 静默忽略）并关闭面板；
    - 当 `!catalog?.currentModel && !modelOptions.length`（且 `catalog` 已加载）：渲染 `t("models.empty")`；
  - **推理强度行**（与模型行完全对称）：
    - 显示条件：`Boolean(catalog?.currentReasoningEffort || reasoningEfforts.length)`；
    - 当 `catalog?.currentReasoningEffort` 存在：主行仅渲染 1 个当前推理强度按钮（`aria-pressed="true"`，保持选中样式）；
    - 当 `reasoningEfforts.length > 0`（`reasoningEfforts = currentModelEfforts(catalog)`）：渲染 `...` 触发按钮（`aria-label="t('models.allEfforts')"`）与 `PopoverContent`，面板内渲染**完整的 `reasoningEfforts`**（不再排除当前推理强度），其中当前使用中的强度保持 `:aria-pressed="effort === catalog?.currentReasoningEffort"` 选中样式；点击任意项调用 `chooseEffort(effort)` 并关闭面板；
    - 两个 Popover 各自维护独立的开关状态（`modelMoreOpen` / `effortMoreOpen`）与悬停关闭计时器，打开其中一个时立即关闭另一个，成员/会话切换或禁用时同时关闭两者。
- **`web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`**（因 T02 已 accepted，修订 2 授权 T03 同步微调此 key）：
  - 将 `models.allEfforts` 更新为「全部推理强度」/「All reasoning efforts」，与 `models.all` 语义保持一致。
- **`web/src/domains/room/RoomSetupDialog.vue`**：
  - 每次打开「添加成员」弹窗（或切换运行时）重新拉取 `fetchSessionModels(signal, targetRuntime)`（默认 `all=false` 即已过滤白名单）；
  - 当 `preferences.agents[runtime].models` 变化或重开弹窗时，不再复用过期的 `modelCatalog`；`resolveSessionModel` 已自动将不在新白名单中的缓存模型回退到最新列表首项；
  - 若 `preferences.agents[runtime].models.length > 0` 且加载返回空列表，显示 `t("setup.noAllowedModels")` 清晰提示用户去设置页调整。

## 实施步骤

1. **T01（后端偏好扩展与模型过滤，无前置）**：完成 `Preferences` `models` 字段、存储与服务、`SessionModelCatalog` 扩展、`GET /api/session/models?all=true`、`MemberService` 白名单过滤、HTTP/CLI/MCP 对齐与后端单测（`A01`、`A02`）。
2. **T02（前端基础服务、i18n 与设置页可用模型选择，无前置，可与 T01 并行）**：完成 `preferencesApi.ts`、`roomApi.ts`、`sessionModels.ts`、`preferences.ts`、`AgentSettingsCard.vue`、冻结的全部 `i18n/{zh-CN,en}.ts` 新文案及前端单测（`A03`）。
3. **T03（前端消息框精简选择器与新建会话联动，依赖 T02 accepted）**：完成 `useSessionModels.ts`、`RoomModelPicker.vue`、`RoomSetupDialog.vue` 及对应单测（`A04`、`A05`）。
4. **T04（全仓集成回归与门禁验收，依赖 T01、T03 accepted）**：执行全仓后端与前端门禁、单元与集成测试及 `A01`–`A06` 逐项核对，产出验收报告（`A06`）。

## 修改范围与共享写入约束

各并行子任务文件严格零重叠：

- **T01 独占（纯后端）**：
  - `src/conflua/application/dto/preferences.py`
  - `src/conflua/application/dto/session_models.py`
  - `src/conflua/application/preferences/service.py`
  - `src/conflua/infrastructure/preferences/store.py`
  - `src/conflua/application/members/service.py`
  - `src/conflua/bootstrap/dependencies.py`
  - `src/conflua/bootstrap/http.py`
  - `src/conflua/interfaces/http/dto.py`
  - `src/conflua/interfaces/http/members/dependencies.py`
  - `src/conflua/interfaces/http/sessions/routes.py`
  - `src/conflua/interfaces/client.py`
  - `src/conflua/interfaces/cmds/preferences.py`
  - `src/conflua/interfaces/cmds/session.py`
  - `src/conflua/interfaces/mcp.py`
  - `tests/unit/bootstrap/test_preferences.py`、`tests/unit/interfaces/{test_preferences,test_member_models,test_runtime_interfaces}.py` 及新增模型过滤单测
- **T02 独占（前端服务、i18n 与设置页）**：
  - `web/src/services/preferencesApi.ts`
  - `web/src/services/roomApi.ts`
  - `web/src/stores/preferences.ts`
  - `web/src/stores/sessionModels.ts`
  - `web/src/domains/settings/AgentSettingsCard.vue`
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/stores/preferences.test.ts`、`web/tests/services/roomApi.test.ts` 及新增设置页模型选择逻辑单测
- **T03 独占（前端房间模型/推理强度选择器与新建会话，前置等待 T02 accepted；修订 2 增补 i18n 文案微调）**：
  - `web/src/domains/room/useSessionModels.ts`
  - `web/src/domains/room/RoomModelPicker.vue`
  - `web/src/domains/room/RoomSetupDialog.vue`
  - `web/tests/domains/room/useSessionModels.test.ts`
  - `web/src/i18n/zh-CN.ts`（仅更新 `models.allEfforts`）
  - `web/src/i18n/en.ts`（仅更新 `models.allEfforts`）
- **T05 独占（前端设置页宽幅与紧凑多列卡片布局优化，依据 `seq: 120` 用户指令增补）**：
  - `web/src/domains/settings/SettingsPage.vue`
  - `web/src/domains/settings/AgentSettingsCard.vue`
  - `web/src/domains/settings/SettingsCard.vue`（按需）
- **T06 独占（消息框 `@` 成员选择横向卡片与后端 `sessions.model` 单一事实源，依据 `seq: 121`/`seq: 129`/`seq: 133`/`seq: 147` 由 `@开发2` 实施）**：
  - 后端：`migrations/sqlite/sql/0003_session_model/01_add_session_model.up.sql`、`migrations/sqlite/versions/0003_session_model.py`、`src/conflua/domain/rooms/models/rooms.py`、`src/conflua/infrastructure/persistence/schema/{models,mappers}.py`、`src/conflua/application/members/{ports,service}.py`、`src/conflua/infrastructure/persistence/repositories/members.py` 及对应后端单测；
  - 前端：`web/src/services/roomApi.ts`、`web/src/domains/room/{memberSessionName.ts,RoomComposer.vue}`、`web/tests/domains/room/memberSessionName.test.ts`。
- **T04 职责（测试组，前置等待 T01、T02、T03、T05、T06 全部 accepted）**：只读验证与全仓门禁，产出 `docs/verification/20261129-agent-allowed-models.md`。

## 子任务与协调

### 协调信息

- 方案修订：4（Accepted；依据 `seq: 107` 修订消息框完整列表交互，依据 `seq: 120` 增补 T05 设置页紧凑多列卡片由 `@开发1` 实施，依据 `seq: 121`/`seq: 123` 增补 T06 消息框 `@` 成员选择列表展示现有图标由 `@开发2` 并行实施）。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：`架构`（`0SCCZAP1M01ZR`）。
- 工作基线：`d715459`。
- 阶段授权：频道 `seq: 89` 用户授权推进实施与验收；第一波并行派发 `T01` 给 `开发1`、`T02` 给 `开发2`；`T02` accepted 后派发 `T03`；`T01` 与 `T03` 全部 accepted 后派发 `T04` 给 `测试`。**所有执行者禁止擅自执行 `git commit`/`git push`**。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [T01-backend-allowed-models-and-filtering.md](../task/20261129-agent-allowed-models/T01-backend-allowed-models-and-filtering.md) | 无 | `Preferences.agents.<runtime>.models` 持久化与读写、`/api/session/models?all=true`、`MemberService` 白名单过滤（保留当前模型推理强度）、HTTP/CLI/MCP 对齐与后端单测 | A01、A02 |
| T02 | [T02-web-preferences-and-settings-model-picker.md](../task/20261129-agent-allowed-models/T02-web-preferences-and-settings-model-picker.md) | 无 | `preferencesApi`/`roomApi`/`preferences`/`sessionModels` 扩展、`AgentSettingsCard.vue` 可用模型多选交互、全部冻结 `i18n` 文案与前端单测 | A03 |
| T03 | [T03-web-compact-model-picker-and-new-session.md](../task/20261129-agent-allowed-models/T03-web-compact-model-picker-and-new-session.md) | T02 accepted | `useSessionModels.ts`、`RoomModelPicker.vue` 对称精简模型与推理强度选择器、`RoomSetupDialog.vue` 过滤与空态联动及单测 | A04、A05 |
| T05 | [T05-web-settings-compact-grid-layout.md](../task/20261129-agent-allowed-models/T05-web-settings-compact-grid-layout.md) | T02 accepted | 设置页放宽内容区宽度（保持左侧锚点导航不变）、智能体卡片保持从上至下排布，可用模型区全宽展开并去掉勾选框改为行式多列可点击切换卡片（`seq: 126`/`seq: 128`） | A03 |
| T06 | [T06-web-composer-mention-member-icon.md](../task/20261129-agent-allowed-models/T06-web-composer-mention-member-icon.md) | 无（与 T05 零重叠并行） | 消息框 `@` 唤起的成员选择列表改用横向卡片网格展示（图标替代 `@` + 附带展示成员当前模型，`seq: 121`/`seq: 129`） | 交互优化（`seq: 121`/`seq: 129`） |
| T04 | [T04-integration-and-verification.md](../task/20261129-agent-allowed-models/T04-integration-and-verification.md) | T01、T02、T03、T05、T06 全部 accepted | 全仓前后端门禁、单元与集成测试、`A01`–`A06` 及新增交互核对与验证记录 | A06 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发1（`0SCCFQ5M400X4`） | `T01-20261129-dev1-01` | 基线 `d715459` + 工作区差异；[T01](../task/20261129-agent-allowed-models/T01-backend-allowed-models-and-filtering.md) | 2026-11-29 11:50 架构审查通过：Preferences `models` 校验/合并、`/api/session/models?all=true` 与默认过滤、`SessionModelCatalog` 保留当前模型显示名/推理强度及 CLI/MCP 对齐无越界，复验 `mypy src tests migrations`、`ruff check .` 与 85 项定向单测全绿 |
| T02 | accepted | 开发2（`0SCCFNENW00DE`） | `T02-20261129-dev2-02` | 基线 `d715459` + 工作区差异；[T02](../task/20261129-agent-allowed-models/T02-web-preferences-and-settings-model-picker.md) | 2026-11-29 12:19 架构复审通过：`sessionModels.ts` `invalidateAll()` 统一推进 `generations` 并配合 `select()` `finally` 补刷/退订清空，3 项交错并发回归单测覆盖完整，独立复验前端 typecheck/lint/prettier/300 项 Vitest 全绿 |
| T03 | accepted | 开发2（`0SCCFNENW00DE`） | `T03-20261129-dev2-02` | 基线 `d715459` + 工作区差异；[T03](../task/20261129-agent-allowed-models/T03-web-compact-model-picker-and-new-session.md) | 2026-11-29 12:08 架构复审通过：`RoomModelPicker` 对称展示当前值与 `...` 完整列表并保留 `:aria-pressed` 选中样式，`useSessionModels` 复用 `runtimeRegistry` 且零废弃残留，`RoomSetupDialog` 过滤/空态联动与 `models.allEfforts` 文案对齐，独立复验前端 typecheck/lint/prettier/297 项 Vitest 全绿 |
| T05 | accepted | 开发1（`0SCCFQ5M400X4`） | `T05-20261129-dev1-01` | 基线 `d715459` + 工作区差异；[T05](../task/20261129-agent-allowed-models/T05-web-settings-compact-grid-layout.md) | 2026-11-29 12:34 架构复审通过：`SettingsPage.vue` 1440px 宽幅 + `AgentSettingsCard.vue` 从上至下结构与无勾选框行式多列点击切换卡片，`jev-ultrafast-mcp` 实看 `/preferences` 截图与前端 42 文件 300 项及静态门禁全绿 |
| T06 | accepted | 开发1（`0SCCFQ5M400X4`） | `T06-20261129-dev1-03` | 基线 `d715459` + 工作区差异；[T06](../task/20261129-agent-allowed-models/T06-web-composer-mention-member-icon.md) | 2026-11-29 14:11 架构复审通过：合并 `0002_relax_session_runtime`（单 head `relax_session_runtime_20261129`）、`sessions.model` 单一事实源、本机开发库就地对齐、左侧成员树单行小字模型（已按 `seq: 164` 单行收口并实看截图）及 `@` 单列纵向成员图标列表（`seq: 165`），前后端独立复验全绿（后端定向 25 项 + mypy 296 文件 + Ruff；前端 42 文件 304 项 + typecheck/lint/prettier） |
| T04 | accepted | 测试（`0SCDT9N4803SA`） | `T04-20261129-qa-03` | 基线 `d715459` + 全部已接受工作区差异；[T04](../task/20261129-agent-allowed-models/T04-integration-and-verification.md) · [验证记录](../verification/20261129-agent-allowed-models.md) | 2026-11-29 14:20 终验通过并由架构登记 accepted：A01–A06 全部达成，后端 Alembic 单 head / mypy 296 文件 / Ruff / 648 项测试全绿，前端 typecheck / lint / format / 304 项测试全绿，Chromium 复验 `@` 240px 弹层同行模型、成员树 hover 模型、设置页卡片与 `AppMenu` 悬浮全部通过，A05 并发竞态重放修复确认 |

### DAG 与集成

```mermaid
flowchart LR
    T01["T01 后端偏好扩展与模型过滤（开发1）"] --> T04["T04 全仓集成与门禁验收（测试）"]
    T02["T02 前端偏好服务、i18n与设置页模型选择（开发2）"] --> T03["T03 前端消息框精简选择器与新建会话联动"]
    T03 --> T04
```

- 第一波：`T01`（`开发1`）与 `T02`（`开发2`）物理文件零重叠，并行实施；
- 第二波：`T02` 经架构审查 `accepted` 后立即派发 `T03`；
- 第三波：`T01` 与 `T03` 全部 `accepted` 后派发 `T04` 给测试组验收。

### 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-29 11:30:00 | — | — | 架构 | 基于基线 `d715459` 起草总计划修订 1 与 T01–T04 局部方案（Draft）。 |
| 2026-11-29 11:35:00 | T01 | `T01-20261129-dev1-01` | 开发1（`0SCCFQ5M400X4`） | 依据频道 `seq: 89` 授权，计划转 Accepted 并派发第一波 T01（基线 `d715459`）。 |
| 2026-11-29 11:35:00 | T02 | `T02-20261129-dev2-01` | 开发2（`0SCCFNENW00DE`） | 依据频道 `seq: 89` 授权及 `seq: 90` 认领申请，正式派发第一波 T02（基线 `d715459`）。 |
| 2026-11-29 11:53:40 | T03 | `T03-20261129-dev2-01` | 开发2（`0SCCFNENW00DE`） | 前置 T02 经架构审查 accepted，顺应 `seq: 104` 接续意愿，正式派发第二波 T03。 |
| 2026-11-29 12:03:30 | T03 | `T03-20261129-dev2-02` | 开发2（`0SCCFNENW00DE`） | 依据 `seq: 107` 用户需求变更升级方案至修订 2，派发 T03 返工（`...` 展示完整可用模型列表与完整推理强度列表，不再排除当前使用项并保持选中样式，同步移除 `otherModelOptions`/`otherReasoningEfforts` 与微调 `models.allEfforts` 文案）。 |
| 2026-11-29 12:08:00 | T04 | `T04-20261129-qa-01` | 测试（`0SCDT9N4803SA`） | T01、T02、T03（含修订 2 返工）全部 accepted，正式派发第三波 T04 全仓集成回归与门禁验收。 |
| 2026-11-29 12:15:00 | T02 | `T02-20261129-dev2-02` | 开发2（`0SCCFNENW00DE`） | 依据 T04 验收（`seq: 116`）复现的 A05 并发缓存一致性缺陷，派发 T02 返工修复 `sessionModels.ts` `invalidateAll()` / `select()` 竞态并补齐交错回归测试；T04 暂置 `blocked` 待返工验收后复测。 |
| 2026-11-29 12:19:30 | T05 | `T05-20261129-dev1-01` | 开发1（`0SCCFQ5M400X4`） | `T02-20261129-dev2-02` 复审 accepted；依据 `seq: 120` 用户指令，总计划升级至修订 3，正式登记并派发 T05（设置页紧凑多列卡片布局优化）给 `开发1`，T04 待 T05 accepted 后统一复验收口。 |
| 2026-11-29 12:22:00 | T06 | `T06-20261129-dev2-01` | 开发2（`0SCCFNENW00DE`） | 依据 `seq: 121`、`seq: 123` 用户指令，总计划升级至修订 4，正式登记并派发 T06（消息框 `@` 成员选择列表改用现有成员图标替代 `@`）给 `开发2` 与 T05 并行实施。 |
| 2026-11-29 12:30:00 | T06 | `T06-20261129-dev2-02` | 开发2（`0SCCFNENW00DE`） | 依据 `seq: 129` 用户追加指令，扩展 T06 为「`@` 成员列表横向卡片网格展示并附带展示成员当前模型」，复用 `useSessionModelsStore`（`notifyOnReadError: false`）。 |
| 2026-11-29 12:35:00 | T04 | `T04-20261129-qa-02` | 测试（`0SCDT9N4803SA`） | `T02-20261129-dev2-02`、`T05-20261129-dev1-01`、`T06-20261129-dev2-01` 全部 accepted，且完成 `seq: 135` `AppMenu.vue` 悬浮展开小改（架构直改并经实测与门禁验证）；正式放行 T04 第二轮全仓复验与最终收口。 |
| 2026-11-29 12:46:00 | T06 | `T06-20261129-dev2-02` | 开发2（`0SCCFNENW00DE`） | 依据 `seq: 133`、`seq: 147` 用户指令直接派发方案 B（后端 `sessions.model` 单一事实源 + 前端 `@` 横向成员卡片附带模型展示）给 `开发2` 实施，T04 暂挂待其 accepted 后一并终验收口。 |
| 2026-11-29 13:47:00 | T06 | `T06-20261129-dev1-03` | 开发1（`0SCCFQ5M400X4`） | `开发2` 已完成后端生产代码、`roomApi.ts` 与 `test_member_models.py`，但托管会话连续 4 次被服务端重启打断；为避免继续空转，仲裁转派 `开发1`（Codex 持久会话）接手收尾最后 3 处文件并交付复审。 |
| 2026-11-29 14:11:00 | T04 | `T04-20261129-qa-03` | 测试（`0SCDT9N4803SA`） | `T06-20261129-dev1-03` 及左侧成员树单行模型收口全部 accepted，业务代码完全锁定，正式放行 T04 最终全仓验收与收口。 |

## 检查与验证安排

- **T01**：`uv run --locked --no-sync mypy src tests migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit/bootstrap/test_preferences.py tests/unit/interfaces/test_preferences.py tests/unit/interfaces/test_member_models.py tests/unit/interfaces/test_runtime_interfaces.py`。
- **T02**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。
- **T03**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。
- **T04**：全仓后端（`mypy`、`ruff check/format`、`pytest` 单元 + 集成）与前端（`typecheck`、`lint`、`format`、`vitest`）全绿。

## 风险与恢复

- **当前会话模型不在白名单导致推理强度丢失**：已通过 `SessionModelCatalog` 新增 `currentModelDisplayName` 与 `currentModelReasoningEfforts` 从契约层彻底根除。
- **设置页并发保存竞争**：`usePreferencesStore` 现有 `saving` 守卫在保存中会忽略新写入；设置页多选勾选时若处于 `saving` 状态需禁用复选框（沿用现有 `controlsDisabled`）避免丢写。
- **回滚安排**：不涉及数据库变更，`preferences.json` 中新增的 `models` 为向后兼容可选字段，可随时无损回滚代码。

## 用户审查记录

- 2026-11-29（修订 1）：起草总计划及 T01–T04 子任务方案（Draft），待用户审查并授权派发任务和实施。
