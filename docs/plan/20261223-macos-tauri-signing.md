# Plan / 计划：macos-tauri-signing

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Intent basis / 意图依据

- 意图：[macos-tauri-signing](../intent/20261223-macos-tauri-signing.md)（Accepted），验收 A01–A06。
- 前置：[tauri-desktop-shell](20261223-tauri-desktop-shell.md) 在 Windows 上验收完成；与 [tauri-updater-migration](20261223-tauri-updater-migration.md) 的 macOS 部分协调顺序（本计划先完成 `desktop_update` 阶段的签名制品，Tauri updater 的 macOS 接入由该计划后续修订承接）。

## Technical decisions / 技术设计与决策

- **决策门（实施前需用户确认，以下为建议默认值）**：
  - **G01（意图 Q01，Apple 账号）**：需要 Apple Developer Program 账号与 Developer ID Application 证书；**未就绪前 T02、T03 阻塞**，T01 可先以未签名方式推进。公证建议使用 App Store Connect API Key（`APPLE_API_KEY`、`APPLE_API_ISSUER`、`APPLE_API_KEY_PATH`），避免依赖个人 Apple ID 与应用专用密码。
  - **G02（意图 Q02，架构形态）**：建议**分别发布 amd64 与 arm64**，沿用现有 CI 矩阵（`macos-15-intel`、`macos-15`）。Universal 需要把 PyInstaller onedir 运行时合并为双架构，成本与风险高。
  - **G03（意图 Q03，分发形态）**：建议首期保持 **ZIP**，以兼容 `desktop_update` 对 `.app` 的原地替换；DMG 作为可选附加资产，Tauri updater 阶段改用 `.app.tar.gz`。
  - **G04（意图 Q04，PyWebView 版签名）**：建议**不为 PyWebView 版签名**，避免为将退役的版本投入签名维护；如需要可在 T02 中复用同一签名脚本。
- **D01（sidecar 位置）**：Python 后端 onedir 放入 `Conflua.app/Contents/Resources/backend/`（`conflua-cli` + `_internal/`），外壳通过资源目录解析路径启动；不放入 `Contents/MacOS/` 以免与主程序签名规则冲突。
- **D02（签名顺序）**：Tauri 只自动签名主程序与 `externalBin`，资源目录内的 Mach-O 文件需要在打包前由脚本逐个签名（`--options runtime --timestamp`，由内到外：`.so` / `.dylib` → Python 运行时 → `conflua-cli`），再由 Tauri 签名整个 `.app`；最后 `codesign --verify --deep --strict` 与 `spctl --assess` 校验。
- **D03（Hardened Runtime entitlements）**：从最小集合开始（不启用沙盒），按 PyInstaller 运行实测逐项加入（候选：`com.apple.security.cs.allow-unsigned-executable-memory`、`com.apple.security.cs.disable-library-validation`），每一项在验证文档中记录必要性证据。
- **D04（macOS 平台差异）**：托盘使用菜单栏模板图标；`hydrate_macos_shell_environment` 由 sidecar 在宿主启动时调用（`tauri-desktop-shell` T02 已覆盖），外壳侧验证 PATH 生效；WKWebView 数据存储无法与 PyWebView 共用时如实记录切换版本后的本地存储差异。
- **D05（更新兼容）**：`desktop_update` 的 macOS Tauri 资产命名为 `conflua-<ver>-macos-<arch>-tauri.zip`；整包替换 `.app` 保持签名有效；已签名且位于可写目录（如 `/Applications`）时不再触发 App Translocation。

## Implementation steps / 实施步骤

1. T01 macOS 打包与功能对等（未签名）。
2. 用户确认 G01–G04，准备证书与 API Key。
3. T02 签名、公证与 CI。
4. T03 签名制品的更新链路与首启验收，编写验证文档。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录 `D:/SourceCodes/mywork/conflua-tauri`（分支 `conflua/tauri`）；用户于 2026-12-23 11:14 在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd` 要求拆分全部意图的任务项。未使用 Conflua 频道。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | 不适用 | [T01-macos-bundle-and-parity](../task/20261223-macos-tauri-signing/T01-macos-bundle-and-parity.md) | `tauri-desktop-shell` 验收 | 未签名 macOS Tauri 制品与功能对等；A01、A04 |
| T02 | 不适用 | [T02-signing-and-notarization](../task/20261223-macos-tauri-signing/T02-signing-and-notarization.md) | T01；G01 | 签名、公证、stapling 与 CI Secrets；A02、A03、A06 |
| T03 | 不适用 | [T03-signed-update-acceptance](../task/20261223-macos-tauri-signing/T03-signed-update-acceptance.md) | T02 | 签名制品升级与首启验收、文档与验证记录；A03、A05、A06 |

- 集成顺序与责任：严格串行。T01 修改 `desktop/`、`packaging/tauri/`、`scripts/desktop_build.py`、`host/update/`（macOS 资产名）与 CI 矩阵；T02 修改签名脚本、`desktop/entitlements.plist`、`tauri.conf.json` 的 macOS 签名配置与 CI Secrets 使用；T03 只做验证与文档，缺陷退回 T01 / T02。

## Checks and review / 检查与审查记录

- **门禁**：Rust / Python / Web 全量门禁；macOS CI 上 `make desktop-tauri-build` 与 `make desktop-tauri-smoke`。
- **签名校验命令**：`codesign --verify --deep --strict --verbose=2 Conflua.app`、`spctl --assess --type execute --verbose Conflua.app`、`xcrun stapler validate Conflua.app`。
- **风险**：PyInstaller 动态库签名与 Hardened Runtime 兼容性；公证耗时与失败重试；证书到期影响更新链路；当前缺少 macOS 真机时运行验收需借助 CI 或他人设备完成，需在验证文档中注明。
