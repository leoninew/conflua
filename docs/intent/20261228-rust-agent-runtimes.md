# Intent / 意图：rust-agent-runtimes

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase I — 分界线之前（Stage 4：100% 业务复刻 — 四大 Agent 运行时、投递调度与终端活动流）**。前置依赖：[20261228-rust-core-server.md](20261228-rust-core-server.md)（可与 Stage 3 并行）。
- **背景**：Agent 协作内核包含四大外部 CLI 适配器（`codex` 4,340 行、`acp` 2,571 行、`claude` 1,795 行、`antigravity` 476 行、`grok` 215 行）、运行时基座（1,289 行）、消息投递与并发队列（`dispatch` 565 行 + `application/delivery` 690 行）、只读终端活动流（`terminal` 1,512 行，内存环形缓冲 + ANSI + MCP 摘要）与 Agent 一键检测/安装（`agent_setup` 2,109 行）。
- **目标**：在 `crates/conflua-runtimes` 中 100% 对等复刻四大 Agent 运行时接入、队列/打断/恢复/模型枚举、只读活动流与安装检测能力，确保真实多 Agent 协作回合与 Python 版行为完全一致。

## Scope / 范围

- **纳入本轮范围**：
  1. **投递调度、并发锁与插件同步**：完整复刻 `infrastructure/dispatch/`（投递队列、并发度控制、presence 心跳、dispatch 锁与断线恢复）以及插件/skills 同步逻辑；
  2. **Codex 与 ACP（Antigravity / Grok）适配器**：完整复刻 Codex app-server/JSON-RPC 生命周期、队列/steer、模型列表、配置与 MCP 注入，以及 ACP 协议与 Antigravity/Grok 会话管理；
  3. **Claude Code 适配器**：完整复刻原生 Claude CLI 生命周期、session resume、interrupt、配置目录与 MCP 注册；
  4. **只读终端活动流与一键安装检测**：完整复刻 `infrastructure/terminal/`（内存环形缓冲、ANSI 规范化、MCP 工具调用摘要与 WebSocket/SSE 订阅）与 `agent_setup`（检测/安装/回调通知），以及跨平台子进程树清理与 `PATH`/shell 环境解析。
- **明确不纳入范围**：
  - 借机重设计 Agent 适配抽象、简化队列语义或删除任何一家已支持 Agent；
  - 变更前端活动流/终端事件格式（架构抽象提炼与去重留待 Phase II Stage 7）。

## Acceptance criteria / 验收标准

- **A01（四大运行时真实协作回合通过）**：Codex、Antigravity、Claude Code、Grok Build 的会话创建、消息投递、队列/打断、回复回流、恢复（resume）、关闭与模型枚举在 macOS 与 Windows 上 100% 对等通过。
- **A02（活动流与终端缓冲对等）**：`terminal` 环形缓冲容量限制、ANSI 输出、MCP 调用摘要与实时流推送和现有前端无缝兼容，无丢帧与内存泄漏。
- **A03（安装检测与子进程治理）**：`agent_setup` 环境探测/安装流程与 Python 版一致；会话中断或服务退出时无残留孤儿 Agent 子进程（macOS 进程组 / Windows Job Object 或进程树终止）。
- **A04（动态协议健壮性）**：针对外部 CLI 畸形 JSON、超时、异常退出与未知字段的容错单测全绿。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 4 条子任务：`T01` 投递调度/锁/插件同步与运行时基座、`T02` Codex 与 ACP（Antigravity/Grok）适配器、`T03` Claude 适配器 + 终端活动流 + `agent_setup`、`T04` 四大运行时端到端对等验收。

## Questions and decisions / 未决问题与决定

- **D01（动态协议边界用渐进强类型）**：对外部 CLI JSON-RPC / JSON Lines 输入输出采用 `serde_json::Value` 接住未知扩展字段 + 关键契约强类型结构体，防止外部 CLI 小版本升级导致反序列化崩溃。
- **Q01（Windows/macOS Shell PATH 探测）**：复刻现有 `bootstrap/shell_env.py` 与 `runtimes/hosted.py` 的登录 Shell `PATH` 继承逻辑，避免双击桌面图标启动时找不到 `codex`/`claude`/`node`。

## Risks and review / 风险与审查记录

- **风险**：四家外部 Agent CLI 自身迭代迅速，且 Windows 下 `.cmd`/`.exe`/路径空格/编码（UTF-8 vs GBK）陷阱较多；需在 Windows 与 macOS 双平台用桩进程 + 真实 CLI 联合验证。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
