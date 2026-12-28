# Intent / 意图：read-cursors-sync

最后修改时间: 2026-12-28 23:55:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：当前聊天室与频道的未读小黄点已读水位（`seen-seq`）仅保存在各自客户端的 `window.localStorage`，且按本机/LAN origin、Desktop Peer `targetId` 与 Gate `serverDeviceId` 隔离。用户在目标设备本机点读过的频道不会同步给其他设备或同端不同接入通道，导致从另一台设备（桌面 Peer、手机 LAN/Gate、另一浏览器）再次连接该设备时，大量早已阅读的频道重新亮起未读小黄点。
- **目标**：参考 `ui-order.json` 范式，将人类已读水位（`seenSeq`）收敛到目标设备服务端的独立轻量文件 `read-cursors.json` 持久化，并通过现有摘要接口与轻量增量写入接口跨端同步；同时补齐旧版远端设备向后兼容（含按 `serverDeviceId` 归一化 Peer 降级缓存键）与「标为已读 / 全部标为已读」快捷清理能力。
- **后续分支对齐目标**：本轮先在 `develop`（Python 后端 + Web 前端）落地、验收并提交，随后切至 `conflua/pure-rust` 采用相同策略在 Rust 后端复现并同步修复 Rust 版 `list_channel_message_heads` 既有的 3 处回归（未过滤已删除/已归档频道、未排除 `kind='human'` 本人消息、`x-conflua-active-agents` 硬编码 `"0"`）。
- **约束**：
  - 不改动业务数据库表结构，不新增 SQLite / PostgreSQL migration。
  - 写入已读游标走轻量文件原子读写并豁免数据库请求事务中间件，不争抢业务 DB 写锁。
  - 严格向下兼容未升级的旧版远端设备：对端响应不含 `seenSeq` 时前端无缝降级回 `localStorage` 逻辑。

## Scope / 范围

- **本轮纳入范围（`develop` 阶段）**：
  1. **Python 后端**：
     - 独立轻量存储 `read-cursors.json`（与 `preferences.json` / `ui-order.json` 同目录）、DTO、异常、服务、依赖装配与容错降级（缺失/坏 JSON/坏 UTF-8/部分非法项，不覆写损坏原文件）。
     - `GET /api/channel/message-heads` 合并返回每条活跃频道的 `seenSeq`；服务端首次未初始化时自动以当前活跃频道 `latestSeq` 建立一次基线，避免老版本升级后瞬间满屏黄点。
     - 新增 `PATCH /api/channel/read-cursors`（支持单频道与批量更新，单调递增 `max(existing, incoming)` 合并，豁免 `RequestTransactionMiddleware`）。
  2. **Web 前端**：
     - `channelApi.ts` 扩展 `ChannelMessageHead.seenSeq?: number` 与 `patchChannelReadCursors()`。
     - `useNavigationActivity` 支持服务端同步模式（以服务端 `seenSeq` 与乐观内存态取最大值为准、展示时乐观消点 + 防抖合并上报 + 失败留待重试、切换设备/实例时彻底重置并丢弃过期在途响应），以及旧版远端无 `seenSeq` 时的自动降级模式。
     - 配套小优化 1：旧版降级模式下连接 Desktop Peer 且存在 `serverDeviceId` 时，本地未读基线与游标键按 `serverDeviceId` 归一化（避免同客户端切换同一目标设备的 LAN/Gate Peer 重复亮黄点），同时不破坏 `cacheKeys` 既有其他资源的 Peer 隔离契约。
     - 配套小优化 2：在房间菜单（`RoomSwitcher` / `RoomOverviewItem` / `MobileRoomPicker`）、房间总览/移动端项目抽屉及频道侧栏（`ChannelBar`）补齐「标记已读 / 标记本项目已读 / 全部标为已读」入口与中英文文案。
  3. **测试与门禁**：后端单测、前端单测以及 `make check` / `make test` 全量门禁。
- **不在本轮范围**：
  - 不新增业务数据库表或迁移。
  - 不做历史 `localStorage` 旧 `seen-seq` 向服务端自动迁移（服务端首次自动以当前 `latestSeq` 建基线）。
  - 不新增 MCP / CLI 命令，不新增独立 WebSocket 广播通道（沿用现有 `message-heads` 轮询与唤醒刷新）。

## Acceptance criteria / 验收标准

- A01：后端 `read-cursors.json` 与 `preferences.json` / `ui-order.json` 路径解析规则一致；支持单调递增合并（重复/乱序/更小 `seenSeq` 不回退、无实质增长不落盘）、原子写入与坏文件容错（坏 JSON/非法 UTF-8/部分损坏字段静默降级且不覆写损坏原文件；磁盘 I/O 错误返回 503 `read_cursors_read_failed` / `read_cursors_save_failed`）。
- A02：`GET /api/channel/message-heads` 为每条活跃频道返回 `seenSeq`；首次缺失文件时自动以当前 `latestSeq` 建一次基线并持久化 `initialized: true`，后续新建频道默认 `seenSeq: 0`；`PATCH /api/channel/read-cursors` 校验输入合法性、绕过 `RequestTransactionMiddleware` 不开启数据库事务并返回合并后的最新游标。
- A03：前端接入服务端 `seenSeq` 后，任意入口点读频道均立即乐观消点并防抖合并上报服务端，其他设备/入口轮询或重连时自动同步消点；切换远端 Peer/Gate 实例时正确重置内存态与防抖队列，不串写其他设备。
- A04：连接未升级的旧版远端设备（响应不含 `seenSeq`）时，前端无缝降级回本地 `localStorage` 基线与游标逻辑；同一台客户端连接同一 `serverDeviceId` 的不同 Desktop Peer 通道（LAN/Gate）在降级模式下共享本地未读游标。
- A05：桌面与移动端均支持按频道、按房间及全局一键标为已读（无未读时不冗余干扰，触发后立即本地消点并上报服务端），中英文文案与无障碍属性完整。
- A06：`make check` 与 `make test` 全量质量门禁通过（`develop` 阶段）。

## Workload and decomposition / 工作量与拆分

- 后端（`src/conflua/` + `tests/unit/`）与前端（`web/src/` + `web/tests/`）模块边界完全正交，在固定 HTTP 契约后拆为 `T01`（后端）与 `T02`（前端）并行实施，由主责统筹集成、实测验收并提交，随后切至 `conflua/pure-rust` 开展第二阶段 Rust 后端同步实现与回归修复。

## Questions and decisions / 未决问题与决定

- D01（频道 `0SNXKNAR40DAS` `seq: 5`）：用户确认采纳方案 A（独立轻量文件 `read-cursors.json`，不改业务数据库表）+ 配套小优化（旧版降级 Peer 键按 `serverDeviceId` 归一化 + 一键标为已读 UI）。
- D02（数据结构）：`read-cursors.json` 采用嵌套映射 `{ "version": 1, "initialized": true, "channels": { "<roomId>": { "<channelId>": <int> } } }`，避免复合键分隔符转义歧义。
- D03（分支推进顺序）：先在 `develop` 完成 Flow 记录、拉起 `antigravity` + `gemini-4-neon`（默认推理强度 `high`）成员并行实现与验收并提交；再切回 `conflua/pure-rust` 按同一契约实现 Rust 后端并修复既有 3 处 `message-heads` 回归。

## Risks and review / 风险与审查记录

- **风险 1（旧版远端兼容）**：跨设备连接时目标 PC 可能尚未升级，前端必须严格以 `typeof row.seenSeq === "number"` 判定服务端能力，空列表 `[]` 不应误锁定模式。
- **风险 2（`develop` 工作区残留未跟踪 `target/`）**：从 `conflua/pure-rust` 切回 `develop` 后工作区残留 Rust 编译目录 `target/`，提交时严禁 `git add -A -- .`，须精确暂存受控改动文件。
- **授权来源**：频道 `0SNXKNAR40DAS` 消息 `seq: 5`（用户明确授权接受方案 A + 配套小优化、切换 `develop` 拉取最新代码、按 `/conflua:flow` 与 `/conflua:lead` 推进、验收无问题后提交，再切 `conflua/pure-rust` 同策略实现与修回归）。
