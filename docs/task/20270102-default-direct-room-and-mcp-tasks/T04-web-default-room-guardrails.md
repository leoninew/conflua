# Task / 子任务 T04：web-default-room-guardrails

最后修改时间: 2027-01-02 00:40:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`、`docs/plan/20270102-default-direct-room-and-mcp-tasks.md`（Rev 1，对应频道任务 `T29`，父任务 `T1`）
- **交付目标与验收**：在 Web 前端识别 `roomKind === "direct"` 内置默认直聊项目，实现三端项目列表固定置顶、名称本地化（「对话 / Chats」）与对话图标、隐藏删除与折叠菜单、编辑弹窗锁定目录只读及新建频道隐藏 Worktree 选项，满足验收 `A05`。
- **可写范围与前置依赖**：
  - 前置依赖：`T02`（频道 `T24`）；与 `T03`（CLI/MCP/Skill）完全隔离可并行
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/{RoomSwitcher,RoomOverviewDialog,RoomOverviewItem,MobileRoomPicker,RoomSetupDialog}.vue`
    - `web/src/domains/room/{projectDisplay,roomTabCollapse}.ts`
    - `web/src/domains/channel/ChannelCreateDialog.vue`
    - `web/src/i18n/**`
    - `web/tests/**`
- **实施步骤与检查入口**：
  1. 在 `web/src/services/roomApi.ts` 为 `Room` 增加可选 `roomKind?: "project" | "direct"`（缺省按 `"project"` 兼容旧版远端主机）。
  2. 在 `web/src/domains/room/projectDisplay.ts` 与 `roomTabCollapse.ts` 集中实现 `isDirectRoom(room)`、`displayRoomName(room, t)` 及置顶/不可折叠策略（排除内置直聊项目于折叠集合和普通拖拽排序之外）。
  3. 更新桌面项目栏（`RoomSwitcher.vue`）、项目总览弹窗（`RoomOverviewDialog.vue` / `RoomOverviewItem.vue`）与移动端选择器（`MobileRoomPicker.vue`）：固定首位显示本地化名称与对话图标，隐藏「删除」与「折叠」菜单项，兼容搜索过滤。
  4. 更新编辑项目弹窗（`RoomSetupDialog.vue`）锁定直聊项目 `workspacePath` 只读不可改；更新 `ChannelCreateDialog.vue` 在直聊项目下隐藏 Git Worktree 选项。
  5. 补齐 `zh-CN` / `en` 双语文案（`对话` / `Chats`、`system_room_protected`、`worktree_not_supported` 等错误文案）与 Vitest 单测。
  6. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run test && pnpm --dir web run build`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（基于已完成 T01+T02 的工作区，与 T03 并行；未执行 `git commit`；严格隔离在 `web/**` 与本任务文档，未改动 `crates/**`、`plugins/**` 或 `web/pnpm-lock.yaml`）
- 实际变更与偏差：
  1. 类型与错误码：`web/src/services/roomApi.ts` 新增 `RoomKind = "project" | "direct"` 与 `Room.roomKind?: RoomKind`（缺省按 `"project"` 兼容旧版远端主机）；`web/src/services/channelApi.ts` 在 `WorktreeContextErrorCode` 中补齐 `"worktree_not_supported"`。
  2. 共享判定与护栏：`web/src/domains/room/projectDisplay.ts` 新增 `isDirectRoom`、`displayRoomName`、`pinDirectRoomsFirst`、`omitRoomMenuEntries`，并扩展 `filterProjects(rooms, rawQuery, t?)` 支持本地化名称搜索；`web/src/domains/room/roomTabCollapse.ts` 更新 `normalizeEffectiveCollapsedRoomIds`、`resolveVisibleRooms`、`canCollapseRoom`、`mergeVisibleRoomOrder`、`moveVisibleRoomOrder`、`resolveMobilePickerRooms`，保证直聊项目固定置顶第一位、排除出折叠集合（含忽略历史本地存储）与普通项目拖拽/键盘重排。
  3. 三端列表与交互：`RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`、`MobileRoomPicker.vue` 统一展示本地化名称（「对话 / Chats」）与 `chat` 对话图标（`is-direct`），置顶于任何排序模式/历史折叠存储之上，隐藏「折叠 / 取消折叠 / 删除」菜单项与拖拽手柄/快捷键（右键菜单与下拉菜单同步清理分隔线），并在 handler 中二次拦截。
  4. 锁目录与隐 Worktree：`RoomSetupDialog.vue` 编辑直聊项目时将 `#setup-path` 设为只读（`readonly`、隐藏清空/浏览按钮、展示锁定提示并关联 `aria-describedby`），提交时跳过路径校验且 `updateRoom` 载荷不含 `workspacePath`；`ChannelCreateDialog.vue` 通过 `useRoomsStore()` 识别直聊项目，自动隐藏 Git Worktree 勾选区与分支/名称输入，并在打开/切换/提交时归零 `useWorktree` 与中止 `worktreeContext` 拉取。
  5. 双语文案：`web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补齐 `navigation.directRoomName`（`对话` / `Chats`）、`setup.directRoomPathLocked`、`errors.system_room_protected`、`errors.worktree_not_supported`。
  6. 单测与漂移修复：更新 `web/tests/domains/room/{projectDisplay,roomTabCollapse,RoomOverviewDialog,MobileRoomPicker}.test.ts` 与 `web/tests/i18n.test.ts`，新增 `web/tests/domains/room/RoomSetupDialogDirectGuard.test.ts` 与 `web/tests/domains/channel/ChannelCreateDialog.test.ts`；修复 `web/tests/domains/channel/ChannelEditDialog.test.ts` 缺少 `createPinia()` 的测试漂移。
  7. 偏差说明：无功能范围偏差。`RoomActions` 未改动 `web/src/domains/room/roomActions.ts`，而是在 `projectDisplay.ts` 提供 `omitRoomMenuEntries` 由 `RoomSwitcher.vue` 与 `RoomOverviewItem.vue` 复用，严格遵守任务可写文件边界；本任务未隐藏成员/任务/队列 Tab 或改造消息框（留待意图 3）。
- 检查结果（使用本机 corepack 缓存的 `pnpm 10.34.9` 实跑）：
  - `pnpm --dir web run typecheck`：通过（0 errors）
  - `pnpm --dir web run lint`：通过（0 errors / 0 warnings）
  - `pnpm --dir web run format`：通过（`All matched files use Prettier code style!`）
  - `pnpm --dir web run test`：通过（`234 passed (234)`、`1556 passed (1556)`、`0` 条 `[Vue warn]`）
  - `pnpm --dir web run build`：通过（`vue-tsc --build` + `vite build --mode release`，`4653 modules transformed`）
  - `git diff --check -- web/`：通过（无空白/冲突标记问题）
- 风险与阻塞：无。环境默认未将 `pnpm` 放入非交互 shell `PATH`，且 `corepack` `lastKnownGood.json` 指向 `pnpm 12.30.1`，本次使用 `~/.cache/node/corepack/v1/pnpm/10.34.9/bin/pnpm.cjs`（离线 `--frozen-lockfile` 恢复 `web/node_modules`，未改动 `web/pnpm-lock.yaml`）完成全部门禁实跑。
