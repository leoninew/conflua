# Verification / 验证：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 20:34:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对齐意图文档 `docs/intent/20270102-unified-inline-activity-and-direct-chat.md`（`A01`–`A04`）与计划文档 `docs/plan/20270102-unified-inline-activity-and-direct-chat.md`；目标仓库 `D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `38f80c27`），未执行 `git commit`，未停止或覆盖 `dist\conflua\*` 在线进程（`conflua.exe` PID `29384` 保持运行）。
- 子任务交付与契约审查：
  - `T01`（`T29`，`crates/**`）：`ConfluaMcpCategory`、`ConfluaMcpFieldValue`、`ConfluaMcpSummary`、`TerminalPlanStatus`、`TerminalPlanEntry`、`DirectStepKind`、`DirectStepStatus`、`DirectStepSummary` 已提升至 `crates/conflua-domain/src/models.rs` 并在 `conflua-runtimes::terminal::{types,direct_bridge}` 中 `pub use` 重导出；`DirectMessageMeta` 新增 `duration_ms` 与 `steps`（均 `#[serde(default, skip_serializing_if = ...)]`），零 Schema 迁移；`compact_persisted_steps` 严格按 `MAX_PERSISTED_DIRECT_STEPS = 40`（保留最近 40 步）与 `MAX_PERSISTED_STEP_DETAIL_BYTES = 2048`（UTF-8 字符边界安全截断，空白 `detail` 归 `None`）收敛；`direct_stream.rs` 的 `finalize_and_persist_turn` 落库携带 `duration_ms` 与有界 `steps`；`TerminalHub::snapshot_latest_turn_steps` 短锁克隆事件切片后释放锁再聚合，按大小写无关匹配 `session_id`、推导进行中正数 `duration_ms` 并过滤 `conflua_summary.tool == "message_publish"` 自指步；`routes/messages/publish.rs` 在 `sender.kind == MemberKind::Agent` 时自动写入 `direct_meta`。
  - `T02`（`T30`，`web/**`）：`web/src/services/roomApi.ts` 与 `directChatApi.ts` 单向导入重导出 `DirectStepKind` / `DirectStepStatus` / `DirectStepSummary` 与 `DirectMessageMeta.{durationMs,steps}`，字段与枚举值与 Rust 100% 对齐；`MessageStepsPill.vue` 同时服务流式态与落库消息态（仅 `canOpenFullActivity === true` 渲染 `message-steps-open-activity`）；`DirectStreamingRow.vue` 移除左侧 `2px` 竖线、`direct-steps-box` 与 `direct-open-activity`；`MessageRow.vue` 内联渲染 `MessageStepsPill`，`MessageTimeline.vue` `v-memo` 纳入 `row.message.directMeta`、`steps?.length` 与 `durationMs`；直聊彻底去双右抽屉（`MemberActionMenuButton.vue`、`messageContextMenu.ts`、`DirectChatStage.vue`、`RoomConversationHeader.vue`、`RoomWorkbench.vue` `hideDetails`、`useRoomWorkbenchShortcuts.ts` `detailsEnabled`、`RoomPage.vue` 切入直聊自动 `memberActivityStore.close(); drawerOpen.value = false;`）；常规项目频道 `#after-messages` 挂载 `ChannelBusyActivityBar.vue`。
  - 规范与测试审查：`CONTRIBUTING.md` 逐项核对通过——10 个新增/修改 `.vue` 文件均为 `<template>` → `<script setup>` → `<style>` 顺序；新增 TS/Vue 控制流均带 `{}` 且块内另起一行；`zh-CN.ts` 与 `en.ts` 双语键对称（`timeline.busyActivityLabel`、`timeline.busyAgentOpenActivity`）；新增单测（`compact_persisted_steps_bounds_count_and_utf8_detail`、`snapshot_latest_turn_steps_extracts_active_turn_and_filters_message_publish`、`project_channel_agent_publish_snapshots_latest_turn_steps_without_self_publish`、`MessageStepsPill.test.ts`、`ChannelBusyActivityBar.test.ts`）均为正向业务场景，无负向无效输入拒绝测试。
- 细微非阻断说明：
  - `T01` 文档记载 `cargo test --workspace --locked` 为 `0 ignored`，本次实测为 `583 passed, 0 failed, 4 ignored`（4 条均为仓库既有的 `conflua-gate::stress_and_stability` 本地压测用例，标记 `#[ignore]`）。
  - `web/src/services/roomApi.ts` 第 191 行存在一处中置 `import type { ActivityPlanEntry, ConfluaMcpSummary }`（合法 TS 且通过 `vue-tsc`/`eslint`/`prettier`，后续顺手整理即可）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | Rust `DirectMessageMeta` 扩展 `duration_ms` / `steps`，`compact_persisted_steps` 覆盖 40 步与 2048 UTF-8 字节边界；`direct_stream.rs` 落库写入步骤与耗时；`TerminalHub::snapshot_latest_turn_steps` + `publish.rs` 提取常规频道 Agent 前置步骤并剔除 `message_publish` 自指步；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`（`583 passed, 0 failed, 4 ignored`）全绿。 |
| A02 | 通过 | `DirectStreamingRow.vue` diff 确认已移除 `border-left: 2px solid`、`direct-steps-box` 与 `direct-open-activity`；`MessageStepsPill` 复用于流式与落库 `MessageRow` 且 `directMode` 隐藏 `message-steps-open-activity`；`MemberActionMenuButton`、`messageContextMenu`、`DirectChatStage`、`RoomConversationHeader`、`RoomWorkbench`、`useRoomWorkbenchShortcuts`、`RoomPage` 彻底收口直聊双右抽屉并在切入直聊自动关闭 `memberActivityStore`；`DirectStreamingRow.test.ts`、`DirectChatStage.test.ts`、`directRoomUiTrim.test.ts`、`MessageStepsPill.test.ts` 全绿。 |
| A03 | 通过 | 常规频道 `MessageRow` 渲染默认折叠的 `MessageStepsPill` 并仅对托管非外部 Agent 开放「查看完整活动」跳转；`MessageTimeline` `v-memo` 已包含 `directMeta` 变化；`RoomPage.vue` 在常规频道 `#after-messages` 挂载 `ChannelBusyActivityBar.vue`，`ChannelBusyActivityBar.test.ts` 实证忙碌托管/外部 Agent 区分与点击触发 `openActivity`；常规频道其余单测全绿零回归。 |
| A04 | 通过 | `zh-CN.ts` / `en.ts` 双语键对称；`CONTRIBUTING.md` 规范核对通过；Python（`mypy` / `ruff` / `pytest`）、Web（`typecheck` / `lint` / `format` / `test` / `build`）、Rust（`fmt` / `clippy -D warnings` / `test --locked`）与 `git diff --check` 全部零错误通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（exit `0`）。 |
| `uv run --locked --no-sync mypy scripts/{android_run,desktop_build,desktop_restart,install_cli,project_meta,uninstall,version_calc}.py tests/unit/packaging` | 通过（`Success: no issues found in 14 source files`）。 |
| `uv run --locked --no-sync ruff check . && ruff format --check .` | 通过（`All checks passed!`、`1073 files already formatted`）。 |
| `uv run --locked --no-sync pytest tests/unit/packaging scripts/test_agent.py` | 通过（`217 passed, 2 skipped in 6.46s`，2 条 skipped 为 Windows 下 POSIX symlink 测试）。 |
| `corepack pnpm run typecheck && lint && format && test && build`（于 `web/`） | 通过（`typecheck`/`lint`/`format` 全绿；Vitest `Test Files 249 passed (249), Tests 1669 passed (1669)`；`vite build` `40.75s`，仅存既有 `> 500 kB` chunk 提示）。 |
| `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --locked` | 通过（42 个测试集共 `583 passed, 0 failed, 4 ignored`；4 条 ignored 为既有 `conflua-gate` 本地压测）。 |
| `CONTRIBUTING.md` 静态规范核对（10 个 `.vue` SFC 顺序、新增 TS/Vue `{}`、双语键对称、正向测试） | 通过（零违规）。 |
| 在线宿主进程保护 | 通过（`conflua.exe` PID `29384` 未停止或覆盖；未执行 `make desktop-build` / `make install`）。 |
| 桌面重打包与浏览器实机视觉验收 | 未在本轮执行：受宿主在线进程红线约束，待主责统一提交并在合适时机由用户/主责执行 `make desktop-build restart=1` 后再做实机点验。 |

## Risks and conclusion / 风险与结论

- **待后续跟进**：本轮严格未重启在线 `dist/conflua/conflua.exe`（PID `29384`），待统一提交后重编重启桌面端即可在线体验内联过程胶囊、直聊去双右抽屉与常规频道忙碌脉搏条。
- **验收结论**：`A01`–`A04` 全部通过独立终验，审查状态置为 `Accepted`。
