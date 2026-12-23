# Task / 子任务 T05：windows-packaging-and-update

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 2，D01 / D08 / D09）；频道任务不适用。
- 交付目标与验收：
  - 产出 Windows x64 Tauri 制品 `conflua-<ver>-windows-x64-tauri.zip`（扁平同名布局）并接入 CI 与 Release（A08）。
  - `desktop_update` 按外壳版本选择资产并协调外壳进程退出，Tauri 版只升级到 Tauri 制品（A03）。
- 可写范围与前置依赖：
  - 可写：`packaging/tauri/`（新增后端 PyInstaller spec 与运行时钩子）、`scripts/desktop_build.py`、`Makefile`、`.github/workflows/build-desktop.yml`、`src/conflua/bootstrap/desktop/host/update/`（`release.py`、`installer.py`、`manager.py`）、`src/conflua/bootstrap/desktop/host/sidecar.py`（传入 `shell_edition` 与外壳 PID）、`tests/unit/packaging/`、`tests/unit/bootstrap/test_desktop_update.py`。
  - 不可写：`desktop/src/**`（外壳行为归 T03，若需外壳传参调整则与 T03 协调）、`web/`、`mobile/`。
  - 前置：T02、T03。
- 实施步骤与检查入口：
  1. **后端 spec**：`packaging/tauri/backend.spec` 只产出 `conflua-cli.exe` + `_internal/`，排除 `webview`、`clr` / pythonnet 及现有 spec 中已排除的开发依赖；复用共享 PYZ 钩子思路或直接内嵌，以体积与启动时间实测择优并记录。
  2. **制品组装**：`scripts/desktop_build.py --edition tauri`：构建 `web/dist` → PyInstaller 后端 → `cargo tauri build --no-bundle`（或等效 `cargo build --release`）→ 组装扁平目录 → ZIP 与 `.sha256`；命名 `conflua-<version>-windows-x64-tauri`；保留 `--check-version` 等现有参数语义；PyWebView 构建路径不变。
  3. **Makefile**：新增 `desktop-tauri-dev`（构建前端并以 `CONFLUA_DESKTOP_HOST_CMD` 指向源码宿主运行 `cargo tauri dev`）、`desktop-tauri-build`、`desktop-tauri-smoke`（CLI 与 stdio MCP 冒烟 + sidecar 握手冒烟：启动 `conflua-cli.exe desktop-host` 收到 `ready` 后请求 `/static/` 并优雅关闭）；`make help` 同步。
  4. **更新版本区分**：宿主保存 `shell_edition`；`release.py` 资产名在 `tauri` 时为 `conflua-{version}-{suffix}-tauri.zip`；`installer.py` Windows 脚本新增等待外壳 PID 退出（PID 由外壳经 `--parent-pid` 提供），完成后仍启动 `conflua.exe`；`detect_install_capability` 对 Tauri 布局同样通过 `_internal` 检测（`sys.executable` 为 `conflua-cli.exe`）。
  5. **CI**：`build-desktop.yml` 新增 Windows Tauri 任务（安装 Rust stable、`Swatinem/rust-cache`、`make desktop-tauri-build` + `make desktop-tauri-smoke`、制品名校验）；release 任务的资产列表加入 Tauri ZIP 与 `.sha256`；现有三平台任务不变。
  6. **测试**：资产匹配（PyWebView 不匹配 `-tauri`、Tauri 不匹配无后缀）、更新脚本包含外壳 PID 等待、`desktop_build.py` 的 Tauri 路径单测。
  7. **检查**：`make check`、`make test`、`make desktop-build && make desktop-smoke`、`make desktop-tauri-build && make desktop-tauri-smoke`；用本地构造的两个 Tauri 版本号实测一次 `desktop_update` 原地升级。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `a6c3f2b2`（未提交，未动 `desktop/src/**`、`web/`、`mobile/`）。
- 实际变更与偏差：
  - 新增 `packaging/tauri/backend.spec`：入口 `src/conflua/cli.py`，隐藏导入 `conflua.bootstrap.desktop.host.sidecar`（连同 uvicorn/psycopg/migration_sql），显式排除 `webview`、`clr`、`pythonnet`、`clr_loader`、`bottle`、`proxy_tools`、`conflua.bootstrap.desktop.pywebview` 与全部开发依赖；单 Python 可执行文件 `conflua-cli.exe`（`console=True`，PE subsystem 3）直接内嵌 `PYZ`（无双 EXE 重复 bytecode，免额外 runtime hook），资源布局与 PyWebView 一致。
  - 更新 `scripts/desktop_build.py`：新增 `--edition {pywebview,tauri}`（默认 `pywebview`，零回归），新增 `build_tauri_package()`（前端构建 → PyInstaller `packaging/tauri/backend.spec` 输出至 `dist/tauri/conflua/` → `cargo build --release --manifest-path desktop/Cargo.toml --locked` → 复制 `desktop/target/release/conflua.exe` 组装扁平目录）、`validate_package(..., edition="tauri")`（校验无 `webview`/`clr`/`pythonnet`、`conflua.exe` PE=2 + `conflua-cli.exe` PE=3、无多余 `.exe`/`.com`）、`validate_pyz_hygiene(..., edition="tauri")`（校验内嵌 PYZ 含 `conflua` 且零 `webview`/`clr`/`pythonnet`/dev 泄漏）、`smoke_tauri_sidecar()`（隔离临时 `USERPROFILE` + 精确 `Popen` 管控：`ready` → `/static/` 200 → 无令牌 `/local/desktop/shell` 403 → 带令牌 200 → `POST /local/desktop/shutdown` → `stopped` 退出码 0 + 日志零令牌泄露）及 `write_sha256_file()` 生成 `.sha256` 校验文件。
  - 更新 `Makefile`：新增 `desktop-tauri-dev`（构建前端并以 `CONFLUA_DESKTOP_HOST_CMD` 运行 `cargo run --manifest-path desktop/Cargo.toml --locked`）、`desktop-tauri-build`、`desktop-tauri-smoke` 及 `make help` 帮助文本；既有 `desktop-*` 目标保持不变。
  - 更新 `src/conflua/bootstrap/desktop/host/update/`（`release.py`、`archive.py`、`transport.py`、`installer.py`、`manager.py`、`__init__.py`）与 `src/conflua/bootstrap/desktop/host/sidecar.py`：
    - `ShellEdition = Literal["pywebview", "tauri"]`，`expected_desktop_asset_name` 在 Tauri 下精确匹配 `conflua-{version}-{suffix}-tauri.zip`，互不误选；`validate_desktop_archive` 在 Tauri Windows 下校验 `conflua/conflua.exe` + `conflua/conflua-cli.exe` + `conflua/_internal/*`。
    - `build_windows_updater_script` / `build_macos_updater_script` / `launch_external_updater` 新增 `extra_wait_pids`，Windows PowerShell 更新脚本等待 `$WaitPids`（sidecar PID + 外壳 PID）全部退出，并将 `(Join-Path $InstallDir 'conflua-cli.exe')` 纳入安装目录精确路径清理列表。
    - `sidecar.py` 向 `DesktopUpdateManager` 传入 `shell_edition=shell`、`shell_pid=parent_pid`，并绑定 `set_exit_trigger`（0.1s 缓冲后触发 `active_controller.request_shutdown(notify_offline=True)`，2026-12-23 13:59 主责复核时对齐 PyWebView `window.py:199` `confirm_exit(close_sessions=False)` 的下线通知语义，复跑 `ruff`/`mypy`/106 项定向 pytest 全通过）。已核对 `desktop/src/main.rs:203`：`RuntimeSidecarEvent::Stopped` 会自动调用 `perform_exit(app, state)` 退出外壳，无需外壳侧补改。
  - 更新 `.github/workflows/build-desktop.yml`：保留既有三平台 PyWebView `build` job 不变；新增 `build-windows-tauri` job（`dtolnay/rust-toolchain@stable` + `Swatinem/rust-cache@v2` + `cargo fmt/clippy/test` + `make desktop-tauri-build` + `make desktop-tauri-smoke` + 制品名与 `.sha256` 校验 + 上传 artifact）；`release` job 依赖 `[build, build-windows-tauri]` 并将 `conflua-$version-windows-x64-tauri.zip` 及 `.sha256` 纳入 Draft Release 资产。
  - 新增单测：`tests/unit/bootstrap/test_desktop_update.py`（版本资产隔离、Tauri/PyWebView 归档校验隔离、`conflua-cli.exe` 能力检测、`$WaitPids` 更新脚本与 `extra_wait_pids` 透传）及 `tests/unit/packaging/test_desktop_build.py`（`build_tauri_package` 步骤编排、Tauri 包结构与 PYZ 洁净度校验、`.sha256` 生成）。
  - 偏差说明：本机 PowerShell / Git Bash 未安装 GNU `make`，按 Makefile 配方逐条执行等效命令完成全量检查、打包与冒烟。
- 检查结果：
  - Python 门禁（等效 `make check` Python 部分）：`mypy src tests`（524 files）、`mypy migrations`（10 files）、`mypy scripts/*.py`（6 files）、`ruff check .`、`ruff format --check .`（1284 files）全部通过。
  - Web 门禁（等效 `make check` / `make test` Web 部分）：`typecheck`、`lint`、`format`、`vitest run`（181 files / 1171 passed）全部通过。
  - Python 单元测试（等效 `make test`）：`pytest tests/unit scripts/test_agent.py` **1659 passed in 59.96s**。
  - Tauri 打包与冒烟（等效 `make desktop-tauri-build && make desktop-tauri-smoke`）：
    - 产物 `dist/conflua-0.228.0-windows-x64-tauri.zip`（`45,475,024` 字节）与 `dist/conflua-0.228.0-windows-x64-tauri.zip.sha256`（`380a80686bf7f0439523dd0520f8b7a1978149c11271d8b87c6680ae2b977e8a`）。
    - 扁平目录 `dist/tauri/conflua/`：`conflua.exe`（14,491,136 字节，PE=2）、`conflua-cli.exe`（13,604,286 字节，PE=3）、`_internal/`（零 `webview`/`clr`/`pythonnet`/dev 泄漏）。
    - 冒烟通过：`Packaged Tauri CLI, stdio MCP, and sidecar handshake smoke checks passed`。
  - PyWebView 回归冒烟（等效 `make desktop-smoke`）：`Packaged CLI and stdio MCP smoke checks passed`。
  - 本地隔离双版本原地升级实测（`v0.228.0 → v0.229.0`，独立 temp 目录 + 双子进程精确 PID `39360`/`50052`）：PowerShell 更新脚本等待双 PID 退出后原子替换目录并清理暂存/更新目录，`updater.log` 输出 `Updater finished successfully`，未触碰宿主进程。
- 风险与阻塞：无代码阻塞；真实 GUI 窗口下的 Tauri 端到端交互冒烟与 CI 运行由 T06 集成验收覆盖。
