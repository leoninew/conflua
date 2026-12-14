# Intent / 意图：GUI 退出按活跃会话条件确认与关闭会话、聊天室删除可选关闭会话

最后修改时间: 2026-11-30 21:02:00

## Review status / 审查状态

Accepted

## Background / 背景

围绕 Conflua 会话回收与桌面端退出体验，核查了三个场景的现状：

1. **GUI 应用退出（`src/conflua/bootstrap/desktop.py`）**：
   - 当前 `on_closing()` 无条件弹出 PyWebView 原生确认框（`window.create_confirmation_dialog`），即便没有任何活跃会话也会拦截用户退出。
   - 原生确认框不支持勾选项，用户无法在退出管理端时选择一并关闭所有活跃会话（Codex 线程仍留在共享 daemon 中）。
2. **频道归档（`ChannelArchiveDialog.vue` / `ChannelService.archive`）**：
   - 已具备「同时关闭未绑定其他频道的会话」非必选默认勾选（`true`）交互、部分失败恢复界面（`channel_archive_partial` + `SessionLookup`）以及 HTTP/Client/CLI/MCP 对齐。
   - 核查时发现一处隐藏事务边界隐患：`POST /api/channel/{channel_id}/archive` 使用了请求级事务 `ChannelServiceDependency`（`RequestTransactionMiddleware` 在响应状态码 `>= 400` 时回滚事务），导致命中 `409/503` 的 `channel_archive_partial` 时频道归档写入会被回滚，与「已归档、部分会话未关闭」契约不一致，需一并修正。
3. **聊天室删除（`RoomDeleteDialog.vue` / `RoomService.delete_room`）**：
   - 当前删除聊天室仅软删聊天室、频道、成员和待投递记录，完全不关闭关联会话；前端弹窗无勾选项且文案写「关联的会话不受影响」；HTTP / Client / CLI / MCP 均无 `close_session` 选项与部分失败恢复契约。

## Goals / 目标

1. **GUI 应用退出条件确认与关闭活跃会话**：
   - 当不存在任何活跃会话时，关闭桌面窗口无需确认直接退出。
   - 当存在活跃会话时，弹出带复选框的确认弹窗，提供非必选、**默认勾选（`true`）**的「退出时同时关闭所有活跃会话」选项：
     - 勾选时跳过离线消息通知，关闭全部活跃会话并同步离线状态后退出；若部分关闭失败，在弹窗展示失败会话明细并提供「仍要退出」兜底，绝不卡死退出。
     - 取消勾选时沿用既有逻辑，向本轮交互过的活跃频道发送「管理端已离线。」后退出。
2. **聊天室删除对齐频道归档交互**：
   - 后端 `RoomService.delete_room` 支持 `close_session: bool = True`（短写事务外关闭不再绑定其他活跃聊天室的会话，部分失败返回 `room_delete_partial` 409/503）。
   - 对齐 HTTP（`DELETE /api/room/{room_id}?close_session=...`）、`ConfluaClient`、CLI（`--close-session/--no-close-session`）、MCP（`room_delete`）与 `plugins/conflua/skills/conflua/SKILL.md`。
   - 前端 `RoomDeleteDialog` 删除聊天室时展示默认勾选（`true`）、非必选的「同时关闭未绑定其他聊天室的会话」，更新删除说明文案，并在 `room_delete_partial` 时移除本地已删聊天室、切走路由并展示失败会话 `SessionLookup` 列表。
3. **修正频道归档 HTTP 事务边界**：
   - `POST /api/channel/{channel_id}/archive` 改用独立短事务依赖，确保在返回 `409/503` `channel_archive_partial` 时已提交的频道归档不被 `RequestTransactionMiddleware` 回滚，且调用外部会话驱动时不持有数据库写锁。

## Non-goals / 非目标

- 不修改 SQLite 数据库 Schema 或新增 Alembic 迁移。
- 不改变分组删除、成员删除的既有交互逻辑。
- 不在 GUI 退出勾选关闭会话时删除聊天室、频道或成员历史记录。
- 不自动执行 `git commit` 或 `git push`。

## Scenarios / 场景

- **场景 1（GUI 无活跃会话退出）**：所有活跃聊天室的活跃频道均无 `available`/`busy` 绑定 Agent 会话，且内存中无存活托管 ACP worker；用户点击关闭窗口，应用直接退出，不弹确认窗。
- **场景 2（GUI 有活跃会话且默认勾选关闭退出）**：存在活跃 Codex / Antigravity 会话；用户关闭窗口弹出 `<DesktopExitDialog>`，默认勾选「同时关闭所有活跃会话」；点击退出后逐个关闭活跃会话（跳过离线通知）并正常退出。
- **场景 3（GUI 有活跃会话且取消勾选退出）**：用户取消勾选后点击退出，系统按既有逻辑发送「管理端已离线。」并保留底层 Codex 会话后退出。
- **场景 4（GUI 退出勾选关闭时部分会话关闭失败）**：部分会话因 daemon 断开或拒绝未能关闭，弹窗切换为部分失败视图，通过 `<SessionLookup>` 列出失败会话，并提供「取消」与「仍要退出」按钮确保用户可强制退出。
- **场景 5（删除聊天室默认勾选关闭未跨室共享会话）**：聊天室含多个活跃频道与绑定会话（其中部分会话仅属该聊天室，部分还绑定在另一活跃聊天室）；勾选关闭删除后，仅本聊天室独占会话被关闭，跨聊天室共享会话自动跳过保留；若部分关闭失败返回 `room_delete_partial`，本地列表移除已删聊天室并在弹窗展示失败明细。
- **场景 6（删除聊天室取消勾选关闭会话）**：前端取消勾选或 CLI 传 `--no-close-session` / MCP 传 `close_session=false`，聊天室软删成功且所有底层会话保持不动。
- **场景 7（频道归档部分关闭失败事务持久化）**：在真实 `create_app` + `RequestTransactionMiddleware` 下归档频道并触发 `channel_archive_partial`（409/503），数据库内频道状态仍保持 `archived` 而非被回滚为 `active`。

## Acceptance criteria / 验收标准

- **A01（聊天室删除后端 + CLI/MCP/Skill 与频道归档事务修正）**：
  - `RoomService.delete_room(..., close_session=True, driver=...)` 在独立短写事务提交软删后，于锁外复用 `MemberService.close_unreferenced_sessions()` 关闭无其他活跃聊天室绑定的会话；部分失败抛 `RoomDeletionPartialError`（HTTP 409/503，`code="room_delete_partial"`, `outcome="partial"`, `roomId`, `sessionCloseFailures`）。
  - HTTP `DELETE /api/room/{room_id}?close_session=...`、`ConfluaClient.room_delete`、CLI `conflua room delete --close-session/--no-close-session`、MCP `room_delete(room_id, close_session=True)` 及 `plugins/conflua/skills/conflua/SKILL.md` 全部对齐。
  - `POST /api/channel/{channel_id}/archive` 使用独立短事务依赖，带真实 `RequestTransactionMiddleware` 的测试验证频道归档与聊天室删除在返回 `409/503` 部分失败时数据库变更均已持久化不回滚。
- **A02（GUI 退出活跃会话判定、关闭服务与 PyWebView 桥接）**：
  - 精确汇总所有活跃聊天室活跃频道下 `presence in ("available", "busy")` 的绑定会话与内存中存活托管 ACP worker 会话；无活跃会话时 `on_closing()` 免确认直接退出。
  - 有活跃会话时通过非阻塞后台线程触发前端 `window.__confluaRequestDesktopExit({ activeSessionCount })`（页面未就绪时兜底退回原生确认弹窗）；暴露 `js_api` 桥接 `confirm_exit(close_sessions=True)`、`force_exit()`、`cancel_exit()`。
  - `close_sessions=True` 时跳过离线通知并逐个关闭活跃会话、同步离线状态，存在失败时返回 `{"status": "partial", "failures": [...]}`；`close_sessions=False` 时发送「管理端已离线。」后销毁窗口；`force_exit()` 无条件放行退出。
- **A03（前端聊天室删除与 GUI 退出弹窗交互 + i18n）**：
  - `RoomDeleteDialog.vue` 与 `RoomSwitcher.vue` 支持删除聊天室默认勾选（`true`）、非必选的关闭会话复选框与 `room_delete_partial` 部分失败恢复视图（复用 `SessionLookup`），`roomsStore.remove()` 在命中部分失败时仍清理本地缓存并移除已删聊天室。
  - 新增 `<DesktopExitDialog>` 并挂载到 `App.vue`，通过 `desktopExit.ts` 对接 `window.__confluaRequestDesktopExit` 与 `window.pywebview.api`，默认勾选（`true`）关闭所有活跃会话，支持加载态、部分失败 `SessionLookup` 展示与「仍要退出」兜底。
  - `zh-CN.ts` 与 `en.ts` 文案完整对称且通过 `i18n.test.ts`。
- **A04（集成核验与全量门禁）**：
  - 跨边界契约（HTTP `room_delete` / `room_delete_partial`、PyWebView JS Bridge、频道归档回归）核验通过；前后端全量静态检查、格式化检查与单测全部通过。

## Workload and decomposition / 工作量与拆分

- 本需求跨越「聊天室删除后端+接口+事务修正」「桌面端退出后端+运行时+PyWebView 桥接」「前端双弹窗+Store+API+i18n」「集成与回归验证」四个清晰职责边界，可拆分为 4 个零写冲突子任务并行推进：
  - `T01`：聊天室删除后端 + CLI/MCP/Skill + 频道归档独立事务修正（`A01`）
  - `T02`：GUI 退出活跃会话查询、批量关闭服务与 PyWebView 桥接（`A02`）
  - `T03`：前端聊天室删除弹窗与 GUI 退出弹窗交互 + i18n（`A03`）
  - `T04`：集成验证、跨边界契约核验与全量门禁回归（`A04`，依赖 `T01`、`T02`、`T03`）

## Questions and decisions / 问题与决策

- **Q1**：GUI 退出弹窗中「同时关闭所有活跃会话」默认勾选状态？
  - **决策（用户确认，频道 `seq: 5`）**：**默认勾选（`true`）**，与聊天室删除、频道归档保持一致（均为默认勾选、非必选）。
- **Q2**：频道归档是否需要修改前端交互？
  - **决策**：频道归档已有完整的默认勾选关闭会话与部分失败恢复交互，前端无需改动；后端修正 `archive_channel` 的 `RequestTransactionMiddleware` 事务边界缺陷以保证部分失败时归档不回滚。

## Risks / assumptions / 风险 / 假设

- PyWebView `window.events.closing` 同步运行在 WinForms/Cocoa UI 线程，若直接同步调用 `window.evaluate_js(...)` 会导致死锁；必须通过后台线程异步派发 `evaluate_js`，并在页面未就绪或调用失败时回退原生弹窗。
- GUI 退出勾选关闭会话时，若某会话关闭失败或超时，绝不能阻塞用户退出，必须提供「仍要退出」通道。

## User review notes / 用户审查记录

- 用户在频道 `seq: 3` 提出需求与核查要求，架构师在 `seq: 4` 汇报核查结论与方案，用户在 `seq: 5` 确认三处均默认勾选并授权使用 SpecFlow 记录、拆分、分配任务及由架构师审查验收。
