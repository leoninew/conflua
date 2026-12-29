# Task / 子任务 T02：desktop-sidecar-and-restart-env

最后修改时间: 2026-12-29 11:34:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261229-host-terminal-env-isolation.md](../../intent/20261229-host-terminal-env-isolation.md)（`Accepted`）
  - 总计划：[20261229-host-terminal-env-isolation.md](../../plan/20261229-host-terminal-env-isolation.md)（`Accepted`，Rev 1，对应频道任务 `T3`）
- **交付目标与验收**：在 Tauri 桌面壳启动 `conflua-cli` sidecar 时以及 `scripts/desktop_restart.py` 拉起独立桌面进程时剥离宿主 Orca 终端（及 Make）环境变量，并补齐 Rust 与脚本单元测试；满足 `A03`、`A04`、`A05`。
- **可写范围与前置依赖**：
  - 仅可修改 `desktop/`、`scripts/desktop_restart.py`、`tests/unit/packaging/test_desktop_restart.py` 及本任务文档，**禁止修改 `src/conflua/`、`web/`、`mobile/`**；
  - 无前置依赖，与 `T01` 并行。
  - 涉及文件参考：
    - `desktop/src/sidecar.rs`
    - `scripts/desktop_restart.py`
    - `tests/unit/packaging/test_desktop_restart.py`
- **实施步骤与检查入口**：
  1. `desktop/src/sidecar.rs`：
     - 新增纯辅助逻辑（如 `collect_stripped_host_terminal_env_keys`）与命令清理 helper：遍历进程环境变量键，收集所有 ASCII 大小写不敏感前缀为 `ORCA_` 的键；当 `TERM_PROGRAM` 值去首尾空白后 ASCII 大小写不敏感等于 `"orca"` 时，一并收集 `TERM_PROGRAM` 与 `TERM_PROGRAM_VERSION`（大小写不敏感）；
     - 在 `SidecarHandle::spawn()` 中除移除 `SHELL_ONLY_ENV_VARS` 外调用 `cmd.env_remove(...)` 移除上述宿主终端键，绝不触碰 `PATH` 与其他正常业务变量；
     - 在 `desktop/src/sidecar.rs` 的 `#[cfg(test)] mod tests` 新增单测，验证 `ORCA_*` 大小写变体剥离、Orca/非 Orca `TERM_PROGRAM*` 条件剥离及常规变量保留。
  2. `scripts/desktop_restart.py`：
     - 新增纯函数 `build_desktop_launch_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]`：复制 `os.environ`（或 `base_env`），移除所有 `ORCA_*`（大小写不敏感）、`MAKE_TERMOUT`、`MAKE_TERMERR`（大小写不敏感），以及当 `TERM_PROGRAM` 为 `orca`（大小写不敏感）时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`；
     - 在 `launch_desktop_app()` 启动独立 `conflua.exe`（Windows `subprocess.Popen`）和 `open -a Conflua.app`（macOS `subprocess.run`）时显式传入 `env=build_desktop_launch_env()`；
     - 在 `tests/unit/packaging/test_desktop_restart.py` 补充单测验证 `build_desktop_launch_env` 与 `launch_desktop_app`（Windows & macOS）传给子进程的 `env` 已净化且保留 `PATH`。
  3. 必跑检查：
     - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`
     - `uv run --locked --no-sync mypy scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`
     - `uv run --locked --no-sync ruff check scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`
     - `uv run --locked --no-sync ruff format --check scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`
     - `uv run --locked --no-sync pytest tests/unit/packaging/test_desktop_restart.py`
     - `git diff --check`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `6e6b53a6`）
- 实际变更与偏差：
  - `desktop/src/sidecar.rs`：新增 `is_stripped_host_terminal_env_key`、`collect_stripped_host_terminal_env_keys` 与 `strip_host_terminal_env` helper，在 `SidecarHandle::spawn()` 除移除 `SHELL_ONLY_ENV_VARS` 外遍历 `std::env::vars_os()` 移除所有 ASCII 大小写不敏感 `ORCA_*` 键，以及当 `TERM_PROGRAM` 去首尾空白后 ASCII 大小写不敏感等于 `"orca"` 时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`，保留 `PATH`、`CONFLUA_*` 及其他常规变量；新增 2 条 Rust 单元测试（`strips_orca_env_vars_and_orca_term_program_preserving_normal_vars`、`preserves_non_orca_term_program_while_stripping_orca_prefix`）。
  - `scripts/desktop_restart.py`：新增 `build_desktop_launch_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]`，剥离 `ORCA_*`（大小写不敏感）、`MAKE_TERMOUT`、`MAKE_TERMERR`（大小写不敏感）以及 Orca 终端时的 `TERM_PROGRAM` / `TERM_PROGRAM_VERSION`，保留 `PATH` 等必要环境；在 `launch_desktop_app()` 的 Windows `subprocess.Popen` 与 macOS `subprocess.run(["/usr/bin/open", "-a", ...])` 均显式传入 `env=build_desktop_launch_env()`。
  - `tests/unit/packaging/test_desktop_restart.py`：新增 3 条单元测试（`test_build_desktop_launch_env_strips_orca_make_and_orca_term_program`、`test_launch_desktop_app_passes_sanitized_env_on_windows`、`test_launch_desktop_app_passes_sanitized_env_on_macos`）。
  - 偏差：无，严格遵循 `C01`、`C03` 与可写范围约束，未触碰 `src/conflua/`、其他单测、`web/`、`mobile/`，未执行 `git commit` / `git push`。
- 检查结果：
  - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`：通过（48 passed, 0 failed）。
  - `uv run --locked --no-sync mypy scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`：通过（Success: no issues found in 2 source files）。
  - `uv run --locked --no-sync ruff check scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`：通过（All checks passed!）。
  - `uv run --locked --no-sync ruff format --check scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`：通过（2 files already formatted）。
  - `uv run --locked --no-sync pytest tests/unit/packaging/test_desktop_restart.py`：通过（10 passed in 0.41s）。
  - `git diff --check -- desktop scripts/desktop_restart.py tests/unit/packaging/test_desktop_restart.py`：通过（无空白/格式问题）。
- 风险与阻塞：无
