# Task / 子任务 T03：build-ci-release-convergence

最后修改时间: 2026-12-24 09:02:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261224-pure-tauri-release.md`、`docs/plan/20261224-pure-tauri-release.md`（修订 1），对应频道任务 `T4`（负责人：`构建发布`）。
- **交付目标与验收**：彻底移除 PyWebView 打包配置与构建/CI 分支，收回 Makefile 命令给 Tauri，将 Release 资产收敛为 11 项全必填且严格守住 `-tauri` 命名、`.sha256`、三平台 CI 门禁与 macOS `.p12` 签名红线（归属 `A01`、`A03`、`A04`、`A05`）。
- **可写范围与前置依赖**：
  - 无前置依赖，基线 `develop` @ `a49d3cf0`（注意主责已将生产 minisign 公钥写入 `desktop/tauri.conf.json`，**不要覆写或清空** `desktop/tauri.conf.json`）。
  - 可写文件边界：
    - 删除：`packaging/pywebview/**`；
    - 修改：`packaging/tauri/backend.spec`、`Makefile`、`scripts/desktop_build.py`、`scripts/desktop_restart.py`、`scripts/release.py`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`、`tests/unit/packaging/test_desktop_build.py`、`tests/unit/packaging/test_desktop_restart.py`、`tests/unit/packaging/test_release.py` 及本任务文档。
    - 禁止触碰：`src/**`、`web/**`、`desktop/**`、`pyproject.toml`、`uv.lock`、`docs/guide/**`、`help/**`、`README*.md`、`mobile/**`、`tests/unit/packaging/test_desktop_entrypoint.py`（由 `T01` 删除）。
- **实施步骤与关键约束**：
  1. 删除 `packaging/pywebview/`（`conflua.spec`、`conflua_com.cs`、`pyi_rth_shared_pyz.py`）；清理 `packaging/tauri/backend.spec` 中已删除的 `conflua.bootstrap.desktop.pywebview` 排除项（保留 `webview`/`clr`/`pythonnet`/Cocoa 防回归排除）；
  2. 收敛 `Makefile`：
     - 移除 `edition ?= pywebview` 与所有 `desktop-tauri-*` 目标与 `.PHONY` 声明；
     - `desktop-dev` / `desktop-build` / `desktop-bundle` / `desktop-smoke` / `desktop-restart` 直接指向 Tauri 实现（`desktop-dev` 带 `CONFLUA_PROFILE = $(profile)`）；
     - 同步更新 `make help` 摘要；
  3. 精简 `scripts/desktop_build.py` 与 `scripts/desktop_restart.py`：
     - 移除 `DesktopEdition`、`--edition`、`SHIM_SOURCE`、`PYINSTALLER_SPEC`、`SHARED_PYZ_NAME`、`build_desktop_package`、`build_windows_cli_shim`、`_windows_csc` 等 PyWebView 专属逻辑；
     - 本地打包目录收敛为 `dist/conflua`（Windows）与 `dist/Conflua.app`（macOS），PyInstaller 临时目录可沿用 `build/pyinstaller`；
     - **产物命名与平台行为红线**：
       - macOS `--build`：构建/组装 `dist/Conflua.app` → 签名（`.p12` / keychain / 规范 `ad-hoc`）→ 校验与 CLI 冒烟 → 归档 `dist/conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256`，向 `GITHUB_OUTPUT` 写入 `artifact_name`、`archive`、`sha256`；
       - Windows `--build`：构建 `dist/conflua/`（`conflua.exe`、`conflua-cli.exe`、`_internal/`）→ 校验与 PYZ 洁净检查与 CLI 冒烟（不生成已取消的 Windows 便携 Release ZIP，向 `GITHUB_OUTPUT` 可输出 `package`）；
       - Windows `--bundle`（支持 `--unsigned-bundle`）：生成签名 NSIS 安装包 `dist/conflua-<ver>-windows-x64-tauri-setup.exe` + `.sha256` + `.sig` + `dist/latest.json` + `dist/latest.json.sha256`，向 `GITHUB_OUTPUT` 写入 `installer`、`installer_sha256`、`installer_sig`、`latest_json`、`latest_json_sha256`；保留 `FORBIDDEN_TAURI_PACKAGES`（防回归黑名单）与 `validate_updater_manifest()`；
       - `--smoke`：校验 `dist/Conflua.app` 或 `dist/conflua/`，跑 CLI + stdio MCP + `smoke_tauri_sidecar`；
       - `desktop_restart.py` 移除 `--edition` 参数，统一针对 `dist/Conflua.app` 或 `dist/conflua` 停止、重建（保留 macOS 签名 env 透传）、校验并重启；
  4. 收敛 `scripts/release.py`：
     - `expected_release_asset_names(version)` 更新为 11 项全必填资产：
       - `conflua-<ver>-windows-x64-tauri-setup.exe`、`conflua-<ver>-windows-x64-tauri-setup.exe.sha256`、`conflua-<ver>-windows-x64-tauri-setup.exe.sig`、`latest.json`、`latest.json.sha256`
       - `conflua-<ver>-macos-amd64-tauri.zip`、`conflua-<ver>-macos-amd64-tauri.zip.sha256`
       - `conflua-<ver>-macos-arm64-tauri.zip`、`conflua-<ver>-macos-arm64-tauri.zip.sha256`
       - `conflua-<ver>-android.apk`、`conflua-<ver>-android.apk.sha256`
  5. 改造 `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`：
     - `build-desktop.yml` 移除 PyWebView `build` job；
     - 在 `build-windows-tauri` 与 `build-macos-tauri`（`amd64` / `arm64`）均完整运行 `make check` 与 `make test`（三平台 Python/Web/Rust 门禁零缺失，macOS `amd64` 保留静态 OpenSSL 配置与校验）；
     - `build-windows-tauri` 运行 `make desktop-build` + `make desktop-smoke` 后，检测 `TAURI_SIGNING_PRIVATE_KEY`：当 `RELEASE_TAG != ''` 且缺少签名 Secret 时直接失败（Fail-Fast），配置 Secret 时运行 `uv run --locked --no-sync python scripts/desktop_build.py --bundle --skip-web-build` 并校验 `latest.json`（保留 Python 3.12 `sys.modules[spec.name] = mod` 动态导入），发布时仅上传 NSIS 5 项资产（取消 Windows 便携 ZIP 上传）；
     - `build-macos-tauri` 沿用固定 `.p12` Secrets 临时文件解码 + `CONFLUA_MACOS_REQUIRE_SIGNED=1` + `if: always()` 清理，改调 `make desktop-build` + `make desktop-smoke`，保留 `-tauri.zip` + `.sha256` 命名与上传；
     - `release` job：`needs: [build-windows-tauri, build-macos-tauri]`，校验并上传 9 项桌面资产（Windows 5 项 + macOS 4 项），保持 Draft 门禁；
     - `.gitlab-ci.yml` 对齐纯 Tauri Windows 构建（`make desktop-build` / `make desktop-bundle` 对应 `conflua-<ver>-windows-x64-tauri-setup.exe` 或 `make desktop-smoke`）；
  6. 全面更新 `tests/unit/packaging/test_desktop_build.py`（删除第 531 行 `pywebview.launch` 旧导入与 PyWebView 用例，覆盖纯 Tauri 布局、macOS 签名、Windows NSIS bundle 与 `latest.json`）、`test_desktop_restart.py`、`test_release.py`（覆盖 11 项资产）。
- **必跑检查**：
  - `uv run --locked --no-sync mypy scripts/desktop_build.py scripts/desktop_restart.py scripts/release.py tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py tests/unit/packaging/test_release.py`
  - `uv run --locked --no-sync ruff check scripts/ tests/unit/packaging/`
  - `uv run --locked --no-sync ruff format --check scripts/ tests/unit/packaging/`
  - `uv run --locked --no-sync pytest tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py tests/unit/packaging/test_release.py`
  - Python 解析校验 `.github/workflows/build-desktop.yml`（YAML 语法、`release.needs`、无 PyWebView job、含 `make check`/`make test`）与 `.gitlab-ci.yml`、`make -n desktop-build`、`make -n desktop-bundle`、`make -n desktop-smoke`、`make -n desktop-restart`、`scripts/desktop_build.py --check-version`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：分支 `develop`，起始基线 `a49d3cf0`（未触碰 `desktop/tauri.conf.json` 与其他并行任务边界文件；主责预置的 `plugins.updater.pubkey` 保持原样）。
- 实际变更与偏差：
  - 删除 `packaging/pywebview/`（`conflua.spec`、`conflua_com.cs`、`pyi_rth_shared_pyz.py`）；清理 `packaging/tauri/backend.spec` 中已移除的 `conflua.bootstrap.desktop.pywebview` 排除项（保留 `webview`/`clr`/`pythonnet`/Cocoa 防回归黑名单）。
  - 收敛 `Makefile`：移除 `edition ?= pywebview` 与全部 `desktop-tauri-*` 目标/别名/帮助项；`desktop-dev`（保留 `CONFLUA_PROFILE = $(profile)`）、`desktop-build`、`desktop-bundle`、`desktop-smoke`、`desktop-restart` 直接指向 Tauri 实现。
  - 精简 `scripts/desktop_build.py`（`-268/+78` 行）与 `scripts/desktop_restart.py`（`-47/+19` 行）：移除 `DesktopEdition`、`--edition`、`SHIM_SOURCE`、`PYINSTALLER_SPEC`、`SHARED_PYZ_NAME`、`build_desktop_package`、`build_windows_cli_shim`、`_windows_csc` 与 `ZlibArchiveReader`；本地目录收敛为 `dist/conflua` / `dist/Conflua.app`（`build/pyinstaller`）；macOS `--build` 产出并校验 `dist/conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256`；Windows `--build` 构建并校验 `dist/conflua/`（不产便携 Release ZIP，向 `GITHUB_OUTPUT` 输出 `package`）；Windows `--bundle` 产出 `conflua-<ver>-windows-x64-tauri-setup.exe` + `.sha256` + `.sig` + `latest.json` + `latest.json.sha256`；保留 `FORBIDDEN_TAURI_PACKAGES`、`validate_updater_manifest()`、macOS `.p12`/keychain/规范 `ad-hoc` 签名链及 `desktop_restart.py` 中用于 Windows WebView2 的 `msedgewebview2.exe` 进程检测。
  - 收敛 `scripts/release.py`：`expected_release_asset_names()` 改为 11 项全必填资产（Windows NSIS 5 项 + macOS `amd64`/`arm64` `-tauri.zip`/`.sha256` 4 项 + Android `.apk`/`.sha256` 2 项）。
  - 改造 `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`：移除 PyWebView `build` job；在 `build-windows-tauri` 与 `build-macos-tauri`（`amd64`/`arm64`）完整运行 `make check` 与 `make test`；保留 macOS `amd64` 静态 OpenSSL 配置/校验与 `.p12` Secrets 签名 + `CONFLUA_MACOS_REQUIRE_SIGNED=1` + `if: always()` 清理；Windows job 在 `RELEASE_TAG != ''` 且缺 `TAURI_SIGNING_PRIVATE_KEY` 时 Fail-Fast，移除便携 ZIP 上传，签名打包后校验 5 项产物（含 `latest.json.sha256` 与 `sys.modules[spec.name] = mod` 动态导入 `validate_updater_manifest()`）；`release` job `needs: [build-windows-tauri, build-macos-tauri]`，严格校验并上传 9 项桌面资产及 4 份 `.sha256`（`sha256sum -c`），保留 Draft 门禁；`.gitlab-ci.yml` 对齐 `make desktop-build`、`make desktop-smoke`、`make desktop-bundle` 与 `conflua-<ver>-windows-x64-tauri-setup.exe` + `.sha256` 上传（`artifacts.paths` 含 5 项 NSIS 产物）。
  - 更新 `tests/unit/packaging/test_desktop_build.py`（删除 `pywebview.launch` 导入与旧用例 `test_start_webview_uses_padded_macos_icon_on_darwin`、`test_shared_pyz_runtime_hook_mounts_archive_and_reinstalls_ctypes`、`test_build_desktop_package_runs_web_before_hook_and_pyinstaller`；新增 Windows 无 ZIP `--build` 与 macOS `-tauri.zip`/`.sha256` `--build` CLI 测试；为 `test_build_validate_and_smoke_macos_tauri_app_bundle` 显式传入 `macos_signing=MacosSigningConfig(mode="adhoc")`，避免宿主机 `~/.conflua/data/conflua-macos-codesign.p12` 导致单测误触发真实 `.p12` 口令校验）、`test_desktop_restart.py`、`test_release.py`（11 项资产）。
  - 偏差说明：无契约偏差。`git diff --stat`（本任务 13 个文件）：`357 insertions(+), 1261 deletions(-)`。
- 检查结果：
  - `uv run --locked --no-sync mypy scripts/desktop_build.py scripts/desktop_restart.py scripts/release.py tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py tests/unit/packaging/test_release.py`：`Success: no issues found in 6 source files`（exit 0；含一条既有 `pyproject.toml` `dynaconf` unused section 提示）。
  - `uv run --locked --no-sync ruff check scripts/ tests/unit/packaging/`：`All checks passed!`（exit 0）。
  - `uv run --locked --no-sync ruff format --check scripts/ tests/unit/packaging/`：`13 files already formatted`（exit 0）。
  - `uv run --locked --no-sync pytest tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py tests/unit/packaging/test_release.py`：`109 passed in 2.12s`（exit 0）。
  - YAML 解析与断言校验 `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`：`YAML validation OK`（exit 0）。
  - `make -n desktop-dev` / `desktop-build` / `desktop-bundle` / `desktop-bundle unsigned=1` / `desktop-smoke` / `desktop-restart`：全部输出纯 Tauri 命令（exit 0）。
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`：`0.237.1`（exit 0）。
  - `git diff --check`（本任务路径）：无空白/格式问题（exit 0）。
  - 残留扫描（本任务范围）：仅保留 `packaging/tauri/backend.spec` 防回归注释、`test_desktop_build.py` 中拒绝 `conflua.com` 的负向断言，以及 `test_desktop_restart.py` 中 `"--edition" not in cmd` 的负向断言。
- 风险与阻塞：
  - 本机为 macOS arm64，未在此实测 Windows NSIS 打包、`make desktop-bundle` 及 GitHub Actions 三平台 CI 实跑；待并行任务合流推送后由 `windows-latest` / `macos-15-intel` / `macos-15` runner 闭环验证。
  - `.gitlab-ci.yml` 仅在 tag 推送触发，已对齐 `make desktop-bundle`；若 GitLab 侧使用该流水线，需确保 GitLab CI 变量同步配置 `TAURI_SIGNING_PRIVATE_KEY`（及口令，如加密），否则签名打包会按 Fail-Fast 语义失败。
