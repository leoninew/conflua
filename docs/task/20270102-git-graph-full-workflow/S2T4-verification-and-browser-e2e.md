# Task / 子任务 S2T4：verification-and-browser-e2e

最后修改时间: 2027-01-02 17:35:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-full-workflow.md](../../intent/20270102-git-graph-full-workflow.md)
  - 总计划：[20270102-git-graph-full-workflow.md](../../plan/20270102-git-graph-full-workflow.md)（Rev 1，对应频道任务 `T10` / `0SQE87JH007B8`，父任务 `T6`）
- **交付目标与验收**：完成 `A05`——对 `S2T1`–`S2T3` 进行真实 diff 独立审查、运行全仓 Rust/Web/Python 质量门禁，并在隔离 `conflua-server`（配本地 bare remote）+ Vite 前端开发服务器环境通过 Chrome DevTools MCP 完成 Stage 2 完整写工作流端到端集成测试，归档 `docs/verification/20270102-git-graph-full-workflow.md`。
- **可写范围与前置依赖**：
  - 前置依赖：`S2T1`（`T7` / `0SQE810DG07PA`）与 `S2T3`（`T9` / `0SQE84XA804AM`）。
  - 可写文件范围：验证文档 `docs/verification/20270102-git-graph-full-workflow.md` 及本任务书证据。
- **实施步骤与检查入口**：
  1. 核验真实 diff 与前后端契约一致、严禁裸 `--force`、防注入与 `GIT_EDITOR=true` 非交互安全、移动端零改动。
  2. 运行全仓门禁（Rust fmt/clippy/test、Web typecheck/lint/format/test、Python check/test、`git diff --check`）。
  3. 隔离浏览器端到端实测（**严禁干扰宿主 `9081` 端口与生产库**）：
     - 创建临时本地 bare remote + 测试工作仓库（多分支、制造可复现 Rebase 冲突的提交、未提交含 untracked 修改）；
     - 独立端口启动隔离 `conflua-server`（`19081`）与 Vite dev server（`19080`），通过 Chrome DevTools MCP 实测：
       1. Uncommitted 行右键 `Stash Changes`（含 untracked）→ 图谱出现 `stash@{0}` 节点 → 点击查看详情并打开 `stash-diff` Tab → 右键 `Apply` / `Drop` 闭环；
       2. Commit 右键 `Add Tag`（附注 Tag + 勾选推送）→ Tag 徽标右键 `View Tag Details` / `Delete Tag`（含删远端）；
       3. 左侧变更列表 `Amend` 勾选自动预填 HEAD 提交消息并完成 Amend 提交；
       4. Amend 后 Push 遇 non-fast-forward → 弹窗二次确认执行 `--force-with-lease` 成功推送；
       5. Commit 右键 `Revert Commit`、Branch 右键 `Rename Branch`、`Push Branch`、`Reset (Soft/Mixed)` 验证；
       6. 触发 `Rebase` 冲突 → 顶部冲突横幅出现且 `Continue` 禁用 → 解决冲突文件并暂存 → `Continue` 变为可用并一键完成 Rebase；
       7. Console 0 错误、Network 0 个 5xx；测试后清理 `19081`/`19080` 进程与临时目录。
  4. 生成并归档 `docs/verification/20270102-git-graph-full-workflow.md`，向 `@产品` 汇报。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `d9ffafbf`）
- 实际变更与偏差：
  - 新增并归档独立验证报告：[docs/verification/20270102-git-graph-full-workflow.md](../../verification/20270102-git-graph-full-workflow.md)（审查状态 `Accepted`），同步更新本任务书与总计划审查记录；未改动任何业务代码，未执行 `git commit`。
  - 首轮真实 Diff 审查与 Chrome DevTools E2E 拦截 4 项缺陷（干净工作区隐藏提交框与 Amend、`Conflicted` 分组缺 `Stage` 入口、冲突暂存刷新后 `lastConflictFiles` 残留致 `Continue` 保持禁用、选中 Stash 执行 `Drop`/`Pop`/`Stash Branch` 并发触发 `/stashes/0 [404]`）及 1 项英文标题大小写建议；`@产品` 定点修复并补单测后，二轮复核 diff、重跑 Web 门禁并在隔离环境 Chrome DevTools 全部回归通过。
- 检查结果：
  - `git diff --check`：通过（`MobileWorkspaceBrowser.vue`、`MobileWorkspaceViewer.vue`、`RoomPage.vue` 零改动）。
  - Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 通过（42 suites：**578 passed / 0 failed / 4 ignored**）。
  - Web：`pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` 通过（二轮修复后复跑全绿：**246 files / 1651 tests passed**）。
  - Python：`mypy`、`ruff check .`、`ruff format --check .`、`pytest tests/unit/packaging scripts/test_agent.py` 通过（**217 passed, 2 skipped**）。
  - Chrome DevTools MCP 隔离写工作流端到端集成测试（`127.0.0.1:19081` + `127.0.0.1:19080`，双 bare remote `origin` / `backup`）：两轮覆盖 Stash（push `-u` / detail / `stash-diff` Monaco / Apply / Drop 0 报错）、Tag（附注+多 Remote 推送 / View Tag Details / 同步删本地+远端）、干净工作区 0 暂存 Amend + `non_fast_forward` `--force-with-lease` 强推、Revert、Reset（Soft/Mixed/Hard 分级警告与 Mixed 执行）、Detached HEAD Checkout、Branch Rename / Push `-u` / Delete Remote / `-d` 回落 `-D`、以及 Rebase 冲突在 `Conflicted` 点 `+` 暂存后立即可用 `Continue` 非交互完成；Console 0 非预期报错 / 0 个 404，Network 0 个 5xx，后端 0 panic；临时进程与临时目录均已清理，宿主 `9081`（PID `29384`）完好。
- 风险与阻塞：无阻塞项；剩余非阻塞关注点见验证报告。
