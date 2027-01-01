# Task / 子任务 T02：runtimes-direct-prompt-and-stream-bridge

最后修改时间: 2027-01-02 01:15:00

## Review status / 审查状态

Accepted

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

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基线 `develop @ 284b564e`；严格隔离在 `crates/conflua-runtimes/src/**` 与本任务文档，未触碰 `conflua-domain`、`conflua-storage`、`conflua-http`、`migrations/`、`src/`，未执行 `git commit`。
- 实际变更与偏差：
  1. `crates/conflua-runtimes/src/traits.rs`：
     - 新增 `CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND`、`PromptMode { Collaboration, Direct }`（`Default = Collaboration`，提供 `as_str()` / `is_direct()` / `system_prompt_append()`）与 `SessionCreateOptions { prompt_mode }`（提供 `direct()` / `collaboration()` 构造）。
     - `DeliveryRequest` 派生 `Default`，新增 `#[serde(default)] prompt_mode: PromptMode` 与 `#[serde(default, skip_serializing_if = "Option::is_none")] direct_context_header: Option<String>`。
     - `render_text_with_skill_prefix`：`PromptMode::Direct` 省略 `channelId/messageSeq/sender/recipient` 尾行、保留内联 skill 展开，并在存在非空 `direct_context_header` 时以双换行规范前置（不改动 `workspace_path` / `cwd`）；`PromptMode::Collaboration` 保持原输出逐字符不变。
  2. 四端运行时透传（保留原方法签名默认 `Collaboration` 零回归，并在两种模式下均完整注入 `conflua` MCP）：
     - `acp/adapter/{mod,session,worker}.rs`（Antigravity `systemPrompt.append` & Grok `_meta.rules`）：新增 `create_session_with_options`、`resume_session_info_with_options`、`remember_session_prompt_mode` / `prompt_mode_for_session`；`open_worker_locked` 按 `prompt_mode.system_prompt_append()` 注入提示词且保留完整 `build_conflua_mcp_server(...)`；`deliver` 自动沿用会话 `Direct` 模式或请求上的 `Direct` 模式。
     - `claude/{mod,session,driver}.rs`：新增 `build_claude_cli_args_with_mode`、`ManagedClaudeSession::start_with_mode`、`ClaudeRuntimeAdapter::{create_session_with_options, resume_session_with_options, ensure_worker_with_mode, remember_session_prompt_mode, prompt_mode_for_session}`；`Direct` 模式将 `--append-system-prompt` 切换为 `CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND` 并保留完整 `--mcp-config`。
     - `codex/adapter/{mod,session,resume,trait_impl}.rs`：新增 `create_session_with_options`、`resume_thread_structured_with_options`、`remember_session_prompt_mode` / `prompt_mode_for_session`；为避免未验证 RPC 字段被拒，在 `enqueue_or_steer` 投递层按会话记录的 `Direct` 模式于首轮成功提交前注入 `<conflua-direct-mode>` 包裹的 `CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND`，后续轮次不重复注入且全轮次不拼协作尾行。
     - `manager/{mod,config,lifecycle}.rs`：新增 `create_session_with_options`、`resume_session_detailed_with_options`、`remember_session_prompt_mode` / `prompt_mode_for_session`，并在 `deliver` 中统一解析/透传 `PromptMode::Direct`。
  3. `crates/conflua-runtimes/src/terminal/{hub,direct_bridge,mod}.rs`：
     - `TerminalHub::latest_event_seq(&self, session_id: &str) -> u64`（无订阅槽开销读取游标）。
     - 新增 `DirectTurnStatus`、`DirectStepKind`、`DirectStepStatus`、`DirectStepSummary`、`DirectActiveTurnSnapshot`、`DirectTurnCompletion`、`DirectStreamEvent`、`DirectTurnStart`、`ApplyOutcome`、`DirectTurnAggregator` 与 `DirectStreamBridge`（均自 `conflua_runtimes::terminal` 再导出）。
     - `DirectTurnAggregator` 按 `item_id` 顺序无重复聚合多段 `Assistant` 正文（段间规范双换行，兼容先 `AssistantDelta` 后 `AssistantCompleted { text: None | Some(_) }`、仅 `AssistantCompleted`、仅 `AssistantDelta` 及重复 `AssistantCompleted`），追踪 `Reasoning*`、`StepStarted/OutputDelta/Finished`（含 `conflua_summary`）、`PlanUpdated`，忽略 `Error { will_retry: Some(true) }`，在 `TurnFinished`、非重试 `Error`、取消与断连时幂等产出 `DirectTurnCompletion` 并保留已输出正文。
     - `DirectStreamBridge` 提供 `capture_session_cursor`、`active_snapshot`、`active_channel_ids`、`start_turn`、`cancel_channel`、`finish_channel_disconnected`、`finish_session_disconnected`；同频道新轮次会确定性取消被取代旧轮次，监听到 `hub` 关闭（`None`）时自动收尾为 `Failed`，且全部回调均在内部锁外执行并保证至多触发一次 `on_complete`。
  4. 测试补齐与适配：更新 `conflua-runtimes` 内部 6 处 `DeliveryRequest` 构造字面量，并新增直聊渲染/serde 默认值、Claude CLI 参数分流、Antigravity/Grok ACP 直聊与协作对照、Codex 首轮直聊提示与无尾行对照、多段正文聚合去重、中断保留内容与断连/关流兜底单测。
  5. 给 T03 的兼容提示：因 `DeliveryRequest` 新增了 `prompt_mode` 与 `direct_context_header` 字段，`crates/conflua-http/src/runtime_adapter/delivery.rs:619` 在 T03 接入时需补齐这两个字段（或 `..Default::default()`）。
- 检查结果：
  - `cargo test -p conflua-runtimes --locked`：`test result: ok. 129 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`（doc-tests：`0 passed; 0 failed`）
  - `cargo clippy -p conflua-runtimes --all-targets -- -D warnings`：通过，0 警告
  - `cargo fmt -p conflua-runtimes` 后复跑 `cargo fmt --all --check && git diff --check crates/conflua-runtimes/`：通过
- 风险与阻塞：无（待 T03 在 `conflua-http` 补齐 `DeliveryRequest` 新字段并接入 `DirectStreamBridge` 与 `create_session_with_options`）。
