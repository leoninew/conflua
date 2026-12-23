# Task / 子任务 T01：macos-bundle-and-parity

最后修改时间: 2026-12-23 18:18:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-macos-tauri-shell.md)、[计划](../../plan/20261223-macos-tauri-shell.md)（修订 1，D01–D05）；频道任务 `T23`（父）/ `T24`（外壳）/ `T25`（打包更新 CI）/ `T26`（验收）。
- 交付目标与验收：CI 产出未签名的 macOS amd64 / arm64 Tauri 制品（`Conflua.app` 内嵌 sidecar）并通过无头冒烟；补齐 macOS 平台行为对等与 `desktop_update` 定位（A01–A05）。
- 可写范围与前置依赖：
  - 可写：`desktop/`（macOS 条件编译、`sidecar.rs` 资源路径解析、`tray.rs` 菜单栏模板图标、`main.rs` `RunEvent::Reopen`、`tauri.conf.json` 非签名 `bundle.macOS` 配置）、`packaging/tauri/backend.spec`、`scripts/desktop_build.py`（macOS Tauri `.app` 组装与冒烟）、`src/conflua/bootstrap/desktop/host/update/`（macOS Tauri 资产名与 `.app` 路径识别）、`.github/workflows/build-desktop.yml`（`build-macos-tauri` 矩阵，不上传 Release）、对应测试。
  - 不可写：签名与公证配置（归属 `macos-tauri-signing`）、`web/`、`mobile/`。
  - 前置：`tauri-updater-migration` 阶段提交完成。
- 实施步骤与检查入口：
  1. 后端 onedir 组装到 `Conflua.app/Contents/Resources/backend/`（`conflua-cli` + `_internal/`），`desktop/src/sidecar.rs` 在 macOS 上优先解析 `current_exe/../../Resources/backend/conflua-cli`，回退同目录与 `CONFLUA_DESKTOP_HOST_CMD`。
  2. macOS 进程回收：依赖外壳优雅关闭 + sidecar 1s `--parent-pid` 看门狗；确保 macOS 编译与单测无警告。
  3. 平台行为：托盘菜单栏模板图标（`icon_as_template(true)`）、`RunEvent::Reopen` 响应 Dock 点击置前主窗口、关闭行为与动态精确端口 capability 保持一致。
  4. `desktop_update`：`release.py`/`archive.py`/`installer.py` 支持 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` 与 `Contents/Resources/backend/conflua-cli` 的外层 `.app` 检测。
  5. CI：`.github/workflows/build-desktop.yml` 新增 `build-macos-tauri`（`macos-15-intel` amd64 与 `macos-15` arm64），运行 Rust 检查 + `make desktop-tauri-build` + `make desktop-tauri-smoke`，产物仅保存为 workflow artifact，不加入 `release` job。
  6. 检查：全量 Rust / Python / Web 门禁通过；推送分支触发 GitHub Actions 验证 `build-macos-tauri`（双架构）+ `build-windows-tauri` + 三平台 PyWebView 全绿。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `ee3f6c86`；实现提交 `7798ec8f`、`4a093dc2`。
- 实际变更与偏差：
  - 外壳（T24）：`desktop/src/sidecar.rs`（`resolve_packaged_sidecar_path` 优先解析 `.app/Contents/Resources/backend/conflua-cli`、非 `.app` 回退同目录、跨平台单测）、`desktop/src/main.rs`（`#[cfg(target_os = "macos")] RunEvent::Reopen` Dock 唤起）、`desktop/src/tray.rs`、`desktop/tauri.conf.json`（仅增补非签名 `bundle.macOS.minimumSystemVersion: "11.0"`）、`desktop/icons/conflua-macos.png`、`desktop/README.md`。
  - 打包、更新与 CI（T25）：`packaging/tauri/backend.spec`（排除 16 个 PyObjC/Cocoa/WebKit 模块，macOS 无头 `conflua-cli`）、`scripts/desktop_build.py`（`assemble_macos_tauri_app` / `generate_macos_icns` / 双二进制 `lipo` 与 PYZ 洁净度校验 / macOS Tauri 无头冒烟）、`src/conflua/bootstrap/desktop/host/update/archive.py`（macOS Tauri 与 PyWebView 归档双向互斥）、`.github/workflows/build-desktop.yml`（新增 `build-macos-tauri` `macos-15-intel` 静态 OpenSSL + `macos-15` 矩阵，artifact 前缀 `macos-tauri-` 不进入 `release` job）、`tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/packaging/test_desktop_build.py`（含 `4a093dc2` 显式补齐 `system="windows"`）、`docs/guide/macos-desktop.md`。
  - 合理偏差：`desktop/src/tray.rs` 采用 `icon_as_template(false)` 而非步骤 3 拟议的 `icon_as_template(true)`，以保留 `host/tray.py` 渲染的彩色图标与橙色（`#f97316`）未读红点不被 macOS AppKit 抹平为单色模板；已在 `desktop/README.md` 与 `docs/guide/macos-desktop.md` 同步说明。`web/` 与 `mobile/` 零改动。
- 检查结果：
  - 本地全量门禁：Python `ruff` / `mypy`（530+10+9）/`pytest tests/unit scripts/test_agent.py`（**1,671 passed**）；Rust `cargo fmt --check` / `cargo clippy --all-targets -- -D warnings` / `cargo test --locked`（**38 passed**）；Windows Tauri 重建（`47,081,779` B，SHA-256 `15b07798...`）与 Tauri/PyWebView 双冒烟全通过。
  - 远端 GitHub Actions 6 平台全绿：`Build desktop` Run `51297235011`（commit `4a093dc2`，PR `#2`）全部 6 个构建任务 `success`——`Build macos-arm64-tauri`（Job `158483129220`，artifact `17651636969` `45,935,625` B）、`Build macos-amd64-tauri`（Job `158483208425`，artifact `17648741074` `47,147,737` B）、`Build windows-x64-tauri`、`Build windows-x64`、`Build macos-amd64`、`Build macos-arm64`，`release` 按预期 `skipped`；`Help Pages` Run `51297233651` `success`。详见 [20261223-macos-tauri-shell.md](../../verification/20261223-macos-tauri-shell.md)。
- 风险与阻塞：无工程阻断项；本机无 macOS 真机，GUI 视觉、菜单栏托盘/未读红点、Dock `Reopen` 唤起与 `Cmd` 快捷键交互待从 CI artifact 下载到 macOS 真机抽检后将验证文档转为 `Accepted`。Apple Developer ID 签名与公证由 `macos-tauri-signing` 后续承接。
