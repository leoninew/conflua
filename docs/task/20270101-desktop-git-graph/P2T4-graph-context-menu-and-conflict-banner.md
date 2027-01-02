# Task / 子任务 P2T4：graph-context-menu-and-conflict-banner

最后修改时间: 2027-01-01 23:42:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（第 3 节，对应频道任务 `T10` / `0SQ6FYJJ007WN`，父任务 `T6`）
- **交付目标与验收**：完成 `A08` 及第二阶段全链路验收收口——后端补齐 `checkout`、`branches`（创建）、`branch/delete`（安全删除 `-d`）、`merge`、`cherry-pick`、`abort`；前端基于 `reka-ui` `ContextMenu` 实现 Git Graph 行/分支右键克制菜单与二次确认弹窗，遇冲突顶部展示冲突横幅（冲突文件清单 + 一键 `Abort` + 一键「在外部 IDE 打开解决」）。
- **可写范围与前置依赖**：
  - 前置依赖：`P2-T2`（`T8`）与 `P2-T3`（`T9`）均验收通过后启动（先由 `后端开发` 落地 6 个受控写接口，再由 `前端开发` 落地右键菜单、冲突横幅与集成测试）。
  - 后端可写范围：`crates/conflua-workspace/src/{dto.rs,errors.rs,local_git_write.rs,service.rs,lib.rs}`、`crates/conflua-http/src/routes/misc.rs`（或 workspace git 路由子模块）及测试。
  - 前端可写范围（严禁修改 `MobileWorkspace*.vue`）：
    - `web/src/services/workspaceFilesApi.ts`（新增 `postWorkspaceGitCheckout`、`postWorkspaceGitCreateBranch`、`postWorkspaceGitDeleteBranch`、`postWorkspaceGitMerge`、`postWorkspaceGitCherryPick`、`postWorkspaceGitAbort`）
    - `web/src/domains/workspace/WorkspaceGitConflictBanner.vue`（新建：冲突横幅，展示当前 `inProgressOp`、冲突文件清单、一键 `Abort` 与一键「在外部 IDE 打开解决」）
    - `web/src/domains/workspace/WorkspaceGitBranchDialog.vue`（新建：基于 `AppDialog` 的创建分支输入弹窗，带合法 ref 即时校验与「创建后切换」开关）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`、`web/src/domains/workspace/WorkspaceEditorStage.vue`（接入 `reka-ui` `ContextMenu`、冲突横幅、外部 IDE 跳转回调透传与操作后刷新联动）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/workspace/index.ts`
    - 配套前端单测：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/workspaceGitGraphActions.test.ts`（新建）
- **实施步骤与检查入口**：
  1. 后端落地 `POST /api/room/{room_id}/workspace/git/{checkout,branches,branch/delete,merge,cherry-pick,abort}`：
     - 全部走按根串行写锁、`GIT_TERMINAL_PROMPT=0` 与严格 ref/sha 校验；
     - `checkout`：目标为本地分支直接 `git checkout -- <branch>`（不加 `-f`）；目标为远端分支如 `refs/remotes/origin/feat` 执行 `git checkout -t -- <remote/branch>`（已有同名本地分支时清晰报错不覆盖）；
     - `branches`：`git branch -- <name> <startPoint>`（`checkout: true` 时用 `git checkout -b <name> <startPoint>`）；
     - `branch/delete`：**严禁 `-D`**，仅执行 `git branch -d -- <name>`，未合并时返回 `409 workspace_git_branch_unmerged`；
     - `merge`：`git merge --no-edit -- <ref>`，遇冲突返回 `409 workspace_git_conflict` 与 `conflictedFiles`；
     - `cherry-pick`：校验目标 commit 仅 1 个父提交（多父 Merge 提交明确拒绝 `422 workspace_git_merge_commit_unsupported` 不盲猜 `-m`），执行 `git cherry-pick -- <sha>`，遇冲突返回 `409 workspace_git_conflict` 与 `conflictedFiles`；
     - `abort`：检测当前 `inProgressOp`，安全执行 `merge --abort` / `cherry-pick --abort` / `revert --abort`（非进行中返回 `409 workspace_git_no_op_in_progress`）。
  2. 前端接入 `reka-ui` `ContextMenu` 与 `WorkspaceGitConflictBanner.vue`：
     - 右键分支徽标/提交行按上下文展示克制菜单项（Checkout、从此处新建分支、Merge 到当前分支、Cherry-pick 此提交、安全删除分支 `-d`、复制完整 SHA / 提交标题），全部写动作统一走确认弹窗与忙碌 Agent 护栏；
     - 当 `inProgressOp !== null` 或 `conflictedCount > 0` 时顶部显示冲突横幅：列出冲突文件清单，提供「中止操作（Abort）」与「在外部 IDE 打开解决」（桌面端支持时展示），绝不内置三路冲突编辑器；
     - 写操作完成后自动刷新 `Git Graph`、`workspace.loadChanges()` 与 `workspace.loadRoots(true)`（确保左侧分支名同步更新）。
  3. 必跑检查：全仓 `make check`、`make test`、`git diff --check`，并更新验证文档 `docs/verification/20270101-desktop-git-graph.md`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `a632743c`，未执行 `git commit`）
- 后端部分实际变更文件（严格限定 `crates/`，未触及 `web/`）：
  - `crates/conflua-workspace/src/errors.rs`：新增 `git_dirty_worktree`（409）、`git_branch_exists`（409）、`git_branch_checked_out`（409）、`git_branch_unmerged`（409）、`git_no_op_in_progress`（409）、`git_merge_commit_unsupported`（422）。
  - `crates/conflua-workspace/src/local_git_write.rs`：新增 `is_dirty_worktree_error`（并同步补充到 `git_pull`，闭环消息 `#40` 建议）、`is_unmerged_branch_error`、`is_branch_checked_out_error`、`validate_short_branch_name`、`resolve_checkout_target`（含多级分支名如 `origin/feat/remote-one` 最长 remote 前缀匹配）及持 `WorkspaceGitWriteLock`（10s 本地超时、`GIT_TERMINAL_PROMPT=0`）的 6 个方法：
    - `git_checkout`（`operation: "checkout"`）：拒绝进行中冲突（409）；本地分支执行 `git checkout <name> --`（严禁 `-f`）；远端分支若本地同名分支已存在返回 `409 workspace_git_branch_exists`，否则执行 `git checkout --track -b <local_name> refs/remotes/<remote_ref> --`；脏工作区阻挡返回 `409 workspace_git_dirty_worktree`。
    - `git_create_branch`（`operation: "branch-create"`）：校验短分支名（拒绝 `HEAD` 与 `refs/` 开头）；重名返回 `409 workspace_git_branch_exists`；支持 4..=40 hex SHA 或合法 ref 作为 `startPoint`（缺失 404）；`checkout=true` 校验无进行中冲突并执行 `git checkout -b <name> [<sha>] --`，否则 `git branch -- <name> [<sha>]`（严禁 `-B`/`-f`）。
    - `git_delete_branch`（`operation: "branch-delete"`）：兼容去前缀 `refs/heads/`；不存在返回 `404 workspace_git_ref_not_found`；实时绕过 worktree TTL 缓存拦截当前 HEAD 与 linked worktree 检出分支（`409 workspace_git_branch_checked_out`）；**严禁 `-D`**，仅执行 `git branch -d -- <name>`，未合并返回 `409 workspace_git_branch_unmerged`。
    - `git_merge`（`operation: "merge"`）：拒绝游离 HEAD 与进行中冲突；解析 `ref`（404）；执行 `git merge --no-edit -- <ref>`；冲突返回 `409 workspace_git_conflict` + `details.{conflictedFiles,gitStderr}`，脏工作区阻挡返回 `409 workspace_git_dirty_worktree`。
    - `git_cherry_pick`（`operation: "cherry-pick"`）：拒绝进行中冲突；严格校验 4..=40 hex `sha` 并解析（404）；检查父提交数，多父 Merge 提交返回 `422 workspace_git_merge_commit_unsupported`；执行 `git cherry-pick -- <resolved_sha>`；冲突/脏工作区均按 409 结构化透传。
    - `git_abort`（`operation: "abort"`）：按 `detect_in_progress_op` 执行对应 `merge/cherry-pick/revert/rebase --abort`；无进行中操作返回 `409 workspace_git_no_op_in_progress`。
    - 补齐覆盖上述全部场景与注入拦截的单元测试。
  - `crates/conflua-workspace/src/service.rs`：暴露 `git_checkout`、`git_create_branch`、`git_delete_branch`、`git_merge`、`git_cherry_pick`、`git_abort`。
  - `crates/conflua-http/src/routes/misc.rs`：挂载 6 个 `POST` 路由 `/room/{room_id}/workspace/git/{checkout,branches,branch/delete,merge,cherry-pick,abort}`（全部 `camelCase` + `deny_unknown_fields`、`spawn_blocking`、统一返回 `WorkspaceGitWriteResult`），并补齐 HTTP 路由集成测试。
  - 后端顺手收口（对应审查消息 `#59` 非阻塞建议）：`git_checkout`、`git_create_branch(checkout=true)` 与 `git_abort` 成功后主动 `clear_worktree_cache()`，且 `git_create_branch(checkout=true)` 脏工作区失败归类 `409 workspace_git_dirty_worktree`。
- 前端部分实际变更文件（严格限定 `web/`，未触碰 `crates/` 与 `MobileWorkspace*.vue`）：
  - `web/src/services/workspaceFilesApi.ts`：新增 6 个受控 POST 接口（`postWorkspaceGitCheckout`、`postWorkspaceGitCreateBranch`、`postWorkspaceGitDeleteBranch`、`postWorkspaceGitMerge`、`postWorkspaceGitCherryPick`、`postWorkspaceGitAbort`），复用 `workspaceBaseUrl` + `apiClient` + `isWorkspaceGitWriteResult` 契约守卫与非空参数校验，`deleteBranch` 不含任何 `force` 字段。
  - `web/src/domains/workspace/WorkspaceGitConflictBanner.vue`（新建）：展示 `merge`/`cherry-pick`/`rebase`/`revert`/未解决冲突提示、去重冲突文件清单与只读 Diff 跳转、条件显示「中止操作」与「在外部 IDE 打开解决」按钮，不含三路冲突编辑器。
  - `web/src/domains/workspace/WorkspaceGitBranchDialog.vue`（新建）：基于 `AppDialog`，起点短 SHA 提示、即时分支名校验（`data-field="branchName"` / `aria-invalid` / `aria-describedby`）、「创建后立即切换」复选框、忙碌 Agent 警告区与服务端错误 `gitStderr` / `requestId` 详情展示。
  - `web/src/domains/workspace/WorkspaceGitGraphView.vue`：集成单实例 `reka-ui` `ContextMenu`（捕获提交行与 `[data-ref-full-name]` 徽标，严格遵守红线无 `--force`/`reset --hard`/`rebase -i`/`branch -D`/三路编辑器）、冲突横幅、分支弹窗、确认弹窗、共用防连点状态与独立 `AbortController` 生命周期清理，所有写操作成功或遇冲突后统一执行 `gitGraph.refresh()` + `workspace.loadChanges()` + `workspace.loadRoots(true)` 三连刷新。
  - `web/src/domains/workspace/WorkspaceEditorStage.vue`：向 `WorkspaceGitGraphView` 透传 `showExternalIdeButton` / `externalIdeLabel` 并转发 `@open-external`。
  - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/workspace/index.ts`：补齐中英双语键并导出新组件。
  - 测试：`workspaceFilesApi.test.ts`（11 passed）、`workspaceGitGraphView.test.ts`（6 passed）、`workspaceGitCommitDetail.test.ts`（3 passed）、新建 `workspaceGitGraphActions.test.ts`（4 passed）。
  - 审查修复补丁（主责直接收口，对应消息 `#62`）：
    - `WorkspaceGitGraphView.vue`：工具栏刷新改为 `onClickRefresh()`（清空 `lastConflictFiles` 并执行三连刷新）、`watch(gitGraphRevision)` 与 `watch(inProgressOp)` 恢复正常态时同步清零 `lastConflictFiles`（修复外部 IDE 或左侧提交解决冲突后横幅滞留问题）；将 `mutatingOp.value = null` 移入 `if (mutationAbortController === controller)` 防止切根竞态误解锁；`onContextCheckout` 确认回调补 `await`；
    - `WorkspaceGitBranchDialog.vue`：前端即时校验同步拒绝 `HEAD` 与 `refs/` 开头短分支名；
    - `workspaceGitGraphActions.test.ts`：补充外部 IDE 刷新与 `notifyGitGraphChanged()` 清零冲突横幅的回归断言。
- 检查结果（均已实跑退出码 0）：
  - 后端：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`（全工作区通过，含 `conflua-workspace` 27/27、`conflua-http` 76/76 + 集成测试 2+5+6）、`git diff --check -- crates/` 全绿。
  - 前端：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`（`216 passed (216)`，`1473 passed (1473)`，含 `workspaceGitGraphActions.test.ts` 4/4、移动端 `9+13+5` 与 `i18n` 4 全绿）、`git diff --check -- web/` 全绿。
- 风险与阻塞：无阻塞。已获 `验收审查` 独立核验通过（后端消息 `#59`，前端复审及第二阶段 `A05`–`A08` 全链路放行消息 `#64`），随阶段二收口本地提交。
