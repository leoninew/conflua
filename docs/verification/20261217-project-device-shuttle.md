# Verification / 验证：project-device-shuttle

最后修改时间: 2026-12-17 09:41:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：
  - 严格对齐 `docs/intent/20261217-project-device-shuttle.md`（`Accepted`）与 `docs/plan/20261217-project-device-shuttle.md`（`rev1`，`Accepted`）；工作区 `D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`（未自动提交）。
  - 变更覆盖 PC 后端（`src/conflua/`、`tests/`）、Android 原生壳（`mobile/`）、Web 前端（`web/`）及中英文多端指南（`help/content/multi-device/` 与 `help/content/en/multi-device/`），未触碰 `gate/` 协议与数据库 Alembic 迁移。
- **各子任务有效交付、真 Diff 审查与集成核对**：
  - **`T01`（频道 `T1`，`后端开发` / `D01`）**：`accepted`。已核对 `repository.py`、`git/repository.py`、`peer_projects.py`、`peer_client.py`、`local_remote_peers.py` 与依赖注入 Diff：无数据库迁移，支持 `.git/config` + linked worktree + `CREATE_NO_WINDOW` 回退，`/local/remote-peers/projects` 受 `LocalPeerGuard` 与 `Cache-Control: no-store` 保护且不泄露凭据或 `grant_token`。
  - **`T02`（频道 `T2`，`移动端开发` / `D02`）**：`accepted`。已核对 `DeviceProjectIndexStore.java`、`DeviceTargetRoutePolicy.java`、`ServerProfiles.java`、`AndroidShellBridge.java`、`DeviceConnectionController.java`、`ActivityTransitionExtras.java`、`MainActivity.java` 真实 Diff：保持按 Origin 隔离的 `WebViewProfile` / Cookie / `WebViewEgress` 安全边界，路径白名单二次复核并经 `GateUrlPolicy.classify` 校验，同源/跨源 `pendingTargetEntryPath` 均一次性消费清理，失败停留原页并派发 `conflua-device-project-switch-result` 事件。
  - **`T03`（频道 `T3`，`前端开发` / `D03`）**：`accepted`。已核对 `projectShuttle.ts`、`useProjectShuttle.ts`、`ProjectDeviceShuttle.vue`、`RoomConversationHeader.vue`、`App.vue`、`useRoomDataSync.ts`、`remotePeersApi.ts`、`capacitorShellInfo.ts`、`roomApi.ts` 真实 Diff，跨端字段名、事件名与入口位置（PC 聊天室右上角搜索旁、移动端顶栏设备切换 `[🖥]` 左侧）均与总计划一致。
  - **`T04`（频道 `T4`，主责 `产品` 集成收口）**：`accepted`。审查阶段顺手完成两处跨端胶水强化并复验全绿：
    1. `web/src/services/remotePeersApi.ts`：放宽 `preferredTargetId` 对 `null`/`undefined` 的兼容解析，严格匹配总计划 §2 契约；
    2. `web/src/domains/remote/useProjectShuttle.ts` + `web/src/i18n/{zh-CN,en}.ts`：补齐 Android 特有错误码 `permission_denied`（`shuttle.permissionDenied`）与 `ssl_error`（`shuttle.sslError`）的精确本地化 Toast 提示，避免笼统退回不可达文案；
    3. 同步更新中英文多端帮助指南（`help/content/multi-device/{multi-pc,mobile}.md` 与 `help/content/en/multi-device/{multi-pc,mobile}.md`）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/domain/rooms/repository.py` + `src/conflua/infrastructure/git/repository.py` 实现标准化 Git remote URL 提取与 `(workspace_path, mtime, size)` 缓存（零 DB 迁移），`test_room_repository.py`（53 用例）、`test_git_repository_resolver.py`（6 用例）、`test_room_reader.py`、`test_room_service.py`、`tests/integration/test_repository_sql.py`（10 用例）全通过。 |
| A02 | 通过 | `GET /local/remote-peers/projects`（`local_remote_peers.py` + `peer_projects.py`）支持 `?refresh=true`、15s TTL 缓存、按 `serverDeviceId` 聚合与 `LAN(online) > Gate(online) > LAN(authorized) > Gate(authorized)` 选路、离线保缓存、401 吊销联动 `mark_revoked`、删除清缓存与 `no-store`，`test_peer_projects.py` 与 `test_local_remote_peers.py` 全通过。 |
| A03 | 通过 | `ProjectDeviceShuttle.vue`（`variant="desktop"`）挂载于 `RoomConversationHeader.vue` `.conversation-title-actions` 搜索/新建任务按钮左侧（双 Tab 可用、搜索展开/窄屏自动收敛），仅在去重设备数 ≥ 2 时显现；`App.vue` `switchTarget` 与 `DesktopPeerModals` 支持定向直达目标 `roomId` 并回落目标项目上次活跃频道；`projectShuttle.test.ts`、`useProjectShuttle.test.ts`、`DesktopPeerModals.test.ts` 全通过。 |
| A04 | 通过 | Android `DeviceProjectIndexStore`（`device_projects_v1`，设备合并/删除联动）+ `AndroidShellBridge` 3 新方法 + `DeviceTargetRoutePolicy` 白名单 + `DeviceConnectionController`/`MainActivity` 同源直跳与跨源 `recreate()` 直达及失败事件回传，前端 `App.vue` 顶栏 `[🖥]` 左侧挂载移动端穿梭钮 + `AppSheet`；Android 13 套件 78 用例（含 `DeviceTargetRoutePolicyTest`、`DeviceProjectIndexStoreTest`、`AndroidShellBridgeTest`、`DeviceConnectionControllerTest`）及 Web `capacitorShell.test.ts`、`useProjectShuttle.test.ts` 全通过。 |
| A05 | 通过 | `roomApi.ts` `fetchRoomsForGateDevice` 显式携带 `X-Conflua-Device`，`api.test.ts` 验证查询其他 Gate 设备遇 401 绝不误吊销当前活跃设备；`cacheKeys.ts` / `cacheStorage.ts` 在 `forgetInstance` 同步清理 `remote:project-index`；纯浏览器 LAN 模式返回空列表零显示。 |
| A06 | 通过 | `useRoomDataSync.ts`（`resolveRequestedRoomId`、`readRepoQuery`、`stripRepoQuery`）支持 `roomId` 失效时按 `?repo=` 重匹配、对方无此项目时 Toast 提示并优雅回落 `entryRoomId()`、落地频道后剥离临时 `?repo=`；`roomRepoFallback.test.ts`、`DesktopPeerModals.test.ts` 及 `/remote/pair` `redirect` 透传核验通过。 |
| A07 | 通过 | Python（`pytest` 1293 + SQL 集成 10、`mypy`、`ruff check`、`ruff format --check`）、Web（`typecheck`、`lint`、`format`、`vitest` 126 文件 908 用例、`vite build`）、Android（`gradlew testDebugUnitTest --rerun-tasks` 13 套件 78 用例 + `compileDebugJavaWithJavac`）与 `git diff --check` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run pytest` | 通过（`1293 passed in 143.96s`） |
| `uv run pytest tests/integration/test_repository_sql.py` | 通过（`10 passed in 0.99s`） |
| `uv run mypy src` | 通过（`Success: no issues found in 342 source files`） |
| `uv run ruff check src tests` | 通过（`All checks passed!`） |
| `uv run ruff format --check src tests` | 通过（`470 files already formatted`） |
| `pnpm --dir web typecheck` | 通过（0 errors；修复 1 处主责胶水 `MessageDescriptor` 类型后复验通过） |
| `pnpm --dir web lint` | 通过（0 errors, 0 warnings） |
| `pnpm --dir web format` | 通过（`All matched files use Prettier code style!`） |
| `pnpm --dir web test` | 通过（`126 passed (126)`，`908 passed (908)`） |
| `pnpm --dir web build` | 通过（`vue-tsc --build && vite build --mode prod`，`dist/` 产物构建成功） |
| `mobile/android: .\gradlew.bat testDebugUnitTest --rerun-tasks`（JDK 21 / Android SDK） | 通过（`BUILD SUCCESSFUL`，40/40 任务实跑，13 个测试套件 / 78 个用例 `failures=0, errors=0`；`T02` 同期完成 `assembleDebug` 通过） |
| `git diff --check` | 通过（退出码 0，无空白/冲突标记问题） |

## Risks and conclusion / 风险与结论

- **验收结论**：全部自动化测试、静态类型、代码风格与构建门禁均已通过，三端契约与安全边界核对一致，具备交付条件。
- **剩余需真机/多机实测冒烟项（本机单机自动化无法替代）**：
  1. 两台真实 PC（克隆同一 Git 仓库，分别使用 SSH/HTTPS）互联后，在 PC 桌面端聊天室右上角实测跨设备穿梭、离线降级提示及同设备多副本切换；
  2. Android 真机安装新 APK 后，先后访问两台含同仓库的 PC（含 LAN ↔ Gate 跨 Origin 切换与同 Gate 切换），核验顶部 `[🖥]` 左侧穿梭按钮显现、`AppSheet` 选人直达目标项目及断网停留原页提示。
- **提交与清理待用户确认**：
  - 未自动执行 `git commit` / `git push`；建议按主题提交或合并提交（如 `feat(remote): add cross-device project shuttle`）；
  - 本次临时拉起的 3 位研发会话（`后端开发`、`移动端开发`、`前端开发`）待用户确认保留或清理。
