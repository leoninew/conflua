# Verification / 验证：mobile-project-sort

最后修改时间: 2026-12-17 09:11:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 `docs/intent/20261217-mobile-project-sort.md` 与 `docs/plan/20261217-mobile-project-sort.md` 核对全部差异，仅改动 `web/` 前端相关文件与 SpecFlow 文档，未修改后端接口、桌面端项目 Tab / `RoomOverviewDialog` 或 Android 原生壳，无范围外改动。
- 涉及代码与测试文件（共 9 个文件）：
  - 缓存与排序逻辑：`web/src/services/cacheKeys.ts`、`web/src/domains/room/mobileProjectSort.ts`
  - UI 与图标：`web/src/domains/room/MobileRoomPicker.vue`、`web/src/components/AppIcon.vue`
  - 国际化文案：`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 单元测试：`web/tests/domains/room/mobileProjectSort.test.ts`、`web/tests/domains/room/MobileRoomPicker.test.ts`、`web/tests/services/cacheStorage.test.ts`

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `web/tests/domains/room/mobileProjectSort.test.ts`（8 项单测）验证默认顺序不修改入参、`name-asc` / `name-desc` 在中英文下按本地化拼音与自然数字序排序、同名/大小写重复项保持原相对顺序，以及 `unreadFirst` 与默认/正序/倒序及搜索过滤的组合行为。 |
| A02 | 通过 | `web/src/domains/room/MobileRoomPicker.vue` 在搜索框同行右侧实现 `>= 44px` 触控高度、`6px` 小圆角排序触发按钮与下拉菜单；`web/tests/domains/room/MobileRoomPicker.test.ts` 验证项目数 `<= 1` 时隐藏排序按钮、多项目时展示激活态与排序后列表；`sortMenuOpen` 与行级 `openMenuRoomId` 互斥并均接入 `useBackHandler`。 |
| A03 | 通过 | `web/tests/domains/room/mobileProjectSort.test.ts` 验证 `appCacheKey("mobile-projects-sort")` 持久化、损坏 JSON 与非法值安全回退、不覆盖 `rooms-order` 以及在 `local` / 桌面 peer / Gate 多实例间隔离切换；`web/tests/services/cacheStorage.test.ts` 验证 `removeDeviceCacheStorage` 自动清理目标设备的排序缓存。 |
| A04 | 通过 | `MobileRoomPicker.vue` 使用 Reka UI `DropdownMenuRadioGroup` + `DropdownMenuCheckboxItem`，按钮 `aria-label` 包含可见短文案，抽屉内挂载单一视觉隐藏 `role="status"` 区域在用户主动变更排序时播报结果；`MobileRoomPicker.test.ts` 与 `tests/i18n.test.ts` 验证中英文文案与标签无缺失、无警告。 |
| A05 | 通过 | 前端 `format`、`lint`、`typecheck`、`vitest`（125 文件 / 905 用例，含 11 项新增单测，无警告）、`pnpm build` 及 `git diff --check` 全部通过（见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && corepack.cmd pnpm run lint` | 通过（ESLint 0 error / 0 warning） |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 0 error） |
| `cd web && corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color` | 通过（125 test files / 905 tests passed，无警告） |
| `cd web && corepack.cmd pnpm run build` | 通过（`vue-tsc --build && vite build --mode prod` 构建成功，耗时 19.33s） |
| `git diff --check` | 通过（无空白/行尾异常） |
| 真机/浏览器窄屏实测 | 用户已同步前端产物至本机 GUI 验证并确认符合预期（频道 `0SJ5Z3TE00111` `seq: 9`）。 |

## Risks and conclusion / 风险与结论

- **结论**：验收项 A01–A05 全部通过，用户实测确认符合预期（频道 `0SJ5Z3TE00111` `seq: 9`）并授权暂存提交。
- **建议提交信息**：
  ```text
  feat(mobile): add project sorting to mobile room switcher

  - Support default, name A-Z, name Z-A, and toggleable unread-first sorting in MobileRoomPicker
  - Persist mobile sort preference per device/instance via appCacheKey without mutating rooms-order
  - Add bilingual copy, sort icons, back-handler integration, and unit tests
  ```
