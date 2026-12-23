# Task / 子任务 T02：signed-release-pipeline

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-updater-migration.md)、[计划](../../plan/20261223-tauri-updater-migration.md)（修订 1，G01 / G02 / D03）；频道任务不适用。
- 交付目标与验收：CI 为 Windows 产出 NSIS 安装包、签名更新包与 `latest.json` 并上传 Release，私钥仅存于 Secrets，发布与密钥轮换文档完备（A03、A06）。
- 可写范围与前置依赖：
  - 可写：`desktop/tauri.conf.json`（`bundle.targets`、`bundle.createUpdaterArtifacts`、`bundle.windows.nsis`、`plugins.updater.pubkey` 与 `endpoints`）、`scripts/desktop_build.py`、`Makefile`、`.github/workflows/build-desktop.yml`、`docs/guide/releases.md`、`docs/guide/windows-desktop.md`。
  - 不可写：`desktop/src/`、`web/`、`src/`。
  - 前置：`tauri-desktop-shell` 验收；G01、G02 确认。
- 实施步骤与检查入口：
  1. 生成更新签名密钥对（本地执行 `cargo tauri signer generate`），公钥写入配置，私钥与口令录入 GitHub Secrets 并离线备份；文档记录持有人与轮换步骤。
  2. NSIS 配置：按用户安装、安装目录与开始菜单名称、安装包内同时包含 `conflua.exe`、`conflua-cli.exe` 与 `_internal/`（经 `bundle.resources` 或安装前预组装目录，实测择优）；确认 CLI 入口与 `install_cli` 在安装版下可用。
  3. `desktop_build.py --edition tauri --bundle`：调用 `cargo tauri build` 产出安装包与 `.sig`，生成 `latest.json`（版本、发布说明、`windows-x86_64` 平台下载地址与签名）。
  4. CI：Windows Tauri 任务注入签名 Secrets；release 任务上传安装包、`.sig`、`latest.json`，保持 Draft 流程与现有资产不变。
  5. 检查：本地无 Secrets 时构建失败信息清晰；CI 产物签名可被配置的公钥验证；`latest.json` 字段校验脚本或单测。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
