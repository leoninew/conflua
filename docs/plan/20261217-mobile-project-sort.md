# Plan / 计划：mobile-project-sort

最后修改时间: 2026-12-17 08:38:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261217-mobile-project-sort.md`（状态：`Accepted`）
- 覆盖范围：移动端「切换项目」抽屉（`web/src/domains/room/MobileRoomPicker.vue`）排序能力、本地偏好持久化、图标、双语文案与单元测试
- 验收编号：`A01`–`A05`

## Technical decisions / 技术设计与决策

1. **偏好模型与缓存契约**：
   - 在 `web/src/services/cacheKeys.ts` 的 `AppResource` 新增 `"mobile-projects-sort"`，通过 `appCacheKey("mobile-projects-sort")` 自动获得与 `selected-room`、`rooms-order` 一致的 `local` / `peer` / `instance` 隔离前缀，并自动被 `removeDeviceCacheStorage` 清理。
   - 偏好结构为：
     ```ts
     export type MobileProjectSortMode = "default" | "name-asc" | "name-desc";
     export type MobileProjectSortPreference = {
       mode: MobileProjectSortMode;
       unreadFirst: boolean;
     };
     ```
   - 独立存储，不读写 `rooms-order`；切回 `mode: "default"` 且 `unreadFirst: false` 时无损还原传入 `rooms` 顺序。
2. **排序算法与稳定性（`web/src/domains/room/mobileProjectSort.ts`）**：
   - 提供纯函数 `parseMobileProjectSortPreference(raw)` 与 `sortProjects(rooms, preference, { locale, hasActivity })`：
     - 严格拷贝并返回新数组，不修改入参；
     - 记录各项目原始下标 `index`，作为稳定排序兜底键；
     - 若 `unreadFirst` 为 `true` 且提供 `hasActivity`，将 `hasActivity(room.id) === true` 的项目排在前面（`RoomSwitcher` 传入的 `roomHasActivity` 已排除当前活跃项目，与列表未读黄点完全一致）；
     - 名称排序使用 `new Intl.Collator(locale || "zh-CN", { numeric: true, sensitivity: "base" })` 比较 `room.name.trim()`：`zh-CN` 下按拼音 + 自然数字 + 忽略大小写，`en` 下按字母 + 自然数字 + 忽略大小写；比较结果为 `0` 时按原始下标保序。
   - 提供响应式 composable `useMobileProjectSort(storage?)`：
     - 监听 `computed(() => appCacheKey("mobile-projects-sort"))`（`immediate: true, flush: "sync"`），切换远端设备/实例时即时加载对应偏好；
     - 提供 `sortPreference`、`isCustomSort`、`setSortMode`、`setUnreadFirst`、`toggleUnreadFirst`。
3. **移动端交互与无障碍（`web/src/domains/room/MobileRoomPicker.vue` + `AppIcon.vue`）**：
   - 在 `AppIcon.vue` 注册 `@lucide/vue` 图标：`arrow-up-down`（`ArrowUpDown`）、`arrow-down-a-z`（`ArrowDownAZ`）、`arrow-up-z-a`（`ArrowUpZA`）。
   - 搜索区升级为 `.mobile-project-toolbar` 横向布局（搜索输入框 `flex: 1 1 auto; min-width: 0`，右侧排序按钮 `flex: none; min-height: 44px; min-width: 44px; border-radius: 6px`）；项目数 `<= 1` 时隐藏排序按钮。
   - 排序按钮展示状态图标与紧凑短文案：
     - 默认且未开未读优先：`[arrow-up-down] 默认 / Default`（常规边框底色）；
     - 仅开启未读优先：`[未读黄点] 未读 / Unread`（激活高亮态）；
     - 名称正序：`[arrow-down-a-z] A-Z`（激活高亮态；叠加未读优先时右侧带紧凑黄点）；
     - 名称倒序：`[arrow-up-z-a] Z-A`（激活高亮态；叠加未读优先时右侧带紧凑黄点）。
   - 下拉菜单复用 `.room-switcher-menu`（`z-index: 60` 高于 `AppSheet` 的 `50`），使用 Reka UI `DropdownMenuRadioGroup` + `DropdownMenuRadioItem`（默认顺序 / 名称正序 A → Z / 名称倒序 Z → A）、`DropdownMenuSeparator` 与 `DropdownMenuCheckboxItem`（未读优先），并在右侧展示勾选图标。
   - 无障碍与返回栈：
     - 排序按钮 `aria-label` 严格包含可见短文案（满足 WCAG 2.5.3 Label in Name）；
     - 抽屉内保留单个 `<p class="sr-only" role="status" aria-live="polite">`，仅在用户主动切换排序时更新一次结果播报；
     - 排序菜单与行级 `...` 菜单互斥打开，并统一由 `useBackHandler` 优先关闭，避免返回键误关整个抽屉。
4. **回滚与恢复**：
   - 变更仅涉及前端文件与新增本地缓存键 `mobile-projects-sort`，无数据库或接口迁移，必要时可直接回退对应前端提交，无数据兼容风险。

## Implementation steps / 实施步骤

1. 更新 `web/src/services/cacheKeys.ts`，在 `AppResource` 添加 `"mobile-projects-sort"`。
2. 新建 `web/src/domains/room/mobileProjectSort.ts`，实现 `MobileProjectSortMode`、`MobileProjectSortPreference`、`parseMobileProjectSortPreference`、`sortProjects` 与 `useMobileProjectSort`。
3. 更新 `web/src/components/AppIcon.vue`，注册 `arrow-up-down`、`arrow-down-a-z`、`arrow-up-z-a`。
4. 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`，补充 `navigation` 下的排序短文案、菜单选项、无障碍标签与状态播报文案。
5. 更新 `web/src/domains/room/MobileRoomPicker.vue`，接入搜索+排序工具栏、排序下拉菜单、状态播报、`useBackHandler` 菜单关闭与样式。
6. 新增 `web/tests/domains/room/mobileProjectSort.test.ts` 并补充 `web/tests/services/cacheStorage.test.ts` 覆盖设备缓存清理。
7. 在 `web/` 运行 `format`、`lint`、`typecheck`、`test` 与 `build` 验证全部通过，记录验证文档并汇报。

## Tasks and coordination / 子任务与协调

小变更不拆分多子任务，由当前会话连续完成 Intent → Plan → Implementation → Verification。

- 方案修订、权威协调根与主责：`D:/SourceCodes/mywork/conflua` / `产品`（`0SJ5Z5ZJ801SQ`）
- 阶段授权：用户于频道 `0SJ5Z3TE00111` `seq: 3` 确认方案并授权整理文档后直接实施。

## Checks and review / 检查与审查记录

- 计划检查入口（均在 `web/` 目录执行）：
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color`
  - `corepack.cmd pnpm run build`
  - `git diff --check`
- 实际检查结果与审查结论将在验证完成后记录于 `docs/verification/20261217-mobile-project-sort.md`。
