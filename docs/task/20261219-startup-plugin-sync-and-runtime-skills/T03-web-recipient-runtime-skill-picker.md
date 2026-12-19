# Task / 子任务 T03：web-recipient-runtime-skill-picker

最后修改时间: 2026-12-19 20:41:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[20261219-startup-plugin-sync-and-runtime-skills.md](../../intent/20261219-startup-plugin-sync-and-runtime-skills.md)、[20261219-startup-plugin-sync-and-runtime-skills.md](../../plan/20261219-startup-plugin-sync-and-runtime-skills.md)（任务 ID：`T03`，方案修订：`rev-1`）
- 交付与验收：前端 `/` 技能选择器根据当前收件人（或未显式选人时当前频道活跃 Agent 成员）的运行时集合请求 `GET /api/channel/{channel_id}/skills`，按运行时集合隔离缓存并在目标切换时自动刷新，覆盖 `A03`、`A04`、`A06`。
- 工作范围与直接依赖：
  - 直接前置任务：无（按总计划冻结的 HTTP 查询契约 `?runtime=a&runtime=b` 与 `T02` 并行开发；端到端联调归 `T04`）
  - 可写文件：`web/src/services/roomApi.ts`、`web/src/domains/room/useRoomCapabilities.ts`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/RoomComposer.vue`（及新增纯函数 helper，如 `web/src/domains/room/skillTargetRuntimes.ts`）、`web/tests/domains/room/useRoomCapabilities.test.ts`、`web/tests/services/roomApi.test.ts` 及新增轻量单测。
  - 共享约束：不得修改任何后端 `src/` 文件；不改变 `/` 触发边界与键盘行为（保持 `composerQuery.test.ts` 全绿）。
- 技术方案与检查：
  1. 提取纯函数 `resolveSkillTargetRuntimes(members, sessions, recipientIds)`：
     - 当 `recipientIds` 非空时，取这些收件人中活跃 Agent 成员经 `memberSessionRuntime` 解析得到的去重排序 `AgentRuntime[]`；
     - 当 `recipientIds` 为空时，回退取当前频道所有活跃 Agent 成员的去重排序 `AgentRuntime[]`；
     - 若均无 Agent 成员，返回 `[]`。
  2. 更新 `fetchRoomSkills(roomId, forceReload, signal, channelId, runtimes?: readonly AgentRuntime[])`：
     - 使用 `URLSearchParams` 或等效方式拼接 `force_reload` 与重复 `runtime` 参数（如 `runtime=antigravity&runtime=codex`），`runtimes` 为空时不附加 `runtime` 参数。
  3. 更新 `useRoomCapabilities`：
     - 增加 `targetRuntimes: () => readonly AgentRuntime[]` 参数（默认 `() => []` 保持现有单测平滑过渡）；
     - 缓存键纳入排序后的 `runtimes` 列表，切换收件人运行时集合时自动回填对应缓存或在已请求态下自动加载。
  4. 更新 `RoomPage.vue`：结合当前草稿与 `createComposerRouting` 将实时 `targetRuntimes` 传入 `useRoomCapabilities`。
  5. 补充轻量 Vitest 单测覆盖单运行时、多运行时排序去重、无收件人回退频道成员、无成员空数组、查询串序列化与缓存隔离。
  - 检查入口：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`。
  - 风险：切换 `@` 收件人时需避免并发旧响应覆盖新目标（沿用 `skillVersion` 版本守卫）。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-1`、分配编号 `T03-A1`、执行者 `前端开发 (0SJZS5KCW02BM)`、频道任务 `T3 (0SJZR9VSW01HA)`、授权依据 `0SJCC2WC403JX seq: 33`
- 工作区、基线和前置版本：`/Users/hui/Documents/SourceCodes/conflua`、`develop@2f392839`、无前置任务
- 回报位置与渠道：本文件「Progress and submission」章节 + Conflua 频道 `0SJCC2WC403JX`
- 接收记录：2026-12-19 20:36 `前端开发 (0SJZS5KCW02BM)` 已按 `T03-A1` 接收任务，核对工作区 `/Users/hui/Documents/SourceCodes/conflua`、基线 `develop@2f392839` 及总计划 `rev-1`，已将频道任务 `T3` 更新为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成实施并通过全部前端门禁，已提交待主责审查验收（无阻塞）。
- 交付：
  - 新增 `web/src/domains/room/skillTargetRuntimes.ts`：提供 `normalizeSkillTargetRuntimes` 与 `resolveSkillTargetRuntimes(members, sessions, recipientIds)` 纯函数。有显式收件人时提取对应活跃 Agent 成员经 `memberSessionRuntime` 得到的运行时去重并按字典序排序；无收件人时回退为频道全部活跃 Agent 成员的运行时；无活跃 Agent 时返回 `[]`（自动忽略人类及已删除成员）。
  - 更新 `web/src/services/roomApi.ts`：`fetchRoomSkills` 新增可选参数 `runtimes?: readonly AgentRuntime[]`，统一通过 `URLSearchParams` 序列化 `force_reload` 及重复 `runtime` 查询参数（如 `force_reload=false&runtime=antigravity&runtime=codex`），`runtimes` 为空时不附加 `runtime` 参数。
  - 更新 `web/src/domains/room/useRoomCapabilities.ts`：新增可选参数 `targetRuntimes: () => readonly AgentRuntime[] = () => []`，将规范化排序后的运行时集合纳入技能缓存键（`skillCacheKey`），监听 `[roomId, workspacePath, channelId, runtimesKey]` 变化；同一房间/频道上下文内切换目标运行时集合时优先命中缓存，若已处于请求态且未命中则自动加载，未请求态保持懒加载；沿用 `skillVersion` 防止旧请求响应覆盖新目标。
  - 更新 `web/src/domains/room/RoomPage.vue`：结合 `createComposerRouting(orderedMembers, orderedGroups)` 与当前草稿 `drafts[composerScope]` 实时推导 `skillTargetRuntimes` 并传入 `useRoomCapabilities`；未改动 `/` 触发边界、键盘交互与 `RoomComposer.vue` 既有行为。
  - 新增/更新测试：`web/tests/domains/room/skillTargetRuntimes.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/domains/room/useRoomCapabilities.test.ts`。
- 版本和证据：
  - 基线：`develop@2f392839`（未执行 `git commit`，工作区改动仅限 `web/` 授权范围与本任务文档）。
  - 变更清单：
    - `web/src/domains/room/skillTargetRuntimes.ts`（新增）
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/useRoomCapabilities.ts`
    - `web/src/domains/room/RoomPage.vue`
    - `web/tests/domains/room/skillTargetRuntimes.test.ts`（新增）
    - `web/tests/services/roomApi.test.ts`
    - `web/tests/domains/room/useRoomCapabilities.test.ts`
- 检查和验收：
  - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`：全绿（178 test files / 1154 tests passed，其中 `composerQuery.test.ts` 23/23、`skillTargetRuntimes.test.ts` 6/6、`roomApi.test.ts` 24/24、`useRoomCapabilities.test.ts` 8/8）。
  - `cd web && corepack pnpm exec vitest run --reporter=default --silent=false --no-color tests/services/roomApi.test.ts tests/domains/room/useRoomCapabilities.test.ts tests/domains/room/skillTargetRuntimes.test.ts tests/domains/room/composerQuery.test.ts`：61/61 passed，零警告。
  - 验收覆盖：`A03`、`A04`、`A06` 前端侧均已满足冻结契约。
- 风险与未完成项：
  - 与后端 `GET /api/channel/{channel_id}/skills?runtime=...&runtime=...` 的端到端联调归 `T04`（待 `T02` 交付后统一验收）。
  - 未修改任何 `src/`、`tests/` 及 `/` 触发边界相关代码。
