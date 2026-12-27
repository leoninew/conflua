# Intent / 意图：room-advanced-search

最后修改时间: 2026-12-27 09:51:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状核查**：
  - **交互与前端**：聊天主栏右上角搜索由 `web/src/domains/room/RoomConversationHeader.vue`、`useRoomSearch.ts`、`RoomSearchPanel.vue`、`roomSearchHighlight.ts`、`MessageTimeline.vue` 与 `messageMarkdown.ts` / `codeHighlight.ts` 构成。用户提交搜索后独立调用 `GET /api/channel/{channel_id}/message?keyword=...&limit=30`，以浮层列表呈现 120 字缩略摘要并支持分页加载、回车/方向键步进及「查看上下文」（`around_seq` 居中定位与正文安全高亮）。
  - **后端查询局限**：`SQLAlchemyMessageRepository.select_window` 当前仅支持「当前频道未删除消息 + `content` 单段字面子串（`literal_contains`）」。后端虽已有 `member_id` 参数，但语义为「发送者或接收者」且前端搜索未使用。在人与多 Agent 高频长文本协作的频道中，单靠单段正文子串噪声大，无法按发送者、接收者、时间、序号、消息形态或多词组合精准定位。
  - **现状隐患**：
    1. 前端 `search.keyword` 同时承担「已提交原始查询串（步进判定）」「后端过滤参数」「摘要/正文高亮词与禁止长消息折叠开关」三重职责，引入过滤语法前必须解耦。
    2. 后端 `literal_contains` 在 SQLite 编译为 `instr()`、在 PostgreSQL 编译为 `strpos()`，实际区分大小写，与前端高亮正则 `gi`（不区分大小写）及频道搜索（`func.lower`）行为不一致。
- **目标**：
  - 在**完全保留当前搜索能力、且不修改当前交互和 UI** 的前提下，为聊天室右侧搜索引入基于单输入框查询语法（Query DSL）的高级过滤能力，支持按发送者（`sender:`）、接收者/分组（`to:`）、多词 AND、引号精确短语、排除词（`-`）、日期范围（`after:`/`before:`/`on:`）、序号（`seq:`）及消息形态（`has:`）组合筛选，并支持无正文词的纯过滤检索。
- **硬性约束**：
  - **零 UI 与交互变更**：不修改 `RoomConversationHeader.vue` 布局/控件/快捷键、不修改搜索浮层与时间线的视觉样式（CSS）、不新增弹窗/下拉补全/筛选标签、不改动中英文文案。
  - **零数据库表迁移**：全部能力基于现有表结构与索引实现，兼容 SQLite 与 PostgreSQL 双后端。
  - **既有契约向后兼容**：不破坏 `GET /api/channel/{channel_id}/message`、`GET /snapshot`、`POST /message/updates`、CLI 与 MCP `member_context` 上既有 `keyword` 参数的「正文单段字面子串」语义。

## Scope / 范围

- **纳入范围**：
  - **后端结构化筛选契约与双库查询**：
    - `src/conflua/infrastructure/persistence/orm/expressions.py`：补充 SQLite / PostgreSQL 统一的时间比较表达式（`time_at_or_after`、`time_before`）。
    - `src/conflua/application/dto/messages.py`、`src/conflua/application/messages/ports.py`、`src/conflua/application/rooms/ports.py`、`src/conflua/application/rooms/queries.py`、`src/conflua/infrastructure/persistence/repositories/messages.py`、`src/conflua/interfaces/http/messages/routes.py`：在 `GET /api/channel/{channel_id}/message` 扩展显式结构化查询参数（`sender_id`、`exclude_sender_id`、`recipient_id`、`exclude_recipient_id`、`group_id`、`exclude_group_id`、`group_name`、`exclude_group_name`、`term`、`exclude_term`、`after`、`before`、`seq_min`、`seq_max`、`has_reply`、`has_code`、`has_image`），保留 `keyword` 原语义不变。
  - **前端查询语法解析、成员/时区解析与多词安全高亮**：
    - 新增 `web/src/domains/room/roomSearchQuery.ts`：实现白名单操作符解析、引号与转义处理、未注册 `k:v` / 非法格式降级、人类显示名与软删同名成员解析、本地日期转 UTC 区间、不可满足条件判定与 `highlightTerms` 提取。
    - 升级 `web/src/domains/room/roomSearchHighlight.ts`、`messageMarkdown.ts`、`codeHighlight.ts`、`messageCollapse.ts`：支持多关键词安全高亮与纯过滤（空高亮词）不强制展开长消息。
  - **前端接口与右侧搜索无 UI 改动接入**：
    - 更新 `web/src/services/roomApi.ts`（`URLSearchParams` 序列化可重复查询参数）、`web/src/domains/room/useRoomSearch.ts`、`RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue`。
  - **前后端单元测试**：覆盖后端双库编译与仓储/路由筛选、前端语法解析与边界降级、多词高亮安全转义、API 序列化与 `useRoomSearch` 闭环。
- **明确不纳入范围**：
  - 不修改 `RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（零 UI/交互/文案改动）。
  - 不做跨频道或跨聊天室全局搜索。
  - 不引入正则表达式 `regex:`、复杂括号布尔表达式、FTS5/pg_trgm 全文索引引擎或数据库 Schema 迁移。
  - 暂不纳入 `has:skill` / `skill:` / `has:mcp`（`capabilities` 列为 JSON 文本，暂避免引入双库 JSON 解析方言差异，留作后续按需扩展）。
  - 不改动 CLI / MCP `member_context` 及 `/snapshot`、`/message/updates` 既有 `keyword` 行为。

## Acceptance criteria / 验收标准

- **A01（发送者与接收者/分组过滤）**：
  - 支持 `sender:<值>`（别名 `from:`）与 `-sender:<值>`（别名 `-from:`），同一字段多次出现按 OR 合并、否定按 AND NOT 排除；
  - 发送者匹配兼容：成员名称（大小写不敏感，覆盖频道内活跃与历史软删除的同名全部 `member_id`）、成员 ID、以及人类成员显示名（`preferences.userName`、当前语言 `member.you`、`用户`、`You`、`me`、`我`）；
  - 支持 `to:<值>`（别名 `mention:`）与 `-to:<值>`（别名 `-mention:`），同时匹配展开后的实际接收人（`message_recipients`）及提及分组（`message_group_mentions` 的 `group_id` 与历史 `group_name` 快照，大小写不敏感）；
  - 正向 `sender:` 无法匹配频道内任何成员时，查询判定为不可满足并直接展示空结果（不退化为返回全量消息）；否定 `-sender:不存在` 不误伤任何消息。
- **A02（多词 AND、精确短语、排除词与纯过滤）**：
  - 空格分隔多个正文词按 AND 组合，大小写不敏感字面子串匹配（`%`、`_` 等字符保持字面语义，无 LIKE 通配符注入）；
  - 双引号 `"..."` 支持精确短语及字面转义（如 `"sender:xxx"`、`"-foo"`、`"foo bar"`）；
  - `-word` / `-"exact phrase"` 排除包含对应子串的消息；
  - 无正文词的纯过滤查询（如仅输入 `sender:产品` 或 `after:2026-12-20`）正常返回分页结果。
- **A03（日期范围、序号与消息形态过滤）**：
  - 支持 `after:YYYY-MM-DD`（本地当日 `00:00:00` 起含）、`before:YYYY-MM-DD`（本地当日 `00:00:00` 前不含）、`on:YYYY-MM-DD`（本地当日 `[00:00:00, 次日 00:00:00)`），前端按浏览器本地时区换算为 UTC ISO 时间戳传后端，SQLite 与 PostgreSQL 均按真实时间点比较；
  - 支持 `seq:N` 与 `seq:M..N`（闭区间 `[M, N]`），支持 `has:reply` / `has:code` / `has:image` 及 `-has:*` 否定形式；
  - 矛盾条件（如 `after >= before`、`seq:200..100`、`has:reply -has:reply`）在前端安全短路为空结果，不弹出红色接口报错；后端对直接非法范围调用仍返回 `422 validation_error`。
- **A04（白名单降级与既有契约兼容）**：
  - 仅识别已注册修饰符；未注册的 `key:value`（如 `http://example.com`、`error:500`、`foo:bar`）、空值修饰符（`sender:`）、非法日期（`after:2026-02-30`）、非法序号（`seq:abc`）、未知 `has:xxx`、未闭合引号均不报错，自动降级保留为普通正文词；
  - 既有后端 `keyword` 参数在 `/message`、`/snapshot`、`/message/updates`、CLI、MCP `member_context` 上保持原有字面子串行为零回归。
- **A05（多词安全高亮与摘要/折叠解耦）**：
  - `RoomSearchPanel` 摘要与 `MessageTimeline` Markdown/代码块仅高亮解析后的正向正文词 `highlightTerms`，绝不高亮 `sender:xxx` 等过滤词或 `-排除词`；
  - 多关键词时所有正向词均正确高亮（长词优先，保留 XSS HTML 转义，不破坏链接、图片、代码块语法高亮与 Skill chip）；
  - 纯过滤查询（`highlightTerms` 为空）摘要正常显示前 120 字纯文本且无 `<mark>`，时间线不因存在搜索串而强制禁止长消息折叠；
  - `loadMoreResults` 分页翻页严格保持当前已解析的全部过滤条件不变。
- **A06（零 UI 与交互改动验证）**：
  - `RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 零改动；
  - 现有搜索展开/关闭、回车提交与 unchanged Enter/`Shift+Enter` 步进、`Esc` 关闭、结果浮层开关、「查看上下文」居中定位、切换频道重置及归档频道只读搜索均无回归。
- **A07（质量门禁与测试）**：
  - 补齐前后端轻量单元测试，覆盖 SQLite/PostgreSQL 双库表达式、仓储与 HTTP 路由、查询语法解析与降级、多词安全高亮、API 序列化与 `useRoomSearch` 集成；
  - 后端 `mypy` / `ruff check` / `ruff format --check` / `pytest tests/unit` 与前端 `pnpm format` / `lint` / `typecheck` / `test` 及 `git diff --check` 全部通过且零新增警告。

## Workload and decomposition / 工作量与拆分

- 本变更横跨「后端 HTTP 契约与双库仓储查询」「前端纯查询解析与多词安全高亮」「前端接口序列化与右侧搜索组件集成」三块清晰职责，且前两块文件边界完全零重叠，可并行推进。
- 拆分为 4 个子任务：
  - `T01`（后端结构化消息筛选契约与双库查询，无前置依赖）
  - `T02`（前端搜索语法解析与多词安全高亮，无前置依赖，与 `T01` 并行）
  - `T03`（前端接口序列化与右侧搜索无 UI 改动接入，依赖 `T01`、`T02`）
  - `T04`（独立 diff 审查、全仓门禁复验与验证报告收口，依赖 `T03`）

## Questions and decisions / 未决问题与决定

以下 4 项为基于 `seq: 2` 评估与 `seq: 3`「采纳理解」形成的推荐默认方案（当前处于 `Draft` 审查态，若无调整，授权实施时同步生效）：

- **D01（首期语法范围）**：默认纳入 **P0 全集**（`sender:`/`from:`、`to:`/`mention:`、多词 AND、引号短语、`-`排除、纯过滤）+ **零方言风险 P1 精选**（`after:`/`before:`/`on:` 本地日期转 UTC、`seq:N`/`seq:M..N`、`has:reply|code|image` 及否定）。`has:skill` / `skill:` / `has:mcp` 暂不纳入首期，避免 `capabilities` JSON 文本的双库方言复杂度。
- **D02（含空格普通搜索行为）**：默认采纳**空格分隔默认多词 AND + 双引号精确短语**（原单段含空格能命中的消息 100% 仍会被命中，精确连续匹配使用 `"..."`），并严格执行白名单操作符与自动降级。
- **D03（正文大小写敏感度）**：右侧搜索走新增的结构化 `term` / `exclude_term` 参数，统一采用**大小写不敏感字面子串匹配**（`literal_contains(func.lower(...), func.lower(...))`，与前端 `gi` 高亮及频道搜索对齐，且无 `%`/`_` 通配符风险）；旧 `keyword` 参数保持原样不动，保证全仓既有调用零破坏。
- **D04（「不改 UI 和交互」尺度）**：严格执行**零 UI、零样式、零文案改动**，`RoomConversationHeader.vue`、CSS 与 i18n 文件不在修改范围内。

## Risks and review / 风险与审查记录

- **已知风险与缓解**：
  1. **可发现性与误输入反馈**：严格零 UI 改动下，用户需记忆语法，且成员名拼写错误时仅显示「无结果」。缓解：白名单外或非法格式自动降级为正文词避免意外归零；后续如需要可在独立小需求中补充轻量 placeholder 或帮助提示。
  2. **Axios 数组查询参数序列化**：Axios 默认将数组序列化为 `sender_id[]=...`，FastAPI 无法直接绑定为 `sender_id: list[str]`。缓解：`roomApi.ts` 参照 `fetchRoomSkills` 显式使用 `URLSearchParams` 重复 `append` 键名，并在 `roomApi.test.ts` 覆盖断言。
  3. **SQLite `LOWER()` 与非 ASCII 大小写**：SQLite 内置 `lower()` 折叠 ASCII `A–Z`，中文无大小写问题，PostgreSQL 支持完整 Unicode 折叠；与项目现有 `channels.py` 策略一致。
  4. **`has:image` 文本近似匹配**：通过 `content` 同时包含 `![` 与 `](` 匹配受管图片及外链 Markdown 图片，极少数包含这两个字面序列的纯文本可能被命中，换取零正则、双库一致与零迁移成本，在单频道场景下可接受。
- **来源与状态**：频道 `0SN8JXMC407RY`，用户于 `seq: 1` 提出评估请求、于 `seq: 3` 要求按 `/conflua:flow` 落实文档并拆分、于 `seq: 5` 明确回复「按以上理解推进实现」；文档已转为 `Accepted` 并进入 Implementation。
