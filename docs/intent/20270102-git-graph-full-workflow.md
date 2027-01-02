# Intent / 意图：git-graph-full-workflow

最后修改时间: 2027-01-02 16:33:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：Stage 1（`d9ffafbf`）已对齐 VS Code Git Graph 的核心只读浏览、多维筛选、双提交对比、树形可调详情与单文件历史能力。但在日常高频 Git 操作中，当前图谱右键与工作区仍缺少 VS Code Git Graph 的核心工作流闭环：无法在图谱中查看/创建/应用/弹出/丢弃 Stash；无法创建/查看附注/推送/删除 Tag；无法直接 Revert 提交、Amend 最近一次提交、Detached Checkout 历史提交、按 Commit SHA 合并、重命名或推送指定分支、非交互式 Rebase、按 Soft/Mixed/Hard 重置当前分支、在 Amend/Rebase 后使用 `--force-with-lease` 安全强推、在解决冲突后一键 `Continue` 继续中止中的操作、或在多 Remote 仓库中显式选择远端。
- **目标（Stage 2）**：在严守按根与公共 `.git` 串行写锁（`WorkspaceGitWriteLock`）、非交互（`GIT_TERMINAL_PROMPT=0` + `GIT_EDITOR=true`）、防注入与忙碌 Agent 二次确认底线的前提下，完整补齐对齐 **VS Code Git Graph (`mhutchie.git-graph`)** 的常规与高危分级确认 Git 工作流闭环（仍绝不开放裸 `--force`、交互式 `rebase -i`、逐 Hunk 暂存、内置三路冲突编辑器或输密弹窗）。
- **核心约束**：
  - 所有已有 GET/POST API 100% 向后兼容；
  - 高危操作（`reset --hard`、`branch -D` 强删未合并分支、删除远端分支、`push --force-with-lease`、`stash drop`、`delete tag` 含删远端）必须经前端显式破坏性二次确认弹窗（`confirmTone="destructive"`），明确告知不可逆风险、受影响目标与当前未提交文件/忙碌 Agent 状态；
  - 严禁触碰移动端 `MobileWorkspaceBrowser.vue` / `MobileWorkspaceViewer.vue`（移动端只读 Git Graph 归属 Stage 3）；
  - 交付前必须经独立 `验收审查` 核验真实 diff、全仓质量门禁，并基于隔离后端（含本地 bare remote）+ Vite 前端开发服务器 + **Chrome DevTools MCP** 完成真实浏览器端到端写操作集成测试。

## Scope / 范围

- **本阶段（Stage 2）纳入范围**：
  1. **Stash 完整闭环**：
     - 后端 `GET git/stashes`、`GET git/stashes/{index}`、`GET git/stashes/{index}/diff` 与 `POST git/stash/{push,apply,pop,drop,branch}`；
     - 前端工具栏「显示 Stash」开关（带数量徽标）、图谱 Stash 独立节点（专用方框/虚线边连至父提交 + `stash@{N}` 徽标）、点击 Stash 在详情区查看变更文件并打开 `stash-diff` Tab（复用 `WorkspaceDiffView.vue`）、Uncommitted 行右键 `Stash Changes...` 弹窗（支持备注与 `--include-untracked`）、Stash 行右键 `Apply` / `Pop` / `Drop`（破坏性确认）/ `Create Branch from Stash`。
  2. **Tag 完整管理**：
     - 后端 `GET git/tag?root_id=&name=`（查询参数支持含 `/` 的 Tag 名）与 `POST git/tags`、`POST git/tag/delete`、`POST git/tag/push`；
     - 前端 Commit 右键 `Add Tag...` 弹窗（轻量/附注、说明、可选创建后推送）；Tag 徽标右键 `View Tag Details`、`Push Tag`、`Delete Tag`（可选同步删远端 Tag）、`Copy Tag Name`。
  3. **Commit & Branch 核心工作流补齐**：
     - Commit：`POST git/revert`（非 Merge 单提交 `--no-edit`）、`POST git/commit` 扩展 `amend?: boolean`（左侧 `WorkspaceChangesList.vue` 增加「Amend 上一次提交」开关并预填最新 HEAD 提交信息）、`POST git/checkout` 扩展 `detach?: boolean`（Checkout Commit Detached HEAD）、`POST git/merge` 支持直接传 Commit SHA、`POST git/reset`（`mode: "soft" | "mixed" | "hard"` + `WorkspaceGitResetDialog.vue` 分级确认）、右键 `Copy Full Commit Message`；
     - Branch：`POST git/branch/rename`（`git branch -m`，禁改其他 linked worktree 检出分支）、`POST git/branch/push`（支持 `-u`、多 Remote 与 `--force-with-lease`）、`POST git/branch/delete` 扩展 `force?: boolean`（`-D` 强删未合并分支，仍拦截任何已检出/worktree 占用分支）、`POST git/remote-branch/delete`（删除远端分支）、`POST git/rebase`（非交互式 `git rebase -- <ref>`）、`POST git/push` 扩展 `forceWithLease?: boolean`（**绝不支持裸 `--force`**，仅在 non-fast-forward 失败引导或显式确认后走 `--force-with-lease`）。
  4. **冲突继续（Continue）与多 Remote 支持**：
     - 后端 `POST git/continue`（`GIT_EDITOR=true`，按 `inProgressOp` 执行 `merge / cherry-pick / rebase / revert --continue`）与 `GET git/remotes`；
     - 前端 `WorkspaceGitConflictBanner.vue` 在 `Abort` 旁补齐 `Continue` 按钮（冲突文件清零后可一键继续）；多 Remote 仓库支持在 Fetch / Push / Branch Push / Tag Push 时选择目标 Remote。
  5. **独立验收与 Chrome DevTools 浏览器集成测试（`S2T4`）**：全仓质量门禁、真实 diff 审查、隔离 `conflua-server`（配本地 bare remote）+ Vite dev server + Chrome DevTools 端到端实测与 `docs/verification/20270102-git-graph-full-workflow.md` 归档，通过后本地提交。
- **本阶段明确不纳入边界**：
  - 永不开放裸 `push --force`、交互式 `rebase -i`、逐 Hunk 暂存、内置三路冲突编辑器、交互式输密弹窗；
  - Worktree 频道双向联动与聊天引用、移动端只读 Git Graph（归属 Stage 3）。

## Acceptance criteria / 验收标准

- **A01（后端完整工作流 API、串行写锁与安全护栏）**：`crates/conflua-workspace` 与 `crates/conflua-http` 完整落地 Stage 2 全部新增/扩展 GET 与 POST 接口；全部写操作持 `WorkspaceGitWriteLock`、`GIT_TERMINAL_PROMPT=0`、`GIT_EDITOR=true`（需免编辑器命令）、防注入与沙箱守卫、严禁裸 `--force`、仍拦截删除已检出/linked worktree 分支；全部通过本地 bare remote 单元与 HTTP 集成测试及 `cargo fmt` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace --locked`。
- **A02（前端 Stage 2 API 契约、Stash 泳道与状态机单测）**：`workspaceFilesApi.ts` 补齐所有新增/扩展接口的强类型、运行时守卫与 60s 远端超时；`gitGraphLayout.ts` 支持 Stash 泳道几何且零破坏既有 DAG；`useWorkspaceGitGraph.ts` 统一管理 `remotes`、`stashes`、`showStashes`、`stashDetail` 与竞态中止；`useWorkspaceMultiRoot.ts` 扩展 `stash-diff` Tab；Vitest 单测全绿。
- **A03（Stash & Tag 完整 UI 闭环）**：工具栏「显示 Stash」开关与数量徽标、图谱 Stash 行渲染、点击查看详情与打开 `stash-diff` Tab、Uncommitted 行右键 `Stash Changes...`（含 untracked 选项）与 Stash 行右键 `Apply/Pop/Drop/Create Branch` 全部闭环；Commit 右键 `Add Tag...` 与 Tag 徽标右键 `View Details / Push / Delete / Copy Name` 全部闭环。
- **A04（Commit/Branch 写操作补齐、Amend、Reset/Rebase/Revert、Continue 与多 Remote UI）**：Commit 右键补齐 `Revert / Merge Commit / Checkout Detached / Reset (Soft/Mixed/Hard) / Copy Full Message`；Branch 右键补齐 `Rename / Push Branch / Rebase / Force Delete (-D) / Delete Remote Branch / Copy Name`；左侧 `WorkspaceChangesList.vue` 支持 `Amend` 并预填最新 HEAD 提交信息；Push 非 fast-forward 失败提供 `--force-with-lease` 安全强推二次确认；冲突横幅提供 `Continue` 按钮并在冲突解决后可继续完成操作；多 Remote 仓库可选目标 Remote；中英 i18n 完整无裸键、移动端零回归。
- **A05（全仓门禁 + Chrome DevTools 隔离浏览器端到端写操作验证）**：全仓 `make check` 与 `make test` 全绿；在隔离 `conflua-server`（配本地 bare remote）+ Vite dev server 环境下，经 Chrome DevTools MCP 真实浏览器走通 Stash 创建/查看 Diff/Apply/Drop、Tag 创建/查看详情/Push/Delete、Amend/Revert/Rename Branch/Reset、Rebase 冲突 → 解决冲突 → `Continue` 完成、以及 `--force-with-lease` 推送，Console 0 错误、Network 0 个 5xx，临时进程与目录清理干净。

## Workload and decomposition / 工作量与拆分

- Stage 2 按后端、前端底座、前端界面与独立验收拆分为 4 个原子子任务（`S2T1`–`S2T4`）：
  - **并行波次 1**：`S2T1`（后端全部新增/扩展读写 API 与测试，`后端开发`）与 `S2T2`（前端 API 契约 + Stash 泳道 + 状态机 + `stash-diff` Tab，`前端开发`）零文件重叠并行推进；
  - **串行波次 2**：`S2T3`（前端 Stash/Tag/Reset/Rename 弹窗、右键菜单、Amend、冲突 `Continue` 与多 Remote UI，`前端开发`，依赖 `S2T2`）；
  - **合流验收波次 3**：`S2T4`（真实 diff 审查 + 全仓门禁 + 隔离 bare remote + Chrome DevTools 浏览器端到端写操作测试，`验收审查`，依赖 `S2T1`、`S2T3`）。

## Questions and decisions / 未决问题与决定

- **D01（高危操作分级确认策略）**：为了真正对齐 VS Code Git Graph 核心能力，同时守护 Conflua 多 Agent 协作安全：开放 `reset --soft/--mixed/--hard`、`branch -D`、删除远端分支与 `push --force-with-lease`，但**一律强制走破坏性确认弹窗**（含明确不可逆风险文案 + 忙碌 Agent 警告 + `--hard` 展示未提交文件数）；仍**永久禁止裸 `push --force`** 与交互式 `rebase -i`（来源：频道 `0SQDP1MM804VP` 消息 `#4`、`#6`）。
- **D02（Tag 详情接口路由设计）**：Tag 名称合法包含 `/`（如 `release/v1.0`），详情查询使用 `GET /workspace/git/tag?root_id=&name=` 查询参数形式，避免 URL 路径段编码歧义。

## Risks and review / 风险与审查记录

- **风险 1（非交互 `--continue` / `rebase` 卡死编辑器）**：`git rebase --continue`、`git merge --continue`、`git cherry-pick --continue`、`git revert --continue` 默认会拉起编辑器编辑提交信息；后端必须显式注入 `GIT_EDITOR=true`（并在 Windows 实测验证退出码与超时护栏）。
- **风险 2（Stash 含 untracked 文件的 Diff 读取）**：带 `-u` 创建的 Stash 其第 3 个父提交（`parents[2]`）存放 untracked 文件，后端读取 Stash 文件清单与单文件 Diff 时需同时覆盖工作区变更（对比 `parents[0]`）与 `parents[2]` 中的未跟踪文件。
- **用户授权来源**：频道 `0SQDP1MM804VP` 消息 `#6`、`#7`（多阶段推进、每阶段 Flow 意图计划、自主拉起 agy 成员开发验收、Chrome DevTools + 前端开发服务器集成测试、每阶段验收通过后允许本地提交）。
