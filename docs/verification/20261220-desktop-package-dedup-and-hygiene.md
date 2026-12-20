# Verification / 验证：desktop-package-dedup-and-hygiene

最后修改时间: 2026-12-20 16:56:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [20261220-desktop-package-dedup-and-hygiene.md](../intent/20261220-desktop-package-dedup-and-hygiene.md)（`Accepted`）与 [20261220-desktop-package-dedup-and-hygiene.md](../plan/20261220-desktop-package-dedup-and-hygiene.md)（`Accepted`）核对全部实际变更：
  - 新增：`packaging/pyi_rth_shared_pyz.py`
  - 修改：`packaging/conflua.spec`、`scripts/binary.py`、`tests/unit/packaging/test_binary.py`
- 变更严格限定在打包 spec、共享 `PYZ` runtime hook、打包校验脚本与对应单测范围内，未触碰业务逻辑、前端、数据库迁移、自动更新器契约与单文件模式；验证所用的隔离目录 `build/pyinstaller-verify` 已清理，未影响正在运行的本地 `dist/conflua` 实例。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 隔离重建 Windows 包实测：`conflua.exe`（0.41 MiB，PE 子系统 2，内嵌 `PYZ` 0 模块）、`_internal/conflua-cli.exe`（0.41 MiB，PE 子系统 3，内嵌 `PYZ` 0 模块）、`conflua.com`（0.01 MiB）、`_internal/conflua.pyz`（13.41 MiB，2,003 模块）；Windows ZIP 从 `60.87 MiB`（`63,827,952` bytes）降至 **`40.04 MiB`**（`41,989,065` bytes，`-20.83 MiB` / `-34.2%`），解压目录从 `103.60 MiB`（1,038 文件）降至 **`80.79 MiB`**（957 文件，`-22.81 MiB`）。三入口 `--help`/`--version`、stdio MCP `initialize`+`tools/list`、独立 `USERPROFILE` 下 `conflua-cli.exe migrate -o json` 建库以及 `validate_desktop_archive` 全部通过。 |
| A02 | 通过 | 隔离构建后的 `_internal/` 与 `_internal/conflua.pyz` 逐项核对：`mypy`、`ast_serialize`、`librt`、`pygments`、`setuptools`、`packaging`、`_pytest` 等全部清除（`PYZ` 模块数 2,533 → 2,003），29 项核心运行时模块（`conflua`、`ctypes`、`webview`、`pythonnet`、`clr_loader`、`PIL`、`cryptography`、`psycopg`/`psycopg_binary`、`sqlalchemy`、`alembic`、`mako`、`fastapi`、`uvicorn`、`mcp`、`pydantic`、`dynaconf`、`httpx2`、`websockets`、`truststore` 等）均完整保留；`uv.lock` 与 `webview/platforms/cocoa.py` 核对确认 macOS 运行时不依赖被排除包。 |
| A03 | 通过 | `scripts/binary.py` 新增 Windows `_internal/conflua.pyz` 校验、dev 产物目录/`.dist-info` 拦截与 `validate_pyz_hygiene`（覆盖 Windows 双 EXE 空内嵌 `PYZ` 与 Windows/macOS `PYZ` 零 dev 泄漏）；`tests/unit/packaging/test_binary.py` 60 项单测与真实隔离包校验均通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath build/pyinstaller-verify/dist --workpath build/pyinstaller-verify/work packaging/conflua.spec` | 通过（首次遇到 `excludes` 中 `"distutils"` 与 PyInstaller `hook-distutils.py` 冲突，移除 `"distutils"` 后复跑通过） |
| `uv run --locked --no-sync python scripts/binary.py --package build/pyinstaller-verify/dist/conflua` | 通过，产出 `conflua-0.225.0-windows-x64.zip`（40.04 MiB） |
| `uv run --locked --no-sync python scripts/binary.py --smoke --package build/pyinstaller-verify/dist/conflua` | 通过（`Packaged CLI and stdio MCP smoke checks passed`） |
| 隔离 `USERPROFILE` 下 `conflua-cli.exe migrate -o json` 与 `validate_desktop_archive` | 通过（返回 `{"backend": "sqlite", "status": "migrated"}`，成功创建 `.conflua/data/conflua.db`，ZIP 通过自动更新布局校验） |
| `uv run --locked --no-sync mypy src tests` & `uv run --locked --no-sync mypy migrations` | 通过（`505` + `10` source files，0 errors） |
| `uv run --locked --no-sync ruff check .` & `uv run --locked --no-sync ruff format --check .` | 通过（0 lint errors，`1221 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过（`1515 passed`） |
| macOS `arm64`/`amd64` 真实本机构建 | 未运行（当前主机为 Windows x64）；需在后续 GitHub Actions `Build desktop` 工作流中由 `macos-15` / `macos-15-intel` runner 验证 |

## Risks and conclusion / 风险与结论

- 结论：本轮全部验收标准（A01–A03）在 Windows 本机实测与全量静态检查/单测中均已满足，具备提交条件。
- 剩余关注点：macOS `arm64`/`amd64` 实机打包将在下一次推送至 `develop` 或打 tag 触发 `Build desktop` CI 时自动执行 `make binary` 与 `scripts/binary.py --smoke` 完成端到端复验。
