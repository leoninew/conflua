# Plan / 计划：macos-tauri-shell

最后修改时间: 2026-12-23 16:30:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[macos-tauri-shell](../intent/20261223-macos-tauri-shell.md)（Accepted），验收 A01–A05，决定 D01–D04。
- 前置：[tauri-desktop-shell](20261223-tauri-desktop-shell.md) 与第二段加固（`40a7a4d3`）完成；建议在 `tauri-updater-migration` 阶段提交后实施以避免脚本与 CI 冲突。
- 下游：[macos-tauri-signing](../intent/20261223-macos-tauri-signing.md) 在本计划交付且 Apple 开发者账号就绪后承接签名与公证。

## Technical decisions / 技术设计与决策

- **D01（sidecar 位置）**：Python 后端 onedir 放入 `Conflua.app/Contents/Resources/backend/`（`conflua-cli` + `_internal/`），外壳优先检查 `current_exe/../../Resources/backend/conflua-cli`（回退同目录 `conflua-cli` 与 `CONFLUA_DESKTOP_HOST_CMD`），避免与 `Contents/MacOS/` 签名规则冲突。
- **D02（进程生命周期）**：macOS 无 Job Object，由外壳优雅退出时发送 `POST /local/desktop/shutdown` + 关闭 stdin + 等待/kill 子进程，外壳异常崩溃时由 sidecar 1s `--parent-pid` 看门狗回收。
- **D03（macOS 平台行为）**：托盘启用模板图标适配亮暗菜单栏；监听 `RunEvent::Reopen` 响应 Dock 点击唤起主窗口；保留 `hydrate_macos_shell_environment` 在 sidecar 启动期执行；WKWebView 本地存储与 PyWebView 差异记入文档。
- **D04（更新兼容）**：`release.py` / `archive.py` / `installer.py` 支持 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip`（内含 `Conflua.app/Contents/MacOS/conflua` + `Contents/Resources/backend/conflua-cli`），`detect_install_capability` 识别从 `Contents/Resources/backend/conflua-cli` 运行时的外层 `.app` 路径。
- **D05（CI 隔离）**：`.github/workflows/build-desktop.yml` 新增 `build-macos-tauri` 矩阵（`macos-15-intel` amd64 + `macos-15` arm64），产出未签名 ZIP + `.sha256` 并仅上传为工作流 artifact（不进入 `release` job Draft 资产）。

## Implementation steps / 实施步骤

1. 在 `tauri-updater-migration` 阶段性提交后启动 T01。
2. 实施 Rust macOS 条件编译与资源路径解析、Python 更新与打包脚本、CI 矩阵与单测。
3. 推送分支至 GitHub 实跑 `build-macos-tauri`（amd64 / arm64）与既有全部任务。
4. 编写 `docs/verification/20261223-macos-tauri-shell.md` 完成验收并提交。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录 `D:/SourceCodes/mywork/conflua-tauri`（分支 `conflua/tauri`，基线 `ee3f6c86`）；用户于 2026-12-23 16:03 确认 G02–G04、16:28 采纳方案 A 独立拆分并先完成 Tauri 开发。父任务 `T23`（`0SM7BJQB409ZM`），拆分为并行实现 `T24`（外壳）/`T25`（打包/更新/CI）与独立验收 `T26`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T24`（外壳）、`T25`（打包/更新/CI）、`T26`（验收） | [T01-macos-bundle-and-parity](../task/20261223-macos-tauri-shell/T01-macos-bundle-and-parity.md) | `tauri-updater-migration` 提交（`ee3f6c86`） | macOS Tauri 未签名 `.app` 打包、平台对等、更新定位与双架构 CI 冒烟；A01–A05 |

## Checks and review / 检查与审查记录

- **门禁**：Python（`ruff`、`mypy`、`pytest`）、Web（`lint`/`format`/`typecheck`/`test`/`build`）、Rust（`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --locked`）；GitHub Actions `build-macos-tauri`（amd64/arm64）全绿且 `build-windows-tauri` 与三平台 PyWebView 零回归。
- **风险**：无本地 macOS 真机时，GUI 视觉、菜单栏托盘交互与 `Cmd` 快捷键以代码审计 + macOS CI 无头冒烟为证据，真机抽检在验证文档中标注。
