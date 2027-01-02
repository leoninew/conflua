# Task / 子任务 P2T1：backend-git-write-executor-and-sync

最后修改时间: 2027-01-01 23:08:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（第 3 节，对应频道任务 `T7` / `0SQ6FVT1M06Y0`，父任务 `T6`）
- **交付目标与验收**：完成 `A05`，在阶段一闭环后扩展变更/引用状态元信息（`staged/unstaged/conflicted`、`upstream`、`ahead/behind`、`inProgressOp`、`busyAgents`），落地按根串行写锁的受控 Git 写执行器，并提供 `POST /git/fetch`、`pull`（默认 `--ff-only` 或显式常规 merge）、`push`（严禁 `--force`，支持首次 `-u`）。
- **可写范围与前置依赖**：
  - 前置依赖：`P1-T4`（`T5`）验收闭环后启动。
  - 可写文件范围（仅限后端 Rust 代码与测试，严禁触及 `web/`）：
    - `crates/conflua-workspace/src/dto.rs`
    - `crates/conflua-workspace/src/errors.rs`
    - `crates/conflua-workspace/src/local_git.rs`
    - `crates/conflua-workspace/src/local_git_history.rs`
    - `crates/conflua-workspace/src/local_git_write.rs`（新建：按根/公共 gitdir 串行写锁、ANSI 清理与 4 KiB stderr 截断、受控执行器、`fetch`/`pull`/`push`）
    - `crates/conflua-workspace/src/service.rs`、`crates/conflua-workspace/src/lib.rs`
    - `crates/conflua-http/src/error.rs`（支持 `WorkspaceFilesError` 可选结构化 `details` 透传 `gitStderr`/`conflictedFiles`）
    - `crates/conflua-http/src/routes/misc.rs`（或拆分 `workspace_git.rs` 子模块：注入 `busyAgents` 与挂载 3 个 POST 同步路由及集成测试）
- **实施步骤与检查入口**：
  1. 扩展 `parse_porcelain_v2_z` 解析 `# branch.upstream`、`# branch.ab +N -M` 及单文件 `indexStatus`/`worktreeStatus`/`staged`/`unstaged`/`conflicted`；检测 gitdir 下 `MERGE_HEAD`/`CHERRY_PICK_HEAD`/`rebase-merge`/`rebase-apply`/`REVERT_HEAD` 计算 `inProgressOp`。
  2. 在 `conflua-http` 结合 `storage.list_channels` + `storage.list_members` + `runtime_adapter`（与 `member_tree` 同源的实时 `presence`），为 `git/changes` 与 `git/refs` 注入目标根关联活跃频道的 `busyAgents` 列表。
  3. 在 `local_git_write.rs` 实现按根（及 linked worktree 公共 gitdir）排序加锁的 `WorkspaceGitWriteLock`，严守 `GIT_TERMINAL_PROMPT=0`、超时（远端 30s / 本地 10s）、防参数注入与绝不传递 `--force`/`--force-with-lease`。
  4. 落地 `POST /api/room/{room_id}/workspace/git/{fetch,pull,push}`，区分 `409 workspace_git_conflict`、`409 workspace_git_non_fast_forward` 与 `422 workspace_git_command_failed` 并保留原始 stderr 与 `conflictedFiles`。
  5. 用本地 `git init --bare` 远端补齐单元与 HTTP 路由集成测试（覆盖 fetch/prune、pull ff-only、pull 非快进 409、pull merge、pull 冲突 409、push、首次 push `-u`、无 upstream 拒绝、防注入、并发写锁串行化与 `busyAgents` 注入）。
  6. 必跑检查：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p conflua-workspace -p conflua-http --locked`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `1bca54a6`，未执行 `git commit`）
- 实际变更文件（严格限定后端 `crates/`，未触及 `web/`）：
  - `crates/conflua-workspace/src/dto.rs`：新增 `WorkspaceGitInProgressOp`（`kebab-case`：`"merge" | "cherry-pick" | "rebase" | "revert"`）、`WorkspaceBusyAgent`、`WorkspaceGitPullMode`、`WorkspaceGitWriteResult`；向 `WorkspaceGitFileChange` 追加 `indexStatus`、`worktreeStatus`、`staged`、`unstaged`、`conflicted`；向 `WorkspaceGitRootChanges` 与 `WorkspaceGitRefsResponse` 追加 `upstream`、`ahead`、`behind`、`inProgressOp`、`busyAgents`（及根变更的 `stagedCount`、`unstagedCount`、`conflictedCount`），均始终序列化输出。
  - `crates/conflua-workspace/src/errors.rs`：`WorkspaceFilesError` 增加可选 `details: Option<serde_json::Value>` 与 `with_details`；新增 `git_conflict`（409）、`git_non_fast_forward`（409）、`git_detached_head`（409）、`git_no_upstream`（422）、`git_remote_required`（422）、`git_command_failed`（422）。
  - `crates/conflua-workspace/src/path_policy.rs`：新增 `DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS`（10s）、`DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS`（30s）、`MAX_GIT_OUTPUT_BYTES`（4096）。
  - `crates/conflua-workspace/src/local_git.rs`：扩展 `parse_porcelain_v2_z` 解析 `# branch.upstream`、`# branch.ab` 与 `u XY ...` 冲突位及 `staged/unstaged/conflicted`；新增 `run_git_with_options`（固定 `GIT_TERMINAL_PROMPT=0`、Windows `CREATE_NO_WINDOW`、可配置超时与异步 `stdin` 写入，读命令保持 `GIT_OPTIONAL_LOCKS=0`）；新增 `ensure_git_repo`、`resolve_git_dir`、`resolve_git_common_dir`、`detect_in_progress_op`；`changes()` 在截断前统计全量 `stagedCount/unstagedCount/conflictedCount`。
  - `crates/conflua-workspace/src/local_git_history.rs`：复用 `local_git::ensure_git_repo`；`git_refs` 在 `head_sha.is_none()` 时仍调用 `read_refs` 以正确支持 orphan 分支场景，并填充 `upstream`、`ahead`、`behind`、`inProgressOp`。
  - `crates/conflua-workspace/src/local_git_write.rs`（新建）：实现进程内 `WorkspaceGitWriteLock`（基于 `Condvar` 的无 `unsafe`/无泄露拥有型 RAII 守卫，按规范化 `root:<id>` 与 `common:<gitdir_id>` 排序双锁防死锁，并带表容量闲置清理）；实现 `sanitize_git_output`（剥离 CSI/OSC/ESC ANSI 序列并按 UTF-8 字符边界截断至 4 KiB）；实现受控 `git_fetch`、`git_pull`（`ff-only` / `merge`）、`git_push`（严禁 `--force`/`-f`/`--force-with-lease`，支持首次 `-u` 自动选择 `origin` 或唯一 remote）及完整 bare remote/工作树并发锁/orphan 分支单测。
  - `crates/conflua-workspace/src/service.rs`、`crates/conflua-workspace/src/lib.rs`：暴露 `git_fetch`、`git_pull`、`git_push` 并导出新 DTO、锁类型、`sanitize_git_output` 与常量。
  - `crates/conflua-http/src/error.rs`：`workspace_error_response` 仅在 4xx 时透传 `err.details`，5xx 仍屏蔽内部细节与错误消息；补充单测。
  - `crates/conflua-http/src/routes/misc.rs`：新增 `load_roots_with_channels` 与 `collect_busy_agents_by_identity`（与 `member_tree` 同源读取 `storage.list_members` 中 `MemberKind::Agent && Presence::Busy`，按 `normalize_workspace_identity` 精确匹配主仓与各 Worktree 频道，零额外开销于其它工作区接口）；挂载 `POST /room/{room_id}/workspace/git/{fetch,pull,push}`（全部 `deny_unknown_fields`、`spawn_blocking` 执行），并补齐端到端集成测试。
- 实测捕获与修正：
  - 集成测试与单测裸仓夹具使用 `git init --bare -b main origin.git` 显式对齐初始默认分支，避免 `clone` 端未检出 `main`。
- 检查结果（均已实跑退出码 0）：
  - `cargo fmt --all --check`：通过（0 diff）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warning）
  - `cargo test -p conflua-workspace -p conflua-http --locked`：通过（`conflua-workspace` lib 23/23；`conflua-http` lib 74/74，集成测试 `external_session_and_guards` 2/2、`http_boundaries_and_static` 5/5、`protocol_and_lifecycle` 6/6，doc-tests 0 failed）
  - `git diff --check -- crates/`：通过
- 风险与阻塞：无；任务等待 `验收审查` 核验。
