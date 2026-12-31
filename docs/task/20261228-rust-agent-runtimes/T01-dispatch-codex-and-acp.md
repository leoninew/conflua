# Task / 子任务 T01：dispatch-codex-and-acp

最后修改时间: 2026-12-28 11:55:50

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-agent-runtimes.md](../../intent/20261228-rust-agent-runtimes.md)、[20261228-rust-agent-runtimes.md](../../plan/20261228-rust-agent-runtimes.md)（修订 1）。
- 交付目标与验收：在 `crates/conflua-runtimes/src/` 实现运行时公共基座、登录 Shell `PATH` 继承、跨平台子进程树清理、插件同步、`dispatch/` 并发投递调度器、Codex 适配器与 ACP（Antigravity/Grok）适配器及桩进程单测，满足 `A01`、`A03`、`A04`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `crates/conflua-runtimes/src/{traits.rs,shell_env.rs,process.rs,plugin_sync.rs,dispatch/**,codex/**,acp/**}`
  - 本任务文档。
  - **严禁触碰**：`crates/conflua-runtimes/src/{lib.rs,claude/**,terminal/**,agent_setup/**}`（`lib.rs` 暂由 `T01` 仅在无冲突或由 `T03` 统一聚合——注意：`T01` 与 `T02` 各自独立写模块目录，为使 `cargo test -p conflua-runtimes` 各自可测，主责将在派发前先在 `lib.rs` 声明好 `pub mod` 骨架！）、根 `Cargo.toml`、`Cargo.lock`、其他 crates。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `a700f067`）。严格限定在 `T01` 可写范围内，未触碰 `lib.rs`、`claude/**`、`terminal/**`、`agent_setup/**`、根 `Cargo.toml`、`Cargo.lock`、`src/conflua/**`；未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - `crates/conflua-runtimes/src/traits.rs`：共享运行时接口 `AgentRuntimeAdapter`、`RuntimeKind`、`SessionInfo`、`SessionStatus`、`ModelInfo`、`CapabilityRef`、`SkillOption`、`McpServerOption`、`DeliveryRequest`（含与 Python 一致的元数据 footer `render_text()`）、`DeliveryReceipt`、`InterruptResult`、`RuntimeError`、`CONFLUA_SYSTEM_PROMPT_APPEND` 与 `build_conflua_mcp_server`。
  - `crates/conflua-runtimes/src/shell_env.rs`：登录 Shell `PATH` 探测与环境合并（`__CONFLUA_ENV_START__`/`__CONFLUA_ENV_END__` 标记、`-lic`/`-lc` 回退与超时、最小系统 `PATH` 优先序与变量过滤）。
  - `crates/conflua-runtimes/src/process.rs`：跨平台进程组与子进程树清理（Unix `process_group(0)` + `killpg` `SIGTERM` -> `SIGKILL`；Windows `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` + `taskkill /T /F /PID` 接缝）、`is_process_alive`、`ManagedProcess` RAII 守卫及代理环境变量覆盖。
  - `crates/conflua-runtimes/src/plugin_sync.rs`：SemVer 解析比较、`SKILL.md` frontmatter 解析、repo/global 技能发现与去重、live 别名过滤及幂等原子目录同步 `sync_plugin_dir`。
  - `crates/conflua-runtimes/src/dispatch/{mod,lock,presence,scheduler}.rs`：`DispatchLock`（`FileDispatchLock` 排他 `.dispatch.lock`；`PostgresDispatchLock` 基于 `PostgresAdvisoryLockClient` 端口实现，保持 `conflua-runtimes` 不直接依赖 `sqlx`，留待 `T22` 接入 `conflua-storage` PG 连接）、`PresenceRunner`（周期 + 按需定向/全量刷新）、`DeliveryRunner`（`JoinSet` 有界并发、按 session 互斥、lock verify 丢失 draining、断线恢复与公平轮询）。
  - `crates/conflua-runtimes/src/codex/{mod,parsing,rpc,adapter}.rs`：Codex app-server stdio JSON-RPC 2.0 客户端与 `CodexAdapter`（`initialize`/`initialized`、`thread/list`、`thread/resume` 含 MCP 注入与权限策略、`thread/queue/add`、`turn/steer`、`turn/interrupt`、`model/list`、`skills/list`、`mcpServerStatus/list`、`config/batchWrite`；非 JSON 行/未知字段/超时容错，`-32600 thread not loaded` 自动 resume 重试）。
  - `crates/conflua-runtimes/src/acp/{mod,models,rpc,dialect,antigravity,grok,adapter}.rs`：通用 ACP JSON-RPC 2.0 客户端与 `AcpRuntimeAdapter<D: AcpDialect>`（TTL 模型缓存、`session/list`、`session/resume` 含 MCP 注入、`session/prompt`、`session/cancel`、`session/set_config_option`/`session/set_model`），以及 `AntigravityDialect`（`thought_level`、`AGY_CLI_DISABLE_AUTO_UPDATE`、权限参数映射）与 `GrokDialect`（`reasoning_effort`、`--always-approve` 注入、CLI `models` 输出与认证失败识别）。
  - 偏差说明：因 `conflua-runtimes/Cargo.toml` 未直接依赖 `sqlx` 且按边界严禁修改 `Cargo.toml`，`PostgresDispatchLock` 抽象出 `PostgresAdvisoryLockClient` 端口供 `T22` 注入。另在 `T20` 修复编译后清除了 `acp/adapter.rs` 的 `clippy::let_unit_value` 与 `codex/adapter.rs` 的 `clippy::redundant_guards`/`manual_range_patterns`。
- 检查结果：
  - `cargo fmt -p conflua-runtimes --check`：**PASS**（exit 0）。
  - `cargo clippy -p conflua-runtimes --all-targets -- -D warnings`：**PASS**（exit 0，整 crate 零告警）。
  - `cargo test -p conflua-runtimes --locked -- dispatch codex acp shell_env process plugin_sync traits`：**PASS**（`22 passed; 0 failed; 0 ignored; 8 filtered out; finished in 0.71s`）。覆盖：Codex/Antigravity/Grok 桩进程生命周期、非 JSON 行与未知字段容错、超时、`queue`/`steer`/`interrupt`、`ManagedProcess` 杀子进程树无孤儿、登录 shell 探测、并发投递调度与文件/PG 锁行为。
  - `git diff --check`：**PASS**（exit 0）。
- 风险与阻塞：
  - 在线真实 Codex/Antigravity/Grok CLI 与 PostgreSQL advisory lock 实测待 `T22`/`T24` 或对应环境补齐；
  - `T22` 需统一聚合 `traits::RuntimeKind` 与 `conflua_domain::models::AgentRuntime` 并挂载 `RuntimeAdapterPort`、`DeliveryRunner`、`PresenceRunner` 与 `PostgresAdvisoryLockClient`。
