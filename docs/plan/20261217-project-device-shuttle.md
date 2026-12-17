# Plan / 计划：project-device-shuttle

最后修改时间: 2026-12-17 09:41:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261217-project-device-shuttle.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`、`A07`
- 仓库基线：`ac95ef29`（工作区 `D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`）

## Technical decisions / 技术设计与决策

### 1. 冻结的 Git 仓库地址标准化契约（后端单一真源，`T01`）

- **模块位置**：
  - 领域纯函数：`src/conflua/domain/rooms/repository.py`（`normalize_repository_url(raw: str) -> str | None`）
  - 基础设施提取与缓存：`src/conflua/infrastructure/git/repository.py`（`GitRepositoryResolver`）
- **提取规则**：
  - 输入为项目规范化 `workspace_path`。若目录不存在或不是 Git 仓库，返回 `None`。
  - 读取该工作目录的 Git remote 配置（支持主仓 `.git/config` 及 linked worktree `.git` 文件指针，优先轻量解析 config 文件，必要时回退带 `CREATE_NO_WINDOW` 且超时 `<= 2.0s` 的 `git config`）：
    - 优先读取 `remote.origin.url`；
    - 若无 `origin`，读取所有 `remote.<name>.url` 并按 remote 名称字典序取首个有效 URL；
    - 无任何 remote 返回 `None`。
  - 进程内按 `(normalized_workspace_path, git_config_mtime_ns)` 做线程安全缓存（目录缺失/非 Git 附短 TTL 如 `10s`，避免每次列表全量扫盘；用户执行 `git remote set-url` 更新 `.git/config` 后 mtime 变化自动失效刷新）。
- **标准化算法 `normalize_repository_url(raw: str) -> str | None`**：
  1. `raw = raw.strip()`；空串、含控制字符/空白字符、或本地文件系统路径（`file://`、Windows 盘符 `C:\`/`C:/`、`/`、`./`、`../`、`~/`）直接返回 `None`。
  2. 解析两类标准远程地址：
     - **SCP 风格**：`^(?:(?P<user>[^@/\s]+)@)?(?P<host>[A-Za-z0-9._-]+|\[[0-9A-Fa-f:]+\]):(?P<path>[^/\s].*)$`（仅在不含 `://` 时匹配；避免把 `host:port/path` 误判为端口，校验 `path` 非纯数字开头的协议串）。
     - **URL 风格**：`scheme` 仅接受 `ssh`、`http`、`https`、`git`（不区分大小写）；提取 `hostname`、`port`、`path`，**严格丢弃 `username` / `password` / query / fragment**（杜绝 PAT/Token 泄露）。
  3. 规范化：
     - `host` 转小写并去除末尾 `.`；
     - 默认端口省略（`ssh:22`、`http:80`、`https:443`、`git:9418`），非默认端口保留为 `host:port`；
     - `path` 去除前导/末尾 `/`、折叠连续 `/`、拒绝 `..` 段、忽略大小写剥离末尾 `.git`、再去除末尾 `/`；
     - 校验 `host` 非空且 `path` 至少包含 1 个非空段；输出 `{host_with_port}/{path}`.lower()（例如 `github.com/preflite/conflua`）。
- **`Room` 模型与序列化**：
  - `src/conflua/domain/rooms/models/rooms.py`：`Room` 新增 `repository_key: str | None = None`（经 `RoomModel` 自动以 camelCase `repositoryKey` 输出）。
  - `SQLAlchemyRoomRepository.insert` 显式 `exclude={"archived_at", "repository_key"}`，不修改 `rooms` 表结构，零 Alembic 迁移。
  - `RoomReader.rooms()`、`RoomReader.metadata()`、`RoomReader.snapshot()`（经 `build_metadata`）以及 `RoomService.create_room()` / `update_room()` 返回的 `Room` 统一通过 `GitRepositoryResolver` 注入 `repository_key`。

### 2. 冻结的 PC 本地远端项目聚合接口契约（`T01`）

- **端点**：`GET /local/remote-peers/projects?refresh=false`（位于 `src/conflua/interfaces/http/local_remote_peers.py`，仅本机 loopback 会话可访问，与既有 `/local/remote-peers` 同等安全策略，响应头 `Cache-Control: no-store`）。
- **响应 JSON 结构（camelCase）**：
  ```json
  {
    "localDevice": {
      "serverDeviceId": "0S...",
      "label": "DESKTOP-HOME",
      "rooms": [
        {
          "id": "0S...",
          "name": "Conflua",
          "workspacePath": "D:/SourceCodes/mywork/conflua",
          "rawWorkspacePath": "D:\\SourceCodes\\mywork\\conflua",
          "repositoryKey": "github.com/preflite/conflua"
        }
      ]
    },
    "peers": [
      {
        "deviceKey": "device:0S...",
        "serverDeviceId": "0S...",
        "label": "MacBook Pro",
        "liveStatus": "online",
        "preferredTargetId": "target-lan-1",
        "targetIds": ["target-lan-1", "target-gate-1"],
        "rooms": [
          {
            "id": "0S...",
            "name": "Conflua",
            "workspacePath": "/Users/me/conflua",
            "rawWorkspacePath": "/Users/me/conflua",
            "repositoryKey": "github.com/preflite/conflua"
          }
        ],
        "syncedAt": "2026-12-17T00:52:00Z"
      }
    ]
  }
  ```
- **聚合、探测与缓存规则**：
  - `localDevice.serverDeviceId` 读取自本机 `DeviceIdentityStore.get_or_create().device_id`（无则空串）；`localDevice.label` 复用 `_local_hostname()`；`localDevice.rooms` 仅返回本机未删除项目（含 `repositoryKey`）。
  - 远端设备按 `device:<server_device_id>`（无 `server_device_id` 时回退 `target:<target_id>`）分组，同组内 `targetIds` 按 `LAN` 优先于 `Gate` 排序。
  - 进程内维护 `peer_projects_cache[device_key] = (rooms, synced_at, live_status, preferred_target_id, fetched_monotonic)`：
    - 缓存 TTL 默认 `15s`（`refresh=true` 强制忽略 TTL 重新并发拉取）；
    - 对每个远端设备，并行探测其已授权（`status == "authorized"` 且 `grant_token` 非空）通道的 `GET /api/room`（LAN 超时 `3.0s`，Gate 超时 `8.0s`；复用 `RemotePeerProxy` / `RemotePeerClient` 凭据 Cookie & `X-Conflua-Device` 规范，LAN 走 `Cookie: conflua_lan_grant=<token>`，Gate 走 `Cookie: conflua_grant_<id>=<token>` + `X-Conflua-Device: <id>`）；
    - **选路优先级**：`LAN(本次拉取成功)` > `Gate(本次拉取成功)` > `LAN(authorized)` > `Gate(authorized)` > 组内首个 `targetId`；
    - 某条通道返回 401 且响应体命中 `grant_missing` / `grant_revoked` 时，调用 `peers.mark_revoked(target)` 更新状态（并尝试该设备另一条通道；若全部未授权则 `liveStatus = "unauthorized"`）；
    - 全部已授权通道网络失败/超时时：`liveStatus = "offline"`，**保留上次成功缓存的 `rooms` 与 `syncedAt`**，防止设备短暂休眠导致穿梭入口闪烁消失；
    - 当 `RemotePeerService.delete(...)` 删除通道/设备时，同步清理对应 `deviceKey` 缓存；绝不在响应或日志中泄露 `grant_token`。

### 3. 冻结的 Android 原生项目索引与定向直达契约（`T02`）

- **本地持久化存储（`DeviceProjectIndexStore` / `ServerProfiles`）**：
  - `SharedPreferences` 独立 key：`device_projects_v1`（与 `devices` 隔离，不影响既有设备存储迁移与序列化体积）。
  - 结构：`{ "<deviceId>": [{ "id": "...", "name": "...", "workspacePath": "...", "repositoryKey": "..." }] }`。
  - 约束：仅存储 `repositoryKey` 非空的项目；单设备最多保留 128 条；`id`（最长 64 字符安全字符集）、`name`（最长 80）、`workspacePath`（最长 500）、`repositoryKey`（最长 256）均做控制字符净化与截断。
  - 生命周期联动：`ServerProfiles` 合并同 `serverDeviceId` 的设备时合并项目索引；`removeDevice` 时同步清除该设备索引。
- **新增 `__confluaAndroidShell`（`AndroidShellBridge`）桥接方法（V6 向后兼容扩展）**：
  1. `syncDeviceProjects(String deviceIdOrServerDeviceId, String projectsJson) -> String`
     - 解析 `projectsJson` 数组，按当前活跃设备或 `deviceIdOrServerDeviceId` 定位 `DeviceRecord`，覆盖保存该设备的项目索引；返回 `{"ok":true}` 或 `{"ok":false,"error":"..."}`。
  2. `getDeviceProjectsIndex() -> String`
     - 同步返回 JSON：
       ```json
       {
         "ok": true,
         "devices": [
           {
             "deviceId": "...",
             "serverDeviceId": "...",
             "label": "...",
             "isActive": true,
             "projects": [
               { "id": "0S...", "name": "Conflua", "workspacePath": "...", "repositoryKey": "github.com/preflite/conflua" }
             ]
           }
         ]
       }
       ```
  3. `connectDeviceProject(String deviceId, String roomId, String repositoryKey) -> String`
     - 校验 `deviceId` 存在、`roomId` 匹配 `^[A-Za-z0-9_-]{1,64}$`、`repositoryKey` 非空且不含控制字符（最长 256）。
     - 构造安全目标相对路径 `targetPath = "/room/" + encodePathSegment(roomId)` 及可选 `?repo=<urlEncodedRepoKey>`（通过独立 `DeviceTargetRoutePolicy.buildSafeProjectPath(roomId, repositoryKey)` 严格校验，严禁 scheme、`//`、`..`、换行等注入）。
     - 复用 `DeviceConnectionController` 并行探活与智能选路（`LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)`），且**不打开 LocalHub 遮罩**（在当前 WebView 内保持非阻塞 pending 态）：
       - **同 Origin**：组合目标 `entryUrl`（LAN：`origin + targetPath + "?repo=..."`；Gate：`origin + targetPath + "?device=" + serverDeviceId + "&repo=..."`），调用 `beginSameOriginNavigation(targetEntryUrl)` 平滑跳转；
       - **跨 Origin**：通过 `ActivityTransitionExtras.writeTargetEntryPath(intent, targetPathWithRepoQuery)` 写入一次性相对路径 extra，执行 `flushCookies()` + `beginCrossOriginRecreate(null)`；新 Activity 启动时在 `currentTargetEntryUrl()` 消费该 extra，拼接目标 Origin（与 Gate 的 `device=` 参数）并加载；
       - **全部通道不可达 / 缺权限失败**：不跳转、不破坏当前页面，向当前 WebView 派发事件：
         `window.dispatchEvent(new CustomEvent("conflua-device-project-switch-result", { detail: { requestId, ok: false, deviceId, error, message } }))`；
       - **同步返回值**：`{"ok":true,"pending":true,"requestId":"device-..."}`（参数非法/设备不存在直接返回 `{"ok":false,"error":"..."}`）。

### 4. 冻结的 Web 前端架构、路由兜底与跨端 UI 契约（`T03`）

- **统一穿梭领域模型（`web/src/domains/remote/projectShuttle.ts` + `useProjectShuttle.ts`）**：
  - 统一输出 `ShuttleDeviceEntry[]`（仅包含与当前活跃项目 `currentRoom.repositoryKey` 精确相等的项目，按设备聚合）：
    - `key`（`local` / `device:<serverDeviceId>` / `target:<targetId>` / `android:<deviceId>`）
    - `label`（设备显示名）、`isCurrentDevice`、`modeIcon`（`monitor` / `network` / `globe` / `monitor-cloud`）
    - `liveStatus`（`online | offline | unauthorized | checking | unknown`）
    - `rooms: Array<{ id, name, workspacePath, rawWorkspacePath, isCurrentRoom }>`（支持同设备多副本）
    - `switchPayload`（PC 本地 `targetId` / Android `deviceId` / H5 Gate `serverDeviceId`）
  - **显现条件**：`Boolean(currentRoom?.repositoryKey)` 且拥有该 `repositoryKey` 的**去重设备数 ≥ 2**（单设备项目哪怕本机有多份副本也不显示跨设备穿梭入口，严守零噪音原则）。
  - **三数据源适配**：
    1. **PC 本地模式（`peerSwitcher.available`）**：
       - 进入工作区 / 切换项目 / `peersRevision` 变更时请求 `GET /local/remote-peers/projects`；
       - 打开穿梭菜单时异步触发 `GET /local/remote-peers/projects?refresh=true` 刷新在线态与项目列表；
       - 点击目标项：若为同一设备另一副本则直接 `router.push({ name: "room-entry", params: { roomId } })`；若切往本机或其他 Peer，先通过 `checkPeerAccess` / 已选 `preferredTargetId` 校验状态——在线已授权调用 `switchTarget(target, { roomId, repositoryKey })`，未配对/吊销调用 `openPairing(target, false, { navigateOnSuccess: true, roomId, repositoryKey })`，离线则 Toast 提示不可达并停留原页。
    2. **Android 壳模式（`isAndroidShell()`）**：
       - 监听 `roomsStore.rooms` 加载成功：将含 `repositoryKey` 的房间摘要同步调用 `syncAndroidDeviceProjects(...)` 写入原生索引；
       - 读取 `getAndroidDeviceProjectsIndex()` 计算同仓库设备列表；
       - 点击目标项：调用 `connectAndroidDeviceProject(deviceId, roomId, repositoryKey)`，并监听 `conflua-device-project-switch-result` 处理离线/失败 Toast 提示与 pending 恢复。
    3. **H5 / 远程 Web Gate 模式（`remote.accessMode === "gate"` 且非 Android 壳）**：
       - 在 `cacheKeys.ts` 新增 `remoteCacheKey("project-index")` 存储 `Record<serverDeviceId, CachedDeviceProject[]>`（在 `forgetInstance` 中同步清除）；
       - 每次当前设备 `roomsStore.rooms` 加载后写入本设备索引；并按需（首次进入工作区 & 打开穿梭菜单时）对 `knownInstances` 中其他设备并发 `GET /api/room`（显式携带 `headers: { "X-Conflua-Device": otherId }`，利用 `api.ts` 既有 target 隔离保证 401 不误吊销当前活跃设备）；
       - 点击目标项：复用 `probeGateTarget` 探活，在线已授权则 `selectInstance(otherId)` + `router.push({ name: "room-entry", params: { roomId }, query: { device: otherId, repo: repositoryKey } })`，未配对/吊销则跳转 `/remote/pair?device=<otherId>&redirect=/room/<roomId>?repo=<key>`，离线则 Toast 提示并停留原页。
    4. **纯浏览器 LAN 单机模式**：受同源策略限制无其他设备来源，自动返回空列表、不渲染入口。
- **路由与目标端兜底（`App.vue`、`desktopPeerSwitcher.ts`、`useRoomDataSync.ts`）**：
  - `switchTarget(target?: RemotePeerTargetView, destination?: { roomId: string; repositoryKey?: string })`：提供 `destination` 时，在切 Peer 前先 `router.replace({ name: "room-entry", params: { roomId: destination.roomId }, query: destination.repositoryKey ? { repo: destination.repositoryKey } : {} })`，再 `selectDesktopPeer(target)`，使新挂载的 `RoomPage` 直接定位目标项目而非回 `/` 读旧 `selected-room`。
  - `useRoomDataSync.initialize()`：当路由存在 `roomId` 时先检查 `roomsStore.rooms`：
    - 命中 `roomId` → 正常 `openRoom(roomId)`（进入目标项目上次停留活跃频道，无记录进「默认」频道），并在跳转到 `/channel/:channelId` 时剥离临时 `?repo=`；
    - 未命中 `roomId` 但存在 `route.query.repo` → 在 `roomsStore.rooms` 中查找首个 `room.repositoryKey === repo` 的项目，找到则 `router.replace` 至该 `roomId` 打开；仍未找到则弹轻提示 Toast 并优雅回落 `roomsStore.entryRoomId()`（清除 `?repo=`），绝不卡死在 `room_not_found` 错误页。
- **UI 组件规范（`ProjectDeviceShuttle.vue`）**：
  - 复用 `reka-ui`（桌面 `DropdownMenuRoot`、移动端 `AppSheet` 接入 `useBackHandler`）与既有 `6px` 小圆角语义 Token；
  - **PC 端挂载位置**：`RoomConversationHeader.vue` 右侧 `.conversation-title-actions` 中搜索按钮 / 新建任务按钮左侧（`!mobile` 渲染，聊天室和任务两个标签下均可用）；当 `searchExpanded` 且容器较窄时自动折叠为纯图标+数量微标，不挤占搜索框；
  - **移动端挂载位置**：`App.vue` 顶栏 `showHeaderDeviceSwitcher` 区域中设备切换图标（`[🖥]`）左侧（`mobile` 渲染），使用双向穿梭图标（`ArrowLeftRight` / 紧凑轻态），点击唤起 `AppSheet` 展示同项目设备列表；
  - **列表内容**：顶部轻标仓库简名（如 `preflite/conflua`）；按设备渲染（当前设备高亮勾选，其他设备显示名称、通道图标与实时在线态点；同设备存在多个同仓库副本时展示子项或目录末段路径摘要）；点击任何非当前项触发穿梭。

## Implementation steps / 实施步骤

1. **阶段 1（并行开发，零写入重叠）**：
   - `T01`（PC 后端）：`src/conflua/domain/rooms/repository.py`、`src/conflua/domain/rooms/models/rooms.py`、`src/conflua/infrastructure/git/repository.py`、`src/conflua/infrastructure/persistence/repositories/rooms.py`、`src/conflua/application/rooms/*`、`src/conflua/application/dto/remote_peers.py`、`src/conflua/application/remote_access/*`、`src/conflua/infrastructure/remote_access/peer_client.py`、`src/conflua/interfaces/http/local_remote_peers.py` 及对应 `tests/`。
   - `T02`（Android 原生壳）：`mobile/android/app/src/main/java/cn/preflite/conflua/` 下 `DeviceProjectIndexStore.java`（新增）、`DeviceTargetRoutePolicy.java`（新增）、`ServerProfiles.java`、`AndroidShellBridge.java`、`DeviceConnectionController.java`、`ActivityTransitionExtras.java`、`MainActivity.java` 及对应 JUnit 单测。
   - `T03`（Web 前端）：`web/src/services/`（`roomApi.ts`、`remotePeersApi.ts`、`capacitorShellInfo.ts`、`capacitorShell.ts`、`cacheKeys.ts`、`cacheStorage.ts`）、`web/src/domains/remote/`（`projectShuttle.ts`、`useProjectShuttle.ts`、`ProjectDeviceShuttle.vue`、`desktopPeerSwitcher.ts`、`DesktopPeerModals.vue`）、`web/src/domains/room/`（`RoomConversationHeader.vue`、`RoomPage.vue`、`useRoomDataSync.ts`、`room-conversation.css`）、`web/src/App.vue`、`web/src/i18n/{zh-CN,en}.ts` 及对应 Vitest 单测。
2. **阶段 2（串行集成与验收）**：
   - `T04`（主责集成验收）：核对 `T01`/`T02`/`T03` 真实 Diff 与契约一致性，修平任何跨端细节偏差，复跑 Python / Android / Web 全量门禁，更新 `help/content/guide/remote-access.md` 并产出 `docs/verification/20261217-project-device-shuttle.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev1`；权威协调根 `D:/SourceCodes/mywork/conflua-1217`（分支 `conflua/1217`，基线 `ac95ef29`）；主责 `产品`（`0SJ605RPC003Y`）
- 阶段授权：频道 `0SJ6011ZR03KF` 消息 `#4` 授权 SpecFlow 建档拆分，消息 `#6` 确认全部产品细节，消息 `#8` 授权 `$conflua:lead 按需拉起agy+neon成员协作，统筹协作验收`（覆盖实施与整体验收，暂不含自动 commit/push）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01（频道 `T1` / `0SJ65KPPM03KR`） | `docs/task/20261217-project-device-shuttle/T01-backend-repo-identity-and-peer-projects.md` | 无 | PC 后端仓库地址标准化缓存、`Room.repositoryKey`、`GET /local/remote-peers/projects` 聚合索引与单测（覆盖 `A01`、`A02`、`A07`） |
| T02（频道 `T2` / `0SJ65MWA403Z0`） | `docs/task/20261217-project-device-shuttle/T02-android-project-index-and-direct-switch.md` | 无 | Android 本地项目索引持久化、`__confluaAndroidShell` 桥接扩展、带目标项目路径智能选路直达与失败事件、JUnit 单测（覆盖 `A04`、`A06`、`A07`） |
| T03（频道 `T3` / `0SJ65NV20021V`） | `docs/task/20261217-project-device-shuttle/T03-web-project-shuttle-ui-and-routing.md` | 无（按总计划锁定契约并行实现） | Web 跨端穿梭模型（PC/Android/H5 三源）、PC 聊天室右上角 + 移动端顶栏设备钮左侧入口、`switchTarget` 与 `?repo=` 兜底路由、i18n 与 Vitest 单测（覆盖 `A03`、`A04`、`A05`、`A06`、`A07`） |
| T04（频道 `T4` / `0SJ65PVM8006F`） | `docs/task/20261217-project-device-shuttle/T04-integration-verification-and-docs.md` | `T01`（已审查接受）、`T02`（已审查接受）、`T03`（已审查接受） | 跨端契约真实 Diff 审查、集成微调、全量前后端与 Android 门禁复验、远程访问指南更新及 SpecFlow 验证报告（覆盖 `A01`–`A07`） |

```text
T01 (PC 后端) ────┐
T02 (Android 壳) ─┼─→ T04 (集成审查、全量验收与文档)
T03 (Web 前端) ───┘
```

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | `后端开发`（`0SJ69BADW02PX`） | `D01` | 基线 `ac95ef29`（`src/conflua/` + `tests/`，未提交） | 已核对真实 Diff 与 §1–§2 契约一致；`pytest`(1293+10)/`mypy`/`ruff`/`format` 全绿 |
| T02 | accepted | `移动端开发`（`0SJ69D2WC00JK`） | `D02` | 基线 `ac95ef29`（`mobile/` 12 文件变更，未提交） | 已核对真实 Diff 与 §3 契约一致；`testDebugUnitTest`（78/78）+ `compileDebugJavaWithJavac` + `assembleDebug` 通过 |
| T03 | accepted | `前端开发`（`0SJ69ECSC00B0`） | `D03` | 基线 `ac95ef29`（`web/` 26 文件变更，未提交） | 已核对真实 Diff 与 §4 契约一致；`typecheck`/`lint`/`format`/`test`(908/908)/`build` 全绿 |
| T04 | accepted | `产品`（`0SJ605RPC003Y` 主责） | `D04`（集成验收） | 依赖 `T01`/`T02`/`T03` + `help/` + `docs/verification/` | 已完成跨端契约复核、2 处胶水强化、全量三端门禁复验、中英文指南更新与验证报告 |

- 集成顺序与责任：
  - `T01`、`T02`、`T03` 可写目录严格隔离（`src/conflua/`+`tests/`、`mobile/`、`web/`），零共享代码写入冲突，获授权后可并发启动；
  - `T04` 由主责统筹，待 `T01`/`T02`/`T03` 全部提交后统一核对前后端字段名（`repositoryKey`、`localDevice`/`peers`、`syncDeviceProjects`/`getDeviceProjectsIndex`/`connectDeviceProject`、`conflua-device-project-switch-result`）并跑通全量检查与文档同步。
- 分配历史：
  - `2026-12-17 09:10:30`：`T01` → `后端开发`（`0SJ69BADW02PX`，分配编号 `D01`，antigravity/`gemini-4-neon`/`high`），依据频道 `0SJ6011ZR03KF` 消息 `#8`；
  - `2026-12-17 09:10:30`：`T02` → `移动端开发`（`0SJ69D2WC00JK`，分配编号 `D02`，antigravity/`gemini-4-neon`/`high`），依据频道 `0SJ6011ZR03KF` 消息 `#8`；
  - `2026-12-17 09:10:30`：`T03` → `前端开发`（`0SJ69ECSC00B0`，分配编号 `D03`，antigravity/`gemini-4-neon`/`high`），依据频道 `0SJ6011ZR03KF` 消息 `#8`。

## Checks and review / 检查与审查记录

- 计划检查入口：
  - Python 后端：`uv run pytest`、`uv run mypy src`、`uv run ruff check src tests`、`uv run ruff format --check src tests`
  - Web 前端：`pnpm --dir web typecheck`、`pnpm --dir web lint`、`pnpm --dir web format:check`、`pnpm --dir web test`、`pnpm --dir web build`
  - Android 原生：`./gradlew testDebugUnitTest`（位于 `mobile/android`）及编译校验
  - 仓库 hygiene：`git diff --check`
- 审查状态：`Accepted`（全量交付与三端门禁复验已通过，详见验证报告 `docs/verification/20261217-project-device-shuttle.md`）。
