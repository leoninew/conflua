# Task / 子任务 T01：rust-turn-steps-persistence

最后修改时间: 2027-01-02 20:18:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../../intent/20270102-unified-inline-activity-and-direct-chat.md)
  - 计划：[docs/plan/20270102-unified-inline-activity-and-direct-chat.md](../../plan/20270102-unified-inline-activity-and-direct-chat.md)（对应频道任务 `T29`）
- **交付目标与验收**：向后兼容扩展 `DirectMessageMeta`（持久化有界 `steps` 与 `durationMs`），在直聊落库与常规频道 Agent `message_publish` 时自动写入本轮步骤摘要，满足 `A01` 与 `A04`（Rust 部分）。
- **可写范围与红线**：
  - 可写范围：仅限 `D:\SourceCodes\mywork\conflua\crates/**` 及本任务文档 `Delivery and evidence` 小节。
  - **红线**：**严禁触碰 `web/**`（`前端开发` 正并行开发）、严禁停止或覆盖 `dist\conflua\*` 在线进程（禁止执行 `make desktop-build` 或 `make install`）、禁止新增破坏性负向拒绝测试（遵循 `CONTRIBUTING.md` 正向业务场景测试规范）、切勿执行 `git commit`**。
- **实施步骤**：
  1. **提升步骤摘要类型至 `conflua-domain`（`crates/conflua-domain/src/models.rs` & `crates/conflua-runtimes/src/terminal/{types.rs,direct_bridge.rs}`）**：
     - 将 `ConfluaMcpCategory`、`ConfluaMcpFieldValue`、`ConfluaMcpSummary`、`TerminalPlanStatus`、`TerminalPlanEntry`、`DirectStepKind`、`DirectStepStatus`、`DirectStepSummary` 放入 `conflua-domain::models`（保持 `#[serde(rename_all = ...)]`、`skip_serializing_if` 与字段名 100% 不变），并在 `conflua_runtimes::terminal::types` / `direct_bridge` 中 `pub use` 重导出，确保全工作区既有调用与 wire JSON 完全兼容；
     - 在 `DirectMessageMeta` 新增：
       - `#[serde(default, skip_serializing_if = "Option::is_none")] pub duration_ms: Option<i64>`
       - `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub steps: Vec<DirectStepSummary>`
     - 实现有界压缩函数（如 `pub fn compact_persisted_steps(steps: &[DirectStepSummary]) -> Vec<DirectStepSummary>`）：最多保留 40 步（超出时取最近 40 步），单步 `detail` 按 UTF-8 字符边界截断至最多 `2048` 字节（空字符串归一为 `None`）。
  2. **直聊结束落库携带 `steps` 与 `duration_ms`（`crates/conflua-http/src/direct_stream.rs`）**：
     - 在 `finalize_and_persist_turn` 构造落库 `Message` 的 `DirectMessageMeta` 时，填入 `duration_ms: completion.duration_ms` 与 `steps: compact_persisted_steps(&completion.steps)`。
  3. **常规频道 Agent `message_publish` 自动快照当前/最近轮次步骤（`crates/conflua-runtimes/src/terminal/hub.rs` & `crates/conflua-http/src/routes/messages/publish.rs`）**：
     - 在 `TerminalHub` 新增 `pub fn snapshot_latest_turn_steps(&self, session_id: &str) -> Option<(String, Vec<DirectStepSummary>, Option<i64>)>`：
       - 短锁扫描 `SessionBuffer.entries`（兼容 `session_id` 大小写或规范化查找），定位最近一个非空 `turn_id` 并克隆该 `turn_id` 对应的 `Arc<TerminalActivityEvent>` 列表后立即释放锁；
       - 使用 `DirectTurnAggregator`（或等价纯函数）还原有序 `steps` 与 `duration_ms`（若该轮仍在 `running` 尚未收到 `TurnFinished`——因为 Agent 往往在轮次内调用 `message_publish`！——若已知 `TurnStarted.ts`，用 `Utc::now() - started_at` 计算正数毫秒耗时，并将已完成步骤正常保留、把 `conflua_summary.tool == "message_publish"` 的当前自指发布步过滤掉）；
       - 若过滤后 `steps` 非空，返回 `Some((turn_id, compact_persisted_steps(&steps), duration_ms))`，否则返回 `None`；
     - 在 `crates/conflua-http/src/routes/messages/publish.rs`（`publish_internal`）构造 `Message` 时：若 `sender.kind == MemberKind::Agent`，读取 `sender.session_id.as_deref()` 并通过 `state.runtime_adapter.terminal_hub()` 调用 `snapshot_latest_turn_steps`；若命中非空步骤则写入 `message.direct_meta = Some(DirectMessageMeta { runtime: normalize_blank_text(Some(sender.activity_source.clone())), turn_id: Some(turn_id), duration_ms, steps, ..Default::default() })`。
  4. **正向业务单测与门禁核验**：
     - 在 `conflua-storage` / `conflua-runtimes` / `conflua-http`（如 `crates/conflua-http/tests/direct_chat_pipeline.rs` 与 `hub.rs` / `publish` 单测）补充正向业务测试：① 直聊完成后通过消息查询接口读回 `directMeta.steps` 与 `directMeta.durationMs`；② `TerminalHub::snapshot_latest_turn_steps` 在轮次进行中调用 `message_publish` 时准确提取前置步骤、剔除 `message_publish` 自指步并持久化到常规频道 Agent 消息 `directMeta`；
     - 运行 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 全绿。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:\SourceCodes\mywork\conflua`，分支 `develop`，基线提交 `38f80c27`；仅修改 `crates/**` 与本任务文档；未触碰 `web/**` 或 `dist\conflua\*` 在线进程；未执行 `git commit`。
- **实际变更**：
  1. **领域层类型提升与有界压缩（`crates/conflua-domain/src/models.rs`）**：
     - 将 `TerminalPlanStatus`、`ConfluaMcpCategory`、`ConfluaMcpFieldValue`、`ConfluaMcpSummary`、`TerminalPlanEntry`、`DirectStepKind`、`DirectStepStatus`、`DirectStepSummary` 提升至 `conflua-domain::models`，保持原有 `serde` 序列化字段与枚举规则 100% 不变；
     - 在 `crates/conflua-runtimes/src/terminal/types.rs` 与 `direct_bridge.rs` 中改为 `pub use conflua_domain::models::{...}` 重导出（保持 `From<TerminalStepKind> for DirectStepKind` 转换与全工作区既有路径不变）；
     - 在 `DirectMessageMeta` 向后兼容新增 `duration_ms: Option<i64>` 与 `steps: Vec<DirectStepSummary>`（均标记 `#[serde(default, skip_serializing_if = ...)]`）；同步补齐 `models.rs`、`routes/direct.rs`、`repo/direct.rs` 中既有 `DirectMessageMeta` 字面量（`..Default::default()`）；
     - 新增 `MAX_PERSISTED_DIRECT_STEPS = 40`、`MAX_PERSISTED_STEP_DETAIL_BYTES = 2048`、`truncate_utf8_bytes` 与 `compact_persisted_steps`（保留最近 40 步，空/空白 `detail` 归一为 `None`，超长 `detail` 按 UTF-8 字符边界安全截断）。
  2. **直聊落库携带步骤与耗时（`crates/conflua-http/src/direct_stream.rs`）**：
     - 在 `finalize_and_persist_turn` 构造 `DirectMessageMeta` 时写入 `duration_ms: completion.duration_ms` 与 `steps: compact_persisted_steps(&completion.steps)`。
  3. **常规频道 Agent `message_publish` 自动快照本轮步骤（`crates/conflua-runtimes/src/terminal/hub.rs` & `crates/conflua-http/src/routes/messages/publish.rs`）**：
     - 在 `TerminalHub` 新增只读方法 `snapshot_latest_turn_steps(&self, session_id: &str) -> Option<(String, Vec<DirectStepSummary>, Option<i64>)>`（支持 `session_id` 大小写/空白规范化匹配；短锁克隆最近非空 `turn_id` 的事件切片后立即释放锁，使用 `DirectTurnAggregator` 聚合有序步骤；过滤 `conflua_summary.tool == "message_publish"` 自指发布步；进行中轮次基于 `TurnStarted.ts` 计算正数 `duration_ms`；经 `compact_persisted_steps` 压缩后非空返回）；
     - 在 `publish_internal` 中当 `sender.kind == MemberKind::Agent` 时通过 `sender.session_id` 与 `state.runtime_adapter.terminal_hub()` 提取快照并写入 `message.direct_meta`。
  4. **正向业务测试**：
     - `crates/conflua-domain/src/models.rs`：新增 `compact_persisted_steps_bounds_count_and_utf8_detail`（验证 45 步截断为最近 40 步、中文 UTF-8 `detail` 按 2048 字节边界安全截断及 `DirectMessageMeta` JSON 往返）；
     - `crates/conflua-runtimes/src/terminal/hub.rs`：新增 `snapshot_latest_turn_steps_extracts_active_turn_and_filters_message_publish`（验证大小写匹配、进行中正数耗时与剔除自指 `message_publish`）；
     - `crates/conflua-http/tests/direct_chat_pipeline.rs`：在 `direct_chat_lazy_create_stream_replay_persist_switch_interrupt_and_antidup` 中补齐落库读回 `directMeta.durationMs` / `directMeta.steps` 断言，并新增 `project_channel_agent_publish_snapshots_latest_turn_steps_without_self_publish` 端到端 HTTP/SQLite 正向校验。
- **检查结果**（`D:\SourceCodes\mywork\conflua`）：
  - `cargo fmt --all --check`：通过（exit `0`）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（`0` error，`0` warning）
  - `cargo test --workspace --locked`：通过（**583 passed, 0 failed, 0 ignored**，新增 3 条正向测试全部通过）
  - `git diff --check -- crates/`：通过（exit `0`）
- **偏差与风险**：无偏差。无数据库迁移；历史无 `steps` / `durationMs` 的 `meta_json` 按 `serde(default)` 自动回退为空，完全向后兼容。
