# Task / 子任务 T02：http-inbox-api-cli-and-mcp

最后修改时间: 2026-12-30 23:32:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261230-external-session-inbox-delivery.md`（`Accepted`）、`docs/plan/20261230-external-session-inbox-delivery.md`（`rev1`）；频道任务：`T2`（`0SPJ2CNXG0FVV`）。
- **交付目标与验收**：落地成员 `hostingMode` HTTP/CLI/MCP 契约、收件箱 `GET /inbox` + `POST /inbox/ack`、`conflua inbox pull/wait/ack`（含 `--watch-tasks` 与两段式零漏消息等待算法）及端到端契约测试，满足 `A01`、`A02`、`A03`、`A04`、`A05`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`。
  - 可写文件边界：
    - `crates/conflua-http/src/routes/{rooms,messages,members/mod,members/sessions}.rs`
    - `crates/conflua-cli/src/{main,client/*,commands/*,mcp/*}.rs` 及 `crates/conflua-cli/src/mcp/catalog.json`
    - `tests/contract/test_external_session_inbox.py`（新建）
- **实施步骤与检查入口**：
  1. 在 `members/mod.rs`、`members/sessions.rs`、`rooms.rs` 扩展 `hostingMode` 参数（`add(existing)` / `bind` / `update`）、为 `external` 成员阻断 `resume`/`close-session`/`interrupt`（`409 external_member_operation_unsupported`）、在 `member_resume` 对活跃外部会话拦截 `409 external_session_active`，并在删成员/删组/归档/删频道/删房时跳过关闭 `external` 会话。
  2. 在 `messages.rs` 发布消息时为 `hosting_mode == External` 接收人创建 `delivery_mode = Pull, status = Queued` 投递；新增 `GET /api/channel/{id}/member/{mid}/inbox`（支持 `X-Conflua-Image-Paths: local` 投影与 `X-Conflua-Session-Id` 校验）与 `POST /api/channel/{id}/member/{mid}/inbox/ack`。
  3. 在 `conflua-cli` 新增 `conflua inbox pull / ack / wait` 命令（`wait` 采用“先查存量未确认收件箱 + 记录 `eventId`，空则挂 WS `/event/stream` 监听 `@自己` 及可选 `--watch-tasks` 终态，命中即退出返回 JSON”的两段式算法），并为 `conflua member` 命令补充 `--hosting-mode`。
  4. 在 MCP `catalog.json` 与 `dispatch.rs` 新增 `inbox_pull`、`inbox_ack`（并同步更新工具总数单测）与 `hosting_mode` 参数。
  5. 编写 Rust 单测与 `tests/contract/test_external_session_inbox.py` 验证零 spawn 碰撞、正常 `@主责` 回报、后台 `inbox wait` 秒级唤醒、`--watch-tasks`、幂等 ack 与归档/未加入守卫。
  6. 必跑检查：`cargo test -p conflua-http -p conflua-cli --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、Rust 端 `pytest tests/contract/test_external_session_inbox.py -q`。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，HEAD `28858435`，前置 `T01`/`T03`/`T04` 已在工作区就绪）。
- **实际变更与偏差**：
  - HTTP `hostingMode` 与托管操作守卫：
    - `crates/conflua-http/src/routes/members/mod.rs`：`POST /member/add`（兼容顶层与嵌套 `session.hostingMode`）、`POST /member/{mid}/bind`、`PATCH /member/{mid}` 支持 `hostingMode` / `hosting_mode`；拒绝 `new`/人类/未绑定会话设 `external`（`422`）及 `managed -> external` 且 `Busy`（`409 member_busy`）；`external -> managed` 不自动 spawn 并清理 `state.external_sessions`；`unbind` 复位 `Managed`；`remove`/`member-group/delete` 跳过关闭 `external` 绑定会话；支持无托管连接时绑定外部已有会话。
    - `crates/conflua-http/src/routes/members/sessions.rs`：对 `external` 成员阻断 `resume`/`close-session`/`interrupt`（`409 external_member_operation_unsupported`）；`member_resume` 托管拉起前检查 `ExternalSessionTracker`（非活跃托管时拦截 `409 external_session_active`）。
    - `crates/conflua-http/src/routes/runtimes.rs`：`GET /terminal/stream` 对 `external` 成员在 HTTP 升级前直接返回 `409 external_member_operation_unsupported`（WebSocket 升级路径同步返回错误帧与 `4409` 关闭，不触达 `prepare_terminal`），新增单测 `member_terminal_stream_rejects_external_member_over_http_and_ws`。
    - `crates/conflua-http/src/routes/rooms.rs`：`archive_channel` 与 `delete_channel` worktree 校验切换至 `list_active_managed_channel_session_ids`，确保归档/删频道/删房不误关 `external` 会话。
  - 收件箱与消息投递 API（`crates/conflua-http/src/routes/messages.rs`）：
    - `POST /message` 对 `hosting_mode == External` 接收人写入 `DeliveryMode::Pull` + `DeliveryStatus::Queued` 且不唤醒 push dispatcher。
    - 新增 `GET /api/channel/{id}/member/{mid}/inbox`（归档频道只读放行、校验 `X-Conflua-Session-Id` 归属防跨成员 `403 inbox_member_mismatch`、支持 `X-Conflua-Image-Paths: local` 投影）与 `POST /api/channel/{id}/member/{mid}/inbox/ack`（`deny_unknown_fields`、`deliveryIds`/`delivery_ids`/`upToSeq`/`up_to_seq` 参数校验 `422`、归档频道 `409 channel_archived`、幂等确认），新增单测 `external_member_publish_pull_inbox_and_ack_contract`。
  - CLI 与 MCP（`crates/conflua-cli/Cargo.toml`、`Cargo.lock`、`crates/conflua-cli/src/{main,client/*,commands/*,mcp/*}.rs`、`catalog.json`）：
    - `conflua member add/bind/update` 补齐 `--hosting-mode <managed|external>`。
    - 新增 `conflua inbox pull / ack / wait`；`wait` 采用两段式零漏消息算法（初始 `GET /inbox` + 可选 `GET /task` 快照，空则连 `WS /api/channel/{id}/event/stream?after_event_id=<eventId>` 监听 `delivery`/`message`/`clear`/`task` 并在断线重连前先回拉，支持 `--watch-tasks`/`--task-id`/`--auto-ack`，超时返回 `reason: "timeout"` 且退出码 `0`）。
    - MCP `catalog.json` 与 `dispatch.rs` 新增 `inbox_pull`、`inbox_ack`（不暴露长阻塞 `inbox_wait`），为 `member_add`/`member_bind`/`member_update` 补齐可选 `hosting_mode`，同步工具计数单测（`55 -> 57`）。
  - 契约测试（`tests/contract/test_external_session_inbox.py` 及 `conftest.py`/`test_migrate_sqlite.py`/`test_upgrade_and_rollback.py`/`test_mcp_stdio.py`）：覆盖零 spawn 碰撞、409 双守卫、删/归档不误关外部会话、CLI `inbox pull/ack/wait`（存量、WS 并发唤醒、`--watch-tasks`、超时）、MCP `inbox_pull`/`inbox_ack` 与归档守卫，并保持 Rust（`0006` + 57 工具）与 Python 基线（`0005` + 55 工具）双通过。
  - 无偏离计划范围的越界修改（未触碰 `src/conflua/`、`web/`、`plugins/`）。
- **检查结果**：
  1. `cargo fmt --all -- --check`：通过（0 差异）。
  2. `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`：通过（0 警告）。
  3. `cargo test --workspace --locked --offline`：全工作区通过（含 `conflua-cli` 37+1、`conflua-http` 62、`conflua-storage` 42+3+8 等全部测试）。
  4. `cargo build -p conflua-cli --locked --offline`：构建通过。
  5. Rust 契约测试（`CONFLUA_CONTRACT_CMD`/`CONFLUA_CONTRACT_SERVER_CMD` 指向 `target/debug/conflua-cli`）：`test_external_session_inbox.py` + `test_migrate_sqlite.py` + `test_mcp_stdio.py` + `test_upgrade_and_rollback.py` 全部通过（`12 passed in 12.82s`）。
  6. Python 基线兼容复验（不设 Rust 环境变量）：`10 passed, 2 skipped in 21.84s`（2 个 Rust-only 外部收件箱用例按预期 skip）。
  7. `uv run --locked --no-sync ruff check tests/contract/ && uv run --locked --no-sync ruff format --check tests/contract/ && uv run --locked --no-sync mypy tests/contract/`：全部通过（0 errors，32 files clean）。
  8. `git diff --check`：通过（无空白/冲突标记错误）。
- **风险与阻塞**：无已知阻塞；未执行 `git commit`/`git push`。
