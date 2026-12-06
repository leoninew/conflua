# Task / 子任务 T01：shell-viewport-and-task-panel

最后修改时间: 2026-12-06 10:05:29

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-workbench-ia-mobile-refinement.md`、`docs/plan/20261206-workbench-ia-mobile-refinement.md`（`T01`，`rev1`）
- 交付与验收：覆盖 `A01`（顶栏 GitHub 移入菜单、移动端导航条显示当前频道名）、`A02`（`TaskPanel` 窄屏筛选与列表布局）、`A05`（`viewport-fit=cover` 与 `useVisualViewport` 软键盘适配）。
- 工作范围与直接依赖：
  - **可写文件（与 T02 零重叠）**：
    - `web/index.html`
    - `web/src/composables/useVisualViewport.ts`（新增）
    - `web/tests/composables/useVisualViewport.test.ts`（新增）
    - `web/src/App.vue`
    - `web/src/components/AppMenu.vue`
    - `web/src/domains/room/RoomWorkbench.vue`
    - `web/src/domains/room/TaskPanel.vue`
  - **禁止修改**：`RoomPage.vue`、`MessageTimeline.vue`、`RoomComposer.vue`、`ChannelBar.vue`、`MessageDetails.vue`、`useRoomPanel.ts`、`room.css`、`zh-CN.ts`、`en.ts`、`.env.dev`，且**不要** `git commit`。
  - **共享契约**：`RoomWorkbench.vue` 新增可选 prop `currentChannelName?: string`，移动端 `.room-mobile-navigation-toggle` 显示 `currentChannelName || t("room.navigation")`。
- 技术方案与检查：
  1. `web/index.html`：`viewport` meta 补齐 `viewport-fit=cover`。
  2. `useVisualViewport.ts` + `App.vue`：监听 `window.visualViewport`（`resize` / `scroll`）更新根元素 CSS 变量 `--app-viewport-height`（无 `visualViewport` 时自动回退 `100dvh`），组件卸载时清理监听与变量；`.app-shell` 使用 `height: var(--app-viewport-height, 100dvh)`；补充单测覆盖监听、更新、回退与卸载清理。
  3. `AppMenu.vue`：移除顶栏裸露的 GitHub 图标链接，将其移入下拉菜单中（位于「帮助文档」与「关于」之间，使用 `t("appMenu.githubRepository")` 和已有 GitHub SVG 或图标）。
  4. `RoomWorkbench.vue`：新增可选 prop `currentChannelName?: string`（默认空），移动端导航按钮文案改为 `currentChannelName || t("room.navigation")`（保留截断省略防止长频道名撑破按钮），`aria-label` 仍清晰表明可打开频道与成员导航。
  5. `TaskPanel.vue`：
     - `.task-filter-bar` 在 `<=720px` 改为两行（或纵向布局）：筛选胶囊行横向无原生可见滚动条平滑滚动（`scrollbar-width: none`）且不截断「阻塞」文字，视图切换器 `[列表 | 依赖图]` 清晰排布不挤压；
     - `<=720px` 下 `.task-tree` 6 列表格改为紧凑可读的卡片/双行列表布局（标题与层级缩进独立占满宽行，状态选择/负责人/耗时/依赖/快捷操作整齐排布在下行），无横向溢出、触控热区 >= 36px。
  - **必跑检查（`web/`）**：`npx vitest run tests/composables/useVisualViewport.test.ts`、`pnpm run typecheck`、变更文件的 `eslint` 与 `prettier --check`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`｜分配编号 `A-T01-01`｜执行者：`协同开发（0SEAVHB9M0308）`｜授权依据：频道 `0SDZVDPWM030V` `#180`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `a9f1725`），无前置依赖
- 回报位置与渠道：更新本文件 `接收记录` 与 `Progress and submission` 后，在频道 `0SDZVDPWM030V` 定向回报 `@架构` 并引用派发消息
- 接收记录：2026-12-06 09:58 收到频道 `#181` 派发。已核对 `rev1`、`A-T01-01`、频道任务 `#14`、工作区与 `develop` 基线 `a9f1725`。任务已进入 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：`A-T01-01` 已完成实现与自检，频道任务 `#14` 待合流验收。
- 交付：`web/index.html` 增加 `viewport-fit=cover`，`App.vue` 使用 `useVisualViewport` 同步高度并回退到 `100dvh`。GitHub 链接移至「帮助文档」和「关于」之间。移动端导航按钮显示可截断的当前频道名，保留打开导航的无障碍名称。`TaskPanel` 在 `<=720px` 分行显示筛选胶囊与视图切换，筛选区隐藏滚动条，列表标题独占一行，元数据与操作在下方按需换行，行内按钮触控区至少 `36px`。
- 版本和证据：交付为 `develop` 基线 `a9f1725` 上的工作区 diff，新增 `web/src/composables/useVisualViewport.ts` 和 `web/tests/composables/useVisualViewport.test.ts`。单测覆盖视口高度取整、`resize`、`scroll`、无 API 回退及销毁清理。
- 检查和验收：在 `web/` 实跑 `npx.cmd vitest run tests/composables/useVisualViewport.test.ts`，1 个文件、3 个用例通过。`pnpm.cmd run typecheck`、变更 Vue/TS 文件的 `pnpm.cmd exec eslint`、变更前端文件的 `pnpm.cmd exec prettier --check` 和 `git diff --check` 均退出 `0`。
- 风险与未完成项：T02 在 `RoomPage.vue` 接入 `currentChannelName`。并行改动合流后，由架构完成全量检查和 `400×768` 浏览器验收。
