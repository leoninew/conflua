# Plan / 计划：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 20:18:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[docs/intent/20270102-unified-inline-activity-and-direct-chat.md](../intent/20270102-unified-inline-activity-and-direct-chat.md)（状态：`Accepted`，来源频道 `0SQDGGP10048Q` `seq: 91, 92, 95`）
- 覆盖验收编号：`A01`–`A04`
- 基线分支与提交：`D:\SourceCodes\mywork\conflua` 分支 `develop`（基线 `38f80c27`）

## Technical decisions / 技术设计与决策

### 1. 前后端唯一共用 JSON 契约（零 DB 迁移，复用 `messages.meta_json`）

在 `conflua-domain::models` 与前端 `web/src/services/roomApi.ts` / `directChatApi.ts` 保持 100% 字段名与枚举值一致（`camelCase` 字段、`snake_case` 步骤类型/状态）：

```ts
// DirectStepSummary（前后端共用步骤摘要结构）
export type DirectStepKind =
  | "reasoning"
  | "command"
  | "file_change"
  | "mcp"
  | "tool"
  | "web_search"
  | "plan";

export type DirectStepStatus = "running" | "completed" | "failed";

export type DirectStepSummary = {
  itemId: string;
  kind: DirectStepKind;
  title: string;
  status: DirectStepStatus;
  detail?: string | null;
  error?: string | null;
  durationMs?: number | null;
  exitCode?: number | null;
  confluaSummary?: ConfluaMcpSummary | null;
  planEntries?: ActivityPlanEntry[];
};

// RoomMessage.directMeta 扩展两个可选字段（旧消息缺省为空，100% 向后兼容）
export type DirectMessageMeta = {
  runtime?: string | null;
  model?: string | null;
  reasoningEffort?: string | null;
  turnId?: string | null;
  turnStatus?: string | null;
  durationMs?: number | null;
  steps?: DirectStepSummary[];
  noticeKind?: string | null;
  previousRuntime?: string | null;
  previousModel?: string | null;
};
```

- **体积有界保护（Rust 端统一收敛）**：持久化进 `DirectMessageMeta.steps` 时，单条消息最多保留 **40 步**（超出时保留前 8 步与末尾 32 步或最近 40 步，优先保留关键工具与失败步），单步 `detail` 截断至 **2048 UTF-8 字节**（`bound_utf8_text` 安全边界），确保 `messages.meta_json` 读写轻量高速。

### 2. Rust 后端直聊步骤落盘与常规频道 `message_publish` 轮次快照（`T01`，`crates/**`）

1. **领域层类型提升（`crates/conflua-domain/src/models.rs`）**：
   - 将 `DirectStepKind`、`DirectStepStatus`、`DirectStepSummary`、`ConfluaMcpCategory`、`ConfluaMcpFieldValue`、`ConfluaMcpSummary`、`TerminalPlanStatus`、`TerminalPlanEntry` 定义在 `conflua-domain::models`（或在 `conflua-runtimes::terminal::{types, direct_bridge}` 中直接 `pub use` 重导出，保证全工作区现有引用路径与 JSON 序列化格式零变化！）；
   - 在 `DirectMessageMeta` 新增：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub duration_ms: Option<i64>`
     - `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub steps: Vec<DirectStepSummary>`
   - 提供纯函数 `compact_persisted_steps(steps: &[DirectStepSummary]) -> Vec<DirectStepSummary>`（最多 40 步、单步 `detail` 最多 2048 UTF-8 字节）。
2. **直聊落库自动写入步骤（`crates/conflua-http/src/direct_stream.rs`）**：
   - 在 `finalize_and_persist_turn` 构造 `DirectMessageMeta` 时填入 `duration_ms: completion.duration_ms` 与 `steps: compact_persisted_steps(&completion.steps)`。
3. **常规频道 Agent `message_publish` 自动快照本轮步骤（`crates/conflua-runtimes/src/terminal/hub.rs` + `crates/conflua-http/src/routes/messages/publish.rs`）**：
   - 在 `TerminalHub` 新增只读方法 `pub fn snapshot_latest_turn_steps(&self, session_id: &str) -> Option<(String, Vec<DirectStepSummary>, Option<i64>)>`：
     - 短锁读取 `SessionBuffer` 中最近一个非空 `turn_id` 的 `Arc<TerminalActivityEvent>` 切片，释放锁后用 `DirectTurnAggregator` 聚合得到有序 `steps` 与 `duration_ms`（若该轮仍在 `running`，按 `TurnStarted` 时间戳到当前时间或已完成步骤耗时求和推导 `duration_ms`）；
     - 过滤掉 `conflua_summary.tool == "message_publish"`（或 `title` 为本次 `message_publish`）的自指步骤，使胶囊聚焦展示产出该消息之前的实际思考/读取/编辑/命令/任务操作步骤；
   - 在 `publish_internal`（`crates/conflua-http/src/routes/messages/publish.rs`）中，当 `sender.kind == MemberKind::Agent` 时，通过 `sender.session_id.as_deref()` 与 `state.runtime_adapter.terminal_hub()` 提取快照：若 `steps` 非空则构造 `direct_meta = Some(DirectMessageMeta { runtime: normalize_blank_text(Some(sender.activity_source.clone())), turn_id: Some(turn_id), duration_ms, steps: compact_persisted_steps(&steps), ..Default::default() })` 随消息原子落库并返回给所有客户端。

### 3. Web 前端统一 `MessageStepsPill`、直聊单栏去抽屉与常规频道忙碌脉搏条（`T02`，`web/**`）

1. **抽离共享内联过程胶囊 `web/src/domains/room/MessageStepsPill.vue`**：
   - Props：`steps: readonly DirectStepSummary[]`、`streaming?: boolean`、`durationMs?: number | null`、`defaultExpanded?: boolean`、`canOpenFullActivity?: boolean`；Emits：`openActivity: []`。
   - 折叠头部单行展示：
     - `streaming === true`：旋转/步骤图标 + 当前运行步标题（`正在执行: …`） + `已执行 N 个步骤` + 展开箭头；
     - `streaming === false`：完成/异常语义图标 + 紧凑过程摘要（如最新关键步或分类计数 + `已执行 N 个步骤` + 可选 `· 3.2s` 总耗时） + 展开箭头；
     - 仅当 `canOpenFullActivity === true`（即**非 `directMode`** 的常规频道托管 Agent 会话）时，在胶囊头右侧保留低干扰「查看活动」按钮跳转 `MemberActivityDrawer`；**`directMode` 下绝不渲染该按钮**。
   - 展开内容区：渲染每一步图标、类别、标题（兼容 `renderConfluaMcpSummary`）、单步耗时、运行/成功/失败状态、有界 `detail`/`error` 代码块及 `planEntries`。
2. **系统直聊与全局管家抽屉彻底合一、零右抽屉（`web/src/domains/direct/*` + `web/src/domains/room/*`）**：
   - `DirectStreamingRow.vue`：移除 `.direct-streaming-row { border-left: 2px solid ... }`，复用与 `MessageRow` 一致的 `.message-main` 卡片外观与头部排版；内部步骤区替换为 `<MessageStepsPill :steps="activeTurn.steps" streaming />`（彻底移除 `data-testid="direct-open-activity"`）；
   - `MessageRow.vue` & `MessageTimeline.vue`：当 `message.directMeta?.steps?.length` 非空时，在 `.message-content-shell` 正上方内联渲染 `<MessageStepsPill :steps="message.directMeta.steps" :duration-ms="message.directMeta.durationMs" :can-open-full-activity="!directMode && canOpenAuthorActivity" @open-activity="..." />`；
   - **彻底关闭直聊下的右侧双抽屉**：
     - `MemberActionMenuButton.vue` 与 `messageContextMenu.ts`：`directMode === true` 时从菜单中剔除 `"activity"`（`terminal.open`），仅在启用筛选时保留 `filterMessages`（无可用菜单项时作者头部退化为纯静态身份展示，不弹空菜单）；
     - `RoomConversationHeader.vue`：`showDetailsToggle` 在 `props.directMode === true` 时恒为 `false`；`DirectChatStage.vue` 默认 `effectiveShowDetailsAction` 设为 `false`；
     - `RoomWorkbench.vue` & `RoomPage.vue`：新增 `hideDetails?: boolean`（在 `isDirectCurrentRoom` 时传 `true`），隐藏右侧 `SplitterResizeHandle`、`room-details-panel` 与紧凑屏 `room-details-drawer-host`，禁用直聊下的切换右侧栏快捷键，并在切入 `isDirectCurrentRoom` 时自动调用 `memberActivityStore.close()`。
3. **常规项目频道实时忙碌脉搏条 `web/src/domains/room/ChannelBusyActivityBar.vue`**：
   - 在 `RoomPage.vue` 常规频道（`!isDirectCurrentRoom`）的 `<MessageTimeline>` `#after-messages` 插槽挂载 `<ChannelBusyActivityBar>`（同步传入 `:has-after-messages="busyAgentMembers.length > 0"`）；
   - 自动筛选当前频道未删除且 `kind === "agent" && presence === "busy"` 的成员，单行/自适应芯片展示脉冲圆点、运行时图标、成员名与实时 `member.activity` 文本；点击芯片直接触发 `openMemberActivity(member)` 拉出右侧活动抽屉查看实时终端/步骤流。

## Tasks and dependencies / 任务拆解与依赖

| ID | 频道任务 | 负责人 | 任务文档 | 直接前置依赖 | 可写文件边界 |
| --- | --- | --- | --- | --- | --- |
| T01 | `T29` | `后端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T01-rust-turn-steps-persistence.md` | 无 | `crates/**` 及 `T01` 文档 |
| T02 | `T30` | `前端开发` | `docs/task/20270102-unified-inline-activity-and-direct-chat/T02-web-inline-steps-pill-and-direct-unification.md` | 无（按 §1 锁定 JSON 契约与 `T01` 并行） | `web/**` 及 `T02` 文档 |
| 验收 | `T31` | `测试验收` | `docs/verification/20270102-unified-inline-activity-and-direct-chat.md` | `T01`、`T02` | `docs/verification/20270102-unified-inline-activity-and-direct-chat.md` |

- **并行隔离纪律**：`T01` 仅写 `crates/**`，`T02` 仅写 `web/**`，双方可写路径 100% 物理正交，零冲突并行推进；合流后由 `测试验收` 审查真实 `git diff` 并运行全仓 `make check`、`make test` 与 `pnpm --dir web run build`。
- **宿主进程安全红线**：当前会话与全部托管成员均运行于 `D:\SourceCodes\mywork\conflua\dist\conflua\*` 进程之上，**全流程严禁停止 `conflua.exe` / `conflua-cli.exe` 或执行 `make desktop-build restart=1` / `make install`**。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
  - Web：`corepack pnpm --dir web run typecheck`、`corepack pnpm --dir web run lint`、`corepack pnpm --dir web run format`、`corepack pnpm --dir web run test`、`corepack pnpm --dir web run build`
  - 全仓：`make check`、`make test`、`git diff --check`
- **风险与回退**：`DirectMessageMeta` 新增字段均标记 `#[serde(default, skip_serializing_if = ...)]`，旧库历史消息反序列化自动回退为空列表/空耗时，无需回滚数据库。
