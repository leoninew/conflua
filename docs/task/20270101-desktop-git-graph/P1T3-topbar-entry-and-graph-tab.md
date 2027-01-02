# Task / 子任务 P1T3：topbar-entry-and-graph-tab

最后修改时间: 2027-01-01 22:22:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（Rev 1，对应频道任务 `T4` / `0SQ68TBH8040W`）
- **交付目标与验收**：完成 `A03`，在 PC 桌面端 `WorkspaceEditorStage.vue` 顶部 50px `.ws-tab-bar` 最右侧落地常驻 Git Graph 图标按钮与独立 `Git Graph` Tab；实现完整工具栏与 5 列高密度提交表（`Graph` SVG 泳道 | `Description` 含分支/远端/Tag 彩色徽标 | `Date` | `Author` | `Commit` 短 SHA 复制），对齐浅深色主题与中英 `vue-i18n`，保持移动端零回归。
- **可写范围与前置依赖**：
  - 前置依赖：`P1-T2`（`T3`）经 `验收审查` 通过后启动。
  - 可写文件范围（严格与 `P1-T1`、`P1-T2` 保持零文件重叠，**暂不修改 `web/src/domains/workspace/index.ts`、`workspaceFilesApi.ts`、`gitGraphLayout.ts`、`useWorkspaceGitGraph.ts`、`WorkspaceDiffView.vue`、`MobileWorkspace*.vue` 与 `crates/`**）：
    - `web/src/domains/workspace/workspacePaths.ts`（扩展 `WorkspaceTabViewKind` 支持 `"git-graph"`）
    - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`（新增 `openGitGraph()` 单例 Tab 打开/激活能力并导出 `activeChannelId`，不影响文件/Diff Tab 与移动端逻辑）
    - `web/src/domains/workspace/WorkspaceEditorStage.vue`（`.ws-tab-bar` 最右侧常驻 Git Graph 图标按钮 + 有活动 Tab 动作时的竖向细分隔线 + `git-graph` Tab 渲染）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`（新建：工具栏 + 5 列高密度表 + SVG 泳道渲染 + 分支/远端/Tag 彩色徽标 + 短 SHA 复制 + 加载更多/空态/非 Git 仓/错误态）
    - `web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue`（新建：单行 SVG 泳道单元格组件，确保相邻行轨道垂直无缝衔接）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 配套测试：`web/tests/domains/workspace/workspaceComponents.test.ts`、`web/tests/domains/workspace/workspaceGitGraphView.test.ts`（新建）
- **实施步骤与检查入口**：
  1. 在 `useWorkspaceMultiRoot.ts` 支持打开/聚焦单个 `Git Graph` Tab（不重复打开多个 Git Graph Tab，支持关闭与重开，不触发文件/Diff 请求）。
  2. 在 `WorkspaceEditorStage.vue` 顶部 `.ws-tab-bar` 最右侧放置常驻 Git Graph 图标按钮（如 `GitBranch` / `GitCommitHorizontal`）：空态（无任何 Tab）时仍常驻可见；存在活动 Tab 动作按钮时在动作区与 Git Graph 按钮之间展示 `1px` 竖向细分隔线；当前激活 `Git Graph` Tab 时高亮激活态。
  3. 实现 `WorkspaceGitGraphView.vue`：
     - 顶栏工具条：多根 `Repo`（主仓 / Worktree）切换、`Branches` 下拉筛选（全部 / 具体分支 / Tag）、`显示远程分支` 开关、搜索框（带清空）、刷新按钮；
     - 主体 5 列高密度表（对标 VS Code Git Graph 紧凑行高 ~28px）：`Graph`（SVG 轨道/曲线/HEAD 空心圆/Merge 节点）| `Description`（分支/远端/Tag 彩色徽标 + Commit Subject）| `Date`（本地友好时间 + 悬停完整时间）| `Author` | `Commit`（等宽短 SHA + 点击复制并提示）；
     - 底部增量「加载更多」按钮（`hasMore` 时显示）；完整覆盖加载中、空仓、无匹配、非 Git 仓与错误重试态；
     - 完整适配浅/深色 CSS 变量主题与中英 `vue-i18n`（含 `workspaceI18n.ts` 默认文案与 `zh-CN.ts`/`en.ts` 双语对齐）。
  4. 必跑检查：
     - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`）
- 实际变更与偏差：
  - `web/src/domains/workspace/workspacePaths.ts`：扩展 `WorkspaceTabViewKind` 支持 `"git-graph"`，新增常量 `GIT_GRAPH_TAB_KEY = "__git-graph__"`（`makeTabKey` 兼容既有 `"preview" | "source" | "diff"`）。
  - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`：新增单例 `openGitGraph()` 打开/聚焦 `Git Graph` Tab（不重复创建、支持关闭与重开、`loadTabContent` 对 `git-graph` 直接跳过、`disambiguatedTabKeys` 排除 `git-graph`），并导出 `activeChannelId` 供 `WorkspaceGitGraphView` 默认选中当前频道 Worktree。
  - `web/src/domains/workspace/WorkspaceEditorStage.vue`：保持 `.ws-tab-bar` 50px 高度，最右侧常驻 `data-testid="ws-open-git-graph"` 图标按钮（空态也可见，激活 `Git Graph` Tab 时高亮并设置 `aria-pressed="true"`）；仅在存在活动文件/预览/Diff Tab 动作按钮时在其与 Git Graph 按钮之间渲染 `1px` 竖向分隔线 `ws-tab-actions-divider`；通过 `v-if="hasGitGraphTab" v-show="isGitGraphTabActive"` 挂载 `WorkspaceGitGraphView`，切到文件 Tab 时保留筛选/分页/滚动/选中态，关闭 Tab 时卸载并清理请求与定时器。
  - `web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue`（新建）：单行 28px 零间隙 SVG 泳道单元格组件，复用 `gitGraphLayout.ts` 几何与路径辅助函数，`display: block` + `stroke-linecap="butt"` 保证相邻行垂直无缝衔接；区分普通实心圆、HEAD 空心圆、Merge 双环、HEAD+Merge 双空心环与 Root 节点，支持 10 色浅/深色 CSS 变量调色板（含兜底色）。
  - `web/src/domains/workspace/WorkspaceGitGraphView.vue`（新建）：
    - 紧凑工具栏：`Repo` 多根下拉（含分支及非 Git 标识）、`Branches` 分组下拉（全部 / 本地 / 远程 / Tag）、`显示远程分支` 开关、搜索框（带清空）与刷新按钮（加载中旋转）。
    - 5 列高密度表（`Graph` | `Description` | `Date` | `Author` | `Commit`，28px 行高，表头 sticky，非 `Graph` 单元格用 inset box-shadow 细分隔线保持泳道零缝隙；`table-layout: fixed` + `min-width: 560px` 防止窄屏压扁描述列）；行内彩色徽标区分本地/HEAD/远程/Tag，复用 `@/utils/time`（`formatCompactDateTime` / `formatDateTime`）与非法日期兜底，复用 `@/utils/clipboard` `copyText` 复制完整 SHA（`.stop` 不改变行选中并展示 1.6s 已复制反馈）；行点击/键盘触发 `gitGraph.selectCommit(commit.sha)` 为 `P1-T4` 详情面板预留挂点；完整覆盖无根、非 Git 仓、加载中、空仓、无搜索匹配、错误重试、行内分页失败重试、游离 HEAD 与底部增量「加载更多」。
    - 全部颜色基于项目 CSS token 与浅/深色 `--ws-git-lane-0..9` 变量，无硬编码白底黑字。
  - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：补齐全部 `workspace.gitGraph.*` 中英键与默认兜底文案。
  - `web/tests/domains/workspace/workspaceComponents.test.ts`：新增 1 个测试（共 11 passed），覆盖空态常驻按钮无分隔线、文件 Tab 动作区细分隔线、`openGitGraph()` 单例/排除消歧/`refreshTab` no-op、关闭重开及 `activeChannelId` 暴露。
  - `web/tests/domains/workspace/workspaceGitGraphView.test.ts`（新建，4 passed）：覆盖 `WorkspaceGitGraphSvgCell` 全部节点形态与几何尺寸、工具栏/无根/非 Git/加载中（默认 `autoLoad`）、5 列提交表/SVG 泳道/彩色徽标/空 subject 兜底/选中态/复制完整 SHA/加载更多、游离 HEAD/行内错误/空仓/空搜索/全屏错误态。
  - 边界遵循：未改动 `web/src/domains/workspace/index.ts`、`workspaceFilesApi.ts`、`gitGraphLayout.ts`、`useWorkspaceGitGraph.ts`、`WorkspaceDiffView.vue`、`MobileWorkspace*.vue` 与 `crates/`；未执行 `git commit`。
  - 审查修复补丁（主责直接收口，对应消息 `#19`）：
    - `WorkspaceGitGraphView.vue`：`<tr>` 的 `@keydown.enter` / `@keydown.space` 增加 `.self` 修饰符，避免吞掉行内复制 SHA 按钮的键盘激活；前置 `workspace.rootsLoading && roots.length === 0` 加载态避免初开空态闪烁；`.ws-gg-row.is-selected` 同步 `--ws-git-node-bg: var(--selection-background)` 融合选中行空心节点背景。
    - `WorkspaceEditorStage.vue`：`.ws-tab` 的 `@keydown.enter` / `@keydown.space` 同步加 `.self` 修饰符，避免吞掉关闭按钮键盘激活。
    - `workspaceGitGraphView.test.ts`：补充 `rootsLoading` 首屏加载态断言。
- 检查结果（均已实跑通过，零警告）：
  - `cd web && pnpm run typecheck` -> PASS（exit 0，零错误）
  - `cd web && pnpm run lint` -> PASS（exit 0，零错误/零警告）
  - `cd web && pnpm run format` -> PASS（`All matched files use Prettier code style!`）
  - `cd web && pnpm run test` -> PASS（`213 passed (213)`，`1454 passed (1454)`，9.29s）
  - `git diff --check -- web/` -> PASS（exit 0）
- 风险与阻塞：无（待 `P1-T4` 接入 `WorkspaceGitCommitDetail.vue`、Commit Diff Tab 与 `index.ts` 统一导出）。
