# Task / 子任务 T05：verification-and-commit

最后修改时间: 2027-01-02 01:13:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`、`docs/plan/20270102-default-direct-room-and-mcp-tasks.md`（Rev 1，对应频道任务 `T33`，父任务 `T1`）
- **交付目标与验收**：对意图 1（`T01`–`T04`）进行独立真实 diff 审查、全仓质量门禁实测与 `A01`–`A07` 逐条核验，产出验证报告并完成意图 1 独立提交。
- **可写范围与前置依赖**：
  - 前置依赖：`T03`（频道 `T28`）、`T04`（频道 `T29`）
  - 建议角色：独立验收审查 + 提交收口
  - 可写文件边界：`docs/verification/20270102-default-direct-room-and-mcp-tasks.md`（仅审查发现范围内缺陷时定向修复对应文件）
- **实施步骤与检查入口**：
  1. 审查 `git status` 与全部真实 `git diff`，重点核对双库 `0010` 迁移、两启动入口幂等初始化、系统项目硬保护、跨项目 `tasks.rs` 外键与归档守卫及前端置顶本地化逻辑。
  2. 独立运行全仓门禁：`make check`、`make test`、`git diff --check`。
  3. 逐条核对验收标准 `A01`–`A07`，写入验证报告 `docs/verification/20270102-default-direct-room-and-mcp-tasks.md`。
  4. 确认全绿并更新状态后，按 `commit` Skill 规范仅暂存本意图变更并完成独立 `git commit`，解锁意图 2（`T2`）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`develop @ 09b46b0c`（未修改 Python `src/`，未修改 `crates/conflua-workspace`，未改动 `web/pnpm-lock.yaml`，未执行 `git commit` / `git push`）
- 实际变更与偏差：
  - 独立审阅 `T01`–`T04` 全部 57 个修改文件与新增文件（含双库 `0010` 迁移、`bootstrap.rs`、HTTP 护栏与跨项目 `tasks.rs`、CLI/MCP `catalog.json`、Skill 与 Web 前端护栏）。
  - 首轮审查打回并推动完成 2 项 A02 定向修复：① `crates/conflua-http/src/state.rs` 4 个 `attach_room*_repository_key*` 方法统一短路 `room.is_direct()` 置 `None`（消除跨设备项目穿梭/快照/成员元数据泄漏）并补真实 Git 仓库回归单测 `direct_room_inside_git_repo_never_leaks_repository_key`；② `crates/conflua-storage/src/repo/rooms/bootstrap.rs` 双库复活软删人类成员（对齐无过滤唯一索引 `members_human`）且 `legacy_match` 先做 `normalize_dir_lexical`，并补回归单测 `ensure_default_direct_room_revives_soft_deleted_human_and_matches_unnormalized_legacy_path`。
  - 产出独立验证报告 [docs/verification/20270102-default-direct-room-and-mcp-tasks.md](../../verification/20270102-default-direct-room-and-mcp-tasks.md)（状态：`Accepted`）。
  - 偏差说明：按分工与指令，验收角色不自行执行 `git commit` / `git push`，提交收口交由主责统筹复核后按 `/commit` 规范执行。
- 检查结果（复验实跑）：
  - `make check`：通过（exit 0，`mypy` 14 files、`ruff check`/`format` 1043 files、`web` `vue-tsc`/`eslint`/`prettier`、`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿）
  - `make test-python`：通过（`219 passed in 5.20s`）
  - `make test-web`：通过（Vitest `234 files / 1556 passed`）
  - `cargo test --workspace --exclude conflua-workspace --locked`：通过（12 crates 共 `547 passed, 0 failed, 4 ignored`）
  - `cd web && corepack pnpm run build`：通过（`vue-tsc --build` + `vite build --mode release`，`4653 modules transformed`，`built in 30.67s`）
  - `git diff --check`：通过（exit 0）
- 风险与阻塞：无阻塞项；已知两项环境/基线说明已记入验证报告：① 本地未设置 `CONFLUA_TEST_POSTGRES_URL`，PG `0010` 与 `bootstrap` 已通过 SQL 切分单测及对照 `0001/0004/0006/0009` Schema 人工审计，实库执行待 PG 环境补跑；② 未改动的 `crates/conflua-workspace/src/local_git_history.rs:1386` 存在 macOS `/var -> /private/var` 软链基线既有单测失败（`1fef9f01` 引入），按主责口径维持在本意图范围外。
