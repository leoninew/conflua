# Plan / 计划：ui-order-persistence

最后修改时间: 2026-12-18 17:28:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261218-ui-order-persistence.md`（状态：`Accepted`）
- 覆盖范围：后端 `ui-order.json` 存储与 `/api/ui-order` 接口、前端 `useUiOrderStore` 与项目/频道/成员树排序接线、单元与构建验证
- 验收编号：`A01`–`A05`

## Technical decisions / 技术设计与决策

1. **文件存储与路径契约（后端）**：
   - 文件名：`ui-order.json`，路径解析逻辑与 `preferences.json` 保持一致（`resolve_ui_order_path`：显式 `user_root` 优先；否则 `profile == "dev"` 时放 `settings.data.directory / "ui-order.json"`；其余模式放 `~/.conflua/ui-order.json`）。
   - 在 `bootstrap/http.py` 装配时，若未显式传入 `ui_order_service` 且未传入 `remote_user_root`，但 `preferences.store` 为 `FilePreferencesStore`，则优先取 `preferences.store.path.parent` 作为目录，确保桌面模式（含自定义 `user_root`）与 `conflua serve` / 测试环境始终与 `preferences.json` 同目录。
   - 文件格式：
     ```json
     {
       "version": 1,
       "rooms": ["room_a", "room_b"],
       "channels": {
         "room_a": ["ch_1", "ch_2"]
       },
       "memberTrees": {
         "room_a:ch_1": ["group:g1", "member:m1"]
       }
     }
     ```
   - `FileUiOrderStore` 复用 `FilePreferencesStore` 的线程锁 + 同目录临时文件 + `fsync` + `os.replace` 原子写入。
   - 读取容错：文件不存在、UTF-8 编码错误、JSON 语法错误或根节点非对象时静默返回空 `UiOrder` 并记录 warning；根节点为对象时逐字段宽容解析，自动过滤非字符串/空白/含控制字符的坏项并去重保序。非编码类磁盘 `OSError` 分别抛出 `UiOrderReadError` / `UiOrderWriteError`（映射到 HTTP 503，错误码 `ui_order_read_failed` / `ui_order_save_failed`）。

2. **HTTP 接口契约（后端）**：
   - `GET /api/ui-order`：返回完整 `UiOrder`（`version`, `rooms`, `channels`, `memberTrees`）。
   - `PATCH /api/ui-order`：接收 `UpdateUiOrder`（`extra="forbid"`，至少提供 `rooms` / `channels` / `memberTrees` 之一，且顶层字段不为 `null`）：
     - `rooms: list[str]`：替换项目排序列表（去重保序）。
     - `channels: dict[str, list[str] | None]`：按 `roomId` 局部合并；值为 `null` 或空数组时删除该 key，否则更新该 key。
     - `memberTrees: dict[str, list[str] | None]`：按 `scopeKey`（`${encodeURIComponent(roomId)}:${encodeURIComponent(channelId)}`）局部合并；值为 `null` 或空数组时删除该 key，否则更新该 key。
   - 在 `RequestTransactionMiddleware`（`src/conflua/interfaces/http/middleware.py`）将 `"/api/ui-order"` 加入豁免路径，不开启数据库事务。
   - `/api/ui-order` 天然支持桌面本地、浏览器、LAN/Gate 远程访问与 `/local/remote-proxy/{target_id}/api/ui-order` 透传。

3. **前端状态管理与容错整理**：
   - 新增 `web/src/services/uiOrderApi.ts`（`fetchUiOrder`、`updateUiOrder`）与 `web/src/stores/uiOrder.ts`（`useUiOrderStore`）。
   - `useUiOrderStore` 负责：
     - 内存维护当前主机（本地/当前 Peer/当前 Gate 实例）的 `rooms`、`channels`、`memberTrees`；
     - `load()` / `ensureLoaded()` 捕获网络或服务端错误并静默降级（绝不阻断业务加载），且不会覆盖用户已经发起的乐观本地拖拽修改；
     - `setRoomOrder` / `setChannelOrder` / `setMemberTreeOrder` 同步更新内存状态（零延迟 UI 反馈），并在后台按 scope 合并队列串行发送 `PATCH /api/ui-order`（防止快速连按 `Alt+方向键` 或连续拖拽出现请求乱序覆盖）；
     - `reset()` 在切换远端 Peer 或 Gate 实例时清空状态并递增 `generation`，丢弃过期在途响应，接入 `web/src/stores/remoteSession.ts` 的 `resetInstanceStores`。
   - 排序整理规则（抽取纯函数 `applyItemOrder` 位于 `web/src/composables/useStoredOrder.ts`）：
     - `useRoomCrud.ts`：项目列表按 `uiOrder.rooms` 稳定整理，拖拽/快捷键改序写入 `uiOrder.setRoomOrder`；`useRoomsStore.load()` 并行 `ensureLoaded()`，`entryRoomId()` 读取 `uiOrder.rooms` 而非 `localStorage` `rooms-order`。
     - `useChannelOrder.ts`：默认频道固定首位，非默认活跃频道按 `uiOrder.getChannelOrder(roomId)` 整理，改序写入 `uiOrder.setChannelOrder(roomId, ids)`。
     - `useRoomResourceOrder.ts`：`treeOrder` 读写 `uiOrder.getMemberTreeOrder(roomId, channelId)` / `setMemberTreeOrder(...)`；`buildMemberTree` 严格以服务端 `groups` / `members` 的 `parentGroupId` / `groupId` 建树，仅在同父级兄弟节点内应用 `treeOrder`，并由 `flattenMemberTree` 派生 `activeAgents`、`groups` 与 `members` 顺序；不再读写 `localStorage` 的 `members-order` / `groups-order` / `tree-order`。
   - `App.vue` 在工作区会话就绪或切换 `activePeerId` 时触发 `uiOrder.load()`。
   - 不做旧 `localStorage` 迁移；保留 `cacheKeys.ts` 与 `cacheStorageUpgrade.ts` 中兼容常量不动（避免破坏历史清理测试），但项目/频道/成员树排序逻辑不再读写任何 `localStorage` 顺序键。

4. **恢复与回滚**：
   - 无数据库变更、无破坏性配置变更。若需回退，删除新增模块并还原前端排序接线即可；残留的 `ui-order.json` 不会影响旧版本运行。

## Implementation steps / 实施步骤

1. **后端 DTO、错误、端口与存储**：
   - 新增 `src/conflua/application/dto/ui_order.py`、`src/conflua/application/errors/ui_order.py`、`src/conflua/application/ui_order/{__init__,ports,service}.py`、`src/conflua/infrastructure/ui_order/{__init__,store,dependencies}.py`、`src/conflua/bootstrap/ui_order.py`。
   - 更新 `src/conflua/application/errors/__init__.py`、`src/conflua/interfaces/http/dto.py`、`src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`。
2. **后端 HTTP 路由、中间件与异常处理**：
   - 新增 `src/conflua/interfaces/http/ui_order/{__init__,dependencies,routes}.py`。
   - 更新 `src/conflua/interfaces/http/routes.py`、`src/conflua/interfaces/http/middleware.py`、`src/conflua/interfaces/http/exception_handlers.py`。
3. **前端 API、Pinia Store 与排序接线**：
   - 新增 `web/src/services/uiOrderApi.ts`、`web/src/stores/uiOrder.ts`。
   - 更新 `web/src/composables/useStoredOrder.ts`、`web/src/domains/room/useRoomCrud.ts`、`web/src/domains/channel/useChannelOrder.ts`、`web/src/domains/room/useRoomResourceOrder.ts`、`web/src/stores/rooms.ts`、`web/src/stores/remoteSession.ts`、`web/src/App.vue`。
4. **单元测试**：
   - 新增 `tests/unit/interfaces/test_ui_order.py`（覆盖文件原子读写、坏 JSON/非法字段降级、局部合并、路径解析、HTTP 路由、503 错误契约、无 DB 事务验证）。
   - 新增 `web/tests/stores/uiOrder.test.ts`，更新 `web/tests/domains/channel/useChannelOrder.test.ts`、`web/tests/domains/room/useRoomResourceOrder.test.ts`、`web/tests/stores/rooms.test.ts`、`web/tests/stores/remoteSession.test.ts`、`web/tests/AppDocumentTitleAndOffline.test.ts`，补充 `useRoomCrud` 与多场景对账测试。
5. **检查与验证**：
   - 运行后端与前端类型检查、lint、format、全量单测与前端构建，整理 `docs/verification/20261218-ui-order-persistence.md`，更新频道任务状态并汇报。

## Tasks and coordination / 子任务与协调

小变更不拆分多子任务，由当前会话连续完成 Intent → Plan → Implementation → Verification，动态进度维护在 Conflua 频道任务 `T1`（`0SJM4WETC00PD`）。

- 方案修订、权威协调根与主责：`D:/SourceCodes/mywork/conflua` / `开发`（`0SJKYB2VC01BF`）
- 阶段授权：用户于频道 `0SJGVR5BR02PF` `seq: 14` 确认采纳方案并授权记录任务后直接实施（基线 `develop` `bee6d562`，避开既有未提交改动文件）。

## Checks and review / 检查与审查记录

- 计划检查入口：
  - 后端：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit/interfaces/test_ui_order.py tests/unit/bootstrap/test_preferences.py`（以及完整 `tests/unit`）
  - 前端（`web/`）：`corepack.cmd pnpm run typecheck`、`corepack.cmd pnpm run lint`、`corepack.cmd pnpm run format`、`corepack.cmd pnpm run test`、`corepack.cmd pnpm run build`
  - 差异卫生：`git diff --check`
- 实际检查结果与审查结论将在验证完成后记录于 `docs/verification/20261218-ui-order-persistence.md`。
