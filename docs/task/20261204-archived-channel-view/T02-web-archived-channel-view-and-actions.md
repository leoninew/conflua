# Task / 子任务 T02：前端归档频道入口、只读工作区复用与恢复/删除

最后修改时间: 2026-12-04 20:28:36

## Review status / 审查状态

Accepted。随总计划 `R1` 同步接受（与 T01 按冻结契约并行）。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261204-archived-channel-view.md)、[总计划](../../plan/20261204-archived-channel-view.md)，任务 ID：`T02`（频道任务 `T3`，ID `0SE51SNWC00SV`），方案修订 `R1`。
- 交付与验收：完成前端归档频道数据流、左侧折叠入口、工作区全组件只读态复用、归档频道恢复（含重名改名与 worktree 缺失提示）与删除（复用 `RoomDeleteDialog`）、中英文文案及前端单测；对应 A01–A06。
- 工作范围与直接依赖：
  - 按 `R1` 冻结的 HTTP 契约与 `T01` 并行实施。
  - 可写文件：
    - `web/src/services/channelApi.ts`
    - `web/src/stores/channels.ts`
    - `web/src/domains/channel/ChannelBar.vue`
    - `web/src/domains/channel/ChannelUnarchiveDialog.vue`（或同等恢复确认组件）
    - `web/src/domains/channel/channelDisplay.ts`、`useChannelArchive.ts`
    - `web/src/domains/room/RoomPage.vue`
    - `web/src/domains/room/MessageTimeline.vue`
    - `web/src/domains/room/TaskPanel.vue`
    - `web/src/domains/room/TaskDetails.vue`
    - `web/src/domains/room/MemberPanel.vue`
    - `web/src/domains/room/MessageDetails.vue`
    - `web/src/domains/room/room.css`
    - `web/src/components/AppIcon.vue`（如需归档/恢复图标）
    - `web/src/i18n/{zh-CN.ts,en.ts}`
    - `web/tests/` 下对应单元测试文件
- 技术方案与检查：
  1. **API / Store / 路由**：
     - `fetchChannels(roomId, { status: "all" })` 加载房间活跃与归档频道；Store 提供 `activeChannels` 与 `archivedChannels`（按 `archivedAt` 倒序），`resolveChannelId` 允许命中两者；`remember()` 与 `entryChannelId()` 仅记住活跃频道。
     - `applyArchived` 更新状态并自动流转到归档区；新增 `unarchive(roomId, channelId, name?)` 与已归档频道 `remove()` 状态更新。
  2. **左侧入口（`ChannelBar.vue`）**：
     - 在活跃频道列表下方增加默认折叠的「已归档 (N)」分区（仅存在归档频道时显示）；当前正在浏览归档频道时自动展开并高亮；归档数量较多（如 > 8）时提供轻量名称过滤框。
  3. **工作区只读复用（`RoomPage.vue` 及子组件）**：
     - 根据 `isArchivedChannel` 停用事件流、技能目录加载、队列轮询与未读红点推进。
     - 底部隐藏 `RoomComposer`，展示只读提示条（归档时间 + 「返回活跃频道」+「恢复频道」）；头部隐藏「清空」「新建任务」。
     - 向 `MessageTimeline`、`TaskPanel`、`TaskDetails`、`MemberPanel`、`MessageDetails` 透传 `readonly` 隐藏全部写入口，完整保留聊天历史搜索/翻页/引用跳转/成员筛选与任务列表/DAG/依赖跳转/源消息跳转。
  4. **恢复与删除交互**：
     - 归档频道详情（`MessageDetails`）与只读横幅提供「恢复」与「删除」入口；删除直接复用现有 `RoomDeleteDialog`（删除当前正在浏览的归档频道后自动跳回活跃/默认频道）。
     - 恢复弹窗支持提交恢复、处理重名冲突（允许修改名称后重试）以及清晰展示 `channel_directory_missing`（worktree 缺失不可恢复）错误。
  5. **检查入口**：`cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`。

## Handoff and reception / 交接与接收

- 分配与授权：频道消息 `seq:12`，前端开发 `0SE53W5KW00KJ`，分配编号 `R1-T02-02`。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，`develop@048e468`。
- 回报位置与渠道：更新本任务文档「进展与交付」并同步频道任务 `T3` 状态，在频道 `0SE4YNGTW00HP` 回报主责 `架构（0SE4YYGHR02DC）`。
- 接收记录：已核对工作区、任务归属与冻结契约，T3 已进入 `in_progress`。

## Progress and submission / 进展与交付

- `R1-T02-02` 已交付至共享工作区，基线为 `develop@048e468`。
- `channelApi.ts`、`roomApi.ts`、`channels.ts`、`ChannelBar.vue` 支持全量查询、归档直达、按名称筛选归档及活跃频道入口记忆。
- `RoomPage.vue`、`RoomSidebarSection.vue`、`MemberPanel.vue`、`MessageTimeline.vue`、`MessageDetails.vue`、`TaskPanel.vue`、`TaskDagView.vue`、`TaskDetails.vue` 复用原工作区。归档态保留历史筛选与跳转，停止事件流、技能与队列读取和未读推进。
- `ChannelUnarchiveDialog.vue`、`AppIcon.vue`、`en.ts`、`zh-CN.ts` 提供恢复、重名改名与缺失目录反馈。详情复用 `RoomDeleteDialog` 删除频道并返回活跃入口。
- `web/tests/services/channelApi.test.ts`、`web/tests/stores/channels.test.ts`、`web/tests/stores/rooms.test.ts` 核验请求载荷、归档可见性与排列、入口记忆、恢复和删除。
- 在 `web/` 执行 `corepack.cmd pnpm run typecheck`、`lint`、`format`、`test`、`build` 全部通过。Vitest 共 59 个文件、450 项通过。Vite 仅提示主 JS 分块超过 500 kB。仓库根目录 `git diff --check` 通过。
- 真后端联调、移动端抽屉与桌面键盘焦点的人工核验交由 T03。
