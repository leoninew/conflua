# Verification / 验证：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 22:08:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对齐更新后的意图文档 `docs/intent/20270102-unified-inline-activity-and-direct-chat.md`（r3，`A01`–`A05`）与计划文档 `docs/plan/20270102-unified-inline-activity-and-direct-chat.md`（r3）；目标仓库 `D:\SourceCodes\mywork\conflua`（分支 `develop`），r1 已提交于 `4674b7a6`、r2 已提交于 `ef7cbdd9`，本轮 r3 为纯前端收敛，在 `ef7cbdd9` 之上独立终验（未执行 `git commit`）。
- **r1 & r2 既定基线（`4674b7a6`、`ef7cbdd9`）**：已完成 Rust 后端 `DirectMessageMeta` 有界 `steps`（40 步 / 2048 UTF-8 字节）与 `durationMs` 落盘、常规频道 `message_publish` 轮次快照（剔除自指步）、全局唯一 TSID `direct_turn_id` / `publication_id` 防重启撞车，以及系统直聊零右侧双抽屉、移除 `ChannelBusyActivityBar` 与 `.message-collapse-toggle` 去绝对定位。本轮核实 `crates/` 零变动（`CRATES_DIFF_LINES=0`）。
- **r3 白名单 11 文件真实 `git diff` 审查（`2 增 6 改 2 删 + T05 文档`）**：
  - **废弃组件清零**：全量扫描 `web/` 确认零 `MessageStepsPill` 引用（`PILL_HITS=0`），`web/src/domains/room/MessageStepsPill.vue` 与 `web/tests/domains/room/MessageStepsPill.test.ts` 已彻底删除。
  - **纯数据映射与复用原右侧抽屉活动组件（`A04`）**：
    - `web/src/domains/room/terminal/directStepsToActivityItems.ts`：导出 `formatStepDuration`、`directStepsToActivityItems`、`defaultInlineActivityItemExpanded`，将 `DirectStepSummary[]` 无损映射为 `ActivityReasoningItem` / `ActivityStepItem` / `ActivityPlanItem`，默认展开思考/计划/运行中或失败步骤；
    - `web/src/domains/room/terminal/InlineActivityPanel.vue`：引入 `../member-activity.css` 并直接复用 `ActivityReasoningRow`、`ActivityStepRow`、`ActivityPlanCard`（与原右侧 `MemberActivityDrawer` 同源组件与样式），支持按 `turnId` 重置的 per-item 展开覆盖与根容器 `@click.stop`；`member-activity.css` 补充 `.inline-activity-panel` 轻量气泡内嵌容器与焦点轮廓规则。
  - **气泡左上角入口统一与双场景分流（`A02`、`A03`、`A04`）**：
    - `web/src/domains/room/MessageRow.vue` & `room-conversation.css`：在 `.message-heading-main` 大模型名称右侧统一渲染 `.message-activity-chip`（步数与耗时）：
      - 非系统项目（`!directMode`）置于 `<MemberActionMenuButton>` 紧右侧（`sourceChannel` 与 `→ @recipients` 之前），托管可查看成员为 `message-steps-open-activity` 按钮点击直接触发 `openActivity` 打开右侧 `MemberActivityDrawer`，外部非托管成员退化为静态 `message-activity-summary`；气泡内绝不渲染 `InlineActivityPanel`；`.message-footer` 回归纯净，仅在 `showCollapseToggle` 为 `true` 时渲染非浮动 `.message-collapse-toggle`；
      - 系统项目（`directMode`）置于 `· model` 紧右侧，点击 `direct-steps-toggle` 在 `.message-heading` 与 `.message-content-shell` 之间展开/收起 `<InlineActivityPanel>`（零右侧双抽屉）；
    - `web/src/domains/direct/DirectStreamingRow.vue`：在 `.direct-streaming-author` 的 `· model` 紧右侧渲染实时 `.message-activity-chip.is-streaming`（首字前为 `direct-streaming-thinking`「正在思考…」+ 实时秒数；有步骤时为 `direct-steps-toggle` 步数 + 实时秒数 + 展开箭头），`setInterval` 在 `onMounted` 启动并在 `stopElapsedTimer` / `onBeforeUnmount` 中严格 `clearInterval`；头部与正文之间挂载 `<InlineActivityPanel streaming />`，延续思考自动展开、正文输出自动收起及尊重手动切换；
    - `web/src/domains/room/MemberActivityDrawer.vue`：已将 `.message-activity-chip` 加入 `OUTSIDE_DISMISS_IGNORE_SELECTOR`，避免抽屉已开时点另一气泡芯片触发外部关闭。
  - **`CONTRIBUTING.md` 与并发隔离核对（`A05`）**：4 个新增/修改 `.vue` 文件均为 `<template>` → `<script setup>` → `<style>` 顺序（`SFC_CHECKED=4`），新增控制流均带 `{}` 且块内另起一行（`BRACELESS_HITS=0`），`InlineActivityPanel.test.ts`（5 用例）与 `DirectStreamingRow.test.ts`（3 用例）均为正向业务单测；本轮复用既有双语键，未触碰同仓他频道的未提交文件（`RoomPage.vue`、`zh-CN.ts`、`en.ts`、`AppMenu.vue`、`overlays.css`、`ChannelBar.vue`、`WorkspaceGit*` 等）与 `crates/**`；在线 `conflua.exe` PID `58944` 全程未受干扰。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | r1（`4674b7a6`）与 r2（`ef7cbdd9`）已验收落地；本轮确认 `crates/` 零修改（`CRATES_DIFF_LINES=0`），保持零回归。 |
| A02 | 通过 | `MessageRow.vue` 与 `DirectStreamingRow.vue` 均在 `.message-heading-main` 大模型名称（及直聊 `· model`）右侧渲染紧凑 `.message-activity-chip`（步数与耗时；流式态支持「正在思考…」与 1s 实时经过秒数并严格清理 `setInterval`）；无顶部横幅，底部不重复放步骤/查看活动按钮。 |
| A03 | 通过 | 非系统项目（`!directMode`）点击左上角 `message-steps-open-activity` 直接触发 `openActivity` 打开右侧 `MemberActivityDrawer`，气泡内绝不渲染 `InlineActivityPanel`，外部成员退化为静态 `message-activity-summary`；`.message-footer` 仅在 `showCollapseToggle` 时渲染非浮动 `.message-collapse-toggle`；`MemberActivityDrawer.vue` 的 `OUTSIDE_DISMISS_IGNORE_SELECTOR` 已豁免 `.message-activity-chip` 并由单测验证。 |
| A04 | 通过 | 系统项目（`directMode`，含落库与流式）零右侧双抽屉；点击左上角 `direct-steps-toggle` 在头部与正文之间直接展开 `InlineActivityPanel.vue`，内部真实复用 `ActivityReasoningRow`、`ActivityStepRow`、`ActivityPlanCard` 与 `member-activity.css`；流式态思考自动展开、正文输出自动收起且尊重手动切换；原 `MessageStepsPill.vue` 已删除（全 `web/` 零残留）。 |
| A05 | 通过 | `CONTRIBUTING.md`（SFC 顺序、单行控制流 `{}`、正向单测）全过；`web/` `typecheck`、`lint`、白名单显式 `prettier --check`、`vitest`（`249` 文件 / `1676` 用例）、`vite build`（`34.81s`）与白名单 `git diff --check` 全绿；同仓他频道未提交文件与 `crates/**` 零越界触碰。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 残留扫描 `git grep -n "MessageStepsPill" -- web/` | 通过（`PILL_HITS=0`）。 |
| `git diff --check -- web/src/domains/room/MessageRow.vue web/src/domains/direct/DirectStreamingRow.vue web/src/domains/room/MemberActivityDrawer.vue web/src/domains/room/room-conversation.css web/src/domains/room/member-activity.css web/tests/domains/direct/DirectStreamingRow.test.ts docs/` | 通过（exit `0`）。 |
| `corepack pnpm run typecheck`（于 `web/`） | 通过（exit `0`）。 |
| `corepack pnpm run lint`（于 `web/`） | 通过（exit `0`）。 |
| `corepack pnpm exec prettier --check <r3 白名单 9 个显式文件>`（于 `web/`） | 通过（`All matched files use Prettier code style!`，exit `0`）。 |
| `corepack pnpm run test`（于 `web/`） | 通过（`Test Files 249 passed (249), Tests 1676 passed (1676), Duration 11.29s`，含 `InlineActivityPanel.test.ts` `5` 用例与 `DirectStreamingRow.test.ts` `3` 用例）。 |
| `corepack pnpm run build`（于 `web/`） | 通过（`✓ built in 34.81s`，exit `0`；仅存既有 `> 500 kB` chunk 提示）。 |
| `CONTRIBUTING.md` 规范审计 & `crates/` 零变更核对 | 通过（`SFC_CHECKED=4`、`BRACELESS_HITS=0`、`CRATES_DIFF_LINES=0`）。 |
| 在线宿主进程保护 | 通过（`conflua.exe` PID `58944` 全程运行未受干扰；未执行 `make desktop-build` / `make install` / `git commit`）。 |
| Rust 工作区门禁与桌面端重打包目视验收 | 未在 r3 执行：`crates/**` 本轮零修改（r2 已跑通 `585 passed, 0 failed, 4 ignored`）；桌面重打包受宿主在线进程红线约束，待主责按白名单提交并由用户/主责重编重启后实机点验。 |

## Risks and conclusion / 风险与结论

- **待后续跟进**：当前共享工作区存在其他频道并发修改的未提交文件，请主责提交 r3 时严格按白名单路径 `git add`（排除他频道未提交文件），并在合适时机执行 `make desktop-build restart=1` 后做实机视觉与交互点验。
- **验收结论**：Flow r3（`A01`–`A05`）全部通过独立终验，审查状态置为 `Accepted`。
