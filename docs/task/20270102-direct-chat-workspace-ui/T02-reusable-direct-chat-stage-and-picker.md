# Task / 子任务 T02：reusable-direct-chat-stage-and-picker

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-workspace-ui.md`、`docs/plan/20270102-direct-chat-workspace-ui.md`（Rev 1，对应频道任务 `T26`，父任务 `T6`）
- **交付目标与验收**：在独立目录 `web/src/domains/direct/` 抽离高内聚、无 `RoomPage` 耦合的可复用 `DirectChatStage.vue`（供默认项目全屏与意图 4 管家抽屉共用），包含复用现有样式的 `DirectModelPicker.vue`（Agent+模型+推理强度联动）、实时流式卡片与折叠工具步骤条 `DirectStreamingRow.vue` 及切 Agent 轻提示，满足验收 `A03`–`A06`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（频道 `T22`）
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/domains/direct/**`
    - `web/tests/domains/direct/**`
- **实施步骤与检查入口**：
  1. 实现 `DirectModelPicker.vue`：完全复用 `RoomModelPicker.vue` 触发按钮与小圆角 Reka UI `Popover` 风格，增加顶部运行时切换行（Codex / Antigravity / Grok / Claude），联动加载并展示模型与推理强度选项；支持无 CLI 时跳转设置引导，当前 Agent/模型不可用时支持零障碍直接切换至其他可用 Agent；适配移动端窄屏省略与 `44px` 触控热区。
  2. 实现 `DirectStreamingRow.vue`：遵循现有左对齐消息卡片样式，实时渲染正在生成的 Markdown 正文，上方以可折叠轻量条展示思考/命令/工具/MCP 执行步骤（含点击展开与打开完整活动抽屉入口），并提供清晰的中断按钮。
  3. 实现 `DirectChatStage.vue`：整合无 `@成员` 勾选区的直聊输入栏（复用 `SkillMessageEditor`、图片上传、语音输入、`/skill` 补全与 `DirectModelPicker`）、直聊时间线、流式卡片与 `system_notice` 跨 Agent 切换轻提示；通过清晰的 props/slots 预留 `compact` 窄屏模式与意图 4 需要的上下文胶囊插槽 / `contextRef` 透传。
  4. 编写组件级 Vitest 单测，覆盖三级联动选择、不可用降级切换、无 CLI 引导、流式渲染与折叠步骤展开、中断按钮及 `contextRef` 透传。
  5. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
