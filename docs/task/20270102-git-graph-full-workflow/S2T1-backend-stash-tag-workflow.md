# Task / 子任务 S2T1：backend-stash-tag-workflow

最后修改时间: 2027-01-02 16:47:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-full-workflow.md](../../intent/20270102-git-graph-full-workflow.md)
  - 总计划：[20270102-git-graph-full-workflow.md](../../plan/20270102-git-graph-full-workflow.md)（Rev 1，对应频道任务 `T7` / `0SQE810DG07PA`，父任务 `T6`）
- **交付目标与验收**：完成 `A01`——交付 Stage 2 全部后端只读（`remotes`、`stashes`、`stashes/{index}`、`stashes/{index}/diff`、`tag`）与受控写接口（`stash/*`、`tags`、`tag/*`、`branch/rename`、`branch/push`、`remote-branch/delete`、`revert`、`rebase`、`reset`、`continue` 及对 `commit`/`checkout`/`merge`/`branch/delete`/`push` 的向后兼容扩展）与本地 bare remote 单元/HTTP 集成测试。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `S2T2` 并行实施）。
  - 可写文件范围（仅限 Rust 后端，严禁触碰 `web/`）：
    - `crates/conflua-workspace/src/errors.rs`（新增 `workspace_git_stash_not_found` 404、`workspace_git_tag_exists` 409 等语义错误构造器）
    - `crates/conflua-workspace/src/path_policy.rs`（新增长度上限常量如 `MAX_GIT_STASH_MESSAGE_LEN` / `MAX_GIT_TAG_MESSAGE_LEN` / `MAX_GIT_STASH_INDEX`）
    - `crates/conflua-workspace/src/dto.rs`
    - `crates/conflua-workspace/src/local_git.rs`（如需在 `run_git_with_options` 中支持 `GIT_EDITOR=true` 非交互环境注入）
    - `crates/conflua-workspace/src/local_git_history.rs`（只读 `git_remotes`、`git_stashes`、`git_stash_detail`、`git_stash_diff`、`git_tag_detail`）
    - `crates/conflua-workspace/src/local_git_write.rs`（或拆分合理辅助函数避免编译告警，覆盖全部新增/扩展写方法与单测）
    - `crates/conflua-workspace/src/service.rs`
    - `crates/conflua-http/src/routes/misc.rs`
- **实施步骤与检查入口**：
  1. 在 `errors.rs`、`dto.rs`、`path_policy.rs` 定义全部 Stage 2 DTO（严格对齐总计划第 1 节字段名与 camelCase 序列化）与错误码（`404 workspace_git_stash_not_found`、`409 workspace_git_tag_exists`）。
  2. 在 `local_git.rs` 确保写命令支持注入 `GIT_EDITOR=true`（免交互编辑器，适配 `merge/cherry-pick/rebase/revert --continue` 与 `rebase`）。
  3. 在 `local_git_history.rs` 实现 5 个只读接口：
     - `git_remotes`（解析 `git remote -v` 按名称排序去重聚合 fetch/push URL）；
     - `git_stashes`（解析 `git stash list`，提取 `index`、`selector`、`sha`、`shortSha`、`parentSha`（首个父提交）、`branchName`、`createdAt`、`message`）；
     - `git_stash_detail` & `git_stash_diff`（解析 `stash@{index}` 的 1st parent 与工作区变更，且当存在 3rd parent 即 `-u` untracked 树时一并列出 untracked 文件并可读取 `<parents[2]>:<path>` 作为 modified blob；应用 2 MiB / 512 KiB / 二进制 / `.git` 过滤守卫）；
     - `git_tag_detail`（查询参数 `name` 经 `validate_short_tag_name` 校验，支持含 `/` 的 Tag，区分 lightweight 与 annotated tag，peel target commit 并解析 tagger/taggedAt/message）。
  4. 在 `local_git_write.rs` 实现全部写方法（一律持 `acquire_write_lock`、校验参数防注入、返回 `WorkspaceGitWriteResult`）：
     - `git_stash_push`、`git_stash_apply`、`git_stash_pop`、`git_stash_drop`、`git_stash_branch`；
     - `git_create_tag`（附注 tag 用 `stdin` `-F -` 传消息，支持可选 `push`）、`git_delete_tag`（可选 `delete_remote`）、`git_push_tag`；
     - 扩展 `git_commit(..., amend: bool)`（`amend=true` 允许仅改提交说明、要求存在 HEAD、禁有未解决冲突）；
     - 扩展 `git_checkout(..., detach: bool)`（`detach=true` 支持 commit SHA 或 ref 执行 `checkout --detach <sha> --`）；
     - 扩展 `git_merge` 允许直接传入合法 hex Commit SHA；
     - 扩展 `git_delete_branch(..., force: bool)`（`force=true` 执行 `-D`，仍严格阻止删除当前 HEAD 或任一 linked worktree 占用的分支）；
     - 扩展 `git_push(..., force_with_lease: bool)`（仅允许 `--force-with-lease`，绝不生成裸 `--force`）；
     - 新增 `git_rename_branch`（禁重命名其他 linked worktree 检出的分支）、`git_push_branch`、`git_delete_remote_branch`、`git_revert`（单父非 Merge 提交、`--no-edit`）、`git_rebase`（非交互）、`git_reset`（`WorkspaceGitResetMode::{Soft, Mixed, Hard}`）、`git_continue`（`GIT_EDITOR=true`）。
  5. 在 `service.rs` 与 `crates/conflua-http/src/routes/misc.rs` 接入全部路由与校验，补齐完整单元与 HTTP 集成测试（覆盖本地 bare remote、stash 含 untracked、tag 轻/附注/含斜杠/推送删除、amend、detach checkout、merge commit、rename/push/force-delete/delete-remote branch、revert/rebase 冲突 → 解决 → continue、soft/mixed/hard reset、`--force-with-lease` 及所有负向/防注入路径）。
  6. 必跑检查：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test -p conflua-workspace -p conflua-http --locked`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `d9ffafbf`，未执行 `git commit`，未触碰 `web/` 下任何文件）
- **实际变更文件（8 个 Rust 文件，严格在可写范围内）**：
  - `crates/conflua-workspace/src/errors.rs`：新增 `git_stash_not_found`（`404 workspace_git_stash_not_found`）与 `git_tag_exists`（`409 workspace_git_tag_exists`）。
  - `crates/conflua-workspace/src/path_policy.rs`：新增 `MAX_GIT_STASH_INDEX = 999`、`MAX_GIT_STASH_MESSAGE_LEN = 512`、`MAX_GIT_TAG_MESSAGE_LEN = 16_384`。
  - `crates/conflua-workspace/src/dto.rs`：新增 `WorkspaceGitResetMode`（`soft|mixed|hard`）、`WorkspaceGitRemoteItem`、`WorkspaceGitRemotesResponse`、`WorkspaceGitStashItem`、`WorkspaceGitStashesResponse`、`WorkspaceGitStashDetailResponse`、`WorkspaceGitStashDiffResponse`、`WorkspaceGitTagDetailResponse`（严格 `camelCase`）。
  - `crates/conflua-workspace/src/local_git.rs`：新增 `run_git_with_env`，支持写命令注入非交互环境变量（`GIT_EDITOR=true`、`GIT_SEQUENCE_EDITOR=true`），保留 `GIT_TERMINAL_PROMPT=0`、`GIT_OPTIONAL_LOCKS=0`（只读）与 Windows `CREATE_NO_WINDOW`。
  - `crates/conflua-workspace/src/local_git_history.rs`：实现 5 个只读接口：
    - `git_remotes`（按 `remote -v` 制表符解析，支持含空格本地路径，按名称字典序稳定去重）；
    - `git_stashes`（NUL 分隔解析 `git stash list`，提取 `index`/`selector`/`sha`/`shortSha`/`parentSha`/`branchName`/`createdAt`/`message`，detached HEAD 下 `(no branch)` 归一为 `null`）；
    - `git_stash_detail` & `git_stash_diff`（覆盖首父提交对比与 `-u` 第 3 父提交 `parents[2]` 中的 untracked 文件及行数/二进制统计与 diff，过滤 `.git`，复用 2 MiB / 512 KiB / 二进制守卫）；
    - `git_tag_detail`（查询参数 `name` 校验短 Tag 名、支持含 `/` 的 Tag 且精确匹配 `refs/tags/<name>` 防止前缀串扰，区分 lightweight 与 annotated tag 并解析 tagger/taggedAt/message）。
  - `crates/conflua-workspace/src/local_git_write.rs`：实现 15 个新增/扩展写接口（全部持 `WorkspaceGitWriteLock`、非交互环境变量与参数防注入）：
    - Stash：`git_stash_push`（`--message=` 防 `-` 注入、`-u`、空改动 `422 workspace_git_nothing_to_commit`）、`git_stash_apply`、`git_stash_pop`、`git_stash_drop`、`git_stash_branch`；
    - Tag：`git_create_tag`（附注 Tag 经 `stdin` `-F -` 传消息、可选 `push` 远端、重名 `409 workspace_git_tag_exists`）、`git_delete_tag`（可选 `deleteRemote` 删远端 Tag）、`git_push_tag`；
    - 既有扩展：`git_commit(amend)`、`git_checkout(detach)`、`git_merge`（支持 Commit SHA 与 ref）、`git_delete_branch(force)`（`-D` 仍严格拦截当前 HEAD 与任一 linked worktree 检出分支 `409 workspace_git_branch_checked_out`）、`git_push(forceWithLease)`（仅允许 `--force-with-lease`，绝不支持裸 `--force`，拦截 stale lease 返回 `409 workspace_git_non_fast_forward`）；
    - 新增写操作：`git_rename_branch`（允许改当前根 HEAD 分支、严禁改其他 linked worktree 检出分支）、`git_push_branch`、`git_delete_remote_branch`、`git_revert`（单父 `--no-edit`，多父 `422 workspace_git_merge_commit_unsupported`）、`git_rebase`（非交互、`GIT_EDITOR=true`）、`git_reset`（`soft|mixed|hard`）、`git_continue`（`GIT_EDITOR=true` 并在 Windows 实跑验证冲突解决后继续完成）；
    - 补充 2 组全链路单元测试覆盖本地 bare remote、含空格远端路径、stash `-u`、轻/附注/含 `/` Tag、amend + `--force-with-lease`（含 stale lease 拦截）、detach checkout、SHA merge、branch rename/push/force-delete/remote-delete、revert、rebase 冲突→解决→continue、soft/mixed/hard reset。
  - `crates/conflua-workspace/src/service.rs` & `crates/conflua-http/src/routes/misc.rs`：接入全部 5 个新 GET 与 15 个新增/扩展 POST 路由、强类型请求体（`deny_unknown_fields` 仍拒绝 `push` 的 `force: true`）、路径段 `index` 严格 422 JSON 校验，并补充完整 HTTP 集成测试（`workspace_git_stage2_full_workflow_http_routes`）；同步更新既有测试中 `branch/delete` 的 `force` 断言（验证未知字段 422 与 `force: true` 删除当前分支 409 `workspace_git_branch_checked_out`）。
- **契约核对**：已与并行更新的 `web/src/services/workspaceFilesApi.ts` 逐项核对，全部路由、查询参数、POST 字段与 camelCase 响应体 100% 一致，无偏差。
- **检查结果（全部通过）**：
  - `cargo fmt --all --check`：通过（0 差异）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）
  - `cargo test -p conflua-workspace -p conflua-http --locked`：通过（`conflua-workspace` 32 passed；`conflua-http` 84 unit + 16 integration = 100 passed；总计 132 passed, 0 failed，含 Windows 实跑 `GIT_EDITOR=true` `rebase --continue` 验证）
- **风险与阻塞**：无
