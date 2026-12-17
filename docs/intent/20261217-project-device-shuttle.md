# Intent / 意图：project-device-shuttle

最后修改时间: 2026-12-17 08:53:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - Conflua 已支持多设备互联（PC ↔ PC、Android / H5 ↔ PC）。实际代码工作目录分布在各台 PC 上，用户经常在多台 PC（如台式机、笔记本、Mac / Windows）上克隆并并行处理**同一个代码仓库**。
  - 当前导航路径严格是「**先切换设备 → 再找项目**」：用户站在设备 A 的项目 P 中想看设备 B 上的项目 P 时，必须先切到设备 B（默认回到设备 B 上次打开的其他项目），再从项目栏重新寻找并切换到项目 P；同时在当前项目界面内也无法直观感知还有哪些设备拥有同一项目。
- **目标**：
  - 提供**「锁定当前项目，在多台设备间横向穿梭」**的快捷能力：用户处于某个项目时，若至少有 2 台设备（含当前设备）存在相同标准化 Git 仓库地址的项目，即可从当前项目上下文一键查看这些设备并直接切到目标设备的同一个项目，自动落回该项目在目标设备上上次停留的活跃频道（首次访问进「默认」频道）。
  - 保留既有全局设备切换入口（桌面端左下角 `DesktopPeerSwitcher`、移动端顶栏 `[🖥]` 连接管理），不改变“从连接管理切设备落回目标设备上次项目”的既有习惯。
  - 严守现有跨端架构与安全红线：不泄露 Git remote 凭据、不破坏 Android 按 Origin 隔离的 `WebViewProfile` / `HttpOnly` Cookie 边界、不对数据库做侵入式 Schema 迁移。

## Scope / 范围

- **本轮交付范围**：
  1. **PC 后端（`src/conflua/`、`tests/`）**：
     - 实现 Git 远端仓库地址标准化与轻缓存提取（优先 `origin`，无 `origin` 时取字典序首个 remote），零数据库迁移随 `Room`（`GET /api/room` 等）返回可选派生字段 `repositoryKey`；
     - 在 `/local/remote-peers` 新增聚合索引端点 `GET /local/remote-peers/projects`，并行拉取并缓存本机与各已授权远端 Peer 的轻量项目摘要与在线/通道选路结果。
  2. **Android 原生壳（`mobile/`）**：
     - 在 `ServerProfiles` 侧新增按设备归档的轻量本地项目索引持久化（仅存含 `repositoryKey` 的项目摘要，随设备合并自动迁移、随设备删除自动清理）；
     - 扩展 `__confluaAndroidShell`（`AndroidShellBridge`）新增 `syncDeviceProjects`、`getDeviceProjectsIndex`、`connectDeviceProject` 三个向后兼容桥接方法；
     - 扩展 `DeviceConnectionController`、`ActivityTransitionExtras`、`MainActivity`，支持在既有智能选路（LAN 优先回退 Gate）基础上携带经严格校验的目标相对路径 `/room/<roomId>?repo=<key>` 实现同源直跳与跨源 `recreate()` 后直达目标项目，全部通道不可达时停留在当前页并回传失败事件。
  3. **Web 前端（`web/`）**：
     - 接入 `Room.repositoryKey`、PC 本地聚合索引、Android 原生项目索引桥接与 H5 同 Gate 域缓存/查询（统一抽象在 `projectShuttle` 领域模块）；
     - 升级 PC `switchTarget` 与 `useRoomDataSync`：支持带目标 `roomId` + `repo` 兜底重匹配的定向直达（缓存 `roomId` 失效时按 `repositoryKey` 自动重匹配，对方已移除时优雅回落并轻提示）；
     - **PC 端入口**：在聊天室面板右上角搜索附近（`RoomConversationHeader.vue` 右侧工具组）提供紧凑「同项目穿梭」按钮与下拉菜单（仅 ≥2 台设备拥有当前项目时显现，`聊天室` / `任务` 标签下均可用，搜索展开窄屏自动收敛不挤占搜索框）；
     - **移动端入口（Android / H5）**：在顶栏设备切换 `[🖥]` 左侧新增紧凑「同项目穿梭」按钮（仅 ≥2 台设备拥有当前项目时显现），点击拉起轻量 `AppSheet` 底部抽屉（接入 `useBackHandler` 返回栈）；
     - 补齐中英文 i18n 与 Vitest 单测。
  4. **文档与整体验收（`docs/`、`help/content/guide/remote-access.md`）**：
     - 完成跨端真 Diff 审查、全量门禁复测、文档同步与 SpecFlow 验证报告留痕。
- **明确不在本轮范围**：
  - 不做跨仓库识别（不做 Git root commit 匹配、不做非 Git 目录按同名盲匹配或手动项目关联）；
  - 不做跨设备实时未读红点长连接轮询，不改变顶栏横向项目栏为跨设备合并全局项目列表；
  - 不改动 Go 公网中继 `gate/` 服务端协议（既有 `/api/room` 路由透传已原生支持）；
  - 不改变 Android Thin-Shell 远程静态资源加载模式与按 Origin 隔离的 Cookie 安全模型。

## Acceptance criteria / 验收标准

- A01：PC 后端对绑定 Git 仓库的项目自动提取并标准化远端仓库地址为 `repositoryKey`（统一处理 `git@host:org/repo.git`、`ssh://`、`http(s)://user:pass@host[:port]/org/repo.git/` 等，去除凭据与默认端口、规范化大小写与 `.git` 后缀；拒绝本地文件路径；无 Git 或无 remote 时为 `null`），随 `GET /api/room` 返回且无需数据库迁移；修改 remote 后自动刷新。
- A02：PC 端 `GET /local/remote-peers/projects` 返回本机与所有远端设备的聚合项目索引（按 `serverDeviceId` 聚合多通道设备，输出 `liveStatus` 与按 `LAN(online & authorized) > Gate(online & authorized) > LAN(authorized) > Gate(authorized)` 选出的 `preferredTargetId`），单台远端超时/离线/401 不阻断整体响应，响应不泄露任何 `grant_token`，且设备删除时自动清理缓存。
- A03：PC 端进入某个项目时，仅当 ≥2 台设备（含当前设备）存在相同 `repositoryKey` 的项目，在聊天室右上角搜索附近（`RoomConversationHeader`）显示紧凑穿梭入口（单设备项目零显示）；点击展示含当前项目的全部设备（含在线态；同设备多副本附目录末段路径区分）；点选目标设备一步直达对方设备的同一项目，并落回该项目在对方上次停留的活跃频道（首次进「默认」频道）。
- A04：Android 原生壳在 WebView 每次加载任意设备的 `/api/room` 后自动同步该设备项目摘要至本地索引（不跨 Profile 读取 Cookie，删除/合并设备自动联动清理/归并）；在任一设备的同仓库项目中，顶栏设备切换 `[🖥]` 左侧出现穿梭入口，点击拉起 `AppSheet`（支持系统返回键关闭），点选设备走既有智能选路直达对方项目（同 Origin 零 `recreate()`，跨 Origin 重建后直达 `/room/:roomId`）；目标全部通道不可达时留在当前页并提示错误。
- A05：H5 / 远程 Web 在同 Gate 域下复用已有授权 Cookie 发现与缓存已知设备的同仓库项目并支持一键直达，查询其他设备遇到 401 时绝不误触发当前活跃设备的授权吊销；纯浏览器 LAN 单机受同源策略限制不显示穿梭入口。
- A06：跨设备穿梭均携带 `roomId` + `repo` 参数兜底：目标端若原 `roomId` 已变更，自动按 `repositoryKey` 重匹配并进入；若目标设备已删除该项目，优雅回落对方默认项目并轻提示；若目标设备需重新配对，完成配对后仍自动落地至该项目。
- A07：Python（`pytest`、`mypy`、`ruff`）、Android（`gradlew testDebugUnitTest` 及编译校验）与 Web 前端（`vue-tsc`、`eslint`、`prettier`、`vitest`）全部门禁通过，且 `git diff --check` 无异常。

## Workload and decomposition / 工作量与拆分

- 本次变更横跨三个互不重叠的可写目录边界——PC 后端（`src/conflua/`、`tests/`）、Android 原生壳（`mobile/`）、Web 前端（`web/`），适合在总计划中冻结三端接口与桥接契约后拆分为 **3 个并行实施子任务 + 1 个主责集成验收收口任务**：
  - `T01`（PC 后端）：Git 仓库地址标准化与缓存在 `Room` 输出 + `/local/remote-peers/projects` 聚合索引接口与单测；
  - `T02`（Android 原生壳）：本地设备项目索引存储、`__confluaAndroidShell` 桥接扩展、带目标项目路径的智能选路直达与失败回传、JUnit 单测；
  - `T03`（Web 前端）：跨端穿梭领域模型与三数据源适配、PC 聊天室右上角 + 移动端顶栏设备钮左侧入口 UI、`switchTarget` 与 `?repo=` 兜底路由、i18n 与 Vitest 单测；
  - `T04`（集成与验收）：跨端真 Diff 核对、全量门禁复跑、文档更新（`help/content/guide/remote-access.md`）与 SpecFlow 验证报告留痕。

## Questions and decisions / 未决问题与决定

- **D01（项目识别规则，已确认）**：用户于频道 `0SJ6011ZR03KF` 消息 `#3` 明确确认「基于标准化仓库地址的策略是可以的，不用支持跨仓库识别」。锁定仅按标准化 Git remote URL 匹配（`origin` 优先，无 `origin` 取首个 remote），不做 root commit 与非 Git 同名匹配。
- **D02（PC 端入口位置，已确认）**：用户于消息 `#3` 明确指定「PC 端可以放在聊天室右上角搜索附近」。锁定放置在 `RoomConversationHeader.vue` 右侧工具组搜索按钮旁（`聊天室` 与 `任务` Tab 均可用，搜索展开窄屏自动收敛）。
- **D03（移动端入口位置，已确认）**：用户于消息 `#3` 给出两个候选，并于消息 `#6` 确认采纳推荐方案——放置于**移动端顶栏设备切换 `[🖥]` 左侧**，避免窄屏挤压项目名并与 `[🖥]` 形成右侧设备操作组。
- **D04（仅 2 台设备时的点击行为，已确认）**：用户于消息 `#6` 确认采纳推荐方案——**统一弹出紧凑列表 / 底部抽屉**（看清目标设备名与在线态再切换，防误触，且与同设备多副本体验一致）。

## Risks and review / 风险与审查记录

- **风险 1（旧版远端 PC 尚未升级，`/api/room` 未返回 `repositoryKey`）**：
  - **缓解**：前端与 PC 后端聚合层将缺失的 `repositoryKey` 视为 `null`（忽略不可识别项目，不报错不阻断），随着各 PC 升级自然生效。
- **风险 2（Android `connectDeviceProject` 跨 Origin 传参安全边界）**：
  - **缓解**：`ActivityTransitionExtras` 传递的目标路径严格白名单校验为 `/room/<safeId>` + 可选 `repo` 查询参数（禁止 scheme、`//`、`..`、控制字符），严防借桥接跳转外部站点。
- **风险 3（H5 同 Gate 域并发探测其他设备触发 401 误吊销当前设备）**：
  - **缓解**：复用 `apiClient` 显式 `X-Conflua-Device` 请求头语义，确保 `requestRemoteTargets` 绑定目标 `serverDeviceId`，避免 401 误伤当前活跃会话（`T03` 需补单测锁定）。
- **风险 4（Windows 下对多项目工作目录调用 Git 导致闪烁或阻塞）**：
  - **缓解**：所有 `git` 子进程统一带 `CREATE_NO_WINDOW` 标志，优先直接解析 `.git/config` 或带短超时 + `(workspace_path, mtime)` 缓存，避免重复拉起子进程与窗口闪烁。
- **用户授权与来源**：频道 `0SJ6011ZR03KF` 消息 `#1`（提出场景与需求）→ `#3`（确认标准化仓库地址策略与 PC/移动端入口范围）→ `#4`（授权 `$conflua:specflow 记录任务文档并拆分`）→ `#6`（确认移动端入口位置与统一弹列表交互，「两点都 OK」）。意图文档已全部对齐并标记 `Accepted`，总计划与 4 份子任务文档已完成拆分，等待实施阶段授权。
