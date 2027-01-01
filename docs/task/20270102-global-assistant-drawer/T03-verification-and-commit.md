# Task / 子任务 T03：verification-and-commit

最后修改时间: 2027-01-02 02:50:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-global-assistant-drawer.md`、`docs/plan/20270102-global-assistant-drawer.md`（Rev 1，对应频道任务 `T32`，父任务 `T10`）
- **交付目标与验收**：对意图 4（`T01`–`T02`）执行独立真实 diff 审查、全仓质量门禁实测，对照 `A01`–`A06` 产出验证报告并完成意图 4 独立提交。
- **可写范围与前置依赖**：
  - 前置依赖：`T02`（频道 `T27`）
  - 建议角色：独立验收审查 + 提交收口
  - 可写文件边界：`docs/verification/20270102-global-assistant-drawer.md`（仅审查发现范围内缺陷时定向修复对应文件）
- **实施步骤与检查入口**：
  1. 审查 `git diff`，重点核对顶栏入口显隐边界、桌面无遮罩不阻断左侧操作、抽屉与 `MemberActivityDrawer` 互斥、抽屉↔全屏流式无缝衔接、`contextRef` 路由过渡防过期、移动端软键盘安全区及切 PC 防串台。
  2. 独立运行全仓门禁：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run test && pnpm --dir web run build`、`make check`、`make test`、`git diff --check`。
  3. 逐条核对验收标准 `A01`–`A06`，写入 `docs/verification/20270102-global-assistant-drawer.md`。
  4. 确认全绿后按 `commit` Skill 规范执行意图 4 独立 `git commit`，至此 4 个意图全部独立验收并提交闭环。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：当前仓库 `develop @ a998e9ac`（严格隔离 `crates/`、`src/`、`web/pnpm-lock.yaml`，未自行执行 `git commit` / `git push`）
- 实际变更与偏差：
  - 完成 `T01`–`T02` 两轮独立真实 diff 审查：首轮打回 4 项实质缺陷（#1 `GlobalAssistantDrawer.handleOpenActivity` 覆写 `memberActivityStore.activeScope` 破坏原普通项目活动抽屉与 `activityIsDifferentScope`、#2 冷启动 `/` 与未解析直聊深链按钮闪现/误留、#3 `AppTooltip` 传错 `:shortcut-keys` 导致快捷键徽标缺失、#4 抽屉内开 Popover/Menu 时按 `Esc` 串关整个抽屉），复验确认 4 项定向修复与新增回归单测全部闭环；
  - 产出独立验证报告 [docs/verification/20270102-global-assistant-drawer.md](../../verification/20270102-global-assistant-drawer.md)（审查状态：`Accepted`），覆盖 `A01`–`A06`（待主责统筹复核后执行意图 4 独立提交）。
- 检查结果：
  - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build`：通过（exit 0，Vitest `244 files / 1601 tests passed`，零告警，Vite `built in 42.11s`）
  - `make check`：通过（exit 0，`mypy` 14 files、`ruff check/format` 1046 files、`web` check、`cargo fmt`/`clippy -D warnings` 全绿）
  - `make test-python`：通过（exit 0，`219 passed in 5.19s`）
  - `cargo test --workspace --exclude conflua-workspace --locked`：通过（exit 0，于同一零 Rust 变更基线实跑 12 个 crate 共 `565 passed, 0 failed, 4 ignored`）
  - `git diff --check`：通过（exit 0）
- 风险与阻塞：无阻塞项；真实浏览器/移动端联调点检及既有环境口径说明已如实记录在验证报告。
