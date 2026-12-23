# Task / 子任务 T05：windows-packaging-and-update

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 1，D01 / D08 / D09）；频道任务不适用。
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

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
