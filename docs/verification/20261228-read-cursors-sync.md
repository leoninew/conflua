# Verification / 验证：read-cursors-sync

最后修改时间: 2026-12-29 00:19:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 本变更分两阶段完成，均严格遵循 `docs/intent/20261228-read-cursors-sync.md` 与 `docs/plan/20261228-read-cursors-sync.md`（Rev 1），不改动业务数据库表结构或迁移文件：
  1. **阶段一（`develop`，基线 `cbf5189e` → 提交 `6e6b53a6`）**：
     - **T01（`后端开发` / `T1`）**：实现 Python 版 `read-cursors.json` 分层模块（DTO、异常、端口/服务、原子文件存储、bootstrap、HTTP 路由与依赖）、`GET /api/channel/message-heads` 合并 `seenSeq` 与首次自动基线、`PATCH /api/channel/read-cursors`（路由早于 `channel_router` 且豁免 `RequestTransactionMiddleware`）、503 错误映射与 19 项单测。
     - **T02（`前端开发` / `T2`）**：实现 `channelApi.ts`、`navigationActivity.ts`、`AppIcon.vue`、`ChannelBar.vue`、`RoomSwitcher.vue`、`RoomOverviewDialog.vue`、`RoomOverviewItem.vue`、`MobileRoomPicker.vue`、`zh-CN.ts`、`en.ts` 与 5 份前端测试。
     - **主责集成微调**：将 `navigationActivity.ts` 模式收敛为三态 `syncMode: "unknown" | "server" | "legacy"`，防止启动时 `presented()` 早于首次 `message-heads` 返回误读旧 `localStorage`，并补充对应回归单测。
  2. **阶段二（`conflua/pure-rust`，基线 `387d2f96`）**：
     - 同步 `develop`（`6e6b53a6`）的 Python 回退端、Web 前端与 Flow 文档改动（零冲突）。
     - **T03-rust（`后端开发` / `T5`，父任务 `T4`）**：在 `crates/conflua-domain`、`crates/conflua-storage`、`crates/conflua-http` 完整复刻相同 `read-cursors.json` 持久化与 HTTP 契约，并同步修复 Rust 后端 `list_channel_message_heads` 既有的 3 处回归（SQLite + PostgreSQL 双库仅统计未删除房间与未删除活跃频道且保留空活跃频道 `latest_seq = 0`、排除频道内活跃 `human` 本人消息、真实查询活跃 Agent 会话输出 `x-conflua-active-agents`）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | Python `tests/unit/interfaces/test_read_cursors.py`（19 项）与 Rust `conflua-domain`（3 项）+ `conflua-storage` `files::read_cursors::tests`（6 项）验证路径对齐、缺失不建文件、坏 JSON/非法 UTF-8/非对象根降级且不覆写原文件、部分损坏过滤、单调递增合并且无增长不落盘、503 `read_cursors_read_failed` / `read_cursors_save_failed`。 |
| A02 | 通过 | Python `test_read_cursors.py` 与 Rust `conflua-http` `routes::rooms::tests::message_heads_and_read_cursors_http_contract_end_to_end` 验证 `GET /api/channel/message-heads` 首次基线与 `seenSeq` 附加、损坏文件降级返 `latestSeq` 不覆写、`PATCH /api/channel/read-cursors` 严格 422 校验与无路由冲突；Python 侧同时验证事务中间件豁免。 |
| A03 | 通过 | `web/tests/services/channelApi.test.ts` 与 `web/tests/stores/navigationActivity.test.ts` 验证服务端 `seenSeq` 同步、他端点读自动消点、`presented()` 乐观消点 + 250ms 防抖批量上报、启动竞态三态缓冲、失败回补重试、吊销终止与 `reset()` 清理。 |
| A04 | 通过 | `web/tests/stores/navigationActivity.test.ts` 与 `web/tests/stores/remoteSession.test.ts` 验证旧版无 `seenSeq` 远端无缝降级回 `localStorage`，且同一 `serverDeviceId` 的 LAN/Gate Desktop Peer 共享本地未读游标，未破坏 `channelCacheKey` 既有默认前缀契约。 |
| A05 | 通过 | `web/tests/domains/channel/ChannelBar.test.ts`、`RoomOverviewDialog.test.ts`、`MobileRoomPicker.test.ts`、`i18n.test.ts` 验证按频道、按房间及全局一键标为已读与双语文案完整通过。 |
| A06（含 Rust 3 处回归修复） | 通过 | `develop` 与 `conflua/pure-rust` 两分支全量 `make check` / `make test` / `git diff --check` 全通过；Rust `storage_integration::channel_message_heads_summary_filters_active_excludes_human_and_reports_active_agents` 与 HTTP 端到端测试实测验证 3 处回归彻底消除。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `develop`：`make check`、`make test`、`git diff --check` | 全部通过（mypy 553+12+6 源文件、ruff check/format 1411 文件、web typecheck/lint/format、desktop cargo fmt/clippy；pytest `1728 passed, 2 skipped`、web `195` 文件 / `1287` 用例、desktop cargo test `47 passed`；`git diff --check` 零空白错误） |
| `conflua/pure-rust`：`make check`（Python + Web + `cargo fmt --all --check` + `cargo clippy --workspace --all-targets -- -D warnings`） | 全部通过（mypy 564+12+6 源文件、ruff check/format 1473 文件、web typecheck/lint/format、Rust 全工作区 fmt 与 clippy 零警告） |
| `conflua/pure-rust`：`make test`（Python + Web + `cargo test --workspace --locked`） | 全部通过（Python `1729 passed, 2 skipped`；Web `195` 文件 / `1285` 用例；Rust 全工作区 `210 passed, 0 failed, 0 ignored`） |
| `conflua/pure-rust`：`git diff --check` | 通过（零空白错误） |
| PostgreSQL 在线集成测试（`CONFLUA_TEST_POSTGRES_URL`） | 本机未注入在线 PG 测试环境变量，按既有集成测试策略跳过在线运行；SQLite 与 PostgreSQL 双方言 SQL 均已编译并通过 `clippy` 及 `migrations/postgresql/sql/0001_baseline/01_schema.up.sql` 列类型核对（`messages.seq BIGINT` 对齐 `0::BIGINT`）。 |

## Risks and conclusion / 风险与结论

- **剩余风险**：
  1. 跨端同步沿用现有 `GET /api/channel/message-heads` 轮询与前台/切路由唤醒刷新，不新增独立 WebSocket 推送通道。
  2. 容器化部署若未持久化 `user_root`，重启后 `read-cursors.json` 缺失将自动重建基线（不会误爆满屏黄点）。
  3. 本次仅在本地分支提交（`develop` 与 `conflua/pure-rust`），未执行 `git push`；推送请按用户后续指令执行。
- **结论**：`develop` 与 `conflua/pure-rust` 两阶段全部验收标准与 Rust 3 处回归修复均已通过实测验收，满足提交收口条件。
