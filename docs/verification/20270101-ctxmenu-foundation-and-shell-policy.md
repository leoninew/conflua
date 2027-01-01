# Verification / 验证：ctxmenu-foundation-and-shell-policy

最后修改时间: 2027-01-01 22:22:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据文档**：`docs/intent/20270101-ctxmenu-foundation-and-shell-policy.md`、`docs/plan/20270101-ctxmenu-foundation-and-shell-policy.md`
- **对应频道任务**：`T4`（实现：`实现`，独立审查与复验：`验收`，统筹收口：`统筹`）
- **实际改动文件（共 13 个源码/测试文件 + 计划/验证/蓝图文档）**：
  - 修改：`web/src/App.vue`、`web/src/components/AppDialog.vue`、`web/src/components/AppIcon.vue`、`web/src/styles/overlays.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 新增：`web/src/services/contextMenu.ts`、`web/src/services/desktopContextMenuGuard.ts`、`web/src/components/AppContextMenuHost.vue`、`web/tests/services/contextMenu.test.ts`、`web/tests/services/desktopContextMenuGuard.test.ts`、`web/tests/components/AppContextMenuHost.test.ts`、`web/tests/components/AppDialog.test.ts`
- **首轮审查发现与闭环修复**：
  1. 模态 `AppDialog` 外部点击同事件穿透误关弹窗 → 引入 `WeakSet<Event>` 事件消费标记（`markContextMenuDismissEvent` / `isContextMenuDismissEvent`，兼容原事件与 Reka `CustomEvent.detail?.originalEvent`），由 `AppContextMenuHost` 标记并由 `AppDialog` 在 `handleInteractOutside` / `handleEscapeKeyDown` 联合拦截；
  2. `dismissOtherOpenMenus()` 向菜单派发非冒泡 `Escape` 对 `reka-ui@2.11.0` `DropdownMenu` 无效 → 改向不在菜单内的最顶层 `[role="dialog"][data-state="open"]`（或 `document.body` / `document.documentElement`）派发经 `markContextMenuDismissEvent` 标记的冒泡 `pointerdown`，既可靠关闭模态/非模态 `DropdownMenu` 又绝不广播裸 `window` `Escape`；
  3. 宿主卸载兜底清理 → `AppContextMenuHost` `onBeforeUnmount` 补齐打开态关闭，彻底清除 `.is-context-target` 与单实例状态。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（单实例状态与样式一致） | 通过 | 全局仅 `web/src/App.vue` 挂载 1 处 `<AppContextMenuHost />`（`<Teleport to="body">`）；`computeContextMenuPosition` / `computeSubmenuPosition` 支持四边碰撞与二级子菜单左右翻转；`overlays.css` 复用 `.room-switcher-menu` / `.room-menu-action` / `.room-menu-danger` Token 并提供 `z-index: 95/96` 与 `pointer-events: auto`。 |
| A02（目标高亮与自动清理） | 通过 | 打开时添加 `.is-context-target`，在点击菜单项、点击外部、`Escape`、外部容器滚动（忽略 `[data-context-menu-host]` 内滚动）、`resize`、`blur`、路由变更及宿主卸载时 100% 清除并释放全局监听。 |
| A03（桌面空白区守卫与底线放行） | 通过 | `desktopContextMenuGuard.ts` 仅在 `isDesktopShell()` Release 态冒泡阶段拦截空白区；完整放行普通 PC Web、Android/窄屏/粗指针、已 `defaultPrevented`、DEV 模式、`Shift+右键`、`.monaco-editor`、`input`/`textarea`/`.ProseMirror`/`[contenteditable]` 及命中非空文本选区。 |
| A04（移动端零侵入与键盘无障碍） | 通过 | `isContextMenuEnabled()` 在 `<= 720px`、`pointer: coarse` 与 Android 壳直接返回 `false`；宿主实现完整 `role="menu"` / `menuitem` / `menuitemradio` / `separator` 与方向键、`Home`/`End`、`Enter`/`Space`、`Escape`、`Tab` 及焦点恢复。 |
| A05（门禁与独立可提交） | 通过 | 前端 `typecheck`、`lint`、`format`、`test`（214 文件 / 1446 用例）、`build` 与 `git diff --check` 全部独立复验通过；改动与 Flow 1.2 零重叠并独立成提交。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run lint` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run format` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run test` | 通过（214 文件 / 1446 用例全过，含新增 `contextMenu.test.ts` 6、`desktopContextMenuGuard.test.ts` 5、`AppContextMenuHost.test.ts` 3、`AppDialog.test.ts` 1、`i18n.test.ts` 4） |
| `cd web && corepack.cmd pnpm run build` | 通过（26.41s，exit 0，独立复验） |
| `git diff --check` | 通过（exit 0） |
| 真实 Tauri 桌面壳与浏览器窗口手工交互 | 留待阶段三 Flow 3.2 跨端综合验收补充；本轮所有状态机、定位、Reka 协同与守卫边界均已通过自动化单测锁定。 |

## Risks and conclusion / 风险与结论

- **独立审查结论**：`验收` 成员复验后给出 **PASS**，满足 `A01`–`A05` 全部验收标准，允许独立本地提交并关单 `T4`。
- **剩余风险**：真实浏览器/WebView2 中 `AppDialog` + `DropdownMenu` + 右键菜单三层叠加交互需在 Flow 3.2 端到端回归时再做一次真机抽查。
