# Task / 子任务 P2T3：changes-list-stage-and-commit

最后修改时间: 2027-01-01 23:21:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270101-desktop-git-graph.md](../../intent/20270101-desktop-git-graph.md)
  - 总计划：[20270101-desktop-git-graph.md](../../plan/20270101-desktop-git-graph.md)（第 3 节，对应频道任务 `T9` / `0SQ6FXGY404D4`，父任务 `T6`）
- **交付目标与验收**：完成 `A07`，后端补齐 `stage / unstage / discard / commit` 4 个受控接口，前端升级 PC 桌面端 `WorkspaceChangesList.vue` 支持按文件/全量暂存、取消暂存、放弃未提交改动（强二次确认）与填写 Commit Message 提交，提交后自动刷新 `Git Graph`；移动端保持只读零回归。
- **可写范围与前置依赖**：
  - 前置依赖：`P2-T1`（`T7`）验收通过后启动；实施顺序为「后端接口（`后端开发`，可与 `P2-T2` 并行）→ 前端 UI 闭环（`前端开发`）」。
  - 后端可写范围：`crates/conflua-workspace/src/{dto.rs,errors.rs,local_git_write.rs,service.rs,lib.rs}`、`crates/conflua-http/src/routes/misc.rs`（或 workspace git 路由子模块）及测试。
  - 前端可写范围（严禁修改 `MobileWorkspaceBrowser.vue`、`MobileWorkspaceViewer.vue`）：
    - `web/src/services/workspaceFilesApi.ts`（新增 `postWorkspaceGitStage`、`postWorkspaceGitUnstage`、`postWorkspaceGitDiscard`、`postWorkspaceGitCommit`）
    - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`（暴露 `gitGraphRevision` 计数器或轻量事件钩子，提交/变更写操作成功后自增触发已打开的 `Git Graph` Tab 自动刷新）
    - `web/src/domains/workspace/WorkspaceChangesList.vue`（按 `Conflicted / Staged / Changes` 分组、单文件与整组 `+`/`-` 操作、单文件 Discard 强二次确认弹窗、Commit Message 输入框与提交按钮，复用忙碌 Agent 确认护栏）
    - `web/src/domains/workspace/WorkspaceGitGraphView.vue`（监听 `workspace.gitGraphRevision` 自动刷新）
    - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 配套前端单测：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/workspaceComponents.test.ts`、`web/tests/domains/workspace/workspaceChangesActions.test.ts`（新建）
- **实施步骤与检查入口**：
  1. 后端落地 `POST /api/room/{room_id}/workspace/git/{stage,unstage,discard,commit}`：
     - 全部走 `LocalWorkspaceGitWriter` 按根串行锁与严格路径校验（拦截 `..`、绝对路径、`.git`）；
     - `unstage` 兼容 unborn HEAD（无 `HEAD` 时用 `git rm --cached -r --`）与常规仓（`git reset HEAD --`）；
     - `discard` 仅接收显式非空 `paths`，对已跟踪文件执行 `git restore --worktree -- <path>`（或 `checkout --`），对未跟踪文件校验沙箱路径后删除，**严禁 `git reset --hard` 与全仓清空**；
     - `commit` 校验非空消息，经 `stdin`（`git commit -F -`）传入，无暂存变更返回 `422 workspace_git_nothing_to_commit`。
  2. 前端升级 `WorkspaceChangesList.vue`：保持桌面端紧凑层级与键盘可达，提供 `Conflicted` / `Staged` / `Changes` 分组、全量与单文件暂存/取消暂存、放弃改动强二次确认（清晰列明文件名与不可恢复警告，叠加忙碌 Agent 确认）及 Commit 表单；提交成功后清空输入、刷新变更列表并触发 `Git Graph` 自动刷新。
  3. 必跑检查：后端 `cargo fmt/clippy/test` + 前端 `typecheck/lint/format/test`（特别核验移动端测试零回归）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `595f908a`，未执行 `git commit`）
- 后端部分实际变更文件（严格限定 `crates/`，未触及 `web/`）：
  - `crates/conflua-workspace/src/errors.rs`：新增 `git_nothing_to_commit`（`422 workspace_git_nothing_to_commit`）。
  - `crates/conflua-workspace/src/local_git_write.rs`：新增 `MAX_GIT_WRITE_PATHS`（500）、`MAX_GIT_COMMIT_MESSAGE_LEN`（16384）、`validate_write_paths`、`remove_untracked_sandbox_target`，以及持 `WorkspaceGitWriteLock`（10s 本地超时、`GIT_TERMINAL_PROMPT=0`）的 4 个方法：
    - `git_stage`：`all=true` 执行 `git add -A`，否则 `git add -A -- <paths...>`（支持暂存已删除跟踪文件）。
    - `git_unstage`：常规仓执行 `git reset HEAD -- [<paths...>]`；unborn HEAD 兼容（无暂存变更时 `all=true` 安全 no-op，否则 `git rm --cached -r -f -- .`；指定路径用 `git rm --cached -r -f --ignore-unmatch -- <paths...>`）。
    - `git_discard`：严禁 `reset --hard` 与全仓清空；仅接受显式非空 `paths`，**在持 `WorkspaceGitWriteLock` 后**经 `resolve_nofollow_sandbox_path` 仅校验父目录并拼接叶子（绝不对叶子符号链接调用 `canonicalize()`，消除 TOCTOU 与符号链接误删目标文件缺陷）；遇冲突路径前置返回 `409 workspace_git_conflict`；纯未跟踪 `?` 走 `remove_untracked_sandbox_target`（识别 `is_symlink` 与 Windows `FILE_ATTRIBUTE_REPARSE_POINT`，目录符号链接/联接回退 `remove_dir`），已暂存无工作区修改条目（如 `A.`）安全保留，已跟踪工作区修改执行 `git --literal-pathspecs ... checkout -- <paths...>`。
    - `git_stage` / `git_unstage` / `git_discard` 所有接收用户路径的 `git` 命令均在最前添加 `--literal-pathspecs`，避免 `[...]`、`*`、`:(glob)*` 被解释为 pathspec 通配符/魔术字。
    - `git_commit`：校验非空/无 NUL/限长 16384 字符；冲突态返回 `409 workspace_git_conflict` + `details.conflictedFiles`，无暂存且无进行中操作返回 `422 workspace_git_nothing_to_commit`，通过 `stdin` 执行 `git commit -F -`。
    - 补齐覆盖 unborn/常规仓、删除文件暂存、弃改与保留已暂存新文件、路径穿越/`.git` 拦截、空消息/空暂存/冲突态、**未跟踪符号链接/Windows 目录联接无解引用删除**（实跑 `mklink /J` 确认仅删联接、保留目标目录文件；当前 Windows 宿主无普通用户文件符号链接权限，已显式说明）及 **`pages/[id].vue` / `*` / `:(glob)*` 字面 pathspec** 的单元测试。
  - `crates/conflua-workspace/src/service.rs`、`crates/conflua-workspace/src/lib.rs`：暴露 `git_stage`、`git_unstage`、`git_discard`、`git_commit` 并导出新常量。
  - `crates/conflua-http/src/routes/misc.rs`：挂载 4 个 `POST` 路由 `/room/{room_id}/workspace/git/{stage,unstage,discard,commit}`（全部 `camelCase` + `deny_unknown_fields`、`spawn_blocking` 执行，统一返回 `WorkspaceGitWriteResult`），并补齐 HTTP 路由集成测试。
- 前端部分实际变更文件（严格限定 `web/`，未触碰 `crates/` 与 `MobileWorkspace*.vue`）：
  - `web/src/services/workspaceFilesApi.ts`：新增 `postWorkspaceGitStage`、`postWorkspaceGitUnstage`、`postWorkspaceGitDiscard`（校验显式非空 `paths`，绝不提供 `all`）、`postWorkspaceGitCommit`（校验非空 `message`），均复用 `apiClient` 与 `isWorkspaceGitWriteResult` 契约守卫。
  - `web/src/domains/workspace/useWorkspaceMultiRoot.ts`：新增 `gitGraphRevision` ref 与 `notifyGitGraphChanged()` 方法，用于写操作/提交后联动刷新已打开的 `Git Graph` Tab。
  - `web/src/domains/workspace/WorkspaceGitGraphView.vue`：监听 `workspace.gitGraphRevision` 变化自动调用 `gitGraph.refresh()`。
  - `web/src/domains/workspace/WorkspaceChangesList.vue`：升级 PC 桌面端左侧变更列表——`Conflicted / Staged / Changes` 分组（支持双态 `MM` 与旧 fixture 兼容，无「全部放弃改动」按钮）、单文件/整组暂存与取消暂存、独立 Commit Message 表单（支持 `Ctrl/Cmd + Enter`、无暂存/空白/冲突/忙碌禁用）、复用 `WorkspaceGitActionConfirmDialog`（Discard 一律危险态强二次确认，所有写操作含忙碌 Agent 确认、按根防连点与错误原文透传），提交成功后刷新变更列表、相关工作区 Diff Tab 与 `Git Graph`。
  - `web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：补齐全部 `workspace.changes.*` 中英键与默认兜底文案。
  - 测试：`workspaceFilesApi.test.ts`（10 passed）、`workspaceComponents.test.ts`（12 passed）、`workspaceGitGraphView.test.ts`（6 passed）、新建 `workspaceChangesActions.test.ts`（2 passed）。
- 检查结果（均已实跑退出码 0）：
  - 后端：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p conflua-workspace -p conflua-http --locked`（`conflua-workspace` lib 26/26、`conflua-http` lib 75/75 + 集成测试 2+5+6）、`git diff --check -- crates/` 全绿。
  - 前端：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`（`215 passed (215)`，`1468 passed (1468)`，含移动端 9+13+5 与 `i18n` 4 全绿）、`git diff --check -- web/` 全绿。
- 风险与阻塞：等待 `验收审查` 完成 `P2-T3` 前端审查与后端复审后收口提交并启动 `P2-T4`。
