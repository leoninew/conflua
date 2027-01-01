# Task / 子任务 T02：drawer-component-context-chip-and-tests

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-global-assistant-drawer.md`、`docs/plan/20270102-global-assistant-drawer.md`（Rev 1，对应频道任务 `T27`，父任务 `T10`）
- **交付目标与验收**：实现 `GlobalAssistantDrawer.vue`（桌面无遮罩右侧悬浮抽屉 + 移动端全宽覆盖抽屉）、100% 复用 `DirectChatStage`、提供对话下拉切换/+新建对话/「全屏打开」无缝跳转、实现可一键关闭的「当前项目 / 频道」上下文轻感知胶囊并透传 `contextRef`，补全中英双语与 Vitest 单测，满足验收 `A02`–`A05`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（频道 `T23`）
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/domains/direct/GlobalAssistantDrawer.vue`
    - `web/src/domains/direct/*.css`
    - `web/src/i18n/**`
    - `web/tests/domains/direct/**`
- **实施步骤与检查入口**：
  1. 实现 `GlobalAssistantDrawer.vue` 并在 `App.vue` 异步挂载：
     - 桌面端：右侧悬浮无全屏黑遮罩（宽 `420–480px`，不阻断左侧项目操作），正确处理与内部 Popover Portal 的 `z-index` 层级及关闭焦点恢复；
     - 移动端（`<= 720px`）：全宽覆盖抽屉，完整适配 `useVisualViewport` 软键盘高度与 `safe-area-inset-*`。
  2. 实现抽屉极简顶栏：
     - 左侧对话（频道）下拉切换器（载入内置默认项目活跃频道，尚未就绪时展示加载骨架/重试）+ `+ 新建对话`（调用频道创建并在默认项目下即时切入）；
     - 右侧「全屏打开」（跳转至内置默认项目当前频道并收起抽屉，与 `useDirectChatStore` 无缝衔接不断流）+ 关闭（`×`）。
  3. 挂载 `DirectChatStage`（`compact` 模式），在其输入栏上方插槽渲染「当前项目 / 频道」上下文轻感知胶囊（自动追踪当前普通项目与频道，路由过渡加载期不发过期旧上下文；支持点击 `×` 关闭与一键恢复；开启时透传只读 `contextRef` 给直聊发送接口）。
  4. 补齐 `zh-CN` / `en` 双语文案，并编写全场景 Vitest 单测（桌面悬浮非阻断、移动端全宽/返回栈、新建/切换/全屏跳转、上下文胶囊开关与 `contextRef` 透传、默认项目未加载完成兜底）。
  5. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run format && pnpm --dir web run test && pnpm --dir web run build`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
