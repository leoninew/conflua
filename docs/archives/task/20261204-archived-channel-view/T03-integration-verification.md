# Task / 子任务 T03：联调验证、代码核对与验证文档收口

最后修改时间: 2026-12-04 20:11:00

## Review status / 审查状态

Accepted。随总计划 `R1` 同步接受。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261204-archived-channel-view.md)、[总计划](../../plan/20261204-archived-channel-view.md)，任务 ID：`T03`（频道任务 `T4`，ID `0SE51VM2R00VX`），方案修订 `R1`。
- 交付与验收：在 `T01` 与 `T02` 交付后执行全量后端/前端门禁、端到端契约核对与真实 diff 复核，生成并收口验证记录 `docs/verification/20261204-archived-channel-view.md`；对应 A01–A06。
- 工作范围与直接依赖：
  - 直接前置任务：`T01`（频道任务 `T2`）、`T02`（频道任务 `T3`）均已验收。
  - 可写文件：`docs/verification/20261204-archived-channel-view.md`、`docs/plan/20261204-archived-channel-view.md`（进度与审查收口），以及范围内偏差修复涉及的文件。
- 技术方案与检查：
  1. 后端全量门禁：`uv run ruff check .`、`uv run ruff format --check .`、`uv run mypy src`、`uv run pytest`。
  2. 前端全量门禁：`cd web && corepack.cmd pnpm run typecheck`、`lint`、`format`、`test`、`build`。
  3. 端到端与边界核验：对照 A01–A06 逐项检查归档列表排序与隐藏软删、只读工作区（聊天 + 任务列表 + DAG + 成员筛选 + 无实时轮询）、后端全部写接口拦截、worktree 缺失可读但不可恢复、恢复重名改名与归档软删。
  4. 产出验证记录与建议提交信息，运行 `git diff --check`。

## Handoff and reception / 交接与接收

- 分配与授权：`R1-T03`，执行者 `架构（0SE4YYGHR02DC）`，授权依据频道 `0SE4YNGTW00HP` 消息 `seq:6`、`seq:7`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `develop@048e468` + `T01`（`R1-T01-02`）与 `T02`（`R1-T02-02`）交付改动。
- 回报位置与渠道：已更新本任务文档、`docs/verification/20261204-archived-channel-view.md` 与频道任务 `T4`/`T1`，并在频道 `0SE4YNGTW00HP` 向 `@用户` 汇报。
- 接收记录：2026-12-04 20:31 接手并置 `T4` 为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：2026-12-04 20:37 已完成真实 diff 审查、3 项前端边界微调、全量门禁复验与端到端 HTTP 契约核验，无阻塞。
- 交付：
  - 主责合流修正：`web/src/domains/room/RoomPage.vue`（归档态 `MemberPanel` 沿用 `activeAgents` 防止点击已移除成员触发后端 404，收口 `onRestored` 弹窗关闭）、`web/src/domains/channel/ChannelBar.vue`（切换房间重置归档区展开与筛选状态）、`web/src/domains/room/MessageDetails.vue`（同时校验 `channel.status === "archived"`）。
  - 验证记录：`docs/verification/20261204-archived-channel-view.md`。
- 版本和证据：基线 `develop@048e468` + 工作区未提交改动。
- 检查和验收：`ruff check` / `ruff format --check` / `mypy src` / `pytest`（790 passed）、`vue-tsc` / `eslint` / `prettier` / `vitest`（59 文件 450 passed）/ `vite build`、FastAPI `TestClient` 端到端契约脚本与 `git diff --check` 全部通过。
- 风险与未完成项：移动端抽屉间距与键盘焦点遍历建议在真实浏览器中目视抽查；待用户确认是否提交及是否清理两个临时开发会话。
