# Plan / 计划：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 21:22:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../intent/20270102-unified-inline-activity-and-direct-chat.md)（状态：`Accepted` r2；来源频道 `0SQDGGP10048Q` `seq: 91, 92, 95` 与 `0SQG0QYHR05AB` `seq: 12, 14, 17, 21`）
- 覆盖验收编号：`A01`–`A05`
- 仓库与分支：`D:\SourceCodes\mywork\conflua` 分支 `develop`（r1 已提交于 `4674b7a6`；r2 在 `4674b7a6` 之上增量迭代）

## Technical decisions / 技术设计与决策

### 1. 前后端唯一共用 JSON 契约（零 DB 迁移，复用 `messages.meta_json`）

在 `conflua-domain::models` 与前端 `web/src/services/roomApi.ts` / `directChatApi.ts` 保持 100% 字段名与枚举值一致（`camelCase` 字段、`snake_case` 步骤类型/状态），`DirectMessageMeta` 扩展有界 `steps`（最多 40 步、单步 `detail` 最多 2048 UTF-8 字节）与 `durationMs`（已在 r1 `4674b7a6` 落地）。

### 2. r1 既定落地（已完成于 `4674b7a6` 及 `T6`）

- **`T01`（r1 `crates/**`）**：`DirectMessageMeta` 步骤持久化、`finalize_and_persist_turn` 自动写步、`TerminalHub::snapshot_latest_turn_steps` 常规频道 Agent `message_publish` 自动快照前置步骤。
- **`T02`（r1 `web/**`）**：共享 `MessageStepsPill.vue`、系统直聊单栏去右侧双抽屉与去左蓝竖线。
- **`T6`（r2 预清理 `web/**`，工作区已就绪）**：按用户 `#14` 方案一彻底移除 `ChannelBusyActivityBar.vue` / `.test.ts`、`RoomPage.vue` 挂载与 `timeline.busyActivityLabel` / `busyAgentOpenActivity`。

### 3. r2 后端：全局唯一直聊 `turnId` 与 `publicationId` 根治重启撞车（`T03`，`crates/**`）

- **根因定位**：
  - `DirectTurnAggregator` 此前将运行时内部 `ev_turn_id`（ACP 的 `acp-turn-1`、Claude 的 `claude-turn-1`）直接作为对外 wire `turnId`、`directMeta.turnId` 及 `pub_id = format!("direct-turn-{epoch}-{effective_turn_id}")`；
  - 进程重启后内存 `epoch` 归 `0` 且运行时 `turn_counter` 从 `1` 重新计数，导致新轮次与数据库旧消息撞车：前端 `hasPersistedTurnMatch` 丢弃所有 `started/step/delta` 事件（页面白板），后端 `publish_direct_message_atomic` 命中 `Existing` 吞掉整条回复。
- **架构解耦方案（零破坏、向后兼容）**：
  1. 在 `DirectTurnStart`（`crates/conflua-runtimes/src/terminal/direct_bridge.rs`）新增 `pub direct_turn_id: Option<String>`（`DirectTurnAggregator` 中存为 `public_turn_id: Option<String>`，空白归一为 `None`）；
  2. 保持 `bound_turn_id: Option<String>` **专用于过滤和绑定 `TerminalHub` 运行时事件**（`matches_or_binds_turn` 逻辑完全不变，确保多轮/乱序运行时事件隔离准确）；
  3. `DirectTurnAggregator::effective_turn_id(&self)` 优先返回 `self.public_turn_id`（非空时恒为调用方分配的全局唯一 ID），仅当 `public_turn_id` 为 `None` 时回退 `bound_turn_id`（保持既有单测与 `hub.rs` 常规频道快照调用零破坏）；`PlanUpdated` 的 `plan_item_id` 同步使用 `format!("{}-plan", self.effective_turn_id())` 或非空 `ev_turn_id` 保持确定性；
  4. 在 `DirectStreamCoordinator::start_turn`（`crates/conflua-http/src/direct_stream.rs`）为每轮直聊生成 `let direct_turn_id = new_tsid();` 传入 `DirectTurnStart { direct_turn_id: Some(direct_turn_id), ... }`：
     - `POST /api/channel/{id}/direct/message` 返回的初始 `activeTurn.turnId` 立即可用且非空，与后续 `direct_stream_started` / `delta` / `step` / `finished` 及落库 `directMeta.turnId` 全链路完全一致；
     - `finalize_and_persist_turn` 中 `pub_id` 统一改为 `format!("direct-turn-{effective_turn_id}")`（TSID 本身全局唯一，彻底不再依赖易归零的内存 `epoch`）；
  5. 补齐正向业务单测：在 `conflua-runtimes` 验证 `direct_turn_id` 与运行时 `ev_turn_id` 分离过滤；在 `crates/conflua-http/tests/direct_chat_pipeline.rs` 新增跨重启（两个独立 `DirectStreamCoordinator` 共享同一 `Storage`，运行时连续两次发出 `acp-turn-1`）回归测试，验证两轮各自发出唯一 `turnId`、各自流式推送 `step`/`delta` 并分别落库为两条独立消息且均保留完整 `steps`。

### 4. r2 前端：落库消息右下角非浮动底部栏重组 + 系统直聊流式思考体验（`T04`，`web/**`）

- **落库消息底部栏重组（`MessageRow.vue`、`MessageStepsPill.vue`、`room-conversation.css`）**：
  1. **删除正文上方的红框步骤横幅**：`MessageRow.vue` 不再在 `.message-content-shell` 上方挂载 `<MessageStepsPill>`；落库态步骤胶囊绝不再渲染 `[icon] 最新步骤标题`（原截图红框整块删除）。
  2. **构建正常文档流的 `.message-footer`（位于 `.message-content-shell` 下方）**：
     - 仅当 `hasSteps || showCollapseToggle` 时渲染；
     - 内部顶部工具行 `.message-footer-bar` 采用 `display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; margin-top: 8px;` 整齐居于消息卡片右下角：
       - `hasSteps` 时显示紧凑步骤按钮（`data-testid="direct-steps-toggle"`，`aria-expanded`）：仅展示 `已执行 N 个步骤` / `N steps executed` + 可选 `· Xs` + 展开/收起箭头（干净无冗余图标与随机工具名）；
       - `hasSteps && canOpenStepsActivity`（常规项目频道托管非外部 Agent；`directMode` 绝不渲染）时紧随其后显示轻量「查看活动」按钮（`data-testid="message-steps-open-activity"`）；
       - `showCollapseToggle` 时在右下角最右侧显示 `.message-collapse-toggle`（`Show more` / `Show less`）；
     - **彻底取消浮动定位**：移除 `room-conversation.css` 中 `.message-collapse-toggle` 的 `position: absolute; right: 0; bottom: 0; z-index: 1; backdrop-filter: blur(4px);`，改为正常文档流 inline-flex 紧凑按钮；保留 `.message-content-shell.is-collapsed .message-content` 的 `max-height: 360px` + 底部渐隐 `mask-image`；
     - 点击步骤触发器展开后，在 `.message-footer` 内、`.message-footer-bar` **正下方**以正常文档流展开 `data-testid="direct-steps-list"`（步骤详情列表样式保持清晰柔和、不遮挡上方消息正文；容器保留 `data-testid="message-steps-pill"` 以兼顾语义与测试定位）。
- **系统直聊流式思考 UI/UX（`DirectStreamingRow.vue`、`MessageStepsPill.vue`、`zh-CN.ts`、`en.ts`）**：
  1. **首字/首步到达前的思考占位**：在 `DirectStreamingRow.vue` 中，当 `activeTurn.steps.length === 0 && !renderedHtml` 时，在内容区展示柔和的 `<AppSpinner />` + `t("direct.thinking")`（`zh-CN`: `正在思考…` / `en`: `Thinking…`），替代纯闪烁光标的空白卡片体验；
  2. **实时思考过程可见 + 正文输出自动收起**：
     - 流式态 `DirectStreamingRow.vue` 维护用户手动操作标记 `userToggledSteps`（切 `turnId` 重置）：
       - 收到步骤（`activeTurn.steps.length > 0`）且正式回答正文尚未产出（`!activeTurn.content.trim()`）时，若用户未手动操作则自动展开 `stepsExpanded = true`，让用户直接看到实时滚动的思考内容与工具步骤（推理步骤 `detail` 呈现简洁可读的柔和区块，限高滚动避免刷屏跳动）；
       - 一旦正式正文开始输出（`Boolean(activeTurn.content.trim())`），若用户未手动操作则自动收敛 `stepsExpanded = false` 为紧凑单行步骤条；
       - 用户随时手动点击展开/收起后锁定其偏好（直至切换下一轮 `turnId`）；
     - 同步更新 `MessageStepsPill.test.ts` 与 `DirectStreamingRow.test.ts` 覆盖上述新布局与思考展开/自动收起正向行为。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：r2，`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `4674b7a6`），用户授权消息 `0SQG0QYHR05AB#14`、`#17`、`#21`。

| ID | 频道任务 | 负责人 | 任务文档 | 直接前置依赖 | 可写文件边界 |
| --- | --- | --- | --- | --- | --- |
| T01 | `T2` (已完成) | `后端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T01-rust-turn-steps-persistence.md` | 无 | `crates/**` |
| T02 | `T3` (已完成) | `前端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T02-web-inline-steps-pill-and-direct-unification.md` | 无 | `web/**` |
| 清理 | `T6` (已完成) | `前端开发` | — | 无 | 移除 `ChannelBusyActivityBar`（工作区已就绪） |
| T03 | `T9` | `后端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T03-rust-unique-direct-turn-id.md` | 无 | `crates/**` 及 `T03` 文档 |
| T04 | `T10` | `前端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T04-web-message-footer-and-live-thinking.md` | 无 | `web/**`（严禁碰 `AppMenu.vue` / `overlays.css`）及 `T04` 文档 |
| 验收 r2 | `T11` | `测试验收` | `docs/verification/20270102-unified-inline-activity-and-direct-chat.md` | `T9`、`T10` | `docs/verification/20270102-unified-inline-activity-and-direct-chat.md` |

- **并行隔离与并发工作区红线**：
  - `T9` 仅写 `crates/**`，`T10` 仅写 `web/**`，完全正交并行推进；
  - 工作区存在他频道未提交的 `web/src/components/AppMenu.vue` 与 `web/src/styles/overlays.css`，全流程严禁修改、格式化或暂存这两个文件；
  - 严禁停止或覆盖运行中的 `D:\SourceCodes\mywork\conflua\dist\conflua\*` 进程。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
  - Web（切入 `web/` 目录运行 `corepack pnpm`）：`typecheck`、`lint`、`format`、`test`、`build`（格式化仅允许显式指定本任务文件，严禁全局 `format:write`）
  - 边界与格式：`git diff --check -- <本任务文件>`，核实 `AppMenu.vue` / `overlays.css` 与 `dist/conflua/*` 未受影响。
