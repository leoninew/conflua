# Task / 子任务 T02：独立回归测试与页面终验
最后修改时间: 2026-11-29 15:54:32

## Review status / 审查状态

Accepted（随总计划修订 1 一并接受；前置 `T01` 已 `accepted`，现已正式派发给 `测试`，分配编号 `MR02-20261129-qa-01`）。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-antigravity-presence-and-member-resume.md](../../intent/20261129-antigravity-presence-and-member-resume.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261129-antigravity-presence-and-member-resume.md](../../plan/20261129-antigravity-presence-and-member-resume.md)；任务 ID：`T02`；方案修订：`1`。

## Goal and acceptance / 目标与验收

- 对 `T01` 经架构复审接受后的工作区执行独立全仓质量门禁、接口/集成核验及 Chromium 浏览器交互验收，覆盖意图验收 **`A05`** 与整体场景回归，产出权威验证报告 `docs/verification/20261129-antigravity-presence-and-member-resume.md`。

## Scope and files / 范围与文件

- 允许写入范围：`docs/verification/20261129-antigravity-presence-and-member-resume.md` 及本文档「接收与进展」「交付与审查」章节。
- 非目标与隔离约束：
  - 本任务为独立验收任务，不直接修改生产代码（发现缺陷时清晰记录证据并回报 `@架构` 决定返工或修复）；
  - 不触碰其他频道未跟踪的 `docs/*/20261129-member-session-terminal*` 文档；
  - 未获用户明确授权前不执行 `git add` / `git commit` / `git push`。

## Inputs / 输入

- 直接前置任务：`T01`（须经架构复审标记为 `accepted` 后方可派发本任务）。

## Technical decisions / 局部技术设计

- 后端独立复验：全仓 `mypy`、`ruff check`、`ruff format --check`、`pytest`（Windows 统一加 `--no-sync`），重点核验 Antigravity `offline` 语义、`ManagedAcpSession.submit_prompt` `became_active` 回调、双运行时 `resume_session`（成功 / 幂等 / 已归档 / 不存在）、`MemberService.resume` 跨频道观测同步与 HTTP/CLI/MCP 契约。
- 前端独立复验：`vue-tsc --build`、`eslint .`、`prettier --check .`、`vitest run`。
- Chromium 页面复验：
  - 左侧成员树中未托管 Antigravity 成员展示为「离线」（不再显示「空闲」）；
  - 鼠标 hover 与键盘聚焦到 `offline` / `unknown` 已绑定成员行时展示「恢复」+「删除」，未绑定成员不展示「恢复」；
  - 点击「恢复」触发单成员恢复接口、展示防重入禁用与成功/错误 Toast，并刷新成员状态与模型可用性；
  - 添加成员「绑定已有 Antigravity 会话」仍可列出并绑定历史会话，且状态标签显示「离线」；
  - 确认未出现频道级批量恢复按钮，且打开频道不会自动触发离线成员的 `GET /member/{id}/model`。
- `git diff --check` 零空白/格式问题。

## Implementation outline / 实施安排

1. 待收到正式派发编号与 `T01 accepted` 版本后，写入本文接收记录。
2. 独立运行全仓前后端门禁与 `git diff --check`。
3. 执行 FastAPI/SQLite 接口冒烟与 Chromium 浏览器页面交互验收。
4. 编写 `docs/verification/20261129-antigravity-presence-and-member-resume.md` 并更新本文交付记录，通过 Conflua `@架构` 汇报验收结论。

## Checks and risks / 检查与风险

- 后端：`uv run --locked --no-sync mypy src tests migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest`
- 前端：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 补丁与页面：`git diff --check` + Chromium 交互复验

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md` 及 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-antigravity-presence-and-member-resume.md`（修订 1）执行登记表已登记 `T01 accepted` 与 `T02` → `测试`（`0SCDT9N4803SA`），分配编号 `MR02-20261129-qa-01`；用户授权依据为频道 `seq: 201`、`seq: 209`；阶段与范围：Verification（只读验证与验收报告写入，**禁止执行 `git add`/`git commit`/`git push`**，**禁止触碰 `.env.dev` 及 `20261129-member-session-terminal*`**）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `ecd0040` + `T01 accepted` 工作区快照（频道 `seq: 214` 交付并经架构复审通过版本）。
- 可写回报位置：`docs/verification/20261129-antigravity-presence-and-member-resume.md` 及本文「接收与进展」「交付与审查」章节，主会话（`@架构`）直接读取核对。
- 回报渠道：通过 Conflua 频道 `0SCCF2HWM02MZ` 的 `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报终验结论。

## Reception and progress / 接收与进展

- 测试已接收 `MR02-20261129-qa-01`，核对方案修订 1 与前置 `T01 accepted`，基线为 `ecd0040` 加交付工作区差异。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 15:41 | `MR02-20261129-qa-01` / 测试 | 接收独立终验，核对基线与可写范围。 | 频道 `seq: 215` |
| 2026-11-29 15:46 | `MR02-20261129-qa-01` / 测试 | 门禁与接口冒烟通过。Chromium 复现成员行获得键盘焦点时操作区仍隐藏，已提交架构仲裁。 | 频道 `seq: 216` |
| 2026-11-29 15:54 | `MR02-20261129-qa-01` / 测试 | 定向修复获架构接受后，独立复验成员行键盘操作与全仓门禁，终验通过。 | 频道 `seq: 218`–`219`，[验收报告](../../verification/20261129-antigravity-presence-and-member-resume.md) |

## Delivery and review / 交付与审查

- `MR02-20261129-qa-01` 终验通过，`A01`–`A05` 均达成，待架构登记审查结论。首轮缺陷及返工证据见[验收报告](../../verification/20261129-antigravity-presence-and-member-resume.md)。
- 最终基线为 `ecd0040` 加 T01 交付差异与 `seq: 218` 的 `room.css` 修复。最终复跑后端 679 项单元及集成测试和前端 318 项测试，前后端类型、Lint、格式检查与 `git diff --check` 均通过。
- 接口冒烟覆盖离线候选与绑定、恢复后的跨频道状态和事件、模型可读性及归档拒绝。Chromium 通过鼠标操作、防重入、成功与失败 Toast、离线候选绑定及模型请求检查。
- `A04` 键盘焦点缺陷已关闭。离线与未知成员行聚焦时均显示恢复与删除，状态文字同步隐藏。方向键、Tab 和 Enter 可触发当前成员恢复，移开焦点恢复状态显示。
