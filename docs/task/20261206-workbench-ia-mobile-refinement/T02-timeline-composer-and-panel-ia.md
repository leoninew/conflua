# Task / 子任务 T02：timeline-composer-and-panel-ia

最后修改时间: 2026-12-06 10:11:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-workbench-ia-mobile-refinement.md`、`docs/plan/20261206-workbench-ia-mobile-refinement.md`（`T02`，`rev1`）
- 交付与验收：覆盖 `A01`（聊天气泡顶栏去「清空」与蓝色搜索主按钮、传当前频道名给 `RoomWorkbench`）、`A02`（`RoomComposer` 仅归属「聊天室」Tab）、`A03`（全宽左对齐时间线、Markdown 表格横滑、消息头紧凑操作区）、`A04`（右侧详情/队列解耦、抽屉单一关闭按钮、频道显式菜单去 Hover）、`A05`（输入区单行紧凑成员滑轨与触控热区）。
- 工作范围与直接依赖：
  - **可写文件（与 T01 零重叠）**：
    - `web/src/domains/room/MessageTimeline.vue`
    - `web/src/domains/room/RoomComposer.vue`
    - `web/src/domains/channel/ChannelBar.vue`
    - `web/src/domains/room/MessageDetails.vue`
    - `web/src/domains/room/useRoomPanel.ts`
    - `web/tests/domains/room/useRoomPanel.test.ts`
    - `web/src/domains/room/RoomPage.vue`
    - `web/src/domains/room/room.css`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - （以及如受影响的 `web/tests/` 中对应单测，避免触碰 T01 文件）
  - **禁止修改**：`web/index.html`、`useVisualViewport.ts`、`App.vue`、`AppMenu.vue`、`RoomWorkbench.vue`、`TaskPanel.vue`、`.env.dev`，且**不要** `git commit`。
  - **共享契约**：`RoomPage.vue` 向 `<RoomWorkbench>` 传入 `:current-channel-name="currentChannelDisplayName"`（T01 在 `RoomWorkbench.vue` 定义该可选 prop）。
- 技术方案与检查：
  1. **全宽左对齐时间线 + 紧凑消息头操作区 + 表格横滑（`MessageTimeline.vue` + `room.css`）**：
     - 取消 `.message.is-user` 右对齐窄气泡样式，所有消息采用全宽统一左对齐文档流；用户消息通过轻主色底色 + 左侧色条清晰区分；
     - 将 `.message-actions`（复制/引用/详情）收进 `.message-heading` 右侧（与投递状态并排），去掉消息下方常驻 32px+ 操作行（桌面端悬停/聚焦渐显，触屏下以紧凑低干扰态常显）；
     - 修复 `.message-content table`：`th, td` 设置合理最小列宽（如 `min-width: 96px`）与 `word-break: normal; overflow-wrap: break-word;`，表格 `width: max-content; min-width: 100%;` 配合容器/自身 `overflow-x: auto`，保证多列表格在 `400px` 视口平滑横向滚动而不压成竖排碎字，且不撑破整页横向宽度。
  2. **输入区归属「聊天室」Tab + 成员路由紧凑单行横滑（`RoomPage.vue` + `RoomComposer.vue` + `room.css`）**：
     - 将 `<footer v-if="isArchivedChannel">` 与 `<RoomComposer v-else>` 移入 `<TabsContent value="chat">` 内，切到「任务」Tab 时彻底释放底部空间；
     - `RoomComposer.vue` 的成员路由区去掉占宽的「成员」标签文案与多余边距，改为紧凑单行横向滑轨（`flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none;`），人多不折行。
  3. **聊天顶栏瘦身（`RoomPage.vue` + `room.css`）**：
     - 从聊天工具栏移除「清空」按钮与高饱和蓝色「搜索消息」主按钮；
     - 桌面端保留紧凑搜索输入框（回车提交、清除按钮重置、可选轻量搜索图标按钮）；移动端（`<=720px`）平时只显示一个轻量 🔍 图标按钮（与右侧面板开关并排在 Tab 栏右侧），点击展开搜索条，带清空与收起，直接省出 ~52px 顶部高度！
     - 同步把 `currentChannelDisplayName`（默认频道用 `t("channel.default")`，其余用 `currentChannel.name`）通过 `:current-channel-name` 传给 `RoomWorkbench`。
  4. **频道管理去 Hover 依赖（`ChannelBar.vue` + `RoomPage.vue`）**：
     - 移除仅 `:hover` 可见的 `.channel-archive-button`；
     - 为每个活跃频道项（含默认频道用于清空消息，非默认频道含编辑/归档/清空消息/删除）提供显式可见的轻量 `...` 下拉菜单（Reka `DropdownMenu`，参考 `RoomSwitcher.vue` 风格，触屏直接可点），透传 `edit` / `archive` / `clear` / `delete` 事件到 `RoomPage.vue` 处理（其中默认频道仅展示「清空消息」，非默认活跃频道展示「编辑 / 归档 / 清空消息 / 删除」；归档频道仅展示「恢复 / 删除」或通过详情页操作）。
  5. **右侧详情与队列解耦 + 抽屉单一关闭按钮（`useRoomPanel.ts` + `MessageDetails.vue` + `RoomPage.vue` + `room.css`）**：
     - `useRoomPanel.ts` 增加 `detailsTab = ref<"details" | "queue">("details")`、`selectDetailsTab(tab)` 与 `openQueue()`；点击选中消息/成员/频道/分组时自动切到 `"details"`；切频道或重置时回到 `"details"`；
     - `MessageDetails.vue` 顶栏在非只读频道提供清晰的 `详情 | 队列` 切换（仅在 `detailsTab === "queue"` 时展示 `#queue` slot，不再把空队列常驻塞在每条详情下方）；
     - 频道详情顶栏操作区补充「归档」（非默认活跃频道）与「清空消息」（非归档频道）；
     - 解决抽屉态 `[×]` 与 `[>]` 双关闭歧义：通过 CSS/prop 在抽屉态（`<=1150px`）只显示**一个**明确的关闭抽屉按钮（`close` 图标，触发 `collapse` 关闭抽屉），桌面端常驻侧栏保持清除选中按钮。
     - `RoomPage.vue` 中 `queueEnabled` 增加 `detailsTab.value === "queue"` 条件（仅查看队列页签且右侧栏可见时才发 `queue?limit=50` 请求）。
  6. **双语 i18n 与单测**：同步维护 `zh-CN.ts` / `en.ts`（确保 `i18n.test.ts` 通过），更新 `useRoomPanel.test.ts` 覆盖 `detailsTab` 切换与自动切回行为。
  - **必跑检查（`web/`）**：`npx vitest run tests/domains/room/useRoomPanel.test.ts tests/i18n.test.ts`、`pnpm run typecheck`、变更文件的 `eslint` 与 `prettier --check`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`｜分配编号 `A-T02-01`｜执行者：`主力开发（0SEAVHA34030F）`｜授权依据：频道 `0SDZVDPWM030V` `#180`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `a9f1725`），无前置依赖
- 回报位置与渠道：更新本文件 `接收记录` 与 `Progress and submission` 后，在频道 `0SDZVDPWM030V` 定向回报 `@架构` 并引用派发消息
- 接收记录：已由 `主力开发（0SEAVHA34030F）` 接收并完成实施（分配编号 `A-T02-01`，频道任务 `#15`，基线 `develop` `a9f1725`），严格遵守与 T01 零重叠的可写文件边界，未创建 `git commit`。

## Progress and submission / 进展与交付

- 进展与阻塞：全部改造项已完成并验证通过，无阻塞。
- 交付：
  1. **全宽左对齐时间线、消息头紧凑操作区与 Markdown 表格横滑**（`web/src/domains/room/MessageTimeline.vue`、`web/src/domains/room/room.css`）：
     - 取消 `.message.is-user` 右对齐窄气泡，所有消息统一全宽左对齐文档流；用户消息通过轻主色底色与 `3px` 左侧主色条区分；
     - 将复制/引用/详情操作按钮收进 `.message-heading-meta`（与投递状态并排，桌面悬停/聚焦渐显，触屏以紧凑低干扰态常显），移除消息下方独立操作行；
     - `.message-content table` 改为 `width: max-content; min-width: 100%; max-width: 100%; overflow-x: auto;`，`th, td` 设置 `min-width: 96px; word-break: normal; overflow-wrap: break-word;`，保证多列表格在窄屏平滑横滑且不撑破整页宽度。
  2. **输入区归属「聊天室」Tab 与单行横滑成员滑轨**（`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/RoomComposer.vue`、`web/src/domains/room/room.css`）：
     - 将 `<footer v-if="isArchivedChannel">` 与 `<RoomComposer v-else>` 移入 `<TabsContent value="chat">`，切换至「任务」Tab 后彻底释放底部空间；`messageTerminalMember` 同步确保切回 `chat` Tab；
     - 去掉 `RoomComposer.vue` 占宽的「成员」标签文案（保留 `aria-label`），将成员选择区改为不折行横向滑轨（`flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none;`），并补齐移动端触控热区。
  3. **聊天顶栏瘦身与频道名契约**（`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/room.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）：
     - 移除聊天顶栏「清空」按钮和高饱和蓝色「搜索消息」主按钮；桌面端保留紧凑搜索框（内置轻量搜索/刷新图标按钮、回车提交、一键清除）；移动端（`<=720px`）默认在 Tab 行右侧折叠为轻量 🔍 图标按钮，点击展开搜索条并支持清空/收起；
     - `RoomPage.vue` 计算 `currentChannelDisplayName` 并传入 `<RoomWorkbench :current-channel-name="currentChannelDisplayName">`，同时为 `.room-mobile-navigation-toggle > span` 补齐超长省略保护。
  4. **频道管理去 Hover 依赖**（`web/src/domains/channel/ChannelBar.vue`、`web/src/domains/room/RoomPage.vue`）：
     - 移除仅 `:hover` 可见的 `.channel-archive-button`，为默认频道（清空消息）、非默认活跃频道（编辑 / 归档 / 清空消息 / 删除）与归档频道（恢复 / 删除）统一提供常显轻量 `...` Reka `DropdownMenu`；
     - 升级 `RoomPage.vue` 的清空弹窗目标为 `clearTarget: Channel | undefined`，支持在侧栏菜单或频道详情中清空指定活跃频道，移动端触发菜单操作时自动收起导航抽屉。
  5. **右侧详情/队列解耦、频道详情补齐操作与抽屉单一关闭按钮**（`web/src/domains/room/useRoomPanel.ts`、`web/tests/domains/room/useRoomPanel.test.ts`、`web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/room.css`）：
     - `useRoomPanel` 新增 `detailsTab`（`"details" | "queue"`）、`selectDetailsTab` 与 `openQueue`，选中消息/成员/频道/分组/任务及切频道、重置时自动切回 `"details"`；
     - `MessageDetails.vue` 顶栏在非只读频道提供 `详情 | 队列` 页签切换，仅在 `queue` 页签渲染 `#queue` slot；`RoomPage.vue` 的 `queueEnabled` 增加 `detailsTab.value === "queue"` 约束；
     - 频道详情区补齐「归档」（非默认活跃频道）与「清空消息」（含默认活跃频道）；
     - 抽屉态（`<=1150px`）隐藏清除选中按钮，仅展示单一明确关闭抽屉按钮（`close` 图标，触发 `collapse`），桌面端常驻侧栏保持清除选中按钮。
- 版本和证据：
  - 修改文件（均在 T02 边界内）：`web/src/domains/room/MessageTimeline.vue`、`web/src/domains/room/RoomComposer.vue`、`web/src/domains/channel/ChannelBar.vue`、`web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/useRoomPanel.ts`、`web/tests/domains/room/useRoomPanel.test.ts`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/room.css`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`docs/task/20261206-workbench-ia-mobile-refinement/T02-timeline-composer-and-panel-ia.md`。
- 检查和验收（最后一次代码修改后实跑）：
  - `git diff --check`：通过（无空白/冲突标记问题）。
  - `corepack.cmd pnpm exec prettier --check <T02 10 files>`：通过（`All matched files use Prettier code style!`）。
  - `corepack.cmd pnpm exec eslint <T02 10 files>`：通过（0 errors, 0 warnings）。
  - `corepack.cmd pnpm exec vitest run tests/domains/room/useRoomPanel.test.ts tests/i18n.test.ts`：通过（`Test Files 2 passed (2)`, `Tests 25 passed (25)`；此前全量 `vitest run` 亦 `70 passed (70)`, `560 passed (560)`）。
  - `corepack.cmd pnpm run typecheck`（`vue-tsc --build`，与 T01 已落盘的 `RoomWorkbench.vue` `currentChannelName` prop 联合校验）：通过（退出码 0）。
- 风险与未完成项：无未完成项；待 `@架构` 统一合流审查并执行真实浏览器多视口验收（`1440×900` / `1024×768` / `400×844`）。
