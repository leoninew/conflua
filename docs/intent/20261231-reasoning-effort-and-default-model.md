# Intent / 意图：reasoning-effort-and-default-model

最后修改时间: 2026-12-31 22:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

### 背景与问题
1. **推理强度未进入服务端设置页存储**：当前 `preferences.json -> agents.<runtime>` 仅持久化 `path`、`permission`、`models`（可用模型白名单）与 `HTTPS_PROXY`。Web 新建成员弹窗仅靠浏览器本地 `localStorage`（`member-new-session`）记忆上次选择，无法跨浏览器/移动端/远端共享；通过 HTTP / CLI / MCP 新建成员未传 `reasoningEffort` 时也不会读取用户偏好。
2. **恢复成员时丢失已设置的推理强度**：数据库 `sessions` 表目前仅记录 `model` 列、未记录 `reasoning_effort`。托管成员离线或服务重启后，无论是手动「恢复成员 / 批量恢复」（`member_resume`）还是被 `@` 发消息由 `DeliveryRunner` 自动拉起，四端（Antigravity / Grok / Claude / Codex）均未按已设置的推理强度恢复（其中 Claude 本地 transcript 不记录强度，ACP 重开以 `None` 启动，恢复后直接回退至 CLI 默认）。
3. **缺少按智能体预置默认模型，Skill 拉起成员被迫反复追问**：当前设置页只能勾选「允许使用的模型」集合、无法指定默认模型，导致 `lead` / `conflua` Skill 在用户未显式声明模型时必须停下来询问确认；同时当某智能体仅剩 1 个可选模型时，它天然就是默认模型，却没有统一的默认解析语义。

### 目标
1. **设置页按模型持久化默认推理强度（默认「高」）**：在每个智能体设置中按模型存储默认推理强度（`modelReasoningEfforts`）；支持推理强度的模型未显式自定义时默认取 `"high"`（若该模型不支持 `"high"` 则回退至该模型自带 `defaultReasoningEffort` 或首选项）。
2. **设置页按智能体持久化默认模型（单可选项隐式默认无须标记）**：在每个智能体设置中支持从当前可选模型集合中指定一个默认模型（`defaultModel`）；当该智能体仅有 1 个可选模型时，该模型即为默认模型，UI 不展示多余的「默认 / 设为默认」标记。
3. **新建成员与恢复成员全链路贯通**：
   - Web 弹窗及 HTTP / CLI / MCP 新建托管成员时，默认套用设置页配置好的默认模型与该模型的默认推理强度（显式传参或弹窗临时改选优先）。
   - 数据库 `sessions` 表持久化每个会话的 `reasoning_effort`；成员离线后手动恢复或被消息自动拉起（含模型查询冷启动）时，优先恢复该成员上次设置过的推理强度，若历史会话无记录则回退至设置页为该模型配置的默认强度（不支持时平滑降级，不阻塞恢复）。
   - 同步更新 `conflua` 与 `lead` Skill 规则：当目标智能体存在已配置默认模型或仅 1 个可选模型时，拉起成员无需重复向用户询问模型，直接采用默认模型与对应默认推理强度。

## Scope / 范围

### 本轮纳入范围
1. **领域与偏好持久化（Rust）**：
   - `preferences.json -> agents.<runtime>` 新增 `defaultModel`（字符串，空串清空）与 `modelReasoningEfforts`（`modelId -> effort` 映射，空串值或 `{}` 清空），并保留未知历史字段向后兼容。
   - 新增共享纯函数统一解析默认模型与模型有效默认推理强度（配置值 → `"high"`（若支持）→ 模型自带 `defaultReasoningEffort` → 首个支持档位）。
2. **数据库迁移与会话持久化（SQLite & PostgreSQL）**：
   - 新增正向迁移 `0008_session_reasoning_effort`，为 `sessions` 表增加可空列 `reasoning_effort TEXT`。
   - 新建成员、消息框切换模型/推理强度、查询/恢复成员观测同步时，持久写入并读取 `sessions.reasoning_effort`。
3. **四端运行时（Codex / Antigravity / Grok / Claude）与 HTTP 契约**：
   - `GET /api/preferences` 与 `PATCH /api/preferences` 读写 `defaultModel` 与 `modelReasoningEfforts`；取消勾选当前默认模型时自动清理失效 `defaultModel`。
   - `GET /api/session/models` 返回的 `SessionModelOption` 新增 `isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort`（保留原有 `defaultReasoningEffort` 字段向后兼容）。
   - `POST /api/channel/{ch}/member`（`session.kind == "new"`）与 `POST /api/session` 将 `model` 放宽为可选（未传时解析默认模型，多可选且未配置默认模型时返回清晰 `422` 错误），未传 `reasoningEffort` 时自动解析应用模型默认推理强度。
   - 手动 `member_resume`、`DeliveryRunner` 离线自动拉起、`member_get_models` 冷启动统一对 `managed` 会话按优先级（`sessions.reasoning_effort` → 设置页该模型配置 → `"high"` 若支持 → 不强覆）恢复推理强度，对 `external` 外部非托管会话维持防碰撞零干涉；遇到目标模型不支持的强度平滑降级不导致恢复失败。
4. **Web 设置页与新建成员交互（`web/`）**：
   - `AgentSettingsCard.vue`：在模型卡片中为支持推理强度的模型提供按模型默认推理强度配置（默认高亮 `"high"` 或模型回退值）；当可选模型数量 `> 1` 时提供「默认 / 设为默认」标记与切换，当可选模型数量 `<= 1` 时隐式默认、不展示默认标记。
   - `RoomSetupDialog.vue` / `useRoomSetupMemberState.ts`：新建成员默认带入设置页默认模型与该模型配置的默认推理强度（优先级高于旧 `localStorage` 推理强度缓存），仍支持当次弹窗内临时改选。
   - `RoomModelPicker.vue`：保持消息框单成员模型/推理强度实时切换，仅更新该成员会话持久化记录，不反向修改全局设置页。
   - 中英文双语文案（`zh-CN` / `en`）与单元测试全覆盖。
5. **CLI / MCP 与插件 Skill 对齐**：
   - `conflua preferences update` 与 MCP `preferences_update` 补齐四端 `default_model` 与 `model_reasoning_efforts` 参数；`member add` / `session create` 允许省略 `--model`（按默认模型解析）。
   - 更新仓库 `plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}` 的拉起成员默认模型与推理强度约定。

### 明确不纳入范围
- 不回改已冻结的 Python `src/` 服务端与 Python Alembic 迁移（遵循 Pure-Rust 演进策略）。
- 不在设置页引入“允许使用的推理强度白名单”过滤（消息框区域仍保留当前模型支持的全部推理强度选项）。
- 不改变 `external` 外部非托管会话的防碰撞与只读边界（不自动拉起、不修改其推理强度）。
- 不做未获用户明确授权的 `git commit` / `git push` 或桌面安装包发布。

## Acceptance criteria / 验收标准

- **A01（设置页按模型持久化推理强度，默认「高」）**：`preferences.json`、`/api/preferences`、Web 设置页、CLI 与 MCP 均支持按智能体按模型读写 `modelReasoningEfforts`；模型支持推理强度且未显式覆盖时有效默认值为 `"high"`（不支持 `"high"` 时回退模型自带默认或首选项）；不支持推理强度的模型不展示强度选择且不写入无效值。
- **A02（设置页按智能体配置默认模型，单可选项无须标记）**：`preferences.json`、`/api/preferences`、Web 设置页、CLI 与 MCP 均支持按智能体读写 `defaultModel`；当某智能体可选模型数量 `> 1` 时可在可选模型中标记/切换默认模型；当可选模型数量 `<= 1` 时，该唯一模型自动作为有效默认模型，且设置页 UI 不渲染「默认 / 设为默认」标记；禁用当前默认模型时自动清理失效 `defaultModel`。
- **A03（新建成员默认使用设置页默认模型与推理强度）**：Web「添加成员」弹窗优先带入设置页默认模型及该模型的配置/默认推理强度（不被浏览器旧 `localStorage` 残留强度覆盖），且允许当次临时修改；HTTP / CLI / MCP 调用 `member_add(kind="new")` 与 `session_create` 省略 `model` 时自动解析默认模型（多可选且未设默认时返回明确 `422`），省略 `reasoningEffort` 时自动套用该模型的设置页默认强度（显式传入则优先）。
- **A04（会话推理强度持久化与消息框隔离）**：数据库 SQLite / PostgreSQL 迁移 `0008_session_reasoning_effort` 正向平滑升级并幂等可重跑；新建成员、消息框切换模型/推理强度后 `sessions.reasoning_effort` 正确入库；在消息框修改单成员强度不会反向修改全局 `preferences.json`。
- **A05（恢复成员与自动拉起保持已设置的强度）**：托管成员离线后，无论通过手动「恢复成员 / 批量恢复」（`member_resume`）、发消息触发 `DeliveryRunner` 自动拉起，还是 `member_get_models` 冷启动，均按「成员上次已设置强度 (`sessions.reasoning_effort`) > 设置页该模型配置强度 > `"high"`（若支持）> 模型默认」顺序恢复并作用于 Codex / Antigravity / Grok / Claude 四端；遇到不兼容强度时平滑降级不阻断恢复；`external` 成员零干涉。
- **A06（`session_models` 契约与 Skill 对齐）**：`GET /api/session/models`（含 CLI / MCP `session_models`）返回 `isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort` 且保持既有字段兼容；`plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}` 同步更新为“存在默认模型或仅 1 个可选模型时直接采用、无需追问模型；推理强度遵循模型配置并默认 `high`”。
- **A07（质量门禁与零回归）**：Rust（`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`）、Web（`typecheck`、`lint`、`format`、`vitest` 零警告、`build`）与 `git diff --check` 全部通过；不误改工作区既有 `RELEASE.md` / `RELEASE.en.md`。

## Workload and decomposition / 工作量与拆分

本需求跨 **Rust 领域/存储迁移/四端运行时/HTTP、Web 设置与新建成员前端、CLI/MCP 与插件 Skill**，按非重叠文件边界拆为 4 个子任务：
- **T01（后端核心：偏好模型、DB 迁移、四端运行时新建与恢复、HTTP 接口）**：`crates/conflua-{domain,storage,runtimes,http}` + `migrations/`，由 `后端开发`（`antigravity + gemini-helium`，`high`）实施。
- **T02（Web 前端：设置页默认模型与按模型推理强度配置、新建成员联动、双语与单测）**：`web/`，由 `前端开发`（`antigravity + gemini-helium`，`high`）与 T01 并行实施。
- **T03（CLI / MCP 对齐与 Conflua/Lead Skill 更新）**：`crates/conflua-cli/` + `plugins/conflua/skills/`，依赖 T01 后端契约落地后由 `后端开发`（`antigravity + gemini-helium`，`high`）续接完成。
- **T04（独立审查与全量验收）**：依赖 T01–T03 全部完成后，拉起独立 `验收审查`（`antigravity + gemini-4-neon`，`high`）对照真实 diff 与 A01–A07 实跑全量门禁并出具验证证据。

## Questions and decisions / 未决问题与决定

以下 5 项产品口径已于 2026-12-31 在频道 `0SPW5W67805D5`（`1231 推理强度`）获用户全部确认：

- **D01（配置粒度，Q1 选 B，`seq: 3`）**：设置页按**每个模型单独配置默认推理强度**（`modelReasoningEfforts`），模型支持推理强度且未显式覆盖时默认采用 `"high"`（高），不支持 `"high"` 时回退模型默认或首选项；不引入推理强度白名单过滤。
- **D02（恢复成员优先级，Q2 按推荐 A，`seq: 3`）**：持久化每个会话的 `reasoning_effort` 至 `sessions` 表；恢复成员时优先恢复该成员上次设置的强度，历史无记录会话回退到设置页该模型配置（及 `"high"` 兜底）；消息框切换仅影响当前成员，不反向改写设置页。
- **D03（恢复触发路径，Q3 按推荐，`seq: 3`）**：手动 `member_resume`、消息投递 `DeliveryRunner` 离线自动拉起、`member_get_models` 冷启动统一生效；`external` 外部非托管会话维持只读防碰撞不干涉。
- **D04（新建成员与代码落点，Q4 按推荐，`seq: 3`）**：Web 弹窗优先使用设置页配置覆盖旧 `localStorage` 残留强度；HTTP / CLI / MCP 省略 `reasoningEffort` 自动套用设置页默认强度；仅在 Rust 服务端 + Web + CLI/MCP 实施，不回改已冻结 Python `src/`。
- **D05（每 Agent 默认模型与 Skill 联动，`seq: 3`）**：为每个 Agent 的可选模型增加默认模型设置（`defaultModel`），**当且仅当可选模型数量 `> 1` 时展示并允许标记默认项；仅有 1 个可选项时它自动为默认、UI 无须标记**；同步更新 `conflua` / `lead` Skill 与 `member_add` / `session_create` 契约，有默认模型或唯一可选项时无须追问模型。

## Risks and review / 风险与审查记录

- **风险 1（Grok Build 静态模型列表缺少强度枚举）**：`grok --no-auto-update models` CLI 输出不含 `supportedReasoningEfforts`，仅在打开 ACP 会话后从 `configOptions` 获取。缓解：设置页不对无静态强度枚举的模型渲染伪造档位；运行期恢复/新建时在 ACP `open_worker_locked` 解析 `state.thought_levels` 后再应用强度，不支持则记日志并平滑回退，绝不阻塞会话启动。
- **风险 2（Codex `thread/resume` 与既有单测契约）**：既有 Codex 单测严格断言 `thread/resume` 入参字段。缓解：Codex 恢复时在 `thread/resume` 返回后再比对 `info.reasoning_effort`，仅当目标强度非空且与当前不一致时通过已有 `thread/settings/update`（含 `thread/setModel` 降级）对齐，且拒绝时降级放行、不破坏恢复成功率。
- **风险 3（工作区既有未提交文件）**：当前仓库工作区已有未提交修改 `RELEASE.md`、`RELEASE.en.md`，派发时须明确告知所有成员严禁触碰或还原这两个文件。
- **审查与授权记录**：
  - 2026-12-31 22:27：频道 `0SPW5W67805D5` `seq: 1`，用户提出设置页存储推理强度并打通新建成员与恢复成员，要求先理解意图。
  - 2026-12-31 22:31：频道 `0SPW5W67805D5` `seq: 2`，`产品` 完成源码核查并提交意图理解与 Q1–Q4 待确认项。
  - 2026-12-31 22:35：频道 `0SPW5W67805D5` `seq: 3`，用户确认 Q1 选 B（默认用高）、Q2–Q4 按推荐，并补充每 Agent 默认模型（单可选项隐式默认无须标记）及 Skill 联动，授权记录拆分任务并按需拉起 `agy+helium` 实现、`agy+neon` 验收。
