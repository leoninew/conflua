# Intent / 意图：device-workspace-cache

最后修改时间: 2026-12-10 17:05:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：用户在多设备间切换（PC 本机 ↔ 远端 Peer、Gate 下多 PC 实例切换、Android 切换 LAN/Gate 网关或冷启动回根路径 `/`）时，预期自动回到目标设备上次打开的项目与频道。目前仅持久化了「项目 → 频道」（`selected-channel`），未持久化「设备 → 项目」（`roomsStore.recentRoomId` 仅存内存，切换设备调用 `resetInstanceStores()` 或刷新即清零），`RoomPage.initialize()` 在无 `roomId` 时固定落回 `roomsStore.rooms[0]`。同时，前端存储 Key 散落在 5 个模块并存在手拼实例前缀（`preferences.ts`）以及移除远端设备时未回收该设备缓存的问题。
- **目标**：
  1. 按设备作用域持久化并恢复上次打开的项目（配合既有按设备隔离的频道选择，形成「设备 → 项目 → 频道」完整恢复闭环）；
  2. 将全站 Web 存储 Key 统一收口到 `web/src/services/cacheKeys.ts` 作为单一事实源，保持向后兼容既有缓存前缀，不破坏用户已保存的排序、已读状态与 DAG 位置；
  3. 移除 Gate 已连接设备或删除桌面远端 Peer 时，自动回收对应设备命名空间下的 `localStorage` / `sessionStorage` 残留数据。

## Scope / 范围

- **本轮交付（限定 `web/` 与 SpecFlow 文档）**：
  - 统一 `web/src/services/cacheKeys.ts` 的四层作用域 Key 契约（客户端本地、远端连接/会话元信息、设备级、项目/频道级），并消除分散硬编码与手拼前缀；
  - 新增设备级 `selected-room` 持久化与恢复（优先级：当前设备 `selected-room` → 当前设备 `rooms-order` 首项 → `rooms[0]`），接入 `RoomPage.vue`、`rooms.ts`；
  - 新增 `removeDeviceCacheStorage()` 并在 `forgetInstance()` 与 `DesktopPeerDeleteDialog.vue` 中触发设备级缓存清理；
  - 补齐/更新对应单元测试并通过全量类型检查、lint、format、test 与 `web/dist` 构建。
- **非本轮范围**：
  - 不改动后端 Python（`src/`）、Go Gate（`gate/`）与 Android 原生壳（`mobile/`）；
  - 不迁移推翻既有 `conflua:` / `conflua:p:<peerId>:` / `conflua:i:<instanceId>:` 命名空间前缀，避免丢失用户存量数据。

## Acceptance criteria / 验收标准

- A01：在设备 A 打开项目 P2 下的活跃频道 C3 后，切至设备 B（PC 切 Peer、Gate 切实例或重新进入 `/`），进入设备 B 上次打开的项目与频道（首次访问则按 `rooms-order` 首项或 `rooms[0]`）；再切回设备 A 时，自动精准回到设备 A 的项目 P2 与频道 C3。
- A02：若设备记忆的 `selected-room` 已被删除或不在服务端返回的 `rooms` 列表中，加载时自动清除失效记录，并优先回退至当前设备 `rooms-order` 排序后的第 1 个项目，再回退 `rooms[0]`；删除当前项目时同步清理对应 `selected-room`。
- A03：全站 `web/src/` 中全部 `conflua:*` 存储 Key 均由 `web/src/services/cacheKeys.ts` 统一声明与生成，消除 `preferences.ts` 手拼 `conflua:i:<id>:app:appearance` 及散落常量重复。
- A04：移除 Gate 已连接设备（`forgetInstance`）或删除桌面远端 Peer 后，该设备命名空间（`conflua:i:<id>:` 或 `conflua:p:<id>:`）在 `localStorage` 与 `sessionStorage` 中的残留条目全部清除，且不影响其他设备与客户端本地设置（`conflua:client:*`）。
- A05：`web/` 下 `typecheck`、`eslint --max-warnings=0`、`prettier --check`、`vitest` 与 `pnpm build` 全部通过，无回归。

## Workload and decomposition / 工作量与拆分

- 全部改动集中在 `web/` 单一前端域，模块边界高度内聚且共享 `cacheKeys.ts` 类型签名，拆分子任务反而增加跨文件协调成本。按 SpecFlow 规则使用单一总计划（`docs/plan/20261210-device-workspace-cache.md`）+ 1 个 Conflua 频道任务（`T17`）派发给 `@前端开发` 执行。

## Questions and decisions / 未决问题与决定

- D01（命名空间兼容性）：保留既有设备前缀 `conflua:`（本机/LAN）、`conflua:p:<peerId>:`（桌面 Peer）、`conflua:i:<instanceId>:`（Gate 实例）并由 `cacheKeys.ts` 统一封装，不破坏存量用户数据。
- D02（归档频道策略）：延续现有 `channelsStore.remember()` 规则，仅记住活跃频道，避免恢复时落入只读归档频道。

## Risks and review / 风险与审查记录

- **风险**：Gate 模式下根路由 `/` 跳转至 `room-entry` 时需保留 `route.query`（含 `instance`），避免触发多余守卫重定向；设备切换时 `resetInstanceStores()` 与 `RoomPage.initialize()` 的执行顺序需确保读写使用最新激活设备的命名空间。
- **用户授权**：Conflua 频道 `0SF9YG9JR021D`（`12010`）消息 `seq: 91`（提出缓存审视与恢复目标）→ `seq: 94`（提交分析与四层 Key 方案）→ `seq: 97`（`用户` 明确回复「采纳分析，`$conflua:specflow` 记录任务后推进实现」，授权连续推进 Intent → Plan → Implementation → Verification）。
