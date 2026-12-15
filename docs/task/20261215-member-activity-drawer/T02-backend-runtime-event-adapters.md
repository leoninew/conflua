# Task / 子任务 T02：backend-runtime-event-adapters

最后修改时间: 2026-12-15 20:56:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-member-activity-drawer.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-member-activity-drawer.md`（任务 `T02`，方案修订 `r1`）
- 交付与验收：一次性统一完成 **Codex、Antigravity、Grok Build、Claude Code** 全部四个运行时的结构化事件归一化接入、Conflua MCP 语义化摘要挂接及 `bootstrap/dependencies.py` 接线，清理 `T01` 过渡兼容字节路径并补全四运行时单测（验收编号：`A02`、`A03`、`A05`）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（`backend-activity-stream-core`）审查通过（`accepted`）。
  - **可写文件范围**（仅限以下后端适配器、接线、清理过渡代码及对应单测，严禁修改 `web/`）：
    - `src/conflua/infrastructure/codex/terminal.py`
    - `src/conflua/infrastructure/codex/dependencies.py`
    - `src/conflua/infrastructure/acp/terminal.py`
    - `src/conflua/infrastructure/acp/dependencies.py`
    - `src/conflua/infrastructure/claude/terminal.py`
    - `src/conflua/infrastructure/claude/dependencies.py`
    - `src/conflua/bootstrap/dependencies.py`
    - `src/conflua/infrastructure/terminal/hub.py`（仅在确认四运行时全切完成后收口过渡字节兼容代码，如保留则保持测试一致）
    - `tests/unit/infrastructure/codex/test_terminal.py`
    - `tests/unit/infrastructure/acp/test_acp_terminal.py`
    - `tests/unit/infrastructure/claude/test_protocol.py`（及按需新增 `tests/unit/infrastructure/claude/test_claude_terminal.py`）
  - **共享约束**：
    - 严禁修改底层 RPC/Session 生命周期行为（`CodexDriver`、`ManagedAcpSession`、`ManagedClaudeSession` 仅在确实缺少终端事件字段时做最小只读补充，不得影响消息投递、打断或活跃态回调）；
    - 所有回调执行均保持非阻塞与异常隔离，绝不因畸形事件影响 RPC 读线程；
    - 输出事件严格遵循总计划冻结的 11 种 `TerminalActivityEvent` 契约与单条大小上限（`input <= 8 KiB`、`output <= 16 KiB`、`diff <= 16 KiB`）。
- 技术方案与检查：
  1. **Codex 归一化器与最近 3 轮历史结构化回填（`infrastructure/codex/terminal.py`）**：
     - 升级为结构化事件发射（`CodexEventNormalizer` + `CodexTerminalBridge`），写入 `hub.append_events` / `hub.seed_events_if_empty`；
     - 实时通知映射：
       - `turn/started` → 记录活跃 `turnId`（优先取 `params.turn.id` 或回退生成 ID）并生成 `turn_started`；紧随的 `userMessage` 项用于补充该轮 `prompt`（避免空壳重复轮头）；
       - `item/started` / `item/completed`：覆盖 `reasoning`、`commandExecution`（`command`、`exitCode`、`durationMs`、`aggregatedOutput`）、`fileChange`（提取 `changes` 中的 `path`、`kind` 规范化与可选 `diff`）、`mcpToolCall`（提取 `server`、`tool`、`arguments`、`result`、`error` 并调用 `summarize_conflua_mcp`）、`dynamicToolCall`/`collabAgentToolCall`、`webSearch`、`agentMessage`/`plan`；
       - 实时增量：`item/reasoning/{summaryTextDelta,textDelta}` → `reasoning_delta`；`item/agentMessage/delta` & `item/plan/delta` → `assistant_delta`；`item/commandExecution/outputDelta` & `item/fileChange/outputDelta` → `step_output_delta(stream="output")`（单 item 累计上限 `16 KiB` 并设 `truncated=True`）；`item/mcpToolCall/progress` → `step_output_delta(stream="progress")`；
       - `turn/plan/updated` → `plan_updated`；`error` → `error(message, willRetry)`；`turn/completed` → 关闭未结束块并发 `turn_finished`；
     - 历史回填（`format_turns`）：将 `ensure_stream_ready(session_id, backfill_turns=3)` 返回的最近 3 轮完整 items 转为相同结构化事件序列并通过 `hub.seed_events_if_empty` 写入。
  2. **ACP（Antigravity & Grok Build）归一化器（`infrastructure/acp/terminal.py`）**：
     - 升级为 `AcpEventNormalizer`（同时服务 `antigravity` 与 `grok`）：
       - `prompt_submitted` → 关闭上一轮残留开放块，分配新 `turnId`，提取完整 `prompt` 文本与 `hasImages`，发 `turn_started`；
       - `session_update`：
         - `agent_thought_chunk` → `reasoning_delta`（切换至非思考事件或轮次结束时自动补发 `reasoning_completed`）；
         - `agent_message_chunk` → `assistant_delta`（切换或轮次结束时自动补发 `assistant_completed`）；
         - `tool_call` → 以 `toolCallId`（缺省自增兜底）为 `itemId`，按 ACP `kind` 与标题分类为 `command` / `file_change` / `mcp` / `web_search` / `tool`，提取 `title`、`rawInput` 与初始 `confluaSummary`，缓存工具上下文供完成帧关联，发 `step_started`；
         - `tool_call_update` → 通过 `toolCallId` 关联上下文：进行中带内容发 `step_output_delta`；`completed` / `failed` 发 `step_finished`，提取 `rawOutput`、`content` 文本块及 `diff` 块（将 `path` + `oldText`/`newText` 转为紧凑 unified diff 预览，使用标准库 `difflib.unified_diff`，总上限 `16 KiB`），并结合入参与输出调用 `summarize_conflua_mcp`；
         - `plan` → `plan_updated`；
       - `prompt_finished` → 关闭开放思考/正文块并发 `turn_finished(status, error)`，清理该轮 `toolCallId` 临时缓存。
  3. **Claude Code 归一化器（`infrastructure/claude/terminal.py`）**：
     - 升级为 `ClaudeEventNormalizer`：
       - `prompt_submitted` → 新建 `turnId`，提取 `prompt` 与 `hasImages`，发 `turn_started`；
       - `stream_event`：按 `event.index` 追踪活跃内容块（`thinking` / `text` / `tool_use`），将 `thinking_delta` → `reasoning_delta`、`text_delta` → `assistant_delta`、`content_block_stop` → 对应 `reasoning_completed` / `assistant_completed`；
       - `assistant`：遍历 `message.content` 中的 `tool_use`（按 `id` 去重，避免与 `stream_event` 重复），提取 `name` 与完整 `input` 字典：
         - `Bash` → `kind="command"`，`title=input.command`；
         - `Edit` / `MultiEdit` / `Write` / `NotebookEdit` → `kind="file_change"`，`title=file_path or name`，并可预填目标文件；
         - `WebSearch` / `WebFetch` → `kind="web_search"`；
         - `mcp__<server>__<tool>` → `kind="mcp"`，拆分 `server`/`tool`，命中 `conflua` 时调用 `summarize_conflua_mcp`；
         - 其余（`Read`、`Glob`、`Grep`、`Agent` 等）→ `kind="tool"`，提炼简明标题（如 `Read src/foo.py`）并保留 `input`；
         - 缓存 `tool_use.id -> 上下文` 供 `user` 帧关联；
       - `user`：遍历 `message.content` 中的 `tool_result`（含 `tool_use_id`、`content`、`is_error`），提取文本输出与错误标志，关联缓存上下文并调用 `summarize_conflua_mcp`（如为 Conflua MCP），发 `step_finished`（若为 `Edit`/`Write` 可生成 `files` 项与基于 `old_string`/`new_string` 的 diff 预览）；
       - `result`：关闭开放块并发 `turn_finished(status, error, durationMs=duration_ms)`，清理轮次缓存。
  4. **装配与单测验证**：
     - 更新 `codex/dependencies.py`、`acp/dependencies.py`、`claude/dependencies.py` 与 `bootstrap/dependencies.py` 接线；
     - 补全四大运行时单测，重点覆盖：Codex 实时流 + 历史 3 轮回填 + 16 KiB 截断 + Conflua MCP；ACP（Antigravity/Grok）`toolCallId` 关联 + diff 预览 + Conflua `message_publish` JSON 摘要 + 思考自动收尾；Claude `stream_event` + `assistant.tool_use` + `user.tool_result` 成功/报错 + `Bash`/`Edit`/`mcp__conflua__*` 分类与摘要；
     - 执行：
       - `uv run --locked --no-sync mypy src tests`
       - `uv run --locked --no-sync ruff check .`
       - `uv run --locked --no-sync ruff format --check .`
       - `uv run --locked --no-sync pytest tests/unit/infrastructure/terminal tests/unit/infrastructure/codex/test_terminal.py tests/unit/infrastructure/acp/test_acp_terminal.py tests/unit/infrastructure/claude tests/unit/application/test_terminal_service.py tests/thread/test_terminal_thread.py`
       - `uv run --locked --no-sync pytest tests/unit`
  5. **风险提示**：
     - Claude `assistant` 帧里同时包含 `text` 与 `tool_use`；若正文已通过 `stream_event(text_delta)` 流式发送，不得在 `assistant` 帧重复输出相同正文；
     - ACP `tool_call_update` 在部分实现中可能不带 `tool_call` 先行帧，需在缺失缓存时安全兜底发出 `step_finished`（携带 `title`/`kind` 推断值）。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-member-activity-drawer.md`（`r1`），频道任务 `T3`（`0SHPM1ZVG02HP`），分配编号 `A01-T02`，执行者 `后端开发`（`0SHPN3CYM0209`），授权依据频道 `0SHPE6MT4019G` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215`，前置版本 `T01 accepted`
- 回报位置与渠道：写入本文档「进展与交付」章节，并在 Conflua 频道 `0SHPE6MT4019G` 定向回报主责 `产品`（`0SHPEARGW02KP`）
- 接收记录：2026-12-15 20:58:00，后端开发（`0SHPN3CYM0209`）已接收 `A01-T02`（频道任务 `T3` / `0SHPM1ZVG02HP`），确认基于 `T01 accepted` 及可写文件边界开始实施四大运行时结构化事件归一化接入。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成四大运行时结构化事件归一化接入、接线与全量自检（无阻塞，待主责审查验收）。
- 交付：
  - **Codex**（`src/conflua/infrastructure/codex/{terminal,dependencies}.py`）：实现 `CodexEventNormalizer` 并升级 `CodexTerminalBridge` 写入 `hub.append_events` / `hub.seed_events_if_empty`；覆盖 `turn/*`、`item/*`、`*Delta`、`turn/plan/updated`、`item/mcpToolCall/progress`、`error` 全部实时事件（含命令退出码/耗时/累计 `16 KiB` stdout 截断、文件变更 `path`/`action`/`diff`、MCP 入参/进度/结果与 `summarize_conflua_mcp`、流式正文/思考完成不重复）以及空缓冲最近 3 轮结构化历史回填（`normalize_turns`）。
  - **Antigravity & Grok Build（ACP）**（`src/conflua/infrastructure/acp/{terminal,dependencies}.py`）：实现 `AcpEventNormalizer` 与 `create_acp_terminal_normalizer`；覆盖 `prompt_submitted`、`session_update`（思考/正文/计划/`tool_call`/`tool_call_update`）、`prompt_finished`，按 `toolCallId` 关联起止状态，提取入参/增量与聚合输出/`difflib.unified_diff` 紧凑 diff 预览（总上限 `16 KiB`）及 `summarize_conflua_mcp`；思考流切向正文/工具/计划或轮次结束时自动补发 `reasoning_completed`，孤立 `tool_call_update` 兜底建项。
  - **Claude Code**（`src/conflua/infrastructure/claude/{terminal,dependencies}.py`）：实现 `ClaudeEventNormalizer` 与 `create_claude_terminal_normalizer`；覆盖 `prompt_submitted`、`stream_event`（按 block `index` 追踪 `thinking`/`text`/`tool_use` 增量与 `content_block_stop`）、`assistant`（按 `tool_use.id` 去重，分类 `Bash`/`Edit`/`MultiEdit`/`Write`/`NotebookEdit`/`WebSearch`/`WebFetch`/`mcp__<server>__<tool>`/通用工具，且不重复输出已流式发送的正文）、`user`（按 `tool_use_id` 关联 `tool_result` 完成态/输出/`is_error`、`Edit`/`MultiEdit`/`Write` unified diff 与 Conflua MCP 摘要）、`result`（`duration_ms` 与 `completed`/`cancelled`/`failed` 收尾）。
  - **装配接线**（`src/conflua/bootstrap/dependencies.py`）：统一切换为 `create_codex_terminal_bridge`、`create_acp_terminal_normalizer`、`create_claude_terminal_normalizer`（透传 `max_sessions`），四个运行时均单源写入结构化事件并同时服务 `?format=events` 与 `?format=ansi`。
  - **单元测试**：更新 `tests/unit/infrastructure/codex/test_terminal.py`、`tests/unit/infrastructure/acp/test_acp_terminal.py`、`tests/unit/infrastructure/claude/test_protocol.py`，新增 `tests/unit/infrastructure/claude/test_claude_terminal.py`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1215`（分支 `conflua/1215`，基于 `T01 accepted`，严守可写文件边界，未触碰 `web/`，未 `git commit`/`git push`）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 452 source files`）
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .`：通过（`1051 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/terminal tests/unit/infrastructure/codex/test_terminal.py tests/unit/infrastructure/acp/test_acp_terminal.py tests/unit/infrastructure/claude tests/unit/application/test_terminal_service.py tests/thread/test_terminal_thread.py`：通过（`45 passed in 0.94s`）
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1111 passed in 19.86s`）
  - `git diff --check`：通过
- 风险与未完成项：
  - 四个生产运行时已全部切换至结构化 `append_events` / `seed_events_if_empty`；`SessionTerminalHub` 保留既有 `append`/`seed_if_empty` 兼容方法，使不在本任务可写范围的 `test_hub.py`、`test_terminal_service.py`、`test_terminal_thread.py` 既有字节用例保持 100% 绿灯。
