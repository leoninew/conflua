# Task / 子任务 T01：DAG 图模型与布局引擎

最后修改时间: 2026-12-04 08:14:00

## Review status / 审查状态

Accepted。随总计划 `R1` 同步接受。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261204-task-dag-view.md)、[总计划](../../plan/20261204-task-dag-view.md)，任务 ID：`T01`（频道任务 `T2`），方案修订 `R1`。
- 交付与验收：引入 `@dagrejs/dagre`，交付 `taskDag.ts` 纯函数布局/链路/视口计算模块与 `taskDag.test.ts` 正向单测；对应 A02、A04。
- 工作范围与直接依赖：
  - 直接前置任务：无。
  - 可写文件：`web/package.json`、`web/pnpm-lock.yaml`、`web/src/domains/room/taskDag.ts`、`web/tests/domains/room/taskDag.test.ts`。
- 技术方案与检查：
  - 连通依赖子图使用 `@dagrejs/dagre`（`rankdir: "LR"`）计算节点位置与边控制点；忽略指向不存在任务或自身的依赖 ID；
  - 孤立节点（无入边且无出边）按紧凑多列网格排布在连通子图下方（无连通子图时从顶部排布）；
  - 提供 SVG 平滑路径构建、上下游传递链路集合（`ancestors` / `descendants`）、未完成前置判定与 `computeFitTransform` 视口适配计算；
  - 检查入口：`cd web && pnpm run typecheck && pnpm run test`。

## Handoff and reception / 交接与接收

- 分配与授权：`R1-T01`，执行者 `架构（0SDZWF4K401K1）`，授权依据频道 `0SDZWD18000BS` `seq:6`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `develop@3768452`。
- 回报位置与渠道：更新本任务文档并同步频道任务 `T2` 状态。
- 接收记录：2026-12-04 08:11 架构已核对基线与文件范围，立即开工。

## Progress and submission / 进展与交付

- 进展与阻塞：2026-12-04 08:14 实施完成，无阻塞。
- 交付：2026-12-04 08:14，`R1-T01`，安装 `@dagrejs/dagre`（`web/package.json`、`web/pnpm-lock.yaml`），新增 `web/src/domains/room/taskDag.ts` 与 `web/tests/domains/room/taskDag.test.ts`。
- 版本和证据：基线 `develop@3768452` 加当前工作区改动。
- 检查和验收：`cd web && pnpm run typecheck` 通过；`vitest run tests/domains/room/taskDag.test.ts` 7/7 通过。
- 风险与未完成项：无。
