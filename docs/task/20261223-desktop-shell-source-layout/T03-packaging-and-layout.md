# Task / 子任务 T03：packaging-and-layout

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-desktop-shell-source-layout.md)、[计划](../../plan/20261223-desktop-shell-source-layout.md)（修订 1，D04 / D05）；频道任务不适用。
- 交付目标与验收：
  - `packaging/` 按外壳分目录，构建脚本与测试路径同步，制品名称与目录布局不变（A01、A05）。
  - 落位 `desktop/README.md`，在 `docs/guide/` 中记录桌面源码结构、依赖方向与 Makefile 命名约定（A05）。
  - 门禁与打包冒烟全绿（A06）。
- 可写范围与前置依赖：
  - 可写：`packaging/`、`scripts/desktop_build.py`、`tests/unit/packaging/`、新建 `desktop/README.md`、`docs/guide/windows-desktop.md`、`docs/guide/macos-desktop.md`、`Makefile`（仅帮助文本与路径，如需要）、`CONTRIBUTING.md` / `README*.md` 中涉及 `packaging/` 路径的段落（如有）。
  - 不可写：`src/conflua/**` 逻辑、`web/`、`mobile/`、`.github/workflows/`（除非核对发现确有路径引用）。
  - 前置依赖：T01（文档需引用最终模块路径；打包冒烟需包含 T01 改动）。
- 实施步骤与检查入口：
  1. `git mv packaging/conflua.spec packaging/conflua_com.cs packaging/pyi_rth_shared_pyz.py packaging/pywebview/`；删除残留的 `packaging/__pycache__`（未纳入版本控制则忽略）。
  2. `conflua.spec`：仓库根计算由 `Path(SPECPATH).parent` 改为 `Path(SPECPATH).parents[1]`，`pyi_rth_shared_pyz.py` 路径改为 `root / "packaging" / "pywebview" / ...`；`Analysis` 入口、`hiddenimports`、资源清单与产物名称保持不变（若 T01 引入了仅运行时导入的模块，在此补充 `hiddenimports`）。
  3. `scripts/desktop_build.py`：`SHIM_SOURCE`、`PYINSTALLER_SPEC` 指向 `packaging/pywebview/`；`tests/unit/packaging/test_desktop_build.py` 同步路径断言。
  4. 全仓核对 `packaging/` 引用（`rg "packaging[/\\\\]" --glob "!web/node_modules"`），覆盖 `Makefile`、`.github/workflows/`、`Dockerfile*`、`.gitignore`、`docs/`、`README*`、`CONTRIBUTING.md`。
  5. 新建 `desktop/README.md`：说明本目录预留给 Tauri 2 外壳，列出计划结构（`Cargo.toml`、`tauri.conf.json`、`capabilities/`、`src/`、`icons/`）、归属意图 `20261223-tauri-desktop-shell`、预定 Makefile 目标 `desktop-tauri-dev` / `desktop-tauri-build` / `desktop-tauri-smoke`。
  6. 更新 `docs/guide/windows-desktop.md` 与 `docs/guide/macos-desktop.md`：增加“源码结构”小节，描述 `bootstrap/desktop/host` 与 `bootstrap/desktop/pywebview` 的职责、依赖方向、`web/src/services/shell/` 适配层、`packaging/pywebview/` 与 `desktop/` 的位置；替换文中旧模块或旧打包路径。
  7. **检查**：`make check`、`make test`；Windows 上 `make desktop-build` 与 `make desktop-smoke`，确认产物名称 `conflua-<version>-windows-x64` 与目录布局（`conflua.exe`、`conflua-cli.exe`、`_internal/`、`_internal/conflua.pyz`）与调整前一致；对产物执行计划中的人工冒烟清单。
  - 注意：`make desktop-build` 依赖前端构建与 T02 改动，集成验收时应在 T01、T02 均合入后执行一次完整打包。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `1baca124`（未提交，未动 `web/`）。
- 实际变更与偏差：
  - 使用 `git mv` 将 `packaging/conflua.spec`、`packaging/conflua_com.cs`、`packaging/pyi_rth_shared_pyz.py` 移至 `packaging/pywebview/`，并清理残留的 `packaging/__pycache__`。
  - `packaging/pywebview/conflua.spec`：`root` 改为 `Path(SPECPATH).parents[1]`，`pyi_rth_shared_pyz.py` 路径改为 `root / "packaging" / "pywebview" / "pyi_rth_shared_pyz.py"`；`Analysis` 入口、`hiddenimports`、资源清单与产物名不变（T01 新增包均为静态导入，无需新增 `hiddenimports`）。
  - `scripts/desktop_build.py`：`SHIM_SOURCE` 与 `PYINSTALLER_SPEC` 指向 `packaging/pywebview/`。
  - `tests/unit/packaging/test_desktop_build.py`：同步 `pyi_rth_shared_pyz.py` 与 `packaging/pywebview/conflua.spec` 路径断言（未删减断言）。
  - 新增 `desktop/README.md`，说明 Tauri 2 预留目录结构、归属意图 `20261223-tauri-desktop-shell`、与 `packaging/pywebview/` 及 `bootstrap/desktop/{host,pywebview}/` 的关系，以及预留 Makefile 目标 `desktop-tauri-dev` / `desktop-tauri-build` / `desktop-tauri-smoke`。
  - 更新 `docs/guide/windows-desktop.md` 与 `docs/guide/macos-desktop.md`，增加「源码结构」小节，记录 `bootstrap/desktop/{host,pywebview}`、`web/src/services/shell/`、`packaging/pywebview/`、`desktop/` 与 Makefile 命名约定。
  - `Makefile`：仅将帮助文本分组标题 `Desktop:` 改为 `Desktop (PyWebView):`，未改动任何目标名称或行为，也未提前添加 `desktop-tauri-*` 目标。
  - 全仓核对 `.github/`、`Makefile`、`Dockerfile*`、`.gitignore`、`README*.md`、`CONTRIBUTING.md`、`docs/guide/`、`scripts/`：除上述已更新处外无其他 `packaging/` 旧路径引用；`docs/archives/` 与 `docs/verification/` 为历史归档记录未改动。
- 检查结果：
  - `rg -n "packaging[/\\\\]" .`（排除 `web/node_modules`、`.venv` 及历史/过程文档）：仅命中 `desktop/README.md`、`docs/guide/{windows,macos}-desktop.md`、`tests/unit/packaging/test_desktop_build.py` 中的新路径 `packaging/pywebview/`。
  - `git diff -M --stat HEAD -- packaging/ scripts/ tests/unit/packaging/ desktop/ docs/guide/ Makefile`：3 个 `packaging/` 文件全部识别为重命名（`R`/`RM`）。
  - `uv run --locked --no-sync ruff check`：通过（All checks passed!）。
  - `uv run --locked --no-sync ruff format --check`：通过（1274 files already formatted）。
  - `uv run --locked --no-sync mypy src tests`：通过（Success: no issues found in 516 source files）。
  - `uv run --locked --no-sync mypy scripts/desktop_build.py`：通过（Success: no issues found in 1 source file）。
  - `uv run --locked --no-sync pytest tests/unit/packaging/`：通过（140 passed in 4.43s）。
  - `make desktop-build` 与 `make desktop-smoke`：**待集成后跑**（当前前端 T02 / 频道任务 T3 仍为 `in_progress`，按指示留待集成验收统一执行）。
- 风险与阻塞：无代码阻塞；待 T02 交付后由验收统一运行 `make desktop-build`、`make desktop-smoke` 与人工冒烟。
