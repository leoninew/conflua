# Plan / 计划：desktop-package-dedup-and-hygiene

最后修改时间: 2026-12-20 16:56:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261220-desktop-package-dedup-and-hygiene.md](../intent/20261220-desktop-package-dedup-and-hygiene.md)（`Accepted`）
- 对应验收编号：A01、A02、A03

## Technical decisions / 技术设计与决策

1. **Windows 共享单份 `PYZ` 机制（对应 A01）**：
   - 现状调查：`packaging/conflua.spec` 构建 `conflua.exe`（`console=False`）与 `_internal/conflua-cli.exe`（`console=True`）时把同一个 `PYZ(desktop.pure)` 分别嵌入两个 `EXE`，且 `desktop_update/archive.py`、`hosted.py`、`packaging/conflua_com.cs` 和 `scripts/binary.py` 均依赖这两个入口及各自 PE 子系统。
   - 方案选择：保留两个入口 EXE 与 PE 子系统不变；将 `PYZ(desktop.pure)` 输出的独立 `ZlibArchive` 作为数据文件收集到 `_internal/conflua.pyz`，两个 Windows `EXE` 均传入空 `empty_pyz = PYZ([])`，并在 `desktop.scripts` 之前（紧接 `pyiboot01_bootstrap` 之后）注入极薄 runtime hook `packaging/pyi_rth_shared_pyz.py`。
   - 启动时序保障：`pyi_rth_shared_pyz.py` 使用 `pyimod01_archive.ZlibArchiveReader(os.path.join(sys._MEIPASS, "conflua.pyz"), start_offset=0, check_pymagic=True)` 挂载共享归档，替换 `pyimod02_importers.pyz_archive`，清空 `_pyz_tree` 与 `sys.path_importer_cache` 中已缓存的 `PyiFrozenFinder` 引用，随后补调 `pyimod03_ctypes.install()`（因 `pyiboot01_bootstrap` 首次调用时 `ctypes` 尚未位于空 `PYZ` 中）。
   - macOS 影响：macOS 仅有一个 `Conflua.app/Contents/MacOS/conflua` 入口，保留标准内嵌 `PYZ`，零结构变更。
   - 恢复安排：如出现回退需求，只需在 `packaging/conflua.spec` 将两个 Windows `EXE` 恢复为传入 `pyz` 并移除 `shared_pyz_hook` 与 `conflua.pyz` 数据项即可。

2. **精准排除 dev/构建期泄漏依赖（对应 A02）**：
   - 通过对比 `conflua[desktop,postgres]` 展开后的真实运行时闭包与 `.venv` 全量安装表，并结合 `build/pyinstaller/conflua/xref-conflua.html` 与 `site-packages` 源码核查，确认以下泄漏链均属可选/dev 插件导入：
     - `pydantic.mypy` / `pydantic.v1.mypy` → `mypy` → `ast_serialize` / `librt`
     - `mako.ext.pygmentplugin`（`try/except ImportError`）与 `httpx2._main`（延迟 CLI 入口）→ `pygments`（仅 `pytest` 依赖）
     - `cffi._shimmed_dist_utils`（Python 2.6 回退与编译期扩展）与 `dynaconf.vendor.click.decorators`（`try/except ImportError`）→ `setuptools` / `pkg_resources` / `packaging`（仅 `pyinstaller`/`pytest`/`build` 依赖）
     - `anyio._backends._asyncio`（`try/except ImportError`）→ `_pytest.outcomes`
   - 注意事项：Python 3.12 中 `PyInstaller` 内置 `pre_safe_import_module/hook-distutils.py` 会把 `distutils` 别名为 `setuptools._distutils`；因此不把 `"distutils"` 写入 `excludes`，仅排除 `"setuptools"` 即可避免 `ValueError: Target module "distutils" already imported as ExcludedModule` 冲突并彻底排除 `setuptools._distutils`。
   - 同步核对 `uv.lock` 与 `webview/platforms/cocoa.py`，确认 macOS 运行时（`pyobjc` / `Cocoa`）不依赖上述排除项。

3. **打包卫生与防回退校验（对应 A03）**：
   - `scripts/binary.py`：在 `validate_package` 中增加 Windows `_internal/conflua.pyz` 存在性校验，以及 `runtime` 目录（Windows `_internal` / macOS `Contents/Frameworks`）中禁止 dev 目录与对应 `.dist-info`（使用 `removesuffix(".dist-info").rpartition("-")[0]` 解析包名）校验。
   - 新增 `validate_pyz_hygiene(package, system)` 并在 `main()` 接入：Windows 校验双 EXE 内嵌 `PYZ.pyz` 为空、`_internal/conflua.pyz` 含 `conflua` 且不含 dev 顶层模块；macOS 校验主程序内嵌 `PYZ.pyz` 含 `conflua` 且不含 dev 顶层模块。

## Implementation steps / 实施步骤

1. 新增 `packaging/pyi_rth_shared_pyz.py`，更新 `packaging/conflua.spec`（Windows 共享 `_internal/conflua.pyz` + 跨平台排除 dev/构建期依赖）。
2. 更新 `scripts/binary.py` 增加 `FORBIDDEN_DEV_PACKAGES`、`_internal/conflua.pyz` 与 `validate_pyz_hygiene` 校验，在 `tests/unit/packaging/test_binary.py` 补齐单测。
3. 在隔离目录 `build/pyinstaller-verify`（避开当前运行中的 `dist/conflua`）执行真实 Windows PyInstaller 构建、`scripts/binary.py` 校验打包、`scripts/binary.py --smoke`（CLI 三入口 + stdio MCP）、独立 SQLite `migrate` 冒烟与 `desktop_update.archive.validate_desktop_archive` 核对，随后清理临时构建目录。
4. 运行 `mypy`、`ruff` 与全量 `pytest`，确认全部通过后按授权暂存并提交。

## Tasks and coordination / 子任务与协调

本轮为单一小变更，不拆分子任务，直接由主会话完成实施、验证与提交。

- 方案修订、权威协调根与主责：`rev-1`、`D:/SourceCodes/mywork/conflua`、主责 `产品`（`0SK6AV8FR034R`）
- 阶段授权：频道 `0SK6ASA2M019W` `seq: 23`（实施精简）、`seq: 25`（SpecFlow 记录 + `dev-commit` 暂存与提交）

## Checks and review / 检查与审查记录

- 计划检查入口：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync mypy migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`，以及隔离目录 `pyinstaller` + `scripts/binary.py` + `scripts/binary.py --smoke`。
- 实际偏差与修正：首次打包试跑时发现 `excludes` 中直接列 `"distutils"` 与 PyInstaller Python 3.12 `hook-distutils.py` 别名机制冲突，移除 `"distutils"`（保留 `"setuptools"`）后构建与冒烟一次通过；单测同步捕获 `.dist-info` 包名解析需用 `rpartition("-")` 兼容含连字符的 `ast-serialize-0.13.1.dist-info`，已一并修正。
