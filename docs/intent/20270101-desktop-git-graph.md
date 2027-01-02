# Intent / 意图：desktop-git-graph

最后修改时间: 2027-01-01 22:30:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：用户在 Conflua PC 桌面端右侧文件工作台（`WorkspaceEditorStage.vue`）浏览多根仓库（主仓与各 Worktree 频道目录）和未提交变更时，缺少内置的提交历史图谱与历史 Commit Diff 审阅能力，需要频繁切出到外部 IDE 或命令行。
- **目标**：分两阶段为 Conflua **PC 桌面端（> 720px）**构建原生内置 Git Graph：
  - **第一阶段（本轮优先闭环）**：纯只读 Git Graph 查看能力——在 `WorkspaceEditorStage.vue` 顶部 50px `.ws-tab-bar` 最右侧提供常驻入口，以独立 `Git Graph` Tab 打开，支持多根（主仓/Worktree）切换、分支/远端/关键词筛选、增量分页加载、纯 TS SVG 泳道图渲染、Commit 详情面板与复用现有 `WorkspaceDiffView.vue`（Monaco `DiffEditor`）的历史文件 Diff 审阅。
  - **第二阶段（阶段一闭环后再推进）**：常规且克制的 Git 写操作（Fetch/Pull/Push、轻量暂存/取消暂存/提交/放弃未提交改动、右键克制分支/合并/拣选菜单与冲突兜底）。
- **核心约束**：
  - 纯 **Vue 3 原生自研**（对标 VS Code Git Graph 交互与布局，不引入黑盒 Web Component）。
  - 后端基于现有纯 Rust 架构（`crates/conflua-workspace` + `crates/conflua-http`），严守房间白名单多根沙箱、`GIT_OPTIONAL_LOCKS=0`、防 ref/参数注入与双侧内容/二进制/截断守卫。
  - 仅覆盖 PC 桌面端（`> 720px`），保持现有移动端文件/变更查看零回归。

## Scope / 范围

- **第一阶段纳入范围**：
  1. 后端 4 个纯 `GET` 只读接口：`git/refs`、`git/log`、`git/commits/{sha}`、`git/commits/{sha}/diff` 及单元/HTTP 集成测试。
  2. 前端 API 强类型与契约守卫、纯 TS DAG SVG 泳道布局引擎（支持增量分页续算）及多根/筛选/分页/取消防竞态 composable，配套 Vitest 单元测试。
  3. 桌面端 `WorkspaceEditorStage.vue` 顶栏常驻 Git Graph 图标按钮与独立 `Git Graph` Tab 视图（工具栏 + 5 列高密度表 + 浅深色主题 + 中英 `vue-i18n`）。
  4. Commit 详情面板（元数据、Parent 跳转、变更文件清单与统计）及历史文件独立 Commit Diff Tab（复用现有 `WorkspaceDiffView.vue`）。
- **第二阶段纳入范围（阶段一验收闭环后推进）**：
  1. 后端受控 Git 写执行器（按根/公共 `.git` 串行写锁 + 非交互执行 + 防注入）、扩展状态字段（`staged/unstaged/conflicted`、`upstream`、`ahead/behind`、`inProgressOp`、`busyAgents`）与远端同步接口（`fetch`、`pull` 默认 `--ff-only` 或显式常规 merge、`push` 禁止 `--force` 且支持首次 `-u`）。
  2. Git Graph 顶栏远端同步 UI（`Fetch / Pull / Push`、`↓N / ↑M` 徽标、忙碌 Agent 弹窗二次确认、错误原文透传与自动刷新）。
  3. 左侧变更视图轻量暂存与提交闭环（后端 `stage / unstage / discard / commit`；PC 桌面端 `WorkspaceChangesList.vue` 分组暂存、取消暂存、放弃未提交改动强二次确认与提交联动刷新 `Git Graph`）。
  4. Git Graph 右键克制菜单与冲突兜底（后端 `checkout`、`branches` 创建、安全删除 `-d`、`merge`、`cherry-pick`、`abort`；前端 `reka-ui` `ContextMenu` 与二次确认弹窗、冲突顶部横幅含冲突文件清单 + 一键 `Abort` + 一键「在外部 IDE 打开解决」）。
- **第三阶段纳入范围（待排期，本期不立即实施，已提前拆解建单）**：
  1. 移动端（`<= 720px`，PWA 与 Capacitor Android）工作区只读 Git 历史入口、多根 `AppSheet` 与下拉刷新复用、分支筛选抽屉及触控友好泳道提交列表（`P3-T1`）。
  2. 移动端 Commit 详情抽屉（元信息、Parent 跳转、变更文件清单）与全屏只读 Inline Diff（复用 `WorkspaceDiffView.vue` `mobile=true` 与 `mobileBack.ts` 返回栈）（`P3-T2`）。
- **本轮明确不纳入边界**：
  - 移动端 Git 写操作（阶段三亦保持纯只读，移动端写操作不在当前三阶段规划内）；第一、二阶段实施期间严格保证现有 `MobileWorkspaceBrowser` / `MobileWorkspaceViewer` 零回归。
  - 长期克制红线（永不做）：`push --force` / `--force-with-lease`、`reset --hard`、交互式 `rebase`、逐行 Stage Hunk、内置三路冲突编辑器、交互式 SSH/HTTPS 输密弹窗、强制删分支 `branch -D`。

## Acceptance criteria / 验收标准

- **A01（后端只读 API 与安全守卫）**：`crates/conflua-workspace` 与 `crates/conflua-http` 提供 `GET /api/room/{room_id}/workspace/git/{refs,log,commits/{sha},commits/{sha}/diff}`，覆盖多根解析、未提交/空仓（unborn）、根提交、Merge 提交（首父 diff）、重命名、二进制与超大截断；拦截跨房间/非法 `root_id`、非法 `sha`/`branch` 注入（如 `-flag`/`..`/`@{`）、`.git` 路径与路径穿越；全部带 `GIT_OPTIONAL_LOCKS=0` 与超时护栏；通过 `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace --locked`。
- **A02（前端 API 契约与 SVG 泳道引擎）**：`workspaceFilesApi.ts` 补齐 4 个只读 GET 函数的强类型与运行时契约守卫（支持远端 peer proxy 自动路由）；纯 TS 泳道引擎正确计算节点列、轨道色、贯穿线、分叉/合流贝塞尔曲线、HEAD 空心圆与 Merge 区分，且分页追加增量续算不抖动既有行；composable 严格隔离房间/根/筛选切换竞态并正确取消在途请求；全部 Vitest 单测通过。
- **A03（顶栏常驻入口与 Git Graph 独立 Tab）**：桌面端 `WorkspaceEditorStage.vue` 顶部 50px `.ws-tab-bar` 最右侧常驻 Git Graph 图标按钮（空态也可见；存在活动 Tab 时与 Tab 动作区以竖向细分隔线区分），点击打开/激活独立 `Git Graph` Tab；工具栏支持多根 Repo 切换、Branches 筛选、显示远程分支开关、关键词/SHA 搜索、刷新；5 列高密度表（`Graph` | `Description` 含本地/远端/Tag 彩色徽标 | `Date` | `Author` | `Commit` 短 SHA 一键复制）与增量「加载更多」工作正常，浅/深色主题与中英 `vue-i18n` 完整对齐且零遗漏键。
- **A04（Commit 详情面板与历史文件 Monaco Diff 闭环）**：点选 Commit 行展示完整详情、Parent SHA 点击跳转定位、变更文件清单（状态与增删行数）；点选变更文件以独立 Commit Diff Tab 打开并直接复用现有 `WorkspaceDiffView.vue`（侧并排/行内切换、变更块上下跳转、二进制/截断守卫、根提交与删除文件提示正确）；移动端工作区组件零回归；全仓 `make check` 与 `make test` 绿灯。
- **A05（后端受控 Git 写执行器与远端同步）**：`git/changes` 与 `git/refs` 增量补齐 `staged/unstaged/conflicted`、`upstream`、`ahead/behind`、`inProgressOp`、`busyAgents` 且保持向后兼容；按仓库根串行写锁防 `.git/index.lock` 并发竞争；`POST git/{fetch,pull,push}` 严禁 `--force`，支持 `--ff-only` / 显式常规 merge / 首次 `-u`，`GIT_TERMINAL_PROMPT=0` 且错误原文透传，全部经本地 bare remote 单元与 HTTP 集成测试验证。
- **A06（工具栏远端同步 UI 与忙碌 Agent 护栏）**：Git Graph 顶栏展示 `Fetch / Pull / Push` 与 `↓N / ↑M` 徽标；目标 Worktree/主仓所属活跃频道存在忙碌 Agent 时执行任何写操作前均弹出二次确认；分叉 pull 给出显式常规 merge 确认，push 无 upstream 支持首次 `-u`，错误原文可查，成功后自动刷新图谱与左侧变更。
- **A07（左侧变更视图轻量暂存与提交闭环）**：后端补齐 `stage / unstage / discard / commit`（严禁 `reset --hard`，`discard` 仅针对显式白名单路径）；PC 桌面端 `WorkspaceChangesList.vue` 分组展示 `Conflicted / Staged / Changes`，支持按文件与全量暂存/取消暂存、放弃未提交改动强二次确认与 Commit Message 提交并同步刷新 `Git Graph`；移动端保持只读零回归。
- **A08（Git Graph 右键克制菜单与冲突兜底）**：后端补齐 `checkout`、`branches`（创建）、`branch/delete`（仅 `-d` 禁止 `-D`）、`merge`、`cherry-pick`、`abort`；前端基于 `reka-ui` `ContextMenu` 实现提交行/分支徽标右键菜单与二次确认；遇冲突顶部显示冲突横幅（冲突文件清单 + 一键 `Abort` + 一键「在外部 IDE 打开解决」）；第二阶段全仓 `make check` 与 `make test` 绿灯。
- **A09（阶段三·移动端只读 Git 历史入口与触控列表，待排期）**：`MobileWorkspaceBrowser.vue` 支持 `files | changes | history` 只读切换，复用多根 `AppSheet` 与下拉刷新；`MobileGitGraphList.vue` 提供分支 `AppSheet` 筛选、远程分支开关、关键词/SHA 搜索、触控行高 `>= 48px` 两行卡片与窄泳道 SVG 及增量「加载更多」，零写操作且保持现有移动端文件/变更零回归。
- **A10（阶段三·移动端 Commit 详情抽屉与历史文件全屏 Inline Diff，待排期）**：`MobileGitCommitSheet.vue` 展示元信息、完整消息、Parent 跳转与变更文件清单；`MobileWorkspaceViewer.vue` 支持 `commit-diff` 全屏只读 Inline Diff（复用 `WorkspaceDiffView.vue` `mobile=true`），完整接入 `mobileBack.ts` 逐层返回栈并通过全部移动端子测。

## Workload and decomposition / 工作量与拆分

- 全量按三阶段拆分为 10 个独立可验收、独立可提交的原子任务：
  - **第一阶段（`T1`，PC 桌面端只读查看，优先闭环）**：`P1-T1`（`T2`）、`P1-T2`（`T3`）、`P1-T3`（`T4`）、`P1-T4`（`T5`）。
  - **第二阶段（`T6`，PC 桌面端克制写操作，阶段一闭环后启动）**：`P2-T1`（`T7`）、`P2-T2`（`T8`）、`P2-T3`（`T9`）、`P2-T4`（`T10`）。
  - **第三阶段（`T11`，移动端只读 Git Graph 与历史 Diff，暂不立即实施，已提前拆解建单）**：`P3-T1`（`T12`）、`P3-T2`（`T13`）。
- 每个原子任务完成后统一交由 `验收审查` 核验真实 diff 与质量门禁，通过后再进入提交与下游推进。

## Questions and decisions / 未决问题与决定

- **D01（端覆盖与路由）**：已拍板仅聚焦 PC 桌面端（`> 720px`），保持移动端零回归（来源：频道 `0SQ65RWXM070M` 消息 `#1`）。
- **D02（技术路线）**：已拍板纯 Vue 3 原生自研 + 现有 Rust 后端 + 复用 `WorkspaceDiffView.vue`（Monaco `DiffEditor`）（来源：频道 `0SQ65RWXM070M` 消息 `#1`）。
- **D03（入口位置）**：已拍板放在 `WorkspaceEditorStage.vue` 顶部 50px `.ws-tab-bar` 最右侧常驻图标按钮，空态也可见，有 Tab 时与动作区以竖向细分隔线区分，打开独立 `Git Graph` Tab（来源：频道 `0SQ65RWXM070M` 消息 `#1`）。
- **D04（提交授权确认）**：每完成一个原子任务且经 `验收审查` 通过后需独立提交；主责需向用户确认是否授予本分支 `conflua/git-graph` 阶段一任务验收后持续提交授权（仅本地 `git commit`，不自动 `push`）。

## Risks and review / 风险与审查记录

- **风险 1（前后端契约漂移）**：`P1-T1` 与 `P1-T2` 并行实施，必须在总计划中冻结 4 个 GET 接口的 URL、查询参数、JSON 字段（camelCase）与错误码，双方严格对照实现。
- **风险 2（大仓库与特殊提交形态）**：需显式处理空仓（unborn HEAD）、游离 HEAD（detached）、根提交无父、Merge 提交（使用 `--root -m --first-parent`）、重命名路径、二进制/超大文件与分页边界，防止 502 或空白 diff。
- **用户授权来源**：频道 `0SQ65RWXM070M` 消息 `#1`（基线 `develop` `d571d62c`，Worktree `D:/SourceCodes/mywork/conflua-git-graph`，分支 `conflua/git-graph`）。
