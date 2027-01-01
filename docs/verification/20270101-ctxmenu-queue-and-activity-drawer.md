# Verification / 验证：ctxmenu-queue-and-activity-drawer

最后修改时间: 2027-01-01 23:23:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据文档**：`docs/intent/20270101-ctxmenu-queue-and-activity-drawer.md`、`docs/plan/20270101-ctxmenu-queue-and-activity-drawer.md`
- **对应频道任务**：`T10`（实现：`实现`，独立审查：`验收`，统筹收口：`统筹`）
- **实际改动文件（共 12 个源码/测试文件 + 计划/验证/蓝图文档）**：
  - 新增：`web/src/domains/room/activityDrawerContextMenu.ts`、`web/tests/domains/room/activityDrawerContextMenu.test.ts`、`web/tests/domains/room/MessageQueue.test.ts`、`web/tests/services/terminal/readonlyTerminalViewport.test.ts`
  - 修改：`web/src/services/terminal/readonlyTerminalViewport.ts`、`web/src/services/terminal/useMemberTerminalDrawer.ts`、`web/src/domains/room/MessageQueue.vue`、`web/src/domains/room/MemberActivityDrawer.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/tests/stores/memberActivity.test.ts`、`web/tests/services/desktopContextMenuGuard.test.ts`
- **边界核对**：未触碰 `RoomPage.vue`、并行 Flow 3.1 文件及输入框/TipTap 原生编辑右键。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（投递队列右键闭环） | 通过 | `MessageQueue.vue` 队列行挂载 `@contextmenu` / `@keydown`，支持查看消息详情与危险红字「移出队列」，严格遵守 `loading \|\| loadingMore \|\| removingId !== null` 禁用守卫及回调二次保护；`MessageQueue.test.ts` 已实测覆盖。 |
| A02（活动抽屉三视图全覆盖） | 通过 | 活动流、原始日志与 Xterm 只读画布三视图右键完整接入（`targetEl: null` 不加整块容器高亮、`getTerminalSelection()` 优先回退容器内 `window.getSelection()`、无选区置灰、剪贴板安全吞错 + toast、标题栏/状态栏无多余菜单）；`MemberActivityDrawer.vue` `OUTSIDE_DISMISS_IGNORE_SELECTOR` 与 `shouldDismissActivityDrawerOnPointerDown` 同步拦截 `[data-context-menu-host]`、`isContextMenuOpen()` 与 `isContextMenuDismissEvent(event)`，点击全局菜单绝不误关抽屉。 |
| A03（输入区放行锁死） | 通过 | `web/tests/services/desktopContextMenuGuard.test.ts` 显式锁定 `SkillMessageEditor`（`.ProseMirror` / `[contenteditable]` 及内部 `#text`）、搜索框 `<input type="search">` 与表单 `<input>` / `<textarea>` 在桌面壳 Release 态 100% 放行原生编辑右键菜单。 |
| A04（门禁全绿与独立可提交） | 通过 | 中英新增 6 个键完全对称零 intlify fallback 告警；前端全量 `typecheck`、`lint`、`format`、`test`（226 文件 / 1504 用例）、`build` 与 `git diff --check` 全部独立复验通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm exec vitest run tests/domains/room/activityDrawerContextMenu.test.ts tests/domains/room/MessageQueue.test.ts tests/stores/memberActivity.test.ts tests/services/terminal/readonlyTerminalViewport.test.ts tests/services/desktopContextMenuGuard.test.ts tests/i18n.test.ts` | 通过（6 文件 / 20 用例全过，零 stderr 告警，独立复验） |
| `cd web && corepack.cmd pnpm run typecheck && pnpm run lint` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm exec prettier --check <T10 12 个文件>` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run test` | 通过（226 文件 / 1504 用例全过，独立复验） |
| `cd web && corepack.cmd pnpm run build` | 通过（28.89s，exit 0，独立复验） |
| `git diff --check -- <T10 12 个文件>` | 通过（exit 0） |

## Risks and conclusion / 风险与结论

- **独立审查结论**：`验收` 成员基于真实 diff 与全量门禁复验给出 **PASS**，满足 `A01`–`A04` 全部验收标准，允许独立本地提交并关单 `T10` 与阶段二父任务 `T2`。
- **阶段二收口结论**：阶段二全部 3 个 Flow（`2.1`、`2.2`、`2.3`）均已独立完成 Plan → 实现 → 独立验收 → 门禁全绿 → 独立提交。
