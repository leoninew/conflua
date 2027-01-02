# Verification / 验证：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 21:33:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对齐更新后的意图文档 `docs/intent/20270102-unified-inline-activity-and-direct-chat.md`（r2，`A01`–`A05`）与计划文档 `docs/plan/20270102-unified-inline-activity-and-direct-chat.md`（r2）；目标仓库 `D:\SourceCodes\mywork\conflua`（分支 `develop`），r1 已合入提交 `4674b7a6`，本轮 r2 增量改动在 `4674b7a6` 之上独立验收（未执行 `git commit`）。
- **r1 既定验收（基线 `38f80c27` → `4674b7a6`）**：已完成 `T01`（`DirectMessageMeta` 有界 `steps` 40 步 / 2048 UTF-8 字节与 `duration_ms` 落盘、`TerminalHub::snapshot_latest_turn_steps` 剔除 `message_publish` 自指步）与 `T02`（共享 `MessageStepsPill`、直聊单栏合一去双右抽屉与左蓝竖线、`MessageTimeline` `v-memo` 同步）。
- **r2 子任务交付与真实 `git diff` 审查（基线 `4674b7a6`）**：
  - **`T6`（移除忙碌脉搏条）**：全量扫描 `web/` 确认零 `ChannelBusyActivityBar` / `busyChannelAgents` / `busyActivityLabel` / `busyAgentOpenActivity` 残留（`LEFTOVER_COUNT=0`），`ChannelBusyActivityBar.vue` 与 `ChannelBusyActivityBar.test.ts` 已彻底删除，`RoomPage.vue`、`zh-CN.ts`、`en.ts` 已清理干净。
  - **`T03`（`T9`，`crates/**` 后端抗重启防撞车）**：`crates/conflua-runtimes/src/terminal/direct_bridge.rs` 在 `DirectTurnStart` 新增 `direct_turn_id: Option<String>`，`DirectTurnAggregator` 将 `public_turn_id` 与内部事件过滤 `bound_turn_id` 解耦，`effective_turn_id()` 优先返回 `public_turn_id`（`PlanUpdated` 的 `plan_item_id` 改为 `format!("{}-plan", self.effective_turn_id())` 保持确定性），`hub.rs` 与 `codex/terminal.rs` 已补齐 `direct_turn_id: None`；`crates/conflua-http/src/direct_stream.rs` 在 `start_turn` 通过 `new_tsid()` 分配全局唯一 `direct_turn_id`，`finalize_and_persist_turn` 使用 `pub_id = format!("direct-turn-{effective_turn_id}")` 彻底消除内存 `epoch` 归零撞库；新增 `aggregator_uses_unique_direct_turn_id_while_filtering_runtime_turn_ids` 与跨重启回归 `direct_chat_survives_restart_when_runtime_reuses_acp_turn_1`。
  - **`T04`（`T10`，`web/**` 右下角非浮动底部栏 + 直聊流式思考）**：`MessageRow.vue` 正文 `.message-content-shell` 上方已移除顶部步骤横幅，在正文下方新增正常文档流 `.message-footer`（`hasSteps || showCollapseToggle`）；`room-conversation.css` 已彻底移除 `.message-collapse-toggle` 的 `position: absolute; right: 0; bottom: 0; z-index: 1; backdrop-filter: blur(4px);` 浮动定位并建立右对齐可换行 `.message-footer-bar`；`MessageStepsPill.vue` 落库模式（`.is-footer`）不再渲染最新工具图标与随机工具名，仅在右下角渲染步骤数/耗时触发器 + 常规频道「查看活动」（`directMode` 绝不渲染）+ `#footer-end` 折叠/展开按钮，展开态 `direct-steps-list` 在底部栏正下方正常文档流展开，推理步骤使用柔和 `.message-step-reasoning`（`data-step-kind="reasoning"`），主责补充的英文模式默认 `"思考"`/`"执行计划"` 本地化映射与去重（`stepLabel(step) !== t(...)`）逻辑清晰准确；`DirectStreamingRow.vue` 首字/首步前渲染 `direct-streaming-thinking`（`zh-CN`: `正在思考…` / `en`: `Thinking…`），有步无正文自动展开、正文开始输出自动收起且尊重用户手动切换（切 `turnId` 重置）。
  - **`CONTRIBUTING.md` 与并发工作区红线核对**：4 个 r2 改动 `.vue` 文件均为 `<template>` → `<script setup>` → `<style>` 顺序，新增 TS/Vue 控制流均带 `{}` 且块内另起一行（`BRACELESS_DIFF_HITS=0`），`zh-CN.ts` 与 `en.ts` 双语键对称（同步删除 2 组旧键、新增 `direct.thinking`），新增单测全部为正向业务场景；他频道未提交文件 `web/src/components/AppMenu.vue`（SHA256 `95EB6BCC...`）与 `web/src/styles/overlays.css`（SHA256 `AB8F6ED5...`）验收前后字节级零改动；运行中 `conflua.exe` PID `58944` 全程未受干扰。
- 细微非阻断说明：
  - `T03` 文档记载 `cargo test --workspace --locked` 为 `0 ignored`，本次实测为 `585 passed, 0 failed, 4 ignored`（4 条均为仓库既有的 `conflua-gate::stress_and_stability` 本地压测用例，标记 `#[ignore]`）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | r1 既定落地并在 r2 复跑 `cargo test --workspace --locked`（`585 passed, 0 failed, 4 ignored`）持续全绿；`DirectMessageMeta` 有界 `steps`（40 步 / 2048 字节）与 `durationMs` 及常规频道 `message_publish` 快照零回归。 |
| A02 | 通过 | `directMode` 保持零右侧双抽屉；`DirectStreamingRow.vue` 首字前展示双语 `direct-streaming-thinking`（「正在思考…」/「Thinking…」），有步骤无正文默认自动展开实时思考与推理块（`.message-step-reasoning`），正文开始输出自动收起且锁定用户手动操作、切 `turnId` 重置；`MessageStepsPill.vue` 英文模式 `"思考"`/`"执行计划"` 本地化与去重正常；`DirectStreamingRow.test.ts`（3 用例）与 `directRoomUiTrim.test.ts`（10 用例）全绿。 |
| A03 | 通过 | 全量扫描 `web/` 零 `ChannelBusyActivityBar` / `busyChannelAgents` / `busyActivityLabel` / `busyAgentOpenActivity` 残留；`MessageRow.vue` 正文上方已移除顶部红框横幅；`room-conversation.css` 已彻底清除 `.message-collapse-toggle` 的 `position: absolute` 浮动样式；`.message-footer` / `.message-footer-bar` 在正文下方右下角正常文档流排布步骤触发器（不显示随机最新工具名）+ 常规频道「查看活动」（`directMode` 绝不渲染）+ 非浮动折叠/展开按钮，展开列表位于底部栏正下方；`MessageStepsPill.test.ts`（2 用例）全绿。 |
| A04 | 通过 | `zh-CN.ts` / `en.ts` 双语对称；`CONTRIBUTING.md`（SFC 顺序、`{}` 控制流、正向业务测试）全过；Rust（`fmt` / `clippy -D warnings` / `test --locked`）、Web（`typecheck` / `lint` / `format` / `test` / `build`）与 `git diff --check` 全绿；未触碰他频道 `AppMenu.vue` / `overlays.css` 与在线 `dist/conflua/*`。 |
| A05 | 通过 | `direct_bridge.rs` 解耦 `public_turn_id` 与 `bound_turn_id`、`effective_turn_id()` 优先返回全局唯一 ID、`PlanUpdated` 确定性 ID；`direct_stream.rs` `start_turn` 分配 TSID 且 `pub_id = format!("direct-turn-{effective_turn_id}")`；`aggregator_uses_unique_direct_turn_id_while_filtering_runtime_turn_ids`、`direct_chat_lazy_create_stream_replay_persist_switch_interrupt_and_antidup` 与跨重启复用 `acp-turn-1` 回归 `direct_chat_survives_restart_when_runtime_reuses_acp_turn_1` 均通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check -- crates/ web/src/domains/ web/src/i18n/ web/tests/ docs/` | 通过（exit `0`）。 |
| `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --locked` | 通过（`0` error、`0` warning；42 个测试集共 `585 passed, 0 failed, 4 ignored`，4 条 ignored 为既有 `conflua-gate` 压测；新增 r2 两条回归测试均通过）。 |
| `corepack pnpm run typecheck && lint && format && test && build`（于 `web/`） | 通过（`typecheck`/`lint`/`format` 全绿；Vitest `Test Files 248 passed (248), Tests 1668 passed (1668)`；`vite build` `27.73s`，仅存既有 `> 500 kB` chunk 提示）。 |
| 残留扫描（`ChannelBusyActivityBar\|busyChannelAgents\|busyActivityLabel\|busyAgentOpenActivity`） | 通过（`LEFTOVER_COUNT=0`）。 |
| `CONTRIBUTING.md` 规范核对（4 个 r2 `.vue` SFC 顺序、新增控制流 `{}`、双语键对称、正向测试） | 通过（`SFC_CHECKED=4`、`BRACELESS_DIFF_HITS=0`）。 |
| 并发工作区与在线宿主保护 | 通过（`AppMenu.vue`、`overlays.css` 验收前后 SHA256 完全一致；`conflua.exe` PID `58944` 未停止或覆盖；未执行 `make desktop-build` / `make install` / `git commit`）。 |
| 桌面重打包与实机点击验证 | 未在本轮执行：受宿主在线进程红线约束，待主责分流提交后由用户/主责执行 `make desktop-build restart=1` 后做实机点验。 |

## Risks and conclusion / 风险与结论

- **待后续跟进**：待主责按文件边界排除他频道 `AppMenu.vue` / `overlays.css` 提交 r2 改动，并在合适时机执行 `make desktop-build restart=1` 后做桌面重启跨轮直聊与底部栏实机验收。
- **验收结论**：Flow r2（`A01`–`A05`）全部通过独立终验，审查状态置为 `Accepted`。
