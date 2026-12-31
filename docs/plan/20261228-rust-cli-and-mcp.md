# Plan / 计划：rust-cli-and-mcp

最后修改时间: 2026-12-28 10:56:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 总蓝图：[20261228-pure-rust-evolution-assessment.md](../design/20261228-pure-rust-evolution-assessment.md)
- 意图文档：[20261228-rust-cli-and-mcp.md](../intent/20261228-rust-cli-and-mcp.md)（`Accepted`，Phase I Stage 1）
- 起始基线：`conflua/pure-rust @ 386e3ada`（Stage 0 Go 结论已提交）
- 覆盖验收标准：`A01`（CLI 命令与输出 100% 对等）、`A02`（55 个 stdio MCP 工具全量契约通过）、`A03`（离线命令与数据库兼容）、`A04`（冷启 `< 20 ms`、体积可控与 Windows Console 子系统）。

## Technical decisions / 技术设计与决策

1. **严格 100% 复刻红线（Phase I）**：
   - 不删减、不重命名任何现有 CLI 命令、参数、环境变量、退出码、JSON 输出字段或 MCP 工具 Schema；
   - `crates/conflua-cli` 复用 `reqwest`（`rustls-tls`、`json`、`multipart`、`default-features = false`，与 Tauri 2 共享 `rustls`/`ring`/`tokio`，拒绝引入 OpenSSL）。
2. **HTTP 客户端与错误/超时契约（对齐 `client.py` + `_client_{rooms,members,messages}.py` + `timeouts.py`）**：
   - 完整实现 `ConfluaClient`：URL 严格校验（仅 `http`/`https`、禁凭据/query/fragment）、禁自动重定向（`redirect::Policy::none()`）、三档默认超时（15s / 60s / 120s）与 `CONFLUA_HTTP_TIMEOUT` 覆盖、loopback 连接拒绝时检查 `~/.conflua/` desktop-exited 状态输出友好中文提示、完整 multipart `image_upload`、HTTP 错误信封映射为一致的 `ConfluaClientError`（含 `exit_code`/`code`/`message`/`request_id`）。
   - 全局选项对齐 `cli.py`：`--channel-id`/`CONFLUA_CHANNEL_ID`、`--session-id`/`CONFLUA_SESSION_ID`（默认依次读 `CODEX_THREAD_ID`、`ANTIGRAVITY_CONVERSATION_ID`）、`--base-url`/`CONFLUA_URL`（含 runtime endpoint 发现与 `http://127.0.0.1:9081` 默认值）、`--timeout`/`CONFLUA_HTTP_TIMEOUT`、前后置 `-o/--output text|json`。
3. **离线与本地命令（对齐 `worktree_local.py`、`codex_local.py`、`agy_local.py`）**：
   - 在 `crates/conflua-cli/src/local/` 中 100% 复刻 `worktree`、`codex` 本地诊断/队列（含 `codex_queue_list` 供 MCP 复用）与 `agy` 本地诊断，结合 Stage 0 已落地的 `migrate`。
4. **全量 55 个 stdio MCP 工具（对齐 `interfaces/mcp.py`）**：
   - 沿用 Stage 0 自研轻量 JSON-RPC 2.0 stdio 分发器（`crates/conflua-cli/src/mcp/`），100% 覆盖全部 21 个 `READ_TOOLS` + 34 个 `WRITE_TOOLS`；
   - 精确对齐工具名、描述、`inputSchema`（类型/必填/枚举/可空）、`annotations`（`readOnlyHint`/`destructiveHint`/`idempotentHint`/`openWorldHint`）、`channel_id`/`session_id` 默认解析、`CallToolResult` 文本 JSON 载荷与错误返回语义。
5. **跨语言全量黑盒对拍（`tests/contract/`）**：
   - 在隔离 `/tmp` + 临时 SQLite 下起一个真实 Python FastAPI 服务端，用同一套 `tests/contract/` 对拍 Python CLI 与 Rust `conflua-cli`：覆盖全量 55 个 MCP 工具的 `tools/list` 逐项 Schema/annotations 精确比对、端到端 MCP `tools/call` 读写闭环，以及全部主要 CLI 命令组的输出与退出码对拍。

## Implementation steps / 实施步骤

1. **`T01`（并行）**：实现 `crates/conflua-cli` 的完整 HTTP 客户端 `client/`、离线工具 `local/` 与全 14 组 CLI 命令树 `commands/` + Rust 单测。
2. **`T02`（并行）**：扩展 `tests/contract/`（增加临时 Python FastAPI 服务端 fixture、`test_cli_parity.py` 及升级 `test_mcp_stdio.py` 至全量 55 工具精确比对与真实 `tools/call`），先针对 Python CLI 100% 跑绿。
3. **`T03`（依赖 `T01`、`T02`）**：在 `crates/conflua-cli/src/mcp/` 中对接 `T01` 的 `client` + `local`，落地全部 55 个 stdio MCP 工具并跑通无 PoC 降级开关的全量 `tests/contract/` 双端绿灯。
4. **`T04`（合流独立验收，依赖 `T01`–`T03`）**：审查真实 diff、全量门禁、Python vs Rust 全量 CLI + 55 MCP 双端对拍与冷启基准，落盘 `docs/verification/20261228-rust-cli-and-mcp.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1，工作目录 `conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `386e3ada`），用户在频道 `0SNR3A7P40EW8` `seq: 11` 授权逐任务兑现与提交直至 Phase I 完成。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T6 | [T01-rust-http-client-cli-and-local.md](../task/20261228-rust-cli-and-mcp/T01-rust-http-client-cli-and-local.md) | 无 | `crates/conflua-cli` 完整 HTTP 客户端、离线 `worktree`/`codex`/`agy` 工具与全部 CLI 命令树（`A01`、`A03`） |
| T02 | T7 | [T02-cli-mcp-blackbox-contract-suite.md](../task/20261228-rust-cli-and-mcp/T02-cli-mcp-blackbox-contract-suite.md) | 无 | `tests/contract/` 全量 CLI 对拍与 55 工具 MCP Schema/`tools/call` 黑盒契约套件（先对 Python 绿）（`A01`、`A02`） |
| T03 | T8 | [T03-rust-mcp-55-tools.md](../task/20261228-rust-cli-and-mcp/T03-rust-mcp-55-tools.md) | `T01`、`T02` | `crates/conflua-cli/src/mcp/` 全部 55 个 stdio MCP 工具实现并通过全量双端黑盒对拍（`A02`、`A04`） |
| T04 | T9 | [T04-cli-mcp-acceptance.md](../task/20261228-rust-cli-and-mcp/T04-cli-mcp-acceptance.md) | `T01`、`T02`、`T03` | 独立 diff 审查、全仓门禁、双端全量对拍与基准验收报告（`A01`–`A04`） |

- 集成顺序与责任：`T01`（Rust CLI/Client/Local）与 `T02`（Python 契约套件）文件零重叠完全并行；合流后 `T03` 在 `crates/conflua-cli/src/mcp/` 落地全量 55 工具并直接用 `T02` 契约对拍；最后 `T04` 独立验收并由主责按 `/conflua:commit` 提交 Stage 1。

## Checks and review / 检查与审查记录

- 必跑门禁：`make check`、`cargo test --workspace --locked`、`cargo build --release -p conflua-cli --locked`、双端 `pytest tests/contract -v`（不带 `CONFLUA_CONTRACT_POC`）、`scripts/bench_rust_poc.py`、`git diff --check`。
