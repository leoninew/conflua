# Intent / 意图：direct-chat-runtime-pipeline

最后修改时间: 2027-01-02 01:15:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - 在普通多 Agent 协作频道中，消息发送必须显式指定接收成员（`@`），运行时被注入「普通文本不可见，必须显式调用 `conflua MCP message_publish` 回复」的系统提示词，并在消息正文尾部拼接 `channelId / messageSeq / sender / recipient` 路由元数据。
  - 在内置默认直聊项目（`roomKind == "direct"`）中，只有用户与当前所选模型 1 对 1 对话，不存在多成员间路由与通信需求：强迫模型调 `message_publish` 既增加调用开销和漏发风险，也缺少 1 对 1 原生流式输出体验；同时用户在发送前不应被强迫手工“添加成员”，在当前 Agent/模型不可用时也应能零障碍切换到其他 Agent 继续对话。
  - 当前 `crates/conflua-runtimes` 已在 `TerminalHub` 中为 Codex、Antigravity、Grok、Claude 四家运行时统一归一化出 `TerminalActivityEvent`（`TurnStarted`、`Reasoning*`、`Step*`、`AssistantDelta`、`AssistantCompleted`、`TurnFinished`、`Error`），具备直接承接原生输出与自动落库的坚实基础。
- **目标**：
  - 作为系列变更的 **第 2 个独立意图（直聊后端运行时与消息引擎）**，在意图 1（`20270102-default-direct-room-and-mcp-tasks`）底座之上：
    1. 实现直聊频道的无 `@` 消息发送接口，支持按用户所选 `runtime + model + reasoningEffort` 懒创建并绑定该频道唯一隐式托管会话；
    2. 支持同一 Agent 内平滑切换模型/推理强度，并支持**无障碍切换到另一个 Agent**（为新 Agent 创建新会话，不负责迁移上个 Agent 的隐藏上下文，并记录清晰切换事件）；
    3. 四家运行时支持直聊模式分流：保留完整 `conflua` MCP 注入，去除强制 `message_publish` 协作提示词与路由尾行元数据，同时在直聊频道层拦截本频道的 `message_publish` 防止重复回复；
    4. 基于 `TerminalActivityEvent` 实现**实时流式事件推送（含重连回放进行中轮次）+ 轮次结束自动持久化为标准频道消息**，并支持随时中断生成与附带可选只读上下文引用（`contextRef`）。

## Scope / 范围

- **纳入本轮范围**：
  1. **直聊频道会话状态与双库正向迁移（`0011_direct_chat_channel_state`，SQLite + PostgreSQL 对称）**：
     - 持久化直聊频道当前活跃绑定状态（如当前 `runtime`、`model`、`reasoning_effort`、隐式托管成员/会话绑定信息及直聊回复消息携带的模型元数据），支持服务重启后恢复对话目标与历史消息发送者身份展示；
     - 为直聊频道维护对用户透明的隐式绑定模型（使现有 `Message` 外键、`TerminalHub` 活动查看、会话休眠/恢复与中断机制无缝复用，而不在业务语义上要求用户管理成员）。
  2. **直聊发送、懒创建与无障碍切换 Agent 的 HTTP 接口**：
     - 针对 `roomKind == "direct"` 的活跃频道提供直聊发送能力（接受正文、图片、`capabilities`/skills、所选 `runtime`、`model`、`reasoningEffort`，以及可选的只读上下文引用 `contextRef: { roomId, roomName, channelId, channelName }` 供后续管家抽屉复用，无需传入 `mentionedMemberIds`）；
     - **首次懒创建**：当该直聊频道尚无活跃托管会话时，按所选 `runtime` + `model`（缺省回退设置页默认模型与默认推理强度）在 `<user_root>/chats` 下自动创建并绑定托管会话后直接投递；
     - **同 Agent 切模型/推理强度**：直接调用现有运行时会话模型更新（`update_session_model`）保留完整上下文；
     - **跨 Agent 无障碍切换**：当用户选定的 `runtime` 与当前活跃会话不一致（包括原 Agent/模型离线或报错不可用）时，不阻拦切换；后台按新 `runtime` + `model` 创建全新托管会话并更新该频道活跃绑定（按需清理/解绑原会话，不尝试迁移旧上下文），并在频道时间线记录一条轻量系统切换标记（用于前端提示“已切换至新 Agent · 新上下文”）；
     - 提供直聊频道的当前运行状态查询、实时中断（`interrupt`）与会话休眠/恢复接口；普通项目频道严格保持原有 `@` 成员校验与投递链路不变。
  3. **四家运行时（Codex / Antigravity / Grok / Claude）直聊模式分流**：
     - 扩展会话创建与投递模式标记（如 `PromptMode::Collaboration | PromptMode::Direct`）：
       - **MCP 保持完整**：直聊会话照常注入 `conflua` MCP（具备跨项目 `room_*`、`channel_*`、`member_*`、`session_*`、`task_*`、`message_list/get`、`preferences_*` 全部能力）；
       - **系统提示词分流**：Antigravity（`systemPrompt.append`）、Grok（`_meta.rules`）、Claude（`--append-system-prompt`）与 Codex 投递上下文均切换为直聊提示词——明确告知模型直接输出正文回答用户即可，无需且不要调用 `message_publish` 向当前直聊频道发消息；
       - **输入格式干净**：直聊投递正文不附加 `channelId:... messageSeq:... sender:... recipient:...` 协作尾行；仅正常展开图片与 `/skill`；若请求携带 `contextRef`，在发给模型的当轮输入前/后附带一段简短只读参考头（注明用户当前正在查看的项目名/ID 与频道名/ID，便于按需调用 Conflua MCP 操作，绝不改变会话 `cwd`）；
       - **防重兜底**：后端 `message_publish` 对来自直聊模式会话且目标为当前直聊频道的调用返回清晰拒绝/提示（避免 Codex 等模型受 MCP 全局指令惯性影响导致单轮输出重复两条消息），但不影响其查看其他频道或管理其他项目资源。
  4. **原生流式桥接与轮次自动落库**：
     - 后端直聊协调器订阅直聊会话的 `TerminalHub` 事件流：
       - **流式阶段**：通过频道事件流（SSE）实时转发当前直聊轮次的 `AssistantDelta`、折叠步骤摘要（`Reasoning*` / `StepStarted` / `StepFinished` / `PlanUpdated`）及生成状态；同时在频道快照或直聊状态端点暴露当前进行中轮次的已累积缓冲区，确保刷新页面、切换手机端或抽屉 ↔ 全屏切换时可无缝回放正在生成的内容；
       - **落库阶段（`TurnFinished`）**：
         - `Completed`：将本轮累积的助手正文自动持久化为一条标准 `Message`（记录所用 `runtime` / `model` 标识，触发频道事件广播与未读提示）；若整轮仅调用工具而无任何文本输出，落盘简明状态提示避免用户无反馈；
         - `Cancelled`（用户中断）：若已有部分输出，持久化已生成正文并标记已中止；无输出时记录已中断状态；
         - `Failed` / 进程异常断开：向前端推送明确错误并允许用户重试或无缝切换其他 Agent；
       - **队列串行与并发保护**：单直聊频道同一时刻保护轮次状态一致，防止并发发送导致两条流式回复交叉错乱。
- **明确不纳入本轮范围（留待后续意图独立交付）**：
  - 不在本意图开发直聊工作台 UI、时间线流式卡片组件或扩展 `RoomModelPicker` 前端交互（见意图 3：`20270102-direct-chat-workspace-ui`）；
  - 不在本意图开发任意项目右上角「管家/助手」抽屉（见意图 4：`20270102-global-assistant-drawer`）；
  - 不承诺跨 Agent 上下文自动迁移或历史摘要注入。

## Acceptance criteria / 验收标准

- **A01（双库 0011 迁移与存量兼容）**：SQLite 与 PostgreSQL 均支持从 `0010` 无损升级至 `0011`，普通项目频道及存量消息零影响。
- **A02（免 `@` 懒创建直聊与 Conflua MCP 全能力）**：向 `roomKind == "direct"` 的空频道发送首条消息时，无需提前添加成员或传 `mentionedMemberIds`，后端自动按所选 `runtime + model + reasoningEffort` 在 `<user_root>/chats` 下懒创建托管会话并注入完整 `conflua` MCP；模型可直接调用 `room_list`、`channel_create`、`task_list/create` 等 MCP 工具。
- **A03（无需 `message_publish` 的原生流式输出与自动落库）**：Codex / Antigravity / Grok / Claude 四家运行时在直聊模式下均不强制要求 `message_publish`；生成过程中 SSE 实时推送正文增量与思考/工具步骤事件（支持重连/快照回放进行中内容）；`TurnFinished` 后自动落库为标准频道消息，支持消息列表、搜索、导出与跨端同步。
- **A04（防重复回复双保险）**：直聊模式会话下发直聊提示词且不拼协作路由尾行；即使模型惯性调用 `message_publish` 发往当前直聊频道，后端也会拦截防重并给出清晰提示，单轮对话绝不出现两条重复助手消息。
- **A05（切模型保留上下文 & 跨 Agent 无障碍切换）**：同一 Agent 下切换模型/推理强度后继续保留当前会话上下文；切换到另一个 Agent（含当前 Agent/模型不可用时）无阻拦地创建新会话并切换频道活跃绑定，保留全部历史消息并写入清晰的新上下文切换标记。
- **A06（中断、异常与 `contextRef` 透传）**：生成中调用中断接口可中止底层轮次并妥善处理已输出内容；携带 `contextRef` 发送时，模型输入包含当前参考项目/频道名称与 ID，且不改变 `<user_root>/chats` 工作目录。
- **A07（普通项目零回归与全仓门禁通过）**：普通 `roomKind == "project"` 项目的 `@` 路由、协作提示词、路由尾行元数据与 `message_publish` 投递链路 100% 零回归；`make check`、`make test` 与 `git diff --check` 全绿，验收后独立提交。

## Workload and decomposition / 工作量与拆分

- 前置依赖：意图 1（`20270102-default-direct-room-and-mcp-tasks`）已验收提交。
- 本意图聚焦纯后端与协议层，按零冲突文件边界拆分为 **4 个子任务（`T01`–`T04`）**，详见总计划 `docs/plan/20270102-direct-chat-runtime-pipeline.md`：
  - `T01`（频道 `T20`，与 `T02` 并行）：领域模型、双库 `0011` 迁移与直聊频道会话仓储（`conflua-domain` + `conflua-storage` + `migrations/`）；
  - `T02`（频道 `T21`，与 `T01` 并行）：四端运行时直聊提示词/无尾行投递分流与 `TerminalHub` 轮次流式聚合/落库协调器（`conflua-runtimes`）；
  - `T03`（频道 `T25`，依赖 `T01`、`T02`）：直聊 HTTP / SSE 接口、懒创建/无障碍切 Agent、`message_publish` 防重拦截与全链路集成测试（`conflua-http`）；
  - `T04`（频道 `T30`，依赖 `T03`）：独立 diff 审查、全仓门禁验收与独立提交。
- 完成后独立验收并提交，为意图 3 前端直聊工作台提供稳定、经实测验证的后端契约。

## Questions and decisions / 未决问题与决定

全部关键口径已在频道 `0SQ6VNN8406ZX`（`0101`）与用户确认：

- **D01（取消 `message_publish` 依赖，`seq: 7`）**：直聊模式没有多成员间沟通需求，不要求模型调用 `message_publish`，改为直接基于四家运行时统一的原生输出流式呈现并在轮次结束后落库。
- **D02（无障碍切换 Agent 且不迁移上下文，`seq: 9`）**：同一 Agent 内切模型/推理强度保留上下文；切换另一个 Agent（尤其在当前 Agent+模型不可用时）不设障碍，Conflua 明确不负责将上个 Agent 的上下文带进下个 Agent，而是开启新会话并给出清晰提示。
- **D03（提前预留 `contextRef` 契约，`seq: 11`）**：直聊发送接口支持可选只读 `contextRef`（项目/频道名称与 ID），为意图 4 管家抽屉的“关联当前项目/频道”能力零返工提供后端支持。

## Risks and review / 风险与审查记录

- **风险**：
  1. **单轮多次文本段聚合（工具调用前后各有一段文字）**：模型常先输出一段过渡说明 → 调 MCP/工具 → 输出最终总结；聚合策略须按同一 `turn_id` 有序拼接非空 `AssistantCompleted`（或 `AssistantDelta` 累积）段落（避免漏字或重复拼接同一 `item_id`），在四家运行时的事件顺序差异上做好单元测试覆盖。
  2. **Codex 共享 daemon 与 MCP 全局指令冲突**：Codex 共享 daemon 可能缓存全局 MCP instructions 或用户已装 `conflua` skill；除提示词明确引导外，后端对当前直聊频道的 `message_publish` 硬拦截是必备的第二道防线。
  3. **进程意外退出与服务重启**：托管进程异常崩溃未发射 `TurnFinished` 时，协调器须监听会话断开/错误事件及时收尾流式态，避免前端永远停留在“正在生成中”。
- **授权来源**：频道 `0SQ6VNN8406ZX` `seq: 7`、`seq: 9`、`seq: 11`。
