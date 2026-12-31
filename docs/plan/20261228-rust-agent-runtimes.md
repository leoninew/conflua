# Plan / 计划：rust-agent-runtimes

最后修改时间: 2026-12-28 11:48:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 总蓝图：[20261228-pure-rust-evolution-assessment.md](../design/20261228-pure-rust-evolution-assessment.md)
- 意图文档：[20261228-rust-agent-runtimes.md](../intent/20261228-rust-agent-runtimes.md)（`Accepted`，Phase I Stage 4）
- 起始基线：`conflua/pure-rust @ a700f067`（Stage 2 已验收提交，可与 Stage 3 并行实施）
- 覆盖验收标准：`A01`（四大运行时真实/桩进程协作回合通过）、`A02`（活动流与内存终端缓冲对等）、`A03`（安装检测与无孤儿子进程治理）、`A04`（动态协议畸形 JSON/超时/未知字段容错）。

## Technical decisions / 技术设计与决策

1. **模块化边界（`crates/conflua-runtimes/src/`，支持两路零冲突并行）**：
   - **Part A（`T01`：`Rust开发-1`）**：
     - `traits.rs`、`shell_env.rs`、`process.rs`（跨平台子进程树清理与登录 Shell `PATH` 探测）、`plugin_sync.rs`、`dispatch/`（后台投递调度器、并发度控制、presence 心跳、dispatch 锁与断线恢复）；
     - `codex/`（Codex app-server JSON-RPC 生命周期、队列/steer、模型列表、配置与 MCP 注入）；
     - `acp/`（ACP JSON-RPC 通用适配 + `antigravity` & `grok` 方言与模型/会话管理）。
   - **Part B（`T02`：`Rust开发-2`）**：
     - `claude/`（Claude Code 原生 CLI 生命周期、session resume/interrupt、配置目录与 MCP 注册）；
     - `terminal/`（内存环形缓冲 `TerminalHub`、ANSI 规范化、MCP 工具调用摘要与实时订阅流）；
     - `agent_setup/`（四大 Agent 环境探测、一键安装命令生成与状态流/回调）。
2. **动态协议容错策略**：
   - 所有外部 Agent CLI JSON-RPC / JSON Lines 协议边界使用 `serde_json::Value` 承接未知字段 + 关键契约强类型，严禁因外部 CLI 新增字段反序列化崩溃。
3. **并入 Stage 2 遗留 P2-2（消息 `seq` 并发原子性）**：
   - 在 `T03` 接入 `conflua-http` 与后台 `dispatch` 投递器时，顺手将 `messages.rs` 中 `next_message_seq` 与 `insert_message` 并入单事务（或唯一键重试），消除多 Agent 并发发消息的 `seq` 竞态。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1，工作目录 `conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `a700f067`），用户在频道 `0SNR3A7P40EW8` `seq: 11` 授权逐任务兑现与提交直至 Phase I 完成。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T19 | [T01-dispatch-codex-and-acp.md](../task/20261228-rust-agent-runtimes/T01-dispatch-codex-and-acp.md) | 无 | `conflua-runtimes` 公共基座/shell_env/进程清理/dispatch 调度器 + Codex + ACP（Antigravity/Grok）适配器与桩进程单测（`A01`、`A03`、`A04`） |
| T02 | T20 | [T02-claude-terminal-and-setup.md](../task/20261228-rust-agent-runtimes/T02-claude-terminal-and-setup.md) | 无 | `conflua-runtimes` Claude Code 适配器 + 内存终端活动流 `TerminalHub` + `agent_setup` 安装检测与单测（`A01`–`A04`） |
| T03 | T22 | [T03-runtimes-http-wiring-and-e2e.md](../task/20261228-rust-agent-runtimes/T03-runtimes-http-wiring-and-e2e.md) | `T01`、`T02` | `conflua-runtimes` 聚合导出并挂载 `RuntimeAdapterPort`、`/api/terminal/*` WS/SSE、`/api/agent-setup/*`、后台投递循环、修复并发 `seq` 竞态与黑盒对拍测试（`A01`–`A04`） |
| T04 | T24 | [T04-agent-runtimes-acceptance.md](../task/20261228-rust-agent-runtimes/T04-agent-runtimes-acceptance.md) | `T01`–`T03` | 独立 diff 审查、全仓门禁、桩进程与终端/安装黑盒实测，落盘 `docs/verification/20261228-rust-agent-runtimes.md`（`A01`–`A04`） |

## Checks and review / 检查与审查记录

- 必跑门禁：`make check`、`cargo test --workspace --locked`、`cargo build --release -p conflua-server -p conflua-cli --locked`、双端 `pytest tests/contract -v`、`git diff --check`。
