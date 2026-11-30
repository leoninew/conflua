# Task / 子任务 T04：集成验证、跨边界契约核验与全量门禁回归

最后修改时间: 2026-11-30 21:59:23

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-desktop-exit-and-room-delete-session-close.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`；任务 ID：`T04`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A04`。
- 交付结果：
  1. 逐项核对 `T01`、`T02`、`T03` 跨边界契约一致性（HTTP `room_delete` / `room_delete_partial`、频道归档独立事务持久化、PyWebView `window.__confluaRequestDesktopExit` 与 `window.pywebview.api.{confirm_exit, force_exit, cancel_exit}`、中英文 i18n、CLI/MCP/`SKILL.md`）。
  2. 运行全量后端与前端质量门禁（`mypy`、`ruff check`、`ruff format --check`、全量 `pytest`、`pnpm run typecheck`、`pnpm run lint`、`pnpm run format`、全量 `pnpm run test`、`git diff --check`）。
  3. 重点核查边界与回归场景（GUI 无活跃会话免确认退出、有活跃会话默认勾选关闭与取消勾选发离线通知、关闭部分失败兜底「仍要退出」、聊天室删除跨室共享会话保留、频道归档回归与部分失败事务不回滚），整理测试与核验报告。

## Scope and files / 范围与文件

- **只读验证为主**，不直接修改生产代码；若发现缺陷或测试缺口，按协作契约记录复现证据并汇报 `@架构` 安排修复。
- 可写回报位置仅限本文「接收与进展」「交付与审查」章节。

## Inputs / 输入

- 直接前置任务：`T01`、`T02`、`T03` 全部经主会话（架构）审查为 `accepted` 后方可派发。

## Technical decisions / 局部技术设计

- 结合源码走查、自动化全量测试与针对性契约测试，对照 `A01`–`A04` 逐项给出可复核证据。

## Implementation outline / 实施安排

1. 核对 `T01`–`T03` 的实际 diff 与共享契约 1、契约 2 字段级一致性。
2. 执行后端全量门禁与前端全量门禁。
3. 核查边界条件与回归项，如有缺陷列出复现路径与影响面。
4. 填写交付与审查记录并向 `@架构` 汇报。

## Checks and risks / 检查与风险

- 后端全量门禁（Windows 统一加 `--no-sync`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest`
- 前端全量门禁：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 辅助检查：`git diff --check`、`git status --short`。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-desktop-exit-and-room-delete-session-close.md`（修订 1）；用户频道 `seq: 5` 授权 Verification；当前有效分配编号 `DERD-20261130-T04-02`（首轮 `DERD-20261130-T04-01` 的 3 项发现均已由 `T02-02` 与 `T03-02` 完成修复并经架构审查 `accepted`）；执行者：`测试-Codex-1（0SCW4DG0C02F2）`。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `45a2410` + 已由架构验收 `accepted` 的前置交付：
  - `T01`（`DERD-20261130-T01-01`，指纹 `74947d2e545a6446eab4f09ffa705f1f0637128c37f8b083f33f4a5713a0f0eb`）
  - `T02`（`DERD-20261130-T02-01`，摘要 `b08c7bbee12dc875606ce4bae1bdd1078db31fdf`）
  - `T03`（`DERD-20261130-T03-01`，`web/` +286/-81 及 5 个新增文件）
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改生产代码与总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报验收测试结论。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：`测试-Codex-1（0SCW4DG0C02F2）` 接收 `T04`（`DERD-20261130-T04-01`，修订 `1`）。Verify 授权依据为频道 `seq: 15` 派发及权威总计划登记的用户 `seq: 5` 授权。基线 `45a2410`，已核对三项前置交付均为 `accepted`，`T01` 17 文件指纹和 `T02` 13 文件摘要均匹配，`T03` 的 `web/` 11 个修改文件合计 `+286/-81`，另有 5 个新增文件。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 21:33:19 | `DERD-20261130-T04-01` / 测试-Codex-1 | 接收集成验证、契约核验与全量回归 | 总计划执行登记与上游交付指纹，结果回报在本文交付章节 |
| 2026-11-30 21:37:58 | `DERD-20261130-T04-01` / 测试-Codex-1 | 完成全量门禁、隔离事务集成与 Windows 原生桥接探测，复现退出挂起时无法强制退出 | 命令输出摘要和复现步骤见下节 |
| 2026-11-30 21:55:41 | `DERD-20261130-T04-02` / 测试-Codex-1（0SCW4DG0C02F2） | 接收修订 `1` 的终验复跑。复验首轮三项发现、`T01-02` 分层装配及全量门禁。 | 频道 `seq: 29` 与总计划执行登记。基线 `45a2410`，`T01-02`、`T02-02`、`T03-02` 均为 `accepted`。`T01-02` 指纹与交付匹配，`T03-02` 的变更范围与统计匹配，49 个产品及测试文件的合并 SHA-256 为 `ed8ed50740cb8d2c35f154eaa5632115ddb444ee08b615f286dab3f0e8be39f3`。 |
| 2026-11-30 21:59:23 | `DERD-20261130-T04-02` / 测试-Codex-1 | 完成全量门禁、Windows 原生 Vue 弹窗复验、隔离并发复现及依赖分层检查。 | 下方第二轮交付记录含结果与待仲裁的两种响应形状。 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- **交付**　`T04` / `DERD-20261130-T04-01` / 修订 `1`，由 `测试-Codex-1（0SCW4DG0C02F2）` 提交验证证据，请 `@架构（0SCW2E6MC02HK）` 审查并仲裁下列发现。
- **实际变更与范围**　本次仅更新 `T04` 验证记录。已核实索引无暂存变更，生产代码和测试使用接收时的共享快照，无 Git 提交或推送。
- **验收结论**　全量门禁通过。`A01` 及频道归档回归通过，`A02/A03` 的正常路径与已返回部分失败的恢复路径通过。`A02` 强制退出兜底在关闭操作持续挂起时失效，`A04` 整体验收建议暂缓，待架构仲裁和复验。
- **版本**　共享工作区 `d:/sourcecodes/mywork/conflua`，`HEAD=45a241030e13a29618aebfe696ffd12eaba7351c`。`T01` 的 17 文件 SHA-256 指纹、`T02` 的 13 文件补丁摘要均与接收依据匹配，`T03` 的 `web/` 为 11 个修改文件 `+286/-81` 及 5 个新增文件。按 `T01` 的 `路径 blob` 清单算法对 46 个产品及测试文件计算的合并 SHA-256 为 `6b2787ff58aff9c675ef75a2198fa143285552a590289192feb45db59c090834`。

### 跨边界核验

| 验收项 | 核对结果与证据 |
| --- | --- |
| `A01` 聊天室删除 | `DELETE /api/room/{room_id}` 的布尔查询参数 `close_session` 默认 `true`，成功为 `204`。`409` 对应仅 `rejected`，存在 `unknown` 时为 `503`。实际错误体含 `code=room_delete_partial`、`error`、`requestId`、`outcome=partial`、`roomId` 以及 `sessionCloseFailures[]` 的 `sessionId/code/status/bindings`，请求 ID 与 `X-Request-Id` 一致。`ConfluaClient` 保留错误字段，CLI 双开关和 MCP `room_delete` 转发 `false`，仓库 `SKILL.md` 指引已删后按会话单独处理、未知结果先查询。`test_room_delete_closes_only_unreferenced_active_channel_sessions_after_commit` 证实跨室共享会话保留，同室重复绑定只尝试关闭一次，`test_room_delete_skips_session_discovery_when_closure_is_disabled_or_has_no_driver` 证实关闭选项禁用时跳过发现和关闭。 |
| `A03` 聊天室删除 Web | `roomApi.ts` 映射 `closeSession` 到 `close_session` 并默认 `true`，`api.ts` 按上列字段识别部分结果。`rooms.ts` 只在匹配目标 `roomId` 的部分结果中清理本地列表与缓存，继续抛出给弹窗。`RoomSwitcher.vue` 为当前已删房间换路由到下一房间或空入口，`RoomDeleteDialog.vue` 保留结果并锁定确认按钮，用 `SessionLookup` 逐项显示失败。默认勾选、可取消勾选和部分结果覆盖见 `api.test.ts`、`roomApi.test.ts`、`rooms.test.ts`、`RoomDeleteDialog.test.ts`。 |
| `A02/A03` 桌面退出 | 活跃集合合并 DB 活跃房间／频道中 `available` 或 `busy` 的未删除 Agent 绑定与内存存活 ACP worker 并去重。零活跃直接退出。`desktop.py` 在后台线程调用 `window.__confluaRequestDesktopExit({activeSessionCount})` 并使用返回的布尔值，`App.vue` 挂载对话框。`confirm_exit(true/false)`、`force_exit()`、`cancel_exit()` 的方法名和位置对齐，Python 返回 `closing` 与空 `failures` 或 `partial` 与 `sessionId/code/status/bindings`，取消返回 `cancelled`。`true` 跳过离线通知并同步已关会话绑定状态，`false` 走原离线通知，只对当前运行期交互过的活跃频道发送消息。未就绪或 JS 不可用时转原生确认。证据为 `test_desktop_exit.py`、`test_desktop.py`、`DesktopExitDialog.test.ts` 及 Windows 原生探测。进行中兜底和响应校验见下列发现。 |
| `A01/A04` 频道归档与 i18n 回归 | 归档依赖改用 `deps.scope`，请求体 `{name, closeSession}` 及成功和部分结果的 Web 消费方式沿用既有契约。`test_lifecycle_partial_transactions.py` 以真实 `create_app`、请求事务中间件和文件 SQLite 跑聊天室删除与频道归档各自的 `409/503` 四例。在关闭驱动回调内部另开写事务即可读到已提交状态，错误响应后状态仍为软删／`archived`。`useChannelArchive.test.ts`、`channels.test.ts`、`channelApi.test.ts` 和 `api.test.ts` 覆盖默认关闭、取消勾选、归档本地列表及部分结果。`i18n.test.ts` 验证两套翻译键一致，重复提示见下列发现。 |

### 命令输出

| 目录 | 命令 | 结果 |
| --- | --- | --- |
| 根目录 | `uv run --locked --no-sync mypy src tests migrations` | `Success: no issues found in 328 source files`，退出 0 |
| 根目录 | `uv run --locked --no-sync ruff check .` | `All checks passed!`，退出 0 |
| 根目录 | `uv run --locked --no-sync ruff format --check .` | `634 files already formatted`，退出 0 |
| 根目录 | `uv run --locked --no-sync pytest` | 默认 `testpaths=tests/unit` 全量 `844 passed in 14.93s`，退出 0 |
| 根目录 | `uv run --locked --no-sync pytest tests/integration` | 补跑全部 19 项集成测试，`19 passed in 5.81s`，退出 0 |
| `web/` | `pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | `vue-tsc --build` 与 `eslint .` 通过，`All matched files use Prettier code style!`，Vitest `49 passed` 文件／`357 passed` 测试，整链退出 0 |
| 根目录 | `git diff --check`、`git status --short`、`git status --short --untracked-files=all` | `diff --check` 退出 0。相对 HEAD 为 40 个已跟踪修改、12 个未跟踪文件，全部属于 T01/T02/T03 或本功能过程文档。6 个未跟踪的产品和测试文件另以 `git diff --no-index --check -- NUL <path>` 核对，均无空白诊断。 |
| 根目录 | `uv run --locked --no-sync python -`，隔离 Windows EdgeChromium/PyWebView 探测 | `empty`、`keep`、`partial` 三个进程均退出 0。隐藏窗口使用真实 `DesktopExitBridge` 和内联 JS、替身会话服务，验证无活跃即关、JS `confirm_exit(false)` 仅通知、`partial` 结构、取消后可再请求以及 `force_exit()` 销毁窗口。 |

### 发现与待仲裁事项

1. **强制退出在当前关闭操作挂起时不可用，影响 `A02/A04`。** 已接受的共享契约 2 要求 `force_exit()` 无条件放行，意图要求关闭失败或超时仍可退出。复现步骤为启动 `confirm_exit(true)`，以可阻塞的替身 `close_active_sessions()` 保持调用未返回，在线程进入关闭服务后调用 `force_exit()` 并尝试原生关闭。隔离探测实际输出 `Desktop exit is already in progress`，`_on_closing()` 返回 `False`，退出回调计数仍为 0，释放替身后才收到 `closing`。前端等待同一个 Promise，`busy=true` 时「仍要退出」尚不可用，取消和弹窗关闭也受阻。已返回 `partial` 的窗口可以强制退出。请架构裁定进行中兜底，并复验延迟或未兑现的桥接调用可终止退出等待。位置 `src/conflua/bootstrap/desktop.py:239`、`src/conflua/bootstrap/desktop.py:265`、`src/conflua/bootstrap/desktop.py:306`、`web/src/services/desktopExit.ts:139`、`web/src/components/DesktopExitDialog.vue:38`。
2. **桌面桥接消费者对缺失或无效失败明细的校验较宽松。** 使用测试替身让 `confirm_exit` 返回 `{status: 'partial'}`，或在 `failures` 中传入字段缺失的条目。按当前解析器，缺失 `failures` 被当作空数组，非法条目被过滤，弹窗无法显示相应会话。`cancel_exit()` 返回的 `status` 也未被消费端校验。当前 Python 发送形状符合约定。请架构裁定是否要求前端将字段缺失和条目畸形统一视为协议错误，并补齐对应测试。位置 `web/src/services/desktopExit.ts:35`、`web/src/services/desktopExit.ts:92`。
3. **失败提示文案重复。** 删除聊天室返回匹配目标的 `room_delete_partial` 时，模板同时显示「聊天室已删除，但部分关联会话未能关闭，请检查以下会话状态。」的状态提示和带请求 ID 的同义 `alert`。桌面退出桥接拒绝、或 `partial` 无有效明细时，同一 `desktopExit.exitFailed` 同时用于状态和 `alert`。可用上列替身输入触发，模板和状态赋值可复核。请架构裁定合并提示并保留请求 ID。位置 `web/src/domains/room/roomDeleteDialog.ts:110`、`web/src/domains/room/RoomDeleteDialog.vue:9`、`web/src/domains/room/RoomDeleteDialog.vue:73`、`web/src/services/desktopExit.ts:152`、`web/src/components/DesktopExitDialog.vue:6`。

- **待验范围**　原生探测覆盖 Windows EdgeChromium 与真实 PyWebView 桥，使用隔离 JS 和替身会话，Vue 弹窗及真实运行时驱动以自动化测试、源码对照为证。本次未在 macOS Cocoa 或在线 Codex／Antigravity 会话上执行实机退出。复现中的关闭调用由受控替身阻塞，尚未测量真实驱动出现持续挂起的概率。

### 第二轮终验 `DERD-20261130-T04-02`

- **交付结论**　`T04` 方案修订 `1`。首轮强退兜底与重复提示已复验通过，原 `partial` 明细缺失与畸形数据问题已修复，`T01-02` 分层装配及事务回归通过。全量门禁通过。严格响应核验仍有两种形状与权威总计划不同，请架构裁定 `A04` 验收时是否接受这两处兼容行为。
- **范围与版本**　`HEAD=45a241030e13a29618aebfe696ffd12eaba7351c`。`T01-02` 20 文件指纹 `80bd405a5e5d9c3326e41ab7dc4bb397cbabb09f1418ec505f35f082bc4812c8` 与交付一致，`T02-02` 13 文件、`T03-02` 16 文件，合计 49 个产品及测试文件的 SHA-256 为 `ed8ed50740cb8d2c35f154eaa5632115ddb444ee08b615f286dab3f0e8be39f3`。本轮变更范围仅为本任务文档。

| 复验项 | 结果与证据 |
| --- | --- |
| `T01-02` 分层与事务 | `bootstrap/dependencies.py:65` 装配独立 `ChannelService`，经 `HttpDependencies.independent_channel_service` 注入。`interfaces/http/channels/dependencies.py:19` 只从容器获取服务，`GitWorktrees` 与数据库路径留在装配层。`test_dependencies.py` 覆盖工厂委派。真实 `create_app` 与文件 SQLite 的四个部分失败用例均通过，驱动关闭前已提交，`409/503` 响应后仍保留归档／软删状态。 |
| 首轮发现 1，隔离并发 | `uv run --locked --no-sync python -` 用事件阻塞 `confirm_exit(True)` 的关闭服务。`force_exit()` 在阻塞尚未释放时约 `0.16 ms` 返回 `{'status': 'closing', 'failures': []}`，`_on_closing()` 变为 `True`。重复强退和晚返回的部分失败都没有导致重复回调或重复销毁调度，释放后原确认仍返回 `closing`。全量单测也包含三组相关并发用例。 |
| 首轮发现 1，Windows 实际弹窗 | `uv run --locked --no-sync python -` 运行隐藏的 Windows EdgeChromium/PyWebView 窗口，以本地 Vite 加载真实 `DesktopExitDialog.vue`。关闭事件打开 Vue 弹窗，默认勾选。点击「退出」后强退按钮初始未出现。配置阈值为 `3000 ms`，该隐藏窗口一次实测在约 `4958 ms` 观察到启用的「仍要退出」。点击后原生窗口在确认仍阻塞时关闭，后端返回 `closing` 且 `_on_closing()` 为 `True`。 |
| 首轮发现 2，桥接校验 | 同一真实浏览器环境对 `confirm_exit` 和 `force_exit` 注入替身响应。缺少响应、缺 `failures`、`partial` 空数组、包含非法条目及未知状态均触发拒绝。`cancel_exit` 的 `null`、字符串、空对象及错误状态也被拒绝。下方记录额外探测的两种例外。 |
| 首轮发现 3，提示去重 | 在真实 EdgeChromium DOM 挂载 `DesktopExitDialog.vue`、`RoomDeleteDialog.vue`，以中英文各测一次。桌面畸形响应仅显示一个失败 `alert`，房间部分失败显示简短已删除状态和一条含请求 ID 的详细警告。 |

| 工作目录 | 检查 | 结果 |
| --- | --- | --- |
| 根目录 | `uv run --locked --no-sync mypy src tests migrations` | `Success: no issues found in 328 source files` |
| 根目录 | `uv run --locked --no-sync ruff check .` | `All checks passed!` |
| 根目录 | `uv run --locked --no-sync ruff format --check .` | `634 files already formatted` |
| 根目录 | `uv run --locked --no-sync pytest` | `847 passed in 7.44s`，完整默认单测套件 |
| 根目录 | `uv run --locked --no-sync pytest tests/integration` | `19 passed in 3.02s`，完整集成套件 |
| `web/` | `pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | 整链退出 `0`，Vitest `49` 个文件、`358` 项通过 |
| 根目录 | `git diff --check`、`git status --short --untracked-files=all` | 空白检查退出 `0`，43 个已跟踪修改和 12 个未跟踪文件均在共享快照及功能文档范围内。 |

**严格契约待仲裁**　向真实 DOM 使用的 API 消费端注入以下响应，探测确认两者均被接受。当前 Python 实现正常退出返回 `failures: []`，取消返回 `{'status': 'cancelled'}`。

1. `cancel_exit` 返回 `undefined` 时成功。这是 `T03-02` 交付记录和测试显式保留的兼容行为，权威总计划列出的返回值为 `{'status': 'cancelled'}`。位置 `web/src/services/desktopExit.ts:99`。
2. `confirm_exit` 返回 `{status: 'closing', failures: [validFailure]}` 时成功。解析器验证了数组元素，`closing` 分支仍可携带失败明细，随后 UI 按正在退出处理。权威契约规定 `closing` 用空数组。位置 `web/src/services/desktopExit.ts:41`。

**覆盖范围**　实际 Windows 原生窗口、真实 Python 桥及 Vue 组件已联合验证。运行时关闭由受控替身阻塞，macOS Cocoa 与在线 Codex／Antigravity 会话不在本次原生探测覆盖内。
