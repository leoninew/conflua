# Verification / 验证：rust-agent-runtimes

最后修改时间: 2026-12-28 12:24:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `a700f067`），验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），Rust 工具链 `rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`。按约束未修改代码，未执行 `git commit` / `git push`。
- **真实 Diff 与红线审计（通过）**：
  - 业务目录 `git status --porcelain -- src/conflua web desktop gate migrations packaging` 返回空，确认 Python 生产代码、Web 前端、Tauri 外壳、Go `gate/`、SQL 迁移与打包定义**零改动**。
  - 全量文本扫描无真实私人绝对路径、无私钥或口令泄露（仅 `crates/conflua-runtimes/src/shell_env.rs:327` 含虚构单测样例 `/Users/x/.local/bin`）。
  - `scripts/version_calc.py` 已同步注册 `conflua-runtimes`。
- **关键模块源码独立审计摘要（全部通过）**：
  - **进程树治理（[`crates/conflua-runtimes/src/process.rs`](../../crates/conflua-runtimes/src/process.rs)）**：`ManagedProcess` + `configure_tokio_process_group`（Unix `process_group(0)` + `kill(-pgid, SIGTERM -> SIGKILL)`；Windows `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` + `taskkill /T /F /PID`），附真实孙进程终止单测通过。
  - **内存终端缓冲（[`crates/conflua-runtimes/src/terminal/hub.rs`](../../crates/conflua-runtimes/src/terminal/hub.rs)）**：`MAX_SESSION_BYTES = 512 KiB` 按字节裁剪、`MAX_SESSIONS = 64` LRU 淘汰、`TerminalSubscription` / `TerminalEventSubscription` 通过 `Drop` 自动减订阅计数防泄漏。
  - **一键安装执行器（[`crates/conflua-runtimes/src/agent_setup/runner.rs`](../../crates/conflua-runtimes/src/agent_setup/runner.rs)）**：经 P1-1 修复后已接入 `configure_process_group` + `thread::scope` 并发流式读取 `stdout`/`stderr`、有界实时回调 `on_log`、主线程 `try_wait` + `deadline` 超时/取消清理进程树并附真实孙进程终止单测。
  - **消息并发 `seq` 原子性、幂等性与接收成员校验（[`crates/conflua-http/src/routes/messages.rs`](../../crates/conflua-http/src/routes/messages.rs)）**：32 次 `resource_conflict`/`database_busy` 原子重试 + `publication_id` 冲突重查幂等 + 16 并发 SQLite 单测通过；经 P1-2 修复后与 Python 对齐过滤未绑定 `session_id` 的 Agent 接收成员并返回 `422 no_recipients`。

## Review remediation loop / 审查闭环记录

- **已修复并二轮独立复验通过（Closed）**：
  1. **P1-1（阻塞，`agent_setup/runner.rs` 阻塞式读管道与进程组缺失）**：首轮审计检出 [`crates/conflua-runtimes/src/agent_setup/runner.rs`](../../crates/conflua-runtimes/src/agent_setup/runner.rs) 同步阻塞读完 `stdout`/`stderr` 后才检查超时，且 `cmd.spawn()` 未设进程组。现已接入 `crate::process::configure_process_group(&mut cmd)` 与 `thread::scope` 并发流式读取两路管道即时回调 `on_log`，主线程立即轮询 `try_wait` + `deadline`/取消并终止整个进程组；新增超时流式日志与孙进程清理单测（`conflua-runtimes` 增至 31 passed，workspace 总计 **172 passed**）。
  2. **P1-2（阻塞，Python 端 25 条契约失败 1 条及未绑定 Agent 接收成员校验分叉）**：首轮对拍检出 [`tests/contract/test_runtimes_parity.py`](../../tests/contract/test_runtimes_parity.py) 在 Python 端返回 `422 no_recipients` 失败，同时暴露 [`crates/conflua-http/src/routes/messages.rs`](../../crates/conflua-http/src/routes/messages.rs) 未过滤未绑定 session 的 Agent 接收成员。现已在 `messages.rs:231-261` 补齐 `is_eligible_recipient`（仅人类或 `session_id.is_some()` 的 Agent 可用，否则 `422 no_recipients`），并在 `test_runtimes_parity.py:419-440` 增加双端未绑定 422 断言与绑定后 12 路并发发消息验证，二轮复跑 Python（`25.84s`）与 Rust→Rust（`9.15s`）双端 **25/25 全绿**。
- **剩余非阻塞 P2 观察项（2 项，留待后续阶段）**：
  1. [`tests/contract/test_runtimes_parity.py:331-342`](../../tests/contract/test_runtimes_parity.py)：该用例以 Rust 扩展 SSE 路由 `/api/terminal/nonexistent-check/events` 探测后端，在 Python 端返回 `404` 提前 `return`（Rust 端完整覆盖会话发现/绑定/投递/SSE & WS 终端流/打断/关闭）。
  2. [`crates/conflua-http/src/runtime_adapter.rs`](../../crates/conflua-http/src/runtime_adapter.rs)：后台 `PresenceRunner` 当前挂载 `NoopPresenceRefresher`，实时在线态定时刷新留待 Stage 5 切流前补齐。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | **通过（macOS 桩进程实测；Windows/真实账号待补验）** | `conflua-runtimes` 31 项单测覆盖 Codex / Antigravity / Grok / Claude 桩进程生命周期、队列/steer/interrupt、resume、model/list；`test_runtimes_parity.py` 验证 4 大 Agent 探测、桩进程投递（`DeliveryRunner` 触发 `thread/queue/add`）、打断/关闭、未绑定 Agent 422 对等与 12 路并发发消息 `seq` 严格连续 `[1..=12]`，双端 25/25 全绿。 |
| A02 | **通过** | `TerminalHub` 环形缓冲（512 KiB/64 会话 LRU/`Drop` 无泄漏退订）、ANSI 规范化、MCP 工具摘要及 WebSocket/SSE 终端实时流在单测与 Rust 端黑盒测试均通过。 |
| A03 | **通过（macOS 实测；Windows Job Object 待补验）** | `process.rs` `ManagedProcess` 孙进程树清理与 `agent_setup/runner.rs` 进程组 + `thread::scope` 并发流式日志/超时杀孙进程单测全部通过；4 大 Agent 环境探测与版本解析在双端黑盒测试全绿。 |
| A04 | **通过** | Codex、ACP（Antigravity/Grok）与 Claude 适配器均以 `serde_json::Value` 承接未知扩展字段，畸形 JSON/非 JSON 行/超时容错单测全绿。 |

## Check results & build evidence / 检查结果与构建证据

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0） |
| `make check` + 二轮 `ruff`/`mypy` (`tests/contract`) & `cargo fmt`/`clippy -D warnings` | **通过**（exit 0；Python `tests/contract` 10 文件 `ruff`/`format`/`mypy` 全绿，Rust 全 workspace 零告警） |
| `cargo test --workspace --locked`（二轮复验） | **通过**（exit 0：**172 passed, 0 failed**：`conflua-cli` 20、`conflua-desktop` 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-http` 2、`conflua-remote` 7、`conflua-runtimes` 31、`conflua-storage` 14+2、`conflua-workspace` 6） |
| `cargo build --release -p conflua-server -p conflua-cli --locked`（二轮产物） | **通过**（`target/release/conflua-server` = **`19.17 MiB`** / `20,105,136 bytes`；`target/release/conflua-cli` = **`21.56 MiB`** / `22,611,840 bytes`） |
| `otool -L` & `cargo tree -d --depth 0` | **通过**（仅链接 5 个 macOS 系统库，零 OpenSSL/外部动态库；核心重型 crate 零版本冲突且零 `openssl`/`aws-lc`） |
| Python 端全量 `uv run --locked --no-sync pytest tests/contract -v`（二轮复验） | **通过**（**25 passed in 25.84s**） |
| Rust → Rust 全量 `tests/contract -v`（二轮复验） | **通过**（**25 passed in 9.15s**） |
| Windows x64 实机（`.cmd`/编码/Job Object）与真实 4 家在线 CLI 联调 | **未运行（环境限制）**：本机为 macOS arm64 且无独立测试账号，待对应环境补验 |

## Conclusion / 结论

- **验收结论**：**Accepted（通过，Stage 4 `T24` 可收口提交并推进 Stage 5）**。首轮检出的 P1-1 与 P1-2 已全部修复并完成二轮独立复验闭环，全仓 172 项 Rust 单测与双端 25/25 黑盒契约测试均 100% 绿灯；Windows x64 实机与真实 4 家在线 CLI 联调已如实列入待补验清单。
