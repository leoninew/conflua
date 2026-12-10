# Verification / 验证：device-workspace-cache

最后修改时间: 2026-12-10 17:17:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：完整对齐 `docs/intent/20261210-device-workspace-cache.md` 与 `docs/plan/20261210-device-workspace-cache.md`（`rev-1`），无范围漂移。
- **单任务集成核对**：`T17`（`0SG1K2XKC00QW`，分配编号 `A1`，执行者 `前端开发`，基线 `df447d9`）改动严格限定在 `web/`（14 个文件：新增 `roomSelection.ts`、`cacheStorage.test.ts`、`roomSelection.test.ts`，修改 `cacheKeys.ts`、`cacheStorage.ts`、`rooms.ts`、`RoomPage.vue`、`DesktopPeerDeleteDialog.vue`、`remoteContext.ts`、`preferences.ts`、`pairingApi.ts`、`remoteNavigation.ts` 及对应单测），与工作区未提交的 `T16`（`scripts/version-calc.py`、`mobile/android/app/build.gradle`、`tests/unit/packaging/test_version_calc.py`）零文件冲突。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `RoomPage.openRoom()` 调用 `roomsStore.rememberRoom(roomId)` 持久化设备级 `selected-room`，`RoomPage.initialize()` 通过 `roomsStore.entryRoomId()` 恢复项目并保留 `route.query`，随后由既有 `channelsStore.entryChannelId(roomId)` 恢复活跃频道；`web/tests/domains/room/roomSelection.test.ts` 与 `web/tests/stores/rooms.test.ts` 覆盖多设备切换隔离与恢复。 |
| A02 | 通过 | `roomsStore.entryRoomId()` 与 `resolveStoredEntryRoomId()` 在持久化 `selected-room` 失效时自动移除并按 `rooms-order` 首项 → `rooms[0]` 回退；`roomsStore.evictRoom()` 同步清除被删项目的 `selected-room`，已由单测验证。 |
| A03 | 通过 | 独立运行 `rg -n "conflua:" web/src/` 仅命中 `web/src/services/cacheKeys.ts`（8 行），`preferences.ts`、`pairingApi.ts`、`remoteContext.ts`、`remoteNavigation.ts` 已全部收口至 `clientCacheKey` / `remoteCacheKey` / `mobileSessionCacheKey` / `appCacheKey`。 |
| A04 | 通过 | `removeDeviceCacheStorage({ kind: "peer" \| "instance", id })` 已接入 `remoteContext.forgetInstance()` 与 `DesktopPeerDeleteDialog.vue`；`web/tests/services/cacheStorage.test.ts` 与 `web/tests/services/remoteContext.test.ts` 验证仅清理目标设备前缀的 `localStorage`/`sessionStorage`，不误伤其他设备及 `conflua:client:*`。 |
| A05 | 通过 | `web/` 下 `typecheck`、`eslint --max-warnings=0`、`prettier --check`、`vitest`（99 files / 727 tests）与 `pnpm build` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（无空白/冲突标记错误） |
| `rg -n "conflua:" web/src/` | 通过（仅 `web/src/services/cacheKeys.ts` 保留 `conflua:` 前缀定义） |
| `cd web && corepack pnpm run typecheck` | 通过（`vue-tsc --build` 退出码 0） |
| `cd web && corepack pnpm exec eslint . --max-warnings=0` | 通过（0 error, 0 warning） |
| `cd web && corepack pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && corepack pnpm run test` | 通过（**99 test files，727 passed**） |
| `cd web && corepack pnpm build` | 通过（`vite build --mode prod` 26.67s，已刷新 `web/dist/`） |

## Risks and conclusion / 风险与结论

- **结论**：全部 5 项验收标准（`A01`–`A05`）均已通过，方案实施与测试闭环完成，未执行 `git commit`。
- **剩余关注点**：历史归档频道仍按既有策略不记入 `selected-channel`（避免恢复后停留在只读归档频道），符合既定设计决定 `D02`。
- **建议提交划分（待用户授权后执行）**：
  1. `chore(release): sync android versionName and versionCode in version-calc`（`T16`：`scripts/version-calc.py`、`mobile/android/app/build.gradle`、`tests/unit/packaging/test_version_calc.py`）
  2. `feat(web): unify cache keys and restore last room per device`（`T17`：`web/` + `docs/intent|plan|verification/20261210-device-workspace-cache.md`）
