# Task / 子任务 P3T1：mobile-git-graph-entry-and-list

最后修改时间: 2027-01-01 22:30:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（第 4 节，对应频道任务 `T12` / `0SQ6GB03M07KH`，父任务 `T11`）
- **交付目标与验收**：完成 `A09`（待阶段三排期启动，暂不立即实施），为移动端（`<= 720px`，PWA 与 Capacitor Android）工作区浏览器新增纯只读 Git 历史入口与触控友好泳道列表，完全复用阶段一后端 4 个只读 GET API、`gitGraphLayout.ts` 与 `useWorkspaceGitGraph.ts`。
- **可写范围与前置依赖**：
  - 前置依赖：`P1-T4`（`T5`）已完成，按路线图归入阶段三待排期启动。
  - 可写文件范围：
    - `web/src/domains/workspace/MobileWorkspaceBrowser.vue`（顶部 `.mwb-toolbar-actions` 新增 Git 历史模式切换按钮，扩展浏览模式为 `files | changes | history`，复用多根 `AppSheet` 选择器与 `usePullToRefresh` 下拉刷新）
    - `web/src/domains/workspace/MobileGitGraphList.vue`（新建：触控友好提交列表，含紧凑筛选条、分支 `AppSheet` 底部抽屉、显示远程分支开关、关键词/SHA 搜索、左侧窄轨道 SVG 泳道 + 右侧两行高信息密度卡片、底部增量「加载更多」及非 Git/空仓/空搜索/错误态）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 配套测试：`web/tests/domains/workspace/mobileWorkspaceBrowser.test.ts`、`web/tests/domains/workspace/mobileGitGraph.test.ts`（新建）
- **实施步骤与检查入口**：
  1. 在 `MobileWorkspaceBrowser.vue` 顶部工具栏新增只读 Git 历史切换图标按钮（不引入任何写操作），与当前 `activeRoot` 联动；切换模式或下拉刷新时复用现有 `usePullToRefresh` 手势体验。
  2. 实现 `MobileGitGraphList.vue`：
     - 复用 `useWorkspaceGitGraph` 与 `WorkspaceGitGraphSvgCell`（传入移动端窄几何参数如 `laneWidth: 12`、`rowHeight: 52`、`paddingX: 8`，并对超宽泳道提供受限最大宽度与横向平滑滚动，避免挤压两行提交信息）；
     - 每行触控高度 `>= 48px`（满足移动端触控热区标准）：第 1 行展示分支/远端/Tag 徽标与单行省略 Subject，第 2 行展示 `Author · 友好时间 · 短 SHA`；
     - 顶部筛选条支持点击打开分支分组 `AppSheet`（全部 / 本地 / 远程 / Tag）、切换远程分支可见性与展开搜索框。
  3. 必跑检查：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`（重点核验 `mobileWorkspaceBrowser.test.ts` 与移动端返回栈零回归）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待阶段三排期启动时确认。
- 实际变更与偏差：未启动（待排期）。
- 检查结果：未启动（待排期）。
- 风险与阻塞：归属阶段三，待阶段一、二收口后再排期实施。
