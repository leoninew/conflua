# Task / 子任务 T01：backend-pywebview-retirement

最后修改时间: 2026-12-24 08:57:40

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261224-pure-tauri-release.md`、`docs/plan/20261224-pure-tauri-release.md`（修订 1），对应频道任务 `T2`（负责人：`后端开发`）。
- **交付目标与验收**：彻底清除后端源码、依赖与单元测试中的 PyWebView 遗留并精简 `host/update/`（归属 `A01`、`A03`、`A05`）。
- **可写范围与前置依赖**：
  - 无前置依赖，基线 `develop` @ `a49d3cf0`（注意主责已将生产 minisign 公钥写入 `desktop/tauri.conf.json`，**不要触碰** `desktop/**`、`web/**`、`packaging/**`、`scripts/**`、`Makefile`、`.github/**`、`docs/guide/**`、`help/**`、`mobile/**`）。
  - 可写文件边界：
    - 删除：`src/conflua/bootstrap/desktop/pywebview/**`、`src/conflua/desktop.py`、`tests/unit/bootstrap/desktop/pywebview/**`、`tests/unit/packaging/test_desktop_entrypoint.py`；
    - 修改：`pyproject.toml`、`uv.lock`、`src/conflua/bootstrap/desktop/host/**`、`src/conflua/bootstrap/remote_access.py`、`tests/unit/bootstrap/**`、`tests/unit/interfaces/test_agent_setup_routes.py` 及本任务文档。
- **实施步骤与关键约束**：
  1. 删除上述 PyWebView 目录、入口文件及专属测试；
  2. 从 `pyproject.toml` 移除 `[project.optional-dependencies]` 下的 `desktop = ["pywebview==6.2.1"]`（保留 `postgres`），执行 `uv lock && uv sync --all-groups --all-extras --locked` 同步 `uv.lock`；
  3. 清理 `src/conflua/bootstrap/desktop/host/` 与 `src/conflua/bootstrap/remote_access.py`：
     - 移除 `attach_window`、`_LegacyEvaluateJsEventSink`、`wrap_window_event_sink` 等仅服务 PyWebView 的遗留适配；
     - 清理 `desktop_api.py` / `lifecycle.py` / `tray.py` 中无效的 PyWebView 注释或死参数（保留 Tauri 使用的 `render_tray_icon_bytes`、`_resolve_tray_icon_path` 与 `DesktopShellService` 全部 `/local/desktop/*` 能力）；
     - 精简 `src/conflua/bootstrap/desktop/host/update/`：
       - 移除 `ShellEdition` / `"pywebview"` 轨道逻辑，固定按 Tauri 产物（`conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256`）与 macOS `Conflua.app/Contents/Resources/backend/conflua-cli` 布局校验；
       - 移除不再发布的 Windows 便携 ZIP 原地替换脚本（`apply-update-*.ps1`）与 Windows NSIS 桥接脚本（`bridge-install-*.ps1`、`expected_desktop_nsis_asset_name`、`validate_nsis_installer`、`write_portable_migration_marker`、`launch_windows_nsis_bridge`）；
       - **必须保留** `portable-migration.json` 读取与关闭能力（`PORTABLE_MIGRATION_FILENAME`、`detect_current_install_dir`、`read_portable_migration_marker`、`dismiss_portable_migration_marker`），保障从 `v0.237.1` 便携版升级到 NSIS 安装版的用户首次启动仍可读取/消除迁移提示；
       - macOS `detect_desktop_target()` 与 `detect_install_capability()` 保持完整支持（识别 `Conflua.app`、App Translocation、目录可写性与 `apply-update-<ver>.sh` 原地替换）；Windows 下 `detect_desktop_target()` 返回 `None`（安装版走 Tauri 原生 updater，开发态不误报异常且不影响 `sidecar` 正常启动与 `/local/desktop/shell` 响应）；
       - 保留 `tests/unit/bootstrap/desktop/test_layering.py` 防回归禁止导入 `webview`/`clr`/`pythonnet`/`System`/`AppKit`/`conflua.bootstrap.desktop.pywebview`。
  4. 清理并迁移 `tests/unit/bootstrap/desktop/host/{test_api,test_sidecar,test_update,test_window_state}.py`、`tests/unit/bootstrap/test_remote_access.py`、`tests/unit/interfaces/test_agent_setup_routes.py` 中对 `pywebview` 的引用与旧用例，确保保留并覆盖 macOS Tauri 更新器与 `portable-migration.json` 用例。
- **必跑检查**：
  - `uv run --locked --no-sync mypy src tests/unit/bootstrap tests/unit/interfaces`
  - `uv run --locked --no-sync ruff check src tests/unit/bootstrap tests/unit/interfaces`
  - `uv run --locked --no-sync ruff format --check src tests/unit/bootstrap tests/unit/interfaces`
  - `uv run --locked --no-sync pytest tests/unit/bootstrap tests/unit/interfaces`
  - 注意：`tests/unit/packaging/test_desktop_build.py` 由 `T03` 同步修改，本任务先跑上述范围测试，合流后统一跑全仓。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录（分支 `develop`，基线 `a49d3cf0`；未触碰 `desktop/**`、`web/**`、`packaging/**`、`scripts/**`、`Makefile`、`.github/**`、`docs/guide/**`、`help/**`、`mobile/**` 及 `tests/unit/packaging/{test_desktop_build,test_desktop_restart,test_release}.py`）。
- 实际变更与偏差（共 36 个文件，`+672 / -5996`）：
  1. 已删除：`src/conflua/bootstrap/desktop/pywebview/**`（7 文件）、`src/conflua/desktop.py`、`tests/unit/bootstrap/desktop/pywebview/**`（3 文件）、`tests/unit/packaging/test_desktop_entrypoint.py`。
  2. 依赖清零：`pyproject.toml` 移除 `[project.optional-dependencies].desktop = ["pywebview==6.2.1"]`（保留 `postgres`）；执行 `uv lock && uv sync --all-groups --all-extras --locked` 同步 `uv.lock`，已卸载 `pywebview`、`pythonnet`（从 lock 移除）、`clr-loader`、`pyobjc-*`、`bottle`、`proxy-tools`、`qtpy` 等传递依赖（注：`uv lock` 显示 `Removed pythonnet v3.2.1`，`uv sync` 本机 macOS 卸载 10 个包）。
  3. 宿主与远程访问清理：
     - `src/conflua/bootstrap/desktop/host/events.py` 移除 `_REMOTE_ACCESS_UPDATED_SCRIPT`、`_LegacyEvaluateJsEventSink`、`wrap_window_event_sink` 及未用 `logger`；
     - `src/conflua/bootstrap/remote_access.py` 与 `host/update/manager.py` 移除 `attach_window`（保留 `attach_event_sink`）；
     - `host/desktop_api.py`、`host/lifecycle.py`、`host/tray.py` 清理 PyWebView/WinForms 过时注释，保留 `render_tray_icon_bytes`、`_resolve_tray_icon_path`、`DesktopShellService` 全部 `/local/desktop/*` 路由以及 D02 `webviewDataDir` 契约；
     - `host/sidecar.py` 移除 `ShellEdition` 导入与参数透传，保留 `SUPPORTED_SHELLS = frozenset({"tauri"})` 与 `updater_mode` 机制。
  4. `host/update/` 精简为纯 macOS Tauri `.app` 原地替换：
     - `release.py`：移除 `ShellEdition`、`AssetKind`、`expected_desktop_nsis_asset_name`；`DesktopPlatformTarget` 限定 `system: Literal["macos"]`、`architecture: Literal["amd64", "arm64"]`；`detect_desktop_target()` 在 `win32`/`linux` 返回 `None`；仅匹配 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` 及 `.sha256`；
     - `archive.py`：移除 `shell_edition` 与 Windows 分支，仅校验并解压 macOS `Conflua.app`（必含 `Contents/MacOS/conflua`、`Contents/Info.plist`、`Contents/Resources/backend/conflua-cli`、`Contents/Resources/backend/_internal/`）；
     - `bridge.py`：移除 `MAX_NSIS_INSTALLER_BYTES`、`validate_nsis_installer`、`write_portable_migration_marker`、`build_windows_nsis_bridge_script`、`launch_windows_nsis_bridge`，完整保留 `PORTABLE_MIGRATION_FILENAME`、`detect_current_install_dir`、`read_portable_migration_marker`、`dismiss_portable_migration_marker`；
     - `installer.py`：移除 Windows `detect_install_capability` 分支、`_ps_quote`、`_resolve_windows_powershell`、`_windows_updater_creation_flags`、`build_windows_updater_script` 及 `launch_external_updater` 的 Windows 分支，完整保留 macOS `.app` / App Translocation / 目录可写性检测、`apply-update-<ver>.sh` 原地替换脚本及跨平台 `_open_file_location`；
     - `operations.py`、`state.py`、`manager.py`、`transport.py`、`__init__.py`：同步移除 `shell_edition`、`asset_kind == "nsis"`、`bridge-install-`、`validate_edition_archive`、`verify_and_launch_nsis_bridge`、`attach_window` 等遗留逻辑与导出。
  5. 测试与防回归：
     - `tests/unit/bootstrap/desktop/test_layering.py` 在 `FORBIDDEN_PREFIXES` 中补齐 `"pythonnet"`，保留其余禁止导入规则；
     - 清理 `test_api.py`、`test_sidecar.py`、`test_window_state.py`、`test_remote_access.py` 中 PyWebView 引用（`test_api.py` 改为直接写入 `portable-migration.json` 验证读取/抑制/消除契约；`test_sidecar.py` 保留 `shell="pywebview"` 拒绝断言）；
     - `tests/unit/interfaces/test_agent_setup_routes.py` 将 `on_agent_install_succeeded` 注入测试迁移至 `prepare_desktop_host(...)`；
     - 重写 `tests/unit/bootstrap/desktop/host/test_update.py`，覆盖 macOS Tauri 产物筛选、布局防混校验、SHA-256 校验、缓存重校验、限流/重试/超时、`apply-update-<ver>.sh` 生成与启动、非死锁事件推送、`portable-migration.json` 读写消除及旧符号清零断言。
- 检查结果：
  - `uv lock && uv sync --all-groups --all-extras --locked`：exit 0，Resolved 75 packages，卸载 `pywebview==6.2.1` 等 10 个包；
  - `uv run --locked --no-sync mypy src tests/unit/bootstrap tests/unit/interfaces`：`Success: no issues found in 421 source files`；
  - `uv run --locked --no-sync ruff check src tests/unit/bootstrap tests/unit/interfaces`：`All checks passed!`；
  - `uv run --locked --no-sync ruff format --check src tests/unit/bootstrap tests/unit/interfaces`：`421 files already formatted`；
  - `uv run --locked --no-sync pytest tests/unit/bootstrap tests/unit/interfaces`：`426 passed in 15.61s`；
  - `git diff --check`（本任务可写范围）：exit 0；
  - 范围内残留扫描（`src`、`pyproject.toml`、`uv.lock`、`tests/unit/bootstrap`、`tests/unit/interfaces/test_agent_setup_routes.py`）：业务代码与依赖零 `pywebview` / 旧更新器符号残留，仅剩 Python logger 名（`conflua.desktop*`）及 `test_layering.py` / `test_sidecar.py` / `test_update.py` 防回归断言。
- 风险与阻塞：无。待 `T02`–`T04` 合流后由主责/`T05` 统一执行全仓 `make check`、`make test`（含 `tests/unit/packaging/`）及 macOS 打包冒烟。
