# Intent / 意图：rust-cli-and-mcp

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase I — 分界线之前（Stage 1：100% 业务复刻 — CLI、stdio MCP 与离线工具）**。前置依赖：[20261228-rust-backend-foundation-poc.md](20261228-rust-backend-foundation-poc.md)。
- **背景**：Agent 协作过程中高频调用 `conflua` CLI 与 `conflua mcp`（55 个工具），当前 Python PyInstaller 每次冷启耗时 `183–547 ms`、RSS `~79 MiB`。该层本身仅通过 HTTP 客户端与现有服务端通信，外加少量本地离线命令，是最适合率先独立复刻并立刻拿到体验红利的边界。
- **目标**：在 `crates/conflua-cli` 中 100% 对等复刻现有 `conflua` CLI 命令树、55 个 stdio MCP 工具及离线命令（`migrate`、`worktree`、本地诊断），直连现有 Python 服务端即可独立验收并率先释放 `< 15 ms` 冷启收益。

## Scope / 范围

- **纳入本轮范围**：
  1. **完整 CLI 命令树（`clap`）**：100% 对等复刻 `src/conflua/interfaces/cli.py` 与 `interfaces/cmds/` 全部子命令、选项、退出码、`--output json` / 人类可读输出、以及环境变量/超时契约；
  2. **完整 stdio MCP 服务端（55 工具）**：100% 对等复刻 `src/conflua/interfaces/mcp.py` 的工具名、JSON Schema 参数定义、描述、返回结构、错误码映射及 `stdout` 纯净度（日志严格走 `stderr`）；
  3. **离线与本地工具命令**：完整复刻 `migrate`（SQLite/PostgreSQL SQL-first 迁移与 `alembic_version` 兼容）、`worktree` 本地管理及 `codex_local`/`agy_local` 本地诊断命令；
  4. **直连现有 Python 服务端的对拍验收**：使用黑盒对比测试，确保同一条 CLI/MCP 请求在 Python 与 Rust 两个 CLI 下行为 100% 一致。
- **明确不纳入范围**：
  - 服务端 HTTP/SSE 实现（Stage 2）、远程访问（Stage 3）与 Agent 运行时（Stage 4）；
  - 精简 CLI 命令、修改 MCP 工具 Schema 或删除 Python CLI（任何减法与形态收口严格延后至 Phase II）。

## Acceptance criteria / 验收标准

- **A01（CLI 命令与输出 100% 对等）**：所有子命令的帮助树、参数校验、JSON/文本输出、错误退出码与环境变量解析与现有 Python CLI 100% 一致。
- **A02（55 个 stdio MCP 工具全量契约通过）**：MCP `initialize`、`tools/list`（工具名与输入 Schema 逐一比对）与全部 55 个工具的 `tools/call` 直连现有 Python 服务端黑盒测试全绿，`stdout` 零非协议杂音。
- **A03（离线命令与数据库兼容）**：Rust 版 `migrate` 对存量 SQLite 与 PostgreSQL 数据库执行升级/幂等检查结果与 Python Alembic 100% 一致；`worktree` 与本地诊断命令在 macOS 与 Windows 实测通过。
- **A04（冷启与体积达标）**：独立 `conflua-cli` 二进制在 macOS arm64 与 Windows x64 上 `--version` 与 stdio MCP 握手耗时均 `< 20 ms`、单二进制体积可控，且 Windows 保持 Console 子系统（PE subsystem = 3）。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 4 条子任务：`T01` CLI 命令树与 HTTP 客户端、`T02` 55 工具 stdio MCP 服务端、`T03` 离线 `migrate`/`worktree`/本地诊断、`T04` 直连 Python 服务端的全量对拍验收。

## Questions and decisions / 未决问题与决定

- **D01（严格 100% 复刻红线）**：本阶段禁止重命名、合并或裁剪任何既有 CLI 子命令与 MCP 工具参数。
- **Q01（是否允许在 Stage 1 结束后先以可选开关尝鲜）**：在 Stage 5 正式切流前，本地开发与 `make install` 是否提供可选 Rust CLI 切换入口以便提前在日常协作中实测。

## Risks and review / 风险与审查记录

- **风险**：MCP 55 个工具的 JSON Schema 细节（可空字段、默认值、enum 大小写、错误提示结构）若与现有 Agent 客户端预期有细微偏差会导致调用失败，必须以自动化 Schema Diff 校验防漂移。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
