# 子任务 T04：全仓集成回归与质量门禁验收
最后修改时间: 2026-11-29 11:22:51

## 审查状态

Accepted（随总计划修订 1 一并接受；前置 T01–T03 已全部 accepted，现正式派发给测试执行）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-multi-runtime-foundation.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-multi-runtime-foundation.md`；任务 ID：`T04`；方案修订：`1`。

## 目标与验收

- 在 `T01`、`T02`、`T03` 全部经架构审查 `accepted` 后，对照意图验收标准 `A01`–`A06` 开展独立集成回归与全仓门禁验证，产出 `docs/verification/20261129-multi-runtime-foundation.md` 验证记录。
- 验收归属：`A06`（并交叉复核 `A01`–`A05`）。

## 范围与文件

- **可写文件**：
  - `docs/verification/20261129-multi-runtime-foundation.md`（新建验收记录）
  - 本文「接收与进展」「交付与审查」章节
- **隔离约束**：
  - 默认以只读方式对产品代码开展独立验收与测试；如发现任何缺陷或偏差，立即记录复现与证据并 `@架构` 安排对应开发返工，不擅自修改业务代码，不执行 `git commit`/`git push`。

## 输入

- 直接前置任务：`T01`、`T02`、`T03` 全部达到 `accepted`（以总计划执行登记表为准）。

## 局部技术设计

- 按 `A01`–`A06` 逐项核对实际 diff、架构边界与自动化检查结果：
  1. `A01`：验证空库与 `baseline_20261128` 升级至 `relax_session_runtime_20261129` 的外键完整性与 `sessions.runtime` 约束行为；
  2. `A02`/`A03`：核查 `infrastructure/acp/` 无 `"Antigravity"` 硬编码、`infrastructure/antigravity/` 精简干净、无重复残留文件，`conflua agy` 与多运行时集成测试通过；
  3. `A04`/`A05`：核查 `bootstrap/http.py` 回调收口与前端无散落二元三目判断；
  4. `A06`：全仓后端与前端质量门禁全绿。

## 实施安排

1. 收到 `@架构` 正式派发通知后，核对总计划 `T01`–`T03` 均为 `accepted`，写入接收记录。
2. 执行全部后端、迁移与前端检查及单元/集成测试。
3. 核对 diff 与 `A01`–`A06` 逐项对齐情况，写入 `docs/verification/20261129-multi-runtime-foundation.md` 及本文交付记录。
4. 通过 Conflua `@架构` 汇报验收结论（通过或待返工缺陷清单）。

## 检查与风险

- 检查命令：
  - `uv run --locked alembic heads`
  - `uv run --locked mypy src tests migrations`
  - `uv run --locked ruff check .`
  - `uv run --locked ruff format --check .`
  - `uv run --locked pytest`（含 `tests/unit` 与 `tests/integration`）
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format:check && pnpm run test`

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-multi-runtime-foundation.md`（修订 1）；频道 `seq: 57` 用户授权；执行者：`测试`（`0SCDT9N4803SA`）；分配编号：`T04-20261129-qa-01`；阶段：Verification。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `c47a099` + 已接受的 `T01-20261129-dev1-01`、`T02-20261129-dev2-01`、`T03-20261129-dev1-01` 工作区全部差异（注意：`docs/intent/20261129-agent-allowed-models.md` 为后续新需求的 Draft 意图文档，不属于本任务验收改动）。
- 环境提示：因运行中的 `conflua.exe` 占用 `.venv/Scripts/conflua.exe`，Python 校验命令请使用 `uv run --locked --no-sync ...`；前端格式检查入口为 `pnpm format`（或 `npx prettier --check`）。
- 可写回报位置：`docs/verification/20261129-multi-runtime-foundation.md` 及本文「接收与进展」「交付与审查」章节。
- 回报渠道：写入验收记录后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）与 `@用户`（`0SCCF2HY4022D`）汇报验收结论。

## 接收与进展

- 2026-11-29 接收 `T04-20261129-qa-01`。按频道 `seq: 76` 派发通知核对总计划修订 1，`T01`–`T03` 均为 `accepted`。认领回报见频道 `seq: 77`。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 11:21 | `T04-20261129-qa-01` / 测试 | 确认工作区为 `c47a099` 加三项已接受差异，开始全仓门禁。 | 总计划执行登记表、频道 `seq: 76`–`77` |
| 2026-11-29 11:22 | `T04-20261129-qa-01` / 测试 | 完成单元、集成、质量门禁与 `A01`–`A06` 核对。 | [验证记录](../../verification/20261129-multi-runtime-foundation.md) |

## 交付与审查

- 交付见[验证记录](../../verification/20261129-multi-runtime-foundation.md)，包含逐项验收证据、实际命令及验证边界。
- 写入范围为验证记录与本文接收、交付记录。
- 测试组判定 `A01`–`A06` 全部通过，待架构审查并登记。
- 验证版本为 `c47a099` 加共享工作区中已接受的 `T01-20261129-dev1-01`、`T02-20261129-dev2-01` 和 `T03-20261129-dev1-01` 差异。
- Alembic 迁移头、mypy、Ruff、前端 typecheck、lint、format 均通过，后端单元测试 611 项、集成测试 15 项、前端单元测试 292 项通过。
- 未发现需返工项。运行时证据覆盖模拟接口和集成路由，真实进程端到端演练未执行。
