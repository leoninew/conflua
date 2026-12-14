# Plan / 计划：workbench-ia-mobile-refinement

最后修改时间: 2026-12-06 09:55:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261206-workbench-ia-mobile-refinement.md`（`Accepted`，来源频道 `0SDZVDPWM030V` `#179` / `#180`）
- 验收标准覆盖：`A01`–`A06`

## Technical decisions / 技术设计与决策

1. **共享契约（T01 ↔ T02 零冲突边界）**
   - `RoomWorkbench.vue` 新增可选 prop `currentChannelName?: string`：移动端左导航触发按钮优先显示 `currentChannelName || t("room.navigation")`，桌面端保持原样；T02 在 `RoomPage.vue` 中传入当前频道显示名（默认频道显示 `t("channel.default")`，其余显示 `currentChannel.name`）。
   - `useVisualViewport.ts` 在浏览器支持 `window.visualViewport` 时，将 `document.documentElement.style.setProperty("--app-viewport-height", `${Math.round(vv.height)}px`)`（销毁时清理）；`App.vue` 的 `.app-shell` 使用 `height: var(--app-viewport-height, 100dvh)`。
   - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 仅由 T02 写入；T01 仅复用现有 i18n key（如 `appMenu.githubRepository`、`room.navigation`、`tasks.*`）。
2. **顶部与搜索/清空收敛**
   - `AppMenu.vue`：移除顶栏裸露的 GitHub `<a>` 图标，改为放进下拉菜单中（位于「帮助文档」与「关于」之间）。
   - `RoomPage.vue`：
     - 将 `<RoomComposer>` 与归档只读横幅移入 `<TabsContent value="chat">` 内（切到「任务」Tab 自动隐藏输入框）；
     - 聊天区顶栏不再渲染「清空」按钮与蓝色「搜索消息」主按钮；改为轻量紧凑搜索控件——桌面端保留紧凑搜索输入框（回车提交、清除按钮重置），移动端默认只显示一个搜索图标按钮，点击后展开行内搜索条（带清除与收起），释放 `52px` 顶部固定高度；
     - 「清空消息」统一由频道 `...` 菜单与频道详情面板触发，沿用原有 `openClear()` 与确认弹窗逻辑。
3. **消息时间线与表格**
   - `MessageTimeline.vue` + `room.css`：
     - 统一左对齐全宽卡片/文档流（`.message-body` 宽度 `100%`，用户消息保留 `.is-user` 轻主色背景与左侧边框标识，不再右对齐窄气泡）；
     - `.message-actions`（复制/引用/详情）收进 `.message-heading` 右侧（与投递状态并排），去掉每条消息底部独立操作行；
     - `.message-content table` 改为横向滚动且不压扁列宽：为单元格设合理最小宽度（如 `th, td { min-width: 96px; overflow-wrap: break-word; word-break: normal; }`，代码单元格不被按字符切碎），保证 5 列表格在 `400px` 视口内可顺畅左右滑动阅读且 `docOverflow === 0`。
4. **右侧面板「详情 / 队列」解耦与单一关闭按钮**
   - `useRoomPanel.ts`：新增 `detailsTab = ref<"details" | "queue">("details")` 与 `openQueue()` / `selectDetailsTab(tab)`；选中消息、成员、频道、分组时自动切到 `"details"`；切频道或重置时回到 `"details"`。
   - `MessageDetails.vue`：
     - 顶栏增加轻量切换器（`详情 | 队列`，仅非只读频道展示队列页签；或队列页签挂载 `#queue` slot），不再在每条详情下方强塞「队列」占位；
     - 抽屉/紧凑态（`compact`）移除 `[×]`（清除选中）与 `[>]`（关闭抽屉）并排的歧义——在抽屉态只渲染一个明确的关闭抽屉按钮（图标 `close`，语义 `t("details.collapse")`），桌面常驻侧栏保持原清除选中按钮；
     - 频道详情操作区补充「归档」（非默认活跃频道）与「清空消息」（非归档频道）。
   - `RoomPage.vue`：`queueEnabled` 收紧为 `active && detailsVisible && activeMainTab !== "tasks" && !isArchivedChannel && detailsTab === "queue"`，进一步减少非队列视角下的请求。
5. **频道列表去 Hover 依赖**
   - `ChannelBar.vue`：活跃频道项使用轻量显式 `...` 下拉菜单（桌面和触屏均可见，复用 Reka `DropdownMenu`），提供「编辑」「归档」（非默认频道）「清空消息」「删除」（非默认频道），彻底移除纯 `:hover` 才出现的 `.channel-archive-button`。
6. **输入区紧凑成员路由**
   - `RoomComposer.vue` + `room.css`：成员选择行去掉多余外层标题「成员」文字占宽，改为单行横向可滑胶囊条（`flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none;`），成员多时不折行、触控热区清晰。
7. **任务工作台窄屏体验**
   - `TaskPanel.vue`：顶部 `.task-filter-bar` 在窄屏改为纵向两行（筛选胶囊行隐藏原生滚动条流畅横滑 + 视图切换独立成行或右对齐不挤压）；`<=720px` 时将 `.task-tree` 表格转为清晰可读的响应式卡片行布局（标题与缩进一行，状态选择/负责人/耗时/操作紧凑排布在下方），不压成 6 个极窄列。
8. **任务依赖图按父任务分组大背景展示（`rev2`，依据 `#184`）**
   - `taskDag.ts` + `TaskDagView.vue`：以拥有可见子任务的顶层根父任务（如 `T1`、`T10`、`T13`）为分组大背景容器（`TaskDagGroup`），父任务作为分组顶部可点击标题栏（显示 `T{seq}`、标题、状态与负责人，点击选中查看详情），子任务排布在对应分组背景框内（有依赖按 Dagre 连线、并行无依赖在组内整齐排布），不再把父任务与各批次并行子任务混入全局「无依赖任务」区；支持跨组依赖边、节点拖拽后分组背景框动态包裹以及状态筛选下的优雅降级。

## Implementation steps / 实施步骤

1. 并行执行 **T01**（`协同开发`）、**T02**（`主力开发`）与 **T03**（`高级开发`），三方严格遵守各自文件边界（100% 零文件重叠），互不修改他人文件，不改动工作区已有 `.env.dev`，不执行 `git commit`。
2. 三位执行者分别运行对应单测与 `pnpm run typecheck` 后回频道汇报并更新各自子任务记录。
3. 主责（`架构`）合流审查全部真实 `git diff`，独立运行 `pnpm run format`、`pnpm run lint`、`pnpm run typecheck`、`pnpm run test`、`git diff --check`，并通过 `jev-ultrafast-mcp` 实测复核移动端各视图与桌面端任务 DAG 分组效果，填写 `docs/verification/20261206-workbench-ia-mobile-refinement.md` 后向用户汇报。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev2`｜协调根与代码工作区均为 `D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `a9f1725`）｜主责：`架构（0SDZVJ3KM00S2）`
- 阶段授权：频道 `0SDZVDPWM030V` `#180`、`#184`（`用户` 授权 SpecFlow 建档、将 DAG 按父任务分组大背景改造派给 `高级开发`，由 Lead 连续推进实现与验收；不包含未经授权的 `git commit` / `git push`）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261206-workbench-ia-mobile-refinement/T01-shell-viewport-and-task-panel.md` | 无（基线 `a9f1725`） | `index.html`、`useVisualViewport.ts`（+单测）、`App.vue`、`AppMenu.vue`、`RoomWorkbench.vue`、`TaskPanel.vue`；覆盖 `A01`（部分）、`A02`（部分）、`A05`（部分） |
| T02 | `docs/task/20261206-workbench-ia-mobile-refinement/T02-timeline-composer-and-panel-ia.md` | 无（基线 `a9f1725`；与 T01 约定 `RoomWorkbench` 可选 prop `currentChannelName?: string`） | `MessageTimeline.vue`、`RoomComposer.vue`、`ChannelBar.vue`、`MessageDetails.vue`、`useRoomPanel.ts`（+单测）、`RoomPage.vue`、`room.css`、`zh-CN.ts`、`en.ts`；覆盖 `A01`–`A05` |
| T03 | `docs/task/20261206-workbench-ia-mobile-refinement/T03-task-dag-parent-groups.md` | 无（基线 `a9f1725`；与 T01/T02 零文件重叠） | `taskDag.ts`、`TaskDagView.vue`、`taskDag.test.ts`；覆盖 `A07` |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 协同开发（0SEAVHB9M0308） | A-T01-01 | `a9f1725` + 工作区 diff | 已审真实 diff；按 `#188` 修正 `AppMenu` GitHub 菜单项短标题与图标防压缩 |
| T02 | accepted | 主力开发（0SEAVHA34030F） | A-T02-01 | `a9f1725` + 工作区 diff | 已审真实 diff；合流修正桌面端双放大镜特异性与 `#191` 移动端隐藏新建任务 |
| T03 | accepted | 高级开发（0SENBWJT403H7） | A-T03-01 | `a9f1725` + 工作区 diff | 已审真实 diff（15/15 `taskDag` 单测绿），三批任务按父任务分组大背景展示 |

- 集成顺序与责任：T01、T02、T03 文件完全零重叠，可三线并行实施；合流后由主责 `架构` 负责跨组件契约核对、真实 diff 审查、全量前端门禁与实机视口验收（`A06`、`A07`）。
- 分配历史：
  - `2026-12-06 09:55`：`T01` 分配 `A-T01-01` → `协同开发（0SEAVHB9M0308）`（依据 `#180`）；
  - `2026-12-06 09:55`：`T02` 分配 `A-T02-01` → `主力开发（0SEAVHA34030F）`（依据 `#180`）；
  - `2026-12-06 10:04`：`T03` 分配 `A-T03-01` → `高级开发（0SENBWJT403H7）`（依据 `#184`）。

## Checks and review / 检查与审查记录

- 必跑检查入口（`web/`）：`pnpm run format`、`pnpm run lint`、`pnpm run typecheck`、`pnpm run test`、`git diff --check`，以及 `jev-ultrafast-mcp` `400×768` 移动端实时截图与 DOM 测量。
- 待 T01、T02 交付后补充审查与验收结果至 `docs/verification/20261206-workbench-ia-mobile-refinement.md`。
