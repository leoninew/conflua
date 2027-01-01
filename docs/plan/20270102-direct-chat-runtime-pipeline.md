# Plan / 计划：direct-chat-runtime-pipeline

最后修改时间: 2027-01-02 01:15:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270102-direct-chat-runtime-pipeline.md`（状态：`Accepted`，前置依赖意图 1 `T1` 验收提交，来源频道 `0SQ6VNN8406ZX` `seq: 7, 9, 11, 13`）
- 覆盖验收编号：`A01`–`A07`
- 频道主任务：`T2`（依赖 `T1`）

## Technical decisions / 技术设计与决策

1. **直聊频道会话状态与双库 `0011_direct_chat_channel_state` 迁移**：
   - 在 SQLite 与 PostgreSQL 对称新增 `0011_direct_chat_channel_state` 迁移：
     - 新增 `direct_channel_bindings`（或 `channels` 扩展直聊列，优先独立轻表 `direct_channel_state` 避免污染普通项目频道列），记录每个直聊频道当前的 `runtime`、`model`、`reasoning_effort`、当前活跃的隐式 `member_id` 与 `session_id` 以及 `updated_at`；
     - 在 `messages` 表扩展可选直聊元数据列（如 `message_kind TEXT NOT NULL DEFAULT 'chat'` 支持 `'chat' | 'system_notice'`，以及可选 `meta_json TEXT` 存储直聊助手回复所用的 `runtime` / `model` / `turnId` / `turnStatus` 或切 Agent 提示参数），普通项目消息默认 `'chat'` 且 `meta_json = NULL`，JSON 序列化保持向后兼容零噪音。
   - **隐式成员绑定策略**：每个直聊频道首次发送（或切换到新 Agent）时，后端自动维护一个隐式 Agent 成员（如 `id` 与 `session_id` 绑定）供 `messages.publisher_id` 外键、`TerminalHub` 活动查看、会话关闭/恢复和中断逻辑无缝复用，前端直聊模式下不渲染任何成员面板。
2. **四端运行时直聊模式分流（`PromptMode::Direct`）**：
   - 在 `crates/conflua-runtimes/src/traits.rs` 新增 `PromptMode { Collaboration, Direct }`（默认 `Collaboration` 保持普通项目 100% 不变）：
     - **完整保留 `conflua` MCP**：两种模式均照常注入 `build_conflua_mcp_server(...)`，使直聊模型拥有 `room_*`、`channel_*`、`member_*`、`session_*`、`task_*`、`message_list/get`、`preferences_*` 全套能力；
     - **系统提示词分流**：新增 `CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND`，在 Antigravity（`systemPrompt.append`）、Grok（`_meta.rules`）与 Claude（`--append-system-prompt`）按 `PromptMode` 注入直聊提示词——明确告知模型直接输出正文回答用户即可，**不要调用 `message_publish` 向当前直聊频道重复发消息**；
     - **投递格式分流**：`DeliveryRequest` 新增 `prompt_mode: PromptMode` 与可选 `direct_context_header: Option<String>`（由 `contextRef` 渲染）：
       - `Collaboration` 模式：维持原 `render_text_with_skill_prefix` 尾行元数据一字不改；
       - `Direct` 模式：不拼接 `channelId:... messageSeq:... sender:... recipient:...` 尾行，仅展开内联 `/skill` 与图片；当存在 `contextRef`（`roomId / roomName / channelId / channelName`）时，在当轮输入附加简短只读参考头（注明用户当前查看的项目与频道信息供按需调 Conflua MCP 使用，绝不修改会话 `cwd`）。
3. **`TerminalHub` 原生流式聚合与轮次自动落库协调器（`DirectStreamCoordinator`）**：
   - 订阅直聊活跃会话的 `TerminalHub` 结构化 `TerminalActivityEvent` 事件流：
     - **轮次追踪**：以 `turn_id` 关联当前进行中的直聊轮次，在内存维护 `DirectActiveTurnSnapshot`（`channelId`, `turnId`, `runtime`, `model`, `content`, `steps[]`, `status: streaming`, `startedAt`）；
     - **实时流推送**：收到 `AssistantDelta`、`AssistantCompleted`、`ReasoningDelta/Completed`、`StepStarted/Finished`、`PlanUpdated` 时实时更新缓冲区，并通过频道 SSE 事件广播轻量直聊流事件（如 `direct_stream_delta`、`direct_stream_step`、`direct_stream_finished`）；同时在直聊频道状态端点返回当前 `activeTurn` 快照，支持页面刷新/手机重连/抽屉↔全屏切换无损续看；
     - **多段文本聚合**：一轮中模型可能在工具调用前后输出多段 `Assistant` 文本，按 `item_id` 顺序无重复拼接（段间规范双换行），以 `AssistantCompleted.text` 或累计 `AssistantDelta` 兜底；
     - **轮次落库（`TurnFinished`）**：
       - `Completed`：原子持久化为一条标准 `Message`（`publisher_id` 为当前隐式 Agent，`meta` 记录 `runtime / model / turnId / turnStatus`），释放进行中快照并广播标准新消息事件（自动驱动搜索、导出、未读与多端同步）；若整轮仅执行工具无任何正文，落库明确状态说明；
       - `Cancelled`（用户中断）：若有已生成正文，落库保留已输出内容并标记 `turnStatus: "cancelled"`；
       - `Failed` / 进程断连兜底：监听运行时断连/错误事件强制收尾进行中轮次并向前端推送失败事件，杜绝永久卡在“生成中”。
4. **直聊 HTTP / SSE 接口、无障碍换 Agent 与 `message_publish` 防重拦截**：
   - 新增直聊专属路由（挂在 `/api/channel/{channel_id}/direct/...` 或统一直聊发送接口）：
     - `GET /api/channel/{channel_id}/direct/state`：返回当前直聊绑定（`runtime / model / reasoningEffort / sessionId / presence`）及正在进行的 `activeTurn` 快照；
     - `POST /api/channel/{channel_id}/direct/message`：接收 `{ publicationId, content, runtime, model?, reasoningEffort?, capabilities?, images?, replyToMessageId?, contextRef? }`：
       1. 校验目标频道归属 `room_kind == "direct"` 且为活跃非归档频道，单频道并发锁防止同时双轮次；
       2. **空频道首次发送**：按 `runtime + model`（省略则套用设置页默认模型与默认推理强度）在 `<user_root>/chats` 下懒创建托管会话并绑定；
       3. **同 Agent 切模型/推理强度**：复用现有活跃会话，若模型或强度有变化先调 `update_session_model`；
       4. **跨 Agent 无障碍切换**（含原 Agent/模型离线或报错不可用）：直接为新 `runtime + model` 创建全新托管会话并更新频道活跃绑定（按需清理旧托管会话，**不迁移上个 Agent 上下文**），同时写入一条 `message_kind = "system_notice"` 的切换提示消息；
       5. 落库用户消息后直接投递至目标会话并启动 `DirectStreamCoordinator` 监听。
     - `POST /api/channel/{channel_id}/direct/interrupt`：中断当前直聊生成轮次；
     - `PATCH /api/channel/{channel_id}/direct/selection`：允许空频道或开聊后预先切换/同步模型与推理强度（同 Agent 即时调用 `update_session_model`）。
   - **防重第二道防线**：在 `crates/conflua-http/src/routes/messages/publish.rs` 中，当目标频道所属项目 `room.is_direct()` 且调用者携带 `X-Conflua-Session-Id` 时，返回明确的防重错误/提示（如 `409 direct_channel_publish_not_needed`），提示模型直聊回复已自动呈现无需调用 `message_publish`，彻底杜绝 Codex 等模型惯性发重。

## Implementation steps / 实施步骤

1. **T01（领域模型、0011 迁移与仓储）与 T02（四端运行时直聊分流与流式协调器）并行**：`T01` 负责 `migrations/` + `conflua-domain` + `conflua-storage`；`T02` 负责 `crates/conflua-runtimes/src/**`，双方按约定好的 `PromptMode` 与 `DirectTurnOutcome` 契约并行开发、文件零冲突。
2. **T03（HTTP / SSE 直聊接口、懒创建/无障碍换 Agent 与防重拦截）**：依赖 T01 与 T02，完成全部直聊路由、SSE 推送、防重拦截与端到端 Mock 运行时集成测试。
3. **T04（独立审查验收与独立提交）**：基于真实 diff 审查 T01–T03，实跑全仓门禁并对照 `A01`–`A07` 产出验证文档，完成意图 2 独立提交。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，前置要求意图 1（`T1`）已独立验收提交；来源频道 `0SQ6VNN8406ZX` `seq: 7, 9, 11, 13`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T20 | `docs/task/20270102-direct-chat-runtime-pipeline/T01-direct-channel-state-storage.md` | 无（待意图 1 提交） | 双库 `0011` 迁移、直聊频道活跃状态仓储、消息扩展字段与升级单测（A01、A05） |
| T02 | T21 | `docs/task/20270102-direct-chat-runtime-pipeline/T02-runtimes-direct-prompt-and-stream-bridge.md` | 无（待意图 1 提交） | 四端 `PromptMode::Direct`、无尾行/`contextRef` 投递与 `TerminalHub` 流式聚合协调器单测（A03、A04、A06） |
| T03 | T25 | `docs/task/20270102-direct-chat-runtime-pipeline/T03-http-direct-chat-sse-and-antidup.md` | T01、T02 | 直聊 HTTP/SSE 接口、免 `@` 懒创建、无障碍换 Agent、中断与本频道 `message_publish` 防重集成测试（A02–A06） |
| T04 | T30 | `docs/task/20270102-direct-chat-runtime-pipeline/T04-verification-and-commit.md` | T03 | 独立 diff 审查、全仓门禁复验、验证报告与意图 2 独立提交（A01–A07） |

- 集成顺序与责任：`(T01 || T02) → T03 → T04`。`T01` 与 `T02` 文件边界完全隔离可并行；合流后由 `T03` 在 `conflua-http` 组装闭环；`T04` 独立验收提交后解锁意图 3。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
  - 全仓：`make check`、`make test`、`git diff --check`
- **提交纪律**：意图 2 独立验收通过后单独执行 `git commit`，再启动意图 3。
