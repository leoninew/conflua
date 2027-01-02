# Plan / 计划：git-graph-full-workflow

最后修改时间: 2027-01-02 17:35:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270102-git-graph-full-workflow.md](../intent/20270102-git-graph-full-workflow.md)（`Accepted`）
- 所属频道与主控任务：`0SQDP1MM804VP` / Stage 2 主控任务 `T6`（`0SQE7X9B0057D`）
- 验收标准映射：`A01`–`A05`
- 工作目录与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `d9ffafbf`）

## Technical decisions / 技术设计与决策

### 1. 锁定前后端 Stage 2 HTTP API 契约（`S2T1` 与 `S2T2` 共享单一真源）

所有接口挂载在 `/api/room/{room_id}/workspace/git/...`，响应体严格使用 `camelCase`，错误信封沿用 `{"code","error","details"?:{"gitStderr"?:string,"conflictedFiles"?:string[]},"requestId"}`。
- 只读 `GET` 接口复用 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`core.quotepath=false`、超时 5s。
- 所有写 `POST` 接口均持 `WorkspaceGitWriteLock` 排序双锁、固定 `GIT_TERMINAL_PROMPT=0`、需免编辑器交互命令额外注入 `GIT_EDITOR=true`、本地写超时 10s、远端写超时 30s，统一返回 `WorkspaceGitWriteResult`（前端远端相关 POST 统一传 `timeout: HTTP_TIMEOUT_MS.runtime` = 60s）。
- 新增语义错误码：`404 workspace_git_stash_not_found`、`409 workspace_git_tag_exists`。

#### 1.1 五个新增只读 `GET` 接口

1. **`GET /api/room/{room_id}/workspace/git/remotes?root_id=`**（`WorkspaceGitRemotesResponse`）
   ```json
   {
     "rootId": "main",
     "remotes": [
       { "name": "origin", "fetchUrl": "https://...", "pushUrl": "https://..." }
     ]
   }
   ```
   - 解析 `git remote -v`，按名称字典序稳定排序去重；空 remote 返回 `remotes: []`。

2. **`GET /api/room/{room_id}/workspace/git/stashes?root_id=`**（`WorkspaceGitStashesResponse`）
   ```json
   {
     "rootId": "main",
     "stashes": [
       {
         "index": 0,
         "selector": "stash@{0}",
         "sha": "<40-char>",
         "shortSha": "<8-char>",
         "parentSha": "<40-char>",
         "branchName": "develop",
         "createdAt": "2027-01-02T16:30:00+08:00",
         "message": "On develop: wip work"
       }
     ]
   }
   ```
   - 解析 `git stash list`（NUL 分隔），`parentSha` 取 stash 提交第 1 父提交；从 `WIP on <branch>:` / `On <branch>:` 提取可选 `branchName`（否则 `null`）；空仓或无 stash 返回 `stashes: []`。

3. **`GET /api/room/{room_id}/workspace/git/stashes/{index}?root_id=`**（`WorkspaceGitStashDetailResponse`）
   - `index` 为 `0..=999` 整数（越界或非整数返回 `422 validation_error`，不存在返回 `404 workspace_git_stash_not_found`）。
   - 返回 stash 摘要字段（`rootId`, `index`, `selector`, `sha`, `shortSha`, `parentSha`, `branchName`, `createdAt`, `message`）+ `files: WorkspaceGitCommitFileChange[]`、`totalFiles`、`truncated`、`stats: { insertions, deletions }`。
   - **含 untracked 文件**：对比 `parentSha` 与 `sha` 获取已跟踪修改（`-M`），若 stash 提交存在第 3 父提交（`parents.len() >= 3`，即 `-u` / `--include-untracked` 产生的 untracked tree），遍历 `git ls-tree -r -z --name-only <parents[2]>`，将未跟踪文件以 `status: "?"`（`WorkspaceGitFileStatus::Untracked`）并入 `files` 并统计文本行数（二进制 `isBinary: true`），过滤 `.git` 路径。

4. **`GET /api/room/{room_id}/workspace/git/stashes/{index}/diff?root_id=&path=&old_path=`**（`WorkspaceGitStashDiffResponse`）
   ```json
   {
     "rootId": "main",
     "index": 0,
     "selector": "stash@{0}",
     "sha": "<40-char>",
     "parentSha": "<40-char>",
     "path": "src/app.ts",
     "oldPath": null,
     "status": "M",
     "languageHint": "typescript",
     "originalExists": true,
     "modifiedExists": true,
     "originalContent": "...",
     "modifiedContent": "...",
     "isBinary": false,
     "truncated": false,
     "unifiedDiff": "..."
   }
   ```
   - 原始侧读 `<parentSha>:<oldPath|path>`，修改侧优先读 `<sha>:<path>`，若不存在且 stash 有第 3 父提交则读 `<parents[2]>:<path>`（状态为 `"?"`）；双侧均不存在返回 `404 workspace_file_not_found`；复用 2 MiB / 512 KiB / 二进制守卫。

5. **`GET /api/room/{room_id}/workspace/git/tag?root_id=&name=`**（`WorkspaceGitTagDetailResponse`）
   - `name` 经去 `refs/tags/` 前缀与 `validate_short_ref_name` 校验（支持含 `/` 的 Tag，如 `release/v1.0`；非法返回 `422 workspace_git_invalid_ref`，不存在返回 `404 workspace_git_ref_not_found`）。
   ```json
   {
     "rootId": "main",
     "name": "v1.0.0",
     "fullName": "refs/tags/v1.0.0",
     "isAnnotated": true,
     "targetSha": "<40-char>",
     "targetShortSha": "<8-char>",
     "taggerName": "Leon",
     "taggerEmail": "leon@example.com",
     "taggedAt": "2027-01-02T16:30:00+08:00",
     "message": "Release v1.0.0"
   }
   ```
   - 轻量 Tag 返回 `isAnnotated: false`、`taggerName: null`、`taggerEmail: null`、`taggedAt: null`、`message: ""`。

#### 1.2 Stash 写接口（5 个 `POST`）

| 路由 | 请求体（camelCase） | 行为与 `operation` |
| --- | --- | --- |
| `POST /workspace/git/stash/push` | `{ rootId?, message?, includeUntracked?: false }` | `git stash push [-u] [-m <msg>]`；无可储藏改动返回 `422 workspace_git_nothing_to_commit`；`operation: "stash-push"` |
| `POST /workspace/git/stash/apply` | `{ rootId?, index: number }` | 校验 `stash@{index}` 存在（404 `workspace_git_stash_not_found`）；`git stash apply stash@{index}`；冲突返回 `409 workspace_git_conflict`；`operation: "stash-apply"` |
| `POST /workspace/git/stash/pop` | `{ rootId?, index: number }` | `git stash pop stash@{index}`；冲突返回 `409 workspace_git_conflict`；`operation: "stash-pop"` |
| `POST /workspace/git/stash/drop` | `{ rootId?, index: number }` | `git stash drop stash@{index}`；`operation: "stash-drop"` |
| `POST /workspace/git/stash/branch` | `{ rootId?, index: number, name: string }` | 校验短分支名且不重名（409 `workspace_git_branch_exists`）；`git stash branch <name> stash@{index}`；清 worktree 缓存；`operation: "stash-branch"` |

#### 1.3 Tag 写接口（3 个 `POST`）

| 路由 | 请求体（camelCase） | 行为与 `operation` |
| --- | --- | --- |
| `POST /workspace/git/tags` | `{ rootId?, name, targetSha?, annotated?: false, message?, push?: false, remote? }` | 校验短 Tag 名且不重名（409 `workspace_git_tag_exists`）；`annotated=true` 时要求非空 `message` 并经 `stdin` `git tag -a -F - -- <name> [<sha>]`，否则 `git tag -- <name> [<sha>]`；`push=true` 时推送 `refs/tags/<name>` 到指定或自动解析 remote（30s）；`operation: "tag-create"` |
| `POST /workspace/git/tag/delete` | `{ rootId?, name, deleteRemote?: false, remote? }` | 校验本地存在（404 `workspace_git_ref_not_found`）；`git tag -d -- <name>`；`deleteRemote=true` 时 `git push -- <remote> :refs/tags/<name>`（30s）；`operation: "tag-delete"` |
| `POST /workspace/git/tag/push` | `{ rootId?, name, remote? }` | 校验本地存在；`git push -- <remote> refs/tags/<name>`（30s）；`operation: "tag-push"` |

#### 1.4 既有写接口向后兼容扩展（5 个 `POST`）

- `POST /workspace/git/commit`：请求体新增可选 `amend?: boolean`（默认 `false`）。`amend=true` 时要求存在 `HEAD`、无未解决冲突，允许仅修改提交说明（无新暂存改动），执行 `git commit --amend -F -`（`stdin`）。
- `POST /workspace/git/checkout`：请求体新增可选 `detach?: boolean`（默认 `false`）。`detach=true` 时接受 hex Commit SHA 或有效 ref，解析 commit 后执行 `git checkout --detach <resolved_sha> --` 并清 worktree 缓存。
- `POST /workspace/git/merge`：`ref` 同时接受有效 ref 名与 4..=40 hex Commit SHA（执行 `git merge --no-edit -- <resolved>`）。
- `POST /workspace/git/branch/delete`：请求体新增可选 `force?: boolean`（默认 `false`）。`force=true` 执行 `git branch -D -- <name>`；**无论 `force` 真假，均严格拦截当前 HEAD 或任意 linked worktree 检出的分支（`409 workspace_git_branch_checked_out`）**。
- `POST /workspace/git/push`：请求体新增可选 `forceWithLease?: boolean`（默认 `false`）。`forceWithLease=true` 时附加 `--force-with-lease`（**绝不支持裸 `--force`**）。

#### 1.5 新增 Branch / Commit / Rebase / Reset / Continue 写接口（7 个 `POST`）

| 路由 | 请求体（camelCase） | 行为与 `operation` |
| --- | --- | --- |
| `POST /workspace/git/branch/rename` | `{ rootId?, oldName, newName }` | 校验两短分支名、`oldName` 存在、`newName` 不存在（409 `workspace_git_branch_exists`）、`oldName` 未在其他 linked worktree 检出（允许改当前根 HEAD 分支）；`git branch -m -- <oldName> <newName>`；清 worktree 缓存；`operation: "branch-rename"` |
| `POST /workspace/git/branch/push` | `{ rootId?, name, remote?, setUpstream?: false, forceWithLease?: false }` | 校验本地分支存在；解析目标 remote（显式 > 分支已有 upstream 的 remote > `"origin"` > 唯一 remote，否则 422 `workspace_git_remote_required`）；`git push [-u] [--force-with-lease] -- <remote> refs/heads/<name>:refs/heads/<name>`（30s）；`operation: "branch-push"` |
| `POST /workspace/git/remote-branch/delete` | `{ rootId?, remote, branch }` | 校验 `remote` 在 `list_remotes` 中存在且 `branch` 为合法短分支名；`git push -- <remote> :refs/heads/<branch>`（30s）；`operation: "remote-branch-delete"` |
| `POST /workspace/git/revert` | `{ rootId?, sha }` | 校验单父非 Merge 提交（多父返回 `422 workspace_git_merge_commit_unsupported`）、无进行中操作/冲突；`git revert --no-edit -- <resolved_sha>`；冲突返回 `409 workspace_git_conflict`；`operation: "revert"` |
| `POST /workspace/git/rebase` | `{ rootId?, ref }` | 拒绝 detached HEAD（409 `workspace_git_detached_head`）与进行中操作/冲突；支持分支 ref 或 hex Commit SHA；以 `GIT_EDITOR=true` 执行 `git rebase -- <target>`；冲突返回 `409 workspace_git_conflict`（带 `conflictedFiles`）；清 worktree 缓存；`operation: "rebase"` |
| `POST /workspace/git/reset` | `{ rootId?, sha, mode: "soft" \| "mixed" \| "hard" }` | 校验 `mode`（非法 422 `validation_error`）、拒绝进行中操作（409 `workspace_git_conflict`）；`git reset --<mode> <resolved_sha>`；`operation: "reset"` |
| `POST /workspace/git/continue` | `{ rootId? }` | 检测 `inProgressOp`（无则返回 `409 workspace_git_no_op_in_progress`）；存在未解决冲突文件返回 `409 workspace_git_conflict`；以 `GIT_EDITOR=true` 执行 `git <merge\|cherry-pick\|revert\|rebase> --continue`；若多步 rebase 再遇冲突仍返回 `409 workspace_git_conflict`；清 worktree 缓存；`operation: "continue"` |

### 2. 前端架构与模块化弹窗设计

- **底座（`S2T2`）**：扩展 `workspaceFilesApi.ts`、`workspacePaths.ts`、`gitGraphLayout.ts`、`useWorkspaceGitGraph.ts`、`useWorkspaceMultiRoot.ts`、`index.ts` 及配套单测。
- **界面与弹窗（`S2T3`）**：拆分 `WorkspaceGitStashDialog.vue`、`WorkspaceGitTagDialog.vue`、`WorkspaceGitResetDialog.vue` 三个职责单一表单弹窗，复用 `WorkspaceGitBranchDialog.vue`（可扩展 `mode` 或新建轻弹窗用于 Rename Branch / Stash Branch）、`WorkspaceGitActionConfirmDialog.vue`（含破坏性确认与可选勾选/Remote 下拉）、`WorkspaceGitConflictBanner.vue`（补 `Continue`）、`WorkspaceGitChangedFiles.vue`（复用显示 Stash 文件清单）、`WorkspaceChangesList.vue`（补 `Amend`）与 `WorkspaceEditorStage.vue`（渲染 `stash-diff` Tab）。
- **零回归边界**：移动端 `MobileWorkspaceBrowser.vue` / `MobileWorkspaceViewer.vue` 与 `RoomPage.vue` 零改动。

### 3. 回退策略

- 所有新增能力均挂在独立 GET/POST 路由与独立前端弹窗/菜单项，既有接口与字段保持 100% 向后兼容；本阶段验收通过后作为独立 Stage 2 提交，支持按提交粒度回退。

## Implementation steps / 实施步骤

1. **并行波次 1（`S2T1` + `S2T2`）**：`后端开发` 落地全部 Stage 2 后端只读/写接口与测试，`前端开发` 同步落地 API 契约、Stash 泳道与状态机底座单测；零文件重叠。
2. **串行波次 2（`S2T3`）**：`S2T2` 验收通过后，`前端开发` 推进 Stash/Tag/Reset/Rename 弹窗、右键菜单、Amend、冲突 `Continue`、多 Remote 与 `stash-diff` Tab。
3. **合流验收与浏览器 E2E 波次 3（`S2T4`）**：`S2T1` 与 `S2T3` 完成后，`验收审查` 核验真实 diff、运行全仓门禁，并在隔离 `conflua-server`（配本地 bare remote）+ Vite dev server 上通过 Chrome DevTools MCP 完成完整写工作流端到端集成测试，归档 `docs/verification/20270102-git-graph-full-workflow.md`；主责复核后执行 Stage 2 本地 `git commit`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `D:/SourceCodes/mywork/conflua`（`develop` `d9ffafbf`），用户授权来源频道 `0SQDP1MM804VP` 消息 `#6`、`#7`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| S2T1 | T7 (`0SQE810DG07PA`) | [S2T1-backend-stash-tag-workflow.md](../task/20270102-git-graph-full-workflow/S2T1-backend-stash-tag-workflow.md) | 无 | 后端 5 个只读 + 15 个新增/扩展写接口、串行写锁、bare remote 单元与 HTTP 集成测试（`A01`） |
| S2T2 | T8 (`0SQE812J807NK`) | [S2T2-frontend-api-stash-state.md](../task/20270102-git-graph-full-workflow/S2T2-frontend-api-stash-state.md) | 无 | `workspaceFilesApi.ts` + `gitGraphLayout.ts` + `useWorkspaceGitGraph.ts` + `useWorkspaceMultiRoot.ts` (`stash-diff`) 与单测（`A02`） |
| S2T3 | T9 (`0SQE84XA804AM`) | [S2T3-frontend-ui-workflow-dialogs.md](../task/20270102-git-graph-full-workflow/S2T3-frontend-ui-workflow-dialogs.md) | S2T2 (`T8`) | Stash/Tag/Reset/Rename 弹窗、右键菜单、Amend、Continue、`--force-with-lease`、多 Remote UI 与测试（`A03`, `A04`） |
| S2T4 | T10 (`0SQE87JH007B8`) | [S2T4-verification-and-browser-e2e.md](../task/20270102-git-graph-full-workflow/S2T4-verification-and-browser-e2e.md) | S2T1 (`T7`), S2T3 (`T9`) | 真实 diff 审查、全仓门禁、隔离 bare remote + Chrome DevTools 浏览器写工作流集成测试与验证报告（`A05`） |

## Checks and review / 检查与审查记录

- **Rust 质量门禁**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
- **Web 质量门禁**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- **浏览器 E2E 集成测试**：隔离 `conflua-server`（配本地 bare remote）+ Vite dev server + Chrome DevTools MCP 实测 Stash / Tag / Amend / Revert / Rename & Push Branch / Rebase 冲突→Continue / Reset / `--force-with-lease`
- **审查记录**：`S2T1`–`S2T4` 已全部完成并经两轮独立真实 Diff 审查、全仓 Rust/Web/Python 质量门禁（Rust 578 passed / Web 246 files 1651 passed / Python 217 passed）与隔离双 bare remote Chrome DevTools MCP 写工作流端到端回归通过（首轮拦截的 4 项交互/竞态缺陷与 1 项标题大小写均已修复复验闭环，Console 0 非预期错误 / 0 个 404，Network 0 个 5xx，宿主 `9081` 零干扰）。详见验收报告 [20270102-git-graph-full-workflow.md](../verification/20270102-git-graph-full-workflow.md)（`Accepted`）。
