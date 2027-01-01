# Task / 子任务 T03：http-direct-chat-sse-and-antidup

最后修改时间: 2027-01-02 01:15:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-runtime-pipeline.md`、`docs/plan/20270102-direct-chat-runtime-pipeline.md`（Rev 1，对应频道任务 `T25`，父任务 `T2`）
- **交付目标与验收**：在 `conflua-http` 组装完整直聊 HTTP/SSE 链路——免 `@` 发送、空频道懒创建、同 Agent 切模型保留上下文、跨 Agent 无障碍切换（不迁移上下文 + 写切换提示）、实时流式推送与快照回放、一键中断、`TurnFinished` 自动落库以及直聊频道 `message_publish` 防重拦截，满足验收 `A02`–`A06`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（频道 `T20`）、`T02`（频道 `T21`）
  - 建议角色：后端（Rust HTTP）
  - 可写文件边界：
    - `crates/conflua-http/src/**`
    - `crates/conflua-http/tests/**`
- **实施步骤与检查入口**：
  1. 在 `runtime_adapter/` 扩展直聊会话创建/切换与 `DirectStreamCoordinator` 管理（维护按 `channel_id` 索引的进行中轮次快照与落库回调），服务退出或频道清空/删除时妥善清理订阅。
  2. 新增直聊 HTTP 路由：
     - `GET /api/channel/{channel_id}/direct/state`：返回当前绑定（`runtime/model/reasoningEffort/sessionId/presence`）及进行中 `activeTurn` 快照；
     - `POST /api/channel/{channel_id}/direct/message`：校验 `room.is_direct()` 与活跃非归档频道、单频道轮次并发保护；处理首条懒创建、同 Agent 切模型/强度、跨 Agent 无障碍新建会话并写入 `system_notice` 切换消息；透传可选 `contextRef` 至 `Direct` 投递；
     - `PATCH /api/channel/{channel_id}/direct/selection` 与 `POST /api/channel/{channel_id}/direct/interrupt`。
  3. 打通频道事件流（SSE `events_ws.rs`），实时广播 `direct_stream_delta` / `direct_stream_step` / `direct_stream_finished`；轮次结束回调将助手正文原子持久化为标准消息并广播既有消息事件（驱动未读与跨端同步）。
  4. 在 `routes/messages/publish.rs` 中，当目标频道属 `room.is_direct()` 且调用者带 `X-Conflua-Session-Id` 时拦截并返回明确防重提示（`409 direct_channel_publish_not_needed`），不影响跨项目调用其他 MCP 工具。
  5. 编写端到端 HTTP/SSE 集成测试：覆盖免 `@` 懒创建、流式增量+重连回放+落库、同 Agent 切模型、跨 Agent 无障碍切换（含原会话不可用场景）、中断、`contextRef` 透传、本频道 `message_publish` 防重拦截及普通项目零回归。
  6. 必跑检查：`cargo test -p conflua-http --locked`、`cargo clippy --workspace --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基于合流后的 T01 + T02 工作区（未改动 `src/`，未执行 `git commit`）
- 实际变更与偏差：
  - `crates/conflua-http/src/runtime_adapter/delivery.rs`：既有 `DeliveryRequest` 构造点补齐 `prompt_mode: PromptMode::Collaboration, direct_context_header: None`，保持普通项目零回归。
  - `crates/conflua-http/src/ports.rs` 与 `crates/conflua-http/src/runtime_adapter/port.rs`：扩展 `RuntimeAdapterPort` 与 `LiveRuntimeAdapter` 支持 `remember_session_prompt_mode`、`create_direct_session`（`SessionCreateOptions::direct()`）、`resume_direct_session`（`SessionCreateOptions::direct()`）及 `deliver_direct`。
  - `crates/conflua-http/src/direct_stream.rs`（并挂在 `AppState::direct_streams`）：封装 `DirectStreamCoordinator`（包裹 `DirectStreamBridge`），提供单频道异步锁、重连无缺口 `activeTurn` 快照（含 `finishing` 落库窗口期）、频道 epoch 守卫（防清空/删除频道后旧轮次异步回写脏消息）、`direct_stream_{started,delta,step,finished}` 广播与 `TurnFinished` 原子落库（`Completed` 无正文回退明文说明、`Cancelled` 有部分正文则带 `turnStatus: "cancelled"` 落库、`Failed` 推送错误并清快照）。
  - `crates/conflua-http/src/routes/direct.rs`（在 `routes/mod.rs`、`lib.rs` 挂载）：新增 5 条直聊 HTTP / SSE 路由：
    - `GET /api/channel/{channel_id}/direct/state`
    - `GET /api/channel/{channel_id}/direct/stream`（SSE：订阅先于快照读取，首帧推送 `event: direct_state`，随后推送 `direct_stream_{started,delta,step,finished}`）
    - `POST /api/channel/{channel_id}/direct/message`（免 `@`、`409 direct_turn_in_progress` 并发保护、首条懒创建、同 Agent 切模型/强度保留会话、跨 Agent 无障碍新建会话+尽力关闭旧会话不阻塞+写入 `system_notice`、`contextRef` 只读参考头透传不改 `cwd`）
    - `PATCH /api/channel/{channel_id}/direct/selection`
    - `POST /api/channel/{channel_id}/direct/interrupt`
  - `crates/conflua-http/src/routes/rooms/events_ws.rs`：频道 WebSocket `/event/stream` 同步转发当前频道 `direct_stream_*` 事件。
  - `crates/conflua-http/src/routes/rooms/channels.rs`：`delete_channel` 与 `channel_clear` 调用 `state.direct_streams.invalidate_channel`（清空时同步清理 `direct_channel_state`）。
  - `crates/conflua-http/src/routes/messages/publish.rs`：防重第二道防线——当目标频道属 `room.is_direct()` 且携带非空 `X-Conflua-Session-Id` 时返回 `409 direct_channel_publish_not_needed`。
  - `crates/conflua-http/tests/direct_chat_pipeline.rs`：新增完整端到端 Mock 运行时集成测试，覆盖普通项目拒调直聊接口、空频道状态、免 `@` 首条懒创建 + `contextRef` 透传不改 `cwd`、并发 `409 direct_turn_in_progress`、WS/SSE 实时增量+重连 `activeTurn` 快照回放+`TurnFinished` 自动落库、本直聊频道 `message_publish` 防重拦截、同 Agent 切模型复用会话、跨 Agent 无障碍切换（旧会话 `close` 失败不阻塞）+ `system_notice` 保留历史、一键中断保留部分正文、仅工具调用无正文兜底落库、普通项目零回归与清空中途轮次 epoch 拦截。
- 检查结果：
  - `cargo test -p conflua-http --locked`：通过（unit 82、`direct_chat_pipeline` 1、`external_session_and_guards` 2、`http_boundaries_and_static` 5、`protocol_and_lifecycle` 6；0 failed）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo fmt --all --check`：通过
  - `git diff --check`：通过
- 风险与阻塞：无
