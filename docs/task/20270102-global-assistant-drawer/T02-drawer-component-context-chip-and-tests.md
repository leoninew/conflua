# Task / 子任务 T02：drawer-component-context-chip-and-tests

最后修改时间: 2027-01-02 02:26:00

## Review status / 审查状态

Accepted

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

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基于 T01 工作区（基线 `develop @ a998e9ac`；严守 `web/**` 边界，未修改 `crates/**` / `src/`，未执行 `git commit`）。
- 实际变更与偏差：
  - 新增 `web/src/domains/direct/assistantContextRef.ts`：纯函数 `resolveAssistantContextRef`（兼容 `/channel/:channelId` 与 `/room/:roomId`，校验 `!isDirectRoom`、`channel.roomId === room.id` 且仅在双方就绪时返回，杜绝路由过渡期发出过期旧上下文）、`assistantContextScopeKey`、`nextAssistantChatName`。
  - 新增 `web/src/domains/direct/GlobalAssistantDrawer.vue`：
    - 桌面端（`> 720px`）无遮罩右侧轻悬浮抽屉（宽 `440px`，`z-index: 20`，严格低于 Popover Portal `z-index: 50`、`AppMenu` 与 `AppDialog`），不阻断左侧项目操作；
    - 移动端（`<= 720px`）全宽覆盖抽屉 + 轻遮罩（`.assistant-drawer-backdrop`），适配 `--app-viewport-height` / `--app-viewport-offset-top` 与 `safe-area-inset-*` 及 `44px` 触控热区；
    - 极简顶栏：Reka UI `DropdownMenu` 对话切换器（`z-index: 50`）+ `+ 新建对话`（调用 `issueChannelId(room.id)` + `channelsStore.create` 并即时切入，失败经 `describeApiError` + `toasts.error` 提示）+ 「全屏打开」（跳转 `{ name: "channel", params: { channelId } }` 并收起抽屉，保留 Gate `device` query）+ 关闭（`×`）；
    - 未就绪时自动触发 `roomsStore.load()` / `channelsStore.load(room.id, force)` 并呈现加载态与失败重试按钮；
    - 100% 复用 `DirectChatStage`（`compact` 模式，默认 `externalStream=false` 自管理同源 `useDirectChatStore` 与 SSE）；通过 `handleMessagesUpdated` 调 `activity.presented` 清理未读提示点；`@open-activity` 拉取或读取 `roomsStore.snapshots[snapshotKey]` 并调用 `memberActivityStore.open`（自动互斥收起管家抽屉）；`@navigate-settings` 跳设置页并收起抽屉；
    - `#before-composer` 插槽渲染可一键关闭/恢复的「当前项目 / 频道」上下文轻感知胶囊，开启时透传只读 `contextRef`，点 `×` 后停止透传并显示恢复入口。
  - 更新 `web/src/App.vue`：在 `<main>` 顶层与 `MemberActivityDrawer` 同级异步挂载 `<GlobalAssistantDrawer />`，并在抽屉打开/关闭时保存与恢复焦点至触发按钮或此前聚焦元素。
  - 补齐 `web/src/i18n/{zh-CN,en}.ts` 的 `assistant.*` 双语文案；新增 `web/tests/domains/direct/{assistantContextRef,GlobalAssistantDrawer}.test.ts`。
  - 偏差说明：无实质偏差。
- 检查结果（`cd web && corepack pnpm`）：
  - `typecheck` (`vue-tsc --build`)：PASS
  - `lint` (`eslint .`)：PASS
  - `format` (`prettier --check .`)：PASS
  - 定向 `--silent=false` 零警告核验（`assistantContextRef` / `GlobalAssistantDrawer` / `i18n` / `assistantDrawer`）：`4 passed (4)`，`16 passed (16)`，`0` `[Vue warn]`
  - 全量 `test`：`244 passed (244)`，`1600 passed (1600)`，`0` `[Vue warn]`
  - `build`：`✓ built in 41.99s`（异步分包 `GlobalAssistantDrawer-BRtLzU9E.js` `9.31 kB` / gzip `3.36 kB`）
  - `git diff --check -- web/`：PASS
- 风险与阻塞：无。
