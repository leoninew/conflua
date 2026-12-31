# Plan / 计划：retire-python-backend-and-pyinstaller

最后修改时间: 2027-01-01 01:08:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-retire-python-backend-and-pyinstaller.md](../intent/20270101-retire-python-backend-and-pyinstaller.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T3`（`0SPX3V6GC0F4Q`）
- 验收标准映射：`A01`–`A04`、`D01`–`D03`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `920cae35`）

## Technical decisions / 技术设计与决策

1. **精确减法清单（`A01` / `A02` / `D01`）**：
   - 删除遗留 Python 后端与 PyInstaller 资产：`src/conflua/`（全目录）、`packaging/tauri/backend.spec`、`alembic.ini`；
   - 删除仅服务 Alembic Python 脚手架的文件：`migrations/sqlite/env.py`、`migrations/sqlite/script.py.mako`、`migrations/sqlite/versions/`、`migrations/postgresql/env.py`、`migrations/postgresql/versions/`（以及残留 `__pycache__`）；**完整保留** `migrations/sqlite/sql/**`、`migrations/postgresql/sql/**` 与 `migrations/README.md`（同步更新 `migrations/README.md` 去除 Alembic Python 说明）；
   - 删除遗留 Python 后端测试：`tests/unit/{application,bootstrap,domain,infrastructure,interfaces}`、`tests/unit/test_mock_gate.py`、`tests/integration/`、`tests/thread/`、`tests/helpers/mock_gate.py`；保留 `tests/unit/packaging/`、`tests/contract/`、`scripts/test_agent.py` 与 `tests/README.md`。
2. **`pyproject.toml` 与 `uv.lock` 收敛为纯工具脚本/契约测试环境（`D02`）**：
   - 移除 `[build-system]`、`[project.scripts]`、`[project.optional-dependencies]`、`[tool.hatch.*]` 与后端运行/打包依赖（`alembic`/`dynaconf`/`fastapi`/`pydantic`/`sqlalchemy`/`sqlparse`/`uvicorn`/`websockets`/`mcp`/`pillow`/`python-multipart`/`tsidpy`/`psycopg`/`pyinstaller`/`build`）；
   - 设置 `[tool.uv] package = false`（或等价非打包配置），仅保留维护脚本与契约测试所需最小依赖（`PyYAML`、`python-dotenv`、`click`、`psutil`、`cryptography`（供远程设备 ECDSA P-256 契约验签）、`httpx2`、`mypy`、`pytest`、`ruff`、`types-psutil`、`types-PyYAML`）；
   - 清理 `[tool.mypy]` 中 `src` 路径与无用的 `dynaconf` override，收敛 `pytest` `testpaths = ["tests/unit/packaging"]`、`pythonpath = ["tests", "scripts"]`；执行 `uv lock` 与 `uv sync --all-groups --locked` 更新锁文件。
3. **移除 `sidecar=python` 分支并精简 `Makefile` / CI（`A01` / `A03`）**：
   - `scripts/desktop_build.py`、`scripts/desktop_restart.py`、`Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`：移除 `sidecar=python` / `--sidecar` PyInstaller 构建分支、PYZ 洁净校验与 `backend.spec` 引用（保留全部 Rust sidecar 构建、macOS/Windows 签名、NSIS/ZIP 归档、13 项发布资产与冒烟逻辑；同步清理 `desktop_build.py` 过时 docstring）；
   - `Makefile`：`make deps` 改为 `$(UV) sync --all-groups --locked` + web/help pnpm；`make check` 移除 `mypy src tests` 与 `mypy migrations`，保留 `mypy $(MAINTAINED_SCRIPTS) tests/unit/packaging`、`ruff`、`web`、`cargo fmt/clippy`；`make test` 改为 `$(UV_RUN) pytest tests/unit/packaging scripts/test_agent.py` + `web` + `cargo test --workspace --locked`；
   - `scripts/version_calc.py` 与 `scripts/release.py`：清理 `src/conflua/__init__.py` 遗留条目（保留纯 `Cargo.toml` 真源）；
   - `scripts/bench_rust_poc.py`：移除对 Python `conflua` 后端的强依赖，支持独立采集 Rust `conflua-cli` / 桌面包基准。
4. **`tests/contract/` 收敛为纯 Rust 黑盒契约套件（`A03` / `D03`）**：
   - `tests/contract/conftest.py`：移除 `default_python_cli_command()` 与 `is_rust` 双轨分叉，默认自动定位 `target/{release,debug}/conflua-cli[.exe]`（支持 `CONFLUA_CONTRACT_CMD` 覆盖），更新 `EXPECTED_SQLITE_REVISION` 对齐当前 Rust 最新 SQLite 迁移版本；
   - 消除 `tests/contract/` 全部 4 个文件对 `src/conflua` 的内部导入（`test_parity_misc_workspace.py`、`test_remote_access_parity.py`、`test_phase4_remote_peers_parity.py`、`test_upgrade_and_rollback.py`）：在 `tests/contract/` 中用自包含轻量辅助函数替代（含 ECDSA P-256 验签、SQLite remote_access 校验与升级 ZIP 布局校验），删除 `test_upgrade_and_rollback.py` 中旧 `Python -> Rust -> Python` 往返用例并保留 ZIP 防穿越/防跨平台混包与 Rust 数据目录原地升级测试；
   - 更新 `tests/unit/packaging/test_desktop_{build,restart}.py`、`test_version_calc.py`、`test_release.py`：移除仅测 `sidecar=python`/PYZ 的废弃用例，保留全部 Rust 打包、签名、NSIS、macOS、升级与冒烟单测。
5. **文档与口径收口（`A04`）**：
   - 同步更新 `README.md`、`README.en.md`、`desktop/README.md`、`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`tests/README.md`、`migrations/README.md`，移除过时的 Python sidecar / PyInstaller 回退说明并确保零断链。

## Implementation steps / 实施步骤

1. **删除遗留 Python 后端与重锁 `pyproject.toml` / `uv.lock`**：删除清单内文件与目录，更新 `pyproject.toml` 并运行 `uv lock && uv sync --all-groups --locked`。
2. **清理脚本、Makefile、CI 与收敛测试**：清理 `scripts/desktop_{build,restart}.py`、`scripts/bench_rust_poc.py`、`version_calc.py`、`release.py`、`Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`；收敛 `tests/unit/packaging/` 与 `tests/contract/` 至纯 Rust 契约。
3. **文档收口与全量实测**：更新文档，执行全量门禁、Rust 契约测试与隔离 `HOME` 下的本机 `make desktop-build` + `make desktop-smoke`。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `make check`
  - `make test`
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`
  - `uv run --locked --no-sync pytest tests/contract -v`（Rust `conflua-cli` 端全量契约）
  - 隔离临时 `HOME` 下执行 `make desktop-build` 与 `make desktop-smoke`（不得污染宿主机 `~/.conflua` 或 `/Applications/Conflua.app`）
  - YAML 校验 `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`
  - `grep -rnE "from conflua|import conflua|backend\.spec|sidecar=python" Makefile scripts/ tests/ .github/ .gitlab-ci.yml`（须为空）
  - `git diff --check`
