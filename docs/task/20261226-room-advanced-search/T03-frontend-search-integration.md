# Task / 子任务 T03：frontend-search-integration

最后修改时间: 2026-12-27 09:51:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：[20261226-room-advanced-search.md](../../intent/20261226-room-advanced-search.md)、[20261226-room-advanced-search.md](../../plan/20261226-room-advanced-search.md)（修订 1），对应频道任务 `T4`（`0SN8Q5EBG0466`，父任务 `T1` `0SN8Q3HS4069Q`）。
- **交付目标与验收**：完成前端消息查询接口参数序列化、`useRoomSearch` 集成查询解析与分页透传，并将 `highlightTerms` 接入 `RoomSearchPanel` 与 `MessageTimeline`，全程保持 UI 与交互零改动；满足 `A05`、`A06`、`A07`（前端集成）。
- **可写范围与前置依赖**：直接前置依赖 `T01`（`T2`）与 `T02`（`T3`）。可写文件严格限定于：
  - `web/src/services/roomApi.ts`
  - `web/src/domains/room/useRoomSearch.ts`
  - `web/src/domains/room/RoomSearchPanel.vue`
  - `web/src/domains/room/MessageTimeline.vue`
  - `web/src/domains/room/RoomPage.vue`
  - `web/tests/services/roomApi.test.ts`
  - `web/tests/domains/room/useRoomSearch.test.ts`
  - 本任务文档。
- **共享约束（硬红线）**：
  - **严格禁止修改** `web/src/domains/room/RoomConversationHeader.vue`、`web/src/domains/room/room-conversation.css`、`web/src/domains/room/room-responsive.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 与后端代码。
  - `search.keyword` 继续保存已提交的原始查询串，保证 `RoomConversationHeader` 的展开态与 `Enter`/`Shift+Enter` 步进逻辑 100% 兼容。
- **实施步骤与检查入口**：
  1. 更新 `web/src/services/roomApi.ts`：
     - 扩展 `MessageQuery` 类型（`senderIds`、`excludeSenderIds`、`recipientIds`、`excludeRecipientIds`、`groupIds`、`excludeGroupIds`、`groupNames`、`excludeGroupNames`、`terms`、`excludeTerms`、`after`、`before`、`seqMin`、`seqMax`、`hasReply`、`hasCode`、`hasImage`）；
     - 实现安全的参数序列化：包含可重复数组参数时使用 `URLSearchParams` 逐项 `append`（避免 Axios 生成 `sender_id[]` 导致 FastAPI 无法绑定），纯标量查询保持既有契约与单测兼容。
  2. 更新 `web/src/domains/room/useRoomSearch.ts`：
     - `RoomSearchOptions` 新增可选读取器 `members?: () => readonly Member[]`、`groups?: () => readonly MemberGroup[]`、`humanDisplayNames?: () => readonly string[]`；
     - 新增状态 `highlightTerms = ref<string[]>([])` 与 `activeFilters = ref<MessageQuery | null>(null)`；
     - `submitSearch` 调用 `resolveRoomSearchQuery(trimmed, ...)`：
       - 设置 `keyword.value = trimmed`、`highlightTerms.value = resolved.highlightTerms`、`resultsOpen.value = true`；
       - 若 `resolved.unsatisfiable`，取消在途请求并将 `results`/`hasMore`/`nextBeforeSeq`/`error`/`activeFilters` 重置为空态，直接返回不发 HTTP 请求；
       - 否则保存 `activeFilters.value = resolved.filters` 并调用 `fetchRoomMessages(roomId, { ...resolved.filters, limit: SEARCH_PAGE_SIZE }, signal, channelId)`；
     - `loadMoreResults` 复用 `activeFilters.value` 与 `beforeSeq` 翻页；
     - `clearResults` / `resetSearch` / `closeSearch` 同步重置 `highlightTerms` 与 `activeFilters`。
  3. 更新 `RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue`：
     - `RoomSearchPanel.vue` 增加可选 prop `highlightTerms?: readonly string[]`，向 `buildSearchSnippet` 传入 `props.highlightTerms ?? props.keyword`（DOM 结构与样式零变化）；
     - `MessageTimeline.vue` 将 `highlightKeyword` prop 类型放宽为 `string | readonly string[]`（DOM 结构与样式零变化）；
     - `RoomPage.vue` 向 `useRoomSearch` 传入 `members: () => snapshot.value?.members ?? []`、`groups: () => orderedGroups.value`、`humanDisplayNames`（含 `preferences.userName`、`t("member.you")`、`"用户"`、`"You"`、`"me"`、`"我"`），向 `RoomSearchPanel` 传 `:highlight-terms="search.highlightTerms.value"`，向 `MessageTimeline` 传 `:highlight-keyword="search.highlightTerms.value"`；`RoomConversationHeader` 绑定保持原样不动。
  4. 补齐单元测试：
     - `web/tests/services/roomApi.test.ts`：校验可重复查询参数以标准 `URLSearchParams`（无 `[]` 后缀）序列化及原有参数向后兼容；
     - `web/tests/domains/room/useRoomSearch.test.ts`：覆盖 `sender:` + 多词查询、纯过滤查询（`highlightTerms` 为空）、不可满足查询本地空态短路（不调 `fetchRoomMessages`）、`loadMoreResults` 透传完整过滤条件、`Enter`/`Shift+Enter` 步进与关闭清空。
  5. 必跑检查：
     - `cd web && corepack pnpm format`
     - `cd web && corepack pnpm lint`
     - `cd web && corepack pnpm typecheck`
     - `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `41de43a3`）。
- **实际变更与偏差**：无范围偏差，全部变更严格位于可写范围（5 个源码文件 + 2 个单测文件），未修改 `RoomConversationHeader.vue`、CSS 与 i18n 文件：
  - `web/src/services/roomApi.ts`：扩展 `MessageQuery` 结构化筛选字段，并在包含结构化字段时通过 `URLSearchParams` 逐项 `append` 序列化可重复查询参数（无 `[]` 后缀，兼容 FastAPI），纯标量调用保持既有对象结构零回归。
  - `web/src/domains/room/useRoomSearch.ts`：接入 `resolveRoomSearchQuery`，保持 `keyword` 为原始提交查询串以兼容顶栏步进判定，新增 `highlightTerms` 与 `activeFilters`；不可满足查询本地短路为空结果不发请求，`loadMoreResults` 翻页复用 `activeFilters`。
  - `web/src/domains/room/RoomSearchPanel.vue`、`MessageTimeline.vue`、`RoomPage.vue`：透传 `snapshot.members`（含软删）、`orderedGroups`、`humanDisplayNames` 与 `highlightTerms` 至摘要及正文高亮（零 DOM/样式/文案改动）。
  - `web/tests/services/roomApi.test.ts`、`web/tests/domains/room/useRoomSearch.test.ts`：补齐 `URLSearchParams` 序列化断言、多条件/纯过滤/分页保持与不可满足本地短路单测。
- **检查结果**：
  - `cd web && corepack pnpm format`：通过（All matched files use Prettier code style）
  - `cd web && corepack pnpm lint`：通过（0 errors / 0 warnings）
  - `cd web && corepack pnpm typecheck`：通过（`vue-tsc --build` exit 0）
  - `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color`：通过（185 passed / 1192 passed，无警告）
- **风险与阻塞**：无。
