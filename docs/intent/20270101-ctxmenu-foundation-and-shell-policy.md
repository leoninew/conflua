# Intent / 意图：ctxmenu-foundation-and-shell-policy

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段一 / Flow 1.1**（无前置依赖，可与 Flow 1.2 并行）。
- **痛点与目标**：
  - Conflua 全仓尚无统一右键菜单原语，Tauri 桌面壳在非 Monaco 区域右键会弹出浏览器原生菜单（「返回/前进/刷新/另存为/打印/检查」），桌面原生感不足且易误触；
  - 需建立**全局单实例、零列表膨胀、视觉与现有 `.room-switcher-menu` 一致**的前端右键菜单基础设施，并在 Tauri 桌面壳 Release 态实施精细的默认右键守卫（绝不破坏输入框、文本选区、Monaco 与开发调试）。

## Scope / 范围

- **纳入本轮范围**：
  1. **单实例右键菜单服务与类型契约**（`web/src/services/contextMenu.ts`）：
     - 统一菜单项模型：普通动作项（`id`、`label`、`icon`、`tone?: "default" | "destructive"`、`disabled`、`loading`、`shortcut`、`checked`、`onSelect`）、分隔线（`separator`）、二级子菜单（`submenu`，含单选勾选展示）；
     - 单实例状态机：`openContextMenu({ x, y, items, ariaLabel, targetEl?, onClose? })`、`closeContextMenu()`、当前激活目标元素 `.is-context-target` 标记与自动清理；
     - 桌面指针端门控：移动窄屏（`<= 720px`）、`pointer: coarse` 触控或 Android 壳默认不启用自定义右键；
     - 互斥与自动关闭：打开时关闭其他已打开下拉菜单/浮层；窗口滚动、尺寸变化、失焦、路由变更、`Escape` 自动关闭；支持 `ContextMenu` 键 / `Shift+F10` 键盘触发辅助函数。
  2. **全局右键菜单渲染宿主**（`web/src/components/AppContextMenuHost.vue`，挂载于 `web/src/App.vue`）：
     - 基于视口边界自动防溢出翻转（含二级子菜单左右碰撞翻转）；
     - 复用 `web/src/styles/overlays.css` 的 `.room-switcher-menu` / `.room-menu-action` / `.room-menu-danger` 视觉 Token 与浅/深色主题，补充 `.context-menu-separator`、`.context-menu-submenu`、`.is-context-target` 共享样式；
     - 完整键盘无障碍：`role="menu"` / `menuitem` / `menuitemradio`，支持 `ArrowUp` / `ArrowDown` / `ArrowRight` / `ArrowLeft` / `Home` / `End` / `Enter` / `Space` / `Escape`，关闭后按需恢复焦点。
  3. **桌面空白区默认右键守卫**（`web/src/services/desktopContextMenuGuard.ts`，挂载于 `web/src/App.vue`）：
     - 仅在 `isDesktopShell()` 生效（PC Web 普通浏览器访问绝不劫持空白区默认右键）；
     - Release 态下，当 `contextmenu` 事件未被业务节点 `defaultPrevented` 时，自动放行以下区域：
       - Monaco 容器内（`.monaco-editor`）；
       - 可编辑输入控件内（`input`、`textarea`、`[contenteditable="true"]`、`.ProseMirror`）；
       - 存在非空文本选区（`window.getSelection()?.toString().trim()` 非空且选区落在当前点击上下文内）；
       - Debug 构建（`import.meta.env.DEV`）或用户按住 `Shift + 右键` 作为检查元素逃生口；
     - 其余桌面空白/壳层区执行 `event.preventDefault()`，消除浏览器网页菜单。
  4. **基础 i18n 与单元测试**：补齐 `zh-CN.ts` / `en.ts` 公共文案键，覆盖服务状态机、碰撞定位、子菜单键盘导航、目标高亮清理与桌面守卫全分支单测。
- **明确不纳入范围**：
  - 不接入具体业务模块（项目/频道/成员/工作区/消息/任务等留待 Flow 1.3–3.1 独立接入）；
  - 不修改 Rust / `desktop/` 源码（留待 Flow 1.2）。

## Acceptance criteria / 验收标准

- **A01（单实例状态与样式一致）**：`AppContextMenuHost` 全局仅渲染 1 个挂载点，任意坐标弹出自动避开屏幕四边，支持分隔线、禁用态、危险红字与二级子菜单（含碰撞翻转），浅/深色主题视觉与 `.room-switcher-menu` 一致。
- **A02（目标高亮与自动清理）**：右键打开时给 `targetEl` 添加 `.is-context-target`，在点击菜单项、点击外部、按 `ESC`、滚动、窗口 resize 或路由切换后 100% 清理且不泄露监听器。
- **A03（桌面空白区守卫与底线放行）**：桌面壳 Release 态右键空白区域拦截浏览器原生菜单；右键输入框、`RoomComposer`、已选中的文本、Monaco 编辑器或 `Shift + 右键` / DEV 模式均完整放行；非桌面 Web 浏览器访问空白区零拦截。
- **A04（移动端零侵入与键盘无障碍）**：`<= 720px` / Android 壳不劫持右键或长按事件；菜单打开后方向键、`Enter`、`ESC` 全程可用。
- **A05（门禁与独立可提交）**：`web` `typecheck`、`lint`、`format`、`test` 全绿，改动独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，聚焦前端基础设施与单测，与 Flow 1.2 零文件重叠，可直接独立实施、验收与提交。

## Questions and decisions / 未决问题与决定

- **D01（单实例宿主而非逐项 `<ContextMenuRoot>`）**：避免数百条消息或文件树节点重复挂载菜单实例，守护 `MessageRow` 的 `v-memo` 性能基线。
- **D02（调试逃生口）**：桌面壳 Release 态提供 `Shift + 右键` 放行原生检查菜单，DEV 模式默认放行空白区。

## Risks and review / 风险与审查记录

- **风险**：全局监听 `scroll` 需用捕获阶段识别容器内滚动，同时避免菜单自身列表滚动误触发关闭——须判断 `event.target` 是否位于菜单宿主内部。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
