# Verification / 验证：retire-python-backend-and-pyinstaller

最后修改时间: 2027-01-01 01:38:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `920cae35`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-retire-python-backend-and-pyinstaller.md)（`A01`–`A04`、`D01`–`D03`）与 [计划文档](../plan/20270101-retire-python-backend-and-pyinstaller.md) 完成逐文件审查、静态扫描与全量实跑验证。
- **减法与保留边界核对（100% 对齐清单）**：
  - **已精确删除**：`src/conflua/`（406 文件）、`packaging/tauri/backend.spec`、`alembic.ini`、`migrations/sqlite/{env.py,script.py.mako,versions/*}`（7 文件）、`migrations/postgresql/{env.py,versions/*}`（6 文件）、遗留 Python 后端测试（`tests/unit/` 下 136 个后端单测文件、`tests/integration/` 3 文件、`tests/thread/` 7 文件、`tests/helpers/mock_gate.py`）；
  - **已完整保留**：`migrations/sqlite/sql/**`（`0001_baseline`–`0008_session_reasoning_effort`）与 `migrations/postgresql/sql/**`（`0001_baseline`–`0008_session_reasoning_effort`）零改动；`packaging/macos/entitlements.plist`、`tests/unit/packaging/`、`tests/contract/`、`scripts/test_agent.py` 完整保留；
  - **已重构收敛**：`pyproject.toml`（`[tool.uv] package = false`）与 `uv.lock`（收敛至 30 个脚本与契约测试依赖包）、`Makefile`、`scripts/{desktop_build,desktop_restart,bench_rust_poc,version_calc,release}.py`、`tests/contract/{conftest,support,*}.py`（新增纯标准库 + `cryptography` 的 `tests/contract/support.py`）、`tests/unit/packaging/test_{desktop_build,desktop_restart,release,version_calc}.py` 及 8 份文档。
- **红线与洁净度核查（全部通过）**：
  - 主仓库工作区洁净（`git status --short` 为空）；
  - 全仓代码/脚本/测试/Makefile/CI 扫描零 `from conflua` / `import conflua` / `backend.spec` / `sidecar=python` / `--sidecar` / `CONFLUA_DESKTOP_SIDECAR` / `pyinstaller` 残留；
  - `uv.lock` 零退役后端/打包依赖（`alembic`/`dynaconf`/`fastapi`/`pydantic`/`sqlalchemy`/`sqlparse`/`uvicorn`/`websockets`/`mcp`/`pillow`/`python-multipart`/`tsidpy`/`psycopg`/`pyinstaller`/`build`/`hatchling` 均已清零）；
  - `dist/Conflua.app` 包内零 `export_session_id.py`、`alembic.ini`、`backend.spec` 或 `*.pyc` 残留；
  - `git diff --check` 无空白格式告警；全部更新及新增文档 0 断链、0 宿主机个人绝对路径泄露。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/`、`packaging/tauri/backend.spec`、`alembic.ini` 及全部 `sidecar=python` / PyInstaller 分支均已移除；`pyproject.toml` 与 `uv.lock`（30 个包）零后端运行或打包依赖残留；全仓关键词扫描为空。 |
| A02 | 通过 | `git diff 920cae35 -- migrations/sqlite/sql migrations/postgresql/sql` 为空，纯 SQL 迁移链零改动；`conflua-storage` 全量测试 64 passed（48 项单元测试 + 3 项 `postgres_integration` + 13 项 `storage_integration`）；黑盒契约 `test_migrate_sqlite.py` 与 `test_upgrade_and_rollback.py`（含 `test_rust_inplace_upgrade_and_restart_lossless`）全部通过。 |
| A03 | 通过 | 精简后 `make check`、`make test`（`pytest` 213 passed、`web` Vitest 1428 passed、`cargo test --workspace --locked` 449 passed）、`scripts/desktop_build.py --check-version`（`0.251.0`）、全量 Rust 黑盒契约 `pytest tests/contract -v`（99 passed, 0 failed, 0 skipped）全绿；隔离临时 `HOME` 下 `make desktop-smoke` 与 `dist/Conflua.app` 签名/架构/`otool -L` 核验一次通过。 |
| A04 | 通过 | `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` 均通过 YAML 语法解析；`README.md`、`README.en.md`、`desktop/README.md`、`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`migrations/README.md`、`tests/README.md` 及 T3 工程文档相对链接 0 断链、0 个人绝对路径泄露。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 减法边界、SQL 零改动、残留关键词与 `uv.lock` 审计 | 全部通过：`migrations/{sqlite,postgresql}/sql/**` 零 diff；代码/脚本/测试/Makefile/CI 零 `from conflua` / `import conflua` / `backend.spec` / `sidecar=python` / `pyinstaller` 残留；`uv.lock` 含 30 个工具与测试包，退役后端依赖检出数为 0；`git diff --check` 无告警。 |
| CI YAML 校验（`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`） | 通过：PyYAML `safe_load` 均成功解析为合法映射对象。 |
| `uv run --locked --no-sync python scripts/desktop_build.py --check-version` | 通过（exit 0，输出 `0.251.0`）。 |
| `make check` | 通过（exit 0）：`mypy`（14 源文件：`MAINTAINED_SCRIPTS` + `tests/unit/packaging`）、`ruff check` / `ruff format --check`（976 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py`（213 passed in 4.95s）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 449 passed, 0 failed，其中 `conflua-storage` 64 passed）。 |
| `uv run --locked --no-sync pytest tests/contract -v` | 通过（99 passed in 46.96s，0 failed，0 skipped；针对最新 `target/release/conflua-cli` 完成全量 Rust 黑盒契约验证，含 `test_upgrade_and_rollback.py` 5 项 ZIP 校验与原地升级重启无损用例）。 |
| 隔离 `HOME` 下 `make desktop-smoke`（未使用 `--restart`） | 通过（exit 0，`Packaged Tauri CLI, stdio MCP, and sidecar handshake smoke checks passed`，宿主机 `~/.conflua` 与 `/Applications/Conflua.app` 未受影响）。 |
| `dist/Conflua.app` 签名、架构与动态库核验（`codesign --verify --deep --strict --verbose=2`、`lipo -info`、`otool -L`） | 通过：`dist/Conflua.app` `valid on disk` 且 `satisfies its Designated Requirement`；`Contents/MacOS/conflua` 与 `Contents/Resources/backend/conflua-cli` 均为 `arm64`；`otool -L` 仅依赖系统框架与 `libiconv`/`libSystem`，零动态 `libssl`/`libcrypto` 链接；包内零历史 Python/Alembic/Spec 文件。 |
| 文档相对链接与个人绝对路径扫描 | 通过：全部 8 份更新文档与 T3 `intent`/`plan`/`verification` 文档相对链接 0 断链、0 宿主机个人绝对路径泄露。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A04` 与 `D01`–`D03` 全部满足，无阻塞项；本验收未执行 `git commit` / `git push`）。
- **低优先级整理观察项（非阻塞，记录备忘）**：
  - [tests/unit/packaging/test_desktop_build.py](../../tests/unit/packaging/test_desktop_build.py#L96-L100) 的 `create_package` 测试辅助函数仍会创建 `resources/alembic.ini`、`resources/migrations/sqlite/env.py` 与 `conflua/logging.yaml` 占位文件（`validate_package` 已不要求它们，测试全绿，后续可顺手删去）。
  - [desktop/README.md](../../desktop/README.md#L69)（及第 78 行）留有两处历史背景措辞（提及 Dynaconf `extra="forbid"` 与 `host/tray.py`），不影响功能与链接，可在阶段二桌面重构文档同步时改写为 Rust 宿主口径。
  - Windows x64 打包、NSIS 签名及 `build-desktop.yml` 远端三平台流水线将在推送后由 GitHub Actions 实机进一步覆盖。
