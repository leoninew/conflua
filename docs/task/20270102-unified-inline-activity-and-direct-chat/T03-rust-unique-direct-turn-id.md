# Task / 子任务：T03-rust-unique-direct-turn-id

最后修改时间: 2027-01-02 21:22:30

## Parent plan / 上级计划

- 总意图：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../../intent/20270102-unified-inline-activity-and-direct-chat.md)（`A05`）
- 总计划：[docs/plan/20270102-unified-inline-activity-and-direct-chat.md](../../plan/20270102-unified-inline-activity-and-direct-chat.md)（§3）
- 频道任务：`0SQG0QYHR05AB` `T9`（负责人：`后端开发`）

## Scope and writable files / 范围与可写文件

- **仓库与基线**：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `4674b7a6`）
- **可写文件范围**：仅限 `crates/**` 及本文档 `Delivery and evidence` 小节。
- **红线**：
  - `前端开发` 正并行修改 `web/**`；**严禁触碰 `web/**` 及任何文档外的文件**；
  - **严禁停止或覆盖 `D:\SourceCodes\mywork\conflua\dist\conflua\*` 在线进程**（切勿执行 `make desktop-build` / `make install`）；
  - 严格遵守 `CONTRIBUTING.md`（新增测试仅写正向业务场景，无无效输入拒绝测试）；
  - **切勿执行 `git commit`**。

## Requirements and constraints / 实施要求与约束

1. **分离内部运行时 Turn 绑定与对外全局唯一 `direct_turn_id`（`crates/conflua-runtimes/src/terminal/direct_bridge.rs`）**：
   - 在 `DirectTurnStart` 新增字段 `pub direct_turn_id: Option<String>`（并在同仓全部 `DirectTurnStart { ... }` 构造点补齐该字段，`hub.rs` 与不指定外部 ID 的单测传 `None`）；
   - `DirectTurnAggregator` 新增 `public_turn_id: Option<String>`（构造时对 `start.direct_turn_id` 做非空裁剪归一）；
   - `matches_or_binds_turn` 保持使用 `bound_turn_id` 绑定与过滤来自 `TerminalHub` 的运行时 `ev_turn_id`（如 `acp-turn-1`、`claude-turn-1` 或 Codex turn ID），确保不串轮、不漏事件；
   - `effective_turn_id(&self)` 优先返回 `self.public_turn_id`（非空时直接返回该全局唯一 ID），仅当 `public_turn_id` 为 `None` 时回退 `self.bound_turn_id`；从而使 `snapshot()`、全部 `DirectStreamEvent::{Started, Delta, Step, Finished}` 及 `DirectTurnCompletion.turn_id` 从启动那一刻起就稳定携带同一全局唯一 `direct_turn_id`；
   - 检查 `PlanUpdated` 的 `plan_item_id`：确保在 `public_turn_id` 存在时依然稳定唯一定位同一条计划步骤。
2. **在 `DirectStreamCoordinator::start_turn` 分配 TSID 并修复 `publication_id`（`crates/conflua-http/src/direct_stream.rs`）**：
   - 在 `start_turn` 内通过 `new_tsid()` 生成全局唯一 `direct_turn_id` 传入 `DirectTurnStart { direct_turn_id: Some(direct_turn_id), ... }`；
   - 在 `finalize_and_persist_turn` 中：
     - `effective_turn_id` 取 `completion.turn_id`（非空即该轮 TSID，空时兜底 `new_tsid()`）；
     - 将 `pub_id` 从 `format!("direct-turn-{epoch}-{effective_turn_id}")` 改为 **`format!("direct-turn-{effective_turn_id}")`**（基于全局唯一 TSID，彻底避免服务重启 `epoch` 归 `0` + 运行时计数归 `1` 撞库吞消息）；
   - 顺带核对 `direct_stream.rs` 中 `finishing` 清理条件及其他位置是否假设 `turn_id` 来自运行时，确保 `turn_id` 全链路一致。
3. **补齐正向回归测试（遵守 `CONTRIBUTING.md`）**：
   - 在 `conflua-runtimes`（`direct_bridge.rs` 单测）补充正向测试：设置 `direct_turn_id: Some("01DIRECT_UNIQUE")` 时，接收 `acp-turn-1` 事件流（含 `ReasoningDelta`/`StepStarted`/`AssistantDelta`/`TurnFinished`）并过滤无关 `acp-turn-2` 事件，对外输出的 `snapshot` / `Started` / `Step` / `Delta` / `Finished` 的 `turn_id` 全程为 `"01DIRECT_UNIQUE"`；
   - 在 `crates/conflua-http/tests/direct_chat_pipeline.rs` 补充跨重启正向回归测试：同一 `Storage` 与直聊频道上，先后用两个独立的 `DirectStreamCoordinator`（模拟 `conflua.exe` 重启后 `epoch` 归 `0`）分别启动直聊轮次且模拟运行时两次均发出 `turn_id = "acp-turn-1"`（含思考/工具步与正文），断言两轮分别发出不同且非空的 `turnId`、各自成功推送 `direct_stream_step` / `direct_stream_delta` / `direct_stream_finished`，且最终数据库保留两条独立助手消息（不同 `id` / `publicationId` / `directMeta.turnId` 且均包含完整 `steps`）。
   - 检查既有 `direct_chat_pipeline.rs` 测试是否硬编码了旧 `turnId` 或 `publicationId` 格式，按新契约合理同步。

## Checks / 必跑检查

在 `D:\SourceCodes\mywork\conflua` 执行：
- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --locked`
- `git diff --check -- crates/`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:\SourceCodes\mywork\conflua`，分支 `develop`，基线提交 `4674b7a6`；仅修改 `crates/**` 中 5 个文件与本任务文档；未触碰 `web/**`（含 `AppMenu.vue` / `overlays.css`）及 `dist\conflua\*` 在线进程；未执行 `git commit`。
- **修改文件清单与改动摘要**：
  1. `crates/conflua-runtimes/src/terminal/direct_bridge.rs`：
     - `DirectTurnStart` 新增 `pub direct_turn_id: Option<String>`；`DirectTurnAggregator` 新增 `public_turn_id: Option<String>`（trim + 非空归一）；
     - 保留 `bound_turn_id` 专用于匹配与过滤 `TerminalHub` 运行时事件（`acp-turn-1`、`claude-turn-1` 等），`effective_turn_id(&self)` 优先返回 `public_turn_id`，仅在为 `None` 时回退 `bound_turn_id`；
     - `PlanUpdated` 的 `plan_item_id` 改为 `format!("{}-plan", self.effective_turn_id())`，确保同一轮计划条目确定性定位且跨重启不撞车；
     - 新增正向单测 `aggregator_uses_unique_direct_turn_id_while_filtering_runtime_turn_ids`。
  2. `crates/conflua-runtimes/src/terminal/hub.rs` 与 `crates/conflua-runtimes/src/codex/terminal.rs`：在既有 `DirectTurnStart` 构造点补齐 `direct_turn_id: None`。
  3. `crates/conflua-http/src/direct_stream.rs`：
     - `DirectStreamCoordinator::start_turn` 为每轮分配 `let direct_turn_id = new_tsid();` 传入 `DirectTurnStart { direct_turn_id: Some(direct_turn_id), ... }`，使 `activeTurn.turnId`、全部 `direct_stream_*` 事件、落库 `directMeta.turnId` 全链路使用同一全局唯一 TSID；
     - `finalize_and_persist_turn` 将 `pub_id` 改为 `format!("direct-turn-{effective_turn_id}")`（彻底移除易归零的内存 `epoch` 依赖），并核对 `finishing` 清理条件保持一致。
  4. `crates/conflua-http/tests/direct_chat_pipeline.rs`：
     - 同步既有 `direct_chat_lazy_create_stream_replay_persist_switch_interrupt_and_antidup` 断言，校验 `activeTurn.turnId` 即时非空且与运行时 `"turn-1"` 解耦，并与落库 `directMeta.turnId` 及 `publicationId = "direct-turn-{turnId}"` 完全一致；
     - 新增跨重启正向回归测试 `direct_chat_survives_restart_when_runtime_reuses_acp_turn_1`（共享同一 `Storage` 与直聊频道，用两个独立 `DirectStreamCoordinator` 模拟重启后 `epoch = 0` 且运行时两次均发 `acp-turn-1`，验证两轮产生不同 TSID `turnId`、完整推送 `step`/`delta`/`finished` 并分别落库为两条独立消息且均保留完整 `steps`）。
- **检查结果**（`D:\SourceCodes\mywork\conflua`）：
  - `cargo fmt --all --check`：通过（exit `0`）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（`0` error，`0` warning）
  - `cargo test --workspace --locked`：通过（**585 passed, 0 failed, 0 ignored**，含两条新增回归测试与更新后的既有管道测试）
  - `git diff --check -- crates/`：通过（exit `0`）
- **风险与未验证项**：无额外风险；因不触碰在线 `dist\conflua\*` 进程，实机打包重启留待主责与 `测试验收`（`T11`）合流收口时统一验证。
