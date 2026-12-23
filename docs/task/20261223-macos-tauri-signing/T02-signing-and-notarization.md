# Task / 子任务 T02：signing-and-notarization

最后修改时间: 2026-12-23 16:30:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-macos-tauri-signing.md)、[计划](../../plan/20261223-macos-tauri-signing.md)（修订 2，G01 / D02 / D03）；频道任务不适用。
- 交付目标与验收：主程序与 sidecar 全部以 Developer ID 签名并启用 Hardened Runtime，完成公证与 stapling，凭据仅存于 CI Secrets（A01、A02、A04）。
- 可写范围与前置依赖：
  - 可写：`scripts/`（新增 macOS 资源签名脚本或扩展 `desktop_build.py`）、`desktop/entitlements.plist`、`desktop/tauri.conf.json`（`bundle.macOS.signingIdentity`、`entitlements`、`hardenedRuntime`）、`.github/workflows/build-desktop.yml`（证书导入临时钥匙串、签名与公证步骤、上传签名资产）、`docs/guide/macos-desktop.md`、`docs/guide/releases.md`。
  - 不可写：`desktop/src/`、`src/`、`web/`。
  - 前置：[macos-tauri-shell](../../plan/20261223-macos-tauri-shell.md)；G01（账号、证书与 API Key 就绪）。
- 实施步骤与检查入口：
  1. CI 中创建临时钥匙串导入 `APPLE_CERTIFICATE`（base64 p12）与口令，作业结束删除。
  2. 打包前签名 `Contents/Resources/backend/` 内全部 Mach-O 文件（由内到外、`--options runtime --timestamp`、附 entitlements）。
  3. Tauri 以 `signingIdentity` 签名 `.app`；通过 App Store Connect API Key 公证并 staple。
  4. entitlements 从最小集合开始，逐项按启动失败日志加入，并记录证据。
  5. CI 校验：`codesign --verify --deep --strict`、`spctl --assess --type execute`、`xcrun stapler validate`；上传签名 ZIP 与 `.sha256` 到 Release。
  6. 文档：证书与 API Key 的来源、Secrets 名称、到期提醒与轮换步骤。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：G01 未就绪前阻塞。
