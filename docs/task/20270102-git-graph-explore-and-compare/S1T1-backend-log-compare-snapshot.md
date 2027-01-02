# Task / 子任务 S1T1：backend-log-compare-snapshot

最后修改时间: 2027-01-02 15:56:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-explore-and-compare.md](../../intent/20270102-git-graph-explore-and-compare.md)
  - 总计划：[20270102-git-graph-explore-and-compare.md](../../plan/20270102-git-graph-explore-and-compare.md)（Rev 1，对应频道任务 `T2` / `0SQDVR0DG07Q6`，父任务 `T1`）
- **交付目标与验收**：完成 `A01`——在 100% 向后兼容既有接口的前提下，扩展 `git/log`、`git/commits/{sha}`、`git/commits/{sha}/diff`，并新增 `git/commits/{sha}/file`、`git/compare`、`git/compare/diff` 只读接口及单元/HTTP 集成测试。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `S1T2` 并行实施）。
  - 可写文件范围（仅限 Rust 后端，严禁触碰 `web/`）：
    - `crates/conflua-workspace/src/dto.rs`
    - `crates/conflua-workspace/src/path_policy.rs`（如需新增常量如 `MAX_GIT_LOG_BRANCHES` / `MAX_GIT_AUTHOR_LEN`）
    - `crates/conflua-workspace/src/local_git.rs`（如有需复用的工作区读文件/行统计辅助）
    - `crates/conflua-workspace/src/local_git_history.rs`
    - `crates/conflua-workspace/src/service.rs`
    - `crates/conflua-http/src/routes/misc.rs`
- **实施步骤与检查入口**：
  1. 在 `dto.rs` 新增：
     - `WorkspaceGitLogOrder`（`Topo` / `Date` / `AuthorDate`，serde `kebab-case`）；
     - `WorkspaceGitCommitDetailResponse` 补 `parent_index: usize`、`parent_sha: Option<String>`；
     - `WorkspaceGitCommitDiffResponse` 补 `parent_index: usize`；
     - `WorkspaceGitCommitFileResponse`（`rootId`, `sha`, `shortSha`, `path`, `content`, `size`, `isBinary`, `truncated`, `encoding`, `lineEnding`, `languageHint`）；
     - `WorkspaceGitCompareResponse`（`rootId`, `baseSha`, `headSha`, `headIsWorking`, `baseCommit`, `headCommit`, `files`, `totalFiles`, `truncated`, `stats`）；
     - `WorkspaceGitCompareDiffResponse`（`rootId`, `baseSha`, `headSha`, `headIsWorking`, `path`, `oldPath`, `status`, `languageHint`, `originalExists`, `modifiedExists`, `originalContent`, `modifiedContent`, `isBinary`, `truncated`, `unifiedDiff`）。
  2. 在 `local_git_history.rs` 与 `service.rs` 实现：
     - `git_log` 支持多分支 `branches: &[String]`（兼容旧 `branch` 合并去重，最多 20 项，超出 422 `validation_error`）、`order`（`--topo-order` / `--date-order` / `--author-date-order`）、`first_parent`（`--first-parent`）、`author`（`--fixed-strings --regexp-ignore-case --author=<author>`，最大 200 字符禁 NUL）、`path`（`normalize_relative_path(raw, false)`，附带 `--follow -- <path>`；单文件重命名历史可追踪，目录路径不报错）；当 `author` 或 `path` 非空时不触发精确 SHA 回退；多分支筛选时若任一分支为远端分支则展示远端徽标，`is_commit_in_scope` 校验任一选中分支祖先关系。
     - `git_commit_detail` 与 `git_commit_diff` 支持 `parent_index: usize`（默认 `0`；根提交仅允许 `0`，有父提交时必须 `< parents.len()`，越界统一返回 `422 validation_error`），使用 `parents[parent_index]` 进行 `diff-tree` 与 blob 读取。
     - `git_commit_file`：读取 `<resolved_sha>:<rel_path>` 只读快照（复用 `read_rev_blob` 与 2 MiB 守卫、用 `git cat-file -s` 获取真实 blob 字节大小，`detect_binary` 与 `detect_line_ending`，不存在返回 `404 workspace_file_not_found`）。
     - `git_compare` 与 `git_compare_diff`：支持 `base`（有效 commit SHA）对比 `head`（有效 commit SHA 或字面量 `"WORKING"`）；`head=WORKING` 时对比 `<base>` 与当前工作区（含 staged + unstaged + untracked 文件，遵循沙箱路径校验与 2 MiB/二进制/截断守卫，忽略 `.git` 路径；重命名识别 `-M`）。
  3. 在 `crates/conflua-http/src/routes/misc.rs` 挂载新路由并扩展既有查询参数解析与校验（含 422/404/403 负向路径测试）：
     - `GET /room/{room_id}/workspace/git/commits/{sha}/file`
     - `GET /room/{room_id}/workspace/git/compare`
     - `GET /room/{room_id}/workspace/git/compare/diff`
  4. 补充充分的单元测试（`local_git_history.rs`）与 HTTP 集成测试（`misc.rs`）：多分支合并去重、三种排序、`first_parent`、按作者过滤、单文件重命名 `--follow` 与目录路径过滤、Merge 提交 `parent_index=0/1` 及越界 422、`commits/{sha}/file` 文本/二进制/截断/404、`git/compare` 与 `/compare/diff`（双 Commit 重命名/删改 + `head=WORKING` 含 untracked 与防穿越）。
  5. 必跑检查：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test -p conflua-workspace -p conflua-http --locked`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `15909926`，未执行 `git commit`，未触碰 `web/` 下任何文件）
- **实际变更文件（6 个 Rust 文件，严格在可写范围内）**：
  - `crates/conflua-workspace/src/path_policy.rs`：新增 `MAX_GIT_LOG_BRANCHES = 20`、`MAX_GIT_AUTHOR_LEN = 200`、`MAX_GIT_PATH_LEN = 2000`。
  - `crates/conflua-workspace/src/dto.rs`：新增 `WorkspaceGitLogOrder`（`kebab-case`：`topo` / `date` / `author-date`）、`WorkspaceGitLogOptions`、`WorkspaceGitCommitFileResponse`、`WorkspaceGitCompareResponse`、`WorkspaceGitCompareDiffResponse`；在 `WorkspaceGitCommitDetailResponse` 补齐 `parent_index` / `parent_sha`，在 `WorkspaceGitCommitDiffResponse` 补齐 `parent_index`（全部 `camelCase`）。
  - `crates/conflua-workspace/src/local_git.rs`：暴露 `count_text_lines`、`read_worktree_blob`、`read_rev_blob_with_size`（基于 `git cat-file -t` / `-s` 返回真实 blob 字节数并保留 2 MiB 守卫）。
  - `crates/conflua-workspace/src/local_git_history.rs`：
    - 扩展 `git_log` 支持多分支 `branches`（合并兼容旧 `branch`、去空项并去重、超 20 项返回 `422 validation_error`、非法 ref 返回 `422 workspace_git_invalid_ref`、缺失 ref 返回 `404 workspace_git_ref_not_found`）、`order`（`--topo-order` / `--date-order` / `--author-date-order`）、`first_parent`（`--first-parent`）、`author`（`--fixed-strings --regexp-ignore-case --author=<author>`）、`path`（`normalize_relative_path(raw, false)` + `--follow -- <path>`）；`author` / `path` 非空时关闭精确 SHA 回退；多分支模式下 `is_commit_in_scope` 校验任一选中分支祖先关系，选中任一远端分支即保留远端徽标；
    - 扩展 `git_commit_detail` / `git_commit_diff` 支持 `parent_index`（根提交仅允许 `0`，非根提交要求 `< parents.len()`，越界统一返回 `422 validation_error`）；
    - 新增 `git_commit_file`（读取 `<sha>:<path>` 只读快照，支持二进制/2 MiB 截断守卫、`cat-file -s` 真实大小与换行符检测，不存在返回 `404 workspace_file_not_found`）；
    - 新增 `git_compare` / `git_compare_diff`（支持双 Commit `-M` 重命名识别与 `head=WORKING` 模式，合并 `git status --porcelain=v2 -z -uall` 中的 untracked 文件、沙箱安全读取并统计文本行数与识别二进制，过滤 `.git` 路径）；
    - 补充 3 组专项单元测试覆盖上述正负向场景。
  - `crates/conflua-workspace/src/service.rs`：透传扩展参数并新增 `git_commit_file`、`git_compare`、`git_compare_diff` 服务入口。
  - `crates/conflua-http/src/routes/misc.rs`：扩展 `workspace_git_log`、`workspace_git_commit_detail`、`workspace_git_commit_diff` 查询参数解析与校验，挂载 `GET /room/{room_id}/workspace/git/commits/{sha}/file`、`GET /room/{room_id}/workspace/git/compare`、`GET /room/{room_id}/workspace/git/compare/diff`，补充全套 HTTP 契约与 422/404/403 负向集成测试。
- **契约一致性说明（无破坏性偏差）**：
  - `git/compare` 在 `head=WORKING` 模式下，untracked 文件的 `status` 沿用既有 `WorkspaceGitFileStatus::Untracked`（JSON 序列化为 `"?"`，与既有 `git/changes`、`git/diff` 语义一致，避免与表示冲突的 `WorkspaceGitFileStatus::Unmerged` `"U"` 混淆；前端 `formatStatusLetter("?")` 自动渲染为 `U` 且 `statusTone("?")` 为 `untracked`）。
  - 全部新增/扩展接口均使用 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`core.quotepath=false`、参数防注入与 2 MiB / 512 KiB / 二进制 / 沙箱路径守卫。
- **检查结果（全部通过）**：
  - `cargo fmt --all --check`：通过（0 差异）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）
  - `cargo test -p conflua-workspace -p conflua-http --locked`：通过（`conflua-workspace` 30 passed；`conflua-http` unit 83 passed + integration 16 passed，总计 129 passed, 0 failed）
- **风险与阻塞**：无
