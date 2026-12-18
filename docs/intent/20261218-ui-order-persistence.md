# Intent / 意图：ui-order-persistence

最后修改时间: 2026-12-18 17:28:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：当前项目（Room）、非默认活跃频道（Channel）和成员树（分组与成员）的拖拽排序仅保存在客户端 `window.localStorage`。由于桌面 GUI 使用独立的 `~/.conflua/webview/` 存储目录，与本机浏览器、远程 LAN/Gate 浏览器、移动端及远端 Peer 切换完全隔离，导致更换入口打开时拖拽排序全部丢失。
- **目标**：将拖拽排序作为纯 UI 视图提示持久化到服务端数据目录下的独立轻量文件 `ui-order.json`，并通过轻量 HTTP 接口读写，使本机桌面 GUI、本机浏览器、远程 Gate/LAN 客户端及远端 Peer 都能共享同一份排序。
- **约束**：
  - 不落实为业务实体字段，不修改业务数据库表结构或迁移。
  - 不做从既有 `localStorage` 到服务端的自动迁移。
  - 当业务数据更新导致与保存顺序不一致（新增、删除、归档、跨分组移动、文件缺失或损坏）时，必须容错处理：忽略无效/不匹配项，新增项按业务原顺序追加到对应层级末尾，不阻断主流程。

## Scope / 范围

- **本轮交付**：
  - 后端：数据目录独立文件 `ui-order.json` 的原子读写存储、`UiOrderService`、HTTP 路由 `GET /api/ui-order` 与局部更新 `PATCH /api/ui-order`、中间件事务豁免与统一错误映射。
  - 前端：`uiOrderApi`、`useUiOrderStore`（含启动加载、远程实例/Peer 切换重置、局部写入合并与失败容错），以及项目（`useRoomCrud` + `useRoomsStore.entryRoomId`）、频道（`useChannelOrder`）、成员树（`useRoomResourceOrder`）接入服务端排序。
  - 测试：后端单元测试（Store 容错、路径解析、HTTP 路由与并发/局部合并）和前端单元测试（`uiOrder` store、项目/频道/成员树排序整理与容错、`remoteSession` 生命周期重置）。
- **边界（本轮不做）**：
  - 不改动业务数据库表（`rooms`、`channels`、`members`、`member_groups`）。
  - 不做客户端 `localStorage` 旧排序到服务端的自动迁移。
  - 不改动设备/视口级本地偏好（如侧栏折叠、缩放、移动端临时排序切换、选中房间/频道、输入框草稿）和任务 DAG 画布节点位置（`task-dag-positions`）。
  - 不新增 MCP/CLI 命令，也不新增跨窗口实时 WebSocket 广播推送（刷新/切换入口/重新进入时拉取即可）。

## Acceptance criteria / 验收标准

- A01：后端提供 `GET /api/ui-order` 与 `PATCH /api/ui-order`，将数据原子持久化到与 `preferences.json` 同目录的 `ui-order.json`（应用模式 `~/.conflua/ui-order.json`，`dev` 模式 `./data/ui-order.json`），支持按 `rooms` / `channels[roomId]` / `memberTrees["roomId:channelId"]` 局部更新而不互相覆盖，且该路径不开启数据库事务。
- A02：`ui-order.json` 缺失、JSON 损坏或包含非法/类型错误字段时，后端读取静默降级为可用子集或空对象，不阻断业务加载。
- A03：前端项目、活跃频道和成员树的拖拽排序与键盘排序均写入服务端 `ui-order.json` 并从服务端恢复；切换桌面 GUI、浏览器或远程访问同一主机时保持同一排序；切换远端 Peer/实例时正确隔离并重置内存状态；不读取也不自动迁移旧 `localStorage` 中的排序键。
- A04：当业务数据与保存顺序不一致时，前端按统一规则正确显示：已删除或归档的旧 ID 静默忽略；新增项按业务默认顺序追加至对应层级末尾；默认频道（`isDefault`）始终固定首位；成员树严格以服务端 `groupId` / `parentGroupId` 构建层级，仅在同父级兄弟节点内应用保存顺序。
- A05：后端 `mypy` / `ruff` / `pytest` 与前端 `typecheck` / `lint` / `format` / `test` / `build` 均通过。

## Workload and decomposition / 工作量与拆分

- 本变更边界清晰、代码量小（后端独立轻模块 + 前端 1 个 store 与 3 处排序入口接线），不拆分多子任务，由当前会话按单一计划连续推进 Intent → Plan → Implementation → Verification。

## Questions and decisions / 未决问题与决定

- **载体选择**：用户最初考虑复用 `desktop-window.json`；调研确认 `DesktopWindowStateStore` 仅挂载在桌面壳 `desktop.py`/`desktop_bridge.py`，FastAPI HTTP 服务与远程访问无法访问。经频道讨论（`seq: 10`–`14`），决定改用同目录独立 `ui-order.json` + `/api/ui-order` HTTP 接口，既不落业务表又覆盖桌面 GUI / 浏览器 / 远程 Gate & LAN / Peer 代理全部入口。
- **是否迁移旧 `localStorage`**：用户于 `seq: 11` 明确要求“不需要自动迁移”，直接以服务端 `ui-order.json` 为唯一排序来源。

## Risks and review / 风险与审查记录

- **工作区基线风险**：当前 `develop` 分支工作区（`HEAD: bee6d562`）存在与本任务无关的未提交改动（版本号及 `MemberPanel.vue` / `RoomPage.vue` / `useMemberSessionClose.ts` 等），本任务避免修改这些文件，交付与验证时需明确区分范围。
- **并发与离线风险**：多端同时打开且不刷新时，另一端拖拽不会实时推送，需在下次加载/切换入口时看到最新顺序；若保存 `PATCH` 因临时断网失败，界面保持可交互并在下次成功保存或刷新时收敛。
- **用户授权来源**：频道 `0SJGVR5BR02PF`（`Conflua`），`seq: 10`（提出不落业务表与容错思路）、`seq: 11`（明确不做自动迁移）、`seq: 12`（确认 `ui-order.json` 方案）、`seq: 14`（用户指令 `$conflua:specflow 采纳意见，记录任务并实施`）。
