# Plan / 计划：ctxmenu-foundation-and-shell-policy

最后修改时间: 2027-01-01 21:58:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-foundation-and-shell-policy.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段一 / Flow 1.1，无前置依赖，与 Flow 1.2 并行）
- 验收标准：`A01`–`A05`
- 授权依据：频道 `0SQ65NQR007RY` `messageSeq:1` 用户明确授权提交基线文档并启动阶段一（Flow 1.1 与 Flow 1.2）。

## Technical decisions / 技术设计与决策

1. **全局单实例右键菜单状态机（`web/src/services/contextMenu.ts`）**：
   - 统一导出菜单项类型契约：
     - `ContextMenuActionItem`：`kind?: "action"`、`id`、`label`、`icon?: AppIconName`、`tone?: "default" | "destructive"`、`disabled?: boolean`、`loading?: boolean`、`shortcut?: string`、`checked?: boolean`、`onSelect: () => void | Promise<void>`；
     - `ContextMenuSeparatorItem`：`kind: "separator"`、`id?: string`；
     - `ContextMenuSubmenuItem`：`kind: "submenu"`、`id`、`label`、`icon?: AppIconName`、`disabled?: boolean`、`items: ContextMenuItem[]`。
   - 从 `web/src/components/AppIcon.vue` 导出 `AppIconName` 类型（通过普通 `<script lang="ts">` 块导出图标键联合类型），保证所有业务动作构造器获得编译期图标名校验。
   - 提供纯函数 `normalizeContextMenuItems(items)`：自动去除首尾分隔线、合并连续分隔线，并递归规整子菜单项（子菜单无有效动作项时自动置为禁用或过滤空项）。
   - 提供纯函数定位算法（导出供单测直接覆盖）：
     - `computeContextMenuPosition({ x, y, menuWidth, menuHeight, viewportWidth, viewportHeight, padding? })`：视口四边碰撞避让（默认 `padding = 8`），越界优先翻转后钳制在安全区内；
     - `computeSubmenuPosition({ parentRect, submenuWidth, submenuHeight, viewportWidth, viewportHeight, padding? })`：默认右展开，右侧溢出时自动左翻转，纵向按视口边界钳制。
   - 桌面指针端门控 `isContextMenuEnabled()`：
     - `typeof window === "undefined"`、`isAndroidShell()`、`window.matchMedia?.("(max-width: 720px)")?.matches`、`window.matchMedia?.("(pointer: coarse)")?.matches` 任一成立时返回 `false`。
   - 单实例状态机 API：
     - `openContextMenu(options)` / `closeContextMenu(options?)` / `isContextMenuOpen()` / `onContextMenuOpen(listener)` / `useContextMenu()`；
     - 便捷事件封装：`openContextMenuFromEvent(event, options)`（先校验门控与有效项，命中后 `preventDefault()` + `stopPropagation()` 并在 `(clientX, clientY)` 打开）与 `openContextMenuFromKeyboard(event, options)`（响应 `ContextMenu` 键或 `Shift+F10`，基于 `targetEl.getBoundingClientRect()` 计算锚点坐标）；
     - **互斥关闭**：打开前先清理上一个菜单与 `.is-context-target`，触发 `onContextMenuOpen` 订阅通知，并仅对当前打开的 Reka-UI 下拉菜单（`[role="menu"][data-state="open"]:not([data-context-menu-host])`）定向派发 `Escape` 或通知关闭，**绝不向 `window` 广播裸 `Escape` 以免误关底层 `AppDialog` / 抽屉**；
     - **目标高亮与自动清理**：打开时为 `targetEl` 添加 `.is-context-target`，关闭或切换目标时 100% 移除；保存 `restoreFocusEl`，在 `Escape` 关闭时按需恢复焦点。
   - 提供 `resetContextMenuForTest()` 供单测干净重置全局状态。

2. **全局唯一宿主渲染（`web/src/components/AppContextMenuHost.vue`）**：
   - 在 `web/src/App.vue` 全局挂载唯一实例，使用 `<Teleport to="body">` 渲染（仅 `state.open` 时渲染 DOM，空闲零节点开销）。
   - 容器标记 `data-context-menu-host="true"`，样式显式声明 `position: fixed; z-index: 95; pointer-events: auto;`（高于 `AppDialog` `z-index: 50`、`.room-switcher-menu` `60`、`.desktop-exit-dialog` `90`，低于 `.app-toast-viewport` `100`；`pointer-events: auto` 确保在 Reka-UI modal `AppDialog` 将 `body` 设为 `pointer-events: none` 时仍可正常点击与悬停）。
   - **视觉与样式复用（`web/src/styles/overlays.css`）**：
     - 复用 `.room-switcher-menu`、`.room-menu-action`、`.room-menu-danger` Token 与浅/深色主题变量；
     - 补充 `.context-menu-surface`、`.context-menu-submenu`、`.context-menu-separator`、`.context-menu-item-check`、`.context-menu-item-shortcut`、`.context-menu-item-chevron` 与 `.is-context-target` 共享高亮样式（使用 `hsl(var(--primary) / 0.12)` 背景 + `inset 0 0 0 1px hsl(var(--primary) / 0.45)` 内描边，不引发布局抖动）。
   - **无障碍与完整键盘导航**：
     - 一级与二级菜单均为 `role="menu"`，动作项为 `role="menuitem"`（带 `checked !== undefined` 时为 `role="menuitemradio"` + `aria-checked`），分隔线 `role="separator"`，子菜单触发项带 `aria-haspopup="menu"` 与 `aria-expanded`；
     - 支持 `ArrowDown` / `ArrowUp` / `Home` / `End` / `ArrowRight`（展开子菜单并聚焦首项）/ `ArrowLeft`（收起子菜单回焦父项）/ `Enter` / `Space` / `Escape`（有子菜单先关子菜单，否则关主菜单并恢复焦点）/ `Tab`（关闭菜单）；
     - 鼠标悬停在子菜单项上自动展开二级菜单、移到同级其他项时关闭子菜单，菜单自身 `@contextmenu.prevent.stop` 防止二次弹出原生菜单。
   - **自动关闭与弹窗协同**：
     - 仅在菜单打开期间注册全局捕获监听：`pointerdown`（点击宿主外部关闭）、`scroll`（捕获阶段，且**严格忽略 `event.target` 位于 `[data-context-menu-host]` 内部的滚动**）、`keydown`（捕获阶段拦截 `Escape` 避免透传关掉底层弹窗）、`window resize` / `window blur` 关闭，以及 `watch(() => route.fullPath)` 路由变更关闭；菜单关闭或组件卸载时 100% 释放所有监听器；
     - 同步在 `web/src/components/AppDialog.vue` 增强 `@interact-outside` 与 `@escape-key-down`：当右键菜单打开或交互目标位于 `[data-context-menu-host]` 内时阻止关闭弹窗，避免 Flow 1.3 的 `RoomOverviewDialog` 场景误关弹窗。

3. **桌面壳空白区默认右键守卫（`web/src/services/desktopContextMenuGuard.ts`）**：
   - 提供纯判定函数 `shouldAllowNativeContextMenu(event, options)` 与安装器 `initDesktopContextMenuGuard(options?)`（在 `web/src/App.vue` 的 `onMounted` / `onBeforeUnmount` 挂载与卸载，使用**冒泡阶段**监听 `window` 的 `contextmenu`，确保所有组件级自定义右键优先消费并设置 `defaultPrevented`）。
   - 放行条件（任一满足即不调用 `event.preventDefault()`）：
     1. 非桌面壳（`!isDesktopShell()`，保证普通 PC Web 浏览器空白区零劫持）；
     2. 移动端/触控/Android（`isAndroidShell()` 或 `<= 720px` 或 `pointer: coarse`）；
     3. 已由业务自定义右键处理（`event.defaultPrevented`）；
     4. 开发模式（`import.meta.env.DEV`）或调试逃生口（`event.shiftKey`）；
     5. 命中自定义右键宿主内（`closest("[data-context-menu-host]")`，宿主自身已拦截）；
     6. 命中 Monaco 编辑器容器内（`closest(".monaco-editor")`）；
     7. 命中可编辑控件内（`input`、`textarea`、`[contenteditable]:not([contenteditable="false"])`、`.ProseMirror` 或 `isContentEditable === true`）；
     8. 存在非空文本选区（`selection.toString().trim().length > 0`），且选区与当前右键目标节点相交/包含（兼容标准 `Range.intersectsNode` / `Selection.containsNode` 与锚点祖先判定）。
   - 仅当处于 Tauri 桌面壳 Release 态且不满足上述任一放行条件时，调用 `event.preventDefault()` 拦截浏览器原生网页菜单。

4. **公共 i18n 与文件边界隔离**：
   - 在 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 新增 `contextMenu` 公共键（如 `contextMenu.menuAria`、`contextMenu.submenuAria`），保证中英键及插值完全对称，满足 `web/tests/i18n.test.ts`。
   - **严格文件边界（与 Flow 1.2 零重叠）**：本 Flow 禁止触碰 `crates/`、`desktop/`、`web/src/services/shell/*`、`web/src/services/desktopShellUx.ts` 及对应单测。

## Implementation steps / 实施步骤

1. 在 `web/src/components/AppIcon.vue` 导出 `AppIconName` 类型（保持现有组件 Props 与渲染行为零变更）。
2. 新建 `web/src/services/contextMenu.ts`：实现菜单项契约、`normalizeContextMenuItems`、碰撞定位算法、桌面指针门控、单实例状态机、互斥关闭、`.is-context-target` 生命周期管理、键盘触发封装与测试重置辅助。
3. 新建 `web/src/services/desktopContextMenuGuard.ts`：实现 `shouldAllowNativeContextMenu` 与 `initDesktopContextMenuGuard`。
4. 更新 `web/src/styles/overlays.css`：在 `.room-switcher-menu` 区域后补充右键菜单表面、分隔线、子菜单、勾选/快捷键/箭头与 `.is-context-target` 共享样式（兼顾浅/深色主题）。
5. 新建 `web/src/components/AppContextMenuHost.vue`：实现单实例 Teleport 渲染、动态测量与碰撞定位、二级子菜单悬停/键盘展开与翻转、无障碍角色与完整键盘导航、打开态事件监听与清理。
6. 更新 `web/src/components/AppDialog.vue` 与 `web/src/App.vue`：全局挂载 `<AppContextMenuHost />` 与 `initDesktopContextMenuGuard()`，并在 `AppDialog` 放行来自 `[data-context-menu-host]` 的外点交互与菜单激活期 `Escape`。
7. 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 新增 `contextMenu` 公共文案键。
8. 补齐 Vitest 单元测试（沿用 `environment: "node"` 仓库风格）：
   - `web/tests/services/contextMenu.test.ts`（菜单项规整、四边碰撞翻转、二级子菜单左右翻转、桌面/移动/触控/Android 门控、`.is-context-target` 添加与全路径清理、键盘触发与互斥关闭）；
   - `web/tests/services/desktopContextMenuGuard.test.ts`（Tauri Release 空白区拦截、PC Web 零劫持、DEV/`Shift+右键` 逃生口、Monaco/input/textarea/contenteditable/`.ProseMirror` 放行、非空选区命中 vs 选区不相关判定、已 `defaultPrevented` 跳过）；
   - `web/tests/components/AppContextMenuHost.test.ts`（SSR/渲染结构、`role="menu"`/`menuitem`/`menuitemradio`、键盘方向键/`Enter`/`Escape` 与二级子菜单切换、宿主内滚动不误关、外部点击与路由切换关闭）。
9. 运行完整前端门禁与构建检查，记录结果并回报验收。

## Checks and review / 检查与审查记录

- **必跑检查入口**（工作目录 `D:/SourceCodes/mywork/conflua-context-menu`）：
  - `cd web && corepack.cmd pnpm run typecheck`
  - `cd web && corepack.cmd pnpm run lint`
  - `cd web && corepack.cmd pnpm run format`
  - `cd web && corepack.cmd pnpm run test`
  - `cd web && corepack.cmd pnpm run build`
  - `git diff --check`
- **风险与回退**：本 Flow 仅引入底层服务、全局宿主与空白区守卫，尚未接入具体业务模块；若桌面守卫出现误拦截可通过 `Shift + 右键` 逃生或单文件回退 `initDesktopContextMenuGuard()`。
