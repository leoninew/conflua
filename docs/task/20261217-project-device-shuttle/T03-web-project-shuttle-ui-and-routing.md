# Task / 子任务 T03：web-project-shuttle-ui-and-routing

最后修改时间: 2026-12-17 09:10:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-project-device-shuttle.md`、`docs/plan/20261217-project-device-shuttle.md`（任务 ID：`T03`，方案修订：`rev1`）
- 交付与验收：
  - `Room.repositoryKey` 类型接入、`GET /local/remote-peers/projects` 客户端、Android 3 个新壳桥接封装及失败事件监听、H5 Gate 本地项目索引缓存与清理；
  - 统一「同项目跨设备穿梭」领域与状态模块（`projectShuttle.ts` + `useProjectShuttle.ts`），支持 PC 本地、Android 原生壳、H5 同 Gate 三端数据源，仅在拥有同一 `repositoryKey` 的去重设备数 ≥ 2 时显现；
  - **PC 端入口**：`RoomConversationHeader.vue` 右侧搜索按钮旁紧凑穿梭按钮与下拉列表（聊天室 / 任务双 Tab 均可用，搜索展开窄屏自动收敛，统一弹出列表）；
  - **移动端入口**：`App.vue` 顶栏设备切换 `[🖥]` 左侧紧凑穿梭按钮 + `AppSheet` 底部抽屉（接入 `useBackHandler`）；
  - `App.vue` `switchTarget` 与 `DesktopPeerModals` 配对回调支持带目标 `roomId` + `repositoryKey` 定向落地，`useRoomDataSync` 支持 `roomId` 失效时按 `?repo=` 重匹配与优雅回落；
  - 中英文 i18n 文案与 Vitest 单测覆盖；
  - 验收覆盖：`A03`、`A04`（前端侧）、`A05`、`A06`、`A07`（前端门禁部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（按总计划 §1–§4 冻结契约与 `T01`/`T02` 并行实现）。
  - **可写文件范围（仅限 `web/`）**：
    - `web/src/services/roomApi.ts`
    - `web/src/services/remotePeersApi.ts`
    - `web/src/services/capacitorShellInfo.ts`、`web/src/services/capacitorShell.ts`
    - `web/src/services/cacheKeys.ts`、`web/src/services/cacheStorage.ts`、`web/src/services/remoteContext.ts`（如需在 `forgetInstance` 清缓存）
    - `web/src/domains/remote/projectShuttle.ts`（新增）、`web/src/domains/remote/useProjectShuttle.ts`（新增）、`web/src/domains/remote/ProjectDeviceShuttle.vue`（新增）
    - `web/src/domains/remote/desktopPeerSwitcher.ts`、`web/src/domains/remote/DesktopPeerModals.vue`
    - `web/src/domains/room/RoomConversationHeader.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/useRoomDataSync.ts`、`web/src/domains/room/room-conversation.css`
    - `web/src/App.vue`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/src/` 下对应 `*.test.ts` 单测文件
  - **共享约束**：禁止修改 `src/`、`mobile/`、`gate/`；严格遵守现有 `6px` 小圆角语义 Token 与 Reka UI 规范；不得把单设备项目渲染出穿梭入口；不得在 H5 并发查询其他 Gate 设备时误触发当前设备的授权吊销。
- 技术方案与检查：
  1. **服务与桥接层**：
     - `roomApi.ts`：`Room` 新增可选 `repositoryKey?: string | null`；新增 `fetchRoomsForGateDevice(serverDeviceId, signal)`（显式携带 `headers: { [DEVICE_HEADER]: serverDeviceId }`，复用 `api.ts` target 隔离防 401 误吊销当前设备）；
     - `remotePeersApi.ts`：新增 `fetchPeerProjectsIndex(options?: { refresh?: boolean; signal?: AbortSignal })` 并做契约校验；
     - `capacitorShellInfo.ts` / `capacitorShell.ts`：封装 `syncAndroidDeviceProjects`、`getAndroidDeviceProjectsIndex`、`connectAndroidDeviceProject`、`onAndroidDeviceProjectSwitchResult`（优雅处理旧版 Android 壳方法不存在）；
     - `cacheKeys.ts` / `cacheStorage.ts`：新增 `remoteCacheKey("project-index")` 并在 `forgetInstance` 清除对应 `serverDeviceId` 记录。
  2. **核心穿梭领域与组合式（`projectShuttle.ts` + `useProjectShuttle.ts`）**：
     - 纯函数根据 `currentRoom.repositoryKey` 精确过滤并按设备聚合生成 `ShuttleDeviceEntry[]`（同设备多个副本保留全部并附 `formatProjectPathSummary` 区分；仅当去重设备数 ≥ 2 时 `visible = true`）；
     - `provideProjectShuttle`（挂载于 `App.vue`，同时供移动端顶栏与桌面 `RoomConversationHeader` 消费，避免重复请求）：
       - PC 本地：拉取 `/local/remote-peers/projects`，打开菜单时 `?refresh=true` 刷新；切换走 `checkPeerAccess`（或直接校验 `preferredTargetId`）→ `authorized` 调 `switchTarget(target, { roomId, repositoryKey })`，`unpaired`/`revoked` 调 `openPairing(..., { navigateOnSuccess: true, roomId, repositoryKey })`，`offline` 弹 Toast 停留原页；
       - Android：在 `roomsStore.rooms` 更新后同步至 `syncAndroidDeviceProjects`，从 `getAndroidDeviceProjectsIndex()` 读取全设备索引，切换调 `connectAndroidDeviceProject` 并监听失败事件；
       - H5 Gate：在 `roomsStore.rooms` 更新后写本机索引，对 `knownInstances` 中其他设备并发轻查并缓存，切换走 `probeGateTarget` → `authorized` 切实例直跳 `/room/:roomId?device=<id>&repo=<key>`，`unpaired`/`revoked` 跳 `/remote/pair?device=<id>&redirect=/room/<roomId>?repo=<key>`，`offline` 弹 Toast 停留原页；
       - 同设备多副本切换：直接 `router.push({ name: "room-entry", params: { roomId } })`。
  3. **路由定向与 `?repo=` 兜底（`App.vue` + `useRoomDataSync.ts`）**：
     - `App.vue` `switchTarget` 新增可选 `destination?: { roomId: string; repositoryKey?: string }`，切 Peer 时路由直接到目标 `room-entry`（携带 `repo` query）；
     - `useRoomDataSync.initialize()` 在 `routeProps.roomId` 不存在于 `roomsStore.rooms` 且存在 `route.query.repo` 时，按 `room.repositoryKey === repo` 自动重匹配；仍未找到则弹 Toast 提示并优雅回落 `roomsStore.entryRoomId()`；成功进入后在跳转 `/channel/:channelId` 时剥离临时 `repo` query。
  4. **跨端入口 UI（`ProjectDeviceShuttle.vue` + `RoomConversationHeader.vue` + `App.vue`）**：
     - **PC 端（`!mobile`）**：放于 `RoomConversationHeader.vue` `.conversation-title-actions` 搜索按钮 / 新建任务按钮左侧，在 `chat` 与 `tasks` Tab 均展示；搜索展开且容器较窄时自动折叠为紧凑图标态，不挤压搜索框；点击统一向下弹出 `DropdownMenu`（顶部仓库简名、按设备列出在线态与当前勾选、同设备多副本附目录末段路径）；
     - **移动端（`mobile`）**：放于 `App.vue` 顶栏 `showHeaderDeviceSwitcher` 区域中设备切换按钮（`[🖥]`）**左侧**；点击拉起 `AppSheet`（接入 `useBackHandler`）展示同项目设备列表与切换。
  5. **检查入口**：
     - `pnpm --dir web typecheck`
     - `pnpm --dir web lint`
     - `pnpm --dir web format:check`
     - `pnpm --dir web test`
     - `pnpm --dir web build`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-project-device-shuttle.md`（`rev1`）；频道任务 `T3`（`0SJ65NV20021V`）；分配编号 `D03`；执行者 `前端开发`（`0SJ69ECSC00B0`）；授权依据：频道 `0SJ6011ZR03KF` 消息 `#8`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`，按总计划 `rev1` 契约与 `T01`/`T02` 并行。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ6011ZR03KF` 定向 `@产品` 回报。
- 接收记录：`2026-12-17 09:12` `前端开发`（`0SJ69ECSC00B0`）已接单开工，工作区 `D:/SourceCodes/mywork/conflua-1217`（分支 `conflua/1217`，基线 `ac95ef29`），按总计划 `rev1` §1–§4 冻结契约在 `web/` 范围内实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 `T03` 实施、单元测试与前端门禁验证，无阻塞。
- 交付：
  - **服务与桥接层**：
    - `web/src/services/roomApi.ts`：`Room` 新增可选 `repositoryKey?: string | null`；新增 `fetchRoomsForGateDevice(serverDeviceId, signal)`（显式携带 `X-Conflua-Device` 请求头，严格校验 `serverDeviceId`，依赖 `api.ts` target 隔离确保 401 绝不误吊销当前活跃设备）。
    - `web/src/services/remotePeersApi.ts`：新增 `fetchPeerProjectsIndex({ refresh, signal })` 及契约校验，兼容旧版后端缺字段。
    - `web/src/services/capacitorBridgeCore.ts`、`web/src/services/capacitorShellInfo.ts`、`web/src/services/capacitorShell.ts`：封装 `canUseAndroidDeviceProjects`、`syncAndroidDeviceProjects`、`getAndroidDeviceProjectsIndex`、`connectAndroidDeviceProject`、`onAndroidDeviceProjectSwitchResult`（`conflua-device-project-switch-result`），旧版 Android 壳缺方法时优雅降级不报错。
    - `web/src/services/cacheKeys.ts`、`web/src/services/cacheStorage.ts`：新增 `remoteCacheKey("project-index")`；`removeDeviceCacheStorage({ kind: "instance", id })`（由 `forgetInstance` 调用）同步清理该设备项目索引缓存。
  - **跨端穿梭模型与组合式**：
    - `web/src/domains/remote/projectShuttle.ts`：纯函数聚合 PC 本地 / Android 原生壳 / H5 Gate 三源数据（`buildDesktopShuttleEntries`、`buildAndroidShuttleEntries`、`buildGateShuttleEntries`）、仓库简名格式化、Gate 索引缓存读写；仅当拥有同一 `repositoryKey` 的去重设备数 ≥ 2 时 `hasCrossDeviceShuttleTargets` 为真，单设备项目零显示。
    - `web/src/domains/remote/useProjectShuttle.ts`：`provideProjectShuttle`（挂载于 `App.vue`）统一维护三端数据同步、打开菜单异步刷新、同设备多副本直切及跨设备穿梭动作（在线直达、未授权引导配对并保留目标、离线 Toast 提示停留原页）。
  - **跨端入口 UI 与 i18n**：
    - `web/src/domains/remote/ProjectDeviceShuttle.vue`、`web/src/domains/room/RoomConversationHeader.vue`、`web/src/App.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：
      - PC 端（`!mobile`）挂载于 `RoomConversationHeader.vue` `.conversation-title-actions` 搜索按钮 / 新建任务按钮左侧，`chat`/`tasks` 双 Tab 可用，搜索展开及窄容器自动收敛为紧凑图标+数字态，向下弹出 `DropdownMenu`（遵循 `6px` 小圆角语义 Token）；
      - 移动端（`mobile`）挂载于 `App.vue` 顶栏设备切换图标左侧，点击唤起 `AppSheet`（内置 `useBackHandler`）；
      - 列表顶部轻标仓库简名，按设备展示当前勾选与在线态，同设备多副本附目录末段路径区分。
  - **定向路由与 `?repo=` 兜底**：
    - `web/src/domains/remote/desktopPeerSwitcher.ts`、`web/src/domains/remote/desktopPeerModals.ts`、`web/src/App.vue`：升级 `switchTarget` 与 `openPairing` 配对回调支持 `destination: { roomId, repositoryKey }`；
    - `web/src/domains/room/useRoomDataSync.ts`：新增 `readRepoQuery`、`stripRepoQuery`、`resolveRequestedRoomId`，在 `initialize()` 及热路由切换中支持 `roomId` 失效时按 `?repo=` 重匹配，未命中则轻提示 Toast 并优雅回落 `entryRoomId()`，落地频道后剥离临时 `?repo=`。
  - **单元测试**：新增 `web/tests/domains/remote/projectShuttle.test.ts`、`web/tests/domains/remote/useProjectShuttle.test.ts`、`web/tests/domains/room/roomRepoFallback.test.ts`，并扩充 `web/tests/services/api.test.ts`（401 不误吊销活跃设备）、`web/tests/services/remotePeersApi.test.ts`、`web/tests/services/capacitorShell.test.ts`、`web/tests/services/cacheKeys.test.ts`、`web/tests/services/cacheStorage.test.ts`、`web/tests/domains/remote/DesktopPeerModals.test.ts`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1217`（分支 `conflua/1217`，基线 `ac95ef29`），所有修改严格限定在 `web/` 与本任务文档，未改动 `src/`、`mobile/`、`gate/`、`docs/intent/`、`docs/plan/`。
- 检查和验收：
  - `pnpm --dir web typecheck`：通过（0 errors）
  - `pnpm --dir web lint`：通过（0 errors, 0 warnings）
  - `pnpm --dir web format`（`web/package.json` 实际脚本为 `format` 即 `prettier --check .`）：通过（All matched files use Prettier code style!）
  - `pnpm --dir web test -- --reporter=default --silent=false --no-color`：通过（126 passed / 908 tests passed，零控制台与 Vue 警告）
  - `pnpm --dir web build`：通过（`vue-tsc --build && vite build --mode prod`，3241 modules transformed）
  - `git diff --check`：通过（无空白/冲突标记错误）
- 风险与未完成项：无未完成项；待 `T01`（PC 后端）与 `T02`（Android 壳）合入后由 `T04` 进行三端联调验收。提示：`web/package.json` 中的格式检查脚本名为 `format`（`prettier --check .`），无 `format:check` 别名。
