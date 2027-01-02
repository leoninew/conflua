# Verification / 验证：git-graph-explore-and-compare

最后修改时间: 2027-01-02 16:30:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`develop @ 15909926`（工作目录 `D:/SourceCodes/mywork/conflua`），对照 [意图文档](../intent/20270102-git-graph-explore-and-compare.md)（`A01`–`A05`、`D01`–`D02`）与 [总计划](../plan/20270102-git-graph-explore-and-compare.md)（Rev 1，Stage 1 主控任务 `T1`），对 `S1T1`–`S1T3` 全部 **32 个修改文件 + 4 个新增前端源码/测试文件**（`gitFileTree.ts`、`gitFileTree.test.ts`、`WorkspaceGitBranchFilter.vue`、`WorkspaceGitChangedFiles.vue`）完成两轮独立真实 Diff 审查、全仓 Rust/Web/Python 质量门禁验证以及隔离环境 Chrome DevTools 浏览器端到端集成实测。
- **首轮浏览器 E2E 拦截与复验闭环**：
  1. **首轮发现并打回的 3 项问题**：
     - **#1（阻塞 · A03/A05 首开 Git Graph 缺失 `Uncommitted Changes` 置顶行）**：[RoomPage.vue](../../web/src/domains/room/RoomPage.vue) 以 `autoLoadChanges: false` 初始化 `useWorkspaceMultiRoot`，而 `openGitGraph()` 与 `WorkspaceGitGraphView.vue` 首开挂载时均未触发 `workspace.loadChanges()`，导致用户直接点击顶部「打开 Git Graph」时未发出 `GET /workspace/git/changes`，图谱顶部缺失 `Uncommitted Changes (N)` 虚线行（仅手动点击刷新后才出现）。
     - **#2（中危 · A03 退出对比残留锚点）**：`useWorkspaceGitGraph.ts` 的 `startCompare()` 将 `compareAnchorSha.value = base`，而点击普通提交退出对比时 `selectCommit()` 仅清理 `compareTarget` 未清 `compareAnchorSha`，导致原 `Base` 行意外显示「待对比」徽标、底部残留提示且第 1 次 `Esc` 被吞掉无法直接关闭详情。
     - **#3（轻微 · 防抖竞态）**：`WorkspaceGitGraphView.vue` 的 `onClearAllFilters()` 直接重置 `searchQuery` / `authorQuery` 而未取消内部 `searchTimer` / `authorTimer`，在 220ms 防抖窗口内清除筛选或定位 HEAD 时存在旧定时器回写风险。
  2. **定向修复与二轮复验（3 项全部闭环）**：
     - **修复 #1**：[useWorkspaceMultiRoot.ts](../../web/src/domains/workspace/useWorkspaceMultiRoot.ts) 的 `openGitGraph()` 在 `rootChanges` 为空且未加载时自动触发 `loadChanges()`；[WorkspaceGitGraphView.vue](../../web/src/domains/workspace/WorkspaceGitGraphView.vue) 增加 `immediate: true` 监听 `[gitGraph.roomId, gitGraph.isSelectedRootGitRepo]` 自动按需拉取 `workspace.loadChanges()`；`useWorkspaceMultiRoot.test.ts` 与 `workspaceGitGraphView.test.ts` 补齐单测。隔离浏览器复验实测首开即发出 `GET /workspace/git/changes [200]` 并立显 `Uncommitted Changes (3)` 虚线泳道行。
     - **修复 #2**：[useWorkspaceGitGraph.ts](../../web/src/domains/workspace/useWorkspaceGitGraph.ts) 的 `startCompare()` 进入正式对比后立即置 `compareAnchorSha.value = null`（仅在对比态 `toggleCompareCommit` 取消单端或右键手动「选择用于对比」尚未进入对比时保持锚点）；`useWorkspaceGitGraph.test.ts` 与 `workspaceGitGraphView.test.ts` 补齐回归断言。浏览器复验退出对比零残留徽标、单次 `Esc` 即关闭详情，且手动右键「选择用于对比 → 与 `<sha>` 对比」流程完好。
     - **修复 #3**：[useWorkspaceGitGraph.ts](../../web/src/domains/workspace/useWorkspaceGitGraph.ts) 新增导出 `clearAllFilters()` 先取消 `searchTimer` / `authorTimer` 再重置筛选并重载，[WorkspaceGitGraphView.vue](../../web/src/domains/workspace/WorkspaceGitGraphView.vue) 统一改调 `gitGraph.clearAllFilters()`；`useWorkspaceGitGraph.test.ts` 补齐 fake-timers 防抖取消单测。浏览器复验输入 40ms 内触发定位 HEAD 后 600ms 零旧查询回写。
- **各子任务交付与范围边界核对**：
  - **S1T1（`T2` · 后端只读接口）**：[S1T1 任务书](../task/20270102-git-graph-explore-and-compare/S1T1-backend-log-compare-snapshot.md)，严格限定于 `crates/conflua-workspace`（`dto.rs`、`path_policy.rs`、`local_git.rs`、`local_git_history.rs`、`service.rs`）与 `crates/conflua-http/src/routes/misc.rs` 共 6 个 Rust 文件，全为只读 `GET` 扩展与新增，零 Schema 变更，无任何写路径侵入。注：`git/compare` 的 `head=WORKING` 模式下 untracked 文件沿用既有 `WorkspaceGitFileStatus::Untracked`（JSON `"?"`），前端 `formatStatusLetter("?")` 统一渲染为 `U` 且色调为 `untracked`，前后端契约一致且不与冲突态 `"U"` 混淆。
  - **S1T2（`T3` · 前端 API / 泳道 / 文件树 / 状态机）**：[S1T2 任务书](../task/20270102-git-graph-explore-and-compare/S1T2-frontend-api-graph-state.md)，覆盖 `workspaceFilesApi.ts`、`workspacePaths.ts`、`gitGraphLayout.ts`、`gitFileTree.ts`、`useWorkspaceGitGraph.ts`、`useWorkspaceMultiRoot.ts`、`index.ts` 及配套单测，所有 camelCase 响应体与运行时 `ensureContract` 守卫与后端 1:1 对齐。
  - **S1T3（`T4` · 前端界面与 i18n）**：[S1T3 任务书](../task/20270102-git-graph-explore-and-compare/S1T3-frontend-ui-detail-tree-file-history.md)，拆分 `WorkspaceGitBranchFilter.vue` 与 `WorkspaceGitChangedFiles.vue`，完整交付 Uncommitted 置顶虚线行、多维筛选、双提交/工作区对比、可调底/右分栏详情、Merge 多父切换、`commit-file` / `commit-compare-diff` Tab、左侧文件树与变更列表「查看文件历史」联动及中英双语 i18n（`tabCommitFile` 字面 `@` 已转义 `{'@'}`）。
  - **边界红线核验**：移动端组件 `MobileWorkspaceBrowser.vue` / `MobileWorkspaceViewer.vue` 零改动；`RoomPage.vue` 零改动；隔离 E2E 仅使用独立端口 `19081` / `19080` 与临时目录，测试后已彻底停止进程并清理临时目录，宿主端口 `9081` 在运 Conflua 实例及生产库完好无干扰；本阶段未执行 `git commit`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | [dto.rs](../../crates/conflua-workspace/src/dto.rs)、[path_policy.rs](../../crates/conflua-workspace/src/path_policy.rs)、[local_git.rs](../../crates/conflua-workspace/src/local_git.rs)、[local_git_history.rs](../../crates/conflua-workspace/src/local_git_history.rs)、[service.rs](../../crates/conflua-workspace/src/service.rs)、[misc.rs](../../crates/conflua-http/src/routes/misc.rs) 完整实现并兼容 `git/log`（`branches` 最多 20 项 / `order` / `first_parent` / `author` / `path` `--follow`）、`commits/{sha}` & `/diff`（`parent_index` 及 `parentIndex`/`parentSha`）、`commits/{sha}/file`、`git/compare` & `/compare/diff`（含 `head=WORKING`）；全部复用 `run_git`（`GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`core.quotepath=false`）、严格防注入与 `.git`/`..`/软链逃逸/2 MiB/512 KiB/二进制/`parent_index` 越界守卫；`cargo fmt`、`cargo clippy -D warnings`、`cargo test --workspace --locked`（575 passed）全绿。 |
| A02 | 通过 | [workspaceFilesApi.ts](../../web/src/services/workspaceFilesApi.ts) 补齐全部新增/扩展接口强类型与 `ensureContract` 运行时守卫；[gitGraphLayout.ts](../../web/src/domains/workspace/gitGraphLayout.ts) 提供 `buildUncommittedGraphRowLayout` 虚线泳道几何；[gitFileTree.ts](../../web/src/domains/workspace/gitFileTree.ts) 实现单目录链自动折叠与稳定排序；[useWorkspaceGitGraph.ts](../../web/src/domains/workspace/useWorkspaceGitGraph.ts) 实现多分支/排序/筛选/多父缓存隔离/双提交对比状态机、`clearAllFilters()` 防抖取消与请求防竞态；[useWorkspaceMultiRoot.ts](../../web/src/domains/workspace/useWorkspaceMultiRoot.ts) 支持 `commit-file` / `commit-compare-diff` Tab、`openGitGraphForPath` 与首开自动 `loadChanges()`；Vitest 配套单测全绿。 |
| A03 | 通过 | [WorkspaceGitGraphView.vue](../../web/src/domains/workspace/WorkspaceGitGraphView.vue)、[WorkspaceGitBranchFilter.vue](../../web/src/domains/workspace/WorkspaceGitBranchFilter.vue) 与 [WorkspaceGitGraphSvgCell.vue](../../web/src/domains/workspace/WorkspaceGitGraphSvgCell.vue) 实测首开即显示 `Uncommitted Changes (3)` 虚线泳道（`stroke-dasharray="3 2"`、虚线空心圆节点 `2.4 1.8"`）并可点击查看未提交文件与打开工作区 Diff；多选分支搜索 Popover、`Topo / Date / Author Date` 排序实测重排、`First Parent` 开关、Author/Path 高级筛选、一键定位 HEAD（含隐藏态自动清筛选且无防抖竞态）、键盘 `↑/↓` 与单次 `Esc`、触底自动加载均通过；`Ctrl/Cmd + 点击` 与右键对比（含 Commit ↔ Working Tree）、方向互换及 `commit-compare-diff` Tab（Monaco Diff）均端到端验证通过。 |
| A04 | 通过 | [WorkspaceGitCommitDetail.vue](../../web/src/domains/workspace/WorkspaceGitCommitDetail.vue)、[WorkspaceGitChangedFiles.vue](../../web/src/domains/workspace/WorkspaceGitChangedFiles.vue)、[WorkspaceEditorStage.vue](../../web/src/domains/workspace/WorkspaceEditorStage.vue) 及侧栏菜单实测通过：详情面板支持底部/右侧分栏切换与鼠标拖拽调高/调宽并持久化 `localStorage`；变更文件支持树形目录（自动折叠 `src/deep/nested`）与扁平列表切换及文件名即时搜索；Merge 提交支持 `Parent 1 / Parent 2` 切换并正确打开对应父提交 `commit-diff` Tab；文件右键可打开只读历史快照 Tab（`commit-file`）与跳转单文件历史；左侧文件树与变更列表右键「查看文件历史」直达单文件历史并通过 `--follow` 完整追踪重命名提交（`src/legacy/alpha.ts → src/core/alpha.ts` 3 条提交）；深色/浅色主题与中英 `vue-i18n`（`en.ts` / `zh-CN.ts`）零缺失/零裸键，移动端 `MobileWorkspace*.vue` 零改动。 |
| A05 | 通过 | 全仓 Rust/Web/Python 质量门禁与测试全绿；在隔离端口 `conflua-server`（`19081`）+ Vite dev server（`19080`）+ Chrome DevTools MCP 环境下走通全部 Stage 1 交互链路（含两轮完整回归），Console 0 错误 / 0 警告，Network 0 个 5xx 报错（二轮 49/49 请求均为 `200`/`304`）；临时进程与临时目录已清理完毕，宿主 `9081` 完好无干扰。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0，终轮复核 0 空白/冲突标记问题）。 |
| `cargo fmt --all --check` | **通过**（exit 0，后端 6 文件复验期间零变动）。 |
| `cargo clippy --workspace --all-targets -- -D warnings` | **通过**（exit 0，0 警告）。 |
| `cargo test --workspace --locked` | **通过**（exit 0，42 个测试套，**575 passed, 0 failed, 4 ignored**，含 `conflua-workspace` 30 passed、`conflua-http` unit 83 + integration 16 passed；4 项 ignored 为既定 `conflua-gate` 压测）。 |
| `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | **通过**（exit 0，终轮修复后复跑全绿：`vue-tsc --build` 0 错、`eslint .` 0 错、`prettier --check .` 全通过、Vitest **246 test files / 1639 tests passed**，较首轮净增 2 个回归单测）。 |
| `uv run --locked --no-sync mypy ... && ruff check . && ruff format --check . && pytest tests/unit/packaging scripts/test_agent.py` | **通过**（exit 0：`mypy` 14 source files 0 issues、`ruff check` 全通过、`ruff format --check` 1053 files、`pytest` **217 passed, 2 skipped**，2 项 skipped 为 Windows 环境下既有 POSIX symlink 平台跳过项）。 |
| Chrome DevTools MCP 隔离浏览器端到端集成测试（`127.0.0.1:19081` + `localhost:19080`） | **两轮实测全部通过**（二轮修复回归确认）：<br>1. **首开 `Uncommitted Changes (3)` 自动展示**：新鲜会话直接进入项目点击「打开 Git Graph」，自动触发 `GET /workspace/git/changes [200]`，顶部立显 `Uncommitted Changes (3)`（`1 staged`、`2 unstaged`）虚线泳道（`stroke-dasharray="3 2"`、`ws-git-node-uncommitted`），点击展开未提交清单并正常打开工作区 Diff；<br>2. **多维筛选与排序导航**：多选分支搜索 Popover 勾选 `feature/alpha` + `feature/beta`；`Topological` / `Date` / `Author Date` 切换实测按提交时间/作者时间正确重排；`First Parent` 仅保留主线 4 条提交；Author（`Alice` → 3 条）与 Path 筛选正确；输入防抖窗口内（40ms < 220ms）触发「定位 HEAD」后等待 600ms 未被旧定时器回写且正确恢复 6 条提交并选中 HEAD；<br>3. **双 Commit 与工作区对比**：`Ctrl+Click` 进入 `Compare 0aa1fe1e → 2fd77e0c`，互换方向正常，打开 `commit-compare-diff` Tab 正常渲染 Monaco Diff；右键「与当前工作区对比」列出 staged/unstaged/untracked（含 `untracked-scratch.txt +2`）并打开 `Working Tree` 对比 Diff；退出对比后无残留「待对比」徽标且单次 `Esc` 即关闭详情，手动右键「选择用于对比 → 与 `<sha>` 对比」流程完整；<br>4. **Merge 多父 Diff**：选中双父 Merge 提交切换 `Parent 1` / `Parent 2`，文件列表与打开的 `commit-diff` Tab（`8b25ab76 → 377e7520`）均按所选父提交准确刷新；<br>5. **可调分栏详情与树形目录**：详情底/右分栏切换、`ws-gg-detail-resizer` 鼠标拖拽调高（`260px → 322px`）并持久化 `localStorage`、树形目录自动折叠单子目录链（`src/deep/nested`）与扁平列表切换、文件名过滤均正常；<br>6. **历史快照与单文件历史重命名追踪**：Commit 详情文件右键打开 `commit-file` 只读快照 Tab（`377e7520 · Read-only snapshot`、Monaco 正常渲染代码）；左侧文件树 `src/core/alpha.ts` 与变更列表右键「查看文件历史」直达单文件历史，`--follow` 完整追踪重命名链路 3 条提交并展示 `R src/legacy/alpha.ts → src/core/alpha.ts`；<br>7. **主题 / i18n / 稳定性**：深色主题 + `zh-CN` 无裸键，Console 0 错误 0 警告，Network 0 个 5xx；测试结束后 `19081`/`19080` 监听数 `0`、临时目录已删除、宿主 `9081` 完好。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**。Stage 1（`20270102-git-graph-explore-and-compare`）的 `A01`–`A05` 全部满足，首轮浏览器 E2E 拦截的 3 项前端问题已全部修复并经单元与真机浏览器双重复验通过；未触碰移动端与宿主运行环境，可交由主责 `@产品` 执行 Stage 1 本地 `git commit`（按用户授权不自动 `git push`）并推进 Stage 2。
- **剩余风险与后续关注项（非阻塞）**：
  1. `git log --follow` 依赖 Git 默认相似度阈值（50%）识别重命名，极短文件全行重写时 Git 本身按删+增处理，属 Git 原生语义；
  2. 滚动触底自动加载（`< 120px` 触发 `loadMore`）已通过 `workspaceGitGraphView.test.ts` 与 `useWorkspaceGitGraph.test.ts` 分页续算测试覆盖，本次隔离测试仓共 6 条提交（未超默认单页 100 条），大规模仓库翻页体验可在日常使用与 Stage 2 中持续观察。
