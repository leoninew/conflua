# Task / 子任务 T01：backend-prefs-storage-runtimes-http

最后修改时间: 2026-12-31 22:38:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：`docs/intent/20261231-reasoning-effort-and-default-model.md`（`Accepted`）
  - 总计划：`docs/plan/20261231-reasoning-effort-and-default-model.md`（Rev 1，`Accepted`）
  - 对应频道任务：`T1`
- **交付目标与验收**：完成后端领域偏好模型、SQLite/PostgreSQL `0008` 迁移与 `sessions.reasoning_effort` 持久化、四端运行时（Codex / Antigravity / Grok / Claude）新建与恢复/自动拉起推理强度逻辑、以及 HTTP 偏好/模型/成员/会话路由对齐；对应 `A01`–`A06` 后端侧与 `A07` Rust 门禁。
- **可写范围与前置依赖**：
  - **可写目录/文件**：
    - `migrations/sqlite/sql/0008_session_reasoning_effort/`
    - `migrations/postgresql/sql/0008_session_reasoning_effort/`
    - `crates/conflua-domain/`
    - `crates/conflua-storage/`
    - `crates/conflua-runtimes/`
    - `crates/conflua-http/`
  - **严禁触碰**：`web/`、`crates/conflua-cli/`、`plugins/`、`RELEASE.md`、`RELEASE.en.md`。
  - **前置依赖**：无。
- **实施步骤与检查入口**：
  1. **Domain (`crates/conflua-domain/src/preferences.rs`, `models.rs`)**：
     - `AgentPreferences` 新增 `default_model: Option<String>`（JSON `defaultModel`）与 `model_reasoning_efforts: Option<BTreeMap<String, String>>`（JSON `modelReasoningEfforts`），补全校验、归一化、合并（含禁用默认模型自动清理 `default_model`）与纯解析函数 `resolve_effective_default_model`、`resolve_effective_reasoning_effort`、`resolve_resume_reasoning_effort`。
     - `Session` 模型新增 `reasoning_effort: Option<String>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）。
  2. **Migrations & Storage (`migrations/*/sql/0008_session_reasoning_effort/`, `crates/conflua-storage/src/{migrations.rs,repo/rooms.rs,repo/member_ops.rs}`)**：
     - 新增 `0008_session_reasoning_effort` 双库迁移并注册到 `SQLITE_MIGRATIONS` / `POSTGRESQL_MIGRATIONS`；更新/补充迁移单测（含从 `0007` 增量升级）。
     - 所有 `sessions` 读写方法补齐 `reasoning_effort`（`upsert_session` 冲突保留非空旧值、`update_session_model_atomic` 同步更新 `reasoning_effort`、`update_member_and_session_presence*_atomic` 同步观测到的 `reasoning_effort`，并新增 `find_session_model_and_effort_globally`）。
  3. **Runtimes (`crates/conflua-runtimes/src/{traits.rs,manager.rs,codex/adapter.rs,acp/adapter.rs,claude/driver.rs,claude/session.rs}`)**：
     - `SessionModelOption` 新增 `is_default: bool`、`configured_reasoning_effort: Option<String>`、`effective_reasoning_effort: Option<String>`，并在 `RuntimeManager::list_session_model_options` / `model_catalog` / `update_member_model_catalog` 正确填充。
     - `RuntimeManager::create_session` 支持 `model: Option<&str>` 与 `effort: Option<&str>` 自动按设置页默认模型与按模型默认推理强度解析。
     - `RuntimeManager::resume_session_detailed` / `deliver` / `model_catalog` 支持透传已存 `reasoning_effort` 并在四端恢复/冷启动时按优先级（`stored > prefs[model] > "high"（若支持）> 不覆盖`）最佳努力应用：
       - Codex：`thread/resume` 后仅在目标与当前不同时调用 `thread/settings/update`（降级不阻断恢复，兼容既有单测）；
       - ACP（Antigravity / Grok）：`open_worker_locked` 恢复路径在拿到 `state.thought_levels` 后应用目标强度（不兼容时 warn 并保持恢复成功）；
       - Claude：`ensure_worker` 在 resume 时传 `--effort` 或 `initialize` 后 `apply_flag_settings` 对齐并记录 `SessionState.effort`（不兼容时 warn 不失败）。
  4. **HTTP (`crates/conflua-http/src/{ports.rs,runtime_adapter.rs,routes/misc.rs,routes/members/mod.rs,routes/members/sessions.rs}`)**：
     - `/api/preferences` GET/PATCH 读写 `defaultModel` 与 `modelReasoningEfforts`。
     - `POST /api/channel/{ch}/member`（`kind="new"`）与 `POST /api/session` 将 `model` 放宽为可选并自动解析默认模型与默认推理强度；入库 `Session.reasoning_effort`。
     - `member_resume`、`member_get_models`、`member_patch_model`、`LiveRuntimeAdapter::claim_next`（`DeliveryRunner`）全路径透传并持久化 `sessions.reasoning_effort`，对 `external` 成员保持零干涉。
  5. **必跑检查**：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test -p conflua-domain -p conflua-storage -p conflua-runtimes -p conflua-http --locked`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `c44941a0`；未触碰 `web/`、`RELEASE.md`、`RELEASE.en.md`。
- 实际变更与偏差：
  - **Domain**：`crates/conflua-domain/src/preferences.rs` 为 `AgentPreferences` 新增 `default_model`（`defaultModel`）与 `model_reasoning_efforts`（`modelReasoningEfforts`），补齐校验、归一化、`merge_agent_prefs`（`""` / `{}` 清空、更新非空 `models` 且排除原默认模型时自动清理 `default_model`）、`agent_prefs_for` 及纯解析函数 `resolve_effective_default_model`、`resolve_effective_reasoning_effort`、`resolve_resume_reasoning_effort`；`crates/conflua-domain/src/models.rs` 为 `Session` 新增 `reasoning_effort: Option<String>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）。
  - **Migrations & Storage**：新增 SQLite/PostgreSQL 正向迁移 `0008_session_reasoning_effort`（revision `sqlite_session_reasoning_effort_20261231` / `postgresql_session_reasoning_effort_20261231`）并注册到 `crates/conflua-storage/src/migrations.rs`（含 `0007 -> 0008` 增量升级与幂等重跑测试）；`repo/rooms.rs` 与 `repo/member_ops.rs` 全路径读写 `sessions.reasoning_effort`（`upsert_session` 冲突用 `COALESCE` 保留非空旧值、`update_session_model_atomic` 同步更新 `model`/`reasoning_effort`、`update_member_and_session_presence*_atomic` 同步观测值），新增 `find_session_model_and_effort_globally`。
  - **Runtimes**：`traits.rs` 为 `SessionModelOption` 新增 `is_default`、`configured_reasoning_effort`、`effective_reasoning_effort`，为 `DeliveryRequest` 新增 `preferred_model` / `preferred_reasoning_effort`；`manager.rs` 装饰模型列表并在 `create_session` 自动解析默认模型与推理强度；四端（Codex `align_effort_after_resume`、ACP `Antigravity`/`Grok` 恢复模式按 `state.thought_levels` 校验、Claude `initialize` 后 `apply_flag_settings`）均按「`sessions.reasoning_effort` > 设置页该模型配置 > `"high"`（若支持）> 不强覆」最佳努力恢复，不兼容时 warn 降级不阻断恢复；未挂载 `effort_resolver` 且未传 `stored_effort` 时保持既有独立适配器单测语义。
  - **HTTP**：`routes/misc.rs` 的 `GET/PATCH /api/preferences` 读写 `defaultModel`（默认 `""`）与 `modelReasoningEfforts`（默认 `{}`）；`ports.rs` 新增带默认委托的 `member_model_catalog_with_effort` 与 `resume_session_with_effort`；`routes/members/{mod,sessions}.rs` 将 `POST /api/session` 与 `POST /api/channel/{ch}/member/add`（`kind="new"`，与 `add_member` 同入口）放宽 `model` 为可选（单可选项自动选中、多可选无默认返回 `422 validation_error`、显式空白拒绝 `422`），并在新建、`member_resume`、`member_get_models`、`member_patch_model`、`LiveRuntimeAdapter::claim_delivery` 全路径透传并持久化 `sessions.reasoning_effort`（`external` 零干涉）。
  - **偏差说明**：因 `Session` 新增必填字段，顺带在 `crates/conflua-cli/src/desktop_host.rs`（本轮 T3 范围）补齐测试字面量 `reasoning_effort: None`；`a3_sessions_and_member_controls_contract_parity` 单模型 mock 省略 `model` 断言按 D05 更新为 `201` 并补显式空白 `422`；新增 `session_create_optional_model_resolves_default_and_effort_from_preferences`、`preferences` 响应字段断言、`0007->0008` 迁移测试与 `member_ops` `reasoning_effort` COALESCE/局部更新断言。
- 检查结果（均exit 0）：
  - `cargo fmt --all --check`：通过
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过
  - `cargo test --workspace --locked`：全部通过（412 passed, 0 failed；含 `conflua-domain` 30、`conflua-storage` 48+3+13、`conflua-runtimes` 92、`conflua-http` 70）
  - `git diff --check -- migrations/ crates/ plugins/`：通过
- 风险与阻塞：无；`postgres_integration` 在无实时 PostgreSQL 环境环境下按既有模式通过（3 passed in 0.00s），未做 live PG 实库验证。
