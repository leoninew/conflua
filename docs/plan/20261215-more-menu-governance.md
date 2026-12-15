# Plan / 计划：more-menu-governance

最后修改时间: 2026-12-15 11:47:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261215-more-menu-governance.md`（状态：`Accepted`）
- 覆盖验收标准：`A01`–`A05`
- 频道任务：频道 `0SHAYW21M005G` 任务 `T2`（来源消息 `#16`）

## Technical decisions / 技术设计与决策

1. **左侧成员与分组节点（`MemberPanel.vue` + `room-sidebar.css`）**
   - 删除成员行内 `.sidebar-member-actions` 块，保留唯一 `DropdownMenuRoot` + `.sidebar-member-more-button`。
   - 桌面端 `.sidebar-member-more-button` 保持在 `.sidebar-member-controls` 流内（`width: 24px; height: 24px`），默认 `opacity: 0; pointer-events: none`，行 `:hover` / `:focus-within` / 菜单 `[data-state="open"]` 时显现，避免状态文字消失或水平抖动；触屏/移动端保持 `34×34px` 常显。
   - 分组节点桌面端保留 `.sidebar-group-add-button`（`+`）与 `.sidebar-group-more-button`（`...`）；触屏/移动端通过 `.sidebar-group-actions:has(.sidebar-group-more-button) .sidebar-group-add-button { display: none; }` 仅隐藏非根分组的冗余 `+`，保留根节点「全部成员」的 `+`。
2. **授权管理卡片与撤销确认窗（`RemoteAuthGrantCard.vue` + `RemoteAuthSettingsCard.vue` + `zh-CN.ts` / `en.ts`）**
   - `RemoteAuthGrantCard.vue` 复用 `.entity-card-actions` 与 `.entity-card-more`，有效授权展示渠道图标 + 单个 `...` 菜单（菜单项为红色危险项「撤销」，触发 `requestRevoke(device)`）；移除 `<= 640px` 整行折行布局。
   - `RemoteAuthSettingsCard.vue` 新增撤销确认 `AppDialog`（沿用 `DeviceManageDialogs.vue` 的 `secondary` 取消 + `warning` 确认按钮布局），根据 `accessModes.length > 1` 区分单通道/全通道提示文案，弹窗内管理 `revokingBusy` 与 `revokeError`。
3. **项目总览弹窗行（`RoomOverviewItem.vue` + `RoomOverviewDialog.vue`）**
   - `RoomOverviewItem.vue` 将编辑/删除双图标替换为单个 `DropdownMenuRoot` + `.icon-button.project-overview-row-more`（`...`），复用 `room-switcher-menu`（编辑、删除）。
   - `RoomOverviewDialog.vue` 样式调整为桌面悬停/聚焦/菜单展开时显示、触屏常显并适配 `34×34px` 热区。
4. **右侧详情面板头部操作（`MessageDetails.vue` + `TaskDetails.vue` + `room-details.css`）**
   - `MessageDetails.vue` 的频道/成员/分组详情区块标题右侧改为 `.icon-button.detail-more-button` + `DropdownMenuRoot`（`room-switcher-menu`），复用既有动作（编辑/归档/恢复/删除）和禁用/只读条件。
   - `TaskDetails.vue` 将 `编辑 / 删除` 收口为 `.detail-panel-actions` 中收起按钮左侧的单个 `...` 菜单按钮（`DropdownMenuRoot` + `room-switcher-menu`）。
   - 清理无引用旧 CSS 类。

## Implementation steps / 实施步骤

1. 改造 `MemberPanel.vue` 与 `room-sidebar.css`。
2. 改造 `RemoteAuthGrantCard.vue`、`RemoteAuthSettingsCard.vue` 及中英文 i18n 文案。
3. 改造 `RoomOverviewItem.vue` 与 `RoomOverviewDialog.vue`。
4. 改造 `MessageDetails.vue`、`TaskDetails.vue` 与 `room-details.css`。
5. 运行前端 `typecheck`、`lint`、`format`、`vitest`（含告警检查），核对 Portal z-index 与样式一致性，记录 `docs/verification/20261215-more-menu-governance.md` 并更新任务 `T2`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：R1，`D:\SourceCodes\mywork\conflua`，主责 `产品（0SHAYYDJ403SY）`
- 阶段授权：频道 `0SHAYW21M005G` 消息 `#16` 确认范围并授权调整，任务登记于频道任务 `T2`。

## Checks and review / 检查与审查记录

- 已完成全部 4 处治理改动与前端全量检查，详见 `docs/verification/20261215-more-menu-governance.md`（`vue-tsc`、`eslint`、`prettier`、`vitest` 802 passed 均 0 错 0 告警）。
