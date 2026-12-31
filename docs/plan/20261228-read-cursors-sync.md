# Plan / 计划：read-cursors-sync

最后修改时间: 2026-12-28 23:55:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261228-read-cursors-sync.md`（`Accepted`）
- 覆盖验收标准：`A01`–`A06`

## Technical decisions / 技术设计与决策

### 1. 服务端持久化载体与文件契约（`read-cursors.json`）
- 路径解析复用 `ui-order.json` 规则：`resolve_read_cursors_path(settings, user_root=...)`
  - 显式 `user_root` 优先；否则 `debug` 放 `settings.data.directory / "read-cursors.json"`，其余（`release`/`app`）放 `user_data_root() / "read-cursors.json"`。
  - `build_app` / `create_app` 中与 `ui_order_root` 保持一致（支持测试与 `remote_user_root` 隔离）。
- 文件结构（嵌套映射避免分隔符转义歧义）：
  ```json
  {
    "version": 1,
    "initialized": true,
    "channels": {
      "<roomId>": {
        "<channelId>": 42
      }
    }
  }
  ```
- 容错与安全护栏：
  - 常量上限：`READ_CURSORS_VERSION = 1`、`MAX_READ_CURSOR_UPDATES = 2000`、`MAX_READ_CURSOR_ROOMS = 2000`、`MAX_READ_CURSOR_CHANNELS_PER_ROOM = 2000`、`MAX_ID_LENGTH = 256`。
  - 缺失文件：`load()` 返回 `ReadCursors(version=1, initialized=False, channels={})` 且不自动建文件。
  - 损坏文件（非法 JSON / 非法 UTF-8 / 非对象根节点）：记录 warning 并返回空状态，**读取路径绝不覆写损坏原文件**；部分字段非法（如非整数、`bool`、负数、控制字符、空白 ID）则丢弃坏项保留有效项。
  - 磁盘 `OSError`：读失败抛 `ReadCursorsReadError`（503 `read_cursors_read_failed`），写失败抛 `ReadCursorsWriteError`（503 `read_cursors_save_failed`）。
  - 写入原子性：线程锁 `Lock` + 同目录临时文件 + `os.replace`。

### 2. HTTP 接口契约（Python `develop` 与后续 Rust `conflua/pure-rust` 严格一致）
- **`GET /api/channel/message-heads`**（兼容扩展现有接口）：
  - 响应体每项增加 `seenSeq: int`：
    ```json
    [{ "roomId": "r1", "channelId": "c1", "latestSeq": 12, "seenSeq": 10 }]
    ```
  - 响应头保持 `X-Conflua-Active-Agents: 1|0`。
  - **首次基线语义**：
    - 当 `read-cursors.json` 正常不存在（未初始化）时，调用 `read_cursors.ensure_initialized(heads)`：将当前所有活跃频道中 `latest_seq > 0` 的条目写入初始 `channels[room_id][channel_id] = latest_seq` 并置 `initialized = True` 原子落盘，随后返回 `seenSeq = latestSeq`（升级后不会满屏黄点；此后新建频道未出现在文件里默认 `seenSeq = 0`）。
    - 当 `read-cursors.json` 在磁盘上**已存在但内容损坏**时，绝不覆写损坏文件，且本次返回降级为 `seenSeq = latestSeq`（避免损坏期间误爆满屏黄点）。
    - 若首次落盘遇到 `OSError`（例如只读文件系统），记录 warning 并降级返回 `seenSeq = latestSeq`，不阻断 `GET /api/channel/message-heads`。
  - 已初始化后：按 `stored.get(room_id, channel_id, default=0)` 附加 `seenSeq`。
- **`PATCH /api/channel/read-cursors`**（新增轻量写入接口）：
  - 加入 `RequestTransactionMiddleware` 豁免路径（与 `/api/ui-order` 一致），不开启 DB 事务。
  - 请求体（`extra="forbid"`，支持 camelCase 与 snake_case）：
    ```json
    {
      "cursors": [
        { "roomId": "r1", "channelId": "c1", "seenSeq": 12 }
      ]
    }
    ```
    - `cursors` 必填非空（1..2000 项）；`roomId`/`channelId` 去首尾空白后 1..256 字符且无控制字符；`seenSeq` 为 `>= 0` 的严格整数（拒绝 `bool` 和负数）。
  - 服务端行为：单调递增合并 `next_seq = max(existing, incoming)`，并置 `initialized = True`；仅当 `initialized` 变更或至少一项严格增大时写盘；写失败返回 503 `read_cursors_save_failed`。
  - 响应体（`200 OK`）：
    ```json
    {
      "updated": [
        { "roomId": "r1", "channelId": "c1", "seenSeq": 12 }
      ]
    }
    ```
    按请求顺序去重（同一 `(roomId, channelId)` 合并为最终生效的 `seenSeq`）。

### 3. 前端状态机与兼容性设计（`web/src/`）
- **`channelApi.ts`**：
  - `ChannelMessageHead` 扩展 `seenSeq?: number`。
  - 新增 `ReadCursorUpdate` 与 `patchChannelReadCursors(cursors)`。
- **`navigationActivity.ts`**：
  - **双模式自动识别**：
    - `serverSynced` 状态在每次 `reset()` 清零；当 `apply(rows)` 收到任一条 `typeof row.seenSeq === "number"` 时切入服务端同步模式（空数组 `[]` 不锁定模式）。
    - **服务端同步模式**：
      - 内存 `seen[key]` 每次 `apply` 与服务端 `row.seenSeq` 取 `Math.max(seen[key] ?? 0, row.seenSeq)`（单调不回退；另一设备点读后服务端 `seenSeq` 更高时会立即推进并自动消点）。
      - `presented(roomId, channelId, seq)` 在页面可见且 `seq > currentSeen` 时立即乐观推进内存 `seen[key]`，并将 `(roomId, channelId, seq)` 合并进防抖队列（约 250ms 合并一次 `PATCH /api/channel/read-cursors`）。
      - `markChannelRead(roomId, channelId)` / `markRoomRead(roomId)` / `markAllRead()`：从当前 `heads` 收集需推进到 `latestSeq` 的项，立即乐观消点并**立即触发**批量 `PATCH`（无需等防抖）。
      - 失败容错：若 `PATCH` 失败（断网/503 等，且非远端吊销错误、非旧 generation），将尚未被更大值覆盖的游标回补到待重试队列，在下一次操作或恢复可见/重新连接时继续收敛；绝不弹窗或阻塞主流程。若遇到 `isRemoteRevocationError` 则通知吊销并停止。
      - `reset()`：递增 `activeGeneration`、清理防抖定时器、清空 `heads`/`seen`/`pendingCursors`/`serverSynced`，保证切换 Peer/Gate 实例时绝不串写。
    - **旧版远端兼容降级模式（无 `seenSeq`）**：
      - 沿用现有 `localStorage` 首次基线与 `seen-seq` 逻辑，但为读取/写入已读游标使用独立作用域解析函数：当 `activePeer.value?.serverDeviceId?.trim()` 非空时，使用 `{ kind: "instance", id: activePeer.value.serverDeviceId.trim() }`（让同一目标设备的 LAN / Gate Peer 共享本地已读游标），否则回退默认 `deviceCachePrefix()`；不改动 `channelCacheKey` 既有默认签名与 `remoteSession.test.ts` 中既有契约。
      - 降级模式下 `markChannelRead` / `markRoomRead` / `markAllRead` 同样生效（推进本地 `seen-seq`）。
- **一键标为已读 UI 布局**：
  - `AppIcon.vue`：引入 Lucide `CheckCheck` 注册为 `"check-check"`。
  - `RoomSwitcher.vue` / `RoomOverviewItem.vue` / `MobileRoomPicker.vue`：每个房间 `...` 菜单中，当该房间存在未读频道（`activity.unread.has(room.id)`）时展示「标记已读」（`navigation.markRoomRead`），点击调用 `activity.markRoomRead(room.id)`。
  - `RoomOverviewDialog.vue` 底部与 `MobileRoomPicker.vue` 抽屉头部/工具栏：当全局有未读（`activity.unread.size > 0`）时展示「全部标为已读」（`navigation.markAllRead`）按钮，点击调用 `activity.markAllRead()`。
  - `ChannelBar.vue`：
    - `RoomSidebarSection` 的 `#actions` 插槽在当前房间存在其他未读频道时展示「标记本项目已读」图标按钮（`check-check`），点击调用 `activity.markRoomRead(roomId)`；
    - 单个未读活跃频道的 `...` 菜单顶部展示「标记已读」（`channel.markRead`），点击调用 `activity.markChannelRead(channel.roomId, channel.id)`。
  - 中英文文案同步补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`。

### 4. 回退策略
- 后端回退可移除 `read_cursors` 模块、`PATCH /api/channel/read-cursors` 路由及 `ChannelMessageHead.seen_seq` 字段，不涉及任何数据库表迁移回滚；前端遇无 `seenSeq` 字段自动回退本地游标模式，天然可平滑回滚。

## Implementation steps / 实施步骤

1. **T01（Python 后端）**：新增 `read_cursors` DTO/errors/ports/service/file store/bootstrap/HTTP route/exception handler/middleware exemption，接线 `GET /api/channel/message-heads` 与 `build_app`，补齐后端单测并通过 Python 门禁。
2. **T02（Web 前端）**：扩展 `channelApi.ts`，改造 `navigationActivity.ts`（服务端同步 + 乐观防抖 + 失败重试 + 旧版降级含 `serverDeviceId` 归一化 + `mark*Read` 动作），接入 `AppIcon` / `RoomSwitcher` / `RoomOverviewDialog` / `RoomOverviewItem` / `MobileRoomPicker` / `ChannelBar` 与双语 i18n，补齐前端单测并通过 Web 门禁。
3. **集成验收与提交（Lead）**：逐文件审查 `git diff`，独立运行 `make check` 与 `make test`，完善 `docs/verification/20261228-read-cursors-sync.md`，精准暂存（排除未跟踪 `target/`）并在 `develop` 提交。
4. **第二阶段（`conflua/pure-rust` 分支）**：切至 `conflua/pure-rust`，复刻相同 `read-cursors.json` 与 `/api/channel/read-cursors` 契约至 Rust 后端，修复 Rust `list_channel_message_heads` 3 处回归（活跃房间/频道过滤含空频道、排除 `human` 消息、实时 `x-conflua-active-agents`），同步 Web 改动并运行 Rust + Web 全量门禁后提交。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `/Users/hui/Documents/SourceCodes/conflua`（`develop` 基线 `cbf5189e`），授权消息频道 `0SNXKNAR40DAS` `seq: 5`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T1（`0SNXXEEK40FR6`） | `docs/task/20261228-read-cursors-sync/T01-backend-read-cursors.md` | 无 | Python 后端 `read-cursors.json` 持久化、`GET /api/channel/message-heads` 合并 `seenSeq`、`PATCH /api/channel/read-cursors` 与后端单测（`A01`、`A02`） |
| T02 | T2（`0SNXXEHS00DS5`） | `docs/task/20261228-read-cursors-sync/T02-frontend-read-cursors-and-ui.md` | 无 | Web 前端 `channelApi`、`navigationActivity` 双模式同步与降级、一键标为已读 UI、i18n 与前端单测（`A03`、`A04`、`A05`） |
| T03 | T3（`0SNXXKYKR0CKA`） | `docs/verification/20261228-read-cursors-sync.md` | T01、T02 | 主责审查真实 diff、执行 `make check` / `make test`、`develop` 精准提交（`A01`–`A06`） |
| T03-rust | T5（`0SNY0WHER0C6F`，父任务 T4 `0SNXXQGDM0FRV`） | `docs/task/20261228-read-cursors-sync/T03-rust-read-cursors-and-heads-fix.md` | T03 | `conflua/pure-rust` Rust 后端 `read-cursors.json` + `PATCH /api/channel/read-cursors` + 修复 Rust `list_channel_message_heads` 3 处回归与 Rust 单测/集成测试 |

- 集成顺序与责任：T01 仅写 `src/conflua/**` 与 `tests/**`（及自身任务文档），T02 仅写 `web/**`（及自身任务文档），零文件重叠，完全并行。两者回报后由主责（`产品`）统筹审查 diff、补跑全量门禁、视需要拉起验收复核并完成提交，随后推进 `conflua/pure-rust` 阶段。

## Checks and review / 检查与审查记录

- 检查入口（`develop`）：
  - 后端：`uv run --locked --no-sync mypy src tests && uv run --locked --no-sync ruff check . && uv run --locked --no-sync ruff format --check . && uv run --locked --no-sync pytest tests/unit`
  - 前端：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`
  - 集成全量：`make check && make test` 与 `git diff --check`
- 实施与验收结果：
  - `develop` 阶段：T01（后端）与 T02（前端）交付并通过主责审查（含 `navigationActivity.ts` 启动前 `presented()` 三态缓冲微调），全量 `make check` / `make test` 通过并已提交（`6e6b53a6`）。
  - `conflua/pure-rust` 阶段：已同步 `develop` 改动并完成 T03-rust（Rust `read-cursors.json` 持久化、HTTP 路由与 `list_channel_message_heads` 3 处回归修复），全工作区 `make check` / `make test` / `git diff --check` 全部通过；详见 `docs/verification/20261228-read-cursors-sync.md`。
