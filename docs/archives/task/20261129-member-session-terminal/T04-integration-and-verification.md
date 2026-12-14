# Task / 子任务 T04：全仓门禁与真实双运行时端到端验收
最后修改时间: 2026-11-29 18:11:32

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-member-session-terminal.md](../../intent/20261129-member-session-terminal.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`；任务 ID：`T04`；方案修订：`1`。

## Goal and acceptance / 目标与验收

- 对 `T01`–`T03` 合并后的完整实现执行全仓前后端质量门禁、单元与集成测试，并在隔离环境下对真实 Codex 与 Antigravity 双运行时完成端到端实测验收，产出 `docs/verification/20261129-member-session-terminal.md`。
- 对应意图验收：`A04`（并逐项复核 `A01`–`A03`）。
- 完成条件：全部自动化门禁、前端生产构建与真实双运行时端到端实测通过，无残留临时会话或测试污染，验收报告完整归档。

## Scope and files / 范围与文件

- **交付文件**：新增 `docs/verification/20261129-member-session-terminal.md`。
- **范围**：只读核对代码与 diff、执行门禁与隔离演练；如发现实现偏差，记录复现步骤与证据回报仲裁会话安排修复复验。

## Inputs / 输入

- 直接前置：`T02` 与 `T03`（连同上游 `T01`）全部 `accepted`。

## Technical decisions / 局部技术设计

- 隔离端到端演练必须在临时目录、临时 SQLite 库与随机本地端口运行，不污染用户正式数据库与偏好文件；演练结束后彻底关闭临时 Codex 会话与删除临时 Antigravity 会话并确认清理干净。

## Implementation outline / 实施安排

1. 核对 `T01`–`T03` 全部交付与 `git diff --check`。
2. 运行后端全量门禁：
   - `uv run --locked --no-sync mypy src tests migrations`
   - `uv run --locked --no-sync ruff check .`
   - `uv run --locked --no-sync ruff format --check .`
   - `uv run --locked --no-sync pytest`
   - `uv run --locked --no-sync pytest tests/integration`
3. 运行前端全量门禁与生产构建：
   - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test && pnpm run build`
4. 隔离真实双运行时端到端演练（本地服务 + 真实浏览器）：
   - **Codex 成员**：
     - 刚新建空会话打开抽屉 → 显示等待新活动提示；
     - 发消息触发耗时命令与回复 → 抽屉实时流式呈现思考/命令/stdout/完成状态与回复，中途关闭并重新打开能完整回放缓冲，清屏/全屏/`Esc` 关闭流畅且不影响原会话；
     - 重启后空缓冲打开已有历史会话 → 验证最近 3 轮轻量回填正常；
   - **Antigravity 成员**：
     - 发消息进入忙碌态 → 从成员树/详情页打开同一个抽屉 → 实时流式呈现思考、工具调用状态与回复；
     - 忙碌态点击顶栏「打断」验证正常触发打断；
     - 切频道或关闭抽屉验证自动退订且对底层 ACP 会话零副作用；
   - **服务优雅停机**：打开抽屉状态下停止服务，确认 WS 迅速干净退出、无阻塞卡死。
5. 编写 `docs/verification/20261129-member-session-terminal.md` 并输出验收摘要。

## Checks and risks / 检查与风险

- 全部自动化门禁见实施安排第 2、3 步；所有演练产生的临时会话与目录必须在 `finally` 块中清理确认。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`（方案修订 `1`，Accepted）；分配编号 `T04-20261129-qa-01`；执行者 `测试（0SCG764P400V8）`；授权来源：频道 `0SCED2HR4037M` `seq: 18` 用户授权架构统筹实施与验收；阶段范围：只读核对实现并产出 `docs/verification/20261129-member-session-terminal.md`，**禁止修改产品代码、禁止修改 `.env.dev`、禁止擅自执行 `git commit`/`git push`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `e061807` + 已接受前置 `T01`（指纹 `ef36cb9e811ff64e6d2a4ce1d895419351a484af`）、`T02`（指纹 `3ecdb6d0069e6610cda78a8ffcf0370c28472ba6`）与 `T03`（前端）。
- 隔离演练强约束：端到端演练必须在临时目录、临时 SQLite 库与随机本地端口拉起独立 Conflua 后端（绝不干扰当前运行中的开发服务器与用户正式数据库/偏好），并在 `finally` 中彻底关闭临时 Codex 会话与临时 Antigravity 会话并核实清理干净。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-member-session-terminal/T04-integration-and-verification.md` 的 `Reception and progress` 与 `Delivery and review` 章节（更新顶部最后修改时间），以及交付文档 `D:/SourceCodes/mywork/conflua/docs/verification/20261129-member-session-terminal.md`。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与验收结论。

## Reception and progress / 接收与进展

- 接收：测试（`0SCG764P400V8`）已接收 `T04-20261129-qa-01`。核对总计划方案修订 `1`、当前分配及 `T01`–`T03` 的 `accepted` 登记，工作区 `HEAD` 为 `e061807`，前置交付位于现有工作区差异。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 17:32:31 | `T04-20261129-qa-01` / 测试 | 按频道 `seq: 33` 接收只读验收，依次执行全仓门禁、隔离双运行时验收和清理复核。 | 本节与 `docs/verification/20261129-member-session-terminal.md` |
| 2026-11-29 18:02:27 | `T04-20261129-qa-01` / 测试 | 全仓门禁和 Chromium 真实双运行时场景通过，核实隔离会话、进程、端口和临时目录零残留。 | [验证报告](../../verification/20261129-member-session-terminal.md) |
| 2026-11-29 18:11:32 | `T04-20261129-qa-01` / 测试 | 按频道 `seq: 50` 仲裁，补验修订 `2` 与并存 UX 快照，前端门禁和 Chromium 主题冒烟通过。 | [验证报告](../../verification/20261129-member-session-terminal.md) |

## Delivery and review / 交付与审查

- 交付编号 `T04-20261129-qa-01` 已完成验证，等待架构审查。[验证报告](../../verification/20261129-member-session-terminal.md)
- 修订 `1` 双运行时快照为 `e061807` + `53850996e2e47e34a80acea0ebfc658d82f55fcc`（41 个文件）。真实 Codex 空态、实时 ANSI、断连回放及三轮回填通过。真实 Antigravity 两入口、轮次持续、顶栏打断、切频道退订及服务停机通过。后端 694 项单测和 15 项集成测试、前端 330 项 Vitest 及其余门禁通过。
- 修订 `2` 补验快照为 `e061807` + `8215dc8557e9a3a38d929ba926aa8e81dad8f941`（43 个文件），后端 `T01` 和 `T02` 指纹与前置验收一致。`T03-20261129-dev3-02` 纳入方案 A、焦点和停止图标调整。频道 `seq: 47` 的独立成员树 UX 改动随当前工作区一同接受补验。
- 当前 `git diff --check` 与全套前端门禁通过，含 332 项 Vitest 和生产构建。新构建的 Chromium 冒烟验证成员树可打开终端，抽屉和画布明暗切换保留真实 Antigravity 回复及同一条 WebSocket。
- `A01`–`A04` 通过。本次交付为接收与交付记录及验收报告。隔离 Codex daemon 停止后的管理进程已在 `finally` 回收，所有演练验证零残留。Codex 空历史警告和 Vite 分块提示已归档。
