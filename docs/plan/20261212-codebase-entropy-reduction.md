# Plan / 计划：codebase-entropy-reduction

最后修改时间: 2026-12-12 12:50:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261212-codebase-entropy-reduction.md`
- 代码基线：`eb46daf`（`develop` 分支，工作区干净）
- 验收编号：`A01`、`A02`、`A03`、`A04`、`A05`

## Technical decisions / 技术设计与决策

### 1. E01 死代码与冗余清理
- **Web 死 i18n Key（78 个）**：在 `web/src/i18n/en.ts` 与 `web/src/i18n/zh-CN.ts` 同步删除审计确认的 78 个零引用 Key（保留 `i18n.test.ts` 断言的 `remote.pickerTitle` 与全部动态拼接家族）。
- **Web 孤儿文件与死导出**：
  - 删除 `web/src/domains/room/mobileNavigation.ts`。
  - 删除 6 处全仓零引用导出：`appMeta.ts:resetAppVersionCacheForTest`、`channelApi.ts:fetchChannelMessageHeads`、`memberTerminal.ts:READONLY_TERMINAL_THEME`、`remoteAccessBridge.ts:isRemoteAccessBridgeAvailable`、`remoteContext.ts:readStoredCurrentInstanceId`、`utils/time.ts:formatTime`。
  - （按 Q1 确认后）清理 9 处零生产调用的废弃导出/兼容别名及其仅测这些废弃符号的单测用例：`deviceDirectory.ts`（旧聚合/探测 helper）、`speechPlayback.ts:AUTO_READ_STORAGE_KEY`、`remotePeersApi.ts:listPeers`、`roomApi.ts:bindRoomMember/unbindRoomMember`、`taskApi.ts:fetchTask/clearTasks`、`inlineSkills.ts:removeInlineSkill`、`memberDisplayName.ts:isSameWorkingDirectory`、`roomSelection.ts:resolveStoredEntryRoomId`、`taskTree.ts:taskRelations`。
- **Web 死 CSS**：清除 `web/src/domains/room/room.css` 中 14 个确认零引用类（`.room-navigation-drawer*`、`.room-navigation-heading`、`.room-navigation-footer`、`.sidebar-sortable-list`、`.sidebar-node`、`.sidebar-drag-*`、`.sidebar-node-name`、`.sidebar-item-icon`、`.sidebar-list-item`、`.member-row`、`.message-time`、`.routing-error`），同步删去共享规则中的死选择器分支。
- **Python 死代码**：删除 `application/dto/channels.py:ResolvedChannelRoom`、`application/persistence.py:resolve_channel_id`、`domain/rooms/rules.py:is_message_visible`、`infrastructure/acp/session.py:monotonic_now`、`infrastructure/codex/dependencies.py:create_session_driver/create_queue_driver/create_capability_driver`。

### 2. E02 Web 前端上帝文件拆解
- **`RoomPage.vue`（3,048 → ~1,100 行）**：按 5 步渐进抽离，保持 props/events/路由守卫零变化：
  1. `web/src/domains/room/useRoomResourceMutations.ts`（~760 行）：成员/分组/频道 CRUD、跨频道迁移、部分失败删除恢复、清空、归档与会话候选加载。
  2. `web/src/domains/room/useRoomTasks.ts`（~110 行）：任务 store、弹窗状态、任务 CRUD 与同步 watcher。
  3. `web/src/domains/room/RoomDialogsHost.vue`（~200 行）：收敛 11 个弹窗及 `MemberTerminalDrawer` 状态与模板。
  4. `web/src/domains/room/useRoomDataSync.ts`（~680 行）：路由解析、房间/频道加载、分页、SSE 事件流与 keep-alive 生命周期（通过单向回调避免循环依赖）。
  5. `web/src/domains/room/RoomConversationHeader.vue` + `useRoomSearch.ts`（~200 行）：会话顶栏、搜索栏与状态处理；同时消除桌面/移动端 `ChannelBar` 与 `MemberPanel` 的重复属性绑定。
- **`room.css`（2,415 行拆解）**：
  - 清除死样式后，将 `.icon-button`、`.required-mark` 提升至 `web/src/style.css`；将 `.desktop-peer-menubar` / `.remote-instance-button*` 迁至 `web/src/domains/remote/remote-controls.css`（由 `App.vue` 或 `main.ts` 引入）；将 `.room-initial-state`、`.room-alert` 收入 `RoomPage.vue` `<style scoped>`。
  - 其余按原级联顺序拆分为 `room-layout.css`、`room-sidebar.css`、`room-conversation.css`、`room-composer.css`、`room-details.css`、`room-responsive.css`，由 `room.css` 按精确顺序 `@import`。
- **可选加餐（按 Q2 确认）**：`TaskDagView.vue` 拆出 `useTaskDagViewport.ts` 并合并 7 个重复 SVG `<marker>`；`RoomComposer.vue` 拆出 `ComposerAutocompletePopup.vue`。

### 3. E03 Python 后端超大模块拆解与反射收敛
- **`infrastructure/codex/driver.py`（1,925 → ~420 行）**：
  - 拆出 `codex/parsing.py`、`codex/sessions.py`、`codex/resume.py`、`codex/delivery.py`；
  - 消除 5 处重复（`list_sessions` 复用 `iter_loaded_pages`、复用 `reasoningEffort` 与 `_is_thread_not_loaded_error` 与 `read_thread_summary`、合并重复 `except` 与 `SessionResumeRejectedError` 构造）；
  - **严格约束**：`_rpc()` 留在 `driver.py` 内解析全局 `ProxyRpc`，`interrupt` 将 `clock=monotonic, sleeper=sleep` 从 `driver.py` 传入 helper，保留 `driver._rpc` / `driver._ensure_persistent` / `driver._persistent_lock` 与 `hasattr(..., "set_disconnect_callback")` 兼容测试替身。
- **`interfaces/client.py`（1,543 → ~340 行）**：
  - 拆出 `interfaces/_client_rooms.py`（`_RoomsChannelsPreferencesMixin`）、`interfaces/_client_members.py`（`_MembersSessionsMixin`）、`interfaces/_client_messages.py`（`_MessagesTasksMixin`），由 `ConfluaClient` 继承；
  - 抽出 `_agent_preferences_patch`、`_resolve_entity_id_by_seq`、`_task_fields_body` 去重，并以 `isinstance(current, URLError)` 取代 `getattr(current, "reason", None)`；
  - **严格约束**：所有 Mixin 均为真实继承方法（非 `__getattr__`），所有注解类型在模块顶层运行时导入，确保 `mcp.py` 的 `inspect.signature` 与 `get_type_hints(..., include_extras=True)` 及 `Mock(spec=ConfluaClient)` 完全兼容。
- **`bootstrap/desktop.py`（977 → ~380 行，`getattr` 25 → 3）**：
  - 拆出 `bootstrap/desktop_server.py`、`bootstrap/desktop_bridge.py`、`bootstrap/desktop_startup.py`，在 `desktop.py` 保留向后兼容 re-export；
  - 引入 `DesktopAppServices.from_app(app)`、`_LoopAwareApiServer`、`_FileDialogEnum`/`_HasFileDialog` Protocol 与 `_is_frozen()`，将 25 处 `getattr` 收敛至 3 处平台探针；
  - **严格约束**：`DesktopExitBridge`、`_active_exit_session_ids`、`_desktop_exit_session_service`、`_publish_exit_notifications`、`run_desktop`、`main` 与 `socket/threading/time/uvicorn` 模块级引用保持 `test_desktop.py` 全部 monkeypatch 路径有效。

### 4. E04 后端 `dependencies.py` 依赖组织与分层边界收口
- **基础设施能力工厂补全（13/13）**：
  - 新增 `infrastructure/{acp,claude,git,grok,images,preferences,runtimes,terminal}/dependencies.py`；
  - 完善 `infrastructure/codex/dependencies.py`（补 `CodexDriver`、`create_codex_terminal_bridge`、`restart_codex_daemon`、`running_codex_session_ids`）、`infrastructure/antigravity/dependencies.py`（保持 `create_antigravity_adapter(..., conflua_url: str)` 必填，新增离线查询专用 `create_local_antigravity_adapter`，并移除 `AcpRuntimeAdapter`/`AntigravityRuntimeAdapter` 中硬编码的 `"http://127.0.0.1:9081"` 默认值）、`infrastructure/dispatch/dependencies.py`（改调 `create_image_store`）、`infrastructure/persistence/dependencies.py`（补 `Database`、`create_operation_guard`、`create_request_repository_scope`、`open_database_from_url`、`migrate_database_from_url`）、`infrastructure/remote_access/dependencies.py`（补 `create_lan_access_runtime`、`create_remote_peer_client`、`create_remote_peer_proxy` 与端口所需类型导出）。
- **`bootstrap/*` 统一经由能力 `dependencies.py` 接线**：
  - 重构 `bootstrap/{dependencies,http,remote_access,preferences,storage,desktop,desktop_server,desktop_startup}.py`，消除对具体基础设施内部模块的直接构造；同步更新 `test_storage.py`、`test_local_remote_peers.py`、`test_local_remote_proxy.py`、`test_peer_proxy_thread.py` 的 monkeypatch 目标至对应工厂函数。
- **HTTP 依赖收口与零跨层导入**：
  - 在 `application/remote_access/ports.py` 新增 `RemotePeerProxyPort` / `UpstreamHttpResponsePort` / `UpstreamWebSocketPort`，由 `RemotePeerProxy` 实现 `relay_response_headers` / `is_grant_error_body`，使 `interfaces/http/local_remote_proxy.py` 零导入 `infrastructure`；
  - 在 `application/errors/members.py` 新增 `ExpectedRuntimeUnavailableError` 标记基类并由 7 个预期运行时不可用异常继承，使 `interfaces/http/exception_handlers.py` 零导入 `infrastructure`；
  - 在 `interfaces/http/dependencies.py` 集中声明 `LocalRemoteAccessController`、`OptionalLocalRemoteAccessDependency`、`LocalRemoteAccessDependency`、`RemotePeersDependency`、`RemoteProxyDependency`，在 `interfaces/http/filesystem/dependencies.py` 独立声明 `DirectoryBrowseServiceDependency`，在 `interfaces/http/persistence.py` 新增依赖 `RequestScopeDependency` 的 `CallerMemberIdDependency`，并在 `HttpDependencies` 中补充 `preferences`；
  - 让 `interfaces/{agy,codex,worktree}_local.py` 经由能力 `dependencies.py` 与 `LocalWorktreeDriver` 协议获取驱动。

## Implementation steps / 实施步骤

1. **阶段 1（E01 死代码清理）**：清理 Web 死 i18n Key、孤儿文件、死导出、死 CSS 及 Python 死代码，跑一轮 `make check` + `make test` 建立干净中间态。
2. **阶段 2（E02 与 E03 并行/分批推进）**：
   - E02：按序拆解 `room.css` 与 `RoomPage.vue`（及可选的 `TaskDagView.vue` / `RoomComposer.vue`），每步执行 `vue-tsc` + `eslint` + `prettier` + `vitest`。
   - E03：按序拆解 `bootstrap/desktop.py`、`interfaces/client.py`、`infrastructure/codex/driver.py`，每步执行 `mypy` + `ruff` + `pytest tests/unit`。
3. **阶段 3（E04 依赖组织与分层边界收口）**：补全基础设施 `dependencies.py`、重写 `bootstrap` 接线、收口 HTTP `dependencies.py` 与跨层端口，跑一轮 AST 边界巡检与后端测试。
4. **阶段 4（整体验证与收口）**：执行全量 `make check`、`make test` 与 `cd web && corepack pnpm build`，补写 `docs/verification/20261212-codebase-entropy-reduction.md`。

## Tasks and coordination / 子任务与协调

本轮在主会话统筹执行（可按 E02 前端与 E03 后端无文件重叠边界并行委托子任务实施），待用户确认方案与 Q1/Q2 决策后进入实施。

- 方案修订、权威协调根与主责：`/Users/hui/Documents/SourceCodes/conflua`（基线 `eb46daf`）。
- 阶段授权：用户已确认 `Accepted` 意图与计划，并明确批准 Q1（清理全部 9 处零生产调用废弃导出及失效单测）与 Q2（一并纳入 `TaskDagView.vue` 与 `RoomComposer.vue` 拆解）。

## Checks and review / 检查与审查记录

- 门禁入口：`make check`、`make test`、`cd web && corepack pnpm exec vitest run --reporter=default --silent=false --no-color`、`cd web && corepack pnpm build`。
- 审查状态：已批准，进入并行实施（Web 组负责 `web/`，Python 组负责 `src/conflua/` 与 `tests/`）。
