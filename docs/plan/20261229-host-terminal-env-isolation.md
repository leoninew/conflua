# Plan / 计划：host-terminal-env-isolation

最后修改时间: 2026-12-29 11:48:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261229-host-terminal-env-isolation.md](../intent/20261229-host-terminal-env-isolation.md)（`Accepted`，验收 `A01`–`A05`）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `6e6b53a6`）。
- 授权来源：频道 `0SP25ADVG0BPD`（`1229 收尾`）`seq:3`、`seq:5`（用户批准并授权按 Lead 模式拉起 `antigravity + gemini-4-neon`（`high`）推进开发与独立验收）。

## Technical decisions / 技术设计与决策

### C01（统一宿主终端环境变量剥离契约 — `T01` 与 `T02` 共享）
- **剥离集合**：
  1. 所有变量名以 `ORCA_` 开头的环境变量（ASCII 大小写不敏感匹配，兼容 Windows 环境变量大小写变体，例如 `ORCA_PANE_KEY`、`Orca_Tab_Id`、`orca_agent_hook_port` 等）；
  2. 当且仅当进程环境中 `TERM_PROGRAM` 的值去首尾空白后大小写不敏感等于 `"orca"` 时，一并剥离 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`（大小写不敏感键名匹配）；非 Orca 终端的 `TERM_PROGRAM` 保持不变；
  3. 仅在 `scripts/desktop_restart.py` 启动独立桌面应用时，额外剥离 GNU Make 终端传递变量 `MAKE_TERMOUT`、`MAKE_TERMERR`（大小写不敏感）。
- **明确保留**：
  - 绝不修改 `PATH` 自身，保证工具链可执行文件与按需手动调用的 `orca` CLI 不受影响；
  - 保留用户代理设置（`HTTPS_PROXY`、`https_proxy` 等）、Conflua 运行变量（`CONFLUA_*`）及常规系统/用户环境；
  - 调用方通过 `overrides` 显式传入的键值在基础环境净化之后覆盖写入。

### C02（后端运行时与本地动作环境隔离 — `T01`）
1. **统一公共净化函数（`src/conflua/infrastructure/runtimes/network.py`）**：
   - 新增 `sanitize_host_terminal_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]`：
     - 从 `os.environ`（当 `base_env is None`）或 `base_env` 读取键值；
     - 判断 `TERM_PROGRAM`（不区分大小写）是否等于 `"orca"`；
     - 过滤掉 `key.upper().startswith("ORCA_")` 以及在 Orca 终端下 `key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"}` 的项。
   - 升级 `child_environment(overrides: Mapping[str, str] | None = None) -> dict[str, str]`：
     - 改为**始终**基于 `sanitize_host_terminal_env()` 返回净化后的新字典，再合并 `overrides`（不再在 `overrides` 为空/None 时返回 `None`，根除 `subprocess.Popen(..., env=None)` 原样继承宿主 `ORCA_*` 的漏口）；
     - 所有现有调用方零签名破坏自动受益：`acp/rpc.py`（Antigravity & Grok）、`antigravity/dialect.py`、`claude/protocol.py`、`claude/driver.py`、`codex/rpc.py`（含 `start_codex_daemon` / `restart_codex_daemon` / `_ProxyTransport`）、`grok/driver.py`、`bootstrap/plugin_sync.py`。
2. **对齐后端其余子进程与缓存入口**：
   - `src/conflua/infrastructure/claude/driver.py`：`_key()` 改为使用 `child_environment(https_proxy_overrides(config.https_proxy))` 计算哈希，避免宿主环境 `ORCA_*` 干扰缓存键；
   - `src/conflua/infrastructure/agent_setup/locator.py`：`probe_agent_version()` 对全部 4 个运行时统一传 `env=child_environment(ANTIGRAVITY_CHILD_ENV if runtime == "antigravity" else None)`；
   - `src/conflua/infrastructure/agent_setup/runner.py`：`build_install_env()` 与 `build_proxy_env()` 改为基于 `sanitize_host_terminal_env(base_env)` 构造环境，防止一键安装或登录终端继承 `ORCA_*`；
   - `src/conflua/bootstrap/shell_env.py`：`_IGNORED_ENV_PREFIXES` 追加 `"ORCA_"`（并在 `_should_import_env_key` 保持大小写安全），防止 macOS 登录 shell 水合导入 `ORCA_*`；
   - `src/conflua/bootstrap/desktop/host/update/installer.py`：`_sanitized_updater_env()` 复用 `sanitize_host_terminal_env(base_env)` 后再移除 `_PYINSTALLER_ENV_KEYS`，防止自更新重启把 `ORCA_*` 带入新版本进程；
   - `src/conflua/bootstrap/desktop/host/shell_actions.py`：`open_in_terminal()`（Windows/macOS/Linux）与 `open_in_editor()` 传 `env=sanitize_host_terminal_env()`，防止在 `make webapi` 等无 Tauri 壳运行模式下新开终端/编辑器继承 `ORCA_*`。
3. **Python 单元测试**：
   - 新增 `tests/unit/infrastructure/runtimes/test_network.py` 覆盖 `sanitize_host_terminal_env` 与 `child_environment`（`None`/`{}`/`overrides`、大小写变体 `ORCA_*`、Orca/非 Orca `TERM_PROGRAM*`、`PATH` 与 `overrides` 保留）；
   - 按需补充 `tests/unit/bootstrap/test_shell_env.py`、`tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/bootstrap/desktop/host/test_shell_actions.py`、`tests/unit/infrastructure/test_agent_setup_runner.py`、`tests/unit/infrastructure/claude/test_runtime.py` 对应断言。

### C03（Tauri 桌面壳与重启脚本防御 — `T02`）
1. **Tauri 桌面壳 sidecar 净化（`desktop/src/sidecar.rs`）**：
   - 新增纯辅助函数（如 `is_stripped_host_terminal_env_key` / `collect_stripped_host_terminal_env_keys`）并抽象应用到 `Command` 的 helper（如 `strip_host_terminal_env(&mut cmd, env_iter)`），在 `SidecarHandle::spawn()` 中除移除 `SHELL_ONLY_ENV_VARS` 外，自动遍历当前 `std::env::vars_os()`（或字符串键）移除所有 ASCII 大小写不敏感前缀为 `ORCA_` 的键，以及当 `TERM_PROGRAM` 等于 `"orca"`（ASCII 大小写不敏感）时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`；
   - 在 `desktop/src/sidecar.rs` 的 `#[cfg(test)] mod tests` 新增单元测试验证：
     - 剥离 `ORCA_PANE_KEY`、`orca_tab_id`、`ORCA_AGENT_HOOK_ENDPOINT` 等键；
     - `TERM_PROGRAM=Orca` 时同步剥离 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`，非 Orca 时保留；
     - 保留 `PATH`、`CONFLUA_PROFILE` 等常规变量。
2. **开发重启脚本净化（`scripts/desktop_restart.py`）**：
   - 新增纯函数 `build_desktop_launch_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]`：复制 `os.environ`（或 `base_env`），移除所有 `key.upper().startswith("ORCA_")`、`key.upper() in {"MAKE_TERMOUT", "MAKE_TERMERR"}`，以及当 `TERM_PROGRAM` 为 `orca`（大小写不敏感）时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`；
   - `launch_desktop_app()` 在 Windows `subprocess.Popen([str(executable)], ..., env=launch_env)` 与 macOS `subprocess.run(["/usr/bin/open", "-a", str(package_dir)], ..., env=launch_env)` 中显式传入净化环境；
   - 在 `tests/unit/packaging/test_desktop_restart.py` 新增单元测试覆盖 `build_desktop_launch_env` 与 `launch_desktop_app`（验证 `Popen` / `run` 接收的 `env` 不含 `ORCA_*` / `MAKE_TERM*` / Orca `TERM_PROGRAM*` 且保留 `PATH`）。

### C04（回退策略）
- 本轮零 Schema、零对外 HTTP/MCP 契约改动、零前端改动；三处防线各自内聚，如遇极端异常可按单文件或单任务独立回退。

## Implementation steps / 实施步骤

1. 并行实施 `T01`（`src/conflua/` + 后端单测）与 `T02`（`desktop/src/sidecar.rs` + `scripts/desktop_restart.py` + Rust/打包脚本单测），两者可写文件零重叠。
2. `T01` 与 `T02` 完成后，主责核对真实 `git diff` 与契约一致性（确认 Python 与 Rust/脚本三处剥离规则完全对齐）。
3. 执行 `T03`（独立验收审查）：逐条核对真实 diff 与 `A01`–`A05`，实跑 Python 与 Rust 全部质量门禁，并输出 `docs/verification/20261229-host-terminal-env-isolation.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `6e6b53a6`），频道 `0SP25ADVG0BPD` 根任务 `T1`（授权消息 `seq:5`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2` | [T01-backend-runtime-env-isolation.md](../task/20261229-host-terminal-env-isolation/T01-backend-runtime-env-isolation.md) | 无 | `network.py` 宿主终端环境净化、`child_environment()` 升级及全后端调用点对齐与 Python 单测（`A01`、`A02`、`A05`） |
| T02 | `T3` | [T02-desktop-sidecar-and-restart-env.md](../task/20261229-host-terminal-env-isolation/T02-desktop-sidecar-and-restart-env.md) | 无 | `desktop/src/sidecar.rs` sidecar 环境剥离、`scripts/desktop_restart.py` 桌面启动环境净化与 Rust/脚本单测（`A03`、`A04`、`A05`） |
| T03 | `T4` | [T03-verification-and-review.md](../task/20261229-host-terminal-env-isolation/T03-verification-and-review.md) | `T01`、`T02` | 真实 diff 独立审查、Python/Rust 全量门禁实跑与验收报告 `docs/verification/20261229-host-terminal-env-isolation.md`（`A01`–`A05`） |

- 集成顺序与责任：`T01`（仅改 `src/conflua/`、`tests/unit/`（不含 `packaging/`）及 `T01` 文档）与 `T02`（仅改 `desktop/`、`scripts/desktop_restart.py`、`tests/unit/packaging/test_desktop_restart.py` 及 `T02` 文档）完全并行无文件重叠；两者交付后由主责核对契约一致性，再进入 `T03` 独立验收闭环。

## Checks and review / 检查与审查记录

- **独立验收报告**：[20261229-host-terminal-env-isolation.md](../verification/20261229-host-terminal-env-isolation.md)（状态：`Accepted`）。
- **合流与审查闭环**：
  - `T01`（`后端开发`）与 `T02`（`桌面开发`）严格按零重叠边界并行交付，经主责真实 diff 初审通过；
  - `T03`（`验收审查`）独立审查三处剥离规则一致性与全仓子进程调用点，确认 `A01`–`A05` 全通过、0 阻断缺陷；2 项轻微项（`M01` 清理 `test_runtime.py` 冗余 `original_run`、`M02` 补齐 `test_network.py` 非前缀键断言）已由主责清理并复验通过。
- **质量门禁（全部 exit 0）**：
  - `uv run --locked --no-sync mypy src tests scripts/desktop_restart.py`：`Success: no issues found in 555 source files`
  - `uv run --locked --no-sync ruff check .`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check .`：`1418 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit`：`1696 passed`（修改 `M01`/`M02` 后专项复跑 `test_network.py` + `test_runtime.py` `21 passed`）
  - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`：`48 passed; 0 failed`（0 warnings）
  - `git diff --check`：通过
