# 计划｜Claude Code 接入

最后修改时间: 2026-12-02 14:33:00

## 审查状态

Accepted（方案修订 2；2026-12-02 频道 `seq: 7` 用户授权按 Lead 思路推进实现，同步接受本计划覆盖的 T01–T04 方案）。意图与验收见 [Claude Code 接入](../intent/20261202-claude-code-integration.md)。

## 意图依据

- 意图文档：[docs/intent/20261202-claude-code-integration.md](../intent/20261202-claude-code-integration.md)（Draft）。
- 验收覆盖：`A01`–`A05`。
- 前置协议实测证据：[T01-stream-json-contract.md](../task/20261202-claude-code-integration/T01-stream-json-contract.md)（已基于 Windows `Claude Code 2.1.334` + `group/ds` 完成 6 轮实机探测）。

## 技术设计与决策

### 1. 运行时标识、命令解析与权限映射

- 运行时 ID 为 `"claude"`（与现有 `plugin_sync.py` 宿主名一致），纳入 `AgentRuntime` 与 `AGENT_RUNTIMES`。
- 可执行文件解析复用与 `plugin_sync.py` 一致的 Windows 规则：当配置为 `.cmd`/`.ps1`（如 npm / vfox 包装脚本）时优先解析同目录 `node_modules/@anthropic-ai/claude-code/bin/claude.exe`，避免 `cmd.exe` 闪窗与进程树残留；同时支持默认兜底探测 `~/.local/bin/claude`。
- 托管会话基础命令参数：
  - `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompts none --system-prompt-snapshot off`
  - 注入协作指令：`--append-system-prompt <CONFLUA_SYSTEM_PROMPT_APPEND>`（配合 `--system-prompt-snapshot off`，确保恢复已有非 Conflua 会话时协作指令也实时生效）。
  - 注入动态 MCP：`--mcp-config <inline-or-temp-json>`（定义 `conflua` stdio MCP，带 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL`），并同时在子进程环境变量注入 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL`。
  - 权限映射与全 Agent 默认放行对齐（经 T01 Probe 5/6 实证 + 频道 `seq: 5` 决定）：
    - `full-access`（**默认**）：`--permission-mode bypassPermissions`
    - `accept-edits`：`--permission-mode acceptEdits --allowedTools mcp__conflua__*`（放行文件编辑与 `conflua` MCP，拒绝未授权 Bash）
    - `default`：`--permission-mode dontAsk --allowedTools mcp__conflua__*`（拒绝本地写文件与 Bash，但放行 `conflua` MCP 读写与回帖）
    - 同步对齐既有 Grok Build 的默认权限：`DEFAULT_GROK_PERMISSION`、`GrokRuntimeConfig.permission` 与 Web `preferences` 默认值均由 `"default"` 调整为 `"full-access"`（仅影响未显式配置偏好时的默认值，不覆盖用户已保存设置），并将 Web `runtimeRegistry.ts` 中 Grok 选项顺序调整为 `full-access` 在前，使 4 个运行时默认策略与展示顺序完全一致。
  - 明确不暴露 `plan` 档位（实测 `plan` 即使加 `--allowedTools mcp__conflua__*` 仍会拦截 `mcp__conflua__message_publish`）。

### 2. 双向 `stream-json` 传输层与防死锁设计

- 独立新增 `src/conflua/infrastructure/claude/`（不侵入 `infrastructure/acp/`）：
  - `errors.py`：`ClaudeConfigurationError`、`ClaudeDisconnectedError`、`ClaudeRejectedError`。
  - `protocol.py`：`ClaudeStreamClient`（NDJSON 读写线程、请求/响应匹配 `control_request`/`control_response`、stdout 持续排空、锁外写入 stdin 复刻 Grok T05 防 Windows 管道互锁约束）。
  - `sessions_store.py`：扫描 `projectsDirectory`（来自 `claude auth status` 缓存或 `~/.claude/projects`）下的 `<uuid>.jsonl`，跳过 `subagents/` 与 `isSidechain=true`，轻量解析 `cwd`、`custom-title`/`agent-name` 或首条有效 user 文本作为会话名称，使用 `normalize_workspace_identity` 按工作目录过滤。
  - `session.py`：`ManagedClaudeSession`（封装 `initialize` 握手、自动检测并调用 `mcp_toggle("plugin:conflua:conflua", enabled=False)` 消除重复插件 MCP、活跃轮次状态机、`set_model` + `apply_flag_settings({"effortLevel": ...})`、`interrupt`、只读终端事件分发）。
  - `driver.py`：`ClaudeRuntimeAdapter`（实现全部 16 项 `AgentRuntimeAdapter` 方法、`active_worker_session_ids()`、`set_activity_callback()`、`set_terminal_event_callback()`、按 `(command, env)` 为键的模型缓存）。
  - `terminal.py`：`ClaudeAnsiFormatter`（将 `stream_event` 的文本/thinking 增量、`assistant` 工具调用、`result` 结束态格式化为 ANSI 字节流写入 `SessionTerminalHub`，复用 `infrastructure/terminal/ansi.py`）。

### 3. 空会话、恢复、忙碌投递与模型/认证探测

- **空会话与恢复判定**：新建会话预分配 UUID4，以 `--session-id <uuid>` 启动托管 worker 并完成 `initialize`（不发送无意义的首轮 LLM 请求）；磁盘存在 `<uuid>.jsonl` 时使用 `--resume <uuid>` 启动，不存在时使用 `--session-id <uuid>` 启动（避免实测中 `--resume <未落盘UUID>` 返回 `No conversation found` 或 `--session-id <已落盘UUID>` 返回 `already in use`）。
- **会话名称**：支持在新建或打开时读取 `custom-title` / 首条用户消息；`rename_session` 本轮沿用 `SessionRenameUnsupportedError`（与 Antigravity / Grok 一致，待后续按需评估 JSONL 追加 `custom-title`）。
- **忙碌投递策略**：尽管实测 Claude CLI 在连续写入两条 `user` 帧时会顺序输出两次 `result`，但为确保 Conflua 队列可见性、取消边界与跨运行时一致性，本轮采用保守串行策略——轮次活跃或发送占位期间返回 `SubmissionDeferredError`，由 Conflua 在当前轮次结束后投递；发送已进入 stdin 后断线维持 `SubmissionUnknownError`。
- **模型枚举与认证分类**：
  - 优先复用活跃 worker 的 `initialize` 响应 `models`（解析 `value`/`resolvedModel`/`displayName`/`description`/`supportedEffortLevels`），无活跃 worker 时先检查短进程 `initialize`（结合 `account.tokenSource == "none"` 或 `claude auth status` `loggedIn == false` 精确识别未登录，抛出 `SessionUnavailableError(..., code="session_model_unavailable", recovery="check_claude_login")`；启动失败/缺文件/无权限抛出 `recovery="check_claude_cli"`）。
  - 对非内置自定义模型（如 `group/ds`、`group/ds[1m]`、`group/gpt-6.1`）不做前缀过滤，完整保留 `initialize.models` 返回项。
  - 模型缓存键包含 `(command, env)`，并在 `list_skills` / `list_mcp_servers` 中直接利用 `initialize.commands` 与 `mcp_status` / `system/init.mcp_servers` 数据。

### 4. 终端服务泛化与插件同步补齐

- 在 `src/conflua/application/runtimes/ports.py` 新增 `@runtime_checkable` 协议 `TerminalEventSupport`（`set_terminal_event_callback(...)`），`bootstrap/dependencies.py` 的 `create_terminal_service` 改按运行时映射注册对应的 formatter（ACP 用 `AcpAnsiFormatter`，Claude 用 `ClaudeAnsiFormatter`）。
- `src/conflua/bootstrap/plugin_sync.py` 将 `claude()` 由硬编码 `("claude", "")` 改为读取 `config.claude_config()` 的可执行路径与 `https_proxy`。
- 数据库零迁移：SQLite 与 PostgreSQL 现有 `sessions.runtime` 约束已兼容 `"claude"`。

### 5. 与现有 Agent 实现的异同对照

| 维度 | Codex | Antigravity | Grok Build | Claude Code（本方案） |
| --- | --- | --- | --- | --- |
| **进程与拓扑** | 共享 daemon（WebSocket 长连，多会话复用） | 每活跃会话一个托管子进程（stdio） | 每活跃会话一个托管子进程（stdio） | 每活跃会话一个托管子进程（stdio） |
| **通信协议** | Codex 私有 JSON-RPC（含 `ExternalQueueSupport`） | 标准 ACP JSON-RPC（`AcpRuntimeAdapter` + `AntigravityDialect`） | 标准 ACP JSON-RPC（`AcpRuntimeAdapter` + `GrokDialect`） | 独立双向 NDJSON `stream-json` + `control_request`（`infrastructure/claude/`） |
| **默认权限策略** | `full-access`（`never` + `danger-full-access`） | `full-access`（`--dangerously-skip-permissions`） | `full-access`（本次对齐，`--always-approve`） | `full-access`（`--permission-mode bypassPermissions`） |
| **非交互权限防挂死** | `approval_policy` 控制 | ACP `session/request_permission` 回调统一拒绝 | ACP `session/request_permission` 回调统一拒绝 | `--permission-prompts none`；非放行档位加 `--allowedTools mcp__conflua__*` 保回帖 |
| **会话发现** | daemon RPC `thread/list` | 短进程 ACP `session/list` | 短进程 ACP `session/list` | 扫描本地 `~/.claude/projects/<encoded-cwd>/<uuid>.jsonl`（无 CLI RPC） |
| **新建与空会话恢复** | daemon `thread/start` | `session/new → close → resume` | `session/new → close → resume` | 预分配 UUID4；未落盘用 `--session-id`，已落盘用 `--resume` |
| **会话重命名** | 支持（daemon RPC） | 不支持（只读） | 不支持（只读） | 本轮不支持（只读，后续可按需支持 JSONL `custom-title`） |
| **模型与推理发现** | daemon `model/list` | 活跃 worker / `agy models` 文本解析 | 活跃 worker / `grok models` 文本解析 | 活跃 worker 或短进程 `initialize` JSON（含 `supportedEffortLevels`） |
| **动态切模型/推理** | daemon RPC | `session/set_config_option`（`thought_level`）/`set_model` | `session/set_config_option`（`reasoning_effort`） | `control_request`：`set_model` + `apply_flag_settings(effortLevel)` |
| **未认证检测** | daemon 不可用/RPC 错误 | CLI 失败 | `grok models` stderr 正则 + `session/new -32000` | 结构化检测：`initialize.account.tokenSource == "none"` / `claude auth status` |
| **协作 Prompt 与 MCP 注入** | 共享 daemon + 插件配置 | `session/resume` 注入 MCP + `_meta.antigravity.systemPrompt` | `session/resume` 注入 MCP + `_meta.rules` + 提示前缀 | `--append-system-prompt` + `--system-prompt-snapshot off` + `--mcp-config` + `mcp_toggle` 禁用重复 `plugin:conflua:conflua` |
| **忙碌投递语义** | 外部队列排队 / steering | 轮次内追加（`allow_busy_prompt=True`） | 保守延后（`SubmissionDeferredError`，轮次结束后串行投递） | 保守延后（`SubmissionDeferredError`，轮次结束后串行投递） |
| **技能与 MCP 目录** | 均支持 | `list_skills`（ACP 命令）；`list_mcp_servers` 为空 | `list_skills`（ACP 命令）；`list_mcp_servers` 为空 | 均支持（`initialize.commands` + `mcp_status` / `system/init.mcp_servers`） |
| **只读终端流** | `CodexTerminalBridge` | `AcpAnsiFormatter` | `AcpAnsiFormatter` | `ClaudeAnsiFormatter`（经 `TerminalEventSupport` 统一接入 `SessionTerminalHub`） |
| **插件同步与代理** | 读配置路径与 `HTTPS_PROXY` | 读配置路径与 `HTTPS_PROXY` | 读配置路径与 `HTTPS_PROXY` | 补齐读取 `claude_config()` 路径与 `HTTPS_PROXY`（复用已有 `.claude-plugin/` 与 `.cmd → claude.exe` 解析） |

## 实施步骤

1. **T01**（`架构`，已完成实机探测，待随本计划一并确认）：固化 `Claude Code 2.1.334` 实机协议契约与约束记录。
2. **T02**（待授权分配）：实现 `infrastructure/claude/` 全栈、领域/配置/偏好/成员状态文案/`plugin_sync`/`dependencies`/`http` 接线及后端单元与协议替身测试（含 stdio 管道互锁回归）。
3. **T03**（待 T02 接受后实施）：接通 CLI、MCP、HTTP 错误恢复映射、Web `runtimeRegistry` / 图标 / 偏好 / i18n、帮助文档与 `SKILL.md` 及前后端入口测试。
4. **T04**（待 T02、T03 全部接受后实施）：四运行时共存集成测试、全仓质量门禁（`make check`、`make test`、前端检查）与 Windows 真实 `Claude Code 2.1.334`（模型 `group/ds`）端到端回帖、打断、切模型与服务重启恢复验收。

## 子任务与协调

- 方案修订：2（Accepted）。权威协调根：`D:/SourceCodes/mywork/conflua`。主责：`架构（0SDD6ZB5W01X7）`。当前实施基线：`fcdf580`（`develop`）。
- 阶段授权：频道 `seq: 3` 授权完成实机测试与 SpecFlow 记录；`seq: 5` 确认路线 A 与全 Agent 默认 `full-access` 策略；`seq: 7` 授权按 Lead 思路进入实施与验证；`seq: 9` 确认角色配置（`后端开发` codex `group/gpt-6.1 xhigh`、`前端开发` antigravity `gemini-4-hydrogen high`、`测试` 按需拉起 codex `group/gpt-6.1 high`）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [T01-stream-json-contract.md](../task/20261202-claude-code-integration/T01-stream-json-contract.md) | 无 | Windows `2.1.334` 实机协议探测记录与设计约束（A01–A03） |
| T02 | [T02-hosted-runtime.md](../task/20261202-claude-code-integration/T02-hosted-runtime.md) | T01 已接受的协议契约（方案修订 2） | 全部后端：`infrastructure/claude/*`、配置/偏好（含全 Agent 默认 `full-access` 对齐）/路由/终端泛化/插件同步、CLI/MCP/HTTP 入口与后端单测（A01–A04 后端） |
| T03 | [T03-user-entrypoints.md](../task/20261202-claude-code-integration/T03-user-entrypoints.md) | 无（与 T02 按已锁契约物理文件零重叠并行） | 全部前端与文档：Web UI/i18n/图标/偏好/错误映射/前端单测、`README.md`、`help/` 与 `SKILL.md`（A04 前端与文档） |
| T04 | [T04-integration.md](../task/20261202-claude-code-integration/T04-integration.md) | T02、T03 均已审查接受 | 四运行时共存集成测试、全仓门禁与真实 Claude Code 验收记录（A05） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 架构（`0SDD6ZB5W01X7`） | `T01-20261202-01` | 基线 `d858e6f`；[T01](../task/20261202-claude-code-integration/T01-stream-json-contract.md) | 已完成 6 轮 Windows `2.1.334` + `group/ds` 实机探测并随 `seq: 7` 审查接受 |
| T02 | accepted | 后端开发（`0SDDQ56PG03Y6`） | `T02-20261202-be-01` | 基线 `fcdf580` + 工作区 `src/conflua/**`、`tests/unit/**` | 2026-12-02 14:08 架构审查真实 diff 并顺手补齐 3 处边界（不缓存 `loggedIn=false`、恢复会话预填 `info.model`、允许当前自定义模型切换 effort），独立复跑 ruff / mypy(328) / 737 项单测全绿，验收接受 |
| T03 | accepted | 前端开发（`0SDDQ6FAW021S`） | `T03-20261202-fe-01` | 基线 `fcdf580` + 工作区 `web/**`、`README.md`、`help/**`、`SKILL.md` | 2026-12-02 13:50 架构审查真实 diff 并独立复跑 `typecheck`/`lint`/`format`/387 项 Vitest 全部通过，验收接受 |
| T04 | accepted | 测试（`0SDDXXGR402GS`） | `T04-20261202-qa-01` | 基线 `fcdf580` + 全量工作区差异；[验证记录](../verification/20261202-claude-code-integration.md) | 2026-12-02 14:33 架构审查通过：捕获并复验 `activitySource` 公共层修复，独立复跑全仓门禁（ruff / mypy 328 文件 / pytest 743 项 / Web 387 项 / `git diff --check`）全绿，Windows `Claude Code 2.1.334` 实机全项通过 |

- 集成顺序与责任：`T02`（Python 后端独占）与 `T03`（Web 与文档独占）物理文件零重叠、并行实施；经 `架构` 核验真实 diff 与检查全部通过后拉起 `测试` 执行 `T04`。
- 分配历史：
  - `2026-12-02 12:46:02`｜`T01`｜`T01-20261202-01`｜`架构`｜依据频道 `seq: 3` 指示执行实机协议探测并编写 SpecFlow 记录（基线 `d858e6f`）。
  - `2026-12-02 13:40:00`｜`T02`｜`T02-20261202-be-01`｜`后端开发（0SDDQ56PG03Y6）`｜依据频道 `seq: 7`、`seq: 9` 授权新建 codex (`group/gpt-6.1 xhigh`) 并派发全部 Python 后端实现与单测（基线 `fcdf580`）。
  - `2026-12-02 13:40:00`｜`T03`｜`T03-20261202-fe-01`｜`前端开发（0SDDQ6FAW021S）`｜依据频道 `seq: 7`、`seq: 9` 授权新建 antigravity (`gemini-4-hydrogen high`) 并并行派发 Web UI、文档与 Skill 实现及前端单测（基线 `fcdf580`）。
  - `2026-12-02 14:09:00`｜`T04`｜`T04-20261202-qa-01`｜`测试（0SDDXXGR402GS）`｜T02、T03 均已审查接受，依据频道 `seq: 9` 按需拉起 codex (`group/gpt-6.1 high`) 并派发四运行时集成回归与真机验收。

## 检查与审查记录

- **检查入口**：
  - 后端：`uv run --locked ruff check .`、`uv run --locked ruff format --check .`、`uv run --locked mypy src tests migrations`、`uv run --locked pytest tests/unit tests/integration`（以及 `make check` / `make test`）。
  - 前端：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format:check && corepack pnpm run test`。
  - 实机验证：隔离临时数据库与频道下验证 `Claude Code 2.1.334`（模型 `group/ds`）新建/恢复、动态 `conflua` MCP 回帖、打断、切模型/推理档位、非交互权限拒绝与桌面插件同步。
- **恢复与回滚**：无数据库迁移；若需回滚，应先清理已绑定的 `claude` 会话和待投递记录，避免旧版本将未知 `sessions.runtime` 回落识别为 `codex`。
