# Task / 子任务 T04：http-sse-server-and-desktop-wiring

最后修改时间: 2026-12-28 11:35:24

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-core-server.md](../../intent/20261228-rust-core-server.md)、[20261228-rust-core-server.md](../../plan/20261228-rust-core-server.md)（修订 1）。
- 交付目标与验收：待 `T01`、`T02`、`T03` 全部交付后，在 `crates/conflua-http`、`crates/conflua-server` 与 `crates/conflua-cli/src/desktop_host.rs` 中完成核心 HTTP/SSE 服务端装配、21 条 `/local/desktop/*` 路由挂载、静态 `web/dist` 托管、无头 `conflua-server` 与 `conflua-cli desktop-host` 升级，并跑通全部 `tests/contract/` 双端绿灯，满足 `A01`–`A04`。
- 可写范围与前置依赖：前置依赖 `T01`、`T02`、`T03`。可写路径限定为：
  - `crates/conflua-http/**`
  - `crates/conflua-server/**`
  - `crates/conflua-cli/Cargo.toml`、`crates/conflua-cli/src/desktop_host.rs`（以及合流所需的少量跨 crate 胶水调整）
  - 本任务文档。
- 实施步骤与检查入口：
  1. 在 `crates/conflua-http` 实现统一错误信封中间件、`X-Request-Id` 关联、静态 `web/dist` + SPA fallback、全部核心业务 REST/SSE 路由（rooms/channels/members/member_groups/sessions/messages/tasks/queue/deliveries/images/preferences/ui_order/workspace_files）、21 条 `/local/desktop/*` 路由（四重守卫），并定义清晰的 `RemoteAccessPort` / `RuntimeAdapterPort` trait 留出 Stage 3/4 接缝。
  2. 在 `crates/conflua-server` 实现无头服务端启动入口（复刻 `profile=debug|release` + `profile=app`、`config/conflua.yaml` + `.env.<profile>` + env 覆盖、自动迁移、结构化日志、优雅停服）。
  3. 升级 `crates/conflua-cli/src/desktop_host.rs` 挂载真实 `conflua-http` + `conflua-desktop-host` 服务，实现真实单实例检测、窗口/托盘/更新器与全量核心协作能力。
  4. 必跑检查：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、`cargo build --release -p conflua-server -p conflua-cli --locked`、用 Rust `conflua-server` 与 Rust `conflua-cli` 跑通全部 `tests/contract/`（含 `test_core_server_parity.py`）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，HEAD `2bac52f1`；叠加 Stage 2 未提交的 `T11` / `T12` / `T13` 产物）。未执行 `git commit` / `git push`，未触碰 `src/conflua/**`、`web/**`、`desktop/**`、`migrations/**`。
- 实际变更与偏差：
  - `crates/conflua-http/src/`：
    - `ports.rs`：定义 `RemoteAccessPort` / `RuntimeAdapterPort` trait 及 Stage 2 默认 `Noop*` 实现。
    - `error.rs`：`request_id_middleware`（`X-Request-Id` 使用 `conflua_domain::tsid::new_tsid()` 生成，免增依赖）、`AppError`（对齐 Python `{"code","error","requestId",...extra}` 错误信封）、`workspace_error_response`（透传 415/403/422 等状态码）、`JsonBody<T>` 与共享 `deserialize_some` helper（区分缺省字段与显式 JSON `null`）。
    - `state.rs`：`AppConfig` / `AppState`（整合 `Storage`、`PreferencesStore`、`UiOrderStore`、`LocalImageStore`、`WorkspaceFilesService`、可选 `DesktopHostService` 及两类端口）。
    - `desktop_routes.rs`：四重守卫（loopback peer IP + `Host` header + `Origin` + 常量时间 `X-Conflua-Desktop-Token`，复用 `conflua_desktop_host::verify_desktop_api_request`）；完整挂载 21 条 `/local/desktop/*` 路由，其中 `GET /local/desktop/events` 以 `Body::from_stream` 立即下发 `: connected\n\n` 与 `DesktopEventSubscription::next_frame()`（`text/event-stream; charset=utf-8` + keepalive `: ping\n\n`）；修正 `DesktopServiceError` -> 400/503 映射与 `ev.detail` / `is_none_or`。
    - `lib.rs`：挂载 `/healthz`、`/api`、可选 `/local/desktop`、静态 `web/dist`（`/static` + SPA fallback）与 `request_id_middleware`。
    - `routes/{mod,rooms,members,messages,tasks,misc}.rs`：挂载 `/api/app` 与全部核心协作路由（rooms/channels/member_groups/members/sessions/messages/tasks/queue/deliveries/preferences/ui-order/images/workspace 7 端点）；对齐 `DELETE /api/channel/{ch}/member/{id}` 返回 `200`、`DELETE /api/channel/{ch}/member/group/{gid}` 返回 `204`、任务 DAG 环 `409 task_dependency_cycle`、频道重名 `409 channel_name_conflict`；移除 `rooms.rs` 占位 `/_noop` 路由，将 `GitWorktreeInfo` 显式投影为 JSON，并将 `unarchive_channel` / `clear_tasks` 改为 `Bytes` 解析以兼容空 POST body；将 `members.rs` / `tasks.rs` 全部 7 处可空更新字段（`group_id`、`parent_group_id`、`description`、`parent_task_id`、`assignee_member_id`、`note`、`source_message_seq`）接入 `deserialize_some`。
  - `crates/conflua-server/src/main.rs`：实现无头 `conflua-server` 二进制（`CONFLUA_PROFILE` / `.env.<profile>` / `~/.conflua/.env` / env 覆盖、SQL-first 自动迁移、TSID node 配置、`:0` 绑定与启动日志、SIGINT/SIGTERM 优雅停服）。
  - `crates/conflua-cli/Cargo.toml` & `crates/conflua-cli/src/desktop_host.rs`：接入 `conflua-desktop-host` 与 `conflua-http`，升级为完整桌面宿主 sidecar（`DesktopInstanceLock` 单实例锁、`runtime.json` 读写清理、`desktop-exited` 标记、`DesktopWindowStateStore`、`DesktopEventBus`、`DesktopHostService`、自动迁移 SQLite/PG、D02 `ready` 12 必填键 + `window` 7 键、`stdin` EOF + `parent_pid` watchdog + SIGINT/SIGTERM 优雅退出并输出 `{"event":"stopped"}`）。
  - 偏差说明：`tests/contract/conftest.py` 直接以 `shlex.split(CONFLUA_CONTRACT_SERVER_CMD)` 启动服务端进程，因此执行黑盒契约测试时需传 `CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/release/conflua-cli desktop-host --shell tauri"`。
- 检查结果：
  - `cargo fmt --all --check`：通过（exit 0）。
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（exit 0，零警告）。
  - `cargo test --workspace --locked`：通过（`132 passed; 0 failed; 0 ignored`：`conflua-cli` 20、`conflua` desktop 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-storage` 14+2、`conflua-workspace` 6）。
  - `cargo build --release -p conflua-server -p conflua-cli --locked`：通过（`target/release/conflua-cli` 16M、`target/release/conflua-server` 13M）。
  - `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/release/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract -v`：**19 passed in 8.00s**（Rust CLI/MCP 直连 Rust Server 全绿）。
  - `git diff --check`：通过（exit 0）。
- 风险与阻塞：
  - 当前未运行在线 PostgreSQL 集成测试（Stage 2 本地门禁仅验证 SQLite 与 SQL-first PG 迁移/连接代码编译）。
  - `RemoteAccessPort` 与 `RuntimeAdapterPort` 在 Stage 2 为默认 `Noop` 实现，留待 Stage 3 / Stage 4 接入真实实现。
  - `conflua-http` 当前暂无独立单测文件，核心 HTTP/SSE 行为已由 19 条黑盒契约测试覆盖；后续如 Stage 3/4 扩展路由可按需补充局部单测。
