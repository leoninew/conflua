# Plan / 计划：ctxmenu-nav-projects-channels-members

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-nav-projects-channels-members.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段一 / Flow 1.3；前置 Flow 1.1 `69ebd7cc` 与 Flow 1.2 `160ae5ac` 均已合入）
- 验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **项目动作共享真源（`web/src/domains/room/roomActions.ts`）**：
   - 抽取纯函数 `buildRoomActions(params)` 与 `buildRoomContextMenuItems(params)`，供 `RoomSwitcher.vue`（顶栏项目 Tab `...` 与右键）和 `RoomOverviewItem.vue`（总览弹窗行 `...` 与右键）共同消费：
     - 动作顺序与分组：
       1. 标为已读（`hasUnread` 时显示）；
       2. 编辑（`navigation.edit`）、折叠/展开（总览支持折叠与展开，Tab 支持折叠且遵守 `canCollapse` 禁用态）；
       3. 分隔线（仅 `canOpenWorkspace && Boolean(room.workspacePath)` 时显示）：在文件管理器中打开（`desktopShell.openInExplorer`）、在终端中打开（`desktopShell.openInTerminal`）、**在外部 IDE 打开**（`externalEditor.openAction`）；
       4. 分隔线：删除（`common.delete`，危险红字 `tone: "destructive"`）。
   - `RoomSwitcher.vue` 新增 `handleOpenRoomEditor(room)`（调用 `openWorkspaceInEditor({ roomId: room.id, channelId: null })`，复用 `reportWorkspaceOpenFailure` 并补充 `editor_unavailable` 提示 `externalEditor.unavailable`），并透传 `open-editor` 事件给 `RoomOverviewDialog` / `RoomOverviewItem`。
   - 右键项目 Tab（`.project-tab-item`）或总览行（`.project-overview-item`）：调用 `openContextMenuFromEvent(event, { targetEl, ariaLabel, items })`，**绝不调用 `selectRoom` 切换当前项目**，仅通过 `.is-context-target` 轻高亮并作用于该目标；订阅 `onContextMenuOpen` 同步关闭已有 `openMenuRoomId`；保持 `VueDraggable` 拖拽排序（仅左键发起）与右键零冲突。

2. **频道树动作共享真源（`web/src/domains/channel/channelActions.ts`）**：
   - 抽取纯函数 `buildChannelActions(params)` 与 `buildChannelContextMenuItems(params)`，统一供 `ChannelBar.vue` 的 `...` 下拉菜单与右键菜单使用（动作集合与 `MessageDetails.vue` 对齐）：
     - **默认频道（`kind === "default"`）**：查看详情、标为已读（有未读时）、导出 Markdown（`channel.exportMarkdown`） \|（本机桌面态且有有效路径时）在文件管理器中打开 / 在终端中打开 / 在外部 IDE 打开 \| 清空消息（危险）；
     - **自定义活跃频道（`kind === "custom"`）**：查看详情、标为已读（有未读时）、编辑、导出 Markdown \|（本机桌面态且有有效路径时）打开文件管理器 / 终端 / 外部 IDE \| 归档（`canArchiveChannel` 满足时）、清空消息、删除（危险）；
     - **已归档子频道（`kind === "archived"`）**：查看详情、编辑、导出 Markdown \|（本机桌面态且有有效路径时）打开文件管理器 / 终端 / 外部 IDE \| 恢复（`channel.restoreAction`）、删除（危险）；
     - **静态占位节点**（`archived-root`、`archived-status`、`archived-load-more`）：返回空列表，不弹业务右键菜单。
   - 路径判定与本机打开动作：在 `ChannelBar.vue` 接入 `canOpenLocalDesktopWorkspace`（`!mobile`）、`openWorkspaceInExplorer`、`openWorkspaceInTerminal`、`openWorkspaceInEditor`（沿用 `MessageDetails.vue` 的 `canOpenChannelWorkspace` 判定：非移动本机桌面态且 `Boolean(channel.workingPath?.trim())`）；新增 `export: [channel: Channel]` emit，经 `useRoomSidebarBindings.ts` 与 `RoomPage.vue` 接至 `interactions.exportChannelMarkdown`。
   - 右键非当前频道行仅高亮 `.is-context-target` 并针对该 `channel` 执行操作，**绝不触发 `select` 切换当前频道**；订阅 `onContextMenuOpen` 关闭已有 `openMenuKey`。

3. **成员与分组树共享动作真源（`web/src/domains/room/memberSidebarAction.ts` + `MemberPanel.vue`）**：
   - 在 `memberSidebarAction.ts` 扩展并导出共享菜单构造器（供 `MemberPanel.vue` `...` 与右键共用）：
     - **Agent 成员**：
       - 活跃非归档态：查看详情、发消息、主动作（查看活动终端 / 中断 / 恢复等）、筛选消息 \| 切换托管/外部模式、编辑、关闭会话、**复制会话 ID**（`Boolean(member.sessionId)` 时显示，写入剪贴板并弹 toast） \| 移除（危险）；
       - 归档只读态（`readonly === true`）：自动隐藏所有写操作（发消息、中断、恢复、切模式、编辑、关闭会话、移除），仅保留只读动作（查看详情、筛选消息、有 `sessionId` 时复制会话 ID）。
     - **根分组「全部」与自定义分组**：
       - 活跃非归档态：查看详情、发消息（仅自定义分组）、添加成员、批量关闭空闲会话（沿用原禁用条件）、批量恢复离线成员（沿用原禁用条件） \| 编辑分组、删除分组（仅自定义分组，危险）；
       - 归档只读态：仅保留查看详情（不显示任何写操作）。
     - **人类成员「用户」**：查看详情、筛选消息（活跃与只读态均可用）。
   - 右键成员或分组节点仅高亮 `.is-context-target`，**绝不触发左键筛选切换或选中**；订阅 `onContextMenuOpen` 关闭已有 `openMenuKey`。
   - 复用 `copyText`（`@/utils/clipboard`）与 `useToastsStore()` 完成复制会话 ID 反馈。

4. **i18n 与移动端零回归**：
   - 在 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补充对称的新文案键（如 `sidebar.copySessionId`、`sidebar.sessionIdCopied`；其余复用已有 `externalEditor.openAction`、`channel.exportMarkdown`、`desktopShell.openInExplorer`、`desktopShell.openInTerminal` 等，确保 `tests/i18n.test.ts` 全绿）。
   - 严守移动端零介入：`openContextMenuFromEvent` 已内置 `isContextMenuEnabled()`（`<= 720px` / 触屏 / Android 直接放行），且不改动 `MobileRoomPicker` 与移动端抽屉点击行为。
   - **并行避让边界**：本 Flow 禁止触碰 `web/src/domains/workspace/*`、`web/src/domains/room/RoomComposer.vue` 及 `web/tests/domains/workspace/*`。

## Implementation steps / 实施步骤

1. 新建 `web/src/domains/room/roomActions.ts`：实现项目 `...` 与右键共享动作纯函数（含外部 IDE 打开）。
2. 更新 `web/src/domains/room/RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`：接入共享动作、补齐外部 IDE 打开、接入 Tab 与总览行右键菜单（不切当前项目、`.is-context-target`、拖拽与弹窗共存）。
3. 新建 `web/src/domains/channel/channelActions.ts`：实现默认/自定义/已归档频道共享动作纯函数（含导出 Markdown 与本机 Explorer/Terminal/IDE 打开，静态占位节点返回空）。
4. 更新 `web/src/domains/channel/ChannelBar.vue`、`web/src/domains/room/useRoomSidebarBindings.ts`、`web/src/domains/room/RoomPage.vue`：接入频道共享动作、`export` 事件透传与频道树右键菜单（不切当前频道）。
5. 扩展 `web/src/domains/room/memberSidebarAction.ts` 并更新 `web/src/domains/room/MemberPanel.vue`：接入成员/分组/人类节点共享动作与右键菜单，补齐「复制会话 ID」，严守归档只读边界与不误触发左键筛选。
6. 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补充对称文案键。
7. 编写/补齐单元测试：
   - `web/tests/domains/room/roomActions.test.ts`
   - `web/tests/domains/channel/channelActions.test.ts`
   - `web/tests/domains/room/memberSidebarAction.test.ts`（或更新既有测试）
   - 补齐组件级右键不切换上下文、只读态、本机 vs 远端显隐与移动端零触发断言。
8. 运行全量前端门禁与构建检查，完成后回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：`RoomOverviewDialog` 处于 `AppDialog` 内，已由 Flow 1.1 保障 `z-index: 95`、`pointer-events: auto` 与 `WeakSet` 事件协同，本 Flow 需确认点击总览行右键动作后不误关或误切项目。
