# Task / 子任务 T01：macos-bundle-and-parity

最后修改时间: 2026-12-23 16:30:00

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

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
