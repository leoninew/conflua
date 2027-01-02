# Task / 子任务 P1T1：backend-readonly-git-history

最后修改时间: 2027-01-01 22:10:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（Rev 1，对应频道任务 `T2` / `0SQ68SHTG05ZS`）
- **交付目标与验收**：完成 `A01`，在 `crates/conflua-workspace` 与 `crates/conflua-http` 新增 4 个只读 `GET` 接口：`git/refs`、`git/log`、`git/commits/{sha}`、`git/commits/{sha}/diff`，严格对齐总计划第 1 节锁定的路径、查询参数、camelCase JSON 响应结构与错误码。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `P1-T2` 并行）。
  - 可写文件范围（仅限后端 Rust 代码与测试，严禁修改 `web/`）：
    - `crates/conflua-workspace/src/dto.rs`
    - `crates/conflua-workspace/src/errors.rs`
    - `crates/conflua-workspace/src/local_git.rs`（如需拆分可读性，可新建同 crate 子模块如 `local_git_history.rs` 并从 `local_git.rs` / `lib.rs` 导出）
    - `crates/conflua-workspace/src/path_policy.rs`（如需新增常量）
    - `crates/conflua-workspace/src/service.rs`
    - `crates/conflua-workspace/src/lib.rs`
    - `crates/conflua-http/src/routes/misc.rs`（及必要时的 workspace 子模块拆分与集成测试）
- **实施步骤与检查入口**：
  1. 在 `crates/conflua-workspace` 补齐 4 个只读响应 DTO（`WorkspaceGitRefKind`、`WorkspaceGitRefItem`、`WorkspaceGitRefsResponse`、`WorkspaceGitCommitRef`、`WorkspaceGitCommitSummary`、`WorkspaceGitLogResponse`、`WorkspaceGitCommitFileChange`、`WorkspaceGitCommitStats`、`WorkspaceGitCommitDetailResponse`、`WorkspaceGitCommitDiffResponse`）与错误构造器（`invalid_git_ref`、`git_ref_not_found`、`git_commit_not_found` 等）。
  2. 在 `local_git.rs`（或拆分模块）实现严格 ref/sha 参数校验、通用 `read_rev_blob`、`git_refs`、`git_log`（`--topo-order` + `--max-count=<limit+1>` + `--skip` + 分支/远程分支/`--fixed-strings --regexp-ignore-case --grep=<q>` + SHA 精确回退）、`git_commit_detail`（`--root -m --first-parent --no-commit-id -r -M`）、`git_commit_diff`（复用双侧二进制/大小截断/unified diff 守卫），全部通过 `run_git` 执行（`GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、超时护栏）。
  3. 在 `service.rs` 与 `crates/conflua-http/src/routes/misc.rs` 暴露 4 个 `GET` 路由（`/room/{room_id}/workspace/git/refs`、`/git/log`、`/git/commits/{sha}`、`/git/commits/{sha}/diff`），统一经 `load_roots` 白名单校验与 `tokio::task::spawn_blocking` 执行，不做任何写操作。
  4. 补齐 `conflua-workspace` 单元测试（覆盖普通/根/Merge/重命名/二进制/超大截断/空仓 unborn/游离 HEAD/多 Worktree/annotated tag peel/ref 注入拦截）与 `conflua-http` 路由集成测试（覆盖 200 契约、404/422 错误码与边界参数）。
  5. 必跑检查：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test -p conflua-workspace -p conflua-http --locked`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `d571d62c`，未执行 `git commit`）
- 实际变更文件（未触碰 `web/`）：
  - `crates/conflua-workspace/src/dto.rs`：新增 10 个只读 Git 历史 camelCase DTO（`WorkspaceGitRefKind`、`WorkspaceGitRefItem`、`WorkspaceGitRefsResponse`、`WorkspaceGitCommitRef`、`WorkspaceGitCommitSummary`、`WorkspaceGitLogResponse`、`WorkspaceGitCommitFileChange`、`WorkspaceGitCommitStats`、`WorkspaceGitCommitDetailResponse`、`WorkspaceGitCommitDiffResponse`）。
  - `crates/conflua-workspace/src/errors.rs`：新增 `validation_error`、`not_git_repo`、`invalid_git_ref`、`git_ref_not_found`、`git_commit_not_found`、`git_failed` 错误构造器。
  - `crates/conflua-workspace/src/path_policy.rs`：新增 `DEFAULT_GIT_LOG_LIMIT`（100）、`MAX_GIT_LOG_LIMIT`（500）、`MAX_GIT_LOG_SKIP`（100000）、`MAX_GIT_BRANCH_LEN`（256）、`MAX_GIT_SEARCH_LEN`（200）。
  - `crates/conflua-workspace/src/worktree.rs`：仅将现有 `normalize_git_ref_name` 可见性由私有改为 `pub(crate)` 以便同 crate 复用（零行为变更，避免重复实现 ref 校验逻辑）。
  - `crates/conflua-workspace/src/local_git.rs`：将 `normalize_git_path`、`is_git_internal_path`、`build_unified_diff`、`GitOutput`、`run_git`、`is_git_repo`、`read_head_sha` 提升为 `pub(crate)`，并抽离通用 `read_rev_blob(root_path, rev, rel_path, max_bytes)`（`read_head_blob` 改为直接委托）。
  - `crates/conflua-workspace/src/local_git_history.rs`（新增）：实现 `git_refs`、`git_log`、`git_commit_detail`、`git_commit_diff`、严格 `sha`/`branch` 注入拦截、annotated tag peel（含双层 tag 兜底、非 commit 对象忽略）、跳过 `refs/remotes/<remote>/HEAD`、`--topo-order --max-count=<limit+1> --skip=<skip>`、`--fixed-strings --regexp-ignore-case --grep=<q>`、`skip==0` 时作用域内 SHA 精确回退、双侧二进制/截断/unified diff 守卫与全覆盖单元测试。
  - `crates/conflua-workspace/src/service.rs` 与 `crates/conflua-workspace/src/lib.rs`：暴露 4 个编排方法并导出新 DTO 与常量。
  - `crates/conflua-http/src/routes/misc.rs`：新增 `parse_ws_usize_param` 与 4 个纯 `GET` 路由（`/room/{room_id}/workspace/git/refs`、`/git/log`、`/git/commits/{sha}`、`/git/commits/{sha}/diff`），统一经 `load_roots` 白名单校验与 `tokio::task::spawn_blocking` 执行，并补齐端到端路由集成测试（200 契约、空仓 unborn、403/404/422 错误码与边界参数）。
- 关键实现与契约偏差说明（已实测验证）：
  - `git for-each-ref --format=...` 使用 `%1f` / `%1e` 十六进制转义（而非 `git log` 的 `%x1f` / `%x1e`）；已通过 `Format-Hex` 与测试实测确认。
  - 对单个 Merge 提交直接传递 `git diff-tree -m --first-parent <merge_sha>` 时，Git 会忽略 `--first-parent` 并拼接全部父提交的 diff（在本仓库真实 Merge 提交 `7f6fa43f` 上实测返回 916 行，而 `git diff <p1> <merge>` 为 884 行）。因此 `run_commit_diff_tree` 在存在首父时显式执行 `git diff-tree --no-commit-id -r -M <mode> -z <parent1> <commit>`，仅根提交使用 `--root <commit>`，确保语义严格等于首父 diff。
- 检查结果（均已实跑退出码 0）：
  - `cargo fmt --all --check`：通过（0 diff）。
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warning）。
  - `cargo test -p conflua-workspace -p conflua-http --locked`：通过（`conflua-workspace` 19 passed / 0 failed；`conflua-http` lib 72 passed、`external_session_and_guards` 2 passed、`http_boundaries_and_static` 5 passed、`protocol_and_lifecycle` 6 passed，doc-tests 0 failed）。
  - `git diff --check -- crates/`：通过（无空白/格式问题）。
- 风险与阻塞：无；`worktree.rs` 存在 1 行 `pub(crate)` 可见性调整（复用现有 `normalize_git_ref_name`），请验收审查确认。
