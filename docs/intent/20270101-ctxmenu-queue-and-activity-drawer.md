# Intent / 意图：ctxmenu-queue-and-activity-drawer

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段二 / Flow 2.3**（前置依赖：Flow 1.1；可与 Flow 2.1、2.2 并行）。
- **痛点与目标**：
  - 右侧投递队列（`MessageQueue`）与底部成员活动终端抽屉（`MemberActivityDrawer`，含结构化活动流、原始日志与 Xterm 只读终端画布）目前右键均弹出浏览器原生菜单，尤其在 Xterm 终端与原始日志中复制/清空体验割裂；
  - 同时需通过自动化单测锁死消息输入框（`RoomComposer` / `SkillMessageEditor`）与普通表单输入框在桌面壳下的原生编辑右键放行策略，防止任何重构误伤复制/粘贴基本盘。

## Scope / 范围

- **纳入本轮范围**：
  1. **投递队列行右键**（`MessageQueue.vue`）：
     - 右键任意队列行提供：查看消息详情、移出队列（红字危险项，遵循既有 `loading || loadingMore || removingId !== null` 禁用守卫）。
  2. **成员活动终端抽屉右键**（`MemberActivityDrawer.vue`、`ActivityRawLogView.vue`、`readonlyTerminalViewport.ts`）：
     - **结构化活动流视图**：存在非空文本选区时提供「复制选中内容」；分隔线后提供「全部展开」、「全部折叠」、「切换至原始日志」、「清空视图」；
     - **原始日志视图**：存在选区时提供「复制选中内容」；提供「复制全部日志」、「切换至活动视图」、「清空视图」；
     - **Xterm 只读终端画布**：读取 `terminal.getSelection()`，有选区时提供「复制选中内容」（无选区时置灰），并提供「清空终端」；彻底取代 Xterm 区域弹出的浏览器默认菜单；
     - **抽屉顶部标题区 / 状态栏**维持简洁，不叠多余菜单。
  3. **输入区与编辑区右键放行回归锁定**：
     - 补充针对 `SkillMessageEditor`（TipTap `.ProseMirror`）、搜索框（`RoomConversationHeader`、`WorkspaceMultiRootSidebar`）及表单 `<input>`/`<textarea>` 的集成单测，确认 `desktopContextMenuGuard` 100% 放行系统原生编辑右键菜单（撤销/剪切/复制/粘贴/全选无阻断）。
  4. **i18n 与单元测试**：补齐中英双语新文案与队列/活动流/原始日志/Xterm 右键单测。
- **明确不纳入范围**：
  - 本任务不强行替换输入框/TipTap 的原生编辑右键菜单（沿用蓝图安全底线，避免 WebView 剪贴板读权限兼容风险；后续如用户明确需要自定义编辑右键可另立独立增量任务）；
  - 不改动成员活动 WebSocket/事件流协议与 Xterm 渲染核心。

## Acceptance criteria / 验收标准

- **A01（投递队列右键闭环）**：右键队列行可跳转查看消息或移出队列，忙碌态正确禁用。
- **A02（活动抽屉三视图全覆盖）**：活动流、原始日志与 Xterm 画布右键均弹出统一风格菜单，选区复制（含 `terminal.getSelection()`）、全部复制、展开/折叠、切换视图与清空均实测生效。
- **A03（输入区放行锁死）**：`RoomComposer` TipTap 与普通表单输入右键在桌面壳下 100% 放行原生编辑菜单，具备自动化单测防护。
- **A04（门禁全绿与独立可提交）**：`web` `typecheck`、`lint`、`format`、`test` 全绿，独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，聚焦 `MessageQueue.vue`、`MemberActivityDrawer.vue`、`ActivityRawLogView.vue` 与 `terminal/`，与 Flow 2.1 / 2.2 零文件重叠，可并行实施、验收与提交。

## Questions and decisions / 未决问题与决定

- **D01（Xterm 选区复制读取终端自身 API）**：Xterm Canvas/DOM 选区可能不体现在 `window.getSelection()`，右键处理时优先读取 `terminal.getSelection()` 并回退 `window.getSelection()`，确保复制 100% 有效。

## Risks and review / 风险与审查记录

- **风险**：`MemberActivityDrawer` 依赖外部点击关闭判断（`shouldDismissActivityDrawerOnPointerDown`），当从抽屉内打开全局 `AppContextMenuHost` 并点击菜单项时，须确保菜单宿主不被误判为「抽屉外点击」而提前关闭抽屉！
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
