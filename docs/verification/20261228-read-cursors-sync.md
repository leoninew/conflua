# Verification / 验证：read-cursors-sync

最后修改时间: 2026-12-29 00:08:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 本轮严格遵循 `docs/intent/20261228-read-cursors-sync.md` 与 `docs/plan/20261228-read-cursors-sync.md`（Rev 1）在 `develop`（基线 `cbf5189e`）实施，未修改业务数据库表结构或迁移文件，也未触碰工作区残留的未跟踪目录 `target/`。
- 子任务交付审查与集成核对：
  - **T01（`后端开发` / `T1`）**：逐文件审查了 `read_cursors` 分层模块（DTO、异常、端口/服务、原子文件存储、bootstrap、HTTP 路由与依赖）、`ChannelMessageHead.seen_seq` 扩展、`GET /api/channel/message-heads` 合并与首次自动基线、`PATCH /api/channel/read-cursors` 路由顺序（早于 `channel_router` 避免被 `/channel/{channel_id}` 拦截）、`RequestTransactionMiddleware` 豁免、`503` 异常映射及 19 项单测，无偏差。
  - **T02（`前端开发` / `T2`）**：逐文件审查了 `channelApi.ts`、`navigationActivity.ts`、`AppIcon.vue`、`ChannelBar.vue`、`RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`、`MobileRoomPicker.vue`、`zh-CN.ts`、`en.ts` 及 5 份前端测试文件。
  - **主责集成微调**：审查 `web/src/stores/navigationActivity.ts` 时发现页面刚挂载且 `presented()` 早于首次 `GET /api/channel/message-heads` 返回时，原布尔标志 `serverSynced = false` 会提前读/写 `localStorage`，可能导致旧浏览器缓存泄漏进服务端模式；主责已将其收敛为三态 `syncMode: "unknown" | "server" | "legacy"`（`"unknown"` 阶段仅在内存与待报队列暂存，收到首次非空 `apply()` 后再按模式合并或落本地），并在 `web/tests/stores/navigationActivity.test.ts` 补齐对应回归单测。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/interfaces/test_read_cursors.py`（19 项单测）验证 `resolve_read_cursors_path` 与 `preferences.json`/`ui-order.json` 目录一致、缺失文件不自动建文件、坏 JSON/非法 UTF-8/非对象根静默降级且不覆写损坏原文件、部分坏项过滤保留有效项、单调递增合并且无实质增长不落盘、磁盘 `OSError` 返回 503 `read_cursors_read_failed` / `read_cursors_save_failed`。 |
| A02 | 通过 | `tests/unit/interfaces/test_read_cursors.py` 验证 `GET /api/channel/message-heads` 首次缺失自动按 `latestSeq` 建基线并持久化 `initialized: true`、后续新建频道默认 `seenSeq: 0`、损坏文件降级返 `latestSeq` 且不覆写、`PATCH /api/channel/read-cursors` 严格 422 校验（含拒绝 `bool`/负数/控制字符/超限）并绕过 `RequestTransactionMiddleware` 不开启数据库事务。 |
| A03 | 通过 | `web/tests/services/channelApi.test.ts` 与 `web/tests/stores/navigationActivity.test.ts` 验证服务端 `seenSeq` 同步、他端点读后自动消点、`presented()` 乐观消点 + 250ms 防抖合并批量上报、首次加载竞态缓冲不泄漏旧 `localStorage`、失败保留重试且不覆写更新值、远端吊销停止及 `reset()` 完整清理。 |
| A04 | 通过 | `web/tests/stores/navigationActivity.test.ts` 与 `web/tests/stores/remoteSession.test.ts` 验证无 `seenSeq` 时无缝降级回本地 `localStorage` 基线逻辑，且同一 `serverDeviceId` 的 LAN/Gate Desktop Peer 共享本地未读游标，同时保持 `channelCacheKey` 既有默认前缀契约不变。 |
| A05 | 通过 | `web/tests/domains/channel/ChannelBar.test.ts`、`web/tests/domains/room/RoomOverviewDialog.test.ts`、`web/tests/domains/room/MobileRoomPicker.test.ts`、`web/tests/i18n.test.ts` 验证按频道、按房间与全局一键标为已读交互及中英文文案完整通过。 |
| A06 | 通过 | 全量 `make check`、`make test` 与 `git diff --check` 全部通过（零错误、零回归）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `make check`（`mypy src tests` / `mypy migrations` / `mypy scripts` / `ruff check .` / `ruff format --check .` / `web typecheck` / `web lint` / `web format` / `desktop cargo fmt --check & clippy`） | 全部通过（mypy 553+12+6 源文件零错误；ruff check 通过，1411 文件已格式化；vue-tsc / eslint / prettier 通过；desktop cargo fmt & clippy 通过） |
| `make test`（`pytest tests/unit scripts/test_agent.py` / `web pnpm test` / `desktop cargo test --locked`） | 全部通过（Python `1728 passed, 2 skipped`；Web `195` 文件 / `1287` 用例通过；Desktop Rust `47 passed, 0 failed`） |
| `git diff --check` | 通过（无空白错误） |

## Risks and conclusion / 风险与结论

- **剩余风险**：
  1. 跨端实时性沿用现有 `GET /api/channel/message-heads` 轮询与切前台/切路由唤醒刷新，不额外新增 WebSocket 广播通道（与 Intent 边界一致）。
  2. 容器化部署若未持久化 `user_root` 目录，重启后 `read-cursors.json` 会丢失并自动重建基线（不会误爆满屏黄点）。
- **结论**：`develop` 阶段所有验收项 `A01`–`A06` 均已通过，满足提交条件；下一步按用户授权在 `develop` 精准暂存提交，随后切至 `conflua/pure-rust` 实施第二阶段 Rust 后端同步与 3 处回归修复。
