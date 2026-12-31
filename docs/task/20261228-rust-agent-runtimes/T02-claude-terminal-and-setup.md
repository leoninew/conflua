# Task / 子任务 T02：claude-terminal-and-setup

最后修改时间: 2026-12-28 11:55:21

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-agent-runtimes.md](../../intent/20261228-rust-agent-runtimes.md)、[20261228-rust-agent-runtimes.md](../../plan/20261228-rust-agent-runtimes.md)（修订 1）。
- 交付目标与验收：在 `crates/conflua-runtimes/src/` 实现 Claude Code 原生适配器（`claude/`）、内存环形缓冲终端活动流（`terminal/`：ANSI 规范化、MCP 工具摘要、实时订阅）与 `agent_setup/`（四大 Agent 探测/一键安装/回调状态），附完整单元测试，满足 `A01`–`A04`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `crates/conflua-runtimes/src/{claude/**,terminal/**,agent_setup/**}`
  - 本任务文档。
  - **严禁触碰**：`crates/conflua-runtimes/src/{lib.rs,traits.rs,shell_env.rs,process.rs,plugin_sync.rs,dispatch/**,codex/**,acp/**}`、根 `Cargo.toml`、`Cargo.lock`、其他 crates。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`，分支 `conflua/pure-rust`，基线 `a700f067`（未执行 `git commit`/`git push`）。
- 实际变更与偏差：
  - **`terminal/`**（5 文件：`types.rs`、`ansi.rs`、`conflua_mcp.rs`、`hub.rs`、`mod.rs`）：对照 Python `infrastructure/terminal/{ansi,conflua_mcp,hub}.py` 与 `application/dto/terminal.py` 实现内存环形缓冲 `TerminalHub`（`max_session_bytes` 字节裁剪、LRU 会话淘汰、`tokio::sync::broadcast` 多订阅者实时广播 + 初始快照回放、基于 `Drop` 的无泄漏退订）、ANSI 控制序列清理与换行规范化、Conflua MCP 工具调用结构化摘要提取（`BufferEntry::Event` 中对 `TerminalActivityEvent` 做 `Box` 装箱以消除 `large_enum_variant` 告警）。
  - **`agent_setup/`**（6 文件：`types.rs`、`catalog.rs`、`locator.rs`、`runner.rs`、`service.rs`、`mod.rs`）：对照 `application/agent_setup/service.py` 与 `infrastructure/agent_setup/{catalog,locator,runner}.py` 实现四大 Agent（`codex`/`antigravity`/`grok`/`claude`）环境探测、版本解析、安装指南目录、有界日志安装任务状态机、取消钩子、TTL 探测缓存与安装后回调；在 `mod.rs` 导出 `which_in_env` 供 `claude/` 复用。
  - **`claude/`**（7 文件：`errors.rs`、`protocol.rs`、`sessions_store.rs`、`terminal.rs`、`session.rs`、`driver.rs`、`mod.rs`）：对照 `infrastructure/claude/{errors,protocol,sessions_store,session,driver,terminal}.py` 实现 Claude Code 原生 CLI 生命周期、流式 JSON 协议解析（畸形行与未知字段容错）、session resume/interrupt、配置目录与 transcript 会话存储读取（剥离内部标签）、MCP 注册与终端活动事件提取。
  - **边界与依赖偏差说明**：
    - 保持模块自包含，**未引用** `T19` 的 `crate::traits`（留待 `T22` 统一桥接）。
    - `conflua_domain::models::AgentRuntime` 未在 `conflua_domain` 根导出且未实现 `Hash`/`Display`，故 `HashMap` 键与 `thiserror` 展示统一使用 `runtime.as_str()`。
    - 根 `Cargo.toml` 的 `uuid` 未启用 `v4` 特性，未触碰 `Cargo.toml`，而是在 `agent_setup/types.rs` 提供零新依赖的 `pub(crate) fn new_uuid_v4() -> uuid::Uuid`（`RandomState` + 原子计数 + 时间戳/pid 按 RFC 4122 v4 格式化）供 `agent_setup/` 与 `claude/` 共用。
  - **未触碰任何禁改路径**：`git status -s` 仅显示 `agent_setup/`、`claude/`、`terminal/` 与本任务文档。
- 检查结果：
  - `rustfmt --edition 2021 --check crates/conflua-runtimes/src/{claude,terminal,agent_setup}/*.rs`：**PASS**（exit 0）。
  - `cargo test -p conflua-runtimes --locked -- claude terminal agent_setup`：**PASS**（`8 passed; 0 failed; 0 ignored; 22 filtered out; finished in 0.23s`）。
  - `cargo clippy -p conflua-runtimes --all-targets -- -D warnings`：**`T20` 全部 18 个文件零报错、零告警**；整 crate 退出码 101 仅由 `T19` 范围内的 2 处告警导致（按边界严禁越权修改）：
    - `crates/conflua-runtimes/src/acp/adapter.rs:316`（`clippy::let_unit_value`）
    - `crates/conflua-runtimes/src/codex/adapter.rs:247`（`clippy::redundant_guards` + `clippy::manual_range_patterns`）
  - `git diff --check`：**PASS**（exit 0）。
- 风险与阻塞：无 `T20` 自身阻塞；整 crate `clippy -D warnings` 待 `Rust开发-1` 收口 `T19` 的上述 2 处告警即可全绿。
