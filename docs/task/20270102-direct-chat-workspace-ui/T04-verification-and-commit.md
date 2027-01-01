# Task / 子任务 T04：verification-and-commit

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-workspace-ui.md`、`docs/plan/20270102-direct-chat-workspace-ui.md`（Rev 1，对应频道任务 `T34`，父任务 `T6`）
- **交付目标与验收**：对意图 3（`T01`–`T03`）执行独立真实 diff 审查、Web 与全仓质量门禁实测，对照 `A01`–`A07` 产出验证报告并完成意图 3 独立提交。
- **可写范围与前置依赖**：
  - 前置依赖：`T03`（频道 `T31`）
  - 建议角色：独立验收审查 + 提交收口
  - 可写文件边界：`docs/verification/20270102-direct-chat-workspace-ui.md`（仅审查发现范围内缺陷时定向修复对应文件）
- **实施步骤与检查入口**：
  1. 审查 `git diff`，重点核对 `DirectChatStage` 零耦合可复用性、流式→落库原子去重无闪烁、桌面/紧凑/移动三端布局与触控热区、中英双语完整性及普通项目零回归。
  2. 独立运行全仓门禁：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run test && pnpm --dir web run build`、`make check`、`make test`、`git diff --check`。
  3. 逐条核对验收标准 `A01`–`A07`，写入 `docs/verification/20270102-direct-chat-workspace-ui.md`。
  4. 确认全绿后按 `commit` Skill 规范执行意图 3 独立 `git commit`，解锁意图 4（`T10`）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
