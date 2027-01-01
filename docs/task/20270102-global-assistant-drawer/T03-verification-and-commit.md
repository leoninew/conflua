# Task / 子任务 T03：verification-and-commit

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
