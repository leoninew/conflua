# Task / 子任务 T03：rust-mcp-55-tools

最后修改时间: 2026-12-28 11:11:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-cli-and-mcp.md](../../intent/20261228-rust-cli-and-mcp.md)、[20261228-rust-cli-and-mcp.md](../../plan/20261228-rust-cli-and-mcp.md)（修订 1）。
- 交付目标与验收：在 `T01`（`ConfluaClient` + `local`）与 `T02`（全量契约测试）完成后，在 `crates/conflua-cli/src/mcp/` 中实现全部 55 个 stdio MCP 工具，并通过无 PoC 降级开关的全量双端黑盒契约测试，满足 `A02`、`A04`。
- 可写范围与前置依赖：前置依赖 `T01`、`T02`。可写路径限定为：
  - `crates/conflua-cli/src/mcp.rs` 或 `crates/conflua-cli/src/mcp/**`
  - 如需微调 `crates/conflua-cli/src/main.rs` 的 `mcp` 子命令入参对接
  - 本任务文档。
- 实施步骤与检查入口：
  1. 对照 `src/conflua/interfaces/mcp.py` 全部 463 行与 `T02` 契约测试，逐项实现 21 个 `READ_TOOLS` + 34 个 `WRITE_TOOLS` 的工具元数据、`inputSchema`、`annotations` 与 `tools/call` 参数校验和分发（含 `UNSCOPED_TOOLS` 与默认 `channel_id`/`session_id` 注入、`codex_queue_list` 走 `local`、其余 54 个走 `ConfluaClient`、`CallToolResult` 载荷与 `MCPError` 映射）。
  2. 严守 `stdout` 零非协议杂音，日志严格走 `stderr`。
  3. 必跑检查：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、`cargo build --release -p conflua-cli --locked`、`CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" uv run --locked --no-sync pytest tests/contract -v`（**不设 `CONFLUA_CONTRACT_POC`**，全量 55 工具 + CLI 100% 绿灯！）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基于 Stage 0 `386e3ada` 叠加未提交的 `T6`/`T7`）；未执行 `git commit` / `git push`，未触碰任何禁改路径。
- 实际变更（严格限定在 `crates/conflua-cli/src/mcp/**`、`crates/conflua-cli/src/main.rs` 与本任务文档）：
  - 删除旧 PoC 单文件 `crates/conflua-cli/src/mcp.rs`，替换为模块化目录 `crates/conflua-cli/src/mcp/`：
    - `crates/conflua-cli/src/mcp/catalog.json`：从当前 Python 后端 `tools/list` 实时导出的全量 55 工具定义（含精确 `name`、`description`、`annotations`、`inputSchema`、`$defs`、`required`）以及 `initialize` 的 `capabilities` 与 `instructions`。
    - `crates/conflua-cli/src/mcp/mod.rs`：自研轻量 JSON-RPC 2.0 stdio 分发器，支持 `initialize`（含完整 `instructions` 与 `capabilities`）、`notifications/initialized`、`ping`、`tools/list`（返回精确 55 工具）、`tools/call`（`_meta.{threadId,conversationId,sessionId}` 会话提取、33 个严格/本地/任务工具未知参数 `-32602` 校验、`CallToolResult` 同时输出 `content[0].text` JSON 与 `structuredContent` 及 `isError`）、closed-pipe 优雅退出与零 `stdout` 污染。新增 4 个单测验证初始化、55 工具元数据/分发覆盖、解析/未知方法错误、严格参数拒绝与缺会话错误信封。
    - `crates/conflua-cli/src/mcp/dispatch.rs`：完整实现全部 55 工具（21 `READ_TOOLS` + 34 `WRITE_TOOLS`）参数解析与分发：`codex_queue_list` 走 `crate::local::codex::list_queue`（免 Conflua 会话上下文），21 个 `UNSCOPED_TOOLS` 与 33 个 `channel_id` 作用域工具均复用 `crate::client::ConfluaClient`，缺会话时按 `_meta` -> `client.session_id` -> `ANTIGRAVITY_CONVERSATION_ID` 顺序解析并精确返回 `session_required` 错误信封。新增 55 工具唯一性与严格集合单测。
  - `crates/conflua-cli/src/main.rs`：新增 `build_client_with_default_session(...)`，使 `Commands::Mcp` 与 Python `cli.py:183` 严格一致——跳过 `CODEX_THREAD_ID`/`ANTIGRAVITY_CONVERSATION_ID` 作为全局 client 默认会话，交由 MCP `_caller` 在每次 `tools/call` 时按 `_meta` -> `client.session_id` -> `ANTIGRAVITY_CONVERSATION_ID` 解析，并将 `ConfluaClient` 传入 `mcp::run(client).await`。
- 检查结果（全部一次通过，**未设 `CONFLUA_CONTRACT_POC`**）：
  - `cargo fmt --all --check`：通过
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warning）
  - `cargo test --workspace --locked`：通过（`conflua-cli`: 24、`conflua` desktop: 47、`conflua-domain`: 8、`conflua-storage`: 11，合计 `90 passed`）
  - `cargo build --release -p conflua-cli --locked`：通过（`27.72s`）
  - `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" uv run --locked --no-sync pytest tests/contract -v`：**`13 passed in 6.86s`**（全量 55 工具名/`annotations`/`inputSchema`、真实 `tools/call` 闭环、缺会话/`codex_queue_list`、CLI CRUD 与退出码 `2/3/4/5`、SQLite `migrate`、`desktop-host` D02 全部绿灯）
  - `git diff --check`：通过（零输出）
- 风险与阻塞：无阻塞。可交由 `T9` 执行独立合流验收与双端量化基准报告。
