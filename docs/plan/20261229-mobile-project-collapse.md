# Plan / 计划：mobile-project-collapse

最后修改时间: 2026-12-29 12:18:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261229-mobile-project-collapse.md`（状态：`Accepted`）
- 覆盖范围：移动端「切换项目」抽屉接入共享项目折叠状态、行内 `...` 折叠/取消折叠、排序菜单「显示折叠项目」开关、搜索穿透与未读折叠提示
- 验收编号：`A01`–`A05`

## Technical decisions / 技术设计与决策

1. **折叠纯函数扩展（`web/src/domains/room/roomTabCollapse.ts`）**：
   - 新增 `normalizeEffectiveCollapsedRoomIds(rooms, collapsedRoomIds, activeRoomId)`：将传入的折叠 ID 集过滤到当前存在的项目，并在极端全折叠场景下保底保留 `activeRoomId`（若存在）或首个项目为可见，保证默认视图永不为空；同时保留 `RoomSwitcher` 传入的 `effectiveCollapsedRoomIds` 在切离活跃项目时的瞬时隐藏语义。
   - 新增 `resolveMobilePickerRooms(rooms, { collapsedRoomIds, activeRoomId, showCollapsed, searchQuery })`：
     - `searchQuery.trim().length > 0`：穿透搜索全量 `rooms`（调用 `filterProjects`）；
     - `showCollapsed === true`：返回全量 `rooms` 拷贝；
     - 否则：过滤掉 `normalizeEffectiveCollapsedRoomIds` 中的折叠项目，仅展示未折叠项目。
   - 排序仍完全复用 `sortProjects(candidates, sortPreference, ...)`，不改动 `mobileProjectSort.ts` 的本地持久化 schema（`showCollapsed` 为抽屉会话内局部 `ref(false)`，每次打开抽屉重置为 `false`）。

2. **父子通信统一（`web/src/domains/room/RoomSwitcher.vue` ↔ `MobileRoomPicker.vue`）**：
   - `RoomSwitcher.vue` 向 `<MobileRoomPicker>` 新增透传：
     - `:collapsed-room-ids="effectiveCollapsedRoomIds"`
     - `:can-collapse-room="canCollapseTab"`
     - `@select="handleSelectRoom"`、`@collapse="handleCollapseRoom"`、`@uncollapse="handleUncollapseRoom"`
   - `MobileRoomPicker.vue` 移除直接 `router.push` 调用，改为 `emit("select", room)`，与 `RoomOverviewDialog` 保持同一路径：点击已折叠项目时由 `RoomSwitcher.handleSelectRoom` 先清 `collapsingRoomId` 并调用 `uiOrderStore.uncollapseRoom(room.id)` 再路由跳转。
   - `MobileRoomPicker.vue` 新增可选 props `collapsedRoomIds?: ReadonlySet<string>` 与 `canCollapseRoom?: (roomId: string) => boolean`，未传时安全回退（无折叠项、且当未折叠项目数 `> 1` 时可折叠），保证独立渲染和既有测试兼容。

3. **移动端交互、视觉与无障碍（`web/src/domains/room/MobileRoomPicker.vue`）**：
   - **排序入口显示条件**：`showSortTrigger = computed(() => props.rooms.length > 1 || collapsedCount.value > 0)`，同步更新关闭 `sortMenuOpen` 的 `watch`。
   - **排序触发按钮状态**：
     - 激活高亮：`isSortTriggerActive = computed(() => isCustomSort.value || showCollapsed.value)`；
     - 隐藏折叠项未读角标：`hasCollapsedActivity` 检查 `effectiveCollapsedSet` 中是否存在 `hasActivity(room.id)`；`hasHiddenCollapsedActivity = !showCollapsed && hasCollapsedActivity` 时，在 `.mobile-project-sort-trigger`（`position: relative`）右上角渲染 `.navigation-message-dot.mobile-project-sort-collapsed-dot`（对齐 PC 总览按钮 `.project-switcher-overview-dot`），与内联「未读优先」黄点互不冲突；
     - 无障碍名称 `sortTriggerAriaLabel`：在原排序描述后按需追加 `showingCollapsedProjects` 与 `collapsedProjectsHaveUnread` 说明（均关闭时保持原格式不变，满足 Label in Name）。
   - **排序下拉菜单**：
     - 在现有 `DropdownMenuSeparator` 后的复选区内，紧接「未读优先」新增 `DropdownMenuCheckboxItem`：「显示折叠项目」（`collapsedCount > 0` 时显示 `显示折叠项目（{count}）` / `Show collapsed projects ({count})`），前置复用已注册图标 `chevrons-up-down`；当 `hasHiddenCollapsedActivity` 为真时在文案旁显示未读红点；
     - 将 `.mobile-project-sort-menu` 的 `max-width` 调整为 `min(280px, calc(100vw - 24px))` 以完整容纳中英文带计数文案；
     - 切换开关时通过现有单一 `role="status"` 区域播报 `showCollapsedAnnounced` / `hideCollapsedAnnounced`。
   - **项目行视觉与 `...` 菜单**：
     - 已折叠行添加 `.is-collapsed`（名称使用 `hsl(var(--muted-foreground))`）并在名称区与右侧状态区之间渲染 `.mobile-project-collapsed-badge`（复用 `navigation.collapsed`，样式与 PC `RoomOverviewItem` 对齐，遵循 `frontend-ui-contracts` 语义字号/字重 token）；
     - 行级 `...` 菜单在「编辑」与「删除」之间渲染：已折叠项显示「取消折叠」（`chevrons-up-down`），未折叠项显示「折叠」（`chevrons-down-up`，`:disabled="!roomCanCollapse(room.id)"`）；
     - `triggerCollapse` / `triggerUncollapse` 仅关闭 `openMenuRoomId` 与 `sortMenuOpen`，**不关闭抽屉 `open`**，满足 D03。

4. **回滚策略**：
   - 变更完全局限于 `web/` 前端组件、纯函数、双语文案与单测，无服务端数据或本地缓存结构破坏性变更，可随时整块回退。

## Implementation steps / 实施步骤

1. 更新 `web/src/domains/room/roomTabCollapse.ts`，新增 `normalizeEffectiveCollapsedRoomIds` 与 `resolveMobilePickerRooms`。
2. 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`，在 `navigation` 下新增「显示折叠项目」、计数、无障碍补充说明与状态播报文案。
3. 更新 `web/src/domains/room/MobileRoomPicker.vue`，接入折叠过滤、行内角标与 `...` 菜单「折叠 / 取消折叠」、排序菜单「显示折叠项目」复选项、隐藏折叠项未读角标及 `@select` / `@collapse` / `@uncollapse` 事件。
4. 更新 `web/src/domains/room/RoomSwitcher.vue`，向 `<MobileRoomPicker>` 透传折叠状态与动作回调。
5. 补齐单元测试：
   - `web/tests/domains/room/roomTabCollapse.test.ts`：覆盖 `normalizeEffectiveCollapsedRoomIds` 与 `resolveMobilePickerRooms`（默认隐藏、全折叠保底、开启显示折叠、非空搜索穿透）；
   - `web/tests/domains/room/MobileRoomPicker.test.ts`：覆盖默认隐藏折叠项目、排序入口可见性、未读折叠红点与无障碍文案、行内 `...`「折叠 / 取消折叠」及最后一项禁用、点击「显示折叠项目」切换与重开重置、搜索穿透及中英文文案；
   - `web/tests/domains/room/RoomOverviewDialog.test.ts`：补充 `RoomSwitcher` 移动端视口（`matchMedia.matches = true`）接线测试，验证移动端折叠非当前/当前项目、隐藏未读红点与选中折叠项目自动取消折叠。
6. 在 `web/` 运行全套只读质量门禁与构建核验，输出验证文档 `docs/verification/20261229-mobile-project-collapse.md` 并在频道回报结果。

## Tasks and dependencies / 任务拆解与依赖

单模块前端小变更，不拆分多子任务，由当前会话（`产品` / `0SP30XQKC0AG4`）连续执行 Intent → Plan → Implementation → Verification。

- 方案修订与授权依据：工作目录 `D:/SourceCodes/mywork/conflua`（基线 `HEAD: e73dda0b`），频道 `0SP30W6PC0BP8` `seq: 3` 用户确认全部推荐项并授权继续推进。

## Checks and review / 检查与审查记录

- 计划检查入口（在 `web/` 执行）：
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color`
  - `corepack.cmd pnpm run build`
  - `git diff --check`
- 实际检查与审查结论将于验证阶段写入 `docs/verification/20261229-mobile-project-collapse.md`。
