# Plan / 计划：reasoning-effort-and-default-model

最后修改时间: 2026-12-31 22:38:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261231-reasoning-effort-and-default-model.md`（`Accepted`，来源频道 `0SPW5W67805D5` `seq: 1`–`seq: 3`）。
- 覆盖验收标准：`A01`–`A07`。

## Technical decisions / 技术设计与决策

### 1. 偏好存储契约（`preferences.json` & `/api/preferences`）
- 在 `conflua_domain::preferences::AgentPreferences` 新增两个字段（保持 `extra` 未知字段透传不变）：
  - `#[serde(rename = "defaultModel", skip_serializing_if = "Option::is_none")] pub default_model: Option<String>`
    - 校验规则：禁止 `\0`/`\r`/`\n`，trim 后为空表示清空（存储时归一化为 `None`），非空长度 `1..=256`。
  - `#[serde(rename = "modelReasoningEfforts", skip_serializing_if = "Option::is_none")] pub model_reasoning_efforts: Option<BTreeMap<String, String>>`
    - 校验规则：最多 200 项；key 禁止控制字符且 trim 后 `1..=256`；value 禁止控制字符与空白，trim 后若为空串则移除该模型覆盖项，非空长度 `1..=64`；归一化后若为空 map，仍视为有效更新（清空全部覆盖，存储时可存 `None` 或空 map，响应稳定输出 `{}`）。
- `merge_agent_prefs` 语义：
  - `default_model`：`Some("")` 清空为 `None`；`Some(non_empty)` 覆盖。
  - `model_reasoning_efforts`：`Some(map)` 整表替换（已过滤空值；传 `{}` 清空全部覆盖）。
  - **一致性守卫**：当 `models` 更新为非空列表且未同次指定新的非空 `default_model` 时，若原 `default_model` 不在新的非空 `models` 中，自动清空原 `default_model` 为 `None`。
- `GET /api/preferences` 与 `PATCH /api/preferences` 响应中，每个 `agents.<runtime>` 稳定输出：
  ```json
  {
    "path": "agy",
    "permission": "full-access",
    "models": ["gemini-4-neon", "gemini-helium"],
    "defaultModel": "gemini-helium",
    "modelReasoningEfforts": {
      "gemini-4-neon": "xhigh",
      "gemini-helium": "high"
    },
    "HTTPS_PROXY": ""
  }
  ```
  未设置时 `defaultModel` 输出 `""`，`modelReasoningEfforts` 输出 `{}`。

### 2. 默认模型与推理强度纯函数解析规则（前后端同口径）
在 `conflua_domain::preferences` 提供纯函数，供 `conflua-runtimes` / `conflua-http` 复用，Web 端在 `agentModels.ts` / `useSessionModels.ts` 实现完全等价纯函数：
1. **有效默认模型解析 `resolve_effective_default_model(selectable_models, configured_default)`**：
   - 若 `selectable_models.len() == 1` → 返回 `Some(selectable_models[0])`（唯一可选项即默认）。
   - 若 `selectable_models.len() > 1` 且 `configured_default` 非空且存在于 `selectable_models` → 返回 `Some(configured_default)`。
   - 否则 → 返回 `None`（未指定默认模型）。
2. **模型有效默认推理强度解析 `resolve_effective_reasoning_effort(supported_efforts, upstream_default, configured_effort)`**：
   - 若 `supported_efforts` 非空：
     1. 若 `configured_effort` 存在且在 `supported_efforts` 中 → 返回 `configured_effort`；
     2. 否则若 `"high"` 在 `supported_efforts` 中 → 返回 `"high"`（**D01：默认用高**）；
     3. 否则若 `upstream_default` 存在且在 `supported_efforts` 中 → 返回 `upstream_default`；
     4. 否则返回 `supported_efforts[0]`。
   - 若 `supported_efforts` 为空：
     - 若存在显式 `configured_effort`（如 Grok 等静态列表不含枚举场景，或在已知有效配置下）且调用方处于运行期非静态展示场景，可在校验允许时透传并在不支持时降级；在 `SessionModelOption` 静态展示时，若模型明确不支持推理强度（如 `supported_efforts` 为空且无显式配置），`effectiveReasoningEffort` 返回 `None`。
3. **恢复/冷启动推理强度解析 `resolve_resume_reasoning_effort(stored_session_effort, configured_model_effort, supported_efforts)`**：
   - 优先级：`stored_session_effort`（成员自身上次已设置强度，D02）→ `configured_model_effort`（设置页该模型配置）→ `"high"`（若在 `supported_efforts` 中）。
   - 若 `supported_efforts` 非空，所有候选均须命中 `supported_efforts`，未命中则继续向下一级回退，全部不命中返回 `None`（不强行覆盖，绝不阻断恢复）。

### 3. `GET /api/session/models` 与新建会话/成员接口契约
- `SessionModelOption` 保留全部既有字段，新增 3 个向后兼容字段：
  ```json
  {
    "id": "gemini-helium",
    "model": "gemini-helium",
    "displayName": "Gemini Helium",
    "description": "",
    "defaultReasoningEffort": "high",
    "supportedReasoningEfforts": ["low", "medium", "high", "xhigh"],
    "isDefault": true,
    "configuredReasoningEffort": "high",
    "effectiveReasoningEffort": "high"
  }
  ```
  - 当 `include_all=false`（默认）：基于过滤后的可选列表 `allowed_options` 计算 `isDefault`（唯一可选自动 `true`，否则仅匹配 `defaultModel` 者为 `true`）。
  - 当 `include_all=true`：基于当前有效可选集合（若 `allowed_models` 非空则取其中存在于全量中的子集，否则取全量）计算 `isDefault`。
- `POST /api/channel/{ch}/member`（`session.kind == "new"`）与 `POST /api/session`：
  - `model` 放宽为 `Option<String>`（空串视为未传或拒绝空白，未传 `None` 走默认模型解析）：
    - 若传入非空 `model` → 直接采用；
    - 若省略 `model` → 调用 `list_session_model_options(runtime, false)` 取可选列表并用 `resolve_effective_default_model` 解析；若解析出 `None`（无可用模型或多个可选模型未配置 `defaultModel`），返回 `422 validation_error`（明确提示请在设置页配置默认模型或显式传入 `model`）。
  - `reasoningEffort` 仍为 `Option<String>`：
    - 若显式传入非空值 → 直接采用；
    - 若省略 → 基于已确定的 `(runtime, model)` 结合 `preferences` 与 `supported_reasoning_efforts` 解析有效默认推理强度（有则自动传给 `create_session`，无则传 `None`）。

### 4. 数据库迁移与会话表持久化（SQLite & PostgreSQL）
- 新增迁移 `0008_session_reasoning_effort`：
  - `migrations/sqlite/sql/0008_session_reasoning_effort/01_session_reasoning_effort.up.sql`（revision `sqlite_session_reasoning_effort_20261231`，`down_revision: Some("sqlite_perf_indexes_20261231")`）：
    `ALTER TABLE sessions ADD COLUMN reasoning_effort TEXT;`
  - `migrations/postgresql/sql/0008_session_reasoning_effort/01_session_reasoning_effort.up.sql`（revision `postgresql_session_reasoning_effort_20261231`，`down_revision: Some("postgresql_perf_indexes_20261231")`）：
    `ALTER TABLE sessions ADD COLUMN IF NOT EXISTS reasoning_effort TEXT;`
- `conflua_domain::models::Session` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub reasoning_effort: Option<String>`。
- `conflua-storage` 同步更新：
  - `upsert_session` 读写 `reasoning_effort`（冲突更新时用 `COALESCE(excluded.reasoning_effort, sessions.reasoning_effort)` 防止空值冲掉既有强度）。
  - `list_sessions` / `find_session` / `find_session_globally` 读取 `reasoning_effort`。
  - `update_session_model_atomic` 扩展为支持同步更新 `reasoning_effort: Option<&str>`（传 `None` 保留原值，传 `Some(v)` 更新）。
  - `update_member_and_session_presence_for_resume_atomic` 与 `update_member_and_session_presence_atomic` 同步写入 `reasoning_effort: Option<&str>`。
  - 新增 `find_session_model_and_effort_globally(session_id)` 供 `DeliveryRunner` 快速查询 `(runtime, model, reasoning_effort)`。

### 5. 四端运行时恢复 / 冷启动与 `DeliveryRunner` 对齐
- `RuntimeAdapterPort` 与 `RuntimeManager`：
  - `resume_session` 扩展携带可选 `preferred_reasoning_effort: Option<&str>`（或通过新增带默认委托的 `resume_session_with_effort` 保持既有测试 mock 兼容！推荐在 `RuntimeAdapterPort` 上新增 `resume_session_with_effort` 默认委托 `resume_session` 并在 `LiveRuntimeAdapter` 实现，同时 `member_model_catalog` 透传 `stored_reasoning_effort`）。
  - `DeliveryRequest` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub preferred_model: Option<String>` 与 `pub preferred_reasoning_effort: Option<String>`（仅由 `LiveRuntimeAdapter::claim_next` 为 `managed` 会话填充，`external` 维持零干涉）。
- 各运行时恢复实现（统一保证**最佳努力降级，不因强度不兼容阻断恢复或投递**）：
  - **Codex**：`thread/resume` 成功后，基于 `(preferred_effort, prefs[info.model], supported_efforts)` 计算目标强度；仅当目标强度非空且 `info.reasoning_effort != target` 时，调用 `thread/settings/update` 对齐（失败仅 `tracing::warn!` 并继续返回已恢复会话）。`deliver` 触发 `thread not loaded` 自动 `resume_thread` 时走同一路径。
  - **Antigravity / Grok（ACP）**：`ensure_worker` / `open_worker_locked` 接收 `resume_effort_resolver`（或 `stored_effort` + `prefs_fn`），在 `session/resume` 拿到 `state`（含 `current_model_id` 与 `thought_levels`）后计算目标强度；若与当前不同且在 `thought_levels` 内，调用 `apply_model_and_effort(..., None, Some(effort))`（恢复模式下降级记录日志不关闭 worker）。
  - **Claude Code**：`ensure_worker` 在 `resume == true` 时解析目标强度（`stored_effort` → `prefs[model]` → `"high"` 若支持），启动前若已确知且兼容则传 `--effort`，启动 `initialize` 拿到 `models` 后若尚未生效且受当前模型支持则补发 `apply_flag_settings({ settings: { effortLevel } })` 并写入 `SessionState.effort`；不兼容时仅记日志不失败。

### 6. Web 设置页与新建成员交互（`web/`）
- **设置页（`AgentSettingsCard.vue` + `agentModels.ts`）**：
  - 将原单按钮 `agent-model-option` 拆分为无嵌套交互的卡片容器 `agent-model-card`：
    - 主区：`<button type="button" class="agent-model-toggle-btn" :aria-pressed="item.selected">`（切换启用/禁用模型，展示名称、模型 ID、`不可用` 标签）。
    - 辅助控制行（仅对当前「可选集合」内的可用模型展示，即 `selectedModels.length > 0 ? item.selected : true` 且 `!item.unavailable`）：
      1. **默认模型区**：仅当 `selectableCount > 1` 时渲染！已设为默认时显示「默认」标识（清晰状态），未设为默认时显示紧凑「设为默认」按钮；当 `selectableCount <= 1` 时**完全不渲染**默认标记与按钮（严格符合 D05）。
      2. **默认推理强度区**：仅当 `item.supportedReasoningEfforts.length > 0` 时渲染，以紧凑选项组（单选胶囊或紧凑控件）展示该模型支持的档位，高亮当前有效默认强度（`configured` → `"high"` 若支持 → 模型自带默认 → 首个档位），点击即调用 `savePatch({ modelReasoningEfforts: nextMap })` 持久化。
  - 交互边界：
    - 取消勾选当前 `defaultModel` 时，同次 `savePatch` 将 `defaultModel: ""` 清空；
    - 首次从“允许全部”勾选 1 个模型时，若原 `defaultModel` 不在该单模型内则自动清空 `defaultModel: ""`（此时 `selectableCount === 1`，无须标记）。
- **新建成员弹窗（`useRoomSetupMemberState.ts` + `useSessionModels.ts`）**：
  - 切换/加载 runtime 模型时：
    - 默认模型优先顺序：当前弹窗已手动选中的有效模型 → 设置页有效默认模型（唯一可选模型或 `preferences.agents[runtime].defaultModel`）→ `localStorage` 上次模型 → 首项。
    - 默认推理强度优先顺序：设置页 `preferences.agents[runtime].modelReasoningEfforts[selectedModel]` → `"high"`（若支持）→ 模型自带 `defaultReasoningEffort` → 首项。**不再被 `localStorage` 残留强度覆盖设置页配置**；弹窗内手动改选仍正常生效于本次创建。
  - 在「添加成员」弹窗切换模型时，联动刷新该新模型对应的设置页默认推理强度（而非沿用上一个模型的强度）。
- **消息框模型选择器（`RoomModelPicker.vue`）**：保持现有按单成员实时切换模型/推理强度交互，不反向修改 `preferencesStore`。

### 7. CLI / MCP 与插件 Skill 对齐
- **CLI（`crates/conflua-cli/`）**：
  - `conflua preferences update` 为 `codex|antigravity|grok|claude` 新增 `--<rt>-default-model <MODEL>`（`""` 清空）与 `--<rt>-model-reasoning-efforts <JSON>`（JSON 对象如 `'{"gpt-5":"high"}'`，`""` 或 `"{}"` 清空）。
  - `conflua member add`（`--new` 模式）与 `conflua session create` 的 `--model` 改为可选（`Option<String>`），省略时透传后端自动按默认模型解析。
- **MCP（`crates/conflua-cli/src/mcp/{catalog.json,dispatch.rs}`）**：
  - `preferences_update` 新增 `<rt>_default_model`（string）与 `<rt>_model_reasoning_efforts`（object<string,string>）。
  - `member_add` 的 `NewMemberSession` 与 `session_create` 将 `model` 改为可选，并更新工具描述说明默认模型与默认推理强度解析规则。
- **Skills（`plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}`）**：
  - 更新 `lead` 与 `conflua` 添加会话规则：用户仅指定 Agent（未指定模型）时，先查 `session_models(runtime=RUNTIME)`，若返回项已有 `isDefault: true`（已配置默认模型或唯一可选模型），直接采用该模型（或省略 `model` 由服务端自动套用）而无须停下追问；仅在未指定 Agent 或目标 Agent 存在多个可选模型且未设默认模型时向用户确认。推理强度优先采用该模型的 `effectiveReasoningEffort`（或省略由服务端自动套用，默认 `"high"`）。
  - 补充 `preferences_update` 新增参数说明。

## Implementation steps / 实施步骤

1. **并行推进 T01（Rust 服务端核心）与 T02（Web 前端）**：两任务文件边界完全隔离（`crates/conflua-{domain,storage,runtimes,http}` + `migrations/` vs `web/`），严格遵循上述共享 JSON 契约同时开展。
2. **T01 完成后推进 T03（CLI / MCP 与 Skill 对齐）**：基于 T01 落地的 HTTP 契约，更新 `crates/conflua-cli/` 与 `plugins/conflua/skills/` 并补充单测。
3. **主责合流审查与本地预检**：审阅 T01–T03 真实 diff，必要时顺手补齐集成胶水。
4. **独立验收（T04，`agy+neon`）**：拉起独立 `验收审查` 成员审查全部真实 diff，运行全量检查与测试，对照 `A01`–`A07` 输出验证结论并写入 `docs/verification/20261231-reasoning-effort-and-default-model.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1；工作目录 `D:/SourceCodes/mywork/conflua`（当前分支 `develop` 基线 `c44941a0`，注意工作区有既有未提交文件 `RELEASE.md` / `RELEASE.en.md` 严禁触碰）；用户授权来源：频道 `0SPW5W67805D5` `seq: 3`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T1 | `docs/task/20261231-reasoning-effort-and-default-model/T01-backend-prefs-storage-runtimes-http.md` | 无 | `conflua-{domain,storage,runtimes,http}` + `0008` 双库迁移 + 后端单测（覆盖 `A01`–`A06` 后端侧） |
| T02 | T2 | `docs/task/20261231-reasoning-effort-and-default-model/T02-web-settings-and-new-member-defaults.md` | 无 | `web/` 设置页默认模型与按模型推理强度、新建成员联动、双语与单测（覆盖 `A01`–`A04` 前端侧） |
| T03 | T3 | `docs/task/20261231-reasoning-effort-and-default-model/T03-cli-mcp-and-skills-alignment.md` | T01 | `crates/conflua-cli/` + `plugins/conflua/skills/` + CLI/MCP 单测（覆盖 `A01`–`A03`、`A06` CLI/MCP/Skill 侧） |
| T04 | T4 | `docs/task/20261231-reasoning-effort-and-default-model/T04-independent-review-and-verification.md` | T01, T02, T03 | 独立 diff 审查、全量质量门禁实测与 `docs/verification/` 证据（覆盖 `A01`–`A07`） |

- 集成顺序与责任：T01 与 T02 无文件交集、立即并行；T01 经主责快速核对后解锁 T03；T01–T03 全部完成后由主责（`产品`）统筹联调并派发 T04 交由 `验收审查`（`agy+neon`）独立验收，主责基于实测结果完成收口汇报。

## Checks and review / 检查与审查记录

- **Rust 门禁**：
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --locked`
- **Web 门禁**（在 `web/` 目录）：
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run test`
  - `corepack.cmd pnpm run build`
- **仓库卫生**：`git diff --check`；确认未改动无关文件（尤其保留 `RELEASE.md` / `RELEASE.en.md` 原状）。
