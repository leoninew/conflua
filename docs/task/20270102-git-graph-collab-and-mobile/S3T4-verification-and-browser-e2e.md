# Task / 子任务 S3T4：verification-and-browser-e2e

最后修改时间: 2027-01-02 18:14:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-collab-and-mobile.md](../../intent/20270102-git-graph-collab-and-mobile.md)
  - 总计划：[20270102-git-graph-collab-and-mobile.md](../../plan/20270102-git-graph-collab-and-mobile.md)（频道任务 `T15` / `0SQEQ8T34042N`，父任务 `T11`，依赖 `T12`、`T14`）
- **交付目标与验收**：完成 `A01`–`A05` 全量独立审查、全仓多语言门禁检查，以及基于隔离 `conflua-server` + Vite 开发服务器 + Chrome DevTools MCP 的**桌面端（`1440×900`）+ 移动端（`390×844`）双视口浏览器端到端实测**；确认无阻塞缺陷后归档 `docs/verification/20270102-git-graph-collab-and-mobile.md` 并同步更新总计划审查记录（严禁执行 `git commit`）。
- **核验清单**：
  1. **真实 Diff 审查与红线核验**：
     - 核对 `crates/` 与 `web/` 全部真实 diff，确认 `checkedOutWorktree` 契约前后端 100% 对齐且不泄露外部主机绝对路径；
     - 确认移动端新增/修改组件（`MobileWorkspaceBrowser.vue`、`MobileGitGraphList.vue`、`MobileGitCommitSheet.vue`、`MobileWorkspaceViewer.vue`）严守纯只读红线，零任何 `postWorkspaceGit*` 写接口引用；
     - 确认 `ChannelCreateDialog.vue` 预填在直聊房间、`unknown` 恢复态与普通无 prefill 创建下零回归。
  2. **全仓多语言质量门禁**：
     - `git diff --check`
     - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
     - Web：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
     - Python：`mypy`、`ruff check`、`ruff format --check`、`pytest`
  3. **隔离环境双视口 Chrome DevTools MCP 端到端实测（严禁触碰宿主端口 `9081`）**：
     - 启动隔离 `conflua-server`（独立端口如 `19081` + 临时 SQLite/data 目录）与 Vite 开发服务器（`19080`），构建含主仓 + 多个提交（含 Merge Commit 与文件重命名）+ 至少 1 个 Conflua Worktree 频道的真实测试项目房间；
     - **桌面端实测（`1440×900`）**：
       - 打开 Git Graph，验证 Worktree 频道占用的本地分支展示 `ws-gg-worktree-badge` 与正确 Tooltip；
       - 验证右键「在 Git Graph 中查看此 Worktree」切换图谱根，再切回主仓并验证右键「切换到 Worktree 频道」跳转至目标 Worktree 频道对话区；
       - 验证在分支右键与提交右键点击「基于此分支/提交创建 Worktree 频道...」，弹出 `ChannelCreateDialog` 已预勾选 Worktree 并预填 `baseBranch`，实际提交创建出新 Worktree 频道并验证该分支出现新 Worktree 占用徽标；
       - 验证在提交右键菜单与 `WorkspaceGitCommitDetail` 头部点击「引用提交到聊天」，自动切回聊天视图并将 `` `<shortSha>` <subject> `` 插入输入框。
     - **移动端实测（`390×844`，Chrome DevTools `emulate` / `resize_page`）**：
       - 进入房间「文件」页签，点击 `history` 切换按钮加载 `MobileGitGraphList`；
       - 验证触控行高度 `>= 48px`、窄轨道 SVG 泳道无挤压溢出、分组分支 `AppSheet` 筛选、远程分支开关、搜索过滤与多根 `AppSheet` 切换；
       - 点击 Merge Commit 打开 `MobileGitCommitSheet`：验证复制 SHA、`Parent 1 / Parent 2` 切换、树/列表切换与 Parent 跳转；
       - 点击变更文件打开全屏 `MobileWorkspaceViewer`（`commit-diff` Inline 模式），验证 `<parentShortSha> → <commitShortSha>` 副标题、hunk 跳转与自动换行；
       - 点击返回按钮（或触发 `mobileBack` 返回）验证逐层退出：全屏 `commit-diff` → 自动还原 `MobileGitCommitSheet` → 返回 `MobileGitGraphList`；
       - 确认移动端界面全程零写操作按钮与零写接口请求。
     - 核验 Console **0 非预期错误**、Network **0 个 5xx**、双语无裸键；测试完毕彻底关闭 `19081`/`19080` 进程与删除临时目录，核验宿主 `9081` 完好无干扰。
  4. **归档产出**：
     - 全部通过时使用 `create_document.py verification 20270102-git-graph-collab-and-mobile` 创建并填写 `docs/verification/20270102-git-graph-collab-and-mobile.md`（状态 `Accepted`），同步更新总计划与本任务书证据，并置 `T15` 为 `done`；
     - 若发现缺陷，列出精确文件/行号/复现步骤与预期，将 `T15` 置 `blocked` 并回报 `@产品`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `86e3bdfd`）
- 实际变更与偏差：
  - 新增并归档独立验证报告：[docs/verification/20270102-git-graph-collab-and-mobile.md](../../verification/20270102-git-graph-collab-and-mobile.md)（审查状态 `Accepted`），同步更新本任务书与总计划审查记录；未改动任何业务代码，未执行 `git commit`。
  - 真实 Diff、安全与移动端只读红线、全仓多语言门禁及双视口 Chrome DevTools E2E 一次全通，零阻塞/中危缺陷。
- 检查结果：
  - `git diff --check`：通过；移动端 `Mobile*.vue` 100% 纯只读零 `postWorkspaceGit*` 调用；后端 `checkedOutWorktree` 经词法 + `canonicalize` 双路径归一，外部 worktree 仅返回 basename 不泄露绝对路径；`ChannelCreateDialog` 预填在直聊/`unknown`/无 prefill 场景零回归。
  - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 通过（42 suites：**580 passed / 0 failed / 4 ignored**）。
  - Web：`pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` 全绿（**247 files / 1665 tests passed**）。
  - Python：`mypy`、`ruff check .`、`ruff format --check .`、`pytest tests/unit/packaging scripts/test_agent.py` 全绿（**217 passed, 2 skipped**）。
  - Chrome DevTools MCP 隔离双视口 E2E（`127.0.0.1:19081` + `127.0.0.1:19080`）：
    - 桌面端（`1440×900`）：Worktree 占用徽标与 Tooltip（`WT Alpha`/`repo-ext-wt`/`Main`）、右键切图谱根、右键切 Worktree 频道、基于分支预填创建 `WT Beta` 频道并自动刷新徽标、基于提交预填与关闭清零、右键菜单与详情头「Quote commit to chat」全通；
    - 移动端（`390×844x2,mobile,touch`）：「文件」页签 `history` 模式、6 条 `53px`（`>= 48px`）触控行与 `28px` 窄轨道 SVG 零溢出、4 根 `AppSheet` 切换、分组分支 `AppSheet` 筛选、`Show remotes` 开关、搜索、Merge Commit `MobileGitCommitSheet`（复制 SHA、`Parent 1/2` 切换、树/列表切换、Parent 跳转）、全屏 `MobileWorkspaceViewer`（`commit-diff` Inline Diff、`a2da7fe9 → 0d6240ec` 副标题、hunk 跳转、自动换行）、逐层返回无缝还原 `MobileGitCommitSheet` → 历史列表，31/31 全 `GET [200]` 零写按钮/零写请求；
    - 中英文无裸键、Console 0 非预期错误、Network 0 个 5xx、后端 0 WARN/ERROR/panic；临时进程与临时目录已彻底清理，宿主 `9081`（PID `29384`）完好。
- 风险与阻塞：无阻塞项；非阻塞关注点见验证报告。
