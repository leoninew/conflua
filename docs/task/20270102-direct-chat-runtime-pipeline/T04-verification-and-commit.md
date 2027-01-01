# Task / 子任务 T04：verification-and-commit

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-direct-chat-runtime-pipeline.md`、`docs/plan/20270102-direct-chat-runtime-pipeline.md`（Rev 1，对应频道任务 `T30`，父任务 `T2`）
- **交付目标与验收**：对意图 2（`T01`–`T03`）执行独立真实 diff 审查与全仓门禁复验，对照 `A01`–`A07` 产出验证文档并完成意图 2 独立提交。
- **可写范围与前置依赖**：
  - 前置依赖：`T03`（频道 `T25`）
  - 建议角色：独立验收审查 + 提交收口
  - 可写文件边界：`docs/verification/20270102-direct-chat-runtime-pipeline.md`（仅审查发现范围内缺陷时定向修复对应文件）
- **实施步骤与检查入口**：
  1. 审查 `git diff`，重点核对 `0011` 双库迁移、四端运行时 `PromptMode::Direct` 与 `Collaboration` 隔离、多段正文聚合不重不漏、异常断连不卡流、跨 Agent 切换历史保留与本频道 `message_publish` 防重。
  2. 独立运行全仓门禁：`make check`、`make test`、`git diff --check`。
  3. 逐条核对验收标准 `A01`–`A07`，写入 `docs/verification/20270102-direct-chat-runtime-pipeline.md`。
  4. 确认全绿后按 `commit` Skill 规范执行意图 2 独立 `git commit`，解锁意图 3（`T6`）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
