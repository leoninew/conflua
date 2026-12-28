# Task / 子任务 T03：runtimes-http-wiring-and-e2e

最后修改时间: 2026-12-28 12:22:06

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-agent-runtimes.md](../../intent/20261228-rust-agent-runtimes.md)、[20261228-rust-agent-runtimes.md](../../plan/20261228-rust-agent-runtimes.md)（修订 1）。
- 交付目标与验收：将 `crates/conflua-runtimes` 聚合为 `RuntimeManager` 并接入 `conflua-http`（真实 `RuntimeAdapterPort`、`/api/terminal/*` WS/SSE、`/api/agent-setup/*`、会话创建/恢复/打断/关闭/模型列表）、`conflua-server` 与 `conflua-cli desktop-host`（后台投递循环与退出前清理），顺手修复 Stage 2 遗留 P2-2（消息 `seq` 并发事务原子性），补写 `tests/contract/test_runtimes_parity.py` 桩进程端到端对拍，满足 `A01`–`A04`。
- 可写范围与前置依赖：前置依赖 `T01`、`T02`（且在 Stage 3 `T02` 合流后零冲突接入 `conflua-http`）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `a700f067`）。未触碰 `crates/conflua-remote/**`、`RemoteAccessPort` 实现、根 `Cargo.toml` / `Cargo.lock`、`src/conflua/**`、`web/**`、`desktop/**`、`migrations/**`；未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - `crates/conflua-runtimes/src/{manager.rs,lib.rs}`：新增并导出 `RuntimeManager`、`RuntimeManagerConfig`、`PreferencesSnapshotFn`、`runtime_to_domain`/`domain_to_runtime`，统一聚合 `CodexAdapter`、`AcpRuntimeAdapter<AntigravityDialect>`、`AcpRuntimeAdapter<GrokDialect>`、`ClaudeRuntimeAdapter`、`TerminalHub`、`AgentSetupService` 与 `plugin_sync`；实现按偏好动态重建适配器、通知/事件接入 `TerminalHub`、全生命周期 API 与优雅 `shutdown()` 子进程树清理。
  - `crates/conflua-http/src/ports.rs`：将 `RuntimeAdapterPort` 扩展为异步 `BoxFuture` 接口（`list_models`/`list_sessions`/`create_session`/`resume_session`/`interrupt_session`/`close_session`/`update_session_model`/`list_member_mcp`/`list_channel_skills`/`apply_codex_proxy`/`terminal_hub`/`agent_setup`/`invalidate_agent_setup_cache`/`wake_dispatcher`），保持 `RemoteAccessPort` 完全不变。
  - `crates/conflua-http/src/runtime_adapter.rs`：新增 `LiveRuntimeAdapter`、`StorageDeliveryCoordinator`（基于 `Storage::update_delivery` 驱动 `pending` -> `submitting` -> `queued`/`received`/`rejected`）、`RuntimeBackgroundHandle` 与 `start_live_runtimes` 装配入口（并在 `lib.rs` re-export）。
  - `crates/conflua-http/src/routes/runtimes.rs`：挂载 `/api/preferences/agents/**` 及 `/api/agent-setup/*` 别名（探测、指南、安装启动/查询/取消、登录终端），以及 WebSocket `/api/channel/{ch}/member/{id}/terminal/stream?format=ansi|events`、`/api/terminal/{sid}/ws` 与 SSE `/api/terminal/{sid}/events`（严格复用 `TerminalHub` 环形缓冲与 256KB snapshot 分片）。
  - `crates/conflua-http/src/routes/{mod,rooms,members,misc}.rs`：接线 `/api/session`（`POST`/`PATCH`/`/models`/`/{sid}/close`/`/{sid}/bindings`）、`/api/channel/{ch}/member/{id}/{interrupt,resume,close-session,model,mcp}`、`/api/channel/{ch}/skills`、`/api/preferences/{codex-proxy/apply,apply-codex-proxy}` 及偏好变更失效 `agent_setup` 缓存；并在 `bind_member` 补充 `upsert_session` 修复绑定外部发现会话时的 `409 foreign_key_violation`。
  - `crates/conflua-http/src/routes/messages.rs`（**修复 Stage 2 遗留 P2-2**）：对 `next_message_seq` + `insert_message` 增加 `resource_conflict` / `database_busy` 原子重试循环（上限 32 次，携带 `publication_id` 时冲突重查幂等），并在产生投递后调用 `wake_dispatcher()`；新增 `concurrent_publish_assigns_unique_contiguous_seqs` 16 并发 SQLite 单测。
  - `crates/conflua-server/src/main.rs` & `crates/conflua-cli/src/desktop_host.rs`：在监听绑定后启动 `start_live_runtimes`（`DeliveryRunner` + `PresenceRunner` + `LiveRuntimeAdapter`），并在优雅退出时先 `runtime_handle.shutdown().await` 清理子进程树再关闭数据库池。
  - `tests/contract/test_runtimes_parity.py`：零外网/零真实账号 stub CLI 黑盒对拍（3 条用例：4 大 Agent 探测与 `/api/agent-setup/status` 别名、会话发现/绑定/后台投递触发 stub Codex `thread/queue/add`/SSE & WS 终端活动流/打断/关闭、12 客户端并发发消息 `seq` 连续无冲突）。
- 检查结果（全部 exit 0）：
  - `cargo fmt --all --check`：**PASS**
  - `cargo clippy --workspace --all-targets -- -D warnings`：**PASS**（全仓零告警）
  - `cargo test --workspace --locked`：**PASS**（`171 passed; 0 failed; 0 ignored`：`conflua-cli` 20、`conflua` desktop 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-http` 2、`conflua-remote` 7、`conflua-runtimes` 30、`conflua-storage` 14+2、`conflua-workspace` 6）
  - `cargo build --release -p conflua-server -p conflua-cli --locked`：**PASS**（`conflua-cli` 19M、`conflua-server` 16M）
  - `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/release/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract --ignore=tests/contract/test_remote_access_parity.py -v`：**22 passed in 8.91s**
  - `uv run --locked --no-sync ruff format --check tests/contract/test_runtimes_parity.py` & `ruff check` & `mypy tests/contract`：**PASS**（`Success: no issues found in 10 source files`）
  - `git diff --check`：**PASS**
- 风险与阻塞：
  - **二轮 P1 修复已完成（2026-12-28 12:22:06）**：
    - **P1-1**（`crates/conflua-runtimes/src/agent_setup/runner.rs`）：`cmd.spawn()` 前调用 `crate::process::configure_process_group(&mut cmd)`，`kill_child_tree` 复用 `crate::process::terminate_process_tree`；以 `thread::scope` 并发流式读取 `stdout`/`stderr` 并逐行即时回调 `on_log`（移除无界 `Vec<String>`）；主线程实时轮询 `try_wait` + `deadline` + 取消标记，退出后 `join` 两个 reader 线程；新增 `run_command_with_logs_streams_immediately_times_out_and_kills_process_tree` 单测验证实时流式回调、200ms 超时及时返回且终止孙进程。
    - **P1-2**（`crates/conflua-http/src/routes/messages.rs`、`tests/contract/test_runtimes_parity.py`）：`publish_internal` 过滤可用接收成员（仅人类成员或 `session_id.is_some()` 的 Agent），无可用接收成员时返回 `422 {"code":"no_recipients","error":"没有可用的接收成员"}`；在并发单测内增加 `@` 未绑定 Agent 返回 `422 no_recipients` 断言；在 `test_runtimes_parity.py` 先断言未绑定 Agent 返回 `422 no_recipients`，再调用 `core_server.bind_test_session(...)` 绑定会话执行 12 并发 `seq` 验证。
  - **二轮复验结果（全部 exit 0）**：
    - `cargo fmt --all --check`：**PASS**
    - `cargo clippy --workspace --all-targets -- -D warnings`：**PASS**
    - `cargo test --workspace --locked`：**PASS**（`172 passed; 0 failed; 0 ignored`，其中 `conflua-runtimes` **31**）
    - `cargo build --release -p conflua-server -p conflua-cli --locked`：**PASS**
    - Python 端全量 `uv run --locked --no-sync pytest tests/contract -v`：**25 passed in 27.19s**
    - Rust → Rust 全量 `tests/contract -v`：**25 passed in 10.01s**
    - `ruff check tests/contract`、`ruff format --check tests/contract`、`mypy tests/contract`（`10 source files`）、`git diff --check`：**PASS**
  - 当前后台 `PresenceRunner` 使用 `NoopPresenceRefresher`，在线态定时探测与真实 Codex/Claude/Agy/Grok 账号实测待后续集成/验收按需接入。
