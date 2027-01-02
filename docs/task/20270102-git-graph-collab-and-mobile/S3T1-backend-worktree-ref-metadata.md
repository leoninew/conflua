# Task / 子任务 S3T1：backend-worktree-ref-metadata

最后修改时间: 2027-01-02 17:45:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-collab-and-mobile.md](../../intent/20270102-git-graph-collab-and-mobile.md)
  - 总计划：[20270102-git-graph-collab-and-mobile.md](../../plan/20270102-git-graph-collab-and-mobile.md)（频道任务 `T12` / `0SQEQ743G07Y8`，父任务 `T11`）
- **交付目标与验收**：完成 `A01`，在不破坏任何既有 API 契约的前提下，为 `GET /workspace/git/refs`、`GET /workspace/git/log`、`GET /workspace/git/commits/{sha}` 中的本地分支引用注入可选 `checkedOutWorktree` 元数据。
- **可写文件边界**（严禁触碰 `web/` 与执行 `git commit`）：
  - `crates/conflua-workspace/src/dto.rs`
  - `crates/conflua-workspace/src/local_git_history.rs`
  - `crates/conflua-workspace/src/service.rs`
  - `crates/conflua-http/src/routes/misc.rs`（仅当需补 HTTP 路由集成测试时）
- **精确契约与实施要求**：
  1. 在 `crates/conflua-workspace/src/dto.rs` 新增：
     ```rust
     #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
     #[serde(rename_all = "camelCase")]
     pub struct WorkspaceGitCheckedOutWorktree {
         pub root_id: Option<String>,
         pub channel_id: Option<String>,
         pub channel_name: Option<String>,
         pub label: String,
         pub is_main: bool,
         pub is_current_root: bool,
     }
     ```
     并在 `WorkspaceGitRefItem` 与 `WorkspaceGitCommitRef` 新增：
     ```rust
     #[serde(default, skip_serializing_if = "Option::is_none")]
     pub checked_out_worktree: Option<WorkspaceGitCheckedOutWorktree>,
     ```
  2. 在 `crates/conflua-workspace/src/local_git_history.rs` / `service.rs` 中实现 Worktree 分支映射与注入辅助方法：
     - 对 `current_root.path` 实时执行 `git worktree list --porcelain`（复用 `parse_worktree_list_porcelain`，避免受短期缓存陈旧影响；非 Git 仓或命令失败时静默降级为空映射，不阻塞原有响应）；
     - 将每个检出本地分支的 worktree（跳过 detached / bare / prunable）经 `normalize_workspace_identity(&wt.path)` 与房间 `roots: &[WorkspaceRoot]` 逐一匹配：
       - 命中 `root`：`root_id: Some(root.root_id.clone())`、`channel_id: root.channel_id.clone()`、`channel_name: root.channel_name.clone()`、`label: root.label.clone()`、`is_main: root.kind == WorkspaceRootKind::Main`、`is_current_root: root.root_id == current_root.root_id`；
       - 未命中 `root`（外部 linked worktree）：`root_id: None`、`channel_id: None`、`channel_name: None`、`label: 目录 basename（回退 "worktree"）`、`is_main: false`、`is_current_root: false`（不泄露外部主机绝对路径）；
     - 在 `WorkspaceService::git_refs`、`git_log`、`git_commit_detail` 中，仅对 `kind == WorkspaceGitRefKind::Local` 的 `WorkspaceGitRefItem` / `WorkspaceGitCommitRef` 填充 `checked_out_worktree`；`Remote` 与 `Tag` 始终为 `None`（序列化时省略）。
  3. 补齐 Rust 单元测试与 HTTP 路由测试，覆盖：
     - 主仓根视角下：主分支 `is_main=true, is_current_root=true`，Worktree 频道分支携带 `root_id`/`channel_id`/`channel_name` 且 `is_current_root=false`；
     - Worktree 频道视角下：自身分支 `is_current_root=true`，主仓分支 `is_main=true, is_current_root=false`；
     - 外部 linked worktree（未注册为 Conflua 频道）：`root_id=None, channel_id=None`，`label` 仅为目录名且不含绝对路径；
     - 未检出本地分支、远程分支、Tag 的 `checkedOutWorktree` 在 JSON 中省略。
- **必跑检查入口**：
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p conflua-workspace -p conflua-http --locked`

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `86e3bdfd`，未执行 `git commit`，未触碰 `web/` 下任何文件）
- **实际变更文件（4 个 Rust 文件，严格在可写范围内）**：
  - `crates/conflua-workspace/src/dto.rs`：新增 `WorkspaceGitCheckedOutWorktree { root_id, channel_id, channel_name, label, is_main, is_current_root }`（`camelCase`），在 `WorkspaceGitRefItem` 与 `WorkspaceGitCommitRef` 各自新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub checked_out_worktree: Option<WorkspaceGitCheckedOutWorktree>`。
  - `crates/conflua-workspace/src/local_git_history.rs`：
    - 新增 `checked_out_worktrees_by_branch`：实时执行 `git worktree list --porcelain`（复用 `parse_worktree_list_porcelain`，命令失败时静默降级为空映射），通过 `normalize_workspace_identity`（同时兼容词法路径与 `canonicalize` 真实路径）与房间 `roots` 匹配；命中时填充 `root_id`/`channel_id`/`channel_name`/`label`/`is_main`/`is_current_root`，外部未注册 linked worktree `root_id`/`channel_id`/`channel_name` 为 `None`、`label` 仅取目录 basename（兜底 `"worktree"`，绝不暴露主机绝对路径）；
    - 新增 `apply_checked_out_worktrees_to_ref_items` 与 `apply_checked_out_worktrees_to_commit_refs`：仅对 `WorkspaceGitRefKind::Local` 分支注入，`Remote` 与 `Tag` 始终为 `None`（JSON 省略）；
    - 补充单元测试 `checked_out_worktree_metadata_covers_main_channel_external_and_omits_others`，覆盖主仓根视角、Worktree 频道视角、外部未注册 linked worktree（含不暴露绝对路径断言）、detached worktree 以及未检出分支/Remote/Tag 省略。
  - `crates/conflua-workspace/src/service.rs`：在 `WorkspaceFilesService::git_refs`、`git_log`、`git_commit_detail` 中按需（仅当响应包含本地分支引用时）一次性解析并注入 `checked_out_worktree`。
  - `crates/conflua-http/src/routes/misc.rs`：新增 HTTP 集成测试 `workspace_git_checked_out_worktree_metadata_http_contract`，基于真实房间、活跃 Worktree 频道与外部 linked worktree，验证 `GET /git/refs`、`GET /git/log`、`GET /git/commits/{sha}` 在主仓与 Worktree 频道双视角下的完整 camelCase JSON 契约与字段省略语义。
- **契约核对**：已与并行更新的 `web/src/services/workspaceFilesApi.ts` 中 `WorkspaceGitCheckedOutWorktree` 类型及运行时守卫逐项核对一致，零破坏性变更。
- **检查结果（全部通过）**：
  - `cargo fmt --all --check`：通过（0 差异）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）
  - `cargo test -p conflua-workspace -p conflua-http --locked`：通过（`conflua-workspace` 33 passed；`conflua-http` 85 unit + 16 integration = 101 passed；总计 134 passed, 0 failed）
- **风险与阻塞**：无
