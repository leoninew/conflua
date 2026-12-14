# Intent / 意图：CLI / MCP / Skill 多运行时与全能力对齐
最后修改时间: 2026-11-28 20:40:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 背景：Conflua 已扩充 Antigravity ACP 运行时支持、模型推理强度（`reasoningEffort` / `thought_level`）、Agent 路径与权限偏好设置（`/api/preferences`）及频道/成员能力目录（Skills / MCP Servers），但 Web 之外的入口（CLI、MCP、Skill）存在能力缺口与说明滞后。
- 目标：
  1. 让 CLI、MCP 与 Skill 覆盖除纯界面交互外的全部业务能力，能够使用指定的 Agent 运行时（`codex` / `antigravity`）、模型与推理强度管理聊天室、频道、成员、分组、会话、消息、投递、偏好配置与能力目录。
  2. 保持既定入口边界：**CLI 只提供原子命令，MCP 与 Skill 提供组合命令与流程编排**（不在 CLI 中新增 `member add` / `member remove` 组合命令）。
  3. 补齐 Antigravity 非托管启动时 MCP 的会话身份识别，并同步更新 MCP `instructions`、工具描述、CLI 帮助、`SKILL.md` 及插件清单。

## Non-goals / 非目标

- 不在 CLI 中引入 `member add`、`member remove` 等多步组合命令（延续原子命令边界）。
- 不新增独立的 Antigravity 本机无服务端诊断命令（`codex_session_list/get`、`codex_queue_list` 仍仅对应本机共享 Codex daemon；Antigravity 统一通过 Conflua 服务端 `/api/session` 与 `/api/room/.../session` 管理）。
- 不修改 Web 前端界面与数据库迁移脚本。

## Scenarios / 场景

- S01：操作者或 Agent 通过 CLI（`conflua session ...`）或 MCP（`session_models` / `session_create` / `session_get` / `session_close` / `session_bindings`）管理 Codex 与 Antigravity 会话，指定运行时、模型与推理强度，并从 `session_get` 查看当前模型与推理强度。
- S02：操作者或 Agent 通过 CLI（`conflua preferences get/update`）或 MCP（`preferences_get` / `preferences_update`）查看与修改语言、主题及 Codex / Antigravity 的可执行路径与权限模式。
- S03：操作者或 Agent 通过 CLI（`conflua channel skills` / `conflua member mcp`）或 MCP（`channel_skills` / `member_mcp`）按运行时查询频道可用技能与成员 MCP 目录，并在发布消息（`message_publish` / `conflua message publish --skill ... --mcp-server ...`）时携带 `capabilities`。
- S04：操作者或 Agent 删除成员分组时可通过 `close_session=false`（CLI `--no-close-session`）选择保留底层会话；CLI 支持按 `--message-seq` 查询单条消息、删除单条消息队列与查询历史投递。
- S05：用户在非 Conflua 托管的 Antigravity CLI 会话中调用 Conflua MCP 时，MCP 可按 `meta`（`threadId` / `conversationId` / `sessionId`）→ `CONFLUA_SESSION_ID` → `ANTIGRAVITY_CONVERSATION_ID` 识别当前会话身份。

## Acceptance criteria / 验收标准

- A01：`GET /api/session/{session_id}` 返回的 `SessionSnapshot` 包含 `model` 与 `reasoningEffort` 字段；`GET /api/room/{room_id}/channel/{channel_id}/skills` 支持可选 `runtime` 查询参数，并由 `RuntimeRouter` 路由到对应运行时适配器。
- A02：`ConfluaClient` 与 MCP Server 完整支持：`preferences_get` / `preferences_update`、`channel_skills`、`member_mcp`、`message_publish` 的 `capabilities`、`member_group_delete` 的 `close_session`，以及 `_caller` 对 Antigravity 会话身份的兜底识别。
- A03：CLI 新增与运行时无关的原子命令组 `conflua session`（`create/get/models/close/bindings`）和 `conflua preferences`（`get/update`），保留 `conflua codex` 兼容入口并为 `codex session get --server` 补齐 `--runtime`；补齐 `channel skills`、`member mcp`、`member group delete --close-session/--no-close-session`、`message publish --skill/--mcp-server` 以及 `message get` / `queue delete` / `delivery list/get` 的 `--message-seq`。
- A04：MCP `instructions`、工具 docstring、CLI 帮助文案、[SKILL.md](file:///D:/SourceCodes/mywork/conflua/plugins/conflua/skills/conflua/SKILL.md) 与 [.codex-plugin/plugin.json](file:///D:/SourceCodes/mywork/conflua/plugins/conflua/.codex-plugin/plugin.json) 均准确覆盖 Codex / Antigravity 双运行时、推理强度、偏好配置、能力目录、消息 `capabilities` 与 CLI 原子边界。
- A05：后端与接口单元测试、类型检查、lint/format 与 Antigravity 插件校验全部通过。

## Workload and decomposition / 工作量与拆分

本变更集中在 HTTP 轻量补全、Client/MCP/CLI 接口层、Skill/Manifest 文档及配套单测，职责连贯、无跨进程或前端联动，工作量中等、风险低，不需要拆分子任务（不适用）。

## Questions and decisions / 问题与决策

- 已确认（2026-11-28 用户授权）：
  1. 纳入能力目录查询（`skills` / `mcp`）与 `message_publish` 的 `capabilities`。
  2. 保持 **CLI 只提供原子命令、Skill/MCP 提供组合命令** 的边界（不在 CLI 中增加 `member add` / `member remove`）。
- 无未决事项。

## Risks / assumptions / 风险 / 假设

- `member_group_delete` 现有单测断言默认不传 `close_session` 时 URL 为 `?confirm_contents=true`：仅在 `close_session=False` 时附加 `close_session=false` 参数以保持向后兼容。
- `CapabilityDriver.list_skills` 现有测试断言未传 `runtime` 时仅以 `force_reload=...` 调用：仅在 `runtime is not None` 时透传 `runtime` 参数以保持向后兼容。
- MCP `_caller` 兜底读取 `ANTIGRAVITY_CONVERSATION_ID`，但不兜底读取 `CODEX_THREAD_ID`，避免 Codex 多会话共享单一 MCP 进程时串会话。

## User review notes / 用户审查记录

- 2026-11-28：用户明确授权使用 SpecFlow 记录任务并推进实现和补充（含能力目录与消息 `capabilities`，坚持 CLI 原子 / MCP+Skill 组合边界）。
