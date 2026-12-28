# Task / 子任务 T02：frontend-read-cursors-and-ui

最后修改时间: 2026-12-29 00:03:30

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：`docs/intent/20261228-read-cursors-sync.md`、`docs/plan/20261228-read-cursors-sync.md`（Rev 1，频道任务 `T2` / `0SNXXEHS00DS5`）
- 交付目标与验收：
  - `A03`：`channelApi.ts` 与 `navigationActivity.ts` 接入服务端 `seenSeq` 同步、展示时乐观消点 + 250ms 防抖合并上报 `PATCH /api/channel/read-cursors`、失败保留重试不阻塞 UI、远端切换 `reset()` 完整清理防抖定时器与待报队列。
  - `A04`：兼容旧版无 `seenSeq` 远端设备自动降级回 `localStorage` 逻辑；旧版降级模式下连接 Desktop Peer 且 `activePeer.value?.serverDeviceId` 非空时，已读缓存按 `{ kind: "instance", id: serverDeviceId }` 归一化（同一设备的 LAN/Gate 共享本地游标，且不破坏 `channelCacheKey` 既有默认签名与 `remoteSession.test.ts`）。
  - `A05`：在 `RoomSwitcher`、`RoomOverviewDialog`、`RoomOverviewItem`、`MobileRoomPicker`、`ChannelBar`、`AppIcon` 补齐按频道、按房间及全局「标为已读 / 全部标为已读」入口与中英文文案（`zh-CN.ts` / `en.ts`）。
- 可写范围与前置依赖：
  - 仅修改 `web/**` 文件及本任务文档的交付章节；严禁修改 `src/**` 与 `tests/**`。
  - 主要文件范围：
    - `web/src/services/channelApi.ts`
    - `web/src/stores/navigationActivity.ts`
    - `web/src/components/AppIcon.vue`
    - `web/src/domains/room/RoomSwitcher.vue`
    - `web/src/domains/room/RoomOverviewDialog.vue`
    - `web/src/domains/room/RoomOverviewItem.vue`
    - `web/src/domains/room/MobileRoomPicker.vue`
    - `web/src/domains/channel/ChannelBar.vue`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 对应单测：`web/tests/services/channelApi.test.ts`、`web/tests/stores/navigationActivity.test.ts`、`web/tests/stores/remoteSession.test.ts` 及相关组件单测（`RoomSwitcher` / `ChannelBar` / `MobileRoomPicker` / `RoomOverviewDialog` 等）。
- 实施步骤与检查入口：
  1. 扩展 `channelApi.ts` 类型与 `patchChannelReadCursors()`。
  2. 升级 `navigationActivity.ts` 实现服务端同步模式、乐观消点与防抖批量上报、失败回补重试、`markChannelRead` / `markRoomRead` / `markAllRead`、以及旧版无 `seenSeq` 自动降级与 `serverDeviceId` 归一化作用域。
  3. 补齐 `check-check` 图标、中英文文案及桌面/移动端一键标为已读 UI 交互。
  4. 补齐/更新前端单测并运行：
     - `cd web && corepack pnpm run typecheck`
     - `cd web && corepack pnpm run lint`
     - `cd web && corepack pnpm run format`
     - `cd web && corepack pnpm run test`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`，分支 `develop`（基线 `cbf5189e`）；严格限定在 `web/**` 及本任务文档，未触碰 `src/**`、`tests/**` 及未跟踪目录 `target/`。
- **实际变更与偏差**：无偏差，按计划完成全部 3 项验收目标（`A03`、`A04`、`A05`）：
  1. `web/src/services/channelApi.ts`：`ChannelMessageHead` 新增可选 `seenSeq?: number`；新增 `ReadCursorUpdate` 与 `patchChannelReadCursors(cursors)`（调用 `PATCH /api/channel/read-cursors`，空数组短路返回 `[]`，超大批次按 2000 项分片）。
  2. `web/src/stores/navigationActivity.ts`：
     - 服务端同步模式：任一非空 `heads` 含数值 `seenSeq` 时启用（空数组不锁定模式）；每次 `apply` 以 `Math.max(seen, row.seenSeq)` 单调同步服务端水位（他端已读自动消点）；`presented()` 可见且推进时立即乐观消点并通过 250ms 防抖合并批量上报；失败时保留未被更大值覆盖的待报项并在后续 `apply` / 操作时收敛，遇远端吊销错误（`isRemoteRevocationError`）触发 `notifyRemoteRevoked` 并清空待报与轮询；`reset()` 清理定时器、待报队列、在途标记与 `serverSynced` 并递增 `activeGeneration`，绝不跨设备串写。
     - 旧版远端兼容降级模式（无 `seenSeq`）：回退 `localStorage` 基线与 `seen-seq`；Desktop Peer 且 `activePeer.value?.serverDeviceId?.trim()` 非空时显式传入 `{ kind: "instance", id: serverDeviceId }` 作用域，让同设备 LAN/Gate Peer 共享本地游标，同时未改动 `channelCacheKey` 既有默认前缀契约（`remoteSession.test.ts` 全通过）。
     - 新增 `markChannelRead(roomId, channelId)`、`markRoomRead(roomId)`、`markAllRead()`：从当前 `heads` 收集需推进项，乐观消点并立即批量上报（降级模式推进本地 `seen-seq`）。
  3. 一键标为已读 UI 与双语文案：
     - `web/src/components/AppIcon.vue` 新增 `check-check`（Lucide `CheckCheck`）；
     - `web/src/domains/room/RoomSwitcher.vue`、`RoomOverviewItem.vue`、`MobileRoomPicker.vue` 房间 `...` 菜单在存在未读频道（`activity.unread.has(room.id)`）时展示「标记已读」；
     - `web/src/domains/room/RoomOverviewDialog.vue` 与 `MobileRoomPicker.vue` 底部在全局存在未读（`activity.unread.size > 0`）时展示「全部标为已读」；
     - `web/src/domains/channel/ChannelBar.vue` 在 `RoomSidebarSection` 的 `#actions` 插槽（当前房间有其他未读频道时）展示「标记本项目已读」图标按钮，在未读活跃频道（默认/自定义）的 `...` 菜单顶部增加「标记已读」；
     - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补齐 `navigation.markRoomRead`、`navigation.markAllRead`、`channel.markRead`、`channel.markRoomRead` 及对应 `aria-label` / `title`。
  4. 单测补齐：`web/tests/services/channelApi.test.ts`、`web/tests/stores/navigationActivity.test.ts`、`web/tests/domains/channel/ChannelBar.test.ts`、`web/tests/domains/room/RoomOverviewDialog.test.ts`、`web/tests/domains/room/MobileRoomPicker.test.ts`。
- **检查结果**：
  - `cd web && corepack pnpm run typecheck`：通过
  - `cd web && corepack pnpm run lint`：通过
  - `cd web && corepack pnpm run format`：通过
  - `cd web && corepack pnpm run test`：通过（`195` 个测试文件、`1286` 条用例全部通过，含 `remoteSession.test.ts` 与 `i18n.test.ts`）
  - `git diff --check -- web`：通过（无空白错误）
- **风险与阻塞**：无。
