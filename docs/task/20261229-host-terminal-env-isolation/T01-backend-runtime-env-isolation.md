# Task / 子任务 T01：backend-runtime-env-isolation

最后修改时间: 2026-12-29 11:40:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261229-host-terminal-env-isolation.md](../../intent/20261229-host-terminal-env-isolation.md)（`Accepted`）
  - 总计划：[20261229-host-terminal-env-isolation.md](../../plan/20261229-host-terminal-env-isolation.md)（`Accepted`，Rev 1，对应频道任务 `T2`）
- **交付目标与验收**：在 Python 后端统一剥离宿主 Orca 终端环境变量，覆盖全部 4 个 Agent 运行时（Antigravity / Claude Code / Grok Build / Codex）以及 `agent_setup`、`plugin_sync`、`shell_env`、`update/installer`、`shell_actions`，并补齐单元测试；满足 `A01`、`A02`、`A05`。
- **可写范围与前置依赖**：
  - 仅可修改 `src/conflua/`、`tests/unit/`（**不含** `tests/unit/packaging/`）及本任务文档，**禁止修改 `desktop/`、`scripts/`、`web/`、`mobile/`**；
  - 无前置依赖，与 `T02` 并行。
  - 涉及文件参考：
    - `src/conflua/infrastructure/runtimes/network.py`
    - `src/conflua/infrastructure/claude/driver.py`
    - `src/conflua/infrastructure/agent_setup/locator.py`
    - `src/conflua/infrastructure/agent_setup/runner.py`
    - `src/conflua/bootstrap/shell_env.py`
    - `src/conflua/bootstrap/desktop/host/update/installer.py`
    - `src/conflua/bootstrap/desktop/host/shell_actions.py`
    - 新增 `tests/unit/infrastructure/runtimes/test_network.py` 及对应既有单测补充（`tests/unit/bootstrap/test_shell_env.py`、`tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/bootstrap/desktop/host/test_shell_actions.py`、`tests/unit/infrastructure/test_agent_setup_runner.py`、`tests/unit/infrastructure/claude/test_runtime.py`）
- **实施步骤与检查入口**：
  1. 在 `src/conflua/infrastructure/runtimes/network.py` 实现 `sanitize_host_terminal_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]`：
     - 移除所有 `key.upper().startswith("ORCA_")` 的键；
     - 当 `TERM_PROGRAM`（不区分大小写）去首尾空白后大小写不敏感等于 `"orca"` 时，一并移除 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`（大小写不敏感）；非 Orca 值保持保留；
     - 保留 `PATH` 及其他常规变量。
  2. 升级 `child_environment(overrides: Mapping[str, str] | None = None) -> dict[str, str]`：始终基于 `sanitize_host_terminal_env()` 合并 `overrides` 并返回字典（即使 `overrides` 为 `None` 或空映射也不返回 `None`）。
  3. 对齐调用点：
     - `claude/driver.py`：`_key()` 使用 `child_environment(https_proxy_overrides(config.https_proxy))`；
     - `agent_setup/locator.py`：`probe_agent_version()` 统一传入 `child_environment(ANTIGRAVITY_CHILD_ENV if runtime == "antigravity" else None)`；
     - `agent_setup/runner.py`：`build_install_env()` 与 `build_proxy_env()` 基于 `sanitize_host_terminal_env(base_env)` 构造；
     - `bootstrap/shell_env.py`：`_IGNORED_ENV_PREFIXES` 增加 `"ORCA_"`（确保大小写安全不导入 `ORCA_*`）；
     - `bootstrap/desktop/host/update/installer.py`：`_sanitized_updater_env()` 复用 `sanitize_host_terminal_env(base_env)` 后移除 `_PYINSTALLER_ENV_KEYS`；
     - `bootstrap/desktop/host/shell_actions.py`：`open_in_terminal()`（各平台路径）与 `open_in_editor()` 传入 `env=sanitize_host_terminal_env()`。
  4. 补充单元测试覆盖上述净化行为与回归点。
  5. 必跑检查：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check src tests`
     - `uv run --locked --no-sync ruff format --check src tests`
     - `uv run --locked --no-sync pytest tests/unit`
     - `git diff --check`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `6e6b53a6`）
- 实际变更与偏差：
  - **后端实现（7 个文件）**：
    - `src/conflua/infrastructure/runtimes/network.py`：新增 `sanitize_host_terminal_env(base_env=None) -> dict[str, str]`（大小写不敏感剥离所有 `ORCA_*` 前缀变量；当 `TERM_PROGRAM` 去首尾空白后大小写不敏感等于 `"orca"` 时同步剥离 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`；保留 `PATH` 及其他常规变量）；升级 `child_environment(overrides=None) -> dict[str, str]` 始终基于净化环境合并 `overrides` 并返回字典。
    - `src/conflua/infrastructure/claude/driver.py`：`_key()` 改为使用 `child_environment(https_proxy_overrides(config.https_proxy))` 计算缓存键（并移除未使用的 `os` 导入）。
    - `src/conflua/infrastructure/agent_setup/locator.py`：`probe_agent_version()` 对全部 4 个运行时统一经由 `child_environment(...)` 传参（Antigravity 继续合并 `ANTIGRAVITY_CHILD_ENV`）。
    - `src/conflua/infrastructure/agent_setup/runner.py`：`build_install_env()` 与 `build_proxy_env()` 改为基于 `sanitize_host_terminal_env(base_env)` 构造。
    - `src/conflua/bootstrap/shell_env.py`：`_IGNORED_ENV_PREFIXES` 追加 `"ORCA_"`，`_should_import_env_key()` 改为大小写不敏感过滤，同时 `_sanitize_probe_env()` 复用 `sanitize_host_terminal_env(environ)` 避免登录 shell 探测子进程继承宿主 Orca 变量。
    - `src/conflua/bootstrap/desktop/host/update/installer.py`：`_sanitized_updater_env()` 复用 `sanitize_host_terminal_env(base_env)` 后再剥离 `_PYINSTALLER_ENV_KEYS`。
    - `src/conflua/bootstrap/desktop/host/shell_actions.py`：`open_in_terminal()`（Windows / macOS / Linux 三端）与 `open_in_editor()` 统一显式传入 `env=sanitize_host_terminal_env()`。
  - **单元测试（新增 1 个、更新 7 个，均在 `tests/unit/` 且未触碰 `tests/unit/packaging/`）**：
    - 新增 `tests/unit/infrastructure/runtimes/test_network.py`（7 条用例，覆盖 `sanitize_host_terminal_env` 与 `child_environment` 全契约）；
    - 更新 `tests/unit/bootstrap/test_shell_env.py`、`tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/bootstrap/desktop/host/test_shell_actions.py`、`tests/unit/infrastructure/test_agent_setup_runner.py`、`tests/unit/infrastructure/claude/test_runtime.py`；
    - 偏差说明：另有两处既有单测（`tests/unit/bootstrap/test_plugin_sync.py::test_host_cli_run_disables_agy_auto_update` 与 `tests/unit/infrastructure/codex/test_processes.py::test_proxy_transport_and_codex_driver_forward_proxy_env`）原断言空 overrides 时 `env is None`，因 `child_environment()` 契约升级（`A01`）已同步更新为断言返回净化后的字典且剥离 `ORCA_*` / Orca `TERM_PROGRAM*`。
- 检查结果：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 554 source files`）
  - `uv run --locked --no-sync ruff check src tests`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check src tests`：通过（`557 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1696 passed in 168.58s`，含 `tests/unit/bootstrap/desktop/test_layering.py` 无分层冲突）
  - `git diff --check -- src/conflua tests/unit`：通过（exit 0，无空白/换行格式错误）
- 风险与阻塞：无
