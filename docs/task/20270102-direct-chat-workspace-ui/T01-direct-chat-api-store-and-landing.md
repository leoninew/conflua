# Task / 子任务 T01：direct-chat-api-store-and-landing

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
