# Task / 子任务 T05：verification-and-commit

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
