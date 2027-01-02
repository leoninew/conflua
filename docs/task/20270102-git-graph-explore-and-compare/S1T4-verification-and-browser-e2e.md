# Task / 子任务 S1T4：verification-and-browser-e2e

最后修改时间: 2027-01-02 16:30:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20270102-git-graph-explore-and-compare.md](../../intent/20270102-git-graph-explore-and-compare.md)
  - 总计划：[20270102-git-graph-explore-and-compare.md](../../plan/20270102-git-graph-explore-and-compare.md)（Rev 1，对应频道任务 `T5` / `0SQDVYGDW06ZK`，父任务 `T1`）
- **交付目标与验收**：完成 `A05`——对 `S1T1`–`S1T3` 进行真实 diff 独立审查、运行全仓 Rust/Web/Python 质量门禁与测试，并基于隔离 `conflua-server` + Vite 前端开发服务器 + Chrome DevTools MCP 执行真实浏览器端到端集成测试，归档 `docs/verification/20270102-git-graph-explore-and-compare.md`。
- **可写范围与前置依赖**：
  - 前置依赖：`S1T1`（`T2` / `0SQDVR0DG07Q6`）与 `S1T3`（`T4` / `0SQDVVJXG07AP`）。
  - 可写文件范围：验证文档 `docs/verification/20270102-git-graph-explore-and-compare.md`（审查发现缺陷时定向打回对应开发者，不越界大改业务代码）。
- **实施步骤与检查入口**：
  1. 审查真实 `git status --short`、`git diff --stat` 与关键源码 diff，核对 `A01`–`A04` 全部契约、安全守卫、i18n 与移动端零改动边界。
  2. 运行全仓门禁：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test --workspace --locked`
     - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
     - `git diff --check`
  3. 隔离环境浏览器端到端集成测试（**严禁干扰 9081 端口在线服务与生产库**）：
     - 在临时目录初始化含多分支、Merge 提交、重命名文件、未提交 staged/unstaged/untracked 变更的测试 Git 仓库；
     - 启动隔离 `conflua-server`（独立端口如 `19081` + 临时 SQLite/数据目录 + `CONFLUA_PLUGIN_SYNC__ENABLED=false`、`CONFLUA_REMOTE_ACCESS__ENABLED=false`）；
     - 启动 Vite 前端开发服务器（`VITE_API_PROXY_TARGET=http://127.0.0.1:19081`、`VITE_DEV_PORT=19080`）；
     - 用 Chrome DevTools MCP 打开页面、创建指向测试仓库的房间、打开 Git Graph，逐项实测：
       1. Uncommitted Changes 置顶虚线行展示与点击查看未提交文件；
       2. 多分支搜索多选、排序模式切换、First Parent 开关、Author/Path 筛选与一键定位 HEAD；
       3. 双 Commit 对比（含与 Working Tree 对比）、互换方向与打开 `commit-compare-diff` Tab；
       4. Merge Commit 多父切换（Parent 1 / Parent 2）与 Diff 核验；
       5. 详情面板底部/右侧切换、树形目录与扁平列表切换及文件名搜索；
       6. Commit 详情文件右键打开只读历史快照 Tab（`commit-file`）及左侧文件树右键「查看文件历史」联动；
       7. 检查 Console 零未捕获错误、Network 零 5xx 报错，清理临时后台进程与目录。
  4. 生成并填写 `docs/verification/20270102-git-graph-explore-and-compare.md`，向 `@产品` 汇报完整审查与实测结论。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `15909926`，未执行 `git commit`）
- **实际变更与偏差**：无越界业务代码修改；归档 [20270102-git-graph-explore-and-compare.md](../../verification/20270102-git-graph-explore-and-compare.md) 并同步更新总计划审查记录。首轮隔离浏览器 E2E 拦截 3 项前端缺陷（首开 Git Graph 未自动触发 `loadChanges` 导致 `Uncommitted Changes` 行缺失、退出对比残留 `compareAnchorSha` 锚点并吞掉首次 `Esc`、`onClearAllFilters` 未取消防抖定时器），经 `@产品` 定向修复后完成二轮复验闭环。
- **检查结果（终轮全绿）**：
  - `git diff --check`：通过
  - `cargo fmt --all --check` & `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）
  - `cargo test --workspace --locked`：通过（42 个测试套，575 passed / 0 failed / 4 ignored）
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`：通过（246 测试文件 / 1639 用例全绿）
  - Python `mypy` / `ruff check` / `ruff format --check` / `pytest`：通过（217 passed / 2 skipped）
  - 隔离 `conflua-server`（19081）+ Vite dev server（19080）+ Chrome DevTools MCP 两轮端到端实测通过（首开 Uncommitted 虚线行、多选分支/排序/First Parent/Author/Path/定位 HEAD 无防抖竞态、双 Commit & Working Tree 对比/互换/`commit-compare-diff` Tab/退出无残留与单次 Esc、Merge 多父切换、底/右分栏与拖拽调尺寸、树形目录与列表/过滤、`commit-file` 只读历史快照、文件树与变更列表右键单文件历史 `--follow` 重命名追踪、深色主题 + `zh-CN` 无裸键、Console 0 错误 0 警告、Network 0 个 5xx；临时进程与临时目录已清理，宿主 `9081` 完好）。
- **风险与阻塞**：无（验收结论 `Accepted`，可进入 Stage 1 提交收口）。
