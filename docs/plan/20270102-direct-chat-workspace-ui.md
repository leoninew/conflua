# Plan / 计划：direct-chat-workspace-ui

最后修改时间: 2027-01-02 01:48:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270102-direct-chat-workspace-ui.md`（状态：`Accepted`，前置依赖意图 1 `T1` 与意图 2 `T2` 验收提交，来源频道 `0SQ6VNN8406ZX` `seq: 7, 9, 11, 13`）
- 覆盖验收编号：`A01`–`A07`
- 频道主任务：`T6`（依赖 `T2`）

## Technical decisions / 技术设计与决策

1. **冷启动默认落地与空态消除**：
   - 在 `web/src/domains/room/roomSelection.ts` 与 `useRoomDataSync.ts` 调整默认项目回退逻辑：当访问 `/` 且不存在上次有效代码项目记录、或列表仅有内置「对话 / Chats」项目时，直接选定内置默认项目及其默认频道进入工作台；不再渲染只有“暂无项目 + 创建项目”按钮的空白死胡同（网络/服务加载失败态保留重试按钮）。
2. **直聊前端数据层与流式状态 Store（`web/src/stores/directChat.ts`）**：
   - 新增 `web/src/services/directChatApi.ts` 封装 `fetchDirectState`、`sendDirectMessage`、`updateDirectSelection`、`interruptDirectTurn`；
   - 新增 Pinia `useDirectChatStore` 按 `channelId` 管理：
     - 当前已选/活跃 `(runtime, model, reasoningEffort, sessionId, presence)`；
     - 正在进行中的 `activeTurn`（流式正文 `content`、可折叠步骤数组 `steps[]`、`turnId`、`status`、`error`）；
     - 订阅频道 SSE 的 `direct_stream_delta` / `direct_stream_step` / `direct_stream_finished`，并与 `roomsStore` 的持久化消息列表按 `turnId` 原子去重衔接（落库消息到达同一 tick 清除流式占位卡片，零闪烁、零重复）；
     - 切换目标主机（`resetInstanceStores`）时完整清理缓存。
3. **高内聚可复用直聊舞台组件（`web/src/domains/direct/DirectChatStage.vue`）**：
   - 为同时服务「内置默认项目全屏工作台」与意图 4「任意项目右上角管家抽屉」，将核心直聊交互完全抽离为独立可复用组件 `DirectChatStage.vue`（无对 `RoomPage.vue` 局部状态的硬耦合）：
     - Props：`roomId`, `channelId`, `readonly?`, `compact?`（供抽屉窄宽适配）, `contextRef?`（供意图 4 透传当前项目/频道参考）与顶部/输入栏轻量插槽；
     - **复用现有 `RoomComposer` / `RoomModelPicker` 交互语言**：
       - 隐藏顶部 `@成员` 勾选区；
       - 左下角 `DirectModelPicker.vue` 严格沿用 `RoomModelPicker.vue` 的触发按钮、小圆角 `Popover`（`4–6px`）与触控规范，顶部行提供四家运行时切换（Codex / Antigravity / Grok / Claude，附带运行时图标与可用态），下方跟现有模型列表与推理强度按钮组；
       - 空频道默认预选设置页首个可用运行时的默认模型与默认推理强度；当前已选 Agent/模型不可用时直接高亮提示且允许无障碍切至其他可用 Agent；若本机无任何可用运行时，输入区展示清晰「去设置 → Agents」引导；
       - 保留图片上传、语音输入、`/skill` 补全与快捷键发送；生成中切换/提供清晰的一键停止（中断）按钮；
     - **直聊时间线与流式卡片**：
       - 沿用现有左对齐消息卡片规范（不改左右窄气泡），直聊模式下隐藏 `→ 接收者` 多人路由箭头，头部清晰展示 `你` 或 `Agent 图标 + 名称 · 模型`；
       - `DirectStreamingRow.vue` 在时间线末尾实时渲染流式 Markdown 正文，上方配可折叠思考/命令/工具/MCP 执行进度条（点击可展开步骤详情或一键打开完整活动抽屉），并复用 `useTimelineStickyBottom` 保持贴底流畅；
       - 渲染 `messageKind === "system_notice"` 的轻量切 Agent 分割提示条（如 `已切换至 Claude（claude-sonnet-4-6）· 将以新上下文继续对话`）。
4. **基于 `roomKind === "direct"` 的工作台 UI 精准裁剪（`RoomPage.vue` 等）**：
   - 桌面左侧栏：保留「频道（对话）列表」（频道行展示当前对话所用 Agent 图标及快捷 `+ 新建对话`）与「文件」页签（查看/编辑 `~/.conflua/chats/`）；完全隐藏 `MemberPanel`；
   - 移动端（`<= 720px`）：隐藏「成员」Tab 与「任务」Tab；
   - 主区顶栏与右侧详情：隐藏「任务」Tab（并同步禁用直聊项目下的切任务快捷键）与右侧「投递队列」Tab；保留消息搜索、导出、频道/消息详情、清空/归档/删除频道与查看活动抽屉。

## Implementation steps / 实施步骤

1. **T01（直聊 API、流式 Store 与无项目冷启动落地）**：先定好前端直聊 API 契约、Pinia 流式去重 Store 与默认落地路由逻辑，补齐服务/Store/路由单测。
2. **T02（可复用 `DirectChatStage`、流式卡片与 Agent/模型联动选择器）**：基于 T01 在 `web/src/domains/direct/**` 独立完成可复用组件与组件单测，零侵入 `RoomPage.vue`。
3. **T03（内置默认项目三端 UI 裁剪、双语文案与回归单测）**：基于 T02 在 `RoomPage` / `RoomConversationHeader` / `MessageDetails` / `MessageRow` / `ChannelBar` 落地 `roomKind === "direct"` 裁剪并挂载 `DirectChatStage`，补全中英双语与回归测试。
4. **T04（独立审查验收与独立提交）**：基于真实 diff 审查 T01–T03，实跑 Web 与全仓门禁并对照 `A01`–`A07` 产出验证文档，完成意图 3 独立提交。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，前置要求意图 1（`T1`）与意图 2（`T2`）均已独立验收提交；来源频道 `0SQ6VNN8406ZX` `seq: 7, 9, 11, 13`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T22 | `docs/task/20270102-direct-chat-workspace-ui/T01-direct-chat-api-store-and-landing.md` | 无（待意图 2 提交） | `directChatApi`、Pinia 流式与落库原子去重 Store、无项目冷启动直达默认频道及单测（A01、A04） |
| T02 | T26 | `docs/task/20270102-direct-chat-workspace-ui/T02-reusable-direct-chat-stage-and-picker.md` | T01 | 可复用 `DirectChatStage`、Agent+模型+推理强度三级联动选择器、流式卡片与折叠步骤条及组件单测（A03–A06） |
| T03 | T31 | `docs/task/20270102-direct-chat-workspace-ui/T03-direct-room-ui-trim-i18n-and-tests.md` | T02 | `RoomPage` 等按 `roomKind=direct` 隐藏成员/任务/队列、简化消息头、中英双语与零回归单测（A02、A05、A06） |
| T04 | T34 | `docs/task/20270102-direct-chat-workspace-ui/T04-verification-and-commit.md` | T03 | 独立 diff 审查、Web 与全仓门禁复验、验证报告与意图 3 独立提交（A01–A07） |

- 集成顺序与责任：`T01 → T02 → T03 → T04`。`T01` 建立数据与路由底座，`T02` 在独立目录 `web/src/domains/direct/**` 交付可复用直聊核心组件，`T03` 完成工作台壳层挂载与三端裁剪，`T04` 独立验收提交后解锁意图 4。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Web：`pnpm --dir web run typecheck`、`pnpm --dir web run lint`、`pnpm --dir web run format`、`pnpm --dir web run test`、`pnpm --dir web run build`
  - 全仓：`make check`、`make test`、`git diff --check`
- **提交纪律**：意图 3 独立验收通过后单独执行 `git commit`，再启动意图 4。
