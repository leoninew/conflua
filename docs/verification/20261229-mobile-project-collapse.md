# Verification / 验证：mobile-project-collapse

最后修改时间: 2026-12-29 13:22:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 `docs/intent/20261229-mobile-project-collapse.md` 与 `docs/plan/20261229-mobile-project-collapse.md` 核对真实 diff，变更严格限定在 `web/` 前端代码、单元测试与 Flow 工程文档，未修改后端接口、数据库结构、PC 端 Tab/`RoomOverviewDialog` 行为或 Android 原生壳，无范围外改动。
- 独立验收复核：拉起 `验收`（`0SP3M6CNM0BAC`，`antigravity` / `gemini-4-neon` / `high`）执行 `T1` 只读审查（频道 `0SP30W6PC0BP8` `seq: 7`），结论为**验收通过**，并提出 2 项非阻塞优化建议，主责已一并落地并复验通过：
  1. `web/src/domains/room/MobileRoomPicker.vue`：为排序菜单内「显示折叠项目」复选项补充隐藏未读折叠项时的 `aria-label`（`showCollapsedOptionAriaLabel`），与排序触发按钮及 A04 无障碍语义完全对齐；
  2. `web/src/domains/room/roomTabCollapse.ts` 与 `web/src/domains/room/RoomSwitcher.vue`：`canCollapseRoom` 新增可选参数 `collapsingRoomId` 并由 `canCollapseTab` 透传，闭合仅剩 2 个可见项目时折叠当前活跃项在路由异步切换窗口内的竞态边界。
- 涉及代码与测试文件（共 8 个）：
  - 折叠逻辑与接线：`web/src/domains/room/roomTabCollapse.ts`、`web/src/domains/room/RoomSwitcher.vue`、`web/src/domains/room/MobileRoomPicker.vue`
  - 国际化文案：`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 单元测试：`web/tests/domains/room/roomTabCollapse.test.ts`、`web/tests/domains/room/MobileRoomPicker.test.ts`、`web/tests/domains/room/RoomOverviewDialog.test.ts`
- Flow 文档（共 3 份）：
  - `docs/intent/20261229-mobile-project-collapse.md`
  - `docs/plan/20261229-mobile-project-collapse.md`
  - `docs/verification/20261229-mobile-project-collapse.md`

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `RoomSwitcher.vue` 向 `MobileRoomPicker.vue` 透传服务端共享的 `effectiveCollapsedRoomIds` 与 `canCollapseTab`；`roomTabCollapse.test.ts`（6 项单测）与 `MobileRoomPicker.test.ts` 验证每次打开抽屉默认关闭 `showCollapsed`、隐藏已折叠项目，并在全折叠极端状态下保底保留 1 个可见项目；独立验收 `T1` 通过。 |
| A02 | 通过 | `MobileRoomPicker.vue` 行内 `...` 菜单在「编辑」与「删除」之间展示「折叠 / 取消折叠」；`roomTabCollapse.test.ts`、`MobileRoomPicker.test.ts` 与 `RoomOverviewDialog.test.ts` 移动端接线测试验证仅剩最后 1 个可见项目及切离活跃项目窗口内均禁用「折叠」、折叠非当前与当前活跃项目均保持抽屉打开（当前活跃项目自动切至相邻可见项目）、点击或进入已折叠项目经 `RoomSwitcher.handleSelectRoom` 自动取消折叠；独立验收 `T1` 通过。 |
| A03 | 通过 | `MobileRoomPicker.vue` 排序菜单底部分隔线后新增「显示折叠项目」复选项（含折叠计数 `显示折叠项目（N）` / `Show collapsed projects (N)`），开启后展示全部项目并以 `.is-collapsed` 弱化名称 + `.mobile-project-collapsed-badge` 角标区分；`MobileRoomPicker.test.ts` 验证该开关不写入 `mobile-projects-sort`、重开抽屉自动恢复关闭，且未开启时搜索关键词可穿透命中已折叠项目；项目总数 `> 1` 或存在折叠项时排序入口始终可见；独立验收 `T1` 通过。 |
| A04 | 通过 | `MobileRoomPicker.test.ts` 与 `RoomOverviewDialog.test.ts` 验证隐藏的已折叠项目有未读消息时，顶部按钮与「全部标为已读」继续覆盖全量项目，排序触发按钮右上角与「显示折叠项目」菜单项均展示未读红点并在各自 `aria-label` 中说明，切换开关通过单一 `role="status"` 播报；`i18n.test.ts`（3 项单测）验证中英文键与插值参数完全一致；独立验收 `T1` 建议已采纳并复验通过。 |
| A05 | 通过 | 收口修复后重跑前端 `format`、`lint`、`typecheck`、定向与全量 `vitest`（195 文件 / 1292 用例全通过，本变更相关用例零警告）、`build` 与 `git diff --check` 全部通过（见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && corepack.cmd pnpm run lint` | 通过（ESLint 0 error / 0 warning） |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 0 error） |
| `cd web && corepack.cmd pnpm exec vitest run --reporter=default --silent=false --no-color tests/domains/room/roomTabCollapse.test.ts tests/domains/room/MobileRoomPicker.test.ts tests/domains/room/RoomOverviewDialog.test.ts tests/domains/room/mobileProjectSort.test.ts tests/i18n.test.ts` | 通过（5 test files / 33 tests passed，零警告） |
| `cd web && corepack.cmd pnpm exec vitest run --reporter=default --silent=false --no-color` | 通过（195 test files / 1292 tests passed；全量输出中 `mobileWorkspaceBrowser.test.ts`、`mobileWorkspaceViewer.test.ts` 与 `workspaceComponents.test.ts` 存在与本变更无关的既有 Vue `onBeforeUnmount` 警告，本变更涉及用例零警告） |
| `cd web && corepack.cmd pnpm run build` | 通过（`vue-tsc --build && vite build --mode release` 构建成功，耗时 `1m 8s`） |
| `git diff --check` | 通过（无空白/行尾异常） |
| 独立只读验收（`验收` / `T1`） | 通过（频道 `0SP30W6PC0BP8` `seq: 7`）；2 项非阻塞细节建议均已落地并复验。 |
| 真机 / 窄屏浏览器实测 | 未在当前自动化环境中执行；留待用户在手机或窄屏浏览器确认最终视觉与触控体验。 |

## Risks and conclusion / 风险与结论

- **剩余风险**：尚未在真实移动设备或窄屏浏览器中目视核验 360px 宽度下的下拉菜单宽度与角标对齐；样式已按 `min(280px, calc(100vw - 24px))` 与 `position: absolute` 右上角红点对齐桌面端 `project-switcher-overview-dot` 处理。
- **结论**：验收项 `A01`–`A05` 与独立审查均全部通过，代码与 Flow 文档已就绪，等待用户确认是否提交及临时验收会话处置方式。
