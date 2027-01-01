# Task / 子任务 T03：http-direct-chat-sse-and-antidup

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
