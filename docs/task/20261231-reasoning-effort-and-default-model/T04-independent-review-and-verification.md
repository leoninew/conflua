# Task / 子任务 T04：independent-review-and-verification

最后修改时间: 2026-12-31 22:38:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：`docs/intent/20261231-reasoning-effort-and-default-model.md`（`Accepted`）
  - 总计划：`docs/plan/20261231-reasoning-effort-and-default-model.md`（Rev 1，`Accepted`）
  - 对应频道任务：`T4`
- **交付目标与验收**：以独立审查视角（`antigravity + gemini-4-neon`，`high`）逐项审查 T01–T03 真实 `git diff` 与关键源码，核对前后端契约一致性、边界条件与回归风险，实跑全量 Rust + Web 检查和测试门禁，对照 `A01`–`A07` 给出客观验收结论并整理证据供写入 `docs/verification/20261231-reasoning-effort-and-default-model.md`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：`T01`、`T02`、`T03` 全部完成并经主责合流。
  - **默认只读审查与实跑验证**：发现缺陷按严重级别（阻塞/高/中/低）附具体文件、行号、复现路径与修复建议发回频道 `@产品`；除非主责明确授权，不擅自改写业务代码，且严禁触碰 `RELEASE.md` / `RELEASE.en.md`。
- **重点审查清单**：
  1. `A01`：按模型存储推理强度、默认 `"high"`（不支持时回退）、不支持推理强度的模型与 Grok 边界无报错/伪造值。
  2. `A02`：每 Agent 默认模型设置、单可选项隐式默认且设置页**完全无默认标记/按钮**、取消勾选当前默认模型自动清理。
  3. `A03`：新建成员（Web 弹窗 / HTTP / CLI / MCP）优先采用设置页默认模型与推理强度，覆盖旧 `localStorage` 残留强度；多可选且无默认时省略 `model` 返回明确 `422`。
  4. `A04`：`0008` 双库迁移正向升级与幂等性、`sessions.reasoning_effort` 入库、消息框切换不反向改设置页。
  5. `A05`：手动 `member_resume`、`DeliveryRunner` 离线自动拉起、`member_get_models` 冷启动四端（Codex / Antigravity / Grok / Claude）优先级（成员上次 > 设置页 > `high` > 降级）与 `external` 零干涉。
  6. `A06`：`session_models` 兼容字段与 `plugins/conflua/skills/` 文档规则准确一致。
  7. `A07`：全量门禁实跑通过与 `git diff --check` 无空白/无关改动。
- **必跑检查**：
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --locked`
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `c44941a0`；未修改任何业务代码，未触碰既有未提交文件 `RELEASE.md` / `RELEASE.en.md`，仅回填本任务文档证据。
- 独立 diff 审查与 `A01`–`A07` 结论：
  - **A01（通过，附 1 项中级边界问题）**：`preferences.json`、`/api/preferences`、Web 设置页、CLI 与 MCP 均按模型读写 `modelReasoningEfforts`；支持强度且未覆盖时默认 `"high"`（不支持 `"high"` 时回退模型默认或首选项）；无静态枚举模型（含 Grok 与非推理模型）不伪造选项也不报错。注：Grok 等无静态强度枚举模型在新建会话路径下未在 `open_worker_locked` 按 `state.thought_levels` 应用默认 `"high"`，且配置不兼容强度时会直接失败而非降级（见下方风险/问题 #1）。
  - **A02（通过）**：四端 `defaultModel` 读写贯通；设置页仅在可选模型数量 `> 1` 时渲染「默认 / 设为默认」控制，`<= 1` 时完全不渲染；禁用当前默认模型或缩减白名单使原默认失效时前后端均自动清理 `defaultModel`；卡片容器与主按钮/辅助按钮分离，无嵌套 `<button>`。
  - **A03（通过，附 1 项低级边界问题）**：Web 弹窗优先带入设置页默认模型与按模型默认推理强度（覆盖旧 `localStorage` 残留强度），切换模型刷新对应强度且允许当次改选；HTTP / CLI / MCP 省略 `model` 时单可选或已设默认自动选中、多可选无默认返明确 `422`；显式指定白名单外模型时以 `include_all=true` 解析默认推理强度。注：CLI/MCP 显式传空白 `model` 被过滤视为省略，与 HTTP 返 `422` 略有差异（见问题 #3）。
  - **A04（通过，附 1 项低级边界问题）**：`0008_session_reasoning_effort` SQLite / PostgreSQL 双库正向迁移与幂等性验证通过（PG 语法审阅无误，无 live PG 实库）；新建、消息框切换、恢复与观测全路径入库 `sessions.reasoning_effort`（`upsert_session` 用 `COALESCE` 保留旧值）；消息框切换不反向修改 `preferences.json`。注：从推理模型切至无强度模型时 `sessions.reasoning_effort` 会保留旧值（见问题 #2）。
  - **A05（通过，附 1 项测试覆盖观察）**：手动 `member_resume`、`DeliveryRunner` 离线自动拉起（`claim_delivery` → `deliver`）、`member_get_models` 冷启动（ACP / Claude）在 Codex / Antigravity / Grok / Claude 四端按「`sessions.reasoning_effort` > 设置页配置 > `"high"`（若支持）> 不强覆」恢复且不兼容时均 `warn!` 平滑降级不阻断；`external` 外部非托管会话全链路零干涉。注：`conflua-runtimes` 尚未补四端恢复强度的直接适配器单测，且 `DeliveryRequest.preferred_model` 暂未被消费（见观察 #4）。
  - **A06（通过）**：`GET /api/session/models` 新增 `isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort` 并向后兼容；`plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}` 规则与后端/MCP 行为一致。
  - **A07（通过）**：全量 Rust、Web 门禁与 `git diff --check` 全部实跑通过；未误改 `RELEASE.md` / `RELEASE.en.md`。
- 检查结果（2026-12-31 独立实跑，均 exit 0）：
  - `cargo fmt --all --check`：通过（exit 0）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（exit 0）
  - `cargo test --workspace --locked`：通过（exit 0，总计 412 passed, 0 failed；含 `conflua-cli` 36+1、`conflua` 51、`conflua-desktop-host` 19+12、`conflua-domain` 30、`conflua-http` 70、`conflua-remote` 15+7、`conflua-runtimes` 92、`conflua-storage` 48+3+13、`conflua-workspace` 15）
  - `cd web && corepack.cmd pnpm run typecheck`：通过（exit 0）
  - `cd web && corepack.cmd pnpm run lint`：通过（exit 0）
  - `cd web && corepack.cmd pnpm run format`：通过（exit 0，`All matched files use Prettier code style!`）
  - `cd web && corepack.cmd pnpm run test`：通过（exit 0，210 个测试文件 / 1428 条测试全部通过；本轮涉及测试文件零 stderr 警告，仅既有无关 workspace/TaskPanel 测试存在历史 `onBeforeUnmount` 警告）
  - `cd web && corepack.cmd pnpm run build`：通过（exit 0，`built in 27.18s`）
  - `git diff --check`：通过（exit 0）
- 风险与阻塞：无阻塞/高危缺陷；发现 1 项中级问题、2 项低级边界问题与 1 项测试覆盖/冗余字段观察，已附精确文件与行号发回频道 `@产品` 评估处理：
  1. **[中]** `crates/conflua-runtimes/src/acp/adapter.rs:818-869`、`crates/conflua-http/src/routes/members/sessions.rs:420-431`、`crates/conflua-runtimes/src/manager.rs:397-409`：Grok 等无静态强度枚举模型在新建会话 (`resume_effort_mode = false`) 未在拿到 `state.thought_levels` 后套用默认 `"high"`，且配置不兼容 `modelReasoningEfforts` 时会阻断创建而非平滑降级。
  2. **[低]** `crates/conflua-http/src/routes/members/sessions.rs:437-464`、`crates/conflua-storage/src/repo/member_ops.rs:1902-1934`：消息框从推理模型切至无推理强度模型时 `sessions.reasoning_effort` 残留旧模型强度未清空。
  3. **[低]** `crates/conflua-cli/src/commands/member.rs:254-259`、`crates/conflua-cli/src/client/members.rs:224-226`、`crates/conflua-cli/src/mcp/dispatch.rs:471`：CLI/MCP 显式传空白 `model` 被静默过滤视为省略，与 HTTP 路由返 `422` 略有差异。
  4. **[低/观察]** `crates/conflua-runtimes/src/traits.rs:315` 与 `crates/conflua-http/src/runtime_adapter.rs:1626,1658` 中 `DeliveryRequest.preferred_model` 填充后暂未被消费；`conflua-runtimes` 缺少四端恢复强度对齐与降级的直接适配器单测；PostgreSQL 迁移未连 live PG 实库验证。
