# Plan / 计划：device-workspace-cache

最后修改时间: 2026-12-10 17:17:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261210-device-workspace-cache.md`（状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`
- 授权来源：Conflua 频道 `0SF9YG9JR021D` 消息 `seq: 97`（`用户` 采纳 `seq: 94` 方案并授权按 SpecFlow 记录后连续推进实现与验证）。

## Technical decisions / 技术设计与决策

### 1. 四层存储 Key 统一注册表（`web/src/services/cacheKeys.ts`）

将全站 `conflua:*` Key 全部收口至 `web/src/services/cacheKeys.ts`，保留既有前缀确保向前/向后兼容：

- **第 1 层 · 客户端本地（跨设备共享）**：
  - `clientCacheKey(resource: "theme" | "language" | "device-label")` → `conflua:client:<resource>`（`localStorage`）
- **第 2 层 · 远端连接与移动端会话元信息**：
  - `remoteCacheKey(resource: "instances" | "current-instance" | "lan-label")` → `conflua:remote:<resource>`（`localStorage`）
  - `mobileSessionCacheKey(resource: "splash-shown")` → `conflua:mobile:<resource>`（`sessionStorage`）
- **第 3 层 · 设备级作用域（Device-Scoped）**：
  - 定义显式类型 `DeviceCacheScope = { kind: "local" } | { kind: "peer"; id: string } | { kind: "instance"; id: string }`
  - 导出 `deviceCachePrefix(scope?: DeviceCacheScope): string`：
    - `peer` → `conflua:p:${encodeURIComponent(id)}:`
    - `instance` → `conflua:i:${encodeURIComponent(id)}:`
    - `local`（含 LAN，LAN 靠独立 Origin 隔离）→ `conflua:`
    - 无参数时自动按当前激活上下文（`activePeerId.value` → `getGateInstanceId()` → `local`）解析。
  - `appCacheKey(resource, scope?)` 扩展支持 `"selected-room"`，取代 `preferences.ts:143` 的手拼 `conflua:i:${id}:app:appearance`（改调 `appCacheKey("appearance", { kind: "instance", id: storedInstanceId })`）。
- **第 4 层 · 项目 / 频道级作用域（挂在设备前缀下）**：
  - 保持既有 `roomCacheKey(roomId, resource?)` 与 `channelCacheKey(roomId, channelId, resource?)` 签名与前缀不变。

### 2. 「设备 → 项目 → 频道」持久化与恢复闭环

- 新增 `web/src/domains/room/roomSelection.ts`（与 `web/src/domains/channel/channelSelection.ts` 对称）：
  - `createRoomSelectionStorage(storage = browserStorage())` 提供 `load()` / `save(roomId)` / `remove()`，读写 `appCacheKey("selected-room")`；
  - 提供纯函数 `resolveEntryRoomId(rooms, { preferredRoomId, orderedRoomIds })`（或封装 `resolveStoredEntryRoomId(rooms, storage?)`）：
    1. 若 `preferredRoomId` 在 `rooms` 中存在，返回之；
    2. 否则按 `appCacheKey("rooms-order")` 读取已保存排序（复用 `orderItemsByIds` 或公共排序逻辑），返回排序后第一个项目 ID；
    3. 否则返回 `rooms[0]?.id`；
    4. 若存储的 `selected-room` 存在但已不在 `rooms` 中，自动调用 `remove()` 清理失效值。
- `web/src/stores/rooms.ts`：
  - 新增 `rememberRoom(roomId)`、`preferredRoomId()`、`entryRoomId()`（或集成 `roomSelectionStorage`）；
  - `evictRoom(roomId)` 中若已保存的 `selected-room === roomId`，同步清除失效缓存。
- `web/src/domains/room/RoomPage.vue`：
  - `openRoom(roomId, requestedChannelId?)` 在设置 `roomsStore.recentRoomId = roomId` 时同步持久化 `roomsStore.rememberRoom(roomId)`（确保通过 `/room/:roomId`、`/channel/:channelId` 直达或切 Tab 打开项目均记住该设备的当前项目）；
  - `initialize()` 在无 `props.roomId` 且无 `props.channelId` 且 `roomsStore.rooms.length > 0` 时，改用 `roomsStore.entryRoomId()` 取代硬编码 `roomsStore.rooms[0].id`，并在 `router.replace({ name: "room-entry", params: { roomId: targetRoomId }, query: route.query })` 时保留当前 `route.query`（含 Gate 的 `instance` 参数）；
  - 进入 `openRoom(targetRoomId)` 后继续走既有 `channelsStore.entryChannelId(targetRoomId)` 读取当前设备该项目的 `selected-channel`，自动恢复上次活跃频道。

### 3. 设备级缓存回收（`web/src/services/cacheStorage.ts`）

- 新增 `removeDeviceCacheStorage(scope: { kind: "peer" | "instance"; id: string }): void`：
  - 通过 `deviceCachePrefix(scope)` 计算前缀（严格限定非空且仅允许 `peer` / `instance`，绝不误删 `local` 或 `conflua:client:*`）；
  - 遍历 `localStorage` 与 `sessionStorage` 删除所有以该前缀开头的键。
- 接入两处设备移除入口：
  - `web/src/services/remoteContext.ts`：`forgetInstance(id)` 移除历史连接设备时调用 `removeDeviceCacheStorage({ kind: "instance", id })`；
  - `web/src/domains/remote/DesktopPeerDeleteDialog.vue`：`await deletePeer(props.target.targetId)` 成功后调用 `removeDeviceCacheStorage({ kind: "peer", id: props.target.targetId })`。

### 4. 回退与恢复

- 改动严格限定在 `web/` 内，且所有既有缓存前缀保持兼容，如遇异常可直接回滚 `web/` 对应文件而不影响后端或移动端持久化数据。

## Implementation steps / 实施步骤

1. **统一 Key 注册表**：重构 `web/src/services/cacheKeys.ts`，新增 `clientCacheKey`、`remoteCacheKey`、`mobileSessionCacheKey`、`deviceCachePrefix` 与 `appCacheKey("selected-room", scope?)`；将 `web/src/stores/preferences.ts`、`web/src/services/pairingApi.ts`、`web/src/services/remoteContext.ts`、`web/src/domains/remote/remoteNavigation.ts` 中散落的 `conflua:*` 字面量全部切换为调用 `cacheKeys.ts`。
2. **实现设备级缓存清理**：更新 `web/src/services/cacheStorage.ts` 新增 `removeDeviceCacheStorage()`，接入 `remoteContext.ts`（`forgetInstance`）与 `DesktopPeerDeleteDialog.vue`（`deletePeer` 成功后）。
3. **实现「设备 → 项目 → 频道」恢复闭环**：新增 `web/src/domains/room/roomSelection.ts`，更新 `web/src/stores/rooms.ts` 与 `web/src/domains/room/RoomPage.vue`（记住 `selected-room`、按优先级恢复入口项目、保留 `route.query`、`evictRoom` 清理失效记录）。
4. **补充与更新单元测试**：
   - `web/tests/services/cacheKeys.test.ts`（覆盖四层 Key 与显式 `scope` 前缀）；
   - 新增 `web/tests/services/cacheStorage.test.ts`（覆盖 `removeDeviceCacheStorage` 仅清理目标设备 `peer`/`instance` 前缀，不误伤其他设备与 `conflua:client:*`）；
   - 新增 `web/tests/domains/room/roomSelection.test.ts`（覆盖 `selected-room` 持久化、失效清理、`rooms-order` 回退、`rooms[0]` 兜底以及多设备作用域切换恢复）；
   - 更新 `web/tests/stores/rooms.test.ts`、`web/tests/services/remoteContext.test.ts`（覆盖 `forgetInstance` 回收设备缓存与 `evictRoom` 清除 `selected-room`）。
5. **质量门禁验证**：在 `web/` 下实测 `typecheck`、`eslint . --max-warnings=0`、`prettier --check`、`vitest run`；主责审查 diff 后执行 `pnpm build` 刷新 `web/dist` 并补写 `docs/verification/20261210-device-workspace-cache.md`。

## Tasks and coordination / 子任务与协调

小变更采用单一总计划直接协调，动态状态同步维护在 Conflua 频道 `0SF9YG9JR021D` 任务 `T17`。

- 方案修订、权威协调根与主责：`rev-1`、`D:/SourceCodes/mywork/conflua`、`产品（0SFZV8QNC00HS）`
- 阶段授权：`Intent + Plan + Implementation + Verification` 连续推进（频道 `0SF9YG9JR021D` `seq: 97`）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T17 (`0SG1K2XKC00QW`) | 本总计划 `docs/plan/20261210-device-workspace-cache.md` | 无（基线 `df447d9`，与未提交的 `T16` Python 脚本目录隔离） | `web/` 缓存 Key 统一、设备级项目/频道恢复与设备缓存回收及单测（覆盖 `A01`–`A05`） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T17 (`0SG1K2XKC00QW`) | done | 前端开发 (`0SFZYJP6M03QY`) | A1 | `df447d9`（独占 `web/`，已交付） | 已审查通过（见 `docs/verification/20261210-device-workspace-cache.md`） |

- 集成顺序与责任：`@前端开发` 独占 `web/` 实施并自测，完成后回报主责 `产品` 审查真实 diff、复跑全量门禁与 `pnpm build`、写入 `docs/verification/20261210-device-workspace-cache.md`。
- 分配历史：
  - `2026-12-10 17:06`：`T17` / `A1` 派发给 `前端开发（0SFZYJP6M03QY）`，依据频道 `0SF9YG9JR021D` `seq: 97`。
  - `2026-12-10 17:17`：`T17` / `A1` 审查通过，全量门禁与 `web/dist` 构建验证完成。

## Checks and review / 检查与审查记录

- 必跑检查入口（`web/`）均已独立复跑通过：
  - `git diff --check`：无异常
  - `rg -n "conflua:" web/src/`：仅 `web/src/services/cacheKeys.ts` 含前缀字面量
  - `corepack pnpm run typecheck`：通过（0 errors）
  - `corepack pnpm exec eslint . --max-warnings=0`：通过（0 errors, 0 warnings）
  - `corepack pnpm run format`：通过（All matched files use Prettier code style!）
  - `corepack pnpm run test`：通过（99 test files，727 passed）
  - `corepack pnpm build`：通过（已刷新 `web/dist/`）
- 详细验收证据见 `docs/verification/20261210-device-workspace-cache.md`。
