# Plan / 计划：member-activity-drawer

最后修改时间: 2026-12-15 21:31:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261215-member-activity-drawer.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`
- 仓库基线：`8b5c02f`（工作区 `D:/SourceCodes/mywork/conflua-1215`）

## Technical decisions / 技术设计与决策

### 1. 冻结的统一结构化事件模型与 WebSocket 线协议（前后端并行契约）

- **端点与兼容性**：
  - 复用既有路由 `WS /api/channel/{channel_id}/member/{member_id}/terminal/stream`，无需改动 `infrastructure/remote_access/peer_proxy.py` 的 `_STREAM_PATH` 白名单（`peer_proxy.py` 与 `resolveTargetWsUrl` 均原生透传查询参数并保留 `device` 参数）。
  - 查询参数 `format: Literal["events", "ansi"] = "ansi"`：
    - 缺省或 `format=ansi`：保持向后兼容，发送 `{"type": "ready", "protocol": "ansi", "runtime": ..., "sessionId": ..., "hasHistory": ...}`，随后以 Binary Frame 推送由结构化事件即时渲染的 ANSI 字节流；
    - `format=events`（新版前端默认使用）：发送 `{"type": "ready", "protocol": "events", "runtime": ..., "sessionId": ..., "hasHistory": ...}`，随后按以下 Text JSON 帧推送：
      - 历史快照帧（缓冲非空时）：`{"type": "snapshot", "events": [TerminalActivityEvent, ...]}`（如单批序列化超 `256 KiB` 自动分片发送多个 `snapshot` 帧，避免大单帧拥塞）；
      - 实时增量帧：`{"type": "event", "event": TerminalActivityEvent}`；
      - 既有控制帧保持不变：`{"type": "error", "code": ..., "message": ...}`、`{"type": "ping", "nonce": ...}` ↔ `{"type": "pong", "nonce": ...}`。
  - **跨版本优雅降级**：若新版前端连接旧版远端设备，旧服务端忽略 `?format=events` 并返回不含 `protocol: "events"` 的 `ready` 帧及 Binary ANSI 帧；前端据此自动切入只读 `xterm.js` 兼容模式。

- **统一事件信封（`TerminalActivityEvent`，camelCase JSON）**：
  - 公共字段：`seq: number`（会话内单调递增，从 `1` 起，由 `SessionTerminalHub` 分配）、`ts: string`（ISO-8601 UTC，如 `2026-12-15T12:30:00.123Z`）、`type: string`。
  - 事件联合类型（全部 11 种，覆盖 Codex / Antigravity / Grok / Claude）：
    1. `turn_started`：`{ seq, ts, type: "turn_started", turnId, prompt?, hasImages? }`（`prompt` 截断上限 `16 KiB`）
    2. `turn_finished`：`{ seq, ts, type: "turn_finished", turnId, status: "completed" | "cancelled" | "failed", error?, durationMs? }`
    3. `reasoning_delta`：`{ seq, ts, type: "reasoning_delta", turnId, itemId, delta }`
    4. `reasoning_completed`：`{ seq, ts, type: "reasoning_completed", turnId, itemId, text? }`
    5. `step_started`：`{ seq, ts, type: "step_started", turnId, itemId, kind: "command" | "file_change" | "mcp" | "tool" | "web_search", title, server?, tool?, input?, confluaSummary? }`
    6. `step_output_delta`：`{ seq, ts, type: "step_output_delta", turnId, itemId, stream: "output" | "progress", delta, truncated? }`
    7. `step_finished`：`{ seq, ts, type: "step_finished", turnId, itemId, kind, status: "completed" | "failed", exitCode?, durationMs?, output?, truncated?, error?, files?, confluaSummary? }`
       - `files` 每项：`{ path: string, action: "add" | "update" | "delete" | "rename" | "other", diff?: string }`（单步最多 `128` 文件，总 diff 字节上限 `16 KiB`）
    8. `plan_updated`：`{ seq, ts, type: "plan_updated", turnId, entries: [{ text: string, status: "pending" | "in_progress" | "completed" }] }`（最多 `128` 项）
    9. `assistant_delta`：`{ seq, ts, type: "assistant_delta", turnId, itemId, delta }`
    10. `assistant_completed`：`{ seq, ts, type: "assistant_completed", turnId, itemId, text? }`
    11. `error`：`{ seq, ts, type: "error", turnId?, message, willRetry? }`
  - **字段容量与安全边界**：
    - 后端统一去除危险终端控制字符（保留合法换行 `\n` 与可见字符）；
    - 单步骤 `input` JSON 序列化上限 `8 KiB`、单步骤流式/聚合 `output` 上限 `16 KiB`（截断时置 `truncated: true`）；
    - `SessionTerminalHub` 单会话环形缓冲总预算沿用 `MAX_SESSION_BYTES = 512 * 1024`（按事件 JSON UTF-8 字节计数，超限时从头部逐条淘汰旧事件），全局 `MAX_SESSIONS = 64` LRU，单订阅者队列 `SUBSCRIBER_QUEUE_SIZE = 256`（满队丢旧保新）。

### 2. Conflua MCP 语义化摘要器（`src/conflua/infrastructure/terminal/conflua_mcp.py`）

- **跨四运行时识别规则**：
  - 命中以下任一条件即视为 Conflua MCP 调用并解析规范工具名 `tool`：
    - Codex：`server == "conflua"`，取 `tool`；
    - Claude：`name.startswith("mcp__conflua__")`，剥离前缀取工具名；
    - ACP（Antigravity / Grok）：标题匹配 `conflua.<tool>`、`conflua:<tool>`、`mcp__conflua__<tool>`、`MCP Tool <known_tool>`，或结果 JSON 含 Conflua 响应特征（`requestId` 前缀 `req_` + `data`/`error`）且工具名命中已知 Conflua MCP 工具集。
- **结构化摘要载荷（`ConfluaMcpSummary`）**：
  - `{ tool: string, category: "message" | "task" | "member" | "channel" | "room" | "context" | "queue" | "capability" | "preferences" | "other", actionKey: string, fields: Record<string, string | number | boolean> }`
  - 不在后端硬编码中文文案，而由前端 `confluaMcpSummary.ts` 按当前语言（`zh-CN` / `en`）渲染。
  - 专项提取规则覆盖：
    - `message_publish`：`seq`、`recipientCount`、`preview`（正文首行截断 80 字）、`replyToSeq`；
    - `message_get` / `message_publication_get`：`seq`、`status`；
    - `member_context` / `message_list`：`count`、`keyword`；
    - `member_catalog` / `member_tree`：`memberCount`、`channelName`；
    - `task_create` / `task_update` / `task_delete` / `task_get` / `task_list`：`taskSeq`、`title`、`status`、`count`；
    - `member_add` / `member_update` / `member_remove` / `member_interrupt` / `member_resume` / `member_bind` / `member_unbind`：`memberName`、`runtime`；
    - `channel_create` / `channel_update` / `channel_archive` / `channel_unarchive` / `channel_list` / `channel_skills`：`channelName`、`count`；
    - `queue_list` / `queue_clear` / `queue_delete`：`count`；
    - `image_upload`：`filename`；
    - 其他 Conflua MCP 工具：通用 `actionKey: "generic"`（带 `tool` 与失败时的 `errorMessage`）。

### 3. 四大运行时结构化归一化策略（`T02`）

- **Codex（`src/conflua/infrastructure/codex/terminal.py`）**：
  - 改造 `CodexEventNormalizer` + `CodexTerminalBridge`：
    - `turn/started` → 记录活跃 `turnId` 并产出 `turn_started`；紧随的 `item/started(userMessage)` 若发生在当前轮首条，可补充/产出带 `prompt` 的 `turn_started`（避免空壳重复轮次）；
    - `item/started` / `item/completed` / 全部 `*Delta` / `turn/plan/updated` / `item/mcpToolCall/progress` / `error` / `turn/completed` 全部映射为统一事件；
    - `fileChange` 提取每个 `change` 的 `path`、`kind`（规范化为 `add`/`update`/`delete`/`rename`/`other`）与可选 `diff`；
    - `mcpToolCall` 提取 `server`、`tool`、`arguments`、`result`（解包 MCP `content[].text` JSON）与 `error`，命中 Conflua 时生成 `confluaSummary`；
    - `format_turns(turns)` 保留空缓冲最近 3 轮历史回填，直接输出同一套结构化事件序列写入 `hub.seed_events_if_empty(...)`。
- **Antigravity & Grok Build（`src/conflua/infrastructure/acp/terminal.py`）**：
  - 改造 `AcpEventNormalizer`：
    - 维护会话级 `turnId`、当前开放流块（`reasoning` / `assistant` 及各自 `itemId`）以及活跃 `toolCallId -> { kind, title, server, tool, input }` 缓存（防内存泄漏，按轮次清理）；
    - 当流从 `agent_thought_chunk` 切到 `agent_message_chunk`、`tool_call` 或 `prompt_finished` 时自动补发 `reasoning_completed`（确保前端“清爽概览”在思考结束瞬间自动收起）；
    - `tool_call` 使用 `toolCallId` 作为 `itemId`，映射 ACP `kind`（`execute` → `command`、`edit` → `file_change`、`search` → `web_search`/`tool`、MCP 标题 → `mcp`），提取 `rawInput` 与初始 `confluaSummary`；
    - `tool_call_update` 按相同 `toolCallId` 关联：进行中带增量内容发 `step_output_delta`，`completed`/`failed` 发 `step_finished`，解析 `rawOutput`、`content` 文本块与 `diff` 块（由 `oldText`/`newText` 构造紧凑 unified diff 预览，上限 `16 KiB`），并结合入参与出参生成最终 `confluaSummary`。
- **Claude Code（`src/conflua/infrastructure/claude/terminal.py`）**：
  - 改造 `ClaudeEventNormalizer`：
    - `prompt_submitted` → `turn_started`；
    - `stream_event`：跟踪当前 block `index -> { type, itemId }`，`thinking_delta` → `reasoning_delta`，`text_delta` → `assistant_delta`，`content_block_stop` → 对思考/正文分别发 `reasoning_completed` / `assistant_completed`；
    - `assistant`：遍历 `message.content` 中的 `tool_use`（含 `id`, `name`, `input`），按 `tool_use.id` 去重并发出 `step_started`（分类：`Bash` → `command` 取 `input.command`；`Edit`/`MultiEdit`/`Write`/`NotebookEdit` → `file_change` 取 `input.file_path`；`WebSearch`/`WebFetch` → `web_search`；`mcp__<server>__<tool>` → `mcp` 并对 `conflua` 生成 `confluaSummary`；其余如 `Read`/`Glob`/`Grep`/`Agent` → `tool`）；
    - `user`：遍历 `message.content` 中的 `tool_result`（含 `tool_use_id`, `content`, `is_error`），按 `tool_use_id` 关联先前缓存的 `tool_use` 上下文发出 `step_finished`（携带输出文本、`status: "failed" | "completed"`、文件变更摘要及完整 `confluaSummary`）；
    - `result`：关闭残留开放块并发出 `turn_finished`（含 `status`、`error`、`durationMs`）。

### 4. 前端状态归约模型与清爽概览 UI（`T03` + `T04`）

- **纯 TypeScript 状态与归约层（`T03`）**：
  - `web/src/services/terminal/memberTerminalClient.ts`：
    - `buildMemberTerminalUrl` 新增可选 `format: "events" | "ansi" = "events"`，自动附加 `?format=events`（兼容 `resolveTargetWsUrl` 的 `?device=...` 与远端代理路径）；
    - 解析 `ready.protocol`（缺省回退 `"ansi"`）、`snapshot` 与 `event` JSON 帧并分别回调 `onSnapshot` / `onEvent`，保留 Binary Frame `onOutput` 回调以兼容旧服务端。
  - `web/src/services/terminal/activityStreamModel.ts`：
    - 数据结构：`ActivityTurn` → `items: ActivityItem[]`（`reasoning` | `step` | `plan` | `assistant` | `error`）；
    - 合并逻辑：按 `turnId` 分组（无前置 `turn_started` 时自动补建隐式轮次），按 `itemId` 合并 `step_started` + `step_output_delta` + `step_finished`；`plan_updated` 就地覆盖当前轮次已有计划项（或追加首个计划项）避免刷屏；
    - **清爽概览默认展开规则**（`resolveDefaultExpanded(item)` + 用户手动覆盖表 `manualOverrides: Map<string, boolean>`）：
      - `reasoning`：流式进行中默认展开，收到 `reasoning_completed` 后若用户未手动操作则自动折叠为单行；
      - `step`（命令 / 工具 / 文件 / MCP / 搜索）：成功完成默认折叠，失败自动展开，运行中显示紧凑状态行（可随时点击展开看实时 stdout/进度）；
      - `assistant`：始终展开（完整 Markdown 展示）；
      - `plan`：默认展开紧凑勾选清单；
      - `error`：始终高亮展开；
    - 辅助推导：`activeOperation`（当前最后一个运行中步骤或思考的标签与开始时间戳，用于顶部状态条秒级计时）、`filterMode: "all" | "concise"`（`concise` 仅保留轮次头、进行中/失败步骤、Conflua MCP 消息/任务关键步骤、计划与助手回复）、`expandAll` / `collapseAll`（清除并覆写折叠状态）、`formatRawLog(turns)`（零重连生成带时间戳、轮次分隔、完整参数与原始输出的可复制纯文本日志）。
  - `web/src/services/terminal/confluaMcpSummary.ts`：
    - 将 `ConfluaMcpSummary` 结合 `i18n` `t()` 格式化为一行人话摘要 + 次要元信息（如消息序号、目标数、任务状态徽标），同时提供格式化 JSON 详情辅助。
  - `web/src/services/terminal/useMemberTerminalDrawer.ts`：
    - 统一驱动 `protocol: "events" | "ansi"`、`viewMode: "activity" | "raw"`、`filterMode: "all" | "concise"`、结构化轮次状态、实时秒级计时器（仅存在活跃步骤时运行，空闲立即清除防空转）、清屏（`clear()` 清空本地已展示轮次/原始日志并重置 `xterm` 兼容画布）、重连、成员/会话切换自动重置。

- **抽屉 UI 组件与交互（`T04`）**：
  - 入口维持 `MemberPanel.vue` 与 `MessageDetails.vue` 的既有「查看终端」按钮不变；
  - `web/src/domains/room/MemberTerminalDrawer.vue` 重构为双协议自适应抽屉：
    - **顶栏**：左侧保持 `MemberIdentity` + 在线状态标签；右侧在活动流协议下提供轻量化分段切换「活动流 / 原始日志」、过滤切换「全部 / 精简」、一键全部展开/收起图标按钮（活动流模式），以及既有「发送消息」「打断」「清屏」「全屏/还原」「关闭」；
    - **顶部活跃状态条**：当成员忙碌且存在 `activeOperation` 时，在顶栏下方轻展示动态指示点 + 当前步骤摘要 + 实时耗时（如 `正在执行命令 pytest ... · 14s`）；
    - **主滚动区（`web/src/domains/room/terminal/` 子组件拆分）**：
      - `ActivityTurnBlock.vue`：轻量轮次分隔头（触发 prompt 首行摘要，点击可展开全文 + 状态徽标 + 总耗时）+ 子项列表；
      - `ActivityReasoningRow.vue`：思考折叠条（流式预览、完成自动收起为「已思考 · 点击展开」、展开后 Markdown 渲染）；
      - `ActivityStepRow.vue`：统一步骤行（按 `kind` 配语义图标 + 标题或 Conflua MCP 语义化摘要 + 状态/退出码/耗时；展开区包含格式化的入参 JSON / 命令等宽 stdout + 一键复制 / 失败错误信息 / `ActivityDiffPreview.vue` 文件变更红绿 Diff）；
      - `ActivityPlanCard.vue`：就地刷新的步骤勾选清单；
      - `ActivityAssistantBlock.vue`：复用 `markdown-it`（轻量安全封装，不含频道 skill/image 副作用）渲染富文本 Markdown + 右上角一键复制正文（复用 `useTimedCopy` / `utils/clipboard.ts`）与代码块样式；
      - `ActivityRawLogView.vue`：高可读等宽原始日志面板（原生浏览器可选中复制、支持一键复制全部）；
      - 老服务端降级分支：当 `protocol === "ansi"` 时自动挂载既有 `xterm.js` 只读画布并保持明暗主题实时联动。
    - **智能贴底滚动**：复用 `useTimelineStickyBottom` / `isTimelineAtEnd`，默认新输出自动贴底；用户向上滚动阅读历史时暂停贴底，右下/底部浮现「回到底部（有新输出）」按钮。

## Implementation steps / 实施步骤

1. **Wave 1（并行执行 `T01` 与 `T03`，目录完全隔离）**：
   - `T01`（后端核心）：落地 `application/dto/terminal.py`、`application/terminal/{ports,service}.py`、`infrastructure/terminal/{hub,conflua_mcp,ansi,dependencies}.py`、`interfaces/http/terminal/routes.py` 及后端单元/线程测试（过渡期兼容既有 `hub.append(session_id, bytes)` 以确保全仓 `mypy`/`pytest` 绿灯）；
   - `T03`（前端协议与状态机）：落地 `web/src/services/terminal/{memberTerminalClient,activityStreamModel,confluaMcpSummary,useMemberTerminalDrawer}.ts`、`web/src/services/memberTerminal.ts` 及对应 Vitest 单测（保持现有 `MemberTerminalDrawer.vue` 可编译构建）。
2. **Wave 2（并行执行 `T02` 与 `T04`，分别依赖 `T01`、`T03` accepted）**：
   - `T02`（后端四运行时适配）：改造 `infrastructure/codex/terminal.py`、`infrastructure/acp/terminal.py`、`infrastructure/claude/terminal.py` 及 `bootstrap/dependencies.py`，清理旧字节过渡桥接，补全四运行时及 Conflua MCP 摘要单测；
   - `T04`（前端抽屉 UI 与双语 i18n）：拆分落地 `web/src/domains/room/terminal/*.vue`，升级 `MemberTerminalDrawer.vue`、`member-terminal.css`、`AppIcon.vue`、`web/src/i18n/{zh-CN,en}.ts`，完成前端检查与生产构建。
3. **Wave 3（`T05` 整体验证，依赖 `T02`、`T04` accepted）**：
   - 审查全部 diff、确认零越界修改与无遗留调试代码；
   - 运行全量后端与前端质量门禁、测试与构建；
   - 在真实浏览器中验证明暗主题、多运行时活动流、清爽概览、Conflua MCP 摘要、原始日志切换与退订清理，产出 `docs/verification/20261215-member-activity-drawer.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1` ｜ 协调根 `D:/SourceCodes/mywork/conflua-1215` ｜ 主责 `产品`（`0SHPEARGW02KP`，频道 `0SHPE6MT4019G`）
- 阶段授权：频道 `0SHPE6MT4019G` `seq: 3` 确认方案与拆分范围，`seq: 5` 授权按 Lead 拉起 `antigravity + gemini-4-neon (high)` 开发成员实施、统筹与验收（未授权自动 `git commit`）。
- 频道任务板同步：动态负责人与执行状态同步登记在频道 `0SHPE6MT4019G` 的任务板中：
  - 主父任务 `T1`（`0SHPKZXAG034R`）：成员实时活动流抽屉改造（方案 B）
    - `T2`（`0SHPM11MR010Q`）对应 `T01`、`T3`（`0SHPM1ZVG02HP`）对应 `T02`、`T4`（`0SHPM41YG00PT`）对应 `T03`、`T5`（`0SHPM53SW03K8`）对应 `T04`、`T6`（`0SHPM5W7M01WX`）对应 `T05`
  - 独立后续任务 `T7`（`0SHPM6THG00EM`，依赖 `T1`）：成员活动抽屉增强（抽屉内关键字搜索与快捷发消息；不含重启后历史回填）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261215-member-activity-drawer/T01-backend-activity-stream-core.md` | 无（基线 `8b5c02f`） | 后端统一事件 DTO、结构化 `SessionTerminalHub`、Conflua MCP 摘要器、ANSI 兼容渲染器、WS `?format=events` / `?format=ansi` 协议及后端单测（A01、A03、A05） |
| T02 | `docs/task/20261215-member-activity-drawer/T02-backend-runtime-event-adapters.md` | `T01` accepted | Codex（含最近 3 轮结构化回填）、ACP（Antigravity & Grok，含 `toolCallId` 关联与 diff）、Claude Code（含 `tool_use` 入参分类与 `user.tool_result` 返回/报错）四运行时结构化归一化接入与 `bootstrap/dependencies.py` 接线及单测（A02、A03、A05） |
| T03 | `docs/task/20261215-member-activity-drawer/T03-web-activity-stream-state.md` | 无（基线 `8b5c02f`，遵循已冻结线协议契约） | 前端 WS 事件流客户端（含旧服务端降级判定）、活动流归约状态机、清爽概览折叠/过滤逻辑、Conflua MCP 双语摘要格式化、原始日志生成、抽屉 controller 与 Vitest 单测（A01、A03、A04、A05） |
| T04 | `docs/task/20261215-member-activity-drawer/T04-web-activity-drawer-ui.md` | `T03` accepted | 活动流抽屉 UI 与子组件（顶栏状态计时条、轮次/思考/步骤/Diff/Conflua MCP/计划/Markdown 助手/原始日志）、智能贴底滚动、旧服务端 xterm 降级、样式、图标与中英文 i18n（A03、A04、A05） |
| T05 | `docs/task/20261215-member-activity-drawer/T05-integration-and-verification.md` | `T02`、`T04` accepted | 全仓前后端质量门禁回归、真实浏览器多运行时与明暗主题端到端验收及 `docs/verification/20261215-member-activity-drawer.md`（A05） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（`0SHPN3CYM0209`） | `A01-T01` | 基线 `8b5c02f` + 后端核心 12 文件工作区变更 | 主责审查 diff 并补正 `message_publish.recipientIds` 与 `member_tree` 根+分组统计后独立复跑 `mypy`/`ruff`/20 项单测与并发测试全绿 |
| T02 | accepted | 后端开发（`0SHPN3CYM0209`） | `A01-T02` | 基线 `8b5c02f` + 四运行时适配与接线 11 文件变更 | 主责审查 diff 并补强 Claude `content_block_stop` 重复关闭幂等保护，独立复跑 `mypy`/`ruff`/45 项定向与并发测试全绿 |
| T03 | accepted | 前端开发（`0SHPN4PRG0235`） | `A01-T03` | 基线 `8b5c02f` + 前端服务/状态机与单测 10 文件变更 | 主责审查 diff 并补齐 `StepFinishedEvent.title` 对齐后端后独立复跑 `format`/`lint`/`typecheck`/113 文件 830 项单测全绿 |
| T04 | accepted | 前端开发（`0SHPN4PRG0235`） | `A01-T04` | 基线 `8b5c02f` + 活动流抽屉 UI、样式与 i18n 14 文件变更 | 主责审查 diff 并补齐失败步骤 `error`/`output` 同文去重与剪贴板异常保护，独立复跑 `format`/`lint`/`typecheck`/114 文件 833 项单测与生产 `build` 全绿 |
| T05 | accepted | 产品（`0SHPEARGW02KP`） | `A01-T05` | `docs/verification/20261215-member-activity-drawer.md` + 两处浏览器走查体验微调 | 全仓后端（1115 单测/并发 + 11 集成）与前端（114 文件 833 单测 + 生产 build）及真实 Chromium E2E 全绿，验收通过 |

```mermaid
flowchart LR
    T01["T01 后端结构化事件核心、Conflua MCP 摘要器与 WS 协议"] --> T02["T02 四运行时归一化接入（Codex / ACP / Claude）"]
    T03["T03 前端事件流客户端、归约状态机与单测"] --> T04["T04 前端活动流抽屉 UI、样式与双语 i18n"]
    T02 --> T05["T05 全仓门禁回归与端到端验收"]
    T04 --> T05
```

- 集成顺序与责任：
  - 第一波 `T01`（仅改 `src/conflua/{application,infrastructure/terminal,interfaces/http/terminal}` 与对应 `tests/`）与 `T03`（仅改 `web/src/services/` 与 `web/tests/`）物理目录完全互斥，可安全并行；
  - 第二波 `T02`（改 `src/conflua/infrastructure/{codex,acp,claude}`、`src/conflua/bootstrap/dependencies.py` 及清理 `T01` 过渡兼容方法）与 `T04`（改 `web/src/domains/room/`、`web/src/components/AppIcon.vue`、`web/src/i18n/`）目录完全互斥，可安全并行；
  - 第三波 `T05` 由主责统筹集成审查与全仓端到端验收。
- 分配历史：
  - `2026-12-15 20:38:00`：按频道 `0SHPE6MT4019G` `seq: 3` 起草意图、总计划与 `T01`–`T05` 子任务文档（`Draft`）。
  - `2026-12-15 20:44:30`：按频道 `0SHPE6MT4019G` `seq: 5` 授权转 `Accepted`，拉起 `后端开发`（`0SHPN3CYM0209`，`antigravity/gemini-4-neon/high`）与 `前端开发`（`0SHPN4PRG0235`，`antigravity/gemini-4-neon/high`），并派发 Wave 1：`T01`（频道 `T2`，`A01-T01`）→ `后端开发`，`T03`（频道 `T4`，`A01-T03`）→ `前端开发`。
  - `2026-12-15 20:56:00`：`T01` 审查验收通过（主责顺手补正 `conflua_mcp.py` 对 `recipientIds` 与 `member_tree` 混合统计两处边界），放行并派发 Wave 2 `T02`（频道 `T3`，`A01-T02`）→ `后端开发`。
  - `2026-12-15 21:00:00`：`T03` 审查验收通过（主责顺手补齐 `StepFinishedEvent.title` 透传对齐后端契约），放行并派发 Wave 2 `T04`（频道 `T5`，`A01-T04`）→ `前端开发`。
  - `2026-12-15 21:06:00`：`T02` 审查验收通过（主责顺手补强 Claude `content_block_stop` 幂等保护，后端 `T01`+`T02` 全部收官），等待 `T04` 交付后进入 `T05` 全仓集成验收。
  - `2026-12-15 21:12:00`：`T04` 审查验收通过（主责顺手补齐失败步骤 `error`/`output` 去重与剪贴板异常保护，前端 `T03`+`T04` 全部收官），主责启动 Wave 3 `T05`（频道 `T6`）全仓集成与真实浏览器端到端验收。
  - `2026-12-15 21:31:00`：`T05`（频道 `T6`）完成全仓质量门禁、真实 Chromium 多运行时与明暗/移动端端到端验收（顺手修复 `taskUpdateWithStatus` 重复徽标与移动端头部双行布局并全量复验），产出 `docs/verification/20261215-member-activity-drawer.md`，全部子任务 `T01`–`T05` 收官待用户终审。

## Checks and review / 检查与审查记录

- **后端检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/terminal tests/unit/infrastructure/codex/test_terminal.py tests/unit/infrastructure/acp/test_acp_terminal.py tests/unit/infrastructure/claude/test_protocol.py tests/unit/application/test_terminal_service.py tests/thread/test_terminal_thread.py`
  - `uv run --locked --no-sync pytest tests/unit`
- **前端检查入口**（`web/`）：
  - `corepack.cmd pnpm format`
  - `corepack.cmd pnpm lint`
  - `corepack.cmd pnpm typecheck`
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
  - `corepack.cmd pnpm build`
- **卫生检查**：`git diff --check`
- **审查结论**：`Accepted`（`seq: 5` 授权实施），`T01`–`T05` 已全部实施并完成端到端验收，验证报告见 `docs/verification/20261215-member-activity-drawer.md`。
