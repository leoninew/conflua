# Intent / 变更意图：20270102-git-graph-collab-and-mobile

最后修改时间: 2027-01-02 17:39:00

## Review status / 审查状态

Accepted

## Background and goal / 背景与目标

前两阶段已完整交付对标 VS Code Git Graph 核心能力的桌面端探索/对比（Stage 1，`d9ffafbf`）与完整工作流（Stage 2，`86e3bdfd`）。Stage 3 是本轮多阶段能力增强的收官阶段，聚焦 **Conflua 差异化协作协同** 与 **移动端（`<= 720px`，PWA 与 Capacitor Android）纯只读 Git Graph 补齐**：

1. **Conflua Worktree 频道与聊天协作深度联动（桌面端）**：
   - 解决多 Worktree 频道并行开发时“不知道某个本地分支已被哪个 Worktree 频道检出/占用”的痛点，在图谱与分支引用上直观呈现 Worktree 占用徽标与来源说明；
   - 支持直接从图谱分支右键「切换到 Worktree 频道」或「在 Git Graph 中查看此 Worktree」，以及从任意分支或提交右键一键打开已预填 `useWorktree=true` 与 `baseBranch` 的新建频道弹窗（复用既有 `ChannelCreateDialog`）；
   - 支持在提交右键菜单与提交详情头部一键「引用提交到聊天」，直接将结构化短 SHA + 提交主题插入频道输入框，打通代码历史审查与人机/团队讨论。
2. **移动端（`<= 720px`）纯只读 Git Graph（补齐原 P3 规划并承接 Stage 1 成果）**：
   - 在 `MobileWorkspaceBrowser.vue` 新增纯只读 `history` 视图模式，复用多根 `AppSheet` 选择器与 `usePullToRefresh` 下拉刷新；
   - 新建触控友好的 `MobileGitGraphList.vue`（每行 `>= 48px` 热区、窄轨道 SVG 泳道、分组分支 `AppSheet` 筛选、显示远程分支开关、关键词/SHA 搜索、增量加载更多）与 `MobileGitCommitSheet.vue`（提交元信息、SHA 一键复制、Parent 跳转、Merge 多父切换、树/列表变更文件）；
   - 扩展 `MobileWorkspaceViewer.vue` 与 `RoomPage.vue` 支持 `commit-diff` 全屏只读 Inline Diff，并完整接入 `mobileBack.ts` 逐层返回栈（全屏 Diff → Commit 详情 Sheet → 历史列表 → 浏览器/频道导航）。

## Scope / 范围与边界

### In Scope（本次纳入）

- **后端（`crates/conflua-workspace`、`crates/conflua-http`）**：
  - 为 `GET /workspace/git/refs`、`GET /workspace/git/log` 与 `GET /workspace/git/commits/{sha}` 中的本地分支引用（`WorkspaceGitRefItem` 与 `WorkspaceGitCommitRef`）注入可选只读元数据 `checkedOutWorktree`（含 `rootId`、`channelId`、`channelName`、`label`、`isMain`、`isCurrentRoot`）；
  - 实时结合 `git worktree list --porcelain` 与房间当前活跃 `roots` 列表（经 `normalize_workspace_identity` 路径归一匹配），支持主仓根、Conflua 活跃 Worktree 频道根及外部 linked worktree，且零新增 HTTP 写端点、零破坏既有 JSON 契约。
- **前端桌面端协同（`web/src/services/`、`web/src/domains/channel/`、`web/src/domains/room/`、`web/src/domains/workspace/`）**：
  - 扩展 `workspaceFilesApi.ts` 类型与 `ensureContract` 运行时守卫以支持可选 `checkedOutWorktree`；
  - `ChannelCreateDialog.vue`、`useChannelMutations.ts`、`RoomDialogsHost.vue` 支持可选 `prefill`（`useWorktree`、`baseBranch`、`worktreeName`），且在 `unknown` 挂起恢复态或直聊房间下安全忽略；
  - `WorkspaceGitGraphView.vue`、`WorkspaceGitCommitDetail.vue`、`WorkspaceEditorStage.vue`、`RoomPage.vue`、`workspaceContextMenu.ts` 支持：
    - 本地分支 Worktree 占用徽标与 Tooltip；
    - 本地分支右键「切换到 Worktree 频道」与「在 Git Graph 中查看此 Worktree」；
    - 分支（本地/远端）与提交右键「基于此分支/提交创建 Worktree 频道...」（非直聊房间可见）；
    - 提交右键与提交详情头「引用提交到聊天」（非归档频道可见）。
- **前端移动端只读 Git Graph（`web/src/domains/workspace/`、`web/src/domains/room/RoomPage.vue`）**：
  - `MobileWorkspaceBrowser.vue` 扩展 `files | changes | history` 模式，复用多根 `AppSheet` 与 `usePullToRefresh`；
  - 新建 `MobileGitGraphList.vue` 与 `MobileGitCommitSheet.vue`；
  - 扩展 `MobileWorkspaceViewer.vue` 支持 `viewKind: "commit-diff"`（复用 `WorkspaceDiffView.vue` `mobile=true` Inline Diff、hunk 导航、自动换行、二进制/截断守卫）；
  - 完整接入 `mobileBack.ts` 逐层返回栈，确保全屏 `commit-diff` 关闭后自然回到打开中的 `MobileGitCommitSheet`。
- **i18n 与测试**：补齐 `zh-CN` / `en` 双语键（所有字面 `@` 遵循 `{'@'}` 转义）、Rust 单元与 HTTP 集成测试、Vitest 单元/组件测试，以及桌面（`1440×900`）+ 移动（`390×844`）双视口 Chrome DevTools 浏览器端到端验收。

### Out of Scope（明确排除）

- 移动端任何 Git 写操作（Commit / Checkout / Merge / Stash / Tag / Reset / Rebase / Push / Pull 等严禁出现在移动端 UI）；
- 新增或修改后端频道/Worktree 创建 HTTP API（直接复用既有 `POST /rooms/{room_id}/channels` 及 `baseBranch` 支持任意 commit-ish 的能力）；
- 修改生产宿主实例（端口 `9081`）或未授权 `git push`。

## Acceptance criteria / 验收标准

- **A01（后端 Worktree 占用元数据与兼容性）**：`GET /workspace/git/refs`、`GET /workspace/git/log`、`GET /workspace/git/commits/{sha}` 为已检出在主仓、Conflua 活跃 Worktree 频道或外部 linked worktree 中的本地分支准确返回 `checkedOutWorktree`（含 `rootId` / `channelId` / `channelName` / `label` / `isMain` / `isCurrentRoot`）；未检出分支、远程分支与 Tag 省略该字段；不泄露外部 worktree 绝对主机路径；全量既有 Rust 与 HTTP 测试零回归。
- **A02（桌面端 Worktree 频道协同闭环）**：在含活跃 Worktree 频道的项目中打开桌面端 Git Graph（`1440×900`），被其他 Worktree 频道占用的本地分支展示清晰 Worktree 徽标与提示；右键可一键「切换到 Worktree 频道」（切至目标频道对话区）或「在 Git Graph 中查看此 Worktree」（切换图谱根）；在任意分支或提交右键点击「基于此分支/提交创建 Worktree 频道...」正确弹出 `ChannelCreateDialog` 并预勾选 Worktree 与预填 `baseBranch`（且不破坏直聊房间的隐藏守卫与普通新建频道流程）。
- **A03（桌面端引用 Commit 到聊天闭环）**：非归档频道下，桌面端提交右键菜单与 `WorkspaceGitCommitDetail` 头部均提供「引用提交到聊天」入口，点击后自动切回聊天视图并将结构化提交引用（`` `<shortSha>` <subject> ``）插入聊天输入框并聚焦；归档频道下自动隐藏/禁用。
- **A04（移动端纯只读 Git Graph 与 Inline Commit Diff）**：在移动视口（`390×844`）进入项目房间「文件」页签，顶部工具栏提供只读 Git 历史模式切换；`MobileGitGraphList` 正确渲染 `>= 48px` 触控行与窄轨道 SVG 泳道、支持分支分组 `AppSheet` 筛选/远程开关/搜索/加载更多/多根切换与下拉刷新；点击 Commit 打开 `MobileGitCommitSheet`（可复制 SHA、点击 Parent 跳转、Merge 多父切换、树/列表切换查看变更文件）；点击变更文件打开全屏 `MobileWorkspaceViewer`（`commit-diff` Inline 模式 + hunk 跳转 + 自动换行）；按返回逐层退出（全屏 `commit-diff` → `MobileGitCommitSheet` → 历史列表），全程零任何写操作按钮或写请求。
- **A05（全仓质量门禁与双视口浏览器 E2E）**：`git diff --check`、Rust（`fmt`/`clippy`/`test`）、Web（`typecheck`/`lint`/`format`/`test`）、Python（`mypy`/`ruff`/`pytest`）全绿；在独立隔离后端 + Vite 开发服务器 + Chrome DevTools MCP 下完成桌面（`1440×900`）与移动（`390×844`）双视口端到端实测，Console 0 非预期错误、Network 0 个 5xx、双语无裸键，测试后彻底清理隔离进程与临时目录，宿主端口 `9081` 全程零干扰。

## Decomposition / 是否需要拆分

需要拆分为 4 个子任务（`S3T1`–`S3T4`，对应频道任务 `T12`–`T15`，挂在父任务 `T11` 下）：

- `S3T1`（`T12`，后端开发）：后端 Git 引用 Worktree 分支占用元数据增强；
- `S3T2`（`T13`，前端开发，与 `S3T1` 并行）：前端 API 契约扩展 + 桌面端 Worktree 频道协同与引用 Commit 到聊天；
- `S3T3`（`T14`，前端开发，依赖 `T13`）：移动端（`<= 720px`）纯只读 Git Graph 与全屏 Inline Commit Diff；
- `S3T4`（`T15`，验收审查，依赖 `T12`、`T14`）：独立 Diff 审查、全仓质量门禁与桌面/移动双视口 Chrome DevTools E2E 验收及验证报告归档。
