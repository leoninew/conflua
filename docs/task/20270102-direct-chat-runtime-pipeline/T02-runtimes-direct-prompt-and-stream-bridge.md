# Task / 子任务 T02：runtimes-direct-prompt-and-stream-bridge

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-runtime-pipeline.md`、`docs/plan/20270102-direct-chat-runtime-pipeline.md`（Rev 1，对应频道任务 `T21`，父任务 `T2`）
- **交付目标与验收**：在 Codex / Antigravity / Grok / Claude 四家运行时落地直聊模式分流（保留全量 Conflua MCP、切换直聊提示词、去除路由尾行、支持只读 `contextRef` 参考头），并实现基于 `TerminalHub` 的轮次流式聚合、进行中状态快照缓冲与中断/断连兜底协调器，满足验收 `A03`、`A04`、`A06` 运行时侧要求。
- **可写范围与前置依赖**：
  - 前置依赖：意图 1（`T1`）验收提交；与本意图 `T01`（`conflua-storage`）完全隔离可并行
  - 建议角色：后端（Rust 运行时）
  - 可写文件边界：
    - `crates/conflua-runtimes/src/**`
- **实施步骤与检查入口**：
  1. 在 `crates/conflua-runtimes/src/traits.rs` 定义 `PromptMode { Collaboration, Direct }` 与 `CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND`；扩展 `DeliveryRequest` 支持 `prompt_mode` 与可选 `direct_context_header`，使 `Direct` 模式渲染不拼接 `channelId/messageSeq/sender/recipient` 协作尾行并按需附加只读 `contextRef` 参考头。
  2. 在 `acp/`（Antigravity、Grok）、`claude/`、`codex/` 与 `manager/` 透传 `PromptMode`：
     - `Direct` 模式下仍完整注入 `build_conflua_mcp_server(...)`；
     - 系统提示词改为直聊提示词（明确告知直接输出正文回复、勿调用 `message_publish` 向本频道重复发消息）；
     - `Collaboration` 模式 100% 保持原行为不变。
  3. 新增 `DirectStreamBridge` / 聚合状态机（消费 `TerminalHub` 订阅事件）：
     - 追踪单轮 `turn_id` 的 `AssistantDelta` / `AssistantCompleted`（按 `item_id` 顺序去重拼接多段正文）、`Reasoning*`、`StepStarted/Finished`（含 `conflua_summary`）与 `PlanUpdated`；
     - 暴露只读进行中快照（供重连/刷新回放）与增量广播回调；
     - 在 `TurnFinished`（`Completed / Cancelled / Failed`）及会话异常断开/错误时发出确定性 `DirectTurnCompletion` 回调供上层自动落库，防止永不结束。
  4. 为四家运行时直聊渲染/提示词分流、多段文本聚合、中断保留已输出正文与异常断连兜底补齐单元测试。
  5. 必跑检查：`cargo test -p conflua-runtimes --locked`、`cargo clippy -p conflua-runtimes --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
