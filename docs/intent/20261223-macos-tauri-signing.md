# Intent / 意图：macos-tauri-signing

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状**：
  - `build-desktop.yml` 在 `macos-15-intel` 与 `macos-15` 上构建 PyWebView 版 `Conflua.app`（amd64 / arm64），以 ZIP 发布；签名与公证状态尚未确认。
  - `desktop_update` 的 macOS 原地升级依赖 `.app` 位置，并已识别 App Translocation（`macos_app_translocation`）这一未签名 / 隔离场景下的限制。
  - [tauri-desktop-shell](20261223-tauri-desktop-shell.md) 首期只交付 Windows（D06），macOS 继续使用 PyWebView 版本。
- **问题**：Tauri 版本在 macOS 上需要把 Python sidecar 作为外部二进制嵌入 `.app`，sidecar 与主程序都必须签名并启用 Hardened Runtime，经公证后才能避免 Gatekeeper 拦截；未签名应用还会触发 App Translocation，影响应用内更新。
- **目标**：交付 macOS 版 Tauri 桌面端（amd64 / arm64），完成 Developer ID 签名、公证与 stapling，并补齐 macOS 平台上的功能对等。

## Scope / 范围

- **纳入范围**：
  1. macOS Tauri 打包：`.app` 内嵌 sidecar、图标与 `Info.plist`，CI 产出 amd64 与 arm64 制品。
  2. 签名与公证：Developer ID Application 证书签名主程序与 sidecar（含其动态库），Hardened Runtime 与最小 entitlements（本机回环服务所需网络权限等），`notarytool` 公证与 `stapler` 装订。
  3. CI Secrets：证书、密码、Apple ID / App Store Connect API Key 的存放与使用流程文档。
  4. macOS 功能对等：菜单栏托盘、单实例唤起、关闭行为、`Cmd` 快捷键与缩放、sidecar 继承 shell 环境（现有 `hydrate_macos_shell_environment` 语义）。
  5. 与更新机制衔接：签名后的 `.app` 在应用内升级后签名仍然有效（`desktop_update` 阶段或 Tauri updater 阶段，以届时进度为准）。
- **不纳入范围**：
  - Mac App Store 上架、沙盒化与 iOS。
  - Windows 代码签名（如需另立意图）。

## Acceptance criteria / 验收标准

- A01：CI 产出 macOS amd64 与 arm64 的 Tauri 制品，sidecar 正确嵌入且可启动。
- A02：`codesign --verify --deep --strict` 与 `spctl --assess` 对主程序与 sidecar 均通过。
- A03：制品完成公证与 stapling，从浏览器下载后首次启动不被 Gatekeeper 拦截、不发生 App Translocation。
- A04：macOS 上 Tauri 版本覆盖 `tauri-desktop-shell` A01 所列能力，菜单栏托盘可用。
- A05：应用内升级后签名与公证状态保持有效，升级路径经实测记录。
- A06：签名凭据仅存于 CI Secrets，相关发布文档同步更新；质量门禁通过。

## Workload and decomposition / 工作量与拆分

- 依赖 `tauri-desktop-shell` 在 Windows 上交付后启动，并与 [tauri-updater-migration](20261223-tauri-updater-migration.md) 的 macOS 部分协调顺序。Plan 阶段按“打包与功能对等”“签名公证与 CI”两部分评估是否拆分。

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
