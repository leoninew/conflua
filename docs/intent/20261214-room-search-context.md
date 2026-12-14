# Intent / 意图：room-search-context

最后修改时间: 2026-12-14 15:35:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状核查**：
  - 入口与状态：`web/src/domains/room/RoomConversationHeader.vue` 与 `web/src/domains/room/useRoomSearch.ts` 在聊天室主栏右上角提供搜索框；提交关键词后，直接把 `keyword` 写入主时间线过滤条件，调用 `GET /api/room/{room_id}/channel/{channel_id}?keyword=...` 替换整个主时间线。
  - 展示局限：`web/src/domains/room/MessageTimeline.vue` 以完整聊天卡片渲染命中消息（含完整 Markdown、图片与长文本），没有缩略摘要、没有关键词高亮，也没有结果定位跳转能力。
  - 上下文局限：当前前端只有针对引用消息的 `showReference(messageId)`（`web/src/domains/room/useRoomDataSync.ts`），且仅按 `beforeSeq: message.seq + 1` 拉取目标消息及更早消息，看不到目标消息之后的紧邻上下文；后端 `SQLAlchemyMessageRepository.select_window` 已底层支持 `before_seq`、`after_seq` 与 `forward`，但 HTTP/查询层尚未暴露居中上下文窗口或向后翻页能力。
- **目标**：
  - 为聊天室右上角搜索功能补充**缩略结果列表**、**关键词高亮**以及**“查看上下文”精准定位**能力，让用户能快速浏览多条命中摘要，并在点击“查看上下文”后直接跳转到频道完整聊天记录中的具体位置、查看前后紧邻上下文并高亮命中关键词。

## Scope / 范围

- **范围内**：
  - 前端搜索交互与状态管理（`web/src/domains/room/useRoomSearch.ts`、`RoomConversationHeader.vue`、`RoomPage.vue`、`useRoomDataSync.ts`、`MessageTimeline.vue`、`room-conversation.css`、`room-responsive.css` 及新增搜索结果/高亮辅助模块）。
  - 缩略聊天记录搜索结果展示：展示发送者、消息序号/时间、围绕命中关键词截取的纯文本缩略摘要（含关键词高亮）、命中分页加载（更早命中）及“查看上下文”入口。
  - 目标消息定位与高亮：点击“查看上下文”后加载目标消息所在前后文窗口，自动滚动居中并聚焦目标消息，同时在目标消息正文中安全高亮匹配关键词（不破坏 Markdown 结构、链接、Skill 标签与图片）并提供目标定位视觉高亮。
  - 后端消息查询窗口扩展（若方案确认采用居中上下文窗口）：扩展消息分页查询支持按 `around_seq`（或 `after_seq`）拉取目标消息前后文及向下加载更新消息，保持现有参数与响应契约向后兼容。
  - 中英文国际化文案（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）与前后端单元测试。
- **范围外**：
  - 跨频道或跨聊天室全局搜索（本轮聚焦当前频道右上角搜索）。
  - 全文检索索引引擎（如 FTS5 / Elasticsearch）替换或分词/正则高级语法（沿用现有 `literal_contains` 大小写不敏感子串匹配语义）。
  - 任务面板搜索、成员列表筛选与其他页面搜索。

## Acceptance criteria / 验收标准

- A01（缩略搜索结果）：在聊天室右上角搜索输入关键词并提交后，以紧凑的缩略聊天记录列表展示命中消息，每条包含发送者、时间/消息序号、围绕首个命中点截取的缩略正文及“查看上下文”操作，支持加载更多历史命中，且无命中时展示空状态。
- A02（关键词高亮）：搜索结果缩略文本中大小写不敏感高亮全部命中关键词；进入对应上下文后，目标消息（及视口内其他命中消息）在 Markdown 渲染结果中安全高亮关键词，不破坏链接、代码块、Skill chip 与图片渲染，且无 XSS 风险。
- A03（查看上下文与定位）：点击任意搜索结果的“查看上下文”后，主时间线加载包含该消息前后紧邻对话的上下文窗口，自动滚动将该条消息定位到视口居中并施加明显的定位高亮/选中反馈。
- A04（上下文浏览与退出搜索）：在历史上下文窗口中支持向上加载更早消息、向下加载更新消息及一键返回最新消息；新消息到达时若用户停留在历史上下文不强制滚到底部；关闭或清空搜索后恢复正常聊天状态并清除关键词高亮。
- A05（场景与响应式兼容）：切换频道、切换聊天室、归档只读频道及移动端窄屏/返回手势下搜索状态正确重置或收起，无残留串频道结果或报错。
- A06（文案与测试）：中英文文案完整一致；新增/更新对应前后端单元测试，`make check` 与 `make test` 全部通过且前端测试无警告。

## Workload and decomposition / 工作量与拆分

- 本变更聚焦聊天室消息搜索与上下文定位闭环，前后端接口与 UI 状态紧密耦合、规模适中，采用单一计划（Intent → Plan → Implementation → Verification）推进，无需拆分子任务。

## Questions and decisions / 未决问题与决定

- D01（原 Q01，已确认）：采用方案 A——在聊天室右上角搜索框下方展开独立的缩略搜索结果面板/浮层（移动端自适应），点击某条结果的“查看上下文”后主时间线立即定位到该消息，结果浮层收起但保留搜索态与重新展开入口，方便继续切换核对多条命中。
- D02（原 Q02，已确认）：向后兼容地扩展后端消息查询接口，支持 `around_seq`（以目标消息为中心加载前后紧邻上下文）与 `after_seq`（在历史上下文中向下加载更新消息），并在 `MessagePage` 补充 `next_after_seq`。
- D03（原 Q03，已修订，见频道 `0SH9GB6PG007J` `seq: 6`）：点击“查看上下文”定位后，消息气泡直接复用既有选中样式（`.is-selected`），不新增额外气泡定位动画样式；正文内的关键词文字高亮在搜索未关闭/未清空前持续保持，关闭或清空搜索后清除。

## Risks and review / 风险与审查记录

- 风险 1：在 `v-html` 渲染的 Markdown 中做关键词高亮如果直接字符串替换 HTML，可能破坏标签属性、URL、代码块或引入 XSS；采用基于 `markdown-it` token 与转义后纯文本片段的高亮方案，严禁替换标签属性与原始 HTML 结构。
- 风险 2：主时间线停留在历史上下文窗口（`hasNewer = true`）时，SSE/轮询实时事件若直接 `applyMessages` 追加最新消息会导致时间线出现 seq 断层；经核查 `web/src/stores/rooms.ts` 的 `applyMessages` 已有 `!snapshot.hasNewer` 保护，需在向下翻页拼接到最新页时正确同步 `hasNewer` 与 `nextAfterSeq`。
- 授权来源：用户于 2026-12-14 提出需求并调用 `/specflow` 记录任务，随后明确确认“Q01 文案A，Q02 Q03 采纳”；Intent 文档已转为 `Accepted`，进入 Plan 阶段待审。
