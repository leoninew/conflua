# Verification / 验证：host-terminal-env-isolation

最后修改时间: 2026-12-29 11:48:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与范围对齐**：
  - 工作目录：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `6e6b53a6`）。
  - 对照已接受意图 [20261229-host-terminal-env-isolation.md](../intent/20261229-host-terminal-env-isolation.md)（`A01`–`A05`）与总计划 [20261229-host-terminal-env-isolation.md](../plan/20261229-host-terminal-env-isolation.md)（`C01`–`C04`），独立核对完整 `git status`（17 个已修改追踪文件 + 1 个新增单测文件 `tests/unit/infrastructure/runtimes/test_network.py` + Flow 文档）与完整 `git diff`（`+629 / -25`）。
  - 本次改动未触碰 `web/`、`mobile/`、`gate/`、数据库 Schema 或用户本机 `~/.orca/`、`~/.gemini/`、`~/.claude/`、`~/.codex/` 配置，严格控制在计划范围内。
- **子任务交付与集成核对**：
  - **`T01`（频道任务 `T2` — 后端运行时与本地动作环境隔离）**：仅修改 `src/conflua/`（7 个文件）与 `tests/unit/`（不含 `tests/unit/packaging/`，新增 1 个、更新 7 个），零越界。`tests/unit/bootstrap/test_plugin_sync.py` 与 `tests/unit/infrastructure/codex/test_processes.py` 同步适配了 `child_environment()` 不再返回 `None` 的新契约（`A01`），属于合理且必要的契约对齐。
  - **`T02`（频道任务 `T3` — Tauri 桌面壳与重启脚本环境隔离）**：仅修改 `desktop/src/sidecar.rs`、`scripts/desktop_restart.py`、`tests/unit/packaging/test_desktop_restart.py` 及 `T02` 文档，零越界。
  - **三处剥离规则一致性核对（`C01`）**：
    - `src/conflua/infrastructure/runtimes/network.py`（`sanitize_host_terminal_env` / `child_environment`）：ASCII/大小写不敏感剥离 `ORCA_*` 前缀；仅当 `TERM_PROGRAM` 去首尾空白后大小写不敏感等于 `"orca"` 时剥离 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`；保留 `PATH`、代理、`CONFLUA_*` 及非 Orca 终端变量；净化后再合并 `overrides`。
    - `desktop/src/sidecar.rs`（`is_stripped_host_terminal_env_key` / `collect_stripped_host_terminal_env_keys` / `strip_host_terminal_env` + `SidecarHandle::spawn`）：保留既有 `SHELL_ONLY_ENV_VARS` 移除，并遍历 `std::env::vars_os()` 移除全部 ASCII 大小写不敏感 `ORCA_*` 键（`key.get(..5)` 安全规避非 ASCII 字节边界 panic）及 Orca 终端下的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`；不触碰 `PATH`、代理、非前缀 `ORCA` / `MY_ORCA_FLAG` 及非 Orca `TERM_PROGRAM*`。
    - `scripts/desktop_restart.py`（`build_desktop_launch_env` + `launch_desktop_app`）：与上述规则完全一致，并按 `C01` 第 3 条额外大小写不敏感剥离 `MAKE_TERMOUT` 与 `MAKE_TERMERR`；Windows（`subprocess.Popen`）与 macOS（`subprocess.run(["/usr/bin/open", "-a", ...])`）均显式传入 `env=launch_env`。
    - **结论**：三层防线规则完全对齐，无口径漂移。
  - **全仓子进程调用点排查（`src/conflua/`、`desktop/src/`、`scripts/`）**：
    - 托管 Agent 进程：`acp/rpc.py:86`、`antigravity/dialect.py:194`、`claude/protocol.py:62`、`claude/driver.py:105`、`codex/rpc.py:159,188,261`、`grok/driver.py:113` 全部经由 `child_environment(...)`；
    - 插件同步、版本探测、安装与登录终端：`bootstrap/plugin_sync.py:124`、`agent_setup/locator.py:383` 经由 `child_environment(...)`；`agent_setup/runner.py:421,440,458,490,515,642` 经由 `build_proxy_env` / `build_install_env` → `sanitize_host_terminal_env`；
    - 桌面宿主与水合/更新：`bootstrap/shell_env.py:148` 经由 `_sanitize_probe_env` → `sanitize_host_terminal_env` 且 `_should_import_env_key` 大小写不敏感屏蔽 `ORCA_` 及 `TERM_PROGRAM*`；`update/installer.py:592,629` 经由 `_sanitized_updater_env`；`shell_actions.py:175,252,429,444` 均传入 `env=sanitize_host_terminal_env()`；`desktop/src/sidecar.rs:398` 经由 `strip_host_terminal_env`；`scripts/desktop_restart.py:369,373` 经由 `build_desktop_launch_env()`；
    - 其余子进程均为 `git`（`git/repository.py`、`git/worktrees.py`、`workspace_files/local_git.py`）、归档解压（`update/archive.py`）、`taskkill`（`agent_setup/runner.py:137`）、OS 文件管理器定位（`shell_actions.py:158,160`、`update/installer.py:645,658,661`）、macOS 原生弹窗/语言读取（`desktop/src/native_dialog.rs`、`desktop/src/messages.rs`）及构建/发布辅助脚本（`scripts/`），不涉及向托管 Agent 或外部终端/编辑器透传 `ORCA_*`。**未发现遗漏点**。
  - **审查发现（仅非阻断轻微项，0 项阻断缺陷，均已由主责收口修正并复验）**：
    - **M01（已清理）**：删除 `tests/unit/infrastructure/claude/test_runtime.py` 冗余 `original_run = subprocess.run` 与 `del original_run`。
    - **M02（已补齐）**：在 `tests/unit/infrastructure/runtimes/test_network.py` 补充 `"ORCA"`、`"MY_ORCA_VAR"` 非前缀键保留断言，使 Python / Rust / 重启脚本三端单测完全对称。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/infrastructure/runtimes/network.py` 已实现 `sanitize_host_terminal_env()` 并升级 `child_environment(overrides=None) -> dict[str, str]`（不再返回 `None`）；`tests/unit/infrastructure/runtimes/test_network.py` 7 条单测全部通过，覆盖 `None`/`{}`/`overrides`、大小写变体 `ORCA_*`、Orca/非 Orca `TERM_PROGRAM*`、`PATH` 与 `overrides` 保留。 |
| A02 | 通过 | 4 个运行时（Antigravity / Claude Code / Grok Build / Codex 含共享 daemon 启停与代理传输）、`plugin_sync.py`、`agent_setup/locator.py`、`agent_setup/runner.py`、`bootstrap/shell_env.py`、`update/installer.py`、`shell_actions.py` 全部已接入净化环境；`claude/driver.py` `_key()` 对齐 `child_environment(...)`；对应 7 个既有测试文件补充断言全部通过，且全仓子进程排查无遗漏。 |
| A03 | 通过 | `desktop/src/sidecar.rs` 在 `SidecarHandle::spawn()` 中调用 `strip_host_terminal_env(&mut cmd, std::env::vars_os())`，移除所有 ASCII 大小写不敏感 `ORCA_*` 及 Orca 终端时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`，保留 `PATH`、`CONFLUA_*`、`HTTPS_PROXY` 及非前缀键；新增 2 条 Rust 单元测试在 `cargo test --locked`（48/48）中通过。 |
| A04 | 通过 | `scripts/desktop_restart.py` 新增 `build_desktop_launch_env()` 剥离 `ORCA_*`、`MAKE_TERMOUT`、`MAKE_TERMERR` 与 Orca `TERM_PROGRAM*` 且保留 `PATH` 等必要变量，`launch_desktop_app()` 在 Windows 与 macOS 路径均显式传 `env=launch_env`；`tests/unit/packaging/test_desktop_restart.py` 新增 3 条单测全部通过（10/10）。 |
| A05 | 通过 | 独立实跑全部 6 项 Python、Rust 与 Git 质量门禁均以 exit 0 通过（含 `tests/unit/bootstrap/desktop/test_layering.py` 无违规），并产出本验收报告逐条核对 `A01`–`A05`。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests scripts/desktop_restart.py` | 通过（exit 0，`Success: no issues found in 555 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（exit 0，`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（exit 0，`1417 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit` | 通过（exit 0，`1696 passed in 151.05s`，含 `tests/unit/bootstrap/desktop/test_layering.py`、`test_network.py`、`test_desktop_restart.py` 等全部新增与更新单测） |
| `cd desktop && cargo fmt --check` | 通过（exit 0） |
| `cd desktop && cargo clippy --all-targets -- -D warnings` | 通过（exit 0，`Finished dev profile`，0 warnings） |
| `cd desktop && cargo test --locked` | 通过（exit 0，`48 passed; 0 failed`） |
| `git diff --check` | 通过（exit 0，无空白/换行格式错误） |
| 轻微项 `M01`/`M02` 修正后复验（`mypy` + `ruff check` + `ruff format --check` + `pytest test_network.py test_runtime.py` + `git diff --check`） | 通过（exit 0，`555 source files` 零错误、`1418 files already formatted`、`21 passed in 4.64s`） |

## Risks and conclusion / 风险与结论

- **验收结论**：**通过（已由主责完成最终收口）**。`A01`–`A05` 与 `C01`–`C03` 全部满足，全量 Python / Rust / Git 质量门禁零失败、零警告，0 项阻断缺陷；2 项轻微项 `M01`/`M02` 已由主责清理并复验通过。
- **剩余风险与生效前提**：
  1. 当前已从 Orca 终端拉起并运行中的旧 Conflua 进程仍携带启动时已继承的宿主 `ORCA_*` 环境变量；本次修复需通过重新构建/重启 Conflua 桌面端（如 `make desktop-restart`）或重启 `make webapi` 进程后方可在运行态彻底消除泄露。
  2. 若用户已打开的外部终端或长期运行的共享 Codex daemon 是在修复前由旧 Conflua 实例拉起的，需在重启 Conflua 后随新会话/重启 daemon 自然刷新环境。
- **待用户决策事项**：
  1. 是否授权执行 `git commit` 提交本次变更；
  2. 提交后是否需要执行 `make desktop-restart` 重建并重启本地桌面端使修复立即生效，以及是否清理本频道临时拉起的 `后端开发`、`桌面开发`、`验收审查` 会话。
