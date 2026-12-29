# Intent / 意图：host-terminal-env-isolation

最后修改时间: 2026-12-29 11:28:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **背景与痛点**：
  - 在 Orca 终端页签中通过 `make desktop-restart`、`make desktop`、`make webapi` 或直接执行 `conflua.exe` 启动 Conflua 后，Conflua 进程树会原样继承该 Orca 终端注入的全部 `ORCA_*` 环境变量（核心包括 `ORCA_PANE_KEY`、`ORCA_AGENT_PANE`、`ORCA_TAB_ID`、`ORCA_TERMINAL_HANDLE`、`ORCA_WORKTREE_ID`、`ORCA_WORKSPACE_ID`、`ORCA_AGENT_HOOK_ENDPOINT`、`ORCA_AGENT_HOOK_PORT`、`ORCA_AGENT_HOOK_TOKEN` 及 `TERM_PROGRAM=Orca`）。
  - 现有三处启动链路均未清理这些宿主终端环境变量：
    1. `scripts/desktop_restart.py` 的 `launch_desktop_app()` 启动独立 `conflua.exe` 时未传净化后的 `env`（并连带透传 `MAKE_TERMOUT` / `MAKE_TERMERR`）；
    2. `desktop/src/sidecar.rs` 的 `SidecarHandle::spawn()` 启动 `conflua-cli` sidecar 时仅移除 3 个 `CONFLUA_*` 壳变量；
    3. `src/conflua/infrastructure/runtimes/network.py` 的 `child_environment()` 直接 `{**os.environ, **overrides}`（且 `overrides` 为空时返回 `None` 原样继承），把 `ORCA_*` 透传给全部托管 Agent 子进程（Antigravity / Claude Code / Grok Build / Codex）。
  - Orca 在用户全局配置中为各 Agent 安装了生命周期 Hook（`~/.gemini/config/hooks.json`、`~/.claude/settings.json`、`~/.codex/hooks.json` 等，脚本位于 `~/.orca/agent-hooks/`），这些 Hook 以 `ORCA_PANE_KEY`（及 Claude 回退的 `ORCA_AGENT_PANE`）作为是否上报状态的唯一开关，并通过 `ORCA_AGENT_HOOK_ENDPOINT` 动态刷新 Orca 最新端口与 Token。
  - 由于 Conflua 是单实例多聊天室宿主，所有房间/项目的 Agent 子进程都继承了**同一个泄露的 `ORCA_PANE_KEY`**。结果一旦用户在当初启动过 Conflua 的 Orca 页签中继续运行 `make web` 或其他构建命令，Conflua 托管的**任意项目、任意聊天室**会话只要触发思考、工具调用或结束轮次，就会把自身图标、会话标题与运行状态覆盖写入该 Orca 终端页签（现场复现中，Conflua 仓库终端页签 `tab=a50ac263-...` 被 `RDC_MKS_AID` 房间的 `Appship Deployment SQL Error Analysis`、`定位 SQL 下发与数据库连接逻辑` 与 `Conflua` 房间的当前会话轮流顶掉标题栏与动态）。
- **目标**：
  1. **阻断宿主终端 Hook 环境变量泄露（纵深防御）**：从重启脚本、Tauri 桌面壳 sidecar 启动、到后端所有 Agent 运行时与本地子进程入口三层统一剥离宿主 Orca 终端会话环境变量（所有大小写不敏感的 `ORCA_*` 前缀变量，以及 `TERM_PROGRAM` 为 `orca` 时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`；重启脚本同时剥离 `MAKE_TERMOUT` / `MAKE_TERMERR`）。
  2. **跨项目、全运行时彻底隔离**：无论 Conflua 通过桌面打包、开发态 `make desktop` / `make desktop-restart` 还是独立 `make webapi` 从 Orca 终端拉起，Antigravity、Claude Code、Grok Build、Codex（含共享 daemon 启停、版本探测、插件同步、登录终端、外部终端/编辑器及自更新重启）均不再携带宿主 Orca 页签标识，彻底消除开发服务器或普通 Orca 终端被跨项目会话劫持标题与动态的问题。
  3. **保留正常工具链与 CLI 能力**：净化逻辑不得破坏 `PATH`、代理配置（`HTTPS_PROXY` / `https_proxy` 等）、Conflua 业务变量（`CONFLUA_*`）或用户在 Agent 中按需手动调用 `orca` CLI 的能力。

## Scope / 范围

- **纳入本轮范围**：
  1. **后端运行时与本地子进程环境净化（`src/conflua/` + `tests/unit/`）**：
     - `src/conflua/infrastructure/runtimes/network.py`：提供统一的宿主终端环境变量净化函数并升级 `child_environment()`，无论 `overrides` 是否为空均返回净化后的环境字典；
     - 对齐所有受影响调用点：
       - `src/conflua/infrastructure/claude/driver.py`（`_key()` 缓存哈希与净化环境保持一致）；
       - `src/conflua/infrastructure/agent_setup/locator.py`（`probe_agent_version` 对全部 4 个运行时统一走净化环境）；
       - `src/conflua/infrastructure/agent_setup/runner.py`（`build_install_env`、`build_proxy_env` 剥离宿主终端变量，防止安装的脚本或登录终端继承 `ORCA_*`）；
       - `src/conflua/bootstrap/shell_env.py`（macOS 登录 shell 环境变量水合忽略 `ORCA_` 前缀）；
       - `src/conflua/bootstrap/desktop/host/update/installer.py`（`_sanitized_updater_env` 剥离 `ORCA_*` 与 Orca `TERM_PROGRAM*`，避免自更新重启继续传递残留变量）；
       - `src/conflua/bootstrap/desktop/host/shell_actions.py`（`open_in_terminal`、`open_in_editor` 使用净化环境，避免在 `make webapi` 等无 Tauri 壳模式下新开终端/编辑器继承 `ORCA_*`）；
     - 补充并更新对应 Python 单元测试。
  2. **Tauri 桌面壳与开发重启脚本防御（`desktop/` + `scripts/` + `tests/unit/packaging/`）**：
     - `desktop/src/sidecar.rs`：`SidecarHandle::spawn()` 启动 sidecar 前移除所有 `ORCA_*`（ASCII 大小写不敏感）以及当 `TERM_PROGRAM` 为 `orca` 时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`，补充 Rust 单元测试；
     - `scripts/desktop_restart.py`：`launch_desktop_app()` 启动独立桌面应用时显式传入剥离 `ORCA_*`、`MAKE_TERMOUT`、`MAKE_TERMERR` 与 Orca `TERM_PROGRAM*` 后的环境字典，补充 `tests/unit/packaging/test_desktop_restart.py` 单元测试。
- **明确不纳入本轮范围**：
  - 不修改用户本机的 Orca 应用配置、全局 Agent Hook 脚本（`~/.orca/agent-hooks/`、`~/.gemini/config/hooks.json`、`~/.claude/settings.json`、`~/.codex/hooks.json`）；
  - 不修改前端 `web/`、移动端 `mobile/`、`gate/` 及数据库 Schema；
  - 不修改 `PATH` 自身内容（保留系统与工具链路径，不阻断 Agent 手动执行 `orca` CLI）；
  - 未经用户明确授权不执行 `git commit` / `git push` 或重建发布包。

## Acceptance criteria / 验收标准

- **A01（后端 `child_environment` 净化契约）**：
  - `child_environment(None)`、`child_environment({})` 与 `child_environment(overrides)` 均返回净化后的 `dict[str, str]`（不再返回 `None` 导致原样继承）；
  - 当进程环境存在 `ORCA_PANE_KEY`、`ORCA_AGENT_PANE`、`ORCA_TAB_ID`、`ORCA_AGENT_HOOK_ENDPOINT` 及大小写混合的 `orca_*` 变量时，返回字典中全部移除；
  - 当 `TERM_PROGRAM` 为 `Orca`（大小写不敏感）时，同时移除 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`；当 `TERM_PROGRAM` 为非 Orca 值（如 `WezTerm`、`vscode`）时保持原样保留；
  - 正常环境变量（如 `PATH`、`HOME`/`USERPROFILE`、`CONFLUA_*`）与 `overrides`（如 `HTTPS_PROXY`、`AGY_CLI_DISABLE_AUTO_UPDATE`、`CONFLUA_SESSION_ID`）完整保留且生效。
- **A02（后端全运行时与本地动作覆盖）**：
  - Antigravity（`acp/rpc.py`、`antigravity/dialect.py`）、Claude Code（`claude/protocol.py`、`claude/driver.py`）、Grok Build（`acp/rpc.py`、`grok/driver.py`）、Codex（`codex/rpc.py` 含 `start_codex_daemon` / `restart_codex_daemon` / `_ProxyTransport`）、插件同步（`plugin_sync.py`）、版本探测与安装/登录终端（`agent_setup/locator.py`、`agent_setup/runner.py`）、macOS shell 环境水合（`shell_env.py`）、桌面更新器（`update/installer.py`）与桌面终端/编辑器动作（`shell_actions.py`）均不再向子进程透传 `ORCA_*` 与 Orca `TERM_PROGRAM*`；
  - `ClaudeRuntimeAdapter._key()` 仅基于净化后的环境计算缓存键，不因 `ORCA_*` 差异触发无效重建。
- **A03（Tauri 桌面壳 sidecar 环境隔离）**：
  - `desktop/src/sidecar.rs` 在构造 sidecar `Command` 时移除所有 ASCII 大小写不敏感的 `ORCA_*` 变量以及当 `TERM_PROGRAM == "orca"` 时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`，同时保留 `PATH` 与非宿主业务变量，并具备可自动运行的 Rust 单元测试验证。
- **A04（`desktop_restart.py` 启动环境隔离）**：
  - `scripts/desktop_restart.py` 的 `launch_desktop_app()` 在 Windows 与 macOS 启动独立桌面进程时均使用净化后的环境字典，剥离 `ORCA_*`、`MAKE_TERMOUT`、`MAKE_TERMERR` 以及 Orca `TERM_PROGRAM*`，同时保留 `PATH` 等必要变量，并在 `tests/unit/packaging/test_desktop_restart.py` 中有对应单元测试覆盖。
- **A05（质量门禁与零回归验证）**：
  - 受影响模块质量门禁全部通过：`uv run --locked --no-sync mypy src tests scripts/desktop_restart.py`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`、`cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`、`git diff --check`；
  - 产出独立验收报告 `docs/verification/20261229-host-terminal-env-isolation.md` 逐条核对 `A01`–`A05`。

## Workload and decomposition / 工作量与拆分

- 本次变更横跨 **Python 后端（`src/conflua/`）** 与 **Tauri Rust 桌面壳 + 启动脚本（`desktop/`、`scripts/`）** 两条独立技术栈，可写文件边界零重叠，拆分为 3 个子任务：
  - `T01`（后端运行时与本地动作环境隔离）：`src/conflua/` 下环境净化公共工具及所有调用点改造 + Python 单元测试；
  - `T02`（Tauri 桌面壳与重启脚本环境隔离）：`desktop/src/sidecar.rs` + `scripts/desktop_restart.py` 改造 + Rust/脚本单元测试；
  - `T03`（独立验收审查与门禁闭环）：依赖 `T01`、`T02` 完成后核对真实 diff、实跑全量 Python/Rust 门禁并产出验收报告。

## Questions and decisions / 未决问题与决定

- **D01（剥离策略）**：按前缀大小写不敏感剥离全部 `ORCA_*`，并在 `TERM_PROGRAM` 为 `orca`（大小写不敏感）时同步剥离 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`；**不修改 `PATH`**，确保 Agent 如需按需调用 `orca` CLI 仍可正常连接本地 Orca 运行时，但绝不伪装为某个 Orca 终端页签内运行的 Agent。
- **D02（是否剥离非 Orca 宿主终端变量）**：本轮聚焦已证实的 `ORCA_*`、`TERM_PROGRAM=Orca` 以及 `desktop_restart.py` 中的 `MAKE_TERMOUT` / `MAKE_TERMERR`，不做无依据的泛化清理，避免误伤常规终端配色（`COLORTERM`）或用户显式配置的环境。
- **D03（授权与分工，已确认，`seq:5`）**：用户批准当前意图与拆分方案并授权按 Lead 模式推进：由 `产品` 主责统筹，拉起 `antigravity + gemini-4-neon`（`high`）角色并行负责 `T01`（`后端开发`）与 `T02`（`桌面开发`），交付后拉起独立 `antigravity + gemini-4-neon`（`high`）角色负责 `T03`（`验收审查`）。

## Risks and review / 风险与审查记录

- **风险与缓解**：
  1. **已有测试依赖 `child_environment(None)` 返回 `None`**：已前置扫描 `tests/unit/`，未发现断言 `child_environment(...) is None` 的用例；实现时仍需运行全量 `pytest tests/unit` 核实无回归。
  2. **分层架构约束（`test_layering.py`）**：需核对 `bootstrap/desktop/host/` 与 `infrastructure/` 之间的依赖方向，避免为复用净化 helper 引入反向分层依赖（若存在分层限制，可在公共底座或各层保持独立轻量的常量/过滤函数并由单测验证一致）。
  3. **当前已运行的 Conflua 进程**：代码修复后需重启当前从 Orca 终端拉起的 Conflua 实例（并通过新构建或外部启动生效），原有已泄漏到运行中进程的环境变量才会彻底清除。
- **授权来源**：频道 `0SP25ADVG0BPD`（`1229 收尾`）`seq:1`（问题分析请求）、`seq:3`（`/conflua:flow 记录和拆分任务`）、`seq:5`（`/conflua:lead 按须拉起成员 agy+neon 进行开发和验收`）。
