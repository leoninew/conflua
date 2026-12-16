# Intent / 意图：message-speech-and-delete

最后修改时间: 2026-12-16 15:35:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：
  1. 当前消息气泡右上角的朗读图标被 `speech.autoReadEnabled` 绑定（`MessageTimeline.vue`），当用户未开启「自动朗读」时，无法对单条消息手动点击朗读；设置页说明文案也将“自动朗读”与“显示朗读按钮”耦合。
  2. 右侧详情面板的频道、成员、分组与任务详情已统一采用 `...` 更多操作菜单，唯独消息详情（`MessageDetails.vue`）缺少 `...` 入口；同时后端尚无单条消息删除接口与 CLI 命令，用户无法删除误发或冗余的单条消息。
- **目标**：
  1. 在当前运行环境支持语音合成（Web `window.speechSynthesis` 或 Android 原生 `TextToSpeech`）时，消息气泡右上角常驻朗读图标（不受「自动朗读」开关影响），点击开始朗读，朗读中再次点击打断/停止；设置中的「自动朗读」开关仅控制智能体新消息到达时是否自动入队朗读。
  2. 为右侧消息详情面板补齐统一规范的 `...` 更多菜单并支持删除单条消息（活跃频道内所有消息均可删除，归档只读频道不可删除），统一走二次确认弹窗；删除仅移除 Conflua 消息记录与关联未完成投递，不撤回智能体会话内已有上下文，并通过实时事件同步给当前页及其他客户端。
  3. 同步补充 `conflua message delete` CLI 命令（按消息 ID 或 `--message-seq` 删除），暂不向 Agent MCP 暴露消息删除工具。

## Scope / 范围

- **包含**：
  - **后端核心与 HTTP API（`src/conflua/`）**：
    - `RoomChangeKind` 新增 `"message_deleted"` 事件类型；
    - 仓储层新增单条消息软删与按消息软删投递记录方法（复用现有 `is_deleted`/`deleted_at` 字段，无需数据库迁移）；
    - `MessageService.delete_message` 校验活跃频道与消息存在性，软删消息与关联投递并写入 `"message_deleted"` 事件；
    - 新增 `DELETE /api/channel/{channel_id}/message/{message_id}`（HTTP `204`）。
  - **Client、CLI 与 Skill 文档（`src/conflua/interfaces/`、`plugins/`）**：
    - `ConfluaClient.message_delete(message_id=None, *, message_seq=None)`；
    - CLI 命令 `conflua message delete [MESSAGE_ID] [--message-seq SEQ] --channel-id CH`；
    - 更新 `plugins/conflua/skills/conflua/SKILL.md` CLI 表格说明；确认 MCP 工具白名单不暴露 `message_delete`。
  - **Web 前端（`web/`）**：
    - 消息气泡朗读图标改为环境支持（`isSpeechPlaybackSupported()`）即展示，点击朗读、朗读中点击打断/停止，点击另一条打断当前并切换朗读；同步更新设置页 `settings.autoReadHint` 中英文文案；
    - 右面板消息详情区补齐 `.detail-section-header` + `...` 菜单与「删除」危险项（归档只读频道隐藏），接入二次确认弹窗；
    - 接入删除接口与 `"message_deleted"` 事件实时同步（从时间线、投递队列移除，并自动停止正在朗读的被删消息、清除正在引用的草稿回复、回退右侧详情选中态）；
    - 补齐中英文 i18n 与单元测试。
- **不包含**：
  - 不撤回已投递进入 Codex/Agent 会话内部的上下文或中断运行中轮次；
  - 不向 Agent MCP 暴露单条消息删除工具；
  - 不改动数据库表结构或新增 Alembic 迁移；
  - 不新增朗读语速/音色配置或云端 TTS 接入。

## Acceptance criteria / 验收标准

- A01（消息气泡常驻朗读与打断）：当运行环境支持语音合成时，无论「自动朗读」开关是否开启，消息气泡操作区（含用户/智能体消息及归档只读频道）均展示朗读图标；环境不支持时隐藏。点击未朗读消息开始朗读并高亮该气泡与按钮，朗读中再次点击立即打断并停止播放，点击另一条消息打断当前并朗读新消息。
- A02（自动朗读开关解耦）：设置页「自动朗读」开关默认关闭且仅控制智能体新消息到达时是否自动入队朗读；设置页中英文提示文案不再将“显示朗读按钮”与自动朗读绑定。
- A03（后端单条消息删除与实时事件）：`DELETE /api/channel/{channel_id}/message/{message_id}` 在活跃频道可删除任意消息（人类或智能体），返回 `204`；消息与关联投递记录均被软删（不复用 `seq`、不再出现在消息列表/队列/摘要统计中，且不撤回外部会话上下文），并写入 `"message_deleted"` 事件；消息不存在返回 `404 message_not_found`，归档只读频道返回 `409 channel_archived`。
- A04（右面板消息详情 `...` 菜单与删除交互）：非只读频道下，右侧消息详情区标题行展示统一风格的 `...` 按钮，菜单含红色「删除」项；点击后弹出二次确认弹窗（含消息序号、仅移除 Conflua 记录与未完成投递的提示、loading 与错误展示）；确认删除后实时移除消息并联动清理朗读态、引用回复态、右侧详情态与投递队列；归档只读频道不展示该删除入口。
- A05（CLI 补齐与 MCP 边界）：`conflua message delete` 支持按 `MESSAGE_ID` 或 `--message-seq`（互斥必填其一）删除单条消息；`ConfluaClient.message_delete` 对接该接口；Agent MCP 工具清单不包含 `message_delete`；`plugins/conflua/skills/conflua/SKILL.md` CLI 表格同步更新。
- A06（全量质量门禁）：后端 `mypy`、`ruff check/format`、`pytest` 与前端 `typecheck`、`lint`、`format`、`vitest`、`pnpm build` 及 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 变更横跨后端核心/HTTP、CLI/客户端、以及 Web 前端三块，前后端通过锁定的 HTTP 与事件契约完全解耦，可写目录互斥：
  - `T01`（后端核心 + HTTP 接口 + 后端单测）：独立实施，产出锁定的 `DELETE /api/channel/{channel_id}/message/{message_id}` 与 `"message_deleted"` 事件契约；
  - `T02`（Client + CLI `conflua message delete` + Skill + 接口单测）：依赖 `T01`，避免并发改动 `src/conflua/` 接口与契约漂移；
  - `T03`（Web 气泡朗读图标 + 消息详情 `...` 删除交互 + 事件同步 + i18n + 前端单测）：与 `T01` 完全互斥（仅修改 `web/`），可基于锁定契约并行实施；
  - `T04`（频道任务 `T4`）：主责审查三项真实 diff 并执行跨端集成与全量质量门禁验证。

## Questions and decisions / 未决问题与决定

- D01（朗读交互）：用户确认“朗读中点击打断”（频道 `0SHYNFFS002J4` `seq: 3`），与现有 `toggleMessageSpeech` 打断/停止语义一致。
- D02（朗读图标显示条件）：用户确认“环境支持时展示朗读图标，只是设置里启用才自动朗读”（`seq: 3`）。
- D03（消息删除权限与范围）：用户确认“所有消息均可删除，统一走确认弹窗，只移除 Conflua 记录与未完成投递，不撤回”（`seq: 3`）；归档只读频道保持只读不可删。
- D04（CLI 与 MCP 边界）：用户确认同步补充 `conflua message delete` CLI，暂不向 Agent MCP 暴露消息删除能力（`seq: 2`、`seq: 3`）。
- D05（事件同步策略）：采用新增 `RoomChangeKind` 枚举值 `"message_deleted"` 实现原地增量移除，避免触发全量 `resyncRequired` 导致滚动条跳动，且 `room_events.kind` 为无约束 `TEXT` 字段，无需数据库迁移。

## Risks and review / 风险与审查记录

- **风险**：
  - 软删单条消息后，若其他消息通过 `replyToMessageId` 引用了被删消息或任务 `sourceMessageSeq` 指向该序号，前端点击跳转需保持既有降级/提示而不抛错；
  - 并发删除同一条消息时，后到的请求返回 `404 message_not_found`，前端弹窗需清晰展示错误且不破坏本地状态；
  - 正在投递中（`submitting`）的消息软删仅标记 Conflua 记录与未完成投递已删，不中断/撤回已发往 Agent 的输入，确认弹窗文案需明确告知用户。
- **用户确认与授权来源**：
  - 频道 `0SHYNFFS002J4` 消息 `seq: 1`（提出朗读图标与消息详情删除需求）；
  - 频道 `0SHYNFFS002J4` 消息 `seq: 2`（现状核查、方案与 3 项边界确认项）；
  - 频道 `0SHYNFFS002J4` 消息 `seq: 3`（确认全部 3 项细节并授权按 SpecFlow 记录和拆分任务）。
