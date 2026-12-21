# Plan / 计划：makefile-and-scripts-reorg

最后修改时间: 2026-12-21 10:10:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261221-makefile-and-scripts-reorg.md](../intent/20261221-makefile-and-scripts-reorg.md)（`Accepted`）
- 对应验收编号：A01、A02、A03

## Technical decisions / 技术设计与决策

1. **桌面构建唯一事实源（`scripts/desktop_build.py`）**：
   - 将原 `scripts/binary.py` 迁移为 `scripts/desktop_build.py`，补充 `PYINSTALLER_COMMAND`、`resolve_web_build_command()`、`resolve_uv_executable()`、`build_desktop_package()`、`finalize_package()` 与 `--build` / `--skip-web-build` CLI 参数。
   - `make desktop-build` 仅调用 `$(UV_RUN) python scripts/desktop_build.py --build`，`make desktop-smoke` 调用 `$(UV_RUN) python scripts/desktop_build.py --smoke`，CI 的 `--check-version` 调用 `scripts/desktop_build.py --check-version`，消除 `Makefile` 与脚本之间的命令重复。
2. **桌面重启脚本纯化（`scripts/desktop_restart.py`）**：
   - 将原 `scripts/rebuild-and-restart.py` 迁移为 `scripts/desktop_restart.py`，日志默认落盘 `build/desktop-restart.log`。
   - 仅负责：Windows 注册表动态 `PATH` 补全、`psutil` 占用进程识别与停止、`--detach` 脱离进程树（Windows WMI / macOS `start_new_session`）、日志透传与桌面拉起；构建阶段直接复用 `desktop_build.build_desktop_package(..., before_pyinstaller=...)` 与 `scripts/desktop_build.py` 校验/冒烟/归档入口，不再重复硬编码前端构建或 PyInstaller 参数。
3. **脚本清理与 `snake_case` 统一**：
   - `scripts/version-calc.py` → `scripts/version_calc.py`；同步暴露 `make version [apply=1 ver=X.Y.Z]`。
   - 删除 `scripts/refresh_plugin.py`、`tests/unit/packaging/test_refresh_plugin.py` 及本地未追踪的 `build/rebuild-and-restart-conflua.{ps1,cmd,log}`。
   - 保持 `scripts/android_run.py`、`scripts/install_cli.py`、`scripts/uninstall.py` 以及 vendored `scripts/agent.py` / `scripts/test_agent.py` 职责独立不变。
4. **`Makefile` 分组与门禁补齐**：
   - 顶部统一声明 `UV := uv`、`UV_RUN := $(UV) run --locked --no-sync`、`MAINTAINED_SCRIPTS`（列出 6 个手写维护脚本，精确排除 vendored `agent.py`/`test_agent.py`）。
   - `pyproject.toml` 将 `"scripts"` 加入 `[tool.mypy].mypy_path`；`make check` 增加 `$(UV_RUN) mypy $(MAINTAINED_SCRIPTS)`。
   - `Makefile` 与 `make help` 按 7 个正交域分组：`Setup & Quality`、`Local Dev`、`Local CLI`、`Desktop`、`Gate & Portal`、`Android`、`Release`。
   - `desktop-dev migrate webapi: export CONFLUA_PROFILE = $(profile)` 保留 profile 传递行为。
5. **CI、测试与活跃文档全量对齐**：
   - `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` 切换至 `scripts/desktop_build.py --check-version`、`make desktop-build`、`make desktop-smoke`。
   - 重命名并更新单测：`test_binary.py` → `test_desktop_build.py`、`test_rebuild_and_restart.py` → `test_desktop_restart.py`、`test_version_calc.py`（指向 `version_calc.py`），补充 `--build` / `build_desktop_package` 复用单测。
   - 同步更新 `README.md`、`README.en.md`、`docs/guide/releases.md`、`docs/guide/tsid-primary-keys.md`、`help/content/`（6 处中英文档）与 `.agents/skills/orbit-build-deploy/SKILL.md`。

## Implementation steps / 实施步骤

1. 整理 `scripts/`：创建 `desktop_build.py`、`desktop_restart.py`、`version_calc.py`，移除 `binary.py`、`rebuild-and-restart.py`、`version-calc.py`、`refresh_plugin.py` 及本地 `build/rebuild-and-restart-conflua.{ps1,cmd,log}`。
2. 更新 `pyproject.toml`、`Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`。
3. 同步更新活跃文档与 Skill 引用（`README*`、`docs/guide/`、`help/content/`、`.agents/skills/orbit-build-deploy/SKILL.md`）。
4. 更新并运行 `tests/unit/packaging/`、`mypy`、`ruff`、全量 `pytest`、前端 `typecheck/lint/format` 与 `make help` 验证，补齐验证文档。

## Tasks and coordination / 子任务与协调

本轮为单一连贯整理任务，由主会话统一实施并验证。

- 方案修订、权威协调根与主责：`rev-1`、`D:/SourceCodes/mywork/conflua`、主责 `产品`（`0SK6AV8FR034R`）
- 阶段授权：频道 `0SK6ASA2M019W` `seq: 35`、`seq: 37`

## Checks and review / 检查与审查记录

- 检查入口：`make help`、`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync mypy migrations`、`uv run --locked --no-sync mypy $(MAINTAINED_SCRIPTS)`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`、`scripts/desktop_build.py --check-version`、`scripts/version_calc.py`（dry-run），以及残留旧引用 `git grep` 复核。
