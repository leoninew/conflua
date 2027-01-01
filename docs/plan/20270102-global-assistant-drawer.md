# Plan / 计划：global-assistant-drawer

最后修改时间: 2027-01-02 02:26:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270102-global-assistant-drawer.md`（状态：`Accepted`，前置依赖意图 1–3 验收提交，来源频道 `0SQ6VNN8406ZX` `seq: 9, 11, 13`）
- 覆盖验收编号：`A01`–`A06`
- 频道主任务：`T10`（依赖 `T6`）

## Technical decisions / 技术设计与决策

1. **顶栏右上角入口、显隐矩阵与状态提醒**：
   - 在 `web/src/App.vue` 的 `.app-header` 最右侧、`AppMenu`（设置图标）右侧新增「管家 / 助手」图标按钮（复用 `icon-button` 规范）；
   - **显隐规则**：仅当 `canRunWorkspaceSession && isWorkspaceRouteName(route.name) && !isCurrentRoomDirect` 时显示；在内置「对话 / Chats」默认项目本身以及 `preferences` / `client-settings` / `connections` / `remote-pair` 页面自动隐藏；
   - **未读/生成轻提示**：当抽屉关闭且内置默认项目存在未读消息或正在流式生成时，按钮右上角显示克制的轻提示点（复用 `--new-message` / `--primary` 语义色）。
2. **全局管家抽屉状态 Store（`web/src/stores/assistantDrawer.ts`）与互斥/切机策略**：
   - 维护状态：`open: boolean`、`selectedChannelId: string | undefined`（默认记住并打开内置默认项目最近活跃频道，无记录时落默认频道）、`contextAttachmentDismissedScope: string | null`（记录用户是否手动点 `×` 关闭了当前所在普通项目/频道的上下文轻胶囊，切到新普通项目/频道后自动恢复附带）；
   - **与 `MemberActivityDrawer` 严格互斥**：打开管家抽屉时调用 `memberActivityStore.close()`；打开 `MemberActivityDrawer` 时调用 `assistantDrawerStore.close()`；
   - **路由与多 PC 切换策略**：
     - 在不同普通代码项目/频道之间切换时**保持抽屉打开不断流**；
     - 切换至内置默认项目或进入设置/连接/配对二级页时自动收起抽屉；
     - 切换目标 PC（`activePeer`）或远端主机（`resetInstanceStores`）时自动收起并清空 `selectedChannelId`，避免跨机上下文串台；
   - **快捷键与返回栈**：在 `web/src/services/keyboardShortcuts.ts` 新增 `toggle-assistant`（如默认 `Mod+Shift+A`，经快捷键冲突表校验，支持在 `ShortcutsSettingsCard` 自定义及在 `ShortcutsHelpDialog` 展示）；桌面 `Esc` 与移动端 `useBackHandler` LIFO 栈优先关闭抽屉。
3. **抽屉视觉形态与 `DirectChatStage` 100% 复用（`web/src/domains/direct/GlobalAssistantDrawer.vue`）**：
   - 挂载在 `App.vue` 的 `<main>` 顶层（与 `MemberActivityDrawer` 同级），不触碰 `RoomWorkbench` 三栏 Splitter；
   - **桌面宽屏/紧凑屏（`> 720px`）**：无全屏黑遮罩的右侧轻悬浮侧滑面板（默认宽 `440px`，清晰左边框与轻阴影分层），**不阻断用户操作左侧当前项目**（可继续滚动消息、切换代码文件、复制文本粘贴至抽屉）；确保内部 Popover（模型选择器、对话下拉）Portal `z-index` 高于抽屉本体；
   - **移动端（`<= 720px`，H5 / Android）**：全宽覆盖抽屉，响应 `useVisualViewport` 软键盘高度与 `safe-area-inset-*` 安全区；
   - **极简抽屉顶栏**：
     - 左侧：对话（频道）下拉切换器（列出内置默认项目全部活跃频道）+ `+ 新建对话`（直接创建默认项目新频道并切换）；
     - 右侧：「全屏打开」按钮（跳至 `{ name: 'channel', params: { channelId } }` 并收起抽屉，与 `useDirectChatStore` 同源零断流）+ 关闭（`×`）；
   - **当前项目 / 频道上下文轻感知胶囊**：
     - 实时读取当前所处普通项目与频道（`roomId / roomName / channelId / channelName`，兼容 `/room/:roomId` 与 `/channel/:channelId` 路由，切换加载中防发出过期旧上下文）；
     - 在 `DirectChatStage` 输入框上方插槽渲染可一键关闭的轻胶囊（`关联：<项目名> / <频道名> ×`；关闭后可提供轻恢复触发）；
     - 处于启用态时随当轮消息透传只读 `contextRef` 至意图 2 直聊发送接口（绝不改 `<user_root>/chats` 工作目录，也不附加代码文件内容）。

## Implementation steps / 实施步骤

1. **T01（全局状态、快捷键、`App.vue` 顶栏入口与互斥/切机联动）**：完成 `assistantDrawer` Store、快捷键注册与帮助卡、顶栏图标与显隐规则、与 `MemberActivityDrawer` 互斥及多 PC 切换防串台，补齐单测。
2. **T02（`GlobalAssistantDrawer` 主体、上下文轻感知胶囊与全端双语单测）**：基于 T01 与意图 3 的 `DirectChatStage`，落地桌面悬浮/移动全宽抽屉、对话切换/+新建/全屏跳转、当前项目/频道上下文轻胶囊、中英双语与 Vitest 单测。
3. **T03（独立审查验收与独立提交）**：基于真实 diff 审查 T01–T02，实跑全仓门禁并对照 `A01`–`A06` 产出验证文档，完成意图 4 独立提交。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，前置要求意图 1–3 均已独立验收提交；来源频道 `0SQ6VNN8406ZX` `seq: 9, 11, 13`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T23 | `docs/task/20270102-global-assistant-drawer/T01-header-entry-store-shortcuts-and-mutex.md` | 无（待意图 3 提交） | `assistantDrawer` Store、快捷键、顶栏设置右侧管家图标与显隐/提示点、互斥与切机防串台单测（A01、A02、A05） |
| T02 | T27 | `docs/task/20270102-global-assistant-drawer/T02-drawer-component-context-chip-and-tests.md` | T01 | `GlobalAssistantDrawer` 复用 `DirectChatStage`、对话切换/新建/全屏跳转、当前项目/频道轻胶囊透传 `contextRef`、双语与单测（A02–A05） |
| T03 | T32 | `docs/task/20270102-global-assistant-drawer/T03-verification-and-commit.md` | T02 | 独立 diff 审查、全仓门禁复验、验证报告与意图 4 独立提交（A01–A06） |

- 集成顺序与责任：`T01 → T02 → T03`。`T01` 建立壳层状态、入口、快捷键与互斥契约，`T02` 实现抽屉与上下文感知组件，`T03` 完成独立验收与最终独立提交。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Web：`pnpm --dir web run typecheck`、`pnpm --dir web run lint`、`pnpm --dir web run format`、`pnpm --dir web run test`、`pnpm --dir web run build`
  - 全仓：`make check`、`make test`、`git diff --check`
- **提交纪律**：意图 4 独立验收通过后单独执行 `git commit`，完成整个四阶段直聊与全局管家系列的交付闭环。
