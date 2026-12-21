# Verification / 验证：makefile-and-scripts-reorg

最后修改时间: 2026-12-21 10:15:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [20261221-makefile-and-scripts-reorg.md](../intent/20261221-makefile-and-scripts-reorg.md)（`Accepted`）与 [20261221-makefile-and-scripts-reorg.md](../plan/20261221-makefile-and-scripts-reorg.md)（`Accepted`）完成全部改动：
  - **脚本重整（`scripts/`）**：
    - `scripts/binary.py` → `scripts/desktop_build.py`（补齐 `build_desktop_package()`、`--build` / `--skip-web-build`，成为桌面构建/校验/冒烟/归档的唯一事实源）；
    - `scripts/rebuild-and-restart.py` → `scripts/desktop_restart.py`（直接复用 `desktop_build.build_desktop_package()` 与 `scripts/desktop_build.py`，零重复构建命令）；
    - `scripts/version-calc.py` → `scripts/version_calc.py`；
    - 移除 `scripts/refresh_plugin.py`、`tests/unit/packaging/test_refresh_plugin.py` 与本地遗留 `build/rebuild-and-restart-conflua.{ps1,cmd,log}`；
    - 保持 `scripts/agent.py`、`scripts/test_agent.py`（vendored）以及 `android_run.py`、`install_cli.py`、`uninstall.py` 不变。
  - **Makefile 与类型门禁**：
    - `Makefile` 按 7 个正交域分组重构，发行子系统统一 `<子系统>-<动作>`（`desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart`、`gate-test` / `gate-build` / `portal-build`、`android-*`、`version`），移除 `binary`、`desktop`、`skill`；
    - `pyproject.toml` 在 `[tool.mypy].mypy_path` 增加 `"scripts"`，`make check` 补齐对 6 个维护脚本的 `mypy` 严格检查。
  - **CI、单测与活跃文档对齐**：
    - `.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`、`README.md`、`README.en.md`、`docs/guide/releases.md`、`docs/guide/tsid-primary-keys.md`、`help/content/`（7 处中英文文档）、`.agents/skills/orbit-build-deploy/SKILL.md`；
    - `tests/unit/packaging/test_desktop_build.py`（原 `test_binary.py`）、`tests/unit/packaging/test_desktop_restart.py`、`tests/unit/packaging/test_version_calc.py`。
- 未触碰 `src/` 业务代码、前端代码、`scripts/agent.py` / `scripts/test_agent.py` 与历史归档文档。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `D:\ProgramFiles\Cygwin64\bin\make.exe help` 按 7 组完整输出；`make -n desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart`（含 `detach=1 fast=1 skip_web=1 delay=5`）/ `version`（含 `apply=1 ver=0.226.0`）全部正确展开；`binary`、`desktop`、`skill` 已移除。 |
| A02 | 通过 | `scripts/` 仅余 8 个文件（`agent.py`、`test_agent.py` + 6 个 `snake_case` 维护脚本）；PyInstaller 与前端构建命令仅在 `scripts/desktop_build.py` 维护一份，`desktop_restart.py` 直接调用；`build/rebuild-and-restart-conflua.{ps1,cmd,log}` 已清理。 |
| A03 | 通过 | `mypy src tests`（505 文件）、`mypy migrations`（10 文件）、`mypy` 6 个维护脚本（6 文件）、`ruff check .`、`ruff format --check .`（1,227 文件）、`pytest tests/unit scripts/test_agent.py`（`1522 passed`）、`scripts/desktop_build.py --check-version` / `--smoke`、`scripts/version_calc.py` 与全仓旧引用扫描（0 处残留）全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `make help` & `make -n desktop-dev/desktop-build/desktop-smoke/desktop-restart/version` | 通过（通过 `D:\ProgramFiles\Cygwin64\bin\make.exe` 验证，7 个分组与参数展开均正确） |
| `uv run --locked --no-sync python scripts/desktop_build.py --check-version` | 通过（输出 `0.225.0`） |
| `uv run --locked --no-sync python scripts/desktop_build.py --smoke` | 通过（`Packaged CLI and stdio MCP smoke checks passed`） |
| `uv run --locked --no-sync python scripts/version_calc.py` | 通过（dry-run 输出 `0.225.3` / `225003`） |
| `uv run --locked --no-sync mypy src tests` / `migrations` / 6 maintained scripts | 通过（`505` + `10` + `6` source files，0 errors） |
| `uv run --locked --no-sync ruff check .` & `ruff format --check .` | 通过（0 lint errors，`1227 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过（`1522 passed in 39.80s`） |
| 活跃文件残留旧引用扫描（`git grep`） | 通过（0 处残留 `make binary`/`make skill`/裸 `make desktop` 及旧脚本路径） |
| GitHub Actions `build-desktop.yml` 三平台 CI 实跑 | 未运行（待提交并推送至远端分支时由 GitHub Actions `windows-latest` / `macos-15` / `macos-15-intel` 自动复验） |

## Risks and conclusion / 风险与结论

- 结论：全部验收标准（A01–A03）已在本地通过完整验证，变更保持在工作区待审查与提交。
- 剩余关注点：推送到 `develop` 后关注一次 `Build desktop` CI 绿灯，确认 `make desktop-build` 与 `make desktop-smoke` 在 Windows 与 macOS runner 上端到端无误。
- 建议提交信息：
  ```text
  refactor(build): reorganize Makefile and scripts by subsystem

  - Group Makefile targets by domain and align desktop entries with gate and android naming (desktop-dev, desktop-build, desktop-smoke, desktop-restart, version)
  - Consolidate desktop build logic into scripts/desktop_build.py, unify maintained scripts to snake_case under mypy checks, and remove obsolete make skill / refresh_plugin.py
  - Update CI workflows, unit tests, active documentation, and SpecFlow records
  ```
