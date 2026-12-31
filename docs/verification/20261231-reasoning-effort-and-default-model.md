# Verification / 验证：reasoning-effort-and-default-model

最后修改时间: 2026-12-31 23:10:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：完整落地 `docs/intent/20261231-reasoning-effort-and-default-model.md`（`Accepted`）与 `docs/plan/20261231-reasoning-effort-and-default-model.md`（Rev 1，`Accepted`），覆盖 Rust 领域/双库迁移/存储/四端运行时/HTTP、Web 设置页与新建成员前端、CLI/MCP 与 `plugins/conflua/skills` 文档。
- **子任务交付与集成核对**：
  - **T01（`后端开发`，`antigravity / gemini-helium / high`）**：完成 `preferences` 扩展（`defaultModel`、`modelReasoningEfforts`）、`0008_session_reasoning_effort` SQLite/PostgreSQL 正向迁移、`sessions.reasoning_effort` 全路径持久化、四端新建与恢复/自动拉起推理强度逻辑及 HTTP 接口对齐；主责审阅真实 diff 并补齐显式指定白名单外模型以 `include_all=true` 解析默认强度及 Claude `resume` 守卫后标为 `done`。
  - **T02（`前端开发`，`antigravity / gemini-helium / high`）**：完成 `web/` 偏好 API/Store、设置页每 Agent 默认模型（仅多可选项显示、单可选项隐式默认无标记）与按模型推理强度配置（默认 `"high"`）、新建成员弹窗优先联动设置页（覆盖旧 `localStorage` 残留强度）、中英文双语与 5 组前端单测；主责审阅全部 14 个文件真实 diff 后标为 `done`。
  - **T03（`后端开发`，`antigravity / gemini-helium / high`）**：完成 `crates/conflua-cli` 偏好新参数、`member add --new` / `session create` 可选 `--model`、MCP Schema/Dispatch 与 `plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}` 规则更新；主责审阅真实 diff 后标为 `done`。
  - **T04（`验收审查`，`antigravity / gemini-4-neon / high`）**：独立只读审查全部真实 diff 并实跑 Rust/Web 全量门禁，判定无阻塞/高危缺陷、`A01`–`A07` 核心实现达标，并识别 1 项中级问题与 3 项低级边界/测试观察。
- **审查反馈收口修复（主责直接完成并复验）**：
  1. **[中] Grok/ACP 新建动态强度对齐与防阻断**：`sessions.rs` 与 `manager.rs` 不再对静态 `supportedReasoningEfforts` 为空的模型强行透传未校验配置；`acp/adapter.rs::open_worker_locked` 在新建且调用方未显式传强度时，待切换模型拿到 `state.thought_levels` 后按 `effort_resolver` → `"high"` 最佳努力应用，拒绝时 `warn!` 放行不关闭 worker。
  2. **[低] 切至无推理强度模型清理脏值**：`Storage::update_session_model_atomic` 改为 `Option<Option<&str>>`，`sync_session_model_in_storage` 在 `currentModelReasoningEfforts` 为空且 `currentReasoningEffort` 为空时显式置 `NULL`（含 `member_ops` 单测覆盖）。
  3. **[低] CLI/MCP 空白 `model` 与 HTTP `422` 一致**：`commands/member.rs` 与 `client/members.rs` 原样透传显式空白 `model` 交服务端返回 `422`，不再静默降级为省略。
  4. **[低/观察] 清理冗余字段并补齐三端恢复/动态强度单测**：移除未消费的 `DeliveryRequest.preferred_model`；新增 `acp::adapter::tests::acp_create_and_resume_apply_dynamic_effort_and_degrade_on_unsupported`、`codex::adapter::tests::resume_thread_structured_with_effort_aligns_and_degrades_on_rejection`、`claude::session::resume_effort_tests::resume_applies_reasoning_effort_via_apply_flag_settings`（跨平台可直接实跑）并全部通过。
- **工作区卫生**：严格保留既有未提交文件 `RELEASE.md` / `RELEASE.en.md` 原状，无无关文件改动。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `conflua-domain`、`conflua-http`、`conflua-cli`、`web`（`preferencesApi`、`preferences.ts`、`agentModels.ts`、`AgentSettingsCard.vue`）全链路按模型读写 `modelReasoningEfforts`，未显式覆盖默认 `"high"`（不支持时回退模型默认或首选项）；无静态枚举模型（含 Grok/非推理模型）不渲染伪造档位，新建时由 ACP 运行期按 `state.thought_levels` 最佳努力应用并降级放行。 |
| A02 | 通过 | 四端 `defaultModel` 读写贯通；设置页 `showDefaultModelControls = selectableModels.length > 1`，单可选项隐式默认且不渲染任何「默认 / 设为默认」标记；禁用当前默认模型或白名单剔除时前后端同步清理 `defaultModel`；无嵌套 `<button>`（`AgentSettingsCard.test.ts`、`agentModels.test.ts`、`preferences.rs` 单测通过）。 |
| A03 | 通过 | Web `RoomSetupDialog` / `useRoomSetupMemberState` 优先采用设置页默认模型与按模型推理强度（覆盖旧 `localStorage` 残留强度），切模型联动刷新且支持当次改选；HTTP/CLI/MCP 省略 `model` 时自动解析默认模型（多可选无默认返回 `422`），显式空白 `model` 统一返 `422`；显式指定白名单外模型按 `include_all=true` 解析默认推理强度。 |
| A04 | 通过 | SQLite & PostgreSQL 新增 `0008_session_reasoning_effort` 正向迁移（SQLite `0007 -> 0008` 增量升级与幂等重跑单测通过；PG SQL 语法审阅无误）；新建、消息框切换（含切至无强度模型显式清 `NULL`）、恢复与观测全路径持久化 `sessions.reasoning_effort`（`upsert_session` 使用 `COALESCE` 保旧值）；`RoomModelPicker` 切换不反向改写 `preferences.json`。 |
| A05 | 通过 | 手动 `member_resume`、`DeliveryRunner` 离线自动拉起（`claim_delivery` → `deliver`）、`member_get_models` 冷启动统一按「`sessions.reasoning_effort` > 设置页该模型配置 > `"high"`（若支持）> 不强覆」恢复并经 Codex/ACP(Grok)/Claude 三端新增模拟进程单测实证；不兼容时 `warn!` 降级不阻断；`external` 外部非托管会话零干涉。 |
| A06 | 通过 | `GET /api/session/models` 新增 `isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort` 并保持既有字段兼容；`plugins/conflua/skills/{conflua/SKILL.md,lead/SKILL.md,lead/references/role-staffing.md}` 已同步更新默认模型与推理强度拉起规则。 |
| A07 | 通过 | 收口修复后 Rust 与 Web 全量门禁及 `git diff --check` 全部 exit 0；`RELEASE.md` / `RELEASE.en.md` 未触碰。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cargo fmt --all --check` | 通过（exit 0，收口修复后复跑） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过（exit 0，收口修复后复跑） |
| `cargo test --workspace --locked` | 通过（exit 0，收口修复后复跑，**415 passed, 0 failed**：`conflua-cli` 36+1、`conflua` 51、`conflua-desktop-host` 19+12、`conflua-domain` 30、`conflua-http` 70、`conflua-remote` 15+7、`conflua-runtimes` 95、`conflua-storage` 48+3+13、`conflua-workspace` 15） |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（exit 0，T04 独立实跑） |
| `cd web && corepack.cmd pnpm run lint` | 通过（exit 0，T04 独立实跑） |
| `cd web && corepack.cmd pnpm run format` | 通过（exit 0，`All matched files use Prettier code style!`，T04 独立实跑） |
| `cd web && corepack.cmd pnpm run test` | 通过（exit 0，**210 test files / 1428 tests passed**，本轮相关测试零警告；既有无关 workspace/TaskPanel 测试存在历史 `onBeforeUnmount` 警告） |
| `cd web && corepack.cmd pnpm run build` | 通过（exit 0，`built in 27.18s`，T04 独立实跑） |
| `git diff --check` | 通过（exit 0，收口修复后复跑） |

## Risks and conclusion / 风险与结论

- **验收结论**：**通过**（`A01`–`A07` 全部满足，无阻塞或高危剩余缺陷）。
- **未覆盖环境与剩余观察**：
  1. 本机未挂载实时 PostgreSQL 实例，`0008_session_reasoning_effort` PostgreSQL 迁移已完成静态 SQL 与双库仓储代码审查（`postgres_integration` 3 passed in 0.00s），未连 live PG 实库执行。
  2. 前端已通过完整组件/状态单测与生产构建（`pnpm build`），尚未在本机启动运行中服务做手工浏览器点击端到端走查。
  3. 历史既有单测 `agent_setup::service::tests::get_all_setup_probes_all_four_runtimes_concurrently` 在高并发负载下偶发耗时抖动（与本轮改动无关，随后全量 `cargo test --workspace --locked` 稳定通过）。
- **待用户决策事项**：
  1. 本次任务临时创建的 3 个频道成员（`后端开发`、`前端开发`、`验收审查`）是否保留继续使用或清理关闭会话；
  2. 是否授权按 `/conflua:commit` 提交本轮变更（排除既有未提交的 `RELEASE.md` / `RELEASE.en.md`）。
