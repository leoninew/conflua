# Intent / 意图：macos-tauri-signing

最后修改时间: 2026-12-23 16:30:00

## Review status / 审查状态

Draft

## Background and goals / 背景与目标

- **现状**：
  - `build-desktop.yml` 在 `macos-15-intel` 与 `macos-15` 上构建 PyWebView 版 `Conflua.app`（amd64 / arm64），以 ZIP 发布；签名与公证状态尚未确认。
  - `desktop_update` 的 macOS 原地升级依赖 `.app` 位置，并已识别 App Translocation（`macos_app_translocation`）这一未签名 / 隔离场景下的限制。
  - 无外部依赖的 macOS Tauri 未签名打包与功能对等工作已独立拆分为前置意图 [macos-tauri-shell](20261223-macos-tauri-shell.md)。
- **问题**：Tauri 版本在 macOS 上将 Python sidecar 嵌入 `.app` 后，主程序与 sidecar（含动态库）都必须以 Developer ID 签名并启用 Hardened Runtime，经公证与 stapling 后才能避免 Gatekeeper 拦截和 App Translocation，从而对外正式发布并保障应用内更新可用。
- **目标**：在 `macos-tauri-shell` 交付未签名 `.app` 与功能对等的基础上，完成 macOS 版 Tauri 桌面端（amd64 / arm64）的 Developer ID 签名、公证、stapling 与签名态升级验收，并接入正式 Release 发布。

## Scope / 范围

- **纳入范围**：
  1. 签名与公证：Developer ID Application 证书签名主程序与 sidecar（含其动态库），Hardened Runtime 与最小 entitlements（本机回环服务所需网络权限等），`notarytool` 公证与 `stapler` 装订，并接入正式 Release 资产上传。
  2. CI Secrets：证书、密码、Apple ID / App Store Connect API Key 的存放、到期提醒与轮换文档。
  3. 与更新机制衔接：签名后的 `.app` 在应用内升级后签名与公证状态仍然有效（`desktop_update` 阶段或 Tauri updater 阶段，以届时进度为准）。
- **不纳入范围**：
  - macOS 未签名 `.app` 打包与功能对等（已在前置意图 [macos-tauri-shell](20261223-macos-tauri-shell.md) 交付）。
  - Mac App Store 上架、沙盒化与 iOS。
  - Windows 代码签名（另见 [windows-code-signing](20261223-windows-code-signing.md)）。

## Acceptance criteria / 验收标准

- A01：`codesign --verify --deep --strict` 与 `spctl --assess` 对主程序与 sidecar 均通过。
- A02：制品完成公证与 stapling，从浏览器下载后首次启动不被 Gatekeeper 拦截、不发生 App Translocation。
- A03：应用内升级后签名与公证状态保持有效，升级路径经实测记录。
- A04：签名凭据仅存于 CI Secrets，相关发布与用户安装文档同步更新；质量门禁通过。

## Workload and decomposition / 工作量与拆分

- 依赖 [macos-tauri-shell](20261223-macos-tauri-shell.md) 完成与 G01（Apple Developer Program 账号、Developer ID 证书及 App Store Connect API Key）就绪后启动，拆分为“签名公证与 CI”（T02）与“签名制品与升级验收”（T03）。

## Questions and decisions / 未决问题与决定

- **D01（时点，已决定）**：macOS 签名延后，先走通 Windows；本意图单独记录。
- **Q01（账号，待确认）**：是否已有 Apple Developer Program 账号与 Developer ID 证书？Team ID 归属？
- **Q02（架构形态，待决定）**：分别发布 amd64 / arm64，还是合并为 Universal 二进制（sidecar 需同时提供双架构）？
- **Q03（分发形态，待决定）**：ZIP 还是 DMG？
- **Q04（PyWebView 版签名，待决定）**：并行期内是否同时为 PyWebView 版 macOS 制品签名公证？

## Risks and review / 风险与审查记录

- **风险**：
  - PyInstaller sidecar 内含大量动态库，逐一签名与 Hardened Runtime 兼容性（如需 `allow-unsigned-executable-memory` 等 entitlement）需要实测。
  - 公证耗时与失败重试会拉长 CI 时长。
  - 证书到期或吊销会影响已发布版本的更新链路。
- **用户授权与来源**：用户在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd`（2026-12-23 10:30）答复第 3 项：macOS 签名延后，另立 flow 意图记录，先走通 Windows。
- 2026-12-23 11:14，用户在同一会话中要求“采纳处理意见，每个意图文档的任务项都要拆分出来”，本意图据此接受并进入 Plan；Q01–Q04 转为计划决策门 G01–G04，实施前确认。
