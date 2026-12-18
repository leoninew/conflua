# Verification / 验证：ui-order-persistence

最后修改时间: 2026-12-18 17:41:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- 对照 `docs/intent/20261218-ui-order-persistence.md` 与 `docs/plan/20261218-ui-order-persistence.md` 核对全部差异，严格限定在服务端 `ui-order.json` 轻存储、`/api/ui-order` 路由与前端项目/频道/成员树排序接线范围内，未修改业务数据库表结构、未添加 `localStorage` 自动迁移逻辑，也未触碰工作区基线（`develop` `bee6d562`）既有未提交文件。
- 本次新增与修改文件清单：
  - **后端新增**：
    - `src/conflua/application/dto/ui_order.py`
    - `src/conflua/application/errors/ui_order.py`
    - `src/conflua/application/ui_order/__init__.py`、`ports.py`、`service.py`
    - `src/conflua/infrastructure/ui_order/__init__.py`、`store.py`、`dependencies.py`
    - `src/conflua/bootstrap/ui_order.py`
    - `src/conflua/interfaces/http/ui_order/__init__.py`、`dependencies.py`、`routes.py`
  - **后端接线**：
    - `src/conflua/application/errors/__init__.py`
    - `src/conflua/interfaces/http/dto.py`
    - `src/conflua/bootstrap/dependencies.py`
    - `src/conflua/bootstrap/http.py`
    - `src/conflua/interfaces/http/routes.py`
    - `src/conflua/interfaces/http/middleware.py`
    - `src/conflua/interfaces/http/exception_handlers.py`
  - **前端新增与接线**：
    - `web/src/services/uiOrderApi.ts`、`web/src/stores/uiOrder.ts`
    - `web/src/composables/useStoredOrder.ts`
    - `web/src/domains/room/useRoomCrud.ts`
    - `web/src/domains/channel/useChannelOrder.ts`
    - `web/src/domains/room/useRoomResourceOrder.ts`
    - `web/src/stores/rooms.ts`、`web/src/stores/remoteSession.ts`、`web/src/App.vue`
  - **测试与文档**：
    - `tests/unit/interfaces/test_ui_order.py`
    - `web/tests/stores/uiOrder.test.ts`、`web/tests/domains/room/useRoomCrudOrder.test.ts`
    - 更新：`web/tests/domains/channel/useChannelOrder.test.ts`、`web/tests/domains/room/useRoomResourceOrder.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/stores/remoteSession.test.ts`、`web/tests/AppDocumentTitleAndOffline.test.ts`
    - SpecFlow 文档：`docs/intent/20261218-ui-order-persistence.md`、`docs/plan/20261218-ui-order-persistence.md`、`docs/verification/20261218-ui-order-persistence.md`
- **实施中微调**：`useRoomsStore.load()` 对 `uiOrder.ensureLoaded()` 采用非阻塞并行触发（`void uiOrder.ensureLoaded()`），避免 `/api/ui-order` 慢响应或未就绪时阻塞 `/api/rooms` 业务数据加载，保持排序提示与核心业务解耦。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/interfaces/test_ui_order.py`（13 项测试）验证 `resolve_ui_order_path` 与 `preferences.json` 路径一致、`build_app` 将 `ui-order.json` 落盘到 `preferences.store.path.parent`、`FileUiOrderStore` 原子写入与按 `rooms`/`channels`/`memberTrees` 局部合并互不覆盖，以及 `GET/PATCH /api/ui-order` 绕过 `RequestTransactionMiddleware` 不开启数据库事务。 |
| A02 | 通过 | `tests/unit/interfaces/test_ui_order.py` 验证文件缺失、坏 JSON、非对象根节点、非法 UTF-8 与部分损坏字段时静默降级且不覆写损坏原文件；磁盘 `OSError` 返回 503（`ui_order_read_failed` / `ui_order_save_failed`）；`web/tests/stores/uiOrder.test.ts` 与 `web/tests/stores/rooms.test.ts` 验证接口异常时前端静默兜底不阻塞房间加载。 |
| A03 | 通过 | `web/tests/stores/uiOrder.test.ts`、`web/tests/domains/room/useRoomCrudOrder.test.ts`、`web/tests/domains/channel/useChannelOrder.test.ts`、`web/tests/domains/room/useRoomResourceOrder.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/stores/remoteSession.test.ts` 验证项目/频道/成员树排序读写 `/api/ui-order`、不读取或自动迁移旧 `localStorage` 排序键、切换远端 Peer/Gate 实例时正确重置内存态并丢弃过期在途响应。 |
| A04 | 通过 | 上述前端单测验证删除/归档旧 ID 静默忽略、新增项按业务默认顺序追加、默认频道（`isDefault`）始终置顶不可移出、成员树严格以服务端 `groupId`/`parentGroupId` 构建层级并仅在同父级兄弟节点内应用 `treeOrder`。 |
| A05 | 通过 | 后端 `mypy` / `ruff` / `pytest`（1409 passed）与前端 `typecheck` / `lint` / `format` / `test`（176 文件 / 1140 passed） / `build` 及 `git diff --check` 全部通过（见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 503 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`Success: no issues found in 10 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1209 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit -q` | 通过（`1409 passed in 59.80s`） |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 0 error） |
| `cd web && corepack.cmd pnpm run lint` | 通过（ESLint 0 error / 0 warning） |
| `cd web && corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && corepack.cmd pnpm run test` | 通过（`176 passed (176)`, `1140 passed (1140)`） |
| `cd web && corepack.cmd pnpm run build` | 通过（`vue-tsc --build && vite build --mode prod`，耗时 7.70s） |
| `git diff --check` | 通过（无空白/行尾异常） |
| 桌面 GUI + 浏览器 / 远程端跨端实测 | 本轮未启动真实桌面壳与远端浏览器联调，待用户在运行环境中复核确认。 |

## Risks and conclusion / 风险与结论

- **需复核事项**：
  1. 尚未做真实桌面 GUI + 外部浏览器 / 远程端跨端手工联调，请启动后拖拽项目、频道、成员树并在另一入口刷新确认一致。
  2. 多端同时打开且不刷新时，另一端拖拽结果不会主动 WebSocket 推送，需在下次打开/刷新/切页时读取最新 `ui-order.json`。
  3. 当前工作区仍保留与本任务无关的既有未提交改动（版本号、`MemberPanel.vue`、`RoomPage.vue`、`useMemberSessionClose.ts` 等），如需 Git 提交请注意仅按本任务文件清单暂存。
- **结论**：A01–A05 自动化验收全部通过，代码与构建就绪，待用户实测复核后决定是否提交。
- **建议提交信息**（按需授权后执行）：
  ```text
  feat(ui): persist drag sort order to server ui-order.json

  - Add standalone FileUiOrderStore and GET/PATCH /api/ui-order endpoints beside preferences.json without DB schema changes
  - Wire project, channel, and member-tree sorting to useUiOrderStore with tolerant reconciliation and no localStorage auto-migration
  - Reset UI order state across remote peer/instance switches and add backend and frontend unit tests
  ```
