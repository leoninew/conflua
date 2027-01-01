# Task / 子任务 T01：direct-chat-api-store-and-landing

最后修改时间: 2027-01-02 01:48:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-workspace-ui.md`、`docs/plan/20270102-direct-chat-workspace-ui.md`（Rev 1，对应频道任务 `T22`，父任务 `T6`）
- **交付目标与验收**：完成直聊 HTTP/SSE 客户端、Pinia `useDirectChatStore`（进行中轮次缓冲、SSE 增量与落库原子去重、多端切换清理）及无普通项目时默认落地至内置「对话 / Chats」默认频道，满足验收 `A01`、`A04` 数据层要求。
- **可写范围与前置依赖**：
  - 前置依赖：意图 2（`T2`）验收提交
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/services/{roomApi,directChatApi}.ts`
    - `web/src/stores/{directChat,remoteSession}.ts`
    - `web/src/domains/room/{roomSelection,useRoomDataSync,roomEventUpdates}.ts`
    - `web/src/router/index.ts`
    - `web/tests/{services,stores,router}/**`
- **实施步骤与检查入口**：
  1. 在 `web/src/services/roomApi.ts` 补齐 `RoomMessage` 的可选 `messageKind` / `directMeta` 字段；新建 `web/src/services/directChatApi.ts` 封装直聊状态读取、发送（含可选 `contextRef`）、更新模型选择与中断请求。
  2. 新建 `web/src/stores/directChat.ts`（并接入 `resetInstanceStores`）：
     - 按 `channelId` 维护当前直聊选择（`runtime / model / reasoningEffort / sessionId / presence`）与正在进行的 `activeTurn`（正文、步骤列表、`turnId`、`status`、`error`）；
     - 接入频道 SSE 事件（`direct_stream_delta` / `direct_stream_step` / `direct_stream_finished`），支持页面刷新/重连通过 `fetchDirectState` 回放进行中内容；
     - 收到对应 `turnId` 的持久化消息时原子清理进行中流式占位，杜绝双份渲染或闪烁。
  3. 调整 `roomSelection.ts` 与 `useRoomDataSync.ts`：当访问 `/` 且无有效上次项目或列表仅含内置默认项目时，直接打开内置「对话 / Chats」默认频道（仅网络加载错误时保留重试空态）。
  4. 补充 `directChatApi`、`useDirectChatStore`（流式增量→落库去重、错误/中断收尾、切主机重置）及冷启动落地单测。
  5. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基线 `develop @ bde0a92f`（未执行 `git commit`，未改动 `crates/**` 或 `src/`）
- 实际变更与偏差：
  1. `web/src/services/roomApi.ts`：新增 `MessageKind = "chat" | "system_notice"`、`DirectMessageMeta`，为 `RoomMessage` 补齐可选 `messageKind` / `directMeta`。
  2. `web/src/services/directChatApi.ts`（新增）：完整对齐 `crates/conflua-http/src/routes/direct.rs`、`direct_stream.rs` 与 `direct_bridge.rs`，封装 `fetchDirectState`、`sendDirectMessage`（白名单字段序列化，绝不发送 `images` 或未知字段以适配 `deny_unknown_fields`）、`updateDirectSelection`、`interruptDirectTurn`、`isDirectStreamEvent` 及基于 `fetch` 的 SSE 客户端 `subscribeDirectStream`（复用 `DEVICE_HEADER = "X-Conflua-Device"` 与 `resolveTargetApiUrl`，兼容本地 / 桌面 Peer / 局域网 / Gate，支持 `direct_state` 缺省 `type` 合成与 401 `grant_revoked`/`grant_missing` 自动断开）；步骤类型直接复用 `ConfluaMcpSummary`、`ActivityPlanEntry`。
  3. `web/src/stores/directChat.ts`（新增）与 `web/src/stores/remoteSession.ts`：实现 Pinia `useDirectChatStore` 并接入 `resetInstanceStores`。按 `channelId` 维护 `state`、`activeTurn`、`lastOutcome`、`loading`/`sending`/`interrupting`/`error` 与有界 `settledTurnIds`/`settledMessageIds`（上限 64）；提供 `applyStreamEvent`、`reconcileMessages`、`loadState`、`sendMessage`、`updateSelection`、`interrupt`、`subscribe`/`unsubscribe`、`clearOutcome`、`clearChannel`、`reset`。支持 `delta`/`step` 乱序先于 `started`、`loadState` 不截断较新本地增量、落库与 `direct_stream_finished` 任意先后顺序同 tick 原子去重（防复活/防双份），无 `messageId` 的 `failed`/`cancelled` 保留错误与结果态供 UI 展示与重试。
  4. `web/src/domains/room/roomSelection.ts` 与 `web/src/domains/room/useRoomDataSync.ts`：`resolveEntryRoomId` 在无有效 `preferredRoomId` 时优先落地内置 `roomKind === "direct"` 项目（保留有效上次选择与旧主机回退顺序）；`useRoomDataSync` 在打开直聊频道时非阻塞拉取 `directChatStore.loadState(channelId)` 并通过 `{ flush: "sync" }` watch 在消息到达同 tick 调用 `directChatStore.reconcileMessages`。
  5. 单测：`web/tests/services/directChatApi.test.ts`（新增）、`web/tests/stores/directChat.test.ts`（新增）、更新 `web/tests/stores/remoteSession.test.ts` 与 `web/tests/domains/room/roomSelection.test.ts`。
  6. 偏差说明：未修改不在 T01 可写范围内的 `web/src/services/roomEvents.ts` 与 `web/src/domains/room/useRoomEventStream.ts`（见下方风险提示，建议 T02/T03 接线时一并处理）。
- 检查结果（`cd web && corepack pnpm ...`，匹配 `pnpm@10.34.9`）：
  - `corepack pnpm run typecheck`：通过（0 errors）
  - `corepack pnpm run lint`：通过（0 errors / 0 warnings）
  - `corepack pnpm run format`：通过（`All matched files use Prettier code style!`）
  - `corepack pnpm run test`：通过（`236 passed (236)`、`1567 passed (1567)`；定向 4 个文件带 `--silent=false --no-color` 实跑 `0` 条 `[Vue warn]`）
  - `git diff --check -- web/`：通过
- 风险与阻塞：
  - **T02/T03 接线必看**：后端 `crates/conflua-http/src/routes/rooms/events_ws.rs:536` 会直接将 `direct_stream_*` 帧（无 `events`/`nextEventId` 字段）推送到既有频道 WS `/api/channel/{channelId}/event/stream`。当前 `web/src/services/roomEvents.ts` 默认把所有 WS 帧当作 `RoomEventPage`，在 T02/T03 真正启用直聊实时流时需在 `roomEvents.ts`（及 `useRoomEventStream.ts`）中识别 `isDirectStreamEvent(parsed)` 并分流至 `useDirectChatStore().applyStreamEvent(...)`（或跳过以免覆盖 `afterEventId`），避免 WS 游标损坏。
