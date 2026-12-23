# Task / 子任务 T01：macos-bundle-and-parity

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-macos-tauri-signing.md)、[计划](../../plan/20261223-macos-tauri-signing.md)（修订 1，D01 / D04 / D05）；频道任务不适用。
- 交付目标与验收：CI 产出未签名的 macOS amd64 / arm64 Tauri 制品，sidecar 正确嵌入并可启动；macOS 上覆盖 `tauri-desktop-shell` A01 能力（A01、A04）。
- 可写范围与前置依赖：
  - 可写：`desktop/`（macOS 条件编译代码、`tauri.conf.json` 的 `bundle.macOS` 非签名配置、菜单栏模板图标）、`packaging/tauri/`（macOS 后端 spec 或参数）、`scripts/desktop_build.py`（macOS Tauri 组装）、`src/conflua/bootstrap/desktop/host/update/`（macOS Tauri 资产名与 `.app` 定位）、`.github/workflows/build-desktop.yml`（macOS Tauri 矩阵项，不上传签名资产）、对应测试。
  - 不可写：签名与公证相关配置（归 T02）、`web/`（如发现 macOS 专属前端问题，登记后另行处理）。
  - 前置：`tauri-desktop-shell` 验收。
- 实施步骤与检查入口：
  1. 后端 onedir 组装到 `Conflua.app/Contents/Resources/backend/`，外壳按资源目录解析 `conflua-cli`；开发模式仍支持 `CONFLUA_DESKTOP_HOST_CMD`。
  2. macOS 进程回收：无 Job Object，依赖 sidecar 父进程看门狗与外壳退出时的显式终止；验证强制结束外壳后 sidecar 在看门狗周期内退出。
  3. 平台行为：菜单栏托盘模板图标、`Cmd+Q` 走退出流程、Dock 点击唤起、单实例唤起、关闭行为三选项、`Cmd` 缩放快捷键与右键菜单。
  4. `desktop_update`：macOS Tauri 资产名 `conflua-<ver>-macos-<arch>-tauri.zip`，`.app` 定位与替换脚本适配新 bundle 结构。
  5. CI：新增 macOS amd64 / arm64 Tauri 构建与冒烟，产物作为工作流制品保存，暂不上传 Release。
  6. 检查：Rust / Python / Web 门禁；在 macOS 环境（CI 或真机）完成功能对等清单，无法真机验证的项目注明。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
