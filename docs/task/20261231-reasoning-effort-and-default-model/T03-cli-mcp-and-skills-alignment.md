# Task / 子任务 T03：cli-mcp-and-skills-alignment

最后修改时间: 2026-12-31 22:38:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：`docs/intent/20261231-reasoning-effort-and-default-model.md`（`Accepted`）
  - 总计划：`docs/plan/20261231-reasoning-effort-and-default-model.md`（Rev 1，`Accepted`）
  - 对应频道任务：`T3`
- **交付目标与验收**：完成 Rust CLI & MCP 工具契约对齐（偏好默认模型与按模型推理强度、`member_add` / `session_create` 放宽可选 `model`、`session_models` 说明更新），并同步更新仓库内置插件 Skill（`conflua` / `lead`）；对应 `A01`–`A03`、`A06` CLI/MCP/Skill 侧与 `A07`。
- **可写范围与前置依赖**：
  - **可写目录/文件**：
    - `crates/conflua-cli/`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - `plugins/conflua/skills/lead/SKILL.md`
    - `plugins/conflua/skills/lead/references/role-staffing.md`
  - **严禁触碰**：`web/`、`migrations/`、`RELEASE.md`、`RELEASE.en.md`（仅在发现 T01 极小接口缺口时通知主责协调）。
  - **直接前置依赖**：`T01`（依赖后端 `/api/preferences`、`/api/session`、`/api/channel/{ch}/member` 与 `/api/session/models` 契约落地）。
- **实施步骤与检查入口**：
  1. **HTTP Client (`crates/conflua-cli/src/client/{rooms.rs,members.rs}`)**：
     - `PreferencesUpdate` 为四端补充 `*_default_model: Option<String>` 与 `*_model_reasoning_efforts: Option<BTreeMap<String, String>>` 并序列化到 `defaultModel` / `modelReasoningEfforts`。
     - `session_create` 将 `model` 放宽为 `Option<&str>`（仅非空时写入请求体）。
  2. **CLI Commands (`crates/conflua-cli/src/commands/{preferences.rs,member.rs,session.rs}`)**：
     - `conflua preferences update` 新增 `--<rt>-default-model` 与 `--<rt>-model-reasoning-efforts`（支持 JSON 对象，传 `""` 或 `"{}"` 清空）。
     - `conflua member add`（`--new`）与 `conflua session create` 的 `--model` 改为可选。
  3. **MCP Catalog & Dispatch (`crates/conflua-cli/src/mcp/{catalog.json,dispatch.rs}`)**：
     - `preferences_update` 补充 4 端 `<rt>_default_model` 与 `<rt>_model_reasoning_efforts` Schema 与解析。
     - `member_add` 的 `NewMemberSession` 与 `session_create` 将 `model` 从 `required` 移除并更新描述；`session_models` 描述同步说明 `isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort`。
  4. **Plugin Skills (`plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}`)**：
     - 更新添加会话与角色拉起规则：用户指定了 Agent（`runtime`）但未指定 `model` 时，先查 `session_models(runtime=RUNTIME)`，若已有 `isDefault: true`（已配置默认模型或仅 1 个可选模型）直接采用或省略 `model`，无需向用户二次确认；仅在未指定 Agent 或存在多个可选模型且未设默认模型时向用户确认。推理强度遵循模型配置（`effectiveReasoningEffort`），默认 `"high"`。
     - 同步更新 `conflua/SKILL.md` 中的 `preferences_update`、`member_add`、`session_create` 参数说明。
  5. **必跑检查**：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test -p conflua-cli --locked`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `c44941a0`；未触碰 `web/`、`migrations/`、`RELEASE.md`、`RELEASE.en.md`。
- 实际变更与偏差：
  - **HTTP Client (`crates/conflua-cli/src/client/{mod.rs,rooms.rs,members.rs}`)**：`agent_preferences_patch` 与 `PreferencesUpdate` 新增四端 `*_default_model`（序列化 `defaultModel`）与 `*_model_reasoning_efforts`（序列化 `modelReasoningEfforts`）；`session_create` 放宽 `model: Option<&str>`（仅非空写入请求体）。
  - **CLI Commands (`crates/conflua-cli/src/commands/{preferences.rs,member.rs,session.rs}`)**：`preferences update` 新增 `--<rt>-default-model` 与 `--<rt>-model-reasoning-efforts`（支持 JSON 对象，`""` 或 `"{}"` 清空）；`member add` 新增 `--new` 标志支持省略 `--model`（同时保留无 `--session-id/--new/--model` 时创建未绑定成员的向后兼容，禁止 `--session-id` 与 `--new/--model` 混用）；`session create` 的 `--model` 改为可选。
  - **MCP (`crates/conflua-cli/src/mcp/{catalog.json,dispatch.rs}`)**：`preferences_update` 补充四端 `<rt>_default_model` 与 `<rt>_model_reasoning_efforts` Schema 及 `opt_str_map` 严格对象解析；`member_add` 的 `NewMemberSession` 与 `session_create` 将 `model` 从 `required` 移除并更新描述；`session_models` 描述补充 `isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort`。
  - **Skills (`plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}`)**：更新添加会话与角色编排规则——已指定 `runtime` 且 `session_models` 返回 `isDefault: true`（已配默认模型或仅 1 个可选模型）时直接采用或省略 `model`，无需追问；仅在未指定 `runtime` 或多可选且未配默认模型时确认；推理强度遵循 `effectiveReasoningEffort` 并默认 `"high"`；同步 `preferences_update`、`member_add`、`session_create` 参数说明。
  - **单测补齐**：`commands/preferences.rs` 增补 `parse_model_reasoning_efforts` 校验测试；`main.rs` 增补 `member add --new`、`session create`（无 `--model`）及 `preferences update` 新参数解析测试；`mcp/dispatch.rs` 增补 `opt_str_map_validates_object_values` 测试。
- 检查结果（均 exit 0）：
  - `cargo fmt --all --check`：通过
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过
  - `cargo test --workspace --locked`：全部通过（412 passed, 0 failed；含 `conflua-cli` bin 36+1、`conflua` 51）
  - `git diff --check -- migrations/ crates/ plugins/`：通过
- 风险与阻塞：无。
