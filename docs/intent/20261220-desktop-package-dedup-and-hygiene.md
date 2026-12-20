# Intent / 意图：desktop-package-dedup-and-hygiene

最后修改时间: 2026-12-20 16:56:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 在评估桌面端单文件二进制体积（频道 `0SK6ASA2M019W` `seq: 21`–`22`）时，实测发现当前桌面打包存在两类与功能无关的冗余：
  1. **Windows 双 EXE 重复内嵌 `PYZ`**：`packaging/conflua.spec` 在 Windows 上分别构建 GUI 入口 `conflua.exe`（`console=False`）与内部 CLI 入口 `_internal/conflua-cli.exe`（`console=True`），两者各自内嵌了一份完整的 `PYZ.pyz`（16.50 MiB），造成安装包与解压目录直接多出约 16.5 MiB 重复字节码。
  2. **dev/构建期依赖意外混入**：由于 `Makefile` 使用 `uv sync --all-groups --all-extras --locked` 在包含 `dev` 依赖组的虚拟环境中运行 PyInstaller，且 `packaging/conflua.spec` 未排除 dev/构建期包，导致 `mypy`、`ast_serialize`、`librt`、`pygments`、`setuptools`、`packaging`、`_pytest` 等非运行时依赖通过可选/插件导入链进入冻结产物。
- 目标：在不切换单文件打包、不过分裁剪正常运行时依赖的前提下，消除 Windows 双 `PYZ` 重复打包，排除已核实的 dev/构建期泄漏依赖，并补齐打包防回退校验与单元测试。

## Scope / 范围

- **纳入范围**：
  - `packaging/conflua.spec` 与新增 `packaging/pyi_rth_shared_pyz.py`：Windows 两个可执行入口共享单份 `_internal/conflua.pyz`；跨平台排除已核实的 dev/构建期泄漏依赖。
  - `scripts/binary.py` 与 `tests/unit/packaging/test_binary.py`：校验 Windows `_internal/conflua.pyz`、双 EXE 空内嵌 `PYZ` 与 Windows/macOS 零 dev 依赖泄漏。
- **明确不纳入**：
  - 暂不推进 PyInstaller `--onefile` 单文件打包。
  - 不裁剪正常运行时功能依赖（保留 `PIL`、`_avif`、`psycopg[binary]`、`cryptography`、`pywebview`、`sqlalchemy`、`alembic`、`mcp` 等，不强拆三方 wheel 内各自的 OpenSSL）。
  - 不改变现有 `onedir` / `Conflua.app` 目录布局与对外入口（保留 `conflua.exe`、`conflua.com`、`_internal/conflua-cli.exe`，保持与既有桌面自动更新器 `desktop_update/archive.py` 完全兼容）。

## Acceptance criteria / 验收标准

- A01：Windows 打包产物保持 `conflua.exe`（PE 子系统 2）、`conflua.com`、`_internal/conflua-cli.exe`（PE 子系统 3）入口布局不变，且两份 EXE 内嵌 `PYZ.pyz` 为空（0 模块），共用唯一一份 `_internal/conflua.pyz`；三入口 CLI、`--smoke`（stdio MCP）、独立 SQLite `migrate` 与 `validate_desktop_archive` 均通过。
- A02：Windows 与 macOS 打包配置排除经导入链核实的 dev/构建期依赖（`mypy`/`mypyc`/`mypy_extensions`/`ast_serialize`/`librt`/`pytest`/`_pytest`/`pluggy`/`iniconfig`/`pygments`/`setuptools`/`pkg_resources`/`_distutils_hack`/`packaging`/`PyInstaller`/`altgraph`/`pefile`/`ruff`/`build`/`pyproject_hooks`），不破坏任何正常运行时模块导入，且不包含 `distutils` 别名冲突。
- A03：`scripts/binary.py` 在打包与 `--smoke` 时自动拦截缺失 `_internal/conflua.pyz`、Windows EXE 重复内嵌 `PYZ` 以及 `_internal`/`Contents/Frameworks` 或 `PYZ` 中出现 dev 依赖泄漏，配套单测覆盖并全部通过。

## Workload and decomposition / 工作量与拆分

- 本次变更为聚焦于打包配置、校验脚本与单测的小范围改动（4 个文件），共享单一实现上下文与本地构建验证闭环，无需拆分子任务，使用单一意图、计划与验证文档记录。

## Questions and decisions / 未决问题与决定

- D01：是否同步推进单文件二进制或激进裁剪 `Pillow`/`psycopg`/OpenSSL？
  - 决定：否。用户在频道 `0SK6ASA2M019W` `seq: 23` 明确指示仅处理重复打包与意外混入的依赖，不必为追求体积过分裁剪，暂不推进单文件打包。

## Risks and review / 风险与审查记录

- 剩余风险：本机为 Windows x64，无法直出 macOS `.app` 产物；macOS 侧的 `excludes` 与 `validate_pyz_hygiene` 路径已通过 `uv.lock`、`webview/platforms/cocoa.py` 依赖核对与单元测试覆盖，真实 macOS 构建需在后续 CI（`Build desktop`）中复核。
- 授权来源：频道 `0SK6ASA2M019W` `seq: 23`（用户指示处理重复打包与意外混入依赖）、`seq: 25`（用户指示按 SpecFlow 记录任务后按 `dev-commit` 暂存并提交）。
