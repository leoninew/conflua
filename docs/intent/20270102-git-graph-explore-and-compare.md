# Intent / 意图：git-graph-explore-and-compare

最后修改时间: 2027-01-02 15:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：Conflua PC 桌面端（`> 720px`）已交付第一、二阶段内置 Git Graph（基础单分支筛选、只读泳道、单提交首父 Diff、远端同步、左侧暂存/提交、右键基础分支/合并/拣选与冲突横幅）。但在日常代码审阅与复杂分支排查时，与 **VS Code Git Graph (`mhutchie.git-graph`)** 的核心浏览与审阅体验相比仍存在关键短板：无法在图谱顶部直接看到未提交工作区变更、无法同时筛选多条分支或按作者/路径/排序模式检索、无法任意对比两个提交（或某提交与工作区）、Merge 提交只能看首父差异、大提交的变更文件缺少树形目录与过滤、详情区不可拖拽调整尺寸或切换右侧分栏、且无法查看历史快照文件或追踪单文件提交历史。
- **总路线定位（多阶段对齐 VS Code Git Graph）**：
  - **Stage 1（本意图，优先闭环）**：`20270102-git-graph-explore-and-compare` — **核心图谱浏览、多维度筛选导航、任意双 Commit 对比、Merge 多父 Diff、树形可调详情与历史快照/单文件历史**（纯只读接口扩展 + 前端深度体验升级）。
  - **Stage 2（下一阶段独立 Flow 闭环）**：`20270102-git-graph-full-workflow` — **完整 Git 写工作流闭环**（Stash 节点与全套操作、Tag 管理、Revert / Amend / Detached Checkout / Merge Commit / Rename & Push Branch / Rebase / Reset / `--force-with-lease` / 冲突 `Continue` 与多 Remote）。
  - **Stage 3（后续阶段独立 Flow 闭环）**：`20270102-git-graph-collab-and-mobile` — **Conflua Worktree/聊天协同联动 + 移动端（`<= 720px`）只读 Git Graph**。
- **核心约束**：
  - 延续纯 Rust（`crates/conflua-workspace` + `crates/conflua-http`）+ Vue 3 原生自研 + 复用现有 Monaco `WorkspaceDiffView.vue` / `WorkspaceMonacoEditor.vue` 架构，所有新增接口 100% 向后兼容既有契约；
  - 严守房间白名单多根沙箱、`GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、防 ref/参数/路径注入与 2 MiB / 512 KiB / 二进制守卫；
  - 保持移动端工作区（`MobileWorkspaceBrowser.vue` / `MobileWorkspaceViewer.vue`）零改动、零回归；
  - 交付前必须经独立 `验收审查` 核验真实 diff、全仓质量门禁，并基于隔离后端 + Vite 前端开发服务器 + **Chrome DevTools MCP** 完成真实浏览器端到端集成测试。

## Scope / 范围

- **本阶段（Stage 1）纳入范围**：
  1. **后端只读 API 增强与新增（`S1T1`）**：
     - 增强 `GET /api/room/{room_id}/workspace/git/log`：支持多分支筛选（`branches` 逗号分隔，兼容旧 `branch`）、排序模式（`order=topo|date|author-date`）、`first_parent`、作者筛选（`author`）与路径/单文件历史（`path`，自动 `--follow`）；
     - 增强 `GET /api/room/{room_id}/workspace/git/commits/{sha}` 与 `/diff`：新增可选 `parent_index` 支持 Merge Commit 多父对比，响应补齐 `parentIndex` 与 `parentSha`；
     - 新增 `GET /api/room/{room_id}/workspace/git/commits/{sha}/file`：读取指定历史提交下的单文件只读快照；
     - 新增 `GET /api/room/{room_id}/workspace/git/compare` 与 `/compare/diff`：支持任意两 Commit（`base` 与 `head`）及「Commit 与当前工作区 `head=WORKING`」之间的变更汇总与单文件双侧 Diff。
  2. **前端底座与状态机升级（`S1T2`）**：
     - 扩展 `workspaceFilesApi.ts` 强类型与运行时契约守卫；
     - 扩展 `gitGraphLayout.ts` 支持 Uncommitted Changes 置顶虚线泳道布局，新增变更文件树形目录构建纯函数（自动折叠单子目录路径链）；
     - 升级 `useWorkspaceGitGraph.ts` 支持多分支、排序、`firstParent`、作者/路径筛选、单文件历史模式、Merge `parentIndex` 切换、双 Commit / 工作区 Compare 状态机与请求防竞态；
     - 扩展 `useWorkspaceMultiRoot.ts` 支持 `commit-file`（历史文件快照）与 `commit-compare-diff`（双提交对比 Diff）Tab，以及 `openGitGraphForPath(rootId, path)` 跨组件联动。
  3. **前端交互与界面升级（`S1T3`）**：
     - **Uncommitted Changes 置顶行**：当当前 Root 有未提交变更时在 `HEAD` 上方显示虚线泳道行，点击在详情区查看全部未提交文件并可进 Diff；
     - **任意双 Commit 对比 UI**：支持 `Ctrl/Cmd + 点击` 与右键「选择用于对比 / 与所选提交对比」（含提交 ↔ 未提交变更），详情面板进入 Compare 模式（支持方向互换与打开 `commit-compare-diff` Tab）；
     - **工具栏筛选与导航升级**：可搜索多选分支 Popover、一键定位 `HEAD`、排序切换（`Topo / Date / Author Date`）、`First Parent` 开关、可展开高级筛选条（Author / Path，支持单文件历史提示条一键清除）；
     - **列表与详情交互升级**：滚动触底自动加载更多、键盘 `↑ / ↓` 切换 Commit、`Esc` 退出对比/关闭详情；详情面板支持**拖拽调尺寸**与**底部 / 右侧分栏布局切换**（本地持久化）；变更文件支持**树形目录 / 扁平列表**切换与文件名过滤；Merge Commit 显示 Parent 切换标签；Commit 详情文件右键菜单支持打开 Diff、查看该提交文件快照（`commit-file` Tab）、查看当前工作区文件、查看此文件历史与复制相对路径；
     - **左侧文件树 & 变更列表联动**：在文件右键菜单增加「查看文件历史」直达 Git Graph 单文件历史视图。
  4. **独立验收与 Chrome DevTools 集成测试（`S1T4`）**：全仓质量门禁、真实 diff 审查、隔离 `conflua-server` + Vite dev server + Chrome DevTools 实测验证与 `docs/verification/20270102-git-graph-explore-and-compare.md` 归档，通过后本地提交。
- **本阶段明确不纳入边界**：
  - Stash / Tag / Revert / Amend / Rebase / Reset / `--force-with-lease` / 冲突 Continue / 多 Remote 等写操作增强（归属 Stage 2）；
  - Worktree 频道跳转/创建与聊天引用联动、移动端只读 Git Graph（归属 Stage 3）。

## Acceptance criteria / 验收标准

- **A01（后端扩展与新增只读接口 + 安全护栏）**：`git/log`（`branches` / `order` / `first_parent` / `author` / `path`）、`commits/{sha}` & `/diff`（`parent_index`）、`commits/{sha}/file`、`git/compare` & `/compare/diff`（含 `head=WORKING`）全部落地并 100% 兼容既有接口；严格拦截非法 ref/SHA、超长/超量参数、`..` 与 `.git` 路径及越界 `parent_index`；通过 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace --locked`。
- **A02（前端 API 契约、泳道与文件树模型、状态机单测）**：`workspaceFilesApi.ts` 补齐所有新增/扩展接口的强类型与守卫；`gitGraphLayout.ts` 正确输出 Uncommitted Changes 虚线行几何与普通行无缝衔接；文件树纯函数正确折叠单目录链并保持排序稳定；`useWorkspaceGitGraph.ts` 隔离多分支/排序/筛选/对比/多父切换竞态；Vitest 单测全绿。
- **A03（Uncommitted 置顶行、多维筛选与双提交对比交互）**：桌面端 `WorkspaceGitGraphView.vue` 在有未提交改动时置顶渲染 `Uncommitted Changes (N)` 虚线行并可查看未提交文件详情；工具栏多选分支、排序、`first-parent`、Author/Path 筛选、一键定位 `HEAD`、键盘 `↑/↓`、`Esc` 与触底自动加载工作正常；支持 `Ctrl/Cmd + 点击` 与右键进入双 Commit（及 Commit ↔ Working）对比并在独立 `commit-compare-diff` Tab 复用 Monaco `WorkspaceDiffView.vue` 正常展示。
- **A04（可调分栏详情、树形文件视图、多父 Diff、历史快照与单文件历史）**：详情面板可拖拽调高/调宽并支持底部/右侧切换；变更文件支持树形目录与扁平列表切换及文件名即时搜索；Merge Commit 可切换 Parent 1 / Parent 2 并正确刷新差异与 Diff；详情文件右键可打开只读历史快照 Tab（`commit-file`）及跳转单文件历史；左侧文件树与变更列表文件右键「查看文件历史」可直达单文件历史图谱；浅/深色主题与中英 `vue-i18n` 完整对齐且零遗漏键，移动端组件零回归。
- **A05（全仓质量门禁 + Chrome DevTools 浏览器端到端集成验证）**：全仓 `make check`（Rust/Web/Python）与 `make test` 全绿；在隔离 `conflua-server` + Vite 前端开发服务器环境下，经 Chrome DevTools MCP 真实浏览器走通图谱加载、Uncommitted 行、多分支/筛选/定位 HEAD、双 Commit 对比与 Diff Tab、Merge 多父切换、树形详情与历史快照 Tab、文件树右键进入单文件历史，控制台零未捕获错误、网络零 5xx 报错。

## Workload and decomposition / 工作量与拆分

- Stage 1 按后端、前端底座、前端界面与独立验收拆分为 4 个原子子任务（`S1T1`–`S1T4`）：
  - **并行波次 1**：`S1T1`（后端 API，`后端开发`）与 `S1T2`（前端 API 契约 + 泳道/文件树模型 + 状态机，`前端开发`）零文件重叠并行推进；
  - **串行波次 2**：`S1T3`（前端界面与全量组件集成，`前端开发`，依赖 `S1T2`）；
  - **合流验收波次 3**：`S1T4`（真实 diff 审查 + 全仓门禁 + Chrome DevTools 浏览器端到端集成测试，`验收审查`，依赖 `S1T1`、`S1T3`）。

## Questions and decisions / 未决问题与决定

- **D01（多阶段总规划）**：按 Stage 1（浏览/筛选/对比/树形详情/单文件历史）→ Stage 2（Stash/Tag/Revert/Amend/Branch/Rebase/Reset/Continue/多 Remote 完整工作流）→ Stage 3（Conflua Worktree & 聊天联动 + 移动端只读 Git Graph）逐阶段独立 Flow 闭环并按阶段提交（来源：频道 `0SQDP1MM804VP` 消息 `#6`、`#7`）。
- **D02（Chrome DevTools 隔离集成测试方式）**：严禁干扰宿主 9081 线上 Conflua 进程与生产库；每阶段验收均启动独立端口的隔离 `conflua-server`（临时 SQLite 与测试 Git 仓库）+ Vite dev server（指向隔离后端），通过 Chrome DevTools MCP 执行真实浏览器端到端测试后清理临时进程。

## Risks and review / 风险与审查记录

- **风险 1（前后端契约漂移）**：`S1T1` 与 `S1T2` 并行实施，必须在总计划中严格锁定查询参数、camelCase 响应体与错误码，且保留旧参数向后兼容。
- **风险 2（`git log --follow` 边界）**：`--follow` 仅对单文件重命名追踪生效，且与目录路径混用或特殊路径时需确保退出码与分页稳定；后端必须在单测中覆盖重命名文件历史与目录筛选。
- **用户授权来源**：频道 `0SQDP1MM804VP` 消息 `#6`（多阶段按理解推进、每阶段 Flow 意图与计划、自主拉起 agy 成员开发与验收、Chrome DevTools + 前端开发服务器集成测试）与消息 `#7`（每阶段验收通过后允许本地提交；不自动 `git push`）。
