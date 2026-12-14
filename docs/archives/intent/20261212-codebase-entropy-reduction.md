# Intent / 意图：codebase-entropy-reduction

最后修改时间: 2026-12-12 12:44:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状痛点**：经过多轮快速功能迭代后，Web 前端与 Python 后端积累了明显的结构性熵增：
  1. **死代码与历史残留**：全仓存在孤儿文件（`web/src/domains/room/mobileNavigation.ts`）、78 个确认零引用的 i18n Key（中英文双份）、14 个确认零引用的 `room.css` 选择器（约 210 行，含历史移动端抽屉与旧平铺侧栏样式）、6 处零引用前端导出与 9 处仅剩测试调用的废弃导出/兼容别名，以及 7 处零引用 Python 函数/类。
  2. **Web 上帝文件**：`RoomPage.vue` 膨胀至 3,048 行（揉合数据同步/SSE、11 个弹窗/终端抽屉、全部资源 CRUD 与部分失败恢复、任务编排、搜索与桌面/移动端重复导航）；`room.css` 膨胀至 2,415 行（混杂全局基础类、跨领域远端控件样式、死样式与全部房间面板样式）。
  3. **Python 超大模块与反射兜底**：`infrastructure/codex/driver.py`（1,925 行）、`interfaces/client.py`（1,543 行）与 `bootstrap/desktop.py`（977 行，含 25 处 `getattr` 反射调用）单文件职责过重，存在多处分页/错误构造/参数组装重复代码。
  4. **后端 `dependencies.py` 违背与分层边界漂移**：7 个 infrastructure 能力缺少 `dependencies.py`，`bootstrap/*` 绕过能力 `dependencies.py` 直接构造具体适配器/仓储/存储实现，多个 HTTP 路由绕过 `dependencies.py` 直读 `app.state` / `request.state`，且 `interfaces/http/` 存在直接导入 `infrastructure/*` 的跨层依赖。
- **目标**：在不改变任何用户可见行为、对外 HTTP/MCP/WebSocket 契约与现有有效测试语义的前提下，执行系统性结构熵减（`E01` 死代码清理 + `E02` Web 上帝文件拆解 + `E03` Python 超大模块拆解与反射收敛 + `E04` 后端 `dependencies.py` 依赖组织与分层边界收口），显著降低单文件体量与维护认知负荷。

## Scope / 范围

- **E01（死代码与冗余清理）**：
  - 删除孤儿文件 `web/src/domains/room/mobileNavigation.ts`。
  - 在 `web/src/i18n/en.ts` 与 `web/src/i18n/zh-CN.ts` 同步清理 78 个确认无引用的死 Key。
  - 删除 `web/src/` 中 6 处完全零引用导出（`resetAppVersionCacheForTest`、`fetchChannelMessageHeads`、`READONLY_TERMINAL_THEME`、`isRemoteAccessBridgeAvailable`、`readStoredCurrentInstanceId`、`formatTime`）及 9 处零生产调用的废弃导出/兼容别名（同步精简对应已失效单测，无生产调用方残留）。
  - 删除 `web/src/domains/room/room.css` 中 14 个确认零引用 CSS 类（约 210 行）。
  - 删除 `src/conflua/` 中 7 处零引用符号（`ResolvedChannelRoom`、`resolve_channel_id`、`is_message_visible`、`monotonic_now`、`create_session_driver`、`create_queue_driver`、`create_capability_driver`）。
- **E02（Web 前端上帝文件拆解）**：
  - 将 `RoomPage.vue`（3,048 行）按职责拆解为 `useRoomResourceMutations.ts`、`useRoomTasks.ts`、`RoomDialogsHost.vue`、`useRoomDataSync.ts`、`RoomConversationHeader.vue` + `useRoomSearch.ts`（目标降至 ~1,100 行，降幅约 63%）。
  - 将 `room.css`（2,415 行）在清除死样式后，把 `.icon-button`/`.required-mark` 归位至 `style.css`、把远端切换按钮样式归位至 `domains/remote/`、把页面私有样式归位至 `RoomPage.vue`，其余按原级联顺序拆分为 6 个域样式文件并由 `room.css` 统一导入。
  - 可选增强（待用户确认是否纳入本轮）：`TaskDagView.vue`（1,447 → ~980 行，抽 `useTaskDagViewport.ts` + 去重 SVG marker）与 `RoomComposer.vue`（1,081 → ~840 行，抽 `ComposerAutocompletePopup.vue`）。
- **E03（Python 后端超大模块拆解与反射收敛）**：
  - 将 `infrastructure/codex/driver.py`（1,925 → ~420 行）拆出 `parsing.py`、`sessions.py`、`resume.py`、`delivery.py` 并消除 5 处重复逻辑，保留全部公开导入与测试 monkeypatch 路径。
  - 将 `interfaces/client.py`（1,543 → ~340 行）拆出 3 个领域 Mixin（`_client_rooms.py`、`_client_members.py`、`_client_messages.py`），消除 3 处请求构造重复，严格保留 `mcp.py` 运行时 `get_type_hints`/`inspect.signature` 反射契约。
  - 将 `bootstrap/desktop.py`（977 → ~380 行）拆出 `desktop_server.py`、`desktop_bridge.py`、`desktop_startup.py`，引入 `DesktopAppServices` 与 `@runtime_checkable Protocol`，将 `getattr` 反射由 25 处收敛至 3 处（仅保留平台探针），完整兼容 `test_desktop.py` 所有 patch 路径。
- **E04（后端 `dependencies.py` 依赖组织与分层边界收口）**：
  - 补齐 `infrastructure/{acp,claude,git,grok,images,preferences,runtimes,terminal}/dependencies.py`，并完善 `codex`、`antigravity`、`dispatch`、`persistence`、`remote_access` 的 `dependencies.py` 工厂，使全部 13 个基础设施能力统一提供工厂装配。
  - 将 `bootstrap/{dependencies,http,remote_access,preferences,storage,desktop,desktop_server,desktop_startup}.py` 统一改走各能力 `dependencies.py` 工厂，消除 `bootstrap` 对具体 adapter/store/driver/ORM 内部模块的直接实例化。
  - 将 HTTP 路由中散落的 `app.state` / `request.state` 直读与内联 `Depends` 统一收口到 `interfaces/http/dependencies.py`、`interfaces/http/filesystem/dependencies.py` 与 `interfaces/http/persistence.py`（含 `HttpDependencies.preferences`、`CallerMemberIdDependency`）。
  - 消除 `interfaces/http/` 对 `infrastructure/*` 的直接导入（`local_remote_proxy.py` 改依赖 `RemotePeerProxyPort`；`exception_handlers.py` 改依赖 `ExpectedRuntimeUnavailableError`），并让 `interfaces/{agy,codex,worktree}_local.py` 通过能力 `dependencies.py` 与协议端口获取驱动。
- **不在本轮范围**：不修改 `mobile/` 与 `gate/`；不改动任何业务交互、API 协议或数据库结构；Git 提交按用户后续授权分批执行。

## Acceptance criteria / 验收标准

- A01：`E01` 确认的 78 个死 i18n Key、孤儿文件、死导出、死 CSS 与 7 处 Python 死代码全部清理完毕，`i18n.test.ts` 与全量类型/Lint/单测通过，无残留引用。
- A02：`RoomPage.vue` 缩减至约 1,200 行以内，`room.css` 清除死样式并拆分为清晰的域样式文件（保持原级联顺序与 Portal/Skeleton/跨组件样式零破坏）。
- A03：`codex/driver.py` 缩减至约 500 行以内，`interfaces/client.py` 缩减至约 400 行以内，`bootstrap/desktop.py` 缩减至约 450 行以内且 `getattr` 降至 ≤ 3 处；所有 `mcp.py` 工具 Schema 反射、`Mock(spec=ConfluaClient)` 及既有后端单测零破坏。
- A04：全量门禁通过：`make check`（`mypy src tests`、`mypy migrations`、`ruff check`、`ruff format --check`、`vue-tsc`、`eslint`、`prettier --check`）与 `make test`（后端 `pytest tests/unit` + 前端 `vitest run --reporter=default --silent=false --no-color` 无警告），以及 `web` 生产构建通过。
- A05：全部 13 个基础设施能力均提供 `dependencies.py` 工厂；`bootstrap` 装配入口统一经由 `dependencies.py` 接线；`interfaces/http/` 对 `infrastructure`/`bootstrap` 的直接导入降为 0，HTTP 路由层直读 `.state` 降为 0。

## Workload and decomposition / 工作量与拆分

- 工作量涵盖 Web 与 Python 双端，目录边界天然正交：
  - `E01` 死代码清理作为首批前置收口（先消除死文件/死样式/死导出，减少后续拆解噪音）；
  - `E02`（纯 `web/`）与 `E03`（纯 `src/conflua/` + `tests/`）可独立并行推进并分别跑门禁，最后在主会话统一全量复验与收口。

## Questions and decisions / 未决问题与决定

- **Q1**：`E01` 中 9 处“仅剩单元测试调用、零生产调用方”的废弃导出/兼容别名是否一并删除并清理对应失效单测？
  - **决定**：用户已确认一并清理（不保留无生产调用方的历史废弃导出与兼容别名）。
- **Q2**：`E02` 是否顺带纳入 `TaskDagView.vue` 与 `RoomComposer.vue` 的拆解？
  - **决定**：用户已确认纳入本轮（`TaskDagView.vue` 拆出 `useTaskDagViewport.ts` 并去重 SVG marker；`RoomComposer.vue` 拆出 `ComposerAutocompletePopup.vue`）。
- **Q3**：后端 `dependencies.py` 依赖组织与分层边界违规是否并入本轮作为 `E04`？
  - **决定**：用户已确认直接并入本轮执行。

## Risks and review / 风险与审查记录

- **风险 1（CSS 级联与 Portal/Skeleton 破坏）**：`room.css` 被 `RoomLoadingSkeleton`、`ChannelBar`、`MemberPanel`、Reka Portal 和 `App.vue` 共享。
  - **缓解**：不盲目改 `<style scoped>`，仅迁出确认的全局类与页面私有类，其余按原文件顺序通过 `@import` 拆分，保持选择器特异性与级联顺序完全一致。
- **风险 2（Python 测试 monkeypatch 与 MCP 运行时反射）**：`test_desktop.py` / `test_processes.py` / `test_interrupt.py` 直接 patch 模块级符号，`mcp.py` 对 `ConfluaClient` 运行 `get_type_hints(..., include_extras=True)`。
  - **缓解**：在总计划中逐项锁定保留在原模块中的入口、运行时注解导入与兼容 re-export，每拆完一个文件立即跑对应测试集。
- **风险 3（动态 i18n Key 误删）**：已逐一排查所有模板拼接前缀（`peers.*`、`remoteAccess.*`、`tasks.states.*`、`errors.*`、`session.*` 等）并排除在删除清单外，删除后以 `i18n.test.ts` 与 `vue-tsc` 复核。
