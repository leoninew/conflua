# Task / 子任务 T02：reusable-direct-chat-stage-and-picker

最后修改时间: 2027-01-02 01:48:00

## Review status / 审查状态

Accepted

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

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`（基于 T01 工作区，未执行 `git commit`，未改动 `crates/**` / `src/`）
- 实际变更与偏差：
  1. `web/src/domains/direct/directModelSelection.ts`：抽离共享纯函数（`resolveAvailableRuntimeModels`、`resolveDefaultSelectionForRuntime`、`resolvePreferredRuntime`、`formatDirectSwitchNotice`、`runtimeDisplayName`、`runtimeIconName`、`stepIconName`、`stepStatusTone`），严格复用 `domains/settings/agentModels.ts`、`runtimeRegistry.ts` 与 `stores/runtimeModels.ts`；`formatDirectSwitchNotice` 仅依据 `directMeta` 与 `content`，不依赖 `senderName`。
  2. `web/src/domains/direct/DirectModelPicker.vue`：完全复用 `RoomModelPicker.vue` / `room-composer.css` 的触发按钮、小圆角 Reka UI `Popover` 与 `routing-choice`/`model-choice` 规范；顶部行提供 `codex` / `antigravity` / `grok` / `claude` 四家运行时切换与可用态指示，下方联动加载并展示模型与推理强度选项；支持空频道自动预选首个可用运行时的默认模型与有效推理强度、不可用高亮与无障碍切换、全机无 CLI 时展示「前往设置 → Agents」触发器、流式生成中禁用切换并提示，以及移动端 `<= 720px` `min-height: 44px` 触控热区与单行省略。
  3. `web/src/domains/direct/DirectStreamingRow.vue`：沿用 Conflua 左对齐 `.message` 卡片风格（无左右窄气泡），展示运行时图标/名称/模型、生成中状态与一键停止按钮；上方可折叠步骤进度条复用 `renderConfluaMcpSummary` 与步骤图标，支持点击展开明细（含 `detail`/`error`/`planEntries`）与跳转完整 `MemberActivityDrawer`；无 `messageId` 的 `failed`/`cancelled` 展示清晰错误/停止横幅及重试/关闭按钮。
  4. `web/src/domains/direct/DirectChatStage.vue`：零 `RoomPage` 耦合的可复用直聊舞台组件（Props：`roomId`, `channelId`, `messages?`, `readonly?`, `compact?`, `contextRef?`, `placeholder?`, `replyTo?`, `members?`, `availableSkills?`；插槽：`#header-extra`、`#before-composer`；事件：`openActivity`、`openMessageDetails`、`replyMessage`、`cancelReply`、`navigateSettings`、`messageSent`、`selectionChanged`、`messagesUpdated`）。同时支持外部传入 `messages` 与自管理 `fetchRoomMessages` + 落库自动刷新；隐藏 `@成员` 与多人 `→` 路由箭头，按 `directMeta` 渲染 `system_notice` 轻提示，复用 `SkillMessageEditor`（图片内嵌 markdown，不传 `images` 字段）、`ComposerAutocompletePopup`（`/skill`）、Android 语音输入与 `useTimelineStickyBottom`。
  5. 双语文案：`web/src/i18n/{zh-CN,en}.ts` 对称新增 `direct.*` 文案，长度校验复用既有 `validation.contentTooLong`。
  6. 单测：新增 `web/tests/domains/direct/{directModelSelection,DirectModelPicker,DirectStreamingRow,DirectChatStage}.test.ts`。
  7. 偏差说明：无。
- 检查结果（`cd web && corepack pnpm ...`，`pnpm 10.34.9`）：
  - `corepack pnpm run typecheck`：通过（0 errors）
  - `corepack pnpm run lint`：通过（0 errors / 0 warnings）
  - `corepack pnpm run format`：通过（`All matched files use Prettier code style!`）
  - `corepack pnpm run test`：通过（`240 passed (240)`、`1577 passed (1577)`；`tests/domains/direct/` + `tests/i18n.test.ts` 零 `[Vue warn]`）
  - `git diff --check -- web/`：通过
- 风险与阻塞：无。
