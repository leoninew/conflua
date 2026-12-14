# Task / 子任务 T03：Web 前端 `apiClient` 统一超时分档治理（`15s / 60s / 120s`）

最后修改时间: 2026-11-30 22:24:00

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-unified-timeout-policy.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-unified-timeout-policy.md`；任务 ID：`T03`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A03`。
- 交付结果：
  1. 在 `web/src/services/api.ts` 集中定义并导出唯一权威超时分档常量：
     ```ts
     export const HTTP_TIMEOUT_MS = {
       fast: 15_000,
       runtime: 60_000,
       batchRuntime: 120_000,
     } as const;
     ```
     并在 `axios.create(...)` 中将 `timeout: HTTP_TIMEOUT_MS.fast` 设为全局默认超时。
  2. 彻底清除前端零散硬编码超时（`appInfoApi.ts` 的 `5000`、`preferencesApi.ts` 的 `5000` 与 `65000`），并按共享契约将 `appInfoApi.ts`、`preferencesApi.ts`、`channelApi.ts`、`roomApi.ts` 全部对齐三档超时。
  3. 更新并补齐前端单测，完整通过 `typecheck`、`lint`、`format`、`test`。

## Scope and files / 范围与文件

- **允许修改范围**（严格限定在 `web/` 内，禁止修改 `src/`、`tests/`、`plugins/`）：
  - `web/src/services/api.ts`
  - `web/src/services/appInfoApi.ts`
  - `web/src/services/preferencesApi.ts`
  - `web/src/services/channelApi.ts`
  - `web/src/services/roomApi.ts`
  - 对应测试：`web/tests/services/api.test.ts`、`web/tests/services/appInfoApi.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/services/preferencesApi.test.ts`（新增或补充）
- **非目标**：不改动 `web/src/services/desktopExit.ts` 的 `DEFAULT_EXIT_FORCE_TIMEOUT_MS = 3000`（UI 强退提示延迟，不属于 HTTP 超时）；不修改后端代码；不执行 `git commit`/`git push`。

## Inputs / 输入

- 前置任务：无。
- 须严格遵守总计划共享契约：`fast = 15_000`、`runtime = 60_000`、`batchRuntime = 120_000`。

## Technical decisions / 局部技术设计

- **前端全接口分档清单**：
  - **继承默认 `HTTP_TIMEOUT_MS.fast` (`15_000`)**：
    - `appInfoApi.ts`：`fetchAppInfo`（移除硬编码 `5000`）
    - `preferencesApi.ts`：`fetchPreferences`、`updatePreferences`（移除硬编码 `5000`）
    - `channelApi.ts`：`fetchChannelMessageHeadsSummary`、`fetchChannelMessageHeads`、`fetchChannels`、`issueChannelId`、`fetchChannel`、`deleteChannel`、`updateChannel`、`createChannel`（当 `!request.useWorktree`）、`archiveChannel`（当 `options?.closeSession === false`）
    - `roomApi.ts`：`fetchSessionBindings`、`fetchRooms`、`createRoom`、`updateRoom`、`fetchRoom`、`fetchRoomMessages`、`fetchRoomMessage`、`fetchRoomMessageUpdates`、`fetchRoomActivity`、`fetchMessageQueue`、`deleteQueueMessage`、`fetchRoomMetadata`、`fetchRoomEvents`、`postRoomMessage`、`unbindRoomMember`、`saveRoomMemberGroup`、`updateRoomMemberGroup`、`updateRoomMember`（当未传 `sessionName`）、`removeRoomMember`（当 `options?.closeSession === false`）、`deleteRoom`（当 `options.closeSession === false`）、`deleteRoomMemberGroup`（当关闭会话关闭时——若当前总是关闭会话则走 `batchRuntime`）
  - **显式指定 `timeout: HTTP_TIMEOUT_MS.runtime` (`60_000`)**：
    - `preferencesApi.ts`：`applyCodexProxy`（替换硬编码 `65000`）
    - `channelApi.ts`：`createChannel`（当 `request.useWorktree` 为真）
    - `roomApi.ts`：`fetchSessionModels`、`fetchMemberModels`、`updateMemberModel`、`uploadRoomImage`、`fetchRoomSkills`、`fetchCodexSession`、`clearRoom`、`addRoomMember`、`bindRoomMember`、`fetchRoomSessions`、`interruptRoomMember`、`resumeRoomMember`、`updateRoomMember`（当 `request.sessionName !== undefined`）、`removeRoomMember`（当 `options?.closeSession !== false`）
  - **显式指定 `timeout: HTTP_TIMEOUT_MS.batchRuntime` (`120_000`)**：
    - `channelApi.ts`：`archiveChannel`（当 `options?.closeSession ?? true` 为真）
    - `roomApi.ts`：`deleteRoom`（当 `options.closeSession ?? true` 为真）、`deleteRoomMemberGroup`（当前后端默认 `close_session=True`，走 `batchRuntime`）
- **注意检查现有单测**：如 `appInfoApi.test.ts`、`roomApi.test.ts`、`channelApi.test.ts` 中若使用 `expect(adapter).toHaveBeenCalledWith(expect.objectContaining(...))` 或精确匹配 `config` 参数，同步更新并补充针对 `fast`/`runtime`/`batchRuntime` 三档超时的明确断言。

## Implementation outline / 实施安排

1. 在 `web/src/services/api.ts` 定义并导出 `HTTP_TIMEOUT_MS`，并配置 `apiClient` 默认 `timeout: HTTP_TIMEOUT_MS.fast`。
2. 更新 `appInfoApi.ts`、`preferencesApi.ts`、`channelApi.ts`、`roomApi.ts` 消除零散硬编码并按清单标注分档。
3. 更新与新增前端 service 单测覆盖全部三档与动态条件分档（`useWorktree`、`closeSession`、`sessionName`）。
4. 运行全量前端检查，填写交付记录并 `@架构` 汇报。

## Checks and risks / 检查与风险

- 检查命令：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险注意：`web/tests/services/roomApi.test.ts` 与 `channelApi.test.ts` 中若 mock 了 `apiClient.post/delete/patch` 并严格断言调用参数个数，需留意新增 `{ timeout: ... }` config 对象对既有测试断言的影响并同步更新。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-unified-timeout-policy.md`（修订 1）；用户频道 `seq: 43` 授权；分配编号 `UTP-20261130-T03-01`；执行者：`开发-AGY-1（0SCW4ERTC004H）`。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `6af78f0`；无前置依赖。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报交付摘要（接收无需单独发空消息）。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：2026-11-30 22:19:30 由 `开发-AGY-1（0SCW4ERTC004H）` 接收任务 `T03`（分配编号 `UTP-20261130-T03-01`，方案修订 `1`），已核对总意图、总计划、用户频道 `seq: 43` 授权与 Git 基线 `6af78f0`，严格限定修改 `web/` 内文件，开始实施。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 22:19:30 | UTP-20261130-T03-01 / 开发-AGY-1（0SCW4ERTC004H） | 已核对方案修订 `1`、基线 `6af78f0` 与隔离边界（仅改 `web/`），正式接收并开始检查前端 service 与测试文件 | 本文「接收与进展」 |
| 2026-11-30 22:24:00 | UTP-20261130-T03-01 / 开发-AGY-1（0SCW4ERTC004H） | 完成 `HTTP_TIMEOUT_MS` 三档统一治理、service 分档对齐与单测补齐，全量前端门禁通过 | 本文「交付与审查」；`web/` 工作区改动 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- 交付：2026-11-30 22:24:00 由 `开发-AGY-1（0SCW4ERTC004H）` 提交任务 `T03`（分配编号 `UTP-20261130-T03-01`，方案修订 `1`）交付，请 `@架构（0SCW2E6MC02HK）` 审查。
- 实际变更与范围偏差：
  - 全部变更严格限定在 `web/` 内（未修改 `desktopExit.ts` 的 `DEFAULT_EXIT_FORCE_TIMEOUT_MS`、未触碰 `src/`/`tests/`/`plugins/`，未执行 `git commit`/`git push`），无范围偏差：
    - `web/src/services/api.ts`：定义并导出 `HTTP_TIMEOUT_MS = { fast: 15_000, runtime: 60_000, batchRuntime: 120_000 } as const`，并为 `apiClient` 配置默认 `timeout: HTTP_TIMEOUT_MS.fast`。
    - `web/src/services/appInfoApi.ts`：移除 `fetchAppInfo` 硬编码 `{ timeout: 5000 }`，继承默认 `HTTP_TIMEOUT_MS.fast`。
    - `web/src/services/preferencesApi.ts`：移除硬编码 `5000` 与 `65000`，`fetchPreferences` / `updatePreferences` 继承 `HTTP_TIMEOUT_MS.fast`，`applyCodexProxy` 显式使用 `HTTP_TIMEOUT_MS.runtime`。
    - `web/src/services/channelApi.ts`：`createChannel` 按 `request.useWorktree` 动态选用 `HTTP_TIMEOUT_MS.runtime` / 默认 `fast`；`archiveChannel` 按 `options.closeSession ?? true` 动态选用 `HTTP_TIMEOUT_MS.batchRuntime` / 默认 `fast`；其余纯本地接口继承默认 `fast`。
    - `web/src/services/roomApi.ts`：
      - `RUNTIME` (`60_000`)：`fetchSessionModels`、`fetchMemberModels`、`updateMemberModel`、`uploadRoomImage`、`fetchRoomSkills`、`fetchCodexSession`、`clearRoom`、`addRoomMember`、`bindRoomMember`、`fetchRoomSessions`、`interruptRoomMember`、`resumeRoomMember`、`updateRoomMember`（`request.sessionName !== undefined`）、`removeRoomMember`（`request.closeSession !== false`）。
      - `BATCH_RUNTIME` (`120_000`)：`deleteRoom`（`options.closeSession ?? true`）、`deleteRoomMemberGroup`。
      - `FAST` (继承默认 `15_000`)：`deleteRoom({ closeSession: false })`、`updateRoomMember`（未传 `sessionName`）、`removeRoomMember({ closeSession: false })` 及全部纯本地读写接口。
    - 单测更新与新增：`web/tests/services/api.test.ts`、`web/tests/services/appInfoApi.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/services/preferencesApi.test.ts`（新增）。
- 验收：
  - 对应 `A03`：
    - `HTTP_TIMEOUT_MS` 数值与总计划共享契约完全一致（`15_000 / 60_000 / 120_000`），`apiClient.defaults.timeout === 15_000`。
    - `rg -n "5000|65000" web/src/` 核对：HTTP 服务模块零残留魔法数字（仅剩非 HTTP 的 `navigationActivity.ts` 5s 轮询与 `memberTerminal.ts` 5000 行 scrollback）。
    - `api.test.ts`、`appInfoApi.test.ts`、`preferencesApi.test.ts`、`channelApi.test.ts`、`roomApi.test.ts` 全面覆盖三档与动态条件分档（`useWorktree`、`closeSession`、`sessionName`）。
- 版本：Git 基线 `6af78f0` 之上的未提交工作区快照（`web/` 内 9 个修改文件 `git diff --stat -- web/` 为 `+341/-27`，及 1 个新增测试文件 `web/tests/services/preferencesApi.test.ts`）。
- 检查与修复：
  - 首轮 `prettier --check .` 提示 `tests/services/preferencesApi.test.ts` 与 `tests/services/roomApi.test.ts` 需格式化，已执行 `prettier --write` 修复。
  - 修复后复验全部通过：
    - `cd web && pnpm run typecheck`（`vue-tsc --build`）：通过（exit code 0）
    - `cd web && pnpm run lint`（`eslint .`）：通过（exit code 0）
    - `cd web && pnpm run format`（`prettier --check .`）：通过（All matched files use Prettier code style!）
    - `cd web && pnpm run test`（`vitest run`）：50 个测试文件、361 条测试全部通过（exit code 0）
    - `git diff --check -- web/`：通过（exit code 0）
- 未完成项与风险：
  - 单测均通过 `apiClient.defaults.adapter` mock 校验请求超时配置，未真实启动后端延迟压测；全仓跨端魔法数字核对与端到端门禁回归留待 `T04`。
