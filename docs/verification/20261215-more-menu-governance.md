# Verification / 验证：more-menu-governance

最后修改时间: 2026-12-15 11:51:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- 对齐意图 `docs/intent/20261215-more-menu-governance.md`（`Accepted`）与计划 `docs/plan/20261215-more-menu-governance.md`（`Accepted`），无范围偏差。
- 本次治理改动文件：
  - 成员与分组节点：`web/src/domains/room/MemberPanel.vue`、`web/src/domains/room/room-sidebar.css`、`web/src/domains/room/MemberTerminalDrawer.vue`
  - 授权管理卡片与撤销确认弹窗：`web/src/domains/settings/RemoteAuthGrantCard.vue`、`web/src/domains/settings/RemoteAuthSettingsCard.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 项目总览弹窗行：`web/src/domains/room/RoomOverviewItem.vue`、`web/src/domains/room/RoomOverviewDialog.vue`
  - 右侧详情面板头部操作：`web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/TaskDetails.vue`、`web/src/domains/room/room-details.css`
- 工作区中同时存在前序已获授权的「添加任务」按钮调整改动（`RoomConversationHeader.vue`、`room-conversation.css`、`room-responsive.css`、`TaskDetails.vue`），均通过本轮完整检查。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `MemberPanel.vue` 移除行内 `.sidebar-member-actions`，桌面与移动端统一使用单个 `.sidebar-member-more-button` 下拉菜单；`room-sidebar.css` 桌面悬停/聚焦/展开时平滑显现且不再隐藏 `.sidebar-member-status`；分组节点桌面端保留 `+` 与 `...`，移动端/触屏仅隐藏非根分组行内 `+`，根节点保留 `+`；`MemberTerminalDrawer.vue` 同步更新焦点恢复选择器。 |
| A02 | 通过 | `RemoteAuthGrantCard.vue` 复用 `.entity-card-actions` 与 `.entity-card-more`，有效授权收口为 `...` 下拉菜单（危险项「撤销」触发 `requestRevoke`），已撤销项保持只读标签；`RemoteAuthSettingsCard.vue` 新增 `AppDialog` 撤销确认弹窗，区分单通道与多通道提示并处理 `revokingBusy` / `revokeError`；待审批请求保持「拒绝 / 批准」外露。 |
| A03 | 通过 | `RoomOverviewItem.vue` 将双图标改为单个 `DropdownMenuRoot` + `...` 菜单（编辑、删除），与 `RoomSwitcher` / `MobileRoomPicker` 一致；`RoomOverviewDialog.vue` 桌面悬停/展开显现，触屏常显并适配 `34×34px` 热区。 |
| A04 | 通过 | `MessageDetails.vue`（频道/成员/分组详情）与 `TaskDetails.vue`（任务详情）头部操作全部收口为 `.icon-button.detail-more-button` + `DropdownMenuRoot`（`room-switcher-menu`），保留全部既有动作、禁用与只读约束，并清理无引用旧 CSS。 |
| A05 | 通过 | `vue-tsc --build`、`eslint .`、`prettier --check .` 与 `vitest run`（107 文件 802 passed）全部 0 错误 0 警告通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 0 错误） |
| `cd web && corepack.cmd pnpm run lint` | 通过（`eslint .` 0 错误、0 警告） |
| `cd web && corepack.cmd pnpm run format` | 通过（`prettier --check .` 全部符合格式） |
| `cd web && corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color` | 通过（107 个测试文件、802 tests passed，0 警告） |

## Risks and conclusion / 风险与结论

- **未运行项**：未启动浏览器对移动端与桌面端逐页做视觉截图验证（已核对 `overlays.css` 的 z-index 层级、Reka UI `DialogRoot` 内 `DropdownMenuRoot` 模态交互策略及触摸热区 CSS；建议刷新界面后在成员栏、授权管理、项目总览弹窗与详情面板抽查确认）。
- **结论**：全部验收标准 `A01`–`A05` 与前端全量检查均已通过，待用户验收后按需提交。
